//! ResourceOrIdArgument and the data-fixer-upper decoding of inline values
//! commands accept (loot predicates, item modifiers, slot sources, context
//! providers, dialogs), reproducing the codec error messages vanilla reports.
//!
//! Bedrock status: live via `src/commands.rs` —
//! - `/item modify`: an inline (SNBT) item modifier is decoded here
//!   (`inline_item_modifier`, registry `minecraft:item_modifier`)
//!   before any effect, decoded `set_count`/`limit_count` operations
//!   (including `add:true`, folded against the target stack's current
//!   count) drive the production `Effect::ModifyItem` count, and its
//!   `count` provider is decoded
//!   through `minecraft:context_int_provider` (likewise `set_damage`
//!   through the float provider), so a malformed nested provider is
//!   rejected with this module's codec error and no effect is emitted.
//! - `/loot give|spawn ... loot {pools:[...]}`: the inline table is
//!   decoded here (`inline_value`, registry `minecraft:loot_table`)
//!   before any effect; the validated tag is rolled by the single
//!   loot owner (`horizon_world::loot::bedrock_roll_inline`), whose
//!   stacks become the production `Effect::Give`/`Effect::DropItem`.
//!   There is no second local materialiser in this module.
//! - `/execute if|unless predicate {...}` and
//!   `/place feature {...}`: the inline value is decoded here
//!   (`inline_value`, registries `minecraft:predicate` /
//!   `minecraft:worldgen/feature`) before anything runs; an invalid
//!   value is rejected with the codec error, a valid one reaches the
//!   honest not-evaluated/not-placed error instead of the generic
//!   Java-only/unknown-name error.
//! Nested constant/chance/levels/count providers, pool `bonus_rolls`,
//! `enchant_with_levels` `options`, `enchant_randomly`
//! `only_compatible`, a tag entry's `expand`,
//! a `filtered` function's `item_filter` / `match_tool` predicate fields, a `simple_block`
//! feature's `to_place` provider map, a loot table's
//! `type`/`random_sequence` ids, holder-set `options` elements,
//! `toggle_tooltips` boolean values, `copy_components`
//! include/exclude id lists and a `set_custom_data` lenient tag
//! (a compound or its SNBT text) are likewise gated here, never
//! silently accepted or ignored, as are
//! an `apply_bonus` formula id and its `parameters`, a
//! `copy_custom_data` op's `source`/`target`/`op`, a
//! `set_attributes` entry's attribute/modifier/slot-group names, a
//! `set_banner_pattern` dye color and a
//! `set_book_cover` title/author/generation,
//! `number_dispatcher` cases (`value`/`default`), `weighted_list`
//! distribution entries, `storage`/`environment_attribute` providers,
//! the int/float provider families (a float-only `sin` in an int
//! field, or an int-only `score` in a float field, is a codec
//! error), provider/predicate/modifier id-reference string forms,
//! entity-target enum names (`entity`/`copy_name` `source`/score
//! `target`), a `copy_components` `source` (an entity target,
//! `block_entity` or `tool`) and `set_name`'s `target` component name,
//! predicate/modifier field shapes, and the loot table/pool/entry
//! structure (conditions and functions at every level).
//! `set_custom_model_data` lists decode in both `ListOperation`
//! forms (plain list and `{mode, offset, size, values}`), as do the
//! `mode`/`offset`/`size` fields of `set_lore` and the book-page
//! functions. A count is materialised only when no conditional,
//! count-affecting, referenced or custom-namespace function could
//! have overridden it (see `InlineItemModifier::count_ops`).
//! Dialog and slot source still have only crate-internal consumers
//! (`args`, `component`, `item`); no Bedrock dispatcher drives them
//! yet, so those paths must not count as live.
//! Production callers pass an empty `Registries`, so `dispatch`
//! falls back to the built-in vanilla type lists below: an unknown
//! `minecraft:` type is a codec error there too, never a silently
//! decoded value; a custom-namespace type still passes, as a mod or
//! datapack registry the Bedrock side has not supplied could hold it.
mod slot_sources;

use super::args::{Registries, is_id_char, parse_identifier, slot_ranges};
use super::{CmdResult, CommandError, Reader};
use horizon_core::nbt::{Compound, CompoundExt, Tag};

pub(crate) fn snbt(t: &Tag) -> String {
    horizon_client_core::snbt::to_snbt(t)
}
pub(crate) fn not_map(t: &Tag) -> String {
    format!("Not a map: {}", snbt(t))
}
pub(crate) fn not_list(t: &Tag) -> String {
    format!("Not a list: {}", snbt(t))
}
pub(crate) fn no_key(key: &str, t: &Tag) -> String {
    format!("No key {key} in MapLike[{}]", snbt(t))
}
pub(crate) fn either(a: String, b: String) -> String {
    format!("Failed to parse either. First: {a}; Second: {b}")
}
pub(crate) fn get<'t>(map: &'t Compound, key: &str) -> Option<&'t Tag> {
    // `get_str` encodes the key into the owner's thread-local buffer:
    // building a fresh `JavaString` (a `Vec<u16>` allocation) for every
    // one of the ~100 field lookups in a decode was pure overhead, with
    // identical lookup semantics (exact UTF-16 key match).
    map.get_str(key)
}
/// `get` for a tag that may not be a compound: the modifier
/// collection/validation scans below looked fields up through
/// `Tag::get`, bypassing the allocation-free `get_str` path `get`
/// exists for, on every function node they visit.
fn tag_get<'t>(tag: &'t Tag, key: &str) -> Option<&'t Tag> {
    match tag {
        Tag::Compound(map) => get(map, key),
        _ => None,
    }
}
pub(crate) fn is_number(t: &Tag) -> bool {
    matches!(
        t,
        Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_)
    )
}
pub(crate) fn as_string(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

/// A dispatched `type` id: `parse_identifier` alone admits `""` and
/// `"minecraft:"`, but a resource location needs a non-empty path
/// (the same check `tag_id_error` applies after `#`).
fn parse_type_id(name: &str) -> Option<String> {
    let id = parse_identifier(name)?;
    if id.rsplit(':').next().is_some_and(|path| !path.is_empty()) {
        Some(id)
    } else {
        None
    }
}

/// Check-only form of `parse_type_id` for the many id fields whose
/// canonical id is discarded: `parse_identifier` is exactly the
/// owner's borrowed parts plus a non-empty path, so this agrees
/// with `parse_type_id(name).is_some()` (locked by a test below)
/// without allocating the canonical `namespace:path` string that
/// every holder/id/enchantment/component entry then threw away.
fn valid_type_id(name: &str) -> bool {
    horizon_core::identifier::Identifier::borrowed_parse_parts(name)
        .is_some_and(|(_, path)| !path.is_empty())
}

/// `valid_type_id` for a string tag's UTF-16 units, without
/// building its lossy `String` first: `id_field` allocated that
/// string for every id field in a decode (20 call sites), valid
/// or not, only to check and discard it. A short all-ASCII id —
/// every vanilla id — is copied into a stack buffer and checked
/// by the same `valid_type_id`, so acceptance is identical by
/// construction; a long or non-ASCII value keeps the exact
/// allocating check on its lossy form, as before.
fn valid_id_tag(name: &horizon_core::nbt::JavaString) -> bool {
    let units = &name.0;
    if units.len() > 128 || units.iter().any(|&unit| unit >= 128) {
        return valid_type_id(&name.to_string_lossy());
    }
    let mut buf = [0u8; 128];
    for (slot, &unit) in buf.iter_mut().zip(units) {
        *slot = unit as u8;
    }
    // Every unit is ASCII, so this is always valid UTF-8.
    std::str::from_utf8(&buf[..units.len()]).is_ok_and(valid_type_id)
}

/// An enum-name codec value (entity target, dye color, list
/// operation mode, ...): the allowed names are compared against
/// the tag's UTF-16 units directly, as `note_custom_name` already
/// compares component spellings. `as_string` allocated a lossy
/// `String` for every such field in a decode, valid or not; the
/// lossy text is now built only for the unknown-name error, whose
/// text is unchanged (an allowed ASCII name can never be the
/// lossy form of different units, so acceptance is identical).
fn enum_name(value: &Tag, allowed: &[&str], unknown: &str) -> Result<(), String> {
    match value {
        Tag::String(name) if allowed.iter().any(|form| name == form) => Ok(()),
        Tag::String(name) => Err(format!("{unknown}: {}", name.to_string_lossy())),
        _ => Err("Not a string".into()),
    }
}

/// Whether a string tag is a `#tag` reference, from its first
/// UTF-16 unit: deciding the holder form of every item-modifier
/// string allocated its whole lossy text just to read that unit.
fn is_tag_ref(t: &Tag) -> bool {
    matches!(t, Tag::String(name) if name.0.first() == Some(&u16::from(b'#')))
}

/// The plain form of an int provider / constant value: an integral
/// tag in i32 range (`count:2.5` / `count:3000000000l` is not one).
fn plain_int(t: &Tag) -> bool {
    matches!(t, Tag::Byte(_) | Tag::Short(_) | Tag::Int(_))
        || matches!(t, Tag::Long(v) if i32::try_from(*v).is_ok())
}

/// The value of a plain int tag (see `plain_int`), for codec fields
/// that are plain ints rather than providers: unlike `plain_count`
/// this never unwraps a `{type:"constant",value:…}` provider map.
fn plain_int_value(t: &Tag) -> Option<i32> {
    match t {
        Tag::Byte(v) => Some(i32::from(*v)),
        Tag::Short(v) => Some(i32::from(*v)),
        Tag::Int(v) => Some(*v),
        Tag::Long(v) => i32::try_from(*v).ok(),
        _ => None,
    }
}

/// Built-in vanilla `type` ids (bare paths) of each type registry
/// this module dispatches on, for when the caller's `Registries`
/// holds none of that registry's ids (the Bedrock production
/// callers pass `Registries::default()`). Without this, dispatch
/// skipped the unknown-type check entirely there and a bogus
/// `minecraft:` predicate/modifier/provider decoded as valid.
/// Only `minecraft:` ids are checked against these lists; a
/// custom-namespace type may come from a registry not supplied.
fn builtin_types(type_registry: &str) -> Option<&'static [&'static str]> {
    Some(match type_registry {
        "minecraft:loot_condition_type" => &[
            "all_of",
            "any_of",
            "block_state_property",
            "damage_source_properties",
            "entity_properties",
            "entity_scores",
            "inverted",
            "killed_by_player",
            "location_check",
            "match_tool",
            "random_chance",
            "random_chance_with_enchanted_bonus",
            "reference",
            "survives_explosion",
            "table_bonus",
            "time_check",
            "value_check",
            "weather_check",
        ],
        "minecraft:loot_function_type" => &[
            "apply_bonus",
            "copy_components",
            "copy_custom_data",
            "copy_name",
            "copy_state",
            "discard",
            "enchant_randomly",
            "enchant_with_levels",
            "enchanted_count_increase",
            "exploration_map",
            "explosion_decay",
            "filtered",
            "furnace_smelt",
            "limit_count",
            "reference",
            "sequence",
            "set_attributes",
            "set_banner_pattern",
            "set_book_cover",
            "set_components",
            "set_contents",
            "set_count",
            "set_custom_data",
            "set_custom_model_data",
            "set_damage",
            "set_enchantments",
            "set_instrument",
            "set_item",
            "set_lore",
            "set_name",
            "set_ominous_bottle_amplifier",
            "set_potion",
            "set_stew_effect",
            "set_writable_book_pages",
            "set_written_book_pages",
            "toggle_tooltips",
        ],
        // The provider families are distinct registries: only the
        // int family has `binomial`/`floor_div`/`floor_mod`/
        // `from_float`/`score`, only the float family has
        // `ceil`/`cos`/`enchantment_level`/`floor`/`from_int`/
        // `length`/`round`/`sin`/`sqrt`/`truncate`. One shared list
        // admitted a float-only `sin` as an int `count` (and an
        // int-only `score` as float `damage`), and neither list
        // held the both-family `storage`/`environment_attribute`,
        // so those valid providers were unknown-type errors.
        "minecraft:context_int_provider_type" => &[
            "abs",
            "add",
            "avg",
            "binomial",
            "conditional",
            "constant",
            "div",
            "environment_attribute",
            "floor_div",
            "floor_mod",
            "from_float",
            "max",
            "min",
            "mod",
            "mul",
            "negate",
            "number_dispatcher",
            "pow",
            "score",
            "storage",
            "sub",
            "uniform",
            "weighted_list",
        ],
        "minecraft:context_float_provider_type" => &[
            "abs",
            "add",
            "avg",
            "ceil",
            "conditional",
            "constant",
            "cos",
            "div",
            "enchantment_level",
            "environment_attribute",
            "floor",
            "from_int",
            "length",
            "max",
            "min",
            "mod",
            "mul",
            "negate",
            "number_dispatcher",
            "pow",
            "round",
            "sin",
            "sqrt",
            "storage",
            "sub",
            "truncate",
            "uniform",
            "weighted_list",
        ],
        "minecraft:dialog_type" => &[
            "confirmation",
            "dialog_list",
            "multi_action",
            "notice",
            "server_links",
        ],
        "minecraft:slot_source_type" => &[
            "contents",
            "filtered",
            "group",
            "limit_slots",
            "slot_range",
        ],
        "minecraft:worldgen/feature_type" => &[
            "bamboo",
            "basalt_columns",
            "basalt_pillar",
            "block_column",
            "block_pile",
            "blue_ice",
            "bonus_chest",
            "chorus_plant",
            "coral_claw",
            "coral_mushroom",
            "coral_tree",
            "delta_feature",
            "desert_well",
            "disk",
            "dripstone_cluster",
            "end_gateway",
            "end_island",
            "end_platform",
            "end_spike",
            "fallen_tree",
            "fill_layer",
            "flower",
            "forest_rock",
            "fossil",
            "freeze_top_layer",
            "geode",
            "glowstone_blob",
            "huge_brown_mushroom",
            "huge_fungus",
            "huge_red_mushroom",
            "ice_spike",
            "iceberg",
            "kelp",
            "lake",
            "large_dripstone",
            "monster_room",
            "multiface_growth",
            "nether_forest_vegetation",
            "netherrack_replace_blobs",
            "no_bonemeal_flower",
            "no_op",
            "ore",
            "pointed_dripstone",
            "random_boolean_selector",
            "random_patch",
            "random_selector",
            "replace_single_block",
            "root_system",
            "scattered_ore",
            "sculk_patch",
            "sea_pickle",
            "seagrass",
            "simple_block",
            "simple_random_selector",
            "spring_feature",
            "tree",
            "twisting_vines",
            "underwater_magma",
            "vegetation_patch",
            "vines",
            "void_start_platform",
            "waterlogged_vegetation_patch",
            "weeping_vines",
        ],
        _ => return None,
    })
}

/// KeyDispatchCodec over a type registry: the map, its `type` and the
/// type's own fields (`fields` checks them).
fn dispatch(
    t: &Tag,
    reg: &Registries,
    type_registry: &str,
    fields: &dyn Fn(&str, &Compound, &Tag) -> Result<(), String>,
) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    let Some(ty) = get(map, "type") else {
        return Err(no_key("type", t));
    };
    let Some(name) = as_string(ty) else {
        return Err("Not a string".into());
    };
    let Some(id) = parse_type_id(&name) else {
        return Err(format!("Not a valid resource location: {name}"));
    };
    let known = reg.ids(type_registry);
    // A populated registry is authoritative; an empty one falls back
    // to the built-in vanilla list for `minecraft:` ids (see
    // `builtin_types`), so production's default registries still
    // reject a bogus vanilla type instead of decoding it.
    let unknown = if !known.is_empty() {
        !known.contains(&id)
    } else {
        match id.strip_prefix("minecraft:") {
            // Every built-in list is sorted (a test enforces it), so
            // the unknown-type check every production dispatch runs
            // is a binary search, not a linear scan of up to 63 ids.
            Some(path) => builtin_types(type_registry)
                .is_some_and(|types| types.binary_search(&path).is_err()),
            None => false,
        }
    };
    if unknown {
        return Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / {type_registry}]: {id}"
        ));
    }
    fields(&id, map, t)
}
/// Required fields, reported in vanilla's order when missing.
/// The error text is built in one `String`, serialising `t` to
/// SNBT once: collecting a `Vec<String>` through `no_key`
/// re-serialised the whole tag for every missing key (a
/// three-field provider missing all three paid that three times)
/// and then allocated again to join them.
fn require(map: &Compound, t: &Tag, keys: &[&str]) -> Result<(), String> {
    let mut error = String::new();
    let mut text = None;
    for key in keys {
        if get(map, key).is_none() {
            if !error.is_empty() {
                error.push_str("; ");
            }
            error.push_str("No key ");
            error.push_str(key);
            error.push_str(" in MapLike[");
            error.push_str(text.get_or_insert_with(|| snbt(t)));
            error.push(']');
        }
    }
    if error.is_empty() {
        Ok(())
    } else {
        Err(error)
    }
}
/// A required field that must be a valid resource location string
/// (holder/id codec fields: presence alone admitted `name:5`).
/// The lossy text is built only for the invalid-id error, whose
/// text is unchanged.
fn id_field(map: &Compound, key: &str) -> Result<(), String> {
    match get(map, key).expect("required field") {
        Tag::String(name) if valid_id_tag(name) => Ok(()),
        Tag::String(name) => Err(format!(
            "Not a valid resource location: {}",
            name.to_string_lossy()
        )),
        _ => Err("Not a string".into()),
    }
}
/// A required field that must be a string (enum/name codec fields).
fn string_field(map: &Compound, key: &str) -> Result<(), String> {
    match get(map, key).expect("required field") {
        Tag::String(_) => Ok(()),
        _ => Err("Not a string".into()),
    }
}
/// A required field that must be a list; returns its items.
fn list_field<'m>(map: &'m Compound, key: &str) -> Result<&'m Vec<Tag>, String> {
    match get(map, key).expect("required field") {
        Tag::List(items) => Ok(items),
        other => Err(not_list(other)),
    }
}
/// A required field that must be a compound.
fn map_field(map: &Compound, key: &str) -> Result<(), String> {
    match get(map, key).expect("required field") {
        Tag::Compound(_) => Ok(()),
        other => Err(not_map(other)),
    }
}
/// An optional bool codec field, when present.
fn bool_field(map: &Compound, key: &str) -> Result<(), String> {
    match get(map, key) {
        None | Some(Tag::Byte(0 | 1)) => Ok(()),
        Some(other) => Err(format!("Not a boolean: {}", snbt(other))),
    }
}

/// A `LootContext.EntityTarget` value: the enum codec admits only
/// these serialized names, so `entity:"bogus"` is a codec error,
/// not a predicate or modifier that silently names no entity.
/// `target_entity`/`interacting_entity` joined the set with the
/// entity/block-interact loot contexts; omitting them rejected
/// every valid interact-context predicate/modifier here.
fn entity_target(value: &Tag) -> Result<(), String> {
    enum_name(
        value,
        &[
            "this",
            "attacker",
            "direct_attacker",
            "attacking_player",
            "target_entity",
            "interacting_entity",
        ],
        "Unknown entity target",
    )
}

/// A required entity-target field.
fn entity_target_field(map: &Compound, key: &str) -> Result<(), String> {
    entity_target(get(map, key).expect("required field"))
}

/// A holder-set field (`enchant_randomly`/`set_instrument` `options`):
/// one holder (an id or an inline holder map), a `#tag`, or a list of
/// holders (id strings or inline holder maps) — the compact-list form
/// admits the single inline map exactly as the list form admits it as
/// an element, so rejecting `options:{...}` while accepting
/// `options:[{...}]` was a codec error on a valid value.
/// Presence/shape alone admitted `options:[5]` and
/// `options:"#"`; a `#tag` is only valid as the whole set, never as a
/// list element (as in `loot_table_holder_set`).
fn holder_set_field(map: &Compound, key: &str) -> Result<(), String> {
    let Some(value) = get(map, key) else {
        return Ok(());
    };
    match value {
        Tag::String(_) => {
            let name = as_string(value).unwrap_or_default();
            if name.starts_with('#') {
                match tag_id_error(&name) {
                    None => Ok(()),
                    Some(e) => Err(e),
                }
            } else if valid_type_id(&name) {
                Ok(())
            } else {
                Err(format!("Not a valid resource location: {name}"))
            }
        }
        // One inline holder, waved through like a compound list
        // element: no enchantment/instrument codec lives here.
        Tag::Compound(_) => Ok(()),
        Tag::List(items) => {
            for item in items {
                match item {
                    Tag::Compound(_) => {}
                    Tag::String(_) => {
                        let name = as_string(item).unwrap_or_default();
                        if name.starts_with('#') {
                            return Err("Not a tag id".into());
                        }
                        if !valid_type_id(&name) {
                            return Err(format!(
                                "Not a valid resource location: {name}"
                            ));
                        }
                    }
                    other => return Err(not_map(other)),
                }
            }
            Ok(())
        }
        other => Err(not_list(other)),
    }
}

/// An `ItemPredicate` map (a `filtered` function's `item_filter`, a
/// `match_tool` condition's `predicate`): shape alone admitted
/// `items:5` / `count:"x"`, which the loot owner then read as a
/// filter matching nothing (or, for `count`, everything) instead of
/// a codec error. `items` is an item holder set (one id, a `#tag`,
/// or a list of ids — items have no inline holder form, and a
/// `#tag` is whole-set only), `count` a plain int range,
/// `components` a component map and `predicates` a map keyed by
/// sub-predicate ids.
fn item_predicate(t: &Tag) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    match get(map, "items") {
        None => {}
        Some(Tag::String(_)) => {
            let name = as_string(get(map, "items").expect("checked")).unwrap_or_default();
            if name.starts_with('#') {
                if let Some(e) = tag_id_error(&name) {
                    return Err(e);
                }
            } else if !valid_type_id(&name) {
                return Err(format!("Not a valid resource location: {name}"));
            }
        }
        Some(Tag::List(items)) => {
            for item in items {
                match as_string(item) {
                    Some(name) if name.starts_with('#') => {
                        return Err("Not a tag id".into());
                    }
                    Some(name) if valid_type_id(&name) => {}
                    Some(name) => {
                        return Err(format!("Not a valid resource location: {name}"));
                    }
                    None => return Err("Not a string".into()),
                }
            }
        }
        Some(other) => return Err(not_list(other)),
    }
    match get(map, "count") {
        None => {}
        Some(count) if plain_int(count) => {}
        Some(Tag::Compound(bounds)) => {
            for key in ["min", "max"] {
                if let Some(bound) = get(bounds, key)
                    && !plain_int(bound)
                {
                    return Err("Not a number".into());
                }
            }
        }
        Some(other) => return Err(not_map(other)),
    }
    match get(map, "components") {
        None | Some(Tag::Compound(_)) => {}
        Some(other) => return Err(not_map(other)),
    }
    match get(map, "predicates") {
        None => Ok(()),
        Some(Tag::Compound(predicates)) => {
            for (id, _) in predicates.iter() {
                let id = id.to_string_lossy();
                if !valid_type_id(&id) {
                    return Err(format!("Not a valid resource location: {id}"));
                }
            }
            Ok(())
        }
        Some(other) => Err(not_map(other)),
    }
}

