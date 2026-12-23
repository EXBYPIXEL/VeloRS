//! Ordinary persistent `SwingAnimation.CODEC`, shared by animation components.
//! No production caller and no `src/` caller: every `decode` call site is
//! `#[cfg(test)]` -- `item_data::ingredient_components::component_equal`'s
//! `minecraft:attack_animation` arm (itself `#[cfg(test)] pub(crate)`) and
//! horizon-command's Java component codec arms for
//! `minecraft:attack_animation`/`minecraft:interact_animation` (via this
//! crate's `test-support` feature; no Bedrock dispatcher drives that
//! parser, and Bedrock swing animation is client/server-cue driven with
//! no channel for kind/duration). Not fully live. Integrator seam
//! (shared caller files, not edited here): route
//! `minecraft:attack_animation`/`minecraft:interact_animation` in
//! `item_data::same_component_value` through decoded equality (today it
//! falls through to exact-NBT `a == b`, so `{}` does not elide against a
//! `{type:"whack",duration:6}` prototype), and delete the duplicate
//! `SwingAnimation` record in horizon-client-lib's `first_person`
//! (kind as `u8`, still live there via `mobs::swing_hand_modified`).
//! `equal` is test-only below; `to_tag` is test/`test-support`-only.
use super::component_int;
use horizon_core::nbt::Tag;

/// `SwingAnimationType`: ordinary NBT uses names, not compressed enum ordinals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SwingAnimationType {
    None,
    Whack,
    Stab,
}

impl SwingAnimationType {
    fn decode(value: &Tag) -> Option<Self> {
        let Tag::String(value) = value else {
            return None;
        };
        [
            ("none", Self::None),
            ("whack", Self::Whack),
            ("stab", Self::Stab),
        ]
        .into_iter()
        .find_map(|(name, kind)| {
            value
                .0
                .iter()
                .copied()
                .eq(name.encode_utf16())
                .then_some(kind)
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Whack => "whack",
            Self::Stab => "stab",
        }
    }
}

/// `SwingAnimation` record equality compares the enum and converted integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwingAnimation {
    pub(crate) kind: SwingAnimationType,
    pub(crate) duration: i32,
}

impl SwingAnimation {
    /// `SwingAnimation.DEFAULT`: WHACK for 6 ticks, the codec defaults.
    pub const DEFAULT: Self = Self {
        kind: SwingAnimationType::Whack,
        duration: 6,
    };

    /// Record equality of two stored component values as the codec
    /// reads them: `{}` equals `{type:"whack",duration:6}`, and a
    /// narrow numeric tag equals the converted int. A value the codec
    /// rejects equals nothing, not even itself.
    #[cfg(test)]
    pub fn equal(a: &Tag, b: &Tag) -> bool {
        matches!((Self::decode(a), Self::decode(b)), (Some(a), Some(b)) if a == b)
    }

    /// `SwingAnimation.CODEC`: absent fields default; malformed present fields fail.
    /// Unknown fields are ignored, as with the vanilla record codec.
    pub fn decode(value: &Tag) -> Option<Self> {
        let Tag::Compound(_) = value else {
            return None;
        };
        let kind = value
            .get("type")
            .filter(|v| !matches!(v, Tag::End))
            .map_or(Some(Self::DEFAULT.kind), SwingAnimationType::decode)?;
        let duration = value
            .get("duration")
            .filter(|v| !matches!(v, Tag::End))
            .map_or(Some(Self::DEFAULT.duration), component_int)?;
        (duration >= 0).then_some(Self { kind, duration })
    }

