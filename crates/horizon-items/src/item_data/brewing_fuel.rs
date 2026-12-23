//! `BrewingFuel` component: persistent codec plus Bedrock gameplay resolution.
//!
//! Horizon copy: `BrewingFuel.CODEC` is a record of two required,
//! unconstrained resolvable fields — `uses` (`ResolvableInt`) and
//! `speed_multiplier` (`ResolvableFloat`) — unknown fields ignored,
//! resource keys kept unresolved in the persistent form. Bedrock
//! harmonization: Bedrock 1.21.50 has no brewing-fuel component on the
//! wire; the only vanilla fuel is blaze powder, loading 20 brews at
//! speed 1.0 (400-tick brew), so [`bedrock_fuel`] is the single owner
//! of that table and the brewing-stand tick/slot/hopper gates in
//! `src/containers.rs` resolve through it instead of restating the
//! item name, the 20-use counter, or the 400-tick timer.
use crate::properties::resolvable::{self, Float, Int};
use horizon_core::nbt::Tag;

fn read(tag: &Tag) -> Option<(Int<'_>, Float<'_>)> {
    let Tag::Compound(fields) = tag else {
        return None;
    };
    let field = |name: &str| {
        fields
            .iter()
            .find(|(key, _)| key.0.iter().copied().eq(name.encode_utf16()))
            .map(|(_, value)| value)
    };
    Some((
        resolvable::int(field("uses")?)?,
        resolvable::float(field("speed_multiplier")?)?,
    ))
}

/// `BrewingFuel.CODEC`: both fields are required, unconstrained, and unknown fields are ignored.
/// Allocates only when preparing the persistent decoded value, never for candidate matching.
pub fn decode(tag: &Tag) -> Result<Tag, String> {
    let (uses, speed) = read(tag)
        .ok_or("Expected brewing fuel uses and speed_multiplier numbers or resource keys")?;
    Ok(Tag::compound([
        ("uses", uses.to_tag()),
        ("speed_multiplier", speed.to_tag()),
    ]))
}

