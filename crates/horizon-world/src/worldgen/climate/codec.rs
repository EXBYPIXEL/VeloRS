//! Climate parameter codec: vanilla's scalar, two-element list or
//! min/max object interval form, and the six-axis parameter point
//! with its offset.
//!
//! The decode core below is the Horizon copy, retained as-is:
//! interval endpoints are bounded to [-2, 2], the offset to [0, 1]
//! (both inclusive), an array interval must have exactly two
//! elements, the object form requires both `min` and `max`, all
//! six axes plus `offset` are required (`null` counts as missing,
//! extra fields are ignored), string numbers are not coerced, and
//! endpoints quantize truncating toward zero. The `total_cmp`
//! bound/order checks make signed zero observable: an offset of
//! `-0` is rejected as below 0 and `[0, -0]` as inverted, while
//! `[-0, 0]` is accepted and quantizes to `(0, 0)`.
//!
//! Bedrock harmonization: the two public entry points strip one
//! leading UTF-8 BOM before parsing. Datapack/worldgen JSON
//! authored on Windows/Android may carry one and `serde_json`
//! rejects the whole document over it; the Bedrock server strips
//! a BOM from its own save/config text the same way. Nested
//! values (a `parameters` entry inside a biome source, a spawn
//! interval inside noise settings) reach here already parsed, so
//! only the document boundary needs it. Production callers:
//! `biome_source::codec` (multi-noise entries), the generator's
//! noise-settings spawn target, and the Bedrock server's
//! `biome_params` datapack wrappers / multi-noise holder scan,
//! whose decoded points feed the live climate search.
use super::super::{DecodeError, Object, RawValue, number_text, required};
use super::{Parameter, ParameterPoint, quantize};

/// Inclusive endpoint bound of one climate interval, either side.
const PARAMETER_BOUND: f32 = 2.0;
/// Inclusive offset bounds of a parameter point.
const OFFSET_MIN: f32 = 0.0;
const OFFSET_MAX: f32 = 1.0;
/// The six climate axes, in `ParameterPoint::coordinates` order:
/// temperature, humidity, continentalness, erosion, depth,
/// weirdness. Single owner of the datapack field names.
const AXES: [&str; 6] = [
    "temperature",
    "humidity",
    "continentalness",
    "erosion",
    "depth",
    "weirdness",
];

/// A JSON document without one leading UTF-8 BOM (see module docs).
fn document(json: &str) -> &str {
    json.strip_prefix('\u{feff}').unwrap_or(json)
}

fn float(raw: &RawValue, min: f32, max: f32) -> Result<f32, DecodeError> {
    let value: f32 = number_text(raw)?
        .parse()
        .map_err(|_| DecodeError::Field("climate float"))?;
    if value.total_cmp(&min).is_lt() || value.total_cmp(&max).is_gt() {
        return Err(DecodeError::Field("climate float bounds"));
    }
    Ok(value)
}
fn parameter(raw: &RawValue) -> Result<Parameter, DecodeError> {
    let (min, max) = if raw.get().starts_with('[') {
        let values: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
        if values.len() != 2 {
            return Err(DecodeError::Field("climate interval length"));
        }
        (
            float(&values[0], -PARAMETER_BOUND, PARAMETER_BOUND)?,
            float(&values[1], -PARAMETER_BOUND, PARAMETER_BOUND)?,
        )
    } else if raw.get().starts_with('{') {
        let object: Object = serde_json::from_str(raw.get())?;
        (
            float(required(&object, "min")?, -PARAMETER_BOUND, PARAMETER_BOUND)?,
            float(required(&object, "max")?, -PARAMETER_BOUND, PARAMETER_BOUND)?,
        )
    } else {
        let value = float(raw, -PARAMETER_BOUND, PARAMETER_BOUND)?;
        (value, value)
    };
    if min.total_cmp(&max).is_gt() {
        return Err(DecodeError::Field("climate interval order"));
    }
    Ok(Parameter::new(quantize(min), quantize(max)))
}
/// Vanilla's scalar, two-element list or min/max object climate interval codec.
pub fn decode_parameter(json: &str) -> Result<Parameter, DecodeError> {
    let raw: Box<RawValue> = serde_json::from_str(document(json))?;
    parameter(&raw)
}
/// Six required climate intervals and a required offset in [0,1].
pub fn decode_parameter_point(json: &str) -> Result<ParameterPoint, DecodeError> {
    let object: Object = serde_json::from_str(document(json))?;
    let mut coordinates = [Parameter::new(0, 0); 6];
    for (coordinate, name) in coordinates.iter_mut().zip(AXES) {
        *coordinate = parameter(required(&object, name)?)?;
    }
    let offset = quantize(float(required(&object, "offset")?, OFFSET_MIN, OFFSET_MAX)?);
    Ok(ParameterPoint {
        coordinates,
        offset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(temperature: &str, offset: &str) -> String {
        format!(
            "{{\"temperature\":{temperature},\"humidity\":0,\"continentalness\":0,\
             \"erosion\":0,\"depth\":0,\"weirdness\":0,\"offset\":{offset}}}"
        )
    }

    #[test]
    fn three_interval_forms_and_truncating_quantize() {
        assert_eq!(
            decode_parameter("0.25").unwrap(),
            Parameter::new(2500, 2500)
        );
        assert_eq!(
            decode_parameter("[-0.5, 0.12349]").unwrap(),
            Parameter::new(-5000, 1234)
        );
        assert_eq!(
            decode_parameter("{\"min\": -0.12349, \"max\": 2, \"extra\": true}").unwrap(),
            Parameter::new(-1234, 20000)
        );
        // Inclusive bounds, both ends.
        assert_eq!(
            decode_parameter("[-2, 2]").unwrap(),
            Parameter::new(-20000, 20000)
        );
    }

    #[test]
    fn malformed_intervals_are_refused_not_guessed() {
        for json in [
            "2.0001",
            "-2.0001",
            "[0.5]",
            "[0, 0.5, 1]",
            "[1, -1]",
            "{\"min\": 0}",
            "{\"max\": 0}",
            "{\"min\": null, \"max\": 0}",
            "\"0.25\"",
            "null",
            "true",
        ] {
            assert!(decode_parameter(json).is_err(), "{json}");
        }
    }

    #[test]
    fn signed_zero_stays_observable() {
        assert_eq!(
            decode_parameter("[-0, 0]").unwrap(),
            Parameter::new(0, 0)
        );
        assert!(decode_parameter("[0, -0]").is_err());
        assert!(decode_parameter_point(&point("0", "-0")).is_err());
    }

    #[test]
    fn parameter_point_axes_offset_and_bom() {
        let decoded =
            decode_parameter_point(&format!("\u{feff}{}", point("[-1, 0.5]", "1"))).unwrap();
        assert_eq!(decoded.coordinates[0], Parameter::new(-10000, 5000));
        assert_eq!(decoded.coordinates[1..], [Parameter::new(0, 0); 5]);
        assert_eq!(decoded.offset, 10000);
        // A BOM in front of a bare interval decodes too.
        assert_eq!(
            decode_parameter("\u{feff}0.5").unwrap(),
            Parameter::new(5000, 5000)
        );
        // Missing axis / out-of-range offset / string axis refuse.
        assert!(decode_parameter_point("{\"offset\": 0}").is_err());
        assert!(decode_parameter_point(&point("0", "1.5")).is_err());
        assert!(decode_parameter_point(&point("\"0\"", "0")).is_err());
    }
}
