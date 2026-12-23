//! ItemParser (item stacks with components, `stone[damage=5]`) and
//! ItemPredicateArgument (ComponentPredicateParser's packrat grammar:
//! `#logs[count~1..|!damage]`), with vanilla's errors and suggestions.
//!
//! Bedrock status: the Bedrock slice of this module is wired live —
//! `bedrock_item_components_nbt` below is the single owner called
//! from the two production component-argument sites in
//! `src/commands.rs` (`/give` and `/replaceitem`); its error rejects
//! the command and its LE-NBT bytes are stamped on the produced
//! stack (`ItemStack.nbt`), so `minecraft:item_lock` /
//! `minecraft:keep_on_death` reach the client in the stack extra
//! data and `CanPlaceOn` / `CanDestroy` ride the same compound.
//! The read side, `bedrock_stack_components` below, is the single
//! owner decoding that compound back out: `src/packets.rs` fills
//! the wire extra envelope's can-place/can-destroy lists from it
//! and `src/server.rs` passes the held stack's lists to the
//! adventure break/place/modify gates (the former always-empty
//! `&[]` lists there were deleted in the same change).
//! `bedrock_merge_stack_block_lists` below is the wire read side:
//! `src/packets.rs` (`parse_stack_extra`) stamps the extra-data
//! can-place/can-destroy lists a client sends into the stack NBT
//! through it instead of validating and dropping them, so a
//! client-echoed stack keeps its adventure lists for the writer
//! and the gates above. `bedrock_item_lock_blocks` /
//! `bedrock_keep_on_death` below are
//! the enforcement read side: `src/inventory.rs` rejects
//! move/swap/drop/destroy (and legacy-transaction equivalents)
//! for locked stacks and keeps `keep_on_death` stacks in
//! `take_death_drops` instead of dropping them. The
//! former local duplicates there (`item_components_warning` and
//! the test-only `item_input`, now `bedrock_item_input`) were
//! deleted in the same change. `bedrock_item_input` itself has no
//! production caller: grep over `src/` + `crates/` finds only tests
//! naming it (the `mod tests` in `src/commands.rs` and the in-file
//! test below). It stays `pub` solely because that external-crate
//! test names it -- demoting it to `pub(crate)`/`#[cfg(test)]`
//! would break that test's compile, and this module cannot edit
//! the caller -- so it must not count as live/PASS on its own.
//! The Java item-stack/predicate parser
//! above is still only reached by the crate-internal Brigadier
//! argument dispatch in `args`; no Bedrock dispatcher drives that
//! tree and there is no Bedrock registry mapping for it yet, so that
//! part must not count as live/PASS on its own.
use super::args::{
    ItemInput, Registries, is_id_char, normalize, normalized, parse_identifier,
    read_identifier, suggest_resources,
};
use super::codec::{either, is_number, not_map, snbt};
use super::packrat::{Grammar, Reason, State, Sugg, Term, Value, alt, ch, opt, seq};
use super::{CmdResult, CommandError, Reader, SuggestionsBuilder};
use horizon_core::nbt::{Compound, CompoundExt, Tag};
use horizon_items::item_data::component_values;
#[cfg(test)]
use horizon_items::properties::swing_animation::SwingAnimation;
use horizon_world::datafix::dynamic::as_number;
use std::rc::Rc;

fn int_of(t: &Tag) -> Option<i64> {
    Some(match t {
        Tag::Byte(v) => i64::from(*v),
        Tag::Short(v) => i64::from(*v),
        Tag::Int(v) => i64::from(*v),
        Tag::Long(v) => *v as i32 as i64,
        Tag::Float(v) => f32::from_bits(*v) as i32 as i64,
        Tag::Double(v) => f64::from_bits(*v) as i32 as i64,
        _ => return None,
    })
}
/// Built-ins with an implemented shared component payload decoder.
#[cfg(test)]
const DECODED_COMPONENTS: &[&str] = &[
    "minecraft:cat/sound_variant",
    "minecraft:cat/variant",
    "minecraft:chicken/variant",
    "minecraft:wolf/sound_variant",
    "minecraft:wolf/variant",
    "minecraft:container_loot",
    "minecraft:tooltip_display",
    "minecraft:tropical_fish/pattern_color",
    "minecraft:tropical_fish/base_color",
    "minecraft:cushion/color",
    "minecraft:recipes",
    "minecraft:mob_visibility",
    "minecraft:custom_model_data",
    "minecraft:wolf/collar",
    "minecraft:cat/collar",
    "minecraft:shulker/color",
    "minecraft:sheep/color",
    "minecraft:dye",
    "minecraft:block_state",
    "minecraft:use_cooldown",
    "minecraft:cooking_fuel",
    "minecraft:brewing_fuel",
    "minecraft:compostable",
    "minecraft:fox/variant",
    "minecraft:weapon",
    "minecraft:food",
    "minecraft:damage",
    "minecraft:repair_cost",
    "minecraft:max_damage",
    "minecraft:max_stack_size",
    "minecraft:map_id",
    "minecraft:rarity",
    "minecraft:enchantments",
    "minecraft:stored_enchantments",
    "minecraft:enchantment_glint_override",
    "minecraft:custom_name",
    "minecraft:item_name",
    "minecraft:item_model",
    "minecraft:lodestone_tracker",
    "minecraft:damage_resistant",
    "minecraft:use_effects",
    "minecraft:block_entity_data",
    "minecraft:enchantable",
    "minecraft:ominous_bottle_amplifier",
    "minecraft:potion_duration_scale",
    "minecraft:minimum_attack_charge",
    "minecraft:dyed_color",
    "minecraft:attack_animation",
    "minecraft:attack_range",
    "minecraft:rabbit/variant",
    "minecraft:horse/variant",
    "minecraft:llama/variant",
    "minecraft:mooshroom/variant",
    "minecraft:axolotl/variant",
    "minecraft:salmon/size",
    "minecraft:parrot/variant",
    "minecraft:tropical_fish/pattern",
    "minecraft:villager_food",
    "minecraft:unbreakable",
    "minecraft:base_color",
    "minecraft:note_block_sound",
    "minecraft:tooltip_style",
    "minecraft:waxed",
    "minecraft:intangible_projectile",
    "minecraft:glider",
    "minecraft:creative_slot_lock",
];

/// Validate and decode a component into the value representation shared with stacks.
/// Components without a normalising shared decoder retain their exact
/// stored value, but still run through [`decode_component`]: a known
/// component such as `minecraft:custom_data`, `minecraft:tool`, or
/// `minecraft:fireworks` must not bypass its Horizon codec merely
/// because its stored form needs no rewriting. Registration is
/// checked by the caller, so an unknown/custom component (for which
/// `decode_component` has no codec) retains its exact stored value.
#[cfg(test)]
fn decoded_component_value(id: &str, value: &Tag, reg: &Registries) -> Result<Tag, String> {
    if id == "minecraft:tooltip_display" {
        return tooltip_display(value, reg);
    }
    if id == "minecraft:attack_animation" {
        return SwingAnimation::decode(value)
            .map(SwingAnimation::to_tag)
            .ok_or_else(|| {
                "Invalid minecraft:attack_animation: expected a swing animation record".into()
            });
    }
    if !DECODED_COMPONENTS.contains(&id) {
        decode_component(id, value, reg)?;
        return Ok(value.clone());
    }
    if id == "minecraft:potion_duration_scale" {
        return potion_duration_scale(value).map(|value| Tag::Float(value.to_bits()));
    }
    if matches!(id, "minecraft:item_model" | "minecraft:tooltip_style") {
        return identifier_value(value);
    }
    if id == "minecraft:food" {
        let food = horizon_items::item_data::food_properties(value).map_err(str::to_owned)?;
        return Ok(Tag::compound([
            ("nutrition", Tag::Int(food.nutrition)),
            ("saturation", Tag::Float(food.saturation.to_bits())),
            ("can_always_eat", Tag::Byte(i8::from(food.can_always_eat))),
        ]));
    }
    if id == "minecraft:weapon" {
        return horizon_items::properties::Weapon::from_tag(value)
            .map(|weapon| weapon.to_tag())
            .map_err(str::to_owned);
    }
    if id == "minecraft:compostable" {
        return horizon_items::item_data::ingredient_components::decoded_compostable(value);
    }
    if id == "minecraft:brewing_fuel" {
        return horizon_items::item_data::brewing_fuel::decode(value);
    }
    if id == "minecraft:cooking_fuel" {
        return horizon_items::item_data::cooking_fuel::decode(value);
    }
    if id == "minecraft:use_cooldown" {
        return use_cooldown(value);
    }
    if id == "minecraft:custom_model_data" {
        return horizon_items::item_data::custom_model_data::decode(value)
            .ok_or_else(|| "Expected custom model data record".into());
    }
    if id == "minecraft:mob_visibility" {
        return horizon_items::item_data::ingredient_components::decode_mob_visibility(value, reg);
    }
    if id == "minecraft:recipes" {
        return recipes(value);
    }
    if id == "minecraft:lodestone_tracker" {
        return lodestone_tracker(value);
    }
    if id == "minecraft:container_loot" {
        return container_loot(value);
    }
    if let Some(registry) = horizon_items::properties::pet_variants::registry(id) {
        return horizon_items::properties::pet_variants::decode(registry, value, reg);
    }
    if id == "minecraft:damage_resistant" {
        return component_values::damage_resistant(value, reg);
    }
    if id == "minecraft:use_effects" {
        let (can_sprint, interact_vibrations, speed) =
            horizon_items::item_data::ingredient_components::use_effects(value)
                .map_err(str::to_owned)?;
        return Ok(Tag::Compound(
            [
                ("can_sprint".into(), Tag::Byte(i8::from(can_sprint))),
                (
                    "interact_vibrations".into(),
                    Tag::Byte(i8::from(interact_vibrations)),
                ),
                ("speed_multiplier".into(), Tag::Float(speed)),
            ]
            .into_iter()
            .collect(),
        ));
    }
    if id == "minecraft:attack_range" {
        return horizon_items::properties::attack_range::normalized(value)
            .ok_or_else(|| "Invalid attack_range".into());
    }
    if id == "minecraft:base_color" {
        return dye_color(value).map(|name| Tag::String(name.into()));
    }
    if id == "minecraft:note_block_sound" {
        return identifier_value(value);
    }
    decode_component(id, value, reg)?;
    if id == "minecraft:block_entity_data" {
        let Tag::Compound(_) = value else {
            return Err(not_map(value));
        };
        if !matches!(value.get("id"), Some(Tag::String(_))) {
            return Err("block entity id is not a string".into());
        }
    }
    Ok(match id {
        "minecraft:unbreakable"
        | "minecraft:waxed"
        | "minecraft:intangible_projectile"
        | "minecraft:glider"
        | "minecraft:creative_slot_lock" => Tag::Compound(Compound::new()),
        "minecraft:damage"
        | "minecraft:repair_cost"
        | "minecraft:max_damage"
        | "minecraft:max_stack_size"
        | "minecraft:map_id"
        | "minecraft:ominous_bottle_amplifier" => {
            Tag::Int(int_of(value).expect("validated numeric component") as i32)
        }
        "minecraft:enchantable" => {
            let value = value.get("value").expect("validated enchantable value");
            Tag::compound([(
                "value",
                Tag::Int(int_of(value).expect("validated numeric enchantable value") as i32),
            )])
        }
        "minecraft:minimum_attack_charge" => Tag::Float(
            as_number(value)
                .expect("validated numeric component")
                .float_value()
                .to_bits(),
        ),
        "minecraft:enchantment_glint_override" => Tag::Byte(i8::from(
            horizon_items::item_data::component_bool(value).expect("validated boolean component"),
        )),
        // Vendored-only Java dyed-colour codec (test-support-
        // gated in horizon-core); production clones the value.
        "minecraft:dyed_color" => {
            Tag::Int(horizon_core::color::rgb_color_from_tag(value).expect("validated RGB color"))
        }
        "minecraft:villager_food" => Tag::compound([(
            "nutrition",
            Tag::Int(
                int_of(value.get("nutrition").expect("validated nutrition"))
                    .expect("validated numeric nutrition") as i32,
            ),
        )]),
        "minecraft:enchantments" | "minecraft:stored_enchantments" => {
            let Tag::Compound(entries) = value else {
                unreachable!("validated enchantment map")
            };
            Tag::Compound(
                entries
                    .iter()
                    .map(|(id, level)| {
                        let id = parse_identifier(&id.to_string_lossy())
                            .expect("validated enchantment id");
                        (
                            id.as_str().into(),
                            Tag::Int(int_of(level).expect("validated level") as i32),
                        )
                    })
                    .collect(),
            )
        }
        _ => value.clone(),
    })
}

/// The codecs of the item components commands commonly set.
fn decode_component(id: &str, t: &Tag, reg: &Registries) -> Result<(), String> {
    decode_component_depth(id, t, reg, 0)
}

// Compound field lookups below use `CompoundExt::get_str`, which
// probes with a thread-local key buffer: the former
// `c.get(&"field".into())` allocated a fresh UTF-16 `JavaString`
// key on every lookup (178 sites, several per list entry in the
// tool/attribute/effect decoders), only to drop it after the probe.
fn decode_component_depth(id: &str, t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Item component nested too deeply".into());
    }
    #[cfg(test)]
    if let Some(registry) = horizon_items::properties::pet_variants::registry(id) {
        return horizon_items::properties::pet_variants::decode(registry, t, reg).map(|_| ());
    }
    match id {
        "minecraft:container_loot" => container_loot(t).map(|_| ()),
        "minecraft:lodestone_tracker" => lodestone_tracker(t).map(|_| ()),
        "minecraft:recipes" => recipes(t).map(|_| ()),
        "minecraft:mob_visibility" => {
            horizon_items::item_data::ingredient_components::decode_mob_visibility(t, reg)
                .map(|_| ())
        }
        "minecraft:custom_model_data" => horizon_items::item_data::custom_model_data::valid(t)
            .then_some(())
            .ok_or_else(|| "Expected custom model data record".into()),
        // DyeColor.CODEC -> StringRepresentable.fromEnum: ordinary NbtOps uses
        // exact names, not the ordinal codec selected by compressMaps().
        "minecraft:tropical_fish/base_color"
        | "minecraft:tropical_fish/pattern_color"
        | "minecraft:cushion/color"
        | "minecraft:dye"
        | "minecraft:wolf/collar"
        | "minecraft:cat/collar"
        | "minecraft:shulker/color"
        | "minecraft:sheep/color" => dye_color(t).map(|_| ()),

        "minecraft:block_state" => block_state(t),
        "minecraft:use_cooldown" => use_cooldown(t).map(|_| ()),
        "minecraft:cooking_fuel" => horizon_items::item_data::cooking_fuel::decode(t).map(|_| ()),
        "minecraft:brewing_fuel" => horizon_items::item_data::brewing_fuel::decode(t).map(|_| ()),
        "minecraft:compostable" => {
            horizon_items::item_data::ingredient_components::validate_compostable(t)
        }
        "minecraft:fox/variant" => string_enum(t, &["red", "snow"]),
        #[cfg(test)]
        "minecraft:weapon" => horizon_items::properties::Weapon::from_tag(t)
            .map(|_| ())
            .map_err(str::to_owned),
        "minecraft:food" => horizon_items::item_data::food_properties(t)
            .map(|_| ())
            .map_err(str::to_owned),
        // MapId.CODEC is Codec.INT, without a non-negative constraint.
        "minecraft:map_id" => int_of(t).map(|_| ()).ok_or_else(|| "Not a number".into()),
        #[cfg(test)]
        "minecraft:dyed_color" => horizon_core::color::rgb_color_from_tag(t)
            .map(|_| ())
            .ok_or_else(|| "Expected a number or a list of three numeric RGB channels".into()),
        #[cfg(test)]
        "minecraft:attack_animation" => SwingAnimation::decode(t).map(|_| ()).ok_or_else(|| {
            "Invalid minecraft:attack_animation: expected a swing animation record".into()
        }),
        #[cfg(test)]
        "minecraft:attack_range" => horizon_items::properties::attack_range::decode(t)
            .map(|_| ())
            .ok_or_else(|| "Invalid attack_range".into()),
        // `Unit.CODEC` uses MapCodec.unitCodec: a map is required, its fields are ignored.
        // `creative_slot_lock` is the same Unit registration; it was
        // the one registry component type with no arm here at all,
        // so `stone[creative_slot_lock=5]` fell through to the
        // unknown/custom arm and accepted any value.
        "minecraft:unbreakable"
        | "minecraft:waxed"
        | "minecraft:intangible_projectile"
        | "minecraft:glider"
        | "minecraft:creative_slot_lock" => match t {
            Tag::Compound(_) => Ok(()),
            _ => Err(not_map(t)),
        },
        "minecraft:damage" | "minecraft:repair_cost" => {
            let v = int_of(t).ok_or("Not a number")?;
            if v < 0 {
                return Err(format!("Value must be non-negative: {v}"));
            }
            Ok(())
        }
        "minecraft:max_damage" => {
            let v = int_of(t).ok_or("Not a number")?;
            if v <= 0 {
                return Err(format!("Value must be positive: {v}"));
            }
            Ok(())
        }
        "minecraft:max_stack_size" => component_values::max_stack_size(t).map(|_| ()),
        // Enchantable.CODEC: a record with one required positive integer.
        "minecraft:enchantable" => {
            let Tag::Compound(_) = t else {
                return Err(not_map(t));
            };
            let value = t
                .get("value")
                .ok_or_else(|| format!("No key value in {}", snbt(t)))?;
            let v = int_of(value).ok_or("Not a number")?;
            if v <= 0 {
                return Err(format!("Value must be positive: {v}"));
            }
            Ok(())
        }
        "minecraft:villager_food" => {
            let Tag::Compound(_) = t else {
                return Err(not_map(t));
            };
            let nutrition = t.get("nutrition").ok_or("Missing nutrition")?;
            let value = int_of(nutrition).ok_or("Not a number")?;
            if value <= 0 {
                return Err(format!("Value must be positive: {value}"));
            }
            Ok(())
        }
        // The amplifier integer codec accepts only 0 through 4, without clamping.
        "minecraft:ominous_bottle_amplifier" => {
            let v = int_of(t).ok_or("Not a number")?;
            if !(0..=4).contains(&v) {
                return Err(format!("Value must be within range [0;4]: {v}"));
            }
            Ok(())
        }
        "minecraft:potion_duration_scale" => potion_duration_scale(t).map(|_| ()),
        // DataComponents.MINIMUM_ATTACK_CHARGE / ExtraCodecs.floatRange:
        // validate Number.floatValue with Float.compareTo, which rejects -0.0 and NaN.
        "minecraft:minimum_attack_charge" => {
            let value = as_number(t).ok_or("Not a number")?.float_value();
            if value.is_sign_negative() || !(0.0..=1.0).contains(&value) {
                return Err(format!(
                    "Value must be within range [0.0;1.0]: {}",
                    horizon_core::java_number::float_to_string(value)
                ));
            }
            Ok(())
        }
        "minecraft:rarity" => string_enum(t, &["common", "uncommon", "rare", "epic"]),
        // Rabbit.Variant.CODEC, not the numeric RabbitType legacy codec.
        "minecraft:rabbit/variant" => string_enum(
            t,
            &[
                "brown",
                "white",
                "black",
                "white_splotched",
                "gold",
                "salt",
                "evil",
            ],
        ),
        // equine.Variant.CODEC uses StringRepresentable names under ordinary NbtOps.
        "minecraft:horse/variant" => string_enum(
            t,
            &[
                "white",
                "creamy",
                "chestnut",
                "brown",
                "black",
                "gray",
                "dark_brown",
            ],
        ),
        // Llama.Variant.CODEC uses StringRepresentable names, not LEGACY_CODEC ids.
        "minecraft:llama/variant" => string_enum(t, &["creamy", "white", "brown", "gray"]),
        // MushroomCow.Variant.CODEC uses exact persistent StringRepresentable names.
        "minecraft:mooshroom/variant" => string_enum(t, &["red", "brown"]),
        // Axolotl.Variant.CODEC uses StringRepresentable names under ordinary NbtOps.
        "minecraft:axolotl/variant" => string_enum(t, &["lucy", "wild", "gold", "cyan", "blue"]),
        // Salmon.Variant.CODEC uses StringRepresentable names under ordinary NbtOps.
        "minecraft:salmon/size" => string_enum(t, &["small", "medium", "large"]),
        // Parrot.Variant.CODEC uses StringRepresentable names under ordinary NbtOps.
        "minecraft:parrot/variant" => {
            string_enum(t, &["red_blue", "blue", "green", "yellow_blue", "gray"])
        }
        // TropicalFish.Pattern.CODEC uses serialized names, not packed network ids.
        "minecraft:tropical_fish/pattern" => string_enum(
            t,
            &[
                "kob",
                "sunstreak",
                "snooper",
                "dasher",
                "brinely",
                "spotty",
                "flopper",
                "stripey",
                "glitter",
                "blockfish",
                "betty",
                "clayfish",
            ],
        ),
        "minecraft:base_color" => dye_color(t).map(|_| ()),
        "minecraft:enchantments" | "minecraft:stored_enchantments" => enchantment_map(t, reg),
        #[cfg(test)]
        "minecraft:tooltip_display" => tooltip_display(t, reg).map(|_| ()),
        // DataComponents.ENCHANTMENT_GLINT_OVERRIDE: Codec.BOOL through NbtOps.
        "minecraft:enchantment_glint_override" => horizon_items::item_data::component_bool(t)
            .map(|_| ())
            .ok_or_else(|| "Not a number".into()),
        "minecraft:custom_name" | "minecraft:item_name" => super::component::decode(t),
        "minecraft:item_model" | "minecraft:tooltip_style" => identifier_value(t).map(|_| ()),
        "minecraft:damage_resistant" => component_values::damage_resistant(t, reg).map(|_| ()),
        "minecraft:use_effects" => horizon_items::item_data::ingredient_components::use_effects(t)
            .map(|_| ())
            .map_err(str::to_owned),
        "minecraft:note_block_sound" => identifier_value(t).map(|_| ()),
        // TypedEntityData.codec: the type is the compound's id.
        "minecraft:block_entity_data" => match t {
            Tag::Compound(c) => match c.get_str("id") {
                None => Err(format!("Expected 'id' field in {}", snbt(t))),
                Some(Tag::String(id)) => {
                    let id = id.to_string_lossy();
                    let id = if id.contains(':') {
                        id
                    } else {
                        format!("minecraft:{id}")
                    };
                    if horizon_client_core::block_entity_nbt::is_known_type(&id) {
                        Ok(())
                    } else {
                        Err(format!(
                            "Unknown registry key in ResourceKey[minecraft:root / minecraft:block_entity_type]: {id}"
                        ))
                    }
                }
                Some(_) => Err("Not a string".into()),
            },
            _ => Err(not_map(t)),
        },
        // CustomData.CODEC: CompoundTag or flattened SNBT compound string.
        "minecraft:custom_data" | "minecraft:bucket_entity_data" => custom_data_component(t),
        // TypedEntityData.codec(EntityType.CODEC): compound with required entity `id`.
        "minecraft:entity_data" => entity_data_component(t, reg),
        // ItemLore.CODEC: ComponentSerialization.CODEC.sizeLimitedListOf(256).
        "minecraft:lore" => lore_component(t),
        // PotionContents.CODEC: record `{potion?, custom_color?, custom_effects?, custom_name?}`
        // or a bare potion identifier.
        "minecraft:potion_contents" => potion_contents_component(t, reg),
        // Consumable.CODEC / DeathProtection.CODEC / Equippable.CODEC / Tool.CODEC.
        "minecraft:consumable" => consumable_component(t, reg),
        "minecraft:death_protection" => death_protection_component(t, reg),
        "minecraft:equippable" => equippable_component(t, reg),
        "minecraft:tool" => tool_component(t, reg),
        // ItemAttributeModifiers.CODEC: Entry.CODEC.listOf().
        "minecraft:attribute_modifiers" => attribute_modifiers_component(t, reg),
        // Book contents.
        "minecraft:writable_book_content" => writable_book_component(t),
        "minecraft:written_book_content" => written_book_component(t),
        // SuspiciousStewEffects / BannerPatternLayers / PotDecorations / ArmorTrim.
        "minecraft:suspicious_stew_effects" => suspicious_stew_component(t, reg),
        "minecraft:banner_patterns" => banner_patterns_component(t),
        "minecraft:pot_decorations" => pot_decorations_component(t, reg, depth + 1),
        "minecraft:trim" => trim_component(t, reg),
        // Sound / Jukebox / Instrument / Map color / Interact animation / Repairable / Villager.
        "minecraft:break_sound" => sound_event_value(t),
        // JukeboxPlayable.CODEC is a record `{song, show_in_tooltip?}`,
        // not a bare song id: the bare-string form this used to accept
        // is malformed, and the record form it rejected is what
        // vanilla discs carry.
        "minecraft:jukebox_playable" => jukebox_playable_component(t, reg),
        "minecraft:instrument" => instrument_component(t, reg),
        "minecraft:map_color" => int_of(t).map(|_| ()).ok_or_else(|| "Not a number".into()),
        #[cfg(test)]
        "minecraft:interact_animation" => SwingAnimation::decode(t).map(|_| ()).ok_or_else(|| {
            "Invalid minecraft:interact_animation: expected a swing animation record".into()
        }),
        "minecraft:repairable" => repairable_component(t, reg),
        "minecraft:use_remainder" => item_template_component(t, reg, depth + 1),
        "minecraft:container" => container_component(t, reg, depth + 1),
        "minecraft:bundle_contents" | "minecraft:charged_projectiles" => {
            item_template_list_component(t, reg, depth + 1)
        }
        "minecraft:bees" => bees_component(t, reg),
        "minecraft:villager/variant" => registry_id(t, "minecraft:villager_type", reg),
        // Known components that used to fall through to the
        // unknown/custom arm below and accept any value at all
        // (`stone[map_post_processing="bogus"]`, `stone[profile=5]`)
        // instead of running their Horizon codec.
        "minecraft:map_post_processing" => string_enum(t, &["lock", "scale"]),
        "minecraft:additional_trade_cost" => {
            int_of(t).map(|_| ()).ok_or_else(|| "Not a number".into())
        }
        "minecraft:damage_type" => registry_id(t, "minecraft:damage_type", reg),
        "minecraft:block_transformer" | "minecraft:provides_pottery_pattern"
        | "minecraft:provides_banner_patterns" => identifier_value(t).map(|_| ()),
        "minecraft:debug_stick_state" => debug_stick_state_component(t),
        "minecraft:map_decorations" => map_decorations_component(t, reg),
        "minecraft:sign_text_front" | "minecraft:sign_text_back" => sign_text_component(t),
        "minecraft:painting/variant" => painting_variant_component(t, reg),
        "minecraft:provides_trim_material" => provides_trim_material_component(t, reg),
        "minecraft:profile" => profile_component(t),
        // Registry-holder variant components outside the pet-variant
        // table (same Holder codec shape as cat/variant & friends).
        "minecraft:frog/variant" => registry_id(t, "minecraft:frog_variant", reg),
        "minecraft:pig/variant" => registry_id(t, "minecraft:pig_variant", reg),
        "minecraft:cow/variant" => registry_id(t, "minecraft:cow_variant", reg),
        "minecraft:zombie_nautilus/variant" => {
            registry_id(t, "minecraft:zombie_nautilus_variant", reg)
        }
        "minecraft:chicken/sound_variant" => {
            registry_id(t, "minecraft:chicken_sound_variant", reg)
        }
        "minecraft:cow/sound_variant" => registry_id(t, "minecraft:cow_sound_variant", reg),
        "minecraft:pig/sound_variant" => registry_id(t, "minecraft:pig_sound_variant", reg),
        // DataComponents.FIREWORKS / FIREWORK_EXPLOSION.
        "minecraft:fireworks" => fireworks_component(t),
        "minecraft:firework_explosion" => firework_explosion_component(t),
        // More known components that used to fall through to the
        // unknown/custom arm below and accept any value at all
        // (`stone[blocks_attacks=5]`, `stone[can_break=5]`,
        // `stone[lock=5]`) instead of running their Horizon codec.
        // `can_break`/`can_place_on` here are the Java
        // BlockPredicates components, not the Bedrock
        // can_place_on/can_destroy JSON slice below.
        "minecraft:blocks_attacks" => blocks_attacks_component(t, reg),
        // Spear weapon components: both used to fall through to the
        // unknown/custom arm below and accept any value at all
        // (`stone[kinetic_weapon=5]`, `stone[piercing_weapon=5]`)
        // instead of running their Horizon codec shape.
        "minecraft:kinetic_weapon" => kinetic_weapon_component(t),
        "minecraft:piercing_weapon" => piercing_weapon_component(t),
        "minecraft:can_break" | "minecraft:can_place_on" => {
            block_predicates_component(t, reg, depth + 1)
        }
        // Lock.CODEC wraps an ItemPredicate; sulfur_cube_content
        // holds a nested item template.
        "minecraft:lock" => item_predicate_tag(t, reg, depth + 1),
        "minecraft:sulfur_cube_content" => item_template_component(t, reg, depth + 1),
        // ItemPredicateArgument.PSEUDO_COMPONENTS: count uses MinMaxBounds.Ints.CODEC.
        "minecraft:count" => int_bounds(t),
        _ => Ok(()),
    }
}

