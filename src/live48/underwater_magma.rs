//! live48 lane: underwater magma (`minecraft:underwater_magma`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/underwater_magma.rs`
//! (187 lines: `UnderwaterMagmaFeature::from_json` /
//! `::place`, `UnderwaterMagmaError`), reached in the
//! vendored tree only through the configured-feature
//! dispatcher (`feature_graph.rs`: `"minecraft:underwater_magma"`
//! decodes via `UnderwaterMagmaFeature::from_json`, place
//! delegates to `feature.place`). Horizon's own code
//! computes every cell: origin must be water, the water
//! column is scanned up (ceiling) and down (floor) within
//! `floor_search_range`, then every cell in the cube of
//! `placement_radius_around_floor` around the floor cell
//! draws `next_float()` (one draw per cube cell, x
//! fastest, then y, then z slowest) and is replaced with
//! magma when the roll is under
//! `placement_probability_per_valid_position` AND the cell
//! is valid: not water, not air, full-occluding face
//! below (up face) and on all four horizontal neighbours
//! (their inward faces). This file is only the Bedrock
//! boundary: a synthetic Java registry (air trio, water,
//! magma_block, a full-cube stone proxy, a non-occluding
//! seagrass proxy) with block-property/occlusion bindings
//! so the feature decodes, a `FeatureWorld` that
//! classifies caller terrain into the only four answers
//! the feature can distinguish and records Horizon's
//! writes (read back by later validity checks, as in a
//! real world), and the Bedrock name to stamp (Java
//! `magma_block` is Bedrock `minecraft:magma`). Nothing
//! here stamps a chunk; the caller owns placement
//! attempts and writes (the landed caller applies no
//! biome gate — see below).
//!
//! WIRED, NOT PHONE-VERIFIED (lane F, 2026-12-16, no
//! cargo in lane): production caller in
//! `Gen::underground_features_uncached`
//! (`src/worldgen.rs:7080`, the last block of that
//! function, after the underwater disks; the
//! lake/monster-room/amethyst trio runs earlier in the
//! same function) under the BDS rule
//! `overworld_underwater_magma_feature` found on disk
//! (`tools/bds-compare/bds/behavior_packs/
//! vanilla_1.18.0/feature_rules/`): iterations
//! Math.Random(18, 30), x/z [0, 16], y [-64, 120],
//! min 2 below surface + snap-to-floor search 5 —
//! most attempts die on y, preserving vanilla rarity
//! (do not snap every attempt to the floor). Cargo +
//! BDS diff + phone test still owed. (Previously
//! not-live, pass 6.) There was NO local equivalent
//! to delete: no
//! hand-rolled underwater-magma placement exists in
//! `src/` (same grep); wiring this in is a pure addition,
//! and the bubble-column / magma-damage code in
//! `block_tick.rs` / `entities.rs` / `player.rs` is a
//! different system (runtime behaviour of already-placed
//! magma) and must not be touched by this wiring.
//!
//! Placement contract (pass 5, pinned by the tests
//! below against the vendored `place`/`scan`/`valid`):
//!
//! - `classify` must be pure and idempotent for the
//!   duration of one attempt. Horizon reads the same
//!   cell repeatedly (origin check, ceiling scan, floor
//!   scan, candidate, neighbour occlusion), and an
//!   inconsistent answer is the only way its
//!   `InvalidColumn` error can fire (with a consistent
//!   classify, floor <= origin-1 < origin+1 <= ceiling
//!   whenever both exist). Its `WorkLimit` error is
//!   unreachable here: the largest legal cube is
//!   129^3 = 2,146,689 cells, under the 8,388,608 cap.
//!   So in practice `Err` means only an out-of-bounds
//!   config, returned before any classify call or RNG
//!   draw; on `Err` nothing was written.
//! - Validity reads are roll-gated: Horizon evaluates
//!   `next_float() < probability && valid(cell)`, so at
//!   probability 0 `classify` is called only for the
//!   origin column scans, and in general only for cube
//!   cells whose roll passed (plus their neighbours).
//!   A caller must not rely on `classify` seeing every
//!   cube cell, nor on any call count.
//! - The ceiling scan does not gate placement: an
//!   enclosed water pocket (solid directly above the
//!   origin) still places on its floor. The scan only
//!   feeds the `InvalidColumn` check above.
//! - `floor_search_range` 0 and 1 are legal but inert:
//!   the scan loop never steps, the origin itself is
//!   water, so no floor is found, nothing places and
//!   no RNG is drawn. Range 2 is the minimum that can
//!   place (floor exactly 1 below the origin); in
//!   general the floor must be at most `range - 1`
//!   below the origin, with water in between.
//! - A candidate cell classified `Other` (seagrass,
//!   kelp, slab...) IS replaced when its below and
//!   horizontal neighbours are all `Full`; only
//!   `Water` and `Air` candidates are exempt. `Other`
//!   neighbours never occlude, so they invalidate.
//! - `MagmaOutcome::placed` is exactly
//!   `!cells.is_empty()` through this adapter (Horizon
//!   sets it on any attempted write, and the adapter
//!   records every magma write it is handed). Cells
//!   are unique and in write order: x fastest, then y,
//!   then z. Stamp them in that order; if the caller's
//!   bounds clip some, `placed` does not know.
//! - The landed caller does NOT derive the origin
//!   from the floor and does NOT gate on biome (an
//!   earlier pass proposed both; the BDS rule on disk
//!   has no biome filter, and snapping every attempt
//!   to the floor would destroy vanilla rarity). It
//!   draws a uniform y and keeps the attempt only
//!   when the column is submerged
//!   (`height < SEA_LEVEL - 1`), the origin is above
//!   the floor and at most 4 above it
//!   (`height < y <= height + 4`, Horizon's scan
//!   reach at range 5), and `y <= SEA_LEVEL - 2`
//!   (the min-2-below-surface datum in the local
//!   column model). An overlay stamp can still occupy
//!   that origin cell (disk, ore, geode): then the
//!   attempt is a non-water origin — no cells, no
//!   cube RNG draw — which is the correct spend, not
//!   a caller bug to route around.
//! - Repeated attempts must see earlier stamps: build
//!   a fresh `classify` closure per attempt, after
//!   stamping the previous outcome, so overlay reads
//!   return the stamped `magma` (classified `Full`:
//!   occludes, and is itself a replaceable candidate)
//!   instead of a pre-attempt snapshot. Within one
//!   attempt Horizon's writes already read back that
//!   way (pinned by
//!   `written_magma_occludes_later_candidate`).
//! - `classify` is called repeatedly for the same
//!   columns (column scans re-read the origin; every
//!   roll-passing candidate reads five neighbours), so
//!   memoize the terrain column per `(x, z)` in the
//!   caller — but never memoize the overlay/name
//!   answer across attempts, per the previous point.
//! - Frozen-ocean surface: `terrain_block_name`
//!   returns `ice` at y=62 over a frozen column, so a
//!   height-61 origin (y=62) classifies `Full`, not
//!   water — a silent no-draw attempt; deeper frozen
//!   floors place under the ice ceiling normally.
//!   Pass-6 name audit: every name
//!   `surface_profile`/`terrain_block_name` can return
//!   (material_stage table + badland bands) classifies
//!   `Full`/`Water`/`Air` here except `lava` and
//!   `powder_snow`, deliberately `Other` (replaceable
//!   candidates, never occluders). Bedrock `snow` is
//!   the full snow block (material_stage BLOCK_NAMES:
//!   "full snow block is `snow` on Bedrock"; the layer
//!   is `snow_layer`), so it classifies `Full` — an
//!   earlier pass read it with the Java spelling and
//!   under-occluded frozen-shore neighbours.
//! - Coordinates wrap in Horizon (`wrapping_add` on
//!   the cube and neighbour positions): keep origins
//!   and radius away from the `i32` extremes, as any
//!   real chunk coordinate does.
//!
//! Production caller (exact, as landed — re-grepped
//! this pass, `src/worldgen.rs:7080-7149`, call at
//! :7120, stamp at :7137-7139, last block
//! of `Gen::underground_features_uncached`, declared
//! `pub mod underwater_magma;` at `src/live48/mod.rs:28`):
//!
//! - Attempts: `18 + feature_rng.next_int_bound_panic(13)`
//!   (BDS `Math.Random(18, 30)`); per attempt draws
//!   `lx = next_int_bound_panic(16)`, then
//!   `y = -64 + next_int_bound_panic(185)`, then
//!   `lz = next_int_bound_panic(16)`, in that order, all on
//!   the shared `feature_rng`
//!   (`features::LegacyRandom`, seeded
//!   `ore_blob_horizon`, already consumed by
//!   blobs/ores/disks earlier in the function; it
//!   implements Horizon's `RandomSource`). Draw and
//!   placement interleave: a kept attempt's cube rolls
//!   consume the stream before the next attempt's
//!   position draws. Nothing after this block draws
//!   on `feature_rng` (the function returns `blocks`),
//!   so no downstream consumer shifts. The block is
//!   not gated on any `GenOptions` flag, like the
//!   disk block before it.
//! - Known deviation, owed a BDS diff: the rule's
//!   x/z extent is [0, 16] but the caller draws
//!   0..=15 (local in-chunk convention); the +16
//!   column never originates an attempt.
//! - Keep gate (local column model for the BDS
//!   surface-relative threshold + snap chain):
//!   `col.height < SEA_LEVEL - 1`,
//!   `col.height < y <= col.height + 4`,
//!   `y <= SEA_LEVEL - 2`; no biome filter, matching
//!   the BDS rule. Origin is
//!   `[cx * 16 + lx, y, cz * 16 + lz]` with
//!   `UnderwaterMagmaConfig::VANILLA`.
//! - Classify closure is rebuilt per attempt (after
//!   stamping the previous outcome, so later attempts
//!   see stamped `magma` as `Full`): `overlay_short`
//!   (private, same module) first for stamped cells,
//!   else `terrain_block_name` over a per-attempt
//!   `(x, z)` column memo. Caveat: that model is the
//!   surface column only — cave/aquifer water and
//!   structure cells not yet stamped read as surface
//!   terrain and can be misclassified;
//!   `classify_name`'s default is `Other` (never
//!   occludes), so an incomplete name table
//!   under-places rather than inventing magma.
//! - Writes: `self.put(&mut blocks, bounds, ...,
//!   BEDROCK_MAGMA_BLOCK)` per cell in outcome order;
//!   `bounds` is the 48-wide margin
//!   (cx*16-16 .. cx*16+32), so `put` clips exactly
//!   as for disks, and `placed` does not know about
//!   clipping. An `Err` outcome stamps nothing (in
//!   practice unreachable for the VANILLA config).
//!
//! Placement data (lane F): the BDS rule above pins
//! attempts/y-range/no-biome-filter; the configured
//! values are pinned by the BDS feature JSON on disk
//! (`underwater_magma_feature.json`: radius 1,
//! probability 0.5; snap-to-surface vertical search
//! range 5, floor, underwater allowed) matching
//! `UnderwaterMagmaConfig::VANILLA` (search 5, radius
//! 1, probability 0.5). Note the Bedrock feature is a
//! `partially_exposed_blob_feature`
//! (`exposed_face: up`); the cell validity itself is
//! Horizon's Java `place`/`valid` (below + four
//! horizontal occluders) per the copy order — whether
//! Bedrock's blob validity differs is part of the
//! owed BDS diff, not assumed equal. Still owed:
//! cargo, BDS diff on the [0, 16] extent, the
//! min-below-surface datum, blob-vs-Horizon validity,
//! and magma count per ocean chunk; phone test. Not
//! fully live until those pass.
use std::collections::HashMap;

