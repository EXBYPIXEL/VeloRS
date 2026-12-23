//! Persistent registry holders used by animal item components.
//!
//! Horizon copy, harmonized to Bedrock: `DataComponents.CAT_VARIANT`,
//! `CAT_SOUND_VARIANT`, `CHICKEN_VARIANT`, `WOLF_VARIANT` and
//! `WOLF_SOUND_VARIANT` are each a `RegistryFixedCodec` over their
//! own registry, so the stored value is one normalized registry key
//! string, never an inline record, a `#tag`, or an ordinal. This
//! module is the single owner of that component -> registry table,
//! of the decode, and of decoded-value equality; callers must not
//! re-list the five components or re-compare the raw tags. The
//! re-listings still in the tree are duplicates for the integrator
//! to delete in the wiring change: horizon-command's cfg(test)
//! `DECODED_COMPONENTS` head (`crates/horizon-command/src/item.rs`
//! :71-76), the cfg(test) equality arm in
//! `item_data::ingredient_components::component_equal`
//! (`ingredient_components.rs:71-90`), and the production
//! namespacing arm in `item_nbt::canonicalize_identifier_component`
//! (`item_nbt.rs:186-188`, which also lists
//! `minecraft:chicken/sound_variant`, not one of these five).
//!
//! Bedrock status (honest, not live, no production caller): the
//! only callers today are two cfg(test) arms in horizon-command's
//! Java item parser (`crates/horizon-command/src/item.rs:214-215`
//! and `:331-332`, calling `registry` + `decode`); the module is
//! `pub` only under test/`test-support` and `pub(crate)` in
//! production (`properties.rs:57-59`), and nothing in `src/` or
//! any production crate path calls it. `COMPONENTS`,
//! `decode_component` and `equal` have no caller outside this
//! file's own tests, so they are demoted (private / cfg(test))
//! rather than kept as unused `pub` surface. There
//! is no genuine Bedrock seam to wire yet: Bedrock 1.21.50 item
//! components JSON (`bedrock_item_components_nbt`, the live
//! `/give` + `/replaceitem` path) defines only `item_lock`,
//! `keep_on_death`, `can_place_on` and `can_destroy` -- it has no
//! cat/wolf/chicken variant component and no
//! `cat_variant`/`wolf_variant`/`chicken_variant` (or sound
//! variant) registry snapshot in `src/` to resolve against, and
//! stamping an invented Java component into Bedrock stack NBT
//! would be fabrication, not harmonization. Fully-live therefore
//! waits on the integrator supplying a production registry
//! snapshot plus a Bedrock consumer (spawn-egg/bucket variant
//! application); until then this claims no PASS and is not
//! phone-proven.
#[cfg(any(test, feature = "test-support"))]
use super::resolvable::identifier;
#[cfg(any(test, feature = "test-support"))]
use horizon_client_core::registries::Registries;
#[cfg(any(test, feature = "test-support"))]
use horizon_core::nbt::Tag;

/// The five animal-variant components and the registry each one's
/// `RegistryFixedCodec` resolves in (`DataComponents` registration
/// order). Single source for `registry`, `decode_component` and
/// `equal`; no caller re-lists these pairs. Gated with its only
/// consumers (below) so production carries no dead table.
#[cfg(any(test, feature = "test-support"))]
const COMPONENTS: [(&str, &str); 5] = [
    ("minecraft:cat/sound_variant", "minecraft:cat_sound_variant"),
    ("minecraft:cat/variant", "minecraft:cat_variant"),
    ("minecraft:chicken/variant", "minecraft:chicken_variant"),
    (
        "minecraft:wolf/sound_variant",
        "minecraft:wolf_sound_variant",
    ),
    ("minecraft:wolf/variant", "minecraft:wolf_variant"),
];

