//! `TooltipDisplay.CODEC`: numeric booleans and a reference-identity component set.
//! Production caller (crate-internal): `item_data::ingredient_components::
//! tooltip_display_equal` (`parse`/`equal`/`is_ominous`) via
//! `component_equal`. horizon-command's Java codec arm is `#[cfg(test)]`
//! only (`parse`/`components`/`hide_tooltip`, via `test-support`); no
//! `src/` caller (Bedrock tooltips are client-rendered from stack NBT).
//! `shows`/`name_visible`/`to_tag` have no non-test caller and are
//! test-only below; the encode duplicate hand-built in horizon-command's
//! test codec arm is integrator-owned, not deleted here.
use super::resolvable::{Identifier, identifier, identifier_units};
use horizon_core::nbt::Tag;

/// Borrowed decoded fields; registry lookup happens only while compiling a payload.
#[derive(Clone, Copy, Debug)]
pub struct TooltipDisplay<'a> {
    pub hide_tooltip: bool,
    hidden: &'a [Tag],
}

impl<'a> TooltipDisplay<'a> {
    /// `NbtOps.getBooleanValue` uses doubleValue != 0, not byte/int conversion.
    pub fn parse(value: &'a Tag) -> Option<Self> {
        let Tag::Compound(_) = value else {
            return None;
        };
        let hide_tooltip = match value.get("hide_tooltip") {
            None | Some(Tag::End) => false,
            Some(Tag::Byte(v)) => *v != 0,
            Some(Tag::Short(v)) => *v != 0,
            Some(Tag::Int(v)) => *v != 0,
            Some(Tag::Long(v)) => *v != 0,
            Some(Tag::Float(v)) => f32::from_bits(*v) != 0.0,
            Some(Tag::Double(v)) => f64::from_bits(*v) != 0.0,
            _ => return None,
        };
        // NbtOps accepts all CollectionTags. Numeric arrays can only decode as an
        // empty component list, since each nonempty element must be a string key.
        let hidden = match value.get("hidden_components") {
            None | Some(Tag::End) => &[][..],
            Some(Tag::List(values)) => values.as_slice(),
            Some(Tag::ByteArray(values)) if values.is_empty() => &[],
            Some(Tag::IntArray(values)) if values.is_empty() => &[],
            Some(Tag::LongArray(values)) if values.is_empty() => &[],
            _ => return None,
        };
        if !hidden.iter().all(|value| identifier(value).is_some()) {
            return None;
        }
        Some(Self {
            hide_tooltip,
            hidden,
        })
    }

