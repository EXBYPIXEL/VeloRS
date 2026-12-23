//! Vertical terrain bounds used by Java Edition 26.3.
use super::{DecodeError, int_range};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoiseSettings {
    pub min_y: i32,
    pub height: i32,
}
impl NoiseSettings {
    /// The record constructor itself does not check bounds or alignment.
    // `#[inline]` on these three small accessors (here, `create`,
    // and `clamp_to_height`): it serializes their bodies for
    // downstream crates and hints inlining at every call site, so
    // a clamp on the worldgen path does not depend on the final
    // binary happening to be built with fat LTO to avoid a call
    // into this crate.
    #[inline]
    pub const fn new(min_y: i32, height: i32) -> Self {
        Self { min_y, height }
    }
    /// Vanilla's create helper checks the wrapped upper bound, then height
    /// alignment, then minimum alignment. JSON adds stricter field bounds.
    #[inline]
    pub const fn create(min_y: i32, height: i32) -> Result<Self, DecodeError> {
        if min_y.wrapping_add(height) > 2032 {
            return Err(DecodeError::Field("noise upper bound"));
        }
        if height % 16 != 0 {
            return Err(DecodeError::Field("noise height alignment"));
        }
        if min_y % 16 != 0 {
            return Err(DecodeError::Field("noise minimum alignment"));
        }
        Ok(Self::new(min_y, height))
    }
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        // Pack files authored on Windows/Android may carry a UTF-8 BOM,
        // which `serde_json` rejects; strip one, as the sibling worldgen
        // decoders (`decode_noise`, density, feature) already do. A
        // second BOM stays invalid JSON, matching those entry points.
        //
        // Only the two known fields are borrowed out of the document;
        // unknown fields are scanned and dropped, never copied. Decoding
        // into the shared `Object` map instead allocated a tree node, a
        // key string and a boxed copy of every value — including however
        // large an unknown field a pack carries — for two integers.
        let fields: Fields<'_> =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        // An explicit `null` is a present value the codec rejects, the
        // same refusal `required` gave it; it is not a missing field
        // that could fall back to a default.
        let min_y = int_range(
            fields
                .min_y
                .filter(|raw| raw.get() != "null")
                .ok_or(DecodeError::Field("min_y"))?,
            "noise minimum",
            -2032,
            2031,
        )?;
        let height = int_range(
            fields
                .height
                .filter(|raw| raw.get() != "null")
                .ok_or(DecodeError::Field("height"))?,
            "noise height",
            0,
            4064,
        )?;
        Self::create(min_y, height)
    }
    /// Accessor maximum is minimum + height - 1 with Java integer wrapping.
    /// Disjoint ranges can produce negative heights; vanilla does not clamp
    /// those to zero or reapply codec alignment constraints to the result.
    #[inline]
    pub const fn clamp_to_height(self, accessor_minimum: i32, accessor_height: i32) -> Self {
        // `Ord::max`/`min` are not const, so spell the intersection out;
        // this also lets callers build clamped presets in const context
        // instead of copying this wrapping formula. Keep vanilla's
        // maximum-based form rather than intersecting the exclusive
        // tops (`min_y + height`): the two agree only until a top
        // reaches `i32::MAX + 1` and wraps to `i32::MIN`, where the
        // top form would report the unclamped height for a range
        // vanilla clamps to a negative one.
        let min_y = if self.min_y > accessor_minimum {
            self.min_y
        } else {
            accessor_minimum
        };
        let self_max = self.min_y.wrapping_add(self.height).wrapping_sub(1);
        let accessor_max = accessor_minimum
            .wrapping_add(accessor_height)
            .wrapping_sub(1);
        let upper = if self_max < accessor_max {
            self_max
        } else {
            accessor_max
        };
        Self::new(min_y, upper.wrapping_sub(min_y).wrapping_add(1))
    }
}

/// The two codec fields, borrowed from the document being decoded.
struct Fields<'a> {
    min_y: Option<&'a RawValue>,
    height: Option<&'a RawValue>,
}

/// A map key reduced to which codec field it names, if any.
///
/// Classifying during deserialization keeps the key itself
/// unowned: `serde_json` hands an unescaped key over as a borrowed
/// slice and an escaped one as a slice of its scratch buffer
/// (`visit_borrowed_str` / `visit_str`), and both are matched here
/// before either can be copied. Decoding the key as `Cow<str>`
/// instead allocated a fresh `String` for every escaped key, even
/// an unknown one whose value is then thrown away.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKey {
    MinY,
    Height,
    Unknown,
}

impl FieldKey {
    fn classify(key: &str) -> Self {
        match key.as_bytes() {
            b"min_y" => Self::MinY,
            b"height" => Self::Height,
            _ => Self::Unknown,
        }
    }
}

impl<'de> serde::Deserialize<'de> for FieldKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct FieldKeyVisitor;

        impl<'de> Visitor<'de> for FieldKeyVisitor {
            type Value = FieldKey;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("noise settings field name")
            }

            fn visit_borrowed_str<E>(self, key: &'de str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(FieldKey::classify(key))
            }

            fn visit_str<E>(self, key: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(FieldKey::classify(key))
            }
        }

        deserializer.deserialize_identifier(FieldKeyVisitor)
    }
}

