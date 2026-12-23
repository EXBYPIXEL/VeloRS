//! Shared persistent component parsing and borrowed decoded-value comparisons.
//!
//! Production callers (grep `src/` + `crates/`, 2026-12-17; no direct
//! root `src/` caller): `decode_live_patch` from
//! `item_data::apply_components_and_validate`, `identifier_equal` from
//! `item_data::same_component_value`, and `holder_set` /
//! `holder_set_equal` / `damage_resistant_equal` from
//! `ingredient_components` (all crate-internal); `max_stack_size`,
//! `validate_modifier_patch`, and `damage_resistant` are `pub` solely
//! for horizon-command's Java item/component parser. `identifier` has
//! no caller outside this file and stays private. The `intRange(1, 99)`
//! checks in horizon-command (`component::item_count`, the template
//! `count` field in `item.rs`) guard a different field than the
//! `minecraft:max_stack_size` component decoded here, so they are not
//! duplicates of this owner; horizon-command's inline scalar checks
//! for other components remain its own parser surface, not deleted
//! from here.
use crate::properties::resolvable;
use horizon_client_core::registries::Registries;
use horizon_core::nbt::{Compound, JavaString, Tag};

/// One `Codec.INT` component value, checked by its `ExtraCodecs` guard
/// (`intRange` / `NON_NEGATIVE_INT` / `POSITIVE_INT`): the NbtOps number
/// decodes through Java's `Number.intValue`, so a byte, short, long or
/// float spelling lands as the same typed `int` the patch then carries.
fn int_component(value: &Tag, check: impl Fn(i32) -> Option<String>) -> Result<Tag, String> {
    let number = crate::properties::component_int(value).ok_or("Not a number")?;
    match check(number) {
        Some(error) => Err(error),
        None => Ok(Tag::Int(number)),
    }
}

fn int_range(value: &Tag, min: i32, max: i32) -> Result<Tag, String> {
    int_component(value, |number| {
        (!(min..=max).contains(&number))
            .then(|| format!("Value must be within range [{min};{max}]: {number}"))
    })
}

/// `DataComponents.MAX_STACK_SIZE`: `ExtraCodecs.intRange(1, 99)`.
pub fn max_stack_size(value: &Tag) -> Result<i32, String> {
    match int_range(value, 1, 99)? {
        Tag::Int(size) => Ok(size),
        _ => unreachable!("decoded int component"),
    }
}

/// `DataComponents.MINIMUM_ATTACK_CHARGE`: `ExtraCodecs.floatRange(0, 1)`
/// over `Number.floatValue`; `Float.compareTo` ordering rejects negative
/// zero and NaN alongside the out-of-range values.
fn minimum_attack_charge(value: &Tag) -> Result<Tag, String> {
    let charge = crate::properties::component_float(value).ok_or("Not a number")?;
    if charge.is_sign_negative() || !(0.0..=1.0).contains(&charge) {
        return Err(format!(
            "Value must be within range [0.0;1.0]: {}",
            horizon_core::java_number::float_to_string(charge)
        ));
    }
    Ok(Tag::Float(charge.to_bits()))
}

/// Check the persistent `DataComponentPatch.CODEC` used by inline modifiers.
pub fn validate_modifier_patch(patch: &Compound) -> Result<(), String> {
    decode_patch(patch, true).map(drop)
}

/// Normalize a live component patch, including patches inside stack templates.
pub(super) fn decode_live_patch(patch: &Compound) -> Result<Compound, String> {
    decode_patch(patch, false)
}

fn decode_patch(patch: &Compound, persistent: bool) -> Result<Compound, String> {
    use horizon_world::datafix::dynamic::namespaced;

    let decode_item = |item: &Tag| decode_item_template(item, persistent);
    patch
        .iter()
        .map(|(key, value)| {
            let text = key.to_string_lossy();
            let removed = text.strip_prefix('!');
            let id = namespaced(removed.unwrap_or(&text));
            let decoded = match id.as_str() {
                "minecraft:map_post_processing" if persistent => {
                    let error = format!("'{id}' is not a persistent component");
                    // The dispatched map decodes the key for both the entry and its value codec.
                    Err(format!("{error}; {error}"))
                }
                _ if removed.is_some() => Ok(value.clone()),
                "minecraft:max_stack_size" => int_range(value, 1, 99),
                // The remaining scalar `DataComponents` codecs, so a patch
                // decoded here (a loot `set_components`, a persistent
                // modifier, a nested template's patch) refuses the values
                // vanilla's patch codec refuses instead of landing them on
                // the stack for later readers to clamp or filter out.
                "minecraft:damage" | "minecraft:repair_cost" => {
                    int_component(value, |number| {
                        (number < 0).then(|| format!("Value must be non-negative: {number}"))
                    })
                }
                "minecraft:max_damage" => int_component(value, |number| {
                    (number <= 0).then(|| format!("Value must be positive: {number}"))
                }),
                // `MapId.CODEC` is plain `Codec.INT`, sign included.
                "minecraft:map_id" => int_component(value, |_| None),
                "minecraft:ominous_bottle_amplifier" => int_range(value, 0, 4),
                "minecraft:minimum_attack_charge" => minimum_attack_charge(value),
                "minecraft:container" => map_items(value, |slot| {
                    map_fields(slot, |key, field| {
                        if key == &JavaString::from("item") {
                            decode_item(field)
                        } else {
                            Ok(field.clone())
                        }
                    })
                }),
                "minecraft:bundle_contents" | "minecraft:charged_projectiles" => {
                    map_items(value, decode_item)
                }
                "minecraft:use_remainder" => decode_item(value),
                "minecraft:pot_decorations" => {
                    map_fields(value, |key, field| match key.to_string_lossy().as_str() {
                        "back" | "left" | "right" | "front" => decode_item(field),
                        _ => Ok(field.clone()),
                    })
                }
                _ => Ok(value.clone()),
            };
            decoded
                .map(|value| {
                    let id = if removed.is_some() {
                        format!("!{id}")
                    } else {
                        id
                    };
                    (id.as_str().into(), value)
                })
                .map_err(|error| {
                    let missed = Tag::compound([(key.clone(), value.clone())]);
                    format!(
                        "{error} missed input: {}",
                        horizon_client_core::snbt::to_snbt(&missed)
                    )
                })
        })
        .collect()
}

