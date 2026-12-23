//! Live lane `snow_freeze`: vanilla `minecraft:freeze_top_layer`
//! computed by the vendored Horizon feature body, not by a local
//! walk. The algorithm is Horizon's own
//! `worldgen::snow_freeze::SnowAndFreezeFeature::place`
//! (crates/horizon-world, 115 lines: per column, MotionBlocking
//! height, `biome_should_freeze(below, require_edge=false)` ->
//! ice, then `biome_should_snow(top)` -> snow + snowy=true flip
//! on grass_block/podzol/mycelium), and the two predicates are
//! Horizon's own `worldgen::biome_weather::BiomeWeatherBindings::
//! should_freeze` / `should_snow` over Horizon's own
//! `BiomeTemperature` (height-adjusted temperature, frozen
//! modifier noise, precipitation gate, block-light < 10 gate).
//! This file is only the Bedrock boundary adapter those APIs
//! require: a synthetic Java registry (the exact states the
//! feature/weather bindings look up), a `FeatureWorld` +
//! `PlacementContext` over the assembled Bedrock `ChunkData`,
//! and the Bedrock-biome-id -> vanilla temperature-settings
//! table. No freeze/snow decision is reimplemented here; the
//! only local judgements are boundary facts Horizon cannot know:
//! which Bedrock runtime id reads as which synthetic state, the
//! MotionBlocking height of a Bedrock column, whether a snow
//! layer survives on the Bedrock block below (full top face,
//! approximated by the name sets in `snow_survives_on` — the
//! vendored `block_survival` SnowLayer rule needs the full Java
//! registry + collision shapes + cannot/support-override tags,
//! none of which exist on the Bedrock side; see BLOCKED), and
//! block light = 0 during generation (same answer Horizon's
//! own decoration region gives: "Lighting has not run during
//! FEATURES").
//!
//! LIVE (group E wiring, 2026-12-16; no cargo in this
//! lane, BDS diff + golden re-pin + phone test owed).
//! `Gen::generate` in `src/worldgen.rs` calls
//! `crate::live48::snow_freeze::freeze_top_layer(&mut chunk)`
//! on the assembled chunk (terrain + decoration +
//! structures, before `validate_chunk_features` /
//! `features::fix_chunk`), and the local
//! `Gen::freeze_top_layer` walk is deleted, and the
//! fill/lake freeze decisions delegate to
//! `biome_freezes_at` above (one temperature owner).
//! Caller contract is on `freeze_top_layer` below.
//!
//! Behaviour deltas vs the deleted local walk (intentional,
//! vanilla/Horizon-shaped; BDS diff + golden re-pin owed, do
//! not weaken): snow now settles on any full-top-face block
//! except the `cannot_support_snow_layer` set (ice and
//! packed_ice — BDS frozen surfaces are bare ice, per the
//! local caller's harvest note; blue_ice is not in that set
//! and its full top face does carry snow), and plants still block
//! snow because MotionBlocking height stops under them and
//! `should_snow` requires air/snow at the top cell); water
//! freezes at any height the temperature gate passes, not
//! only at sea level; altitude freeze uses Horizon's
//! height-adjusted temperature for every biome in the table
//! (windswept 0.2, taiga 0.25, old-growth pine 0.3, spruce
//! 0.25), replacing the local cold-list + three-base table.
//! The snowy=true flip has no Bedrock state to land on
//! (Bedrock grass_block/podzol/mycelium carry no `snowy`
//! property; the snow layer above renders the snowy side), so
//! that write is absorbed at the boundary, not faked.
//!
//! BLOCKED remainder, honestly:
//! `grep -rn "cannot_support_snow_layer" src/` has no Bedrock
//! tag data, so `block_survives` cannot delegate to the
//! vendored survival rule without the Java registry/collision
//! stack; `snow_survives_on` is the documented boundary
//! approximation until a Bedrock full-face table exists.
//! Deep-frozen-ocean keeps the old local parity settings
//! (base 0.0 + Frozen modifier, as `ice_top_at` already used)
//! rather than Java's 0.5, so fill ice and this pass cannot
//! disagree; BDS diff owed. No cargo ran in this lane: the
//! tests below are written against the real APIs read in the
//! vendored sources but are unexecuted until integration.
//!
//! Pass-6 adapter audit (2026-12-16) fixed the fluid-bearing
//! non-liquid blocks: kelp/seagrass/tall_seagrass and living
//! coral fans carry a water fluid state, so vanilla
//! MotionBlocking (`blocksMotion || !fluid.isEmpty`, Horizon's
//! `heightmap.rs:54`) stops above them, and `should_freeze`
//! never fires on them (not LiquidBlocks) — the adapter had
//! them non-motion-blocking, so it froze the water cell under
//! a kelp/seagrass top into ice. `bubble_column` was mapped
//! to the synthetic water state, so it froze into ice too;
//! it now reads as the solid sentinel for the liquid-block
//! test while `fluid_state`/`water_at` still answer water
//! (its fluid state is water, which is also what the
//! require_edge neighbour test reads). Snow survival also
//! gained the partial-top names the set missed (skulls/heads,
//! slime/honey, dragon egg, candle cake, item frames, end
//! portal frame). Remaining name-only limit, unchanged:
//! Bedrock `ChunkData` has no liquid layer, so a waterlogged
//! slab/stair/fence reads by name alone and its fluid is
//! invisible here (registry.rs:29, same limit).
//!
//! Pass-7 adapter audit (2026-12-16) fixed the remaining
//! generated-top name gaps: farm stems/crops
//! (melon/pumpkin/attached stems, pitcher/torchflower crop),
//! eyeblossom, leaf_litter and cactus_flower are dry plants
//! (non-MotionBlocking, no snow support — snow used to settle
//! above a stem top in snowy-village farms); glass panes,
//! iron bars and amethyst buds/cluster have partial top
//! projections, so no snow survives on them (panes/bars stay
//! MotionBlocking, buds/cluster do not); lantern/chain/
//! end_rod/lightning_rod/sea_pickle have no collision, so
//! MotionBlocking stops under them (a lantern over water no
//! longer shields the water cell from freezing). Potted
//! plants and the cave_vines_* variants now match by prefix
//! like flower_pot/cave_vines already did. Full-footprint
//! partial-height blocks (bed, farmland, dirt_path,
//! enchanting_table, stonecutter, daylight_detector) were
//! checked and deliberately NOT added: vanilla's sturdy-face
//! test is the top projection, which is the full square for
//! those, so snow does survive on them.
//!
//! Pass-8 adapter audit (2026-12-16) fixed campfire /
//! soul_campfire: vanilla campfires have no collision
//! (`blocksMotion` false, dry fluid), so MotionBlocking
//! stops under them — the adapter counted them
//! motion-blocking with a snow-supporting top, so it
//! settled a snow layer on snowy-village campfires and a
//! campfire over water shielded the water cell from
//! freezing (same shape as the pass-7 lantern). A
//! waterlogged campfire still reads dry by name (the
//! name-only fluid limit above). Snow survival also
//! gained the remaining inset/partial tops: respawn
//! anchor (cauldron-like ring), mangrove roots (lattice),
//! heavy core and sniffer egg (inset cubes); those four
//! collide, so they stay MotionBlocking.
//!
//! Pass-9 blue-ice audit (2026-12-16): snow does survive on
//! blue_ice (in neither snow tag, full top face), but the
//! check order was wrong around it — packed_ice (and
//! barrier) are in `cannot_support_snow_layer` yet carried
//! snow, and honey_block is in `support_override_snow_layer`
//! yet refused. `snow_survives_on` now runs vanilla's order
//! explicitly: cannot, then override, then full-face sets.
//!
//! Pass-10 adapter audit (2026-12-18) fixed the newer dry
//! plants the name sets missed (wildflowers, bush,
//! firefly_bush, short/tall dry grass — all generated by
//! the tree/blob lanes, all no-collision, so MotionBlocking
//! stops under them and no snow settles above them; the
//! adapter counted them motion-blocking with a
//! snow-supporting top) and the renamed/new chains
//! (iron_chain, copper_chain match by `_chain` suffix like
//! the original `chain`: no collision, no sturdy top, so a
//! chain over water no longer shields the water cell from
//! freezing, same shape as the pass-7 lantern). The
//! bundled Bedrock registry does not carry those names yet
//! (it still has plain `chain`), so today they read as the
//! solid sentinel upstream; the sets are the forward guard
//! for the registry/multi-version update, pinned by the
//! name-set contract test rather than an end-to-end column.

use std::collections::HashMap;

use horizon_world::registry::{BlockRegistry, BlockStateId};
use horizon_world::worldgen::biome::BiomeId;
use horizon_world::worldgen::biome_temperature::{
    BiomeTemperature, BiomeTemperatureSettings, TemperatureModifier,
};
use horizon_world::worldgen::biome_weather::BiomeWeatherBindings;
use horizon_world::worldgen::block_feature::FeatureBlockBindings;
use horizon_world::worldgen::feature::FeatureWorld;
use horizon_world::worldgen::placement::{PlacementContext, PlacementQueryError};
use horizon_world::worldgen::snow_freeze::SnowAndFreezeFeature;