/// Bedrock block name to stamp for every returned cell
/// (Java `minecraft:magma_block`).
pub(crate) const BEDROCK_MAGMA_BLOCK: &str = "minecraft:magma";

/// What the caller's terrain looks like to Horizon's
/// scan/validity checks. Only four answers matter: water
/// (origin and column scan; never replaced), air (never
/// replaced), full (full-occluding faces; a candidate
/// cell and a valid occluding neighbour), and other
/// (everything else — seagrass, kelp, slabs, leaves,
/// glass: a candidate cell only if its below/horizontal
/// neighbours are all `Full`, never an occluder itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MagmaBlock {
    Water,
    Air,
    Full,
    Other,
}

/// Configured-feature values, mirroring Horizon's decode
/// bounds: `floor_search_range` 0..=512,
/// `placement_radius_around_floor` 0..=64,
/// `placement_probability_per_valid_position` 0.0..=1.0
/// (negative zero rejected, as in `from_json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnderwaterMagmaConfig {
    pub(crate) floor_search_range: i32,
    pub(crate) placement_radius_around_floor: i32,
    pub(crate) placement_probability_per_valid_position: f32,
}

impl UnderwaterMagmaConfig {
    /// Vanilla configured values (see the module
    /// header's closing note for provenance).
    pub(crate) const VANILLA: Self = Self {
        floor_search_range: 5,
        placement_radius_around_floor: 1,
        placement_probability_per_valid_position: 0.5,
    };

