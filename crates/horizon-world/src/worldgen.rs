//! Horizon world-generation modules, copied first and harmonized to Bedrock
//! at their production boundaries. This root owns the shared JSON decode
//! error and Gson-compatible numeric-token parsing used by those modules;
//! `decode_noise` is the single owner for both Horizon's current noise
//! schema and the legacy `firstOctave`/`amplitudes` form Bedrock-side
//! vanilla tables still carry.
pub mod anchor;
pub mod aquifer;
pub mod bamboo;
pub mod biome;
pub mod biome_chunk;
mod biome_chunks;
pub mod biome_predicate;
pub mod biome_source;
pub mod biome_temperature;
pub mod biome_weather;
pub mod blending;
pub mod block_blob;
pub mod block_column;
pub mod block_feature;
pub mod block_pile;
pub mod block_predicate;
pub mod blue_ice;
pub mod bonus_chest;
pub mod bulk_section;
pub mod carver;
pub mod carving;
pub mod cave;
pub mod chorus_plant;
pub mod chunk_shaper;
pub mod climate;
pub mod decoration;
pub mod decoration_order;
pub mod delta;
pub mod density;
pub mod disk;
pub mod dripstone;
pub mod end_gateway;
pub mod end_podium;
pub mod end_spike;
pub mod feature;
pub mod feature_catalog;
pub mod feature_graph;
pub mod feature_region;
pub mod feature_sort;
pub mod fluid_predicate;
pub mod fungus;
pub mod generator;
mod generator_blocks;
pub(crate) mod generator_decoration;
mod generator_structures;
pub(crate) use generator_structures::tag_json;
pub mod height_provider;
pub mod iceberg;
pub mod live;
mod long_set;
pub use long_set::iteration_order as long_set_iteration_order;
pub mod material_condition;
pub mod material_extensions;
pub mod material_stage;
pub mod material_surface;
pub mod mod_biome_sources;
pub mod mod_density_functions;
pub mod mod_features;
pub mod mod_generators;
pub mod ore_feature;
pub mod overrides;
pub mod placement;
pub mod projected;
pub mod replace_blobs;
pub mod root_system;
pub mod router;
pub mod rule_test;
pub mod sculk;
pub mod settings;
pub mod simple_block;
pub mod snow_freeze;
pub mod snow_line;
pub mod spawn_finder;
pub mod speleothem;
pub mod spike;
pub mod spring;
pub mod state_provider;
pub mod structure;
pub mod structure_terrain;
pub mod tags;
pub mod terrain;
pub mod tree;
pub(crate) mod tree_blocks;
pub mod underwater_magma;
pub mod value_provider;
pub mod vegetation;
pub mod vines;
pub mod weighted;
pub mod write_zone;
use horizon_core::noise::{NoiseBuildError, NormalNoise, Normalization};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

#[derive(Debug)]
pub enum DecodeError {
    Json(serde_json::Error),
    Field(&'static str),
    Noise(NoiseBuildError),
    Graph(horizon_core::density::graph::CompileError),
    Sample(horizon_core::density::SampleError),
    Registry(String),
}
impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => error.fmt(f),
            Self::Field(field) => write!(f, "invalid world generation field: {field}"),
            Self::Noise(error) => error.fmt(f),
            Self::Graph(error) => error.fmt(f),
            Self::Sample(error) => error.fmt(f),
            Self::Registry(error) => f.write_str(error),
        }
    }
}
impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Noise(error) => Some(error),
            Self::Graph(error) => Some(error),
            Self::Sample(error) => Some(error),
            Self::Field(_) | Self::Registry(_) => None,
        }
    }
}
impl From<serde_json::Error> for DecodeError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}
impl From<NoiseBuildError> for DecodeError {
    fn from(value: NoiseBuildError) -> Self {
        Self::Noise(value)
    }
}

impl From<horizon_core::density::graph::CompileError> for DecodeError {
    fn from(value: horizon_core::density::graph::CompileError) -> Self {
        Self::Graph(value)
    }
}

