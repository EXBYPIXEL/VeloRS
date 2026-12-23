//! `CookingFuel` component: persistent codec plus Bedrock gameplay resolution.
//!
//! Horizon copy: `CookingFuel.CODEC` is a record of two required,
//! unconstrained resolvable fields — `burn_time` (`ResolvableInt`)
//! and `speed_multiplier` (`ResolvableFloat`) — unknown fields
//! ignored, resource keys kept unresolved in the persistent form.
//! Bedrock harmonization: Bedrock 1.21.50 has no cooking-fuel
//! component on the wire and no per-fuel speed (every vanilla fuel
//! cooks at speed 1.0; blast furnace / smoker halve both cook time
//! and burn duration in the container tick), so [`bedrock_fuel`] is
//! the single owner of the vanilla burn-time table and the furnace
//! tick / fuel-slot / hopper gates resolve through it (via the
//! `crafting::fuel_ticks` delegate) instead of restating the table.
use crate::properties::resolvable::{self, Float, Int};
use horizon_core::nbt::Tag;

fn fields(value: &Tag) -> Result<(Int<'_>, Float<'_>), &'static str> {
    if !matches!(value, Tag::Compound(_)) {
        return Err("Expected cooking fuel map");
    }
    let burn = value.get("burn_time").ok_or("Missing burn_time")?;
    let speed = value
        .get("speed_multiplier")
        .ok_or("Missing speed_multiplier")?;
    Ok((
        resolvable::int(burn).ok_or("Invalid burn_time: expected number or resource key")?,
        resolvable::float(speed)
            .ok_or("Invalid speed_multiplier: expected number or resource key")?,
    ))
}

/// Decode the two required fields, ignoring unknown fields; neither has a default or range.
/// Resource keys are identifiers, not registry lookups, and constants may be non-finite.
pub fn decode(value: &Tag) -> Result<Tag, String> {
    let (burn, speed) = fields(value)?;
    Ok(Tag::compound([
        ("burn_time", burn.to_tag()),
        ("speed_multiplier", speed.to_tag()),
    ]))
}

