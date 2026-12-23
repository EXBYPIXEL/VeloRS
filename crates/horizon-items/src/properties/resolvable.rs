//! Persistent scalar codecs for component values backed by context number providers.
//! Crate-internal only (`pub(crate)` module in `properties.rs`; every
//! item below is `pub(crate)` or narrower, compile-enforced).
//! Production callers inside this crate: `item_data::cooking_fuel`
//! (`int`/`float`/`to_tag`, decoded via horizon-command's Java item
//! codec, itself not driven by a Bedrock dispatcher),
//! `item_data::brewing_fuel` (same), `item_data::ingredient_components`
//! (compostable layers), `item_data::component_values` and
//! `properties::tooltip_display`/`pet_variants` (`identifier` family),
//! and `properties::attack_range` (`float`), whose
//! `AttackRange::from_stack_nbt` is the one slice reaching `src/`
//! (`src/player.rs` held-item range). The former `src/` duplicates
//! are deleted: `src/crafting.rs::fuel_ticks` delegates whole to
//! `cooking_fuel::bedrock_fuel` and `src/items.rs::compost_chance`
//! to `ingredient_components::bedrock_compost_chance` (tables, not
//! these codecs). `Int::resolve` / `Float::resolve` carry Horizon's
//! `ResolvableInt.resolve` / `ResolvableFloat.resolve` semantics
//! harmonized to Bedrock (borrowed UTF-8 provider-key snapshot,
//! matched allocation-free via `Identifier::matches_str`, missing
//! provider fails closed with `None`), but no production caller
//! exists yet -- Bedrock has no number-provider registry to resolve
//! references against -- so both are `#[cfg(test)]` until an
//! integrator wires a real provider source. Not phone-proven;
//! claims no PASS.
use super::{component_float, component_int};
use horizon_core::nbt::{JavaString, Tag};

/// A validated resource key, borrowing its UTF-16 namespace and path.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Identifier<'a> {
    namespace: Option<&'a [u16]>,
    path: &'a [u16],
}

impl PartialEq for Identifier<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && match (self.namespace, other.namespace) {
                (None, None) => true,
                (Some(a), Some(b)) => a == b,
                (None, Some(namespace)) | (Some(namespace), None) => {
                    namespace
                        .iter()
                        .copied()
                        .eq(horizon_core::identifier::Identifier::DEFAULT_NAMESPACE.encode_utf16())
                }
            }
    }
}
impl Eq for Identifier<'_> {}

impl Identifier<'_> {
    /// Canonical UTF-16 length without allocating the encoded identifier.
    fn utf16_len(&self) -> usize {
        self.namespace.map_or(
            horizon_core::identifier::Identifier::DEFAULT_NAMESPACE.len(),
            <[u16]>::len,
        ) + 1
            + self.path.len()
    }

    /// Encode the canonical key once while loading, not while matching a stack.
    pub(crate) fn to_tag(self) -> Tag {
        let mut value = Vec::with_capacity(self.utf16_len());
        if let Some(namespace) = self.namespace {
            value.extend_from_slice(namespace);
        } else {
            value.extend(
                horizon_core::identifier::Identifier::DEFAULT_NAMESPACE.encode_utf16(),
            );
        }
        value.push(u16::from(b':'));
        value.extend_from_slice(self.path);
        Tag::String(JavaString(value))
    }

    /// Compare a snapshot's UTF-8 key without allocating a canonical tag or UTF-16 buffer.
    pub(crate) fn matches_str(&self, value: &str) -> bool {
        let default = horizon_core::identifier::Identifier::DEFAULT_NAMESPACE;
        // Mirror the owner's `parse` split (`validated_utf16_parts`):
        // split at `:` only when something follows it. A trailing `:`
        // (`:`, `minecraft:`, `mod:`) is no empty path -- the whole
        // text is the path, and `:` is no path character, so it can
        // never equal a validated identifier, empty-path one included.
        let (namespace, path) = match value.split_once(':') {
            Some((namespace, path)) if !path.is_empty() => (
                if namespace.is_empty() {
                    default
                } else {
                    namespace
                },
                path,
            ),
            _ => (default, value),
        };
        self.path.iter().copied().eq(path.encode_utf16())
            && match self.namespace {
                Some(units) => units.iter().copied().eq(namespace.encode_utf16()),
                None => namespace == default,
            }
    }
}

/// `Identifier.CODEC`, without a resource lookup or a lossy string conversion.
pub(crate) fn identifier(value: &Tag) -> Option<Identifier<'_>> {
    let Tag::String(value) = value else {
        return None;
    };
    identifier_units(&value.0)
}