/// `ExtraCodecs.NON_NEGATIVE_FLOAT`: boxed `Number.floatValue`, then `Float.compareTo`.
/// The inclusive bounds reject negative zero, NaN, and both infinities.
fn potion_duration_scale(t: &Tag) -> Result<f32, String> {
    let value = match t {
        Tag::Byte(value) => f32::from(*value),
        Tag::Short(value) => f32::from(*value),
        Tag::Int(value) => *value as f32,
        Tag::Long(value) => *value as f32,
        Tag::Float(value) => f32::from_bits(*value),
        Tag::Double(value) => f64::from_bits(*value) as f32,
        _ => return Err("Not a number".into()),
    };
    if value.is_finite() && !value.is_sign_negative() {
        Ok(value)
    } else {
        Err(format!("Value must be non-negative: {value}"))
    }
}
/// `DataComponents.ITEM_MODEL`: `Identifier.CODEC`, without a resource lookup.
fn identifier_value(value: &Tag) -> Result<Tag, String> {
    let Tag::String(value) = value else {
        return Err("Not a string".into());
    };
    let text =
        String::from_utf16(&value.0).map_err(|_| "Not a valid resource location".to_owned())?;
    let id = horizon_core::identifier::Identifier::parse(&text)
        .map_err(|error| format!("Not a valid resource location: {text} {error}"))?;
    Ok(Tag::String(id.to_string().as_str().into()))
}
/// `DyeColor.CODEC`: uncompressed persistent values use exact serialized names.
fn dye_color(t: &Tag) -> Result<&'static str, String> {
    let Tag::String(value) = t else {
        return Err("Not a string".into());
    };
    horizon_items::firework::DYE_FIREWORK_COLORS
        .iter()
        .find(|(name, _)| value.0.iter().copied().eq(name.encode_utf16()))
        .map(|(name, _)| *name)
        .ok_or_else(|| format!("Unknown element name:{}", value.to_string_lossy()))
}
/// `ItemEnchantments.CODEC`: registry keys and boxed-number levels in 1..=255.
/// `UnboundedMapCodec` reports failed entries; commands do not retain its partial map.
fn string_enum(t: &Tag, names: &[&str]) -> Result<(), String> {
    let Tag::String(value) = t else {
        return Err("Not a string".into());
    };
    if names
        .iter()
        .any(|name| value.0.iter().copied().eq(name.encode_utf16()))
    {
        Ok(())
    } else {
        Err(format!("Unknown element name:{}", value.to_string_lossy()))
    }
}
fn use_cooldown(value: &Tag) -> Result<Tag, String> {
    let Tag::Compound(_) = value else {
        return Err(not_map(value));
    };
    let (seconds, group) = horizon_items::cooldowns::UseCooldown::fields_from_tag(value)
        .ok_or("Expected numeric 'seconds' field")?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(format!("Value must be positive: {seconds}"));
    }
    let mut record = Compound::new();
    record.insert("seconds".into(), Tag::Float(seconds.to_bits()));
    if let Some(group) = group {
        record.insert("cooldown_group".into(), identifier_value(group)?);
    }
    Ok(Tag::Compound(record))
}
fn block_state(value: &Tag) -> Result<(), String> {
    let Tag::Compound(properties) = value else {
        return Err(not_map(value));
    };
    if properties
        .values()
        .any(|value| !matches!(value, Tag::String(_)))
    {
        return Err("Not a string".into());
    }
    Ok(())
}
fn recipes(value: &Tag) -> Result<Tag, String> {
    let values = match value {
        Tag::List(values) => values.as_slice(),
        // NbtOps.getList accepts every CollectionTag, including empty numeric arrays.
        Tag::ByteArray(values) if values.is_empty() => &[],
        Tag::IntArray(values) if values.is_empty() => &[],
        Tag::LongArray(values) if values.is_empty() => &[],
        Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => {
            return Err("Not a string".into());
        }
        _ => return Err("Not a list".into()),
    };
    if values.len() > i32::MAX as usize {
        return Err("Recipe list exceeds the codec size limit".into());
    }
    values
        .iter()
        .map(identifier_value)
        .collect::<Result<Vec<_>, _>>()
        .map(Tag::List)
}
fn enchantment_map(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    let mut errors = Vec::new();
    let mut missed = Compound::new();
    // Hoisted: `ids` hashes the registry name in `by_registry` on
    // every call, so resolving it per entry paid that lookup (plus
    // the fallback match) once per enchantment for the same slice.
    let known = reg.ids("minecraft:enchantment");
    for (key, value) in map {
        let mut entry_errors = Vec::new();
        match int_of(value) {
            None => entry_errors.push("Not a number".to_owned()),
            Some(level) if !(1..=255).contains(&level) => {
                entry_errors.push(format!("Value {level} outside of range [1:255]"));
            }
            _ => {}
        }
        let raw = key.to_string_lossy();
        match parse_identifier(&raw) {
            // An empty slice means the enchantment registry was not
            // supplied (the registry-free default), not that no
            // enchantment exists: membership is then unchecked and
            // only the id shape and level validate, exactly as
            // `registry_id` / `holder_set` treat their registries.
            // Without this, a shape-valid map such as
            // `{sharpness:5}` was the one component value rejected
            // under `Registries::default` while e.g. a
            // `minecraft:villager/variant` id passed.
            Some(id) if known.is_empty() || known.contains(&id) => {}
            Some(id) => entry_errors.push(format!(
                "Failed to get element {id} from registry minecraft:enchantment"
            )),
            None => entry_errors.push(format!("Not a valid resource location: {raw}")),
        }
        if !entry_errors.is_empty() {
            errors.extend(entry_errors);
            missed.insert(key.clone(), value.clone());
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} missed input: {}",
            errors.join("; "),
            snbt(&Tag::Compound(missed))
        ))
    }
}

/// `MinMaxBounds.Ints.CODEC`: exact int or `{min?, max?}` with `min <= max`.
fn int_bounds(t: &Tag) -> Result<(), String> {
    match t {
        Tag::Compound(c) => {
            let min = match c.get_str("min") {
                Some(v) => Some(int_of(v).ok_or("Not a number")?),
                None => None,
            };
            let max = match c.get_str("max") {
                Some(v) => Some(int_of(v).ok_or("Not a number")?),
                None => None,
            };
            if let (Some(min), Some(max)) = (min, max)
                && min > max
            {
                return Err(format!("Bounds cannot be swapped: min {min} > max {max}"));
            }
            Ok(())
        }
        _ if is_number(t) => Ok(()),
        _ => Err(either(not_map(t), "Not a number".into())),
    }
}

/// `MinMaxBounds.Doubles.CODEC`: exact double or `{min?, max?}` with `min <= max`.
fn double_bounds(t: &Tag) -> Result<(), String> {
    let double_of = |v: &Tag| -> Option<f64> {
        Some(match v {
            Tag::Byte(n) => f64::from(*n),
            Tag::Short(n) => f64::from(*n),
            Tag::Int(n) => f64::from(*n),
            Tag::Long(n) => *n as f64,
            Tag::Float(bits) => f64::from(f32::from_bits(*bits)),
            Tag::Double(bits) => f64::from_bits(*bits),
            _ => return None,
        })
    };
    match t {
        Tag::Compound(c) => {
            let min = match c.get_str("min") {
                Some(v) => Some(double_of(v).ok_or("Not a number")?),
                None => None,
            };
            let max = match c.get_str("max") {
                Some(v) => Some(double_of(v).ok_or("Not a number")?),
                None => None,
            };
            if let (Some(min), Some(max)) = (min, max)
                && min > max
            {
                return Err(format!("Bounds cannot be swapped: min {min} > max {max}"));
            }
            Ok(())
        }
        _ if double_of(t).is_some() => Ok(()),
        _ => Err(either(not_map(t), "Not a number".into())),
    }
}

fn bool_value(t: &Tag) -> Result<(), String> {
    horizon_items::item_data::component_bool(t)
        .map(|_| ())
        .ok_or_else(|| "Not a number".into())
}

fn string_value(t: &Tag) -> Result<(), String> {
    if matches!(t, Tag::String(_)) {
        Ok(())
    } else {
        Err("Not a string".into())
    }
}

fn list_elements<'a>(t: &'a Tag, elem_name: &str) -> Result<&'a [Tag], String> {
    match t {
        Tag::List(items) => Ok(items.as_slice()),
        Tag::ByteArray(items) if items.is_empty() => Ok(&[]),
        Tag::IntArray(items) if items.is_empty() => Ok(&[]),
        Tag::LongArray(items) if items.is_empty() => Ok(&[]),
        Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => Err(elem_name.into()),
        _ => Err("Not a list".into()),
    }
}

/// `HolderSetCodec`: `"#tag"`, `"id"`, or `["id", ...]`.
fn holder_set(t: &Tag, registry: &str, reg: &Registries) -> Result<(), String> {
    // Hoisted out of `check_id`: `ids`/`tags` hash the registry
    // name in `by_registry` per call, and the list form checks one
    // id per element against the same two slices.
    let known = reg.ids(registry);
    let tags = reg.tags(registry);
    let check_id = |raw: &str| -> Result<(), String> {
        let id =
            parse_identifier(raw).ok_or_else(|| format!("Not a valid resource location: {raw}"))?;
        if !known.is_empty() && !known.iter().any(|k| k == &id) {
            return Err(format!(
                "Failed to get element {id} from registry {registry}"
            ));
        }
        Ok(())
    };
    match t {
        Tag::String(value) => {
            let text = String::from_utf16(&value.0)
                .map_err(|_| "Not a valid resource location".to_owned())?;
            if let Some(tag_raw) = text.strip_prefix('#') {
                let tag = parse_identifier(tag_raw)
                    .ok_or_else(|| format!("Not a valid resource location: {tag_raw}"))?;
                if !tags.is_empty() && !tags.iter().any(|k| k == &tag) {
                    return Err(format!("Unknown tag #{tag} in registry {registry}"));
                }
                Ok(())
            } else {
                check_id(&text)
            }
        }
        Tag::List(items) => {
            for item in items {
                let Tag::String(value) = item else {
                    return Err("Not a string".into());
                };
                let text = String::from_utf16(&value.0)
                    .map_err(|_| "Not a valid resource location".to_owned())?;
                check_id(&text)?;
            }
            Ok(())
        }
        Tag::ByteArray(v) if v.is_empty() => Ok(()),
        Tag::IntArray(v) if v.is_empty() => Ok(()),
        Tag::LongArray(v) if v.is_empty() => Ok(()),
        _ => Err(format!("Not a string or list: {}", snbt(t))),
    }
}

/// `CollectionPredicate.codec(elementCodec)`: `{contains?, count?, size?}`.
fn collection_predicate(
    t: &Tag,
    elem_check: &dyn Fn(&Tag) -> Result<(), String>,
) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(contains) = c.get_str("contains") {
        for elem in list_elements(contains, "Invalid collection predicate entry")? {
            elem_check(elem)?;
        }
    }
    if let Some(counts) = c.get_str("count") {
        for entry in list_elements(counts, "Not a map")? {
            let Tag::Compound(ec) = entry else {
                return Err(not_map(entry));
            };
            let test = ec
                .get_str("test")
                .ok_or_else(|| format!("No key test in {}", snbt(entry)))?;
            elem_check(test)?;
            let count = ec
                .get_str("count")
                .ok_or_else(|| format!("No key count in {}", snbt(entry)))?;
            int_bounds(count)?;
        }
    }
    if let Some(size) = c.get_str("size") {
        int_bounds(size)?;
    }
    Ok(())
}

fn firework_explosion_predicate(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(shape) = c.get_str("shape") {
        string_enum(
            shape,
            &["small_ball", "large_ball", "star", "creeper", "burst"],
        )?;
    }
    if let Some(twinkle) = c.get_str("has_twinkle") {
        bool_value(twinkle)?;
    }
    if let Some(trail) = c.get_str("has_trail") {
        bool_value(trail)?;
    }
    Ok(())
}

fn firework_explosion_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let shape = c
        .get_str("shape")
        .ok_or_else(|| format!("No key shape in {}", snbt(t)))?;
    string_enum(
        shape,
        &["small_ball", "large_ball", "star", "creeper", "burst"],
    )?;
    for key in ["colors", "fade_colors"] {
        if let Some(list) = c.get_str(key) {
            match list {
                Tag::IntArray(_) | Tag::ByteArray(_) | Tag::LongArray(_) => {}
                Tag::List(items) => {
                    for item in items {
                        if int_of(item).is_none() {
                            return Err("Not a number".into());
                        }
                    }
                }
                _ => return Err("Not a list".into()),
            }
        }
    }
    if let Some(trail) = c.get_str("has_trail") {
        bool_value(trail)?;
    }
    if let Some(twinkle) = c.get_str("has_twinkle") {
        bool_value(twinkle)?;
    }
    Ok(())
}

fn fireworks_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(flight) = c.get_str("flight_duration") {
        let v = int_of(flight).ok_or("Not a number")?;
        if !(0..=255).contains(&v) {
            return Err(format!("Value must be unsigned byte: {v}"));
        }
    }
    if let Some(explosions) = c.get_str("explosions") {
        let items = list_elements(explosions, "Not a map")?;
        if items.len() > 256 {
            return Err(format!(
                "List is too long: {}, expected range [0-256]",
                items.len()
            ));
        }
        for item in items {
            firework_explosion_component(item)?;
        }
    }
    Ok(())
}

fn registry_id(t: &Tag, registry: &str, reg: &Registries) -> Result<(), String> {
    let normalized = identifier_value(t)?;
    let Tag::String(id) = normalized else {
        unreachable!("identifier_value returns string")
    };
    let id = id.to_string_lossy();
    let known = reg.ids(registry);
    if !known.is_empty() && !known.iter().any(|k| k == &id) {
        return Err(format!(
            "Failed to get element {id} from registry {registry}"
        ));
    }
    Ok(())
}

fn custom_data_component(t: &Tag) -> Result<(), String> {
    match t {
        Tag::Compound(_) => Ok(()),
        Tag::String(s) => match super::snbt::parse_fully(&s.to_string_lossy()) {
            Ok(Tag::Compound(_)) => Ok(()),
            Ok(other) => Err(not_map(&other)),
            Err(e) => Err(e.message.plain()),
        },
        _ => Err(either(not_map(t), "Not a string".into())),
    }
}

fn entity_data_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let id = c
        .get_str("id")
        .ok_or_else(|| format!("Expected 'id' field in {}", snbt(t)))?;
    registry_id(id, "minecraft:entity_type", reg)
}

fn lore_component(t: &Tag) -> Result<(), String> {
    let items = list_elements(t, "Invalid text component")?;
    if items.len() > 256 {
        return Err(format!(
            "List is too long: {}, expected range [0-256]",
            items.len()
        ));
    }
    for item in items {
        super::component::decode(item)?;
    }
    Ok(())
}

fn sound_event_value(t: &Tag) -> Result<(), String> {
    match t {
        Tag::String(_) => identifier_value(t).map(|_| ()),
        Tag::Compound(c) => {
            let sound_id = c
                .get_str("sound_id")
                .ok_or_else(|| format!("No key sound_id in {}", snbt(t)))?;
            identifier_value(sound_id)?;
            if let Some(range) = c.get_str("range") {
                let v = as_number(range).ok_or("Not a number")?.float_value();
                if !v.is_finite() {
                    return Err(format!("Invalid sound range: {v}"));
                }
            }
            Ok(())
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

/// `MobEffectInstance.Details.MAP_CODEC` (recursive `hidden_effect` has no `id`).
fn mob_effect_details_component(c: &Compound, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Mob effect nested too deeply".into());
    }
    if let Some(amp) = c.get_str("amplifier") {
        let v = int_of(amp).ok_or("Not a number")?;
        if !(0..=255).contains(&v) {
            return Err(format!("Value must be unsigned byte: {v}"));
        }
    }
    if let Some(dur) = c.get_str("duration")
        && int_of(dur).is_none()
    {
        return Err("Not a number".into());
    }
    for key in ["ambient", "show_particles", "show_icon"] {
        if let Some(v) = c.get_str(key) {
            bool_value(v)?;
        }
    }
    if let Some(hidden) = c.get_str("hidden_effect") {
        let Tag::Compound(hc) = hidden else {
            return Err(not_map(hidden));
        };
        mob_effect_details_component(hc, depth + 1)?;
    }
    Ok(())
}

/// `MobEffectInstance.CODEC`: required `id` plus `Details` fields.
fn mob_effect_instance_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let id = c
        .get_str("id")
        .ok_or_else(|| format!("No key id in {}", snbt(t)))?;
    registry_id(id, "minecraft:mob_effect", reg)?;
    mob_effect_details_component(c, 0)
}

fn potion_contents_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:potion", reg),
        Tag::Compound(c) => {
            if let Some(potion) = c.get_str("potion") {
                registry_id(potion, "minecraft:potion", reg)?;
            }
            if let Some(color) = c.get_str("custom_color")
                && int_of(color).is_none()
            {
                return Err("Not a number".into());
            }
            if let Some(effects) = c.get_str("custom_effects") {
                for effect in list_elements(effects, "Not a map")? {
                    mob_effect_instance_component(effect, reg)?;
                }
            }
            if let Some(name) = c.get_str("custom_name") {
                string_value(name)?;
            }
            Ok(())
        }
        _ => Err(either(not_map(t), "Not a string".into())),
    }
}

fn consume_effect_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let ty_tag = c
        .get_str("type")
        .ok_or_else(|| format!("No key type in {}", snbt(t)))?;
    let Tag::String(ty_norm) = identifier_value(ty_tag)? else {
        unreachable!("identifier_value returns string")
    };
    match ty_norm.to_string_lossy().as_str() {
        "minecraft:apply_effects" => {
            let effects = c
                .get_str("effects")
                .ok_or_else(|| format!("No key effects in {}", snbt(t)))?;
            for effect in list_elements(effects, "Not a map")? {
                mob_effect_instance_component(effect, reg)?;
            }
            if let Some(prob) = c.get_str("probability") {
                let v = as_number(prob).ok_or("Not a number")?.float_value();
                if v.is_sign_negative() || !(0.0..=1.0).contains(&v) {
                    return Err(format!("Value must be within range [0.0;1.0]: {v}"));
                }
            }
            Ok(())
        }
        "minecraft:remove_effects" => {
            let effects = c
                .get_str("effects")
                .ok_or_else(|| format!("No key effects in {}", snbt(t)))?;
            holder_set(effects, "minecraft:mob_effect", reg)
        }
        "minecraft:clear_all_effects" => Ok(()),
        "minecraft:teleport_randomly" => {
            if let Some(diam) = c.get_str("diameter") {
                let v = as_number(diam).ok_or("Not a number")?.float_value();
                if !v.is_finite() || v <= 0.0 {
                    return Err(format!("Value must be positive: {v}"));
                }
            }
            Ok(())
        }
        "minecraft:play_sound" => {
            let sound = c
                .get_str("sound")
                .ok_or_else(|| format!("No key sound in {}", snbt(t)))?;
            sound_event_value(sound)
        }
        other => Err(format!("Unknown consume effect type: {other}")),
    }
}

fn consumable_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(seconds) = c.get_str("consume_seconds") {
        potion_duration_scale(seconds)?;
    }
    if let Some(anim) = c.get_str("animation") {
        string_enum(
            anim,
            &horizon_core::use_animation::UseAnimation::NAMES,
        )?;
    }
    if let Some(sound) = c.get_str("sound") {
        sound_event_value(sound)?;
    }
    if let Some(particles) = c.get_str("has_consume_particles") {
        bool_value(particles)?;
    }
    if let Some(effects) = c.get_str("on_consume_effects") {
        for effect in list_elements(effects, "Not a map")? {
            consume_effect_component(effect, reg)?;
        }
    }
    Ok(())
}

fn death_protection_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(effects) = c.get_str("death_effects") {
        for effect in list_elements(effects, "Not a map")? {
            consume_effect_component(effect, reg)?;
        }
    }
    Ok(())
}

fn equippable_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let slot = c
        .get_str("slot")
        .ok_or_else(|| format!("No key slot in {}", snbt(t)))?;
    string_enum(
        slot,
        &horizon_core::equipment_slot::EquipmentSlot::NAMES,
    )?;
    if let Some(sound) = c.get_str("equip_sound") {
        sound_event_value(sound)?;
    }
    if let Some(asset) = c.get_str("asset_id") {
        identifier_value(asset)?;
    }
    if let Some(overlay) = c.get_str("camera_overlay") {
        identifier_value(overlay)?;
    }
    if let Some(entities) = c.get_str("allowed_entities") {
        holder_set(entities, "minecraft:entity_type", reg)?;
    }
    for key in [
        "dispensable",
        "swappable",
        "damage_on_hurt",
        "equip_on_interact",
        "can_be_sheared",
    ] {
        if let Some(v) = c.get_str(key) {
            bool_value(v)?;
        }
    }
    if let Some(sound) = c.get_str("shearing_sound") {
        sound_event_value(sound)?;
    }
    Ok(())
}

fn tool_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let rules = c
        .get_str("rules")
        .ok_or_else(|| format!("No key rules in {}", snbt(t)))?;
    for rule in list_elements(rules, "Not a map")? {
        let Tag::Compound(rc) = rule else {
            return Err(not_map(rule));
        };
        let blocks = rc
            .get_str("blocks")
            .ok_or_else(|| format!("No key blocks in {}", snbt(rule)))?;
        holder_set(blocks, "minecraft:block", reg)?;
        if let Some(speed) = rc.get_str("speed") {
            let v = as_number(speed).ok_or("Not a number")?.float_value();
            if !v.is_finite() || v <= 0.0 {
                return Err(format!("Value must be positive: {v}"));
            }
        }
        if let Some(drops) = rc.get_str("correct_for_drops") {
            bool_value(drops)?;
        }
    }
    if let Some(speed) = c.get_str("default_mining_speed") {
        // `Tool.CODEC` uses `ExtraCodecs.POSITIVE_FLOAT` here, same
        // as a rule's `speed` above: zero/negative (incl. -0.0) and
        // non-finite values reject, not just non-finite ones.
        let v = as_number(speed).ok_or("Not a number")?.float_value();
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("Value must be positive: {v}"));
        }
    }
    if let Some(dpb) = c.get_str("damage_per_block") {
        let v = int_of(dpb).ok_or("Not a number")?;
        if v < 0 {
            return Err(format!("Value must be non-negative: {v}"));
        }
    }
    if let Some(creative) = c.get_str("can_destroy_blocks_in_creative") {
        bool_value(creative)?;
    }
    Ok(())
}