fn decode_item_template(value: &Tag, persistent: bool) -> Result<Tag, String> {
    map_fields(value, |key, value| {
        if key == &JavaString::from("components")
            && let Tag::Compound(patch) = value
        {
            decode_patch(patch, persistent).map(Tag::Compound)
        } else {
            Ok(value.clone())
        }
    })
}

fn map_items(value: &Tag, decode: impl FnMut(&Tag) -> Result<Tag, String>) -> Result<Tag, String> {
    let Tag::List(items) = value else {
        return Ok(value.clone());
    };
    items
        .iter()
        .map(decode)
        .collect::<Result<_, _>>()
        .map(Tag::List)
}

fn map_fields(
    value: &Tag,
    decode: impl Fn(&JavaString, &Tag) -> Result<Tag, String>,
) -> Result<Tag, String> {
    let Tag::Compound(fields) = value else {
        return Ok(value.clone());
    };
    fields
        .iter()
        .map(|(key, field)| decode(key, field).map(|field| (key.clone(), field)))
        .collect::<Result<_, _>>()
        .map(Tag::Compound)
}

/// Decode `Identifier.CODEC` without requiring a registered resource.
fn identifier(value: &Tag) -> Result<Tag, String> {
    if !matches!(value, Tag::String(_)) {
        return Err("Not a string".into());
    }
    resolvable::identifier(value)
        .map(resolvable::Identifier::to_tag)
        .ok_or_else(|| "Not a valid resource location".into())
}

pub(crate) fn identifier_equal(a: Option<&Tag>, b: Option<&Tag>) -> bool {
    match (
        a.and_then(resolvable::identifier),
        b.and_then(resolvable::identifier),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// `HolderSetCodec`: a named tag or an ordered direct list of registry references.
/// A single reference is the compact spelling of a one-element direct list.
enum HolderSet<'a> {
    Named(resolvable::Identifier<'a>),
    Direct(&'a [Tag]),
}

fn holders(value: &Tag) -> Option<HolderSet<'_>> {
    match value {
        Tag::String(name) if name.0.first() == Some(&u16::from(b'#')) => {
            resolvable::identifier_units(&name.0[1..]).map(HolderSet::Named)
        }
        value @ Tag::String(_) => Some(HolderSet::Direct(std::slice::from_ref(value))),
        Tag::List(values) => Some(HolderSet::Direct(values)),
        // NbtOps exposes every CollectionTag as a list, including primitive arrays.
        Tag::ByteArray(values) if values.is_empty() => Some(HolderSet::Direct(&[])),
        Tag::IntArray(values) if values.is_empty() => Some(HolderSet::Direct(&[])),
        Tag::LongArray(values) if values.is_empty() => Some(HolderSet::Direct(&[])),
        _ => None,
    }
}

fn registered(value: &Tag, names: &[String]) -> bool {
    let Tag::String(value) = value else {
        return false;
    };
    names
        .iter()
        .any(|name| name.encode_utf16().eq(value.0.iter().copied()))
}

/// `HolderSetCodec` with `RegistryFixedCodec` and compact singleton spelling.
/// Registry access includes the load's pack/mod entries; inline values are refused.
pub(crate) fn holder_set(
    value: &Tag,
    registry_key: &str,
    registry: &Registries,
) -> Result<Tag, String> {
    match holders(value).ok_or("Expected a registry reference, list of references, or #tag")? {
        HolderSet::Named(name) => {
            let name = name.to_tag();
            if !registered(&name, registry.tags(registry_key)) {
                let Tag::String(name) = name else {
                    unreachable!("encoded identifier")
                };
                return Err(format!(
                    "Missing tag: '{}' in '{registry_key}'",
                    name.to_string_lossy()
                ));
            }
            let Tag::String(mut name) = name else {
                unreachable!("encoded identifier")
            };
            name.0.insert(0, u16::from(b'#'));
            Ok(Tag::String(name))
        }
        HolderSet::Direct(values) => Ok(Tag::List(
            values
                .iter()
                .map(|value| {
                    let value = identifier(value)?;
                    if !registered(&value, registry.ids(registry_key)) {
                        let Tag::String(name) = value else {
                            unreachable!("encoded identifier")
                        };
                        return Err(format!(
                            "Failed to get element {} from registry {registry_key}",
                            name.to_string_lossy()
                        ));
                    }
                    Ok(value)
                })
                .collect::<Result<_, String>>()?,
        )),
    }
}

/// Named sets compare by registry tag identity; direct lists preserve order/duplicates.
pub(crate) fn holder_set_equal(a: &Tag, b: &Tag) -> bool {
    match (holders(a), holders(b)) {
        (Some(HolderSet::Named(a)), Some(HolderSet::Named(b))) => a == b,
        (Some(HolderSet::Direct(a)), Some(HolderSet::Direct(b))) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| identifier_equal(Some(a), Some(b)))
        }
        _ => false,
    }
}