/// `DataComponents`: these codecs use registry references, never inline records.
/// `pub` only for horizon-command's cfg(test) arms (via
/// `test-support`); gated out of production, where it has no caller.
#[cfg(any(test, feature = "test-support"))]
pub fn registry(component: &str) -> Option<&'static str> {
    COMPONENTS
        .iter()
        .find(|(id, _)| *id == component)
        .map(|(_, registry)| *registry)
}

/// Decode one animal-variant component value, or `None` when
/// `component` is not one of the five (the caller then falls
/// through to its other codecs). This is the entry point a
/// production caller wires: it owns the table lookup so the
/// caller neither re-lists the components nor pairs them with
/// registries itself. No such caller exists yet (the cfg(test)
/// horizon-command arms call `registry` + `decode` directly), so
/// this stays cfg(test) until the integrator wires it.
#[cfg(test)]
fn decode_component(
    component: &str,
    value: &Tag,
    registries: &Registries,
) -> Option<Result<Tag, String>> {
    registry(component).map(|registry| decode(registry, value, registries))
}

/// `RegistryFixedCodec.decode`: resolve an `Identifier.CODEC` key in the caller's snapshot.
/// The normalized key is retained once at the component write/load boundary.
/// Same cfg gate as `registry`: cfg(test) caller only, no production caller.
#[cfg(any(test, feature = "test-support"))]
pub fn decode(registry: &str, value: &Tag, registries: &Registries) -> Result<Tag, String> {
    let entries = registries
        .by_registry
        .get(registry)
        .ok_or_else(|| format!("Can't access registry {registry}"))?;
    let Tag::String(raw) = value else {
        return Err("Not a string".into());
    };
    let parsed = identifier(value)
        .ok_or_else(|| format!("Not a valid resource location: {}", raw.to_string_lossy()))?;
    let key = parsed.to_tag();
    let Tag::String(canonical) = &key else {
        unreachable!("identifier encodes a string")
    };
    // Membership is by parsed identifier, not by spelling: a
    // snapshot entry stored bare (`classic`) or with an empty
    // namespace (`:classic`) is the same registered element as
    // `minecraft:classic`, exactly as those input spellings are.
    // Comparing the canonical tag against the raw snapshot strings
    // made such entries unreachable.
    if !entries.ids.iter().any(|id| parsed.matches_str(id)) {
        return Err(format!(
            "Failed to get element {} from registry {registry}",
            canonical.to_string_lossy()
        ));
    }
    Ok(key)
}