fn attribute_modifiers_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    for entry in list_elements(t, "Not a map")? {
        let Tag::Compound(c) = entry else {
            return Err(not_map(entry));
        };
        let attr = c
            .get_str("type")
            .ok_or_else(|| format!("No key type in {}", snbt(entry)))?;
        registry_id(attr, "minecraft:attribute", reg)?;
        let id = c
            .get_str("id")
            .ok_or_else(|| format!("No key id in {}", snbt(entry)))?;
        identifier_value(id)?;
        let amount = c
            .get_str("amount")
            .ok_or_else(|| format!("No key amount in {}", snbt(entry)))?;
        if as_number(amount).is_none() {
            return Err("Not a number".into());
        }
        let op = c
            .get_str("operation")
            .ok_or_else(|| format!("No key operation in {}", snbt(entry)))?;
        string_enum(
            op,
            &["add_value", "add_multiplied_base", "add_multiplied_total"],
        )?;
        if let Some(slot) = c.get_str("slot") {
            string_enum(
                slot,
                &horizon_core::equipment_slot::EquipmentSlot::GROUP_NAMES,
            )?;
        }
        if let Some(display) = c.get_str("display") {
            let Tag::Compound(dc) = display else {
                return Err(not_map(display));
            };
            let dty = dc
                .get_str("type")
                .ok_or_else(|| format!("No key type in {}", snbt(display)))?;
            string_enum(dty, &["default", "hidden", "override"])?;
            if let Tag::String(s) = dty
                && s.to_string_lossy() == "override"
            {
                let value = dc
                    .get_str("value")
                    .ok_or_else(|| format!("No key value in {}", snbt(display)))?;
                super::component::decode(value)?;
            }
        }
    }
    Ok(())
}

fn filterable_string(t: &Tag, max_len: usize) -> Result<(), String> {
    let check_str = |v: &Tag| -> Result<(), String> {
        let Tag::String(s) = v else {
            return Err("Not a string".into());
        };
        if s.0.len() > max_len {
            return Err(format!("String too long: {} > {max_len}", s.0.len()));
        }
        Ok(())
    };
    match t {
        Tag::String(_) => check_str(t),
        Tag::Compound(c) => {
            let raw = c
                .get_str("raw")
                .ok_or_else(|| format!("No key raw in {}", snbt(t)))?;
            check_str(raw)?;
            if let Some(filtered) = c.get_str("filtered") {
                check_str(filtered)?;
            }
            Ok(())
        }
        _ => Err(either(not_map(t), "Not a string".into())),
    }
}

fn writable_book_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(pages) = c.get_str("pages") {
        let items = list_elements(pages, "Not a string")?;
        if items.len() > 100 {
            return Err(format!(
                "List is too long: {}, expected range [0-100]",
                items.len()
            ));
        }
        for page in items {
            filterable_string(page, 1024)?;
        }
    }
    Ok(())
}

fn written_book_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let title = c
        .get_str("title")
        .ok_or_else(|| format!("No key title in {}", snbt(t)))?;
    filterable_string(title, 32)?;
    let author = c
        .get_str("author")
        .ok_or_else(|| format!("No key author in {}", snbt(t)))?;
    string_value(author)?;
    if let Some(generation) = c.get_str("generation") {
        let v = int_of(generation).ok_or("Not a number")?;
        if !(0..=3).contains(&v) {
            return Err(format!("Value must be within range [0;3]: {v}"));
        }
    }
    if let Some(pages) = c.get_str("pages") {
        // `WrittenBookContent.CODEC` caps pages at 100, the same
        // `listOf(100)` the writable book above enforces; without
        // this a 101-page written book encoded where vanilla (and
        // the loot page cap) reject it.
        let pages = list_elements(pages, "Invalid text component")?;
        if pages.len() > 100 {
            return Err(format!(
                "List is too long: {}, expected range [0-100]",
                pages.len()
            ));
        }
        for page in pages {
            if let Tag::Compound(pc) = page
                && let Some(raw) = pc.get_str("raw")
            {
                super::component::decode(raw)?;
                if let Some(filtered) = pc.get_str("filtered") {
                    super::component::decode(filtered)?;
                }
            } else {
                super::component::decode(page)?;
            }
        }
    }
    if let Some(resolved) = c.get_str("resolved") {
        bool_value(resolved)?;
    }
    Ok(())
}

fn suspicious_stew_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    for entry in list_elements(t, "Not a map")? {
        let Tag::Compound(c) = entry else {
            return Err(not_map(entry));
        };
        let id = c
            .get_str("id")
            .ok_or_else(|| format!("No key id in {}", snbt(entry)))?;
        registry_id(id, "minecraft:mob_effect", reg)?;
        if let Some(dur) = c.get_str("duration")
            && int_of(dur).is_none()
        {
            return Err("Not a number".into());
        }
    }
    Ok(())
}

fn banner_patterns_component(t: &Tag) -> Result<(), String> {
    for entry in list_elements(t, "Not a map")? {
        let Tag::Compound(c) = entry else {
            return Err(not_map(entry));
        };
        let pattern = c
            .get_str("pattern")
            .ok_or_else(|| format!("No key pattern in {}", snbt(entry)))?;
        match pattern {
            Tag::String(_) => identifier_value(pattern).map(|_| ())?,
            Tag::Compound(pc) => {
                let asset = pc
                    .get_str("asset_id")
                    .ok_or_else(|| format!("No key asset_id in {}", snbt(pattern)))?;
                identifier_value(asset)?;
                let key = pc
                    .get_str("translation_key")
                    .ok_or_else(|| format!("No key translation_key in {}", snbt(pattern)))?;
                string_value(key)?;
            }
            _ => return Err(either("Not a string".into(), not_map(pattern))),
        }
        let color = c
            .get_str("color")
            .ok_or_else(|| format!("No key color in {}", snbt(entry)))?;
        dye_color(color)?;
    }
    Ok(())
}

fn pot_decorations_component(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for side in ["back", "left", "right", "front"] {
        if let Some(item) = c.get_str(side) {
            item_template_component(item, reg, depth)?;
        }
    }
    Ok(())
}

fn trim_material_holder(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:trim_material", reg),
        Tag::Compound(c) => {
            let palette = c
                .get_str("palette_id")
                .ok_or_else(|| format!("No key palette_id in {}", snbt(t)))?;
            identifier_value(palette)?;
            let desc = c
                .get_str("description")
                .ok_or_else(|| format!("No key description in {}", snbt(t)))?;
            super::component::decode(desc)
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

fn trim_pattern_holder(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:trim_pattern", reg),
        Tag::Compound(c) => {
            let asset = c
                .get_str("asset_id")
                .ok_or_else(|| format!("No key asset_id in {}", snbt(t)))?;
            identifier_value(asset)?;
            let desc = c
                .get_str("description")
                .ok_or_else(|| format!("No key description in {}", snbt(t)))?;
            super::component::decode(desc)?;
            if let Some(decal) = c.get_str("decal") {
                bool_value(decal)?;
            }
            Ok(())
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

fn trim_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let material = c
        .get_str("material")
        .ok_or_else(|| format!("No key material in {}", snbt(t)))?;
    trim_material_holder(material, reg)?;
    let pattern = c
        .get_str("pattern")
        .ok_or_else(|| format!("No key pattern in {}", snbt(t)))?;
    trim_pattern_holder(pattern, reg)
}

fn instrument_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:instrument", reg),
        Tag::Compound(c) => {
            let sound = c
                .get_str("sound_event")
                .ok_or_else(|| format!("No key sound_event in {}", snbt(t)))?;
            sound_event_value(sound)?;
            let use_dur = c
                .get_str("use_duration")
                .ok_or_else(|| format!("No key use_duration in {}", snbt(t)))?;
            let dur = as_number(use_dur).ok_or("Not a number")?.float_value();
            if !dur.is_finite() || dur <= 0.0 {
                return Err(format!("Value must be positive: {dur}"));
            }
            let range = c
                .get_str("range")
                .ok_or_else(|| format!("No key range in {}", snbt(t)))?;
            let r = as_number(range).ok_or("Not a number")?.float_value();
            if !r.is_finite() || r <= 0.0 {
                return Err(format!("Value must be positive: {r}"));
            }
            let desc = c
                .get_str("description")
                .ok_or_else(|| format!("No key description in {}", snbt(t)))?;
            super::component::decode(desc)
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

fn repairable_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let items = c
        .get_str("items")
        .ok_or_else(|| format!("No key items in {}", snbt(t)))?;
    holder_set(items, "minecraft:item", reg)
}

fn item_template_component(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Item template nested too deeply".into());
    }
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let id = c
        .get_str("id")
        .ok_or_else(|| format!("No key id in {}", snbt(t)))?;
    let Tag::String(norm_id) = identifier_value(id)? else {
        unreachable!("identifier_value returns string")
    };
    let norm_str = norm_id.to_string_lossy();
    if norm_str == "minecraft:air" {
        return Err("Item must not be minecraft:air".into());
    }
    let known_items = reg.ids("minecraft:item");
    if !known_items.is_empty() && !known_items.iter().any(|k| k == &norm_str) {
        return Err(format!(
            "Failed to get element {norm_str} from registry minecraft:item"
        ));
    }
    if let Some(count) = c.get_str("count") {
        let v = int_of(count).ok_or("Not a number")?;
        if !(1..=99).contains(&v) {
            return Err(format!("Value must be within range [1;99]: {v}"));
        }
    }
    if let Some(comps) = c.get_str("components") {
        let Tag::Compound(patch) = comps else {
            return Err(not_map(comps));
        };
        for (k, v) in patch {
            let raw = k.to_string_lossy();
            if let Some(rem) = raw.strip_prefix('!') {
                let cid = parse_identifier(rem)
                    .ok_or_else(|| format!("Not a valid resource location: {rem}"))?;
                if !reg.persistent_components.is_empty()
                    && !reg.persistent_components.iter().any(|c| c == &cid)
                {
                    return Err(format!("Unknown data component type: {cid}"));
                }
                if !matches!(v, Tag::Compound(_)) {
                    return Err(not_map(v));
                }
            } else {
                let cid = parse_identifier(&raw)
                    .ok_or_else(|| format!("Not a valid resource location: {raw}"))?;
                if !reg.persistent_components.is_empty()
                    && !reg.persistent_components.iter().any(|c| c == &cid)
                {
                    return Err(format!("Unknown data component type: {cid}"));
                }
                decode_component_depth(&cid, v, reg, depth + 1)?;
            }
        }
    }
    Ok(())
}

fn item_template_list_component(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    for item in list_elements(t, "Not a map")? {
        item_template_component(item, reg, depth)?;
    }
    Ok(())
}

fn container_component(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    for entry in list_elements(t, "Not a map")? {
        let Tag::Compound(c) = entry else {
            return Err(not_map(entry));
        };
        let slot = c
            .get_str("slot")
            .ok_or_else(|| format!("No key slot in {}", snbt(entry)))?;
        let s = int_of(slot).ok_or("Not a number")?;
        if !(0..=255).contains(&s) {
            return Err(format!("Value must be within range [0;255]: {s}"));
        }
        let item = c
            .get_str("item")
            .ok_or_else(|| format!("No key item in {}", snbt(entry)))?;
        item_template_component(item, reg, depth)?;
    }
    Ok(())
}

fn bees_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    for entry in list_elements(t, "Not a map")? {
        let Tag::Compound(c) = entry else {
            return Err(not_map(entry));
        };
        let entity = c
            .get_str("entity_data")
            .ok_or_else(|| format!("No key entity_data in {}", snbt(entry)))?;
        entity_data_component(entity, reg)?;
        let ticks = c
            .get_str("ticks_in_hive")
            .ok_or_else(|| format!("No key ticks_in_hive in {}", snbt(entry)))?;
        if int_of(ticks).is_none() {
            return Err("Not a number".into());
        }
        let min_ticks = c
            .get_str("min_ticks_in_hive")
            .ok_or_else(|| format!("No key min_ticks_in_hive in {}", snbt(entry)))?;
        if int_of(min_ticks).is_none() {
            return Err("Not a number".into());
        }
    }
    Ok(())
}

/// `JukeboxPlayable.CODEC`: `{song, show_in_tooltip?}` where `song`
/// is a `Holder<JukeboxSong>` — a registry id or an inline song
/// record `{sound_event, description, length_in_seconds,
/// comparator_output?}`.
fn jukebox_playable_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    let song = c
        .get_str("song")
        .ok_or_else(|| format!("No key song in {}", snbt(t)))?;
    match song {
        Tag::String(_) => registry_id(song, "minecraft:jukebox_song", reg)?,
        Tag::Compound(sc) => {
            let sound = sc
                .get_str("sound_event")
                .ok_or_else(|| format!("No key sound_event in {}", snbt(song)))?;
            sound_event_value(sound)?;
            let desc = sc
                .get_str("description")
                .ok_or_else(|| format!("No key description in {}", snbt(song)))?;
            super::component::decode(desc)?;
            let length = sc
                .get_str("length_in_seconds")
                .ok_or_else(|| format!("No key length_in_seconds in {}", snbt(song)))?;
            let seconds = as_number(length).ok_or("Not a number")?.float_value();
            if !seconds.is_finite() || seconds <= 0.0 {
                return Err(format!("Value must be positive: {seconds}"));
            }
            if let Some(output) = sc.get_str("comparator_output") {
                let v = int_of(output).ok_or("Not a number")?;
                if !(0..=15).contains(&v) {
                    return Err(format!("Value must be within range [0;15]: {v}"));
                }
            }
        }
        _ => return Err(either("Not a string".into(), not_map(song))),
    }
    if let Some(show) = c.get_str("show_in_tooltip") {
        bool_value(show)?;
    }
    Ok(())
}

/// `DebugStickState.CODEC`: a map of block id to selected property name.
fn debug_stick_state_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for (block, property) in c {
        let raw = block.to_string_lossy();
        if parse_identifier(&raw).is_none() {
            return Err(format!("Not a valid resource location: {raw}"));
        }
        string_value(property)?;
    }
    Ok(())
}

/// `MapDecorations.CODEC`: a map of decoration name to
/// `{type, x, z, rotation}` (`MapDecoration.CODEC`, all required).
fn map_decorations_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for decoration in c.values() {
        let Tag::Compound(dc) = decoration else {
            return Err(not_map(decoration));
        };
        let ty = dc
            .get_str("type")
            .ok_or_else(|| format!("No key type in {}", snbt(decoration)))?;
        registry_id(ty, "minecraft:map_decoration_type", reg)?;
        for key in ["x", "z", "rotation"] {
            let value = dc
                .get_str(key)
                .ok_or_else(|| format!("No key {key} in {}", snbt(decoration)))?;
            if as_number(value).is_none() {
                return Err("Not a number".into());
            }
        }
    }
    Ok(())
}

/// `SignText.CODEC`: `{messages?, filtered_messages?, color?,
/// has_glowing_text?}`; each message list holds at most four text
/// components and `color` is a `DyeColor`.
fn sign_text_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for key in ["messages", "filtered_messages"] {
        if let Some(messages) = c.get_str(key) {
            let items = list_elements(messages, "Invalid text component")?;
            if items.len() > 4 {
                return Err(format!(
                    "List is too long: {}, expected range [0-4]",
                    items.len()
                ));
            }
            for message in items {
                super::component::decode(message)?;
            }
        }
    }
    if let Some(color) = c.get_str("color") {
        dye_color(color)?;
    }
    if let Some(glowing) = c.get_str("has_glowing_text") {
        bool_value(glowing)?;
    }
    Ok(())
}

/// `PaintingVariant` holder: a registry id or an inline record
/// `{asset_id, width, height, title?, author?}` whose width and
/// height are `ExtraCodecs.intRange(1, 16)`.
fn painting_variant_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:painting_variant", reg),
        Tag::Compound(c) => {
            let asset = c
                .get_str("asset_id")
                .ok_or_else(|| format!("No key asset_id in {}", snbt(t)))?;
            identifier_value(asset)?;
            for key in ["width", "height"] {
                let value = c
                    .get_str(key)
                    .ok_or_else(|| format!("No key {key} in {}", snbt(t)))?;
                let v = int_of(value).ok_or("Not a number")?;
                if !(1..=16).contains(&v) {
                    return Err(format!("Value must be within range [1;16]: {v}"));
                }
            }
            for key in ["title", "author"] {
                if let Some(value) = c.get_str(key) {
                    super::component::decode(value)?;
                }
            }
            Ok(())
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

/// `ProvidesTrimMaterial` holder: a registry id or an inline
/// `TrimMaterial` record `{asset_name, ingredient?, description}`.
fn provides_trim_material_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    match t {
        Tag::String(_) => registry_id(t, "minecraft:trim_material", reg),
        Tag::Compound(c) => {
            let asset = c
                .get_str("asset_name")
                .ok_or_else(|| format!("No key asset_name in {}", snbt(t)))?;
            identifier_value(asset)?;
            if let Some(ingredient) = c.get_str("ingredient") {
                holder_set(ingredient, "minecraft:item", reg)?;
            }
            let desc = c
                .get_str("description")
                .ok_or_else(|| format!("No key description in {}", snbt(t)))?;
            super::component::decode(desc)
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

/// `ResolvableProfile.CODEC`: a player name string, or a record
/// `{name?, id?, properties?}` where `id` is a UUID string or a
/// four-int array and each property is `{name, value, signature?}`.
fn profile_component(t: &Tag) -> Result<(), String> {
    match t {
        Tag::String(_) => Ok(()),
        Tag::Compound(c) => {
            if let Some(name) = c.get_str("name") {
                string_value(name)?;
            }
            if let Some(id) = c.get_str("id") {
                // `UUIDUtil.CODEC`, the same shape `component::uuid_tag`
                // validates for text components: the string form must
                // actually parse as a Java UUID (a bare `"bogus"` used
                // to pass), and under NbtOps the int-stream arm is any
                // collection tag of four numeric values, so byte/long
                // arrays count beside the int array and the list.
                let valid = match id {
                    Tag::String(s) => {
                        horizon_core::text::parse_java_uuid(&s.to_string_lossy()).is_some()
                    }
                    Tag::IntArray(parts) => parts.len() == 4,
                    Tag::ByteArray(parts) => parts.len() == 4,
                    Tag::LongArray(parts) => parts.len() == 4,
                    Tag::List(parts) => {
                        parts.len() == 4 && parts.iter().all(|part| int_of(part).is_some())
                    }
                    _ => false,
                };
                if !valid {
                    return Err("Invalid profile id".into());
                }
            }
            if let Some(properties) = c.get_str("properties") {
                for property in list_elements(properties, "Not a map")? {
                    let Tag::Compound(pc) = property else {
                        return Err(not_map(property));
                    };
                    for key in ["name", "value"] {
                        let value = pc
                            .get_str(key)
                            .ok_or_else(|| format!("No key {key} in {}", snbt(property)))?;
                        string_value(value)?;
                    }
                    if let Some(signature) = pc.get_str("signature") {
                        string_value(signature)?;
                    }
                }
            }
            Ok(())
        }
        _ => Err(either("Not a string".into(), not_map(t))),
    }
}

/// `BlocksAttacks.CODEC`: a record whose fields are all optional
/// (`block_delay_seconds`/`disable_cooldown_scale` are
/// `ExtraCodecs.NON_NEGATIVE_FLOAT`, `damage_reductions` a list of
/// `{horizontal_blocking_angle?, type?, base?, factor?}` records,
/// `item_damage` a `{threshold?, base?, factor?}` record,
/// `bypassed_by` a damage-type holder set, and
/// `block_sound`/`disabled_sound` sound events) — the same field
/// set Horizon's `BlocksAttacks` projection reads.
fn blocks_attacks_component(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for key in ["block_delay_seconds", "disable_cooldown_scale"] {
        if let Some(value) = c.get_str(key) {
            potion_duration_scale(value)?;
        }
    }
    if let Some(reductions) = c.get_str("damage_reductions") {
        for reduction in list_elements(reductions, "Not a map")? {
            let Tag::Compound(rc) = reduction else {
                return Err(not_map(reduction));
            };
            for key in ["horizontal_blocking_angle", "base", "factor"] {
                if let Some(value) = rc.get_str(key)
                    && as_number(value).is_none()
                {
                    return Err("Not a number".into());
                }
            }
            if let Some(types) = rc.get_str("type") {
                holder_set(types, "minecraft:damage_type", reg)?;
            }
        }
    }
    if let Some(item_damage) = c.get_str("item_damage") {
        let Tag::Compound(dc) = item_damage else {
            return Err(not_map(item_damage));
        };
        for key in ["threshold", "base", "factor"] {
            if let Some(value) = dc.get_str(key)
                && as_number(value).is_none()
            {
                return Err("Not a number".into());
            }
        }
    }
    if let Some(bypassed_by) = c.get_str("bypassed_by") {
        holder_set(bypassed_by, "minecraft:damage_type", reg)?;
    }
    for key in ["block_sound", "disabled_sound"] {
        if let Some(sound) = c.get_str(key) {
            sound_event_value(sound)?;
        }
    }
    Ok(())
}

/// `KineticWeapon.CODEC`: a record whose fields are all optional
/// (`delay_ticks` a non-negative int, `contact_cooldown_ticks` a
/// positive int, `forward_movement`/`damage_multiplier` floats,
/// `sound`/`hit_sound` sound events, and the three condition
/// records) — the same whole-component shape horizon-items'
/// kinetic timing decode stands in for at its load boundary. A
/// condition record requires `max_duration_ticks` (non-negative
/// int); its `min_speed`/`min_relative_speed` thresholds are
/// numeric when present. Unknown fields are ignored, like every
/// other record codec here.
fn kinetic_weapon_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(delay) = c.get_str("delay_ticks") {
        let v = int_of(delay).ok_or("Not a number")?;
        if v < 0 {
            return Err(format!("Value must be non-negative: {v}"));
        }
    }
    if let Some(cooldown) = c.get_str("contact_cooldown_ticks") {
        let v = int_of(cooldown).ok_or("Not a number")?;
        if v <= 0 {
            return Err(format!("Value must be positive: {v}"));
        }
    }
    for key in ["forward_movement", "damage_multiplier"] {
        if let Some(value) = c.get_str(key)
            && as_number(value).is_none()
        {
            return Err("Not a number".into());
        }
    }
    for key in ["sound", "hit_sound"] {
        if let Some(sound) = c.get_str(key) {
            sound_event_value(sound)?;
        }
    }
    for key in [
        "dismount_conditions",
        "knockback_conditions",
        "damage_conditions",
    ] {
        if let Some(condition) = c.get_str(key) {
            let Tag::Compound(cc) = condition else {
                return Err(not_map(condition));
            };
            let max_duration = cc
                .get_str("max_duration_ticks")
                .ok_or_else(|| format!("No key max_duration_ticks in {}", snbt(condition)))?;
            let v = int_of(max_duration).ok_or("Not a number")?;
            if v < 0 {
                return Err(format!("Value must be non-negative: {v}"));
            }
            for speed in ["min_speed", "min_relative_speed"] {
                if let Some(value) = cc.get_str(speed)
                    && as_number(value).is_none()
                {
                    return Err("Not a number".into());
                }
            }
        }
    }
    Ok(())
}

/// `PiercingWeapon.CODEC`: a record; the fields horizon-items
/// models are its `sound`/`hit_sound` sound events (the same pair
/// `kinetic_weapon` carries), validated when present. Unknown
/// fields are ignored, like every other record codec here.
fn piercing_weapon_component(t: &Tag) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    for key in ["sound", "hit_sound"] {
        if let Some(sound) = c.get_str(key) {
            sound_event_value(sound)?;
        }
    }
    Ok(())
}

/// `BlockPredicates.CODEC` (`can_break`/`can_place_on`): one
/// `BlockPredicate` record or a list of them. A predicate's fields
/// are all optional: `blocks` a block holder set, `state` a
/// `StatePropertiesPredicate` map (property to exact value string
/// or `{min?, max?}` string range), `nbt` a custom-data predicate,
/// and `predicates` a data-component-predicates map.
fn block_predicates_component(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Block predicate nested too deeply".into());
    }
    let predicates: &[Tag] = match t {
        Tag::List(items) => items.as_slice(),
        Tag::Compound(_) => std::slice::from_ref(t),
        Tag::ByteArray(items) if items.is_empty() => &[],
        Tag::IntArray(items) if items.is_empty() => &[],
        Tag::LongArray(items) if items.is_empty() => &[],
        _ => return Err(either(not_map(t), "Not a list".into())),
    };
    for predicate in predicates {
        let Tag::Compound(c) = predicate else {
            return Err(not_map(predicate));
        };
        if let Some(blocks) = c.get_str("blocks") {
            holder_set(blocks, "minecraft:block", reg)?;
        }
        if let Some(state) = c.get_str("state") {
            let Tag::Compound(properties) = state else {
                return Err(not_map(state));
            };
            for value in properties.values() {
                match value {
                    Tag::String(_) => {}
                    Tag::Compound(range) => {
                        for key in ["min", "max"] {
                            if let Some(bound) = range.get_str(key) {
                                string_value(bound)?;
                            }
                        }
                    }
                    _ => return Err(either("Not a string".into(), not_map(value))),
                }
            }
        }
        if let Some(nbt) = c.get_str("nbt") {
            custom_data_component(nbt)?;
        }
        if let Some(predicates) = c.get_str("predicates") {
            component_predicates_map(predicates, reg, depth)?;
        }
    }
    Ok(())
}

/// `DataComponentPredicates.CODEC`: a map of predicate type (or a
/// component type, for its existence predicate) to its value.
fn component_predicates_map(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    // Hoisted: both `ids` calls hash their registry name in
    // `by_registry`, and every map entry resolved the same two
    // slices again.
    let known_preds = reg.ids("minecraft:data_component_predicate_type");
    let known_comps = reg.ids("minecraft:data_component_type");
    for (k, v) in map {
        let raw = k.to_string_lossy();
        let id = parse_identifier(&raw)
            .ok_or_else(|| format!("Not a valid resource location: {raw}"))?;
        if !known_preds.is_empty() && !known_preds.iter().any(|p| p == &id) {
            if known_comps.iter().any(|c| c == &id) {
                decode_predicate_depth(&format!("exists:{id}"), v, reg, depth + 1)?;
                continue;
            }
            return Err(format!("Unknown data component predicate type: {id}"));
        }
        decode_predicate_depth(&id, v, reg, depth + 1)?;
    }
    Ok(())
}

