//! Item stacks in NBT (`ItemStack.CODEC`): id, count and components, alone or in
//! slot lists.
//!
//! Bedrock status: the slot-list core below is live in the Bedrock server as
//! the single owner of `ContainerHelper` slot selection and validation.
//! `encode_slot_list` + `is_present_stack` drive block-entity `Items`
//! in `src/packets.rs`
//! (`nbt_items_list`, reached from `block_entity_nbt_bytes` on the chunk
//! block-entity path), while `encode_slot_list` / `decode_slot_list` drive
//! player, entity, piglin and container slot lists in `src/persistence.rs`,
//! `decode_slot_list_first` its nested shulker contents in both the NBT
//! and legacy KV forms (first decodable duplicate wins there), and
//! `slot_tag` / `explicit_slot_tag` own parsing the saved `Slot` tag
//! itself, so no caller re-decides which tag spellings are a slot.
//! Those callers supply only their Bedrock payload codec (`Name`/`Count`/
//! `Damage` on the wire; the lossless local `ItemRecord` fields on disk);
//! this module decides which slots are present, omits empty/absent stacks,
//! bounds `Slot` to a signed byte on save, and on load refuses corrupt or
//! out-of-range slots without letting an undecodable duplicate erase an
//! earlier stack. Java component NBT is never shipped to a Bedrock client,
//! and the Java-shaped `ItemStack.CODEC` below (whose saved-component
//! canonicalization recurses into nested container/bundle/charged/pot/remainder
//! (use and crafting) and sulfur-cube-content stacks, as Horizon's codec
//! does) is not substituted for the
//! Bedrock disk payload, whose fields (meta, patterns, raw NBT, count past
//! 99) it cannot hold without loss.
//! The Java-shaped `item_to_nbt`/`item_from_nbt` codec and the
//! `encode_items`/`decode_items` slot-list pair have no Bedrock
//! production caller (only vendored horizon-client-lib/gameplay save
//! bodies and this module's tests), so they are crate-private in
//! production and public only under `test-support`, compile-enforced;
//! the live slot-list core above stays public for its `src/` callers.
//! The `horizon:stack_id` provenance key is a private import, not
//! re-exported (no caller names it through this module; tests reach
//! it via `super::*`), and its disk-scope encode/decode has no
//! production entry yet: `with_disk_codec` is called only from this
//! module's tests and its provenance fuzz, so no Bedrock save
//! carries it today. The remaining helpers are `pub(crate)` with
//! in-crate production callers, not dead vendored surface:
//! `item_from_persistent_nbt_in` (bundle custom contents),
//! `decode_item` (charged-projectile templates),
//! `canonicalize_component_for_comparison` (saved-patch
//! normalization) and `encode_stack_id`/`decode_stack_id`
//! (item-template tags). The legacy KV shulker form's slot digits
//! are text, parsed by its `src/persistence.rs` caller; only the
//! NBT `Slot` tag spellings are owned here.
use horizon_client_core::nbt_value::{number, text};
#[cfg(test)]
use horizon_client_core::nbt_value::string;
use horizon_core::nbt::Tag;
use horizon_core::provenance::{StackId, in_disk_codec};
use std::sync::Arc;

use horizon_core::provenance::STACK_ID_NBT_KEY;

pub(crate) fn encode_stack_id(entries: &mut Vec<(&'static str, Tag)>, id: StackId, disk: bool) {
    if disk && id.is_tracked() {
        entries.push((STACK_ID_NBT_KEY, Tag::Long(id.raw() as i64)));
    }
}

pub(crate) fn decode_stack_id(tag: &Tag, disk: bool) -> StackId {
    if disk && let Some(Tag::Long(raw)) = tag.get(STACK_ID_NBT_KEY) {
        StackId::from_raw(*raw as u64)
    } else {
        StackId::NONE
    }
}

/// Whether `units[skip..]` (past a `#`/`!` prefix) already carries an
/// explicit namespace: a `:` with something before it. Such a spelling
/// is unchanged by every canonicalization in this module — canonical
/// when valid, left as given when invalid (`..:x`, `a:b:c`, `a:`) — so
/// the common saved form needs no UTF-16 decode, identifier parse,
/// rebuilt string, or compound rebuild. Only a missing or empty
/// namespace (`stone`, `:stone`) can change. The `:` unit is ASCII, so
/// it cannot be half of a surrogate pair.
fn has_explicit_namespace(units: &[u16], skip: usize) -> bool {
    units.get(skip..).is_some_and(|rest| {
        rest.iter()
            .position(|&unit| unit == u16::from(b':'))
            .is_some_and(|colon| colon > 0)
    })
}

/// Insert the default namespace into `name[start..]` in place when
/// that spelling is a valid identifier with a missing or empty
/// namespace (`stone` -> `minecraft:stone`, `:stone` likewise, past
/// a `#`/`!` prefix at `start`): the identifier owner's UTF-16
/// validator judges the units as they lie, and the prefix is spliced
/// into the existing buffer. Decoding to UTF-8, formatting a rebuilt
/// string and re-encoding it to UTF-16 allocated three times for
/// every bare id on the save path. An explicit namespace (valid or
/// not), an invalid spelling and an empty path stay as given rather
/// than inventing `minecraft:`. With `refuse_air`, a bare/empty-
/// namespace `air` also stays as given, as `stack_id` refuses the
/// `minecraft:air` it would become.
fn insert_default_namespace(
    name: &mut horizon_core::nbt::JavaString,
    start: usize,
    refuse_air: bool,
) {
    if has_explicit_namespace(&name.0, start) {
        return;
    }
    let Some((None, path)) =
        horizon_core::identifier::Identifier::validated_utf16_parts(&name.0[start..])
    else {
        return;
    };
    let air = [u16::from(b'a'), u16::from(b'i'), u16::from(b'r')];
    if path.is_empty() || (refuse_air && path == air) {
        return;
    }
    // An empty namespace already carries the `:`; only the name
    // itself is missing there.
    let prefix = if name.0.get(start) == Some(&u16::from(b':')) {
        "minecraft"
    } else {
        "minecraft:"
    };
    name.0.splice(start..start, prefix.encode_utf16());
}

/// One identifier (or `#tag`) in its canonical namespaced saved form
/// (`stone` -> `minecraft:stone`, `#logs` -> `#minecraft:logs`), as the
/// `Identifier`/`TagKey` codecs save it. A name that is no identifier
/// (invalid, or an empty path) stays as given rather than inventing
/// `minecraft:`.
fn namespaced_identifier(name: &mut horizon_core::nbt::JavaString) {
    let start = usize::from(name.0.first() == Some(&u16::from(b'#')));
    insert_default_namespace(name, start, false);
}

/// A plain `Identifier`/`Holder` (never a `#tag`): a leading `#` is
/// no identifier there, so it stays as given like every other
/// invalid spelling instead of gaining a namespace as if it named
/// a tag. Only holder sets and `provides_banner_patterns` (a
/// `TagKey`) keep the `#` form above.
fn plain_namespaced_identifier(name: &mut horizon_core::nbt::JavaString) {
    if name.0.first() != Some(&u16::from(b'#')) {
        namespaced_identifier(name);
    }
}

/// A `HolderSet` saved form: identifiers namespaced (above), and a
/// singleton set in its string form (an id or a `#tag`), never a
/// one-entry list. A singleton that is no identifier keeps its list.
fn canonical_holder_set(value: &mut Tag) {
    match value {
        Tag::String(name) => namespaced_identifier(name),
        Tag::List(names) => {
            for name in names.iter_mut() {
                if let Tag::String(name) = name {
                    namespaced_identifier(name);
                }
            }
            // Judged on the UTF-16 units as they lie by the
            // identifier owner's validator, instead of copying them
            // to a stack buffer (or a lossy decode allocation for
            // longer/non-ASCII spellings, whose verdict it matches:
            // a unit outside the identifier charset is invalid
            // either way). The name is moved out of the one-entry
            // list, not cloned.
            let singleton = match names.as_slice() {
                [Tag::String(name)] => {
                    let start =
                        usize::from(name.0.first() == Some(&u16::from(b'#')));
                    horizon_core::identifier::Identifier::validated_utf16_parts(
                        &name.0[start..],
                    )
                    .is_some_and(|(_, path)| !path.is_empty())
                }
                _ => false,
            };
            if singleton {
                let Some(Tag::String(name)) = names.pop() else {
                    unreachable!("singleton checked above")
                };
                *value = Tag::String(name);
            }
        }
        _ => {}
    }
}

// The identifier-bearing retained components whose Horizon codecs save
// namespaced identifiers / holder sets, exactly as `can_break` blocks
// and `attribute_modifiers` already do here: leaving them verbatim kept
// a bare `tool` rule block, `repairable` item, `damage_resistant` type,
// `equippable` entity/asset, `item_model`/`tooltip_style`/`instrument`
// id, jukebox song, lodestone dimension, banner-pattern tag, map
// decoration type or typed entity-data id un-namespaced (and a
// singleton holder set as a one-entry list) on save, unlike every other
// identifier this codec writes. The same held for the plain
// `note_block_sound`/`damage_type`/`break_sound`/`block_transformer`/
// `provides_pottery_pattern`/`provides_trim_material` holders,
// `equippable`'s equip/shearing sounds and camera overlay,
// `blocks_attacks` bypass/reduction damage types and sounds,
// `kinetic_weapon`/`piercing_weapon` use/hit sounds,
// `container_loot`'s loot table, `tooltip_display` hidden component
// ids, the `recipes` recipe ids, `debug_stick_state` block keys and the `death_protection` /
// `consumable` effect ids and sounds, the `potion_contents`
// potion/custom-effect ids, `suspicious_stew_effects` ids, a
// `bees` occupant's entity id, `mob_visibility`'s
// `targeting_entity_types` holder set and a `lock` predicate's
// `items` holder set and exact-match `components` map, which saved
// bare while the reader (and Horizon's codecs) read them
// namespaced. The same held
// for the registry-holder variant components (`cat/variant` and
// friends, `villager/variant`, `painting/variant` in both its
// string and inline `asset_id` forms) and for `use_cooldown`'s
// `cooldown_group`, whose reader
// (`cooldowns::UseCooldown::group_id`) namespaces a bare or
// empty-namespace group; the enum variant components
// (`fox/variant`, `horse/variant`, ...) are plain serialized names,
// not identifiers, and stay as given. Only the named fields are identifiers;
// sibling fields (speeds, positions, arbitrary entity NBT) stay as
// given, and an inline holder compound is not an id string and stays
// too — except an inline `instrument`'s `sound_event`, itself a
// `SoundEvent` the reader namespaces (`parse_instrument`), so its
// bare id/`sound_id` canonicalizes like every other sound here.
fn identifier_field(value: &mut Tag, field: &str) {
    if let Some(Tag::String(name)) = value.get_mut(field) {
        plain_namespaced_identifier(name);
    }
}

fn holder_set_field(value: &mut Tag, field: &str) {
    if let Some(set) = value.get_mut(field) {
        canonical_holder_set(set);
    }
}

/// A `SoundEvent` saved form: the bare id string, or an inline
/// compound whose own `sound_id` is the identifier.
fn canonical_sound_field(value: &mut Tag) {
    canonical_sound_field_named(value, "sound");
}

fn canonical_sound_field_named(value: &mut Tag, field: &str) {
    if let Some(sound) = value.get_mut(field) {
        canonical_sound_value(sound);
    }
}

/// A whole-value `SoundEvent` (`minecraft:break_sound`): the bare id
/// string, or the inline `{sound_id, range}` compound the reader
/// (`sound_event_value`) likewise accepts.
fn canonical_sound_value(value: &mut Tag) {
    match value {
        Tag::String(name) => plain_namespaced_identifier(name),
        sound => identifier_field(sound, "sound_id"),
    }
}

/// One `MobEffectInstance` saved form: its `id`, and the same again
/// for the nested `hidden_effect` instance it may carry (the effect
/// that resumes when this one ends). Canonicalizing only the outer
/// id left a bare hidden id (`poison`) saved verbatim while the
/// outer one namespaced, in both `potion_contents` custom effects
/// and an apply-effects consume effect.
fn canonical_effect_instance(effect: &mut Tag) {
    identifier_field(effect, "id");
    if let Some(hidden) = effect.get_mut("hidden_effect") {
        canonical_effect_instance(hidden);
    }
}

fn canonical_consume_effects(value: &mut Tag, field: &str) {
    if let Some(Tag::List(effects)) = value.get_mut(field) {
        for effect in effects {
            identifier_field(effect, "type");
            // One `effects` lookup serves both shapes it carries:
            // an apply-effects list of instances (each id, hidden
            // included, namespaces; string entries are no instance
            // and stay for the holder-set pass) and a
            // remove-effects holder set (a singleton collapses to
            // its string). Looking the field up twice re-encoded
            // its key and re-searched the compound per effect.
            if let Some(effects) = effect.get_mut("effects") {
                if let Tag::List(applied) = &mut *effects {
                    for applied in applied {
                        canonical_effect_instance(applied);
                    }
                }
                canonical_holder_set(effects);
            }
            canonical_sound_field(effect);
        }
    }
}

/// Canonicalize one retained component's identifier fields (see the
/// section comment above `identifier_field`).
fn canonicalize_identifier_component(key: &str, value: &mut Tag) {
    match key {
        // `provides_banner_patterns` is a `TagKey`, the one plain
        // string component whose `#tag` form namespaces as a tag.
        "minecraft:provides_banner_patterns" => {
            if let Tag::String(name) = value {
                namespaced_identifier(name);
            }
        }
        // Plain `Identifier`/`Holder` string components.
        "minecraft:item_model" | "minecraft:tooltip_style"
        | "minecraft:note_block_sound"
        | "minecraft:damage_type" | "minecraft:block_transformer"
        | "minecraft:provides_pottery_pattern" | "minecraft:provides_trim_material"
        // Registry-holder variant components: the saved form is one
        // normalized registry key string.
        | "minecraft:cat/variant" | "minecraft:cat/sound_variant"
        | "minecraft:chicken/variant" | "minecraft:chicken/sound_variant"
        | "minecraft:wolf/variant" | "minecraft:wolf/sound_variant"
        | "minecraft:villager/variant" | "minecraft:frog/variant"
        | "minecraft:pig/variant" | "minecraft:pig/sound_variant"
        | "minecraft:cow/variant" | "minecraft:cow/sound_variant"
        | "minecraft:zombie_nautilus/variant" => {
            if let Tag::String(name) = value {
                plain_namespaced_identifier(name);
            }
        }
        // `PaintingVariant` holder: the registry id string, or an
        // inline record whose `asset_id` is itself an identifier
        // (as `component_codec`'s canonical form normalizes it);
        // treating the component as a plain identifier string left
        // that bare `asset_id` un-namespaced on save, unlike the
        // inline trim/banner holders below. `width`/`height` and
        // the `title`/`author` text stay as given.
        "minecraft:painting/variant" => match value {
            Tag::String(name) => plain_namespaced_identifier(name),
            inline => identifier_field(inline, "asset_id"),
        },
        // `Instrument.CODEC` also takes the instrument itself: the
        // inline compound's `sound_event` is a `SoundEvent` (id
        // string, or `{sound_id, range}`), read namespaced by
        // `parse_instrument`; treating the component as a plain
        // identifier string left that bare sound un-namespaced on
        // save. `use_duration`/`range`/`description` stay as given.
        "minecraft:instrument" => match value {
            Tag::String(name) => plain_namespaced_identifier(name),
            inline => canonical_sound_field_named(inline, "sound_event"),
        },
        "minecraft:use_cooldown" => identifier_field(value, "cooldown_group"),
        "minecraft:tool" => {
            if let Some(Tag::List(rules)) = value.get_mut("rules") {
                for rule in rules {
                    holder_set_field(rule, "blocks");
                }
            }
        }
        "minecraft:repairable" => holder_set_field(value, "items"),
        "minecraft:damage_resistant" => holder_set_field(value, "types"),
        // `MobVisibility.CODEC`: `targeting_entity_types` is a
        // `HolderSet<EntityType>` (the reader resolves a bare id or
        // `#tag` namespaced, as `mob_visibility_equal` compares
        // them); `visibility` is a plain float and stays as given.
        "minecraft:mob_visibility" => holder_set_field(value, "targeting_entity_types"),
        // `Lock.CODEC` wraps an `ItemPredicate`: its `items` is a
        // `HolderSet<Item>` (a singleton saves as its string, as
        // `repairable`'s does) and its exact-match `components` is a
        // `DataComponentMap`, saved through the same component
        // canonicalization as the stack's own (bare component keys
        // and their identifier values, a nested `lock` included).
        // Leaving it out saved a container lock's bare key item and
        // bare component keys verbatim. `count` and the separate
        // `predicates` sub-map (predicate codecs, not component
        // values) stay as given.
        "minecraft:lock" => {
            holder_set_field(value, "items");
            if let Some(components) = value.get_mut("components") {
                canonical_saved_components(components);
            }
        }
        // `break_sound` is a whole-value `SoundEvent`, not a plain
        // identifier string: its inline `{sound_id, range}` form
        // saved the bare `sound_id` verbatim while the string form
        // (and every other sound here) namespaced.
        "minecraft:break_sound" => canonical_sound_value(value),
        "minecraft:equippable" => {
            holder_set_field(value, "allowed_entities");
            for field in ["asset_id", "camera_overlay"] {
                identifier_field(value, field);
            }
            // `equip_sound`/`shearing_sound` are `SoundEvent`
            // fields (the reader takes the inline `{sound_id}`
            // form, as `kinetic_weapon`'s sounds do); treating
            // them as plain identifier strings left an inline
            // bare `sound_id` un-namespaced on save.
            for field in ["equip_sound", "shearing_sound"] {
                canonical_sound_field_named(value, field);
            }
        }
        "minecraft:blocks_attacks" => {
            holder_set_field(value, "bypassed_by");
            // Likewise `SoundEvent` fields: the inline form is
            // accepted on read, so its `sound_id` namespaces too.
            for field in ["block_sound", "disabled_sound"] {
                canonical_sound_field_named(value, field);
            }
            if let Some(Tag::List(reductions)) = value.get_mut("damage_reductions") {
                for reduction in reductions {
                    holder_set_field(reduction, "type");
                }
            }
        }
        // `KineticWeapon.CODEC`/`PiercingWeapon.CODEC`: `sound` and
        // `hit_sound` are `SoundEvent` fields (the id string, or an
        // inline `{sound_id, range}` compound, as `kinetic_weapon.rs`
        // validates them), re-emitted verbatim from the modelled raw
        // (kinetic) or retained patch (piercing); leaving them out
        // saved a spear's bare use/hit sounds verbatim while
        // `break_sound` and the `blocks_attacks` sounds namespaced.
        "minecraft:kinetic_weapon" | "minecraft:piercing_weapon" => {
            for field in ["sound", "hit_sound"] {
                canonical_sound_field_named(value, field);
            }
        }
        "minecraft:container_loot" => identifier_field(value, "loot_table"),
        "minecraft:tooltip_display" => {
            // A set of component types, saved as a list: each id
            // namespaces, but a singleton stays a one-entry list
            // (unlike a holder set's string form).
            if let Some(Tag::List(hidden)) = value.get_mut("hidden_components") {
                for name in hidden {
                    if let Tag::String(name) = name {
                        plain_namespaced_identifier(name);
                    }
                }
            }
        }
        "minecraft:recipes" => {
            // A list of recipe identifiers (`ResourceKey<Recipe>`),
            // saved as a list like `tooltip_display` above: each id
            // namespaces (as `recipe_keys_equal` already reads a
            // bare id), but a singleton stays a one-entry list,
            // unlike a holder set's string form. Leaving it out
            // saved a knowledge book's bare recipe id verbatim
            // while every other identifier here namespaced.
            if let Tag::List(recipes) = value {
                for name in recipes {
                    if let Tag::String(name) = name {
                        plain_namespaced_identifier(name);
                    }
                }
            }
        }
        "minecraft:debug_stick_state" => {
            // Keys are block identifiers; a bare key colliding with its
            // namespaced spelling keeps the later entry, as with
            // enchantment keys. Property values stay as given.
            if let Tag::Compound(properties) = value
                && properties.keys().any(|name| {
                    !has_explicit_namespace(
                        &name.0,
                        usize::from(name.0.first() == Some(&u16::from(b'#'))),
                    )
                })
            {
                let taken = std::mem::take(properties);
                for (mut name, property) in taken {
                    plain_namespaced_identifier(&mut name);
                    properties.insert(name, property);
                }
            }
        }
        // Consume-effect ids (`death_protection.death_effects` and
        // `consumable.on_consume_effects` share Horizon's
        // `ConsumeEffect` codec): the effect `type`, an applied
        // effect's `id`, a removed-effects holder set, and a played
        // sound (string form; an inline sound compound's own
        // `sound_id` is likewise an identifier). The consumable's own
        // eat `sound` is the same `SoundEvent` form. Leaving
        // `consumable` out saved its bare effect/sound ids verbatim
        // while `death_protection` canonicalized, though the reader
        // namespaces both.
        "minecraft:death_protection" => canonical_consume_effects(value, "death_effects"),
        "minecraft:consumable" => {
            canonical_sound_field(value);
            canonical_consume_effects(value, "on_consume_effects");
        }
        // `JukeboxPlayable.CODEC`'s `song` is a `Holder<JukeboxSong>`:
        // the registry id string, or an inline song record whose
        // `sound_event` is a `SoundEvent` (the id string, or an
        // inline `{sound_id, range}` compound), read namespaced as
        // an inline instrument's is; treating the song as a plain
        // identifier field left that bare sound un-namespaced on
        // save. `description`/`length_in_seconds`/
        // `comparator_output` and `show_in_tooltip` stay as given.
        "minecraft:jukebox_playable" => match value.get_mut("song") {
            Some(Tag::String(name)) => plain_namespaced_identifier(name),
            Some(song) => canonical_sound_field_named(song, "sound_event"),
            None => {}
        },
        "minecraft:lodestone_tracker" => {
            if let Some(target) = value.get_mut("target") {
                identifier_field(target, "dimension");
            }
        }
        "minecraft:map_decorations" => {
            if let Tag::Compound(decorations) = value {
                for decoration in decorations.values_mut() {
                    identifier_field(decoration, "type");
                }
            }
        }
        "minecraft:entity_data" | "minecraft:block_entity_data" => {
            identifier_field(value, "id")
        }
        // `PotionContents.CODEC`: the potion holder and each custom
        // effect's id (its hidden effect's included) are registry
        // identifiers, but both are modelled fields re-emitted
        // verbatim (`potion`/`potion_extra` in
        // item_data), so a bare `swiftness`/`speed` saved bare while
        // every other identifier above namespaced. The legacy bare
        // string form the reader also accepts is the potion id itself.
        // `custom_name` is a text component, not an id, and stays.
        "minecraft:potion_contents" => {
            if let Tag::String(name) = value {
                plain_namespaced_identifier(name);
            } else {
                identifier_field(value, "potion");
                if let Some(Tag::List(effects)) = value.get_mut("custom_effects") {
                    for effect in effects {
                        canonical_effect_instance(effect);
                    }
                }
            }
        }
        // `SuspiciousStewEffects.CODEC`: each entry's effect id, likewise
        // modelled (`stew_effects`) and re-emitted verbatim.
        "minecraft:suspicious_stew_effects" => {
            if let Tag::List(effects) = value {
                for effect in effects {
                    identifier_field(effect, "id");
                }
            }
        }
        // `ArmorTrim.CODEC`: both holders are registry identifiers
        // (or inline definitions whose `palette_id`/`asset_id` are),
        // modelled in item_data and re-emitted verbatim by
        // `trim::to_nbt`, so a bare `iron`/`sentry` saved bare while
        // every other holder above namespaced. `description` is a
        // text component and stays.
        "minecraft:trim" => {
            for (field, inline_id) in [("material", "palette_id"), ("pattern", "asset_id")] {
                match value.get_mut(field) {
                    Some(Tag::String(name)) => plain_namespaced_identifier(name),
                    Some(holder) => identifier_field(holder, inline_id),
                    None => {}
                }
            }
        }
        // `BannerPatternLayers.CODEC`: each layer's pattern holder
        // (id string, or inline `asset_id`) is an identifier. The
        // modelled top-level form already canonicalizes through
        // `banner_layer::layers_to_nbt`, but a retained nested
        // template (container/bundle/remainder) saves raw here, so
        // its bare pattern stayed bare. `color` is a dye name, not
        // an identifier, and stays.
        "minecraft:banner_patterns" => {
            if let Tag::List(layers) = value {
                for layer in layers {
                    match layer.get_mut("pattern") {
                        Some(Tag::String(name)) => plain_namespaced_identifier(name),
                        Some(pattern) => identifier_field(pattern, "asset_id"),
                        None => {}
                    }
                }
            }
        }
        // `Bees.CODEC`: each occupant's `entity_data` is the same
        // `TypedEntityData` as `entity_data` above, retained raw in
        // `other`; its bare id saved bare. Tick counts stay as given.
        "minecraft:bees" => {
            if let Tag::List(bees) = value {
                for bee in bees {
                    if let Some(entity) = bee.get_mut("entity_data") {
                        identifier_field(entity, "id");
                    }
                }
            }
        }
        _ => {}
    }
}

/// Canonicalize the saved forms of `BlockPredicate.CODEC`, the identifiers
/// in `attribute_modifiers`, and the enchantment keys of
/// `enchantments`/`stored_enchantments` on the fresh ItemStack save.
/// Nested stacks
/// (`container` slots, `bundle_contents`, `charged_projectiles`,
/// `pot_decorations`, `use_remainder`, `crafting_remainder`,
/// `sulfur_cube_content`) save through the same ItemStack codec in Horizon, so
/// their components (and bare ids, as in `encode_item_fields`) canonicalize
/// recursively instead of keeping the retained raw template form; the live
/// `components_tag` view is untouched.
fn canonical_saved_components(components: &mut Tag) {
    // Component keys are `DataComponentType` identifiers (a leading
    // `!` marks a removal): the reader namespaces a bare key
    // (`tool`/`!tool` name `minecraft:tool`, as `kinetic_weapon`
    // already reads them), so the save writes that canonical form
    // too. Leaving a bare key verbatim also hid its value from
    // every canonicalization below, which matches on the
    // namespaced key. A key that is no identifier (invalid, or an
    // empty path) stays as given; a bare key colliding with its
    // namespaced spelling keeps the later entry, as with
    // enchantment keys below. A map whose keys all carry an explicit
    // namespace (the common saved form) is not rebuilt at all: no
    // per-key decode/parse/reinsert on every save.
    if let Tag::Compound(entries) = components
        && entries.keys().any(|name| {
            !has_explicit_namespace(
                &name.0,
                usize::from(name.0.first() == Some(&u16::from(b'!'))),
            )
        })
    {
        let taken = std::mem::take(entries);
        for (mut name, value) in taken {
            // In place on the owned key: decoding it, building the
            // datafix helper's owned namespace/path pair and
            // formatting/re-encoding the canonical key allocated
            // per bare key on every such save.
            let start = usize::from(name.0.first() == Some(&u16::from(b'!')));
            insert_default_namespace(&mut name, start, false);
            entries.insert(name, value);
        }
    }
    // One pass over the saved entries dispatches every arm below:
    // the adventure predicates, enchantment keys, identifier
    // components and nested templates are disjoint keys, so judging
    // each entry once (in map order) is the same canonicalization
    // as the separate per-key lookups it replaces, without a dozen
    // BTree searches (each re-encoding its key) on every save of a
    // map that usually holds a handful of components. Every saved
    // component still goes through the one identifier match
    // (unknown keys are its no-op arm); a hand-kept key list here
    // duplicated those arms and could silently miss a component
    // added to the match, leaving its bare ids un-namespaced.
    fn canonical_level_keys(levels: &mut horizon_core::nbt::Compound) {
        // As with component keys above: an all-explicit map (the
        // common saved form) is not rebuilt.
        if levels
            .keys()
            .all(|name| has_explicit_namespace(&name.0, 0))
        {
            return;
        }
        let taken = std::mem::take(levels);
        for (mut name, level) in taken {
            insert_default_namespace(&mut name, 0, false);
            levels.insert(name, level);
        }
    }
    fn canonical_nested_item(item: &mut Tag) {
        // A template also reads in its bare-id string form
        // (`decode_template` namespaces it); a retained remainder in
        // that form saved the bare id verbatim while the compound
        // form below canonicalized.
        // An explicit namespace is already the saved form (or, when
        // invalid/air, stays verbatim as `stack_id` refuses it), so
        // only a bare/empty-namespace id gains the default, in
        // place, with `stack_id`'s air refusal kept.
        fn canonical_nested_id(id: &mut horizon_core::nbt::JavaString) {
            insert_default_namespace(id, 0, true);
        }
        if let Tag::String(id) = item {
            canonical_nested_id(id);
            return;
        }
        if let Some(Tag::String(id)) = item.get_mut("id") {
            canonical_nested_id(id);
        }
        if let Some(nested) = item.get_mut("components") {
            canonical_saved_components(nested);
        }
    }
    let Tag::Compound(entries) = components else {
        return;
    };
    for (key, value) in entries.iter_mut() {
        // Short ASCII keys (every match arm, and nearly every
        // saved key) dispatch from a stack buffer instead of a
        // UTF-16 decode allocation per component per save;
        // longer/non-ASCII keys keep the decode exactly. A key
        // that does not decode matches no arm and stays as given.
        // One pass judges ASCII and fills the buffer, as in
        // `stack_id`: scanning the units once to judge them and
        // again to copy them doubled that work for every
        // component on every save. A non-ASCII unit leaves its
        // truncated byte in the buffer, which is then discarded
        // for the exact decode below.
        let units = &key.0;
        let mut buf = [0u8; 64];
        let mut ascii = units.len() <= buf.len();
        if ascii {
            for (dst, &unit) in buf.iter_mut().zip(units) {
                ascii &= unit < 128;
                *dst = unit as u8;
            }
        }
        let key: std::borrow::Cow<'_, str> = if ascii {
            match std::str::from_utf8(&buf[..units.len()]) {
                Ok(key) => std::borrow::Cow::Borrowed(key),
                Err(_) => continue,
            }
        } else {
            match key.to_string() {
                Ok(key) => std::borrow::Cow::Owned(key),
                Err(_) => continue,
            }
        };
        match key.as_ref() {
            "minecraft:can_break" | "minecraft:can_place_on"
            | "minecraft:attribute_modifiers" => {
                canonicalize_component(&key, value, |custom| {
                    if matches!(custom, Tag::Compound(_)) {
                        *custom =
                            Tag::String(horizon_world::snbt_text::to_snbt_java_string(custom));
                    }
                });
            }
            // `ItemEnchantments.CODEC` keys are enchantment holders:
            // the reader (`read_levels`) namespaces a bare key
            // (`sharpness` reads back as `minecraft:sharpness`), so
            // the save writes that canonical form too, as it already
            // does for the stack's own id and attribute names. A key
            // that is no identifier (invalid, or an empty path) is
            // left as given rather than inventing `minecraft:`; a
            // bare key colliding with its namespaced spelling keeps
            // the later entry, as the compound build in `levels_tag`
            // already resolved exact duplicates. The pre-1.21.5
            // wrapped form (`{levels: {...}}`, as `read_levels`
            // unwraps it) carries the map one level down:
            // canonicalizing the wrapper itself renamed its `levels`
            // key to `minecraft:levels`, which the reader then
            // dropped as a non-numeric enchantment. A `levels` entry
            // that is no compound is a bare enchantment of that name
            // and still canonicalizes as one; sibling wrapper keys
            // (`show_in_tooltip`) are not enchantments and stay.
            "minecraft:enchantments" | "minecraft:stored_enchantments" => {
                match value.get_mut("levels") {
                    Some(Tag::Compound(inner)) => canonical_level_keys(inner),
                    _ => {
                        if let Tag::Compound(levels) = value {
                            canonical_level_keys(levels);
                        }
                    }
                }
            }
            "minecraft:container" => {
                if let Tag::List(slots) = value {
                    for slot in slots {
                        if let Some(item) = slot.get_mut("item") {
                            canonical_nested_item(item);
                        }
                    }
                }
            }
            "minecraft:bundle_contents" | "minecraft:charged_projectiles" => {
                if let Tag::List(items) = value {
                    for item in items {
                        canonical_nested_item(item);
                    }
                }
            }
            "minecraft:pot_decorations" => {
                if let Tag::Compound(sides) = value {
                    for item in sides.values_mut() {
                        canonical_nested_item(item);
                    }
                }
            }
            // `UseRemainder`, the crafting remainder and
            // `sulfur_cube_content` each hold one retained
            // `ItemStackTemplate`, saved through the same codec as
            // the list/compound nests above; leaving any out kept a
            // bare nested id (and its bare component keys)
            // un-namespaced on save while every other nested stack
            // canonicalized. The crafting remainder is the same
            // retained shape the item table reads (`items.rs`:
            // `minecraft:crafting_remainder` as `{id}` or a bare id
            // string) and `ingredient_defaults` emits, and the
            // datafix schema walks `sulfur_cube_content` as an
            // `ItemStack` field like the use remainder, so both
            // canonicalize exactly like it.
            "minecraft:use_remainder" | "minecraft:crafting_remainder"
            | "minecraft:sulfur_cube_content" => canonical_nested_item(value),
            _ => canonicalize_identifier_component(&key, value),
        }
    }
}