impl From<horizon_core::density::SampleError> for DecodeError {
    fn from(value: horizon_core::density::SampleError) -> Self {
        Self::Sample(value)
    }
}

type Object = BTreeMap<String, Box<RawValue>>;
fn optional<'a>(object: &'a Object, name: &str) -> Option<&'a RawValue> {
    object
        .get(name)
        .map(AsRef::as_ref)
        .filter(|raw| raw.get() != "null")
}
fn required<'a>(object: &'a Object, name: &'static str) -> Result<&'a RawValue, DecodeError> {
    optional(object, name).ok_or(DecodeError::Field(name))
}
fn number_text(raw: &RawValue) -> Result<&str, DecodeError> {
    let text = raw.get();
    if text.starts_with('-') || text.starts_with(|c: char| c.is_ascii_digit()) {
        Ok(text)
    } else {
        Err(DecodeError::Field("number"))
    }
}
fn double(raw: &RawValue) -> Result<f64, DecodeError> {
    number_text(raw)?
        .parse()
        .map_err(|_| DecodeError::Field("number"))
}

// Gson's lazily parsed numbers use BigDecimal.intValue/longValue for
// decimal/exponent forms: truncate toward zero, then retain the low
// 32/64 bits. Converting through f64 would both round large integers
// and saturate rather than wrap. One owner serves both widths.
fn decimal_wrapping(
    raw: &RawValue,
    bits: u32,
    exponent_field: &'static str,
) -> Result<u64, DecodeError> {
    let text = number_text(raw)?;
    let negative = text.starts_with('-');
    let text = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => {
            // Saturate instead of rejecting: a huge positive exponent
            // still wraps to zero below, a huge negative one truncates
            // to zero, exactly as BigDecimal would. The cap stays above
            // the token length so saturation can never change the
            // outcome for a mantissa longer than the cap itself.
            let (sign, digits) = match exponent.strip_prefix('-') {
                Some(digits) => (-1i64, digits),
                None => (1i64, exponent.strip_prefix('+').unwrap_or(exponent)),
            };
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(DecodeError::Field(exponent_field));
            }
            let cap = text.len() as i64 + 128;
            let magnitude = digits
                .bytes()
                .fold(0i64, |acc, b| (acc * 10 + i64::from(b - b'0')).min(cap));
            (mantissa, sign * magnitude)
        }
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let length = whole.len() as i64 + exponent;
    if length <= 0 {
        return Ok(0);
    }
    let available = whole.len() as i64 + fraction.len() as i64;
    let zeroes = (length - available).max(0);
    if zeroes >= i64::from(bits) {
        return Ok(0);
    }
    // Only the last `bits - zeroes` taken digits can affect the
    // result modulo 2^bits: every earlier digit's place value is a
    // multiple of 10^bits, hence of 2^bits. Slicing straight to that
    // suffix keeps a token with a huge mantissa from costing a
    // wrapping multiply per digit, with identical wrapping semantics.
    let taken = (length as usize).min(whole.len() + fraction.len());
    let keep = (i64::from(bits) - zeroes) as usize;
    let (whole, fraction) = (whole.as_bytes(), fraction.as_bytes());
    let mut result = 0u64;
    for index in taken.saturating_sub(keep)..taken {
        let digit = if index < whole.len() {
            whole[index]
        } else {
            fraction[index - whole.len()]
        };
        result = result
            .wrapping_mul(10)
            .wrapping_add(u64::from(digit - b'0'));
    }
    result = result.wrapping_mul(10u64.wrapping_pow(zeroes as u32));
    Ok(if negative {
        result.wrapping_neg()
    } else {
        result
    })
}
fn integer(raw: &RawValue) -> Result<i32, DecodeError> {
    Ok(decimal_wrapping(raw, 32, "integer exponent")? as i32)
}
pub(crate) fn long(raw: &RawValue) -> Result<i64, DecodeError> {
    Ok(decimal_wrapping(raw, 64, "long exponent")? as i64)
}
fn int_range(raw: &RawValue, name: &'static str, low: i32, high: i32) -> Result<i32, DecodeError> {
    let value = integer(raw)?;
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(DecodeError::Field(name))
    }
}
fn double_range(
    raw: &RawValue,
    name: &'static str,
    low: f64,
    high: f64,
) -> Result<f64, DecodeError> {
    let value = double(raw)?;
    // Horizon's codec range validation is Java's `value >= low &&
    // value <= high`: -0.0 satisfies a 0.0 lower bound (a muted
    // octave, a zero probability), while NaN and out-of-range
    // infinities still fail. `total_cmp` would reject -0.0 alone.
    if value >= low && value <= high {
        Ok(value)
    } else {
        Err(DecodeError::Field(name))
    }
}