/// `DamageResistant.CODEC` has one required field and ignores unknown record fields.
fn damage_types(value: &Tag) -> Option<&Tag> {
    let Tag::Compound(_) = value else {
        return None;
    };
    value.get("types")
}

/// Full persistent `DamageResistant.CODEC`, without inline damage definitions.
pub fn damage_resistant(value: &Tag, registry: &Registries) -> Result<Tag, String> {
    let types = holder_set(
        damage_types(value).ok_or("Missing field types in damage resistance map")?,
        "minecraft:damage_type",
        registry,
    )?;
    Ok(Tag::compound([("types", types)]))
}

pub(crate) fn damage_resistant_equal(a: Option<&Tag>, b: Option<&Tag>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    match (damage_types(a), damage_types(b)) {
        (Some(a), Some(b)) => holder_set_equal(a, b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(entries: Vec<(&str, Tag)>) -> Compound {
        let Tag::Compound(patch) = Tag::compound(entries) else {
            unreachable!("compound tag")
        };
        patch
    }

    #[test]
    fn scalar_component_codecs_refuse_out_of_range_patch_values() {
        for (id, value) in [
            ("minecraft:damage", Tag::Int(-1)),
            ("minecraft:repair_cost", Tag::Int(-1)),
            ("minecraft:max_damage", Tag::Int(0)),
            ("minecraft:ominous_bottle_amplifier", Tag::Int(5)),
            ("minecraft:map_id", Tag::String("3".into())),
            (
                "minecraft:minimum_attack_charge",
                Tag::Float((-0.0f32).to_bits()),
            ),
            (
                "minecraft:minimum_attack_charge",
                Tag::Float(1.5f32.to_bits()),
            ),
            (
                "minecraft:minimum_attack_charge",
                Tag::Float(f32::NAN.to_bits()),
            ),
        ] {
            let patch = patch(vec![(id, value)]);
            assert!(decode_live_patch(&patch).is_err(), "{id}");
            assert!(validate_modifier_patch(&patch).is_err(), "{id}");
        }
        // The same refusal inside a nested template's patch.
        let nested = patch(vec![(
            "minecraft:bundle_contents",
            Tag::List(vec![Tag::compound([
                ("id", Tag::String("minecraft:compass".into())),
                (
                    "components",
                    Tag::compound([("minecraft:damage", Tag::Int(-1))]),
                ),
            ])]),
        )]);
        assert!(decode_live_patch(&nested).is_err());
    }

    #[test]
    fn scalar_component_codecs_normalize_to_the_typed_value() {
        let decoded = decode_live_patch(&patch(vec![
            ("minecraft:damage", Tag::Byte(5)),
            ("minecraft:max_damage", Tag::Float(250.5f32.to_bits())),
            ("minecraft:map_id", Tag::Int(-3)),
            ("minecraft:ominous_bottle_amplifier", Tag::Byte(4)),
            ("minecraft:minimum_attack_charge", Tag::Int(1)),
            // A removal and raw NBT keep their stored form untouched.
            ("!minecraft:repair_cost", Tag::compound([] as [(&str, Tag); 0])),
            (
                "minecraft:custom_data",
                Tag::compound([("damage", Tag::Int(-1))]),
            ),
        ]))
        .unwrap();
        let decoded = Tag::Compound(decoded);
        assert_eq!(decoded.get("minecraft:damage"), Some(&Tag::Int(5)));
        assert_eq!(decoded.get("minecraft:max_damage"), Some(&Tag::Int(250)));
        assert_eq!(decoded.get("minecraft:map_id"), Some(&Tag::Int(-3)));
        assert_eq!(
            decoded.get("minecraft:ominous_bottle_amplifier"),
            Some(&Tag::Int(4))
        );
        assert_eq!(
            decoded.get("minecraft:minimum_attack_charge"),
            Some(&Tag::Float(1.0f32.to_bits()))
        );
        assert_eq!(
            decoded.get("minecraft:custom_data"),
            Some(&Tag::compound([("damage", Tag::Int(-1))]))
        );
    }
}
