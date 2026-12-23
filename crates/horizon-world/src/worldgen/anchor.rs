//! Vertical anchors and their generation bounds.
//!
//! Horizon copy: this is the sole owner of `VerticalAnchor` resolution and
//! of the anchor codec's value range. Bedrock harmonization is only at the
//! boundary: callers supply their dimension's `min_y`/`height`/`sea_level`
//! (overworld, nether and end differ) in [`WorldGenerationContext`], and
//! validate programmatically built anchors through
//! [`VerticalAnchor::validate_codec`] instead of restating the range.
use super::{DecodeError, Object, int_range, required};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldGenerationContext {
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
}
impl WorldGenerationContext {
    pub const fn new(min_y: i32, height: i32, sea_level: i32) -> Self {
        Self {
            min_y,
            height,
            sea_level,
        }
    }

    /// Context from a Bedrock dimension's inclusive build bounds
    /// (`min_y..=max_y`), the form live callers hold. This is the single
    /// owner of the inclusive-to-height conversion: callers restating
    /// `max_y - min_y + 1` variously wrapped, saturated, or panicked on
    /// extreme hand-built bounds. Height saturates at `i32::MAX` and
    /// inverted bounds give height 0, so `BelowTop(0)` resolves to
    /// `max_y` at every real dimension bound and never wraps.
    pub const fn from_inclusive_bounds(
        min_y: i32,
        max_y: i32,
        sea_level: i32,
    ) -> Self {
        let height = max_y.saturating_sub(min_y).saturating_add(1);
        Self::new(min_y, if height < 0 { 0 } else { height }, sea_level)
    }