use crate::config::SEA_LEVEL;
use crate::worldgen::{
    ChunkData, MAX_Y, MIN_Y, BIOME_DEEP_FROZEN_OCEAN, BIOME_FROZEN_OCEAN,
    BIOME_FROZEN_PEAKS, BIOME_FROZEN_RIVER, BIOME_GROVE, BIOME_ICE_MOUNTAINS,
    BIOME_ICE_SPIKES, BIOME_JAGGED_PEAKS, BIOME_MOUNTAINS, BIOME_OLD_GROWTH_PINE,
    BIOME_OLD_GROWTH_PINE_HILLS, BIOME_OLD_GROWTH_SPRUCE, BIOME_SNOWY_BEACH,
    BIOME_SNOWY_PLAINS, BIOME_SNOWY_SLOPES, BIOME_SNOWY_TAIGA,
    BIOME_SNOWY_TAIGA_HILLS, BIOME_STONY_SHORE, BIOME_TAIGA,
    BIOME_TAIGA_HILLS, BIOME_CHERRY_GROVE, BIOME_COLD_OCEAN,
    BIOME_DEEP_COLD_OCEAN, BIOME_DEEP_LUKEWARM_OCEAN,
    BIOME_DEEP_OCEAN, BIOME_LUKEWARM_OCEAN, BIOME_MEADOW,
    BIOME_OCEAN, BIOME_RIVER, BIOME_WINDSWEPT_FOREST,
    BIOME_WINDSWEPT_GRAVELLY_HILLS, BIOME_BADLANDS, BIOME_BADLANDS_PLATEAU,
    BIOME_DEEP_WARM_OCEAN, BIOME_DESERT, BIOME_DESERT_HILLS,
    BIOME_ERODED_BADLANDS, BIOME_SAVANNA, BIOME_SAVANNA_PLATEAU,
    BIOME_WARM_OCEAN, BIOME_WINDSWEPT_SAVANNA, BIOME_WOODED_BADLANDS,
};

// Synthetic Java registry states, in build order. Only the
// states Horizon's feature/weather bindings resolve by name
// (air trio, ice, snow, water, lava, the three snowy blocks in
// both snowy variants) plus one solid sentinel for every other
// Bedrock block. A test pins these ids to the registry's own
// default-state lookups.
const S_AIR: BlockStateId = BlockStateId(0);
const S_CAVE_AIR: BlockStateId = BlockStateId(1);
const S_VOID_AIR: BlockStateId = BlockStateId(2);
const S_ICE: BlockStateId = BlockStateId(3);
const S_SNOW: BlockStateId = BlockStateId(4);
const S_WATER: BlockStateId = BlockStateId(5);
const S_LAVA: BlockStateId = BlockStateId(6);
const S_GRASS: BlockStateId = BlockStateId(7);
const S_GRASS_SNOWY: BlockStateId = BlockStateId(8);
const S_PODZOL: BlockStateId = BlockStateId(9);
const S_PODZOL_SNOWY: BlockStateId = BlockStateId(10);
const S_MYCELIUM: BlockStateId = BlockStateId(11);
const S_MYCELIUM_SNOWY: BlockStateId = BlockStateId(12);
const S_SOLID: BlockStateId = BlockStateId(13);

fn synthetic_registry() -> BlockRegistry {
    use horizon_core::nbt::Tag;
    let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
    let snowy = |id: &str, value: &str| {
        Tag::compound([
            ("id", Tag::String(id.into())),
            (
                "properties",
                Tag::compound([("snowy", Tag::String(value.into()))]),
            ),
        ])
    };
    // Water/lava MUST carry `level`: FeatureBlockBindings::new
    // builds FluidStateTable over every registry state and
    // FluidState::from_block rejects a liquid without a valid
    // level — plain water/lava here made bindings construction
    // fail (pass-3 fix; ids unchanged, level 0 = source).
    let liquid = |id: &str| {
        Tag::compound([
            ("id", Tag::String(id.into())),
            (
                "properties",
                Tag::compound([("level", Tag::String("0".into()))]),
            ),
        ])
    };
    let snow = Tag::compound([
        ("id", Tag::String("minecraft:snow".into())),
        (
            "properties",
            Tag::compound([("layers", Tag::String("1".into()))]),
        ),
    ]);
    BlockRegistry::from_nbt(&Tag::compound([
        ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
        (
            "states",
            Tag::List(vec![
                plain("minecraft:air"),
                plain("minecraft:cave_air"),
                plain("minecraft:void_air"),
                plain("minecraft:ice"),
                snow,
                liquid("minecraft:water"),
                liquid("minecraft:lava"),
                snowy("minecraft:grass_block", "false"),
                snowy("minecraft:grass_block", "true"),
                snowy("minecraft:podzol", "false"),
                snowy("minecraft:podzol", "true"),
                snowy("minecraft:mycelium", "false"),
                snowy("minecraft:mycelium", "true"),
                plain("minecraft:stone"),
            ]),
        ),
        (
            "defaults",
            Tag::compound([
                ("minecraft:air", Tag::Int(0)),
                ("minecraft:cave_air", Tag::Int(1)),
                ("minecraft:void_air", Tag::Int(2)),
                ("minecraft:ice", Tag::Int(3)),
                ("minecraft:snow", Tag::Int(4)),
                ("minecraft:water", Tag::Int(5)),
                ("minecraft:lava", Tag::Int(6)),
                ("minecraft:grass_block", Tag::Int(7)),
                ("minecraft:podzol", Tag::Int(9)),
                ("minecraft:mycelium", Tag::Int(11)),
                ("minecraft:stone", Tag::Int(13)),
            ]),
        ),
    ]))
    .expect("synthetic snow/freeze registry is valid")
}

/// Vanilla climate settings for a Bedrock biome id, for every
/// surface biome that can freeze or snow at any height, the
/// altitude-freeze biomes, and the 0.5-base group (meadow /
/// cherry grove / river / the non-frozen oceans, pass 5):
/// 0.5 cannot reach the 0.15 threshold inside the build
/// height either (cooling above sea_level+17 is
/// `(variation + y - 80) * 0.05 / 40` with variation in
/// [-8, 8], so at MAX_Y=319 the coldest 0.5 column is
/// ~0.19), but carrying vanilla's real settings keeps this
/// table truthful for reuse and for any future MAX_Y raise.
/// The dry biomes (desert/savanna/badlands families) carry
/// vanilla's `has_precipitation: false` explicitly: the warm
/// default's `true` made `precipitation_at` answer Rain
/// where vanilla answers None, so the precipitation
/// decision itself was wrong even though the >= 1.0 bases
/// keep `should_snow`/`should_freeze` output unchanged
/// inside the build height. Every remaining surface biome
/// is >= 0.6 base with precipitation, so the warm default
/// is exact, not an approximation, for the cold/
/// precipitation decision. Cave biomes (lush/dripstone/
/// deep-dark) are out of scope: `biome_at` reads the surface
/// `biomes` array only. Downfall only matters through
/// `has_precipitation`; values are vanilla's.
pub fn temperature_settings(bedrock_biome: i32) -> BiomeTemperatureSettings {
    let (base_temperature, modifier, has_precipitation, downfall) =
        match bedrock_biome {
            BIOME_SNOWY_PLAINS | BIOME_ICE_SPIKES | BIOME_ICE_MOUNTAINS
            | BIOME_FROZEN_RIVER => (0.0, TemperatureModifier::None, true, 0.5),
            BIOME_SNOWY_TAIGA | BIOME_SNOWY_TAIGA_HILLS => {
                (-0.5, TemperatureModifier::None, true, 0.4)
            }
            BIOME_GROVE => (-0.2, TemperatureModifier::None, true, 0.8),
            BIOME_SNOWY_SLOPES => (-0.3, TemperatureModifier::None, true, 0.9),
            BIOME_JAGGED_PEAKS | BIOME_FROZEN_PEAKS => {
                (-0.7, TemperatureModifier::None, true, 0.9)
            }
            BIOME_SNOWY_BEACH => (0.05, TemperatureModifier::None, true, 0.3),
            // Frozen modifier: noise patches raise the base to
            // 0.2, leaving open cracks. Deep-frozen keeps the
            // local parity base (see header BLOCKED note).
            BIOME_FROZEN_OCEAN | BIOME_DEEP_FROZEN_OCEAN => {
                (0.0, TemperatureModifier::Frozen, true, 0.5)
            }
            // Stony shore is vanilla 0.2 too (altitude freeze
            // like windswept); pass 3 added it — the warm
            // default silently missed its high columns.
            BIOME_MOUNTAINS | BIOME_WINDSWEPT_GRAVELLY_HILLS | BIOME_WINDSWEPT_FOREST
            | BIOME_STONY_SHORE => {
                (0.2, TemperatureModifier::None, true, 0.3)
            }
            BIOME_TAIGA | BIOME_TAIGA_HILLS | BIOME_OLD_GROWTH_SPRUCE => {
                (0.25, TemperatureModifier::None, true, 0.8)
            }
            BIOME_OLD_GROWTH_PINE | BIOME_OLD_GROWTH_PINE_HILLS => {
                (0.3, TemperatureModifier::None, true, 0.8)
            }
            BIOME_MEADOW | BIOME_CHERRY_GROVE => {
                (0.5, TemperatureModifier::None, true, 0.8)
            }
            BIOME_RIVER | BIOME_OCEAN | BIOME_DEEP_OCEAN
            | BIOME_LUKEWARM_OCEAN | BIOME_DEEP_LUKEWARM_OCEAN
            | BIOME_COLD_OCEAN | BIOME_DEEP_COLD_OCEAN
            | BIOME_WARM_OCEAN | BIOME_DEEP_WARM_OCEAN => {
                (0.5, TemperatureModifier::None, true, 0.5)
            }
            // Dry biomes: vanilla has_precipitation=false,
            // downfall 0. Without these arms they fell into
            // the warm default and precipitation_at answered
            // Rain instead of None (the is_cold/precipitation
            // decision output this pass fixes).
            BIOME_DESERT | BIOME_DESERT_HILLS | BIOME_BADLANDS
            | BIOME_ERODED_BADLANDS | BIOME_WOODED_BADLANDS
            | BIOME_BADLANDS_PLATEAU => {
                (2.0, TemperatureModifier::None, false, 0.0)
            }
            BIOME_SAVANNA => (1.2, TemperatureModifier::None, false, 0.0),
            BIOME_SAVANNA_PLATEAU => {
                (1.0, TemperatureModifier::None, false, 0.0)
            }
            BIOME_WINDSWEPT_SAVANNA => {
                (1.1, TemperatureModifier::None, false, 0.0)
            }
            _ => (0.8, TemperatureModifier::None, true, 0.4),
        };
    BiomeTemperatureSettings {
        base_temperature,
        modifier,
        has_precipitation,
        downfall,
    }
}