/// Borrow the complete decoded value; two malformed candidates never compare equal.
pub(super) fn equal(a: Option<&Tag>, b: Option<&Tag>) -> bool {
    match (a.and_then(read), b.and_then(read)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// A brewing fuel with both resolvable fields resolved to constants,
/// ready for the stand tick. Resource-key references have no Bedrock
/// provider registry to resolve against, so they stay unresolved
/// (`None`) rather than being guessed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    /// Brews one item loads into the stand's fuel counter.
    pub uses: i32,
    /// Brew-speed multiplier; 1.0 is the vanilla 400-tick brew.
    pub speed_multiplier: f32,
}

impl Resolved {
    /// Ticks one brew takes at this speed: the vanilla 400-tick brew
    /// divided by the multiplier, rounded up so a faster fuel never
    /// finishes in zero ticks. `None` for a non-positive or
    /// non-finite multiplier, which cannot drive a timer.
    pub fn brew_ticks(self) -> Option<u32> {
        if !self.speed_multiplier.is_finite() || self.speed_multiplier <= 0.0 {
            return None;
        }
        let ticks = (400.0 / self.speed_multiplier).ceil();
        if ticks >= u32::MAX as f32 {
            Some(u32::MAX)
        } else {
            Some((ticks as u32).max(1))
        }
    }
}

/// Resolve a decoded/persistent component tag to constants; `None`
/// when malformed or either field is an unresolved resource key.
pub fn resolve(tag: &Tag) -> Option<Resolved> {
    match read(tag)? {
        (Int::Constant(uses), Float::Constant(speed_multiplier)) => Some(Resolved {
            uses,
            speed_multiplier,
        }),
        _ => None,
    }
}

/// Bedrock vanilla brewing fuel by item id: blaze powder only, 20
/// uses at speed 1.0. Bare and `minecraft:`-namespaced ids resolve;
/// a foreign namespace is a different item and never fuel (the same
/// guard `crafting::fuel_ticks` applies to furnace fuel).
pub fn bedrock_fuel(item: &str) -> Option<Resolved> {
    // Exactly the bare and `minecraft:`-namespaced spellings; matching
    // them directly avoids rescanning `item` for a prefix/colon guard.
    match item {
        "blaze_powder" | "minecraft:blaze_powder" => Some(Resolved {
            uses: 20,
            speed_multiplier: 1.0,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::JavaString;

    fn fuel(uses: Tag, speed: Tag) -> Tag {
        Tag::compound([("uses", uses), ("speed_multiplier", speed)])
    }

    #[test]
    fn codec_requires_both_fields_and_ignores_unknowns() {
        for value in [
            Tag::Int(20),
            Tag::compound([("uses", Tag::Int(20))]),
            Tag::compound([("speed_multiplier", Tag::Int(1))]),
            fuel(Tag::List(vec![]), Tag::Int(1)),
            fuel(Tag::Int(20), Tag::String("BAD".into())),
            fuel(Tag::String("..:bad".into()), Tag::Int(1)),
            fuel(Tag::String(JavaString(vec![0xd800])), Tag::Int(1)),
        ] {
            assert!(decode(&value).is_err(), "{value:?}");
            assert_eq!(resolve(&value), None, "{value:?}");
        }
        let value = Tag::compound([
            ("uses", Tag::Short(20)),
            ("speed_multiplier", Tag::Double(1.0_f64.to_bits())),
            ("ignored", Tag::Int(99)),
        ]);
        assert_eq!(
            decode(&value).unwrap(),
            fuel(Tag::Int(20), Tag::Float(0x3f80_0000))
        );
        assert_eq!(
            decode(&fuel(
                Tag::String(":fuel/uses".into()),
                Tag::String("speed".into())
            ))
            .unwrap(),
            fuel(
                Tag::String("minecraft:fuel/uses".into()),
                Tag::String("minecraft:speed".into())
            )
        );
    }

    #[test]
    fn resolve_only_constants_and_equal_never_matches_malformed() {
        assert_eq!(
            resolve(&fuel(Tag::Int(20), Tag::Float(0x3f80_0000))),
            Some(Resolved {
                uses: 20,
                speed_multiplier: 1.0
            })
        );
        // Resource keys persist through the codec but do not resolve.
        assert_eq!(
            resolve(&fuel(Tag::String("uses".into()), Tag::Int(1))),
            None
        );
        assert_eq!(
            resolve(&fuel(Tag::Int(20), Tag::String("speed".into()))),
            None
        );
        let good = fuel(Tag::Long(20), Tag::Double(1.0_f64.to_bits()));
        assert!(equal(
            Some(&good),
            Some(&fuel(Tag::Int(20), Tag::Float(0x3f80_0000)))
        ));
        assert!(!equal(Some(&Tag::Int(20)), Some(&Tag::Int(20))));
        assert!(!equal(None, None));
    }

    #[test]
    fn bedrock_fuel_is_blaze_powder_only() {
        let expected = Some(Resolved {
            uses: 20,
            speed_multiplier: 1.0,
        });
        assert_eq!(bedrock_fuel("blaze_powder"), expected);
        assert_eq!(bedrock_fuel("minecraft:blaze_powder"), expected);
        for item in [
            "other:blaze_powder",
            "minecraft:blaze_rod",
            "minecraft:coal",
            "",
            "minecraft:",
            // Near-miss spellings must not slip through the exact match.
            "minecraft:minecraft:blaze_powder",
            ":blaze_powder",
            "minecraft:blaze_powder:extra",
            "Minecraft:blaze_powder",
            "blaze_powder ",
            " blaze_powder",
        ] {
            assert_eq!(bedrock_fuel(item), None, "{item}");
        }
        assert_eq!(expected.unwrap().brew_ticks(), Some(400));
    }

    #[test]
    fn brew_ticks_scales_and_rejects_unusable_speeds() {
        let at = |speed_multiplier| {
            Resolved {
                uses: 1,
                speed_multiplier,
            }
            .brew_ticks()
        };
        assert_eq!(at(2.0), Some(200));
        assert_eq!(at(0.5), Some(800));
        assert_eq!(at(3.0), Some(134)); // ceil(400/3)
        assert_eq!(at(1.0e9), Some(1));
        // A vanishingly slow fuel saturates instead of wrapping to a
        // short (or zero) timer.
        assert_eq!(at(1.0e-30), Some(u32::MAX));
        assert_eq!(at(f32::MIN_POSITIVE), Some(u32::MAX));
        for speed in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(at(speed), None, "{speed}");
        }
    }
}
