//! ArmorTrim's two registry holders: names or actual inline definitions,
//! copied from Horizon, plus its Bedrock harmonization below (the
//! `Trim{Material, Pattern}` smithing decision and wire entry, live
//! via `src/items.rs::smithing_armor_trim` <- `smithing_output_stack`
//! and the `src/crafting.rs` template-duplication rows, re-exported
//! through `item_data::`).
use horizon_core::nbt::Tag;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Holder<T> {
    Named(Arc<str>),
    Direct(T),
}
impl<T> From<Arc<str>> for Holder<T> {
    fn from(name: Arc<str>) -> Self {
        Self::Named(name)
    }
}
impl<T> From<&str> for Holder<T> {
    fn from(name: &str) -> Self {
        Self::Named(name.into())
    }
}
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Material {
    pub palette_id: Arc<str>,
    pub description: Tag,
}
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Pattern {
    pub asset_id: Arc<str>,
    pub description: Tag,
    pub decal: bool,
}
pub type Trim = (Holder<Material>, Holder<Pattern>);

/// Existing named-only consumers keep their old behavior without inventing
/// registry names for direct holders.
pub(crate) fn named(trim: &Trim) -> Option<(&str, &str)> {
    match trim {
        (Holder::Named(material), Holder::Named(pattern)) => Some((material, pattern)),
        _ => None,
    }
}
fn name(tag: &Tag) -> Option<Arc<str>> {
    match tag {
        Tag::String(s) => Some(s.to_string_lossy().into()),
        _ => None,
    }
}
fn description(tag: &Tag) -> Option<Tag> {
    super::read_text(tag)?;
    Some(super::collapsed_text(tag.clone()))
}
/// A trim holder from its codec: a registry name or the inline definition.
fn holder<T>(tag: &Tag, direct: impl FnOnce(&Tag) -> Option<T>) -> Option<Holder<T>> {
    if let Some(name) = name(tag) {
        Some(Holder::Named(name))
    } else {
        direct(tag).map(Holder::Direct)
    }
}
pub(crate) fn material_from_nbt(tag: &Tag) -> Option<Holder<Material>> {
    holder(tag, |tag| {
        Some(Material {
            palette_id: name(tag.get("palette_id")?)?,
            description: description(tag.get("description")?)?,
        })
    })
}
pub(crate) fn pattern_from_nbt(tag: &Tag) -> Option<Holder<Pattern>> {
    holder(tag, |tag| {
        let decal = match tag.get("decal") {
            Some(v) => super::component_bool(v)?,
            None => false,
        };
        Some(Pattern {
            asset_id: name(tag.get("asset_id")?)?,
            description: description(tag.get("description")?)?,
            decal,
        })
    })
}
pub(crate) fn from_nbt(tag: &Tag) -> Option<Trim> {
    Some((
        material_from_nbt(tag.get("material")?)?,
        pattern_from_nbt(tag.get("pattern")?)?,
    ))
}
pub(crate) fn to_nbt(trim: &Trim) -> Tag {
    let material = match &trim.0 {
        Holder::Named(name) => Tag::String((&**name).into()),
        Holder::Direct(value) => Tag::compound([
            ("palette_id", Tag::String((&*value.palette_id).into())),
            ("description", value.description.clone()),
        ]),
    };
    let pattern = match &trim.1 {
        Holder::Named(name) => Tag::String((&**name).into()),
        Holder::Direct(value) => Tag::compound([
            ("asset_id", Tag::String((&*value.asset_id).into())),
            ("description", value.description.clone()),
            ("decal", Tag::Byte(i8::from(value.decal))),
        ]),
    };
    Tag::compound([("material", material), ("pattern", pattern)])
}

/// Bedrock armor-trim patterns (1.21.50: 16 + flow/bolt), the
/// `Trim.Pattern` ids of the Bedrock harmonization of `minecraft:trim`.
/// Crate-internal table; the public name below is test-support
/// only (only a `src/items.rs` smithing test iterates it).
pub(crate) const BEDROCK_ARMOR_TRIM_PATTERNS_TABLE: &[&str] = &[
    "sentry", "dune", "coast", "wild", "ward", "eye", "vex", "tide", "snout",
    "rib", "spire", "wayfinder", "shaper", "silence", "raiser", "host",
    "flow", "bolt",
];

/// Test-support public name for
/// [`BEDROCK_ARMOR_TRIM_PATTERNS_TABLE`].
#[cfg(any(test, feature = "test-support"))]
pub const BEDROCK_ARMOR_TRIM_PATTERNS: &[&str] =
    BEDROCK_ARMOR_TRIM_PATTERNS_TABLE;

/// Trim material item (short id) -> Bedrock `Trim.Material` id.
const BEDROCK_ARMOR_TRIM_MATERIALS: &[(&str, &str)] = &[
    ("quartz", "quartz"),
    ("iron_ingot", "iron"),
    ("netherite_ingot", "netherite"),
    ("redstone", "redstone"),
    ("copper_ingot", "copper"),
    ("gold_ingot", "gold"),
    ("emerald", "emerald"),
    ("diamond", "diamond"),
    ("lapis_lazuli", "lapis"),
    ("amethyst_shard", "amethyst"),
    ("resin_brick", "resin"),
];