/// Single-owner freeze decision for a surface column top:
/// vanilla precipitation gate plus Horizon's
/// height-adjusted temperature below the 0.15 threshold.
/// The terrain fill's pre-frozen ice top and the cave-trio
/// lake freeze both answer through here, so they cannot
/// disagree with `freeze_top_layer`'s own table (the former
/// worldgen `COLD_BIOMES` / altitude-base duplicate tables
/// missed stony_shore and old-growth-pine-hills and
/// bypassed the frozen-ocean modifier cracks).
/// Snowy surface biomes (base temperature below 0.15,
/// excluding frozen water): single owner, formerly the
/// worldgen `SNOW_BIOMES` table.
pub const SNOW_BIOMES: &[i32] = &[
    BIOME_SNOWY_PLAINS, BIOME_SNOWY_TAIGA, BIOME_GROVE,
    BIOME_SNOWY_SLOPES, BIOME_JAGGED_PEAKS, BIOME_FROZEN_PEAKS,
    BIOME_ICE_SPIKES, BIOME_SNOWY_BEACH, BIOME_SNOWY_TAIGA_HILLS,
    BIOME_ICE_MOUNTAINS,
];

pub fn biome_freezes_at(biome: i32, x: i32, top_y: i32, z: i32) -> bool {
    let settings = temperature_settings(biome);
    settings.has_precipitation
        && settings.height_adjusted(
            horizon_core::position::BlockPos::new(x, top_y, z),
            SEA_LEVEL,
        ) < 0.15
}

/// Whether a snow layer survives on this Bedrock block (short
/// name): vanilla `SnowLayerBlock.canSurvive`, in vanilla's
/// order — `cannot_support_snow_layer` refuses first, then
/// `support_override_snow_layer` accepts, then a full up face
/// (or a full 8-layer snow layer) accepts. Boundary
/// approximation by name, same order: the cannot set is
/// exactly `ice`/`packed_ice`/`barrier`, so packed_ice refuses
/// despite its full top face (BDS frozen surfaces are bare
/// ice, per the local caller's harvest note; pass 3 fixed
/// snowing on fresh ice, and packed_ice was the same defect
/// left behind), while blue_ice is in neither tag and its
/// full top face carries snow like other full cubes, logs
/// and leaves. The override set (`honey_block`/`soul_sand`/
/// `mud`) accepts before the partial-top sets below, so the
/// inset honey_block carries snow where slime_block does not.
/// Plants, fluids, air and partial blocks (slabs/stairs/
/// fences/...) refuse. A 1-layer snow_layer does not support
/// more snow either (only 8 layers do), which keeps an
/// already-snowed column stable without stacking.
fn snow_survives_on(short: &str) -> bool {
    // Vanilla order contract: cannot-support, then
    // support-override, then the full-face approximation.
    if matches!(short, "ice" | "packed_ice" | "barrier") {
        return false;
    }
    if matches!(short, "honey_block" | "soul_sand" | "mud") {
        return true;
    }
    if matches!(
        short,
        "air" | "cave_air" | "void_air" | "ice" | "water" | "flowing_water" | "lava"
            | "flowing_lava" | "bubble_column" | "kelp" | "seagrass"
            | "tall_seagrass" | "lily_pad" | "fire" | "soul_fire" | "torch"
            | "soul_torch" | "redstone_torch" | "unlit_redstone_torch"
            | "lever" | "redstone_wire" | "rail" | "golden_rail"
            | "detector_rail" | "activator_rail" | "carpet" | "ladder"
            | "vine" | "tripwire" | "tripwire_hook" | "cobweb" | "scaffolding"
            | "nether_portal" | "end_portal" | "end_gateway" | "sugar_cane"
            | "bamboo" | "cactus" | "wheat" | "carrots" | "potatoes"
            | "beetroots" | "nether_wart" | "cocoa" | "sweet_berry_bush"
            | "grass" | "short_grass" | "tall_grass" | "fern"
            | "large_fern" | "deadbush" | "dead_bush" | "brown_mushroom"
            | "red_mushroom" | "pink_petals" | "azalea" | "flowering_azalea"
            | "small_dripleaf_block" | "moss_carpet" | "pale_moss_carpet"
            | "snow_layer" | "pointed_dripstone" | "glow_lichen"
            | "cave_vines" | "twisting_vines" | "weeping_vines"
            | "hanging_roots" | "spore_blossom" | "big_dripleaf"
            | "mangrove_propagule" | "chorus_plant" | "chorus_flower"
            | "flower_pot" | "standing_sign" | "wall_sign" | "hanging_sign"
            | "wall_hanging_sign" | "button" | "stone_button"
            // Partial top faces (projection is not the full
            // square, so vanilla's sturdy-face test fails):
            // village/structure furniture the old snowable
            // list also never snowed (pass 5).
            | "chest" | "trapped_chest" | "ender_chest" | "composter"
            | "cauldron" | "water_cauldron" | "lava_cauldron"
            | "powder_snow_cauldron" | "hopper" | "anvil"
            | "chipped_anvil" | "damaged_anvil" | "brewing_stand"
            | "grindstone" | "lectern" | "bell" | "cake"
            | "lantern" | "soul_lantern" | "end_rod"
            | "lightning_rod" | "chain" | "decorated_pot"
            | "conduit" | "turtle_egg" | "frogspawn" | "sea_pickle"
            | "resin_clump" | "sculk_vein" | "pale_hanging_moss"
            | "structure_void" | "light_block" | "moving_block"
            | "piston_arm_collision"
            // Inset/partial top faces (pass 6): skulls and
            // heads are 8-wide, slime 14-wide (honey is the
            // same shape but support-override accepts it
            // above), dragon egg and candle cake inset like
            // cake, item frames thin, end portal frame a ring.
            | "slime_block" | "dragon_egg"
            | "candle_cake" | "item_frame" | "glow_item_frame"
            | "end_portal_frame"
            // Pass 7: farm stems/crops and dry plants, panes/
            // bars and amethyst (partial top projection).
            | "melon_stem" | "pumpkin_stem" | "attached_melon_stem"
            | "attached_pumpkin_stem" | "pitcher_crop"
            | "torchflower_crop" | "closed_eyeblossom"
            | "open_eyeblossom" | "leaf_litter" | "cactus_flower"
            | "iron_bars" | "glass_pane" | "stained_glass_pane"
            | "amethyst_cluster"
            // Pass 8: campfires (no collision, no sturdy
            // top) and inset/partial tops.
            | "campfire" | "soul_campfire" | "respawn_anchor"
            | "mangrove_roots" | "heavy_core" | "sniffer_egg"
            // Pass 10: newer dry plants, no sturdy top.
            | "wildflowers" | "bush" | "firefly_bush"
            | "short_dry_grass" | "tall_dry_grass"
    ) || short.starts_with("potted_")
        || short.ends_with("_chain")
        || short.starts_with("cave_vines")
        || short.ends_with("_pane")
        || short.ends_with("_amethyst_bud")
        || short.ends_with("_sapling")
        || short.ends_with("_skull")
        || short.ends_with("_head")
        || short.ends_with("_slab")
        || short.ends_with("_stairs")
        || short.ends_with("_fence")
        || short.ends_with("_fence_gate")
        || short.ends_with("_wall")
        || short.ends_with("_door")
        || short.ends_with("_trapdoor")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_button")
        || short.ends_with("_sign")
        || short.ends_with("_banner")
        || short.ends_with("_candle")
        || short.ends_with("_coral")
        || short.ends_with("_coral_fan")
        || short.ends_with("_coral_wall_fan")
    {
        return false;
    }
    // Flowers and other one-cell plants share no suffix; the
    // MotionBlocking height already stops under them, so this
    // set only guards snow written beside a plant top.
    !matches!(
        short,
        "dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet"
            | "oxeye_daisy" | "cornflower" | "lily_of_the_valley"
            | "wither_rose" | "torchflower" | "sunflower" | "lilac"
            | "rose_bush" | "peony" | "pitcher_plant" | "tulip"
    ) && !short.ends_with("_tulip")
}