/// A `LevelBasedValue` (the `amount` of an `enchantment_level`
/// provider): a plain number, or a dispatched map (`linear`,
/// `constant`, `clamped`, `fraction`, `levels_squared`,
/// `exponent`, `lookup` — the forms the loot owner's
/// `level_value` reads). Decoding `amount` as another number
/// provider rejected the valid `linear` form as an unknown
/// provider type and admitted a `uniform` provider instead.
fn level_based_value(t: &Tag) -> Result<(), String> {
    if is_number(t) {
        return Ok(());
    }
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    let Some(ty) = get(map, "type") else {
        return Err(no_key("type", t));
    };
    let Some(name) = as_string(ty) else {
        return Err("Not a string".into());
    };
    // The type is a dispatched registry id, so it must parse as one
    // before the custom-namespace pass below: `vanilla_path` alone
    // returned `None` for `""`, `":"` and `"minecraft:"` (empty path)
    // and for any malformed namespace (`"Not Valid:linear"`), and
    // each decoded as a valid custom type instead of a codec error.
    let Some(id) = parse_type_id(&name) else {
        return Err(format!("Not a valid resource location: {name}"));
    };
    // A custom-namespace type may live in a registry not supplied.
    let Some(path) = vanilla_path(&id) else {
        return Ok(());
    };
    let child = |key: &str| level_based_value(get(map, key).expect("required field"));
    let number = |key: &str| match get(map, key).expect("required field") {
        value if is_number(value) => Ok(()),
        _ => Err("Not a number".into()),
    };
    match path {
        "linear" => {
            require(map, t, &["per_level_above_first", "base"])?;
            child("base")?;
            child("per_level_above_first")
        }
        "constant" => {
            require(map, t, &["value"])?;
            child("value")
        }
        "clamped" => {
            require(map, t, &["max", "min", "value"])?;
            child("value")?;
            number("min")?;
            number("max")
        }
        "fraction" => {
            require(map, t, &["denominator", "numerator"])?;
            child("numerator")?;
            child("denominator")
        }
        "levels_squared" => match get(map, "added") {
            Some(_) => number("added"),
            None => Ok(()),
        },
        "exponent" => {
            require(map, t, &["power", "base"])?;
            child("base")?;
            child("power")
        }
        "lookup" => {
            require(map, t, &["fallback", "values"])?;
            for value in list_field(map, "values")? {
                if !is_number(value) {
                    return Err("Not a number".into());
                }
            }
            child("fallback")
        }
        other => Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:level_based_value_type]: minecraft:{other}"
        )),
    }
}

/// The required fields of each context number provider type, in the
/// order DataFixerUpper reports them missing (the reverse of the record's),
/// and the nested providers those fields hold: presence alone let
/// `{type:"add",inputs:[{}]}`, `{type:"uniform",min:{type:"uniform"},max:5}`
/// and `{type:"constant",value:"x"}` decode, where a bare predicate or
/// modifier type already could not. Child providers decode through the
/// same registry (a plain number is the constant form), so a malformed
/// child reports its own codec error. `number_dispatcher` cases
/// (`{condition, value}`, optional `default` — the `provider`/
/// `fallback` spellings this used to require are not codec fields,
/// so every valid dispatcher was rejected and the invalid form
/// decoded), `weighted_list`
/// distribution entries (`{data, weight}`, the `WeightedList` codec:
/// non-negative weights, positive total, at most 8192 entries) and
/// `score`'s fields decode the same way.
fn provider_fields(
    id: &str,
    map: &Compound,
    t: &Tag,
    reg: &Registries,
    registry: &str,
) -> Result<(), String> {
    // A required child provider, decoded after the missing-field check so
    // a missing field still reports in DataFixerUpper's order.
    let child = |key: &str| decode(registry, get(map, key).expect("required field"), reg);
    match id.trim_start_matches("minecraft:") {
        "uniform" => {
            require(map, t, &["max", "min"])?;
            child("min")?;
            child("max")
        }
        "constant" => {
            require(map, t, &["value"])?;
            // The constant's value is a plain number, not another
            // provider: recursing through `child` admitted
            // `{type:"constant",value:{type:"uniform",min:1,max:2}}`.
            let value = get(map, "value").expect("required field");
            let plain = if registry == "minecraft:context_int_provider" {
                plain_int(value)
            } else {
                is_number(value)
            };
            if plain {
                Ok(())
            } else {
                Err("Not a number".into())
            }
        }
        "binomial" => {
            require(map, t, &["p", "n"])?;
            child("n")?;
            // `p` is a float provider even inside an int provider:
            // decoding it through the int registry rejected the plain
            // `p:0.5` form outright.
            decode(
                "minecraft:context_float_provider",
                get(map, "p").expect("required field"),
                reg,
            )
        }
        "add" | "mul" | "avg" | "max" | "min" | "length" => {
            require(map, t, &["inputs"])?;
            let inputs = get(map, "inputs").expect("required field");
            // `inputs` is a holder set of providers: a list, one
            // holder (a provider id or one inline provider map), or
            // a `#tag` naming them. The single inline map is the
            // compact-list form of the one-element list, so it
            // decodes through the same registry instead of failing
            // as `Not a list`; a plain number is still neither form.
            if let Tag::Compound(_) = inputs {
                return decode(registry, inputs, reg);
            }
            if let Tag::String(_) = inputs {
                let name = as_string(inputs).unwrap_or_default();
                return if name.starts_with('#') {
                    match tag_id_error(&name) {
                        None => Ok(()),
                        Some(e) => Err(e),
                    }
                } else if valid_type_id(&name) {
                    Ok(())
                } else {
                    Err(format!("Not a valid resource location: {name}"))
                };
            }
            let Tag::List(inputs) = inputs else {
                return Err(not_list(inputs));
            };
            inputs.iter().try_for_each(|input| decode(registry, input, reg))
        }
        "sub" | "div" | "mod" | "floor_div" | "floor_mod" => {
            require(map, t, &["right", "left"])?;
            child("left")?;
            child("right")
        }
        "pow" => {
            require(map, t, &["exponent", "base"])?;
            child("base")?;
            child("exponent")
        }
        "from_float" | "from_int" => {
            require(map, t, &["input"])?;
            // The conversion providers wrap the other numeric kind.
            let inner = if id.ends_with("from_float") {
                "minecraft:context_float_provider"
            } else {
                "minecraft:context_int_provider"
            };
            decode(inner, get(map, "input").expect("required field"), reg)
        }
        "abs" | "negate" | "floor" | "ceil" | "round" | "sqrt" | "sin" | "cos"
        | "truncate" => {
            require(map, t, &["input"])?;
            child("input")
        }
        "conditional" => {
            require(map, t, &["on_true", "condition"])?;
            // The condition is a loot predicate holder: an inline
            // map or a predicate id string (the form vanilla data
            // writes, e.g. `"minecraft:block/fast_cooking"`); any
            // other shape is a codec error, not an accepted
            // condition.
            decode(
                "minecraft:predicate",
                get(map, "condition").expect("required field"),
                reg,
            )?;
            child("on_true")?;
            match get(map, "on_false") {
                Some(on_false) => decode(registry, on_false, reg),
                None => Ok(()),
            }
        }
        "number_dispatcher" => {
            require(map, t, &["cases"])?;
            for case in list_field(map, "cases")? {
                let Tag::Compound(case_map) = case else {
                    return Err(not_map(case));
                };
                require(case_map, case, &["value", "condition"])?;
                decode(
                    "minecraft:predicate",
                    get(case_map, "condition").expect("required field"),
                    reg,
                )?;
                decode(
                    registry,
                    get(case_map, "value").expect("required field"),
                    reg,
                )?;
            }
            match get(map, "default") {
                Some(default) => decode(registry, default, reg),
                None => Ok(()),
            }
        }
        "weighted_list" => {
            require(map, t, &["distribution"])?;
            let entries = list_field(map, "distribution")?;
            if entries.len() > 8192 {
                return Err("Weighted list exceeds the codec size limit".into());
            }
            let mut total: i64 = 0;
            for entry in entries {
                let Tag::Compound(entry_map) = entry else {
                    return Err(not_map(entry));
                };
                require(entry_map, entry, &["weight", "data"])?;
                decode(
                    registry,
                    get(entry_map, "data").expect("required field"),
                    reg,
                )?;
                let weight = get(entry_map, "weight").expect("required field");
                // `WeightedList`'s weight is a plain int codec, not a
                // provider: `plain_count` also admitted
                // `weight:{type:"constant",value:1}`.
                let Some(weight) = plain_int_value(weight) else {
                    return Err("Not a number".into());
                };
                if weight < 0 {
                    return Err(format!(
                        "Value must be within range [0;2147483647]: {weight}"
                    ));
                }
                total += i64::from(weight);
                if total > i64::from(i32::MAX) {
                    return Err(
                        "Total weight exceeds the codec maximum 2147483647".into(),
                    );
                }
            }
            if total == 0 {
                return Err("Weighted list has no positive weight".into());
            }
            Ok(())
        }
        "enchantment_level" => {
            require(map, t, &["amount"])?;
            // `amount` is a level-based value, not a provider.
            level_based_value(get(map, "amount").expect("required field"))
        }
        "score" => {
            require(map, t, &["score", "target"])?;
            string_field(map, "score")?;
            // The target is an entity-target name, a fixed-name map
            // (`{name: <string>}`), or the dispatched form
            // (`{type:"fixed",name}` / `{type:"context",target}`):
            // an empty or non-string name named no score holder.
            let target = get(map, "target").expect("required field");
            match target {
                Tag::Compound(fixed) => match get(fixed, "type") {
                    Some(kind) => match kind {
                        Tag::String(name) if name == "fixed" => {
                            require(fixed, target, &["name"])?;
                            string_field(fixed, "name")?;
                        }
                        Tag::String(name) if name == "context" => {
                            require(fixed, target, &["target"])?;
                            entity_target_field(fixed, "target")?;
                        }
                        Tag::String(name) => {
                            return Err(format!(
                                "Unknown score target type: {}",
                                name.to_string_lossy()
                            ));
                        }
                        _ => return Err("Not a string".into()),
                    },
                    None => {
                        require(fixed, target, &["name"])?;
                        string_field(fixed, "name")?;
                    }
                },
                value @ Tag::String(_) => entity_target(value)?,
                other => return Err(not_map(other)),
            }
            // Optional `fallback` is a provider of the same family:
            // unchecked, `fallback:{}` decoded and silently read
            // as the default 0.
            if let Some(fallback) = get(map, "fallback") {
                decode(registry, fallback, reg)?;
            }
            match get(map, "scale") {
                Some(scale) => decode("minecraft:context_float_provider", scale, reg),
                None => Ok(()),
            }
        }
        "storage" => {
            require(map, t, &["path", "storage"])?;
            id_field(map, "storage")?;
            string_field(map, "path")?;
            match get(map, "fallback") {
                Some(fallback) => decode(registry, fallback, reg),
                None => Ok(()),
            }
        }
        "environment_attribute" => {
            require(map, t, &["attribute"])?;
            id_field(map, "attribute")
        }
        _ => Ok(()),
    }
}
/// `TagKey.hashedCodec`'s id check: a `#` prefix alone is not a tag; the
/// remainder must be a valid resource location with a non-empty path
/// (`parse_identifier` alone admits `""` and `"minecraft:"`).
fn tag_id_error(s: &str) -> Option<String> {
    let rest = s.strip_prefix('#')?;
    if valid_type_id(rest) {
        None
    } else {
        Some(format!("Not a valid resource location: {rest}"))
    }
}

/// A holder list codec: a single element, a `#tag`, or a list.
/// The single-element branch is decoded exactly once and its error
/// reused for the trailing either branch: re-decoding `t` there
/// doubled the work at every nesting level (a nested `slot_source`
/// holder chain re-enters this function per level, so an invalid
/// innermost value was decoded 2^depth times instead of once per
/// level; the either error text still duplicates per level, as
/// vanilla's format requires).
/// A list is decoded item-first: attempting the single-element
/// branch on the whole list first made `dispatch` serialise the
/// entire list to SNBT for its `Not a map` error (`not_map`), an
/// allocation proportional to the list that a valid list form —
/// the common `functions:[...]` shape of every loot decode — then
/// threw away. The whole-list attempt still runs when an item
/// fails (it could admit the list as one element, and its error
/// heads the either text), so results and error text are unchanged.
fn element_or_list(t: &Tag, element: &dyn Fn(&Tag) -> Result<(), String>) -> Result<(), String> {
    if let Tag::List(items) = t {
        let errors: Vec<String> = items.iter().filter_map(|i| element(i).err()).collect();
        if errors.is_empty() {
            return Ok(());
        }
        let first = match element(t) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        let last = first.clone();
        // A list is not a string, so the tag branch's error is fixed.
        return Err(either(
            first,
            either("Not a string".into(), either(errors.join("; "), last)),
        ));
    }
    let first = match element(t) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    let tag_ref = match t {
        Tag::String(_) if is_tag_ref(t) => {
            match tag_id_error(&as_string(t).unwrap_or_default()) {
                None => return Ok(()),
                Some(e) => e,
            }
        }
        Tag::String(_) => "Not a tag id".to_owned(),
        _ => "Not a string".to_owned(),
    };
    let last = first.clone();
    Err(either(first, either(tag_ref, either(not_list(t), last))))
}