    fn validate(self) -> Result<Self, String> {
        if !(0..=512).contains(&self.floor_search_range) {
            return Err(format!(
                "floor_search_range {} outside 0..=512",
                self.floor_search_range));
        }
        if !(0..=64).contains(
            &self.placement_radius_around_floor)
        {
            return Err(format!(
                "placement_radius_around_floor {} \
                 outside 0..=64",
                self.placement_radius_around_floor));
        }
        let p = self.placement_probability_per_valid_position;
        if !(0.0..=1.0).contains(&p) || p.is_sign_negative() {
            return Err(format!(
                "placement_probability_per_valid_position \
                 {p} outside 0.0..=1.0"));
        }
        Ok(self)
    }
}

/// One placement attempt's result: Horizon's own success
/// flag (any cell replaced; through this adapter exactly
/// `!cells.is_empty()`) plus every magma cell it wrote,
/// in Horizon's write order (x fastest, then y, then z).
/// Stamp in order; a position is written at most once
/// per attempt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MagmaOutcome {
    // Caller stamps `cells` and does not read this;
    // kept as the pinned Horizon success flag.
    #[cfg_attr(not(all(test, feature = "g6-tests")),
               allow(dead_code))]
    pub(crate) placed: bool,
    pub(crate) cells: Vec<[i32; 3]>,
}

/// Conservative Bedrock-name classification for the
/// caller: water/air by name, common full-cube ocean
/// floor and rock blocks as `Full`, everything else
/// `Other` (never occludes — an unknown name under-places
/// instead of inventing occluders). Short or
/// `minecraft:`-prefixed names both work.
pub(crate) fn classify_name(name: &str) -> MagmaBlock {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    // Full-cube families by suffix. The suffixes are
    // chosen so partial blocks never match: slabs,
    // stairs, walls, fences and panes end in their own
    // suffix, and `concrete_powder` (also a full cube)
    // is listed explicitly below rather than by a
    // `_powder` rule. `_ore` covers the ore table
    // worldgen stamps into the cube's lower layer and
    // as neighbours (`coal_ore`, `deepslate_*_ore`,
    // `lit_redstone_ore`); `_cut_copper` cannot match
    // its slab/stairs, which end in their own suffix.
    // `_concrete_powder` needs its own rule: coloured
    // powders (`red_concrete_powder`) do not end in
    // `_concrete`, and the bare name is listed below.
    // Double slabs are full cubes in both spellings
    // (`cobblestone_double_slab`, `double_oak_slab`,
    // bare legacy `double_slab` below); single slabs,
    // stairs and walls keep their own suffix and stay
    // `Other`. `_chiseled_copper` / `_copper_bulb`
    // cover the weathered/waxed copper variants (their
    // slab, stairs, door, trapdoor and grate forms end
    // in their own suffix; the grate is no occluder).
    // There is deliberately no `_block` rule:
    // `honey_block` is not a full occluder, and no
    // `_stem` rule: `melon_stem`/`pumpkin_stem` are
    // plants, so the nether stems are listed by name.
    if short.ends_with("_terracotta")
        || short.ends_with("_concrete")
        || short.ends_with("_concrete_powder")
        || short.ends_with("_planks")
        || short.ends_with("_log")
        || short.ends_with("_wood")
        || short.ends_with("_coral_block")
        || short.ends_with("_bricks")
        || short.ends_with("_tiles")
        || short.ends_with("_ore")
        || short.ends_with("_cut_copper")
        || short.ends_with("_chiseled_copper")
        || short.ends_with("_copper_bulb")
        || short.ends_with("_froglight")
        || short.ends_with("_command_block")
        || short.ends_with("_double_slab")
        || (short.starts_with("double_")
            && short.ends_with("_slab"))
        || short.ends_with("_wool")
    {
        return MagmaBlock::Full;
    }
    match short {
        "water" | "flowing_water" => MagmaBlock::Water,
        "air" | "cave_air" | "void_air" => MagmaBlock::Air,
        "stone" | "cobblestone" | "mossy_cobblestone"
        | "granite" | "diorite" | "andesite" | "tuff"
        | "calcite" | "deepslate" | "bedrock" | "obsidian"
        | "dirt" | "grass_block" | "podzol" | "mycelium"
        | "coarse_dirt" | "rooted_dirt" | "moss_block"
        | "mud" | "clay" | "sand" | "red_sand" | "gravel"
        | "sandstone" | "red_sandstone" | "magma"
        | "magma_block" | "prismarine"
        | "prismarine_bricks" | "dark_prismarine"
        | "sea_lantern" | "netherrack" | "basalt"
        | "blackstone" | "end_stone" | "ice" | "packed_ice"
        | "blue_ice" | "snow_block" | "terracotta"
        | "bricks" | "sponge" | "wet_sponge"
        | "concrete_powder" | "smooth_stone"
        | "stone_bricks" | "mossy_stone_bricks"
        | "cracked_stone_bricks" | "chiseled_stone_bricks"
        | "polished_granite" | "polished_diorite"
        | "polished_andesite" | "polished_deepslate"
        | "polished_tuff" | "polished_blackstone"
        | "polished_basalt" | "smooth_basalt"
        | "cut_sandstone" | "chiseled_sandstone"
        | "smooth_sandstone" | "cut_red_sandstone"
        | "chiseled_red_sandstone" | "smooth_red_sandstone"
        | "quartz_block" | "smooth_quartz"
        | "chiseled_quartz_block" | "quartz_pillar"
        | "purpur_block" | "purpur_pillar"
        | "dripstone_block"
        // Names worldgen itself stamps where a magma
        // cube can read them: badland clay bands are
        // Bedrock `hardened_clay` (plain terracotta;
        // the coloured form is `stained_hardened_clay`),
        // the ore table's infested rows, the amethyst
        // geode shell, sculk veins' solid blocks.
        | "hardened_clay" | "stained_hardened_clay"
        | "infested_stone" | "infested_deepslate"
        | "infested_cobblestone"
        | "amethyst_block" | "budding_amethyst"
        | "sculk" | "sculk_catalyst"
        | "cobbled_deepslate" | "chiseled_deepslate"
        | "reinforced_deepslate" | "chiseled_tuff"
        | "packed_mud" | "muddy_mangrove_roots"
        | "pale_moss_block" | "frosted_ice"
        | "melon_block" | "pumpkin" | "carved_pumpkin"
        | "jack_o_lantern" | "dried_kelp_block"
        | "soul_sand" | "soul_soil" | "glowstone"
        | "shroomlight" | "hay_block" | "bone_block"
        | "nether_wart_block" | "warped_wart_block"
        | "resin_block" | "cut_copper"
        | "iron_block" | "gold_block" | "diamond_block"
        | "emerald_block" | "lapis_block"
        | "redstone_block" | "coal_block"
        | "netherite_block" | "copper_block"
        | "raw_iron_block" | "raw_gold_block"
        | "raw_copper_block"
        | "mushroom_stem" | "brown_mushroom_block"
        | "red_mushroom_block" | "bamboo_block"
        | "stripped_bamboo_block" | "bamboo_mosaic"
        // Full cubes no suffix family reaches: nether
        // stems/hyphae/nylium (no `_stem` rule, above),
        // weathered/waxed copper blocks, and plain
        // full-cube devices/decoration a structure or
        // overlay stamp can leave beside the cube.
        // Uncertain occluders stay out (chest, shulker
        // box, glass, leaves, trial spawner/vault):
        // `Other` under-places, never invents magma.
        | "crimson_stem" | "warped_stem"
        | "stripped_crimson_stem" | "stripped_warped_stem"
        | "crimson_hyphae" | "warped_hyphae"
        | "stripped_crimson_hyphae"
        | "stripped_warped_hyphae"
        | "crimson_nylium" | "warped_nylium"
        | "ancient_debris" | "crying_obsidian"
        | "gilded_blackstone" | "respawn_anchor"
        | "lodestone" | "tnt" | "underwater_tnt"
        | "target" | "bookshelf" | "barrel"
        | "furnace" | "lit_furnace" | "blast_furnace"
        | "lit_blast_furnace" | "smoker" | "lit_smoker"
        | "dispenser" | "dropper" | "observer"
        | "jukebox" | "note_block" | "beehive"
        | "bee_nest" | "honeycomb_block" | "crafter"
        | "suspicious_sand" | "suspicious_gravel"
        | "monster_egg" | "mushroom_block"
        | "exposed_copper" | "weathered_copper"
        | "oxidized_copper" | "waxed_copper_block"
        | "waxed_exposed_copper" | "waxed_weathered_copper"
        | "waxed_oxidized_copper" | "chiseled_copper"
        | "copper_bulb" | "command_block"
        | "structure_block" | "jigsaw" | "resin_brick"
        | "creaking_heart" | "double_slab"
        // Bedrock legacy/aux spellings of full cubes
        // (registry.rs BLOCK_RENAMES/AUX_DEPENDENT):
        // `snow` is the full snow block (layer is
        // `snow_layer`), bare aux forms carry their
        // variant in aux, and the singular brick /
        // noteblock / waxed-copper forms miss every
        // suffix family above.
        | "snow" | "brick_block" | "nether_brick"
        | "red_nether_brick" | "noteblock"
        | "waxed_copper" | "lit_pumpkin" | "mob_spawner"
        | "dirt_with_roots" | "glowingobsidian"
        | "stonebrick" | "concrete" | "coral_block"
        | "log" | "log2" | "planks" | "wood" | "wool"
            => MagmaBlock::Full,
        _ => MagmaBlock::Other,
    }
}