/// MotionBlocking for a Bedrock short name: vanilla's
/// predicate is `blocksMotion || !fluidState.isEmpty`, so
/// solid blocks, fluids, and fluid-bearing blocks (kelp,
/// seagrass, bubble column, living coral fans — pass 6)
/// count, while dry plants, torches, rails and other
/// non-colliding decorations do not, so the height stops
/// under them and snow cannot replace them. Snow layer itself
/// is not motion-blocking in vanilla, but counting it keeps
/// an already-snowed column stable: height lands one above
/// the layer, `should_snow` sees air there, and
/// `block_survives` refuses a second layer on a 1-layer
/// `snow_layer` (see `snow_survives_on`), so nothing stacks.
fn motion_blocking(short: &str) -> bool {
    !matches!(
        short,
        "air" | "cave_air" | "void_air" | "grass" | "short_grass"
            | "tall_grass" | "fern" | "large_fern"
            | "deadbush" | "dead_bush" | "brown_mushroom"
            | "red_mushroom" | "pink_petals"
            | "azalea" | "flowering_azalea" | "small_dripleaf_block"
            | "moss_carpet" | "pale_moss_carpet" | "torch" | "soul_torch"
            | "redstone_torch" | "unlit_redstone_torch" | "lever"
            | "redstone_wire" | "rail" | "golden_rail" | "detector_rail"
            | "activator_rail" | "tripwire" | "tripwire_hook" | "vine"
            | "ladder" | "glow_lichen" | "hanging_roots" | "spore_blossom"
            | "pointed_dripstone" | "flower_pot" | "standing_sign"
            | "wall_sign" | "hanging_sign" | "wall_hanging_sign" | "fire"
            | "soul_fire"
            | "lily_pad" | "sugar_cane" | "wheat" | "carrots" | "potatoes"
            | "beetroots" | "nether_wart" | "cocoa" | "sweet_berry_bush"
            | "dandelion" | "poppy" | "blue_orchid" | "allium"
            | "azure_bluet" | "oxeye_daisy" | "cornflower"
            | "lily_of_the_valley" | "wither_rose" | "torchflower"
            | "sunflower" | "lilac" | "rose_bush" | "peony"
            | "pitcher_plant" | "big_dripleaf" | "mangrove_propagule"
            | "cave_vines" | "twisting_vines" | "weeping_vines"
            | "cobweb" | "scaffolding" | "carpet" | "resin_clump"
            | "sculk_vein" | "pale_hanging_moss" | "structure_void"
            | "light_block" | "turtle_egg" | "frogspawn"
            // Pass 7: dry farm stems/crops and plants, plus
            // no-collision decorations (lantern/chain/end_rod/
            // lightning_rod/sea_pickle/amethyst) — vanilla
            // blocksMotion is false and they carry no fluid,
            // so the height stops under them. Panes/bars are
            // NOT here: they collide and stay MotionBlocking.
            | "melon_stem" | "pumpkin_stem" | "attached_melon_stem"
            | "attached_pumpkin_stem" | "pitcher_crop"
            | "torchflower_crop" | "closed_eyeblossom"
            | "open_eyeblossom" | "leaf_litter" | "cactus_flower"
            | "lantern" | "soul_lantern" | "chain" | "end_rod"
            | "lightning_rod" | "sea_pickle" | "amethyst_cluster"
            // Pass 8: campfires have no collision, so the
            // height stops under them like a lantern.
            | "campfire" | "soul_campfire"
            // Pass 10: newer dry plants, no collision.
            | "wildflowers" | "bush" | "firefly_bush"
            | "short_dry_grass" | "tall_dry_grass"
    ) && !short.starts_with("potted_")
        && !short.ends_with("_chain")
        && !short.starts_with("cave_vines")
        && !short.ends_with("_amethyst_bud")
        && !short.ends_with("_sapling")
        && !short.ends_with("_tulip")
        && !short.ends_with("_button")
        && !short.ends_with("_pressure_plate")
        && !short.ends_with("_sign")
        && !short.ends_with("_banner")
        && !short.ends_with("_candle")
    // Coral fans are not excluded (pass 6): generated fans
    // are underwater and waterlogged, so their fluid state
    // makes them MotionBlocking like kelp/seagrass.
}

/// `FeatureWorld` + `PlacementContext` over one assembled
/// Bedrock chunk. Positions are world coordinates; the chunk
/// is the 16x16 footprint the feature walks. Reads outside the
/// footprint or build height answer air (the feature never
/// asks: origin is the chunk corner, height is in-chunk).
struct ChunkFreezeWorld<'a> {
    chunk: &'a mut ChunkData,
    weather: Option<BiomeWeatherBindings>,
    temperatures: HashMap<i32, BiomeTemperature>,
    names: HashMap<i32, String>,
    ice_rt: i32,
    snow_rt: i32,
}

impl ChunkFreezeWorld<'_> {
    fn short_name(&mut self, runtime: i32) -> &str {
        self.names.entry(runtime).or_insert_with(|| {
            if runtime == crate::registry::air_hash() {
                return "air".to_owned();
            }
            crate::registry::registry()
                .by_hash
                .get(&runtime)
                .map(|(name, _)| {
                    name.rsplit(':').next().unwrap_or(name).to_owned()
                })
                // Pass 4: an unknown runtime (edit/other-version
                // hash) must read as the solid sentinel, never
                // air — as air it was non-motion-blocking, so
                // `height` stopped on it, `should_snow` saw air
                // there, and the snow write overwrote the block.
                .unwrap_or_else(|| "stone".to_owned())
        })
    }

    fn local(&self, position: [i32; 3]) -> Option<(i32, i32)> {
        let lx = position[0] - self.chunk.cx * 16;
        let lz = position[2] - self.chunk.cz * 16;
        ((0..16).contains(&lx) && (0..16).contains(&lz)).then_some((lx, lz))
    }

    fn synthetic_at(&mut self, position: [i32; 3]) -> BlockStateId {
        let Some((lx, lz)) = self.local(position) else {
            return S_AIR;
        };
        let runtime = self.chunk.block_at(lx, position[1], lz);
        match self.short_name(runtime) {
            "air" => S_AIR,
            "cave_air" => S_CAVE_AIR,
            "void_air" => S_VOID_AIR,
            "ice" => S_ICE,
            "snow_layer" => S_SNOW,
            // Only true LiquidBlocks read as synthetic water:
            // bubble_column/kelp/seagrass carry a water fluid
            // state but are not LiquidBlocks, so vanilla
            // should_freeze never fires on them (pass 6;
            // bubble_column used to freeze into ice here).
            // Their fluid is answered by has_water_fluid.
            "water" | "flowing_water" => S_WATER,
            "lava" | "flowing_lava" => S_LAVA,
            "grass_block" => S_GRASS,
            "podzol" => S_PODZOL,
            "mycelium" => S_MYCELIUM,
            _ => S_SOLID,
        }
    }

    /// Water fluid state at a cell, including the
    /// fluid-bearing non-liquid blocks (pass 6). This is
    /// what `fluid_state` and the require_edge `water_at`
    /// neighbour test read in vanilla — the fluid tag, not
    /// the LiquidBlock identity `synthetic_at` encodes.
    fn has_water_fluid(&mut self, position: [i32; 3]) -> bool {
        let Some((lx, lz)) = self.local(position) else {
            return false;
        };
        let runtime = self.chunk.block_at(lx, position[1], lz);
        matches!(
            self.short_name(runtime),
            "water" | "flowing_water" | "bubble_column" | "kelp"
                | "seagrass" | "tall_seagrass"
        )
    }

    fn biome_at(&self, position: [i32; 3]) -> i32 {
        match self.local(position) {
            Some((lx, lz)) => self.chunk.biomes[(lx * 16 + lz) as usize],
            None => 1, // plains: warm, never freezes
        }
    }
}