    /// Vanilla combines the two minima and heights independently. This is
    /// deliberately different from intersecting the two vertical intervals.
    pub fn with_generator(
        level_min: i32,
        level_height: i32,
        generator_min: i32,
        generator_height: i32,
        generator_sea_level: i32,
    ) -> Self {
        Self::new(
            level_min.max(generator_min),
            level_height.min(generator_height),
            generator_sea_level,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalAnchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    RelativeToSeaLevel(i32),
}
impl VerticalAnchor {
    pub const BOTTOM: Self = Self::AboveBottom(0);
    pub const TOP: Self = Self::BelowTop(0);
    pub const SEA_LEVEL: Self = Self::RelativeToSeaLevel(0);
    /// Inclusive bounds of every anchor kind in the vanilla codec.
    pub const CODEC_MIN: i32 = -2032;
    pub const CODEC_MAX: i32 = 2031;

    /// The single stored value, whichever kind this anchor is.
    pub const fn codec_value(self) -> i32 {
        match self {
            Self::Absolute(value)
            | Self::AboveBottom(value)
            | Self::BelowTop(value)
            | Self::RelativeToSeaLevel(value) => value,
        }
    }

    /// The codec range check, for anchors built in code rather than decoded:
    /// an absolute anchor is then a sane y by construction, and a relative
    /// anchor's offset cannot push a sane context bound to an extreme.
    pub fn validate_codec(self) -> Result<(), DecodeError> {
        if (Self::CODEC_MIN..=Self::CODEC_MAX).contains(&self.codec_value()) {
            Ok(())
        } else {
            Err(DecodeError::Field("vertical anchor"))
        }
    }

    /// Runtime anchors accept every signed integer, with Java wrapping.
    pub fn resolve(self, context: WorldGenerationContext) -> i32 {
        match self {
            Self::Absolute(y) => y,
            Self::AboveBottom(offset) => context.min_y.wrapping_add(offset),
            Self::BelowTop(offset) => context
                .height
                .wrapping_sub(1)
                .wrapping_add(context.min_y)
                .wrapping_sub(offset),
            Self::RelativeToSeaLevel(offset) => context.sea_level.wrapping_add(offset),
        }
    }

    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        // Fast path for the canonical single-anchor form bundled
        // definitions use: it skips building the object map (a key
        // string and a raw-value box per field) the general codec below
        // allocates on every decode. Anything not exactly that shape --
        // extra, duplicate or escaped keys, decimal/exponent or
        // wrapping integers, trailing input -- falls through unchanged,
        // so the nested-xor semantics below stay the sole definition
        // for those forms.
        if let Some(anchor) = Self::from_canonical_json(json) {
            return anchor;
        }
        let object: Object = serde_json::from_str(json)?;
        let field = |name| {
            required(&object, name)
                .and_then(|raw| {
                    int_range(raw, name, Self::CODEC_MIN, Self::CODEC_MAX)
                })
                .ok()
        };
        // The codec nests exclusive alternatives. An ambiguous inner choice
        // fails that branch, allowing a valid outer branch to succeed.
        let exclusive = |left, right| match (left, right) {
            (Some(value), None) | (None, Some(value)) => Some(value),
            _ => None,
        };
        exclusive(
            field("absolute").map(Self::Absolute),
            exclusive(
                field("above_bottom").map(Self::AboveBottom),
                exclusive(
                    field("below_top").map(Self::BelowTop),
                    field("relative_to_sea_level").map(Self::RelativeToSeaLevel),
                ),
            ),
        )
        .ok_or(DecodeError::Field("vertical anchor"))
    }

    /// Decode exactly `{"<kind>":<integer>}` (JSON whitespace allowed
    /// between tokens), or return `None` for the general codec to
    /// decide. Only an `i32`-fitting canonical integer is decided here:
    /// the general path wraps oversized integers into range and
    /// truncates decimal forms, and neither may be pre-empted.
    fn from_canonical_json(json: &str) -> Option<Result<Self, DecodeError>> {
        let bytes = json.as_bytes();
        let mut at = 0;
        let skip_ws = |at: &mut usize| {
            while matches!(bytes.get(*at), Some(b' ' | b'\t' | b'\n' | b'\r'))
            {
                *at += 1;
            }
        };
        skip_ws(&mut at);
        if bytes.get(at) != Some(&b'{') {
            return None;
        }
        at += 1;
        skip_ws(&mut at);
        let kinds: [(&str, fn(i32) -> Self); 4] = [
            ("\"absolute\"", Self::Absolute),
            ("\"above_bottom\"", Self::AboveBottom),
            ("\"below_top\"", Self::BelowTop),
            ("\"relative_to_sea_level\"", Self::RelativeToSeaLevel),
        ];
        let (make, key_len) = kinds.into_iter().find_map(|(key, make)| {
            json[at..].starts_with(key).then_some((make, key.len()))
        })?;
        at += key_len;
        skip_ws(&mut at);
        if bytes.get(at) != Some(&b':') {
            return None;
        }
        at += 1;
        skip_ws(&mut at);
        let negative = bytes.get(at) == Some(&b'-');
        if negative {
            at += 1;
        }
        let digits_start = at;
        let mut magnitude: i64 = 0;
        while let Some(digit @ b'0'..=b'9') = bytes.get(at) {
            magnitude = magnitude * 10 + i64::from(digit - b'0');
            if magnitude > i64::from(i32::MAX) {
                return None;
            }
            at += 1;
        }
        // No digits, or a leading zero the general parser rejects.
        if at == digits_start
            || (at - digits_start > 1 && bytes[digits_start] == b'0')
        {
            return None;
        }
        skip_ws(&mut at);
        if bytes.get(at) != Some(&b'}') {
            return None;
        }
        at += 1;
        skip_ws(&mut at);
        if at != bytes.len() {
            return None;
        }
        let value = if negative { -magnitude } else { magnitude } as i32;
        let anchor = make(value);
        Some(anchor.validate_codec().map(|()| anchor))
    }

    /// Encode through the same field bounds as the vanilla codec. Constructed
    /// runtime anchors can resolve successfully while failing this validation.
    pub fn to_json(self) -> Result<String, DecodeError> {
        let (name, value) = match self {
            Self::Absolute(y) => ("absolute", y),
            Self::AboveBottom(offset) => ("above_bottom", offset),
            Self::BelowTop(offset) => ("below_top", offset),
            Self::RelativeToSeaLevel(offset) => ("relative_to_sea_level", offset),
        };
        self.validate_codec()?;
        Ok(format!("{{\"{name}\":{value}}}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Bedrock overworld bounds.
    const OVERWORLD: WorldGenerationContext =
        WorldGenerationContext::new(-64, 384, 63);

    #[test]
    fn anchors_resolve_against_the_bedrock_context() {
        assert_eq!(VerticalAnchor::Absolute(12).resolve(OVERWORLD), 12);
        assert_eq!(VerticalAnchor::BOTTOM.resolve(OVERWORLD), -64);
        assert_eq!(VerticalAnchor::AboveBottom(4).resolve(OVERWORLD), -60);
        assert_eq!(VerticalAnchor::TOP.resolve(OVERWORLD), 319);
        assert_eq!(VerticalAnchor::BelowTop(1).resolve(OVERWORLD), 318);
        assert_eq!(VerticalAnchor::SEA_LEVEL.resolve(OVERWORLD), 63);
        assert_eq!(
            VerticalAnchor::RelativeToSeaLevel(-9).resolve(OVERWORLD),
            54
        );
        // Runtime anchors wrap like Java instead of panicking.
        assert_eq!(
            VerticalAnchor::AboveBottom(i32::MAX).resolve(OVERWORLD),
            i32::MAX - 64
        );
    }

    #[test]
    fn with_generator_combines_minima_and_heights_independently() {
        let context =
            WorldGenerationContext::with_generator(-64, 384, 0, 128, 31);
        assert_eq!(context, WorldGenerationContext::new(0, 128, 31));
        assert_eq!(VerticalAnchor::TOP.resolve(context), 127);
    }

    #[test]
    fn inclusive_bounds_convert_without_wrapping() {
        // Bedrock overworld/nether/end inclusive bounds.
        for (min_y, max_y, sea_level) in
            [(-64, 319, 63), (0, 127, 31), (0, 255, 0)]
        {
            let context = WorldGenerationContext::from_inclusive_bounds(
                min_y, max_y, sea_level,
            );
            assert_eq!(context.height, max_y - min_y + 1);
            assert_eq!(VerticalAnchor::BOTTOM.resolve(context), min_y);
            assert_eq!(VerticalAnchor::TOP.resolve(context), max_y);
            assert_eq!(
                VerticalAnchor::SEA_LEVEL.resolve(context),
                sea_level
            );
        }
        // Extreme hand-built bounds saturate instead of wrapping or
        // panicking; inverted bounds have no height.
        let wide = WorldGenerationContext::from_inclusive_bounds(
            i32::MIN,
            i32::MAX,
            63,
        );
        assert_eq!(wide.height, i32::MAX);
        let inverted =
            WorldGenerationContext::from_inclusive_bounds(10, -10, 63);
        assert_eq!(inverted.height, 0);
    }

    #[test]
    fn codec_range_is_the_single_validation_owner() {
        for anchor in [
            VerticalAnchor::Absolute(-2032),
            VerticalAnchor::AboveBottom(2031),
            VerticalAnchor::BelowTop(0),
            VerticalAnchor::RelativeToSeaLevel(-1),
        ] {
            assert!(anchor.validate_codec().is_ok(), "{anchor:?}");
        }
        for anchor in [
            VerticalAnchor::Absolute(-2033),
            VerticalAnchor::AboveBottom(2032),
            VerticalAnchor::BelowTop(i32::MIN),
            VerticalAnchor::RelativeToSeaLevel(i32::MAX),
        ] {
            assert!(anchor.validate_codec().is_err(), "{anchor:?}");
            assert!(anchor.to_json().is_err(), "{anchor:?}");
        }
    }

    #[test]
    fn json_round_trips_and_ambiguous_forms_fail() {
        for (json, anchor) in [
            ("{\"absolute\":-59}", VerticalAnchor::Absolute(-59)),
            ("{\"above_bottom\":0}", VerticalAnchor::BOTTOM),
            ("{\"below_top\":2}", VerticalAnchor::BelowTop(2)),
            (
                "{\"relative_to_sea_level\":-9}",
                VerticalAnchor::RelativeToSeaLevel(-9),
            ),
        ] {
            assert_eq!(VerticalAnchor::from_json(json).unwrap(), anchor);
            assert_eq!(anchor.to_json().unwrap(), json);
        }
        // Two valid alternatives are ambiguous; out-of-range is refused.
        assert!(
            VerticalAnchor::from_json("{\"absolute\":1,\"below_top\":1}")
                .is_err()
        );
        assert!(VerticalAnchor::from_json("{\"absolute\":2032}").is_err());
        assert!(VerticalAnchor::from_json("{}").is_err());
    }

    #[test]
    fn canonical_fast_path_never_preempts_the_general_codec() {
        // Canonical single-anchor forms, whitespace included, decode
        // exactly as the general codec decides them, bounds included.
        for (json, anchor) in [
            (" { \"absolute\" : -2032 }\n", VerticalAnchor::Absolute(-2032)),
            (
                "{\n  \"above_bottom\": 2031\n}",
                VerticalAnchor::AboveBottom(2031),
            ),
            ("\t{\"below_top\":0}", VerticalAnchor::TOP),
            (
                "{\"relative_to_sea_level\" : -9 }",
                VerticalAnchor::RelativeToSeaLevel(-9),
            ),
            ("{\"absolute\":-0}", VerticalAnchor::Absolute(0)),
        ] {
            assert_eq!(VerticalAnchor::from_json(json).unwrap(), anchor);
        }
        for json in ["{\"absolute\":2032}", "{\"below_top\":-2033}"] {
            assert!(VerticalAnchor::from_json(json).is_err(), "{json}");
        }
        // Non-canonical forms keep the general codec's verdict: decimal
        // truncation, oversized-integer wrapping, escaped and duplicate
        // keys, and the nested-xor fallback (an ambiguous or invalid
        // inner branch fails, letting a valid outer branch succeed).
        for (json, anchor) in [
            ("{\"absolute\":1.9}", VerticalAnchor::Absolute(1)),
            ("{\"absolute\":4294967297}", VerticalAnchor::Absolute(1)),
            ("{\"\\u0061bsolute\":2}", VerticalAnchor::Absolute(2)),
            (
                "{\"absolute\":1,\"absolute\":2}",
                VerticalAnchor::Absolute(2),
            ),
            (
                "{\"absolute\":1,\"above_bottom\":1,\"below_top\":1}",
                VerticalAnchor::Absolute(1),
            ),
            (
                "{\"absolute\":2032,\"below_top\":1}",
                VerticalAnchor::BelowTop(1),
            ),
        ] {
            assert_eq!(
                VerticalAnchor::from_json(json).unwrap(),
                anchor,
                "{json}"
            );
        }
        // Malformed canonical lookalikes are still rejected.
        for json in [
            "{\"absolute\":01}",
            "{\"absolute\":1,}",
            "{\"absolute\":1} trailing",
            "{\"absolute\":}",
            "{\"absolute\":-}",
        ] {
            assert!(VerticalAnchor::from_json(json).is_err(), "{json}");
        }
    }
}