fn mob_effects_predicate(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    let known = reg.ids("minecraft:mob_effect");
    for (k, v) in map {
        let raw = k.to_string_lossy();
        let id = parse_identifier(&raw)
            .ok_or_else(|| format!("Not a valid resource location: {raw}"))?;
        if !known.is_empty() && !known.iter().any(|e| e == &id) {
            return Err(format!(
                "Failed to get element {id} from registry minecraft:mob_effect"
            ));
        }
        let Tag::Compound(entry) = v else {
            return Err(not_map(v));
        };
        if let Some(amp) = entry.get_str("amplifier") {
            int_bounds(amp)?;
        }
        if let Some(dur) = entry.get_str("duration") {
            int_bounds(dur)?;
        }
        if let Some(ambient) = entry.get_str("ambient") {
            bool_value(ambient)?;
        }
        if let Some(visible) = entry.get_str("visible") {
            bool_value(visible)?;
        }
    }
    Ok(())
}

fn attribute_modifier_entry_predicate(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(attr) = c.get_str("attribute") {
        holder_set(attr, "minecraft:attribute", reg)?;
    }
    if let Some(id) = c.get_str("id") {
        identifier_value(id)?;
    }
    if let Some(amount) = c.get_str("amount") {
        double_bounds(amount)?;
    }
    if let Some(op) = c.get_str("operation") {
        string_enum(
            op,
            &["add_value", "add_multiplied_base", "add_multiplied_total"],
        )?;
    }
    if let Some(slot) = c.get_str("slot") {
        string_enum(
            slot,
            &horizon_core::equipment_slot::EquipmentSlot::GROUP_NAMES,
        )?;
    }
    Ok(())
}

fn item_predicate_tag(t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Item predicate nested too deeply".into());
    }
    let Tag::Compound(c) = t else {
        return Err(not_map(t));
    };
    if let Some(items) = c.get_str("items") {
        holder_set(items, "minecraft:item", reg)?;
    }
    if let Some(count) = c.get_str("count") {
        int_bounds(count)?;
    }
    if let Some(components) = c.get_str("components") {
        let Tag::Compound(map) = components else {
            return Err(not_map(components));
        };
        for (k, v) in map {
            let raw = k.to_string_lossy();
            let id = parse_identifier(&raw)
                .ok_or_else(|| format!("Not a valid resource location: {raw}"))?;
            if !reg.persistent_components.is_empty()
                && !reg.persistent_components.iter().any(|c| c == &id)
            {
                return Err(format!("Unknown data component type: {id}"));
            }
            // Thread the depth: `decode_component` resets it to 0,
            // so a `lock` nested in `components` (whose value is
            // another item predicate) would recurse unbounded
            // instead of hitting the depth cap above.
            decode_component_depth(&id, v, reg, depth + 1)?;
        }
    }
    if let Some(predicates) = c.get_str("predicates") {
        component_predicates_map(predicates, reg, depth)?;
    }
    Ok(())
}

/// DataComponentPredicate type codecs validated against the active registries.
fn decode_predicate_with(id: &str, t: &Tag, reg: &Registries) -> Result<(), String> {
    // A bare `component~` carries an empty typed predicate: no bound.
    if matches!(t, Tag::End) {
        return Ok(());
    }
    decode_predicate_depth(id, t, reg, 0)
}

fn decode_predicate_depth(id: &str, t: &Tag, reg: &Registries, depth: usize) -> Result<(), String> {
    if id.starts_with("exists:") {
        return match t {
            Tag::Compound(_) => Ok(()),
            _ => Err(not_map(t)),
        };
    }
    match id {
        "minecraft:count" => int_bounds(t),
        "minecraft:custom_data" => match t {
            Tag::Compound(_) => Ok(()),
            Tag::String(s) => match super::snbt::parse_fully(&s.to_string_lossy()) {
                Ok(Tag::Compound(_)) => Ok(()),
                Ok(other) => Err(not_map(&other)),
                Err(e) => Err(e.message.plain()),
            },
            _ => Err(either(not_map(t), "Not a string".into())),
        },
        "minecraft:damage" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(dur) = c.get_str("durability") {
                int_bounds(dur)?;
            }
            if let Some(dmg) = c.get_str("damage") {
                int_bounds(dmg)?;
            }
            Ok(())
        }
        "minecraft:enchantments" | "minecraft:stored_enchantments" => {
            let entries = list_elements(t, "Not a map")?;
            for entry in entries {
                let Tag::Compound(c) = entry else {
                    return Err(not_map(entry));
                };
                if let Some(ench) = c.get_str("enchantments") {
                    holder_set(ench, "minecraft:enchantment", reg)?;
                }
                if let Some(levels) = c.get_str("levels") {
                    int_bounds(levels)?;
                }
            }
            Ok(())
        }
        "minecraft:potion_contents" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(potions) = c.get_str("potions") {
                holder_set(potions, "minecraft:potion", reg)?;
            }
            if let Some(effects) = c.get_str("effects") {
                collection_predicate(effects, &|p| mob_effects_predicate(p, reg))?;
            }
            Ok(())
        }
        "minecraft:container" | "minecraft:bundle_contents" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(items) = c.get_str("items") {
                collection_predicate(items, &|p| item_predicate_tag(p, reg, depth + 1))?;
            }
            Ok(())
        }
        "minecraft:firework_explosion" => firework_explosion_predicate(t),
        "minecraft:fireworks" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(explosions) = c.get_str("explosions") {
                collection_predicate(explosions, &firework_explosion_predicate)?;
            }
            if let Some(flight) = c.get_str("flight_duration") {
                int_bounds(flight)?;
            }
            Ok(())
        }
        "minecraft:writable_book_content" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(pages) = c.get_str("pages") {
                collection_predicate(pages, &string_value)?;
            }
            Ok(())
        }
        "minecraft:written_book_content" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(pages) = c.get_str("pages") {
                collection_predicate(pages, &super::component::decode)?;
            }
            if let Some(author) = c.get_str("author") {
                string_value(author)?;
            }
            if let Some(title) = c.get_str("title") {
                string_value(title)?;
            }
            if let Some(generation) = c.get_str("generation") {
                int_bounds(generation)?;
            }
            if let Some(resolved) = c.get_str("resolved") {
                bool_value(resolved)?;
            }
            Ok(())
        }
        "minecraft:attribute_modifiers" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(modifiers) = c.get_str("modifiers") {
                collection_predicate(modifiers, &|e| attribute_modifier_entry_predicate(e, reg))?;
            }
            Ok(())
        }
        "minecraft:trim" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(material) = c.get_str("material") {
                holder_set(material, "minecraft:trim_material", reg)?;
            }
            if let Some(pattern) = c.get_str("pattern") {
                holder_set(pattern, "minecraft:trim_pattern", reg)?;
            }
            Ok(())
        }
        "minecraft:jukebox_playable" => {
            let Tag::Compound(c) = t else {
                return Err(not_map(t));
            };
            if let Some(song) = c.get_str("song") {
                holder_set(song, "minecraft:jukebox_song", reg)?;
            }
            Ok(())
        }
        "minecraft:villager/variant" => holder_set(t, "minecraft:villager_type", reg),
        _ => Ok(()),
    }
}

// ---- ItemParser -------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum ISugg {
    Nothing,
    Item,
    StartComponents,
    ComponentAssignmentOrRemoval,
    Component,
    Assignment,
    NextOrEndComponents,
}

struct ItemState<'r, 'a> {
    reader: &'r mut Reader<'a>,
    reg: &'r Registries,
    sugg: ISugg,
}
impl ItemState<'_, '_> {
    fn parse(&mut self) -> CmdResult<ItemInput> {
        self.sugg = ISugg::Item;
        let cursor = self.reader.cursor;
        let id = read_identifier(self.reader)?;
        if !self.reg.ids("minecraft:item").contains(&id) {
            self.reader.cursor = cursor;
            return Err(CommandError::tr_at(
                "argument.item.id.invalid",
                &[&id],
                self.reader,
            ));
        }
        self.sugg = ISugg::StartComponents;
        let mut components = None;
        if self.reader.can_read() && self.reader.peek() == '[' {
            self.sugg = ISugg::Nothing;
            let start = self.reader.cursor;
            self.read_components()?;
            components = Some(self.reader.string[start..self.reader.cursor].to_owned());
        }
        Ok(ItemInput {
            id,
            tag: false,
            any: false,
            components,
        })
    }
    fn component_type(&mut self) -> CmdResult<String> {
        if !self.reader.can_read() {
            return Err(CommandError::tr_at(
                "arguments.item.component.expected",
                &[],
                self.reader,
            ));
        }
        let cursor = self.reader.cursor;
        let id = read_identifier(self.reader)?;
        if self.reg.persistent_components.contains(&id) {
            return Ok(id);
        }
        self.reader.cursor = cursor;
        Err(CommandError::tr_at(
            "arguments.item.component.unknown",
            &[&id],
            self.reader,
        ))
    }
    fn read_components(&mut self) -> CmdResult<()> {
        self.reader.expect('[')?;
        // Skip before the loop test so a whitespace-only list
        // (`stone[ ]`) ends like `stone[]`: checking `peek() != ']'`
        // first entered the loop on the space, skipped it, and then
        // failed `component_type` on the `]` itself, while
        // `stone[ damage=1]` and `stone[damage=1 ]` parsed fine.
        self.reader.skip_whitespace();
        self.sugg = ISugg::ComponentAssignmentOrRemoval;
        let mut visited: Vec<String> = Vec::new();
        while self.reader.can_read() && self.reader.peek() != ']' {
            self.reader.skip_whitespace();
            if self.reader.can_read() && self.reader.peek() == '!' {
                self.reader.skip();
                self.sugg = ISugg::Component;
                let ty = self.component_type()?;
                if visited.contains(&ty) {
                    return Err(CommandError::tr(
                        "arguments.item.component.repeated",
                        &[&ty],
                    ));
                }
                visited.push(ty);
                self.sugg = ISugg::Nothing;
                self.reader.skip_whitespace();
            } else {
                let ty = self.component_type()?;
                if visited.contains(&ty) {
                    return Err(CommandError::tr(
                        "arguments.item.component.repeated",
                        &[&ty],
                    ));
                }
                self.sugg = ISugg::Assignment;
                self.reader.skip_whitespace();
                self.reader.expect('=')?;
                self.sugg = ISugg::Nothing;
                self.reader.skip_whitespace();
                let cursor = self.reader.cursor;
                let tag = super::snbt::parse_tag_argument(self.reader)?;
                if let Err(m) = decode_component(&ty, &tag, self.reg) {
                    self.reader.cursor = cursor;
                    return Err(CommandError::tr_at(
                        "arguments.item.component.malformed",
                        &[&ty, &m],
                        self.reader,
                    ));
                }
                // Recorded only now, after the decode that still
                // borrows `ty` (and returns on failure, when
                // `visited` is dropped anyway): moving it in here
                // instead of `visited.push(ty.clone())` before the
                // `=` saves one string allocation per component.
                // `visited` is only consulted at the top of the
                // next iteration, so the repeat check is unchanged.
                visited.push(ty);
                self.reader.skip_whitespace();
            }
            self.sugg = ISugg::NextOrEndComponents;
            if !self.reader.can_read() || self.reader.peek() != ',' {
                break;
            }
            self.reader.skip();
            self.reader.skip_whitespace();
            self.sugg = ISugg::ComponentAssignmentOrRemoval;
            // A comma must be followed by another component: without
            // the `]` check the loop condition exits on `]` and a
            // trailing comma (`stone[damage=1,]`) is silently accepted.
            if !self.reader.can_read() || self.reader.peek() == ']' {
                return Err(CommandError::tr_at(
                    "arguments.item.component.expected",
                    &[],
                    self.reader,
                ));
            }
        }
        self.reader.expect(']')?;
        self.sugg = ISugg::Nothing;
        Ok(())
    }
    fn suggest_component(&self, b: &mut SuggestionsBuilder, suffix: &str) {
        let contents = b.remaining_lower();
        for id in &self.reg.persistent_components {
            let matched = if contents.contains(':') {
                super::args::matches_sub_str(&contents, id)
            } else {
                let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
                super::args::matches_sub_str(&contents, ns)
                    || super::args::matches_sub_str(&contents, path)
            };
            if matched {
                b.suggest(format!("{id}{suffix}"));
            }
        }
    }
    fn fill(&self, builder: &mut SuggestionsBuilder) {
        let mut b = builder.offset(self.reader.cursor);
        let empty = b.remaining().is_empty();
        match self.sugg {
            ISugg::Nothing => {}
            ISugg::Item => suggest_resources(&mut b, self.reg.ids("minecraft:item"), ""),
            ISugg::StartComponents => {
                if empty {
                    b.suggest("[");
                }
            }
            ISugg::ComponentAssignmentOrRemoval => {
                b.suggest("!");
                self.suggest_component(&mut b, "=");
            }
            ISugg::Component => self.suggest_component(&mut b, ""),
            ISugg::Assignment => {
                if empty {
                    b.suggest("=");
                }
            }
            ISugg::NextOrEndComponents => {
                if empty {
                    b.suggest(",");
                    b.suggest("]");
                }
            }
        }
        builder.add(b);
    }
}

/// ItemArgument.parse (ItemParser.parse; the reader is rewound on errors).
pub(crate) fn parse_stack(reader: &mut Reader, reg: &Registries) -> CmdResult<ItemInput> {
    let cursor = reader.cursor;
    let r = ItemState {
        reader,
        reg,
        sugg: ISugg::Nothing,
    }
    .parse();
    if r.is_err() {
        reader.cursor = cursor;
    }
    r
}
/// ItemParser.fillSuggestions.
pub(crate) fn suggest_stack(builder: &mut SuggestionsBuilder, reg: &Registries) {
    let mut reader = Reader {
        string: builder.input,
        cursor: builder.start,
    };
    let mut state = ItemState {
        reader: &mut reader,
        reg,
        sugg: ISugg::Nothing,
    };
    let _ = state.parse();
    state.fill(builder);
}

// ---- ItemPredicateArgument ------------------------------------------------

#[derive(Clone, Debug)]
enum TypeRes {
    Item(String),
    Tag(String),
}
#[derive(Clone, Debug)]
enum IV {
    Id(String),
    Type(Option<TypeRes>),
    Elem(TypeRes),
    Unit,
    Test,
    Comp(String),
    Pred(String),
    Tag(Tag),
    List(Vec<IV>),
}
impl Value for IV {
    fn list(items: Vec<Self>) -> Self {
        IV::List(items)
    }
}

fn reg<'a>(state: &State<'a, IV>) -> &'a Registries {
    state
        .ctx
        .and_then(|c| c.downcast_ref::<Registries>())
        .expect("item predicate grammar needs the registries")
}

/// IdentifierParseRule: skip whitespace, a non-empty identifier (no error).
fn id_rule(state: &mut State<IV>) -> Option<IV> {
    let mut r = state.reader();
    r.skip_whitespace();
    let start = r.cursor;
    while r.can_read() && is_id_char(r.peek()) {
        r.skip();
    }
    let raw = &r.string[start..r.cursor];
    let id = if raw.is_empty() {
        None
    } else {
        parse_identifier(raw)
    };
    match id {
        Some(id) => {
            state.set_reader(&r);
            Some(IV::Id(id))
        }
        None => {
            r.cursor = start;
            state.set_reader(&r);
            None
        }
    }
}

/// ResourceLookupRule: an identifier validated by `validate`.
///
/// `possible` builds the suggestion list and is only called on a
/// failed lookup: the callers' lists are whole registries (every
/// item id, every item tag, every component type), so building one
/// eagerly cloned thousands of strings on every parse attempt --
/// including the successful ones, and including each alternative
/// the packrat grammar tries while completing a command -- only to
/// drop it unused when validation passed.
fn lookup(
    state: &mut State<IV>,
    id_rule: usize,
    possible: &dyn Fn() -> Rc<Vec<String>>,
    validate: &dyn Fn(&str, &Reader) -> Result<IV, CommandError>,
) -> Option<IV> {
    let mut r = state.reader();
    r.skip_whitespace();
    state.set_reader(&r);
    let mark = state.cursor;
    match state.parse(id_rule) {
        Some(IV::Id(id)) => match validate(&id, &state.reader()) {
            Ok(v) => Some(v),
            Err(e) => {
                state.store(mark, Sugg::Resources(possible()), Reason::Error(e));
                None
            }
        },
        _ => {
            state.store(
                mark,
                Sugg::Resources(possible()),
                Reason::Delayed("argument.id.invalid", Vec::new()),
            );
            None
        }
    }
}

fn predicate_grammar() -> Grammar<IV> {
    let mut g: Grammar<IV> = Grammar::new();
    let id = g.put_custom("id", id_rule);
    let ty = g.named("type");
    let conditions = g.named("conditions");
    let ty2 = g.named("type");
    g.put_term(
        "top",
        alt(vec![
            seq(vec![ty, ch('['), Term::Cut, opt(conditions), ch(']')]),
            ty2,
        ]),
        |s| {
            let mut out = Vec::new();
            if let Some(t) = s.scope.get("type") {
                out.push(t);
            }
            if let Some(IV::List(c)) = s.scope.get("conditions") {
                out.extend(c);
            }
            Some(IV::List(out))
        },
    );
    let element = g.named("element_type");
    let tag = g.named("tag_type");
    let any = g.named("any_type");
    g.put_term(
        "type",
        alt(vec![element, seq(vec![ch('#'), Term::Cut, tag]), any]),
        |s| {
            Some(IV::Type(
                match s.scope.get_any(&["element_type", "tag_type"]) {
                    Some(IV::Elem(t)) => Some(t),
                    _ => None,
                },
            ))
        },
    );
    g.put_term("any_type", ch('*'), |_| Some(IV::Unit));
    g.put_custom("element_type", move |s| {
        let r = reg(s);
        lookup(s, id, &|| Rc::new(r.ids("minecraft:item").to_vec()), &|id, reader| {
            if r.ids("minecraft:item").iter().any(|i| i == id) {
                Ok(IV::Elem(TypeRes::Item(id.to_owned())))
            } else {
                Err(CommandError::tr_at(
                    "argument.item.id.invalid",
                    &[&id],
                    reader,
                ))
            }
        })
    });
    g.put_custom("tag_type", move |s| {
        let r = reg(s);
        lookup(s, id, &|| Rc::new(r.tags("minecraft:item").to_vec()), &|id, reader| {
            if r.tags("minecraft:item").iter().any(|i| i == id) {
                Ok(IV::Elem(TypeRes::Tag(id.to_owned())))
            } else {
                Err(CommandError::tr_at(
                    "arguments.item.tag.unknown",
                    &[&id],
                    reader,
                ))
            }
        })
    });
    let alternatives = g.named("alternatives");
    let rest = g.named("conditions");
    g.put_term(
        "conditions",
        seq(vec![alternatives, opt(seq(vec![ch(','), rest]))]),
        |s| {
            let mut out = vec![IV::Test];
            if let Some(IV::List(c)) = s.scope.get("conditions") {
                out.extend(c);
            }
            Some(IV::List(out))
        },
    );
    let term = g.named("term");
    let rest = g.named("alternatives");
    g.put_term(
        "alternatives",
        seq(vec![term, opt(seq(vec![ch('|'), rest]))]),
        |s| {
            let mut out = vec![s.scope.get("term").unwrap_or(IV::Test)];
            if let Some(IV::List(c)) = s.scope.get("alternatives") {
                out.extend(c);
            }
            Some(IV::List(out))
        },
    );
    let test = g.named("test");
    let negation = g.named("negation");
    g.put_term("term", alt(vec![test, seq(vec![ch('!'), negation])]), |s| {
        s.scope.get_any(&["test", "negation"])
    });
    let test = g.named("test");
    g.put_term("negation", test, |_| Some(IV::Test));
    let comp = g.named("component_type");
    let tag_a = g.named("tag");
    let pred = g.named("predicate_type");
    let tag_b = g.named("tag");
    let comp2 = g.named("component_type");
    g.put_term(
        "test",
        alt(vec![
            seq(vec![comp, ch('='), Term::Cut, tag_a]),
            seq(vec![pred, ch('~'), Term::Cut, opt(tag_b)]),
            comp2,
        ]),
        |s| {
            let value = match s.scope.get("tag") {
                Some(IV::Tag(t)) => Some(t),
                _ => None,
            };
            let reader = s.reader();
            let result = if let Some(IV::Pred(p)) = s.scope.get("predicate_type") {
                decode_predicate_with(&p, value.as_ref().unwrap_or(&Tag::End), reg(s)).map_err(
                    |m| {
                        let display = p.strip_prefix("exists:").unwrap_or(&p);
                        CommandError::tr_at(
                            "arguments.item.predicate.malformed",
                            &[&display, &m],
                            &reader,
                        )
                    },
                )
            } else if let (Some(IV::Comp(c)), Some(v)) = (s.scope.get("component_type"), value) {
                decode_component(&c, &v, reg(s)).map_err(|m| {
                    CommandError::tr_at("arguments.item.component.malformed", &[&c, &m], &reader)
                })
            } else {
                Ok(())
            };
            match result {
                Ok(()) => Some(IV::Test),
                Err(e) => {
                    s.store(s.cursor, Sugg::Empty, Reason::Error(e));
                    None
                }
            }
        },
    );
    g.put_custom("component_type", move |s| {
        let r = reg(s);
        let possible = || {
            let mut list = vec!["minecraft:count".to_owned()];
            list.extend(r.persistent_components.iter().cloned());
            Rc::new(list)
        };
        lookup(s, id, &possible, &|id, reader| {
            if id == "minecraft:count" {
                return Ok(IV::Comp(id.to_owned()));
            }
            let known = r
                .ids("minecraft:data_component_type")
                .iter()
                .any(|c| c == id);
            if known && r.persistent_components.iter().any(|c| c == id) {
                Ok(IV::Comp(id.to_owned()))
            } else {
                Err(CommandError::tr_at(
                    "arguments.item.component.unknown",
                    &[&id],
                    reader,
                ))
            }
        })
    });
    g.put_custom("predicate_type", move |s| {
        let r = reg(s);
        let possible = || {
            let mut list = vec!["minecraft:count".to_owned()];
            list.extend(
                r.ids("minecraft:data_component_predicate_type")
                    .iter()
                    .cloned(),
            );
            Rc::new(list)
        };
        lookup(s, id, &possible, &|id, reader| {
            if id == "minecraft:count"
                || r.ids("minecraft:data_component_predicate_type")
                    .iter()
                    .any(|c| c == id)
            {
                return Ok(IV::Pred(id.to_owned()));
            }
            if r.ids("minecraft:data_component_type")
                .iter()
                .any(|c| c == id)
            {
                // A component existence predicate (decodes Unit).
                return Ok(IV::Pred(format!("exists:{id}")));
            }
            Err(CommandError::tr_at(
                "arguments.item.predicate.unknown",
                &[&id],
                reader,
            ))
        })
    });
    g.put_custom("tag", |s| super::snbt::rule_in(s, IV::Tag));
    g.top = g.id("top");
    g
}

thread_local! {
    static PREDICATE: Grammar<IV> = predicate_grammar();
}
/// ItemPredicateArgument.parse.
pub(crate) fn parse_predicate(reader: &mut Reader, reg: &Registries) -> CmdResult<ItemInput> {
    let start = reader.cursor;
    let result = PREDICATE.with(|g| g.parse_for_commands_with(reader, Some(reg)))?;
    let IV::List(items) = result else {
        return Err(CommandError::tr_at("argument.id.invalid", &[], reader));
    };
    let text = &reader.string[start..reader.cursor];
    let (id, tag, any) = match items.first() {
        Some(IV::Type(Some(TypeRes::Item(i)))) => (i.clone(), false, false),
        Some(IV::Type(Some(TypeRes::Tag(t)))) => (t.clone(), true, false),
        _ => ("*".to_owned(), false, true),
    };
    let components = text.find('[').map(|i| text[i..].to_owned());
    Ok(ItemInput {
        id,
        tag,
        any,
        components,
    })
}
/// ItemPredicateArgument.listSuggestions.
pub(crate) fn suggest_predicate(builder: &mut SuggestionsBuilder, reg: &Registries) {
    PREDICATE.with(|g| g.parse_for_suggestions_with(builder, Some(reg)));
}

/// `LodestoneTracker.CODEC`: optional GlobalPos and a strict optional boolean.
fn lodestone_tracker(value: &Tag) -> Result<Tag, String> {
    let tracker = horizon_items::item_data::ingredient_components::lodestone_tracker(value)?;
    let mut fields = Compound::new();
    if let Some((dimension, pos)) = tracker.target {
        // ResourceKey.codec uses Identifier.CODEC, not a dimension registry lookup.
        let target = Tag::compound([
            ("dimension", identifier_value(dimension)?),
            ("pos", Tag::IntArray(pos.to_vec())),
        ]);
        fields.insert("target".into(), target);
    }
    if !tracker.tracked {
        fields.insert("tracked".into(), Tag::Byte(0));
    }
    Ok(Tag::Compound(fields))
}

/// `TooltipDisplay.CODEC` and `DataComponentType.CODEC`, using the live registry.
/// Test-only: the submodule is crate-private in horizon-items
/// production (see properties header); no Bedrock dispatcher
/// drives this Java codec path.
#[cfg(test)]
fn tooltip_display(value: &Tag, reg: &Registries) -> Result<Tag, String> {
    let display = horizon_items::properties::tooltip_display::TooltipDisplay::parse(value)
        .ok_or("Invalid tooltip display")?;
    let mut hidden = Vec::new();
    let known = reg.ids("minecraft:data_component_type");
    for id in display.components() {
        let tag = id.to_tag();
        let Tag::String(key) = &tag else {
            unreachable!("identifier tag")
        };
        let key = key.to_string_lossy();
        if !known.contains(&key)
            && !reg.persistent_components.contains(&key)
            && horizon_protocol::item::custom::id(&key).is_none()
        {
            return Err(format!("Unknown data component type: {key}"));
        }
        if !hidden.contains(&tag) {
            hidden.push(tag);
        }
    }
    Ok(Tag::compound([
        ("hide_tooltip", Tag::Byte(i8::from(display.hide_tooltip))),
        ("hidden_components", Tag::List(hidden)),
    ]))
}