impl FeatureWorld for ChunkFreezeWorld<'_> {
    type Error = std::convert::Infallible;

    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
        Ok(self.synthetic_at(position))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        let Some((lx, lz)) = self.local(position) else {
            return Ok(false);
        };
        // Only the feature's three writes land: ice over water,
        // snow layer on top, snowy=true (absorbed, see header).
        let runtime = match state {
            S_ICE => self.ice_rt,
            S_SNOW => self.snow_rt,
            S_GRASS_SNOWY | S_PODZOL_SNOWY | S_MYCELIUM_SNOWY => {
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.chunk.set_block(lx, position[1], lz, runtime);
        Ok(true)
    }
}

impl PlacementContext for ChunkFreezeWorld<'_> {
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext {
        horizon_world::worldgen::anchor::WorldGenerationContext::new(
            MIN_Y,
            MAX_Y - MIN_Y + 1,
            SEA_LEVEL,
        )
    }

    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(MIN_Y)
    }

    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(MAX_Y)
    }

    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(SEA_LEVEL)
    }

    /// Generation has not run lighting; Horizon's own
    /// decoration region answers the same 0.
    fn block_brightness(
        &mut self,
        _position: [i32; 3],
    ) -> Result<i32, PlacementQueryError> {
        Ok(0)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.synthetic_at(position))
    }

    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<horizon_world::fluid::FluidState, PlacementQueryError> {
        // Fluid state, not block identity: kelp/seagrass/
        // bubble_column answer Water here while reading as
        // the solid sentinel in block_state, which is the
        // pair vanilla should_freeze tests (pass 6). Lava
        // answers EMPTY: no LAVA const, and should_freeze
        // only tests Water.
        Ok(if self.has_water_fluid(position) {
            horizon_world::fluid::FluidState::WATER
        } else {
            horizon_world::fluid::FluidState::EMPTY
        })
    }

    fn water_at(
        &mut self,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        Ok(self.has_water_fluid(position))
    }

    fn block_survives(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        if state != S_SNOW {
            return Err(PlacementQueryError::Unavailable);
        }
        let below = [position[0], position[1] - 1, position[2]];
        let Some((lx, lz)) = self.local(below) else {
            return Ok(false);
        };
        let runtime = self.chunk.block_at(lx, below[1], lz);
        Ok(snow_survives_on(self.short_name(runtime)))
    }

    fn biome_identity(
        &mut self,
        position: [i32; 3],
    ) -> Result<BiomeId, PlacementQueryError> {
        // The Bedrock biome id rides in BiomeId; the two
        // predicates below are the only consumers and they
        // decode it back through temperature_settings.
        Ok(BiomeId(self.biome_at(position) as u32))
    }

    fn biome_should_freeze(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
        require_edge: bool,
    ) -> Result<bool, PlacementQueryError> {
        let weather = self
            .weather
            .take()
            .ok_or(PlacementQueryError::Unavailable)?;
        let mut temperature = self
            .temperatures
            .remove(&(biome.0 as i32))
            .unwrap_or_else(|| {
                BiomeTemperature::new(temperature_settings(biome.0 as i32))
            });
        let result =
            weather.should_freeze(self, &mut temperature, position, require_edge);
        self.temperatures.insert(biome.0 as i32, temperature);
        self.weather = Some(weather);
        result
    }

    fn biome_should_snow(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        let weather = self
            .weather
            .take()
            .ok_or(PlacementQueryError::Unavailable)?;
        let mut temperature = self
            .temperatures
            .remove(&(biome.0 as i32))
            .unwrap_or_else(|| {
                BiomeTemperature::new(temperature_settings(biome.0 as i32))
            });
        let result = weather.should_snow(self, &mut temperature, position);
        self.temperatures.insert(biome.0 as i32, temperature);
        self.weather = Some(weather);
        result
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32, PlacementQueryError> {
        // MotionBlocking: first air above the highest
        // motion-blocking block. The feature only asks this
        // kind; other kinds get the same answer rather than a
        // fabricated heightmap.
        let Some((lx, lz)) = self.local([x, 0, z]) else {
            return Ok(MIN_Y);
        };
        let mut y = self.chunk.top_y.min(MAX_Y);
        while y >= MIN_Y {
            let runtime = self.chunk.block_at(lx, y, lz);
            if motion_blocking(self.short_name(runtime)) {
                return Ok(y + 1);
            }
            y -= 1;
        }
        Ok(MIN_Y)
    }
}