/// `Identifier.CODEC` for a borrowed UTF-16 slice, including a tag-key
/// suffix: horizon-core's `Identifier` owner validates/splits the units
/// (empty path only from the empty string; a trailing `:` and `..:x`
/// refused), this only borrows the parts.
pub(crate) fn identifier_units(value: &[u16]) -> Option<Identifier<'_>> {
    let (namespace, path) =
        horizon_core::identifier::Identifier::validated_utf16_parts(value)?;
    Some(Identifier { namespace, path })
}

/// `ResolvableInt`: an integer constant or an unresolved context-provider key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Int<'a> {
    Constant(i32),
    Reference(Identifier<'a>),
}
impl Int<'_> {
    /// Canonical persistent representation, allocated only at load time.
    pub(crate) fn to_tag(self) -> Tag {
        match self {
            Self::Constant(value) => Tag::Int(value),
            Self::Reference(key) => key.to_tag(),
        }
    }

    /// `ResolvableInt.resolve`: a constant resolves to itself, a
    /// reference to the context provider registered under its key.
    /// First matching provider wins; no match is `None` (fail
    /// closed, never a fabricated zero).
    #[cfg(test)]
    pub(crate) fn resolve<'k>(self, providers: impl IntoIterator<Item = (&'k str, i32)>) -> Option<i32> {
        match self {
            Self::Constant(value) => Some(value),
            Self::Reference(key) => providers
                .into_iter()
                .find(|(name, _)| key.matches_str(name))
                .map(|(_, value)| value),
        }
    }
}

/// `ResolvableInt.CODEC`: Java boxed-number conversion, then a resource key.
pub(crate) fn int(value: &Tag) -> Option<Int<'_>> {
    if let Some(value) = component_int(value) {
        Some(Int::Constant(value))
    } else {
        identifier(value).map(Int::Reference)
    }
}

/// `ResolvableFloat`: boxed-float equality canonicalizes NaNs but preserves signed zero.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Float<'a> {
    Constant(f32),
    Reference(Identifier<'a>),
}
impl PartialEq for Float<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Constant(a), Self::Constant(b)) => {
                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
            }
            (Self::Reference(a), Self::Reference(b)) => a == b,
            _ => false,
        }
    }
}
impl Eq for Float<'_> {}
impl Float<'_> {
    /// Canonical persistent representation, allocated only at load time.
    pub(crate) fn to_tag(self) -> Tag {
        match self {
            Self::Constant(value) => Tag::Float(value.to_bits()),
            Self::Reference(key) => key.to_tag(),
        }
    }

    /// `ResolvableFloat.resolve`: as `Int::resolve`, preserving the
    /// provider's exact bits (signed zero and NaN payloads included).
    #[cfg(test)]
    pub(crate) fn resolve<'k>(self, providers: impl IntoIterator<Item = (&'k str, f32)>) -> Option<f32> {
        match self {
            Self::Constant(value) => Some(value),
            Self::Reference(key) => providers
                .into_iter()
                .find(|(name, _)| key.matches_str(name))
                .map(|(_, value)| value),
        }
    }
}