/// CompositeLootItemCondition.createCodec / InvertedLootItemCondition:
/// required inline combinator children must decode before command execution.
fn predicate_fields(id: &str, map: &Compound, t: &Tag, reg: &Registries) -> Result<(), String> {
    match id.trim_start_matches("minecraft:") {
        "all_of" | "any_of" => {
            require(map, t, &["terms"])?;
            let terms = get(map, "terms").expect("required field");
            let Tag::List(terms) = terms else {
                return Err(not_list(terms));
            };
            for term in terms {
                decode("minecraft:predicate", term, reg)?;
            }
            Ok(())
        }
        "inverted" => {
            require(map, t, &["term"])?;
            decode(
                "minecraft:predicate",
                get(map, "term").expect("required field"),
                reg,
            )
        }
        // Required fields of the other loot-condition codecs, in the
        // reverse-record order DataFixerUpper reports them missing (as in
        // `provider_fields`). Types whose fields are all optional
        // (`killed_by_player`, `match_tool`, `survives_explosion`,
        // `weather_check`) and unknown types stay accepted here.
        "random_chance" => {
            require(map, t, &["chance"])?;
            decode(
                "minecraft:context_float_provider",
                get(map, "chance").expect("required field"),
                reg,
            )
        }
        "entity_properties" => {
            require(map, t, &["predicate", "entity"])?;
            entity_target_field(map, "entity")?;
            map_field(map, "predicate")
        }
        "entity_scores" => {
            require(map, t, &["scores", "entity"])?;
            entity_target_field(map, "entity")?;
            let Tag::Compound(scores) = get(map, "scores").expect("required field") else {
                return Err(not_map(get(map, "scores").expect("required field")));
            };
            // Each score is an IntRange: a plain int or `{min?, max?}`.
            for (_, range) in scores.iter() {
                match range {
                    _ if plain_int(range) => {}
                    Tag::Compound(bounds) => {
                        for key in ["min", "max"] {
                            if let Some(bound) = get(bounds, key)
                                && !plain_int(bound)
                            {
                                return Err("Not a number".into());
                            }
                        }
                    }
                    other => return Err(not_map(other)),
                }
            }
            Ok(())
        }
        "damage_source_properties" | "location_check" => {
            require(map, t, &["predicate"])?;
            map_field(map, "predicate")
        }
        "block_state_property" => {
            require(map, t, &["block"])?;
            id_field(map, "block")?;
            match get(map, "properties") {
                // Property values are state-value strings: a numeric
                // value matched no state and silently never held.
                Some(Tag::Compound(properties)) => {
                    for (_, value) in properties.iter() {
                        if !matches!(value, Tag::String(_)) {
                            return Err("Not a string".into());
                        }
                    }
                    Ok(())
                }
                None => Ok(()),
                Some(other) => Err(not_map(other)),
            }
        }
        "reference" => {
            require(map, t, &["name"])?;
            id_field(map, "name")
        }
        // All-optional codecs: the optional fields still decode.
        "weather_check" => {
            bool_field(map, "raining")?;
            bool_field(map, "thundering")
        }
        "match_tool" => match get(map, "predicate") {
            Some(predicate) => item_predicate(predicate),
            None => Ok(()),
        },
        // KilledByPlayerCondition's only field is optional `inverse`.
        "killed_by_player" => bool_field(map, "inverse"),
        "table_bonus" => {
            require(map, t, &["chances", "enchantment"])?;
            id_field(map, "enchantment")?;
            let chances = get(map, "chances").expect("required field");
            let Tag::List(chances) = chances else {
                return Err(not_list(chances));
            };
            chances.iter().try_for_each(|chance| {
                decode("minecraft:context_float_provider", chance, reg)
            })
        }
        "random_chance_with_enchanted_bonus" => {
            require(map, t, &["enchanted_chance", "unenchanted_chance", "enchantment"])?;
            id_field(map, "enchantment")?;
            for key in ["unenchanted_chance", "enchanted_chance"] {
                decode(
                    "minecraft:context_float_provider",
                    get(map, key).expect("required field"),
                    reg,
                )?;
            }
            Ok(())
        }
        "time_check" => {
            require(map, t, &["value"])?;
            // `value` is a `MinMaxBounds.Ints` range (as in
            // `limit_count`), not an int provider: decoding it as a
            // provider rejected the valid `value:{min:0,max:12000}`
            // form (a range map carries no provider `type`) and
            // admitted a provider map such as
            // `value:{type:"uniform",min:1,max:2}` instead. A bare
            // plain int is the exact-value form; range bounds are
            // int providers when present.
            let value = get(map, "value").expect("required field");
            if !plain_int(value) {
                let Tag::Compound(range) = value else {
                    return Err(either(not_map(value), "Not a number".into()));
                };
                if get(range, "type").is_some() {
                    return Err(format!("Not a valid time range: {}", snbt(value)));
                }
                for key in ["min", "max"] {
                    if let Some(bound) = get(range, key) {
                        decode("minecraft:context_int_provider", bound, reg)?;
                    }
                }
            }
            match get(map, "period") {
                Some(period) if !plain_int(period) => Err("Not a number".into()),
                _ => Ok(()),
            }
        }
        "value_check" => {
            require(map, t, &["range", "value"])?;
            decode(
                "minecraft:context_float_provider",
                get(map, "value").expect("required field"),
                reg,
            )?;
            // FloatRange bounds are float providers when present.
            let Tag::Compound(range) = get(map, "range").expect("required field") else {
                return Err(not_map(get(map, "range").expect("required field")));
            };
            for key in ["min", "max"] {
                if let Some(bound) = get(range, key) {
                    decode("minecraft:context_float_provider", bound, reg)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `Feature.DIRECT_CODEC`: validates the feature `type` against
/// `minecraft:worldgen/feature_type` (the shared `dispatch`, with
/// its built-in fallback list) and checks required configuration
/// keys with DataFixerUpper error formatting. The type's fields sit
/// beside `type` in the same map (there is no `config` wrapper), so
/// a missing one names the whole map.
fn check_feature(tag: &Tag, reg: &Registries) -> Result<(), String> {
    dispatch(tag, reg, "minecraft:worldgen/feature_type", &|id, map, t| {
        if id == "minecraft:simple_block" {
            // `to_place` is a dispatched BlockStateProvider map:
            // presence alone admitted `to_place:5`.
            if get(map, "to_place").is_none() {
                return Err(no_key("to_place", t));
            }
            map_field(map, "to_place")?;
        }
        Ok(())
    })
}

fn dfu_feature_error(tag: &Tag, msg: &str) -> String {
    if let Some(field) = msg.strip_prefix("invalid world generation field: ") {
        if field == "basic feature type"
            && let Some(Tag::String(s)) = tag_get(tag, "type")
        {
            let raw = s.to_string_lossy();
            let full = if raw.contains(':') {
                raw
            } else {
                format!("minecraft:{raw}")
            };
            return format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:worldgen/feature_type]: {full}"
            );
        }
        if matches!(tag, Tag::Compound(c) if get(c, field).is_none()) {
            return no_key(field, tag);
        }
    }
    msg.to_owned()
}

/// A text component's outer shape: string, map or list of components.
/// The list form's elements are components themselves, so they decode
/// recursively: accepting any list admitted `name:[5]` / `lore:[[5]]`
/// (a number is no component at any nesting level).
fn component_shape(t: &Tag) -> Result<(), String> {
    match t {
        Tag::String(_) | Tag::Compound(_) => Ok(()),
        Tag::List(items) => items.iter().try_for_each(component_shape),
        other => Err(not_map(other)),
    }
}

/// A dialog `ActionButton`: a map whose `label` is a text component
/// (`tooltip` likewise, `width` a plain int). Presence of the field
/// alone admitted `yes:5` / `yes:{}` in a confirmation dialog.
fn action_button(t: &Tag) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    require(map, t, &["label"])?;
    component_shape(get(map, "label").expect("required field"))?;
    if let Some(tooltip) = get(map, "tooltip") {
        component_shape(tooltip)?;
    }
    match get(map, "width") {
        Some(width) if !plain_int(width) => Err("Not a number".into()),
        _ => Ok(()),
    }
}

/// Required fields of the loot-function codecs, and the nested functions
/// of the combinators (`sequence`, `filtered`): a bare `{type:"set_count"}`
/// or a sequence holding one must not decode, just as a bare predicate
/// type must not. Types whose fields are all optional (`enchant_randomly`,
/// `exploration_map`, `set_custom_model_data`, `set_name`) or none
/// (`discard`, `furnace_smelt`) and unknown types stay accepted here;
/// component-patch contents are checked by `validate_modifier_patches`.
/// The `ListOperation` fields a loot function carries beside its
/// values (`set_lore`, the book-page functions): `mode` is one of
/// the operation names and `offset`/`size` are non-negative plain
/// ints. Unchecked, a bogus mode silently read as `replace_all` in
/// the loot owner and a negative offset as 0.
fn list_operation_fields(map: &Compound) -> Result<(), String> {
    if let Some(value) = get(map, "mode") {
        enum_name(
            value,
            &["replace_all", "append", "insert", "replace_section"],
            "Unknown list operation mode",
        )?;
    }
    for key in ["offset", "size"] {
        if let Some(value) = get(map, key) {
            match plain_int_value(value) {
                Some(v) if v >= 0 => {}
                Some(v) => {
                    return Err(format!("Value must be within range [0;2147483647]: {v}"));
                }
                None => return Err("Not a number".into()),
            }
        }
    }
    Ok(())
}

fn modifier_fields(id: &str, map: &Compound, t: &Tag, reg: &Registries) -> Result<(), String> {
    // Every loot function's base codec carries optional `conditions`:
    // decode them (a malformed condition is a codec error, not a
    // silently unconditional function) before the type's own fields.
    if let Some(conditions) = get(map, "conditions") {
        let Tag::List(conditions) = conditions else {
            return Err(not_list(conditions));
        };
        for condition in conditions {
            decode("minecraft:predicate", condition, reg)?;
        }
    }
    match id.trim_start_matches("minecraft:") {
        "sequence" => {
            require(map, t, &["functions"])?;
            let functions = get(map, "functions").expect("required field");
            let Tag::List(functions) = functions else {
                return Err(not_list(functions));
            };
            for function in functions {
                dispatch(function, reg, "minecraft:loot_function_type", &|id, map, t| {
                    modifier_fields(id, map, t, reg)
                })?;
            }
            Ok(())
        }
        "filtered" => {
            require(map, t, &["item_filter"])?;
            // The filter is an ItemPredicate (as `match_tool`'s
            // predicate decodes): `item_filter:5` is not one, and
            // neither is `{items:5}`.
            item_predicate(get(map, "item_filter").expect("required field"))?;
            for branch in ["on_pass", "on_fail"].into_iter().filter_map(|k| get(map, k)) {
                dispatch(branch, reg, "minecraft:loot_function_type", &|id, map, t| {
                    modifier_fields(id, map, t, reg)
                })?;
            }
            Ok(())
        }
        "set_components" => {
            require(map, t, &["components"])?;
            match get(map, "components").expect("required field") {
                Tag::Compound(_) => Ok(()),
                other => Err(not_map(other)),
            }
        }
        // The count/damage fields are context number providers: decode
        // them through their provider registry, not mere presence, so
        // `{type:"set_count",count:{type:"uniform"}}` is a codec error
        // on the production `/item modify` path instead of silently
        // contributing no count.
        "set_count" => {
            require(map, t, &["count"])?;
            bool_field(map, "add")?;
            decode(
                "minecraft:context_int_provider",
                get(map, "count").expect("required field"),
                reg,
            )
        }
        "set_damage" => {
            require(map, t, &["damage"])?;
            bool_field(map, "add")?;
            decode(
                "minecraft:context_float_provider",
                get(map, "damage").expect("required field"),
                reg,
            )
        }
        "limit_count" => {
            require(map, t, &["limit"])?;
            let limit = get(map, "limit").expect("required field");
            // `MinMaxBounds.Ints` also reads a bare number: an exact
            // count, not an unbounded range (the loot owner applies
            // it that way), so `limit:5` decodes; a bare non-integer
            // (`limit:2.5`) is neither form.
            if plain_int(limit) {
                return Ok(());
            }
            let Tag::Compound(limit) = limit else {
                return Err(either(not_map(limit), "Not a number".into()));
            };
            // IntRange bounds are int providers when present; a
            // malformed bound is a codec error, not an ignored cap.
            for key in ["min", "max"] {
                if let Some(bound) = get(limit, key) {
                    decode("minecraft:context_int_provider", bound, reg)?;
                }
            }
            Ok(())
        }
        // Loot number providers are float providers: presence alone
        // admitted `levels:"x"` / a bare nested provider here.
        "enchant_with_levels" => {
            require(map, t, &["levels"])?;
            // Optional `options` is the same enchantment holder set
            // `enchant_randomly` checks: unchecked, `options:[5]`
            // decoded and the loot owner silently rolled from an
            // empty pool instead of reporting a codec error.
            holder_set_field(map, "options")?;
            decode(
                "minecraft:context_float_provider",
                get(map, "levels").expect("required field"),
                reg,
            )
        }
        "set_enchantments" => {
            require(map, t, &["enchantments"])?;
            bool_field(map, "add")?;
            let Tag::Compound(enchantments) =
                get(map, "enchantments").expect("required field")
            else {
                return Err(not_map(get(map, "enchantments").expect("required field")));
            };
            // Keys are enchantment ids, levels are float providers.
            for (id, level) in enchantments.iter() {
                let id = id.to_string_lossy();
                if !valid_type_id(&id) {
                    return Err(format!("Not a valid resource location: {id}"));
                }
                decode("minecraft:context_float_provider", level, reg)?;
            }
            Ok(())
        }
        "set_potion" => {
            require(map, t, &["id"])?;
            id_field(map, "id")
        }
        "set_stew_effect" => {
            require(map, t, &["effects"])?;
            // Each effect is `{type: <mob effect id>, duration?: int}`.
            for effect in list_field(map, "effects")? {
                let Tag::Compound(effect_map) = effect else {
                    return Err(not_map(effect));
                };
                require(effect_map, effect, &["type"])?;
                id_field(effect_map, "type")?;
                if let Some(duration) = get(effect_map, "duration")
                    && !plain_int(duration)
                {
                    return Err("Not a number".into());
                }
            }
            Ok(())
        }
        "set_ominous_bottle_amplifier" => {
            require(map, t, &["amplifier"])?;
            decode(
                "minecraft:context_float_provider",
                get(map, "amplifier").expect("required field"),
                reg,
            )
        }
        "apply_bonus" => {
            require(map, t, &["formula", "enchantment"])?;
            id_field(map, "enchantment")?;
            // The formula is an id string (the loot owner reads it
            // with `as_str`, so a dispatched-map form silently did
            // nothing there), and a vanilla formula is one of the
            // three bonus formulas; a custom-namespace formula may
            // come from a registry not supplied. A bare path and
            // the `:path` form name the `minecraft:` formula too
            // (`Identifier.parse` defaults the namespace), so
            // checking only the `minecraft:` prefix let
            // `formula:"bogus"` / `formula:":bogus"` decode.
            // Read once: `id_field` plus a second `as_string` for
            // the vanilla check below allocated the formula text
            // twice (and its canonical id a third time).
            let Some(formula) = as_string(get(map, "formula").expect("required field"))
            else {
                return Err("Not a string".into());
            };
            if !valid_type_id(&formula) {
                return Err(format!("Not a valid resource location: {formula}"));
            }
            if let Some(path) = vanilla_path(&formula)
                && !matches!(
                    path,
                    "ore_drops" | "uniform_bonus_count" | "binomial_with_bonus_count"
                )
            {
                return Err(format!(
                    "Unknown registry key in ResourceKey[minecraft:root / minecraft:bonus_count_formula_type]: minecraft:{path}"
                ));
            }
            // `parameters` is the formula's own map: the numeric
            // fields the owner reads must be numbers, not silently
            // defaulted (`bonusMultiplier:"x"` rolled as 1).
            match get(map, "parameters") {
                None => Ok(()),
                Some(Tag::Compound(params)) => {
                    for key in ["bonusMultiplier", "extra"] {
                        if let Some(value) = get(params, key)
                            && !plain_int(value)
                        {
                            return Err("Not a number".into());
                        }
                    }
                    match get(params, "probability") {
                        Some(value) if !is_number(value) => {
                            Err("Not a number".into())
                        }
                        _ => Ok(()),
                    }
                }
                Some(other) => Err(not_map(other)),
            }
        }
        "copy_name" => {
            require(map, t, &["source"])?;
            entity_target_field(map, "source")
        }
        "copy_components" => {
            require(map, t, &["source"])?;
            // The source is a context enum, not any string: an
            // entity target, `block_entity`, or `tool`. Checking
            // only stringness admitted `source:"bogus"`, which
            // decoded and then copied from no source at all.
            enum_name(
                get(map, "source").expect("required field"),
                &[
                    "block_entity",
                    "tool",
                    "this",
                    "attacker",
                    "direct_attacker",
                    "attacking_player",
                    "target_entity",
                    "interacting_entity",
                ],
                "Unknown copy components source",
            )?;
            // Optional include/exclude are lists of component type ids.
            for key in ["include", "exclude"] {
                if get(map, key).is_some() {
                    for component in list_field(map, key)? {
                        match as_string(component) {
                            Some(name) if valid_type_id(&name) => {}
                            Some(name) => {
                                return Err(format!(
                                    "Not a valid resource location: {name}"
                                ));
                            }
                            None => return Err("Not a string".into()),
                        }
                    }
                }
            }
            Ok(())
        }
        "copy_custom_data" => {
            require(map, t, &["ops", "target", "source"])?;
            string_field(map, "source")?;
            string_field(map, "target")?;
            // Each op is `{source, target, op}` with `op` one of
            // replace/merge/append: presence of the list alone
            // admitted `ops:[5]` and `op:"bogus"`.
            for op in list_field(map, "ops")? {
                let Tag::Compound(op_map) = op else {
                    return Err(not_map(op));
                };
                require(op_map, op, &["op", "target", "source"])?;
                string_field(op_map, "source")?;
                string_field(op_map, "target")?;
                enum_name(
                    get(op_map, "op").expect("required field"),
                    &["replace", "merge", "append"],
                    "Unknown copy operation",
                )?;
            }
            Ok(())
        }
        "copy_state" => {
            require(map, t, &["properties", "block"])?;
            id_field(map, "block")?;
            // Property names are strings.
            for property in list_field(map, "properties")? {
                if !matches!(property, Tag::String(_)) {
                    return Err("Not a string".into());
                }
            }
            Ok(())
        }
        "set_attributes" => {
            require(map, t, &["modifiers"])?;
            bool_field(map, "replace")?;
            // Each entry is `{attribute, modifier:{id, amount,
            // operation}, slots?}`: checking only a present
            // `amount` admitted `modifiers:[{}]`.
            for entry in list_field(map, "modifiers")? {
                let Tag::Compound(entry_map) = entry else {
                    return Err(not_map(entry));
                };
                require(entry_map, entry, &["modifier", "attribute"])?;
                id_field(entry_map, "attribute")?;
                let modifier = get(entry_map, "modifier").expect("required field");
                let Tag::Compound(modifier_map) = modifier else {
                    return Err(not_map(modifier));
                };
                require(modifier_map, modifier, &["operation", "amount", "id"])?;
                id_field(modifier_map, "id")?;
                if !is_number(get(modifier_map, "amount").expect("required field")) {
                    return Err("Not a number".into());
                }
                enum_name(
                    get(modifier_map, "operation").expect("required field"),
                    &["add_value", "add_multiplied_base", "add_multiplied_total"],
                    "Unknown attribute operation",
                )?;
                // `slots` is one equipment-slot-group name or a list
                // of them; the group codec admits only its serialized
                // names, so `slots:"bogus"` is a codec error, not a
                // modifier silently applying in no slot.
                let slot_group = |slot: &Tag| {
                    enum_name(
                        slot,
                        &[
                            "any", "mainhand", "offhand", "hand", "feet", "legs",
                            "chest", "head", "armor", "body", "saddle",
                        ],
                        "Unknown equipment slot group",
                    )
                };
                match get(entry_map, "slots") {
                    None => {}
                    Some(Tag::List(slots)) => {
                        for slot in slots {
                            slot_group(slot)?;
                        }
                    }
                    Some(slot) => slot_group(slot)?,
                }
            }
            Ok(())
        }
        // All-optional fields, but they still decode: the title is a
        // filterable string (`"x"` or `{raw, filtered?}`), the
        // author a string, and generation is the written-book
        // codec's 0..=3.
        "set_book_cover" => {
            match get(map, "title") {
                None | Some(Tag::String(_)) => {}
                Some(Tag::Compound(title)) => {
                    require(title, get(map, "title").expect("checked"), &["raw"])?;
                    string_field(title, "raw")?;
                    if get(title, "filtered").is_some() {
                        string_field(title, "filtered")?;
                    }
                }
                Some(other) => return Err(not_map(other)),
            }
            if get(map, "author").is_some() {
                string_field(map, "author")?;
            }
            match get(map, "generation") {
                None => Ok(()),
                // A plain int, not a provider: `plain_count` would
                // also admit a constant-provider map here.
                Some(value) if plain_int(value) => {
                    let generation =
                        plain_int_value(value).expect("plain_int checked");
                    if (0..=3).contains(&generation) {
                        Ok(())
                    } else {
                        Err(format!(
                            "Value must be within range [0;3]: {generation}"
                        ))
                    }
                }
                Some(_) => Err("Not a number".into()),
            }
        }
        "set_contents" => {
            require(map, t, &["entries"])?;
            // Entries are loot pool entries: decode each through the
            // single entry owner, never wave the list through.
            for entry in list_field(map, "entries")? {
                loot_entry_references(entry, reg)?;
            }
            Ok(())
        }
        "set_instrument" => {
            require(map, t, &["options"])?;
            holder_set_field(map, "options")
        }
        "toggle_tooltips" => {
            require(map, t, &["toggles"])?;
            // Component type id -> boolean; neither side waves through.
            let Tag::Compound(toggles) = get(map, "toggles").expect("required field")
            else {
                return Err(not_map(get(map, "toggles").expect("required field")));
            };
            for (component, shown) in toggles.iter() {
                let component = component.to_string_lossy();
                if !valid_type_id(&component) {
                    return Err(format!(
                        "Not a valid resource location: {component}"
                    ));
                }
                if !matches!(shown, Tag::Byte(0 | 1)) {
                    return Err(format!("Not a boolean: {}", snbt(shown)));
                }
            }
            Ok(())
        }
        "set_item" => {
            require(map, t, &["item"])?;
            id_field(map, "item")
        }
        "set_custom_data" => {
            require(map, t, &["tag"])?;
            // `TagParser.LENIENT_CODEC`: the tag is a compound or
            // its SNBT text (the form the loot owner reads via
            // `compound_json`); requiring a map rejected the valid
            // `tag:"{a:1b}"`, while a string that is not exactly
            // one compound (trailing garbage included) is a codec
            // error, not a silently unmerged tag.
            let tag = get(map, "tag").expect("required field");
            match tag {
                Tag::Compound(_) => Ok(()),
                Tag::String(_) => {
                    let text = as_string(tag).unwrap_or_default();
                    match horizon_core::nbt::parse_snbt(&text) {
                        Ok((Tag::Compound(_), used))
                            if text[used..].trim().is_empty() =>
                        {
                            Ok(())
                        }
                        _ => Err(not_map(tag)),
                    }
                }
                other => Err(not_map(other)),
            }
        }
        "set_lore" => {
            require(map, t, &["lore"])?;
            list_operation_fields(map)?;
            // Lore lines are text components: string, map or list.
            for line in list_field(map, "lore")? {
                component_shape(line)?;
            }
            Ok(())
        }
        "set_banner_pattern" => {
            require(map, t, &["patterns"])?;
            // Each pattern is `{pattern: <id>, color: <dye name>}`.
            for pattern in list_field(map, "patterns")? {
                let Tag::Compound(pattern_map) = pattern else {
                    return Err(not_map(pattern));
                };
                require(pattern_map, pattern, &["color", "pattern"])?;
                id_field(pattern_map, "pattern")?;
                // The color is a dye-color enum name: `color:"bogus"`
                // is a codec error, not a pattern in no color.
                enum_name(
                    get(pattern_map, "color").expect("required field"),
                    &[
                        "white", "orange", "magenta", "light_blue", "yellow",
                        "lime", "pink", "gray", "light_gray", "cyan", "purple",
                        "blue", "brown", "green", "red", "black",
                    ],
                    "Unknown dye color",
                )?;
            }
            Ok(())
        }
        "set_written_book_pages" | "set_writable_book_pages" => {
            require(map, t, &["pages"])?;
            list_operation_fields(map)?;
            // Pages are filterable values: the value itself, or a
            // `{raw, filtered?}` map whose raw is that value.
            for page in list_field(map, "pages")? {
                let value = match page {
                    Tag::Compound(page_map) if get(page_map, "raw").is_some() => {
                        get(page_map, "raw").expect("checked")
                    }
                    other => other,
                };
                if id.ends_with("writable_book_pages") {
                    if !matches!(value, Tag::String(_)) {
                        return Err("Not a string".into());
                    }
                } else {
                    component_shape(value)?;
                }
            }
            Ok(())
        }
        "reference" => {
            require(map, t, &["name"])?;
            id_field(map, "name")
        }
        // All-optional codecs: the optional fields still decode.
        "enchant_randomly" => {
            holder_set_field(map, "options")?;
            // Optional `only_compatible` is a bool: unchecked, a
            // non-bool decoded and the loot owner silently defaulted
            // it to true.
            bool_field(map, "only_compatible")
        }
        "set_name" => {
            if let Some(name) = get(map, "name") {
                component_shape(name)?;
            }
            // `target` names the component written; `entity` is an
            // entity target. A bogus name in either is a codec
            // error, not a name written to a bogus component.
            if let Some(value) = get(map, "target") {
                enum_name(
                    value,
                    &["custom_name", "item_name"],
                    "Unknown name target",
                )?;
            }
            match get(map, "entity") {
                None => Ok(()),
                Some(value) => entity_target(value),
            }
        }
        "exploration_map" => {
            // `destination` is a structure tag (`TagKey.hashedCodec`,
            // default `#minecraft:on_treasure_maps` — the form the
            // loot owner reads and strips): checking it as a plain
            // id rejected every valid vanilla value. A bare id is
            // still admitted, as the owner accepts it too.
            if let Some(destination) = get(map, "destination") {
                match as_string(destination) {
                    Some(name) if name.starts_with('#') => {
                        if let Some(e) = tag_id_error(&name) {
                            return Err(e);
                        }
                    }
                    Some(name) if valid_type_id(&name) => {}
                    Some(name) => {
                        return Err(format!(
                            "Not a valid resource location: {name}"
                        ));
                    }
                    None => return Err("Not a string".into()),
                }
            }
            if get(map, "decoration").is_some() {
                id_field(map, "decoration")?;
            }
            for key in ["zoom", "search_radius"] {
                if let Some(value) = get(map, key)
                    && !plain_int(value)
                {
                    return Err("Not a number".into());
                }
            }
            // The codec field is `skip_existing_chunks` (the name
            // the loot owner reads): checking the nonexistent
            // `skip_existing_structures` let a non-bool value
            // decode and silently default to true there.
            bool_field(map, "skip_existing_chunks")
        }
        "set_custom_model_data" => {
            // Each list is a `ListOperation`: either the plain list
            // (replace-all shorthand) or `{mode?, offset?, size?,
            // values: [...]}` — the form the loot owner actually
            // applies. Checking only the plain list rejected the
            // operation form outright. Floats/colors are number
            // providers, flags booleans, strings strings.
            for key in ["floats", "flags", "strings", "colors"] {
                let Some(value) = get(map, key) else { continue };
                let values: &Vec<Tag> = match value {
                    Tag::List(values) => values,
                    Tag::Compound(op) => {
                        list_operation_fields(op)?;
                        require(op, value, &["values"])?;
                        list_field(op, "values")?
                    }
                    other => return Err(not_list(other)),
                };
                for entry in values {
                    let ok = match key {
                        "floats" => {
                            decode("minecraft:context_float_provider", entry, reg).is_ok()
                        }
                        "colors" => {
                            decode("minecraft:context_int_provider", entry, reg).is_ok()
                        }
                        "flags" => matches!(entry, Tag::Byte(0 | 1)),
                        _ => matches!(entry, Tag::String(_)),
                    };
                    if !ok {
                        return Err(format!("Not a valid {key} entry: {}", snbt(entry)));
                    }
                }
            }
            Ok(())
        }
        // Reverse-record order, as in `predicate_fields`.
        "enchanted_count_increase" => {
            require(map, t, &["count", "enchantment"])?;
            id_field(map, "enchantment")?;
            decode(
                "minecraft:context_float_provider",
                get(map, "count").expect("required field"),
                reg,
            )
        }
        _ => Ok(()),
    }
}

/// The holder-reference form of a holder codec value: a plain id
/// string naming a registry element (a provider, predicate or
/// item modifier written by reference, as vanilla data writes
/// them), checked against a populated registry exactly like the
/// loot-table holder. `None` when `t` is not a string.
fn holder_reference(t: &Tag, reg: &Registries, registry: &str) -> Option<Result<(), String>> {
    let Tag::String(_) = t else {
        return None;
    };
    let name = as_string(t).unwrap_or_default();
    Some(match parse_type_id(&name) {
        None => Err(format!("Not a valid resource location: {name}")),
        Some(id) => {
            let known = reg.ids(registry);
            if known.is_empty() || known.contains(&id) {
                Ok(())
            } else {
                Err(format!(
                    "Failed to get element {id} from registry {registry}"
                ))
            }
        }
    })
}

/// Decode an inline value of a ResourceOrIdArgument registry.
pub(crate) fn decode(registry: &str, t: &Tag, reg: &Registries) -> Result<(), String> {
    match registry {
        "minecraft:context_int_provider" | "minecraft:context_float_provider" => {
            // A provider may be written by reference: an id string
            // naming a registered provider, not only inline.
            if let Some(reference) = holder_reference(t, reg, registry) {
                return reference;
            }
            // The plain form of an int provider is an integral tag in
            // i32 range: `count:2.5` / `count:3000000000l` is a codec
            // error, not a decoded provider that silently contributes
            // no count on the production path. A float provider's
            // plain form is any numeric tag.
            let plain = if registry == "minecraft:context_int_provider" {
                plain_int(t)
            } else {
                is_number(t)
            };
            if plain {
                return Ok(());
            }
            // The type registry name is one of two constants:
            // formatting it allocated a fresh `String` for every
            // dispatched provider node in a decode.
            let ty = if registry == "minecraft:context_int_provider" {
                "minecraft:context_int_provider_type"
            } else {
                "minecraft:context_float_provider_type"
            };
            let second = dispatch(t, reg, ty, &|id, map, t| {
                provider_fields(id, map, t, reg, registry)
            });
            second.map_err(|e| either("Not a number".into(), e))
        }
        "minecraft:predicate" => {
            // A predicate may likewise be written by reference.
            if let Some(reference) = holder_reference(t, reg, registry) {
                return reference;
            }
            dispatch(t, reg, "minecraft:loot_condition_type", &|id, map, t| {
                predicate_fields(id, map, t, reg)
            })
        }
        "minecraft:item_modifier" => {
            // One modifier by reference (the `#tag` and list forms
            // are `element_or_list`'s, below).
            if matches!(t, Tag::String(_)) && !is_tag_ref(t) {
                return holder_reference(t, reg, registry).expect("string checked");
            }
            element_or_list(t, &|x| {
                // A list element is a holder too: an id string
                // naming a registered modifier decodes by
                // reference, exactly like the single form above
                // (and the predicate/provider holder forms).
                // Dispatching it as an inline map rejected every
                // mixed list; a `#tag` stays whole-set only, so it
                // still falls through to the dispatch error here.
                if matches!(x, Tag::String(_)) && !is_tag_ref(x) {
                    return holder_reference(x, reg, registry)
                        .expect("string checked");
                }
                dispatch(x, reg, "minecraft:loot_function_type", &|id, map, t| {
                    modifier_fields(id, map, t, reg)
                })
            })?;
            validate_modifier_patches(t)
        }
        "minecraft:slot_source" => slot_sources::decode(t, reg),
        // Dialog types: CommonDialogData's title, then each type's own.
        // Presence alone admitted `title:5`, `yes:5`, `actions:5` and
        // `dialogs:[5]`: the title is a text component, the buttons are
        // `ActionButton` maps, and `dialogs` is a holder set whose
        // inline elements decode as dialogs themselves.
        "minecraft:dialog" => dispatch(t, reg, "minecraft:dialog_type", &|id, map, t| {
            // `title` plus the type's own fields, as one static
            // slice per type: collecting them into a `Vec` allocated
            // on every dialog decode, and `require` still reports
            // every missing field in the same order.
            let keys: &[&str] = match id {
                "minecraft:confirmation" => &["title", "yes", "no"],
                "minecraft:multi_action" => &["title", "actions"],
                "minecraft:dialog_list" => &["title", "dialogs"],
                _ => &["title"],
            };
            require(map, t, keys)?;
            component_shape(get(map, "title").expect("required field"))?;
            // CommonDialogData's optional fields still decode.
            if let Some(external) = get(map, "external_title") {
                component_shape(external)?;
            }
            bool_field(map, "can_close_with_escape")?;
            bool_field(map, "pause")?;
            if let Some(value) = get(map, "after_action") {
                enum_name(
                    value,
                    &["close", "none", "wait_for_response"],
                    "Unknown dialog after action",
                )?;
            }
            for key in ["body", "inputs"] {
                if let Some(items) = get(map, key) {
                    let Tag::List(items) = items else {
                        return Err(not_list(items));
                    };
                    for item in items {
                        if !matches!(item, Tag::Compound(_)) {
                            return Err(not_map(item));
                        }
                    }
                }
            }
            // The optional exit/notice button is an `ActionButton` too,
            // on the types that carry one.
            let button_key = match id {
                "minecraft:multi_action" | "minecraft:dialog_list" => {
                    Some("exit_action")
                }
                "minecraft:notice" => Some("action"),
                _ => None,
            };
            if let Some(button) = button_key.and_then(|key| get(map, key)) {
                action_button(button)?;
            }
            match id {
                "minecraft:confirmation" => {
                    for key in ["yes", "no"] {
                        action_button(get(map, key).expect("required field"))?;
                    }
                    Ok(())
                }
                "minecraft:multi_action" => {
                    if let Some(columns) = get(map, "columns")
                        && !plain_int(columns)
                    {
                        return Err("Not a number".into());
                    }
                    for action in list_field(map, "actions")? {
                        action_button(action)?;
                    }
                    Ok(())
                }
                "minecraft:dialog_list" => {
                    if let Some(columns) = get(map, "columns")
                        && !plain_int(columns)
                    {
                        return Err("Not a number".into());
                    }
                    // A holder set: one id, a `#tag`, an inline dialog,
                    // or a list of ids/inline dialogs (`#tag` only as
                    // the whole set, as in `holder_set_field`).
                    let holder = |item: &Tag| match item {
                        Tag::Compound(_) => decode("minecraft:dialog", item, reg),
                        Tag::String(_) => {
                            let name = as_string(item).unwrap_or_default();
                            if name.starts_with('#') {
                                Err("Not a tag id".into())
                            } else if valid_type_id(&name) {
                                Ok(())
                            } else {
                                Err(format!(
                                    "Not a valid resource location: {name}"
                                ))
                            }
                        }
                        other => Err(not_map(other)),
                    };
                    match get(map, "dialogs").expect("required field") {
                        Tag::List(items) => items.iter().try_for_each(holder),
                        Tag::String(_) => {
                            let name = as_string(
                                get(map, "dialogs").expect("required field"),
                            )
                            .unwrap_or_default();
                            if name.starts_with('#') {
                                match tag_id_error(&name) {
                                    None => Ok(()),
                                    Some(e) => Err(e),
                                }
                            } else {
                                holder(get(map, "dialogs").expect("required field"))
                            }
                        }
                        other => holder(other),
                    }
                }
                _ => Ok(()),
            }
        }),
        // The ConfiguredFeature codec, where the source has the live features.
        "minecraft:worldgen/feature" => {
            check_feature(t, reg)?;
            if let Some(codec) = &reg.inline_feature {
                return codec.check(t).map_err(|msg| dfu_feature_error(t, &msg));
            }
            Ok(())
        }
        "minecraft:loot_table" => match t {
            Tag::Compound(_) => loot_table_references(t, reg),
            _ => Err(not_map(t)),
        },
        // No codec here for any other registry: refuse instead of
        // silently admitting an inline value nothing decoded.
        other => Err(format!("Unknown registry: {other}")),
    }
}

/// The vanilla path of a raw `type`/component id read straight off a
/// tag (not through `dispatch`, which normalises first): a bare path,
/// the `:path` form and `minecraft:<path>` are vanilla
/// (`Identifier.parse` defaults an empty namespace to `minecraft`,
/// so `dispatch` and the loot owner both read `:set_count` as
/// `set_count`), while any other namespace is a different registry
/// entry and must never materialise as the vanilla type that
/// happens to share its path (`foo:set_count` is not `set_count`).
/// Treating `:set_count` as foreign here dropped its count, its
/// name disclosure and its component-patch validation after
/// `dispatch` had already decoded it as the vanilla type.
fn vanilla_path(id: &str) -> Option<&str> {
    let path = match id.split_once(':') {
        None => id,
        Some(("" | "minecraft", path)) => path,
        Some(_) => return None,
    };
    (!path.is_empty()).then_some(path)
}

/// Whether a raw `type` string names the vanilla `path`, compared
/// against its UTF-16 units directly: exactly the three spellings
/// `vanilla_path` reads as that path (bare, `:path` and
/// `minecraft:path`, for the colon-free paths checked here), so
/// this agrees with `vanilla_path(&name.to_string_lossy()) ==
/// Some(path)` (locked by a test below) without allocating a
/// lossy `String` id for every node the patch-validation,
/// name-disclosure, constant-provider and collection scans visit.
/// A lossy spelling (an unpaired surrogate) equals none of
/// the ASCII forms either way.
fn vanilla_name_is(name: &horizon_core::nbt::JavaString, path: &str) -> bool {
    if path.is_empty() || path.contains(':') {
        return vanilla_path(&name.to_string_lossy()) == Some(path);
    }
    let units = &name.0;
    let path = path.as_bytes();
    let rest = if units.len() == path.len() {
        &units[..]
    } else if units.len() == path.len() + 1 && units[0] == u16::from(b':') {
        &units[1..]
    } else if units.len() == path.len() + 10
        && units[..10]
            .iter()
            .copied()
            .eq(b"minecraft:".iter().map(|b| u16::from(*b)))
    {
        &units[10..]
    } else {
        return false;
    };
    rest.iter().copied().eq(path.iter().map(|b| u16::from(*b)))
}

/// `vanilla_name_is` for a tag's `type` field, fetched once.
fn vanilla_type_is(tag: &Tag, path: &str) -> bool {
    matches!(tag_get(tag, "type"), Some(Tag::String(name)) if vanilla_name_is(name, path))
}

/// Check inline component patches before the modifier can change any slots,
/// including when it is part of a sequence.
fn validate_modifier_patches(tag: &Tag) -> Result<(), String> {
    if let Tag::List(list) = tag {
        return list.iter().try_for_each(validate_modifier_patches);
    }
    let Some(Tag::String(name)) = tag_get(tag, "type") else {
        return Ok(());
    };
    if vanilla_name_is(name, "set_components") {
        if let Some(Tag::Compound(patch)) = tag_get(tag, "components") {
            horizon_items::item_data::component_values::validate_modifier_patch(patch)?;
        }
    } else if vanilla_name_is(name, "sequence") {
        if let Some(functions @ Tag::List(_)) = tag_get(tag, "functions") {
            validate_modifier_patches(functions)?;
        }
    } else if vanilla_name_is(name, "filtered") {
        for child in ["on_pass", "on_fail"]
            .into_iter()
            .filter_map(|key| tag_get(tag, key))
        {
            validate_modifier_patches(child)?;
        }
    }
    Ok(())
}

/// `conditions`/`functions` lists shared by loot tables, pools and
/// entries: each condition decodes as a predicate, each function as
/// an item modifier (a malformed one is a codec error even when the
/// entry never materialises).
fn loot_conditions_functions(map: &Compound, reg: &Registries) -> Result<(), String> {
    if let Some(conditions) = get(map, "conditions") {
        let Tag::List(conditions) = conditions else {
            return Err(not_list(conditions));
        };
        for condition in conditions {
            decode("minecraft:predicate", condition, reg)?;
        }
    }
    if let Some(functions) = get(map, "functions") {
        let Tag::List(_) = functions else {
            return Err(not_list(functions));
        };
        decode("minecraft:item_modifier", functions, reg)?;
    }
    Ok(())
}

/// `LootTable.DIRECT_CODEC` structure: `pools` (a list of pool maps,
/// each with `entries`, provider `rolls`/`bonus_rolls`), the holders
/// of its `minecraft:loot_table` entries, and the conditions/functions
/// at table, pool and entry level. A malformed shape is a codec error
/// here, not a silently empty table on the production `/loot` path.
fn loot_table_references(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    // Optional table ids still decode: `type:5` / a malformed
    // `random_sequence` is a codec error, not a silently untyped table.
    for key in ["type", "random_sequence"] {
        if get(map, key).is_some() {
            id_field(map, key)?;
        }
    }
    loot_conditions_functions(map, reg)?;
    let Some(pools) = get(map, "pools") else {
        return Ok(());
    };
    let Tag::List(pools) = pools else {
        return Err(not_list(pools));
    };
    for pool in pools {
        let Tag::Compound(pool_map) = pool else {
            return Err(not_map(pool));
        };
        loot_conditions_functions(pool_map, reg)?;
        if let Some(rolls) = get(pool_map, "rolls") {
            decode("minecraft:context_int_provider", rolls, reg)?;
        }
        if let Some(bonus) = get(pool_map, "bonus_rolls") {
            decode("minecraft:context_float_provider", bonus, reg)?;
        }
        match get(pool_map, "entries") {
            None => {}
            Some(Tag::List(entries)) => {
                for entry in entries {
                    loot_entry_references(entry, reg)?;
                }
            }
            Some(other) => return Err(not_list(other)),
        }
    }
    Ok(())
}
/// `LootPoolEntries.CODEC`, dispatched on the entry's `type`.
fn loot_entry_references(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    loot_conditions_functions(map, reg)?;
    // `EntryBase`'s weight is a non-negative int codec (quality is a
    // plain int and may be negative): a negative weight decoded here
    // and the loot owner silently clamped its effective weight to 0,
    // so the entry could never roll instead of reporting a codec error.
    if let Some(weight) = get(map, "weight") {
        match plain_int_value(weight) {
            Some(v) if v >= 0 => {}
            Some(v) => {
                return Err(format!(
                    "Value must be within range [0;2147483647]: {v}"
                ));
            }
            None => return Err("Not a number".into()),
        }
    }
    if let Some(quality) = get(map, "quality")
        && !plain_int(quality)
    {
        return Err("Not a number".into());
    }
    let Some(ty_tag) = get(map, "type") else {
        return Err(no_key("type", t));
    };
    let Some(name) = as_string(ty_tag) else {
        return Err("Not a string".into());
    };
    let Some(ty) = parse_type_id(&name) else {
        return Err(format!("Not a valid resource location: {name}"));
    };
    match ty.as_str() {
        "minecraft:alternatives" | "minecraft:group" | "minecraft:sequence" => {
            require(map, t, &["children"])?;
            for child in list_field(map, "children")? {
                loot_entry_references(child, reg)?;
            }
            Ok(())
        }
        "minecraft:loot_table" => {
            require(map, t, &["value"])?;
            loot_table_holder_set(get(map, "value").expect("required field"), reg)
        }
        "minecraft:item" | "minecraft:dynamic" => {
            require(map, t, &["name"])?;
            id_field(map, "name")
        }
        "minecraft:tag" => {
            require(map, t, &["name"])?;
            id_field(map, "name")?;
            // Optional `expand` is a bool: unchecked, a non-bool
            // decoded and the loot owner silently defaulted it to
            // false (one choice for the whole tag).
            bool_field(map, "expand")
        }
        "minecraft:empty" => Ok(()),
        other if other.starts_with("minecraft:") => Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:loot_pool_entry_type]: {other}"
        )),
        // A custom-namespace entry type may live in a registry the
        // Bedrock side has not supplied; it is not rejected.
        _ => Ok(()),
    }
}
/// One `RegistryFileCodec` holder of a loot table: an identifier the
/// registry holds, or an inline table. A `#tag` is only valid as the whole
/// holder set, never as one element of its list form.
fn loot_table_holder(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => {
            let name = as_string(t).unwrap_or_default();
            if name.starts_with('#') {
                return Err("Not a tag id".into());
            }
            let Some(id) = parse_type_id(&name) else {
                return Err(format!("Not a valid resource location: {name}"));
            };
            let known = reg.ids("minecraft:loot_table");
            if known.is_empty() || known.contains(&id) {
                return Ok(());
            }
            Err(format!(
                "Failed to get element {id} from registry minecraft:loot_table"
            ))
        }
        // The inline holder's error is the partial result both eithers keep.
        Tag::Compound(_) => loot_table_references(t, reg),
        _ => Err(not_map(t)),
    }
}