/// `SeededContainerLoot.CODEC`: a resource key (not a registry lookup) and a long.
fn container_loot(value: &Tag) -> Result<Tag, String> {
    let (table, seed) =
        horizon_items::item_data::ingredient_components::container_loot_fields(value)?;
    Ok(Tag::compound([
        ("loot_table", identifier_value(table)?),
        ("seed", Tag::Long(seed)),
    ]))
}

/// Wire caps for a `CanPlaceOn`/`CanDestroy` list, shared by the
/// encode side (`bedrock_blocks_value`, which rejects past them so
/// `/give` errors like vanilla instead of stamping NBT the client
/// and the adventure gates would silently ignore) and the read
/// side (`bedrock_stack_components`, fail-closed empty past them):
/// at most 1024 entries, each normalised id fitting the wire's
/// i16 length prefix.
const BEDROCK_BLOCK_LIST_MAX: usize = 1024;
const BEDROCK_BLOCK_ID_MAX: usize = i16::MAX as usize;

/// Bedrock item token (`*`, `#tag`, `diamond[components]`) shaped into
/// Horizon's `ItemInput` record. Bedrock command syntax has no Java
/// component-predicate grammar, so the bracket tail is carried
/// verbatim for the Bedrock engine: a malformed tail (`diamond[foo`,
/// `diamond[foo]]`, `diamond[foo]bar`) must reach downstream
/// validation as written, not be silently repaired into `[foo]`.
/// `*` may carry a bracket tail too (`*[damage=5]` is still "any").
/// The former local duplicate in `src/commands.rs` (`item_input`) was
/// deleted; its only caller there was a test, so this function alone
/// is not the production-live path (that is
/// `bedrock_item_components_nbt`). Only a well-shaped identifier
/// canonicalises through `normalize`: a malformed id (empty,
/// `:diamond`, `a:b:c`, `stone blocks`, a `#*` tag) is carried
/// verbatim like the bracket tail, not repaired by `normalize`
/// into `minecraft:` / `minecraft:diamond` / `minecraft:*`, which
/// downstream validation could no longer tell from a real id --
/// the same empty-namespace / identifier-shape rejection the
/// component-key and `blocks`-entry scans below enforce.
pub fn bedrock_item_input(token: &str) -> ItemInput {
    let (tag, rest) = match token.strip_prefix('#') {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    let (id, components) = match rest.split_once('[') {
        Some((id, tail)) => (id, Some(format!("[{tail}"))),
        None => (rest, None),
    };
    if !tag && id == "*" {
        return ItemInput {
            id: String::new(),
            tag: false,
            any: true,
            components,
        };
    }
    ItemInput {
        id: if bedrock_block_id_shape(id) {
            normalize(id)
        } else {
            id.to_owned()
        },
        tag,
        any: false,
        components,
    }
}

/// Body of a JSON string whose opening quote is already consumed,
/// with escapes decoded (`\u006c` is `l`, `\n` is a newline, not
/// `n`). `bedrock_json_valid` accepts those escapes, so the key /
/// `mode` / `blocks` scans must decode them too or a valid token
/// like `{"minecraft:item_\u006cock":...}` reads as an unknown
/// component. `None` = unterminated or bad escape. A lone surrogate
/// decodes to U+FFFD, which matches no known name.
fn bedrock_json_string<I: Iterator<Item = char>>(chars: &mut I) -> Option<String> {
    // Pushback for the surrogate lookahead below: chars peeked while
    // checking for a following `\uDC00..\uDFFF` that turns out not to
    // be one still belong to this string and must be decoded, not
    // swallowed. Swallowing them could eat the closing quote (and
    // the `:` after a field name), making the scan lose the rest of
    // the string — e.g. an unknown `keep_on_death` field spelled
    // `"bogus\ud800"` would vanish from the field list and encode.
    // The buffer never holds chars past the closing quote: lookahead
    // stops at the first non-`\` char, and a `\uXXXX` lookahead is
    // itself string content, so it drains before the string ends.
    let mut pushback: Vec<char> = Vec::new();
    macro_rules! next_char {
        () => {
            if pushback.is_empty() {
                chars.next()
            } else {
                Some(pushback.remove(0))
            }
        };
    }
    macro_rules! hex4 {
        () => {{
            let mut value = 0u32;
            let mut ok = true;
            for _ in 0..4 {
                match next_char!().and_then(|c| c.to_digit(16)) {
                    Some(digit) => value = value * 16 + digit,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            ok.then_some(value)
        }};
    }
    let mut text = String::new();
    loop {
        match next_char!()? {
            '"' => return Some(text),
            '\\' => match next_char!()? {
                '"' => text.push('"'),
                '\\' => text.push('\\'),
                '/' => text.push('/'),
                'b' => text.push('\u{8}'),
                'f' => text.push('\u{c}'),
                'n' => text.push('\n'),
                'r' => text.push('\r'),
                't' => text.push('\t'),
                'u' => {
                    let hi = hex4!()?;
                    if (0xD800..0xDC00).contains(&hi) {
                        // High surrogate: only a following \uDC00..\uDFFF
                        // completes it; anything else is U+FFFD, and the
                        // peeked chars are pushed back for decoding.
                        let mut lookahead: Vec<char> = Vec::new();
                        let lo = 'lookahead: {
                            for expected in ['\\', 'u'] {
                                match chars.next() {
                                    Some(c) => {
                                        lookahead.push(c);
                                        if c != expected {
                                            break 'lookahead None;
                                        }
                                    }
                                    None => break 'lookahead None,
                                }
                            }
                            let mut value = 0u32;
                            for _ in 0..4 {
                                match chars.next() {
                                    Some(c) => {
                                        lookahead.push(c);
                                        match c.to_digit(16) {
                                            Some(digit) => value = value * 16 + digit,
                                            None => break 'lookahead None,
                                        }
                                    }
                                    None => break 'lookahead None,
                                }
                            }
                            (0xDC00..0xE000).contains(&value).then_some(value)
                        };
                        if lo.is_none() {
                            pushback.extend(lookahead);
                        }
                        match lo {
                            Some(lo) => text.push(
                                char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
                                    .unwrap_or('\u{fffd}'),
                            ),
                            None => text.push('\u{fffd}'),
                        }
                    } else {
                        text.push(char::from_u32(hi).unwrap_or('\u{fffd}'));
                    }
                }
                _ => return None,
            },
            c => text.push(c),
        }
    }
}

/// End offset (just past the closing quote) of the JSON string
/// whose opening quote is at byte `start`, validating escapes
/// exactly as [`bedrock_json_string`] does (`\"`, `\\`, `\/`,
/// `\b`, `\f`, `\n`, `\r`, `\t`, `\u` + 4 hex) but allocating
/// nothing. The component scans below walk every string in the
/// token only to track depth and find the few depth-1 keys they
/// care about; decoding each one allocated a `String` per string
/// -- up to the 1024-entry cap of block ids in a `blocks` array,
/// three times over (top-level key scan, field scan, `blocks`
/// scan) -- only to drop it. `"` and `\` are ASCII and never
/// occur inside a multi-byte UTF-8 sequence, so the byte walk
/// cannot split a character. `None` = unterminated or bad escape,
/// the same failure [`bedrock_json_string`] reports.
fn bedrock_json_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    loop {
        match *bytes.get(i)? {
            b'"' => return Some(i + 1),
            b'\\' => {
                i += 1;
                match *bytes.get(i)? {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => i += 1,
                    b'u' => {
                        if !(1..=4)
                            .all(|k| bytes.get(i + k).is_some_and(|b| b.is_ascii_hexdigit()))
                        {
                            return None;
                        }
                        i += 5;
                    }
                    _ => return None,
                }
            }
            _ => i += 1,
        }
    }
}

/// Decode the JSON string spanning `start..end` (as returned by
/// [`bedrock_json_string_end`]); only called for the depth-1 keys
/// and values a scan actually keeps.
fn bedrock_json_string_at(token: &str, start: usize, end: usize) -> Option<String> {
    bedrock_json_string(&mut token[start + 1..end].chars())
}

/// First offset at or after `i` that is not JSON whitespace. The
/// scans using this run on tokens that already passed
/// `bedrock_json_valid`, so no other whitespace can occur outside
/// a string.
fn bedrock_skip_json_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes
        .get(i)
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
    {
        i += 1;
    }
    i
}

/// The exact depth-1 `"mode": "..."` string value in a Bedrock
/// `item_lock` object, if present and unambiguous. A bare substring
/// search would also accept `lock_in_slot` appearing in an unrelated
/// string (a block id in `can_place_on`, say) or as a prefix of a
/// longer mode name; a depth-blind key search would likewise accept
/// `{"x":{"mode":"lock_in_slot"}}`. Every depth-1 `mode` occurrence
/// must agree: a duplicate with a different or non-string value is
/// rejected (`None`), not hidden behind the first occurrence.
/// `fields` is the caller's [`bedrock_component_fields`] scan of
/// the same object, so the depth-1 keys are not re-walked here.
fn bedrock_item_lock_mode(object: &str, fields: &[(String, usize)]) -> Option<String> {
    let bytes = object.as_bytes();
    let mut mode: Option<String> = None;
    for (field, value_start) in fields {
        if field != "mode" {
            continue;
        }
        if bytes.get(*value_start) != Some(&b'"') {
            return None;
        }
        let value_end = bedrock_json_string_end(bytes, *value_start)?;
        let value = bedrock_json_string_at(object, *value_start, value_end)?;
        match &mode {
            Some(first) if *first != value => return None,
            Some(_) => {}
            None => mode = Some(value),
        }
    }
    mode
}

/// Bedrock item-components JSON (`/give ... {"minecraft:item_lock":
/// {"mode":"lock_in_slot"}}`): validate the shape and the known Bedrock
/// component names and encode them as the Bedrock item-NBT root
/// compound (little-endian, ready for `ItemStack.nbt`): byte
/// `minecraft:item_lock` (1 = lock_in_slot, 2 = lock_in_inventory),
/// byte `minecraft:keep_on_death` (1), and string lists
/// `CanPlaceOn` / `CanDestroy` of normalised block ids.
/// `Ok(None)` = no components argument (or an empty object).
/// Unknown components are an error, like vanilla, instead of being
/// silently ignored. A repeated component's last occurrence wins,
/// but every occurrence still validates. Single owner, called from
/// the `/give` and `/replaceitem` production sites in
/// `src/commands.rs` (its former local `item_components_warning`
/// duplicate was deleted).
pub fn bedrock_item_components_nbt(
    token: Option<&str>,
) -> Result<Option<Vec<u8>>, String> {
    let Some(token) = token else {
        return Ok(None);
    };
    // JSON whitespace only: Unicode `trim` would also strip e.g.
    // U+00A0 around the object and accept a token vanilla's JSON
    // parser rejects as invalid.
    let token = token.trim_matches([' ', '\t', '\n', '\r']);
    if !(token.starts_with('{') && token.ends_with('}')) || !bedrock_json_valid(token) {
        return Err(format!("Invalid components JSON: {token}"));
    }
    // An empty object (any inner whitespace) is no components argument.
    if token[1..token.len() - 1].trim().is_empty() {
        return Ok(None);
    }
    const KNOWN: &[&str] = &[
        "minecraft:item_lock",
        "minecraft:keep_on_death",
        "minecraft:can_place_on",
        "minecraft:can_destroy",
    ];
    // Top-level keys: quoted strings at brace depth 1 followed by ':'.
    // Nested keys (mode/blocks) sit deeper. Strings are skipped at every
    // depth (escape-aware) so braces/brackets inside a string value do
    // not corrupt the depth, closers must match their opener, and
    // nothing but whitespace may follow the outer closing brace.
    // Every top-level occurrence (key, object-valued, value byte offset),
    // including duplicates: a repeated key must validate too, not hide
    // behind its first occurrence.
    // Strings are skipped by byte offset (`bedrock_json_string_end`)
    // and only a depth-1 string actually followed by ':' is decoded:
    // a `blocks` array's ids are walked, not allocated, here.
    let mut occurrences: Vec<(String, bool, usize)> = Vec::new();
    let mut stack: Vec<u8> = Vec::new();
    let mut closed = false;
    let bytes = token.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if closed {
            if !matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
                return Err(format!("Invalid components JSON: {token}"));
            }
            i += 1;
            continue;
        }
        match bytes[i] {
            b'{' | b'[' => {
                stack.push(bytes[i]);
                i += 1;
            }
            b'}' | b']' => {
                let opener = if bytes[i] == b'}' { b'{' } else { b'[' };
                if stack.pop() != Some(opener) {
                    return Err(format!("Invalid components JSON: {token}"));
                }
                closed = stack.is_empty();
                i += 1;
            }
            b'"' => {
                let Some(end) = bedrock_json_string_end(bytes, i) else {
                    return Err(format!("Invalid components JSON: {token}"));
                };
                if stack.len() == 1 {
                    // A key is followed by ':' (any whitespace), then its
                    // value; every known Bedrock component is object-valued.
                    let colon = bedrock_skip_json_ws(bytes, end);
                    if bytes.get(colon) == Some(&b':') {
                        let value_start = bedrock_skip_json_ws(bytes, colon + 1);
                        let object_value = bytes.get(value_start) == Some(&b'{');
                        let Some(text) = bedrock_json_string_at(token, i, end) else {
                            return Err(format!("Invalid components JSON: {token}"));
                        };
                        occurrences.push((text, object_value, value_start));
                    }
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    if !closed || occurrences.is_empty() {
        return Err(format!("Invalid components JSON: {token}"));
    }
    let mut item_lock: Option<i8> = None;
    let mut keep_on_death = false;
    let mut can_place_on: Option<Vec<String>> = None;
    let mut can_destroy: Option<Vec<String>> = None;
    for (key, object_value, value_start) in &occurrences {
        // The vanilla namespace may be omitted in Bedrock component
        // JSON (`{"item_lock":...}` is `minecraft:item_lock`, as in
        // the vanilla `/give` examples), so a bare name canonicalises
        // through `normalize` below. An empty namespace (`:item_lock`)
        // is not that omission and stays unknown.
        if key.starts_with(':') {
            return Err(format!("Unknown item component: {key}"));
        }
        // `normalized` lower-cases ASCII-only (and borrows an
        // already-canonical key instead of allocating twice:
        // `to_ascii_lowercase` + `normalize`): Unicode
        // `to_lowercase` would fold e.g. U+212A KELVIN SIGN to
        // `k`, smuggling `minecraft:item_loc\u{212a}` in as
        // `minecraft:item_lock` instead of the unknown-component
        // error vanilla gives.
        let id = normalized(&key);
        if !KNOWN.contains(&&*id) {
            return Err(format!("Unknown item component: {key}"));
        }
        if !object_value {
            return Err(format!("{key} needs an object value"));
        }
        let object = bedrock_object_slice(token, *value_start);
        // Unknown fields inside a component object must error, not be
        // silently dropped while the known field encodes: vanilla
        // defines exactly `mode` for item_lock, `blocks` for
        // can_place_on/can_destroy, and no fields for keep_on_death.
        let allowed: &[&str] = match &*id {
            "minecraft:item_lock" => &["mode"],
            "minecraft:can_place_on" | "minecraft:can_destroy" => &["blocks"],
            _ => &[],
        };
        // `object_value` was checked above, so a missing slice or an
        // undecodable string inside it is malformed input, not a
        // component with no fields: error instead of encoding while
        // the unknown-field check was skipped.
        let Some(fields) = object.and_then(bedrock_component_fields) else {
            return Err(format!("Invalid components JSON: {token}"));
        };
        for (field, _) in &fields {
            if !allowed.contains(&field.as_str()) {
                return Err(format!("Unknown field \"{field}\" in {key}"));
            }
        }
        match &*id {
            // The mode must live inside item_lock's own object: a
            // "mode" string nested in another component (or a later
            // duplicate) must not satisfy this occurrence.
            "minecraft:item_lock" => {
                item_lock = Some(match object
                    .and_then(|object| bedrock_item_lock_mode(object, &fields))
                    .as_deref()
                {
                    Some("lock_in_slot") => 1,
                    Some("lock_in_inventory") => 2,
                    _ => {
                        return Err(
                            "minecraft:item_lock needs mode lock_in_slot or lock_in_inventory"
                                .into(),
                        )
                    }
                });
            }
            "minecraft:keep_on_death" => keep_on_death = true,
            // can_place_on/can_destroy are only meaningful as
            // `{"blocks": [<block id>, ...]}`; a missing/non-array
            // `blocks` or non-string entries must error like vanilla.
            "minecraft:can_place_on" | "minecraft:can_destroy" => {
                let blocks = object
                    .and_then(|object| bedrock_blocks_value(object, &fields))
                    .ok_or_else(|| {
                        format!("{key} needs a \"blocks\" array of block id strings")
                    })?;
                if &*id == "minecraft:can_place_on" {
                    can_place_on = Some(blocks);
                } else {
                    can_destroy = Some(blocks);
                }
            }
            _ => unreachable!("KNOWN checked above"),
        }
    }
    let mut root = Compound::new();
    if let Some(blocks) = can_destroy {
        root.insert(
            "CanDestroy".into(),
            Tag::List(
                blocks
                    .iter()
                    .map(|b| Tag::String((&*normalized(b)).into()))
                    .collect(),
            ),
        );
    }
    if let Some(blocks) = can_place_on {
        root.insert(
            "CanPlaceOn".into(),
            Tag::List(
                blocks
                    .iter()
                    .map(|b| Tag::String((&*normalized(b)).into()))
                    .collect(),
            ),
        );
    }
    if let Some(mode) = item_lock {
        root.insert("minecraft:item_lock".into(), Tag::Byte(mode));
    }
    if keep_on_death {
        root.insert("minecraft:keep_on_death".into(), Tag::Byte(1));
    }
    horizon_core::nbt::write_bedrock_named(
        &horizon_core::nbt::NamedTag {
            name: "".into(),
            tag: Tag::Compound(root),
        },
        horizon_core::nbt::Limits::default(),
    )
    .map(Some)
    .map_err(|e| format!("item components do not fit item NBT: {e:?}"))
}

/// Bedrock components decoded back out of a stack's item NBT —
/// the read side of [`bedrock_item_components_nbt`], single owner
/// so the wire writer (`src/packets.rs` can-place/can-destroy
/// extra-data lists) and the adventure gates (`src/server.rs`
/// break/place/modify) never re-parse the compound themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BedrockStackComponents {
    /// Normalised `CanPlaceOn` block ids (empty = no restriction
    /// recorded; adventure placing stays denied for a plain item).
    pub can_place_on: Vec<String>,
    /// Normalised `CanDestroy` block ids.
    pub can_destroy: Vec<String>,
    /// `minecraft:item_lock` byte: 1 = lock_in_slot,
    /// 2 = lock_in_inventory; anything else reads as unlocked.
    /// Crate-private: no production caller outside this crate reads
    /// the field (grep over `src/` + `crates/`); enforcement goes
    /// through [`bedrock_item_lock_blocks`], the single owner.
    pub(crate) item_lock: Option<i8>,
    /// `minecraft:keep_on_death` byte present and non-zero.
    /// Crate-private for the same reason; enforcement goes through
    /// [`bedrock_keep_on_death`].
    pub(crate) keep_on_death: bool,
}

/// The validated root compound of a stack's item NBT, or `None`
/// for absent/malformed/trailing-byte NBT or a non-compound root
/// (the fail-closed shape every read side below shares).
fn bedrock_stack_root(nbt: Option<&[u8]>) -> Option<Compound> {
    let nbt = nbt?;
    let (root, used) =
        horizon_core::nbt::read_bedrock_named(nbt, horizon_core::nbt::Limits::default()).ok()?;
    if used != nbt.len() {
        return None;
    }
    match root.tag {
        Tag::Compound(map) => Some(map),
        _ => None,
    }
}

/// Decode [`BedrockStackComponents`] from `ItemStack.nbt` bytes
/// (the little-endian root compound [`bedrock_item_components_nbt`]
/// writes; client-supplied compounds ride the same shape).
/// Fail-closed: absent/malformed/trailing-byte NBT, a non-compound
/// root, or a list with a non-string/malformed/oversized entry
/// yields no components for that field instead of a guessed
/// permission — an adventure gate must never widen on bad data.
/// List caps mirror the wire reader (1024 entries, i16 string
/// length) so what decodes here always re-encodes on the wire.
pub fn bedrock_stack_components(nbt: Option<&[u8]>) -> BedrockStackComponents {
    let Some(map) = bedrock_stack_root(nbt) else {
        return BedrockStackComponents::default();
    };
    let map = &map;
    let block_list = |key: &str| -> Vec<String> {
        let Some(Tag::List(entries)) = map.get_str(key) else {
            return Vec::new();
        };
        if entries.len() > BEDROCK_BLOCK_LIST_MAX {
            return Vec::new();
        }
        let mut ids = Vec::with_capacity(entries.len());
        for entry in entries {
            let Tag::String(id) = entry else {
                return Vec::new();
            };
            let id = id.to_string_lossy();
            if !bedrock_block_id_shape(&id) {
                return Vec::new();
            }
            // Cap the normalised id, not the stored one: a bare
            // path gains the `minecraft:` prefix here, so a stored
            // id at the i16 cap would decode past it and wrap the
            // wire writer's i16 length cast. Mirrors the encode
            // side's normalised-length check in
            // `bedrock_blocks_value`. `normalized` ASCII-lower-cases
            // itself and borrows the already-canonical form the
            // encoder stamps; reuse the `to_string_lossy`
            // allocation in that borrowed case instead of
            // `into_owned` copying it into a second allocation, so
            // this per-entry decode (wire writer + adventure gates)
            // allocates only the owned id it returns.
            let normalised = match normalized(&id) {
                std::borrow::Cow::Owned(owned) => Some(owned),
                std::borrow::Cow::Borrowed(_) => None,
            };
            let id = normalised.unwrap_or(id);
            if id.len() > BEDROCK_BLOCK_ID_MAX {
                return Vec::new();
            }
            ids.push(id);
        }
        ids
    };
    BedrockStackComponents {
        can_place_on: block_list("CanPlaceOn"),
        can_destroy: block_list("CanDestroy"),
        item_lock: match map.get_str("minecraft:item_lock") {
            Some(Tag::Byte(mode @ (1 | 2))) => Some(*mode),
            _ => None,
        },
        keep_on_death: matches!(
            map.get_str("minecraft:keep_on_death"),
            Some(Tag::Byte(v)) if *v != 0
        ),
    }
}

/// Whether a stack's `minecraft:item_lock` forbids the attempted
/// relocation. `lock_in_slot` (1) forbids every move/swap/drop/
/// destroy; `lock_in_inventory` (2) allows rearrangement inside
/// the player's own inventory and forbids only actions that take
/// the stack out of it (`leaves_inventory`: drop, destroy, or a
/// move/swap whose other end is a container, crafting grid, or
/// creative staging). Fail-closed decoding is inherited from
/// [`bedrock_stack_components`]: malformed NBT is unlocked, never
/// a guessed lock. Single owner, called from the stack-request
/// and legacy-transaction gates in `src/inventory.rs`.
pub fn bedrock_item_lock_blocks(nbt: Option<&[u8]>, leaves_inventory: bool) -> bool {
    // Read the lock byte straight off the root compound: routing
    // through `bedrock_stack_components` also materialised both
    // block lists (up to 2 x 1024 normalised id strings) on every
    // inventory move/swap/drop gate check, only to drop them.
    // Fail-closed shape is unchanged (`bedrock_stack_root`).
    let mode = bedrock_stack_root(nbt).and_then(|map| {
        match map.get_str("minecraft:item_lock") {
            Some(Tag::Byte(mode @ (1 | 2))) => Some(*mode),
            _ => None,
        }
    });
    match mode {
        Some(1) => true,
        Some(2) => leaves_inventory,
        _ => false,
    }
}

/// Whether a stack carries `minecraft:keep_on_death`, so death
/// keeps it in its slot instead of dropping it (Curse of
/// Vanishing still destroys it first, in the caller). Single
/// owner, called from `Inventory::take_death_drops` in
/// `src/inventory.rs`.
pub fn bedrock_keep_on_death(nbt: Option<&[u8]>) -> bool {
    // Same direct byte read as `bedrock_item_lock_blocks`: death
    // drops check every stack, so building both block lists here
    // was pure waste. Fail-closed shape is unchanged. Match on the
    // borrowed tag, never `.cloned()`: the compound is
    // client-supplied, so a non-byte `keep_on_death` value (a list
    // or compound) would deep-clone the whole tag tree on every
    // death-drop check only to fail the byte test.
    bedrock_stack_root(nbt).is_some_and(|map| {
        matches!(
            map.get_str("minecraft:keep_on_death"),
            Some(Tag::Byte(v)) if *v != 0
        )
    })
}

/// Stamp the wire extra-data can-place/can-destroy lists into a
/// stack's item NBT as `CanPlaceOn` / `CanDestroy`, the compound
/// [`bedrock_stack_components`] reads back. The Bedrock envelope
/// carries these lists beside the NBT (gophertunnel
/// `Reader.ItemInstance`), not only inside it, so a client echoing
/// a stack sends its adventure lists there; validating and then
/// dropping them (the former `parse_stack_extra` behaviour) lost
/// them on the round-trip — the writer re-emitted empty lists and
/// the adventure gates denied a stack the client had legitimately
/// been given. Single owner, called from `parse_stack_extra` in
/// `src/packets.rs`; unknown NBT entries ride through
/// byte-for-byte via Horizon's compound merge. A non-empty list
/// replaces the compound's list for that key (the wire list is
/// the client's current statement of it); an empty list leaves
/// the compound untouched, so server-stamped lists survive a
/// client form that omits them. Entries are shape-checked and
/// normalised exactly as the encode/read sides check them, past
/// the same wire caps: a malformed id is an error, never a
/// guessed permission stamped into the stack.
pub fn bedrock_merge_stack_block_lists(
    nbt: Option<&[u8]>,
    can_place_on: &[String],
    can_destroy: &[String],
) -> Result<Option<Vec<u8>>, String> {
    let mut merged = nbt.map(<[u8]>::to_vec);
    for (key, blocks) in [("CanPlaceOn", can_place_on), ("CanDestroy", can_destroy)] {
        if blocks.is_empty() {
            continue;
        }
        if blocks.len() > BEDROCK_BLOCK_LIST_MAX {
            return Err(format!("too many {key} entries: {}", blocks.len()));
        }
        // Validate and measure before allocating: up to 1024 ids
        // ride here per client stack echo, and growing `entry`
        // from a bare `vec![9u8]` reallocates and copies the
        // buffer ~log2(final size) times. Measuring first (the
        // normalised length is the stored length plus the
        // `minecraft:` prefix for a bare path — lower-casing is
        // length-preserving, as in `bedrock_blocks_value`) gives
        // the exact capacity, and no allocation is sized by an
        // id that then fails validation. Error order is
        // unchanged: the first malformed/oversized id reports.
        let mut capacity = 1 + 2 + key.len() + 1 + 4;
        for block in blocks {
            if !bedrock_block_id_shape(block) {
                return Err(format!("Invalid block id in {key}: {block}"));
            }
            let len = block.len()
                + if block.contains(':') {
                    0
                } else {
                    "minecraft:".len()
                };
            if len > BEDROCK_BLOCK_ID_MAX {
                return Err(format!("Block id in {key} too long: {block}"));
            }
            capacity += 2 + len;
        }
        // One named NBT list entry: tag 9, name, element tag 8
        // (string), i32 count, i16-length strings — the exact
        // shape `bedrock_item_components_nbt` stamps.
        let mut entry = Vec::with_capacity(capacity);
        entry.push(9u8);
        entry.extend_from_slice(&(key.len() as i16).to_le_bytes());
        entry.extend_from_slice(key.as_bytes());
        entry.push(8);
        entry.extend_from_slice(&(blocks.len() as i32).to_le_bytes());
        for block in blocks {
            // Borrowed when already canonical: the bytes are
            // copied into `entry` below either way, so an owned
            // normalised copy here would be pure waste.
            let id = normalized(block);
            entry.extend_from_slice(&(id.len() as i16).to_le_bytes());
            entry.extend_from_slice(id.as_bytes());
        }
        debug_assert_eq!(entry.len(), capacity);
        merged = horizon_core::nbt::bedrock_le_compound_merge_entry(
            merged.as_deref(),
            key,
            Some(&entry),
        )
        .map_err(|e| format!("stack NBT does not accept {key}: {e:?}"))?;
    }
    Ok(merged)
}

/// Depth-1 fields of a Bedrock component object, in order
/// (duplicates included, escapes decoded), each with the byte
/// offset of its value. The enclosing token already passed
/// `bedrock_json_valid`, so every depth-1 string followed by `:`
/// is a field name; nested keys sit deeper and string values are
/// not followed by `:`. `None` = a string inside the object did
/// not decode, so the field list would be truncated and must not
/// be trusted for the unknown-field check. The value offsets let
/// `bedrock_item_lock_mode` / `bedrock_blocks_value` read their
/// field without re-walking the object (a `blocks` array's up to
/// 1024 ids were skipped by offset a second time there).
fn bedrock_component_fields(object: &str) -> Option<Vec<(String, usize)>> {
    // Only depth-1 keys are decoded; nested strings (a `blocks`
    // array's ids) are skipped by offset, not allocated.
    let bytes = object.as_bytes();
    let mut fields = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let end = bedrock_json_string_end(bytes, i)?;
                if depth == 1 {
                    let colon = bedrock_skip_json_ws(bytes, end);
                    if bytes.get(colon) == Some(&b':') {
                        let value_start = bedrock_skip_json_ws(bytes, colon + 1);
                        fields.push((bedrock_json_string_at(object, i, end)?, value_start));
                    }
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    Some(fields)
}

/// The `blocks` array of a `can_place_on`/`can_destroy` object:
/// every depth-1 `blocks` occurrence (duplicates included) must be
/// an array of non-empty strings, and the last one's decoded ids
/// are returned. The enclosing token already passed
/// `bedrock_json_valid`, so this only checks the component's shape,
/// not JSON grammar. A `blocks` string nested deeper (inside another
/// key's value) does not count: `fields` is the caller's
/// [`bedrock_component_fields`] scan of the same object, which
/// already resolved the depth-1 keys and their value offsets.
fn bedrock_blocks_value(object: &str, fields: &[(String, usize)]) -> Option<Vec<String>> {
    let bytes = object.as_bytes();
    let mut last: Option<Vec<String>> = None;
    let mut seen = false;
    for (field, value_start) in fields {
        if field != "blocks" || *value_start >= bytes.len() {
            continue;
        }
        seen = true;
        // Byte walk, like the scans above: the object already
        // passed `bedrock_json_valid`, so outside a string only
        // JSON whitespace and ASCII structure occur, and a string
        // with no escape decodes to its own slice. The former
        // `chars().peekable()` walk decoded every char and built
        // each id by pushing into a fresh `String` (reallocating
        // as it grew) -- up to the 1024-entry cap, per duplicate
        // occurrence; an unescaped id is now one exact-size copy
        // of its slice, and only an escaped id pays the decoder.
        let mut i = bedrock_skip_json_ws(bytes, *value_start);
        if bytes.get(i) != Some(&b'[') {
            return None;
        }
        i = bedrock_skip_json_ws(bytes, i + 1);
        let mut blocks: Vec<String> = Vec::new();
        if bytes.get(i) == Some(&b']') {
            last = Some(blocks);
            continue;
        }
        loop {
            i = bedrock_skip_json_ws(bytes, i);
            if bytes.get(i) != Some(&b'"') {
                return None;
            }
            // Non-empty decoded string element (escape-aware) shaped
            // like a block id (`stone`, `minecraft:stone`,
            // `mod:dirt_path`): a malformed id must error here, not
            // be normalised into the item NBT as e.g.
            // `minecraft:stone blocks`, which no block can match.
            // Existence is not checked (no registry reaches this
            // slice); only the identifier shape is.
            let end = bedrock_json_string_end(bytes, i)?;
            let raw = &object[i + 1..end - 1];
            let text = if raw.contains('\\') {
                bedrock_json_string_at(object, i, end)?
            } else {
                raw.to_owned()
            };
            i = end;
            // Same caps the read side enforces fail-closed: past
            // them the encoded list would decode back as empty
            // (wire lists and adventure gates silently ignoring a
            // component the command claimed to grant), so reject
            // at encode time instead. Length is measured after
            // normalisation, which is what gets stamped and sent:
            // short-circuiting means the length is only measured
            // once the shape check passed, so normalisation only
            // ASCII-lower-cases (length-preserving) and prefixes a
            // bare path with `minecraft:` -- measuring that
            // arithmetically avoids allocating a throwaway
            // normalised copy of every bare/upper-case entry (up
            // to the 1024-entry cap, per duplicate occurrence)
            // just to read its length; the encoder builds the
            // real normalised id once, when stamping the list.
            if !bedrock_block_id_shape(&text)
                || text
                    .len()
                    .saturating_add(if text.contains(':') {
                        0
                    } else {
                        "minecraft:".len()
                    })
                    > BEDROCK_BLOCK_ID_MAX
                || blocks.len() >= BEDROCK_BLOCK_LIST_MAX
            {
                return None;
            }
            blocks.push(text);
            i = bedrock_skip_json_ws(bytes, i);
            match bytes.get(i) {
                Some(b',') => i += 1,
                Some(b']') => break,
                _ => return None,
            }
        }
        last = Some(blocks);
    }
    if seen { last } else { None }
}

/// Identifier shape for a `blocks` entry: optional `namespace:`
/// prefix, each part non-empty and made of id characters only
/// (letters in either case — `normalize` lower-cases on encode —
/// digits, `_`, `-`, `.`, `/` in the path). Anything else (spaces,
/// a second colon, an empty namespace/path, punctuation) is not a
/// block id vanilla could resolve.
fn bedrock_block_id_shape(id: &str) -> bool {
    let (namespace, path) = match id.split_once(':') {
        Some((namespace, path)) => (Some(namespace), path),
        None => (None, id),
    };
    let part_ok = |part: &str, slash: bool| {
        !part.is_empty()
            && part.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'-' | b'.')
                    || (slash && b == b'/')
            })
    };
    namespace.is_none_or(|ns| part_ok(ns, false)) && part_ok(path, true)
}