/// Bare or exactly `minecraft:`-namespaced id -> its short form.
/// A foreign namespace (or a second colon) refuses: a custom item
/// that merely shares a vanilla short name is not the vanilla item,
/// matching the crafting planner boundary these lookups sit behind.
fn bedrock_short_id(id: &str) -> Option<&str> {
    match id.strip_prefix("minecraft:") {
        Some(rest) if !rest.is_empty() && !rest.contains(':') => Some(rest),
        Some(_) => None,
        None if id.contains(':') => None,
        None => Some(id),
    }
}

/// Vanilla trimmable armor: material armor pieces + turtle helmet
/// (wolf armor is not trimmable).
fn bedrock_trimmable_armor(item_name: &str) -> bool {
    let Some(short) = bedrock_short_id(item_name) else {
        return false;
    };
    if short == "turtle_helmet" {
        return true;
    }
    let Some((material, piece)) = short.split_once('_') else {
        return false;
    };
    matches!(
        material,
        "leather" | "chainmail" | "iron" | "golden" | "diamond" | "netherite"
    ) && matches!(piece, "helmet" | "chestplate" | "leggings" | "boots")
}

/// Bedrock smithing armor trim decision: a `<pattern>_armor_trim_
/// smithing_template`, a trimmable armor base and a trim-material
/// addition yield the `(pattern, material)` ids to write into the
/// base stack's Bedrock `Trim` compound; anything else is `None`
/// (no smithing result). Item ids may be bare or carry exactly the
/// `minecraft:` namespace; a foreign namespace refuses.
/// This module owns the trim tables/validation; the caller only
/// writes the wire NBT onto the held base stack.
pub fn bedrock_armor_trim<'a>(
    template: &'a str,
    base: &str,
    addition: &str,
) -> Option<(&'a str, &'static str)> {
    let pattern = bedrock_short_id(template)?
        .strip_suffix("_armor_trim_smithing_template")?;
    if !BEDROCK_ARMOR_TRIM_PATTERNS_TABLE.contains(&pattern)
        || !bedrock_trimmable_armor(base)
    {
        return None;
    }
    let addition = bedrock_short_id(addition)?;
    let material = BEDROCK_ARMOR_TRIM_MATERIALS
        .iter()
        .find(|(item, _)| *item == addition)
        .map(|(_, id)| *id)?;
    // The decision is validated through the copied component model:
    // the candidate must form a named `minecraft:trim` whose ids are
    // Bedrock trim ids, so smithing and component harmonization can
    // never drift apart.
    let trim: Trim = (
        Holder::Named(material.into()),
        Holder::Named(pattern.into()),
    );
    bedrock_ids(&trim)?;
    Some((pattern, material))
}

/// The Bedrock LE-NBT entry bytes for a stack's `Trim`
/// compound: `Trim{Material, Pattern}` strings, as a named
/// compound entry ready to splice into a root item-NBT
/// compound (replacing any previous `Trim` entry). This
/// module owns the wire shape of the harmonized
/// `minecraft:trim` component alongside the pattern/material
/// tables above; the caller (`src/items.rs::smithing_armor_trim`)
/// only splices these bytes into the held base stack's NBT.
/// The former local `nbt_trim_entry` builder in `src/items.rs`
/// is deleted. String lengths are u16 on the wire: an
/// over-long value is capped on a char boundary instead of
/// truncating the declared length while writing every byte.
pub fn bedrock_trim_nbt_entry(pattern: &str, material: &str) -> Vec<u8> {
    fn cap_u16(value: &str) -> &str {
        let mut end = value.len().min(u16::MAX as usize);
        while end > 0 && !value.is_char_boundary(end) {
            end -= 1;
        }
        &value[..end]
    }
    fn named(out: &mut Vec<u8>, name: &str, value: &str) {
        let value = cap_u16(value);
        out.push(0x08);
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(value.len() as u16).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    let mut out = vec![0x0A];
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(b"Trim");
    named(&mut out, "Material", material);
    named(&mut out, "Pattern", pattern);
    out.push(0x00);
    out
}

/// Trim-template duplication base block per pattern, in
/// [`BEDROCK_ARMOR_TRIM_PATTERNS_TABLE`] order: duplicating a
/// `<pattern>_armor_trim_smithing_template` (7 diamonds + template +
/// this block -> 2 templates) consumes the pattern's base block.
/// Values are full Bedrock registry ids — notably `hardened_clay`,
/// the Bedrock name for plain terracotta. This module owns the table;
/// `src/crafting.rs` only registers the recipe rows from it and
/// delegates its `template_duplication_base` lookup here.
pub const BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES: &[(&str, &str)] = &[
    ("sentry", "minecraft:cobblestone"),
    ("dune", "minecraft:sandstone"),
    ("coast", "minecraft:cobblestone"),
    ("wild", "minecraft:mossy_cobblestone"),
    ("ward", "minecraft:cobbled_deepslate"),
    ("eye", "minecraft:end_stone"),
    ("vex", "minecraft:cobblestone"),
    ("tide", "minecraft:prismarine"),
    ("snout", "minecraft:blackstone"),
    ("rib", "minecraft:netherrack"),
    ("spire", "minecraft:purpur_block"),
    ("wayfinder", "minecraft:hardened_clay"),
    ("shaper", "minecraft:hardened_clay"),
    ("silence", "minecraft:cobbled_deepslate"),
    ("raiser", "minecraft:hardened_clay"),
    ("host", "minecraft:hardened_clay"),
    ("flow", "minecraft:breeze_rod"),
    ("bolt", "minecraft:copper_block"),
];

/// The duplication base block for a trim smithing template, or `None`
/// for anything that is not a known `<pattern>_armor_trim_
/// smithing_template`. Bare and exactly `minecraft:`-namespaced ids
/// resolve; a foreign namespace (or a second colon) refuses, matching
/// the crafting planner boundary this lookup sits behind.
pub fn bedrock_trim_template_duplication_base(
    template: &str,
) -> Option<&'static str> {
    let short = bedrock_short_id(template)?;
    let pattern = short.strip_suffix("_armor_trim_smithing_template")?;
    BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES
        .iter()
        .find(|(name, _)| *name == pattern)
        .map(|(_, base)| *base)
}