/// Compare live retained payloads with no allocation, serialization or UTF-16 conversion.
#[allow(dead_code)] // only caller is cfg(test) component_equal
pub(crate) fn equal(a: Option<&Tag>, b: Option<&Tag>) -> bool {
    match (
        a.and_then(|v| fields(v).ok()),
        b.and_then(|v| fields(v).ok()),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// A cooking fuel with both resolvable fields resolved to constants,
/// ready for the furnace tick. Resource-key references have no
/// Bedrock provider registry to resolve against, so they stay
/// unresolved (`None`) rather than being guessed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    /// Ticks one item burns in a furnace.
    pub burn_time: i32,
    /// Cook-speed multiplier; 1.0 is the vanilla furnace rate.
    pub speed_multiplier: f32,
}

/// Resolve a decoded/persistent component tag to constants; `None`
/// when malformed or either field is an unresolved resource key.
pub fn resolve(value: &Tag) -> Option<Resolved> {
    match fields(value).ok()? {
        (Int::Constant(burn_time), Float::Constant(speed_multiplier)) => Some(Resolved {
            burn_time,
            speed_multiplier,
        }),
        _ => None,
    }
}

/// Bedrock vanilla cooking fuel by item id: the `burn_time` table
/// (speed 1.0 for every vanilla fuel), `None` when not fuel. Bare
/// and exactly `minecraft:<name>` ids resolve; a foreign namespace
/// (or a second colon) is a different item and never fuel. Wool and
/// banners are not fuel, wooden slabs burn 150, doors/signs 200,
/// boats 1200; beds and dead bush stay out — no BDS/vendored fuel
/// evidence in this tree confirms them, so they are not guessed.
pub fn bedrock_fuel(item: &str) -> Option<Resolved> {
    // Bare and exactly `minecraft:<name>` are the forms the plain
    // matcher canonicalises; anything else refuses.
    let n = match item.strip_prefix("minecraft:") {
        Some(rest) if !rest.is_empty() && !rest.contains(':') => rest,
        Some(_) => return None,
        None if item.contains(':') => return None,
        None => item,
    };
    // Nether wood never burns: crimson/warped planks, slabs, doors,
    // signs, stairs, fences etc. are not fuel (the generic
    // _planks/_slab arms below would claim them).
    if n.starts_with("crimson_") || n.starts_with("warped_") {
        return None;
    }
    const WOODS: &[&str] = &[
        "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry",
        "pale_oak", "bamboo", "crimson", "warped",
    ];
    let wood = |s: &str| WOODS.iter().any(|w| s.starts_with(w));
    let burn_time = match n {
        "lava_bucket" => 20_000,
        "coal_block" => 16_000,
        "dried_kelp_block" => 4_001,
        "blaze_rod" => 2_400,
        "coal" | "charcoal" => 1_600,
        "scaffolding" => 400,
        "bamboo_block" | "stripped_bamboo_block" | "bamboo_mosaic" => 300,
        "bamboo" => 50,
        "stick" | "bowl" => 100,
        // `smithing_table` is NOT fuel (iron + planks, unlike the
        // wooden workstations here).
        "ladder" | "bow" | "fishing_rod" | "crossbow" | "composter" | "beehive" | "bee_nest"
        | "loom" | "cartography_table" | "fletching_table" | "chiseled_bookshelf"
        | "bamboo_mosaic_stairs" => 300,
        "wooden_sword" | "wooden_pickaxe" | "wooden_axe" | "wooden_shovel" | "wooden_hoe" => 200,
        _ if n.ends_with("_carpet") => 67,
        _ if n.ends_with("_boat") || n.ends_with("_raft") => 1_200,
        _ if n.ends_with("_hanging_sign") => 800,
        _ if n.ends_with("_slab") && wood(n) => 150,
        _ if n == "bamboo_mosaic_slab" => 150,
        _ if n.ends_with("_door") && !n.contains("iron") && !n.contains("copper") => 200,
        _ if n.ends_with("_sign") && wood(n) => 200,
        // Logs/wood/planks 300; crimson/warped stems and hyphae are
        // NOT fuel (nether wood does not burn, excluded above).
        // Bedrock registry names for the oak forms are bare
        // (`fence_gate`, `trapdoor`); the suffix arms alone missed
        // exactly those two live items.
        _ if n.ends_with("_log")
            || n.ends_with("_wood")
            || n.ends_with("_planks")
            || n.ends_with("_stairs") && wood(n)
            || n.ends_with("_fence") && wood(n)
            || n == "fence_gate"
            || n.ends_with("_fence_gate") && wood(n)
            || n == "trapdoor"
            || n.ends_with("_trapdoor") && !n.contains("iron") && !n.contains("copper")
            || n.ends_with("_button") && (wood(n) || n == "wooden_button")
            || n.ends_with("_pressure_plate") && (wood(n) || n == "wooden_pressure_plate")
            || n == "mangrove_roots"
            || matches!(
                n,
                "crafting_table"
                    | "bookshelf"
                    | "chest"
                    | "trapped_chest"
                    | "barrel"
                    | "lectern"
                    | "jukebox"
                    // `noteblock` is the Bedrock registry name; the
                    // Java spelling stays accepted like `oak_door`.
                    | "note_block"
                    | "noteblock"
                    | "daylight_detector"
            ) =>
        {
            300
        }
        // Leaves are NOT fuel; saplings and azalea stay 100.
        _ if n.ends_with("_sapling") || n == "azalea" || n == "flowering_azalea" => 100,
        _ => return None,
    };
    Some(Resolved {
        burn_time,
        speed_multiplier: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::JavaString;

    fn fuel(burn: Tag, speed: Tag) -> Tag {
        Tag::compound([("burn_time", burn), ("speed_multiplier", speed)])
    }

    #[test]
    fn cooking_fuel_requires_record_fields_but_ignores_unknowns() {
        for value in [
            Tag::Int(10),
            Tag::compound([("burn_time", Tag::Int(10))]),
            Tag::compound([("speed_multiplier", Tag::Int(1))]),
            fuel(Tag::List(vec![]), Tag::Int(1)),
            fuel(Tag::Int(1), Tag::String("BAD".into())),
            fuel(Tag::String("..:bad".into()), Tag::Int(1)),
            fuel(Tag::String(JavaString(vec![0xd800])), Tag::Int(1)),
        ] {
            assert!(decode(&value).is_err(), "{value:?}");
        }
        let value = Tag::compound([
            ("burn_time", Tag::Short(-2)),
            ("speed_multiplier", Tag::Double(0.5_f64.to_bits())),
            ("ignored", Tag::Int(99)),
        ]);
        assert_eq!(
            decode(&value).unwrap(),
            fuel(Tag::Int(-2), Tag::Float(0x3f00_0000))
        );
        assert_eq!(
            decode(&fuel(
                Tag::String(":fuel/test".into()),
                Tag::String("speed".into())
            ))
            .unwrap(),
            fuel(
                Tag::String("minecraft:fuel/test".into()),
                Tag::String("minecraft:speed".into())
            )
        );
    }

    #[test]
    fn cooking_fuel_preserves_boxed_numeric_coercion_and_float_record_equality() {
        for (input, expected) in [
            (Tag::Byte(-1), -1),
            (Tag::Short(-2), -2),
            (Tag::Int(i32::MIN), i32::MIN),
            (Tag::Long(4_294_967_297), 1),
            (Tag::Float(3.9_f32.to_bits()), 3),
            (Tag::Double((-3.9_f64).to_bits()), -3),
            (Tag::Double(f64::NAN.to_bits()), 0),
            (Tag::Double(f64::INFINITY.to_bits()), i32::MAX),
            (Tag::Double(f64::NEG_INFINITY.to_bits()), i32::MIN),
        ] {
            assert_eq!(
                decode(&fuel(input, Tag::Byte(1))).unwrap(),
                fuel(Tag::Int(expected), Tag::Float(0x3f80_0000))
            );
        }
        for (input, bits) in [
            (Tag::Byte(-1), 0xbf80_0000),
            (Tag::Short(2), 0x4000_0000),
            (Tag::Int(16_777_217), 0x4b80_0000),
            (Tag::Long(16_777_217), 0x4b80_0000),
            (Tag::Float(0x8000_0000), 0x8000_0000),
            (Tag::Double(f64::MAX.to_bits()), 0x7f80_0000),
            (Tag::Double(f64::NEG_INFINITY.to_bits()), 0xff80_0000),
            (Tag::Float(0xff80_0001), 0xff80_0001),
        ] {
            assert_eq!(
                decode(&fuel(Tag::Int(0), input)).unwrap(),
                fuel(Tag::Int(0), Tag::Float(bits))
            );
        }
        let nan_a = fuel(Tag::Int(1), Tag::Float(0x7f80_0001));
        let nan_b = fuel(Tag::Long(1), Tag::Double(f64::NAN.to_bits()));
        assert!(equal(Some(&nan_a), Some(&nan_b)));
        let positive = fuel(Tag::Int(1), Tag::Float(0));
        let negative = fuel(Tag::Int(1), Tag::Float(0x8000_0000));
        assert!(!equal(Some(&positive), Some(&negative)));
        let reference = fuel(Tag::String("1".into()), Tag::Int(1));
        assert!(!equal(
            Some(&reference),
            Some(&fuel(Tag::Int(1), Tag::Int(1)))
        ));
    }

    #[test]
    fn resolve_only_constants() {
        assert_eq!(
            resolve(&fuel(Tag::Long(1_600), Tag::Double(1.0_f64.to_bits()))),
            Some(Resolved {
                burn_time: 1_600,
                speed_multiplier: 1.0
            })
        );
        // Resource keys persist through the codec but do not resolve.
        assert_eq!(resolve(&fuel(Tag::String("burn".into()), Tag::Int(1))), None);
        assert_eq!(resolve(&fuel(Tag::Int(1), Tag::String("speed".into()))), None);
        assert_eq!(resolve(&Tag::Int(1)), None);
    }

    #[test]
    fn bedrock_fuel_is_the_vanilla_burn_table() {
        let burn = |item| bedrock_fuel(item).map(|f| f.burn_time);
        for (item, ticks) in [
            ("minecraft:lava_bucket", 20_000),
            ("coal_block", 16_000),
            ("minecraft:dried_kelp_block", 4_001),
            ("minecraft:blaze_rod", 2_400),
            ("minecraft:coal", 1_600),
            ("charcoal", 1_600),
            ("minecraft:scaffolding", 400),
            ("minecraft:oak_planks", 300),
            ("minecraft:oak_log", 300),
            ("minecraft:fence_gate", 300),
            ("minecraft:trapdoor", 300),
            ("minecraft:noteblock", 300),
            ("minecraft:note_block", 300),
            ("minecraft:wooden_button", 300),
            ("minecraft:ladder", 300),
            ("minecraft:composter", 300),
            ("minecraft:oak_boat", 1_200),
            ("minecraft:oak_hanging_sign", 800),
            ("minecraft:oak_door", 200),
            ("minecraft:oak_sign", 200),
            ("minecraft:wooden_pickaxe", 200),
            ("minecraft:oak_slab", 150),
            ("minecraft:stick", 100),
            ("minecraft:oak_sapling", 100),
            ("minecraft:red_carpet", 67),
            ("minecraft:bamboo", 50),
        ] {
            assert_eq!(burn(item), Some(ticks), "{item}");
            assert_eq!(bedrock_fuel(item).unwrap().speed_multiplier, 1.0);
        }
        for item in [
            "other:coal",
            "minecraft:other:coal",
            "minecraft:",
            "",
            "minecraft:stone",
            "minecraft:white_wool",
            "minecraft:white_banner",
            "minecraft:oak_leaves",
            "minecraft:smithing_table",
            "minecraft:stone_slab",
            "minecraft:iron_door",
            "minecraft:iron_trapdoor",
            "minecraft:copper_trapdoor",
            "minecraft:crimson_planks",
            "minecraft:crimson_stem",
            "minecraft:warped_trapdoor",
            "minecraft:red_bed",
            "minecraft:dead_bush",
        ] {
            assert_eq!(bedrock_fuel(item), None, "{item}");
        }
    }
}