/// `ResolvableFloat.CODEC`: unrestricted numeric f32 or an unresolved resource key.
pub(crate) fn float(value: &Tag) -> Option<Float<'_>> {
    if let Some(value) = component_float(value) {
        Some(Float::Constant(value))
    } else {
        identifier(value).map(Float::Reference)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_snapshot_keys_without_allocating() {
        let key = Tag::String("stone".into());
        let key = identifier(&key).unwrap();
        assert!(key.matches_str("minecraft:stone"));
        assert!(key.matches_str(":stone"));
        assert!(!key.matches_str("mod:stone"));
        assert!(!key.matches_str("minecraft:stone_extra"));
        for (raw, snapshot) in [("mod:path", "mod:path"), ("", "")] {
            let raw = Tag::String(raw.into());
            assert!(identifier(&raw).unwrap().matches_str(snapshot));
        }
        // A trailing `:` is refused by the owner's `parse` split, so
        // neither decoding nor snapshot matching may treat it as an
        // empty path (the empty string alone decodes to one).
        for trailing in [":", "minecraft:", "mod:"] {
            let raw = Tag::String(trailing.into());
            assert!(identifier(&raw).is_none(), "{trailing}");
            let empty = Tag::String("".into());
            assert!(!identifier(&empty).unwrap().matches_str(trailing));
        }
        let raw = Tag::String("stone".into());
        let id = identifier(&raw).unwrap();
        assert!(!id.matches_str("minecraft:stone:extra"));
        assert!(!id.matches_str("minecraft:stöne"));
    }

    #[test]
    fn identifier_utf16_lengths_match_canonical_keys() {
        for (raw, canonical, length) in [
            ("stone", "minecraft:stone", 15),
            ("provider", "minecraft:provider", 18),
            ("", "minecraft:", 10),
            ("a:b", "a:b", 3),
        ] {
            let raw = Tag::String(raw.into());
            let key = identifier(&raw).unwrap();
            assert_eq!(key.utf16_len(), length);
            assert_eq!(key.to_tag(), Tag::String(canonical.into()));
        }
    }

    #[test]
    fn number_and_provider_codecs_preserve_java_equality_and_identifier_rules() {
        assert_eq!(
            int(&Tag::Long(4_294_967_297)).unwrap().to_tag(),
            Tag::Int(1)
        );
        assert_eq!(
            int(&Tag::Double(f64::NAN.to_bits())).unwrap().to_tag(),
            Tag::Int(0)
        );
        assert_eq!(
            int(&Tag::String("provider/path".into())).unwrap().to_tag(),
            Tag::String("minecraft:provider/path".into())
        );
        for (a, b) in [
            ("provider", "minecraft:provider"),
            (":provider", "minecraft:provider"),
        ] {
            let a = Tag::String(a.into());
            let b = Tag::String(b.into());
            assert_eq!(int(&a).unwrap(), int(&b).unwrap());
            assert_eq!(float(&a).unwrap(), float(&b).unwrap());
        }
        let prefixed = [
            u16::from(b'#'),
            u16::from(b'a'),
            u16::from(b':'),
            u16::from(b'b'),
        ];
        let value = Tag::String("a:b".into());
        assert_eq!(identifier_units(&prefixed[1..]), identifier(&value));
        assert!(identifier_units(&[0xd800]).is_none());
        let zero = Tag::Float(0.0_f32.to_bits());
        let negative_zero = Tag::Double((-0.0_f64).to_bits());
        assert_ne!(float(&zero).unwrap(), float(&negative_zero).unwrap());
        let nan = Tag::Float(f32::NAN.to_bits());
        let other_nan = Tag::Double(0x7ff8_0000_0000_0001);
        assert_eq!(float(&nan).unwrap(), float(&other_nan).unwrap());
        assert_eq!(
            float(&Tag::Double(f64::INFINITY.to_bits()))
                .unwrap()
                .to_tag(),
            Tag::Float(f32::INFINITY.to_bits())
        );
        for value in [
            Tag::String("UPPER:path".into()),
            Tag::String(":".into()),
            Tag::String("minecraft:".into()),
            Tag::String("..:path".into()),
            Tag::String("x:bad:path".into()),
            Tag::String(JavaString(vec![0xd800])),
            Tag::Compound(Default::default()),
            Tag::List(Vec::new()),
        ] {
            assert!(int(&value).is_none(), "{value:?}");
            assert!(float(&value).is_none(), "{value:?}");
        }
    }

    #[test]
    fn resolve_reads_constants_and_context_providers() {
        // Constants ignore the provider snapshot entirely.
        assert_eq!(int(&Tag::Int(7)).unwrap().resolve([]), Some(7));
        assert_eq!(
            float(&Tag::Float((-0.0_f32).to_bits()))
                .unwrap()
                .resolve([])
                .map(f32::to_bits),
            Some(0x8000_0000)
        );
        // A bare reference matches every canonical spelling of its key,
        // first match wins, and a foreign namespace never matches.
        let key = Tag::String("fuel/burn".into());
        let reference = int(&key).unwrap();
        for snapshot in [
            [("fuel/burn", 200)],
            [(":fuel/burn", 200)],
            [("minecraft:fuel/burn", 200)],
            [("mod:fuel/burn", 1), ("minecraft:fuel/burn", 200)],
            [("minecraft:fuel/burn", 200), ("fuel/burn", 1)],
        ] {
            assert_eq!(reference.resolve(snapshot), Some(200));
        }
        // Missing providers fail closed instead of inventing a value.
        assert_eq!(reference.resolve([]), None);
        assert_eq!(reference.resolve([("mod:fuel/burn", 200)]), None);
        assert_eq!(reference.resolve([("minecraft:fuel/burn_extra", 200)]), None);
        // Float providers keep their exact bits through resolution.
        let key = Tag::String("mod:speed".into());
        let reference = float(&key).unwrap();
        assert_eq!(
            reference
                .resolve([("minecraft:speed", 1.0), ("mod:speed", -0.0)])
                .map(f32::to_bits),
            Some(0x8000_0000)
        );
        assert_eq!(reference.resolve([("speed", 1.0)]), None);
    }
}