/// Compare the parsed predicate with the original compound. Rendering the
/// original to SNBT could hide a change, such as replacing an unpaired surrogate.
pub(crate) fn canonicalize_component_for_comparison(key: &str, value: &mut Tag) {
    canonicalize_component(key, value, |custom| {
        if let Tag::String(snbt) = custom
            && let Ok((compound @ Tag::Compound(_), used)) =
                horizon_core::nbt::parse_snbt_utf16(&snbt.0)
            && used == snbt.0.len()
        {
            *custom = compound;
        }
    });
}

fn canonicalize_component(key: &str, value: &mut Tag, custom_data: fn(&mut Tag)) {
    match key {
        "minecraft:can_break" | "minecraft:can_place_on" => {
            let predicates = match value {
                Tag::List(predicates) => predicates.as_mut_slice(),
                one => std::slice::from_mut(one),
            };
            for predicate in predicates {
                // `HolderSet`/`TagKey` codecs save identifiers in the
                // canonical namespaced form, a singleton as its string
                // (see `canonical_holder_set`); a bare name kept verbatim
                // made the saved form differ from Horizon's.
                if let Some(blocks) = predicate.get_mut("blocks") {
                    canonical_holder_set(blocks);
                }
                // CustomDataPredicate -> NbtPredicate -> TagParser.LENIENT_CODEC.
                // Exact `components` and the item's own custom_data are distinct.
                if let Some(custom) = predicate
                    .get_mut("predicates")
                    .and_then(|p| p.get_mut("minecraft:custom_data"))
                {
                    custom_data(custom);
                }
            }
        }
        "minecraft:attribute_modifiers" => {
            // Attribute.CODEC and Identifier.CODEC use the default namespace (#14641).
            // Both saved shapes carry the entries: the retained bare list and the
            // compound form's `modifiers` list (as the slot elision in item_data
            // already handles); canonicalizing only the bare list left a bare
            // `type`/`id` in the compound form saved un-namespaced.
            let entries = match value {
                Tag::List(entries) => Some(entries),
                compound => match compound.get_mut("modifiers") {
                    Some(Tag::List(entries)) => Some(entries),
                    _ => None,
                },
            };
            if let Some(entries) = entries {
                for entry in entries {
                    for key in ["type", "id"] {
                        // Any `:` at all leaves the name as given
                        // (`namespaced` is a purely textual prefix, and
                        // a trailing `:` is no identifier), so only a
                        // bare name gains the prefix; an empty name
                        // likewise stays rather than inventing the
                        // saved name `minecraft:`, and a leading `#`
                        // is no plain identifier either. The prefix
                        // is textual, not validated, so an ASCII name
                        // (nearly every saved one) takes it in place;
                        // a non-ASCII name keeps the decode judgement
                        // exactly (an unpaired surrogate stays). One
                        // pass judges both spellings (a `:` ends it:
                        // nothing after one can change the verdict),
                        // instead of scanning a bare name twice --
                        // once for the colon, once for ASCII -- on
                        // every save.
                        if let Some(Tag::String(name)) = entry.get_mut(key)
                            && !name.0.is_empty()
                            && name.0.first() != Some(&u16::from(b'#'))
                        {
                            let mut ascii = true;
                            let mut colon = false;
                            for &unit in &name.0 {
                                if unit == u16::from(b':') {
                                    colon = true;
                                    break;
                                }
                                ascii &= unit < 128;
                            }
                            if !colon {
                                if ascii {
                                    name.0.splice(0..0, "minecraft:".encode_utf16());
                                } else if let Ok(text) = name.to_string() {
                                    let named =
                                        horizon_world::datafix::dynamic::namespaced(&text);
                                    *name = named.as_str().into();
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => canonicalize_identifier_component(key, value),
    }
}

fn encode_item(stack: &crate::items::ItemStack) -> Vec<(&'static str, Tag)> {
    let disk = in_disk_codec();
    encode_item_fields(
        stack,
        crate::item_data::encode_saved_components(stack, disk),
        disk,
    )
}

/// ItemStack.CODEC (id, count, components).
#[cfg(any(test, feature = "test-support"))]
pub fn item_to_nbt(stack: &crate::items::ItemStack) -> Tag { item_to_nbt_impl(stack) }
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn item_to_nbt(stack: &crate::items::ItemStack) -> Tag { item_to_nbt_impl(stack) }
fn item_to_nbt_impl(stack: &crate::items::ItemStack) -> Tag {
    Tag::compound(encode_item(stack))
}

/// ItemStack.CODEC saved against the actual loaded item prototype.
#[cfg(test)]
pub(crate) fn item_to_nbt_with_items(stack: &crate::items::ItemStack, items: &crate::items::Items) -> Tag {
    let disk = in_disk_codec();
    let components = crate::item_data::encode_components_with_items(stack, items);
    Tag::compound(encode_item_fields(stack, components, disk))
}

fn encode_item_fields(
    stack: &crate::items::ItemStack,
    components: Option<Tag>,
    disk: bool,
) -> Vec<(&'static str, Tag)> {
    // Save the id in the canonical form the reader produces (`stone`
    // reads back as `minecraft:stone`), so a save/load round trip is
    // stable; an id the reader would refuse (air, invalid) is kept
    // verbatim for direct callers. The count saturates instead of
    // wrapping a huge runtime count onto a negative saved count.
    // An explicit namespace is already that form (or verbatim when
    // refused); a bare/empty-namespace id gains the default in
    // place in its one UTF-16 buffer, instead of building the
    // canonical UTF-8 string (or a verbatim copy of the stack's
    // spelling) only to re-encode it.
    let mut id: horizon_core::nbt::JavaString = (&*stack.item).into();
    insert_default_namespace(&mut id, 0, true);
    let id = Tag::String(id);
    // Sized for the pushes below (components, and the disk-scope
    // stack id when tracked) instead of reallocating the two-entry
    // vec on nearly every item encode.
    let mut entries = Vec::with_capacity(
        2 + usize::from(components.is_some()) + usize::from(disk && stack.stack_id.is_tracked()),
    );
    entries.push(("id", id));
    entries.push((
        "count",
        Tag::Int(i32::try_from(stack.count).unwrap_or(i32::MAX)),
    ));
    if let Some(mut components) = components {
        canonical_saved_components(&mut components);
        entries.push(("components", components));
    }
    encode_stack_id(&mut entries, stack.stack_id, disk);
    entries
}

/// ItemStack.CODEC's count range is independent of the item's stack limit;
/// an out-of-range count uses the field's default of one. The id is read as an
/// `Identifier`: `stone` is `minecraft:stone` (a summoned display's or a
/// command's NBT often leaves the namespace out), and an id that is no valid
/// identifier makes no stack.
#[cfg(any(test, feature = "test-support"))]
pub fn item_from_nbt(tag: &Tag) -> Option<crate::items::ItemStack> { item_from_nbt_impl(tag) }
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn item_from_nbt(tag: &Tag) -> Option<crate::items::ItemStack> { item_from_nbt_impl(tag) }
fn item_from_nbt_impl(tag: &Tag) -> Option<crate::items::ItemStack> {
    decode_item(tag, |_| None, in_disk_codec())
}
/// `item_from_nbt` as `new ItemStack(item, count, patch)` builds it
/// (`PatchedDataComponentMap.applyPatch`) against the item prototypes of the
/// game that owns the save (`Items::component_defaults`): a saved value equal
/// to the prototype's, or a removal of a component it lacks, is left out.
/// Only a caller holding that game's own table passes it; every other read
/// keeps the patch as saved.
#[cfg(test)]
pub(crate) fn item_from_nbt_in(
    tag: &Tag,
    prototypes: &std::collections::HashMap<String, horizon_core::nbt::Compound>,
) -> Option<crate::items::ItemStack> {
    decode_item(tag, |id| prototypes.get(id), in_disk_codec())
}

/// Strict `ItemStack.CODEC` persistent NBT decoder: requires a compound with a valid non-air `id`,
/// an optional numeric `count` read through Java's `Number.intValue` and kept in `1..=99`,
/// an optional compound `components` (refusing non-compound `components` and invalid consume
/// effects), and ignores extra entry keys.
#[cfg(test)]
pub(crate) fn item_from_persistent_nbt(tag: &Tag) -> Option<crate::items::ItemStack> {
    decode_persistent_item(tag, |_| None, in_disk_codec())
}

/// `item_from_persistent_nbt` canonicalized against the owning game's item prototypes.
pub(crate) fn item_from_persistent_nbt_in(
    tag: &Tag,
    prototypes: &std::collections::HashMap<String, horizon_core::nbt::Compound>,
) -> Option<crate::items::ItemStack> {
    decode_persistent_item(tag, |id| prototypes.get(id), in_disk_codec())
}

/// The saved `id` as a stack id: a valid `Identifier` with a non-empty
/// path (`""`, `":"` and `"minecraft:"` are no identifier and must
/// make no stack), and not air. Shared by both decoders; the save
/// side keeps the same judgement in `insert_default_namespace`'s
/// air refusal, so a stack the reader would refuse is never
/// written as a slot entry either. Borrowed parts: air is refused
/// before any allocation, and the canonical `Arc<str>` the stack
/// keeps is the only one — decoding used to allocate the UTF-8
/// text, format the canonical string from it, then copy that into
/// the `Arc`, three allocations for every stack read. A short
/// ASCII id (nearly every saved one) is judged from a stack
/// buffer instead of the decoded text; a longer or non-ASCII
/// spelling keeps the exact `text` decode it had.
fn stack_id(tag: Option<&Tag>) -> Option<Arc<str>> {
    fn canonical(raw: &str) -> Option<Arc<str>> {
        let (namespace, path) =
            horizon_core::identifier::Identifier::borrowed_parse_parts(raw)?;
        if path.is_empty() || (namespace == "minecraft" && path == "air") {
            return None;
        }
        if raw.len() == namespace.len() + 1 + path.len() {
            // Already `namespace:path` as saved.
            Some(Arc::from(raw))
        } else {
            // Bare or empty-namespace: the default is the only
            // addition, built once and moved into the `Arc`.
            let mut id = String::with_capacity("minecraft:".len() + path.len());
            id.push_str("minecraft:");
            id.push_str(path);
            Some(Arc::from(id.into_boxed_str()))
        }
    }
    let Some(Tag::String(name)) = tag else {
        return None;
    };
    let mut buf = [0u8; 256];
    if name.0.len() <= buf.len() {
        // One pass judges ASCII and fills the buffer; scanning the
        // units once to judge them and again to copy them doubled
        // that work for every stack read. A non-ASCII unit leaves
        // its truncated byte in the buffer, which is then discarded
        // for the exact `text` decode below.
        let mut ascii = true;
        for (dst, &unit) in buf.iter_mut().zip(&name.0) {
            ascii &= unit < 128;
            *dst = unit as u8;
        }
        if ascii {
            // Every unit is a valid one-byte UTF-8 sequence.
            return canonical(std::str::from_utf8(&buf[..name.0.len()]).ok()?);
        }
    }
    canonical(&text(tag)?)
}

fn persistent_int_value(tag: &Tag) -> Option<i32> {
    Some(match tag {
        Tag::Byte(v) => i32::from(*v),
        Tag::Short(v) => i32::from(*v),
        Tag::Int(v) => *v,
        Tag::Long(v) => *v as i32,
        Tag::Float(b) => f32::from_bits(*b) as i32,
        Tag::Double(b) => f64::from_bits(*b) as i32,
        _ => return None,
    })
}

/// Validate a consumable/death-protection effect list against the
/// JSON form the caller already built for `parse_consumable` /
/// `parse_death_effects`: converting each entry to JSON again here
/// rebuilt every effect subtree a second time on the persistent
/// decode path, and validated a copy the parser never saw. The
/// shape judgement (compound component, list field, compound
/// entries) still reads the saved tag; only the per-entry verdict
/// reuses the caller's JSON, falling back to a fresh conversion if
/// that JSON does not mirror the saved list.
fn valid_consume_effects(component: &Tag, field: &str, json: &serde_json::Value) -> bool {
    if !matches!(component, Tag::Compound(_)) {
        return false;
    }
    let Some(effects) = component.get(field) else {
        return true;
    };
    let Tag::List(entries) = effects else {
        return false;
    };
    let json_entries = json
        .get(field)
        .and_then(serde_json::Value::as_array)
        .filter(|converted| converted.len() == entries.len());
    entries.iter().enumerate().all(|(index, entry)| {
        if !matches!(entry, Tag::Compound(_)) {
            return false;
        }
        let converted;
        let entry_json = match json_entries.and_then(|converted| converted.get(index)) {
            Some(entry_json) => entry_json,
            None => {
                converted = horizon_client_core::scoreboard::tag_to_json(entry);
                &converted
            }
        };
        let Some(kind) = entry_json.get("type").and_then(serde_json::Value::as_str) else {
            return false;
        };
        if kind.contains(':') && !kind.starts_with("minecraft:") && !kind.starts_with(':') {
            horizon_core::json_nbt::json_to_tag(entry_json).is_ok()
        } else {
            crate::items::parse_consume_effect(entry_json).is_some()
        }
    })
}

fn decode_persistent_item<'a>(
    tag: &Tag,
    prototype: impl Fn(&str) -> Option<&'a horizon_core::nbt::Compound>,
    disk: bool,
) -> Option<crate::items::ItemStack> {
    if !matches!(tag, Tag::Compound(_)) {
        return None;
    }
    let id = stack_id(tag.get("id"))?;
    let count = match tag.get("count") {
        None => 1,
        Some(raw) => {
            let value = persistent_int_value(raw)?;
            if !(1..=99).contains(&value) {
                return None;
            }
            value as u32
        }
    };
    let saved = match tag.get("components") {
        None => None,
        Some(tag @ Tag::Compound(_)) => {
            if let Some(raw) = tag.get("minecraft:damage") {
                persistent_int_value(raw)?;
            }
            if let Some(raw) = tag.get("minecraft:consumable") {
                if !matches!(raw, Tag::Compound(_)) {
                    return None;
                }
                let json = horizon_client_core::scoreboard::tag_to_json(raw);
                if !valid_consume_effects(raw, "on_consume_effects", &json) {
                    return None;
                }
                crate::items::parse_consumable(&json).ok()?;
            }
            if let Some(raw) = tag.get("minecraft:death_protection") {
                if !matches!(raw, Tag::Compound(_)) {
                    return None;
                }
                let json = horizon_client_core::scoreboard::tag_to_json(raw);
                if !valid_consume_effects(raw, "death_effects", &json) {
                    return None;
                }
                crate::items::parse_death_effects(&json).ok()?;
            }
            Some(tag)
        }
        Some(_) => return None,
    };
    Some(finish_decode(tag, id, count, saved, prototype, disk))
}

/// Shared tail of both decoders: canonicalize the saved patch against
/// the owning prototype (when given) and build the stack.
fn finish_decode<'a>(
    tag: &Tag,
    id: Arc<str>,
    count: u32,
    saved: Option<&Tag>,
    prototype: impl Fn(&str) -> Option<&'a horizon_core::nbt::Compound>,
    disk: bool,
) -> crate::items::ItemStack {
    let canonical = match (saved, prototype(&id)) {
        (Some(Tag::Compound(patch)), Some(prototype)) => {
            let mut patch = patch.clone();
            crate::item_data::prototype_patch(&mut patch, prototype).then_some(Tag::Compound(patch))
        }
        _ => None,
    };
    let (damage, extra) =
        crate::item_data::decode_stack_components(&id, canonical.as_ref().or(saved), disk);
    crate::items::ItemStack {
        item: id,
        count,
        damage,
        extra,
        stack_id: decode_stack_id(tag, disk),
    }
}

pub(crate) fn decode_item<'a>(
    tag: &Tag,
    prototype: impl Fn(&str) -> Option<&'a horizon_core::nbt::Compound>,
    disk: bool,
) -> Option<crate::items::ItemStack> {
    let id = stack_id(tag.get("id"))?;
    let count = number(tag.get("count"))
        .or_else(|| number(tag.get("Count")))
        .filter(|count| (1..=99).contains(count))
        .unwrap_or(1) as u32;
    let saved = tag.get("components");
    Some(finish_decode(tag, id, count, saved, prototype, disk))
}
/// Bedrock payload slot list (`ContainerHelper.saveAllItems`): only present
/// stacks are written, and `Slot` is a signed byte, so an index past 127 has
/// no saved form and is omitted rather than wrapping onto another slot.
/// `encode` returns `None` for a payload-level empty stack (for example air);
/// `with_slot` inserts the validated slot into that caller's Bedrock entry.
/// This is the one slot-selection owner for both the Java-shaped
/// [`encode_items`] list and the Bedrock server's disk/wire payloads.
pub fn encode_slot_list<'a, T, E, F>(
    slots: &'a [Option<T>],
    mut encode: impl FnMut(&'a T) -> Option<E>,
    mut with_slot: impl FnMut(E, i8) -> F,
) -> Vec<F> {
    // Only the first 128 indices can ever save (the signed-byte
    // bound above), so a longer list is not even scanned past
    // them, and the result is pre-sized to that bound instead of
    // growing through reallocations on the chunk/persistence path.
    // `encode` is still called exactly once per present stack in
    // range, in order, as before.
    let mut entries = Vec::with_capacity(slots.len().min(128));
    for (index, stack) in slots.iter().take(128).enumerate() {
        if let Some(entry) = stack.as_ref().and_then(&mut encode) {
            entries.push(with_slot(entry, index as i8));
        }
    }
    entries
}

/// The saved `Slot` tag as a [`decode_slot_list`] `slot_of` verdict:
/// `Some(None)` when the tag is absent (the legacy disk lists may then
/// fall back to the list index), `Some(Some(slot))` for an explicit
/// non-negative integer slot, and `None` when a present tag is corrupt.
/// `Slot` is an integer tag (a byte as saved); a float/double spelling
/// is corrupt, not a slot to truncate — truncating `1.9` would move the
/// stack onto slot 1 and mapping NaN through a numeric coercion would
/// land it on slot 0. A negative integer is corrupt the same way: it
/// names no slot and must not wrap onto one. This is the one owner of
/// that judgement for the Java-shaped [`decode_items`] list and the
/// Bedrock disk payloads alike; callers pass `entry.get("Slot")` and
/// never re-parse the tag with a general numeric coercion.
pub fn slot_tag(tag: Option<&Tag>) -> Option<Option<usize>> {
    let slot = match tag {
        None => return Some(None),
        Some(Tag::Byte(v)) => i64::from(*v),
        Some(Tag::Short(v)) => i64::from(*v),
        Some(Tag::Int(v)) => i64::from(*v),
        Some(Tag::Long(v)) => *v,
        Some(_) => return None,
    };
    usize::try_from(slot).ok().map(Some)
}

/// [`slot_tag`] for a list with no legacy shape (nested shulker
/// contents, [`decode_items`]): an absent `Slot` is corrupt there too,
/// because inventing a slot from the list index would move the stack.
pub fn explicit_slot_tag(tag: Option<&Tag>) -> Option<Option<usize>> {
    slot_tag(tag).and_then(|slot| slot.map(Some))
}

/// Bedrock payload slot list read (`ContainerHelper.loadAllItems`).
///
/// `slot_of` distinguishes the three saved forms that must not be conflated:
/// `None` is a present-but-corrupt `Slot` and the entry is skipped;
/// `Some(None)` is an absent `Slot`, which uses the list index only when
/// `legacy_index_fallback` is set (old Bedrock disk lists); and
/// `Some(Some(slot))` is an explicit slot. Out-of-range entries are skipped,
/// and only a decodable payload overwrites a slot, so a corrupt duplicate
/// cannot erase a stack an earlier entry already placed.
pub fn decode_slot_list<T, E>(
    entries: Option<&[E]>,
    size: usize,
    legacy_index_fallback: bool,
    slot_of: impl FnMut(&E) -> Option<Option<usize>>,
    decode: impl FnMut(&E) -> Option<T>,
) -> Vec<Option<T>> {
    decode_slot_list_impl(entries, size, legacy_index_fallback, false, slot_of, decode)
}

/// [`decode_slot_list`] where the first decodable entry for a slot wins
/// (nested shulker contents in the Bedrock disk payload): a later duplicate
/// is not even decoded, but an undecodable first entry leaves the slot
/// open for a later one, exactly as the local loop this replaced did.
/// Once every slot is filled no later entry can change the result, so
/// the scan stops there instead of judging the rest of a (possibly
/// corrupt, duplicate-heavy) saved list.
pub fn decode_slot_list_first<T, E>(
    entries: Option<&[E]>,
    size: usize,
    legacy_index_fallback: bool,
    slot_of: impl FnMut(&E) -> Option<Option<usize>>,
    decode: impl FnMut(&E) -> Option<T>,
) -> Vec<Option<T>> {
    decode_slot_list_impl(entries, size, legacy_index_fallback, true, slot_of, decode)
}

fn decode_slot_list_impl<T, E>(
    entries: Option<&[E]>,
    size: usize,
    legacy_index_fallback: bool,
    first_wins: bool,
    mut slot_of: impl FnMut(&E) -> Option<Option<usize>>,
    mut decode: impl FnMut(&E) -> Option<T>,
) -> Vec<Option<T>> {
    // No slot can ever land in a zero-size list, so its entries are
    // not even judged.
    if size == 0 {
        return Vec::new();
    }
    let mut slots: Vec<Option<T>> = std::iter::repeat_with(|| None).take(size).collect();
    if let Some(entries) = entries {
        // Slots filled under first-wins; the last-wins scan never
        // stops early, as a later duplicate may still overwrite.
        let mut filled = 0;
        for (index, entry) in entries.iter().enumerate() {
            let slot = match slot_of(entry) {
                Some(Some(slot)) => slot,
                Some(None) if legacy_index_fallback => index,
                Some(None) | None => continue,
            };
            if slot >= size || (first_wins && slots[slot].is_some()) {
                continue;
            }
            if let Some(stack) = decode(entry) {
                slots[slot] = Some(stack);
                filled += usize::from(first_wins);
                if filled == size {
                    break;
                }
            }
        }
    }
    slots
}

/// Whether a stack is present for a saved slot list
/// (`ContainerHelper.saveAllItems` skips `ItemStack.isEmpty`): a
/// non-zero count and an id `item_from_nbt` would read back.
/// Spellings the reader refuses (air in either namespace form, no
/// id, an empty path, or no valid identifier at all) are absent
/// slots, never entries; cave/void air decode as ids but are no
/// item, so they are absent here too. Bedrock payload callers whose
/// stack type is not Horizon's (block-entity `Items` on the wire)
/// judge presence through this one owner instead of rebuilding a
/// Horizon stack just to ask [`encode_items`].
pub fn is_present_stack(item: &str, count: u32) -> bool {
    // Judged on the borrowed namespace/path parts, allocating
    // nothing: this runs per block-entity stack on the chunk path,
    // where building the canonical id string (and the owned pair
    // behind it) just to compare against the air spellings was pure
    // waste. The verdict is `stack_id`'s plus cave/void air.
    count != 0
        && matches!(
            horizon_core::identifier::Identifier::borrowed_parse_parts(item),
            Some((namespace, path))
                if !path.is_empty()
                    && !(namespace == "minecraft"
                        && matches!(path, "air" | "cave_air" | "void_air"))
        )
}

/// Slot list (`ContainerHelper.saveAllItems`): only present stacks are
/// written. An empty stack (air or count 0, the crate's `ItemStack.EMPTY`
/// spellings) is an absent slot, not an entry `item_from_nbt` would refuse
/// on read; `Slot` is a signed byte, so an index past 127 has no saved
/// form and is omitted rather than wrapping onto another slot.
#[cfg(any(test, feature = "test-support"))]
pub fn encode_items(slots: &[Option<crate::items::ItemStack>]) -> Tag { encode_items_impl(slots) }
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn encode_items(slots: &[Option<crate::items::ItemStack>]) -> Tag { encode_items_impl(slots) }
fn encode_items_impl(slots: &[Option<crate::items::ItemStack>]) -> Tag {
    Tag::List(encode_slot_list(
        slots,
        |stack| is_present_stack(&stack.item, stack.count).then(|| encode_item(stack)),
        |entries, slot| {
            // Pre-sized for the slot plus the item entries, instead
            // of growing the one-entry vec through `extend`.
            let mut saved = Vec::with_capacity(entries.len() + 1);
            saved.push(("Slot", Tag::Byte(slot)));
            saved.extend(entries);
            Tag::compound(saved)
        },
    ))
}
/// Slot list read (`ContainerHelper.loadAllItems`): an entry needs an
/// explicit in-range `Slot` and a decodable stack. A missing/invalid
/// `Slot` must not default onto slot 0, and an air/invalid entry must
/// not erase a stack an earlier entry already placed.
#[cfg(any(test, feature = "test-support"))]
pub fn decode_items(tag: Option<&Tag>, size: usize) -> Vec<Option<crate::items::ItemStack>> { decode_items_impl(tag, size) }
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn decode_items(tag: Option<&Tag>, size: usize) -> Vec<Option<crate::items::ItemStack>> { decode_items_impl(tag, size) }
fn decode_items_impl(tag: Option<&Tag>, size: usize) -> Vec<Option<crate::items::ItemStack>> {
    let entries = match tag {
        Some(Tag::List(items)) => Some(items.as_slice()),
        _ => None,
    };
    decode_slot_list(
        entries,
        size,
        false,
        |entry| explicit_slot_tag(entry.get("Slot")),
        item_from_nbt,
    )
}

#[cfg(test)]
#[path = "item_nbt_provenance_fuzz.rs"]
mod provenance_fuzz;

#[cfg(test)]
mod tests {
    use super::*;

    use crate::items::{ItemStack, Items};
    use horizon_core::nbt::{Limits, NamedTag, read_named, write_named};
    use horizon_core::provenance::with_disk_codec;
    use std::hash::{DefaultHasher, Hash, Hasher};

    #[test]
    fn persistent_nbt_refuses_bad_damage_and_partial_effect_lists() {
        for patch in [
            r#"{"minecraft:damage":"bad"}"#,
            r#"{"minecraft:consumable":{on_consume_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:speed"},{}]}]}}"#,
        ] {
            let input = format!(r#"{{id:"minecraft:stick",components:{patch}}}"#);
            let (tag, _) = horizon_core::nbt::parse_snbt(&input).unwrap();
            assert!(item_from_persistent_nbt(&tag).is_none(), "{input}");
            assert!(item_from_nbt(&tag).is_some());
        }
    }

    #[test]
    fn stack_provenance_does_not_change_value_semantics() {
        let plain = ItemStack::new("minecraft:stone", 2);
        let mut tracked = plain.clone();
        tracked.stack_id = StackId::new(3, 42);
        let hash = |stack: &ItemStack| {
            let mut hasher = DefaultHasher::new();
            stack.hash(&mut hasher);
            hasher.finish()
        };
        assert_eq!(tracked, plain);
        assert_eq!(hash(&tracked), hash(&plain));
        assert_eq!(
            format!("{plain:?}"),
            r#"ItemStack { item: "minecraft:stone", count: 2, damage: 0, extra: None }"#
        );
        assert!(format!("{tracked:?}").contains("stack_id: StackId(0x003000000000002a)"));
    }

    #[test]
    fn item_nbt_only_keeps_provenance_in_the_disk_scope() {
        let items = Items::empty();
        let mut plain = ItemStack::new("minecraft:stone", 2);
        plain.data_mut().set_other(
            "minecraft:custom_data",
            Some(Tag::compound([("example", Tag::Int(7))])),
        );
        let mut tracked = plain.clone();
        tracked.stack_id = StackId::new(0xabc, 42);

        let encodings = |stack: &ItemStack| {
            let Tag::List(mut slots) = encode_items(&[None, Some(stack.clone())]) else {
                panic!("expected an item list");
            };
            [
                item_to_nbt(stack),
                item_to_nbt_with_items(stack, &items),
                slots.remove(0),
            ]
        };
        let untracked = encodings(&plain);
        assert_eq!(encodings(&tracked), untracked);
        assert_eq!(with_disk_codec(|| encodings(&plain)), untracked);

        for saved in with_disk_codec(|| encodings(&tracked)) {
            assert_eq!(
                saved.get(STACK_ID_NBT_KEY),
                Some(&Tag::Long(0xabc0_0000_0000_002a_u64 as i64))
            );
            assert_eq!(saved.get("components"), untracked[0].get("components"));
            let restored = with_disk_codec(|| item_from_nbt(&saved)).unwrap();
            assert!(restored.stack_id.same_id(tracked.stack_id));
            assert!(!item_from_nbt(&saved).unwrap().stack_id.is_tracked());
        }

        let save = |tag| {
            write_named(
                &NamedTag {
                    name: "Items".into(),
                    tag,
                },
                Limits::default(),
            )
            .unwrap()
        };
        let saved = with_disk_codec(|| save(encode_items(&[None, Some(tracked.clone())])));
        let (root, used) = read_named(&saved, Limits::default()).unwrap();
        assert_eq!(used, saved.len());
        let enabled = with_disk_codec(|| decode_items(Some(&root.tag), 2));
        assert!(
            enabled[1]
                .as_ref()
                .unwrap()
                .stack_id
                .same_id(tracked.stack_id)
        );
        let disabled = decode_items(Some(&root.tag), 2);
        assert!(!disabled[1].as_ref().unwrap().stack_id.is_tracked());
        assert_eq!(
            save(encode_items(&disabled)),
            save(encode_items(&[None, Some(plain)]))
        );

        for invalid in [Tag::Long(0), Tag::Int(42)] {
            let tag = Tag::compound([
                ("id", string("minecraft:stone")),
                (STACK_ID_NBT_KEY, invalid),
            ]);
            assert!(
                !with_disk_codec(|| item_from_nbt(&tag))
                    .unwrap()
                    .stack_id
                    .is_tracked()
            );
        }
    }

    #[test]
    fn disk_item_nbt_recurses_through_shulkers_and_bundles() {
        let items = Items::empty();
        let mut stone = ItemStack::new("minecraft:stone", 1);
        stone.stack_id = StackId::new(1, 3);
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.stack_id = StackId::new(1, 2);
        bundle.data_mut().bundle_contents.push(stone);
        let mut shulker = ItemStack::new("minecraft:shulker_box", 1);
        shulker.stack_id = StackId::new(1, 1);
        shulker.data_mut().container.push((4, bundle));
        let ids = |stack: &ItemStack| {
            let (slot, bundle) = &stack.container()[0];
            let stone = &bundle.data().unwrap().bundle_contents[0];
            assert_eq!(*slot, 4);
            assert_eq!(stone.item.as_ref(), "minecraft:stone");
            [
                stack.stack_id.raw(),
                bundle.stack_id.raw(),
                stone.stack_id.raw(),
            ]
        };
        let tags = with_disk_codec(|| {
            [
                item_to_nbt(&shulker),
                item_to_nbt_with_items(&shulker, &items),
            ]
        });
        for tag in tags {
            let tracked = with_disk_codec(|| item_from_nbt(&tag)).unwrap();
            assert_eq!(ids(&tracked), ids(&shulker));
            let stripped = item_from_nbt(&tag).unwrap();
            assert_eq!(ids(&stripped), [0; 3]);
            assert_eq!(item_to_nbt(&tracked), item_to_nbt(&stripped));
            let live = with_disk_codec(|| crate::item_data::encode_extra_components(&tracked));
            assert_eq!(live, crate::item_data::encode_extra_components(&stripped));
            assert_eq!(
                with_disk_codec(|| item_to_nbt(&stripped)),
                item_to_nbt(&stripped)
            );
        }
    }

    /// `ItemStack.CODEC` decodes through `applyPatch`: against the prototype a saved
    /// stack equals (and hashes like) the stack built with the same patch, and its
    /// re-saved patch differs from the verbatim one only by the dropped keys.
    #[test]
    fn saved_stacks_decode_against_the_prototype() {
        let prototype = horizon_core::json_nbt::json_to_compound(
            serde_json::json!({
                "minecraft:damage": 0, "minecraft:max_damage": 250,
                "minecraft:max_stack_size": 1, "minecraft:repair_cost": 0,
                "minecraft:enchantments": {}, "minecraft:rarity": "common"
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
        let hash = |stack: &crate::items::ItemStack| {
            use std::hash::{Hash, Hasher};
            let mut state = std::collections::hash_map::DefaultHasher::new();
            stack.hash(&mut state);
            state.finish()
        };
        let tag = |components: &str| {
            Tag::compound([
                ("id", string("minecraft:iron_pickaxe")),
                ("count", Tag::Int(1)),
                (
                    "components",
                    horizon_core::nbt::parse_snbt(components).unwrap().0,
                ),
            ])
        };
        for (saved, kept) in [
            (
                r#"{"minecraft:damage":0,"minecraft:max_damage":250.5f,"minecraft:repair_cost":0}"#,
                None,
            ),
            (
                r#"{"minecraft:damage":3,"minecraft:max_damage":100,"minecraft:enchantments":{}}"#,
                Some(r#"{"minecraft:damage":3,"minecraft:max_damage":100}"#),
            ),
            (
                r#"{"!minecraft:damage":{},"!minecraft:custom_name":{},"test:unknown":1b}"#,
                Some(r#"{"!minecraft:damage":{},"test:unknown":1b}"#),
            ),
            (
                r#"{"minecraft:custom_data":{k:1b},"minecraft:rarity":"rare"}"#,
                Some(r#"{"minecraft:custom_data":{k:1b},"minecraft:rarity":"rare"}"#),
            ),
        ] {
            let decoded = decode_item(&tag(saved), |_| Some(&prototype), false).unwrap();
            let verbatim = decode_item(&tag(saved), |_| None, false).unwrap();
            let mut built = verbatim.clone();
            crate::item_data::drop_prototype_values(&mut built, &prototype);
            assert_eq!(decoded, built, "{saved}");
            assert_eq!(hash(&decoded), hash(&built), "{saved}");
            let resaved = item_to_nbt(&decoded);
            let expected = kept.map(|k| horizon_core::nbt::parse_snbt(k).unwrap().0);
            assert_eq!(
                resaved.get("components").map(crate::item_data::canon_tag),
                expected.as_ref().map(crate::item_data::canon_tag),
                "{saved}"
            );
            // Only the dropped keys differ from the verbatim decode's patch.
            let Some(Tag::Compound(all)) = item_to_nbt(&verbatim).get("components").cloned() else {
                panic!("{saved}: verbatim patch")
            };
            let mut filtered = all.clone();
            crate::item_data::prototype_patch(&mut filtered, &prototype);
            assert_eq!(
                resaved.get("components").cloned(),
                (!filtered.is_empty()).then_some(Tag::Compound(filtered)),
                "{saved}"
            );
        }
        // A nested template (`ChargedProjectiles`) keeps its patch as saved.
        let crossbow = decode_item(
            &tag(r#"{"minecraft:charged_projectiles":[{id:"minecraft:arrow",count:1,components:{"minecraft:max_stack_size":64,"minecraft:repair_cost":0}}],"minecraft:max_stack_size":1}"#),
            |id| (id == "minecraft:iron_pickaxe").then_some(&prototype),
            false,
        )
        .unwrap();
        let data = crossbow.data().unwrap();
        assert_eq!(data.other("minecraft:max_stack_size"), None);
        assert_eq!(
            crate::item_data::encode_components(&data.charged[0]),
            Some(
                horizon_core::nbt::parse_snbt(
                    r#"{"minecraft:max_stack_size":64,"minecraft:repair_cost":0}"#
                )
                .unwrap()
                .0
            )
        );
    }

    /// A value is left out only against the prototypes of the game that owns the
    /// save: an explicit `damage:75` is a real override where the default is 0
    /// and survives a load and save there, and the plain decode keeps every value.
    #[test]
    fn only_the_owning_prototypes_leave_a_value_out() {
        let table = |damage: i32| {
            let prototype = horizon_core::json_nbt::json_to_compound(
                serde_json::json!({"minecraft:damage": damage, "minecraft:max_damage": 250})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
            std::collections::HashMap::from([("minecraft:iron_sword".to_owned(), prototype)])
        };
        let (vanilla, altered) = (table(0), table(75));
        let saved = Tag::compound([
            ("id", string("minecraft:iron_sword")),
            ("count", Tag::Int(1)),
            (
                "components",
                horizon_core::nbt::parse_snbt(r#"{"minecraft:damage":75}"#)
                    .unwrap()
                    .0,
            ),
        ]);
        let damage = |stack: &crate::items::ItemStack| {
            number(
                item_to_nbt(stack)
                    .get("components")
                    .and_then(|c| c.get("minecraft:damage")),
            )
        };
        for kept in [
            item_from_nbt(&saved).unwrap(),
            item_from_nbt_in(&saved, &vanilla).unwrap(),
        ] {
            assert_eq!(kept.damage, 75);
            let resaved = item_to_nbt(&kept);
            assert_eq!(damage(&kept), Some(75));
            // A second load and save under the same table keeps it as well.
            assert_eq!(
                damage(&item_from_nbt_in(&resaved, &vanilla).unwrap()),
                Some(75)
            );
        }
        let elided = item_from_nbt_in(&saved, &altered).unwrap();
        assert_eq!(item_to_nbt(&elided).get("components"), None);
    }

    #[test]
    fn nbt_count_defaults_to_one_outside_codec_range() {
        for item in ["minecraft:stone", "minecraft:diamond_sword"] {
            for (raw, expected) in [
                (None, 1),
                (Some(Tag::Int(-1)), 1),
                (Some(Tag::Int(0)), 1),
                (Some(Tag::Int(1)), 1),
                (Some(Tag::Int(2)), 2),
                (Some(Tag::Int(64)), 64),
                (Some(Tag::Int(99)), 99),
                (Some(Tag::Int(100)), 1),
                (Some(Tag::Int(255)), 1),
                (Some(Tag::Int(256)), 1),
                (Some(Tag::Int(i32::MAX)), 1),
                (Some(Tag::Byte(1)), 1),
                (Some(Tag::Float(1.5_f32.to_bits())), 1),
                (Some(string("1")), 1),
            ] {
                let mut tag = Tag::compound([("id", string(item))]);
                if let (Tag::Compound(map), Some(raw)) = (&mut tag, &raw) {
                    map.insert("count".into(), raw.clone());
                }
                let stack = item_from_nbt(&tag).unwrap();
                assert_eq!(stack.count, expected, "{item}: {raw:?}");
                assert_eq!(
                    number(item_to_nbt(&stack).get("count")),
                    Some(i64::from(expected))
                );
            }
        }
    }

    /// `/summon item_display ~ ~ ~ {item:{id:"stone"}}` shows stone in vanilla:
    /// the id reads as an Identifier, with the default namespace (#8570).
    #[test]
    fn an_id_without_a_namespace_is_a_minecraft_item() {
        let read = |id: &str| item_from_nbt(&Tag::compound([("id", string(id))]));
        assert_eq!(
            read("stone").map(|s| s.item),
            Some("minecraft:stone".into())
        );
        assert_eq!(
            read(":diamond").map(|s| s.item),
            Some("minecraft:diamond".into())
        );
        assert_eq!(read("nexo:ruby").map(|s| s.item), Some("nexo:ruby".into()));
        assert!(read("air").is_none());
        assert!(read("Stone").is_none(), "not a valid identifier");
        // An empty path is no identifier either, in any spelling, and
        // the strict persistent decoder refuses it the same way.
        for empty in ["", ":", "minecraft:"] {
            assert!(read(empty).is_none(), "{empty:?}");
            assert!(
                item_from_persistent_nbt(&Tag::compound([("id", string(empty))])).is_none(),
                "{empty:?}"
            );
        }
    }

    #[test]
    fn decoded_id_spellings_keep_their_canonical_form_at_every_length() {
        // The short-ASCII stack-buffer read, the long/non-ASCII
        // decoded fallback, and both decoders judge an id alike:
        // bare and empty-namespace gain the default, an explicit
        // namespace is kept as saved, and air/invalid make no stack.
        let long_bare = "a".repeat(300);
        let long_namespaced = format!("mod:{}", "b".repeat(300));
        let long_canonical = format!("minecraft:{long_bare}");
        for (saved, canonical) in [
            ("stone", "minecraft:stone"),
            (":diamond", "minecraft:diamond"),
            ("nexo:ruby", "nexo:ruby"),
            (long_bare.as_str(), long_canonical.as_str()),
            (long_namespaced.as_str(), long_namespaced.as_str()),
        ] {
            let tag = Tag::compound([("id", string(saved))]);
            assert_eq!(
                item_from_nbt(&tag).map(|s| s.item),
                Some(canonical.into()),
                "{saved}"
            );
            assert_eq!(
                item_from_persistent_nbt(&tag).map(|s| s.item),
                Some(canonical.into()),
                "{saved}"
            );
        }
        for refused in ["air", ":air", "minecraft:air", "mod:\u{e9}", "Stone"] {
            let tag = Tag::compound([("id", string(refused))]);
            assert!(item_from_nbt(&tag).is_none(), "{refused:?}");
            assert!(item_from_persistent_nbt(&tag).is_none(), "{refused:?}");
        }
        // An unpaired surrogate is no identifier in either decoder,
        // and a non-string id makes no stack.
        let surrogate = Tag::compound([(
            "id",
            Tag::String(horizon_core::nbt::JavaString(vec![0xD800])),
        )]);
        assert!(item_from_nbt(&surrogate).is_none());
        assert!(item_from_persistent_nbt(&surrogate).is_none());
        let numeric = Tag::compound([("id", Tag::Int(1))]);
        assert!(item_from_nbt(&numeric).is_none());
        assert!(item_from_persistent_nbt(&numeric).is_none());
    }

    #[test]
    fn empty_writable_book_content_is_only_elided_for_its_own_prototype() {
        let key = "minecraft:writable_book_content";
        let removed = "!minecraft:writable_book_content";
        let writable_book = "minecraft:writable_book";
        let stack = |item, patch| {
            item_from_nbt(&Tag::compound([
                ("id", string(item)),
                ("components", patch),
            ]))
            .unwrap()
        };
        let empty = Tag::compound([("pages", Tag::List(vec![]))]);
        for value in [Tag::Compound(Default::default()), empty] {
            let book = stack(writable_book, Tag::compound([(key, value)]));
            assert_eq!(item_to_nbt(&book).get("components"), None);
        }

        let page = Tag::compound([(
            "pages",
            Tag::List(vec![Tag::compound([("raw", string("draft"))])]),
        )]);
        for (item, patch_key, value) in [
            ("minecraft:paper", key, Tag::Compound(Default::default())),
            (writable_book, key, page),
            (writable_book, removed, Tag::Compound(Default::default())),
        ] {
            let patch = Tag::compound([(patch_key, value)]);
            assert_eq!(
                item_to_nbt(&stack(item, patch.clone())).get("components"),
                Some(&patch)
            );
        }
    }

    #[test]
    fn default_inner_fields_encode_elided() {
        let stack = |snbt: &str| {
            let components = horizon_core::nbt::parse_snbt(snbt).unwrap().0;
            item_from_nbt(&Tag::compound([
                ("id", string("minecraft:stone")),
                ("count", Tag::Int(1)),
                ("components", components),
            ]))
            .unwrap()
        };
        let death = stack(r#"{"minecraft:death_protection":{death_effects:[]}}"#);
        assert_eq!(
            item_to_nbt(&death)
                .get("components")
                .and_then(|c| c.get("minecraft:death_protection")),
            Some(&Tag::Compound(Default::default()))
        );
        let attrs = stack(
            r#"{"minecraft:attribute_modifiers":{modifiers:[{type:"minecraft:generic.armor",amount:1.0d,operation:"add_value",slot:"any"}]}}"#,
        );
        let encoded = item_to_nbt(&attrs);
        let first = encoded
            .get("components")
            .and_then(|c| c.get("minecraft:attribute_modifiers"))
            .and_then(|m| m.get("modifiers"))
            .and_then(|modifiers| match modifiers {
                Tag::List(modifiers) => modifiers.first().cloned(),
                _ => None,
            })
            .expect("one modifier");
        assert_eq!(first.get("slot"), None, "{first:?}");
        // The retained bare-list form elides the same default on save.
        let entry = horizon_core::nbt::parse_snbt(
            r#"{type:"minecraft:armor",amount:1.0d,operation:"add_value",slot:"any"}"#,
        )
        .unwrap()
        .0;
        let mut bare = crate::items::ItemStack::new("minecraft:stone", 1);
        bare.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(Tag::List(vec![entry])),
        );
        let saved = item_to_nbt(&bare);
        let without_slot = horizon_core::nbt::parse_snbt(
            r#"{type:"minecraft:armor",amount:1.0d,operation:"add_value"}"#,
        )
        .unwrap()
        .0;
        assert_eq!(
            saved
                .get("components")
                .and_then(|c| c.get("minecraft:attribute_modifiers")),
            Some(&Tag::List(vec![without_slot]))
        );
        // A stack saved with a default elided still matches its reload.
        for stack in [&death, &attrs, &bare] {
            assert!(
                stack.matches_saved(&item_from_nbt(&item_to_nbt(stack)).unwrap()),
                "{stack:?}"
            );
        }
    }

    #[test]
    fn slot_list_omits_empty_stacks_and_refuses_bad_slots() {
        let slots = vec![
            Some(ItemStack::new("minecraft:stone", 2)),
            Some(ItemStack::new("minecraft:air", 1)),
            Some(ItemStack::new("minecraft:dirt", 0)),
            Some(ItemStack::new("air", 1)),
            Some(ItemStack::new("", 1)),
            Some(ItemStack::new("minecraft:", 1)),
            Some(ItemStack::new("Stone", 1)),
            None,
        ];
        let saved = encode_items(&slots);
        let Tag::List(entries) = &saved else {
            panic!("expected an item list");
        };
        assert_eq!(entries.len(), 1, "only the present stack is saved");
        // The Bedrock payload presence judge agrees slot for slot.
        for (item, count, present) in [
            ("minecraft:stone", 2, true),
            ("stone", 1, true),
            ("minecraft:air", 1, false),
            ("air", 1, false),
            ("minecraft:cave_air", 1, false),
            ("minecraft:void_air", 1, false),
            ("minecraft:dirt", 0, false),
            ("", 1, false),
            ("minecraft:", 1, false),
            ("Stone", 1, false),
        ] {
            assert_eq!(is_present_stack(item, count), present, "{item} x{count}");
        }
        let loaded = decode_items(Some(&saved), 8);
        assert_eq!(loaded[0].as_ref().map(|s| &*s.item), Some("minecraft:stone"));
        assert!(loaded[1..].iter().all(Option::is_none));

        // Missing/negative/out-of-range Slot and air entries neither land
        // on slot 0 nor erase the stack already placed there.
        let hostile = Tag::List(vec![
            Tag::compound([
                ("Slot", Tag::Byte(0)),
                ("id", string("minecraft:stone")),
                ("count", Tag::Int(2)),
            ]),
            Tag::compound([("id", string("minecraft:dirt"))]),
            Tag::compound([
                ("Slot", Tag::Byte(-1)),
                ("id", string("minecraft:dirt")),
            ]),
            Tag::compound([
                ("Slot", Tag::Int(256)),
                ("id", string("minecraft:dirt")),
            ]),
            Tag::compound([
                ("Slot", Tag::Byte(0)),
                ("id", string("minecraft:air")),
            ]),
            // A float/double `Slot` is corrupt: NaN must not become
            // slot 0, and a fraction must not truncate onto a slot.
            Tag::compound([
                ("Slot", Tag::Double(f64::NAN.to_bits())),
                ("id", string("minecraft:dirt")),
            ]),
            Tag::compound([
                ("Slot", Tag::Float((-0.9_f32).to_bits())),
                ("id", string("minecraft:dirt")),
            ]),
            Tag::compound([
                ("Slot", Tag::Float(1.9_f32.to_bits())),
                ("id", string("minecraft:dirt")),
            ]),
        ]);
        let loaded = decode_items(Some(&hostile), 4);
        assert_eq!(loaded[0].as_ref().map(|s| &*s.item), Some("minecraft:stone"));
        assert!(loaded[1..].iter().all(Option::is_none));
    }

    #[test]
    fn present_stack_and_namespacing_keep_every_spelling() {
        // Presence is judged on borrowed identifier parts: the air
        // spellings are absent in bare, empty-namespace and explicit
        // form alike, a foreign namespace's air is a real item, and
        // no invalid spelling slips through a naive `:` split.
        for (item, present) in [
            (":air", false),
            ("cave_air", false),
            (":cave_air", false),
            ("void_air", false),
            ("custom:air", true),
            ("custom:cave_air", true),
            (":stone", true),
            ("a:b:c", false),
            ("..:x", false),
            ("a/:x", false),
            (":", false),
            ("stone:", false),
        ] {
            assert_eq!(is_present_stack(item, 1), present, "{item}");
        }
        // An explicit namespace is already canonical when valid and
        // stays as given when invalid; only a missing or empty
        // namespace gains `minecraft:`.
        for (saved, canonical) in [
            ("stone", "minecraft:stone"),
            (":stone", "minecraft:stone"),
            ("#logs", "#minecraft:logs"),
            ("#:logs", "#minecraft:logs"),
            ("minecraft:stone", "minecraft:stone"),
            ("custom:stone", "custom:stone"),
            ("#minecraft:logs", "#minecraft:logs"),
            ("..:x", "..:x"),
            ("BAD NS:stone", "BAD NS:stone"),
            ("a:b:c", "a:b:c"),
            ("minecraft:", "minecraft:"),
            ("Stone", "Stone"),
            ("", ""),
            ("#", "#"),
            (":", ":"),
            ("#:", "#:"),
            ("..", "minecraft:.."),
            ("a/b", "minecraft:a/b"),
            ("#a/b", "#minecraft:a/b"),
            (":a/b", "minecraft:a/b"),
            ("air", "minecraft:air"),
        ] {
            let mut name: horizon_core::nbt::JavaString = saved.into();
            namespaced_identifier(&mut name);
            assert_eq!(name.to_string().unwrap(), canonical, "{saved}");
        }
        // An unpaired surrogate is no identifier and stays unit for
        // unit, never lossy-decoded into a namespaced spelling.
        let mut name = horizon_core::nbt::JavaString(vec![0xD800]);
        namespaced_identifier(&mut name);
        assert_eq!(name.0, vec![0xD800]);
    }

    #[test]
    fn bedrock_payload_slot_list_keeps_legacy_and_corrupt_slot_rules() {
        let mut slots = vec![None; 129];
        slots[1] = Some("stone");
        slots[128] = Some("past-signed-byte");
        let saved = encode_slot_list(
            &slots,
            |stack| Some(*stack),
            |stack, slot| (slot, stack),
        );
        assert_eq!(saved, vec![(1, "stone")]);

        // Absent Slot is the legacy disk fallback; a corrupt Slot is not,
        // and an undecodable duplicate does not erase the placed stack.
        let entries = [
            (Some(None), Some("legacy")),
            (None, Some("corrupt-slot")),
            (Some(Some(0)), None),
            (Some(Some(9)), Some("out-of-range")),
        ];
        let loaded = decode_slot_list(
            Some(&entries),
            2,
            true,
            |entry| entry.0,
            |entry| entry.1,
        );
        assert_eq!(loaded, vec![Some("legacy"), None]);
        let strict = decode_slot_list(
            Some(&entries),
            2,
            false,
            |entry| entry.0,
            |entry| entry.1,
        );
        assert_eq!(strict, vec![None, None]);

        // First decodable wins: a later duplicate neither overwrites nor
        // is decoded, but an undecodable first entry leaves the slot open.
        let dupes = [
            (Some(Some(0)), None),
            (Some(Some(0)), Some("first")),
            (Some(Some(0)), Some("second")),
            (Some(Some(1)), Some("kept")),
            (Some(Some(1)), Some("dropped")),
        ];
        let mut decoded = 0;
        let first = decode_slot_list_first(
            Some(&dupes),
            2,
            false,
            |entry| entry.0,
            |entry| {
                decoded += 1;
                entry.1
            },
        );
        assert_eq!(first, vec![Some("first"), Some("kept")]);
        assert_eq!(decoded, 3, "occupied-slot duplicates are not decoded");
    }

    #[test]
    fn first_wins_slot_list_stops_scanning_once_full() {
        // Once every slot holds its first decodable stack, later
        // duplicates cannot change the result: they are neither
        // judged nor decoded, however many a corrupt list carries.
        let mut entries = vec![
            (Some(Some(0)), Some("first")),
            (Some(Some(1)), Some("kept")),
        ];
        entries.extend(std::iter::repeat_n((Some(Some(0)), Some("dupe")), 1000));
        let mut judged = 0;
        let mut decoded = 0;
        let loaded = decode_slot_list_first(
            Some(&entries),
            2,
            false,
            |entry| {
                judged += 1;
                entry.0
            },
            |entry| {
                decoded += 1;
                entry.1
            },
        );
        assert_eq!(loaded, vec![Some("first"), Some("kept")]);
        assert_eq!(judged, 2, "entries past a full list are not judged");
        assert_eq!(decoded, 2, "entries past a full list are not decoded");

        // A zero-size list judges nothing either, while the
        // last-wins scan still reads to the end (a later duplicate
        // overwrites), so it must not stop at a full list.
        let mut judged = 0;
        let empty: Vec<Option<&str>> = decode_slot_list(
            Some(&entries),
            0,
            false,
            |entry| {
                judged += 1;
                entry.0
            },
            |entry| entry.1,
        );
        assert!(empty.is_empty());
        assert_eq!(judged, 0, "a zero-size list judges no entry");
        let last = decode_slot_list(
            Some(&entries),
            2,
            false,
            |entry| entry.0,
            |entry| entry.1,
        );
        assert_eq!(last, vec![Some("dupe"), Some("kept")]);
    }

    #[test]
    fn slot_list_encode_is_presized_and_stops_at_the_signed_byte() {
        // Pre-sized to the savable bound even when only the last
        // in-range slot is present (no growth reallocations), and
        // slots past 127 are never encoded.
        let mut sparse = vec![None; 128];
        sparse[127] = Some("last");
        let saved = encode_slot_list(&sparse, |stack| Some(*stack), |stack, slot| (slot, stack));
        assert_eq!(saved, vec![(127, "last")]);
        assert!(saved.capacity() >= 128, "capacity {}", saved.capacity());

        let full = vec![Some("x"); 200];
        let mut encoded = 0;
        let saved = encode_slot_list(
            &full,
            |stack| {
                encoded += 1;
                Some(*stack)
            },
            |stack, slot| (slot, stack),
        );
        assert_eq!(encoded, 128, "past-the-bound slots are not encoded");
        assert_eq!(saved.len(), 128);
        assert_eq!(saved.first(), Some(&(0, "x")));
        assert_eq!(saved.last(), Some(&(127, "x")));
    }

    #[test]
    fn slot_tag_spellings_are_judged_once_for_every_payload() {
        // Absent is the legacy fallback form; explicit integer tags of
        // every width name their slot, past the signed-byte save range
        // included (the list size, not the tag, bounds it on read).
        assert_eq!(slot_tag(None), Some(None));
        assert_eq!(explicit_slot_tag(None), None);
        for (tag, slot) in [
            (Tag::Byte(3), 3),
            (Tag::Short(300), 300),
            (Tag::Int(256), 256),
            (Tag::Long(1 << 40), 1 << 40),
        ] {
            assert_eq!(slot_tag(Some(&tag)), Some(Some(slot)), "{tag:?}");
            assert_eq!(explicit_slot_tag(Some(&tag)), Some(Some(slot)), "{tag:?}");
        }
        // Present but corrupt: negative integers name no slot, and a
        // float/double/string spelling is never truncated or coerced
        // onto one (NaN must not become slot 0).
        for tag in [
            Tag::Byte(-1),
            Tag::Int(-256),
            Tag::Float(1.9_f32.to_bits()),
            Tag::Double(f64::NAN.to_bits()),
            Tag::Double(2.0_f64.to_bits()),
            string("2"),
            Tag::List(vec![]),
        ] {
            assert_eq!(slot_tag(Some(&tag)), None, "{tag:?}");
            assert_eq!(explicit_slot_tag(Some(&tag)), None, "{tag:?}");
        }
    }

    #[test]
    fn runtime_counts_remain_independent_of_the_nbt_decode_range() {
        let stack = crate::items::ItemStack::new("minecraft:diamond_sword", 1000);
        assert_eq!(stack.count, 1000);
        assert_eq!(number(item_to_nbt(&stack).get("count")), Some(1000));
        // A count past the saved Int saturates, never wraps negative.
        let huge = crate::items::ItemStack::new("minecraft:stone", u32::MAX);
        assert_eq!(
            number(item_to_nbt(&huge).get("count")),
            Some(i64::from(i32::MAX))
        );
    }

    #[test]
    fn a_bare_id_saves_in_the_canonical_form_the_reader_produces() {
        let stack = ItemStack::new("stone", 2);
        let saved = item_to_nbt(&stack);
        assert_eq!(saved.get("id"), Some(&string("minecraft:stone")));
        assert_eq!(
            item_from_nbt(&saved).unwrap().item.as_ref(),
            "minecraft:stone"
        );
        let Tag::List(entries) = encode_items(&[Some(stack)]) else {
            panic!("expected an item list");
        };
        assert_eq!(entries[0].get("id"), Some(&string("minecraft:stone")));
        // An id the reader refuses stays verbatim on a direct save,
        // bare and empty-namespace air included: neither gains the
        // default namespace into the refused `minecraft:air`.
        for refused in ["minecraft:air", "air", ":air"] {
            assert_eq!(
                item_to_nbt(&ItemStack::new(refused, 1)).get("id"),
                Some(&string(refused)),
                "{refused}"
            );
        }
    }
}

#[cfg(test)]
mod h285_saved_adventure_tests {
    use super::*;
    use crate::{item_data::components_tag, items::ItemStack};
    fn parse(s: &str) -> Tag {
        horizon_core::nbt::parse_snbt(s).unwrap().0
    }
    fn item(key: &str, value: Tag) -> Tag {
        Tag::compound([
            ("id", string("minecraft:stone")),
            ("count", Tag::Int(3)),
            (
                "components",
                Tag::compound([
                    (key, value),
                    ("minecraft:custom_data", parse("{keep:17}")),
                    ("minecraft:repair_cost", Tag::Int(2)),
                ]),
            ),
        ])
    }
    #[derive(Clone, Copy)]
    enum Mode {
        Decoded,
        NoSource,
        Mutated,
    }
    fn check(mode: Mode, custom: bool) {
        for key in ["minecraft:can_break", "minecraft:can_place_on"] {
            let wanted = if custom {
                parse(r#"{predicates:{"minecraft:custom_data":{mark:7}}}"#)
            } else {
                parse(r#"{blocks:["minecraft:stone"]}"#)
            };
            let stale = if custom {
                parse(r#"{predicates:{"minecraft:custom_data":{mark:1}}}"#)
            } else {
                parse(r#"{blocks:["minecraft:dirt"]}"#)
            };
            let source = item(
                key,
                if matches!(mode, Mode::Mutated) {
                    stale.clone()
                } else {
                    wanted.clone()
                },
            );
            let mut stack = if matches!(mode, Mode::NoSource) {
                let mut s = ItemStack::new("minecraft:stone", 3);
                s.data_mut().repair_cost = 2;
                s.data_mut()
                    .set_other("minecraft:custom_data", Some(parse("{keep:17}")));
                s.data_mut().set_other(key, Some(wanted.clone()));
                s
            } else {
                item_from_nbt(&source).unwrap()
            };
            if matches!(mode, Mode::Mutated) {
                assert_eq!(stack.data().unwrap().other(key), Some(&stale));
                stack.data_mut().set_other(key, Some(wanted.clone()));
                assert_eq!(source.get("components").unwrap().get(key), Some(&stale));
            }
            assert_eq!((&*stack.item, stack.count), ("minecraft:stone", 3));
            assert_eq!(stack.data().unwrap().other(key), Some(&wanted));
            assert!(stack.data().unwrap().wire.patch().is_none());
            let live = components_tag(stack.damage, stack.data()).unwrap();
            let saved = item_to_nbt(&stack);
            let components = saved.get("components").unwrap();
            assert_eq!(saved.get("id"), Some(&string("minecraft:stone")));
            assert_eq!(saved.get("count"), Some(&Tag::Int(3)));
            assert_eq!(
                components.get("minecraft:custom_data"),
                Some(&parse("{keep:17}"))
            );
            assert_eq!(components.get("minecraft:repair_cost"), Some(&Tag::Int(2)));
            assert_eq!(components_tag(stack.damage, stack.data()), Some(live));
            assert_eq!(stack.data().unwrap().other(key), Some(&wanted));
            let canonical = if custom {
                parse(r#"{predicates:{"minecraft:custom_data":"{mark:7}"}}"#)
            } else {
                parse(r#"{blocks:"minecraft:stone"}"#)
            };
            assert_eq!(
                components.get(key),
                Some(&canonical),
                "actual saved codec must canonicalize the two admitted forms"
            );
            assert!(stack.matches_saved(&item_from_nbt(&saved).unwrap()));
        }
    }
    #[test]
    fn decoded_singleton() {
        check(Mode::Decoded, false)
    }
    #[test]
    fn no_source_singleton() {
        check(Mode::NoSource, false)
    }
    #[test]
    fn mutated_singleton_ignores_stale_source() {
        check(Mode::Mutated, false)
    }
    #[test]
    fn decoded_custom_data() {
        check(Mode::Decoded, true)
    }
    #[test]
    fn no_source_custom_data() {
        check(Mode::NoSource, true)
    }
    #[test]
    fn mutated_custom_data_ignores_stale_source() {
        check(Mode::Mutated, true)
    }
    #[test]
    fn canonical_and_unrelated_forms_keep_their_types_and_order() {
        for key in ["minecraft:can_break", "minecraft:can_place_on"] {
            for value in [
                r#"{blocks:"minecraft:stone"}"#,
                r#"{blocks:["minecraft:stone","minecraft:dirt"]}"#,
                r#"[{blocks:"minecraft:stone"},{blocks:"minecraft:dirt"}]"#,
                r#"{predicates:{"minecraft:custom_data":"{mark:7}"}}"#,
                r#"{components:{"minecraft:custom_data":{mark:7}}}"#,
                r#"{state:{axis:"y"}}"#,
                "{}",
            ] {
                let wanted = parse(value);
                let stack = item_from_nbt(&item(key, wanted.clone())).unwrap();
                assert_eq!(
                    item_to_nbt(&stack).get("components").unwrap().get(key),
                    Some(&wanted)
                );
            }
        }
        assert!(
            item_to_nbt(&ItemStack::new("minecraft:stone", 3))
                .get("components")
                .is_none()
        );
    }
    // Added after the frozen old proof: both saved wrappers and repeat safety.
    #[test]
    fn both_saved_wrappers_are_idempotent_without_mutating_the_model() {
        let items = crate::items::Items::for_tests(Default::default());
        for key in ["minecraft:can_break", "minecraft:can_place_on"] {
            for (wanted, stale, expected) in [
                (
                    r#"{blocks:["minecraft:stone"]}"#,
                    r#"{blocks:["minecraft:dirt"]}"#,
                    r#"{blocks:"minecraft:stone"}"#,
                ),
                (
                    r#"{predicates:{"minecraft:custom_data":{mark:7}}}"#,
                    r#"{predicates:{"minecraft:custom_data":{mark:1}}}"#,
                    r#"{predicates:{"minecraft:custom_data":"{mark:7}"}}"#,
                ),
            ] {
                for mode in [Mode::Decoded, Mode::NoSource, Mode::Mutated] {
                    let source = item(
                        key,
                        parse(if matches!(mode, Mode::Mutated) {
                            stale
                        } else {
                            wanted
                        }),
                    );
                    let mut stack = if matches!(mode, Mode::NoSource) {
                        let mut s = ItemStack::new("minecraft:stone", 3);
                        s.data_mut().repair_cost = 2;
                        s.data_mut()
                            .set_other("minecraft:custom_data", Some(parse("{keep:17}")));
                        s.data_mut().set_other(key, Some(parse(wanted)));
                        s
                    } else {
                        item_from_nbt(&source).unwrap()
                    };
                    if matches!(mode, Mode::Mutated) {
                        stack.data_mut().set_other(key, Some(parse(wanted)));
                        assert_eq!(
                            source.get("components").unwrap().get(key),
                            Some(&parse(stale))
                        );
                    }
                    let before = stack.clone();
                    let live = components_tag(stack.damage, stack.data());
                    let a = item_to_nbt(&stack);
                    let b = item_to_nbt_with_items(&stack, &items);
                    assert_eq!(a, b);
                    assert_eq!(
                        a.get("components").unwrap().get(key),
                        Some(&parse(expected))
                    );
                    assert_eq!(item_to_nbt(&stack), a);
                    assert_eq!(item_to_nbt_with_items(&stack, &items), b);
                    let back = item_from_nbt(&a).unwrap();
                    assert_eq!(item_to_nbt(&back), a);
                    assert_eq!(item_to_nbt_with_items(&back, &items), a);
                    assert_eq!(stack, before);
                    assert_eq!(components_tag(stack.damage, stack.data()), live);
                    assert_eq!(stack.data().unwrap().other(key), Some(&parse(wanted)));
                    assert_eq!(a.get("id"), Some(&string("minecraft:stone")));
                    assert_eq!(a.get("count"), Some(&Tag::Int(3)));
                    assert_eq!(
                        a.get("components").unwrap().get("minecraft:custom_data"),
                        Some(&parse("{keep:17}"))
                    );
                }
            }
        }
    }
    #[test]
    fn tag_reference_unmeasured_and_exact_forms_keep_the_prior_path() {
        for key in ["minecraft:can_break", "minecraft:can_place_on"] {
            for value in [
                r##"{blocks:"#minecraft:logs"}"##,
                r##"{blocks:["#minecraft:logs"]}"##,
                r#"{blocks:[]}"#,
                r#"{blocks:[""]}"#,
                r#"{blocks:["minecraft:"]}"#,
                r#"{blocks:7}"#,
                r#"{blocks:[7]}"#,
                r#"{nbt:"{mark:7}"}"#,
                r#"{components:{"minecraft:custom_data":{mark:7}}}"#,
            ] {
                let value = parse(value);
                let stack = item_from_nbt(&item(key, value.clone())).unwrap();
                assert_eq!(
                    item_to_nbt(&stack).get("components").unwrap().get(key),
                    Some(&value)
                );
            }
        }
        let value =
            parse(r#"{blocks:["minecraft:stone"],predicates:{"minecraft:custom_data":{mark:7}}}"#);
        let mut stack = ItemStack::new("minecraft:stone", 3);
        stack
            .data_mut()
            .set_other("minecraft:custom_data", Some(value.clone()));
        stack
            .data_mut()
            .set_other("!minecraft:can_break", Some(parse("{}")));
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:custom_data"),
            Some(&value)
        );
        assert_eq!(
            saved.get("components").unwrap().get("!minecraft:can_break"),
            Some(&parse("{}"))
        );
    }
    #[test]
    fn direct_encoder_is_outside_the_projection_but_nested_saves_canonicalize() {
        let raw =
            parse(r#"{blocks:["minecraft:stone"],predicates:{"minecraft:custom_data":{mark:7}}}"#);
        let canonical =
            parse(r#"{blocks:"minecraft:stone",predicates:{"minecraft:custom_data":"{mark:7}"}}"#);
        // Bare nested id plus a bare attribute name: both save namespaced,
        // exactly as the top-level stack's own save does.
        let mut inner = ItemStack::new("stone", 3);
        inner
            .data_mut()
            .set_other("minecraft:can_break", Some(raw.clone()));
        inner.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(parse(
                r#"[{type:"attack_damage",id:"base_attack_damage",amount:20.0d,operation:"add_value",slot:"mainhand"}]"#,
            )),
        );
        // The direct/live encoders keep the retained form; only the saved
        // ItemStack codec projection canonicalizes.
        assert_eq!(
            crate::item_data::encode_components(&inner)
                .unwrap()
                .get("minecraft:can_break"),
            Some(&raw)
        );
        assert_eq!(
            components_tag(inner.damage, inner.data())
                .unwrap()
                .get("minecraft:can_break"),
            Some(&raw)
        );
        let check_nested = |item: &Tag| {
            assert_eq!(item.get("id"), Some(&string("minecraft:stone")));
            let components = item.get("components").unwrap();
            assert_eq!(components.get("minecraft:can_break"), Some(&canonical));
            assert_eq!(
                components
                    .get("minecraft:attribute_modifiers")
                    .and_then(|m| match m {
                        Tag::List(entries) => entries.first().cloned(),
                        _ => None,
                    })
                    .and_then(|entry| entry.get("type").cloned()),
                Some(string("minecraft:attack_damage"))
            );
        };
        let mut outer = ItemStack::new("minecraft:shulker_box", 1);
        outer.data_mut().container.push((0, inner.clone()));
        let saved = item_to_nbt(&outer);
        let Some(Tag::List(slots)) = saved.get("components").unwrap().get("minecraft:container")
        else {
            panic!("container")
        };
        check_nested(slots[0].get("item").unwrap());
        assert!(outer.matches_saved(&item_from_nbt(&saved).unwrap()));
        // The live stack keeps what it was given.
        assert_eq!(
            outer.data().unwrap().container[0].1.item.as_ref(),
            "stone"
        );

        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents.push(inner.clone());
        let saved = item_to_nbt(&bundle);
        let Some(Tag::List(items)) =
            saved.get("components").unwrap().get("minecraft:bundle_contents")
        else {
            panic!("bundle_contents")
        };
        check_nested(&items[0]);

        let mut crossbow = ItemStack::new("minecraft:crossbow", 1);
        crossbow.data_mut().charged.push(inner.clone());
        let saved = item_to_nbt(&crossbow);
        let Some(Tag::List(items)) = saved
            .get("components")
            .unwrap()
            .get("minecraft:charged_projectiles")
        else {
            panic!("charged_projectiles")
        };
        check_nested(&items[0]);

        let mut pot = ItemStack::new("minecraft:decorated_pot", 1);
        pot.data_mut().pot_decorations =
            Some(Box::new([Some(inner.clone()), None, None, None]));
        let saved = item_to_nbt(&pot);
        check_nested(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:pot_decorations")
                .unwrap()
                .get("back")
                .unwrap(),
        );

        // `use_remainder` is one retained ItemStackTemplate, not a typed
        // nest: its bare id and bare component keys canonicalize on save
        // exactly like the typed nests above, and the live template the
        // stack holds is untouched.
        let mut stew = ItemStack::new("minecraft:mushroom_stew", 1);
        let remainder = Tag::compound([
            ("id", string("stone")),
            ("count", Tag::Int(3)),
            (
                "components",
                Tag::compound([
                    ("minecraft:can_break", raw.clone()),
                    (
                        "minecraft:attribute_modifiers",
                        parse(
                            r#"[{type:"attack_damage",id:"base_attack_damage",amount:20.0d,operation:"add_value",slot:"mainhand"}]"#,
                        ),
                    ),
                ]),
            ),
        ]);
        stew.data_mut()
            .set_other("minecraft:use_remainder", Some(remainder.clone()));
        let saved = item_to_nbt(&stew);
        check_nested(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:use_remainder")
                .unwrap(),
        );
        assert_eq!(
            stew.data().unwrap().other("minecraft:use_remainder"),
            Some(&remainder)
        );
        assert!(stew.matches_saved(&item_from_nbt(&saved).unwrap()));

        // The crafting remainder is the same retained template: its
        // bare id and bare component keys canonicalize on save too,
        // and the live template is untouched.
        let mut milk = ItemStack::new("minecraft:milk_bucket", 1);
        milk.data_mut()
            .set_other("minecraft:crafting_remainder", Some(remainder.clone()));
        let saved = item_to_nbt(&milk);
        check_nested(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:crafting_remainder")
                .unwrap(),
        );
        assert_eq!(
            milk.data().unwrap().other("minecraft:crafting_remainder"),
            Some(&remainder)
        );
        assert!(milk.matches_saved(&item_from_nbt(&saved).unwrap()));

        // A remainder retained in the bare-id string form (the form
        // `decode_template` namespaces on read) saves namespaced,
        // not verbatim, for both remainder components.
        for key in ["minecraft:use_remainder", "minecraft:crafting_remainder"] {
            let mut bare = ItemStack::new("minecraft:mushroom_stew", 1);
            bare.data_mut().set_other(key, Some(string("stone")));
            let saved = item_to_nbt(&bare);
            assert_eq!(
                saved.get("components").unwrap().get(key),
                Some(&string("minecraft:stone")),
                "{key}"
            );
            assert_eq!(
                bare.data().unwrap().other(key),
                Some(&string("stone")),
                "{key}: live template untouched"
            );
            assert!(bare.matches_saved(&item_from_nbt(&saved).unwrap()), "{key}");
        }
    }
    /// `Attribute.CODEC` and `Identifier.CODEC` save a bare name as
    /// `minecraft:`'s: vanilla's `/item replace` of `type:"attack_damage"`
    /// saves `type:"minecraft:attack_damage"` (checked against the 26.3 server
    /// by `test_builtin_component_delivery_parity`, #14641).
    #[test]
    fn a_bare_attribute_and_modifier_name_save_namespaced() {
        let entry = |attribute: &str, id: &str| {
            parse(&format!(
                r#"{{type:"{attribute}",id:"{id}",amount:20.0d,operation:"add_value",slot:"mainhand"}}"#
            ))
        };
        let mut stack = ItemStack::new("minecraft:iron_pickaxe", 1);
        stack.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(Tag::List(vec![
                entry("attack_damage", "base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ])),
        );
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:attribute_modifiers"),
            Some(&Tag::List(vec![
                entry("minecraft:attack_damage", "minecraft:base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ]))
        );
        assert!(stack.matches_saved(&item_from_nbt(&saved).unwrap()));
        // The live stack keeps what it was given: only the save is canonical.
        assert_eq!(
            stack.data().unwrap().other("minecraft:attribute_modifiers"),
            Some(&Tag::List(vec![
                entry("attack_damage", "base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ]))
        );
    }

    #[test]
    fn attribute_name_spellings_keep_their_judgement() {
        // The one-pass colon/ASCII judgement behind the save above:
        // a bare non-ASCII name still takes the textual prefix
        // through the decode path, while a colon anywhere (before
        // or after a non-ASCII unit), a leading `#`, an empty name
        // and an unpaired surrogate all stay exactly as given.
        let entry = |attribute: Tag, id: Tag| {
            Tag::compound([("type", attribute), ("id", id)])
        };
        let surrogate = || Tag::String(horizon_core::nbt::JavaString(vec![0xD800]));
        let given = Tag::List(vec![
            entry(string("caf\u{e9}"), string("mod:\u{e9}")),
            entry(string("#tag"), string("")),
            entry(surrogate(), string("\u{e9}:x")),
        ]);
        let mut stack = ItemStack::new("minecraft:iron_pickaxe", 1);
        stack
            .data_mut()
            .set_other("minecraft:attribute_modifiers", Some(given));
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:attribute_modifiers"),
            Some(&Tag::List(vec![
                entry(string("minecraft:caf\u{e9}"), string("mod:\u{e9}")),
                entry(string("#tag"), string("")),
                entry(surrogate(), string("\u{e9}:x")),
            ]))
        );
    }

    /// The compound saved shape (`{modifiers:[...]}`) canonicalizes bare
    /// attribute/modifier names exactly like the retained bare list; a
    /// non-list `modifiers` or a missing one is left as given.
    #[test]
    fn compound_attribute_modifiers_save_namespaced_like_the_bare_list() {
        let entry = |attribute: &str, id: &str| {
            parse(&format!(
                r#"{{type:"{attribute}",id:"{id}",amount:20.0d,operation:"add_value",slot:"mainhand"}}"#
            ))
        };
        let compound = |entries: Tag| Tag::compound([("modifiers", entries)]);
        let mut stack = ItemStack::new("minecraft:iron_pickaxe", 1);
        stack.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(compound(Tag::List(vec![
                entry("attack_damage", "base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ]))),
        );
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved
                .get("components")
                .unwrap()
                .get("minecraft:attribute_modifiers"),
            Some(&compound(Tag::List(vec![
                entry("minecraft:attack_damage", "minecraft:base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ])))
        );
        assert!(stack.matches_saved(&item_from_nbt(&saved).unwrap()));
        // Only the save is canonical; the live stack keeps what it was given.
        assert_eq!(
            stack.data().unwrap().other("minecraft:attribute_modifiers"),
            Some(&compound(Tag::List(vec![
                entry("attack_damage", "base_attack_damage"),
                entry("minecraft:armor", "mod:x"),
            ])))
        );
        for untouched in [
            compound(entry("attack_damage", "base_attack_damage")),
            Tag::compound([("show_in_tooltip", Tag::Byte(0))]),
            // An empty path is no identifier: never saved as `minecraft:`.
            Tag::List(vec![entry("", ":")]),
            compound(Tag::List(vec![entry("minecraft:", "")])),
        ] {
            let mut stack = ItemStack::new("minecraft:iron_pickaxe", 1);
            stack
                .data_mut()
                .set_other("minecraft:attribute_modifiers", Some(untouched.clone()));
            assert_eq!(
                item_to_nbt(&stack)
                    .get("components")
                    .unwrap()
                    .get("minecraft:attribute_modifiers"),
                Some(&untouched)
            );
        }
    }

    /// `HolderSet`/`TagKey` save identifiers namespaced: a bare block or
    /// tag name in `can_break`/`can_place_on` saves as `minecraft:`'s,
    /// in the string, singleton-list and multi-list forms alike, while
    /// invalid/empty names and an already-namespaced name stay as given.
    #[test]
    fn bare_block_predicate_names_save_namespaced() {
        for key in ["minecraft:can_break", "minecraft:can_place_on"] {
            for (given, saved) in [
                (r#"{blocks:"stone"}"#, r#"{blocks:"minecraft:stone"}"#),
                (r#"{blocks:["stone"]}"#, r#"{blocks:"minecraft:stone"}"#),
                (
                    r#"{blocks:["stone","mod:ore"]}"#,
                    r#"{blocks:["minecraft:stone","mod:ore"]}"#,
                ),
                (r##"{blocks:"#logs"}"##, r##"{blocks:"#minecraft:logs"}"##),
                (
                    r##"{blocks:["#logs"]}"##,
                    r##"{blocks:"#minecraft:logs"}"##,
                ),
                (
                    r##"{blocks:["#minecraft:logs"]}"##,
                    r##"{blocks:"#minecraft:logs"}"##,
                ),
                (r##"{blocks:["#minecraft:"]}"##, r##"{blocks:["#minecraft:"]}"##),
                (
                    r##"{blocks:["#logs","stone"]}"##,
                    r##"{blocks:["#minecraft:logs","minecraft:stone"]}"##,
                ),
                (r#"{blocks:"minecraft:stone"}"#, r#"{blocks:"minecraft:stone"}"#),
                (r#"{blocks:""}"#, r#"{blocks:""}"#),
                (r#"{blocks:["minecraft:"]}"#, r#"{blocks:["minecraft:"]}"#),
            ] {
                let stack = item_from_nbt(&item(key, parse(given))).unwrap();
                let saved_tag = item_to_nbt(&stack);
                assert_eq!(
                    saved_tag.get("components").unwrap().get(key),
                    Some(&parse(saved)),
                    "{key} {given}"
                );
                assert!(stack.matches_saved(&item_from_nbt(&saved_tag).unwrap()));
            }
        }
    }

    /// Enchantment keys are holders: a bare key saves namespaced, exactly
    /// as the reader produces it, in both enchantment components and in a
    /// nested stack; namespaced/custom keys keep their form and a key that
    /// is no identifier is left as given.
    #[test]
    fn bare_enchantment_keys_save_namespaced() {
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().enchantments = vec![
            ("sharpness".into(), 5),
            ("minecraft:looting".into(), 3),
            ("mod:hex".into(), 1),
            ("minecraft:".into(), 2),
        ];
        stack.data_mut().stored_enchantments = vec![("mending".into(), 1)];
        let saved = item_to_nbt(&stack);
        let components = saved.get("components").unwrap();
        assert_eq!(
            components.get("minecraft:enchantments"),
            Some(&parse(
                r#"{"minecraft:sharpness":5,"minecraft:looting":3,"mod:hex":1,"minecraft:":2}"#
            ))
        );
        assert_eq!(
            components.get("minecraft:stored_enchantments"),
            Some(&parse(r#"{"minecraft:mending":1}"#))
        );
        // Only the save is canonical; the live stack keeps its keys, and a
        // reload re-saves to the same form.
        assert_eq!(&*stack.data().unwrap().enchantments[0].0, "sharpness");
        let back = item_from_nbt(&saved).unwrap();
        assert_eq!(item_to_nbt(&back), saved);
        assert!(stack.matches_saved(&back));

        // Nested stacks save through the same codec, so their keys too.
        let mut outer = ItemStack::new("minecraft:shulker_box", 1);
        outer.data_mut().container.push((0, stack));
        let saved = item_to_nbt(&outer);
        let Some(Tag::List(slots)) = saved.get("components").unwrap().get("minecraft:container")
        else {
            panic!("container")
        };
        assert_eq!(
            slots[0]
                .get("item")
                .unwrap()
                .get("components")
                .unwrap()
                .get("minecraft:enchantments"),
            Some(&parse(
                r#"{"minecraft:sharpness":5,"minecraft:looting":3,"mod:hex":1,"minecraft:":2}"#
            ))
        );
    }

    /// The pre-1.21.5 wrapped enchantment form (`{levels: {...}}`)
    /// canonicalizes the inner keys, never the wrapper's own: renaming
    /// `levels` to `minecraft:levels` made the reader drop the whole
    /// map. Sibling wrapper keys stay, and a non-compound `levels`
    /// entry is a bare enchantment of that name.
    #[test]
    fn wrapped_enchantment_levels_save_namespaced_inside_the_wrapper() {
        for (key, wrapped, saved) in [
            (
                "minecraft:enchantments",
                r#"{levels:{sharpness:5,"mod:hex":1},show_in_tooltip:0b}"#,
                r#"{levels:{"minecraft:sharpness":5,"mod:hex":1},show_in_tooltip:0b}"#,
            ),
            (
                "minecraft:stored_enchantments",
                r#"{levels:{mending:1}}"#,
                r#"{levels:{"minecraft:mending":1}}"#,
            ),
            (
                "minecraft:enchantments",
                r#"{levels:5}"#,
                r#"{"minecraft:levels":5}"#,
            ),
        ] {
            let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
            stack.data_mut().set_other(key, Some(parse(wrapped)));
            let saved_tag = item_to_nbt(&stack);
            assert_eq!(
                saved_tag.get("components").unwrap().get(key),
                Some(&parse(saved)),
                "{key} {wrapped}"
            );
            // The live stack keeps its retained form.
            assert_eq!(stack.data().unwrap().other(key), Some(&parse(wrapped)));
        }
        // The wrapped save still reads back as its enchantments.
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().set_other(
            "minecraft:enchantments",
            Some(parse(r#"{levels:{sharpness:5}}"#)),
        );
        let back = item_from_nbt(&item_to_nbt(&stack)).unwrap();
        assert_eq!(back.enchantments().len(), 1);
        assert_eq!(&*back.enchantments()[0].0, "minecraft:sharpness");
        assert_eq!(back.enchantments()[0].1, 5);
    }

    #[test]
    fn persistent_nbt_refuses_non_compound_components_bad_counts_and_bad_consume_effects() {
        // Non-compound components are refused.
        let bad_components = Tag::compound([
            ("id", string("minecraft:stone")),
            ("components", Tag::List(vec![])),
        ]);
        assert!(item_from_persistent_nbt(&bad_components).is_none());
        let int_components = Tag::compound([
            ("id", string("minecraft:stone")),
            ("components", Tag::Int(3)),
        ]);
        assert!(item_from_persistent_nbt(&int_components).is_none());

        // Float count truncates via Number.intValue; out-of-range or non-numeric counts fail.
        let float_count = Tag::compound([
            ("id", string("minecraft:stone")),
            ("count", Tag::Float(3.9_f32.to_bits())),
            ("extra_key", Tag::Int(7)),
        ]);
        let decoded = item_from_persistent_nbt(&float_count).unwrap();
        assert_eq!(decoded.count, 3);
        assert!(item_to_nbt(&decoded).get("extra_key").is_none());

        for bad_count in [
            Tag::Int(0),
            Tag::Int(100),
            Tag::Int(-1),
            Tag::Float(0.5_f32.to_bits()),
            string("2"),
        ] {
            let tag = Tag::compound([("id", string("minecraft:stone")), ("count", bad_count)]);
            assert!(item_from_persistent_nbt(&tag).is_none());
        }

        // Refused consume effect in minecraft:consumable fails decoding.
        let bad_consumable = Tag::compound([
            ("id", string("minecraft:apple")),
            (
                "components",
                Tag::compound([(
                    "minecraft:consumable",
                    Tag::compound([(
                        "on_consume_effects",
                        Tag::List(vec![Tag::compound([("type", Tag::Int(1))])]),
                    )]),
                )]),
            ),
        ]);
        assert!(item_from_persistent_nbt(&bad_consumable).is_none());
    }

    /// Retained identifier/holder-set components save namespaced like
    /// `can_break` blocks do: bare ids and `#tag`s gain `minecraft:`, a
    /// singleton holder set saves as its string, custom namespaces and
    /// non-identifier values stay as given, and the live stack is
    /// untouched (only the saved codec projection canonicalizes).
    #[test]
    fn bare_identifier_components_save_namespaced() {
        for (key, given, saved) in [
            ("minecraft:item_model", r##""stone""##, r##""minecraft:stone""##),
            ("minecraft:tooltip_style", r##""fancy""##, r##""minecraft:fancy""##),
            (
                "minecraft:instrument",
                r##""ponder_goat_horn""##,
                r##""minecraft:ponder_goat_horn""##,
            ),
            // An inline instrument's `sound_event` namespaces in
            // both SoundEvent forms; its other fields stay.
            (
                "minecraft:instrument",
                r##"{sound_event:"item.goat_horn.sound.0",use_duration:7.0f,range:256.0f}"##,
                r##"{sound_event:"minecraft:item.goat_horn.sound.0",use_duration:7.0f,range:256.0f}"##,
            ),
            (
                "minecraft:instrument",
                r##"{sound_event:{sound_id:"item.goat_horn.sound.1",range:16.0f},use_duration:7.0f,range:256.0f}"##,
                r##"{sound_event:{sound_id:"minecraft:item.goat_horn.sound.1",range:16.0f},use_duration:7.0f,range:256.0f}"##,
            ),
            (
                "minecraft:provides_banner_patterns",
                r##""#pattern_item/flower""##,
                r##""#minecraft:pattern_item/flower""##,
            ),
            (
                "minecraft:tool",
                r##"{rules:[{blocks:["stone"],speed:8.0f},{blocks:"#logs"},{blocks:["mod:ore","dirt"]}]}"##,
                r##"{rules:[{blocks:"minecraft:stone",speed:8.0f},{blocks:"#minecraft:logs"},{blocks:["mod:ore","minecraft:dirt"]}]}"##,
            ),
            (
                "minecraft:repairable",
                r##"{items:["iron_ingot"]}"##,
                r##"{items:"minecraft:iron_ingot"}"##,
            ),
            (
                "minecraft:damage_resistant",
                r##"{types:"#is_fire"}"##,
                r##"{types:"#minecraft:is_fire"}"##,
            ),
            (
                "minecraft:mob_visibility",
                r##"{targeting_entity_types:["zombie"],visibility:0.5f}"##,
                r##"{targeting_entity_types:"minecraft:zombie",visibility:0.5f}"##,
            ),
            (
                "minecraft:mob_visibility",
                r##"{targeting_entity_types:"#undead",visibility:0.5f}"##,
                r##"{targeting_entity_types:"#minecraft:undead",visibility:0.5f}"##,
            ),
            (
                "minecraft:lock",
                r##"{items:["tripwire_hook"],count:1,components:{tool:{rules:[{blocks:["stone"]}]},custom_name:"Key"}}"##,
                r##"{items:"minecraft:tripwire_hook",count:1,components:{"minecraft:tool":{rules:[{blocks:"minecraft:stone"}]},"minecraft:custom_name":"Key"}}"##,
            ),
            // A lock nested in a lock's exact-match components
            // canonicalizes through the same map, tag form included.
            (
                "minecraft:lock",
                r##"{components:{lock:{items:"#keys"}}}"##,
                r##"{components:{"minecraft:lock":{items:"#minecraft:keys"}}}"##,
            ),
            (
                "minecraft:equippable",
                r##"{slot:"head",asset_id:"iron",equip_sound:"item.armor.equip_iron",camera_overlay:"misc/pumpkinblur",shearing_sound:"item.shears.snip",allowed_entities:["zombie"]}"##,
                r##"{slot:"head",asset_id:"minecraft:iron",equip_sound:"minecraft:item.armor.equip_iron",camera_overlay:"minecraft:misc/pumpkinblur",shearing_sound:"minecraft:item.shears.snip",allowed_entities:"minecraft:zombie"}"##,
            ),
            (
                "minecraft:note_block_sound",
                r##""block.note_block.harp""##,
                r##""minecraft:block.note_block.harp""##,
            ),
            (
                "minecraft:damage_type",
                r##""generic_kill""##,
                r##""minecraft:generic_kill""##,
            ),
            (
                "minecraft:break_sound",
                r##""entity.item.break""##,
                r##""minecraft:entity.item.break""##,
            ),
            (
                "minecraft:provides_pottery_pattern",
                r##""flow_pottery_sherd""##,
                r##""minecraft:flow_pottery_sherd""##,
            ),
            (
                "minecraft:provides_trim_material",
                r##""iron""##,
                r##""minecraft:iron""##,
            ),
            (
                "minecraft:blocks_attacks",
                r##"{bypassed_by:["#bypasses_shield"],block_sound:"item.shield.block",disabled_sound:"item.shield.break",damage_reductions:[{type:["is_projectile"],base:0.0f,factor:1.0f}]}"##,
                r##"{bypassed_by:"#minecraft:bypasses_shield",block_sound:"minecraft:item.shield.block",disabled_sound:"minecraft:item.shield.break",damage_reductions:[{type:"minecraft:is_projectile",base:0.0f,factor:1.0f}]}"##,
            ),
            (
                "minecraft:kinetic_weapon",
                r##"{delay_ticks:10,sound:"item.spear.use",hit_sound:{sound_id:"item.spear.hit",range:16.0f}}"##,
                r##"{delay_ticks:10,sound:"minecraft:item.spear.use",hit_sound:{sound_id:"minecraft:item.spear.hit",range:16.0f}}"##,
            ),
            (
                "minecraft:piercing_weapon",
                r##"{sound:"item.spear.attack",hit_sound:"item.spear.hit"}"##,
                r##"{sound:"minecraft:item.spear.attack",hit_sound:"minecraft:item.spear.hit"}"##,
            ),
            (
                "minecraft:container_loot",
                r##"{loot_table:"chests/simple_dungeon",seed:7L}"##,
                r##"{loot_table:"minecraft:chests/simple_dungeon",seed:7L}"##,
            ),
            (
                "minecraft:tooltip_display",
                r##"{hidden_components:["enchantments"]}"##,
                r##"{hidden_components:["minecraft:enchantments"]}"##,
            ),
            (
                "minecraft:recipes",
                r##"["stone"]"##,
                r##"["minecraft:stone"]"##,
            ),
            (
                "minecraft:debug_stick_state",
                r##"{stone:"facing"}"##,
                r##"{"minecraft:stone":"facing"}"##,
            ),
            (
                "minecraft:death_protection",
                r##"{death_effects:[{type:"apply_effects",effects:[{id:"speed",duration:100}]},{type:"remove_effects",effects:["poison"]},{type:"play_sound",sound:"entity.player.burp"}]}"##,
                r##"{death_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:speed",duration:100}]},{type:"minecraft:remove_effects",effects:"minecraft:poison"},{type:"minecraft:play_sound",sound:"minecraft:entity.player.burp"}]}"##,
            ),
            (
                "minecraft:consumable",
                r##"{sound:"entity.generic.eat",on_consume_effects:[{type:"apply_effects",effects:[{id:"speed",duration:100}]},{type:"remove_effects",effects:["poison"]},{type:"play_sound",sound:{sound_id:"entity.player.burp"}}]}"##,
                r##"{sound:"minecraft:entity.generic.eat",on_consume_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:speed",duration:100}]},{type:"minecraft:remove_effects",effects:"minecraft:poison"},{type:"minecraft:play_sound",sound:{sound_id:"minecraft:entity.player.burp"}}]}"##,
            ),
            (
                "minecraft:jukebox_playable",
                r##"{song:"cat"}"##,
                r##"{song:"minecraft:cat"}"##,
            ),
            // An inline song's `sound_event` namespaces in both
            // SoundEvent forms; its other fields stay.
            (
                "minecraft:jukebox_playable",
                r##"{song:{sound_event:"music_disc.cat",description:"Cat",length_in_seconds:185.0f},show_in_tooltip:1b}"##,
                r##"{song:{sound_event:"minecraft:music_disc.cat",description:"Cat",length_in_seconds:185.0f},show_in_tooltip:1b}"##,
            ),
            (
                "minecraft:jukebox_playable",
                r##"{song:{sound_event:{sound_id:"music_disc.dog",range:16.0f},description:"Dog",length_in_seconds:120.0f}}"##,
                r##"{song:{sound_event:{sound_id:"minecraft:music_disc.dog",range:16.0f},description:"Dog",length_in_seconds:120.0f}}"##,
            ),
            (
                "minecraft:lodestone_tracker",
                r##"{target:{pos:[1,2,3],dimension:"the_nether"},tracked:1b}"##,
                r##"{target:{pos:[1,2,3],dimension:"minecraft:the_nether"},tracked:1b}"##,
            ),
            (
                "minecraft:map_decorations",
                r##"{home:{type:"red_x",x:1.0d,z:2.0d,rotation:0.0d}}"##,
                r##"{home:{type:"minecraft:red_x",x:1.0d,z:2.0d,rotation:0.0d}}"##,
            ),
            (
                "minecraft:entity_data",
                r##"{id:"zombie",Health:20.0f}"##,
                r##"{id:"minecraft:zombie",Health:20.0f}"##,
            ),
            (
                "minecraft:block_entity_data",
                r##"{id:"chest",x:1}"##,
                r##"{id:"minecraft:chest",x:1}"##,
            ),
            (
                "minecraft:use_cooldown",
                r##"{seconds:1.0f,cooldown_group:"pearls"}"##,
                r##"{seconds:1.0f,cooldown_group:"minecraft:pearls"}"##,
            ),
            (
                "minecraft:use_cooldown",
                r##"{seconds:1.0f,cooldown_group:":pearls"}"##,
                r##"{seconds:1.0f,cooldown_group:"minecraft:pearls"}"##,
            ),
            ("minecraft:cat/variant", r##""tabby""##, r##""minecraft:tabby""##),
            (
                "minecraft:wolf/sound_variant",
                r##""classic""##,
                r##""minecraft:classic""##,
            ),
            (
                "minecraft:villager/variant",
                r##""plains""##,
                r##""minecraft:plains""##,
            ),
            (
                "minecraft:painting/variant",
                r##""kebab""##,
                r##""minecraft:kebab""##,
            ),
            // An inline painting variant's `asset_id` is itself an
            // identifier and namespaces like the string form (bare
            // and empty-namespace alike); an invalid or `#` spelling
            // is no plain identifier and stays, as does an enum
            // variant name.
            (
                "minecraft:painting/variant",
                r##"{asset_id:"custom",width:1,height:1}"##,
                r##"{asset_id:"minecraft:custom",width:1,height:1}"##,
            ),
            (
                "minecraft:painting/variant",
                r##"{asset_id:":custom",width:2,height:1,title:"Custom"}"##,
                r##"{asset_id:"minecraft:custom",width:2,height:1,title:"Custom"}"##,
            ),
            (
                "minecraft:painting/variant",
                r##"{asset_id:"minecraft:",width:1,height:1}"##,
                r##"{asset_id:"minecraft:",width:1,height:1}"##,
            ),
            (
                "minecraft:painting/variant",
                r##"{asset_id:"#custom",width:1,height:1}"##,
                r##"{asset_id:"#custom",width:1,height:1}"##,
            ),
            ("minecraft:fox/variant", r##""red""##, r##""red""##),
            (
                "minecraft:bees",
                r##"[{entity_data:{id:"bee",Health:10.0f},ticks_in_hive:3,min_ticks_in_hive:600}]"##,
                r##"[{entity_data:{id:"minecraft:bee",Health:10.0f},ticks_in_hive:3,min_ticks_in_hive:600}]"##,
            ),
            // No identifier: never invented, never collapsed.
            ("minecraft:item_model", r##""minecraft:""##, r##""minecraft:""##),
            (
                "minecraft:repairable",
                r##"{items:["minecraft:"]}"##,
                r##"{items:["minecraft:"]}"##,
            ),
            (
                "minecraft:lock",
                r##"{items:["minecraft:"],count:1}"##,
                r##"{items:["minecraft:"],count:1}"##,
            ),
            ("minecraft:tool", r##"{rules:[{blocks:7}]}"##, r##"{rules:[{blocks:7}]}"##),
        ] {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack.data_mut().set_other(key, Some(parse(given)));
            let saved_tag = item_to_nbt(&stack);
            assert_eq!(
                saved_tag.get("components").unwrap().get(key),
                Some(&parse(saved)),
                "{key} {given}"
            );
            assert_eq!(
                stack.data().unwrap().other(key),
                Some(&parse(given)),
                "{key}: live stack untouched"
            );
            let back = item_from_nbt(&saved_tag).unwrap();
            assert_eq!(item_to_nbt(&back), saved_tag, "{key}: re-save stable");
            // `normalize_saved_stack` (item_data) routes lodestone_tracker
            // around `canonicalize_component_for_comparison`, so its bare
            // dimension does not yet compare equal to the saved form there;
            // consumable's and kinetic_weapon's modelled raws are
            // likewise not canonicalized by that comparison, only by
            // this save.
            if !matches!(
                key,
                "minecraft:lodestone_tracker"
                    | "minecraft:consumable"
                    | "minecraft:kinetic_weapon"
            ) {
                assert!(stack.matches_saved(&back), "{key}: matches its save");
            }
        }
        // Modelled identifier fields (`potion_contents`,
        // `suspicious_stew_effects`) are re-emitted verbatim by
        // item_data, so the save canonicalizes them here; the live
        // stack keeps its bare spellings, and a re-save is stable.
        // (`matches_saved` does not canonicalize those modelled
        // fields, so no such claim is made for them.)
        let modelled = item_from_nbt(&parse(
            r##"{id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"swiftness",custom_effects:[{id:"speed",duration:100}]},"minecraft:suspicious_stew_effects":[{id:"poison",duration:100}]}}"##,
        ))
        .unwrap();
        let saved = item_to_nbt(&modelled);
        let components = saved.get("components").unwrap();
        assert_eq!(
            components.get("minecraft:potion_contents"),
            Some(&parse(
                r##"{potion:"minecraft:swiftness",custom_effects:[{id:"minecraft:speed",duration:100,show_icon:1b}]}"##
            ))
        );
        assert_eq!(
            components.get("minecraft:suspicious_stew_effects"),
            Some(&parse(r##"[{id:"minecraft:poison",duration:100}]"##))
        );
        let back = item_from_nbt(&saved).unwrap();
        assert_eq!(item_to_nbt(&back), saved, "modelled ids: re-save stable");
        // Modelled `trim` holders likewise re-emit verbatim.
        let trimmed = item_from_nbt(&parse(
            r##"{id:"minecraft:iron_chestplate",count:1,components:{"minecraft:trim":{material:"iron",pattern:"sentry"}}}"##,
        ))
        .unwrap();
        let saved = item_to_nbt(&trimmed);
        assert_eq!(
            saved.get("components").unwrap().get("minecraft:trim"),
            Some(&parse(
                r##"{material:"minecraft:iron",pattern:"minecraft:sentry"}"##
            ))
        );
        let back = item_from_nbt(&saved).unwrap();
        assert_eq!(item_to_nbt(&back), saved, "trim ids: re-save stable");
        // A nested banner's retained pattern canonicalizes too.
        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().set_other(
            "minecraft:banner_patterns",
            Some(parse(r##"[{pattern:"brick",color:"red"}]"##)),
        );
        let mut outer = ItemStack::new("minecraft:shulker_box", 1);
        outer.data_mut().container.push((0, banner));
        let saved = item_to_nbt(&outer);
        let Some(Tag::List(slots)) = saved.get("components").unwrap().get("minecraft:container")
        else {
            panic!("container")
        };
        assert_eq!(
            slots[0]
                .get("item")
                .unwrap()
                .get("components")
                .unwrap()
                .get("minecraft:banner_patterns"),
            Some(&parse(r##"[{pattern:"minecraft:brick",color:"red"}]"##))
        );
        // Nested stacks save through the same codec, so theirs too.
        let mut inner = ItemStack::new("minecraft:iron_pickaxe", 1);
        inner.data_mut().set_other(
            "minecraft:tool",
            Some(parse(r##"{rules:[{blocks:["stone"]}]}"##)),
        );
        let mut outer = ItemStack::new("minecraft:shulker_box", 1);
        outer.data_mut().container.push((0, inner));
        let saved = item_to_nbt(&outer);
        let Some(Tag::List(slots)) = saved.get("components").unwrap().get("minecraft:container")
        else {
            panic!("container")
        };
        assert_eq!(
            slots[0]
                .get("item")
                .unwrap()
                .get("components")
                .unwrap()
                .get("minecraft:tool"),
            Some(&parse(r##"{rules:[{blocks:"minecraft:stone"}]}"##))
        );
    }

    /// A bare component key (or `!` removal) is the same
    /// `DataComponentType` identifier the reader namespaces, so it
    /// saves namespaced — and its identifier values canonicalize
    /// with it instead of hiding behind the bare spelling. Custom
    /// namespaces and non-identifier keys stay as given, the live
    /// stack is untouched, and a re-save is stable.
    #[test]
    fn bare_component_keys_save_namespaced() {
        let mut stack = ItemStack::new("minecraft:stone", 1);
        stack.data_mut().set_other(
            "tool",
            Some(parse(r##"{rules:[{blocks:["stone"]}]}"##)),
        );
        stack
            .data_mut()
            .set_other("!rarity", Some(parse("{}")));
        stack
            .data_mut()
            .set_other("mod:thing", Some(parse("{keep:1}")));
        stack
            .data_mut()
            .set_other("minecraft:", Some(parse("{keep:2}")));
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved.get("components"),
            Some(&parse(
                r##"{"minecraft:tool":{rules:[{blocks:"minecraft:stone"}]},"!minecraft:rarity":{},"mod:thing":{keep:1},"minecraft:":{keep:2}}"##
            ))
        );
        assert_eq!(
            stack.data().unwrap().other("tool"),
            Some(&parse(r##"{rules:[{blocks:["stone"]}]}"##)),
            "live stack untouched"
        );
        let back = item_from_nbt(&saved).unwrap();
        assert_eq!(item_to_nbt(&back), saved, "re-save stable");
    }

    /// `sulfur_cube_content` holds one nested `ItemStackTemplate`
    /// like `use_remainder`, so its bare id and bare component keys
    /// save namespaced instead of keeping the retained raw form;
    /// the live stack is untouched and a re-save is stable.
    #[test]
    fn sulfur_cube_content_saves_like_a_nested_template() {
        let mut stack = ItemStack::new("minecraft:sulfur_cube_bucket", 1);
        stack.data_mut().set_other(
            "minecraft:sulfur_cube_content",
            Some(parse(
                r##"{id:"stone",count:1,components:{tool:{rules:[{blocks:["dirt"]}]}}}"##,
            )),
        );
        let saved = item_to_nbt(&stack);
        assert_eq!(
            saved.get("components").unwrap().get("minecraft:sulfur_cube_content"),
            Some(&parse(
                r##"{id:"minecraft:stone",count:1,components:{"minecraft:tool":{rules:[{blocks:"minecraft:dirt"}]}}}"##
            ))
        );
        assert_eq!(
            stack.data().unwrap().other("minecraft:sulfur_cube_content"),
            Some(&parse(
                r##"{id:"stone",count:1,components:{tool:{rules:[{blocks:["dirt"]}]}}}"##
            )),
            "live stack untouched"
        );
        let back = item_from_nbt(&saved).unwrap();
        assert_eq!(item_to_nbt(&back), saved, "re-save stable");
    }

    /// The explicit-namespace fast paths (no decode/rebuild/reinsert
    /// for a spelling that cannot change) keep every spelling's
    /// saved form: valid and invalid explicit names stay as given,
    /// bare/empty-namespace names still namespace, a mixed map still
    /// rebuilds with the later colliding entry winning, and the
    /// identifier dispatch still runs on an all-explicit map.
    #[test]
    fn explicit_namespace_fast_paths_keep_every_spelling() {
        let mut components = parse(
            r##"{"minecraft:tool":{rules:[{blocks:["stone"]}]},"!minecraft:rarity":{},"mod:thing":{keep:1},"BAD NS:stone":{keep:2},"a:b:c":{keep:3},"minecraft:":{keep:4},"minecraft:enchantments":{"minecraft:sharpness":5,"mod:hex":2,"BAD NS:x":1,"minecraft:":7},"minecraft:debug_stick_state":{"minecraft:stone":"facing","mod:ore":"axis","BAD NS:x":"y"}}"##,
        );
        canonical_saved_components(&mut components);
        assert_eq!(
            components,
            parse(
                r##"{"minecraft:tool":{rules:[{blocks:"minecraft:stone"}]},"!minecraft:rarity":{},"mod:thing":{keep:1},"BAD NS:stone":{keep:2},"a:b:c":{keep:3},"minecraft:":{keep:4},"minecraft:enchantments":{"minecraft:sharpness":5,"mod:hex":2,"BAD NS:x":1,"minecraft:":7},"minecraft:debug_stick_state":{"minecraft:stone":"facing","mod:ore":"axis","BAD NS:x":"y"}}"##
            )
        );
        // Mixed bare/explicit: the rebuild still namespaces the bare
        // keys, and each collision keeps the later (sorted) entry.
        let mut components = parse(
            r##"{tool:{rules:[{blocks:["stone"]}]},"minecraft:tool":{rules:[{blocks:["dirt"]}]},"!:rarity":{},"minecraft:enchantments":{sharpness:1,"minecraft:sharpness":5,":looting":3},"minecraft:debug_stick_state":{stone:"facing","minecraft:stone":"axis"}}"##,
        );
        canonical_saved_components(&mut components);
        assert_eq!(
            components,
            parse(
                r##"{"minecraft:tool":{rules:[{blocks:"minecraft:stone"}]},"!minecraft:rarity":{},"minecraft:enchantments":{"minecraft:sharpness":1,"minecraft:looting":3},"minecraft:debug_stick_state":{"minecraft:stone":"facing"}}"##
            )
        );
        // The stack's own id and a nested template's id alike.
        for (given, saved) in [
            ("minecraft:stone", "minecraft:stone"),
            ("mod:stone", "mod:stone"),
            ("BAD NS:stone", "BAD NS:stone"),
            ("a:b:c", "a:b:c"),
            ("minecraft:", "minecraft:"),
            ("minecraft:air", "minecraft:air"),
            (":stone", "minecraft:stone"),
            ("stone", "minecraft:stone"),
        ] {
            assert_eq!(
                item_to_nbt(&ItemStack::new(given, 1)).get("id"),
                Some(&string(saved)),
                "own id {given}"
            );
            let mut stack = ItemStack::new("minecraft:sulfur_cube_bucket", 1);
            stack.data_mut().set_other(
                "minecraft:sulfur_cube_content",
                Some(parse(&format!(r#"{{id:"{given}",count:1}}"#))),
            );
            assert_eq!(
                item_to_nbt(&stack)
                    .get("components")
                    .unwrap()
                    .get("minecraft:sulfur_cube_content"),
                Some(&parse(&format!(r#"{{id:"{saved}",count:1}}"#))),
                "nested id {given}"
            );
        }
        // Attribute names: any colon stays, a bare name namespaces.
        let mut stack = ItemStack::new("minecraft:iron_pickaxe", 1);
        stack.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(parse(
                r#"[{type:"minecraft:armor",id:"mod:x",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"BAD NS:x",id:":y",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"attack_damage",id:"base",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"minecraft:",id:"",amount:1.0d,operation:"add_value",slot:"mainhand"}]"#,
            )),
        );
        assert_eq!(
            item_to_nbt(&stack)
                .get("components")
                .unwrap()
                .get("minecraft:attribute_modifiers"),
            Some(&parse(
                r#"[{type:"minecraft:armor",id:"mod:x",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"BAD NS:x",id:":y",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"minecraft:attack_damage",id:"minecraft:base",amount:1.0d,operation:"add_value",slot:"mainhand"},{type:"minecraft:",id:"",amount:1.0d,operation:"add_value",slot:"mainhand"}]"#
            ))
        );
        // Holder-set singletons collapse by move, short or past the
        // stack buffer alike; a non-identifier keeps its list.
        let long = format!("mod:{}", "a".repeat(140));
        for (given, saved) in [
            (
                r#"{items:["minecraft:iron_ingot"]}"#.to_string(),
                r#"{items:"minecraft:iron_ingot"}"#.to_string(),
            ),
            (
                r##"{items:["#minecraft:logs"]}"##.to_string(),
                r##"{items:"#minecraft:logs"}"##.to_string(),
            ),
            (
                format!(r#"{{items:["{long}"]}}"#),
                format!(r#"{{items:"{long}"}}"#),
            ),
            (
                r#"{items:["minecraft:"]}"#.to_string(),
                r#"{items:["minecraft:"]}"#.to_string(),
            ),
            (
                r#"{items:["BAD NS:x"]}"#.to_string(),
                r#"{items:["BAD NS:x"]}"#.to_string(),
            ),
            (
                "{items:[\"mod:\u{e9}\"]}".to_string(),
                "{items:[\"mod:\u{e9}\"]}".to_string(),
            ),
        ] {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack
                .data_mut()
                .set_other("minecraft:repairable", Some(parse(&given)));
            assert_eq!(
                item_to_nbt(&stack)
                    .get("components")
                    .unwrap()
                    .get("minecraft:repairable"),
                Some(&parse(&saved)),
                "holder set {given}"
            );
        }
    }

    /// Inline `SoundEvent` forms (`{sound_id, range}`) save their
    /// `sound_id` namespaced like the string form: `equippable`'s
    /// equip/shearing sounds, `blocks_attacks`' block/disabled
    /// sounds and the whole-value `break_sound` were treated as
    /// plain identifier strings, so a bare inline `sound_id` stayed
    /// bare. A non-identifier `sound_id` stays as given, and the
    /// live stack is untouched.
    /// A leading `#` names a tag only where the codec is a
    /// `TagKey`/`HolderSet` (`provides_banner_patterns`, holder
    /// sets): there it namespaces as a tag. Every plain
    /// identifier/holder field is no identifier with a `#`, so it
    /// stays as given like `BAD NS:x` instead of gaining a
    /// namespace as if it named a tag; bare plain ids still
    /// namespace.
    #[test]
    fn hash_spellings_namespace_only_where_a_tag_is_named() {
        let mut components = parse(
            r##"{"minecraft:item_model":"#stone","minecraft:tooltip_style":"fancy","minecraft:provides_banner_patterns":"#pattern_item/flower","minecraft:repairable":{items:["#iron"]},"minecraft:jukebox_playable":{song:"#cat"},"minecraft:break_sound":"#eat","minecraft:tooltip_display":{hidden_components:["#damage"]},"minecraft:recipes":["#stone"],"minecraft:debug_stick_state":{"#stone":"facing"},"minecraft:trim":{material:"#iron",pattern:"#sentry"},"minecraft:banner_patterns":[{pattern:"#brick",color:"red"}],"minecraft:potion_contents":"#swiftness","minecraft:attribute_modifiers":[{type:"#armor",id:"#base",amount:1.0d,operation:"add_value",slot:"mainhand"}]}"##,
        );
        canonical_saved_components(&mut components);
        assert_eq!(
            components,
            parse(
                r##"{"minecraft:item_model":"#stone","minecraft:tooltip_style":"minecraft:fancy","minecraft:provides_banner_patterns":"#minecraft:pattern_item/flower","minecraft:repairable":{items:"#minecraft:iron"},"minecraft:jukebox_playable":{song:"#cat"},"minecraft:break_sound":"#eat","minecraft:tooltip_display":{hidden_components:["#damage"]},"minecraft:recipes":["#stone"],"minecraft:debug_stick_state":{"#stone":"facing"},"minecraft:trim":{material:"#iron",pattern:"#sentry"},"minecraft:banner_patterns":[{pattern:"#brick",color:"red"}],"minecraft:potion_contents":"#swiftness","minecraft:attribute_modifiers":[{type:"#armor",id:"#base",amount:1.0d,operation:"add_value",slot:"mainhand"}]}"##
            )
        );
    }

    #[test]
    fn inline_sound_events_save_namespaced() {
        for (key, given, saved) in [
            (
                "minecraft:equippable",
                r##"{slot:"head",equip_sound:{sound_id:"item.armor.equip_iron",range:16.0f},shearing_sound:{sound_id:"item.shears.snip"}}"##,
                r##"{slot:"head",equip_sound:{sound_id:"minecraft:item.armor.equip_iron",range:16.0f},shearing_sound:{sound_id:"minecraft:item.shears.snip"}}"##,
            ),
            (
                "minecraft:blocks_attacks",
                r##"{block_sound:{sound_id:"item.shield.block",range:8.0f},disabled_sound:{sound_id:"item.shield.break"}}"##,
                r##"{block_sound:{sound_id:"minecraft:item.shield.block",range:8.0f},disabled_sound:{sound_id:"minecraft:item.shield.break"}}"##,
            ),
            (
                "minecraft:break_sound",
                r##"{sound_id:"entity.item.break",range:8.0f}"##,
                r##"{sound_id:"minecraft:entity.item.break",range:8.0f}"##,
            ),
            // No identifier: never invented.
            (
                "minecraft:break_sound",
                r##"{sound_id:"minecraft:"}"##,
                r##"{sound_id:"minecraft:"}"##,
            ),
            (
                "minecraft:equippable",
                r##"{equip_sound:{sound_id:"BAD NS:x"}}"##,
                r##"{equip_sound:{sound_id:"BAD NS:x"}}"##,
            ),
        ] {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack.data_mut().set_other(key, Some(parse(given)));
            assert_eq!(
                item_to_nbt(&stack).get("components").unwrap().get(key),
                Some(&parse(saved)),
                "{key} {given}"
            );
            assert_eq!(
                stack.data().unwrap().other(key),
                Some(&parse(given)),
                "{key}: live stack untouched"
            );
        }
    }

    /// Every dispatch arm of the one-pass saved-components walk in
    /// a single map: adventure predicates (with the custom-data
    /// SNBT form), attribute names, both enchantment shapes,
    /// identifier components, and every nested-template shape
    /// canonicalize together, while unrelated components stay as
    /// given. A non-compound components value is no map to walk
    /// and stays untouched.
    #[test]
    fn saved_components_canonicalize_every_dispatch_arm_in_one_map() {
        let mut components = parse(
            r##"{"minecraft:can_break":{blocks:["stone"],predicates:{"minecraft:custom_data":{mark:7}}},"minecraft:can_place_on":{blocks:"#logs"},"minecraft:attribute_modifiers":[{type:"armor",id:"base",amount:1.0d,operation:"add_value"}],"minecraft:enchantments":{sharpness:5},"minecraft:stored_enchantments":{levels:{looting:3},show_in_tooltip:1b},"minecraft:tool":{rules:[{blocks:["dirt"]}]},"minecraft:container":[{slot:0,item:{id:"stone",count:1,components:{repairable:{items:["iron_ingot"]}}}}],"minecraft:bundle_contents":[{id:"dirt",count:2}],"minecraft:charged_projectiles":["arrow"],"minecraft:pot_decorations":{back:{id:"brick",count:1}},"minecraft:use_remainder":{id:"bowl",count:1},"minecraft:crafting_remainder":"bucket","minecraft:sulfur_cube_content":{id:"stone",count:1,components:{item_model:"fancy"}},"minecraft:custom_data":{keep:17},"mod:thing":{keep:1}}"##,
        );
        canonical_saved_components(&mut components);
        assert_eq!(
            components,
            parse(
                r##"{"minecraft:can_break":{blocks:"minecraft:stone",predicates:{"minecraft:custom_data":"{mark:7}"}},"minecraft:can_place_on":{blocks:"#minecraft:logs"},"minecraft:attribute_modifiers":[{type:"minecraft:armor",id:"minecraft:base",amount:1.0d,operation:"add_value"}],"minecraft:enchantments":{"minecraft:sharpness":5},"minecraft:stored_enchantments":{levels:{"minecraft:looting":3},show_in_tooltip:1b},"minecraft:tool":{rules:[{blocks:"minecraft:dirt"}]},"minecraft:container":[{slot:0,item:{id:"minecraft:stone",count:1,components:{"minecraft:repairable":{items:"minecraft:iron_ingot"}}}}],"minecraft:bundle_contents":[{id:"minecraft:dirt",count:2}],"minecraft:charged_projectiles":["minecraft:arrow"],"minecraft:pot_decorations":{back:{id:"minecraft:brick",count:1}},"minecraft:use_remainder":{id:"minecraft:bowl",count:1},"minecraft:crafting_remainder":"minecraft:bucket","minecraft:sulfur_cube_content":{id:"minecraft:stone",count:1,components:{"minecraft:item_model":"minecraft:fancy"}},"minecraft:custom_data":{keep:17},"mod:thing":{keep:1}}"##
            )
        );
        for given in ["[1,2]", r##""stone""##, "7"] {
            let mut components = parse(given);
            canonical_saved_components(&mut components);
            assert_eq!(components, parse(given), "non-compound {given}");
        }
    }

    /// A `MobEffectInstance`'s nested `hidden_effect` is the same
    /// instance shape again, so its bare id namespaces like the
    /// outer one — in `potion_contents` custom effects and in an
    /// apply-effects consume effect alike, two levels deep. A
    /// custom namespace and a non-identifier hidden id stay as
    /// given, a remove-effects singleton still collapses to its
    /// string through the same `effects` field, and a second
    /// canonicalization changes nothing.
    #[test]
    fn hidden_effect_ids_save_namespaced_like_the_outer_effect() {
        let mut components = parse(
            r##"{"minecraft:potion_contents":{potion:"swiftness",custom_effects:[{id:"speed",duration:100,hidden_effect:{id:"poison",duration:50,hidden_effect:{id:"mod:hex",duration:10}}},{id:"haste",hidden_effect:{id:"minecraft:"}}]},"minecraft:consumable":{on_consume_effects:[{type:"apply_effects",effects:[{id:"regeneration",hidden_effect:{id:"absorption"}}]},{type:"remove_effects",effects:["poison"]}]},"minecraft:death_protection":{death_effects:[{type:"apply_effects",effects:[{id:"resistance",hidden_effect:{id:"fire_resistance"}}]}]}}"##,
        );
        canonical_saved_components(&mut components);
        let saved = parse(
            r##"{"minecraft:potion_contents":{potion:"minecraft:swiftness",custom_effects:[{id:"minecraft:speed",duration:100,hidden_effect:{id:"minecraft:poison",duration:50,hidden_effect:{id:"mod:hex",duration:10}}},{id:"minecraft:haste",hidden_effect:{id:"minecraft:"}}]},"minecraft:consumable":{on_consume_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:regeneration",hidden_effect:{id:"minecraft:absorption"}}]},{type:"minecraft:remove_effects",effects:"minecraft:poison"}]},"minecraft:death_protection":{death_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:resistance",hidden_effect:{id:"minecraft:fire_resistance"}}]}]}}"##,
        );
        assert_eq!(components, saved);
        canonical_saved_components(&mut components);
        assert_eq!(components, saved, "re-canonicalize stable");
    }

    /// The persistent decoder validates consume/death effects from
    /// the same JSON it hands to the component parsers (one
    /// conversion, not one per effect plus one for the whole
    /// component): a valid list of each effect kind still decodes,
    /// and every corrupt shape the per-entry conversion refused —
    /// a non-compound component, a non-list effect field, a
    /// non-compound entry, an entry with no `type` — still refuses
    /// the whole stack instead of decoding a partial one.
    #[test]
    fn persistent_decode_validates_effects_from_the_parsed_json() {
        let valid = parse(
            r##"{id:"minecraft:apple",count:2,components:{"minecraft:consumable":{on_consume_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:speed",duration:100}]},{type:"minecraft:remove_effects",effects:"minecraft:poison"},{type:"minecraft:play_sound",sound:"minecraft:entity.player.burp"}]},"minecraft:death_protection":{death_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:regeneration",duration:100}]}]}}}"##,
        );
        let decoded = item_from_persistent_nbt(&valid).unwrap();
        assert_eq!(decoded.item.as_ref(), "minecraft:apple");
        assert_eq!(decoded.count, 2);

        for components in [
            // Non-compound components.
            r##"{"minecraft:consumable":"minecraft:apple"}"##,
            r##"{"minecraft:death_protection":7}"##,
            // Non-list effect fields.
            r##"{"minecraft:consumable":{on_consume_effects:{type:"minecraft:play_sound"}}}"##,
            r##"{"minecraft:death_protection":{death_effects:"minecraft:regeneration"}}"##,
            // Non-compound entries.
            r##"{"minecraft:consumable":{on_consume_effects:["minecraft:play_sound"]}}"##,
            r##"{"minecraft:death_protection":{death_effects:[7]}}"##,
            // Entries with no (string) type, after a valid entry:
            // the partial list must not decode.
            r##"{"minecraft:consumable":{on_consume_effects:[{type:"minecraft:play_sound",sound:"minecraft:entity.player.burp"},{}]}}"##,
            r##"{"minecraft:death_protection":{death_effects:[{type:7}]}}"##,
        ] {
            let tag = parse(&format!(
                r##"{{id:"minecraft:apple",count:1,components:{components}}}"##
            ));
            assert!(
                item_from_persistent_nbt(&tag).is_none(),
                "corrupt effects refused: {components}"
            );
        }
    }

    /// The one-pass ASCII judgement in `stack_id` keeps every
    /// spelling's verdict at the stack-buffer boundary: an id of
    /// exactly the buffer length and one past it (the decoded
    /// fallback) canonicalize alike, and a non-ASCII unit at the
    /// very end of an otherwise ASCII id within the buffer is
    /// still refused by both decoders, never truncated into a
    /// valid-looking ASCII id.
    #[test]
    fn stack_id_ascii_judgement_holds_at_the_buffer_boundary() {
        for len in [256, 257] {
            let bare = "a".repeat(len);
            let tag = Tag::compound([("id", string(&bare))]);
            let canonical = format!("minecraft:{bare}");
            assert_eq!(
                item_from_nbt(&tag).map(|s| s.item),
                Some(canonical.clone().into()),
                "len {len}"
            );
            assert_eq!(
                item_from_persistent_nbt(&tag).map(|s| s.item),
                Some(canonical.into()),
                "len {len}"
            );
        }
        for refused in ["minecraft:stone\u{e9}", "stone\u{7f}", "mod:stone\u{80}"] {
            let tag = Tag::compound([("id", string(refused))]);
            assert!(item_from_nbt(&tag).is_none(), "{refused:?}");
            assert!(item_from_persistent_nbt(&tag).is_none(), "{refused:?}");
        }
    }

    /// The one-pass ASCII judgement in the saved-components key
    /// dispatch keeps every spelling's verdict at the stack-buffer
    /// boundary: a key of exactly the buffer length and one past
    /// it (the decoded fallback), and a non-ASCII key within the
    /// buffer, match no arm and stay as given, while a known arm
    /// in the same map still canonicalizes.
    #[test]
    fn saved_component_key_dispatch_holds_at_the_buffer_boundary() {
        let exact = format!("mod:{}", "a".repeat(60));
        let past = format!("mod:{}", "a".repeat(61));
        assert_eq!(exact.len(), 64);
        assert_eq!(past.len(), 65);
        let mut components = parse(&format!(
            r##"{{"{exact}":{{keep:1}},"{past}":{{keep:2}},"minecraft:töol":{{keep:3}},"minecraft:tool":{{rules:[{{blocks:["stone"]}}]}}}}"##
        ));
        canonical_saved_components(&mut components);
        let saved = parse(&format!(
            r##"{{"{exact}":{{keep:1}},"{past}":{{keep:2}},"minecraft:töol":{{keep:3}},"minecraft:tool":{{rules:[{{blocks:"minecraft:stone"}}]}}}}"##
        ));
        assert_eq!(components, saved);
        canonical_saved_components(&mut components);
        assert_eq!(components, saved, "re-canonicalize stable");
    }
}