// Synthetic-registry state ids, in construction order
// below. The registry exists only so Horizon's bindings
// decode the configured feature (air trio, water set,
// magma default state, occlusion faces); no Bedrock name
// ever resolves through it. Same pattern as the feature
// registry in features.rs, plus the block-property /
// occlusion binding `with_block_properties` provides
// (underwater_magma is the feature that requires it:
// `from_json` errors without occlusion bindings).
const ID_AIR: u32 = 0;
// 1 = cave_air, 2 = void_air (bindings require all three).
const ID_WATER: u32 = 3;
const ID_MAGMA_BLOCK: u32 = 4;
const ID_STONE: u32 = 5; // full-cube proxy.
const ID_SEAGRASS: u32 = 6; // non-occluding proxy.

/// Decode (and cache per generation thread) the Horizon
/// underwater-magma feature for one config. Panics only
/// on a bug in the synthetic registry / JSON literal
/// below, never on caller input: the config is validated
/// before it reaches the format string. The cache is
/// capped (cleared wholesale at the cap, like the
/// overlay caches in worldgen): the validated key space
/// is still huge (every distinct probability bit
/// pattern), and production only ever asks for
/// `VANILLA`, so an unbounded cache would be a slow
/// per-thread memory leak for any other caller.
fn horizon_magma_feature(
    config: UnderwaterMagmaConfig,
) -> horizon_world::worldgen::underwater_magma::UnderwaterMagmaFeature
{
    thread_local! {
        static FEATURES: std::cell::RefCell<HashMap<
            (i32, i32, u32),
            horizon_world::worldgen::underwater_magma::
                UnderwaterMagmaFeature>>
            = std::cell::RefCell::new(HashMap::new());
    }
    let key = (
        config.floor_search_range,
        config.placement_radius_around_floor,
        config.placement_probability_per_valid_position
            .to_bits(),
    );
    FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&key) {
            return feature.clone();
        }
        use horizon_core::nbt::Tag;
        // (name, full-cube occlusion, definition flags:
        // 1 force-solid-on, 2 force-solid-off,
        // 4 replaceable, 8 liquid, 16 can-occlude).
        let rows: [(&str, bool, i8); 7] = [
            ("minecraft:air", false, 2 | 4),
            ("minecraft:cave_air", false, 2 | 4),
            ("minecraft:void_air", false, 2 | 4),
            ("minecraft:water", false, 4 | 8),
            ("minecraft:magma_block", true, 1 | 16),
            ("minecraft:stone", true, 1 | 16),
            ("minecraft:seagrass", false, 4),
        ];
        // Water MUST carry `level` (0 = source):
        // `FeatureBlockBindings::new` builds a
        // `FluidStateTable` over every registry state, and
        // vendored `FluidState::from_block`
        // (crates/horizon-world/src/fluid.rs) rejects a
        // liquid state without a valid `level` property
        // ("invalid liquid block level") — a plain
        // level-less water state made bindings
        // construction panic before any placement ran.
        // Ids/order unchanged; the same `states` list
        // feeds the collision and block-properties
        // registries below, so all three agree.
        let states: Vec<Tag> = rows.iter()
            .map(|(name, _, _)| {
                let mut entries = vec![
                    ("id", Tag::String((*name).into())),
                ];
                if *name == "minecraft:water" {
                    entries.push((
                        "properties",
                        Tag::compound([(
                            "level",
                            Tag::String("0".into()),
                        )]),
                    ));
                }
                Tag::compound(entries)
            })
            .collect();
        let registry = horizon_world::registry::BlockRegistry::
            from_nbt(&Tag::compound([
                ("DataVersion",
                 Tag::Int(horizon_world::DATA_VERSION)),
                ("states", Tag::List(states.clone())),
                ("defaults", Tag::compound(
                    rows.iter().enumerate().map(|(i, (name, _, _))| {
                        (*name, Tag::Int(i as i32))
                    }).collect::<Vec<_>>())),
            ])).expect("underwater magma registry is valid");
        // Two occlusion shapes: empty, and the full cube.
        let shape = |full: bool| {
            let coords = if full {
                vec![0.0f64.to_bits() as i64,
                     1.0f64.to_bits() as i64]
            } else {
                vec![0]
            };
            Tag::compound([
                ("x", Tag::LongArray(coords.clone())),
                ("y", Tag::LongArray(coords.clone())),
                ("z", Tag::LongArray(coords)),
                ("occupied", Tag::ByteArray(
                    if full { vec![1] } else { vec![] })),
                ("cube", Tag::Byte(i8::from(full))),
                ("cube_axes", Tag::Byte(if full { 7 } else { 0 })),
                ("discrete_min", Tag::IntArray(vec![0; 3])),
                ("discrete_max", Tag::IntArray(
                    vec![i32::from(full); 3])),
            ])
        };
        let collision_tag = Tag::compound([
            ("DataVersion",
             Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("shapes", Tag::List(vec![shape(false), shape(true)])),
            ("cached_shapes", Tag::IntArray(
                rows.iter()
                    .map(|(_, full, _)| i32::from(*full))
                    .collect())),
        ]);
        let collisions =
            horizon_world::collision::CachedCollisionRegistry::
                from_nbt(&collision_tag, &registry)
                .expect("underwater magma collisions are valid");
        let mut block_flags: horizon_core::nbt::Compound =
            std::collections::BTreeMap::new();
        for (name, _, flags) in &rows {
            block_flags.insert(
                (*name).into(), Tag::Byte(*flags));
        }
        let properties =
            horizon_world::block_properties::
                BlockPropertiesRegistry::from_nbt(
                    &Tag::compound([
                        ("DataVersion",
                         Tag::Int(horizon_world::DATA_VERSION)),
                        ("states", Tag::List(states)),
                        ("blocks", Tag::Compound(block_flags)),
                        ("occlusion", collision_tag),
                    ]),
                    &collisions)
                .expect("underwater magma properties are valid");
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry, std::collections::BTreeSet::new())
            .expect("underwater magma bindings are valid")
            .with_block_properties(&properties)
            .expect("underwater magma occlusion is valid");
        let json = format!(
            "{{\"floor_search_range\":{},\
              \"placement_radius_around_floor\":{},\
              \"placement_probability_per_valid_position\":{}}}",
            config.floor_search_range,
            config.placement_radius_around_floor,
            config.placement_probability_per_valid_position);
        let feature = horizon_world::worldgen::underwater_magma::
            UnderwaterMagmaFeature::from_json(&json, &bindings)
            .expect("underwater magma feature JSON is valid");
        let mut cache = cache.borrow_mut();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, feature.clone());
        feature
    })
}