    /// Normalize once when compiling a persistent component patch.
    /// Test/`test-support`-only: its sole caller is horizon-command's
    /// `#[cfg(test)]` component codec.
    ///
    /// Both fields are `optionalFieldOf(name, default)` in
    /// `SwingAnimation.CODEC`, so a value equal to its default
    /// (`whack` / 6) is omitted on encode, exactly as `Weapon::to_tag`
    /// omits its defaults: `DEFAULT` encodes as `{}`, not
    /// `{type:"whack",duration:6}`. Writing the defaults explicitly
    /// made the normalized component tag-unequal to the
    /// vanilla-encoded form it stands for, so exact-NBT comparisons
    /// downstream (the `same_component_value` fallthrough in the
    /// module docs) saw a spurious difference. A negative duration
    /// (only constructible crate-internally; `decode` rejects it) is
    /// likewise dropped to the default rather than emitted as a tag
    /// this file's own decoder refuses.
    #[cfg(any(test, feature = "test-support"))]
    pub fn to_tag(self) -> Tag {
        let mut fields = Vec::new();
        if self.kind != Self::DEFAULT.kind {
            fields.push(("type", Tag::String(self.kind.name().into())));
        }
        if self.duration >= 0 && self.duration != Self::DEFAULT.duration {
            fields.push(("duration", Tag::Int(self.duration)));
        }
        Tag::compound(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(fields: &[(&str, Tag)]) -> Tag {
        Tag::Compound(
            fields
                .iter()
                .map(|(k, v)| ((*k).into(), v.clone()))
                .collect(),
        )
    }

    #[test]
    fn absent_fields_default_and_round_trip() {
        assert_eq!(
            SwingAnimation::decode(&tag(&[])),
            Some(SwingAnimation::DEFAULT)
        );
        let stab = SwingAnimation {
            kind: SwingAnimationType::Stab,
            duration: 0,
        };
        assert_eq!(SwingAnimation::decode(&stab.to_tag()), Some(stab));
    }

    #[test]
    fn encode_omits_optional_field_defaults() {
        // `optionalFieldOf(name, default)` omits default-valued
        // fields on encode: DEFAULT is `{}`, a lone non-default
        // field stands alone, and every encoded form re-decodes
        // to the value it came from.
        assert_eq!(SwingAnimation::DEFAULT.to_tag(), tag(&[]));
        let stab_default_duration = SwingAnimation {
            kind: SwingAnimationType::Stab,
            duration: SwingAnimation::DEFAULT.duration,
        };
        assert_eq!(
            stab_default_duration.to_tag(),
            tag(&[("type", Tag::String("stab".into()))])
        );
        let whack_zero = SwingAnimation {
            kind: SwingAnimationType::Whack,
            duration: 0,
        };
        assert_eq!(whack_zero.to_tag(), tag(&[("duration", Tag::Int(0))]));
        for value in [SwingAnimation::DEFAULT, stab_default_duration, whack_zero] {
            assert_eq!(SwingAnimation::decode(&value.to_tag()), Some(value));
        }
        // A negative duration the decoder rejects is dropped to
        // the default, never emitted as an undecodable tag.
        let corrupt = SwingAnimation {
            kind: SwingAnimationType::None,
            duration: -1,
        };
        assert_eq!(
            SwingAnimation::decode(&corrupt.to_tag()),
            Some(SwingAnimation {
                kind: SwingAnimationType::None,
                duration: SwingAnimation::DEFAULT.duration,
            })
        );
    }

    #[test]
    fn malformed_present_fields_fail() {
        for bad in [
            tag(&[("type", Tag::String("poke".into()))]),
            tag(&[("type", Tag::Int(1))]),
            tag(&[("duration", Tag::Int(-1))]),
            tag(&[("duration", Tag::String("6".into()))]),
            Tag::String("whack".into()),
        ] {
            assert_eq!(SwingAnimation::decode(&bad), None, "{bad:?}");
            assert!(!SwingAnimation::equal(&bad, &bad), "{bad:?}");
        }
    }

    #[test]
    fn equality_is_decoded_not_stored() {
        // Defaults and Java numeric conversion: short 6 == int 6,
        // float 6.9 truncates to 6; unknown fields are ignored.
        assert!(SwingAnimation::equal(
            &tag(&[]),
            &tag(&[
                ("type", Tag::String("whack".into())),
                ("duration", Tag::Short(6)),
                ("unknown", Tag::Byte(1)),
            ]),
        ));
        assert!(SwingAnimation::equal(
            &tag(&[("duration", Tag::Float(6.9f32.to_bits()))]),
            &SwingAnimation::DEFAULT.to_tag(),
        ));
        assert!(!SwingAnimation::equal(
            &tag(&[("type", Tag::String("none".into()))]),
            &tag(&[]),
        ));
    }
}