/// Decoded-value equality for one of the five components, as the
/// shared component codecs compare holders: the parsed
/// `Identifier`, so `tabby`, `:tabby` and `minecraft:tabby` are
/// one holder while an invalid spelling equals nothing. Absent
/// on both sides is equal; absent on one side is not. Returns
/// `None` when `component` is not an animal-variant component,
/// so a caller dispatching over component ids falls through
/// instead of re-listing the five. No caller exists yet (the
/// cfg(test) duplicate is `component_equal`'s arm above), so
/// this stays cfg(test) until the integrator wires it.
#[cfg(test)]
fn equal(component: &str, a: Option<&Tag>, b: Option<&Tag>) -> Option<bool> {
    registry(component)?;
    Some(match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => match (identifier(a), identifier(b)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::{COMPONENTS, decode_component, equal, registry};
    use horizon_client_core::registries::{Registries, RegistryIds};
    use horizon_core::nbt::Tag;

    fn snapshot() -> Registries {
        let mut registries = Registries::default();
        for (_, registry) in COMPONENTS {
            registries.by_registry.insert(
                registry.into(),
                RegistryIds {
                    ids: vec!["minecraft:classic".into(), "example:custom/pet".into()],
                    tags: vec!["example:pets".into()],
                },
            );
        }
        registries
    }

    /// All five components (chicken included -- the horizon-command
    /// tests cover only four) resolve through their own registry,
    /// normalize a bare/empty-namespace key once, and refuse tags,
    /// inline records, ordinals, unknown keys and bad spellings.
    #[test]
    fn five_components_decode_through_their_registry() {
        let registries = snapshot();
        for (component, registry_id) in COMPONENTS {
            assert_eq!(registry(component), Some(registry_id));
            for raw in ["classic", ":classic", "minecraft:classic"] {
                assert_eq!(
                    decode_component(component, &Tag::String(raw.into()), &registries),
                    Some(Ok(Tag::String("minecraft:classic".into()))),
                    "{component} {raw}"
                );
            }
            assert_eq!(
                decode_component(
                    component,
                    &Tag::String("example:custom/pet".into()),
                    &registries
                ),
                Some(Ok(Tag::String("example:custom/pet".into()))),
                "{component}"
            );
            for bad in [
                Tag::String("example:missing".into()),
                Tag::String("#example:pets".into()),
                Tag::String("example:pets".into()),
                Tag::String("Classic".into()),
                Tag::String("minecraft:classic:extra".into()),
                Tag::Int(1),
                Tag::List(vec![Tag::String("classic".into())]),
                Tag::compound([("id", Tag::String("classic".into()))]),
            ] {
                assert!(
                    matches!(
                        decode_component(component, &bad, &registries),
                        Some(Err(_))
                    ),
                    "{component} {bad:?}"
                );
            }
        }
        // Not an animal-variant component: fall through, never decode.
        assert_eq!(registry("minecraft:fox/variant"), None);
        assert_eq!(
            decode_component(
                "minecraft:fox/variant",
                &Tag::String("red".into()),
                &registries
            ),
            None
        );
        // No snapshot for the registry is an error, not a guess.
        assert!(matches!(
            decode_component(
                "minecraft:chicken/variant",
                &Tag::String("classic".into()),
                &Registries::default()
            ),
            Some(Err(_))
        ));
    }

    /// Equality is the parsed identifier, matching the semantics
    /// `ingredient_components::component_equal` duplicated inline.
    #[test]
    fn equal_compares_parsed_identifiers() {
        let bare = Tag::String("tabby".into());
        let canonical = Tag::String("minecraft:tabby".into());
        let other = Tag::String("minecraft:black".into());
        let invalid = Tag::String("Tabby".into());
        for (component, _) in COMPONENTS {
            assert_eq!(equal(component, Some(&bare), Some(&canonical)), Some(true));
            assert_eq!(equal(component, Some(&bare), Some(&other)), Some(false));
            assert_eq!(equal(component, Some(&invalid), Some(&invalid)), Some(false));
            assert_eq!(equal(component, None, None), Some(true));
            assert_eq!(equal(component, Some(&bare), None), Some(false));
            assert_eq!(equal(component, None, Some(&bare)), Some(false));
        }
        assert_eq!(equal("minecraft:fox/variant", None, None), None);
    }

    /// Registry membership is by parsed identifier: snapshot entries
    /// stored bare or with an empty namespace are the same element
    /// as their canonical spelling, not unreachable entries.
    #[test]
    fn decode_matches_bare_snapshot_ids() {
        let mut registries = Registries::default();
        registries.by_registry.insert(
            "minecraft:cat_variant".into(),
            RegistryIds {
                ids: vec!["classic".into(), ":ginger".into()],
                tags: vec![],
            },
        );
        for raw in ["classic", ":classic", "minecraft:classic"] {
            assert_eq!(
                decode_component(
                    "minecraft:cat/variant",
                    &Tag::String(raw.into()),
                    &registries
                ),
                Some(Ok(Tag::String("minecraft:classic".into()))),
                "{raw}"
            );
        }
        assert_eq!(
            decode_component(
                "minecraft:cat/variant",
                &Tag::String("minecraft:ginger".into()),
                &registries
            ),
            Some(Ok(Tag::String("minecraft:ginger".into())))
        );
        // A bare snapshot entry is minecraft-namespaced only: it
        // must not also register the same path under another
        // namespace.
        assert!(matches!(
            decode_component(
                "minecraft:cat/variant",
                &Tag::String("example:classic".into()),
                &registries
            ),
            Some(Err(_))
        ));
    }
}