impl<'de> serde::Deserialize<'de> for Fields<'de> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct FieldsVisitor;

        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("noise settings object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut fields = Fields {
                    min_y: None,
                    height: None,
                };
                // Keys are classified in place (see `FieldKey`): an
                // escaped key (`min\u005fy` still names `min_y`, as
                // it did through the map decoder and as Gson reads
                // it) is matched in the decoder's scratch buffer
                // instead of being copied into an owned `String`
                // the way `Cow<str>` copied every escaped key. A
                // repeated field keeps its last value, again as the
                // map decoder and Gson do; a derived struct would
                // refuse the duplicate instead.
                while let Some(key) = map.next_key::<FieldKey>()? {
                    match key {
                        FieldKey::MinY => fields.min_y = Some(map.next_value()?),
                        FieldKey::Height => fields.height = Some(map.next_value()?),
                        FieldKey::Unknown => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(fields)
            }
        }

        deserializer.deserialize_map(FieldsVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::{DecodeError, NoiseSettings};

    #[test]
    fn from_json_strips_one_bom_like_sibling_decoders() {
        let expected = NoiseSettings::new(-64, 384);
        assert_eq!(
            NoiseSettings::from_json(r#"{"min_y": -64, "height": 384}"#).unwrap(),
            expected
        );
        assert_eq!(
            NoiseSettings::from_json("\u{feff}{\"min_y\": -64, \"height\": 384}").unwrap(),
            expected
        );
        assert!(
            NoiseSettings::from_json("\u{feff}\u{feff}{\"min_y\": -64, \"height\": 384}")
                .is_err()
        );
    }

    #[test]
    fn create_and_clamp_evaluate_in_const_context() {
        const CREATED: Result<NoiseSettings, DecodeError> = NoiseSettings::create(-64, 384);
        const CLAMPED: NoiseSettings = NoiseSettings::new(-64, 384).clamp_to_height(0, 128);
        assert_eq!(CREATED.unwrap(), NoiseSettings::new(-64, 384));
        assert_eq!(CLAMPED, NoiseSettings::new(0, 128));
    }

    #[test]
    fn clamp_disjoint_range_keeps_negative_height() {
        // Upper bound min(320, 640) = 320 sits below the accessor
        // minimum 512; vanilla keeps height 320 - 512 = -192.
        assert_eq!(
            NoiseSettings::new(-64, 384).clamp_to_height(512, 128),
            NoiseSettings::new(512, -192)
        );
        assert_eq!(
            NoiseSettings::new(-64, 384).clamp_to_height(-64, 384),
            NoiseSettings::new(-64, 384)
        );
    }

    #[test]
    fn clamp_at_i32_top_keeps_vanilla_maximum_wrapping() {
        // Regression guard: intersecting the exclusive tops wrapped
        // `i32::MAX + 1` to `i32::MIN` and reported height 16 (the
        // unclamped range) in both cases below. Vanilla intersects
        // the inclusive maxima (`min_y + height - 1`), so the range
        // whose maximum is `i32::MAX` still clamps against the other
        // range's maximum and keeps the resulting negative height:
        // 127 - (i32::MAX - 15) + 1 and 319 - (i32::MAX - 15) + 1.
        assert_eq!(
            NoiseSettings::new(i32::MAX - 15, 16).clamp_to_height(0, 128),
            NoiseSettings::new(i32::MAX - 15, -2_147_483_504)
        );
        assert_eq!(
            NoiseSettings::new(-64, 384).clamp_to_height(i32::MAX - 15, 16),
            NoiseSettings::new(i32::MAX - 15, -2_147_483_312)
        );
    }

    #[test]
    fn create_checks_upper_bound_then_height_then_minimum_alignment() {
        assert!(matches!(
            NoiseSettings::create(2016, 32),
            Err(DecodeError::Field("noise upper bound"))
        ));
        assert!(matches!(
            NoiseSettings::create(-64, 383),
            Err(DecodeError::Field("noise height alignment"))
        ));
        assert!(matches!(
            NoiseSettings::create(-63, 384),
            Err(DecodeError::Field("noise minimum alignment"))
        ));
        // The helper itself imposes no lower height bound; only the
        // JSON codec range does.
        assert_eq!(
            NoiseSettings::create(-64, -16).unwrap(),
            NoiseSettings::new(-64, -16)
        );
        assert!(NoiseSettings::from_json(r#"{"min_y": -64, "height": -16}"#).is_err());
    }

    #[test]
    fn from_json_borrowed_decode_keeps_map_decoder_semantics() {
        // Regression guard for the borrowed-field decoder: everything
        // the old `Object` map accepted or refused must keep its
        // outcome, only without copying the document.
        let expected = NoiseSettings::new(-64, 384);
        // Unknown fields, however nested, are ignored.
        assert_eq!(
            NoiseSettings::from_json(
                r#"{"size_horizontal": 1, "min_y": -64, "extra": {"a": [1, {"b": "c"}]}, "height": 384}"#
            )
            .unwrap(),
            expected
        );
        // A repeated field keeps its last value.
        assert_eq!(
            NoiseSettings::from_json(r#"{"min_y": 0, "height": 16, "min_y": -64, "height": 384}"#)
                .unwrap(),
            expected
        );
        // An escaped key still names the field.
        assert_eq!(
            NoiseSettings::from_json(r#"{"min\u005fy": -64, "height": 384}"#).unwrap(),
            expected
        );
        // An explicit null is refused under the field's own name,
        // whether it stands alone or overwrites an earlier value.
        assert!(matches!(
            NoiseSettings::from_json(r#"{"min_y": null, "height": 384}"#),
            Err(DecodeError::Field("min_y"))
        ));
        assert!(matches!(
            NoiseSettings::from_json(r#"{"min_y": -64, "height": 384, "height": null}"#),
            Err(DecodeError::Field("height"))
        ));
        // A missing field names itself, and a non-object document is
        // a JSON error rather than a field error.
        assert!(matches!(
            NoiseSettings::from_json(r#"{"height": 384}"#),
            Err(DecodeError::Field("min_y"))
        ));
        assert!(matches!(
            NoiseSettings::from_json(r#"[-64, 384]"#),
            Err(DecodeError::Json(_))
        ));
    }

    #[test]
    fn from_json_escaped_keys_classify_in_place() {
        // Regression guard for classifying map keys during
        // deserialization instead of decoding them as `Cow<str>`:
        // escaped keys must keep naming their field (the decoder
        // hands them over through `visit_str`, not
        // `visit_borrowed_str`), escaped unknown keys must stay
        // ignored, and a repeated field must keep its last value
        // whichever spelling each occurrence used.
        let expected = NoiseSettings::new(-64, 384);
        assert_eq!(
            NoiseSettings::from_json(r#"{"min\u005fy": -64, "hei\u0067ht": 384}"#).unwrap(),
            expected
        );
        assert_eq!(
            NoiseSettings::from_json(
                r#"{"unk\u006eown": {"a": [1, 2]}, "min_y": -64, "height": 384}"#
            )
            .unwrap(),
            expected
        );
        assert_eq!(
            NoiseSettings::from_json(
                r#"{"min_y": 0, "height": 16, "min\u005fy": -64, "hei\u0067ht": 384}"#
            )
            .unwrap(),
            expected
        );
        assert_eq!(
            NoiseSettings::from_json(
                r#"{"min\u005fy": 0, "hei\u0067ht": 16, "min_y": -64, "height": 384}"#
            )
            .unwrap(),
            expected
        );
        // Near-miss names are unknown fields, not the codec fields:
        // with nothing else present the real field is still missing
        // and names itself.
        assert!(matches!(
            NoiseSettings::from_json(r#"{"min_y2": -64, "height": 384}"#),
            Err(DecodeError::Field("min_y"))
        ));
        assert!(matches!(
            NoiseSettings::from_json(r#"{"min_y": -64, "height ": 384}"#),
            Err(DecodeError::Field("height"))
        ));
    }

    #[test]
    fn inline_accessors_keep_create_boundary_and_clamp_intersection() {
        // Regression guard for the `#[inline]` accessors: semantics
        // must not move. The create upper bound is inclusive, so
        // exactly 2032 passes at both ends of the codec range and
        // the next aligned step above it fails.
        assert_eq!(
            NoiseSettings::create(2016, 16).unwrap(),
            NoiseSettings::new(2016, 16)
        );
        assert_eq!(
            NoiseSettings::create(-2032, 4064).unwrap(),
            NoiseSettings::new(-2032, 4064)
        );
        assert!(matches!(
            NoiseSettings::create(2032, 16),
            Err(DecodeError::Field("noise upper bound"))
        ));
        // On non-wrapping ranges the clamp is exactly the inclusive
        // interval intersection (computed here in i64 so the
        // reference cannot wrap), including disjoint and zero-height
        // ranges, and clamping an already clamped range against the
        // same accessor changes nothing further.
        for min_y in [-64, 0, 512] {
            for height in [0, 16, 384] {
                for accessor_minimum in [-128, 0, 512] {
                    for accessor_height in [0, 128, 512] {
                        let clamped = NoiseSettings::new(min_y, height)
                            .clamp_to_height(accessor_minimum, accessor_height);
                        let lo = i64::max(i64::from(min_y), i64::from(accessor_minimum));
                        let hi = i64::min(
                            i64::from(min_y) + i64::from(height) - 1,
                            i64::from(accessor_minimum) + i64::from(accessor_height) - 1,
                        );
                        assert_eq!(
                            clamped,
                            NoiseSettings::new(lo as i32, (hi - lo + 1) as i32),
                            "clamp({min_y}, {height}) to ({accessor_minimum}, {accessor_height})"
                        );
                        assert_eq!(
                            clamped.clamp_to_height(accessor_minimum, accessor_height),
                            clamped
                        );
                    }
                }
            }
        }
    }
}