/// `FeatureWorld` over the caller's classification:
/// reads classify terrain (Horizon's own writes read
/// back first, so a placed magma cell occludes later
/// validity checks exactly as in a real world), writes
/// are recorded in order.
struct MagmaWorld<F> {
    classify: F,
    writes: Vec<[i32; 3]>,
    written: HashMap<[i32; 3], u32>,
}

impl<F: FnMut(i32, i32, i32) -> MagmaBlock>
    horizon_world::worldgen::feature::FeatureWorld
    for MagmaWorld<F>
{
    type Error = std::convert::Infallible;
    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        Self::Error,
    > {
        use horizon_world::registry::BlockStateId;
        if let Some(&id) = self.written.get(&position) {
            return Ok(BlockStateId(id));
        }
        Ok(BlockStateId(match (self.classify)(
            position[0], position[1], position[2],
        ) {
            MagmaBlock::Air => ID_AIR,
            MagmaBlock::Water => ID_WATER,
            MagmaBlock::Full => ID_STONE,
            MagmaBlock::Other => ID_SEAGRASS,
        }))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        if state.0 != ID_MAGMA_BLOCK {
            // Horizon writes only magma here; any other
            // state is a vendored-code change this adapter
            // must be updated for, not stamped.
            return Ok(false);
        }
        self.written.insert(position, state.0);
        self.writes.push(position);
        Ok(true)
    }
}