/// Vanilla `freeze_top_layer` on the assembled chunk, computed
/// by Horizon's `SnowAndFreezeFeature`. Drop-in replacement
/// for the local `Gen::freeze_top_layer` (see header wiring).
///
/// Caller contract (pass 5):
/// - Call exactly once, at the local caller's site in
///   `Gen::generate`: chunk fully assembled (terrain +
///   decoration + structures merged), before
///   `validate_chunk_features` / `features::fix_chunk`, so
///   their survival audits see the snow/ice this pass writes.
///   Not called for flat/void chunks (that path returns
///   earlier), matching the local caller.
/// - `chunk.cx`/`cz` are the chunk's world chunk coords
///   (negative included; the feature walks world x/z and the
///   frozen-modifier / height noises sample world position).
///   `chunk.seed` is not read: vanilla's temperature noises
///   are fixed-seed.
/// - `chunk.biomes[lx * 16 + lz]` is the surface biome per
///   column (the layout `generate` fills); cave biomes are
///   never consulted, as in vanilla's surface feature.
/// - `chunk.top_y` is >= the highest non-air y in the chunk
///   (`ChunkData::set_block` and the `generate` fill both
///   maintain this); the MotionBlocking scan starts there.
///   A stale-low `top_y` silently skips higher columns.
/// - Writes land through `ChunkData::set_block`, so `top_y`
///   grows over fresh snow. Idempotent (pinned by test: a
///   second call neither stacks snow nor snows fresh ice),
///   but the contract is still one call.
pub fn freeze_top_layer(chunk: &mut ChunkData) {
    // Earliest altitude freeze is windswept above sea_level+17;
    // below that only sub-0.15 biomes can freeze or snow.
    let any_cold = chunk
        .biomes
        .iter()
        .any(|&b| temperature_settings(b).base_temperature < 0.15);
    if !any_cold && chunk.top_y <= SEA_LEVEL + 17 {
        return;
    }
    // Feature + weather bindings are registry-bound constants;
    // cache per generation thread (same pattern as
    // live48::block_blob) instead of rebuilding the synthetic
    // registry and bindings for every cold chunk. Both are
    // cheap Arc clones.
    thread_local! {
        static SNOW_FREEZE: std::cell::RefCell<
            Option<(SnowAndFreezeFeature, BiomeWeatherBindings)>,
        > = const { std::cell::RefCell::new(None) };
    }
    let (feature, weather) = SNOW_FREEZE.with(|cache| {
        cache
            .borrow_mut()
            .get_or_insert_with(|| {
                let registry = synthetic_registry();
                let bindings = FeatureBlockBindings::new(
                    &registry,
                    std::collections::BTreeSet::new(),
                )
                .expect("synthetic snow/freeze bindings are valid");
                (
                    SnowAndFreezeFeature::new(&bindings)
                        .expect("synthetic snow/freeze feature is valid"),
                    BiomeWeatherBindings::new(&bindings)
                        .expect("synthetic snow/freeze weather bindings are valid"),
                )
            })
            .clone()
    });
    let reg = crate::registry::registry();
    let origin = [chunk.cx * 16, 0, chunk.cz * 16];
    let mut world = ChunkFreezeWorld {
        ice_rt: reg.runtime_id("minecraft:ice", &[]),
        snow_rt: reg.runtime_id("minecraft:snow_layer", &[]),
        chunk,
        weather: Some(weather),
        temperatures: HashMap::new(),
        names: HashMap::new(),
    };
    // The adapter is infallible and every query it can be
    // asked by this feature is implemented above; an error
    // here would be a wiring bug, surfaced in debug builds.
    let placed = feature.place(&mut world, origin);
    debug_assert!(placed.is_ok(), "freeze_top_layer failed: {placed:?}");
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;

    fn chunk(biome: i32) -> ChunkData {
        ChunkData {
            cx: 0,
            cz: 0,
            seed: 42,
            blocks: Vec::new(),
            heights: [63; 256],
            biomes: [biome; 256],
            cave_quarts: Box::new([None; 1536]),
            top_y: SEA_LEVEL,
        }
    }

    fn rt(name: &str) -> i32 {
        crate::registry::registry().runtime_id(name, &[])
    }

    fn short(chunk: &ChunkData, lx: i32, y: i32, lz: i32) -> String {
        crate::registry::registry()
            .by_hash
            .get(&chunk.block_at(lx, y, lz))
            .map(|(name, _)| name.rsplit(':').next().unwrap_or(name).to_owned())
            .unwrap_or_else(|| "air".to_owned())
    }

    #[test]
    fn synthetic_ids_match_registry_defaults() {
        let registry = synthetic_registry();
        for (name, id) in [
            ("minecraft:air", S_AIR),
            ("minecraft:cave_air", S_CAVE_AIR),
            ("minecraft:void_air", S_VOID_AIR),
            ("minecraft:ice", S_ICE),
            ("minecraft:snow", S_SNOW),
            ("minecraft:water", S_WATER),
            ("minecraft:lava", S_LAVA),
            ("minecraft:grass_block", S_GRASS),
            ("minecraft:podzol", S_PODZOL),
            ("minecraft:mycelium", S_MYCELIUM),
            ("minecraft:stone", S_SOLID),
        ] {
            assert_eq!(registry.default_state(name), Some(id), "{name}");
        }
    }

    #[test]
    fn snowy_plains_snows_grass_and_freezes_water() {
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(1, 62, 0, rt("minecraft:water"));
        c.set_block(1, 61, 0, rt("minecraft:dirt"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "snow_layer");
        assert_eq!(short(&c, 0, 63, 0), "grass_block");
        assert_eq!(short(&c, 1, 62, 0), "ice");
        // BDS parity: plain ice is cannot-support-snow-layer,
        // so fresh ice stays bare (pass-3 fix).
        assert_eq!(short(&c, 1, 63, 0), "air");
    }

    #[test]
    fn warm_plains_neither_snows_nor_freezes() {
        let mut c = chunk(1); // plains
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(1, 62, 0, rt("minecraft:water"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "air");
        assert_eq!(short(&c, 1, 62, 0), "water");
    }

    #[test]
    fn windswept_snows_only_at_altitude() {
        let mut low = chunk(BIOME_WINDSWEPT_GRAVELLY_HILLS);
        low.set_block(0, 70, 0, rt("minecraft:grass_block"));
        freeze_top_layer(&mut low);
        assert_eq!(short(&low, 0, 71, 0), "air");

        let mut high = chunk(BIOME_WINDSWEPT_GRAVELLY_HILLS);
        high.set_block(0, 200, 0, rt("minecraft:grass_block"));
        freeze_top_layer(&mut high);
        assert_eq!(short(&high, 0, 201, 0), "snow_layer");
    }

    #[test]
    fn plant_top_is_not_snowed_over() {
        let mut c = chunk(BIOME_SNOWY_TAIGA);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(0, 64, 0, rt("minecraft:short_grass"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "short_grass");
        assert_eq!(short(&c, 0, 65, 0), "air");
    }

    #[test]
    fn blue_ice_carries_snow_but_packed_and_plain_ice_do_not() {
        // Order contract, end to end: cannot_support_snow_layer
        // (ice, packed_ice) refuses despite the full top face;
        // blue_ice is in neither tag, so its full top face
        // carries snow.
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 62, 0, rt("minecraft:blue_ice"));
        c.set_block(1, 62, 0, rt("minecraft:packed_ice"));
        c.set_block(2, 62, 0, rt("minecraft:ice"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 63, 0), "snow_layer");
        assert_eq!(short(&c, 1, 63, 0), "air");
        assert_eq!(short(&c, 2, 63, 0), "air");
        // Stony shore shares windswept's 0.2 altitude freeze.
        assert_eq!(
            temperature_settings(BIOME_STONY_SHORE).base_temperature,
            temperature_settings(BIOME_WINDSWEPT_GRAVELLY_HILLS).base_temperature
        );
    }

    #[test]
    fn fluid_bearing_non_liquid_tops_never_freeze() {
        // Pass 6: kelp/seagrass carry a water fluid state, so
        // MotionBlocking stops above them and should_freeze
        // tests the plant cell (not a LiquidBlock) — the
        // water under the top stays water. Bubble column is
        // the same shape: fluid water, block not liquid, so
        // it must not freeze into ice. No snow settles on
        // any of them either.
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        for (lx, top) in [
            (0, "minecraft:kelp"),
            (1, "minecraft:seagrass"),
            (2, "minecraft:bubble_column"),
        ] {
            c.set_block(lx, 61, 0, rt("minecraft:water"));
            c.set_block(lx, 62, 0, rt(top));
        }
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 61, 0), "water");
        assert_eq!(short(&c, 0, 62, 0), "kelp");
        assert_eq!(short(&c, 0, 63, 0), "air");
        assert_eq!(short(&c, 1, 61, 0), "water");
        assert_eq!(short(&c, 1, 62, 0), "seagrass");
        assert_eq!(short(&c, 1, 63, 0), "air");
        assert_eq!(short(&c, 2, 61, 0), "water");
        assert_eq!(short(&c, 2, 62, 0), "bubble_column");
        assert_eq!(short(&c, 2, 63, 0), "air");
    }

    #[test]
    fn canopy_snows_like_vanilla() {
        let mut c = chunk(BIOME_SNOWY_TAIGA);
        c.set_block(0, 70, 0, rt("minecraft:spruce_leaves"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 71, 0), "snow_layer");
    }

    fn world(chunk: &mut ChunkData) -> ChunkFreezeWorld<'_> {
        let registry = synthetic_registry();
        let bindings = FeatureBlockBindings::new(
            &registry,
            std::collections::BTreeSet::new(),
        )
        .expect("synthetic bindings");
        ChunkFreezeWorld {
            ice_rt: rt("minecraft:ice"),
            snow_rt: rt("minecraft:snow_layer"),
            chunk,
            weather: Some(
                BiomeWeatherBindings::new(&bindings).expect("weather bindings"),
            ),
            temperatures: HashMap::new(),
            names: HashMap::new(),
        }
    }

    /// Pass-4 weather-adapter contract, exercised directly
    /// against Horizon's `BiomeWeatherBindings` predicates:
    /// every query `should_freeze`/`should_snow` can issue
    /// (sea_level, inside_build_height via min/max_y,
    /// block_brightness, block_state, fluid_state, water_at
    /// under require_edge, block_survives) answers, and the
    /// take/restore of the weather bindings survives
    /// sequential freeze/snow/freeze calls.
    #[test]
    fn weather_adapter_contract_direct() {
        use horizon_world::fluid::FluidKind;
        use horizon_world::heightmap::HeightmapType;
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(0, 64, 0, rt("minecraft:short_grass"));
        c.set_block(1, 62, 0, rt("minecraft:water"));
        c.set_block(2, 62, 0, rt("minecraft:lava"));
        c.set_block(3, 63, 0, rt("minecraft:ice"));
        // Surrounded water for the require_edge branch.
        for (lx, lz) in [(8, 8), (7, 8), (9, 8), (8, 7), (8, 9)] {
            c.set_block(lx, 62, lz, rt("minecraft:water"));
        }
        let cold = BiomeId(BIOME_SNOWY_PLAINS as u32);
        let warm = BiomeId(1); // plains
        let mut w = world(&mut c);
        assert_eq!(w.sea_level().unwrap(), SEA_LEVEL);
        assert_eq!(w.min_y().unwrap(), MIN_Y);
        assert_eq!(w.max_y().unwrap(), MAX_Y);
        assert!(w.inside_build_height([0, MIN_Y, 0]).unwrap());
        assert!(w.inside_build_height([0, MAX_Y, 0]).unwrap());
        assert!(!w.inside_build_height([0, MAX_Y + 1, 0]).unwrap());
        assert!(!w.inside_build_height([0, MIN_Y - 1, 0]).unwrap());
        assert_eq!(w.block_brightness([1, 62, 0]).unwrap(), 0);
        assert_eq!(w.fluid_state([1, 62, 0]).unwrap().kind(), FluidKind::Water);
        assert_ne!(w.fluid_state([2, 62, 0]).unwrap().kind(), FluidKind::Water);
        assert!(w.water_at([1, 62, 0]).unwrap());
        assert!(!w.water_at([2, 62, 0]).unwrap());
        // Pass 6: fluid-bearing non-liquids answer water
        // fluid/water_at but read as the solid sentinel, so
        // should_freeze refuses them in a cold biome.
        w.chunk.set_block(5, 62, 0, rt("minecraft:bubble_column"));
        w.chunk.set_block(6, 62, 0, rt("minecraft:kelp"));
        for lx in [5, 6] {
            assert_eq!(
                w.fluid_state([lx, 62, 0]).unwrap().kind(),
                FluidKind::Water
            );
            assert!(w.water_at([lx, 62, 0]).unwrap());
            assert_eq!(w.block_state([lx, 62, 0]).unwrap(), S_SOLID);
            assert!(!w.biome_should_freeze(cold, [lx, 62, 0], false).unwrap());
        }
        assert_eq!(w.block_state([1, 62, 0]).unwrap(), S_WATER);
        assert_eq!(w.block_state([3, 63, 0]).unwrap(), S_ICE);
        // MotionBlocking stops under the plant, above the grass.
        assert_eq!(w.height(HeightmapType::MotionBlocking, 0, 0).unwrap(), 64);
        assert_eq!(w.height(HeightmapType::MotionBlocking, 1, 0).unwrap(), 63);
        // Freeze: edge water yes, surrounded only without edge,
        // lava never, warm biome never.
        assert!(w.biome_should_freeze(cold, [1, 62, 0], true).unwrap());
        assert!(!w.biome_should_freeze(cold, [8, 62, 8], true).unwrap());
        assert!(w.biome_should_freeze(cold, [8, 62, 8], false).unwrap());
        assert!(!w.biome_should_freeze(cold, [2, 62, 0], false).unwrap());
        assert!(!w.biome_should_freeze(warm, [1, 62, 0], false).unwrap());
        // Snow after freeze (bindings restored): plant top
        // and plain ice refuse snow; bare grass
        // (column 4, set by the helper) accepts it.
        assert!(!w.biome_should_snow(cold, [0, 64, 0]).unwrap());
        assert!(!w.biome_should_snow(cold, [3, 64, 0]).unwrap());
        bare_grass_snows(&mut w, cold);
        assert!(!w.biome_should_snow(warm, [0, 64, 0]).unwrap());
        assert!(w.biome_should_freeze(cold, [1, 62, 0], false).unwrap());
        // block_survives only answers for the snow state.
        assert_eq!(
            w.block_survives(S_SOLID, [0, 64, 0]),
            Err(PlacementQueryError::Unavailable)
        );
        assert!(w.block_survives(S_SNOW, [4, 64, 0]).unwrap());
        assert!(!w.block_survives(S_SNOW, [3, 64, 0]).unwrap());
        // set_block: snowy flip absorbed, unknown state refused.
        assert_eq!(w.set_block([0, 63, 0], S_GRASS_SNOWY, 2).unwrap(), true);
        assert_eq!(short(w.chunk, 0, 63, 0), "grass_block");
        assert_eq!(w.set_block([0, 64, 0], S_SOLID, 2).unwrap(), false);
        assert_eq!(short(w.chunk, 0, 64, 0), "short_grass");
    }

    fn bare_grass_snows(w: &mut ChunkFreezeWorld<'_>, cold: BiomeId) {
        // (0,64,0) holds short_grass: not air/snow, so no snow;
        // a bare grass column is the positive case.
        w.chunk.set_block(4, 63, 0, rt("minecraft:grass_block"));
        assert!(w.biome_should_snow(cold, [4, 64, 0]).unwrap());
    }

    #[test]
    fn unknown_runtime_is_solid_not_air() {
        let bogus = i32::MAX;
        assert!(!crate::registry::registry().by_hash.contains_key(&bogus));
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, bogus);
        freeze_top_layer(&mut c);
        // Not overwritten by snow; snow settles on top of it.
        assert_eq!(c.block_at(0, 63, 0), bogus);
        assert_eq!(short(&c, 0, 64, 0), "snow_layer");
    }

    #[test]
    fn second_pass_is_idempotent_and_lava_untouched() {
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(1, 62, 0, rt("minecraft:water"));
        c.set_block(2, 62, 0, rt("minecraft:lava"));
        c.set_block(3, 62, 0, rt("minecraft:flowing_water"));
        freeze_top_layer(&mut c);
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "snow_layer");
        assert_eq!(short(&c, 0, 65, 0), "air");
        assert_eq!(short(&c, 1, 62, 0), "ice");
        assert_eq!(short(&c, 1, 63, 0), "air");
        assert_eq!(short(&c, 2, 62, 0), "lava");
        assert_eq!(short(&c, 2, 63, 0), "air");
        // Horizon contract: flowing water is a LiquidBlock with
        // Water fluid, so it freezes like a source.
        assert_eq!(short(&c, 3, 62, 0), "ice");
    }

    #[test]
    fn empty_cold_column_and_build_height_top() {
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, MIN_Y, 0), "air");
        assert_eq!(c.top_y, SEA_LEVEL);
        // Water at MAX_Y freezes; no snow above build height.
        let mut top = chunk(BIOME_SNOWY_PLAINS);
        top.set_block(0, MAX_Y, 0, rt("minecraft:water"));
        top.set_block(1, MAX_Y, 0, rt("minecraft:grass_block"));
        freeze_top_layer(&mut top);
        assert_eq!(short(&top, 0, MAX_Y, 0), "ice");
        assert_eq!(short(&top, 1, MAX_Y, 0), "grass_block");
    }

    #[test]
    fn negative_chunk_coords_and_snowy_absorb() {
        let mut c = chunk(BIOME_SNOWY_TAIGA);
        c.cx = -2;
        c.cz = -3;
        c.set_block(0, 63, 0, rt("minecraft:podzol"));
        c.set_block(1, 63, 0, rt("minecraft:mycelium"));
        c.set_block(2, 62, 0, rt("minecraft:water"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 63, 0), "podzol");
        assert_eq!(short(&c, 0, 64, 0), "snow_layer");
        assert_eq!(short(&c, 1, 63, 0), "mycelium");
        assert_eq!(short(&c, 1, 64, 0), "snow_layer");
        assert_eq!(short(&c, 2, 62, 0), "ice");
    }

    #[test]
    fn temperature_table_contract() {
        let frozen = temperature_settings(BIOME_FROZEN_OCEAN);
        assert_eq!(frozen.modifier, TemperatureModifier::Frozen);
        assert_eq!(
            temperature_settings(BIOME_DEEP_FROZEN_OCEAN).modifier,
            TemperatureModifier::Frozen
        );
        assert!(temperature_settings(BIOME_SNOWY_BEACH).base_temperature < 0.15);
        assert!(temperature_settings(BIOME_SNOWY_BEACH).has_precipitation);
        // Altitude-freeze ordering: windswept < taiga < pine,
        // all above the 0.15 threshold at sea level.
        let w = temperature_settings(BIOME_WINDSWEPT_GRAVELLY_HILLS).base_temperature;
        let t = temperature_settings(BIOME_TAIGA).base_temperature;
        let p = temperature_settings(BIOME_OLD_GROWTH_PINE).base_temperature;
        assert!(0.15 < w && w < t && t < p);
        // Warm default cannot reach 0.15 inside build height:
        // max cooling at MAX_Y is ~(8 + MAX_Y - (SEA+17)) *
        // 0.05/40 ~= 0.31, and 0.8 - 0.31 > 0.15.
        let warm = temperature_settings(1);
        assert_eq!(warm.modifier, TemperatureModifier::None);
        assert!(warm.base_temperature - 0.31 > 0.15);
        // Pass-5 0.5 group carries vanilla settings, and even
        // the coldest MAX_Y column stays above 0.15 (bound in
        // the temperature_settings doc), so it never snows
        // inside the current build height.
        for biome in [BIOME_MEADOW, BIOME_CHERRY_GROVE, BIOME_RIVER,
                      BIOME_OCEAN, BIOME_COLD_OCEAN] {
            let s = temperature_settings(biome);
            assert_eq!(s.base_temperature, 0.5, "{biome}");
            assert!(s.has_precipitation, "{biome}");
            assert!(s.base_temperature - 0.31 > 0.15, "{biome}");
        }
    }

    #[test]
    fn altitude_water_freezes_and_snow_line_bounds() {
        // Water freezes at any height the temperature gate
        // passes (delta vs the local sea-level-only walk):
        // windswept water top at y=199 is below 0.15 for every
        // height-noise variation in [-8, 8].
        let mut c = chunk(BIOME_WINDSWEPT_GRAVELLY_HILLS);
        c.set_block(0, 198, 0, rt("minecraft:dirt"));
        c.set_block(0, 199, 0, rt("minecraft:water"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 199, 0), "ice");
        assert_eq!(short(&c, 0, 200, 0), "air");
        // Snow line bounds, variation-proof: windswept grass
        // at y=100 (snow cell 101, warmest variation) stays
        // bare; taiga grass at y=200 (snow cell 201, coldest
        // variation) always snows.
        let mut low = chunk(BIOME_WINDSWEPT_GRAVELLY_HILLS);
        low.set_block(0, 100, 0, rt("minecraft:grass_block"));
        freeze_top_layer(&mut low);
        assert_eq!(short(&low, 0, 101, 0), "air");
        let mut high = chunk(BIOME_TAIGA);
        high.set_block(0, 200, 0, rt("minecraft:grass_block"));
        freeze_top_layer(&mut high);
        assert_eq!(short(&high, 0, 201, 0), "snow_layer");
    }

    #[test]
    fn boundary_name_sets_contract() {
        // Snow survival, vanilla order: cannot_support
        // (ice/packed_ice/barrier) refuses despite the full
        // top face, partial-top furniture refuses; blue_ice
        // (neither tag, full top), the support-override set
        // (honey_block inset, soul_sand, mud), leaves and
        // full cubes accept.
        for name in ["ice", "packed_ice", "barrier",
                     "tall_grass", "large_fern", "grass",
                     "chest", "lantern", "composter", "snow_layer",
                     "oak_slab", "oak_stairs", "oak_fence",
                     // Pass-6 partial tops.
                     "skeleton_skull", "player_head", "slime_block",
                     "dragon_egg", "candle_cake",
                     "item_frame", "end_portal_frame",
                     "kelp", "seagrass", "bubble_column",
                     // Pass-7 tops.
                     "melon_stem", "attached_pumpkin_stem",
                     "pitcher_crop", "closed_eyeblossom",
                     "leaf_litter", "iron_bars", "glass_pane",
                     "stained_glass_pane", "amethyst_cluster",
                     "small_amethyst_bud", "potted_oak_sapling",
                     "cave_vines_head_with_berries",
                     // Pass-8 tops.
                     "campfire", "soul_campfire",
                     "respawn_anchor", "mangrove_roots",
                     "heavy_core", "sniffer_egg",
                     // Pass-10 tops.
                     "wildflowers", "bush", "firefly_bush",
                     "short_dry_grass", "tall_dry_grass",
                     "iron_chain", "copper_chain"] {
            assert!(!snow_survives_on(name), "{name}");
        }
        // Full-footprint partial-height blocks keep snow:
        // sturdy-face is the top projection (pass 7 check).
        for name in ["blue_ice", "honey_block", "soul_sand",
                     "mud", "spruce_leaves",
                     "grass_block", "podzol", "stone", "oak_log",
                     "bed", "farmland", "dirt_path",
                     "enchanting_table", "stonecutter"] {
            assert!(snow_survives_on(name), "{name}");
        }
        // MotionBlocking: plants/tall flowers stop the height
        // under them; snow layer and water count (stability /
        // freeze surface), leaves and solids count.
        for name in ["grass", "tall_grass", "large_fern",
                     "sunflower", "lilac", "short_grass", "air",
                     // Pass-7 non-motion tops.
                     "melon_stem", "attached_melon_stem",
                     "pitcher_crop", "lantern", "chain",
                     "end_rod", "lightning_rod", "sea_pickle",
                     "amethyst_cluster", "large_amethyst_bud",
                     "potted_poppy", "cave_vines_body",
                     // Pass-8 no-collision tops.
                     "campfire", "soul_campfire",
                     // Pass-10 no-collision tops.
                     "wildflowers", "bush", "firefly_bush",
                     "short_dry_grass", "tall_dry_grass",
                     "iron_chain", "copper_chain"] {
            assert!(!motion_blocking(name), "{name}");
        }
        for name in ["snow_layer", "water", "spruce_leaves",
                     "grass_block", "ice", "chest",
                     // Pass 6: fluid-bearing, so MotionBlocking
                     // counts them (blocksMotion || fluid).
                     "kelp", "seagrass", "tall_seagrass",
                     "bubble_column", "tube_coral_fan",
                     "tube_coral_wall_fan",
                     // Panes/bars collide: MotionBlocking,
                     // even though snow cannot survive on them.
                     "glass_pane", "iron_bars",
                     // Pass-8 inset tops collide too.
                     "respawn_anchor", "mangrove_roots",
                     "heavy_core", "sniffer_egg"] {
            assert!(motion_blocking(name), "{name}");
        }
        // A tall-grass top is not snowed over, like short_grass.
        let mut c = chunk(BIOME_SNOWY_TAIGA);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(0, 64, 0, rt("minecraft:tall_grass"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "tall_grass");
        assert_eq!(short(&c, 0, 65, 0), "air");
    }

    #[test]
    fn dry_biomes_precipitation_none_and_never_snow_or_freeze() {
        use horizon_core::position::BlockPos;
        use horizon_world::worldgen::biome_temperature::Precipitation;
        // Decision output, exercised through Horizon's own
        // BiomeTemperature: dry biomes answer Precipitation::
        // None at sea level and at MAX_Y (the warm default
        // used to answer Rain), while cold/warm precipitating
        // biomes answer Snow/Rain. Warm ocean joins the 0.5
        // group: even the coldest MAX_Y column (~0.19) stays
        // Rain, variation-proof.
        for biome in [BIOME_DESERT, BIOME_DESERT_HILLS, BIOME_SAVANNA,
                      BIOME_SAVANNA_PLATEAU, BIOME_WINDSWEPT_SAVANNA,
                      BIOME_BADLANDS, BIOME_ERODED_BADLANDS,
                      BIOME_WOODED_BADLANDS, BIOME_BADLANDS_PLATEAU] {
            let s = temperature_settings(biome);
            assert!(!s.has_precipitation, "{biome}");
            assert_eq!(s.downfall, 0.0, "{biome}");
            assert!(s.base_temperature >= 1.0, "{biome}");
            let mut t = BiomeTemperature::new(s);
            for y in [SEA_LEVEL, MAX_Y] {
                assert_eq!(
                    t.precipitation_at(BlockPos::new(3, y, 5), SEA_LEVEL),
                    Precipitation::None,
                    "{biome} y={y}"
                );
                assert!(!t.cold_enough_to_snow(
                    BlockPos::new(3, y, 5), SEA_LEVEL), "{biome} y={y}");
            }
        }
        let mut cold =
            BiomeTemperature::new(temperature_settings(BIOME_SNOWY_PLAINS));
        assert_eq!(
            cold.precipitation_at(BlockPos::new(3, SEA_LEVEL, 5), SEA_LEVEL),
            Precipitation::Snow
        );
        assert!(cold.cold_enough_to_snow(
            BlockPos::new(3, SEA_LEVEL, 5), SEA_LEVEL));
        for biome in [1, BIOME_WARM_OCEAN, BIOME_DEEP_WARM_OCEAN] {
            let s = temperature_settings(biome);
            assert!(s.has_precipitation, "{biome}");
            let mut t = BiomeTemperature::new(s);
            assert_eq!(
                t.precipitation_at(BlockPos::new(3, MAX_Y, 5), SEA_LEVEL),
                Precipitation::Rain,
                "{biome}"
            );
        }
        assert_eq!(temperature_settings(BIOME_WARM_OCEAN).base_temperature, 0.5);
        // Block output at altitude: a desert column near
        // MAX_Y neither snows nor freezes (precipitation
        // gate and cold gate both refuse).
        let mut c = chunk(BIOME_DESERT);
        c.set_block(0, MAX_Y - 1, 0, rt("minecraft:grass_block"));
        c.set_block(1, MAX_Y - 2, 0, rt("minecraft:dirt"));
        c.set_block(1, MAX_Y - 1, 0, rt("minecraft:water"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, MAX_Y, 0), "air");
        assert_eq!(short(&c, 1, MAX_Y - 1, 0), "water");
    }

    #[test]
    fn pass7_generated_tops() {
        // Snowy-village farm stem: height stops under the
        // stem, the stem cell is not air, nothing snows over
        // it and the farmland below is untouched.
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, rt("minecraft:farmland"));
        c.set_block(0, 64, 0, rt("minecraft:melon_stem"));
        // Pane top: MotionBlocking, but partial projection,
        // so no snow layer settles on it.
        c.set_block(1, 63, 0, rt("minecraft:glass_pane"));
        c.set_block(2, 63, 0, rt("minecraft:iron_bars"));
        // Lantern over water: no collision, so the freeze
        // test lands on the water cell under it.
        c.set_block(3, 62, 0, rt("minecraft:water"));
        c.set_block(3, 63, 0, rt("minecraft:lantern"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "melon_stem");
        assert_eq!(short(&c, 0, 65, 0), "air");
        assert_eq!(short(&c, 1, 63, 0), "glass_pane");
        assert_eq!(short(&c, 1, 64, 0), "air");
        assert_eq!(short(&c, 2, 64, 0), "air");
        assert_eq!(short(&c, 3, 62, 0), "ice");
        assert_eq!(short(&c, 3, 63, 0), "lantern");
    }

    #[test]
    fn pass8_campfire_and_inset_tops() {
        // Snowy-village campfire: no collision, so the
        // height stops under it, the campfire cell is not
        // air, and no snow settles on or over it.
        let mut c = chunk(BIOME_SNOWY_PLAINS);
        c.set_block(0, 63, 0, rt("minecraft:grass_block"));
        c.set_block(0, 64, 0, rt("minecraft:campfire"));
        // Campfire over water: the freeze test lands on
        // the water cell under it, like the lantern case.
        c.set_block(1, 62, 0, rt("minecraft:water"));
        c.set_block(1, 63, 0, rt("minecraft:soul_campfire"));
        // Inset tops collide but carry no snow layer.
        c.set_block(2, 63, 0, rt("minecraft:respawn_anchor"));
        c.set_block(3, 63, 0, rt("minecraft:mangrove_roots"));
        freeze_top_layer(&mut c);
        assert_eq!(short(&c, 0, 64, 0), "campfire");
        assert_eq!(short(&c, 0, 65, 0), "air");
        assert_eq!(short(&c, 1, 62, 0), "ice");
        assert_eq!(short(&c, 1, 63, 0), "soul_campfire");
        assert_eq!(short(&c, 2, 64, 0), "air");
        assert_eq!(short(&c, 3, 64, 0), "air");
    }
}