/// Decode Java Edition 26.3's direct normal-noise parameters from strict JSON.
/// Numeric tokens retain their decimal text; all rounding occurs at the target
/// numeric width. Unknown object fields are ignored, as in vanilla's codec.
pub fn decode_noise(json: &str) -> Result<NormalNoise, DecodeError> {
    // Behaviour-pack files authored on Windows/Android may carry a BOM;
    // serde_json would reject the whole file at column 1.
    let object: Object = serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
    // Horizon's codec defaults only *absent* optional fields; an
    // explicit JSON null is a present value its int/double/bool/list
    // codecs reject. `optional` below cannot tell the two apart, so a
    // null here would silently fall back to the default amplitude,
    // octave count, normalization, or legacy amplitudes and generate
    // different terrain instead of failing the definition.
    for name in [
        "base_octave",
        "octave_count",
        "base_amplitude",
        "normalize",
        "amplitude_modifiers",
    ] {
        if object.get(name).is_some_and(|raw| raw.get() == "null") {
            return Err(DecodeError::Field(name));
        }
    }
    // Legacy vanilla form (`firstOctave`/`amplitudes`, still what the
    // Bedrock-side tables carry) decodes as legacy-normalized current
    // schema; the current fields win when both are present.
    let legacy = optional(&object, "base_octave").is_none()
        && optional(&object, "firstOctave").is_some();
    let base = if legacy {
        int_range(required(&object, "firstOctave")?, "firstOctave", -32, 32)?
    } else {
        int_range(required(&object, "base_octave")?, "base_octave", -32, 32)?
    };
    // The legacy codec requires a non-empty `amplitudes` list; it is
    // only consulted when the current `amplitude_modifiers` field is
    // absent or empty (an empty list already means "no modifiers" in
    // the current schema, so it must not silently drop the legacy
    // amplitudes and collapse the noise to one octave), so a present
    // non-empty current field wins without the legacy list being
    // parsed (or required) at all. The same drop happened when only
    // the base octave came from the current schema: a present
    // `amplitudes` beside `base_octave` was ignored as an unknown
    // field even though it was the only modifier list in the
    // definition, so it is consulted (and must be a valid non-empty
    // list) whenever no current modifiers are present.
    // Borrowed slices into the array text `object` already owns:
    // `Vec<Box<RawValue>>` allocated once per modifier (up to 32)
    // only to hand each token straight to `double_range` below.
    let current_modifiers: Vec<&RawValue> = match optional(&object, "amplitude_modifiers") {
        Some(raw) => serde_json::from_str(raw.get())?,
        None => Vec::new(),
    };
    let legacy_modifiers: Vec<&RawValue> =
        if current_modifiers.is_empty() && (legacy || object.contains_key("amplitudes")) {
            let amplitudes_raw = required(&object, "amplitudes")?;
            let amplitudes: Vec<&RawValue> = serde_json::from_str(amplitudes_raw.get())?;
            if amplitudes.is_empty() {
                return Err(DecodeError::Field("amplitudes"));
            }
            amplitudes
        } else {
            Vec::new()
        };
    let explicit_count = optional(&object, "octave_count")
        .map(|raw| int_range(raw, "octave_count", 1, 32))
        .transpose()?;
    let amplitude = optional(&object, "base_amplitude")
        .map(|raw| double_range(raw, "base_amplitude", 1e-5f32 as f64, 1e6))
        .transpose()?
        .unwrap_or(1.0);
    let normalize = match optional(&object, "normalize") {
        // Legacy amplitudes carry legacy normalization with them,
        // whichever schema supplied the base octave. The legacy base
        // field alone does not: when current `amplitude_modifiers`
        // win and the legacy list is never consulted, the definition
        // is current-schema and defaults to enabled normalization,
        // exactly like the same definition spelled with `base_octave`.
        None if !legacy_modifiers.is_empty() => Normalization::Legacy,
        None => Normalization::Enabled,
        Some(raw) => match raw.get() {
            "true" => Normalization::Enabled,
            "false" => Normalization::Disabled,
            text if text.starts_with('"') && serde_json::from_str::<String>(text)? == "legacy" => {
                Normalization::Legacy
            }
            _ => return Err(DecodeError::Field("normalize")),
        },
    };
    let modifiers: Vec<&RawValue> = if current_modifiers.is_empty() {
        legacy_modifiers
    } else {
        current_modifiers
    };
    // A non-empty modifier list carries its own octave count, exactly
    // as the legacy `amplitudes` list does; requiring a redundant
    // `octave_count` beside it rejected otherwise-complete noise
    // definitions. An explicit count still wins and must match the
    // list length below.
    let count = explicit_count.unwrap_or(if modifiers.is_empty() {
        1
    } else {
        modifiers.len() as i32
    });
    if modifiers.len() > 32 || (!modifiers.is_empty() && modifiers.len() != count as usize) {
        return Err(DecodeError::Field("amplitude_modifiers"));
    }
    let mut builder = NormalNoise::builder();
    builder
        .set_base_octave(base)
        .set_base_amplitude(amplitude)
        .set_normalization(normalize);
    builder.set_octave_count(count)?;
    for (index, modifier) in modifiers.iter().enumerate() {
        builder.set_amplitude_modifier(
            index as i32,
            double_range(*modifier, "amplitude_modifiers", 0.0, 1e6)?,
        )?;
    }
    Ok(builder.build()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_integers_wrap_without_floating_point_conversion() {
        for (text, expected) in [
            ("4294967295", -1),
            ("4294967296.5", 0),
            ("-4294967297.9", -1),
            ("1.9999999999999999999", 1),
            ("12e1", 120),
            ("123e-1", 12),
            ("-123e-3", 0),
            ("123e99", 0),
            ("123e999999999999999999", 0),
            ("123e-999999999999999999", 0),
        ] {
            let raw: Box<RawValue> = serde_json::from_str(text).unwrap();
            assert_eq!(integer(&raw).unwrap(), expected, "{text}");
        }
        // A mantissa far longer than 32 digits wraps exactly like its
        // last 32 digits alone, including when the kept suffix crosses
        // the decimal point via a positive exponent, and trailing
        // exponent zeroes shrink the suffix that can matter.
        let parse = |text: &str| -> Box<RawValue> { serde_json::from_str(text).unwrap() };
        let suffix = format!("{}4294967295", "7".repeat(22));
        let expected = integer(&parse(&suffix)).unwrap();
        for text in [
            format!("{}{suffix}", "9".repeat(100)),
            format!("{}429496729.5e1", "9".repeat(100) + &"7".repeat(22)),
            format!("-{}{suffix}", "9".repeat(100)),
        ] {
            let want = if text.starts_with('-') {
                expected.wrapping_neg()
            } else {
                expected
            };
            assert_eq!(integer(&parse(&text)).unwrap(), want, "{text}");
        }
        assert_eq!(
            integer(&parse(&format!("{}1e31", "7".repeat(100)))).unwrap(),
            integer(&parse("1e31")).unwrap()
        );
        assert_eq!(integer(&parse(&format!("1{}", "0".repeat(32)))).unwrap(), 0);
    }
    #[test]
    fn decode_error_exposes_its_source() {
        use std::error::Error as _;
        let json: DecodeError = serde_json::from_str::<Object>("{").unwrap_err().into();
        assert!(json.source().is_some());
        assert!(DecodeError::Field("x").source().is_none());
        assert!(DecodeError::Registry("x".into()).source().is_none());
        // A mantissa longer than the old fixed exponent cap must not
        // let saturation change the truncated result.
        let whole = "1".repeat(300);
        for (text, expected) in [
            (format!("{whole}e-299"), 1),
            (format!("{whole}e-300"), 0),
            ("1e-1000001".to_owned(), 0),
        ] {
            let raw: Box<RawValue> = serde_json::from_str(&text).unwrap();
            assert_eq!(integer(&raw).unwrap(), expected, "{text}");
        }
    }
    #[test]
    fn long_tokens_wrap_at_sixty_four_bits() {
        for (text, expected) in [
            ("18446744073709551615", -1i64),
            ("18446744073709551616.5", 0),
            ("-9223372036854775809.9", 9223372036854775807),
            ("12e2", 1200),
            ("123e999999999999999999", 0),
        ] {
            let raw: Box<RawValue> = serde_json::from_str(text).unwrap();
            assert_eq!(long(&raw).unwrap(), expected, "{text}");
        }
        // Same suffix rule at 64 bits: digits before the last 64
        // cannot change the wrapped long.
        let suffix = format!("{}18446744073709551615", "7".repeat(44));
        let raw: Box<RawValue> = serde_json::from_str(&suffix).unwrap();
        let expected = long(&raw).unwrap();
        let raw: Box<RawValue> =
            serde_json::from_str(&format!("{}{suffix}", "9".repeat(100))).unwrap();
        assert_eq!(long(&raw).unwrap(), expected);
    }
    #[test]
    fn legacy_noise_form_and_bom_decode_as_legacy_normalized() {
        let legacy =
            decode_noise("\u{feff}{\"firstOctave\":-7,\"amplitudes\":[1.0,1.0]}").unwrap();
        let current = decode_noise(
            r#"{"base_octave":-7,"octave_count":2,"amplitude_modifiers":[1.0,1.0],"normalize":"legacy"}"#,
        )
        .unwrap();
        assert_eq!(legacy.range(), current.range());
        assert_eq!(legacy.normalization_factor(), current.normalization_factor());
        assert_eq!(legacy.octaves().len(), current.octaves().len());
        assert!(decode_noise(r#"{"firstOctave":-7,"amplitudes":[-1.0]}"#).is_err());
        // The legacy codec requires `amplitudes`: missing or empty must
        // not silently invent a one-octave noise.
        assert!(decode_noise(r#"{"firstOctave":-7}"#).is_err());
        assert!(decode_noise(r#"{"firstOctave":-7,"amplitudes":[]}"#).is_err());
        assert!(decode_noise(r#"{"firstOctave":-7,"amplitudes":null}"#).is_err());
        // A present current field wins outright: the legacy list is
        // neither required nor parsed beside it.
        let mixed = decode_noise(
            r#"{"firstOctave":-7,"amplitudes":"junk","octave_count":2,"amplitude_modifiers":[1.0,1.0],"normalize":"legacy"}"#,
        )
        .unwrap();
        assert_eq!(mixed.range(), current.range());
        assert_eq!(mixed.octaves().len(), current.octaves().len());
        // Without an explicit `normalize`, that same mixed definition
        // must not inherit legacy normalization from the `firstOctave`
        // spelling alone: the current modifiers won and the legacy
        // amplitudes were never consulted, so it decodes exactly like
        // the equivalent `base_octave` definition (enabled), whose
        // factor genuinely differs from the legacy one.
        let mixed_default = decode_noise(
            r#"{"firstOctave":-7,"amplitudes":"junk","octave_count":2,"amplitude_modifiers":[1.0,1.0]}"#,
        )
        .unwrap();
        let enabled = decode_noise(
            r#"{"base_octave":-7,"octave_count":2,"amplitude_modifiers":[1.0,1.0]}"#,
        )
        .unwrap();
        assert_eq!(mixed_default.range(), enabled.range());
        assert_eq!(
            mixed_default.normalization_factor(),
            enabled.normalization_factor()
        );
        assert_eq!(mixed_default.octaves().len(), enabled.octaves().len());
        assert_ne!(
            mixed_default.normalization_factor(),
            legacy.normalization_factor()
        );
        // An empty current list means "no modifiers", exactly like an
        // absent one: beside the legacy form it must fall back to the
        // legacy amplitudes instead of collapsing to a single octave,
        // and the legacy list stays required in that case.
        let empty_current = decode_noise(
            r#"{"firstOctave":-7,"amplitudes":[1.0,1.0],"amplitude_modifiers":[]}"#,
        )
        .unwrap();
        assert_eq!(empty_current.range(), legacy.range());
        assert_eq!(
            empty_current.normalization_factor(),
            legacy.normalization_factor()
        );
        assert_eq!(empty_current.octaves().len(), legacy.octaves().len());
        assert!(
            decode_noise(r#"{"firstOctave":-7,"amplitude_modifiers":[]}"#).is_err()
        );
        // An explicit octave_count beside legacy amplitudes must still
        // match their length; it never silently replaces them with
        // unit modifiers.
        assert!(
            decode_noise(r#"{"firstOctave":-7,"amplitudes":[1.0,1.0],"octave_count":3}"#)
                .is_err()
        );
        let counted = decode_noise(
            r#"{"firstOctave":-7,"amplitudes":[1.0,1.0],"octave_count":2}"#,
        )
        .unwrap();
        assert_eq!(counted.octaves().len(), legacy.octaves().len());
        assert_eq!(counted.range(), legacy.range());
        // A current-schema base octave must not silently drop a
        // present legacy `amplitudes` list when it is the only
        // modifier list: it decodes exactly like the legacy form,
        // legacy normalization included, and a malformed list fails
        // instead of collapsing to one octave. A non-empty current
        // list still wins without the legacy list being parsed.
        let current_base = decode_noise(r#"{"base_octave":-7,"amplitudes":[1.0,1.0]}"#).unwrap();
        assert_eq!(current_base.octaves().len(), legacy.octaves().len());
        assert_eq!(current_base.range(), legacy.range());
        assert_eq!(
            current_base.normalization_factor(),
            legacy.normalization_factor()
        );
        for json in [
            r#"{"base_octave":-7,"amplitudes":[]}"#,
            r#"{"base_octave":-7,"amplitudes":null}"#,
            r#"{"base_octave":-7,"amplitudes":"junk"}"#,
            r#"{"base_octave":-7,"amplitudes":[1.0,1.0],"octave_count":3}"#,
        ] {
            assert!(decode_noise(json).is_err(), "{json}");
        }
        let current_wins = decode_noise(
            r#"{"base_octave":-7,"amplitudes":"junk","amplitude_modifiers":[1.0,1.0],"normalize":"legacy"}"#,
        )
        .unwrap();
        assert_eq!(current_wins.octaves().len(), legacy.octaves().len());
        assert_eq!(current_wins.range(), legacy.range());
    }
    #[test]
    fn modifier_list_without_octave_count_infers_its_length() {
        let inferred =
            decode_noise(r#"{"base_octave":-7,"amplitude_modifiers":[1.0,0.5]}"#).unwrap();
        let explicit = decode_noise(
            r#"{"base_octave":-7,"octave_count":2,"amplitude_modifiers":[1.0,0.5]}"#,
        )
        .unwrap();
        assert_eq!(inferred.octaves().len(), explicit.octaves().len());
        assert_eq!(inferred.range(), explicit.range());
        assert_eq!(
            inferred.normalization_factor(),
            explicit.normalization_factor()
        );
        // Modifier tokens are borrowed slices of the array text:
        // spacing and exponent spelling inside the list must decode
        // exactly like the compact form, on both modifier lists.
        for json in [
            r#"{"base_octave":-7,"amplitude_modifiers":[ 1.0 , 5e-1 ]}"#,
            r#"{"firstOctave":-7,"amplitudes":[ 1.0 , 5e-1 ],"normalize":true}"#,
        ] {
            let spaced = decode_noise(json).unwrap();
            assert_eq!(spaced.octaves().len(), explicit.octaves().len(), "{json}");
            assert_eq!(spaced.range(), explicit.range(), "{json}");
            assert_eq!(
                spaced.normalization_factor(),
                explicit.normalization_factor(),
                "{json}"
            );
        }
        // An explicit count still has to match the list, and an
        // inferred count over the octave bound is still rejected.
        assert!(
            decode_noise(r#"{"base_octave":-7,"octave_count":3,"amplitude_modifiers":[1.0,0.5]}"#)
                .is_err()
        );
        let many = format!(
            r#"{{"base_octave":-7,"amplitude_modifiers":[{}]}}"#,
            vec!["1.0"; 33].join(",")
        );
        assert!(decode_noise(&many).is_err());
    }
    #[test]
    fn explicit_null_fields_do_not_fall_back_to_defaults() {
        // Absent optional fields default (covered above); a present
        // null must fail instead of silently choosing the default
        // amplitude/count/normalization or the legacy amplitudes.
        for json in [
            r#"{"base_octave":null,"firstOctave":-7,"amplitudes":[1.0,1.0]}"#,
            r#"{"base_octave":-7,"octave_count":null,"amplitude_modifiers":[1.0,0.5]}"#,
            r#"{"base_octave":-7,"base_amplitude":null}"#,
            r#"{"base_octave":-7,"normalize":null}"#,
            r#"{"base_octave":-7,"amplitude_modifiers":null}"#,
            r#"{"firstOctave":-7,"amplitudes":[1.0,1.0],"amplitude_modifiers":null}"#,
        ] {
            assert!(decode_noise(json).is_err(), "{json}");
        }
    }
    #[test]
    fn a_muted_octave_decodes_to_a_silent_noise() {
        let noise = decode_noise(r#"{"base_octave":0,"amplitude_modifiers":[0.0]}"#).unwrap();
        assert!(noise.octaves().is_empty());
        assert_eq!(noise.normalization_factor(), 0.0);
        assert_eq!(noise.range(), [0.0, 0.0]);
    }
    #[test]
    fn codec_defaults_and_empty_modifiers_match_explicit_parameters() {
        let a = decode_noise(r#"{"base_octave":-7}"#).unwrap();
        let b = decode_noise(r#"{"base_octave":-7,"base_amplitude":1,"octave_count":1,"normalize":true,"amplitude_modifiers":[],"unknown":42}"#).unwrap();
        assert_eq!(a.range(), b.range());
        assert_eq!(a.normalization_factor(), b.normalization_factor());
        assert_eq!(a.octaves().len(), b.octaves().len());
        assert!(decode_noise(r#"{"base_octave":-7,"octave_count":0}"#).is_err());
        assert!(decode_noise(r#"{"base_octave":-7,"normalize":0}"#).is_err());
        assert!(
            decode_noise(r#"{"base_octave":-7,"amplitude_modifiers":[-0.001]}"#).is_err()
        );
        // -0.0 is inside [0, 1e6] under Java's `>=` range check, so it
        // decodes as a muted octave exactly like 0.0, not an error.
        for json in [
            r#"{"base_octave":-7,"amplitude_modifiers":[-0]}"#,
            r#"{"base_octave":-7,"amplitude_modifiers":[-0.0]}"#,
        ] {
            let noise = decode_noise(json).unwrap();
            assert!(noise.octaves().is_empty(), "{json}");
            assert_eq!(noise.normalization_factor(), 0.0, "{json}");
            assert_eq!(noise.range(), [0.0, 0.0], "{json}");
        }
        assert!(
            decode_noise(r#"{"base_octave":-7,"octave_count":2,"amplitude_modifiers":[1]}"#)
                .is_err()
        );
    }
}