    pub fn components(self) -> impl Iterator<Item = Identifier<'a>> {
        self.hidden
            .iter()
            .map(|value| identifier(value).expect("decoded component key"))
    }

    /// Test-only (no production caller). `TooltipDisplay.shows`: `hide_tooltip` suppresses every
    /// component's tooltip lines; otherwise only the hidden set does.
    /// Component identity is the parsed identifier, so a bare
    /// `banner_patterns` entry hides `minecraft:banner_patterns`.
    #[cfg(test)]
    fn shows(self, component: &str) -> bool {
        !self.hide_tooltip && !self.components().any(|id| id.matches_str(component))
    }

    /// `ItemStack.getTooltipLines`: `hide_tooltip` suppresses even the
    /// name line, unless the tooltip flag is creative.
    #[cfg(test)]
    fn name_visible(self, creative: bool) -> bool {
        creative || !self.hide_tooltip
    }

    /// Canonical persistent form (`TooltipDisplay.CODEC` encode): both
    /// fields are `optionalFieldOf(name, default)` (`false` / empty
    /// set), so a default-valued field is omitted on encode, exactly
    /// as `SwingAnimation::to_tag` omits its defaults; hidden ids are
    /// canonicalised to their namespaced key and deduplicated as a
    /// Java set, first occurrence keeping its position. Writing the
    /// defaults explicitly made the encoded tag unequal to the
    /// vanilla-encoded form it stands for (e.g. the ominous banner's
    /// `{hidden_components:["minecraft:banner_patterns"]}`, with no
    /// `hide_tooltip`), so exact-NBT comparisons downstream saw a
    /// spurious difference. Test-only: no production caller yet
    /// (horizon-command's test codec hand-builds this tag after
    /// registry-checking [`Self::components`]; wiring it to this
    /// encode is integrator-owned).
    #[cfg(test)]
    fn to_tag(self) -> Tag {
        let mut hidden: Vec<Tag> = Vec::new();
        for id in self.components() {
            let tag = id.to_tag();
            if !hidden.contains(&tag) {
                hidden.push(tag);
            }
        }
        let mut fields = Vec::new();
        if self.hide_tooltip {
            fields.push(("hide_tooltip", Tag::Byte(1)));
        }
        if !hidden.is_empty() {
            fields.push(("hidden_components", Tag::List(hidden)));
        }
        Tag::compound(fields)
    }

    /// Java Set equality ignores insertion order and repeated references.
    pub(crate) fn equal(self, other: Self) -> bool {
        self.hide_tooltip == other.hide_tooltip
            && self
                .components()
                .all(|id| other.components().any(|other| id == other))
            && other
                .components()
                .all(|id| self.components().any(|other| id == other))
    }

    /// `Raid.getBannerComponentPatch`: the implicit ominous-banner value.
    pub(crate) fn is_ominous(self) -> bool {
        const BANNER: &[u16] = &[
            b'b' as u16,
            b'a' as u16,
            b'n' as u16,
            b'n' as u16,
            b'e' as u16,
            b'r' as u16,
            b'_' as u16,
            b'p' as u16,
            b'a' as u16,
            b't' as u16,
            b't' as u16,
            b'e' as u16,
            b'r' as u16,
            b'n' as u16,
            b's' as u16,
        ];
        let banner = identifier_units(BANNER).expect("literal component key");
        !self.hide_tooltip && !self.hidden.is_empty() && self.components().all(|id| id == banner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(hide: Tag, hidden: &[&str]) -> Tag {
        Tag::compound([
            ("hide_tooltip", hide),
            (
                "hidden_components",
                Tag::List(
                    hidden
                        .iter()
                        .map(|id| Tag::String((*id).into()))
                        .collect(),
                ),
            ),
        ])
    }

    #[test]
    fn shows_and_name_visible_follow_hide_tooltip_and_hidden_set() {
        let tag = display(Tag::Byte(0), &["lore", "minecraft:enchantments"]);
        let shown = TooltipDisplay::parse(&tag).unwrap();
        assert!(shown.name_visible(false));
        assert!(!shown.shows("minecraft:lore"));
        assert!(!shown.shows("enchantments"));
        assert!(shown.shows("minecraft:attribute_modifiers"));

        // Numeric boolean: any nonzero double hides, creative still names.
        let tag = display(Tag::Double(0.5f64.to_bits()), &[]);
        let hidden = TooltipDisplay::parse(&tag).unwrap();
        assert!(!hidden.name_visible(false));
        assert!(hidden.name_visible(true));
        assert!(!hidden.shows("minecraft:lore"));
    }

    #[test]
    fn to_tag_canonicalises_and_deduplicates_hidden_ids() {
        let tag = display(
            Tag::Int(2),
            &["lore", "minecraft:lore", "mod:thing", "mod:thing"],
        );
        assert_eq!(
            TooltipDisplay::parse(&tag).unwrap().to_tag(),
            Tag::compound([
                ("hide_tooltip", Tag::Byte(1)),
                (
                    "hidden_components",
                    Tag::List(vec![
                        Tag::String("minecraft:lore".into()),
                        Tag::String("mod:thing".into()),
                    ]),
                ),
            ])
        );
    }

    #[test]
    fn to_tag_omits_optional_field_defaults() {
        // `optionalFieldOf(name, default)` omits default-valued fields
        // on encode: the all-default value is `{}`, a lone non-default
        // field stands alone, and every encoded form re-parses equal
        // to the value it came from.
        for (tag, expected) in [
            (Tag::compound([]), Tag::compound([])),
            (display(Tag::Byte(0), &[]), Tag::compound([])),
            (
                display(Tag::Byte(1), &[]),
                Tag::compound([("hide_tooltip", Tag::Byte(1))]),
            ),
            (
                display(Tag::Byte(0), &["banner_patterns"]),
                Tag::compound([(
                    "hidden_components",
                    Tag::List(vec![Tag::String("minecraft:banner_patterns".into())]),
                )]),
            ),
        ] {
            let parsed = TooltipDisplay::parse(&tag).unwrap();
            let encoded = parsed.to_tag();
            assert_eq!(encoded, expected, "{tag:?}");
            assert!(TooltipDisplay::parse(&encoded).unwrap().equal(parsed));
        }
    }

    #[test]
    fn equal_and_is_ominous_use_set_identity() {
        let a = display(Tag::Byte(0), &["banner_patterns", "minecraft:banner_patterns"]);
        let b = display(Tag::Float(0.0f32.to_bits()), &["minecraft:banner_patterns"]);
        let (a, b) = (
            TooltipDisplay::parse(&a).unwrap(),
            TooltipDisplay::parse(&b).unwrap(),
        );
        assert!(a.equal(b) && b.equal(a));
        assert!(a.is_ominous() && b.is_ominous());
        let tag = display(Tag::Byte(1), &["minecraft:banner_patterns"]);
        assert!(!TooltipDisplay::parse(&tag).unwrap().is_ominous());
    }
}