/// Vanilla underwater-magma cells for one placement
/// attempt, computed by Horizon's
/// `UnderwaterMagmaFeature::place` on the caller's
/// stream. `origin` must be a water cell at most
/// `floor_search_range - 1` above the floor (Horizon's
/// scan re-checks after stepping, so the vanilla range
/// 5 reaches a floor 4 below the origin, not 5; it
/// scans the column itself); a non-water origin, or no
/// floor in range, places nothing. RNG: no draw before the floor
/// is found, then exactly one `next_float()` per cube
/// cell whether valid or not, as in Horizon/vanilla.
/// `classify` must be pure/idempotent within the call
/// and is only consulted for the origin column plus
/// validity checks of cube cells whose roll passed
/// (see the module
/// header's placement contract). An out-of-bounds
/// config errors before any classify call or RNG draw.
/// Stamp `cells` as `BEDROCK_MAGMA_BLOCK` in order.
pub(crate) fn underwater_magma_cells<F>(
    config: UnderwaterMagmaConfig,
    origin: [i32; 3],
    rng: &mut impl horizon_core::random::RandomSource,
    classify: F,
) -> Result<MagmaOutcome, String>
where
    F: FnMut(i32, i32, i32) -> MagmaBlock,
{
    let config = config.validate()?;
    let feature = horizon_magma_feature(config);
    let mut world = MagmaWorld {
        classify,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    // Horizon's `any` flag is set on any attempted
    // write; derive `placed` from recorded cells so
    // the documented `placed == !cells.is_empty()`
    // holds by construction even if a future vendored
    // `place` writes a state this adapter refuses.
    feature
        .place(&mut world, rng, origin)
        .map_err(|e| e.to_string())?;
    let placed = !world.writes.is_empty();
    Ok(MagmaOutcome { placed, cells: world.writes })
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::{
        LegacyRandom, RandomSource as _,
    };

    /// Solid slab at y <= 40, water 41..=45, air above.
    fn ocean(_x: i32, y: i32, _z: i32) -> MagmaBlock {
        match y {
            ..=40 => MagmaBlock::Full,
            41..=45 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        }
    }

    fn config(probability: f32) -> UnderwaterMagmaConfig {
        UnderwaterMagmaConfig {
            placement_probability_per_valid_position:
                probability,
            ..UnderwaterMagmaConfig::VANILLA
        }
    }

    #[test]
    fn probability_one_replaces_occluded_floor_cube() {
        // Floor cell y=40, radius 1: the y=39 and y=40
        // layers are solid with full neighbours (valid),
        // the y=41 layer is water (never replaced).
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 43, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(out.placed);
        assert_eq!(out.cells.len(), 18);
        assert!(out.cells.iter().all(|c| c[1] == 39 || c[1] == 40));
        assert!(out.cells.contains(&[0, 40, 0]));
    }

    #[test]
    fn probability_zero_places_nothing_but_draws() {
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(0.0), [0, 43, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        // One draw per cube cell (3^3) still happened.
        let mut reference = LegacyRandom::new(7);
        for _ in 0..27 {
            reference.next_float();
        }
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn non_water_origin_places_nothing_and_draws_nothing() {
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 50, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        let mut reference = LegacyRandom::new(7);
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn floor_beyond_search_range_places_nothing() {
        // Origin y=50 in deep water, floor at y=40:
        // search range 5 never reaches it.
        let deep = |_x: i32, y: i32, _z: i32| match y {
            ..=40 => MagmaBlock::Full,
            41..=60 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 50, 0], &mut rng, deep)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn exposed_floor_cell_is_not_valid() {
        // Single stone pillar in water: horizontal
        // neighbours are water, not occluding, so even
        // probability 1 replaces nothing (radius 0).
        let pillar = |x: i32, y: i32, z: i32| {
            if x == 0 && z == 0 && y <= 40 {
                MagmaBlock::Full
            } else if y <= 45 {
                MagmaBlock::Water
            } else {
                MagmaBlock::Air
            }
        };
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, pillar)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn non_occluding_neighbour_is_not_valid() {
        // Seagrass-class (Other) neighbours do not
        // occlude: a floor cell ringed by Other at its
        // own level is invalid, unlike Full neighbours.
        let ringed = |x: i32, y: i32, z: i32| match y {
            ..=39 => MagmaBlock::Full,
            40 if x == 0 && z == 0 => MagmaBlock::Full,
            40 => MagmaBlock::Other,
            41..=45 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, ringed)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn vanilla_config_is_deterministic() {
        let run = |seed: i64| {
            let mut rng = LegacyRandom::new(seed);
            underwater_magma_cells(
                UnderwaterMagmaConfig::VANILLA,
                [0, 43, 0], &mut rng, ocean)
                .expect("valid config")
        };
        assert_eq!(run(42), run(42));
        // Probability 0.5 over 18 valid cells: some but
        // (for this seed) not all, and only floor layers.
        let out = run(42);
        assert!(out.cells.len() <= 18);
        assert!(out.cells.iter().all(|c| c[1] == 39 || c[1] == 40));
    }

    #[test]
    fn invalid_config_errors_before_any_draw() {
        for bad in [
            UnderwaterMagmaConfig {
                floor_search_range: 513,
                ..config(0.5)
            },
            UnderwaterMagmaConfig {
                placement_radius_around_floor: 65,
                ..config(0.5)
            },
            UnderwaterMagmaConfig {
                floor_search_range: -1,
                ..config(0.5)
            },
            UnderwaterMagmaConfig {
                placement_radius_around_floor: -1,
                ..config(0.5)
            },
            config(1.5),
            config(-0.5),
            config(-0.0),
            config(f32::NAN),
        ] {
            let mut rng = LegacyRandom::new(7);
            assert!(underwater_magma_cells(
                bad, [0, 43, 0], &mut rng, ocean).is_err());
            let mut reference = LegacyRandom::new(7);
            assert_eq!(rng.next_float(), reference.next_float());
        }
    }

    #[test]
    fn search_range_reaches_four_below_origin_not_five() {
        // Ocean floor y=40, water 41..=45, radius 0,
        // probability 1: origin y=44 (floor 4 below,
        // range 5) places the single floor cell; origin
        // y=45 (floor 5 below) finds no floor. Pins
        // Horizon's scan off-by-one so a caller does not
        // pick origins a cell too high and silently
        // place nothing.
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 44, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(out.placed);
        assert_eq!(out.cells, vec![[0, 40, 0]]);
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 45, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn search_range_zero_and_one_are_inert() {
        // Legal configs, but the scan never steps off
        // the water origin: no floor, no cells, no draws
        // even at probability 1. Range 2 is the minimum
        // that places (floor exactly 1 below origin).
        for search in [0, 1] {
            let cfg = UnderwaterMagmaConfig {
                floor_search_range: search,
                ..config(1.0)
            };
            let mut rng = LegacyRandom::new(7);
            let out = underwater_magma_cells(
                cfg, [0, 41, 0], &mut rng, ocean)
                .expect("valid config");
            assert!(!out.placed, "search {search}");
            assert!(out.cells.is_empty(), "search {search}");
            let mut reference = LegacyRandom::new(7);
            assert_eq!(rng.next_float(),
                       reference.next_float());
        }
        let cfg = UnderwaterMagmaConfig {
            floor_search_range: 2,
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 41, 0], &mut rng, ocean)
            .expect("valid config");
        assert_eq!(out.cells, vec![[0, 40, 0]]);
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 42, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn write_order_is_x_fastest_then_y_then_z() {
        // Probability 1 over the ocean floor cube: the
        // exact stamp sequence a caller must replay.
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 43, 0], &mut rng, ocean)
            .expect("valid config");
        let mut expected = Vec::new();
        for z in -1..=1 {
            for y in [39, 40] {
                for x in -1..=1 {
                    expected.push([x, y, z]);
                }
            }
        }
        assert_eq!(out.cells, expected);
    }

    #[test]
    fn enclosed_pocket_with_ceiling_still_places() {
        // One water cell with solid directly above and
        // below: the ceiling scan finds a ceiling but
        // does not gate placement on the floor.
        let pocket = |_x: i32, y: i32, _z: i32| {
            if y == 41 {
                MagmaBlock::Water
            } else {
                MagmaBlock::Full
            }
        };
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 41, 0], &mut rng, pocket)
            .expect("valid config");
        assert!(out.placed);
        assert_eq!(out.cells, vec![[0, 40, 0]]);
    }

    #[test]
    fn other_candidate_is_replaced_air_candidate_is_not() {
        // An Other floor cell (seagrass-class) ringed by
        // Full neighbours is a valid candidate...
        let other_floor = |x: i32, y: i32, z: i32| match y {
            ..=39 => MagmaBlock::Full,
            40 if x == 0 && z == 0 => MagmaBlock::Other,
            40 => MagmaBlock::Full,
            41..=45 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, other_floor)
            .expect("valid config");
        assert_eq!(out.cells, vec![[0, 40, 0]]);
        // ...but an Air cell at the same spot is exempt
        // even fully occluded, while its cube cell
        // still draws exactly once.
        let air_floor = |x: i32, y: i32, z: i32| match y {
            ..=39 => MagmaBlock::Full,
            40 if x == 0 && z == 0 => MagmaBlock::Air,
            40 => MagmaBlock::Full,
            41..=45 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, air_floor)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        let mut reference = LegacyRandom::new(7);
        reference.next_float();
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn validity_reads_are_roll_gated() {
        // Probability 0: classify sees only the origin
        // column (x = z = 0) scans, never cube cells.
        // Probability 1: validity reads leave the column.
        use std::cell::Cell;
        for (probability, expect_outside) in
            [(0.0, false), (1.0, true)]
        {
            let outside = Cell::new(false);
            let classify = |x: i32, y: i32, z: i32| {
                if x != 0 || z != 0 {
                    outside.set(true);
                }
                ocean(x, y, z)
            };
            let mut rng = LegacyRandom::new(7);
            underwater_magma_cells(
                config(probability), [0, 43, 0],
                &mut rng, classify)
                .expect("valid config");
            assert_eq!(outside.get(), expect_outside,
                       "probability {probability}");
        }
    }

    #[test]
    fn placed_flag_is_exactly_cells_nonempty() {
        for (probability, origin) in [
            (1.0, [0, 43, 0]),
            (0.5, [0, 43, 0]),
            (0.0, [0, 43, 0]),
            (1.0, [0, 50, 0]), // non-water origin
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = underwater_magma_cells(
                config(probability), origin, &mut rng, ocean)
                .expect("valid config");
            assert_eq!(out.placed, !out.cells.is_empty(),
                       "probability {probability} {origin:?}");
            // No position is written twice per attempt.
            let mut sorted = out.cells.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), out.cells.len());
        }
    }

    #[test]
    fn written_magma_occludes_later_candidate() {
        // The x=-1 floor cell is Other: a valid
        // candidate (Full below and on all four sides)
        // that Horizon writes before its x=0 neighbour
        // (x fastest). The x=0 candidate's west
        // neighbour classifies Other, so it is valid
        // only because the adapter reads Horizon's own
        // write back as occluding magma, as a real
        // world would. Vendored proof for the count
        // (crates/horizon-world/src/worldgen/
        // underwater_magma.rs `place`/`valid`): the
        // cube is walked x fastest, then y, then z
        // slowest, and `valid` requires all four
        // horizontal neighbours occluding at visit
        // time. So [-1, 40, -1] (z=-1 layer) is visited
        // BEFORE [-1, 40, 0] is written, its south
        // neighbour still classifies Other, and it is
        // the one floor-layer cell that cannot place:
        // 9 (y=39) + 8 (y=40) = 17, not 18. Conversely
        // [-1, 40, 1] is visited after the write and
        // places only via the read-back.
        let terrain = |x: i32, y: i32, z: i32| match y {
            ..=39 => MagmaBlock::Full,
            40 if x == -1 && z == 0 => MagmaBlock::Other,
            40 => MagmaBlock::Full,
            41..=45 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 43, 0], &mut rng, terrain)
            .expect("valid config");
        assert_eq!(out.cells.len(), 17);
        assert!(out.cells.contains(&[-1, 40, 0]));
        assert!(out.cells.contains(&[0, 40, 0]));
        assert!(out.cells.contains(&[-1, 40, 1]));
        assert!(!out.cells.contains(&[-1, 40, -1]));
    }

    #[test]
    fn air_pocket_below_water_is_the_scanned_floor() {
        // The floor scan stops at the first non-water
        // cell even when it is air (a cave pocket under
        // the origin): the cube centres on the air
        // cell, its own layer is exempt, and the solid
        // layer under it still places.
        let terrain = |_x: i32, y: i32, _z: i32| match y {
            ..=39 => MagmaBlock::Full,
            40 => MagmaBlock::Air,
            41 => MagmaBlock::Water,
            _ => MagmaBlock::Air,
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            config(1.0), [0, 41, 0], &mut rng, terrain)
            .expect("valid config");
        assert!(out.placed);
        assert_eq!(out.cells.len(), 9);
        assert!(out.cells.iter().all(|c| c[1] == 39));
    }

    #[test]
    fn max_search_range_is_accepted() {
        // 512 is the decode bound, not an error: with
        // radius 0 and probability 0 the attempt scans
        // the column, draws exactly once, places
        // nothing.
        let cfg = UnderwaterMagmaConfig {
            floor_search_range: 512,
            placement_radius_around_floor: 0,
            ..config(0.0)
        };
        let mut rng = LegacyRandom::new(7);
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, ocean)
            .expect("valid config");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        let mut reference = LegacyRandom::new(7);
        reference.next_float();
        assert_eq!(rng.next_float(), reference.next_float());
    }

    #[test]
    fn many_distinct_configs_stay_correct_past_cache_cap() {
        // The per-thread decode cache clears wholesale
        // at 64 entries; asking for more distinct
        // configs than the cap (distinct probability
        // bit patterns, radius 0) must keep returning
        // correct outcomes, including re-asking for a
        // config evicted by the clear. Non-water origin
        // keeps each attempt draw-free; decode still
        // runs, which is the path under test.
        let mut rng = LegacyRandom::new(7);
        for i in 0..80 {
            let cfg = UnderwaterMagmaConfig {
                placement_radius_around_floor: 0,
                ..config(i as f32 / 100.0)
            };
            let out = underwater_magma_cells(
                cfg, [0, 50, 0], &mut rng, ocean)
                .expect("valid config");
            assert!(!out.placed, "config {i}");
            assert!(out.cells.is_empty(), "config {i}");
        }
        // Evicted first config decodes again and still
        // places on a real floor at probability 1.
        let cfg = UnderwaterMagmaConfig {
            placement_radius_around_floor: 0,
            ..config(1.0)
        };
        let out = underwater_magma_cells(
            cfg, [0, 43, 0], &mut rng, ocean)
            .expect("valid config");
        assert_eq!(out.cells, vec![[0, 40, 0]]);
    }

    #[test]
    fn classify_name_maps_bedrock_names() {
        assert_eq!(classify_name("minecraft:water"),
                   MagmaBlock::Water);
        assert_eq!(classify_name("flowing_water"),
                   MagmaBlock::Water);
        assert_eq!(classify_name("minecraft:air"),
                   MagmaBlock::Air);
        assert_eq!(classify_name("minecraft:magma"),
                   MagmaBlock::Full);
        assert_eq!(classify_name("magma_block"),
                   MagmaBlock::Full);
        assert_eq!(classify_name("minecraft:flowing_water"),
                   MagmaBlock::Water);
        assert_eq!(classify_name("cave_air"),
                   MagmaBlock::Air);
        assert_eq!(classify_name("minecraft:gravel"),
                   MagmaBlock::Full);
        assert_eq!(classify_name("minecraft:seagrass"),
                   MagmaBlock::Other);
        assert_eq!(classify_name("minecraft:kelp"),
                   MagmaBlock::Other);
        assert_eq!(classify_name("minecraft:unknown_thing"),
                   MagmaBlock::Other);
        // Full-cube families (ocean-floor relevant:
        // coral blocks, terracotta) classify Full...
        for full in [
            "minecraft:brain_coral_block",
            "minecraft:dead_tube_coral_block",
            "minecraft:white_terracotta",
            "minecraft:glazed_terracotta",
            "minecraft:blue_concrete",
            "minecraft:concrete_powder",
            "minecraft:oak_planks",
            "minecraft:stripped_oak_log",
            "minecraft:nether_bricks",
            "minecraft:deepslate_tiles",
            "minecraft:sponge",
            // Names worldgen stamps into/around the
            // cube: clay bands, ores, infested rows,
            // geode shell, sculk solids.
            "minecraft:hardened_clay",
            "minecraft:stained_hardened_clay",
            "minecraft:coal_ore",
            "minecraft:deepslate_diamond_ore",
            "minecraft:lit_redstone_ore",
            "minecraft:infested_stone",
            "minecraft:infested_deepslate",
            "minecraft:amethyst_block",
            "minecraft:budding_amethyst",
            "minecraft:sculk",
            "minecraft:sculk_catalyst",
            "minecraft:cobbled_deepslate",
            "minecraft:packed_mud",
            "minecraft:pale_moss_block",
            "minecraft:melon_block",
            "minecraft:dried_kelp_block",
            "minecraft:soul_sand",
            "minecraft:exposed_cut_copper",
            "minecraft:iron_block",
            "minecraft:mushroom_stem",
            "minecraft:brown_mushroom_block",
            "minecraft:bamboo_block",
            "minecraft:bamboo_mosaic",
            "minecraft:ice",
            // Bedrock legacy/aux full-cube spellings:
            // snow is the full block, not the layer.
            "minecraft:snow",
            "minecraft:brick_block",
            "minecraft:nether_brick",
            "minecraft:red_nether_brick",
            "minecraft:noteblock",
            "minecraft:waxed_copper",
            "minecraft:lit_pumpkin",
            "minecraft:mob_spawner",
            "minecraft:dirt_with_roots",
            "minecraft:stonebrick",
            "minecraft:concrete",
            "minecraft:coral_block",
            "minecraft:white_wool",
            "minecraft:wool",
            // Coloured concrete powder (own suffix rule;
            // does not end in `_concrete`), double slabs
            // in both spellings, weathered/waxed copper,
            // froglights, command blocks, nether stems
            // (listed by name, no `_stem` rule).
            "minecraft:red_concrete_powder",
            "minecraft:white_concrete_powder",
            "minecraft:cobblestone_double_slab",
            "minecraft:double_oak_slab",
            "minecraft:double_slab",
            "minecraft:exposed_copper",
            "minecraft:waxed_oxidized_copper",
            "minecraft:waxed_copper_block",
            "minecraft:chiseled_copper",
            "minecraft:waxed_exposed_chiseled_copper",
            "minecraft:copper_bulb",
            "minecraft:oxidized_copper_bulb",
            "minecraft:ochre_froglight",
            "minecraft:chain_command_block",
            "minecraft:crimson_stem",
            "minecraft:stripped_warped_hyphae",
            "minecraft:warped_nylium",
            "minecraft:ancient_debris",
            "minecraft:crying_obsidian",
            "minecraft:gilded_blackstone",
            "minecraft:suspicious_sand",
            "minecraft:suspicious_gravel",
            "minecraft:tnt",
            "minecraft:bookshelf",
            "minecraft:barrel",
            "minecraft:resin_brick",
            "minecraft:monster_egg",
        ] {
            assert_eq!(classify_name(full), MagmaBlock::Full,
                       "{full}");
        }
        // ...while partial blocks sharing a stem do not.
        for other in [
            "minecraft:oak_slab",
            "minecraft:sandstone_stairs",
            "minecraft:cobblestone_wall",
            "minecraft:brain_coral",
            "minecraft:brain_coral_fan",
            "minecraft:pointed_dripstone",
            "minecraft:glass",
            "minecraft:oak_leaves",
            // Near-misses that must stay non-occluding:
            // no `_block` rule (honey), partial sculk
            // devices, carpets/layers, roots, and the
            // conservative powder-snow answer.
            "minecraft:honey_block",
            "minecraft:sculk_sensor",
            "minecraft:sculk_shrieker",
            "minecraft:moss_carpet",
            "minecraft:pale_moss_carpet",
            "minecraft:snow_layer",
            "minecraft:powder_snow",
            "minecraft:mangrove_roots",
            "minecraft:cut_copper_slab",
            "minecraft:cut_copper_stairs",
            // Surface-model names deliberately Other:
            // lava (candidate, never occluder) and
            // powder snow. (Bedrock `snow` is Full,
            // pinned above; the layer is snow_layer.)
            "minecraft:lava",
            // Near-misses of the new families: copper
            // grate/door, plant stems (no `_stem` rule),
            // chest/shulker.
            "minecraft:copper_grate",
            "minecraft:exposed_copper_door",
            "minecraft:melon_stem",
            "minecraft:pumpkin_stem",
            "minecraft:chest",
            "minecraft:shulker_box",
            "minecraft:trial_spawner",
        ] {
            assert_eq!(classify_name(other), MagmaBlock::Other,
                       "{other}");
        }
        assert_eq!(BEDROCK_MAGMA_BLOCK, "minecraft:magma");
    }
}