/// Strict JSON grammar check for a Bedrock components token. The key
/// scan in `bedrock_item_components_nbt` only tracks bracket depth,
/// so without this a trailing comma, a missing comma between pairs, a
/// bad escape, or a bare word value would be accepted as valid
/// components (and be encoded) instead of the vanilla invalid-JSON
/// error. Depth is capped so pathological nesting cannot overflow
/// the stack; real component objects nest only a few levels.
fn bedrock_json_valid(token: &str) -> bool {
    // Byte walk, not `chars().peekable()`: every JSON structural
    // character, escape letter, digit, and whitespace byte is
    // ASCII, and ASCII bytes never occur inside a multi-byte
    // UTF-8 sequence, so the byte grammar accepts exactly the
    // tokens the char grammar did. Inside a string the char
    // grammar rejected code points below U+0020; the byte form
    // rejects bytes below 0x20, which are exactly those code
    // points (every byte of a multi-byte sequence is >= 0x80).
    fn ws(bytes: &[u8], i: &mut usize) {
        while bytes
            .get(*i)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        {
            *i += 1;
        }
    }
    fn string(bytes: &[u8], i: &mut usize) -> bool {
        if bytes.get(*i) != Some(&b'"') {
            return false;
        }
        *i += 1;
        loop {
            match bytes.get(*i) {
                Some(b'"') => {
                    *i += 1;
                    return true;
                }
                Some(b'\\') => {
                    *i += 1;
                    match bytes.get(*i) {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                            *i += 1;
                        }
                        Some(b'u') => {
                            if !(1..=4).all(|k| {
                                bytes.get(*i + k).is_some_and(|b| b.is_ascii_hexdigit())
                            }) {
                                return false;
                            }
                            *i += 5;
                        }
                        _ => return false,
                    }
                }
                Some(b) if *b >= 0x20 => *i += 1,
                _ => return false,
            }
        }
    }
    fn value(bytes: &[u8], i: &mut usize, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        ws(bytes, i);
        match bytes.get(*i) {
            Some(b'{') => {
                *i += 1;
                ws(bytes, i);
                if bytes.get(*i) == Some(&b'}') {
                    *i += 1;
                    return true;
                }
                loop {
                    ws(bytes, i);
                    if !string(bytes, i) {
                        return false;
                    }
                    ws(bytes, i);
                    if bytes.get(*i) != Some(&b':') {
                        return false;
                    }
                    *i += 1;
                    if !value(bytes, i, depth + 1) {
                        return false;
                    }
                    ws(bytes, i);
                    match bytes.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b'}') => {
                            *i += 1;
                            return true;
                        }
                        _ => return false,
                    }
                }
            }
            Some(b'[') => {
                *i += 1;
                ws(bytes, i);
                if bytes.get(*i) == Some(&b']') {
                    *i += 1;
                    return true;
                }
                loop {
                    if !value(bytes, i, depth + 1) {
                        return false;
                    }
                    ws(bytes, i);
                    match bytes.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b']') => {
                            *i += 1;
                            return true;
                        }
                        _ => return false,
                    }
                }
            }
            Some(b'"') => string(bytes, i),
            Some(b't') => literal(bytes, i, b"true"),
            Some(b'f') => literal(bytes, i, b"false"),
            Some(b'n') => literal(bytes, i, b"null"),
            Some(b'-' | b'0'..=b'9') => number(bytes, i),
            _ => false,
        }
    }
    fn literal(bytes: &[u8], i: &mut usize, word: &[u8]) -> bool {
        if bytes[*i..].starts_with(word) {
            *i += word.len();
            true
        } else {
            false
        }
    }
    fn number(bytes: &[u8], i: &mut usize) -> bool {
        if bytes.get(*i) == Some(&b'-') {
            *i += 1;
        }
        match bytes.get(*i) {
            Some(b'0') => *i += 1,
            Some(b'1'..=b'9') => {
                *i += 1;
                while bytes.get(*i).is_some_and(|b| b.is_ascii_digit()) {
                    *i += 1;
                }
            }
            _ => return false,
        }
        if bytes.get(*i) == Some(&b'.') {
            *i += 1;
            if !bytes.get(*i).is_some_and(|b| b.is_ascii_digit()) {
                return false;
            }
            while bytes.get(*i).is_some_and(|b| b.is_ascii_digit()) {
                *i += 1;
            }
        }
        if bytes.get(*i).is_some_and(|b| matches!(b, b'e' | b'E')) {
            *i += 1;
            if bytes.get(*i).is_some_and(|b| matches!(b, b'+' | b'-')) {
                *i += 1;
            }
            if !bytes.get(*i).is_some_and(|b| b.is_ascii_digit()) {
                return false;
            }
            while bytes.get(*i).is_some_and(|b| b.is_ascii_digit()) {
                *i += 1;
            }
        }
        true
    }
    let bytes = token.as_bytes();
    let mut i = 0;
    value(bytes, &mut i, 0) && {
        ws(bytes, &mut i);
        i == bytes.len()
    }
}