/// Duplication base block of the one non-trim smithing template
/// (full Bedrock registry id, like the trim table's values).
pub const BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE: &str =
    "minecraft:netherrack";

/// The duplication base block for any duplicable smithing
/// template — every armor-trim pattern plus the netherite
/// upgrade template — or `None` for anything else. This module
/// is the sole owner of that mapping: `src/crafting.rs` registers
/// its template-copy recipe rows from these values (the trim
/// table and [`BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE`]) and
/// delegates its `template_duplication_base` lookup here, so no
/// second copy of a base block lives in the recipe builder.
/// Bare and exactly `minecraft:`-namespaced ids resolve; a
/// foreign namespace (or a second colon) refuses.
pub fn bedrock_smithing_template_duplication_base(
    template: &str,
) -> Option<&'static str> {
    match bedrock_short_id(template)? {
        "netherite_upgrade_smithing_template" => {
            Some(BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE)
        }
        _ => bedrock_trim_template_duplication_base(template),
    }
}

/// Bedrock `(pattern, material)` ids of a copied `minecraft:trim`
/// component, or `None` when either holder is a direct (inline)
/// definition — Bedrock has no inline trim registry, so only named
/// holders harmonize — or an id is not a Bedrock trim id. Names may
/// be bare or carry exactly the `minecraft:` namespace.
pub fn bedrock_ids(trim: &Trim) -> Option<(&str, &str)> {
    let (material, pattern) = named(trim)?;
    let pattern = bedrock_short_id(pattern)?;
    let material = bedrock_short_id(material)?;
    if !BEDROCK_ARMOR_TRIM_PATTERNS_TABLE.contains(&pattern)
        || !BEDROCK_ARMOR_TRIM_MATERIALS
            .iter()
            .any(|(_, id)| *id == material)
    {
        return None;
    }
    Some((pattern, material))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_trim_harmonizes_to_bedrock_ids() {
        let trim: Trim = (
            Holder::Named("minecraft:gold".into()),
            Holder::Named("minecraft:sentry".into()),
        );
        assert_eq!(bedrock_ids(&trim), Some(("sentry", "gold")));
        // Foreign namespace / unknown ids refuse.
        let foreign: Trim = (
            Holder::Named("other:gold".into()),
            Holder::Named("minecraft:sentry".into()),
        );
        assert_eq!(bedrock_ids(&foreign), None);
        let unknown: Trim = (
            Holder::Named("minecraft:gold".into()),
            Holder::Named("minecraft:nope".into()),
        );
        assert_eq!(bedrock_ids(&unknown), None);
    }

    #[test]
    fn direct_holders_have_no_bedrock_ids_but_round_trip() {
        let tag = Tag::compound([
            (
                "material",
                Tag::compound([
                    ("palette_id", Tag::String("minecraft:gold".into())),
                    ("description", Tag::String("Gold".into())),
                ]),
            ),
            (
                "pattern",
                Tag::compound([
                    ("asset_id", Tag::String("minecraft:coast".into())),
                    ("description", Tag::String("Coast".into())),
                    ("decal", Tag::Byte(1)),
                ]),
            ),
        ]);
        let trim = from_nbt(&tag).expect("inline trim decodes");
        assert_eq!(bedrock_ids(&trim), None);
        assert_eq!(from_nbt(&to_nbt(&trim)), Some(trim));
    }
}