/// `HolderSetCodec`: either a `TagKey.hashedCodec` or `compactListCodec`,
/// itself either a list of holders or one `RegistryFileCodec` holder.
fn loot_table_holder_set(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => {
            let name = as_string(t).unwrap_or_default();
            // A tag's contents are not checked here, but its id must parse:
            // the tag branch fails first, then the list/holder branches.
            if name.starts_with('#') {
                return match tag_id_error(&name) {
                    None => Ok(()),
                    Some(e) => Err(either(e, either(not_list(t), "Not a tag id".into()))),
                };
            }
            loot_table_holder(t, reg).map_err(|e| {
                either("Not a tag id".into(), either(not_list(t), e))
            })
        }
        Tag::Compound(_) => loot_table_references(t, reg),
        // The list form checks every element, exactly like the single form;
        // accepting it unchecked let unknown nested tables through.
        Tag::List(items) => items.iter().try_for_each(|item| loot_table_holder(item, reg)),
        _ => Err(either("Not a tag id".into(), either(not_list(t), not_map(t)))),
    }
}

/// Identifier.readNonEmpty (None when empty or invalid). The id
/// needs a non-empty path, as in `parse_type_id`: `parse_identifier`
/// alone admits `minecraft:` / `foo:` / `:`, so the id form of a
/// ResourceOrIdArgument naming no element decoded as a named value
/// (and production's empty registries skip the existence check
/// that would have caught it) instead of falling through to the
/// inline decode, which rejects it.
fn read_non_empty(reader: &mut Reader) -> Option<String> {
    let start = reader.cursor;
    while reader.can_read() && is_id_char(reader.peek()) {
        reader.skip();
    }
    let raw = &reader.string[start..reader.cursor];
    let id = if raw.is_empty() {
        None
    } else {
        parse_type_id(raw)
    };
    if id.is_none() {
        reader.cursor = start;
    }
    id
}

/// ResourceOrIdArgument.parse: a registry id (checked) or an inline SNBT
/// value decoded with the registry's codec.
pub(crate) fn resource_or_id(reader: &mut Reader, reg: &Registries, registry: &str) -> CmdResult<()> {
    parse_resource_or_id(reader, Some((reg, registry))).map(|_| ())
}

/// `ResourceOrIdArgument.parse` without an element lookup on the client.
pub(crate) fn resource_or_id_syntax(reader: &mut Reader) -> CmdResult<()> {
    parse_resource_or_id(reader, None).map(|_| ())
}

/// As `resource_or_id`, but returns the decoded inline tag (`None` for
/// the id form) so a production caller can act on the value it just
/// validated instead of re-parsing the SNBT itself.
fn parse_resource_or_id(
    reader: &mut Reader,
    lookup: Option<(&Registries, &str)>,
) -> CmdResult<Option<Tag>> {
    let start = reader.cursor;
    let mut r = reader.clone();
    r.skip_whitespace();
    if let Some(id) = read_non_empty(&mut r) {
        reader.cursor = r.cursor;
        // Same empty-registry convention as `dispatch` and the loot-table
        // holder check below: no ids loaded means the Bedrock side has not
        // supplied this Java registry's data yet, not that the element is
        // absent, so the existence check is skipped rather than rejecting
        // every id-form value. A populated registry still rejects unknowns.
        if let Some((reg, registry)) = lookup
            && {
                let known = reg.ids(registry);
                !known.is_empty() && !known.contains(&id)
            }
        {
            return Err(CommandError::tr_at(
                "argument.resource_or_id.no_such_element",
                &[&id, &registry],
                reader,
            ));
        }
        return Ok(None);
    }
    reader.cursor = start;
    let tag = super::snbt::parse_tag_argument(reader)?;
    let Some((reg, registry)) = lookup else {
        return Ok(Some(tag));
    };
    decode(registry, &tag, reg).map_err(|m| {
        CommandError::tr_at("argument.resource_or_id.failed_to_parse", &[&m], reader)
    })?;
    Ok(Some(tag))
}

/// Decode a whole inline argument of `registry` (id form yields
/// `None`: a named value has no inline tag to act on) and return the
/// decoded tag. Trailing junk after the value is an error, so a
/// partially-read value can never reach an effect. This is the single
/// production entry for registries whose Bedrock caller only needs
/// the decode gate plus the tag (`/execute if predicate`,
/// `/place feature`, `/loot ... loot {...}`); `inline_item_modifier`
/// builds on it instead of re-parsing.
pub fn inline_value(
    text: &str,
    registry: &str,
    reg: &Registries,
) -> Result<Option<Tag>, String> {
    let mut reader = Reader::new(text);
    let tag = parse_resource_or_id(&mut reader, Some((reg, registry)))
        .map_err(|e| e.message.plain())?;
    reader.skip_whitespace();
    if reader.can_read() {
        return Err(format!(
            "Trailing characters after {registry} value: {}",
            &text[reader.cursor..]
        ));
    }
    Ok(tag)
}

/// One unconditional count operation of an inline item modifier, in
/// list/`sequence` order. `add:true` and `limit_count` are relative to
/// the stack being modified, so they cannot collapse to one absolute
/// count in the codec; the caller folds them over the current count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InlineCountOp {
    Set(i32),
    Add(i32),
    Limit { min: Option<i32>, max: Option<i32> },
}

impl InlineCountOp {
    fn apply(self, count: i32) -> i32 {
        match self {
            Self::Set(v) => v,
            Self::Add(v) => count.saturating_add(v),
            Self::Limit { min, max } => {
                let count = min.map_or(count, |min| count.max(min));
                max.map_or(count, |max| count.min(max))
            }
        }
    }
}

/// The parts of an inline item modifier the Bedrock production path
/// (`/item modify` in `src/commands.rs`) can apply today.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineItemModifier {
    /// Unconditional `set_count`/`limit_count` operations with plain
    /// (or constant-provider) integer values, in order. Anything
    /// else that can change the count — a conditional (`filtered`
    /// branch / non-empty `conditions`) or count-affecting function
    /// (`apply_bonus`, `enchanted_count_increase`,
    /// `explosion_decay`, `discard`), a `reference`, or a
    /// custom-namespace type whose effect is unknown here — is
    /// decoded/validated but not materialised: it invalidates
    /// earlier operations and blocks later relative ones until an
    /// absolute `set_count` resets them, so `count_from` never
    /// claims a count such a function could have overridden.
    pub(crate) count_ops: Vec<InlineCountOp>,
    /// A `set_name`/`copy_name`, a `set_components` patch
    /// carrying (or removing) `custom_name`, or a `copy_components`
    /// that may copy it (no `include`, or `custom_name` included and
    /// not excluded), including one nested
    /// under non-empty `conditions` or a `filtered` branch (those
    /// still invalidate any claimed count):
    /// decoded and validated, but the Bedrock modify path does not
    /// apply it yet, so the caller must disclose it, never count it.
    pub custom_name: bool,
}

fn plain_count(tag: &Tag) -> Option<i32> {
    // A constant context provider is the only provider form whose
    // value is known without a loot context.
    if matches!(tag, Tag::Compound(_)) && vanilla_type_is(tag, "constant") {
        return tag_get(tag, "value").and_then(plain_count);
    }
    plain_int_value(tag)
}

impl InlineItemModifier {
    /// The count this modifier produces on a stack currently holding
    /// `base`, or `None` when it has no materialisable count operation.
    pub fn count_from(&self, base: i32) -> Option<i32> {
        if self.count_ops.is_empty() {
            None
        } else {
            Some(self.count_ops.iter().fold(base, |c, op| op.apply(c)))
        }
    }
}

/// Note a name-writing function on `tag` itself (see
/// `InlineItemModifier::custom_name`): `set_name` writes
/// `custom_name` unless its target is `item_name`; `copy_name`
/// always writes it; a `set_components` patch carrying (or
/// removing) it does too; and `copy_components` copies it unless
/// an `include` list omits it or `exclude` names it (no `include`
/// copies every component the source holds). None is applied by
/// the Bedrock modify path, so all are disclosed, never counted
/// as changed: unchecked, `copy_components` renamed the stack in
/// vanilla while this path reported no name change at all.
fn note_custom_name(tag: &Tag, out: &mut InlineItemModifier) {
    let Some(Tag::String(name)) = tag_get(tag, "type") else {
        return;
    };
    if vanilla_name_is(name, "set_name") {
        if !matches!(
            tag_get(tag, "target"),
            Some(Tag::String(name)) if name == "item_name"
        ) {
            out.custom_name = true;
        }
    } else if vanilla_name_is(name, "copy_name") {
        out.custom_name = true;
    } else if vanilla_name_is(name, "copy_components") {
        // The spellings `vanilla_path` reads as `custom_name`
        // (bare, empty-namespace and `minecraft:`), compared
        // against the tag's UTF-16 units directly:
        // `as_string` allocated a lossy `String` for every
        // include/exclude entry the scan visits, and a
        // foreign/lossy spelling equals none of these either
        // way.
        let listed = |key: &str| match tag_get(tag, key) {
            Some(Tag::List(items)) => Some(items.iter().any(|item| {
                matches!(item, Tag::String(name)
                    if ["custom_name", ":custom_name", "minecraft:custom_name"]
                        .iter()
                        .any(|form| name == form))
            })),
            _ => None,
        };
        // No `include` copies all components; `exclude` filters
        // its names out of either form.
        if listed("include").unwrap_or(true) && !listed("exclude").unwrap_or(false) {
            out.custom_name = true;
        }
    } else if vanilla_name_is(name, "set_components") {
        if let Some(Tag::Compound(patch)) = tag_get(tag, "components")
            && patch.keys().any(|k| {
                // The `custom_name` spellings above, each also
                // as a `!`-removal (a name change too), compared
                // without the lossy `String` allocation per key.
                [
                    "custom_name",
                    ":custom_name",
                    "minecraft:custom_name",
                    "!custom_name",
                    "!:custom_name",
                    "!minecraft:custom_name",
                ]
                .iter()
                .any(|form| k == form)
            })
        {
            out.custom_name = true;
        }
    }
}