/// The balanced `{...}` object starting at byte `start` in a Bedrock
/// components token (string/escape aware), or `None` if `start` is not
/// an opening brace or the object never closes.
fn bedrock_object_slice(token: &str, start: usize) -> Option<&str> {
    // Byte walk for the same reason as `bedrock_json_valid`:
    // quotes, backslashes, and brackets are ASCII and never
    // occur inside a multi-byte UTF-8 sequence, so the closing
    // offset found here is the char walk's, on a char boundary.
    let bytes = token.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, &byte) in bytes[start..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&token[start..start + offset + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod bedrock_tests {
    use super::{
        bedrock_item_components_nbt, bedrock_item_lock_blocks, bedrock_keep_on_death,
    };

    #[test]
    fn item_lock_and_keep_on_death_enforcement_read_side() {
        let slot = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"}}"#,
        ))
        .unwrap()
        .unwrap();
        assert!(bedrock_item_lock_blocks(Some(&slot), false));
        assert!(bedrock_item_lock_blocks(Some(&slot), true));
        assert!(!bedrock_keep_on_death(Some(&slot)));
        let inventory = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_inventory"},"minecraft:keep_on_death":{}}"#,
        ))
        .unwrap()
        .unwrap();
        assert!(!bedrock_item_lock_blocks(Some(&inventory), false));
        assert!(bedrock_item_lock_blocks(Some(&inventory), true));
        assert!(bedrock_keep_on_death(Some(&inventory)));
        assert!(!bedrock_item_lock_blocks(None, true));
        assert!(!bedrock_keep_on_death(None));
        assert!(!bedrock_item_lock_blocks(Some(b"junk"), true));
        assert!(!bedrock_keep_on_death(Some(b"junk")));
    }

    #[test]
    fn lock_and_keep_gates_ignore_block_lists_but_stay_fail_closed() {
        // The gates read only their byte off the root compound;
        // carrying both adventure lists must not change the verdict,
        // and trailing bytes past the root must still fail closed.
        let blocks = vec!["\"stone\""; 1024].join(",");
        let token = format!(
            r#"{{"minecraft:item_lock":{{"mode":"lock_in_slot"}},"minecraft:keep_on_death":{{}},"minecraft:can_place_on":{{"blocks":[{blocks}]}},"minecraft:can_destroy":{{"blocks":[{blocks}]}}}}"#
        );
        let nbt = bedrock_item_components_nbt(Some(&token))
            .unwrap()
            .unwrap();
        assert!(bedrock_item_lock_blocks(Some(&nbt), false));
        assert!(bedrock_keep_on_death(Some(&nbt)));
        let mut trailing = nbt.clone();
        trailing.push(0);
        assert!(!bedrock_item_lock_blocks(Some(&trailing), true));
        assert!(!bedrock_keep_on_death(Some(&trailing)));
    }

    #[test]
    fn keep_on_death_non_byte_value_reads_false() {
        use super::{Compound, Tag};
        // A client-stamped compound whose `keep_on_death` is not a
        // byte (here a list) must read as not-kept, exactly like a
        // zero byte; the gate matches on the borrowed tag, so this
        // shape also guards against reintroducing a deep clone of
        // the client-supplied value on every death-drop check.
        for value in [
            Tag::Byte(0),
            Tag::List(vec![Tag::String("x".into()); 64]),
            Tag::Int(1),
        ] {
            let mut root = Compound::new();
            root.insert("minecraft:keep_on_death".into(), value);
            let bytes = horizon_core::nbt::write_bedrock_named(
                &horizon_core::nbt::NamedTag {
                    name: "".into(),
                    tag: Tag::Compound(root),
                },
                horizon_core::nbt::Limits::default(),
            )
            .unwrap();
            assert!(!bedrock_keep_on_death(Some(&bytes)));
        }
    }

    #[test]
    fn item_lock_mode_must_be_inside_its_own_object() {
        // A "mode" nested in another component does not count.
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:item_lock":{},"minecraft:can_place_on":{"mode":"lock_in_slot"}}"#
            ))
            .is_err()
        );
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:item_lock":{"mode":"lock_in_inventory"}}"#
            ))
            .is_ok_and(|nbt| nbt.is_some())
        );
    }

    #[test]
    fn item_lock_mode_must_be_depth_one_and_unambiguous() {
        for token in [
            // Nested inside another key of item_lock itself: not its mode.
            r#"{"minecraft:item_lock":{"x":{"mode":"lock_in_slot"}}}"#,
            // A valid first mode does not hide a conflicting duplicate.
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot","mode":"lock_in_inventory"}}"#,
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot","mode":5}}"#,
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot","mode":"bogus"}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
        // Agreeing duplicates and extra depth-1 keys still pass.
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:item_lock":{"mode":"lock_in_slot","mode":"lock_in_slot"}}"#
            ))
            .is_ok_and(|nbt| nbt.is_some())
        );
    }

    #[test]
    fn structurally_invalid_json_is_rejected_not_encoded() {
        // Trailing comma, missing comma, bad escape, bare word value:
        // bracket depth alone would accept all of these.
        for token in [
            r#"{"minecraft:keep_on_death":{},}"#,
            r#"{"minecraft:keep_on_death":{} "minecraft:can_destroy":{"blocks":["stone"]}}"#,
            r#"{"minecraft:keep_on_death":{"x":"\q"}}"#,
            r#"{"minecraft:keep_on_death":{"x":yes}}"#,
            r#"{"minecraft:can_place_on":{"blocks":["stone",]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
        // Valid nested shapes still pass and encode.
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:can_place_on":{"blocks":["minecraft:stone","dirt"]},"minecraft:item_lock":{"mode":"lock_in_slot"}}"#
            ))
            .is_ok_and(|nbt| nbt.is_some())
        );
    }

    #[test]
    fn can_place_on_and_can_destroy_need_blocks_string_array() {
        for token in [
            r#"{"minecraft:can_place_on":{}}"#,
            r#"{"minecraft:can_place_on":{"blocks":"minecraft:stone"}}"#,
            r#"{"minecraft:can_destroy":{"blocks":[123]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":[""]}}"#,
            r#"{"minecraft:can_place_on":{"other":{"blocks":["stone"]}}}"#,
            // A valid first occurrence does not hide an invalid duplicate.
            r#"{"minecraft:can_place_on":{"blocks":["stone"],"blocks":5}}"#,
            // Malformed block ids error instead of being normalised
            // into the item NBT where nothing can match them.
            r#"{"minecraft:can_place_on":{"blocks":["stone blocks"]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["minecraft:"]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":[":stone"]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["a:b:c"]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["stone!"]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
        for token in [
            r#"{"minecraft:can_place_on":{"blocks":["minecraft:stone","dirt"]}}"#,
            r#"{"minecraft:can_destroy":{"blocks":[]}}"#,
            r#"{"minecraft:can_place_on":{"blocks":["mod:dirt_path-2.0"]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token))
                    .is_ok_and(|nbt| nbt.is_some()),
                "{token}"
            );
        }
    }

    #[test]
    fn json_escapes_in_keys_mode_and_blocks_decode() {
        // \u006c = l, \u006f = o, \u0073 = s: valid JSON naming the
        // same component/mode/blocks as the plain spelling.
        for token in [
            r#"{"minecraft:item_\u006cock":{"mode":"lock_in_slot"}}"#,
            r#"{"minecraft:item_lock":{"m\u006fde":"lock_in_\u0073lot"}}"#,
            r#"{"minecraft:can_place_on":{"bl\u006fcks":["minecraft:stone"]}}"#,
            r#"{"minecraft:keep_on_death":{}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token))
                    .is_ok_and(|nbt| nbt.is_some()),
                "{token}"
            );
        }
        // Escapes do not smuggle a different name past validation:
        // \n is a newline (not `n`), and a lone surrogate is U+FFFD.
        for token in [
            r#"{"minecraft:item_lock\n":{"mode":"lock_in_slot"}}"#,
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot\ud800"}}"#,
            r#"{"minecraft:can_destroy":{"blocks\n":["stone"]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
    }

    #[test]
    fn skipped_string_values_do_not_become_keys_or_fields() {
        // The key/field/mode/blocks scans skip non-key strings by
        // byte offset instead of decoding them; escaped spellings
        // of real keys must still decode, and duplicates must
        // still validate exactly as before.
        for token in [
            r#"{"minecraft:can_place_on":{"blocks":["minecraft:sto\u006ee","mod:dirt"]},"minecraft:item_lock":{"mode":"lock_in_slot"}}"#,
            r#"{"minecraft:item_lock":{"mode":"lock_in_\u0073lot","mode":"lock_in_slot"}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["stone"],"blocks":["dirt"]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token))
                    .is_ok_and(|nbt| nbt.is_some()),
                "{token}"
            );
        }
        for token in [
            // An unknown field spelled with an escape is still a field.
            r#"{"minecraft:can_place_on":{"blocks":["stone"],"bog\u0075s":[]}}"#,
            // A duplicate mode that disagrees is still rejected.
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot","mode":"lock_in_inventory"}}"#,
            // A nested mode does not satisfy item_lock.
            r#"{"minecraft:item_lock":{"x":{"mode":"lock_in_slot"}}}"#,
            // A duplicate blocks list still validates, last or not.
            r#"{"minecraft:can_destroy":{"blocks":["stone"],"blocks":["not a block"]}}"#,
            // A bad escape inside a skipped string is still invalid.
            r#"{"minecraft:can_place_on":{"blocks":["sto\qe"]}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
    }

    #[test]
    fn blocks_and_mode_read_from_the_shared_field_scan() {
        // `bedrock_blocks_value` / `bedrock_item_lock_mode` read
        // their value offsets from the `bedrock_component_fields`
        // scan instead of re-walking the object, and the blocks
        // array is walked by byte offset with unescaped ids copied
        // from their slice: whitespace spellings, escaped ids, and
        // a duplicate `blocks` (last wins, every occurrence still
        // validated) must stamp byte-identical NBT to the compact
        // canonical spelling.
        let canonical = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"},"minecraft:can_place_on":{"blocks":["minecraft:stone","dirt"]}}"#,
        ))
        .unwrap();
        for token in [
            "{ \"minecraft:item_lock\" : { \"mode\" : \"lock_in_slot\" } , \"minecraft:can_place_on\" : { \"blocks\" : [ \"minecraft:stone\" ,\t\"dirt\" ] } }",
            r#"{"minecraft:item_lock":{"m\u006fde":"lock_in_\u0073lot"},"minecraft:can_place_on":{"blocks":["minecraft:sto\u006ee","dirt"]}}"#,
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"},"minecraft:can_place_on":{"blocks":["planks"],"blocks":["minecraft:stone","dirt"]}}"#,
        ] {
            assert_eq!(
                bedrock_item_components_nbt(Some(token)).unwrap(),
                canonical,
                "{token}"
            );
        }
        // An invalid earlier duplicate still rejects, and a
        // non-string duplicate mode still rejects.
        for token in [
            r#"{"minecraft:can_place_on":{"blocks":[5],"blocks":["stone"]}}"#,
            r#"{"minecraft:item_lock":{"mode":5,"mode":"lock_in_slot"}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
    }

    #[test]
    fn components_encode_into_bedrock_item_nbt() {
        use super::{Compound, Tag};
        let bytes = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_inventory"},"minecraft:keep_on_death":{},"minecraft:can_place_on":{"blocks":["stone","minecraft:Dirt"]},"minecraft:can_destroy":{"blocks":["planks"]}}"#,
        ))
        .unwrap()
        .expect("components encode");
        let (root, used) = horizon_core::nbt::read_bedrock_named(
            &bytes,
            horizon_core::nbt::Limits::default(),
        )
        .unwrap();
        assert_eq!(used, bytes.len());
        let Tag::Compound(map) = root.tag else {
            panic!("root is a compound")
        };
        let get = |map: &Compound, key: &str| map.get_str(key).cloned();
        assert_eq!(get(&map, "minecraft:item_lock"), Some(Tag::Byte(2)));
        assert_eq!(get(&map, "minecraft:keep_on_death"), Some(Tag::Byte(1)));
        assert_eq!(
            get(&map, "CanPlaceOn"),
            Some(Tag::List(vec![
                Tag::String("minecraft:stone".into()),
                Tag::String("minecraft:dirt".into()),
            ]))
        );
        assert_eq!(
            get(&map, "CanDestroy"),
            Some(Tag::List(vec![Tag::String("minecraft:planks".into())]))
        );
        // lock_in_slot is byte 1; absent/empty components encode nothing.
        let bytes = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"}}"#,
        ))
        .unwrap()
        .unwrap();
        let (root, _) = horizon_core::nbt::read_bedrock_named(
            &bytes,
            horizon_core::nbt::Limits::default(),
        )
        .unwrap();
        let Tag::Compound(map) = root.tag else {
            panic!("root is a compound")
        };
        assert_eq!(get(&map, "minecraft:item_lock"), Some(Tag::Byte(1)));
        assert_eq!(bedrock_item_components_nbt(None).unwrap(), None);
        assert_eq!(bedrock_item_components_nbt(Some("{}")).unwrap(), None);
        assert_eq!(bedrock_item_components_nbt(Some("{ }")).unwrap(), None);
    }

    #[test]
    fn unknown_fields_inside_a_component_error_not_dropped() {
        for token in [
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot","bogus":1}}"#,
            r#"{"minecraft:keep_on_death":{"bogus":1}}"#,
            r#"{"minecraft:can_place_on":{"blocks":["stone"],"bogus":1}}"#,
            r#"{"minecraft:can_destroy":{"blocks":["stone"],"mode":"lock_in_slot"}}"#,
            // Escaped spelling of an unknown field is still unknown.
            r#"{"minecraft:keep_on_death":{"bog\u0075s":1}}"#,
            // A lone surrogate at the end of an unknown field name
            // must not swallow the closing quote and colon and make
            // the field vanish from the scan (keep_on_death has no
            // other scan to catch it).
            r#"{"minecraft:keep_on_death":{"bogus\ud800":1}}"#,
            r#"{"minecraft:keep_on_death":{"bogus\ud800x":1}}"#,
            r#"{"minecraft:keep_on_death":{"bogus\ud800\u0041":1}}"#,
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
        // The defined fields alone still encode.
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:item_lock":{"mode":"lock_in_slot"},"minecraft:keep_on_death":{},"minecraft:can_destroy":{"blocks":["stone"]}}"#
            ))
            .is_ok_and(|nbt| nbt.is_some())
        );
    }

    #[test]
    fn component_name_may_omit_vanilla_namespace() {
        // Bedrock component JSON may omit the `minecraft:` namespace:
        // a bare name encodes byte-identically to the explicit one,
        // for every known component (the `/give` and `/replaceitem`
        // production callers stamp these bytes on the stack).
        for (bare, explicit) in [
            (
                r#"{"item_lock":{"mode":"lock_in_slot"}}"#,
                r#"{"minecraft:item_lock":{"mode":"lock_in_slot"}}"#,
            ),
            (
                r#"{"keep_on_death":{}}"#,
                r#"{"minecraft:keep_on_death":{}}"#,
            ),
            (
                r#"{"can_place_on":{"blocks":["stone"]}}"#,
                r#"{"minecraft:can_place_on":{"blocks":["stone"]}}"#,
            ),
            (
                r#"{"can_destroy":{"blocks":["stone"]}}"#,
                r#"{"minecraft:can_destroy":{"blocks":["stone"]}}"#,
            ),
        ] {
            assert_eq!(
                bedrock_item_components_nbt(Some(bare)).unwrap(),
                bedrock_item_components_nbt(Some(explicit)).unwrap(),
                "{bare}"
            );
            assert!(
                bedrock_item_components_nbt(Some(bare))
                    .is_ok_and(|nbt| nbt.is_some()),
                "{bare}"
            );
        }
        // Mixed spellings of one component are duplicates of it:
        // every occurrence validates and the last wins.
        let mixed = bedrock_item_components_nbt(Some(
            r#"{"item_lock":{"mode":"lock_in_slot"},"minecraft:item_lock":{"mode":"lock_in_inventory"}}"#,
        ))
        .unwrap()
        .unwrap();
        assert!(bedrock_item_lock_blocks(Some(&mixed), true));
        assert!(!bedrock_item_lock_blocks(Some(&mixed), false));
        for token in [
            // An empty namespace is not the vanilla omission.
            r#"{":item_lock":{"mode":"lock_in_slot"}}"#,
            // A bare unknown name is still unknown.
            r#"{"bogus":{}}"#,
            // U+212A KELVIN SIGN must not Unicode-fold to `k` and
            // smuggle in as minecraft:item_lock.
            "{\"minecraft:item_loc\u{212a}\":{\"mode\":\"lock_in_slot\"}}",
            "{\"item_loc\u{212a}\":{\"mode\":\"lock_in_slot\"}}",
        ] {
            assert!(
                bedrock_item_components_nbt(Some(token)).is_err(),
                "{token}"
            );
        }
    }

    #[test]
    fn stack_components_round_trip_and_fail_closed() {
        use super::{BedrockStackComponents, bedrock_stack_components};
        let bytes = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"},"minecraft:keep_on_death":{},"minecraft:can_place_on":{"blocks":["stone","minecraft:Dirt"]},"minecraft:can_destroy":{"blocks":["planks"]}}"#,
        ))
        .unwrap()
        .expect("components encode");
        assert_eq!(
            bedrock_stack_components(Some(&bytes)),
            BedrockStackComponents {
                can_place_on: vec![
                    "minecraft:stone".into(),
                    "minecraft:dirt".into(),
                ],
                can_destroy: vec!["minecraft:planks".into()],
                item_lock: Some(1),
                keep_on_death: true,
            }
        );
        // Absent, empty, malformed, and trailing-byte NBT grant
        // nothing (adventure gates must not widen on bad data).
        let empty = BedrockStackComponents::default();
        assert_eq!(bedrock_stack_components(None), empty);
        assert_eq!(bedrock_stack_components(Some(&[])), empty);
        assert_eq!(bedrock_stack_components(Some(&[10, 0, 0, 0])), empty);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(bedrock_stack_components(Some(&trailing)), empty);
        // A list with a malformed entry empties that list only;
        // the lock byte beside it still decodes.
        let bytes = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_inventory"}}"#,
        ))
        .unwrap()
        .unwrap();
        let decoded = bedrock_stack_components(Some(&bytes));
        assert_eq!(decoded.item_lock, Some(2));
        assert!(decoded.can_place_on.is_empty() && decoded.can_destroy.is_empty());
        assert!(!decoded.keep_on_death);
    }

    #[test]
    fn block_lists_past_wire_caps_error_instead_of_encoding_dead() {
        use super::bedrock_stack_components;
        // 1025 entries: past the read side's fail-closed cap, so
        // encoding would stamp a list that decodes back empty.
        let many = format!(
            r#"{{"minecraft:can_destroy":{{"blocks":[{}]}}}}"#,
            vec![r#""stone""#; 1025].join(",")
        );
        assert!(bedrock_item_components_nbt(Some(&many)).is_err());
        // Exactly at the cap still encodes and round-trips whole.
        let at_cap = format!(
            r#"{{"minecraft:can_destroy":{{"blocks":[{}]}}}}"#,
            vec![r#""stone""#; 1024].join(",")
        );
        let bytes = bedrock_item_components_nbt(Some(&at_cap))
            .unwrap()
            .expect("at-cap list encodes");
        assert_eq!(bedrock_stack_components(Some(&bytes)).can_destroy.len(), 1024);
        // An id whose normalised form overflows the i16 wire length
        // (bare path gains the `minecraft:` prefix) errors too.
        let long = format!(
            r#"{{"minecraft:can_place_on":{{"blocks":["{}"]}}}}"#,
            "a".repeat(32760)
        );
        assert!(bedrock_item_components_nbt(Some(&long)).is_err());
    }

    #[test]
    fn block_id_length_cap_measures_normalised_form_at_boundary() {
        // The encode-side cap is measured arithmetically (bare
        // path + `minecraft:` prefix, lower-casing is
        // length-preserving) instead of building the normalised
        // id just for its length, so pin the exact boundary for
        // every spelling: normalised length 32767 encodes, 32768
        // errors — bare, upper-case bare, and namespaced alike.
        let token = |id: &str| {
            format!(r#"{{"minecraft:can_place_on":{{"blocks":["{id}"]}}}}"#)
        };
        for id in [
            "a".repeat(32757),
            "A".repeat(32757),
            format!("minecraft:{}", "a".repeat(32757)),
            format!("mod:{}", "a".repeat(32763)),
        ] {
            assert!(
                bedrock_item_components_nbt(Some(&token(&id)))
                    .is_ok_and(|nbt| nbt.is_some()),
                "normalised len {} must encode",
                id.len() + if id.contains(':') { 0 } else { 10 }
            );
        }
        for id in [
            "a".repeat(32758),
            "A".repeat(32758),
            format!("minecraft:{}", "a".repeat(32758)),
            format!("mod:{}", "a".repeat(32764)),
        ] {
            assert!(
                bedrock_item_components_nbt(Some(&token(&id))).is_err(),
                "normalised len {} must error",
                id.len() + if id.contains(':') { 0 } else { 10 }
            );
        }
    }

    #[test]
    fn stack_components_malformed_fields_fail_closed_per_field() {
        use super::{Compound, Tag, bedrock_stack_components};
        // Client-supplied compounds ride the same shape the encoder
        // writes, so build them by hand: a malformed list empties
        // only that list (the adventure gate must not widen, and a
        // good lock byte beside it still decodes).
        let encode = |root: Compound| {
            horizon_core::nbt::write_bedrock_named(
                &horizon_core::nbt::NamedTag {
                    name: "".into(),
                    tag: Tag::Compound(root),
                },
                horizon_core::nbt::Limits::default(),
            )
            .unwrap()
        };
        let mut root = Compound::new();
        root.insert(
            "CanPlaceOn".into(),
            Tag::List(vec![Tag::String("stone blocks".into())]),
        );
        root.insert("CanDestroy".into(), Tag::List(vec![Tag::Byte(1)]));
        root.insert("minecraft:item_lock".into(), Tag::Byte(2));
        root.insert("minecraft:keep_on_death".into(), Tag::Byte(0));
        let decoded = bedrock_stack_components(Some(&encode(root)));
        assert!(decoded.can_place_on.is_empty());
        assert!(decoded.can_destroy.is_empty());
        assert_eq!(decoded.item_lock, Some(2));
        assert!(!decoded.keep_on_death);
        // An out-of-range lock byte and a non-byte keep_on_death
        // read as unlocked / not kept, never as a guessed grant.
        let mut root = Compound::new();
        root.insert("minecraft:item_lock".into(), Tag::Byte(3));
        root.insert(
            "minecraft:keep_on_death".into(),
            Tag::String("yes".into()),
        );
        let decoded = bedrock_stack_components(Some(&encode(root)));
        assert_eq!(decoded.item_lock, None);
        assert!(!decoded.keep_on_death);
        // A list past the wire cap decodes empty whole, not
        // truncated to a partial permission set.
        let mut root = Compound::new();
        root.insert(
            "CanDestroy".into(),
            Tag::List(vec![Tag::String("minecraft:stone".into()); 1025]),
        );
        let decoded = bedrock_stack_components(Some(&encode(root)));
        assert!(decoded.can_destroy.is_empty());
        // A bare stored id at the i16 cap gains the `minecraft:`
        // prefix on decode, so it must fail closed here instead of
        // handing the wire writer a length that wraps its i16 cast;
        // the same path short enough to fit normalised still decodes.
        let mut root = Compound::new();
        root.insert(
            "CanPlaceOn".into(),
            Tag::List(vec![Tag::string(&"a".repeat(32767))]),
        );
        root.insert(
            "CanDestroy".into(),
            Tag::List(vec![Tag::string(&"a".repeat(32757))]),
        );
        let decoded = bedrock_stack_components(Some(&encode(root)));
        assert!(decoded.can_place_on.is_empty());
        assert_eq!(decoded.can_destroy.len(), 1);
        assert_eq!(decoded.can_destroy[0].len(), 32767);
    }

    #[test]
    fn non_json_whitespace_around_components_is_rejected() {
        // U+00A0 is not JSON whitespace; Unicode trimming must not
        // smuggle it past the strict grammar check. Plain JSON
        // whitespace around the object still encodes.
        assert!(
            bedrock_item_components_nbt(Some("\u{a0}{\"minecraft:keep_on_death\":{}}"))
                .is_err()
        );
        assert!(
            bedrock_item_components_nbt(Some(" \t{\"minecraft:keep_on_death\":{}}\r\n"))
                .is_ok_and(|nbt| nbt.is_some())
        );
    }

    #[test]
    fn bedrock_item_input_carries_bracket_tail_verbatim() {
        use super::bedrock_item_input;
        // A malformed tail is not silently repaired into `[foo]`.
        for token in ["diamond[foo", "diamond[foo]]", "diamond[foo]bar"] {
            let item = bedrock_item_input(token);
            assert_eq!(item.id, "minecraft:diamond", "{token}");
            assert_eq!(
                item.components.as_deref(),
                Some(&token["diamond".len()..]),
                "{token}"
            );
        }
        let item = bedrock_item_input("diamond[damage=5]");
        assert_eq!(item.components.as_deref(), Some("[damage=5]"));
        // `*` with a bracket tail is still "any", tail included.
        let item = bedrock_item_input("*[damage=5]");
        assert!(item.any && item.id.is_empty());
        assert_eq!(item.components.as_deref(), Some("[damage=5]"));
        assert!(bedrock_item_input("*").any);
        let item = bedrock_item_input("#logs[axis=y]");
        assert!(item.tag);
        assert_eq!(item.id, "minecraft:logs");
        assert_eq!(item.components.as_deref(), Some("[axis=y]"));
        // Well-shaped ids canonicalise case/namespace; malformed
        // ids are carried verbatim, not repaired into a real id.
        assert_eq!(bedrock_item_input("DIAMOND").id, "minecraft:diamond");
        assert_eq!(bedrock_item_input("#LOGS").id, "minecraft:logs");
        for (token, id, tag) in [
            ("", "", false),
            ("#", "", true),
            (":diamond", ":diamond", false),
            ("diamond:", "diamond:", false),
            ("a:b:c", "a:b:c", false),
            ("stone blocks", "stone blocks", false),
            ("#*", "*", true),
        ] {
            let item = bedrock_item_input(token);
            assert_eq!(item.id, id, "{token}");
            assert_eq!(item.tag, tag, "{token}");
            assert!(!item.any, "{token}");
        }
    }

    #[test]
    fn duplicate_component_occurrences_still_validate() {
        assert!(
            bedrock_item_components_nbt(Some(
                r#"{"minecraft:keep_on_death":{},"minecraft:keep_on_death":5}"#
            ))
            .is_err()
        );
    }

    #[test]
    fn wire_block_lists_merge_into_stack_nbt() {
        use super::{bedrock_merge_stack_block_lists, bedrock_stack_components};
        let place = vec!["stone".to_owned(), "Minecraft:Dirt".to_owned()];
        let destroy = vec!["planks".to_owned()];
        // No NBT yet: the lists create the compound the read side
        // (writer lists, adventure gates) decodes back normalised.
        let merged = bedrock_merge_stack_block_lists(None, &place, &destroy)
            .unwrap()
            .expect("lists stamp a compound");
        let decoded = bedrock_stack_components(Some(&merged));
        assert_eq!(decoded.can_place_on, ["minecraft:stone", "minecraft:dirt"]);
        assert_eq!(decoded.can_destroy, ["minecraft:planks"]);
        // Existing entries (item_lock here) survive the merge, and
        // a non-empty wire list replaces the stamped one.
        let stamped = bedrock_item_components_nbt(Some(
            r#"{"minecraft:item_lock":{"mode":"lock_in_slot"},"minecraft:can_place_on":{"blocks":["sand"]}}"#,
        ))
        .unwrap()
        .unwrap();
        let merged = bedrock_merge_stack_block_lists(Some(&stamped), &place, &[])
            .unwrap()
            .unwrap();
        let decoded = bedrock_stack_components(Some(&merged));
        assert_eq!(decoded.item_lock, Some(1));
        assert_eq!(decoded.can_place_on, ["minecraft:stone", "minecraft:dirt"]);
        assert!(decoded.can_destroy.is_empty());
        // Empty wire lists leave the compound byte-identical, so
        // server-stamped lists survive a client form omitting them.
        assert_eq!(
            bedrock_merge_stack_block_lists(Some(&stamped), &[], &[]).unwrap(),
            Some(stamped.clone())
        );
        assert_eq!(bedrock_merge_stack_block_lists(None, &[], &[]).unwrap(), None);
        // Malformed ids, over-cap lists, and malformed NBT error
        // instead of stamping a guessed permission.
        for bad in ["stone blocks", ":stone", "minecraft:", "a:b:c", ""] {
            assert!(
                bedrock_merge_stack_block_lists(None, &[bad.to_owned()], &[]).is_err(),
                "{bad}"
            );
        }
        assert!(
            bedrock_merge_stack_block_lists(None, &vec!["stone".to_owned(); 1025], &[])
                .is_err()
        );
        assert!(bedrock_merge_stack_block_lists(Some(b"junk"), &place, &[]).is_err());
    }

    #[test]
    fn uppercase_component_keys_and_stored_block_ids_canonicalise() {
        use super::{Compound, Tag, bedrock_stack_components};
        // Canonicalisation borrows via `normalized` instead of
        // lower-casing into a throwaway copy first; the result
        // must be identical for every spelling: an upper-case
        // component key, a bare upper-case key, and upper-case /
        // bare block ids all encode to the canonical form.
        let bytes = bedrock_item_components_nbt(Some(
            r#"{"Minecraft:Item_Lock":{"mode":"lock_in_slot"},"CAN_PLACE_ON":{"blocks":["STONE","Minecraft:Dirt"]}}"#,
        ))
        .unwrap()
        .expect("upper-case spellings encode");
        assert!(bedrock_item_lock_blocks(Some(&bytes), false));
        let decoded = bedrock_stack_components(Some(&bytes));
        assert_eq!(
            decoded.can_place_on,
            ["minecraft:stone", "minecraft:dirt"]
        );
        // A client-stamped compound whose stored ids were never
        // canonicalised decodes to the same canonical ids (the
        // read side lower-cases and prefixes itself).
        let mut root = Compound::new();
        root.insert(
            "CanPlaceOn".into(),
            Tag::List(vec![
                Tag::String("STONE".into()),
                Tag::String("Minecraft:Dirt".into()),
            ]),
        );
        root.insert(
            "CanDestroy".into(),
            Tag::List(vec![Tag::String("mod:Oak_Log".into())]),
        );
        let bytes = horizon_core::nbt::write_bedrock_named(
            &horizon_core::nbt::NamedTag {
                name: "".into(),
                tag: Tag::Compound(root),
            },
            horizon_core::nbt::Limits::default(),
        )
        .unwrap();
        let decoded = bedrock_stack_components(Some(&bytes));
        assert_eq!(
            decoded.can_place_on,
            ["minecraft:stone", "minecraft:dirt"]
        );
        assert_eq!(decoded.can_destroy, ["mod:oak_log"]);
    }

    #[test]
    fn stack_block_list_decode_reuses_canonical_and_caps_normalised() {
        use super::{Compound, Tag, bedrock_stack_components};
        // Regression guard for the borrowed-normalisation reuse
        // in `bedrock_stack_components`: a stored canonical id
        // (the encoder-stamped form, `normalized` borrows it)
        // must decode to itself, bare/upper-case stored ids must
        // still canonicalise through the owned path, and the
        // length cap must measure the normalised form on both
        // paths (bare at the cap decodes, one past it empties
        // only that list).
        let encode = |place: Vec<Tag>, destroy: Vec<Tag>| {
            let mut root = Compound::new();
            root.insert("CanPlaceOn".into(), Tag::List(place));
            root.insert("CanDestroy".into(), Tag::List(destroy));
            horizon_core::nbt::write_bedrock_named(
                &horizon_core::nbt::NamedTag {
                    name: "".into(),
                    tag: Tag::Compound(root),
                },
                horizon_core::nbt::Limits::default(),
            )
            .unwrap()
        };
        let bytes = encode(
            vec![
                Tag::String("minecraft:stone".into()),
                Tag::String("DIRT".into()),
                Tag::String("mod:Oak_Log".into()),
            ],
            vec![Tag::String(format!("minecraft:{}", "a".repeat(32757))).into()],
        );
        let decoded = bedrock_stack_components(Some(&bytes));
        assert_eq!(
            decoded.can_place_on,
            ["minecraft:stone", "minecraft:dirt", "mod:oak_log"]
        );
        assert_eq!(decoded.can_destroy.len(), 1);
        assert_eq!(decoded.can_destroy[0].len(), 32767);
        // Bare stored id: normalised length 32767 decodes, 32768
        // empties that list only.
        let bytes = encode(
            vec![Tag::String("a".repeat(32757).into())],
            vec![Tag::String("minecraft:stone".into())],
        );
        let decoded = bedrock_stack_components(Some(&bytes));
        assert_eq!(decoded.can_place_on.len(), 1);
        assert_eq!(decoded.can_place_on[0].len(), 32767);
        let bytes = encode(
            vec![Tag::String("a".repeat(32758).into())],
            vec![Tag::String("minecraft:stone".into())],
        );
        let decoded = bedrock_stack_components(Some(&bytes));
        assert!(decoded.can_place_on.is_empty());
        assert_eq!(decoded.can_destroy, ["minecraft:stone"]);
    }

    #[test]
    fn json_grammar_and_object_slice_byte_walk_matches_char_grammar() {
        use super::{bedrock_json_valid, bedrock_object_slice};
        // Regression guard for the byte-walk rewrite of
        // `bedrock_json_valid` / `bedrock_object_slice`: the
        // accepted language must be the char grammar's exactly,
        // including multi-byte string content, escapes, number
        // shapes, literals, and the depth cap (65 nested arrays
        // reach depth 64 at the innermost empty array; 66 would
        // need a value at depth 65).
        for valid in [
            "{}",
            "  [ ] ",
            r#"{"a":[1,-0.5e+10,0,true,false,null,"xé\u006c\n"]}"#,
            r#""\uD83D\uDE00""#,
            "[123,1e-9,-0]",
        ] {
            assert!(bedrock_json_valid(valid), "{valid}");
        }
        assert!(bedrock_json_valid(&format!(
            "{}{}",
            "[".repeat(65),
            "]".repeat(65)
        )));
        assert!(!bedrock_json_valid(&format!(
            "{}{}",
            "[".repeat(66),
            "]".repeat(66)
        )));
        for invalid in [
            "",
            "{",
            r#"{"a":1,}"#,
            r#"{"a" 1}"#,
            "{'a':1}",
            "[01]",
            "[-]",
            "[1.]",
            "[1e]",
            "[1e+]",
            "[tru]",
            "[truex]",
            "[1 2]",
            r#""bad\x""#,
            r#""bad\u00g0""#,
            "\"a\u{1}b\"",
            "\u{a0}{}",
            "{}x",
        ] {
            assert!(!bedrock_json_valid(invalid), "{invalid:?}");
        }
        // Brackets inside strings do not move the depth, an
        // escaped quote does not end the string, and a start
        // that is not an opening brace (or an object that never
        // closes) yields no slice.
        let token = r#"{"a":{"b":"}["},"c":1}"#;
        assert_eq!(bedrock_object_slice(token, 0), Some(token));
        assert_eq!(bedrock_object_slice(token, 5), Some(r#"{"b":"}["}"#));
        assert_eq!(bedrock_object_slice(token, 1), None);
        assert_eq!(
            bedrock_object_slice(r#"{"a":"\"}"}x"#, 0),
            Some(r#"{"a":"\"}"}"#)
        );
        assert_eq!(bedrock_object_slice(r#"{"a":"#, 0), None);
    }
}

#[cfg(test)]
mod item_parser_tests {
    #[test]
    fn trailing_comma_in_components_is_rejected() {
        use super::{Reader, Registries, parse_stack};
        let reg = Registries {
            items: vec!["minecraft:stone".into()],
            persistent_components: vec!["minecraft:damage".into()],
            ..Default::default()
        };
        // After a comma another component must follow; `]` there is
        // not the end of the list.
        for input in ["stone[damage=1,]", "stone[damage=1, ]", "stone[!damage,]"] {
            assert!(
                parse_stack(&mut Reader::new(input), &reg).is_err(),
                "{input}"
            );
        }
        for input in ["stone[damage=1]", "stone[!damage]", "stone[]"] {
            assert!(
                parse_stack(&mut Reader::new(input), &reg).is_ok(),
                "{input}"
            );
        }
    }

    #[test]
    fn whitespace_only_components_parse_like_empty() {
        use super::{Reader, Registries, parse_stack};
        let reg = Registries {
            items: vec!["minecraft:stone".into()],
            persistent_components: vec!["minecraft:damage".into()],
            ..Default::default()
        };
        // Regression: `stone[ ]` used to fail in `component_type`
        // on the `]` (the loop test ran before the whitespace
        // skip), unlike `stone[]` / `stone[ damage=1 ]`.
        for input in ["stone[ ]", "stone[\t]", "stone[  damage=1  ]"] {
            let mut reader = Reader::new(input);
            assert!(parse_stack(&mut reader, &reg).is_ok(), "{input}");
            assert_eq!(reader.cursor, input.len(), "{input}");
        }
        // The fix must not loosen the trailing-comma rejection.
        assert!(parse_stack(&mut Reader::new("stone[damage=1, ]"), &reg).is_err());
    }

    #[test]
    fn predicate_lookup_suggestions_still_materialise_on_failure() {
        use super::{
            Reader, Registries, SuggestionsBuilder, parse_predicate, suggest_predicate,
        };
        let reg = Registries {
            items: vec!["minecraft:stone".into(), "minecraft:stick".into()],
            item_tags: vec!["minecraft:logs".into()],
            persistent_components: vec!["minecraft:damage".into()],
            ..Default::default()
        };
        // Regression guard for the lazy suggestion lists in
        // `lookup`: a successful predicate parse must not need the
        // cloned registry lists, but the failure/suggestion path
        // must still build exactly the same candidates as before.
        let item = parse_predicate(&mut Reader::new("stone"), &reg).unwrap();
        assert_eq!(item.id, "minecraft:stone");
        assert!(!item.tag && !item.any);
        let tag = parse_predicate(&mut Reader::new("#minecraft:logs"), &reg).unwrap();
        assert_eq!(tag.id, "minecraft:logs");
        assert!(tag.tag && !tag.any);
        assert!(parse_predicate(&mut Reader::new("*"), &reg).unwrap().any);
        for input in ["bogus", "#bogus"] {
            assert!(
                parse_predicate(&mut Reader::new(input), &reg).is_err(),
                "{input}"
            );
        }
        for (input, expected) in [("sto", "minecraft:stone"), ("stone[dam", "minecraft:damage")] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest_predicate(&mut builder, &reg);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert!(
                texts.contains(&expected),
                "{input}: {expected} not in {texts:?}"
            );
        }
    }
}

#[cfg(test)]
mod decoded_value_tests {
    use super::{Registries, Tag, decoded_component_value};

    #[test]
    fn known_components_without_normalisation_still_validate() {
        let reg = Registries::default();
        // None of these ids is in DECODED_COMPONENTS (their stored
        // form needs no rewriting), but each has a Horizon codec in
        // decode_component, so an invalid value must reject here
        // instead of being retained verbatim.
        for (id, value) in [
            ("minecraft:custom_data", Tag::Int(1)),
            ("minecraft:lore", Tag::List(vec![Tag::Int(1)])),
            (
                "minecraft:fireworks",
                Tag::compound([("flight_duration", Tag::Int(256))]),
            ),
            (
                "minecraft:tool",
                Tag::compound([(
                    "rules",
                    Tag::List(vec![Tag::compound([("blocks", Tag::Int(1))])]),
                )]),
            ),
            // `default_mining_speed` is POSITIVE_FLOAT like a rule's
            // `speed`: zero, -0.0, and negative values reject instead
            // of encoding a tool that mines at no/negative speed.
            (
                "minecraft:tool",
                Tag::compound([
                    ("rules", Tag::List(vec![])),
                    ("default_mining_speed", Tag::Float(0.0f32.to_bits())),
                ]),
            ),
            (
                "minecraft:tool",
                Tag::compound([
                    ("rules", Tag::List(vec![])),
                    ("default_mining_speed", Tag::Float((-0.0f32).to_bits())),
                ]),
            ),
            (
                "minecraft:tool",
                Tag::compound([
                    ("rules", Tag::List(vec![])),
                    ("default_mining_speed", Tag::Float((-1.0f32).to_bits())),
                ]),
            ),
            (
                "minecraft:count",
                Tag::compound([("min", Tag::Int(3)), ("max", Tag::Int(1))]),
            ),
        ] {
            assert!(
                decoded_component_value(id, &value, &reg).is_err(),
                "{id}: {value:?}"
            );
        }
        // Valid values retain their exact stored form, and an
        // unknown/custom component (registration is the caller's
        // check) is retained as before.
        for (id, value) in [
            (
                "minecraft:custom_data",
                Tag::compound([("keep", Tag::Int(7))]),
            ),
            (
                "minecraft:lore",
                Tag::List(vec![Tag::String("Line".into())]),
            ),
            (
                "minecraft:fireworks",
                Tag::compound([
                    ("flight_duration", Tag::Int(1)),
                    ("explosions", Tag::List(vec![])),
                ]),
            ),
            (
                "minecraft:tool",
                Tag::compound([
                    ("rules", Tag::List(vec![])),
                    ("default_mining_speed", Tag::Float(2.5f32.to_bits())),
                ]),
            ),
            ("example:custom_component", Tag::Int(1)),
        ] {
            assert_eq!(
                decoded_component_value(id, &value, &reg).unwrap(),
                value,
                "{id}"
            );
        }
    }

    #[test]
    fn enchantment_map_without_supplied_registry_checks_shape_and_level_only() {
        // Regression: `enchantment_map` was the one membership
        // check with no empty-registry guard, so under the
        // registry-free default a shape-valid `{sharpness:5}`
        // rejected as "Failed to get element" while every
        // `registry_id` / `holder_set` component passed. An empty
        // enchantment slice means the registry was not supplied,
        // not that no enchantment exists.
        let reg = Registries::default();
        for id in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
            assert_eq!(
                decoded_component_value(
                    id,
                    &Tag::compound([("sharpness", Tag::Int(5))]),
                    &reg,
                )
                .unwrap(),
                Tag::compound([("minecraft:sharpness", Tag::Int(5))]),
                "{id}"
            );
            // Shape and level still validate without a registry.
            for value in [
                Tag::compound([("sharpness", Tag::Int(0))]),
                Tag::compound([("sharpness", Tag::Int(256))]),
                Tag::compound([("sharpness", Tag::String("5".into()))]),
                Tag::compound([("Not Valid", Tag::Int(1))]),
            ] {
                assert!(
                    decoded_component_value(id, &value, &reg).is_err(),
                    "{id}: {value:?}"
                );
            }
        }
        // A supplied registry still enforces membership: the guard
        // must not weaken the check when ids are present.
        let supplied = Registries {
            enchantments: vec!["minecraft:sharpness".into()],
            ..Default::default()
        };
        assert!(
            decoded_component_value(
                "minecraft:enchantments",
                &Tag::compound([("sharpness", Tag::Int(1))]),
                &supplied,
            )
            .is_ok()
        );
        assert!(
            decoded_component_value(
                "minecraft:enchantments",
                &Tag::compound([("missing", Tag::Int(1))]),
                &supplied,
            )
            .is_err()
        );
    }

    #[test]
    fn jukebox_playable_is_a_song_record_not_a_bare_id() {
        let reg = Registries::default();
        // The record vanilla discs carry (and the predicate form
        // `{song:"minecraft:cat"}`) must decode; the bare song id
        // this used to accept is not the component codec.
        for value in [
            Tag::compound([("song", Tag::String("minecraft:cat".into()))]),
            Tag::compound([
                ("song", Tag::String("cat".into())),
                ("show_in_tooltip", Tag::Byte(0)),
            ]),
            Tag::compound([(
                "song",
                Tag::compound([
                    ("sound_event", Tag::String("minecraft:music_disc.cat".into())),
                    ("description", Tag::String("Cat".into())),
                    ("length_in_seconds", Tag::Float(185.0f32.to_bits())),
                    ("comparator_output", Tag::Int(2)),
                ]),
            )]),
        ] {
            assert_eq!(
                decoded_component_value("minecraft:jukebox_playable", &value, &reg).unwrap(),
                value
            );
        }
        for value in [
            Tag::String("minecraft:cat".into()),
            Tag::compound([("show_in_tooltip", Tag::Byte(1))]),
            Tag::compound([("song", Tag::Int(1))]),
            Tag::compound([
                ("song", Tag::String("minecraft:cat".into())),
                ("show_in_tooltip", Tag::String("yes".into())),
            ]),
            Tag::compound([(
                "song",
                Tag::compound([
                    ("sound_event", Tag::String("minecraft:music_disc.cat".into())),
                    ("description", Tag::String("Cat".into())),
                    ("length_in_seconds", Tag::Float(0.0f32.to_bits())),
                ]),
            )]),
        ] {
            assert!(
                decoded_component_value("minecraft:jukebox_playable", &value, &reg).is_err(),
                "{value:?}"
            );
        }
    }

    #[test]
    fn known_components_no_longer_accept_any_value() {
        let reg = Registries::default();
        // Each of these used to fall through to the unknown/custom
        // arm and retain the value verbatim, however malformed.
        for (id, value) in [
            ("minecraft:map_post_processing", Tag::String("bogus".into())),
            ("minecraft:additional_trade_cost", Tag::String("x".into())),
            ("minecraft:damage_type", Tag::Int(1)),
            ("minecraft:provides_banner_patterns", Tag::Int(1)),
            (
                "minecraft:debug_stick_state",
                Tag::compound([("minecraft:oak_log", Tag::Int(1))]),
            ),
            (
                "minecraft:map_decorations",
                Tag::compound([(
                    "home",
                    Tag::compound([("type", Tag::String("minecraft:red_x".into()))]),
                )]),
            ),
            (
                "minecraft:sign_text_front",
                Tag::compound([("color", Tag::String("bogus".into()))]),
            ),
            (
                "minecraft:sign_text_back",
                Tag::compound([(
                    "messages",
                    Tag::List(vec![Tag::String("a".into()); 5]),
                )]),
            ),
            ("minecraft:painting/variant", Tag::Int(1)),
            (
                "minecraft:painting/variant",
                Tag::compound([("asset_id", Tag::String("minecraft:kebab".into()))]),
            ),
            ("minecraft:provides_trim_material", Tag::Int(1)),
            ("minecraft:profile", Tag::Int(5)),
            (
                "minecraft:profile",
                Tag::compound([(
                    "properties",
                    Tag::List(vec![Tag::compound([(
                        "name",
                        Tag::String("textures".into()),
                    )])]),
                )]),
            ),
            ("minecraft:frog/variant", Tag::Int(1)),
            (
                "minecraft:pig/sound_variant",
                Tag::compound([("x", Tag::Int(1))]),
            ),
        ] {
            assert!(
                decoded_component_value(id, &value, &reg).is_err(),
                "{id}: {value:?}"
            );
        }
        // Valid forms still retain their exact stored value.
        for (id, value) in [
            ("minecraft:map_post_processing", Tag::String("lock".into())),
            ("minecraft:additional_trade_cost", Tag::Int(2)),
            (
                "minecraft:debug_stick_state",
                Tag::compound([("minecraft:oak_log", Tag::String("axis".into()))]),
            ),
            (
                "minecraft:map_decorations",
                Tag::compound([(
                    "home",
                    Tag::compound([
                        ("type", Tag::String("minecraft:red_x".into())),
                        ("x", Tag::Double(1.0f64.to_bits())),
                        ("z", Tag::Double(2.0f64.to_bits())),
                        ("rotation", Tag::Float(0.0f32.to_bits())),
                    ]),
                )]),
            ),
            (
                "minecraft:sign_text_front",
                Tag::compound([
                    (
                        "messages",
                        Tag::List(vec![Tag::String("hi".into())]),
                    ),
                    ("color", Tag::String("red".into())),
                    ("has_glowing_text", Tag::Byte(1)),
                ]),
            ),
            (
                "minecraft:painting/variant",
                Tag::compound([
                    ("asset_id", Tag::String("minecraft:kebab".into())),
                    ("width", Tag::Int(1)),
                    ("height", Tag::Int(1)),
                ]),
            ),
            ("minecraft:profile", Tag::String("Steve".into())),
            (
                "minecraft:profile",
                Tag::compound([("name", Tag::String("Steve".into()))]),
            ),
            (
                "minecraft:frog/variant",
                Tag::String("minecraft:temperate".into()),
            ),
        ] {
            assert_eq!(
                decoded_component_value(id, &value, &reg).unwrap(),
                value,
                "{id}"
            );
        }
    }

    #[test]
    fn kinetic_and_piercing_weapon_validate_their_codec_shape() {
        let reg = Registries::default();
        // Both spear components used to fall through to the
        // unknown/custom arm and retain any value verbatim.
        for (id, value) in [
            ("minecraft:kinetic_weapon", Tag::Int(5)),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("delay_ticks", Tag::Int(-1))]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("delay_ticks", Tag::String("10".into()))]),
            ),
            // Zero cooldown is outside the positive-int codec, and
            // a fractional one truncates to zero before validation.
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("contact_cooldown_ticks", Tag::Int(0))]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([(
                    "contact_cooldown_ticks",
                    Tag::Float(0.9f32.to_bits()),
                )]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("damage_multiplier", Tag::String("x".into()))]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("sound", Tag::Int(7))]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("hit_sound", Tag::String("item spear hit!".into()))]),
            ),
            // A condition record requires max_duration_ticks.
            (
                "minecraft:kinetic_weapon",
                Tag::compound([(
                    "damage_conditions",
                    Tag::compound([] as [(&str, Tag); 0]),
                )]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([("damage_conditions", Tag::Int(5))]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([(
                    "knockback_conditions",
                    Tag::compound([
                        ("max_duration_ticks", Tag::Int(-1)),
                        ("min_speed", Tag::Float(1.0f32.to_bits())),
                    ]),
                )]),
            ),
            (
                "minecraft:kinetic_weapon",
                Tag::compound([(
                    "dismount_conditions",
                    Tag::compound([
                        ("max_duration_ticks", Tag::Int(20)),
                        ("min_relative_speed", Tag::String("fast".into())),
                    ]),
                )]),
            ),
            ("minecraft:piercing_weapon", Tag::Int(5)),
            (
                "minecraft:piercing_weapon",
                Tag::compound([("sound", Tag::Int(7))]),
            ),
            (
                "minecraft:piercing_weapon",
                Tag::compound([(
                    "hit_sound",
                    Tag::compound([("range", Tag::Float(16.0f32.to_bits()))]),
                )]),
            ),
        ] {
            assert!(
                decoded_component_value(id, &value, &reg).is_err(),
                "{id}: {value:?}"
            );
        }
        // Valid records retain their exact stored form (neither id
        // is in DECODED_COMPONENTS), including the inline sound
        // form and unknown fields other record codecs ignore.
        for (id, value) in [
            (
                "minecraft:kinetic_weapon",
                Tag::compound([
                    ("delay_ticks", Tag::Int(10)),
                    ("contact_cooldown_ticks", Tag::Int(10)),
                    ("forward_movement", Tag::Float(0.5f32.to_bits())),
                    ("sound", Tag::String("item.spear.use".into())),
                    (
                        "hit_sound",
                        Tag::compound([
                            ("sound_id", Tag::String("item.spear.hit".into())),
                            ("range", Tag::Float(16.0f32.to_bits())),
                        ]),
                    ),
                    (
                        "damage_conditions",
                        Tag::compound([
                            ("max_duration_ticks", Tag::Int(40)),
                            ("min_speed", Tag::Float(2.0f32.to_bits())),
                        ]),
                    ),
                    ("unknown_field", Tag::Int(1)),
                ]),
            ),
            (
                "minecraft:piercing_weapon",
                Tag::compound([
                    ("sound", Tag::String("item.spear.attack".into())),
                    ("hit_sound", Tag::String("item.spear.hit".into())),
                ]),
            ),
        ] {
            assert_eq!(
                decoded_component_value(id, &value, &reg).unwrap(),
                value,
                "{id}"
            );
        }
    }

    #[test]
    fn blocks_attacks_block_predicates_lock_and_sulfur_cube_validate() {
        let reg = Registries::default();
        // Each of these used to fall through to the unknown/custom
        // arm and retain the value verbatim, however malformed.
        for (id, value) in [
            ("minecraft:blocks_attacks", Tag::Int(5)),
            (
                "minecraft:blocks_attacks",
                Tag::compound([("block_delay_seconds", Tag::Float((-1.0f32).to_bits()))]),
            ),
            (
                "minecraft:blocks_attacks",
                Tag::compound([("damage_reductions", Tag::List(vec![Tag::Int(1)]))]),
            ),
            (
                "minecraft:blocks_attacks",
                Tag::compound([("bypassed_by", Tag::Int(1))]),
            ),
            (
                "minecraft:blocks_attacks",
                Tag::compound([("block_sound", Tag::Int(1))]),
            ),
            ("minecraft:can_break", Tag::Int(5)),
            ("minecraft:can_place_on", Tag::String("stone".into())),
            (
                "minecraft:can_break",
                Tag::compound([("blocks", Tag::Int(1))]),
            ),
            (
                "minecraft:can_place_on",
                Tag::List(vec![Tag::compound([(
                    "state",
                    Tag::compound([("axis", Tag::Int(1))]),
                )])]),
            ),
            ("minecraft:lock", Tag::Int(5)),
            (
                "minecraft:lock",
                Tag::compound([("count", Tag::String("many".into()))]),
            ),
            ("minecraft:sulfur_cube_content", Tag::Int(5)),
            (
                "minecraft:sulfur_cube_content",
                Tag::compound([("id", Tag::String("minecraft:air".into()))]),
            ),
        ] {
            assert!(
                decoded_component_value(id, &value, &reg).is_err(),
                "{id}: {value:?}"
            );
        }
        // Valid forms (including the shield's own blocks_attacks
        // shape and a single-predicate can_break) retain their
        // exact stored value.
        for (id, value) in [
            (
                "minecraft:blocks_attacks",
                Tag::compound([("disable_cooldown_scale", Tag::Float(1.0f32.to_bits()))]),
            ),
            (
                "minecraft:blocks_attacks",
                Tag::compound([
                    ("block_delay_seconds", Tag::Float(0.25f32.to_bits())),
                    (
                        "damage_reductions",
                        Tag::List(vec![Tag::compound([
                            (
                                "horizontal_blocking_angle",
                                Tag::Float(90.0f32.to_bits()),
                            ),
                            ("base", Tag::Float(0.0f32.to_bits())),
                            ("factor", Tag::Float(1.0f32.to_bits())),
                        ])]),
                    ),
                    (
                        "item_damage",
                        Tag::compound([("threshold", Tag::Float(1.0f32.to_bits()))]),
                    ),
                    (
                        "bypassed_by",
                        Tag::String("#minecraft:bypasses_armor".into()),
                    ),
                    (
                        "disabled_sound",
                        Tag::String("minecraft:item.shield.break".into()),
                    ),
                ]),
            ),
            (
                "minecraft:can_break",
                Tag::compound([("blocks", Tag::String("minecraft:stone".into()))]),
            ),
            (
                "minecraft:can_place_on",
                Tag::List(vec![Tag::compound([
                    ("blocks", Tag::List(vec![Tag::String("stone".into())])),
                    (
                        "state",
                        Tag::compound([("axis", Tag::String("y".into()))]),
                    ),
                ])]),
            ),
            (
                "minecraft:lock",
                Tag::compound([("items", Tag::String("minecraft:stone".into()))]),
            ),
            (
                "minecraft:sulfur_cube_content",
                Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
            ),
        ] {
            assert_eq!(
                decoded_component_value(id, &value, &reg).unwrap(),
                value,
                "{id}"
            );
        }
    }

    #[test]
    fn painting_variant_inline_size_is_capped_at_16() {
        let reg = Registries::default();
        let variant = |width: i32, height: i32| {
            Tag::compound([
                ("asset_id", Tag::String("minecraft:kebab".into())),
                ("width", Tag::Int(width)),
                ("height", Tag::Int(height)),
            ])
        };
        // The codec's intRange(1, 16) bounds both dimensions: the
        // largest inline variant decodes, one past it on either
        // axis (previously accepted as merely positive) rejects.
        assert_eq!(
            decoded_component_value("minecraft:painting/variant", &variant(16, 16), &reg).unwrap(),
            variant(16, 16)
        );
        for value in [variant(17, 1), variant(1, 17), variant(0, 1), variant(1, 0)] {
            assert!(
                decoded_component_value("minecraft:painting/variant", &value, &reg).is_err(),
                "{value:?}"
            );
        }
    }

    #[test]
    fn lock_nested_in_predicate_components_hits_depth_cap() {
        let reg = Registries::default();
        // `lock`'s value is an item predicate whose `components`
        // map can itself carry `lock`, so nesting is unbounded
        // unless the depth is threaded through that map (it used
        // to reset to 0, recursing until stack overflow).
        let nested_lock = |wraps: usize| {
            let mut value = Tag::compound([("count", Tag::Int(1))]);
            for _ in 0..wraps {
                value = Tag::compound([(
                    "components",
                    Tag::compound([("minecraft:lock", value)]),
                )]);
            }
            value
        };
        assert_eq!(
            decoded_component_value("minecraft:lock", &nested_lock(3), &reg).unwrap(),
            nested_lock(3)
        );
        assert!(
            decoded_component_value("minecraft:lock", &nested_lock(40), &reg).is_err()
        );
    }

    #[test]
    fn profile_id_is_a_uuid_and_written_book_pages_cap_at_100() {
        let reg = Registries::default();
        // `UUIDUtil.CODEC`: the string form must parse as a Java
        // UUID, and the int-stream arm accepts any four-element
        // numeric collection tag under NbtOps.
        for id in [
            Tag::String("069a79f4-44e9-4726-a5be-fca90e38aaf5".into()),
            Tag::IntArray(vec![1, 2, 3, 4]),
            Tag::ByteArray(vec![1, 2, 3, 4]),
            Tag::LongArray(vec![1, 2, 3, 4]),
            Tag::List(vec![Tag::Int(1), Tag::Long(2), Tag::Byte(3), Tag::Short(4)]),
        ] {
            let value = Tag::compound([("id", id)]);
            assert_eq!(
                decoded_component_value("minecraft:profile", &value, &reg).unwrap(),
                value
            );
        }
        for id in [
            Tag::String("bogus".into()),
            Tag::ByteArray(vec![1, 2, 3]),
            Tag::LongArray(vec![1, 2, 3, 4, 5]),
            Tag::List(vec![
                Tag::Int(1),
                Tag::Int(2),
                Tag::Int(3),
                Tag::String("4".into()),
            ]),
        ] {
            let value = Tag::compound([("id", id)]);
            assert!(
                decoded_component_value("minecraft:profile", &value, &reg).is_err(),
                "{value:?}"
            );
        }
        // `WrittenBookContent.CODEC` pages are `listOf(100)`, like
        // the writable book: 100 pages decode, 101 reject.
        let book = |pages: usize| {
            Tag::compound([
                ("title", Tag::String("T".into())),
                ("author", Tag::String("A".into())),
                (
                    "pages",
                    Tag::List(vec![Tag::String("page".into()); pages]),
                ),
            ])
        };
        assert_eq!(
            decoded_component_value("minecraft:written_book_content", &book(100), &reg).unwrap(),
            book(100)
        );
        assert!(
            decoded_component_value("minecraft:written_book_content", &book(101), &reg).is_err()
        );
    }

    #[test]
    fn creative_slot_lock_is_a_unit_component() {
        let reg = Registries::default();
        // `creative_slot_lock` is a `Unit.CODEC` registration like
        // `unbreakable`, but it had no decode arm at all: it fell
        // through to the unknown/custom arm, so any value
        // (`stone[creative_slot_lock=5]`) was accepted and retained
        // verbatim instead of the vanilla malformed-component error.
        for value in [
            Tag::Int(5),
            Tag::String("lock".into()),
            Tag::List(vec![]),
            Tag::Byte(1),
        ] {
            assert!(
                decoded_component_value("minecraft:creative_slot_lock", &value, &reg).is_err(),
                "{value:?}"
            );
        }
        // The Unit form decodes, and normalises to the empty
        // compound exactly like the other Unit components (fields
        // are ignored by `MapCodec.unitCodec`, not retained).
        for value in [
            Tag::compound([] as [(&str, Tag); 0]),
            Tag::compound([("unknown_field", Tag::Int(1))]),
        ] {
            assert_eq!(
                decoded_component_value("minecraft:creative_slot_lock", &value, &reg).unwrap(),
                Tag::compound([] as [(&str, Tag); 0]),
                "{value:?}"
            );
        }
    }

    #[test]
    fn compound_field_lookups_hit_and_miss_like_owned_keys() {
        // Regression guard for the `get_str` conversion: literal
        // and loop-driven (dynamic) field names must find exactly
        // the fields the allocating `get(&key.into())` found, so a
        // present-but-invalid field still rejects and a valid
        // record still retains its stored form.
        let reg = Registries::default();
        for (id, value) in [
            // Dynamic keys: equippable's boolean field loop.
            (
                "minecraft:equippable",
                Tag::compound([
                    ("slot", Tag::String("head".into())),
                    ("dispensable", Tag::String("yes".into())),
                ]),
            ),
            // Dynamic keys: sign text's two message lists.
            (
                "minecraft:sign_text_front",
                Tag::compound([(
                    "filtered_messages",
                    Tag::List(vec![Tag::String("a".into()); 5]),
                )]),
            ),
            // Dynamic keys: firework explosion's colour lists.
            (
                "minecraft:firework_explosion",
                Tag::compound([
                    ("shape", Tag::String("small_ball".into())),
                    ("fade_colors", Tag::List(vec![Tag::String("red".into())])),
                ]),
            ),
            // Dynamic keys: pot decoration sides.
            (
                "minecraft:pot_decorations",
                Tag::compound([("back", Tag::Int(1))]),
            ),
            // Literal keys inside a list entry: tool rule speed.
            (
                "minecraft:tool",
                Tag::compound([(
                    "rules",
                    Tag::List(vec![Tag::compound([
                        ("blocks", Tag::String("minecraft:stone".into())),
                        ("speed", Tag::Float((-1.0f32).to_bits())),
                    ])]),
                )]),
            ),
            // Literal keys inside a list entry: modifier operation.
            (
                "minecraft:attribute_modifiers",
                Tag::List(vec![Tag::compound([
                    ("type", Tag::String("minecraft:attack_damage".into())),
                    ("id", Tag::String("minecraft:bonus".into())),
                    ("amount", Tag::Double(2.0f64.to_bits())),
                    ("operation", Tag::String("bogus".into())),
                ])]),
            ),
        ] {
            assert!(
                decoded_component_value(id, &value, &reg).is_err(),
                "{id}: {value:?}"
            );
        }
        for (id, value) in [
            (
                "minecraft:equippable",
                Tag::compound([
                    ("slot", Tag::String("head".into())),
                    ("dispensable", Tag::Byte(1)),
                    ("swappable", Tag::Byte(0)),
                ]),
            ),
            (
                "minecraft:sign_text_front",
                Tag::compound([
                    ("messages", Tag::List(vec![Tag::String("hi".into())])),
                    (
                        "filtered_messages",
                        Tag::List(vec![Tag::String("hi".into())]),
                    ),
                ]),
            ),
            (
                "minecraft:firework_explosion",
                Tag::compound([
                    ("shape", Tag::String("small_ball".into())),
                    ("colors", Tag::List(vec![Tag::Int(0xff0000)])),
                    ("fade_colors", Tag::IntArray(vec![0x00ff00])),
                ]),
            ),
            (
                "minecraft:pot_decorations",
                Tag::compound([(
                    "front",
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                )]),
            ),
            (
                "minecraft:attribute_modifiers",
                Tag::List(vec![Tag::compound([
                    ("type", Tag::String("minecraft:attack_damage".into())),
                    ("id", Tag::String("minecraft:bonus".into())),
                    ("amount", Tag::Double(2.0f64.to_bits())),
                    ("operation", Tag::String("add_value".into())),
                ])]),
            ),
        ] {
            assert_eq!(
                decoded_component_value(id, &value, &reg).unwrap(),
                value,
                "{id}"
            );
        }
    }
}

#[cfg(test)]
mod tests;