/// Disclosure-only scan for name-writing functions anywhere under
/// a conditional/`filtered` wrapper: such a wrapper's count effect
/// is unknown (the caller clears any claimed count), but a nested
/// name writer (`set_name`/`copy_name`/`set_components`/
/// `copy_components`) could still rename the
/// stack, so dropping it silently would let `/item modify` report
/// no name change where vanilla would make one.
fn scan_custom_name(tag: &Tag, out: &mut InlineItemModifier) {
    match tag {
        Tag::List(items) => items.iter().for_each(|i| scan_custom_name(i, out)),
        Tag::Compound(_) => {
            note_custom_name(tag, out);
            for key in ["functions", "on_pass", "on_fail"] {
                if let Some(child) = tag_get(tag, key) {
                    scan_custom_name(child, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_inline_modifier(tag: &Tag, out: &mut InlineItemModifier, unknown: &mut bool) {
    match tag {
        Tag::List(items) => items
            .iter()
            .for_each(|i| collect_inline_modifier(i, out, unknown)),
        // A function with non-empty `conditions` only runs when they
        // pass; without a loot context its effect is unknown here,
        // exactly like a `filtered` branch, so it invalidates any
        // count claimed so far instead of contributing nothing.
        Tag::Compound(_)
            if matches!(tag_get(tag, "conditions"), Some(Tag::List(c)) if !c.is_empty()) =>
        {
            out.count_ops.clear();
            *unknown = true;
            scan_custom_name(tag, out);
        }
        Tag::Compound(_) => {
            // Classify from the `type` tag's UTF-16 units directly
            // (`vanilla_name_is`, as the patch/name/constant scans
            // already do): building the lossy `String` id allocated
            // for every compound node this scan visits, only to
            // borrow its vanilla path back out of it. A missing or
            // non-string `type`, a foreign namespace and a lossy
            // spelling match no vanilla path either way and fall
            // through to the unknown branch below.
            let name = match tag_get(tag, "type") {
                Some(Tag::String(name)) => Some(name),
                _ => None,
            };
            let is = |path: &str| name.is_some_and(|name| vanilla_name_is(name, path));
            if is("sequence") {
                if let Some(functions) = tag_get(tag, "functions") {
                    collect_inline_modifier(functions, out, unknown);
                }
            } else if is("set_count") {
                let add = matches!(tag_get(tag, "add"), Some(Tag::Byte(1)));
                match tag_get(tag, "count").and_then(plain_count) {
                    Some(count) if add => {
                        if !*unknown {
                            out.count_ops.push(InlineCountOp::Add(count));
                        }
                    }
                    Some(count) => {
                        // Absolute: earlier operations no longer matter.
                        out.count_ops.clear();
                        out.count_ops.push(InlineCountOp::Set(count));
                        *unknown = false;
                    }
                    None => {
                        out.count_ops.clear();
                        *unknown = true;
                    }
                }
            } else if is("limit_count") {
                // The bare-number form is an exact count (see
                // `modifier_fields`): absolute, like `set_count`, so
                // it resets earlier operations and any unknown one.
                if let Some(exact) = tag_get(tag, "limit").and_then(plain_int_value) {
                    out.count_ops.clear();
                    out.count_ops.push(InlineCountOp::Set(exact));
                    *unknown = false;
                    return;
                }
                let limit = tag_get(tag, "limit");
                let bound = |key: &str| limit.and_then(|l| tag_get(l, key));
                let (min, max) = (bound("min"), bound("max"));
                let plain = |b: Option<&Tag>| b.map(|b| plain_count(b));
                match (plain(min), plain(max)) {
                    (Some(None), _) | (_, Some(None)) => {
                        out.count_ops.clear();
                        *unknown = true;
                    }
                    (min, max) if min.is_some() || max.is_some() => {
                        if !*unknown {
                            out.count_ops.push(InlineCountOp::Limit {
                                min: min.flatten(),
                                max: max.flatten(),
                            });
                        }
                    }
                    _ => {}
                }
            } else if is("set_name")
                || is("copy_name")
                || is("set_components")
                || is("copy_components")
            {
                note_custom_name(tag, out);
            } else if is("filtered") {
                // A `filtered` branch runs only when its filter
                // passes: count effect unknown, but a name-writing
                // branch must still be disclosed.
                out.count_ops.clear();
                *unknown = true;
                scan_custom_name(tag, out);
            } else if [
                // Known vanilla functions that cannot change the
                // count leave earlier operations standing;
                // everything else (count-affecting, `reference`,
                // unknown or custom-namespace types) invalidates
                // them.
                "copy_custom_data",
                "copy_state",
                "enchant_randomly",
                "enchant_with_levels",
                "exploration_map",
                "furnace_smelt",
                "set_attributes",
                "set_banner_pattern",
                "set_book_cover",
                "set_contents",
                "set_custom_data",
                "set_custom_model_data",
                "set_damage",
                "set_enchantments",
                "set_instrument",
                "set_item",
                "set_lore",
                "set_ominous_bottle_amplifier",
                "set_potion",
                "set_stew_effect",
                "set_writable_book_pages",
                "set_written_book_pages",
                "toggle_tooltips",
            ]
            .iter()
            .any(|path| is(*path))
            {
                // Count-neutral: leave earlier operations standing.
            } else {
                out.count_ops.clear();
                *unknown = true;
            }
        }
        // A modifier written by reference (a list element naming a
        // registered modifier): its effect is unknown here, exactly
        // like a `reference` function, so it invalidates any count
        // claimed so far instead of leaving it standing.
        Tag::String(_) => {
            out.count_ops.clear();
            *unknown = true;
        }
        _ => {}
    }
}

/// Decode a whole `/item modify` modifier argument through
/// `minecraft:item_modifier` (id form yields the default: a named
/// modifier has no inline value to apply here) and report the
/// applicable parts. Trailing junk after the value is an error, so a
/// partially-read modifier can never reach an effect.
pub fn inline_item_modifier(text: &str, reg: &Registries) -> Result<InlineItemModifier, String> {
    let tag = inline_value(text, "minecraft:item_modifier", reg)?;
    let mut out = InlineItemModifier::default();
    if let Some(tag) = &tag {
        collect_inline_modifier(tag, &mut out, &mut false);
    }
    Ok(out)
}

#[cfg(test)]
mod predicate_tests {
    use super::*;

    #[test]
    fn inline_set_components_decodes_typed_stack_size_in_range() {
        let reg = Registries::default();
        let decode_modifier = |text: &str| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:item_modifier", &tag, &reg)
        };
        for size in ["1b", "16b", "99"] {
            assert!(
                decode_modifier(&format!(
                    r#"{{type:"set_components",components:{{max_stack_size:{size}}}}}"#
                ))
                .is_ok()
            );
        }
        for size in [0, 100] {
            let modifier = format!(
                r#"{{type:"minecraft:set_components",components:{{"minecraft:max_stack_size":{size}}}}}"#
            );
            assert_eq!(
                decode_modifier(&modifier),
                Err(format!(
                    r#"Value must be within range [1;99]: {size} missed input: {{"minecraft:max_stack_size":{size}}}"#
                ))
            );
            assert!(
                decode_modifier(&format!(
                    r#"{{type:"minecraft:sequence",functions:[{modifier}]}}"#
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn inline_set_components_rejects_stack_size_outside_range_in_nested_patches() {
        let reg = Registries::default();
        let (tag, _) = horizon_core::nbt::parse_snbt(
            r#"{type:"set_components",components:{bundle_contents:[{id:"compass",components:{max_stack_size:100}}]}}"#,
        )
        .unwrap();
        assert_eq!(
            decode("minecraft:item_modifier", &tag, &reg),
            Err(concat!(
                "Value must be within range [1;99]: 100 missed input: {max_stack_size:100}",
                r#" missed input: {bundle_contents:[{components:{max_stack_size:100},id:"compass"}]}"#,
            ).into())
        );
        for size in [99, 100] {
            let modifier = r#"{
                type:"set_components",
                components:{container:[{slot:0,item:{id:"bundle",components:{bundle_contents:[
                    {id:"compass",components:{max_stack_size:SIZE}}
                ]}}}]}
            }"#
            .replace("SIZE", &size.to_string());
            let (tag, _) = horizon_core::nbt::parse_snbt(&modifier).unwrap();
            assert_eq!(
                decode("minecraft:item_modifier", &tag, &reg).is_ok(),
                size == 99
            );
        }
    }

    #[test]
    fn inline_set_components_rejects_transient_map_post_processing() {
        let reg = Registries::default();
        for patch in [
            r#"{map_post_processing:"lock"}"#,
            r#"{"!minecraft:map_post_processing":{}}"#,
        ] {
            let command = format!(r#"{{type:"set_components",components:{patch}}}"#);
            let (tag, _) = horizon_core::nbt::parse_snbt(&command).unwrap();
            let error = "'minecraft:map_post_processing' is not a persistent component";
            assert_eq!(
                decode("minecraft:item_modifier", &tag, &reg),
                Err(format!("{error}; {error} missed input: {patch}")),
            );
        }
    }

    #[test]
    fn inline_constant_combinators_require_decodable_children() {
        let reg = Registries::default();
        let decode_text = |text| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:predicate", &tag, &reg)
        };
        assert!(decode_text(r#"{type:"minecraft:all_of",terms:[{type:"minecraft:inverted",term:{type:"minecraft:any_of",terms:[]}}]}"#).is_ok());
        assert_eq!(
            decode_text(r#"{type:"minecraft:all_of"}"#),
            Err(r#"No key terms in MapLike[{type:"minecraft:all_of"}]"#.into())
        );
        assert_eq!(
            decode_text(r#"{type:"minecraft:inverted"}"#),
            Err(r#"No key term in MapLike[{type:"minecraft:inverted"}]"#.into())
        );
        for bad in [
            r#"{type:"minecraft:all_of",terms:[{}]}"#,
            r#"{type:"minecraft:inverted",term:{}}"#,
        ] {
            assert_eq!(decode_text(bad), Err("No key type in MapLike[{}]".into()));
        }
    }

    #[test]
    fn inline_predicates_require_their_codec_fields() {
        let reg = Registries::default();
        let decode_text = |text| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:predicate", &tag, &reg)
        };
        // A bare type no longer decodes for codecs with required fields,
        // including nested inside a combinator.
        for bad in [
            r#"{type:"minecraft:random_chance"}"#,
            r#"{type:"minecraft:entity_properties",entity:"this"}"#,
            r#"{type:"minecraft:table_bonus",enchantment:"minecraft:looting"}"#,
            r#"{type:"minecraft:all_of",terms:[{type:"minecraft:reference"}]}"#,
        ] {
            assert!(decode_text(bad).is_err(), "{bad}");
        }
        assert_eq!(
            decode_text(r#"{type:"minecraft:entity_properties"}"#),
            Err(concat!(
                r#"No key predicate in MapLike[{type:"minecraft:entity_properties"}]; "#,
                r#"No key entity in MapLike[{type:"minecraft:entity_properties"}]"#,
            )
            .into())
        );
        for good in [
            r#"{type:"minecraft:random_chance",chance:0.5}"#,
            r#"{type:"minecraft:entity_properties",entity:"this",predicate:{}}"#,
            r#"{type:"minecraft:survives_explosion"}"#,
            r#"{type:"minecraft:weather_check"}"#,
        ] {
            assert_eq!(decode_text(good), Ok(()), "{good}");
        }
    }
}

#[cfg(test)]
mod feature_tests {
    use super::*;

    #[test]
    fn a_missing_feature_field_names_the_whole_map() {
        // Feature.DIRECT_CODEC dispatches on `type` to the type's own map
        // codec; a `config` key is just another unread key.
        let reg = Registries::default();
        let decode_text = |text| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:worldgen/feature", &tag, &reg)
        };
        assert_eq!(
            decode_text(r#"{type:"minecraft:simple_block"}"#),
            Err(r#"No key to_place in MapLike[{type:"minecraft:simple_block"}]"#.into())
        );
        assert_eq!(
            decode_text(r#"{type:"minecraft:simple_block",config:{}}"#),
            Err(r#"No key to_place in MapLike[{config:{},type:"minecraft:simple_block"}]"#.into())
        );
        assert_eq!(
            decode_text(
                r#"{type:"minecraft:simple_block",config:{to_place:{type:"minecraft:simple_state_provider",state:{Name:"minecraft:stone"}}}}"#
            ),
            Err(
                r#"No key to_place in MapLike[{config:{to_place:{state:{Name:"minecraft:stone"},type:"minecraft:simple_state_provider"}},type:"minecraft:simple_block"}]"#
                    .into()
            )
        );
        assert!(
            decode_text(r#"{type:"minecraft:simple_block",to_place:{id:"minecraft:stone"}}"#)
                .is_ok()
        );
    }
}

#[cfg(test)]
mod contents_component_tests {
    use super::*;

    #[test]
    fn only_component_collections_are_admitted_for_contents_sources() {
        let reg = Registries::default();
        for component in [
            "container",
            "bundle_contents",
            "charged_projectiles",
            "damage",
        ] {
            let raw = Tag::compound([
                ("type", Tag::String("contents".into())),
                ("component", Tag::String(component.into())),
                (
                    "slot_source",
                    Tag::compound([
                        ("type", Tag::String("slot_range".into())),
                        ("slots", Tag::String("container.0".into())),
                    ]),
                ),
            ]);
            let result = decode("minecraft:slot_source", &raw, &reg);
            if component == "damage" {
                // Exact outer codec error independently captured from Java.
                assert_eq!(result, Err(r#"Failed to parse either. First: No items in component; Second: Failed to parse either. First: Not a string; Second: Failed to parse either. First: Not a list: {component:"damage",slot_source:{slots:"container.0",type:"slot_range"},type:"contents"}; Second: No items in component"#.into()));
            } else {
                assert_eq!(result, Ok(()));
            }
        }
    }
}

#[cfg(test)]
mod slot_range_tests {
    use super::*;

    #[test]
    fn inline_range_names_use_the_global_slot_registry() {
        let reg = Registries::default();
        for name in ["container.0", "container.53", "container.*", "hotbar.8"] {
            let input = format!(r#"{{type:"minecraft:slot_range",slots:"{name}"}}"#);
            let mut reader = Reader::new(&input);
            assert!(
                resource_or_id(&mut reader, &reg, "minecraft:slot_source").is_ok(),
                "{name}"
            );
            assert_eq!(reader.cursor, input.len());
        }
        for name in ["container.54", "container.99"] {
            let input = format!(r#"{{type:"minecraft:slot_range",slots:"{name}"}}"#);
            let mut reader = Reader::new(&input);
            assert!(
                resource_or_id(&mut reader, &reg, "minecraft:slot_source").is_err(),
                "{name} crossed argument parsing"
            );
            let (raw, _) = horizon_core::nbt::parse_snbt(&input).unwrap();
            let message = format!("Unknown element name:{name}");
            assert_eq!(
                decode("minecraft:slot_source", &raw, &reg),
                Err(either(
                    message.clone(),
                    either("Not a string".into(), either(not_list(&raw), message))
                ))
            );
        }
    }
}

#[cfg(test)]
mod loot_table_holder_tests {
    use super::*;
    use crate::args::RegistryIds;

    fn reg() -> Registries {
        let mut reg = Registries::default();
        reg.by_registry.insert(
            "minecraft:loot_table".into(),
            RegistryIds {
                ids: vec!["minecraft:chests/x".into()],
                tags: Vec::new(),
            },
        );
        reg
    }

    fn decode_value(value: &str) -> Result<(), String> {
        let text = format!(
            r#"{{pools:[{{entries:[{{type:"minecraft:loot_table",value:{value}}}]}}]}}"#
        );
        let (tag, _) = horizon_core::nbt::parse_snbt(&text).unwrap();
        decode("minecraft:loot_table", &tag, &reg())
    }

    #[test]
    fn holder_list_elements_are_checked_like_a_single_holder() {
        assert!(decode_value(r#""minecraft:chests/x""#).is_ok());
        assert!(decode_value(r#"["minecraft:chests/x",{}]"#).is_ok());
        assert_eq!(
            decode_value(r#"["minecraft:chests/x","minecraft:missing"]"#),
            Err(
                "Failed to get element minecraft:missing from registry minecraft:loot_table"
                    .into()
            )
        );
        // A tag or a nested list is not a holder element.
        assert!(decode_value(r##"["#minecraft:chests"]"##).is_err());
        assert!(decode_value(r#"[["minecraft:chests/x"]]"#).is_err());
        assert!(decode_value(r##""#minecraft:chests""##).is_ok());
    }
}

#[cfg(test)]
mod tag_id_tests {
    use super::*;

    #[test]
    fn a_hash_prefix_alone_is_not_a_tag_id() {
        let reg = Registries::default();
        // Holder-set form of an item modifier: valid tags pass, malformed
        // ones no longer slip through on the `#` prefix alone.
        for good in [r##""#minecraft:foo""##, r##""#foo/bar""##] {
            let (tag, _) = horizon_core::nbt::parse_snbt(good).unwrap();
            assert_eq!(decode("minecraft:item_modifier", &tag, &reg), Ok(()), "{good}");
        }
        for bad in [r##""#""##, r##""#minecraft:""##, r##""#Not Valid""##] {
            let (tag, _) = horizon_core::nbt::parse_snbt(bad).unwrap();
            let err = decode("minecraft:item_modifier", &tag, &reg).unwrap_err();
            assert!(err.contains("Not a valid resource location:"), "{bad}: {err}");
        }
        // Same check on a nested loot table's holder set.
        let (tag, _) = horizon_core::nbt::parse_snbt(
            r##"{pools:[{entries:[{type:"minecraft:loot_table",value:"#"}]}]}"##,
        )
        .unwrap();
        let err = decode("minecraft:loot_table", &tag, &reg).unwrap_err();
        assert!(err.contains("Not a valid resource location: "), "{err}");
    }
}

#[cfg(test)]
mod modifier_tests {
    use super::*;

    #[test]
    fn inline_modifiers_require_their_codec_fields_and_decodable_children() {
        let reg = Registries::default();
        let decode_text = |text| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:item_modifier", &tag, &reg)
        };
        // A bare type no longer decodes for codecs with required fields,
        // including nested inside a combinator or the holder-list form.
        for bad in [
            r#"{type:"minecraft:set_count"}"#,
            r#"{type:"minecraft:set_components"}"#,
            r#"{type:"minecraft:sequence"}"#,
            r#"{type:"minecraft:filtered",on_pass:{type:"minecraft:discard"}}"#,
            r#"[{type:"minecraft:set_damage"}]"#,
        ] {
            assert!(decode_text(bad).is_err(), "{bad}");
        }
        assert_eq!(
            decode_text(r#"[{type:"minecraft:set_damage"}]"#),
            Err(r#"No key damage in MapLike[{type:"minecraft:set_damage"}]"#.into())
        );
        // Combinator children decode with the plain element error, and a
        // non-map component patch is not silently skipped.
        for (bad, key) in [
            (r#"{type:"minecraft:sequence",functions:[{}]}"#, "type"),
            (
                r#"{type:"minecraft:sequence",functions:[{type:"minecraft:set_count"}]}"#,
                "count",
            ),
            (
                r#"{type:"minecraft:filtered",item_filter:{},on_fail:{}}"#,
                "type",
            ),
        ] {
            let err = decode_text(bad).unwrap_err();
            assert!(err.contains(&format!("No key {key} in MapLike[")), "{bad}: {err}");
        }
        let err = decode_text(r#"{type:"minecraft:set_components",components:5}"#).unwrap_err();
        assert!(err.contains("Not a map: 5"), "{err}");
        for good in [
            r#"{type:"minecraft:set_count",count:2}"#,
            r#"{type:"minecraft:sequence",functions:[{type:"minecraft:set_count",count:2},{type:"minecraft:discard"}]}"#,
            r#"{type:"minecraft:filtered",item_filter:{},on_pass:{type:"minecraft:set_count",count:2}}"#,
            r#"{type:"minecraft:enchant_randomly"}"#,
        ] {
            assert_eq!(decode_text(good), Ok(()), "{good}");
        }
    }
}

#[cfg(test)]
mod type_id_tests {
    use super::*;

    #[test]
    fn an_empty_path_type_id_does_not_dispatch() {
        let reg = Registries::default();
        // `parse_identifier` admits "" and "minecraft:"; a dispatched
        // type still needs a non-empty path, in every dispatching
        // registry and in the feature codec's own dispatch.
        for registry in [
            "minecraft:predicate",
            "minecraft:item_modifier",
            "minecraft:dialog",
            "minecraft:context_int_provider",
            "minecraft:worldgen/feature",
        ] {
            for bad in [r#"{type:""}"#, r#"{type:"minecraft:"}"#] {
                let (tag, _) = horizon_core::nbt::parse_snbt(bad).unwrap();
                let err = decode(registry, &tag, &reg).unwrap_err();
                assert!(
                    err.contains("Not a valid resource location:"),
                    "{registry} {bad}: {err}"
                );
            }
        }
        // A bare path still normalizes and dispatches as before.
        let (tag, _) =
            horizon_core::nbt::parse_snbt(r#"{type:"survives_explosion"}"#).unwrap();
        assert_eq!(decode("minecraft:predicate", &tag, &reg), Ok(()));
    }

    #[test]
    fn an_empty_path_id_form_names_no_element() {
        let reg = Registries::default();
        // The id form went through `parse_identifier` alone, so an
        // empty-path id decoded as a named element (production's
        // empty registries skip the existence check) instead of
        // erroring like the dispatched form above.
        for registry in [
            "minecraft:loot_table",
            "minecraft:predicate",
            "minecraft:item_modifier",
        ] {
            for bad in ["minecraft:", "foo:", ":"] {
                assert!(
                    inline_value(bad, registry, &reg).is_err(),
                    "{registry} {bad}"
                );
            }
            // A real id form still yields no inline tag.
            for good in ["minecraft:foo", "foo", ":foo"] {
                assert_eq!(inline_value(good, registry, &reg).unwrap(), None, "{good}");
            }
        }
        assert!(inline_item_modifier("minecraft:", &reg).is_err());
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn inline_providers_decode_their_nested_children() {
        let reg = Registries::default();
        let decode_text = |text| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode("minecraft:context_int_provider", &tag, &reg)
        };
        // Presence alone used to admit every one of these.
        for bad in [
            r#"{type:"minecraft:add",inputs:[{}]}"#,
            r#"{type:"minecraft:add",inputs:5}"#,
            r#"{type:"minecraft:uniform",min:{type:"minecraft:uniform"},max:5}"#,
            r#"{type:"minecraft:constant",value:"x"}"#,
            r#"{type:"minecraft:abs",input:"Not Valid"}"#,
            r#"{type:"minecraft:sub",left:1,right:{}}"#,
            r#"{type:"minecraft:conditional",condition:{},on_true:1}"#,
            r#"{type:"minecraft:conditional",condition:{type:"minecraft:survives_explosion"},on_true:1,on_false:{}}"#,
            r#"{type:"minecraft:number_dispatcher",cases:{}}"#,
            r#"{type:"minecraft:weighted_list",distribution:5}"#,
        ] {
            assert!(decode_text(bad).is_err(), "{bad}");
        }
        // Missing fields still report before any child is decoded.
        assert_eq!(
            decode_text(r#"{type:"minecraft:uniform",min:{}}"#),
            Err(r#"Failed to parse either. First: Not a number; Second: No key max in MapLike[{min:{},type:"minecraft:uniform"}]"#.into())
        );
        for good in [
            r#"5"#,
            r#"{type:"minecraft:constant",value:5}"#,
            r#"{type:"minecraft:uniform",min:1,max:{type:"minecraft:constant",value:5}}"#,
            r#"{type:"minecraft:add",inputs:[1,{type:"minecraft:abs",input:-2}]}"#,
            r#"{type:"minecraft:binomial",n:3,p:0.5}"#,
            r#"{type:"minecraft:conditional",condition:{type:"minecraft:survives_explosion"},on_true:1}"#,
            r#"{type:"minecraft:score",score:"kills",target:"this"}"#,
        ] {
            assert_eq!(decode_text(good), Ok(()), "{good}");
        }
    }
}

#[cfg(test)]
mod inline_item_modifier_tests {
    use super::*;

    #[test]
    fn inline_modifier_decodes_before_any_effect() {
        let reg = Registries::default();
        // Plain and constant-provider set_count, last in sequence wins.
        assert_eq!(
            inline_item_modifier(r#"{type:"set_count",count:3}"#, &reg).unwrap().count_from(1),
            Some(3)
        );
        assert_eq!(
            inline_item_modifier(
                r#"{type:"sequence",functions:[{type:"set_count",count:2},{type:"set_count",count:{type:"constant",value:5}}]}"#,
                &reg
            )
            .unwrap()
            .count_from(1),
            Some(5)
        );
        // custom_name is reported for disclosure, never as a count.
        let m = inline_item_modifier(
            r#"[{type:"set_count",count:4},{type:"set_components",components:{custom_name:"x"}}]"#,
            &reg,
        )
        .unwrap();
        assert_eq!((m.count_from(1), m.custom_name), (Some(4), true));
        // Id form: nothing inline to apply.
        assert_eq!(
            inline_item_modifier("minecraft:foo", &reg).unwrap(),
            InlineItemModifier::default()
        );
        // Invalid inline values and trailing junk are codec errors.
        for bad in [
            r#"{type:"set_count"}"#,
            r#"{type:"set_components",components:{max_stack_size:100}}"#,
            r#"{type:"set_count",count:3} junk"#,
            r#"{type:"filtered",item_filter:{},on_pass:{type:"set_count",count:9}}"#,
        ] {
            let r = inline_item_modifier(bad, &reg);
            if bad.contains("filtered") {
                // Conditional branch decodes but contributes no count.
                assert_eq!(r.unwrap().count_from(1), None, "{bad}");
            } else {
                assert!(r.is_err(), "{bad}: {r:?}");
            }
        }
    }
}

#[cfg(test)]
mod production_inline_tests {
    use super::*;

    #[test]
    fn nested_provider_in_set_count_decodes() {
        let reg = Registries::default();
        // Malformed nested provider: codec error, not a silent no-count.
        assert!(
            inline_item_modifier(r#"{type:"set_count",count:{type:"uniform"}}"#, &reg)
                .is_err()
        );
        assert!(
            inline_item_modifier(
                r#"{type:"set_damage",damage:{type:"constant"}}"#,
                &reg
            )
            .is_err()
        );
    }

    #[test]
    fn inline_loot_table_decodes_before_the_roll_owner() {
        let reg = Registries::default();
        // The codec gate the production `/loot` caller runs: a valid
        // inline table yields its tag for `bedrock_roll_inline`;
        // rolling/materialising is that owner's job, not a second
        // local materialiser here.
        let tag = inline_value(
            r#"{pools:[{rolls:2,entries:[{type:"minecraft:item",name:"minecraft:diamond",functions:[{type:"set_count",count:3}]},{type:"minecraft:alternatives",children:[{type:"minecraft:item",name:"minecraft:apple"}]}]}]}"#,
            "minecraft:loot_table",
            &reg,
        )
        .unwrap();
        assert!(tag.is_some());
        // Id form: nothing inline; trailing junk and a non-map are errors.
        assert_eq!(
            inline_value("minecraft:chests/simple_dungeon", "minecraft:loot_table", &reg)
                .unwrap(),
            None
        );
        assert!(inline_value("{pools:[]} junk", "minecraft:loot_table", &reg).is_err());
        assert!(inline_value("[1]", "minecraft:loot_table", &reg).is_err());
    }

    #[test]
    fn inline_value_gates_predicate_and_feature() {
        let reg = Registries::default();
        assert!(
            inline_value(r#"{type:"minecraft:random_chance",chance:0.5}"#, "minecraft:predicate", &reg)
                .is_ok()
        );
        assert!(
            inline_value(r#"{type:"minecraft:all_of"}"#, "minecraft:predicate", &reg)
                .is_err()
        );
        assert!(inline_value(r#"{type:"minecraft:no_op"}"#, "minecraft:worldgen/feature", &reg).is_ok());
        assert!(
            inline_value(r#"{type:"minecraft:no_op"} junk"#, "minecraft:worldgen/feature", &reg).is_err()
        );
    }

    #[test]
    fn add_limit_and_conditions_fold_against_the_current_count() {
        let reg = Registries::default();
        // add:true is relative, not absolute (was applied as Set).
        let m = inline_item_modifier(r#"{type:"set_count",count:2,add:true}"#, &reg).unwrap();
        assert_eq!(m.count_from(5), Some(7));
        // Order matters: set, limit, then add past the cap.
        let m = inline_item_modifier(
            r#"{type:"sequence",functions:[{type:"set_count",count:10},{type:"limit_count",limit:{max:4}},{type:"set_count",count:3,add:true}]}"#,
            &reg,
        )
        .unwrap();
        assert_eq!(m.count_from(1), Some(7));
        // A conditional function contributes nothing; a malformed
        // condition or add flag is a codec error.
        let m = inline_item_modifier(
            r#"{type:"set_count",count:9,conditions:[{type:"minecraft:survives_explosion"}]}"#,
            &reg,
        )
        .unwrap();
        assert_eq!(m.count_from(5), None);
        for bad in [
            r#"{type:"set_count",count:9,conditions:[{}]}"#,
            r#"{type:"set_count",count:9,conditions:{}}"#,
            r#"{type:"set_count",count:9,add:"yes"}"#,
            r#"{type:"limit_count",limit:2.5}"#,
            r#"{type:"limit_count",limit:{max:{type:"uniform"}}}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
        // Non-constant set blocks a later relative add until reset.
        let m = inline_item_modifier(
            r#"[{type:"set_count",count:{type:"uniform",min:1,max:3}},{type:"set_count",count:2,add:true}]"#,
            &reg,
        )
        .unwrap();
        assert_eq!(m.count_from(5), None);
        // The same functions inside an inline loot table pass the
        // decode gate; folding them is the roll owner's job.
        assert!(inline_value(
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",functions:[{type:"set_count",count:2,add:true},{type:"limit_count",limit:{max:2}}]}]}]}"#,
            "minecraft:loot_table",
            &reg,
        )
        .is_ok());
    }

    #[test]
    fn bare_limit_count_is_an_exact_count() {
        let reg = Registries::default();
        // `MinMaxBounds.Ints` bare form: exact, so it materialises
        // absolutely (the loot owner applies `limit:2` the same way)
        // instead of being rejected as not-a-map.
        let m = inline_item_modifier(r#"{type:"limit_count",limit:5}"#, &reg).unwrap();
        assert_eq!(m.count_from(1), Some(5));
        assert_eq!(m.count_from(64), Some(5));
        // Exactness resets an earlier unknown (conditional) effect.
        let m = inline_item_modifier(
            r#"[{type:"set_count",count:9,conditions:[{type:"minecraft:survives_explosion"}]},{type:"limit_count",limit:3}]"#,
            &reg,
        )
        .unwrap();
        assert_eq!(m.count_from(7), Some(3));
        // A bare non-integer is neither the exact nor the map form,
        // in a modifier or inside an inline loot table.
        assert!(inline_item_modifier(r#"{type:"limit_count",limit:2.5}"#, &reg).is_err());
        assert!(inline_value(
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",functions:[{type:"limit_count",limit:2}]}]}]}"#,
            "minecraft:loot_table",
            &reg,
        )
        .is_ok());
    }

    #[test]
    fn dispatcher_weighted_and_field_shapes_decode() {
        let reg = Registries::default();
        // Cases/distribution entries decode, not just the list shape.
        for bad in [
            r#"{type:"set_count",count:{type:"number_dispatcher",cases:[{}]}}"#,
            r#"{type:"set_count",count:{type:"number_dispatcher",cases:[{condition:{},value:1}]}}"#,
            r#"{type:"set_count",count:{type:"number_dispatcher",cases:[{condition:{type:"survives_explosion"},value:{type:"uniform"}}]}}"#,
            // The `provider`/`fallback` spellings are not codec fields.
            r#"{type:"set_count",count:{type:"number_dispatcher",cases:[{condition:{type:"survives_explosion"},provider:1}],fallback:0}}"#,
            r#"{type:"set_count",count:{type:"weighted_list",distribution:[{data:1,weight:0}]}}"#,
            r#"{type:"set_count",count:{type:"weighted_list",distribution:[{data:{},weight:1}]}}"#,
            r#"{type:"set_count",count:{type:"weighted_list",distribution:[{data:1,weight:-1}]}}"#,
            // Weight is a plain int, not a constant provider.
            r#"{type:"set_count",count:{type:"weighted_list",distribution:[{data:1,weight:{type:"constant",value:1}}]}}"#,
            r#"{type:"set_count",count:{type:"score",score:5,target:"this"}}"#,
            // Predicate/modifier fields are typed, not mere presence.
            r#"{type:"set_count",count:1,conditions:[{type:"weather_check",raining:"yes"}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:"Not Valid"}]}"#,
            // `time_check`'s `value` is a range, not a provider.
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:{type:"uniform",min:1,max:2}}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:{min:"x"}}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:2.5}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"reference",name:5}]}"#,
            r#"{type:"set_enchantments",enchantments:{"minecraft:sharpness":"Not Valid"}}"#,
            r#"{type:"set_potion",id:5}"#,
            r#"{type:"set_lore",lore:{}}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
        for good in [
            r#"{type:"set_count",count:{type:"number_dispatcher",cases:[{condition:{type:"survives_explosion"},value:2}],default:1}}"#,
            r#"{type:"set_count",count:{type:"weighted_list",distribution:[{data:1,weight:3},{data:2,weight:0}]}}"#,
            r#"{type:"set_enchantments",enchantments:{"minecraft:sharpness":5}}"#,
            // The `time_check` range forms: bare exact value and
            // `{min, max}` bounds (either bound optional).
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:6000}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:{min:0,max:12000},period:24000}]}"#,
            r#"{type:"set_count",count:1,conditions:[{type:"time_check",value:{min:1000}}]}"#,
        ] {
            assert!(inline_item_modifier(good, &reg).is_ok(), "{good}");
        }
        // Loot structure malformations are codec errors, not empty tables.
        for bad in [
            r#"{pools:[5]}"#,
            r#"{pools:[{entries:[5]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:bogus"}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:loot_table"}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:group"}]}]}"#,
            r#"{pools:[{rolls:"Not Valid",entries:[]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",functions:{type:"set_count",count:2}}]}]}"#,
        ] {
            assert!(inline_value(bad, "minecraft:loot_table", &reg).is_err(), "{bad}");
        }
    }

    #[test]
    fn float_and_oversized_int_providers_are_codec_errors() {
        let reg = Registries::default();
        for bad in [
            r#"{type:"set_count",count:2.5}"#,
            r#"{type:"set_count",count:3000000000l}"#,
            r#"{type:"set_count",count:{type:"constant",value:2.5}}"#,
            r#"{type:"limit_count",limit:{max:2.5}}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
        // A float provider still takes any numeric plain form.
        assert!(inline_item_modifier(r#"{type:"set_damage",damage:0.5}"#, &reg).is_ok());
        assert!(inline_item_modifier(r#"{type:"set_damage",damage:1}"#, &reg).is_ok());
    }

    #[test]
    fn conditional_loot_decodes_and_malformed_loot_is_rejected() {
        let reg = Registries::default();
        // Conditional entry/pool and a provider `rolls` are valid
        // codec values: evaluating them is the roll owner's job.
        for text in [
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:diamond",conditions:[{type:"minecraft:random_chance",chance:0.0}]}]}]}"#,
            r#"{pools:[{conditions:[{type:"minecraft:survives_explosion"}],entries:[{type:"minecraft:item",name:"minecraft:diamond"}]}]}"#,
            r#"{pools:[{rolls:{type:"uniform",min:1,max:3},entries:[{type:"minecraft:item",name:"minecraft:apple"}]}]}"#,
        ] {
            assert!(
                inline_value(text, "minecraft:loot_table", &reg).is_ok(),
                "{text}"
            );
        }
        // Malformed shapes are codec errors, not silently empty tables.
        for bad in [
            r#"{pools:{}}"#,
            r#"{pools:[{rolls:2.5,entries:[{type:"minecraft:item",name:"minecraft:apple"}]}]}"#,
            r#"{pools:[{entries:{}}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:item"}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",functions:[{type:"set_count"}]}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",conditions:[{}]}]}]}"#,
        ] {
            assert!(
                inline_value(bad, "minecraft:loot_table", &reg).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn pool_table_and_composite_functions_decode_and_bad_entries_error() {
        let reg = Registries::default();
        // Functions at entry, composite, pool and table level, a tag
        // entry and out-of-materialiser-range rolls all decode; the
        // roll owner applies or honestly rejects them.
        for good in [
            r#"{functions:[{type:"set_count",count:5,add:true}],pools:[{functions:[{type:"limit_count",limit:{max:2}}],entries:[{type:"minecraft:group",functions:[{type:"set_count",count:1,add:true}],children:[{type:"minecraft:item",name:"minecraft:apple",functions:[{type:"set_count",count:3}]}]}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:tag",name:"minecraft:logs"}]}]}"#,
            r#"{pools:[{rolls:65,entries:[{type:"minecraft:item",name:"minecraft:apple"}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:empty"}]}]}"#,
            // Weight 0 is in range and quality may be negative.
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",weight:0,quality:-2}]}]}"#,
        ] {
            assert!(
                inline_value(good, "minecraft:loot_table", &reg).is_ok(),
                "{good}"
            );
        }
        for bad in [
            // Unknown / typeless entries and bad names are not dropped.
            r#"{pools:[{entries:[{type:"minecraft:bogus"}]}]}"#,
            r#"{pools:[{entries:[{name:"minecraft:apple"}]}]}"#,
            r#"{pools:[{entries:[{type:"minecraft:item",name:"Not Valid"}]}]}"#,
            // A negative entry weight is out of the codec's range,
            // not an entry that silently never rolls.
            r#"{pools:[{entries:[{type:"minecraft:item",name:"minecraft:apple",weight:-1}]}]}"#,
            // Malformed pool/table functions are codec errors even
            // when no stack would be given.
            r#"{functions:[{type:"set_count"}],pools:[]}"#,
            r#"{pools:[{functions:[{type:"set_count"}],conditions:[{type:"minecraft:survives_explosion"}],entries:[]}]}"#,
        ] {
            assert!(
                inline_value(bad, "minecraft:loot_table", &reg).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn cross_kind_providers_and_conditional_condition_decode() {
        let reg = Registries::default();
        // Binomial `p` and `from_float` wrap float providers inside
        // an int provider; `from_int` wraps an int provider.
        assert!(inline_item_modifier(
            r#"{type:"set_count",count:{type:"binomial",n:3,p:0.5}}"#, &reg).is_ok());
        assert!(inline_item_modifier(
            r#"{type:"set_count",count:{type:"from_float",input:1.5}}"#, &reg).is_ok());
        assert!(inline_item_modifier(
            r#"{type:"set_damage",damage:{type:"from_int",input:1}}"#, &reg).is_ok());
        assert!(inline_item_modifier(
            r#"{type:"set_count",count:{type:"binomial",n:3,p:"Not Valid"}}"#, &reg).is_err());
        assert!(inline_item_modifier(
            r#"{type:"set_count",count:{type:"conditional",condition:"Not Valid",on_true:1}}"#,
            &reg).is_err());
    }

    #[test]
    fn nested_constant_and_loot_providers_and_bonus_rolls_decode() {
        let reg = Registries::default();
        for bad in [
            // A constant's value is a plain number, not a provider.
            r#"{type:"set_count",count:{type:"constant",value:{type:"uniform",min:1,max:2}}}"#,
            r#"{type:"set_damage",damage:{type:"constant",value:{type:"constant",value:1}}}"#,
            // Loot float-provider fields decode, not mere presence.
            r#"{type:"enchant_with_levels",levels:"Not Valid"}"#,
            r#"{type:"enchanted_count_increase",enchantment:"minecraft:looting",count:{type:"uniform"}}"#,
            r#"{type:"set_ominous_bottle_amplifier",amplifier:{}}"#,
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune"}"#,
            r#"{type:"copy_name"}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
        for good in [
            r#"{type:"enchant_with_levels",levels:{type:"uniform",min:20.0,max:39.0}}"#,
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:ore_drops"}"#,
        ] {
            assert!(inline_item_modifier(good, &reg).is_ok(), "{good}");
        }
        // Predicate chances are float providers too.
        assert!(inline_value(
            r#"{type:"minecraft:random_chance",chance:"Not Valid"}"#, "minecraft:predicate", &reg).is_err());
        assert!(inline_value(
            r#"{type:"minecraft:table_bonus",enchantment:"minecraft:looting",chances:[0.5,"Not Valid"]}"#,
            "minecraft:predicate", &reg).is_err());
        // bonus_rolls is a float provider: numeric/provider forms
        // decode (the roll owner applies them), a string does not.
        let pool = |bonus: &str| format!(
            r#"{{pools:[{{bonus_rolls:{bonus},entries:[{{type:"minecraft:item",name:"minecraft:apple"}}]}}]}}"#);
        for bonus in ["0.0", "1", "0.5", r#"{type:"uniform",min:0.0,max:4.0}"#] {
            assert!(
                inline_value(&pool(bonus), "minecraft:loot_table", &reg).is_ok(),
                "{bonus}"
            );
        }
        assert!(inline_value(&pool(r#""Not Valid""#), "minecraft:loot_table", &reg).is_err());
    }
}

#[cfg(test)]
mod builtin_type_tests {
    use super::*;

    #[test]
    fn bogus_minecraft_types_are_codec_errors_with_default_registries() {
        // The Bedrock production callers pass Registries::default():
        // a bogus vanilla type must not decode there (it used to,
        // because dispatch skipped the check on an empty registry).
        let reg = Registries::default();
        for (registry, text) in [
            ("minecraft:predicate", r#"{type:"minecraft:bogus"}"#),
            ("minecraft:predicate", r#"{type:"bogus"}"#),
            ("minecraft:item_modifier", r#"{type:"minecraft:bogus"}"#),
            ("minecraft:dialog", r#"{type:"minecraft:bogus",title:"x"}"#),
            ("minecraft:slot_source", r#"{type:"minecraft:bogus"}"#),
            (
                "minecraft:context_int_provider",
                r#"{type:"minecraft:bogus"}"#,
            ),
            (
                "minecraft:worldgen/feature",
                r#"{type:"minecraft:bogus"}"#,
            ),
        ] {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            let err = decode(registry, &tag, &reg).unwrap_err();
            assert!(
                err.contains("Unknown registry key in ResourceKey[minecraft:root / "),
                "{registry} {text}: {err}"
            );
            assert!(err.contains("minecraft:bogus"), "{registry}: {err}");
        }
        // Nested bogus types gate the production entry points too.
        assert!(
            inline_item_modifier(
                r#"{type:"sequence",functions:[{type:"minecraft:bogus"}]}"#,
                &reg
            )
            .is_err()
        );
        assert!(
            inline_item_modifier(
                r#"{type:"set_count",count:{type:"minecraft:bogus"}}"#,
                &reg
            )
            .is_err()
        );
        assert!(
            inline_value(
                r#"{type:"minecraft:all_of",terms:[{type:"minecraft:bogus"}]}"#,
                "minecraft:predicate",
                &reg
            )
            .is_err()
        );
    }

    #[test]
    fn valid_and_custom_namespace_types_still_decode() {
        let reg = Registries::default();
        for (registry, text) in [
            ("minecraft:predicate", r#"{type:"minecraft:weather_check"}"#),
            ("minecraft:item_modifier", r#"{type:"minecraft:explosion_decay"}"#),
            ("minecraft:item_modifier", r#"{type:"minecraft:set_book_cover"}"#),
            ("minecraft:dialog", r#"{type:"minecraft:notice",title:"x"}"#),
            (
                "minecraft:context_float_provider",
                r#"{type:"minecraft:uniform",min:0.0,max:1.0}"#,
            ),
            // A custom-namespace type may live in a registry the
            // Bedrock side has not supplied; it is not rejected.
            ("minecraft:predicate", r#"{type:"mypack:custom"}"#),
            ("minecraft:item_modifier", r#"{type:"mypack:custom"}"#),
        ] {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            assert_eq!(decode(registry, &tag, &reg), Ok(()), "{registry} {text}");
        }
        // A registry this module has no codec for is refused.
        let (tag, _) = horizon_core::nbt::parse_snbt("{}").unwrap();
        assert_eq!(
            decode("minecraft:bogus_registry", &tag, &reg),
            Err("Unknown registry: minecraft:bogus_registry".into())
        );
    }

    #[test]
    fn builtin_type_lists_stay_sorted_for_binary_search() {
        // `dispatch` binary-searches these lists on every decode
        // with default registries; an unsorted insertion would
        // silently turn a valid type into an unknown-type error,
        // so sortedness (and search agreement) is locked here.
        for registry in [
            "minecraft:loot_condition_type",
            "minecraft:loot_function_type",
            "minecraft:context_int_provider_type",
            "minecraft:context_float_provider_type",
            "minecraft:dialog_type",
            "minecraft:slot_source_type",
            "minecraft:worldgen/feature_type",
        ] {
            let types = builtin_types(registry).expect("built-in list");
            assert!(types.is_sorted(), "{registry} list is not sorted");
            for ty in types {
                assert!(types.binary_search(ty).is_ok(), "{registry} {ty}");
            }
            assert!(types.binary_search(&"bogus_type").is_err(), "{registry}");
        }
    }
}

#[cfg(test)]
mod nested_shape_tests {
    use super::*;

    #[test]
    fn nested_entry_and_field_shapes_are_codec_errors() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // set_contents entries decode as loot pool entries.
        assert!(modifier(r#"{type:"set_contents",entries:[{type:"minecraft:item",name:"minecraft:stone"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_contents",entries:[{type:"minecraft:item"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_contents",entries:[{type:"minecraft:bogus"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_contents",entries:[5]}"#).is_err());
        // Stew effects, banner patterns, lore, pages, attributes.
        assert!(modifier(r#"{type:"set_stew_effect",effects:[{type:"minecraft:speed",duration:100}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_stew_effect",effects:[{duration:"x"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:stripe_bottom",color:"red"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:stripe_bottom"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_lore",lore:["hi",{text:"x"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_lore",lore:[5]}"#).is_err());
        assert!(modifier(r#"{type:"set_writable_book_pages",pages:["a",{raw:"b"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_writable_book_pages",pages:[5]}"#).is_err());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{modifier:{amount:"x"}}]}"#).is_err());
        // All-optional codecs still decode their optional fields.
        assert!(modifier(r##"{type:"enchant_randomly",options:"#minecraft:treasure"}"##).is_ok());
        assert!(modifier(r#"{type:"enchant_randomly",options:5}"#).is_err());
        assert!(modifier(r#"{type:"set_name",name:5}"#).is_err());
        assert!(modifier(r#"{type:"exploration_map",zoom:"x"}"#).is_err());
        // exploration_map's destination is a structure tag and its
        // bool is `skip_existing_chunks`, not `skip_existing_structures`.
        assert!(modifier(r##"{type:"exploration_map",destination:"#minecraft:on_treasure_maps",skip_existing_chunks:0b}"##).is_ok());
        assert!(modifier(r##"{type:"exploration_map",destination:"#"}"##).is_err());
        assert!(modifier(r#"{type:"exploration_map",skip_existing_chunks:"x"}"#).is_err());
        assert!(modifier(r#"{type:"set_custom_model_data",flags:[1b],floats:[0.5]}"#).is_ok());
        assert!(modifier(r#"{type:"set_custom_model_data",flags:["x"]}"#).is_err());
        // killed_by_player's optional inverse is a bool.
        assert!(inline_value(r#"{type:"killed_by_player",inverse:1b}"#, "minecraft:predicate", &reg).is_ok());
        assert!(inline_value(r#"{type:"killed_by_player",inverse:"x"}"#, "minecraft:predicate", &reg).is_err());
    }

    #[test]
    fn presence_only_nested_shapes_are_codec_errors() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // A filtered function's item_filter is an ItemPredicate map.
        assert!(modifier(r#"{type:"filtered",item_filter:{items:"minecraft:stone"},on_pass:{type:"discard"}}"#).is_ok());
        assert!(modifier(r#"{type:"filtered",item_filter:5,on_pass:{type:"discard"}}"#).is_err());
        // Its fields decode too: a malformed items/count/components/
        // predicates silently matched nothing (or everything) in
        // the loot owner instead of reporting a codec error.
        assert!(modifier(r##"{type:"filtered",item_filter:{items:"#minecraft:logs",count:{min:2,max:5},components:{},predicates:{"minecraft:custom_data":{}}},on_pass:{type:"discard"}}"##).is_ok());
        assert!(modifier(r#"{type:"filtered",item_filter:{items:["minecraft:stone"],count:3},on_pass:{type:"discard"}}"#).is_ok());
        for bad in [
            r#"{type:"filtered",item_filter:{items:5},on_pass:{type:"discard"}}"#,
            r#"{type:"filtered",item_filter:{items:[5]},on_pass:{type:"discard"}}"#,
            r##"{type:"filtered",item_filter:{items:"#"},on_pass:{type:"discard"}}"##,
            r##"{type:"filtered",item_filter:{items:["#minecraft:logs"]},on_pass:{type:"discard"}}"##,
            r#"{type:"filtered",item_filter:{count:"x"},on_pass:{type:"discard"}}"#,
            r#"{type:"filtered",item_filter:{count:{min:"x"}},on_pass:{type:"discard"}}"#,
            r#"{type:"filtered",item_filter:{components:5},on_pass:{type:"discard"}}"#,
            r#"{type:"filtered",item_filter:{predicates:5},on_pass:{type:"discard"}}"#,
            r#"{type:"filtered",item_filter:{predicates:{"Not Valid":{}}},on_pass:{type:"discard"}}"#,
        ] {
            assert!(modifier(bad).is_err(), "{bad}");
        }
        // `match_tool`'s predicate is the same ItemPredicate.
        assert!(inline_value(r#"{type:"match_tool",predicate:{items:"minecraft:stone",count:{max:2}}}"#, "minecraft:predicate", &reg).is_ok());
        assert!(inline_value(r#"{type:"match_tool",predicate:{items:5}}"#, "minecraft:predicate", &reg).is_err());
        // Holder-set options: elements decode, a #tag is whole-set only.
        assert!(modifier(r##"{type:"enchant_randomly",options:"#minecraft:treasure"}"##).is_ok());
        assert!(modifier(r#"{type:"enchant_randomly",options:["minecraft:sharpness"]}"#).is_ok());
        assert!(modifier(r#"{type:"enchant_randomly",options:[5]}"#).is_err());
        assert!(modifier(r##"{type:"enchant_randomly",options:["#minecraft:treasure"]}"##).is_err());
        assert!(modifier(r##"{type:"enchant_randomly",options:"#"}"##).is_err());
        assert!(modifier(r#"{type:"set_instrument",options:["minecraft:ponder_goat_horn"]}"#).is_ok());
        assert!(modifier(r#"{type:"set_instrument",options:[5]}"#).is_err());
        // The single inline holder map is the compact form of the
        // one-element list, not a `Not a list` codec error.
        assert!(modifier(r#"{type:"enchant_randomly",options:{description:"x"}}"#).is_ok());
        assert!(modifier(r#"{type:"set_instrument",options:{sound_event:"minecraft:item.goat_horn.sound.0"}}"#).is_ok());
        assert!(modifier(r#"{type:"enchant_with_levels",levels:30,options:{description:"x"}}"#).is_ok());
        // enchant_with_levels options is the same holder set, and
        // enchant_randomly only_compatible is a bool.
        assert!(modifier(r#"{type:"enchant_with_levels",levels:30,options:["minecraft:sharpness"]}"#).is_ok());
        assert!(modifier(r#"{type:"enchant_with_levels",levels:30,options:[5]}"#).is_err());
        assert!(modifier(r##"{type:"enchant_with_levels",levels:30,options:"#minecraft:treasure"}"##).is_ok());
        assert!(modifier(r#"{type:"enchant_randomly",only_compatible:0b}"#).is_ok());
        assert!(modifier(r#"{type:"enchant_randomly",only_compatible:"x"}"#).is_err());
        // A tag entry's expand is a bool.
        assert!(inline_value(r#"{pools:[{entries:[{type:"minecraft:tag",name:"minecraft:logs",expand:1b}]}]}"#, "minecraft:loot_table", &reg).is_ok());
        assert!(inline_value(r#"{pools:[{entries:[{type:"minecraft:tag",name:"minecraft:logs",expand:"x"}]}]}"#, "minecraft:loot_table", &reg).is_err());
        // toggle_tooltips values are booleans keyed by component ids.
        assert!(modifier(r#"{type:"toggle_tooltips",toggles:{"minecraft:lore":0b}}"#).is_ok());
        assert!(modifier(r#"{type:"toggle_tooltips",toggles:{"minecraft:lore":"x"}}"#).is_err());
        // copy_components include/exclude are component id lists.
        assert!(modifier(r#"{type:"copy_components",source:"block_entity",include:["minecraft:custom_name"]}"#).is_ok());
        assert!(modifier(r#"{type:"copy_components",source:"block_entity",exclude:[5]}"#).is_err());
        assert!(modifier(r#"{type:"copy_components",source:"block_entity",include:"minecraft:custom_name"}"#).is_err());
        // The copy_components source is a context enum (an entity
        // target, `block_entity` or `tool`), not any string:
        // `source:"bogus"` used to decode and copy from nothing.
        for source in [
            "block_entity",
            "tool",
            "this",
            "attacker",
            "direct_attacker",
            "attacking_player",
            "target_entity",
            "interacting_entity",
        ] {
            assert!(
                modifier(&format!(
                    r#"{{type:"copy_components",source:"{source}"}}"#
                ))
                .is_ok(),
                "{source}"
            );
        }
        assert!(modifier(r#"{type:"copy_components",source:"bogus"}"#).is_err());
        assert!(modifier(r#"{type:"copy_components",source:5}"#).is_err());
        // Copying `custom_name` is a name change the modify path
        // does not apply, so it is disclosed like `copy_name`:
        // included (any vanilla spelling), or no `include` at all
        // (every component copies), unless `exclude` filters it
        // out; an `include` omitting it and a foreign-namespace
        // namesake write no vanilla name. A conditional copy is
        // disclosed too and claims no count.
        for text in [
            r#"{type:"copy_components",source:"block_entity",include:["minecraft:custom_name"]}"#,
            r#"{type:"copy_components",source:"block_entity",include:["custom_name"]}"#,
            r#"{type:"copy_components",source:"block_entity"}"#,
            r#"{type:"copy_components",source:"block_entity",exclude:["minecraft:lore"]}"#,
        ] {
            assert!(modifier(text).unwrap().custom_name, "{text}");
        }
        for text in [
            r#"{type:"copy_components",source:"block_entity",include:["minecraft:lore"]}"#,
            r#"{type:"copy_components",source:"block_entity",include:[]}"#,
            r#"{type:"copy_components",source:"block_entity",exclude:["minecraft:custom_name"]}"#,
            r#"{type:"copy_components",source:"block_entity",include:["minecraft:custom_name"],exclude:["custom_name"]}"#,
            r#"{type:"copy_components",source:"block_entity",include:["foo:custom_name"]}"#,
        ] {
            assert!(!modifier(text).unwrap().custom_name, "{text}");
        }
        let conditional = modifier(
            r#"[{type:"set_count",count:4},{type:"copy_components",source:"block_entity",conditions:[{type:"minecraft:survives_explosion"}]}]"#,
        )
        .unwrap();
        assert!(conditional.custom_name);
        assert_eq!(conditional.count_from(5), None);
        // A loot table's optional type/random_sequence are ids.
        assert!(inline_value(r#"{type:"minecraft:block",random_sequence:"minecraft:blocks/stone",pools:[]}"#, "minecraft:loot_table", &reg).is_ok());
        assert!(inline_value(r#"{type:5,pools:[]}"#, "minecraft:loot_table", &reg).is_err());
        assert!(inline_value(r#"{random_sequence:"Not Valid",pools:[]}"#, "minecraft:loot_table", &reg).is_err());
        // A simple_block feature's to_place is a provider map.
        assert!(inline_value(r#"{type:"minecraft:simple_block",to_place:{type:"minecraft:simple_state_provider",state:{Name:"minecraft:stone"}}}"#, "minecraft:worldgen/feature", &reg).is_ok());
        assert!(inline_value(r#"{type:"minecraft:simple_block",to_place:5}"#, "minecraft:worldgen/feature", &reg).is_err());
    }

    #[test]
    fn bonus_copy_attribute_and_book_cover_shapes_are_codec_errors() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // apply_bonus: formula is a vanilla formula id string and
        // its parameters are numeric, never silently defaulted.
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:uniform_bonus_count",parameters:{bonusMultiplier:2}}"#).is_ok());
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:binomial_with_bonus_count",parameters:{extra:3,probability:0.5}}"#).is_ok());
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:bogus"}"#).is_err());
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:{type:"minecraft:ore_drops"}}"#).is_err());
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:uniform_bonus_count",parameters:{bonusMultiplier:"x"}}"#).is_err());
        assert!(modifier(r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:binomial_with_bonus_count",parameters:5}"#).is_err());
        // copy_custom_data ops decode element by element.
        assert!(modifier(r#"{type:"copy_custom_data",source:"block_entity",target:"this",ops:[{source:"a",target:"b",op:"merge"}]}"#).is_ok());
        assert!(modifier(r#"{type:"copy_custom_data",source:"block_entity",target:"this",ops:[5]}"#).is_err());
        assert!(modifier(r#"{type:"copy_custom_data",source:"block_entity",target:"this",ops:[{source:"a",target:"b",op:"bogus"}]}"#).is_err());
        assert!(modifier(r#"{type:"copy_custom_data",source:"block_entity",target:"this",ops:[{source:"a",op:"replace"}]}"#).is_err());
        // set_attributes entries carry attribute + modifier + slots.
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"add_value"},slots:"mainhand"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{}]}"#).is_err());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"bogus"}}]}"#).is_err());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"add_value"},slots:[5]}]}"#).is_err());
        // Slot groups are enum names, single or listed.
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"add_value"},slots:["mainhand","offhand"]}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"add_value"},slots:"bogus"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_attributes",modifiers:[{attribute:"minecraft:attack_damage",modifier:{id:"minecraft:bonus",amount:5.0,operation:"add_value"},slots:["armor","bogus"]}]}"#).is_err());
        // Banner pattern colors are dye-color enum names.
        assert!(modifier(r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:stripe_bottom",color:"light_blue"}]}"#).is_ok());
        assert!(modifier(r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:stripe_bottom",color:"bogus"}]}"#).is_err());
        assert!(modifier(r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:stripe_bottom",color:5}]}"#).is_err());
        assert!(modifier(r#"{type:"set_attributes",replace:"x",modifiers:[]}"#).is_err());
        // set_book_cover's optional fields still decode.
        assert!(modifier(r#"{type:"set_book_cover",title:{raw:"A Guide"},author:"Cartographer",generation:2}"#).is_ok());
        assert!(modifier(r#"{type:"set_book_cover",title:5}"#).is_err());
        assert!(modifier(r#"{type:"set_book_cover",title:{filtered:"x"}}"#).is_err());
        assert!(modifier(r#"{type:"set_book_cover",author:5}"#).is_err());
        assert!(modifier(r#"{type:"set_book_cover",generation:4}"#).is_err());
        // The same gate runs inside an inline loot table's functions
        // on the production /loot path.
        assert!(inline_value(
            r#"{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:stone",functions:[{type:"set_attributes",modifiers:[{}]}]}]}]}"#,
            "minecraft:loot_table",
            &reg,
        )
        .is_err());
    }

    #[test]
    fn entity_target_and_name_target_enums_are_codec_errors() {
        let reg = Registries::default();
        // The serialized EntityTarget names decode; a bogus one is a
        // codec error on every production gate that carries it
        // (predicate, modifier, score provider, loot-table entry).
        for target in [
            "this",
            "attacker",
            "direct_attacker",
            "attacking_player",
            "target_entity",
            "interacting_entity",
        ] {
            assert!(inline_value(
                &format!(r#"{{type:"entity_properties",entity:"{target}",predicate:{{}}}}"#),
                "minecraft:predicate",
                &reg,
            )
            .is_ok(), "{target}");
            assert!(inline_item_modifier(
                &format!(r#"{{type:"copy_name",source:"{target}"}}"#),
                &reg,
            )
            .is_ok(), "{target}");
        }
        for bad in [
            r#"{type:"entity_properties",entity:"bogus",predicate:{}}"#,
            r#"{type:"entity_scores",entity:"killer",scores:{}}"#,
        ] {
            assert!(
                inline_value(bad, "minecraft:predicate", &reg).is_err(),
                "{bad}"
            );
        }
        for bad in [
            r#"{type:"copy_name",source:"bogus"}"#,
            r#"{type:"copy_name",source:5}"#,
            r#"{type:"set_name",name:"x",target:"bogus"}"#,
            r#"{type:"set_name",name:"x",entity:"bogus"}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:"bogus"}}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
        for good in [
            r#"{type:"set_name",name:"x",target:"item_name"}"#,
            r#"{type:"set_name",name:"x",target:"custom_name",entity:"this"}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:"this"}}"#,
        ] {
            assert!(inline_item_modifier(good, &reg).is_ok(), "{good}");
        }
        // The same gate inside an inline loot table on /loot.
        assert!(inline_value(
            r#"{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:stone",conditions:[{type:"entity_properties",entity:"bogus",predicate:{}}]}]}]}"#,
            "minecraft:loot_table",
            &reg,
        )
        .is_err());
    }

    #[test]
    fn unmaterialisable_functions_invalidate_the_claimed_count() {
        let reg = Registries::default();
        // A later conditional/count-affecting/referenced function
        // could override an earlier absolute set_count: no count is
        // claimed, and a relative add after it stays blocked until
        // an absolute set_count resets.
        for text in [
            r#"[{type:"set_count",count:4},{type:"set_count",count:9,conditions:[{type:"minecraft:survives_explosion"}]}]"#,
            r#"[{type:"set_count",count:4},{type:"filtered",item_filter:{},on_pass:{type:"set_count",count:9}}]"#,
            r#"[{type:"set_count",count:4},{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:ore_drops"}]"#,
            r#"[{type:"set_count",count:4},{type:"explosion_decay"}]"#,
            r#"[{type:"set_count",count:4},{type:"reference",name:"minecraft:foo"}]"#,
            r#"[{type:"set_count",count:4},{type:"foo:whatever"}]"#,
            r#"[{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"minecraft:ore_drops"},{type:"set_count",count:2,add:true}]"#,
        ] {
            assert_eq!(
                inline_item_modifier(text, &reg).unwrap().count_from(5),
                None,
                "{text}"
            );
        }
        // An absolute set_count after such a function is final, and
        // a known non-count function leaves the claim standing.
        let m = inline_item_modifier(
            r#"[{type:"explosion_decay"},{type:"set_count",count:3},{type:"set_damage",damage:0.5}]"#,
            &reg,
        )
        .unwrap();
        assert_eq!(m.count_from(5), Some(3));
        // Name disclosure: item_name is not custom_name, copy_name
        // and a custom_name removal are.
        assert!(!inline_item_modifier(r#"{type:"set_name",name:"x",target:"item_name"}"#, &reg).unwrap().custom_name);
        assert!(inline_item_modifier(r#"{type:"copy_name",source:"this"}"#, &reg).unwrap().custom_name);
        assert!(inline_item_modifier(r#"{type:"set_components",components:{"!minecraft:custom_name":{}}}"#, &reg).unwrap().custom_name);
        // A name writer nested under conditions / a filtered branch
        // claims no count, but is still disclosed, never dropped.
        for text in [
            r#"[{type:"set_count",count:4},{type:"set_name",name:"x",conditions:[{type:"minecraft:survives_explosion"}]}]"#,
            r#"{type:"filtered",item_filter:{},on_pass:{type:"copy_name",source:"this"}}"#,
            r#"{type:"sequence",functions:[{type:"set_name",name:"x"}],conditions:[{type:"minecraft:survives_explosion"}]}"#,
        ] {
            let m = inline_item_modifier(text, &reg).unwrap();
            assert!(m.custom_name, "{text}");
            assert_eq!(m.count_from(5), None, "{text}");
        }
    }

    #[test]
    fn list_operation_and_nested_shapes_decode() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // The ListOperation object form the loot owner applies.
        assert!(modifier(r#"{type:"set_custom_model_data",floats:{mode:"append",values:[{type:"minecraft:constant",value:2.0}]},flags:{mode:"replace_all",values:[true]},strings:{values:["new"]},colors:{mode:"insert",offset:0,values:[16711680]}}"#).is_ok());
        for bad in [
            r#"{type:"set_custom_model_data",floats:{mode:"sideways",values:[1.0]}}"#,
            r#"{type:"set_custom_model_data",floats:{mode:"append"}}"#,
            r#"{type:"set_custom_model_data",flags:{values:["x"]}}"#,
            r#"{type:"set_custom_model_data",colors:{values:[1.5]}}"#,
            r#"{type:"set_lore",mode:"sideways",lore:["hi"]}"#,
            r#"{type:"set_lore",mode:"insert",offset:-1,lore:["hi"]}"#,
            r#"{type:"set_written_book_pages",mode:"append",pages:["hi"],size:"x"}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:{}}}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:{name:5}}}"#,
        ] {
            assert!(modifier(bad).is_err(), "{bad}");
        }
        assert!(modifier(r#"{type:"set_lore",mode:"append",lore:["hi"]}"#).is_ok());
        assert!(modifier(r#"{type:"set_count",count:{type:"score",score:"kills",target:{name:"Steve"}}}"#).is_ok());
        // block_state_property values are state strings.
        assert!(inline_value(r#"{type:"block_state_property",block:"minecraft:oak_log",properties:{axis:"y"}}"#, "minecraft:predicate", &reg).is_ok());
        assert!(inline_value(r#"{type:"block_state_property",block:"minecraft:oak_log",properties:{axis:5}}"#, "minecraft:predicate", &reg).is_err());
    }

    #[test]
    fn custom_namespace_types_do_not_materialise_as_vanilla() {
        let reg = Registries::default();
        // A datapack/mod type sharing a vanilla path decodes (its
        // registry is not supplied) but contributes no count/name.
        let foreign = inline_item_modifier(r#"{type:"foo:set_count",count:5}"#, &reg).unwrap();
        assert!(foreign.count_ops.is_empty() && !foreign.custom_name);
        let foreign_name = inline_item_modifier(
            r#"{type:"foo:set_components",components:{"foo:custom_name":"x"}}"#,
            &reg,
        )
        .unwrap();
        assert!(!foreign_name.custom_name);
        for text in [
            r#"{type:"set_count",count:5}"#,
            r#"{type:":set_count",count:5}"#,
            r#"{type:"minecraft:set_count",count:5}"#,
        ] {
            let m = inline_item_modifier(text, &reg).unwrap();
            assert_eq!(m.count_ops, vec![InlineCountOp::Set(5)], "{text}");
        }
        // The `:path` form is the same vanilla kind for the
        // constant provider and for name disclosure too, not only
        // for `dispatch`'s decode gate.
        let colon = inline_item_modifier(
            r#"{type:":set_count",count:{type:":constant",value:6}}"#,
            &reg,
        )
        .unwrap();
        assert_eq!(colon.count_ops, vec![InlineCountOp::Set(6)]);
        assert!(
            inline_item_modifier(
                r#"{type:":set_components",components:{"!:custom_name":{}}}"#,
                &reg,
            )
            .unwrap()
            .custom_name
        );
        // An `apply_bonus` formula spelled bare or `:path` names
        // the `minecraft:` formula, so a bogus one is a codec
        // error in every spelling; a custom-namespace formula
        // still passes, as its registry is not supplied.
        for good in [
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"ore_drops"}"#,
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:":ore_drops"}"#,
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"foo:bogus"}"#,
        ] {
            assert!(inline_item_modifier(good, &reg).is_ok(), "{good}");
        }
        for bad in [
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:"bogus"}"#,
            r#"{type:"apply_bonus",enchantment:"minecraft:fortune",formula:":bogus"}"#,
        ] {
            assert!(inline_item_modifier(bad, &reg).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod dialog_shape_tests {
    use super::*;

    #[test]
    fn dialog_fields_decode_their_shapes_not_just_presence() {
        let reg = Registries::default();
        let dialog = |text: &str| inline_value(text, "minecraft:dialog", &reg);
        for good in [
            r#"{type:"notice",title:"x"}"#,
            r#"{type:"notice",title:{text:"x"},action:{label:"OK",width:100}}"#,
            r#"{type:"confirmation",title:"x",yes:{label:"Y"},no:{label:"N",tooltip:"t"}}"#,
            r#"{type:"multi_action",title:"x",columns:2,actions:[{label:"A"}],exit_action:{label:"Back"}}"#,
            r##"{type:"dialog_list",title:"x",dialogs:"#minecraft:pause_screen_additions"}"##,
            r#"{type:"dialog_list",title:"x",dialogs:["minecraft:a",{type:"notice",title:"y"}]}"#,
            r#"{type:"server_links",title:"x",after_action:"wait_for_response",can_close_with_escape:true}"#,
        ] {
            assert!(dialog(good).is_ok(), "{good}");
        }
        for bad in [
            r#"{type:"notice",title:5}"#,
            r#"{type:"notice",title:"x",action:5}"#,
            r#"{type:"notice",title:"x",action:{}}"#,
            r#"{type:"notice",title:"x",after_action:"bogus"}"#,
            r#"{type:"notice",title:"x",pause:5}"#,
            r#"{type:"notice",title:"x",body:[5]}"#,
            r#"{type:"confirmation",title:"x",yes:5,no:{label:"N"}}"#,
            r#"{type:"confirmation",title:"x",yes:{label:5},no:{label:"N"}}"#,
            r#"{type:"multi_action",title:"x",actions:5}"#,
            r#"{type:"multi_action",title:"x",actions:[5]}"#,
            r#"{type:"multi_action",title:"x",columns:"x",actions:[]}"#,
            r#"{type:"dialog_list",title:"x",dialogs:[5]}"#,
            r##"{type:"dialog_list",title:"x",dialogs:["#minecraft:a"]}"##,
            r#"{type:"dialog_list",title:"x",dialogs:[{type:"notice",title:5}]}"#,
            r##"{type:"dialog_list",title:"x",dialogs:"#"}"##,
        ] {
            assert!(dialog(bad).is_err(), "{bad}");
        }
        // Every missing required field is reported, in order,
        // joined with "; " (not just the first group).
        let error = dialog(r#"{type:"confirmation"}"#).unwrap_err();
        assert!(error.starts_with("No key title in MapLike["), "{error}");
        assert!(error.contains("]; No key yes in MapLike["), "{error}");
        assert!(error.contains("]; No key no in MapLike["), "{error}");
        assert!(error.ends_with(']'), "{error}");
        assert_eq!(error.matches("No key ").count(), 3, "{error}");
    }
}

#[cfg(test)]
mod provider_family_tests {
    use super::*;

    #[test]
    fn provider_families_missing_types_and_reference_forms_decode() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // Both-family types the builtin lists used to omit, the
        // dispatched score-target forms, a checked score/storage
        // `fallback`, holder-set `inputs`, and id-reference forms
        // of providers and predicate conditions all decode.
        for good in [
            r#"{type:"set_count",count:{type:"storage",storage:"minecraft:data",path:"a.b",fallback:1}}"#,
            r#"{type:"set_count",count:{type:"environment_attribute",attribute:"minecraft:moon_phase"}}"#,
            r#"{type:"set_damage",damage:{type:"storage",storage:"minecraft:data",path:"a",fallback:0.5}}"#,
            r#"{type:"set_damage",damage:{type:"environment_attribute",attribute:"minecraft:moon_phase"}}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:{type:"context",target:"target_entity"},fallback:0}}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:{type:"fixed",name:"Steve"}}}"#,
            r#"{type:"set_count",count:"minecraft:cooking/time_coal"}"#,
            r#"{type:"set_count",count:{type:"conditional",condition:"minecraft:block/fast_cooking",on_true:"minecraft:cooking/time_coal",on_false:1}}"#,
            r##"{type:"set_count",count:{type:"add",inputs:"#minecraft:foo"}}"##,
            // One inline provider map is the compact holder-set form.
            r#"{type:"set_count",count:{type:"add",inputs:{type:"abs",input:-2}}}"#,
            r#"{type:"set_count",count:{type:"from_float",input:{type:"sin",input:1.0}}}"#,
            r#"{type:"set_damage",damage:{type:"from_int",input:{type:"score",score:"kills",target:"this"}}}"#,
            // `enchantment_level` amount is a level-based value.
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"linear",base:0.1,per_level_above_first:0.05}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"lookup",values:[0.1,0.2],fallback:0.3}}}"#,
        ] {
            assert!(modifier(good).is_ok(), "{good}");
        }
        // A predicate / modifier written by reference decodes too.
        assert!(inline_value(r#""minecraft:foo""#, "minecraft:predicate", &reg).is_ok());
        assert_eq!(
            modifier(r#""minecraft:foo""#).unwrap(),
            InlineItemModifier::default()
        );
        for bad in [
            // Cross-family types are unknown in the other registry.
            r#"{type:"set_count",count:{type:"sin",input:1.0}}"#,
            r#"{type:"set_count",count:{type:"enchantment_level",amount:1}}"#,
            r#"{type:"set_damage",damage:{type:"binomial",n:3,p:0.5}}"#,
            r#"{type:"set_damage",damage:{type:"floor_div",left:7,right:2}}"#,
            r#"{type:"set_damage",damage:{type:"score",score:"kills",target:"this"}}"#,
            // The new types still decode their fields.
            r#"{type:"set_count",count:{type:"storage",storage:"minecraft:data"}}"#,
            r#"{type:"set_count",count:{type:"storage",storage:"minecraft:data",path:"a",fallback:{}}}"#,
            r#"{type:"set_count",count:{type:"environment_attribute",attribute:5}}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:{type:"bogus",name:"Steve"}}}"#,
            r#"{type:"set_count",count:{type:"score",score:"kills",target:"this",fallback:{}}}"#,
            // A level-based amount is not a provider, and its own
            // required fields are checked.
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"uniform",min:1,max:2}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"linear",base:1}}}"#,
            // Malformed reference forms are codec errors.
            r#"{type:"set_count",count:"Not Valid"}"#,
            r#"{type:"set_count",count:{type:"conditional",condition:"Not Valid",on_true:1}}"#,
            r##"{type:"set_count",count:{type:"add",inputs:"#"}}"##,
            // The single inline provider still decodes its fields,
            // and a plain number is neither holder-set form.
            r#"{type:"set_count",count:{type:"add",inputs:{}}}"#,
            r#"{type:"set_count",count:{type:"add",inputs:{type:"uniform"}}}"#,
            r#"{type:"set_count",count:{type:"add",inputs:5}}"#,
        ] {
            assert!(modifier(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn set_custom_data_tag_accepts_lenient_snbt_text() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // Compound form and the lenient SNBT-text form both decode.
        assert!(modifier(r#"{type:"set_custom_data",tag:{a:1b}}"#).is_ok());
        assert!(modifier(r#"{type:"set_custom_data",tag:"{a:1b}"}"#).is_ok());
        assert!(modifier(r#"{type:"set_custom_data",tag:" {a:1b} "}"#).is_ok());
        // A string that is not exactly one compound, and a
        // non-compound tag, stay codec errors.
        assert!(modifier(r#"{type:"set_custom_data",tag:"{a:1b} garbage"}"#).is_err());
        assert!(modifier(r#"{type:"set_custom_data",tag:"[1,2]"}"#).is_err());
        assert!(modifier(r#"{type:"set_custom_data",tag:"not snbt"}"#).is_err());
        assert!(modifier(r#"{type:"set_custom_data",tag:5}"#).is_err());
        assert!(modifier(r#"{type:"set_custom_data"}"#).is_err());
    }

    #[test]
    fn element_or_list_decodes_the_single_element_once() {
        use std::cell::Cell;
        // Invalid single element: one decode, its error reported in
        // both either branches (previously decoded twice, which is
        // exponential over nested slot-source holder chains).
        let (tag, _) = horizon_core::nbt::parse_snbt("5").unwrap();
        let calls = Cell::new(0);
        let err = element_or_list(&tag, &|_| {
            calls.set(calls.get() + 1);
            Err("boom".to_owned())
        })
        .unwrap_err();
        assert_eq!(calls.get(), 1);
        assert_eq!(err.matches("boom").count(), 2, "{err}");
        // List form: the whole-list attempt plus each item, no repeat.
        let (tag, _) = horizon_core::nbt::parse_snbt("[5,6]").unwrap();
        let calls = Cell::new(0);
        let err = element_or_list(&tag, &|_| {
            calls.set(calls.get() + 1);
            Err("boom".to_owned())
        })
        .unwrap_err();
        assert_eq!(calls.get(), 3);
        // Item-first decoding keeps the either error text identical.
        assert_eq!(
            err,
            "Failed to parse either. First: boom; Second: Failed to parse \
             either. First: Not a string; Second: Failed to parse either. \
             First: boom; boom; Second: boom"
        );
        // A valid list form never attempts the single-element branch
        // on the whole list: that attempt serialised the entire list
        // to SNBT for a `Not a map` error the success then discarded.
        let calls = Cell::new(0);
        element_or_list(&tag, &|item| {
            calls.set(calls.get() + 1);
            if matches!(item, Tag::List(_)) {
                Err("whole list".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn level_based_type_id_and_component_list_elements_decode() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // A level-based `type` must parse as a resource location:
        // the empty-path and malformed-namespace forms used to fall
        // into the custom-namespace pass and decode as valid.
        for bad in [
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:""}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:":"}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"minecraft:"}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"Not Valid:linear"}}}"#,
            // Nested level-based children decode the same way.
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"linear",base:{type:""},per_level_above_first:1}}}"#,
            // A component list's elements are components: a number
            // is not one, at any nesting level.
            r#"{type:"set_name",name:[5]}"#,
            r#"{type:"set_name",name:[["hi",5]]}"#,
            r#"{type:"set_lore",lore:[[5]]}"#,
        ] {
            assert!(modifier(bad).is_err(), "{bad}");
        }
        for good in [
            // Bare, `:path` and custom-namespace level-based types.
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"linear",base:0,per_level_above_first:1}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:":linear",base:0,per_level_above_first:1}}}"#,
            r#"{type:"set_damage",damage:{type:"enchantment_level",amount:{type:"foo:linear"}}}"#,
            // Component lists of strings/maps/nested lists.
            r#"{type:"set_name",name:["hi",{text:"x"},["nested"]]}"#,
            r#"{type:"set_lore",lore:[["hi"],{text:"x"}]}"#,
        ] {
            assert!(modifier(good).is_ok(), "{good}");
        }
        // `get` keeps exact-key semantics (incl. non-ASCII keys)
        // after switching to the allocation-free `get_str` lookup.
        let mut map = Compound::new();
        map.insert(
            horizon_core::nbt::JavaString::from("count"),
            Tag::Int(3),
        );
        map.insert(
            horizon_core::nbt::JavaString::from("کلید"),
            Tag::Int(7),
        );
        assert_eq!(get(&map, "count"), Some(&Tag::Int(3)));
        assert_eq!(get(&map, "کلید"), Some(&Tag::Int(7)));
        assert_eq!(get(&map, "coun"), None);
        assert_eq!(get(&map, "missing"), None);
    }

    #[test]
    fn modifier_list_elements_decode_by_reference() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // A holder-set list element may name a registered modifier
        // by id, like the single form: mixed lists used to fail
        // with `Not a map` on the string element.
        assert!(modifier(r#"["minecraft:foo"]"#).is_ok());
        assert!(
            modifier(r#"[{type:"set_count",count:4},"minecraft:foo"]"#).is_ok()
        );
        // The referenced modifier's effect is unknown here, so it
        // invalidates an earlier count (never leaves it standing),
        // while a later absolute `set_count` still resets it.
        assert_eq!(
            modifier(r#"[{type:"set_count",count:4},"minecraft:foo"]"#)
                .unwrap()
                .count_from(1),
            None
        );
        assert_eq!(
            modifier(r#"["minecraft:foo",{type:"set_count",count:4}]"#)
                .unwrap()
                .count_from(1),
            Some(4)
        );
        // A malformed reference and a `#tag` element (whole-set
        // only) stay codec errors.
        assert!(modifier(r#"["Not Valid"]"#).is_err());
        assert!(modifier(r##"["#minecraft:foo"]"##).is_err());
        assert!(
            modifier(r##"[{type:"set_count",count:4},"#minecraft:foo"]"##)
                .is_err()
        );
    }

    #[test]
    fn provider_type_registry_and_modifier_scan_stay_exact() {
        let reg = Registries::default();
        let modifier = |text: &str| inline_item_modifier(text, &reg);
        // Dispatched providers of both families still decode, and an
        // unknown type still names its exact type registry (the name
        // is now a constant, not a formatted string).
        assert!(
            modifier(
                r#"{type:"set_count",count:{type:"uniform",min:{type:"constant",value:1},max:3}}"#
            )
            .is_ok()
        );
        assert!(
            modifier(
                r#"{type:"set_damage",damage:{type:"uniform",min:0.0,max:1.0}}"#
            )
            .is_ok()
        );
        let err =
            modifier(r#"{type:"set_count",count:{type:"minecraft:bogus"}}"#).unwrap_err();
        assert!(
            err.contains("minecraft:context_int_provider_type")
                && err.contains("minecraft:bogus"),
            "{err}"
        );
        let err =
            modifier(r#"{type:"set_damage",damage:{type:"minecraft:bogus"}}"#).unwrap_err();
        assert!(
            err.contains("minecraft:context_float_provider_type")
                && err.contains("minecraft:bogus"),
            "{err}"
        );
        // The collection scan still folds `:path` types, constant
        // providers, `add`, limits and name disclosure exactly.
        let m = modifier(
            r#"[{type:":set_count",count:{type:"constant",value:4}},{type:"set_count",count:2,add:true},{type:"limit_count",limit:{max:5}},{type:"set_name",name:"x"}]"#,
        )
        .unwrap();
        assert_eq!(m.count_from(1), Some(5));
        assert!(m.custom_name);
        // A custom-namespace type sharing a vanilla path still does
        // not materialise as that vanilla type.
        let m = modifier(
            r#"[{type:"set_count",count:4},{type:"foo:set_count",count:9}]"#,
        )
        .unwrap();
        assert_eq!(m.count_from(1), None);
        // `tag_get` keeps exact-key semantics and is `None` off a map.
        let (tag, _) = horizon_core::nbt::parse_snbt("{count:3}").unwrap();
        assert_eq!(tag_get(&tag, "count"), Some(&Tag::Int(3)));
        assert_eq!(tag_get(&tag, "coun"), None);
        let (tag, _) = horizon_core::nbt::parse_snbt("5").unwrap();
        assert_eq!(tag_get(&tag, "count"), None);
    }
}

#[cfg(test)]
mod allocation_free_check_tests {
    use super::*;

    /// `valid_type_id` replaced the allocating
    /// `parse_type_id(..).is_some()` at every check-only id field
    /// (and inside `tag_id_error`): it must agree with the owned
    /// form on every short spelling over an alphabet covering the
    /// separator, the namespace-only `/` refusal, dots (the lone
    /// `..` namespace), an invalid uppercase byte and the tag `#`.
    #[test]
    fn valid_type_id_agrees_with_parse_type_id() {
        const ALPHABET: &[u8] = b"a:/.A_-0#";
        for len in 0..=5usize {
            for mut code in 0..ALPHABET.len().pow(len as u32) {
                let mut raw = String::with_capacity(len);
                for _ in 0..len {
                    raw.push(ALPHABET[code % ALPHABET.len()] as char);
                    code /= ALPHABET.len();
                }
                assert_eq!(
                    valid_type_id(&raw),
                    parse_type_id(&raw).is_some(),
                    "{raw:?}"
                );
                assert_eq!(
                    tag_id_error(&format!("#{raw}")).is_none(),
                    valid_type_id(&raw),
                    "#{raw:?}"
                );
            }
        }
    }

    /// `valid_id_tag` replaced the allocating `as_string` check in
    /// `id_field`: it must agree with `valid_type_id` on the lossy
    /// text for every short spelling, the long/non-ASCII fallback
    /// forms and unpaired/paired surrogates, and `id_field`'s
    /// acceptance and errors must stay byte-identical.
    #[test]
    fn valid_id_tag_agrees_with_lossy_check() {
        const ALPHABET: &[u8] = b"a:/.A_-0#";
        for len in 0..=5usize {
            for mut code in 0..ALPHABET.len().pow(len as u32) {
                let mut raw = String::with_capacity(len);
                for _ in 0..len {
                    raw.push(ALPHABET[code % ALPHABET.len()] as char);
                    code /= ALPHABET.len();
                }
                assert_eq!(
                    valid_id_tag(&horizon_core::nbt::JavaString::from(raw.as_str())),
                    valid_type_id(&raw),
                    "{raw:?}"
                );
            }
        }
        // Past the stack buffer and off ASCII the allocating
        // fallback decides, exactly as before.
        let long_valid = format!("minecraft:{}", "a".repeat(200));
        let long_invalid = format!("{}:a", "A".repeat(200));
        for raw in [
            long_valid.as_str(),
            long_invalid.as_str(),
            "minecraft:\u{6a9}\u{644}\u{6cc}\u{62f}",
            "\u{6a9}\u{644}\u{6cc}\u{62f}",
        ] {
            assert_eq!(
                valid_id_tag(&horizon_core::nbt::JavaString::from(raw)),
                valid_type_id(raw),
                "{raw:?}"
            );
        }
        assert!(valid_id_tag(&horizon_core::nbt::JavaString::from(
            long_valid.as_str()
        )));
        assert!(!valid_id_tag(&horizon_core::nbt::JavaString::from(
            long_invalid.as_str()
        )));
        for (units, lossy) in [
            (vec![0xd800], "\u{fffd}"),
            (vec![0xd83d, 0xde00], "\u{1f600}"),
        ] {
            assert_eq!(
                valid_id_tag(&horizon_core::nbt::JavaString(units)),
                valid_type_id(lossy)
            );
        }
        // `id_field` itself: same acceptance, same error text.
        let field = |text: &str| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            let Tag::Compound(map) = &tag else {
                panic!("compound expected: {text}");
            };
            id_field(map, "id")
        };
        assert_eq!(field(r#"{id:"minecraft:water"}"#), Ok(()));
        assert_eq!(field(r#"{id:":water"}"#), Ok(()));
        assert_eq!(
            field(r#"{id:"Not Valid"}"#),
            Err("Not a valid resource location: Not Valid".into())
        );
        assert_eq!(
            field(r#"{id:""}"#),
            Err("Not a valid resource location: ".into())
        );
        assert_eq!(field("{id:5}"), Err("Not a string".into()));
    }

    /// The unit-compared enum/tag checks keep the exact acceptance
    /// and error text of the allocating `as_string` matches they
    /// replaced, including a lossy unpaired surrogate (never an
    /// allowed ASCII name, reported lossily as before).
    #[test]
    fn enum_name_and_tag_ref_keep_exact_errors() {
        let allowed = &["this", "attacker"];
        assert_eq!(
            enum_name(&Tag::String("this".into()), allowed, "Unknown entity target"),
            Ok(())
        );
        assert_eq!(
            enum_name(
                &Tag::String("bogus".into()),
                allowed,
                "Unknown entity target"
            ),
            Err("Unknown entity target: bogus".into())
        );
        assert_eq!(
            enum_name(&Tag::Int(5), allowed, "Unknown entity target"),
            Err("Not a string".into())
        );
        let surrogate = Tag::String(horizon_core::nbt::JavaString(vec![0xd800]));
        assert_eq!(
            enum_name(&surrogate, allowed, "Unknown entity target"),
            Err("Unknown entity target: \u{fffd}".into())
        );
        assert!(is_tag_ref(&Tag::String("#minecraft:x".into())));
        assert!(!is_tag_ref(&Tag::String("minecraft:x".into())));
        assert!(!is_tag_ref(&Tag::String("".into())));
        assert!(!is_tag_ref(&Tag::Int(5)));

        // The same exact errors through the production decode paths
        // that now route through the helpers.
        let reg = Registries::default();
        let decode_text = |registry: &str, text: &str| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            decode(registry, &tag, &reg)
        };
        // A single inline modifier decodes through
        // `element_or_list`, so its codec error heads the either
        // text (and repeats as the last branch), never bare.
        let modifier_error = |text: &str, first: &str| {
            let err = decode_text("minecraft:item_modifier", text).unwrap_err();
            assert!(
                err.starts_with(&format!(
                    concat!(
                        "Failed to parse either. First: {first}; Second: ",
                        "Failed to parse either. First: Not a string; Second: ",
                        "Failed to parse either. First: Not a list: "
                    ),
                    first = first
                )),
                "{err}"
            );
            assert!(err.ends_with(&format!("; Second: {first}")), "{err}");
        };
        assert_eq!(
            decode_text(
                "minecraft:predicate",
                r#"{type:"entity_properties",entity:"bogus",predicate:{}}"#
            ),
            Err("Unknown entity target: bogus".into())
        );
        modifier_error(
            r#"{type:"set_banner_pattern",patterns:[{pattern:"minecraft:x",color:"bogus"}]}"#,
            "Unknown dye color: bogus",
        );
        modifier_error(
            r#"{type:"set_lore",mode:"bogus",lore:[]}"#,
            "Unknown list operation mode: bogus",
        );
        assert_eq!(
            decode_text(
                "minecraft:context_int_provider",
                r#"{type:"score",score:"x",target:{type:"bogus"}}"#
            ),
            Err(concat!(
                "Failed to parse either. First: Not a number; ",
                "Second: Unknown score target type: bogus"
            )
            .into())
        );
        // `apply_bonus`'s formula, read once now: same three errors.
        modifier_error(
            r#"{type:"apply_bonus",enchantment:"minecraft:x",formula:5}"#,
            "Not a string",
        );
        modifier_error(
            r#"{type:"apply_bonus",enchantment:"minecraft:x",formula:"Not Valid"}"#,
            "Not a valid resource location: Not Valid",
        );
        assert!(
            decode_text(
                "minecraft:item_modifier",
                r#"{type:"apply_bonus",enchantment:"minecraft:x",formula:"ore_drops"}"#
            )
            .is_ok()
        );
    }

    /// `vanilla_name_is` replaced the allocating lossy-id check in
    /// the patch-validation, name-disclosure, constant-provider
    /// and collection scans: it must agree with `vanilla_path` on
    /// every spelling (bare, empty-namespace, `minecraft:`,
    /// foreign, malformed and lossy), and the production scans
    /// must keep their exact
    /// acceptance for each form.
    #[test]
    fn vanilla_name_is_agrees_with_vanilla_path() {
        for spelling in [
            "",
            ":",
            "minecraft:",
            "constant",
            ":constant",
            "minecraft:constant",
            "foo:constant",
            "minecraft:constant:extra",
            "constant:extra",
            "minecraft:constan",
            "minecraft:constants",
            "Minecraft:constant",
            "minecraft:minecraft:constant",
            "set_name",
            ":set_components",
            "foo:set_components",
        ] {
            for path in ["constant", "set_name", "set_components", "", "a:b"] {
                assert_eq!(
                    vanilla_name_is(
                        &horizon_core::nbt::JavaString::from(spelling),
                        path
                    ),
                    vanilla_path(spelling) == Some(path),
                    "{spelling:?} vs {path:?}"
                );
            }
        }
        let surrogate = horizon_core::nbt::JavaString(vec![0xd800]);
        assert!(!vanilla_name_is(&surrogate, "constant"));

        let reg = Registries::default();
        // A constant provider in either vanilla spelling folds to
        // its value; a foreign `constant` does not materialise. A
        // constant's value is a plain number, not another provider,
        // so the nested form is a codec error (as the float-family
        // nested constant already was), never a folded count.
        for form in [":constant", "minecraft:constant"] {
            assert_eq!(
                inline_item_modifier(
                    &format!(r#"{{type:"set_count",count:{{type:"{form}",value:4}}}}"#),
                    &reg
                )
                .unwrap()
                .count_from(1),
                Some(4),
                "{form}"
            );
        }
        assert!(inline_item_modifier(
            r#"{type:"set_count",count:{type:":constant",value:{type:"minecraft:constant",value:4}}}"#,
            &reg
        )
        .is_err());
        assert_eq!(
            inline_item_modifier(
                r#"{type:"set_count",count:{type:"foo:constant",value:4}}"#,
                &reg
            )
            .unwrap()
            .count_from(1),
            None
        );
        // Name disclosure and patch validation follow the same
        // spellings, including under a `sequence`.
        assert!(
            inline_item_modifier(r#"{type:":set_name",name:"x"}"#, &reg)
                .unwrap()
                .custom_name
        );
        assert!(
            !inline_item_modifier(r#"{type:"foo:set_name",name:"x"}"#, &reg)
                .unwrap()
                .custom_name
        );
        assert!(inline_item_modifier(
            r#"{type:":set_components",components:{max_stack_size:100}}"#,
            &reg
        )
        .is_err());
        assert!(inline_item_modifier(
            r#"{type:":sequence",functions:[{type:"set_components",components:{max_stack_size:100}}]}"#,
            &reg
        )
        .is_err());
        assert!(inline_item_modifier(
            r#"{type:"foo:set_components",components:{max_stack_size:100}}"#,
            &reg
        )
        .is_ok());
    }

    /// The collection scan classifies each compound node from its
    /// `type` units (`vanilla_name_is`) instead of an allocated
    /// lossy id: every category must keep its exact effect in all
    /// three vanilla spellings, and a foreign, missing or
    /// non-string type must still invalidate a claimed count.
    #[test]
    fn collect_classifies_modifier_types_exactly() {
        let collect = |text: &str| {
            let (tag, _) = horizon_core::nbt::parse_snbt(text).unwrap();
            let mut out = InlineItemModifier::default();
            collect_inline_modifier(&tag, &mut out, &mut false);
            out
        };
        // Known count-neutral functions leave an earlier count
        // standing in each vanilla spelling; the same path under a
        // foreign namespace is unknown and invalidates it.
        for known in [
            "copy_custom_data",
            "copy_state",
            "enchant_randomly",
            "enchant_with_levels",
            "exploration_map",
            "furnace_smelt",
            "set_attributes",
            "set_banner_pattern",
            "set_book_cover",
            "set_contents",
            "set_custom_data",
            "set_custom_model_data",
            "set_damage",
            "set_enchantments",
            "set_instrument",
            "set_item",
            "set_lore",
            "set_ominous_bottle_amplifier",
            "set_potion",
            "set_stew_effect",
            "set_writable_book_pages",
            "set_written_book_pages",
            "toggle_tooltips",
        ] {
            for form in [known.to_owned(), format!(":{known}"), format!("minecraft:{known}")] {
                let m = collect(&format!(
                    r#"[{{type:"set_count",count:4}},{{type:"{form}"}}]"#
                ));
                assert_eq!(m.count_from(1), Some(4), "{form}");
            }
            let m = collect(&format!(
                r#"[{{type:"set_count",count:4}},{{type:"foo:{known}"}}]"#
            ));
            assert_eq!(m.count_from(1), None, "foo:{known}");
        }
        // Count-affecting, referenced, filtered, missing-type and
        // non-string-type nodes invalidate; a later absolute
        // `set_count` (any spelling) resets.
        for bad in [
            r#"{type:"apply_bonus"}"#,
            r#"{type:"minecraft:discard"}"#,
            r#"{type:":reference"}"#,
            r#"{type:"explosion_decay"}"#,
            r#"{type:"enchanted_count_increase"}"#,
            r#"{type:"filtered"}"#,
            r#"{}"#,
            r#"{type:5}"#,
            r#"{type:""}"#,
            r#"{type:"minecraft:"}"#,
        ] {
            let m = collect(&format!(
                r#"[{{type:"set_count",count:4}},{bad}]"#
            ));
            assert_eq!(m.count_from(1), None, "{bad}");
            let m = collect(&format!(
                r#"[{bad},{{type:":set_count",count:7}}]"#
            ));
            assert_eq!(m.count_from(1), Some(7), "{bad}");
        }
        // Sequence recursion, limits and name disclosure follow
        // the same spellings.
        let m = collect(
            r#"{type:"minecraft:sequence",functions:[{type:":set_count",count:3},{type:"limit_count",limit:{max:2}},{type:":set_name",name:"x"}]}"#,
        );
        assert_eq!(m.count_from(1), Some(2));
        assert!(m.custom_name);
        let m = collect(r#"[{type:"set_count",count:4},{type:"foo:set_name",name:"x"}]"#);
        assert_eq!(m.count_from(1), None);
        assert!(!m.custom_name);
    }
}
