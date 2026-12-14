//! Mobs + AI + entities logic layer, ported from `server.py`
//! (MOB_DEFS 8974-9308, item entities/projectiles 8606-8760 +
//! 12033-12614, mob/AI Server methods 12687-14658, physics/collision
//! 5947-6109).
//!
//! This module is deliberately transport-free: it mutates entity state
//! and returns [`EntityEvent`]s; the server turns events into packets
//! (AddActor/MoveActorAbsolute/RemoveActor via `packets.rs`), applies
//! player damage/armor, spawns item/projectile entities with fresh
//! runtime ids, and writes blocks. Cross-mob effects produced during a
//! tick (`MobDamage`, `BreedComplete`, `PiglinAggro`, `EndermanDodge`,
//! `MobFire`) are already applied by [`tick_mobs`] itself in a
//! sequential post-phase; they are still returned for broadcasting.
//!
//! Parallelism / spatial partitioning: each tick first builds an
//! immutable snapshot of all mobs plus a uniform spatial grid
//! (16x16-block cells, keyed by dimension). [`tick_mobs`] then runs
//! `rayon::par_iter_mut` over the mob slice — every mob reads only the
//! snapshot/grid/players/world and writes only itself, so there are no
//! locks or shared mutable state. Neighbour queries (villager flee,
//! breed partner, zombie->villager) go through the grid instead of an
//! O(n) scan. A* pathfinding keeps Python's budget: at most
//! [`PATH_BUDGET`] searches per tick, pre-assigned as tokens before the
//! parallel phase so the budget holds under rayon too.

use crate::codec::Writer;
use crate::packets::{max_stack_size, ActorState, ItemEntityState, ItemStack};
use crate::registry::registry;
use rayon::prelude::*;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub type DVec3 = [f64; 3];

pub const DIM_OVERWORLD: i32 = 0;
pub const DIM_NETHER: i32 = 1;
pub const DIM_END: i32 = 2;

// Physics constants (server.py 5947-6109, PocketMine values).
pub const EYE_HEIGHT: f64 = 1.62;
pub const PLAYER_WIDTH: f64 = 0.6;
pub const PLAYER_HEIGHT: f64 = 1.8;
pub const GRAVITY: f64 = 0.08;
pub const DRAG: f64 = 0.02;
pub const JUMP_VELOCITY: f64 = 0.42;
pub const STEP_HEIGHT: f64 = 0.6;
pub const TERMINAL_VELOCITY: f64 = -3.92;
/// Max A* searches per tick (Python `_PATH_BUDGET`).
pub const PATH_BUDGET: usize = 6;
/// A* node cap (Python `_mob_path`).
pub const PATH_NODE_CAP: usize = 256;

// Nether biome ids not in worldgen's overworld table (server.py 889-893).
pub const BIOME_HELL: i32 = 8;
pub const BIOME_SOULSAND_VALLEY: i32 = 178;
pub const BIOME_CRIMSON_FOREST: i32 = 179;
pub const BIOME_WARPED_FOREST: i32 = 180;

// ---------------------------------------------------------------------------
// Deterministic per-entity RNG (xorshift64*). Python uses the global
// `random`; a per-mob stream keeps parallel ticks race-free and tests
// reproducible.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// [0, 1)
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + self.f64() * (b - a)
    }
    /// Inclusive both ends, like Python `random.randint`.
    pub fn randint(&mut self, a: i32, b: i32) -> i32 {
        if b <= a {
            return a;
        }
        a + (self.next_u64() % ((b - a + 1) as u64)) as i32
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f64() < p
    }
    pub fn choice<'a, T>(&mut self, seq: &'a [T]) -> &'a T {
        &seq[(self.next_u64() % seq.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------------------
// World access
// ---------------------------------------------------------------------------

/// Block queries the entity logic needs. The server implements this
/// over generated chunks + player edits (e.g. `ChunkData::block_at`
/// runtime id -> `registry().by_hash` name, edits map on top, height
/// from `ChunkData::heights`/column scan, biome from chunk biomes).
/// Must be `Send + Sync` so mobs can tick in parallel against it.
pub trait BlockAccess: Send + Sync {
    /// Full block name, e.g. `"minecraft:grass_block"`.
    fn block_name(&self, x: i32, y: i32, z: i32, dimension: i32) -> Cow<'_, str>;
    /// Collision solidity. Default: registry bounding-box solidity
    /// (Python `is_solid_block_name`).
    fn is_solid(&self, x: i32, y: i32, z: i32, dimension: i32) -> bool {
        is_solid_block_name(&self.block_name(x, y, z, dimension))
    }
    /// Highest solid-ish surface y in the column (Python
    /// `surface_height`); used for sky exposure, light and spawning.
    fn surface_height(&self, x: i32, z: i32, dimension: i32) -> i32;
    /// Biome id at a column (worldgen `BIOME_*` / nether ids above).
    fn biome_at(&self, _x: i32, _z: i32, _dimension: i32) -> i32 {
        crate::worldgen::BIOME_PLAINS
    }
    /// Structure proximity for spawn tables (fortress / end city).
    fn near_structure(&self, _name: &str, _dimension: i32, _x: i32, _z: i32) -> bool {
        false
    }
}

/// Python `is_solid_block_name`: registry solidity, scaffolding/cobweb
/// exceptions, non-solid fallback list for unknown names.
pub fn is_solid_block_name(name: &str) -> bool {
    if name == "minecraft:scaffolding" || name == "minecraft:cobweb" {
        return false;
    }
    if let Some(d) = registry().block(name) {
        return d.solid;
    }
    !NON_SOLID_BLOCKS.contains(&name)
}

const NON_SOLID_BLOCKS: &[&str] = &[
    "minecraft:air", "minecraft:cave_air", "minecraft:void_air",
    "minecraft:water", "minecraft:flowing_water", "minecraft:lava",
    "minecraft:flowing_lava", "minecraft:fire", "minecraft:soul_fire",
    "minecraft:torch", "minecraft:soul_torch", "minecraft:redstone_torch",
    "minecraft:unlit_redstone_torch", "minecraft:short_grass",
    "minecraft:tall_grass", "minecraft:fern", "minecraft:large_fern",
    "minecraft:dead_bush", "minecraft:dandelion", "minecraft:poppy",
    "minecraft:blue_orchid", "minecraft:allium", "minecraft:azure_bluet",
    "minecraft:red_tulip", "minecraft:orange_tulip", "minecraft:white_tulip",
    "minecraft:pink_tulip", "minecraft:oxeye_daisy", "minecraft:cornflower",
    "minecraft:lily_of_the_valley", "minecraft:wither_rose",
    "minecraft:sunflower", "minecraft:lilac", "minecraft:rose_bush",
    "minecraft:peony", "minecraft:pink_petals", "minecraft:spore_blossom",
    "minecraft:hanging_roots", "minecraft:glow_lichen",
    "minecraft:sculk_vein", "minecraft:vine", "minecraft:ladder",
    "minecraft:rail", "minecraft:powered_rail", "minecraft:detector_rail",
    "minecraft:activator_rail", "minecraft:redstone_wire",
    "minecraft:snow", "minecraft:powder_snow", "minecraft:cobweb",
    "minecraft:sugar_cane", "minecraft:bamboo", "minecraft:kelp",
    "minecraft:seagrass", "minecraft:sea_pickle", "minecraft:button",
    "minecraft:lever", "minecraft:pressure_plate",
    "minecraft:light_weighted_pressure_plate",
    "minecraft:heavy_weighted_pressure_plate", "minecraft:tripwire",
    "minecraft:tripwire_hook", "minecraft:flower_pot",
    "minecraft:wheat", "minecraft:carrots", "minecraft:potatoes",
    "minecraft:beetroots", "minecraft:nether_wart",
    "minecraft:crimson_roots", "minecraft:warped_roots",
    "minecraft:nether_sprouts", "minecraft:twisting_vines",
    "minecraft:weeping_vines", "minecraft:cave_vines", "minecraft:candle",
    "minecraft:light_block", "minecraft:structure_void",
    "minecraft:bubble_column", "minecraft:end_rod",
    "minecraft:pointed_dripstone", "minecraft:big_dripleaf",
    "minecraft:small_dripleaf", "minecraft:azalea", "minecraft:flowering_azalea",
    "minecraft:mangrove_propagule", "minecraft:chorus_plant",
    "minecraft:chorus_flower", "minecraft:torchflower",
    "minecraft:portal", "minecraft:end_portal", "minecraft:end_gateway",
    "minecraft:pitcher_plant", "minecraft:cocoa",
];

pub fn is_door_block(name: &str) -> bool {
    const WOODS: &[&str] = &[
        "wooden", "oak", "spruce", "birch", "jungle", "acacia", "dark_oak",
        "mangrove", "cherry", "bamboo", "crimson", "warped", "pale_oak",
        "iron", "copper",
    ];
    WOODS.iter().any(|w| {
        name.strip_prefix("minecraft:")
            .and_then(|s| s.strip_suffix("_door"))
            == Some(w)
    })
}

// ---------------------------------------------------------------------------
// Mob definitions (exact port of MOB_DEFS)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Passive,
    Hostile,
    Neutral,
    Water,
    WaterAmbient,
}
impl Category {
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Passive => "passive",
            Category::Hostile => "hostile",
            Category::Neutral => "neutral",
            Category::Water => "water",
            Category::WaterAmbient => "water_ambient",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behavior {
    Animal,
    Villager,
    Swim,
    Melee,
    Ranged,
    Spider,
    Creeper,
    Enderman,
    Slime,
    Witch,
    Blaze,
    Ghast,
    Piglin,
    Shulker,
}
impl Behavior {
    pub fn as_str(&self) -> &'static str {
        match self {
            Behavior::Animal => "animal",
            Behavior::Villager => "villager",
            Behavior::Swim => "swim",
            Behavior::Melee => "melee",
            Behavior::Ranged => "ranged",
            Behavior::Spider => "spider",
            Behavior::Creeper => "creeper",
            Behavior::Enderman => "enderman",
            Behavior::Slime => "slime",
            Behavior::Witch => "witch",
            Behavior::Blaze => "blaze",
            Behavior::Ghast => "ghast",
            Behavior::Piglin => "piglin",
            Behavior::Shulker => "shulker",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DropDef {
    pub item: &'static str,
    pub lo: i32,
    pub hi: i32,
    pub chance: f64,
    /// Cooked variant dropped when the mob dies on fire.
    pub cooked: Option<&'static str>,
}
const fn drop(item: &'static str, lo: i32, hi: i32, chance: f64,
              cooked: Option<&'static str>) -> DropDef {
    DropDef { item, lo, hi, chance, cooked }
}

#[derive(Clone, Copy, Debug)]
pub struct MobDef {
    pub name: &'static str,
    pub hp: f64,
    /// Blocks/second.
    pub speed: f64,
    /// Melee damage by difficulty (easy, normal, hard).
    pub dmg: [f64; 3],
    pub xp: (i32, i32),
    pub category: Category,
    pub behavior: Behavior,
    pub width: f64,
    pub height: f64,
    pub follow: f64,
    pub drops: &'static [DropDef],
    pub food: &'static [&'static str],
    pub burns: bool,
    pub flies: bool,
    pub fire_immune: bool,
}

#[allow(clippy::too_many_arguments)]
const fn mob(name: &'static str, hp: f64, speed: f64, dmg: [f64; 3],
             xp: (i32, i32), category: Category, behavior: Behavior,
             width: f64, height: f64, follow: f64,
             drops: &'static [DropDef], food: &'static [&'static str],
             burns: bool, flies: bool, fire_immune: bool) -> MobDef {
    MobDef { name, hp, speed, dmg, xp, category, behavior, width, height,
             follow, drops, food, burns, flies, fire_immune }
}

use Behavior as B;
use Category as C;

/// All 23 mob definitions, values exact from Python `MOB_DEFS`.
pub const MOB_DEFS: &[MobDef] = &[
    // --- passive ---
    mob("pig", 10.0, 2.0, [0.0, 0.0, 0.0], (1, 3), C::Passive, B::Animal,
        0.9, 0.9, 16.0,
        &[drop("minecraft:porkchop", 1, 3, 1.0, Some("minecraft:cooked_porkchop"))],
        &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"],
        false, false, false),
    mob("cow", 10.0, 1.8, [0.0, 0.0, 0.0], (1, 3), C::Passive, B::Animal,
        0.9, 1.4, 16.0,
        &[drop("minecraft:beef", 1, 3, 1.0, Some("minecraft:cooked_beef")),
          drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:wheat"], false, false, false),
    mob("sheep", 8.0, 1.9, [0.0, 0.0, 0.0], (1, 3), C::Passive, B::Animal,
        0.9, 1.3, 16.0,
        &[drop("minecraft:mutton", 1, 2, 1.0, Some("minecraft:cooked_mutton"))],
        &["minecraft:wheat"], false, false, false),
    mob("chicken", 4.0, 1.9, [0.0, 0.0, 0.0], (1, 3), C::Passive, B::Animal,
        0.4, 0.7, 16.0,
        &[drop("minecraft:chicken", 1, 1, 1.0, Some("minecraft:cooked_chicken")),
          drop("minecraft:feather", 0, 2, 1.0, None)],
        &["minecraft:wheat_seeds", "minecraft:pumpkin_seeds",
          "minecraft:melon_seeds", "minecraft:beetroot_seeds",
          "minecraft:torchflower_seeds"], false, false, false),
    mob("rabbit", 3.0, 2.4, [0.0, 0.0, 0.0], (1, 3), C::Passive, B::Animal,
        0.4, 0.5, 16.0,
        &[drop("minecraft:rabbit", 1, 1, 1.0, Some("minecraft:cooked_rabbit")),
          drop("minecraft:rabbit_hide", 0, 1, 1.0, None),
          drop("minecraft:rabbit_foot", 1, 1, 0.10, None)],
        &["minecraft:carrot", "minecraft:golden_carrot", "minecraft:dandelion"],
        false, false, false),
    mob("villager", 20.0, 2.0, [0.0, 0.0, 0.0], (0, 0), C::Passive, B::Villager,
        0.6, 1.95, 32.0, &[], &[], false, false, false),
    mob("squid", 10.0, 1.6, [0.0, 0.0, 0.0], (1, 3), C::Water, B::Swim,
        0.8, 0.8, 16.0,
        &[drop("minecraft:ink_sac", 1, 3, 1.0, None)], &[],
        false, false, false),
    mob("cod", 3.0, 1.8, [0.0, 0.0, 0.0], (1, 2), C::WaterAmbient, B::Swim,
        0.5, 0.3, 16.0,
        &[drop("minecraft:cod", 1, 1, 1.0, Some("minecraft:cooked_cod")),
          drop("minecraft:bone_meal", 1, 1, 0.05, None)], &[],
        false, false, false),
    mob("salmon", 3.0, 1.9, [0.0, 0.0, 0.0], (1, 2), C::WaterAmbient, B::Swim,
        0.7, 0.4, 16.0,
        &[drop("minecraft:salmon", 1, 1, 1.0, Some("minecraft:cooked_salmon")),
          drop("minecraft:bone_meal", 1, 1, 0.05, None)], &[],
        false, false, false),
    // --- hostile / neutral ---
    mob("zombie", 20.0, 2.35, [2.0, 3.0, 4.0], (5, 5), C::Hostile, B::Melee,
        0.6, 1.95, 35.0,
        &[drop("minecraft:rotten_flesh", 0, 2, 1.0, None),
          drop("minecraft:iron_ingot", 1, 1, 0.025, None),
          drop("minecraft:carrot", 1, 1, 0.025, None),
          drop("minecraft:potato", 1, 1, 0.025, None)], &[],
        true, false, false),
    mob("skeleton", 20.0, 2.5, [2.0, 2.0, 2.0], (5, 5), C::Hostile, B::Ranged,
        0.6, 1.99, 16.0,
        &[drop("minecraft:bone", 0, 2, 1.0, None),
          drop("minecraft:arrow", 0, 2, 1.0, None)], &[],
        true, false, false),
    mob("spider", 16.0, 3.4, [2.0, 2.0, 3.0], (5, 5), C::Hostile, B::Spider,
        1.4, 0.9, 16.0,
        &[drop("minecraft:string", 0, 2, 1.0, None),
          drop("minecraft:spider_eye", 1, 1, 0.33, None)], &[],
        false, false, false),
    mob("creeper", 20.0, 2.5, [0.0, 0.0, 0.0], (5, 5), C::Hostile, B::Creeper,
        0.6, 1.7, 16.0,
        &[drop("minecraft:gunpowder", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("enderman", 40.0, 3.2, [4.0, 7.0, 10.0], (5, 5), C::Neutral, B::Enderman,
        0.6, 2.9, 64.0,
        &[drop("minecraft:ender_pearl", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("slime", 16.0, 1.6, [3.0, 4.0, 6.0], (4, 4), C::Hostile, B::Slime,
        1.02, 1.02, 16.0,
        &[drop("minecraft:slime_ball", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("witch", 26.0, 2.5, [0.0, 0.0, 0.0], (5, 5), C::Hostile, B::Witch,
        0.6, 1.95, 16.0,
        &[drop("minecraft:glass_bottle", 0, 2, 1.0, None),
          drop("minecraft:glowstone_dust", 0, 2, 1.0, None),
          drop("minecraft:gunpowder", 0, 2, 1.0, None),
          drop("minecraft:redstone", 0, 2, 1.0, None),
          drop("minecraft:spider_eye", 0, 2, 1.0, None),
          drop("minecraft:sugar", 0, 2, 1.0, None),
          drop("minecraft:stick", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("blaze", 20.0, 2.6, [4.0, 6.0, 9.0], (10, 10), C::Hostile, B::Blaze,
        0.6, 1.8, 48.0,
        &[drop("minecraft:blaze_rod", 0, 1, 1.0, None)], &[],
        false, true, true),
    mob("ghast", 10.0, 2.2, [0.0, 0.0, 0.0], (5, 5), C::Hostile, B::Ghast,
        4.0, 4.0, 64.0,
        &[drop("minecraft:ghast_tear", 0, 1, 1.0, None),
          drop("minecraft:gunpowder", 0, 2, 1.0, None)], &[],
        false, true, true),
    mob("piglin", 16.0, 3.0, [3.0, 5.0, 7.0], (5, 5), C::Neutral, B::Piglin,
        0.6, 1.95, 16.0,
        &[drop("minecraft:golden_sword", 1, 1, 0.085, None)], &[],
        false, false, false),
    mob("hoglin", 40.0, 3.2, [4.0, 6.0, 9.0], (5, 5), C::Hostile, B::Melee,
        1.4, 1.4, 16.0,
        &[drop("minecraft:porkchop", 2, 4, 1.0, Some("minecraft:cooked_porkchop")),
          drop("minecraft:leather", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("shulker", 30.0, 0.0, [0.0, 0.0, 0.0], (5, 5), C::Hostile, B::Shulker,
        1.0, 1.0, 16.0,
        &[drop("minecraft:shulker_shell", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("silverfish", 8.0, 2.8, [1.0, 1.0, 1.0], (5, 5), C::Hostile, B::Melee,
        0.4, 0.3, 16.0, &[], &[], false, false, false),
    mob("endermite", 8.0, 2.8, [2.0, 2.0, 3.0], (3, 3), C::Hostile, B::Melee,
        0.4, 0.3, 16.0, &[], &[], false, false, false),
];

pub fn mob_def(name: &str) -> Option<&'static MobDef> {
    let short = name.rsplit(':').next().unwrap_or(name);
    MOB_DEFS.iter().find(|d| d.name == short)
}

/// Natural-spawn caps per player (Python `MOB_CAPS`).
pub fn mob_cap(category: Category) -> usize {
    match category {
        Category::Hostile | Category::Neutral => 70,
        Category::Passive => 10,
        Category::Water => 5,
        Category::WaterAmbient => 20,
    }
}

/// Player weapon damage (Python `WEAPON_DAMAGE`).
pub fn weapon_damage(name: &str) -> Option<f64> {
    Some(match name {
        "minecraft:wooden_sword" | "minecraft:golden_sword" => 4.0,
        "minecraft:stone_sword" => 5.0,
        "minecraft:iron_sword" => 6.0,
        "minecraft:diamond_sword" => 7.0,
        "minecraft:netherite_sword" => 8.0,
        "minecraft:wooden_axe" | "minecraft:golden_axe" => 3.0,
        "minecraft:stone_axe" => 4.0,
        "minecraft:iron_axe" => 5.0,
        "minecraft:diamond_axe" => 6.0,
        "minecraft:netherite_axe" => 7.0,
        "minecraft:wooden_pickaxe" | "minecraft:golden_pickaxe" => 2.0,
        "minecraft:stone_pickaxe" => 3.0,
        "minecraft:iron_pickaxe" => 4.0,
        "minecraft:diamond_pickaxe" => 5.0,
        "minecraft:netherite_pickaxe" => 6.0,
        "minecraft:trident" => 8.0,
        _ => return None,
    })
}

pub const SHEEP_COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink",
    "gray", "light_gray", "cyan", "purple", "blue", "brown", "green",
    "red", "black",
];

/// Bedrock sound base name (Python `MOB_SOUNDS`).
pub fn mob_sound_base(short: &str) -> Option<&'static str> {
    Some(match short {
        "zombie" => "mob.zombie",
        "skeleton" => "mob.skeleton",
        "spider" => "mob.spider",
        "creeper" => "mob.creeper",
        "enderman" => "mob.endermen",
        "pig" => "mob.pig",
        "cow" => "mob.cow",
        "sheep" => "mob.sheep",
        "chicken" => "mob.chicken",
        "rabbit" => "mob.rabbit",
        "villager" => "mob.villager",
        "slime" => "mob.slime",
        "witch" => "mob.witch",
        "blaze" => "mob.blaze",
        "ghast" => "mob.ghast",
        "piglin" => "mob.piglin",
        "hoglin" => "mob.hoglin",
        "shulker" => "mob.shulker",
        "silverfish" => "mob.silverfish",
        "endermite" => "mob.endermite",
        "squid" => "mob.squid",
        _ => return None,
    })
}

/// Health for /summon types without AI (Python `ENTITY_HEALTH`).
pub fn entity_health(short: &str) -> f64 {
    match short {
        "zombie" | "skeleton" | "creeper" | "villager" | "wolf" => 20.0,
        "spider" => 16.0,
        "enderman" => 40.0,
        "pig" | "cow" => 10.0,
        "sheep" => 8.0,
        "chicken" => 4.0,
        "horse" => 30.0,
        "iron_golem" => 100.0,
        "warden" => 500.0,
        "ender_dragon" => 200.0,
        "wither" => 300.0,
        "ravager" => 100.0,
        _ => 20.0,
    }
}

// ---------------------------------------------------------------------------
// Tick context, player view, events
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weather {
    Clear,
    Rain,
    Thunder,
}

#[derive(Clone, Debug)]
pub struct TickContext {
    pub tick: u64,
    /// 0 peaceful, 1 easy, 2 normal, 3 hard.
    pub difficulty: i32,
    /// 0..24000; day is 0..12000.
    pub time_of_day: i32,
    pub weather: Weather,
    pub mob_griefing: bool,
    pub do_mob_loot: bool,
    pub do_mob_spawning: bool,
    pub do_tile_drops: bool,
    /// lighting-enabled module toggle: off = full daylight everywhere.
    pub lighting: bool,
}
impl Default for TickContext {
    fn default() -> Self {
        TickContext {
            tick: 0,
            difficulty: 2,
            time_of_day: 6000,
            weather: Weather::Clear,
            mob_griefing: true,
            do_mob_loot: true,
            do_mob_spawning: true,
            do_tile_drops: true,
            lighting: true,
        }
    }
}
impl TickContext {
    pub fn is_day(&self) -> bool {
        (0..12000).contains(&self.time_of_day)
    }
}

/// Immutable snapshot of a player as the mob logic sees it. The server
/// builds these each tick from its sessions and applies the returned
/// player-directed events (damage/armor/knockback/effects/teleport).
#[derive(Clone, Debug)]
pub struct PlayerView {
    pub runtime_id: i64,
    pub username: String,
    pub position: DVec3,
    pub velocity: DVec3,
    pub dimension: i32,
    /// 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub gamemode: i32,
    pub health: f64,
    pub dead: bool,
    pub spawned: bool,
    pub held_item: Option<String>,
    /// head, chest, legs, feet
    pub armor: [Option<String>; 4],
    pub yaw: f64,
    pub pitch: f64,
    pub on_ground: bool,
    pub sprinting: bool,
    pub strength: i32,
    pub weakness: i32,
}
impl PlayerView {
    pub fn new(runtime_id: i64, position: DVec3) -> Self {
        PlayerView {
            runtime_id,
            username: String::new(),
            position,
            velocity: [0.0; 3],
            dimension: 0,
            gamemode: 0,
            health: 20.0,
            dead: false,
            spawned: true,
            held_item: None,
            armor: [None, None, None, None],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
            sprinting: false,
            strength: 0,
            weakness: 0,
        }
    }
    pub fn look_vector(&self) -> DVec3 {
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetRef {
    Player(i64),
    Mob(i64),
}

/// Side effects for the server to realise (packets, spawns, inventory).
#[derive(Clone, Debug)]
pub enum EntityEvent {
    /// Apply vanilla armor/resistance reduction server-side
    /// (see [`damage_player_amount`]); knockback away from `from`.
    PlayerDamage { player_id: i64, amount: f64, cause: String,
                   knockback_from: Option<DVec3>, knockback_strength: f64 },
    PlayerEffect { player_id: i64, name: String, amplifier: i32, ticks: i64 },
    PlayerTeleport { player_id: i64, position: DVec3, damage: f64 },
    /// Mob-on-mob damage. Applied by `tick_mobs` post-phase; from
    /// `tick_projectiles` the server applies it (or calls
    /// [`apply_mob_damage_events`]).
    MobDamage { target_id: i64, amount: f64, source: Option<TargetRef>,
                cause: String, knockback: Option<(f64, f64)> },
    MobHurt { id: i64 },
    MobDied { id: i64, kind: String, position: DVec3, dimension: i32,
              cause: String },
    RemoveMob { id: i64 },
    MobMoved { id: i64, position: DVec3, yaw: f64, head_yaw: f64,
               pitch: f64, on_ground: bool },
    MobMetadataDirty { id: i64 },
    ActorEvent { id: i64, event: u8, data: i64 },
    Sound { name: String, position: DVec3, volume: f64, pitch: f64,
            dimension: i32 },
    Particle { name: String, position: DVec3, dimension: i32 },
    SpawnMob { kind: String, position: DVec3, dimension: i32, baby: bool,
               size: Option<i32>, persistent: bool, natural: bool,
               velocity: DVec3, color: Option<i32> },
    SpawnItem { name: String, count: i32, position: DVec3, velocity: DVec3,
                pickup_delay: i32, dimension: i32 },
    SpawnXp { position: DVec3, total: i32, dimension: i32 },
    SpawnProjectile { kind: String, position: DVec3, velocity: DVec3,
                      damage: f64, thrower: Option<TargetRef>,
                      dimension: i32, effect: Option<(String, i32, i64)> },
    Explode { position: DVec3, power: f64, dimension: i32, griefing: bool,
              source: Option<TargetRef> },
    SetBlock { x: i32, y: i32, z: i32, name: String, dimension: i32 },
    /// Breed finished; partner state already reset by `tick_mobs`.
    BreedComplete { parent_a: i64, parent_b: i64 },
    PiglinAggro { position: DVec3, dimension: i32, source: Option<TargetRef> },
    EndermanDodge { id: i64 },
    MobFire { id: i64, ticks: i64 },
    XpPickup { player_id: i64, value: i32, orb_id: i64 },
    ItemPickup { item_id: i64, player_id: i64 },
    RemoveItem { id: i64 },
    RemoveProjectile { id: i64 },
    ProjectileMoved { id: i64, position: DVec3, on_ground: bool },
    ConsumeHeld { player_id: i64 },
    DamageHeld { player_id: i64 },
    Message { player_id: i64, text: String },
}

/// Vanilla player damage after armor (4%/point, cap 80%) and
/// resistance (Python `damage_player`).
pub fn damage_player_amount(amount: f64, armor_points: i32,
                            resistance_level: i32) -> f64 {
    let reduction = (armor_points as f64 * 0.04).min(0.8);
    let mut dealt = amount * (1.0 - reduction);
    if resistance_level > 0 {
        dealt *= (1.0 - 0.2 * resistance_level as f64).max(0.0);
    }
    dealt
}

/// AddActor/RemoveActor visibility hysteresis (Python
/// `_mob_sync_visibility`): show at <=96, hide at >112.
pub fn visibility_transition(dist: f64, seen: bool) -> Option<bool> {
    visibility_transition_at(dist, seen, 96.0)
}

/// Same hysteresis with a configurable show distance
/// (entity-visibility-distance); hide at show+16.
pub fn visibility_transition_at(dist: f64, seen: bool, show: f64)
    -> Option<bool>
{
    if !seen && dist <= show {
        Some(true)
    } else if seen && dist > show + 16.0 {
        Some(false)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Entity state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Idle,
    Panic,
    Fuse,
    Wander,
    Combat,
    Tempt,
    Love,
    Flee,
}
impl Goal {
    pub fn as_str(&self) -> &'static str {
        match self {
            Goal::Idle => "idle",
            Goal::Panic => "panic",
            Goal::Fuse => "fuse",
            Goal::Wander => "wander",
            Goal::Combat => "combat",
            Goal::Tempt => "tempt",
            Goal::Love => "love",
            Goal::Flee => "flee",
        }
    }
}

/// A mob / summoned entity (Python `SummonedEntity`). Types in
/// [`MOB_DEFS`] get full AI; others get simple gravity (dragon circles).
#[derive(Clone, Debug)]
pub struct Mob {
    pub runtime_id: i64,
    pub kind: String,
    pub short: String,
    pub position: DVec3,
    pub velocity: DVec3,
    pub health: f64,
    pub max_health: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub age: u64,
    pub on_ground: bool,
    pub custom_name: Option<String>,
    pub tags: HashSet<String>,
    pub team: Option<String>,
    pub dead: bool,
    pub dimension: i32,
    pub no_gravity: bool,
    // --- AI state ---
    pub target: Option<TargetRef>,
    pub goal: Goal,
    pub path: Option<Vec<DVec3>>,
    pub path_index: usize,
    pub repath_tick: u64,
    pub wander_target: Option<DVec3>,
    pub idle_until: u64,
    pub attack_cooldown: i64,
    pub shoot_cooldown: i64,
    pub fuse: i64,
    pub panic_until: u64,
    pub love_until: u64,
    pub breed_cooldown: u64,
    pub baby: bool,
    pub growth: u64,
    pub egg_timer: i64,
    pub sheared: bool,
    pub color: i32,
    /// Slime size 1/2/4.
    pub size: i32,
    pub scale: f64,
    pub angry: bool,
    pub last_hurt_by: Option<TargetRef>,
    pub invuln_until: u64,
    pub last_damage: f64,
    pub fire_ticks: i64,
    pub persistent: bool,
    pub natural: bool,
    pub last_broadcast_pos: Option<DVec3>,
    pub last_broadcast_yaw: Option<f64>,
    pub stuck_ticks: i64,
    pub strafe_dir: i32,
    pub teleport_cooldown: u64,
    pub held_block: Option<String>,
    /// Piglin barter loot waiting for the admire timer.
    pub barter_loot: Option<String>,
    pub door_progress: i64,
    pub home: DVec3,
    pub burst: i32,
    pub charge: i32,
    pub xp_value: i32,
    pub fall_distance: f64,
    pub in_love: bool,
    pub climbing: bool,
    pub admire_until: u64,
    pub look_target: Option<TargetRef>,
    pub hop_cooldown: i64,
    pub air_ticks: i64,
    pub despawn_idle: u64,
    /// Piglin: 1 = crossbow variant.
    pub variant: i32,
    pub jump_cooldown: i64,
    pub los_until: u64,
    pub los_result: bool,
    pub los_goal: Option<(i64, i64)>,
    pub rng: Rng,
    /// Transient A* budget token, assigned each tick before the
    /// parallel phase.
    pub path_token: bool,
}

/// Map Java/command-style entity names to the Bedrock actor
/// identifiers the client actually knows (assets/
/// actor_identifiers.nbt). Sending e.g. `minecraft:experience_orb`
/// or `minecraft:trident` in AddActor is an unknown actor type
/// for the client; the real ids are xp_orb / thrown_trident.
pub fn normalize_entity_kind(kind: &str) -> String {
    let kind = if kind.contains(':') {
        kind.to_string()
    } else {
        format!("minecraft:{}", kind)
    };
    let short = kind.rsplit(':').next().unwrap_or(&kind);
    let mapped = match short {
        "experience_orb" => "xp_orb",
        "trident" => "thrown_trident",
        "evoker" => "evocation_illager",
        "potion" => "splash_potion",
        "experience_bottle" => "xp_bottle",
        _ => return kind,
    };
    format!("minecraft:{}", mapped)
}

impl Mob {
    pub fn new(runtime_id: i64, kind: &str, position: DVec3,
               dimension: i32) -> Self {
        let kind = normalize_entity_kind(kind);
        let short = kind.rsplit(':').next().unwrap_or(&kind).to_string();
        let mut rng = Rng::new(
            (runtime_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ 0xD1B5_4A32_D192_ED03);
        let max_health = mob_def(&short)
            .map(|d| d.hp)
            .unwrap_or_else(|| entity_health(&short));
        let yaw = rng.uniform(0.0, 360.0);
        let egg_timer = rng.randint(6000, 12000) as i64;
        // /summon experience_orb is documented as a 7-XP orb.
        let xp_value = if short == "xp_orb" { 7 } else { 0 };
        let mut color = 0;
        if short == "sheep" && rng.chance(0.18) {
            color = *rng.choice(&[7, 8, 12, 15, 6]);
        }
        Mob {
            runtime_id, kind, short, position,
            velocity: [0.0; 3],
            health: max_health, max_health,
            yaw, pitch: 0.0, head_yaw: yaw,
            age: 0, on_ground: false, custom_name: None,
            tags: HashSet::new(), team: None, dead: false, dimension,
            no_gravity: false, target: None, goal: Goal::Idle,
            path: None, path_index: 0, repath_tick: 0,
            wander_target: None, idle_until: 0,
            attack_cooldown: 0, shoot_cooldown: 0, fuse: 0,
            panic_until: 0, love_until: 0, breed_cooldown: 0,
            baby: false, growth: 0, egg_timer, sheared: false, color,
            size: 2, scale: 1.0, angry: false, last_hurt_by: None,
            invuln_until: 0, last_damage: 0.0, fire_ticks: 0,
            persistent: true, natural: false,
            last_broadcast_pos: None, last_broadcast_yaw: None,
            stuck_ticks: 0, strafe_dir: 1, teleport_cooldown: 0,
            held_block: None, barter_loot: None, door_progress: 0,
            home: position, burst: 0, charge: 0, xp_value,
            fall_distance: 0.0, in_love: false, climbing: false,
            admire_until: 0, look_target: None, hop_cooldown: 0,
            air_ticks: 0, despawn_idle: 0, variant: 0, jump_cooldown: 0,
            los_until: 0, los_result: false, los_goal: None,
            rng, path_token: false,
        }
    }

    pub fn def(&self) -> Option<&'static MobDef> {
        mob_def(&self.short)
    }
    pub fn is_mob(&self) -> bool {
        self.def().is_some()
    }
    pub fn width(&self) -> f64 {
        self.def().map(|d| d.width).unwrap_or(0.6) * self.scale
    }
    pub fn height(&self) -> f64 {
        self.def().map(|d| d.height).unwrap_or(1.8) * self.scale
    }

    /// Packet-ready state for `packets::add_actor_packet` (Python
    /// `add_actor_packet` attribute set + mob metadata).
    pub fn actor_state(&self) -> ActorState {
        let d = self.def();
        let attributes = if d.is_some() {
            vec![
                ("minecraft:health".into(), 0.0, self.health as f32,
                 self.max_health as f32),
                ("minecraft:movement".into(), 0.0,
                 (d.unwrap().speed / 43.17) as f32, 3.4e38),
                ("minecraft:follow_range".into(), 0.0,
                 d.unwrap().follow as f32, 2048.0),
                ("minecraft:knockback_resistance".into(), 0.0, 0.0, 1.0),
            ]
        } else {
            Vec::new()
        };
        ActorState {
            runtime_id: self.runtime_id,
            kind: self.kind.clone(),
            position: (self.position[0] as f32, self.position[1] as f32,
                       self.position[2] as f32),
            velocity: (self.velocity[0] as f32, self.velocity[1] as f32,
                       self.velocity[2] as f32),
            pitch: Some(self.pitch as f32),
            yaw: Some(self.yaw as f32),
            head_yaw: Some(self.head_yaw as f32),
            attributes,
            // Non-mob summoned entities (tnt, falling_block, xp_orb,
            // arrow, boat, ...) still need metadata: empty metadata
            // left the client without fuse/display-block/xp value.
            metadata: mob_metadata_bytes(self),
        }
    }
}

/// Python `spawn_mob`: baby/slime-size/baby-zombie/piglin-variant rules.
pub fn spawn_mob(runtime_id: i64, kind: &str, position: DVec3,
                 dimension: i32, natural: bool, baby: bool,
                 size: Option<i32>, persistent: Option<bool>) -> Mob {
    let mut e = Mob::new(runtime_id, kind, position, dimension);
    e.natural = natural;
    e.persistent = persistent.unwrap_or(!natural);
    if baby {
        e.baby = true;
        e.scale = 0.5;
        e.growth = 0;
    }
    if e.short == "slime" {
        e.size = size.unwrap_or_else(|| *e.rng.choice(&[1, 2, 2, 4]));
        e.scale = e.size as f64 * 0.51;
        e.max_health = (e.size * e.size) as f64;
        e.health = e.max_health;
    }
    if e.short == "zombie" && natural && e.rng.chance(0.05) {
        e.baby = true;
        e.scale = 0.5;
    }
    if e.short == "piglin" && e.rng.chance(0.5) {
        e.variant = 1;
    }
    e
}

/// Vanilla (width, height) for entities without a [`MobDef`]
/// (projectiles, primed TNT, falling blocks, XP orbs, vehicles).
/// Sent as bounding-box metadata (keys 53/54); the old blanket
/// 0.6x1.8 made e.g. summoned TNT render with a player-sized box.
pub fn generic_entity_size(short: &str) -> (f64, f64) {
    match short {
        "arrow" | "thrown_trident" => (0.5, 0.5),
        "snowball" | "egg" | "ender_pearl" | "splash_potion"
        | "lingering_potion" | "xp_bottle" | "fishing_hook"
        | "llama_spit" => (0.25, 0.25),
        "small_fireball" | "shulker_bullet" => (0.3125, 0.3125),
        "fireball" | "dragon_fireball" => (1.0, 1.0),
        "xp_orb" | "experience_orb" => (0.5, 0.5),
        "tnt" | "falling_block" => (0.98, 0.98),
        "item" => (0.25, 0.25),
        "armor_stand" => (0.5, 1.975),
        "boat" | "chest_boat" => (1.375, 0.5625),
        "minecart" | "chest_minecart" | "hopper_minecart"
        | "tnt_minecart" | "command_block_minecart" => (0.98, 0.7),
        "ender_crystal" => (2.0, 2.0),
        "lightning_bolt" | "area_effect_cloud" => (0.0, 0.0),
        _ => (0.6, 1.8),
    }
}

/// Entity metadata bytes (Python `mob_metadata_bytes`), incl. count
/// varuint, ready for `ActorState::metadata` / SetActorData.
pub fn mob_metadata_bytes(e: &Mob) -> Vec<u8> {
    let d = e.def();
    // CAN_SHOW_NAMETAG=14, BREATHING=35, HAS_COLLISION=48,
    // AFFECTED_BY_GRAVITY=49
    let mut flags: i64 = (1 << 14) | (1 << 35) | (1 << 48);
    if !e.no_gravity && !d.map(|d| d.flies).unwrap_or(false) {
        flags |= 1 << 49;
    }
    if e.baby { flags |= 1 << 11; }
    if e.sheared { flags |= 1 << 31; }
    if e.fire_ticks > 0 { flags |= 1 << 0; }
    if e.angry { flags |= 1 << 25; }
    if e.in_love { flags |= 1 << 7; }
    if e.climbing { flags |= 1 << 18; }
    if d.map(|d| d.flies).unwrap_or(false) { flags |= 1 << 21; }
    if d.map(|d| d.behavior) == Some(Behavior::Swim) { flags |= 1 << 20; }
    if e.custom_name.is_some() { flags |= 1 << 15; }
    if e.short == "tnt" { flags |= 1 << 10; } // IGNITED
    let (def_w, def_h) = generic_entity_size(&e.short);
    let width = d.map(|d| d.width).unwrap_or(def_w) * e.scale;
    let height = d.map(|d| d.height).unwrap_or(def_h) * e.scale;

    // (key, type, encoded value) — type 7 varint, 3 f32, 0 byte,
    // 1 i16, 2 varint, 4 string
    let mut entries: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    let mut enc = |key: u64, typ: u64, f: &dyn Fn(&mut Writer)| {
        let mut w = Writer::new();
        f(&mut w);
        entries.push((key, typ, w.finish()));
    };
    enc(0, 7, &|w| { w.varint(flags); });
    enc(92, 7, &|w| { w.varint(0); });
    enc(38, 3, &|w| { w.lef32(e.scale as f32); });
    enc(53, 3, &|w| { w.lef32(width as f32); });
    enc(54, 3, &|w| { w.lef32(height as f32); });
    enc(81, 0, &|w| { w.u8(0); });
    enc(37, 7, &|w| { w.varint(-1); });
    enc(5, 7, &|w| { w.varint(-1); });
    enc(6, 7, &|w| { w.varint(-1); });
    enc(7, 1, &|w| { w.lei16(400); });
    enc(42, 1, &|w| { w.lei16(400); });
    if e.short == "sheep" {
        enc(3, 0, &|w| { w.u8((e.color & 0xFF) as u8); });
    }
    if let Some(name) = &e.custom_name {
        let name = name.clone();
        enc(4, 4, &move |w| { w.string(&name); });
    }
    if e.short == "creeper" {
        let swell = e.fuse;
        enc(19, 2, &|w| { w.varint(swell); });
        enc(21, 0, &|w| { w.u8(if swell != 0 { 1 } else { 0 }); });
    }
    if e.short == "shulker" {
        enc(64, 2, &|w| { w.varint(30); });
        enc(65, 0, &|w| { w.u8(0); });
    }
    if e.short == "xp_orb" || e.short == "experience_orb" {
        let v = e.xp_value as i64;
        enc(15, 2, &|w| { w.varint(v); }); // EXPERIENCE_VALUE
    }
    if e.short == "tnt" {
        // FUSE_LENGTH (key 55): vanilla primed TNT fuse is 80 ticks.
        enc(55, 2, &|w| { w.varint(80); });
    }
    if e.short == "falling_block" {
        // DISPLAY_TILE_RUNTIME_ID (key 16): without it the client
        // has no block to render. Summoned falling blocks default
        // to sand (the block that normally falls).
        let runtime = registry().runtime_id("minecraft:sand", &[]) as i64;
        enc(16, 2, &move |w| { w.varint(runtime); });
        enc(17, 2, &|w| { w.varint(0); }); // display offset
        enc(18, 0, &|w| { w.u8(1); }); // has display
    }
    if e.short.contains("minecart") {
        enc(16, 2, &|w| { w.varint(0); });
        enc(17, 2, &|w| { w.varint(0); });
        enc(18, 0, &|w| { w.u8(0); }); // no display block inside
    }
    let mut w = Writer::new();
    w.varuint(entries.len() as u64);
    for (key, typ, value) in entries {
        w.varuint(key);
        w.varuint(typ);
        w.bytes(&value);
    }
    w.finish()
}

/// Dropped item in the world (Python `ItemEntity`).
#[derive(Clone, Debug)]
pub struct ItemEntity {
    pub runtime_id: i64,
    pub stack: ItemStack,
    pub position: DVec3,
    pub velocity: DVec3,
    pub age: u64,
    pub pickup_delay: i32,
    pub on_ground: bool,
    pub thrower: Option<String>,
    pub dimension: i32,
    pub dead: bool,
}
impl ItemEntity {
    pub fn new(runtime_id: i64, stack: ItemStack, position: DVec3,
               velocity: DVec3, pickup_delay: i32, dimension: i32) -> Self {
        ItemEntity { runtime_id, stack, position, velocity, age: 0,
                     pickup_delay, on_ground: false, thrower: None,
                     dimension, dead: false }
    }
    pub fn item_actor_state(&self) -> ItemEntityState {
        ItemEntityState {
            runtime_id: self.runtime_id,
            stack: Some(self.stack.clone()),
            position: (self.position[0] as f32, self.position[1] as f32,
                       self.position[2] as f32),
            velocity: (self.velocity[0] as f32, self.velocity[1] as f32,
                       self.velocity[2] as f32),
            on_ground: self.on_ground,
        }
    }
}

/// Arrow / snowball / egg / ender pearl / fishing hook / fireball /
/// splash potion / shulker bullet (Python `Projectile`).
#[derive(Clone, Debug)]
pub struct Projectile {
    pub runtime_id: i64,
    pub kind: String,
    pub position: DVec3,
    pub velocity: DVec3,
    pub age: u64,
    pub thrower: Option<TargetRef>,
    pub damage: f64,
    pub in_ground: bool,
    pub on_ground: bool,
    pub catch_tick: Option<u64>,
    pub dimension: i32,
    /// (effect name, amplifier, ticks) for splash potions.
    pub effect: Option<(String, i32, i64)>,
    /// Shulker-bullet homing target position snapshot (server updates
    /// from the shulker's current target each tick).
    pub homing_target: Option<DVec3>,
    pub dead: bool,
    pub rng: Rng,
}
impl Projectile {
    pub fn new(runtime_id: i64, kind: &str, position: DVec3,
               velocity: DVec3, thrower: Option<TargetRef>, damage: f64,
               dimension: i32) -> Self {
        Projectile {
            runtime_id, kind: normalize_entity_kind(kind),
            position, velocity,
            age: 0, thrower, damage, in_ground: false, on_ground: false,
            catch_tick: None, dimension, effect: None,
            homing_target: None, dead: false,
            rng: Rng::new((runtime_id as u64).wrapping_mul(0xA24B_AED4_963E_E407)),
        }
    }
    pub fn actor_state(&self) -> ActorState {
        ActorState {
            runtime_id: self.runtime_id,
            kind: self.kind.clone(),
            position: (self.position[0] as f32, self.position[1] as f32,
                       self.position[2] as f32),
            velocity: (self.velocity[0] as f32, self.velocity[1] as f32,
                       self.velocity[2] as f32),
            pitch: None, yaw: None, head_yaw: None,
            attributes: Vec::new(),
            metadata: projectile_metadata_bytes(self),
        }
    }
}

/// Bedrock potion data value (aux) for an effect name, as used by
/// splash/lingering potion entities (metadata key 36) and potion
/// items. Witch potions: poison 25, slowness 17, weakness 34,
/// harming 23.
pub fn potion_aux_value(effect: Option<&str>) -> i16 {
    match effect {
        Some("night_vision") => 5,
        Some("invisibility") => 7,
        Some("jump_boost") => 9,
        Some("fire_resistance") => 12,
        Some("speed") => 14,
        Some("slowness") => 17,
        Some("water_breathing") => 19,
        Some("instant_health") => 21,
        Some("instant_damage") => 23,
        Some("poison") => 25,
        Some("regeneration") => 28,
        Some("strength") => 31,
        Some("weakness") => 34,
        Some("wither") => 36,
        Some("slow_falling") => 40,
        _ => 0, // water
    }
}

/// AddActor metadata for a projectile. This used to be empty,
/// which left splash potions without a potion aux value (client
/// renders a water bottle / no colour), fireballs without power,
/// and fishing hooks without an owner (no line to the player).
pub fn projectile_metadata_bytes(p: &Projectile) -> Vec<u8> {
    let short = p.kind.rsplit(':').next().unwrap_or(&p.kind);
    let (width, height) = generic_entity_size(short);
    let owner: i64 = match p.thrower {
        Some(TargetRef::Player(id)) | Some(TargetRef::Mob(id)) => id,
        None => -1,
    };
    // HAS_COLLISION=48, AFFECTED_BY_GRAVITY=49 (fireballs and
    // shulker bullets are not gravity-affected in vanilla).
    let mut flags: i64 = 1 << 48;
    if !matches!(short, "fireball" | "small_fireball"
                 | "dragon_fireball" | "shulker_bullet") {
        flags |= 1 << 49;
    }
    if short == "lingering_potion" {
        flags |= 1 << 47; // LINGERING
    }
    let mut entries: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    let mut enc = |key: u64, typ: u64, f: &dyn Fn(&mut Writer)| {
        let mut w = Writer::new();
        f(&mut w);
        entries.push((key, typ, w.finish()));
    };
    enc(0, 7, &|w| { w.varint(flags); });
    enc(92, 7, &|w| { w.varint(0); }); // flags2
    enc(38, 3, &|w| { w.lef32(1.0); }); // scale
    enc(53, 3, &move |w| { w.lef32(width as f32); });
    enc(54, 3, &move |w| { w.lef32(height as f32); });
    enc(5, 7, &move |w| { w.varint(owner); }); // owner eid
    enc(6, 7, &|w| { w.varint(-1); }); // target eid
    match short {
        "splash_potion" | "lingering_potion" => {
            let aux = potion_aux_value(
                p.effect.as_ref().map(|(name, _, _)| name.as_str()));
            // POTION_AUX_VALUE (key 36, i16)
            enc(36, 1, &move |w| { w.lei16(aux); });
        }
        "fireball" | "small_fireball" | "dragon_fireball" => {
            // FIREBALL_POWER_X/Y/Z (keys 28/29/30, f32)
            let (vx, vy, vz) = (p.velocity[0] as f32,
                                p.velocity[1] as f32,
                                p.velocity[2] as f32);
            enc(28, 3, &move |w| { w.lef32(vx); });
            enc(29, 3, &move |w| { w.lef32(vy); });
            enc(30, 3, &move |w| { w.lef32(vz); });
        }
        _ => {}
    }
    let mut w = Writer::new();
    w.varuint(entries.len() as u64);
    for (key, typ, value) in entries {
        w.varuint(key);
        w.varuint(typ);
        w.bytes(&value);
    }
    w.finish()
}

/// Experience orb (Python: SummonedEntity kind `minecraft:xp_orb`).
#[derive(Clone, Debug)]
pub struct XpOrb {
    pub runtime_id: i64,
    pub position: DVec3,
    pub velocity: DVec3,
    pub age: u64,
    pub xp_value: i32,
    pub dimension: i32,
    pub on_ground: bool,
    pub dead: bool,
}
impl XpOrb {
    pub fn actor_state(&self) -> ActorState {
        let mut m = Mob::new(self.runtime_id, "minecraft:xp_orb",
                             self.position, self.dimension);
        m.xp_value = self.xp_value;
        m.velocity = self.velocity;
        let mut s = m.actor_state();
        s.metadata = mob_metadata_bytes(&m);
        s
    }
}

/// Vanilla XP orb sizes, largest first (Python `spawn_xp_orbs`).
pub fn spawn_xp_orbs(position: DVec3, mut total: i32, dimension: i32,
                     next_id: &mut dyn FnMut() -> i64,
                     rng: &mut Rng) -> Vec<XpOrb> {
    let mut out = Vec::new();
    for size in [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1] {
        while total >= size {
            total -= size;
            out.push(XpOrb {
                runtime_id: next_id(),
                position: [position[0] + rng.uniform(-0.3, 0.3),
                           position[1] + 0.5,
                           position[2] + rng.uniform(-0.3, 0.3)],
                velocity: [rng.uniform(-0.1, 0.1), 0.2,
                           rng.uniform(-0.1, 0.1)],
                age: 0, xp_value: size, dimension,
                on_ground: false, dead: false,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Collision / movement physics (Python 5947-6109)
// ---------------------------------------------------------------------------

fn aabb_collides(world: &dyn BlockAccess, dim: i32, x: f64, y: f64, z: f64,
                 height: f64, width: f64, passable_doors: bool) -> bool {
    let half = width / 2.0;
    for bx in (x - half).floor() as i32..=(x + half).floor() as i32 {
        for by in y.floor() as i32..=(y + height).floor() as i32 {
            for bz in (z - half).floor() as i32..=(z + half).floor() as i32 {
                if world.is_solid(bx, by, bz, dim)
                    && !(passable_doors
                         && is_door_block(&world.block_name(bx, by, bz, dim)))
                {
                    let eps = 0.001;
                    if bx as f64 + 1.0 > x - half + eps
                        && (bx as f64) < x + half - eps
                        && by as f64 + 1.0 > y + eps
                        && (by as f64) < y + height - eps
                        && bz as f64 + 1.0 > z - half + eps
                        && (bz as f64) < z + half - eps
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[derive(Clone, Copy, Debug)]
pub struct MoveResult {
    pub position: DVec3,
    pub hit_x: bool,
    pub hit_down: bool,
    pub hit_up: bool,
    pub hit_z: bool,
}

/// Axis-separated AABB movement (Y, then X, then Z, with step-up),
/// exact port of Python `move_with_collision`.
#[allow(clippy::too_many_arguments)]
pub fn move_with_collision(world: &dyn BlockAccess, dim: i32, pos: DVec3,
                           delta: DVec3, height: f64, width: f64,
                           step: bool, step_height: f64,
                           passable_doors: bool) -> MoveResult {
    let (mut x, mut y, mut z) = (pos[0], pos[1], pos[2]);
    let (dx, dy, dz) = (delta[0], delta[1], delta[2]);
    let (mut hit_x, mut hit_z, mut hit_down, mut hit_up) =
        (false, false, false, false);
    let collides = |x: f64, y: f64, z: f64| {
        aabb_collides(world, dim, x, y, z, height, width, passable_doors)
    };
    if dy != 0.0 {
        let mut ny = y + dy;
        if collides(x, ny, z) {
            if dy < 0.0 {
                ny = ny.floor() + 1.0;
                while collides(x, ny, z) {
                    ny += 1.0;
                }
                hit_down = true;
            } else {
                ny = (ny + height).floor() - height - 0.001;
                hit_up = true;
            }
        }
        y = ny;
    }
    if dx != 0.0 {
        let mut nx = x + dx;
        if collides(nx, y, z) {
            let mut stepped = false;
            if step && !collides(nx, y + step_height, z) {
                let mut sy = y + step_height;
                while sy > y && !collides(nx, sy - 0.05, z) {
                    sy -= 0.05;
                }
                if !collides(nx, sy, z) {
                    x = nx;
                    y = sy;
                    stepped = true;
                }
            }
            if !stepped {
                let half = width / 2.0;
                nx = if dx > 0.0 {
                    (nx + half).floor() - half - 0.001
                } else {
                    (nx - half).floor() + 1.0 + half + 0.001
                };
                if !collides(nx, y, z) {
                    x = nx;
                }
                hit_x = true;
            }
        } else {
            x = nx;
        }
    }
    if dz != 0.0 {
        let mut nz = z + dz;
        if collides(x, y, nz) {
            let mut stepped = false;
            if step && !collides(x, y + step_height, nz) {
                let mut sy = y + step_height;
                while sy > y && !collides(x, sy - 0.05, nz) {
                    sy -= 0.05;
                }
                if !collides(x, sy, nz) {
                    z = nz;
                    y = sy;
                    stepped = true;
                }
            }
            if !stepped {
                let half = width / 2.0;
                nz = if dz > 0.0 {
                    (nz + half).floor() - half - 0.001
                } else {
                    (nz - half).floor() + 1.0 + half + 0.001
                };
                if !collides(x, y, nz) {
                    z = nz;
                }
                hit_z = true;
            }
        } else {
            z = nz;
        }
    }
    MoveResult { position: [x, y, z], hit_x, hit_down, hit_up, hit_z }
}

pub fn dist(a: DVec3, b: DVec3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2))
        .sqrt()
}
fn dist_xz(a: DVec3, b: DVec3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------
// Pathfinding (budgeted A*) + line of sight
// ---------------------------------------------------------------------------

/// Feet cell walkable: solid/water below, headroom clear, no hazards
/// (Python `_mob_walkable`). `can_open_doors`: villager, or zombie on
/// hard.
pub fn mob_walkable(world: &dyn BlockAccess, dim: i32, short: &str,
                    height_cells: i32, can_open_doors: bool,
                    x: i32, y: i32, z: i32) -> bool {
    let below = world.block_name(x, y - 1, z, dim);
    if matches!(&*below, "minecraft:lava" | "minecraft:flowing_lava"
                | "minecraft:fire" | "minecraft:soul_fire"
                | "minecraft:cactus" | "minecraft:magma_block") {
        return false;
    }
    let feet = world.block_name(x, y, z, dim);
    if matches!(&*feet, "minecraft:lava" | "minecraft:flowing_lava"
                | "minecraft:fire" | "minecraft:soul_fire") {
        return false;
    }
    if !is_solid_block_name(&below)
        && !matches!(&*below, "minecraft:water" | "minecraft:flowing_water")
    {
        return false;
    }
    let _ = short;
    for dy in 0..height_cells {
        let name = world.block_name(x, y + dy, z, dim);
        if is_solid_block_name(&name) {
            if can_open_doors && is_door_block(&name) {
                continue;
            }
            return false;
        }
    }
    true
}

#[derive(PartialEq)]
struct OpenNode {
    f: f64,
    g: f64,
    node: (i32, i32, i32),
}
impl Eq for OpenNode {}
impl PartialOrd for OpenNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OpenNode {
    // Reverse for min-heap behaviour.
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.partial_cmp(&self.f).unwrap_or(Ordering::Equal)
    }
}

/// A* on the block grid (Python `_mob_path`): node cap
/// [`PATH_NODE_CAP`], goal clamped to a 24-block search radius,
/// 8 horizontal directions with dy in {0,1,-1,-2,-3}, no corner
/// cutting. Returns feet-centre waypoints, `Some(vec![])` if already
/// there, `None` if no progress is possible.
pub fn find_path(world: &dyn BlockAccess, dim: i32, short: &str,
                 height_cells: i32, can_open_doors: bool,
                 start_pos: DVec3, goal: DVec3) -> Option<Vec<DVec3>> {
    let start = (start_pos[0].floor() as i32, start_pos[1].floor() as i32,
                 start_pos[2].floor() as i32);
    let (mut gx, gy, mut gz) = (goal[0].floor() as i32,
                                goal[1].floor() as i32,
                                goal[2].floor() as i32);
    let (dx, dz) = (gx - start.0, gz - start.2);
    let d = ((dx * dx + dz * dz) as f64).sqrt();
    if d > 24.0 {
        gx = start.0 + (dx as f64 / d * 24.0) as i32;
        gz = start.2 + (dz as f64 / d * 24.0) as i32;
    }
    if start == (gx, gy, gz) {
        return Some(Vec::new());
    }
    let goal_cell = (gx, gy, gz);
    let h_of = |n: (i32, i32, i32)| {
        (((n.0 - gx).pow(2) + (n.1 - gy).pow(2) + (n.2 - gz).pow(2)) as f64)
            .sqrt()
    };
    let mut walkable_cache: HashMap<(i32, i32, i32), bool> = HashMap::new();
    let walkable = |x: i32, y: i32, z: i32,
                        cache: &mut HashMap<(i32, i32, i32), bool>| {
        *cache.entry((x, y, z)).or_insert_with(|| {
            mob_walkable(world, dim, short, height_cells, can_open_doors,
                         x, y, z)
        })
    };
    let mut open = BinaryHeap::new();
    open.push(OpenNode { f: 0.0, g: 0.0, node: start });
    let mut came: HashMap<(i32, i32, i32), Option<(i32, i32, i32)>> =
        HashMap::new();
    came.insert(start, None);
    let mut cost: HashMap<(i32, i32, i32), f64> = HashMap::new();
    cost.insert(start, 0.0);
    let (mut best, mut best_h) = (start, f64::INFINITY);
    let mut nodes = 0usize;
    while let Some(OpenNode { g, node, .. }) = open.pop() {
        if nodes >= PATH_NODE_CAP {
            break;
        }
        nodes += 1;
        let h = h_of(node);
        if h < best_h {
            best = node;
            best_h = h;
        }
        if node == goal_cell || h < 1.5 {
            best = node;
            break;
        }
        let (x, y, z) = node;
        for (ddx, ddz) in [(1, 0), (-1, 0), (0, 1), (0, -1),
                           (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            for ddy in [0, 1, -1, -2, -3] {
                let nxt = (x + ddx, y + ddy, z + ddz);
                if came.contains_key(&nxt) {
                    break;
                }
                if (nxt.0 - start.0).abs() > 26
                    || (nxt.2 - start.2).abs() > 26
                    || (nxt.1 - start.1).abs() > 12
                {
                    continue;
                }
                if !walkable(nxt.0, nxt.1, nxt.2, &mut walkable_cache) {
                    continue;
                }
                if ddx != 0 && ddz != 0
                    && !(walkable(x + ddx, y, z, &mut walkable_cache)
                         && walkable(x, y, z + ddz, &mut walkable_cache))
                {
                    break; // no corner cutting
                }
                let step = ((ddx * ddx + ddz * ddz) as f64).sqrt()
                    + if ddy == 1 { 0.6 } else { 0.3 * ddy.abs() as f64 };
                let ng = g + step;
                if ng < *cost.get(&nxt).unwrap_or(&f64::INFINITY) {
                    cost.insert(nxt, ng);
                    came.insert(nxt, Some(node));
                    open.push(OpenNode { f: ng + h_of(nxt), g: ng, node: nxt });
                }
                break; // one dy per direction is enough
            }
        }
    }
    if best == start {
        return None;
    }
    let mut path = Vec::new();
    let mut node = best;
    while node != start {
        path.push([node.0 as f64 + 0.5, node.1 as f64, node.2 as f64 + 0.5]);
        match came.get(&node) {
            Some(Some(prev)) => node = *prev,
            _ => break,
        }
    }
    path.reverse();
    Some(path)
}

/// Sampled line of sight (Python `_los`).
pub fn line_of_sight(world: &dyn BlockAccess, dim: i32, a: DVec3,
                     b: DVec3) -> bool {
    let steps = ((dist(a, b) * 2.0) as i32).max(1);
    for i in 1..steps {
        let t = i as f64 / steps as f64;
        let x = a[0] + (b[0] - a[0]) * t;
        let y = a[1] + (b[1] - a[1]) * t;
        let z = a[2] + (b[2] - a[2]) * t;
        if world.is_solid(x.floor() as i32, y.floor() as i32,
                          z.floor() as i32, dim) {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Snapshot + spatial grid (parallel tick read model)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct MobSnapshot {
    pub runtime_id: i64,
    pub short: String,
    pub category: Option<Category>,
    pub position: DVec3,
    pub dimension: i32,
    pub dead: bool,
    pub baby: bool,
    pub in_love: bool,
    pub health: f64,
}

pub struct SpatialGrid {
    cells: HashMap<(i32, i32, i32), Vec<usize>>,
}
const CELL: f64 = 16.0;
impl SpatialGrid {
    pub fn build(snapshots: &[MobSnapshot]) -> Self {
        let mut cells: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
        for (i, s) in snapshots.iter().enumerate() {
            let key = (s.dimension,
                       (s.position[0] / CELL).floor() as i32,
                       (s.position[2] / CELL).floor() as i32);
            cells.entry(key).or_default().push(i);
        }
        SpatialGrid { cells }
    }
    /// Snapshot indices within `radius` (XZ cells overlapped by the
    /// radius; caller does the exact distance check).
    pub fn query(&self, dim: i32, pos: DVec3, radius: f64) -> Vec<usize> {
        let (cx0, cx1) = (((pos[0] - radius) / CELL).floor() as i32,
                          ((pos[0] + radius) / CELL).floor() as i32);
        let (cz0, cz1) = (((pos[2] - radius) / CELL).floor() as i32,
                          ((pos[2] + radius) / CELL).floor() as i32);
        let mut out = Vec::new();
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                if let Some(v) = self.cells.get(&(dim, cx, cz)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out
    }
}

fn snapshot_of(m: &Mob) -> MobSnapshot {
    MobSnapshot {
        runtime_id: m.runtime_id,
        short: m.short.clone(),
        category: m.def().map(|d| d.category),
        position: m.position,
        dimension: m.dimension,
        dead: m.dead,
        baby: m.baby,
        in_love: m.in_love,
        health: m.health,
    }
}

struct TargetInfo {
    target_ref: TargetRef,
    position: DVec3,
    health: Option<f64>,
    is_player: bool,
}

fn resolve_target(target: Option<TargetRef>, players: &[PlayerView],
                  snapshots: &[MobSnapshot]) -> Option<TargetInfo> {
    match target? {
        TargetRef::Player(id) => players.iter()
            .find(|p| p.runtime_id == id)
            .map(|p| TargetInfo { target_ref: TargetRef::Player(id),
                                  position: p.position,
                                  health: Some(p.health), is_player: true }),
        TargetRef::Mob(id) => snapshots.iter()
            .find(|s| s.runtime_id == id)
            .map(|s| TargetInfo { target_ref: TargetRef::Mob(id),
                                  position: s.position,
                                  health: Some(s.health), is_player: false }),
    }
}

fn valid_target(e: &Mob, target: Option<TargetRef>,
                players: &[PlayerView],
                snapshots: &[MobSnapshot]) -> bool {
    match target {
        None => false,
        Some(TargetRef::Player(id)) => players.iter().any(|p| {
            p.runtime_id == id && p.spawned && !p.dead
                && p.dimension == e.dimension
                && (p.gamemode == 0 || p.gamemode == 2)
        }),
        Some(TargetRef::Mob(id)) => snapshots.iter().any(|s| {
            s.runtime_id == id && !s.dead && s.dimension == e.dimension
        }),
    }
}

fn nearest_player<'a>(e: &Mob, world: &dyn BlockAccess,
                      players: &'a [PlayerView], max_dist: f64,
                      need_los: bool) -> Option<&'a PlayerView> {
    let eye = [e.position[0],
               e.position[1] + e.def().map(|d| d.height).unwrap_or(1.8) * 0.85,
               e.position[2]];
    let mut best: Option<&PlayerView> = None;
    let mut best_dist = max_dist;
    for p in players {
        if !p.spawned || p.dead || p.dimension != e.dimension
            || !(p.gamemode == 0 || p.gamemode == 2)
        {
            continue;
        }
        let d = dist(p.position, e.position);
        if d < best_dist {
            if need_los && d > 4.0 && !line_of_sight(
                world, e.dimension, eye,
                [p.position[0], p.position[1] + 1.4, p.position[2]]) {
                continue;
            }
            best = Some(p);
            best_dist = d;
        }
    }
    best
}

fn in_water(e: &Mob, world: &dyn BlockAccess) -> bool {
    let p = e.position;
    matches!(&*world.block_name(p[0].floor() as i32,
                                (p[1] + 0.4).floor() as i32,
                                p[2].floor() as i32, e.dimension),
             "minecraft:water" | "minecraft:flowing_water")
}
fn in_lava(e: &Mob, world: &dyn BlockAccess) -> bool {
    let p = e.position;
    matches!(&*world.block_name(p[0].floor() as i32,
                                (p[1] + 0.2).floor() as i32,
                                p[2].floor() as i32, e.dimension),
             "minecraft:lava" | "minecraft:flowing_lava")
}
fn sky_exposed(e: &Mob, world: &dyn BlockAccess) -> bool {
    if e.dimension != DIM_OVERWORLD {
        return false;
    }
    let surface = world.surface_height(e.position[0].floor() as i32,
                                       e.position[2].floor() as i32,
                                       e.dimension);
    e.position[1] >= surface as f64 - 1.0
}

fn sound_event(e: &Mob, suffix: &str, volume: f64,
               pitch: Option<f64>) -> Option<EntityEvent> {
    mob_sound_base(&e.short).map(|base| EntityEvent::Sound {
        name: format!("{}.{}", base, suffix),
        position: e.position,
        volume,
        pitch: pitch.unwrap_or(1.0),
        dimension: e.dimension,
    })
}

// ---------------------------------------------------------------------------
// Damage / death / explosion
// ---------------------------------------------------------------------------

/// Damage a mob (Python `damage_mob`): invulnerability frames (only
/// excess damage lands), knockback resistance, panic/aggro reactions,
/// death drops + XP. Returns damage dealt; events carry drops/XP/
/// sounds/spawns for the server. `world` enables enderman/shulker
/// teleport reactions when available.
pub fn damage_mob(e: &mut Mob, mut amount: f64,
                  source: Option<TargetRef>, cause: &str,
                  knockback: Option<(f64, f64)>,
                  ctx: &TickContext,
                  world: Option<&dyn BlockAccess>)
    -> (f64, Vec<EntityEvent>)
{
    let mut events = Vec::new();
    if e.dead || amount <= 0.0 {
        return (0.0, events);
    }
    let d = e.def();
    if cause == "fire" && d.map(|d| d.fire_immune).unwrap_or(false) {
        return (0.0, events);
    }
    if e.short == "shulker" && cause != "explosion"
        && !cause.starts_with("command")
    {
        amount *= 0.2; // closed shell: 20 armor points
    }
    let now = ctx.tick;
    if now < e.invuln_until {
        if amount <= e.last_damage {
            return (0.0, events);
        }
        amount -= e.last_damage;
    }
    e.invuln_until = now + 10;
    e.last_damage = amount;
    e.health -= amount;
    e.last_hurt_by = source;
    events.push(EntityEvent::ActorEvent { id: e.runtime_id, event: 2, data: 0 });
    events.push(EntityEvent::MobHurt { id: e.runtime_id });
    if let Some(s) = sound_event(e, "hurt", 1.0, None) {
        events.push(s);
    }
    if let Some((kx, kz)) = knockback {
        let resist = if e.short == "hoglin" || e.short == "iron_golem" {
            0.6
        } else {
            0.0
        };
        e.velocity[0] += kx * (1.0 - resist);
        e.velocity[1] = e.velocity[1].max(0.35 * (1.0 - resist));
        e.velocity[2] += kz * (1.0 - resist);
    }
    if let Some(d) = d {
        if !e.dead {
            match d.category {
                Category::Passive => {
                    e.panic_until = now + 60;
                    e.goal = Goal::Panic;
                }
                Category::Hostile | Category::Neutral => {
                    e.angry = true;
                    if source.is_some() {
                        e.target = source;
                    }
                    if e.short == "piglin" {
                        events.push(EntityEvent::PiglinAggro {
                            position: e.position, dimension: e.dimension,
                            source,
                        });
                    }
                    if e.short == "enderman" && cause != "fall" {
                        if let Some(w) = world {
                            enderman_teleport(e, w, ctx, &mut events);
                        }
                    }
                    if e.short == "shulker" && e.rng.chance(0.3) {
                        if let Some(w) = world {
                            shulker_teleport(e, w, &mut events);
                        }
                    }
                    if e.short == "silverfish" && e.rng.chance(0.3) {
                        events.push(EntityEvent::SpawnMob {
                            kind: "minecraft:silverfish".into(),
                            position: e.position, dimension: e.dimension,
                            baby: false, size: None, persistent: false,
                            natural: true, velocity: [0.0; 3], color: None,
                        });
                    }
                }
                _ => {}
            }
            if e.short == "villager" {
                e.panic_until = now + 60;
                e.goal = Goal::Panic;
            }
            if e.short == "squid" {
                events.push(EntityEvent::Particle {
                    name: "minecraft:basic_smoke_particle".into(),
                    position: e.position, dimension: e.dimension,
                });
            }
        }
    }
    if e.health <= 0.0 {
        events.extend(kill_mob(e, source, cause, ctx));
    }
    (amount, events)
}

/// Kill a mob (Python `kill_mob`): slime split, loot-table drops
/// (cooked when on fire, sheep wool, creeper disc), XP only when a
/// player (or their projectile — caller resolves thrower) killed it.
pub fn kill_mob(e: &mut Mob, source: Option<TargetRef>, cause: &str,
                ctx: &TickContext) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    if e.dead {
        return events;
    }
    let pos = e.position;
    let dim = e.dimension;
    events.push(EntityEvent::ActorEvent { id: e.runtime_id, event: 3, data: 0 });
    if let Some(s) = sound_event(e, "death", 1.0, None) {
        events.push(s);
    }
    if e.short == "slime" && e.size > 1 {
        for _ in 0..e.rng.randint(2, 4) {
            events.push(EntityEvent::SpawnMob {
                kind: "minecraft:slime".into(),
                position: [pos[0] + e.rng.uniform(-0.5, 0.5), pos[1],
                           pos[2] + e.rng.uniform(-0.5, 0.5)],
                dimension: dim, baby: false, size: Some(e.size / 2),
                persistent: e.persistent, natural: e.natural,
                velocity: [e.rng.uniform(-0.2, 0.2), 0.3,
                           e.rng.uniform(-0.2, 0.2)],
                color: None,
            });
        }
    }
    if let Some(d) = e.def() {
        if !e.baby && ctx.do_mob_loot && cause != "despawn" {
            let mut drops: Vec<(String, i32)> = Vec::new();
            for dr in d.drops {
                if e.short == "slime" && e.size > 1 {
                    continue; // only small slimes drop balls
                }
                if e.rng.chance(dr.chance) {
                    let count = e.rng.randint(dr.lo, dr.hi);
                    if count > 0 {
                        let name = if e.fire_ticks > 0 {
                            dr.cooked.unwrap_or(dr.item)
                        } else {
                            dr.item
                        };
                        drops.push((name.to_string(), count));
                    }
                }
            }
            if e.short == "sheep" && !e.sheared {
                drops.push((format!("minecraft:{}_wool",
                                    SHEEP_COLORS[(e.color.rem_euclid(16)) as usize]), 1));
            }
            if e.short == "creeper" && cause == "skeleton" {
                drops.push(("minecraft:music_disc_13".into(), 1));
            }
            for (name, count) in drops {
                events.push(EntityEvent::SpawnItem {
                    name, count,
                    position: [pos[0], pos[1] + 0.5, pos[2]],
                    velocity: [e.rng.uniform(-0.1, 0.1), 0.2,
                               e.rng.uniform(-0.1, 0.1)],
                    pickup_delay: 10, dimension: dim,
                });
            }
        }
        if !e.baby && matches!(source, Some(TargetRef::Player(_))) {
            let (lo, hi) = d.xp;
            if hi > 0 {
                events.push(EntityEvent::SpawnXp {
                    position: pos, total: e.rng.randint(lo, hi),
                    dimension: dim,
                });
            }
        }
    }
    if e.short == "ender_crystal" {
        events.push(EntityEvent::Explode {
            position: pos, power: 6.0, dimension: dim, griefing: false,
            source,
        });
    }
    e.dead = true;
    events.push(EntityEvent::MobDied {
        id: e.runtime_id, kind: e.kind.clone(), position: pos,
        dimension: dim, cause: cause.to_string(),
    });
    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
    events
}

fn enderman_teleport(e: &mut Mob, world: &dyn BlockAccess,
                     ctx: &TickContext,
                     events: &mut Vec<EntityEvent>) -> bool {
    if ctx.tick < e.teleport_cooldown {
        return false;
    }
    e.teleport_cooldown = ctx.tick + 20;
    for _ in 0..16 {
        let x = e.position[0] + e.rng.uniform(-32.0, 32.0);
        let z = e.position[2] + e.rng.uniform(-32.0, 32.0);
        if let Some(gy) = find_ground(world, x.floor() as i32,
                                      z.floor() as i32, e.dimension, None) {
            if mob_walkable(world, e.dimension, &e.short,
                            e.height().ceil() as i32, false,
                            x.floor() as i32, gy, z.floor() as i32) {
                e.position = [x, gy as f64, z];
                e.velocity = [0.0; 3];
                e.path = None;
                events.push(EntityEvent::Sound {
                    name: "mob.endermen.portal".into(),
                    position: e.position, volume: 1.0, pitch: 1.0,
                    dimension: e.dimension,
                });
                events.push(EntityEvent::MobMoved {
                    id: e.runtime_id, position: e.position, yaw: e.yaw,
                    head_yaw: e.head_yaw, pitch: e.pitch,
                    on_ground: e.on_ground,
                });
                return true;
            }
        }
    }
    false
}

fn shulker_teleport(e: &mut Mob, world: &dyn BlockAccess,
                    events: &mut Vec<EntityEvent>) -> bool {
    for _ in 0..16 {
        let x = e.home[0] as i32 + e.rng.randint(-8, 8);
        let y = e.home[1] as i32 + e.rng.randint(-4, 4);
        let z = e.home[2] as i32 + e.rng.randint(-8, 8);
        if world.is_solid(x, y - 1, z, e.dimension)
            && !world.is_solid(x, y, z, e.dimension)
        {
            e.position = [x as f64 + 0.5, y as f64, z as f64 + 0.5];
            e.home = e.position;
            events.push(EntityEvent::MobMoved {
                id: e.runtime_id, position: e.position, yaw: e.yaw,
                head_yaw: e.head_yaw, pitch: e.pitch,
                on_ground: e.on_ground,
            });
            return true;
        }
    }
    false
}

/// Explosion (Python `explode`): vanilla-ish damage falloff +
/// knockback, block destruction respecting mobGriefing
/// (bedrock/obsidian/portals/water survive). Mob damage is applied
/// directly; player damage and block writes are events.
#[allow(clippy::too_many_arguments)]
pub fn explode(entities: &mut [Mob], players: &[PlayerView],
               world: &dyn BlockAccess, pos: DVec3, power: f64,
               dimension: i32, griefing: bool,
               source: Option<TargetRef>, ctx: &TickContext,
               rng: &mut Rng) -> Vec<EntityEvent> {
    let mut events = vec![
        EntityEvent::Sound { name: "random.explode".into(), position: pos,
                             volume: 4.0, pitch: 0.9, dimension },
        EntityEvent::Particle { name: "minecraft:explosion_particle".into(),
                                position: pos, dimension },
    ];
    let radius = power * 2.0;
    let dmg_for = |dist: f64| {
        let impact = 1.0 - dist / radius;
        let mut dmg = ((impact * impact + impact) / 2.0) * 7.0 * radius + 1.0;
        if ctx.difficulty == 1 {
            dmg = dmg / 2.0 + 1.0;
        } else if ctx.difficulty == 3 {
            dmg *= 1.5;
        }
        (impact, dmg)
    };
    for p in players {
        if p.dimension != dimension || p.dead || !p.spawned {
            continue;
        }
        let d = dist(p.position, pos);
        if d < radius {
            let (impact, dmg) = dmg_for(d);
            events.push(EntityEvent::PlayerDamage {
                player_id: p.runtime_id, amount: dmg,
                cause: "explosion".into(), knockback_from: Some(pos),
                knockback_strength: impact * 0.8,
            });
        }
    }
    for e in entities.iter_mut() {
        if e.dimension != dimension || e.dead
            || e.short == "xp_orb" || e.short == "ender_crystal"
        {
            continue;
        }
        let d = dist(e.position, pos);
        if d < radius {
            let (impact, dmg) = dmg_for(d);
            let dx = e.position[0] - pos[0];
            let dz = e.position[2] - pos[2];
            let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
            let (_, ev) = damage_mob(
                e, dmg, source, "explosion",
                Some((dx / norm * impact * 0.8, dz / norm * impact * 0.8)),
                ctx, Some(world));
            events.extend(ev);
        }
    }
    if griefing && ctx.mob_griefing {
        let r = power.ceil() as i32;
        let (cx, cy, cz) = (pos[0].floor() as i32, pos[1].floor() as i32,
                            pos[2].floor() as i32);
        for bx in cx - r..=cx + r {
            for by in cy - r..=cy + r {
                for bz in cz - r..=cz + r {
                    let d = dist([bx as f64 + 0.5, by as f64 + 0.5,
                                  bz as f64 + 0.5], pos);
                    if d > power * rng.uniform(0.7, 1.3) {
                        continue;
                    }
                    let name = world.block_name(bx, by, bz, dimension);
                    if matches!(&*name, "minecraft:air" | "minecraft:bedrock"
                                | "minecraft:obsidian" | "minecraft:end_portal"
                                | "minecraft:end_portal_frame"
                                | "minecraft:portal" | "minecraft:water"
                                | "minecraft:flowing_water") {
                        continue;
                    }
                    events.push(EntityEvent::SetBlock {
                        x: bx, y: by, z: bz,
                        name: "minecraft:air".into(), dimension,
                    });
                    if ctx.do_tile_drops && rng.chance(0.3) {
                        events.push(EntityEvent::SpawnItem {
                            name: name.into_owned(), count: 1,
                            position: [bx as f64 + 0.5, by as f64 + 0.5,
                                       bz as f64 + 0.5],
                            velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
                            dimension,
                        });
                    }
                }
            }
        }
    }
    events
}

/// Player melee attack on a mob (Python `player_attack_mob`).
pub fn player_attack_mob(e: &mut Mob, player: &PlayerView,
                         ctx: &TickContext,
                         world: Option<&dyn BlockAccess>)
    -> (bool, Vec<EntityEvent>)
{
    if e.dead || e.dimension != player.dimension
        || dist(player.position, e.position) > 7.0
    {
        return (false, Vec::new());
    }
    let mut dmg = player.held_item.as_deref()
        .and_then(weapon_damage).unwrap_or(1.0);
    let mut events = Vec::new();
    if player.velocity[1] < -0.1 && !player.on_ground && !player.sprinting {
        dmg *= 1.5;
        events.push(EntityEvent::Particle {
            name: "minecraft:critical_hit_emitter".into(),
            position: e.position, dimension: e.dimension,
        });
    }
    dmg += 3.0 * player.strength as f64 - 4.0 * player.weakness as f64;
    dmg = dmg.max(0.5);
    let dx = e.position[0] - player.position[0];
    let dz = e.position[2] - player.position[2];
    let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
    let kb = if player.sprinting { 0.7 } else { 0.4 };
    events.push(EntityEvent::ActorEvent {
        id: player.runtime_id, event: 0, data: 0,
    }); // swing (animate packet server-side)
    let (dealt, ev) = damage_mob(
        e, dmg, Some(TargetRef::Player(player.runtime_id)), "melee",
        Some((dx / norm * kb, dz / norm * kb)), ctx, world);
    events.extend(ev);
    if dealt > 0.0
        && player.held_item.as_deref().and_then(weapon_damage).is_some()
    {
        events.push(EntityEvent::DamageHeld { player_id: player.runtime_id });
    }
    (dealt > 0.0, events)
}

/// Right-click a mob (Python `interact_mob`): feed/breed, shear, milk,
/// barter, ignite creeper, villager message.
pub fn interact_mob(e: &mut Mob, player: &PlayerView, ctx: &TickContext)
    -> (bool, Vec<EntityEvent>)
{
    let mut events = Vec::new();
    if e.dead || e.dimension != player.dimension
        || dist(player.position, e.position) > 7.0
    {
        return (false, events);
    }
    let held = player.held_item.as_deref();
    let pos = e.position;
    if e.short == "sheep" && held == Some("minecraft:shears")
        && !e.sheared && !e.baby
    {
        e.sheared = true;
        let wool = format!("minecraft:{}_wool",
                           SHEEP_COLORS[e.color.rem_euclid(16) as usize]);
        for _ in 0..e.rng.randint(1, 3) {
            events.push(EntityEvent::SpawnItem {
                name: wool.clone(), count: 1, position: pos,
                velocity: [e.rng.uniform(-0.1, 0.1), 0.2,
                           e.rng.uniform(-0.1, 0.1)],
                pickup_delay: 10, dimension: e.dimension,
            });
        }
        events.push(EntityEvent::DamageHeld { player_id: player.runtime_id });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    if e.short == "cow" && held == Some("minecraft:bucket") && !e.baby {
        // Server swaps bucket -> milk_bucket in inventory.
        events.push(EntityEvent::Message {
            player_id: player.runtime_id, text: "milk".into(),
        });
        return (true, events);
    }
    if e.short == "creeper" && held == Some("minecraft:flint_and_steel") {
        e.fuse = e.fuse.max(1);
        e.goal = Goal::Fuse;
        events.push(EntityEvent::DamageHeld { player_id: player.runtime_id });
        return (true, events);
    }
    if e.short == "piglin" && held == Some("minecraft:gold_ingot") && !e.baby {
        events.push(EntityEvent::ConsumeHeld { player_id: player.runtime_id });
        e.admire_until = ctx.tick + 120;
        e.angry = false;
        e.target = None;
        e.barter_loot = Some(e.rng.choice(&[
            "minecraft:ender_pearl", "minecraft:obsidian",
            "minecraft:fire_charge", "minecraft:leather",
            "minecraft:soul_sand", "minecraft:gravel",
            "minecraft:blackstone", "minecraft:crying_obsidian",
            "minecraft:iron_nugget", "minecraft:quartz",
        ]).to_string());
        return (true, events);
    }
    if e.short == "villager" {
        events.push(EntityEvent::Message {
            player_id: player.runtime_id,
            text: "Villager: trading UI is not implemented yet \
                   (villager wanders/flees/opens doors)".into(),
        });
        if let Some(s) = sound_event(e, "haggle", 1.0, None) {
            events.push(s);
        }
        return (true, events);
    }
    if let (Some(d), Some(name)) = (e.def(), held) {
        if d.food.contains(&name) {
            if e.baby {
                e.growth += 2400;
                events.push(EntityEvent::ConsumeHeld {
                    player_id: player.runtime_id,
                });
                events.push(EntityEvent::ActorEvent {
                    id: e.runtime_id, event: 60, data: 0,
                });
                return (true, events);
            }
            if ctx.tick >= e.breed_cooldown && ctx.tick >= e.love_until {
                e.love_until = ctx.tick + 600;
                e.in_love = true;
                events.push(EntityEvent::ConsumeHeld {
                    player_id: player.runtime_id,
                });
                events.push(EntityEvent::ActorEvent {
                    id: e.runtime_id, event: 21, data: 0,
                });
                events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
                return (true, events);
            }
            return (false, events);
        }
    }
    (false, events)
}

// ---------------------------------------------------------------------------
// AI brain (Python `_mob_ai` + helpers)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct Desired {
    pub dx: f64,
    pub dz: f64,
    /// Blocks/second.
    pub speed: f64,
    pub vy: Option<f64>,
}
impl Desired {
    fn stop() -> Self {
        Desired::default()
    }
}

/// Steer toward goal using cached A* path (budgeted repath via
/// `path_token`) or direct steering with line of sight
/// (Python `_move_toward`).
fn move_toward(e: &mut Mob, world: &dyn BlockAccess, goal: DVec3,
               speed_mult: f64, ctx: &TickContext) -> Desired {
    let mut speed = e.def().map(|d| d.speed).unwrap_or(2.0) * speed_mult;
    if e.baby && e.short == "zombie" {
        speed *= 1.5;
    }
    let pos = e.position;
    let d = dist_xz(goal, pos);
    if d < 0.4 {
        return Desired::stop();
    }
    let now = ctx.tick;
    let mut waypoint = goal;
    let has_los = if d < 12.0 {
        let goal_key = (goal[0].round() as i64, goal[2].round() as i64);
        if now < e.los_until && e.los_goal == Some(goal_key) {
            e.los_result
        } else {
            let los = line_of_sight(
                world, e.dimension,
                [pos[0], pos[1] + 1.0, pos[2]],
                [goal[0], goal[1] + 1.0, goal[2]]);
            e.los_until = now + 4;
            e.los_result = los;
            e.los_goal = Some(goal_key);
            los
        }
    } else {
        false
    };
    if !has_los {
        if now >= e.repath_tick && e.path_token {
            e.path_token = false;
            e.repath_tick = now + e.rng.randint(10, 20) as u64;
            let can_doors = e.short == "villager"
                || (e.short == "zombie" && ctx.difficulty == 3);
            e.path = find_path(world, e.dimension, &e.short,
                               e.height().ceil() as i32, can_doors,
                               e.position, goal);
            e.path_index = 0;
        }
        if let Some(path) = &e.path {
            while e.path_index < path.len() {
                let wp = path[e.path_index];
                if dist_xz(wp, pos) < 0.6 && (wp[1] - pos[1]).abs() < 1.6 {
                    e.path_index += 1;
                } else {
                    break;
                }
            }
            if e.path_index < path.len() {
                waypoint = path[e.path_index];
            }
        }
    }
    let dx = waypoint[0] - pos[0];
    let dz = waypoint[2] - pos[2];
    let norm = (dx * dx + dz * dz).sqrt();
    if norm < 0.05 {
        return Desired::stop();
    }
    Desired { dx: dx / norm, dz: dz / norm, speed, vy: None }
}

fn wander(e: &mut Mob, world: &dyn BlockAccess, speed_mult: f64,
          ctx: &TickContext) -> Desired {
    let now = ctx.tick;
    let pos = e.position;
    if e.wander_target.is_none() || now >= e.idle_until {
        if e.rng.chance(0.4) {
            e.idle_until = now + e.rng.randint(40, 160) as u64;
            e.wander_target = None;
            return Desired::stop();
        }
        let angle = e.rng.uniform(0.0, std::f64::consts::TAU);
        let d = e.rng.uniform(4.0, 12.0);
        e.wander_target = Some([pos[0] + angle.cos() * d, pos[1],
                                pos[2] + angle.sin() * d]);
        e.idle_until = now + e.rng.randint(100, 300) as u64;
        e.path = None;
        e.repath_tick = 0;
    }
    let target = e.wander_target.unwrap();
    if dist_xz(target, pos) < 1.0 {
        e.wander_target = None;
        e.idle_until = now + e.rng.randint(20, 100) as u64;
        return Desired::stop();
    }
    move_toward(e, world, target, speed_mult, ctx)
}

fn swim_wander(e: &mut Mob, world: &dyn BlockAccess, ctx: &TickContext,
               events: &mut Vec<EntityEvent>) -> Desired {
    let now = ctx.tick;
    let pos = e.position;
    if !in_water(e, world) {
        // flop on land, suffocate after a while (fish/squid)
        e.air_ticks += 1;
        if e.air_ticks > 300 && now % 20 == 0 {
            let (_, ev) = damage_mob(e, 1.0, None, "suffocation", None,
                                     ctx, Some(world));
            events.extend(ev);
        }
        if e.on_ground && e.rng.chance(0.1) {
            e.velocity = [e.rng.uniform(-0.2, 0.2), 0.35,
                          e.rng.uniform(-0.2, 0.2)];
        }
        return Desired::stop();
    }
    e.air_ticks = 0;
    if e.wander_target.is_none() || now >= e.idle_until {
        let angle = e.rng.uniform(0.0, std::f64::consts::TAU);
        let d = e.rng.uniform(4.0, 10.0);
        e.wander_target = Some([
            pos[0] + angle.cos() * d,
            pos[1] + e.rng.uniform(-2.0, 2.0),
            pos[2] + angle.sin() * d,
        ]);
        e.idle_until = now + e.rng.randint(60, 200) as u64;
    }
    let target = e.wander_target.unwrap();
    let dx = target[0] - pos[0];
    let dz = target[2] - pos[2];
    let dy = target[1] - pos[1];
    let norm = (dx * dx + dz * dz).sqrt();
    if norm < 0.5 {
        e.wander_target = None;
        return Desired { vy: Some(0.0), ..Desired::stop() };
    }
    Desired {
        dx: dx / norm, dz: dz / norm,
        speed: e.def().map(|d| d.speed).unwrap_or(1.6),
        vy: Some((dy * 0.05).clamp(-0.08, 0.08)),
    }
}

/// Fire a projectile at a target (Python `_mob_shoot`): eye height,
/// slight lead on moving players, spread + arc.
#[allow(clippy::too_many_arguments)]
fn mob_shoot(e: &mut Mob, target: &TargetInfo,
             target_velocity: DVec3, kind: &str, speed: f64,
             damage: f64, spread: f64, arc: f64,
             effect: Option<(String, i32, i64)>,
             events: &mut Vec<EntityEvent>) {
    let eye = [e.position[0],
               e.position[1]
                   + e.def().map(|d| d.height).unwrap_or(1.8) * 0.85,
               e.position[2]];
    let mut aim = [target.position[0], target.position[1] + 1.2,
                   target.position[2]];
    if target.is_player {
        aim[0] += target_velocity[0] * 6.0;
        aim[2] += target_velocity[2] * 6.0;
    }
    let d = [aim[0] - eye[0], aim[1] - eye[1], aim[2] - eye[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let vel = [
        d[0] / dist * speed + e.rng.uniform(-spread, spread),
        d[1] / dist * speed + arc * dist + e.rng.uniform(-spread, spread),
        d[2] / dist * speed + e.rng.uniform(-spread, spread),
    ];
    events.push(EntityEvent::SpawnProjectile {
        kind: kind.to_string(), position: eye, velocity: vel, damage,
        thrower: Some(TargetRef::Mob(e.runtime_id)),
        dimension: e.dimension, effect,
    });
}

fn away_from(pos: DVec3, threat: DVec3) -> DVec3 {
    [pos[0] * 2.0 - threat[0], pos[1], pos[2] * 2.0 - threat[2]]
}

/// Goal AI. Priorities (Python): environmental (burn/wet) >
/// panic/flee > love/breed > tempt > combat target > wander/look-at.
#[allow(clippy::too_many_arguments)]
fn mob_ai(e: &mut Mob, world: &dyn BlockAccess, players: &[PlayerView],
          snapshots: &[MobSnapshot], grid: &SpatialGrid,
          ctx: &TickContext, events: &mut Vec<EntityEvent>) -> Desired {
    let d = match e.def() {
        Some(d) => d,
        None => return Desired::stop(),
    };
    let now = ctx.tick;
    let pos = e.position;
    // barter payout
    if e.admire_until != 0 && now >= e.admire_until {
        e.admire_until = 0;
        if let Some(loot) = e.barter_loot.take() {
            let count = if loot.ends_with("iron_nugget") {
                e.rng.randint(1, 4)
            } else {
                1
            };
            events.push(EntityEvent::SpawnItem {
                name: loot, count, position: pos, velocity: [0.0, 0.2, 0.0],
                pickup_delay: 10, dimension: e.dimension,
            });
        }
    }
    // growth / love expiry
    if e.baby {
        e.growth += 1;
        if e.growth >= 24000 {
            e.baby = false;
            e.scale = if e.short == "slime" {
                e.size as f64 * 0.51
            } else {
                1.0
            };
            events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        }
    }
    if e.in_love && now >= e.love_until {
        e.in_love = false;
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
    }
    // chicken egg laying (5-10 min)
    if e.short == "chicken" && !e.baby {
        e.egg_timer -= 1;
        if e.egg_timer <= 0 {
            e.egg_timer = e.rng.randint(6000, 12000) as i64;
            events.push(EntityEvent::SpawnItem {
                name: "minecraft:egg".into(), count: 1, position: pos,
                velocity: [0.0, 0.1, 0.0], pickup_delay: 10,
                dimension: e.dimension,
            });
            if let Some(s) = sound_event(e, "plop", 1.0, None) {
                events.push(s);
            }
        }
    }
    // sheep grazing regrows wool
    if e.short == "sheep" && e.sheared && e.on_ground
        && now % 40 == (e.runtime_id.rem_euclid(40)) as u64
        && e.rng.chance(0.25)
    {
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32 - 1,
                            pos[2].floor() as i32);
        if &*world.block_name(bx, by, bz, e.dimension)
            == "minecraft:grass_block"
        {
            events.push(EntityEvent::SetBlock {
                x: bx, y: by, z: bz, name: "minecraft:dirt".into(),
                dimension: e.dimension,
            });
            e.sheared = false;
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 10, data: 0,
            });
            events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        }
    }
    // daylight burning (zombie/skeleton)
    if d.burns && ctx.is_day() && sky_exposed(e, world)
        && !in_water(e, world) && ctx.weather == Weather::Clear
        && e.rng.chance(0.5)
    {
        e.fire_ticks = e.fire_ticks.max(160);
    }
    // enderman wet / blaze water damage
    if (e.short == "enderman" || e.short == "blaze") && in_water(e, world) {
        if now % 10 == 0 {
            let (_, ev) = damage_mob(e, 1.0, None, "water", None, ctx,
                                     Some(world));
            events.extend(ev);
            if e.dead {
                return Desired::stop();
            }
        }
        if e.short == "enderman" {
            enderman_teleport(e, world, ctx, events);
        }
    }
    // panic / flee
    if now < e.panic_until {
        e.goal = Goal::Panic;
        if let Some(threat) = resolve_target(e.last_hurt_by, players,
                                             snapshots) {
            let away = away_from(pos, threat.position);
            return move_toward(e, world, away, 1.6, ctx);
        }
        return wander(e, world, 1.6, ctx);
    }
    // villager flees hostiles
    if e.short == "villager" {
        for i in grid.query(e.dimension, pos, 12.0) {
            let s = &snapshots[i];
            if s.category == Some(Category::Hostile) && !s.dead
                && dist(s.position, pos) < 12.0
            {
                e.goal = Goal::Flee;
                let away = away_from(pos, s.position);
                return move_toward(e, world, away, 1.7, ctx);
            }
        }
    }
    // rabbit flees nearby players
    if e.short == "rabbit" {
        if let Some(near) = nearest_player(e, world, players, 6.0, false) {
            let away = away_from(pos, near.position);
            e.goal = Goal::Flee;
            return move_toward(e, world, away, 1.8, ctx);
        }
    }
    // hoglin flees warped fungus
    if e.short == "hoglin" && now % 20 == (e.runtime_id.rem_euclid(20)) as u64 {
        for dx in -4..=4 {
            for dz in -4..=4 {
                if &*world.block_name(pos[0].floor() as i32 + dx,
                                      pos[1].floor() as i32,
                                      pos[2].floor() as i32 + dz,
                                      e.dimension)
                    == "minecraft:warped_fungus"
                {
                    let away = [pos[0] - dx as f64 * 3.0, pos[1],
                                pos[2] - dz as f64 * 3.0];
                    e.goal = Goal::Flee;
                    return move_toward(e, world, away, 1.4, ctx);
                }
            }
        }
    }
    // love: seek partner, breed
    if e.in_love {
        e.goal = Goal::Love;
        let partner = grid.query(e.dimension, pos, 10.0).into_iter()
            .map(|i| &snapshots[i])
            .find(|s| s.runtime_id != e.runtime_id && s.short == e.short
                      && s.in_love && !s.baby && !s.dead
                      && dist(s.position, pos) < 10.0)
            .cloned();
        if let Some(partner) = partner {
            if dist(partner.position, pos) < 1.6 {
                if e.runtime_id < partner.runtime_id && now % 50 == 0 {
                    events.push(EntityEvent::SpawnMob {
                        kind: e.kind.clone(), position: pos,
                        dimension: e.dimension, baby: true, size: None,
                        persistent: true, natural: false,
                        velocity: [0.0; 3],
                        color: if e.short == "sheep" {
                            Some(e.color)
                        } else {
                            None
                        },
                    });
                    events.push(EntityEvent::SpawnXp {
                        position: pos, total: e.rng.randint(1, 7),
                        dimension: e.dimension,
                    });
                    e.in_love = false;
                    e.love_until = 0;
                    e.breed_cooldown = now + 6000;
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 21, data: 0,
                    });
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id,
                    });
                    events.push(EntityEvent::BreedComplete {
                        parent_a: e.runtime_id,
                        parent_b: partner.runtime_id,
                    });
                }
                return Desired::stop();
            }
            return move_toward(e, world, partner.position, 1.2, ctx);
        }
    }
    // tempt: follow player holding food
    if !d.food.is_empty() {
        for p in players {
            if p.dimension != e.dimension || p.dead || !p.spawned {
                continue;
            }
            if let Some(held) = &p.held_item {
                if d.food.contains(&held.as_str())
                    && dist(p.position, pos) < 10.0
                {
                    e.goal = Goal::Tempt;
                    e.look_target = Some(TargetRef::Player(p.runtime_id));
                    if dist(p.position, pos) > 2.2 {
                        return move_toward(e, world, p.position, 1.25, ctx);
                    }
                    return Desired::stop();
                }
            }
        }
    }
    // ---- target acquisition ----
    let behavior = d.behavior;
    if !valid_target(e, e.target, players, snapshots)
        || resolve_target(e.target, players, snapshots)
            .map(|t| dist(t.position, pos) > d.follow * 2.0)
            .unwrap_or(false)
    {
        e.target = None;
        e.angry = false;
    }
    if matches!(behavior, Behavior::Melee | Behavior::Ranged
                | Behavior::Spider | Behavior::Creeper | Behavior::Witch
                | Behavior::Blaze | Behavior::Ghast | Behavior::Shulker
                | Behavior::Slime)
        || e.short == "hoglin"
    {
        if e.target.is_none() && ctx.difficulty > 0 {
            // spider is neutral in daylight
            let daylight_neutral = e.short == "spider" && ctx.is_day()
                && sky_exposed(e, world);
            if !daylight_neutral {
                if let Some(p) = nearest_player(e, world, players,
                                                d.follow, true) {
                    e.target = Some(TargetRef::Player(p.runtime_id));
                }
            }
        }
        if e.target.is_none() && e.short == "zombie" {
            // zombies hunt villagers
            for i in grid.query(e.dimension, pos, 24.0) {
                let s = &snapshots[i];
                if s.short == "villager" && !s.dead
                    && dist(s.position, pos) < 24.0
                {
                    e.target = Some(TargetRef::Mob(s.runtime_id));
                    break;
                }
            }
        }
    } else if e.short == "enderman" && e.target.is_none() {
        // stare aggro: player looking at enderman head
        for p in players {
            if p.dimension != e.dimension || p.dead || !p.spawned
                || !(p.gamemode == 0 || p.gamemode == 2)
                || dist(p.position, pos) > 64.0
            {
                continue;
            }
            if p.armor[0].as_deref() == Some("minecraft:carved_pumpkin") {
                continue;
            }
            let look = p.look_vector();
            let head = [pos[0] - p.position[0],
                        pos[1] + 2.6 - (p.position[1] + EYE_HEIGHT),
                        pos[2] - p.position[2]];
            let norm = (head[0].powi(2) + head[1].powi(2)
                        + head[2].powi(2)).sqrt().max(1e-9);
            let dot = (look[0] * head[0] + look[1] * head[1]
                       + look[2] * head[2]) / norm;
            if dot > 0.995 && line_of_sight(
                world, e.dimension,
                [p.position[0], p.position[1] + EYE_HEIGHT, p.position[2]],
                [pos[0], pos[1] + 2.6, pos[2]])
            {
                e.target = Some(TargetRef::Player(p.runtime_id));
                e.angry = true;
                if let Some(s) = sound_event(e, "stare", 2.0, None) {
                    events.push(s);
                }
                break;
            }
        }
    } else if e.short == "piglin" && e.target.is_none() && !e.baby
        && now >= e.admire_until
    {
        if let Some(p) = nearest_player(e, world, players, 16.0, true) {
            let gold = p.armor.iter().flatten()
                .any(|piece| piece.starts_with("minecraft:golden_"));
            if !gold {
                e.target = Some(TargetRef::Player(p.runtime_id));
                e.angry = true;
            }
        }
    }
    // ---- combat behaviours ----
    if let Some(target) = resolve_target(e.target, players, snapshots) {
        if ctx.difficulty > 0 {
            let ignited = e.goal == Goal::Fuse;
            e.goal = Goal::Combat;
            let tdist = dist(target.position, pos);
            e.look_target = Some(target.target_ref);
            let diff_idx = (ctx.difficulty.clamp(1, 3) - 1) as usize;
            let mut melee_dmg = d.dmg[diff_idx];
            if e.short == "slime" {
                melee_dmg = [0.0, 2.0, 3.0][diff_idx]
                    * (e.size / 2).max(1) as f64;
                if e.size == 1 {
                    melee_dmg = 0.0;
                }
            }
            let reach = 1.6 + d.width / 2.0;
            let target_vel = match target.target_ref {
                TargetRef::Player(id) => players.iter()
                    .find(|p| p.runtime_id == id)
                    .map(|p| p.velocity).unwrap_or([0.0; 3]),
                TargetRef::Mob(_) => [0.0; 3],
            };
            if behavior == Behavior::Creeper || ignited {
                if tdist < 3.0 || ignited {
                    if e.fuse == 0 {
                        if let Some(s) = sound_event(e, "fuse", 1.0, None) {
                            events.push(s);
                        }
                        events.push(EntityEvent::ActorEvent {
                            id: e.runtime_id, event: 32, data: 0,
                        }); // creeper prime
                    }
                    e.fuse += 1;
                    if e.fuse % 5 == 0 {
                        events.push(EntityEvent::MobMetadataDirty {
                            id: e.runtime_id,
                        });
                    }
                    if e.fuse >= 30 {
                        // 1.5s fuse; removed without drops, then explode
                        e.dead = true;
                        events.push(EntityEvent::RemoveMob {
                            id: e.runtime_id,
                        });
                        events.push(EntityEvent::Explode {
                            position: pos, power: 3.0,
                            dimension: e.dimension, griefing: true,
                            source: Some(TargetRef::Mob(e.runtime_id)),
                        });
                        return Desired::stop();
                    }
                    if tdist > 7.0 && !ignited {
                        e.fuse = (e.fuse - 2).max(0);
                    }
                    return Desired::stop();
                }
                e.fuse = (e.fuse - 1).max(0);
                return move_toward(e, world, target.position, 1.0, ctx);
            }
            if behavior == Behavior::Ranged {
                // skeleton
                if now % 40 == 0 {
                    e.strafe_dir = *e.rng.choice(&[-1, 1]);
                }
                if tdist < 15.0 && e.shoot_cooldown <= 0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    e.shoot_cooldown = 40; // every 2s
                    let arrow_dmg = [2.0, 3.0, 4.0][diff_idx];
                    mob_shoot(e, &target, target_vel, "minecraft:arrow",
                              1.6, arrow_dmg, 0.03, 0.012, None, events);
                    if let Some(s) = sound_event(e, "shoot", 1.0, None) {
                        events.push(s);
                    }
                }
                if tdist < 7.0 {
                    let away = away_from(pos, target.position);
                    return move_toward(e, world, away, 1.0, ctx);
                }
                if tdist > 14.0 {
                    return move_toward(e, world, target.position, 1.0, ctx);
                }
                let dx = target.position[0] - pos[0];
                let dz = target.position[2] - pos[2];
                let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
                return Desired {
                    dx: -dz / norm * e.strafe_dir as f64,
                    dz: dx / norm * e.strafe_dir as f64,
                    speed: d.speed * 0.6, vy: None,
                };
            }
            if behavior == Behavior::Witch {
                if e.health < e.max_health * 0.5 && e.rng.chance(0.01) {
                    e.health = (e.health + 6.0).min(e.max_health);
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 29, data: 0,
                    }); // drink potion
                }
                if tdist < 12.0 && e.shoot_cooldown <= 0 {
                    e.shoot_cooldown = 60;
                    let effect = if target.is_player
                        && target.health.unwrap_or(0.0) > 14.0
                    {
                        ("poison".to_string(), 0, 400)
                    } else if tdist > 8.0 {
                        ("slowness".to_string(), 0, 300)
                    } else if e.rng.chance(0.5) {
                        ("weakness".to_string(), 0, 600)
                    } else {
                        ("instant_damage".to_string(), 0, 1)
                    };
                    mob_shoot(e, &target, target_vel,
                              "minecraft:splash_potion", 0.9, 0.0, 0.02,
                              0.03, Some(effect), events);
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 30, data: 0,
                    }); // throw potion
                }
                if tdist < 6.0 {
                    let away = away_from(pos, target.position);
                    return move_toward(e, world, away, 1.0, ctx);
                }
                if tdist > 11.0 {
                    return move_toward(e, world, target.position, 1.0, ctx);
                }
                return Desired::stop();
            }
            if behavior == Behavior::Blaze {
                if tdist < 24.0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    if e.burst > 0 && e.shoot_cooldown <= 0 {
                        e.burst -= 1;
                        e.shoot_cooldown = 6;
                        mob_shoot(e, &target, target_vel,
                                  "minecraft:small_fireball", 1.2, 5.0,
                                  0.02, 0.0, None, events);
                    } else if e.burst == 0 && e.shoot_cooldown <= 0 {
                        e.burst = 3; // 3-fireball burst
                        e.shoot_cooldown = 100;
                    }
                }
                let hover = target.position[1] + 3.0;
                let mut mv = if tdist > 10.0 {
                    move_toward(e, world, target.position, 1.0, ctx)
                } else if tdist < 5.0 {
                    let away = away_from(pos, target.position);
                    move_toward(e, world, away, 1.0, ctx)
                } else {
                    Desired::stop()
                };
                mv.vy = Some(((hover - pos[1]) * 0.05).clamp(-0.15, 0.15));
                return mv;
            }
            if behavior == Behavior::Ghast {
                if tdist < 64.0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    if e.shoot_cooldown <= 0 {
                        e.charge += 1;
                        if e.charge == 1 {
                            if let Some(s) = sound_event(e, "charge", 3.0,
                                                         None) {
                                events.push(s);
                            }
                        }
                        if e.charge >= 20 {
                            e.charge = 0;
                            e.shoot_cooldown = 60;
                            mob_shoot(e, &target, target_vel,
                                      "minecraft:fireball", 1.0, 0.0,
                                      0.01, 0.0, None, events);
                            if let Some(s) = sound_event(e, "fireball",
                                                         3.0, None) {
                                events.push(s);
                            }
                        }
                    } else {
                        e.charge = 0;
                    }
                }
                let hover = target.position[1] + 12.0;
                let mut mv = if tdist > 30.0 {
                    move_toward(e, world, target.position, 1.0, ctx)
                } else if tdist < 12.0 {
                    let away = away_from(pos, target.position);
                    move_toward(e, world, away, 1.0, ctx)
                } else {
                    wander(e, world, 0.7, ctx)
                };
                mv.vy = Some(((hover - pos[1]) * 0.03).clamp(-0.1, 0.1));
                return mv;
            }
            if behavior == Behavior::Shulker {
                if tdist < 16.0 && e.shoot_cooldown <= 0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    e.shoot_cooldown = e.rng.randint(40, 60) as i64;
                    mob_shoot(e, &target, target_vel,
                              "minecraft:shulker_bullet", 0.5, 4.0, 0.0,
                              0.0, None, events);
                    if let Some(s) = sound_event(e, "shoot", 1.0, None) {
                        events.push(s);
                    }
                }
                return Desired::stop();
            }
            if e.short == "piglin" && e.variant == 1 {
                if tdist < 15.0 && e.shoot_cooldown <= 0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    e.shoot_cooldown = 60;
                    mob_shoot(e, &target, target_vel, "minecraft:arrow",
                              1.6, 3.0, 0.03, 0.012, None, events);
                }
                if tdist > 12.0 {
                    return move_toward(e, world, target.position, 1.0, ctx);
                }
                if tdist < 6.0 {
                    let away = away_from(pos, target.position);
                    return move_toward(e, world, away, 1.0, ctx);
                }
                return Desired::stop();
            }
            // melee family (zombie/spider/enderman/slime/hoglin/
            // piglin/silverfish/endermite)
            if e.short == "enderman" && tdist > 20.0 && e.rng.chance(0.02) {
                enderman_teleport(e, world, ctx, events);
            }
            if tdist <= reach
                && (target.position[1] - pos[1]).abs() < 2.0
            {
                if e.attack_cooldown <= 0 && melee_dmg > 0.0 {
                    e.attack_cooldown = 20;
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 4, data: 0,
                    }); // arm swing
                    match target.target_ref {
                        TargetRef::Player(pid) => {
                            events.push(EntityEvent::PlayerDamage {
                                player_id: pid, amount: melee_dmg,
                                cause: e.short.clone(),
                                knockback_from: Some(pos),
                                knockback_strength:
                                    if e.short == "hoglin" { 0.9 } else { 0.4 },
                            });
                        }
                        TargetRef::Mob(mid) => {
                            events.push(EntityEvent::MobDamage {
                                target_id: mid, amount: melee_dmg,
                                source: Some(TargetRef::Mob(e.runtime_id)),
                                cause: e.short.clone(), knockback: None,
                            });
                        }
                    }
                }
                return Desired::stop();
            }
            if e.short == "spider" && tdist > 2.0 && tdist < 5.0
                && e.on_ground && e.rng.chance(0.05)
            {
                let dx = target.position[0] - pos[0];
                let dz = target.position[2] - pos[2];
                let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
                e.velocity = [dx / norm * 0.5, 0.4, dz / norm * 0.5];
            }
            return move_toward(e, world, target.position, 1.0, ctx);
        }
    }
    // enderman idle block pickup/place (mobGriefing)
    if e.short == "enderman" && ctx.mob_griefing
        && now % 20 == (e.runtime_id.rem_euclid(20)) as u64
        && e.rng.chance(0.05)
    {
        let bx = pos[0].floor() as i32 + e.rng.randint(-1, 1);
        let bz = pos[2].floor() as i32 + e.rng.randint(-1, 1);
        let by = pos[1].floor() as i32;
        if e.held_block.is_none() {
            let name = world.block_name(bx, by, bz, e.dimension).into_owned();
            if matches!(name.as_str(), "minecraft:grass_block"
                        | "minecraft:dirt" | "minecraft:sand"
                        | "minecraft:gravel" | "minecraft:clay"
                        | "minecraft:tnt" | "minecraft:pumpkin"
                        | "minecraft:melon_block")
            {
                events.push(EntityEvent::SetBlock {
                    x: bx, y: by, z: bz, name: "minecraft:air".into(),
                    dimension: e.dimension,
                });
                e.held_block = Some(name);
            }
        } else if &*world.block_name(bx, by, bz, e.dimension)
            == "minecraft:air"
            && world.is_solid(bx, by - 1, bz, e.dimension)
        {
            events.push(EntityEvent::SetBlock {
                x: bx, y: by, z: bz,
                name: e.held_block.take().unwrap(),
                dimension: e.dimension,
            });
        }
    }
    // flyers wander in the air
    if d.flies {
        let mut mv = wander(e, world, 0.8, ctx);
        let base_y = if e.short == "ghast" { e.home[1] } else { pos[1] };
        let hover = base_y
            + (now as f64 * 0.02 + e.runtime_id as f64).sin() * 2.0;
        mv.vy = Some(((hover - pos[1]) * 0.03).clamp(-0.08, 0.08));
        return mv;
    }
    if behavior == Behavior::Shulker {
        return Desired::stop();
    }
    if behavior == Behavior::Swim {
        return swim_wander(e, world, ctx, events);
    }
    // look at nearby player while idle
    e.look_target = nearest_player(e, world, players, 8.0, false)
        .map(|p| TargetRef::Player(p.runtime_id));
    e.goal = Goal::Wander;
    wander(e, world, 0.55, ctx)
}

// ---------------------------------------------------------------------------
// Mob physics + tick (Python `_mob_physics`, `_tick_one_mob`,
// `_tick_summoned`, `_tick_dragon`, `_tick_one_summoned`)
// ---------------------------------------------------------------------------

fn mob_physics(e: &mut Mob, desired: Desired, world: &dyn BlockAccess,
               players: &[PlayerView], snapshots: &[MobSnapshot],
               ctx: &TickContext, events: &mut Vec<EntityEvent>) {
    let d = e.def();
    let width = e.width();
    let height = e.height();
    let start = e.position;
    let (mut vx, mut vy, mut vz) =
        (e.velocity[0], e.velocity[1], e.velocity[2]);
    let water = in_water(e, world);
    let flies = d.map(|d| d.flies).unwrap_or(false) || e.no_gravity;
    let swimmer = d.map(|d| d.behavior) == Some(Behavior::Swim);
    let mut want_vx = desired.dx * desired.speed / 20.0;
    let mut want_vz = desired.dz * desired.speed / 20.0;
    if water && !swimmer {
        want_vx *= 0.6;
        want_vz *= 0.6;
    }
    let blend = if flies || swimmer {
        0.25
    } else if e.on_ground {
        0.5
    } else {
        0.18
    };
    vx += (want_vx - vx) * blend;
    vz += (want_vz - vz) * blend;
    // hopping mobs move in hops
    if (e.short == "slime" || e.short == "rabbit") && e.on_ground
        && desired.speed > 0.0
    {
        e.hop_cooldown -= 1;
        if e.hop_cooldown <= 0 {
            e.hop_cooldown = if e.short == "slime" {
                e.rng.randint(10, 20) as i64
            } else {
                e.rng.randint(6, 14) as i64
            };
            vy = JUMP_VELOCITY;
            vx = want_vx * 2.2;
            vz = want_vz * 2.2;
        } else {
            vx *= 0.6;
            vz *= 0.6;
        }
    }
    if flies {
        vy += (desired.vy.unwrap_or(0.0) - vy) * 0.25;
    } else if swimmer && water {
        vy += (desired.vy.unwrap_or(0.0) - vy) * 0.25;
    } else if water {
        // land mobs float/swim up
        vy = (vy + 0.04).min(0.09) * 0.9;
    } else {
        vy = ((vy - GRAVITY) * (1.0 - DRAG)).max(TERMINAL_VELOCITY);
        if e.short == "chicken" && vy < -0.12 {
            vy = -0.12; // chicken flutter (no fall damage)
        }
    }
    if e.on_ground && vy < 0.0 {
        vy = 0.0;
    }
    let passable_doors = e.short == "villager";
    let mv = move_with_collision(world, e.dimension, start, [vx, vy, vz],
                                 height, width, true, 1.0, passable_doors);
    let was_ground = e.on_ground;
    let mut pos = mv.position;
    e.on_ground = mv.hit_down || (vy <= 0.0 && aabb_collides(
        world, e.dimension, pos[0], pos[1] - 0.05, pos[2], height, width,
        passable_doors));
    // fall damage
    if !e.on_ground && vy < 0.0 && !flies && !water {
        e.fall_distance += -vy;
    }
    if e.on_ground && !was_ground {
        if e.fall_distance > 3.5
            && !matches!(e.short.as_str(), "chicken" | "slime"
                         | "enderman" | "spider")
        {
            let dmg = (e.fall_distance - 3.0).floor();
            e.position = pos;
            e.velocity = [vx, vy, vz];
            let (_, ev) = damage_mob(e, dmg, None, "fall", None, ctx,
                                     Some(world));
            events.extend(ev);
            pos = e.position;
            vx = e.velocity[0];
            vy = e.velocity[1];
            vz = e.velocity[2];
            if e.dead {
                return;
            }
        }
        e.fall_distance = 0.0;
    }
    if e.on_ground {
        e.fall_distance = 0.0;
    }
    // blocked horizontally: jump / climb / door-break
    e.climbing = false;
    if (mv.hit_x || mv.hit_z) && desired.speed > 0.0 {
        if e.short == "spider" {
            // spider wall climb
            e.climbing = true;
            vy = 0.2;
            pos[1] += 0.2;
            e.on_ground = false;
        } else if e.on_ground && e.jump_cooldown <= 0 {
            vy = JUMP_VELOCITY;
            e.jump_cooldown = 10;
            e.on_ground = false;
        }
        // zombie door breaking (hard only, ~5-12s)
        if e.short == "zombie" && ctx.difficulty == 3 && ctx.mob_griefing {
            let bx = (pos[0] + desired.dx).floor() as i32;
            let bz = (pos[2] + desired.dz).floor() as i32;
            for by in [pos[1].floor() as i32, pos[1].floor() as i32 + 1] {
                if is_door_block(&world.block_name(bx, by, bz, e.dimension)) {
                    e.door_progress += 1;
                    if e.door_progress % 20 == 0 {
                        events.push(EntityEvent::Sound {
                            name: "mob.zombie.wood".into(), position: pos,
                            volume: 1.0, pitch: 1.0,
                            dimension: e.dimension,
                        });
                    }
                    if e.door_progress >= 240 {
                        e.door_progress = 0;
                        for dy in [0, 1] {
                            events.push(EntityEvent::SetBlock {
                                x: bx, y: pos[1].floor() as i32 + dy, z: bz,
                                name: "minecraft:air".into(),
                                dimension: e.dimension,
                            });
                        }
                    }
                    break;
                }
            }
        }
    }
    if mv.hit_x {
        vx = 0.0;
    }
    if mv.hit_z {
        vz = 0.0;
    }
    if mv.hit_up && vy > 0.0 {
        vy = 0.0;
    }
    e.position = pos;
    e.velocity = [vx, vy, vz];
    // facing
    if desired.speed > 0.1 && (desired.dx != 0.0 || desired.dz != 0.0) {
        e.yaw = (-desired.dx).atan2(desired.dz).to_degrees().rem_euclid(360.0);
        e.head_yaw = e.yaw;
    } else if let Some(t) = resolve_target(e.look_target, players,
                                           snapshots) {
        e.head_yaw = (-(t.position[0] - pos[0]))
            .atan2(t.position[2] - pos[2]).to_degrees().rem_euclid(360.0);
        e.yaw = e.head_yaw;
    }
    // stuck detection -> clear path
    if desired.speed > 0.0 && e.on_ground {
        if dist_xz(pos, start) < 0.005 {
            e.stuck_ticks += 1;
            if e.stuck_ticks > 30 {
                e.stuck_ticks = 0;
                e.path = None;
                e.repath_tick = 0;
                e.wander_target = None;
            }
        } else {
            e.stuck_ticks = 0;
        }
    }
}

fn tick_one_mob(e: &mut Mob, world: &dyn BlockAccess,
                players: &[PlayerView], snapshots: &[MobSnapshot],
                grid: &SpatialGrid, ctx: &TickContext)
    -> Vec<EntityEvent>
{
    let mut events = Vec::new();
    if e.dead {
        return events;
    }
    // ender dragon: circles the island, perches, takes off
    if e.short == "ender_dragon" {
        e.age += 1;
        let cycle = e.age % 1200;
        let target = if cycle < 800 {
            let angle = e.age as f64 * 0.01;
            e.yaw = (-angle).to_degrees().rem_euclid(360.0);
            [angle.cos() * 40.0, 84.0 + (angle * 3.0).sin() * 4.0,
             angle.sin() * 40.0]
        } else if cycle < 1000 {
            [0.5, 66.0, 0.5]
        } else {
            [40.0, 84.0, 0.0]
        };
        for i in 0..3 {
            e.position[i] += (target[i] - e.position[i]) * 0.02;
        }
        e.head_yaw = e.yaw;
        events.push(EntityEvent::MobMoved {
            id: e.runtime_id, position: e.position, yaw: e.yaw,
            head_yaw: e.head_yaw, pitch: e.pitch, on_ground: false,
        });
        return events;
    }
    // generic /summon entity without AI: simple gravity
    if e.def().is_none() {
        e.age += 1;
        if e.no_gravity {
            return events;
        }
        let start = e.position;
        let mut v = e.velocity;
        v[1] = ((v[1] - GRAVITY) * (1.0 - DRAG)).max(TERMINAL_VELOCITY);
        let mv = move_with_collision(world, e.dimension, start, v,
                                     1.8, 0.6, true, 1.0, false);
        e.on_ground = mv.hit_down;
        if mv.hit_down {
            v[1] = 0.0;
            v[0] *= 0.6;
            v[2] *= 0.6;
        }
        e.position = mv.position;
        e.velocity = v;
        if dist(e.position, start) > 0.0001 {
            events.push(EntityEvent::MobMoved {
                id: e.runtime_id, position: e.position, yaw: e.yaw,
                head_yaw: e.head_yaw, pitch: e.pitch,
                on_ground: e.on_ground,
            });
        }
        return events;
    }

    let d = e.def().unwrap();
    let now = ctx.tick;
    e.age += 1;
    if e.attack_cooldown > 0 {
        e.attack_cooldown -= 1;
    }
    if e.shoot_cooldown > 0 {
        e.shoot_cooldown -= 1;
    }
    if e.jump_cooldown > 0 {
        e.jump_cooldown -= 1;
    }
    // despawn rules (natural mobs only; passive/villager persist)
    if e.natural && !e.persistent {
        if matches!(d.category, Category::Hostile | Category::Neutral
                    | Category::Water | Category::WaterAmbient)
        {
            let nearest = players.iter()
                .filter(|p| p.spawned && !p.dead
                        && p.dimension == e.dimension)
                .map(|p| dist(p.position, e.position))
                .fold(None::<f64>, |acc, v| {
                    Some(acc.map_or(v, |a| a.min(v)))
                });
            let limit = if d.category == Category::WaterAmbient {
                64.0
            } else {
                128.0
            };
            match nearest {
                None => {
                    e.dead = true;
                    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
                    return events;
                }
                Some(n) if n > limit => {
                    e.dead = true;
                    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
                    return events;
                }
                Some(n) if n > 32.0 => {
                    e.despawn_idle += 1;
                    if e.despawn_idle > 600 && e.rng.chance(1.0 / 800.0) {
                        e.dead = true;
                        events.push(EntityEvent::RemoveMob {
                            id: e.runtime_id,
                        });
                        return events;
                    }
                }
                Some(_) => e.despawn_idle = 0,
            }
        }
        if e.short == "endermite" && e.age > 2400 {
            e.dead = true;
            events.push(EntityEvent::RemoveMob { id: e.runtime_id });
            return events;
        }
    }
    // fire / lava
    if e.fire_ticks > 0 {
        if in_water(e, world) {
            e.fire_ticks = 0;
            events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        } else {
            e.fire_ticks -= 1;
            if now % 20 == 0 && !d.fire_immune {
                let (_, ev) = damage_mob(e, 1.0, None, "fire", None, ctx,
                                         Some(world));
                events.extend(ev);
                if e.dead {
                    return events;
                }
            }
        }
    }
    if in_lava(e, world) && !d.fire_immune {
        e.fire_ticks = e.fire_ticks.max(300);
        if now % 10 == 0 {
            let (_, ev) = damage_mob(e, 4.0, None, "lava", None, ctx,
                                     Some(world));
            events.extend(ev);
            if e.dead {
                return events;
            }
        }
    }
    // ambient sound occasionally
    if now % 20 == (e.runtime_id.rem_euclid(20)) as u64
        && e.rng.chance(0.02)
    {
        let pitch = e.rng.uniform(0.9, 1.1);
        if let Some(s) = sound_event(e, "say", 0.7, Some(pitch)) {
            events.push(s);
        }
    }
    let desired = mob_ai(e, world, players, snapshots, grid, ctx,
                         &mut events);
    if e.dead {
        return events;
    }
    mob_physics(e, desired, world, players, snapshots, ctx, &mut events);
    if e.dead {
        return events;
    }
    // movement broadcast hint (server budgets MoveActorAbsolute sends)
    let moved = match e.last_broadcast_pos {
        None => true,
        Some(last) => dist(last, e.position) > 0.01
            || ((e.yaw - e.last_broadcast_yaw.unwrap_or(0.0) + 180.0)
                .rem_euclid(360.0) - 180.0).abs() > 3.0,
    };
    if moved {
        e.last_broadcast_pos = Some(e.position);
        e.last_broadcast_yaw = Some(e.yaw);
        events.push(EntityEvent::MobMoved {
            id: e.runtime_id, position: e.position, yaw: e.yaw,
            head_yaw: e.head_yaw, pitch: e.pitch,
            on_ground: e.on_ground,
        });
    }
    events
}

/// Tick all mobs one or more 20-TPS steps (`dt` seconds, rounded to
/// whole ticks, capped at 20) in parallel with rayon. See module docs
/// for the spatial-partitioning / snapshot model.
pub fn tick_mobs(entities: &mut [Mob], world: &dyn BlockAccess,
                 players: &[PlayerView], ctx: &TickContext, dt: f64)
    -> Vec<EntityEvent>
{
    tick_mobs_impl(entities, world, players, ctx, dt, true)
}

/// Sequential version of [`tick_mobs`] (deterministic ordering;
/// used by the benchmark and useful for debugging).
pub fn tick_mobs_single(entities: &mut [Mob], world: &dyn BlockAccess,
                        players: &[PlayerView], ctx: &TickContext,
                        dt: f64) -> Vec<EntityEvent> {
    tick_mobs_impl(entities, world, players, ctx, dt, false)
}

fn tick_mobs_impl(entities: &mut [Mob], world: &dyn BlockAccess,
                  players: &[PlayerView], ctx: &TickContext, dt: f64,
                  parallel: bool) -> Vec<EntityEvent> {
    let steps = if dt <= 0.0 {
        0
    } else {
        ((dt * 20.0).round() as usize).clamp(1, 20)
    };
    let mut all_events = Vec::new();
    for step in 0..steps {
        let mut step_ctx = ctx.clone();
        step_ctx.tick = ctx.tick + step as u64;
        // peaceful clears hostiles
        if step_ctx.difficulty == 0 {
            for e in entities.iter_mut() {
                if !e.dead
                    && e.def().map(|d| d.category) == Some(Category::Hostile)
                {
                    e.dead = true;
                    all_events.push(EntityEvent::RemoveMob {
                        id: e.runtime_id,
                    });
                }
            }
        }
        // assign A* budget tokens before the parallel phase
        let mut budget = PATH_BUDGET;
        for e in entities.iter_mut() {
            e.path_token = false;
            if !e.dead && step_ctx.tick >= e.repath_tick && budget > 0 {
                e.path_token = true;
                budget -= 1;
            }
        }
        let snapshots: Vec<MobSnapshot> =
            entities.iter().map(snapshot_of).collect();
        let grid = SpatialGrid::build(&snapshots);
        let per_mob: Vec<Vec<EntityEvent>> = if parallel {
            entities.par_iter_mut()
                .map(|e| tick_one_mob(e, world, players, &snapshots,
                                      &grid, &step_ctx))
                .collect()
        } else {
            entities.iter_mut()
                .map(|e| tick_one_mob(e, world, players, &snapshots,
                                      &grid, &step_ctx))
                .collect()
        };
        let mut step_events: Vec<EntityEvent> =
            per_mob.into_iter().flatten().collect();
        // sequential post-phase: apply cross-mob effects
        let extra = apply_cross_mob_events(entities, &step_events,
                                           &step_ctx, world);
        step_events.extend(extra);
        all_events.extend(step_events);
    }
    all_events
}

/// Apply cross-mob events (mob damage, breed partner reset, piglin
/// group aggro, enderman dodge, mob fire) to the entity slice.
/// `tick_mobs` already calls this; exposed for projectile hits.
pub fn apply_cross_mob_events(entities: &mut [Mob],
                              events: &[EntityEvent],
                              ctx: &TickContext,
                              world: &dyn BlockAccess)
    -> Vec<EntityEvent>
{
    let mut extra = Vec::new();
    for ev in events {
        match ev {
            EntityEvent::MobDamage { target_id, amount, source, cause,
                                     knockback } => {
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *target_id)
                {
                    let (_, ev2) = damage_mob(m, *amount, *source, cause,
                                              *knockback, ctx, Some(world));
                    extra.extend(ev2);
                }
            }
            EntityEvent::BreedComplete { parent_b, .. } => {
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *parent_b)
                {
                    m.in_love = false;
                    m.love_until = 0;
                    m.breed_cooldown = ctx.tick + 6000;
                    extra.push(EntityEvent::ActorEvent {
                        id: m.runtime_id, event: 21, data: 0,
                    });
                    extra.push(EntityEvent::MobMetadataDirty {
                        id: m.runtime_id,
                    });
                }
            }
            EntityEvent::PiglinAggro { position, dimension, source } => {
                for m in entities.iter_mut() {
                    if m.short == "piglin" && m.dimension == *dimension
                        && dist(m.position, *position) < 16.0
                    {
                        m.angry = true;
                        m.target = *source;
                    }
                }
            }
            EntityEvent::EndermanDodge { id } => {
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *id)
                {
                    enderman_teleport(m, world, ctx, &mut extra);
                }
            }
            EntityEvent::MobFire { id, ticks } => {
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *id)
                {
                    if !m.dead {
                        m.fire_ticks = m.fire_ticks.max(*ticks);
                    }
                }
            }
            _ => {}
        }
    }
    extra
}

// ---------------------------------------------------------------------------
// Item entities (Python `_tick_item_physics`, `_try_merge_item`,
// `_try_pickup_item`, tick_world item loop)
// ---------------------------------------------------------------------------

fn tick_item_physics(e: &mut ItemEntity, world: &dyn BlockAccess) {
    // gravity 0.04, drag x0.98, ground friction x0.6
    let start = e.position;
    let (mut vx, mut vy, mut vz) =
        (e.velocity[0] * 0.98, (e.velocity[1] - 0.04) * 0.98,
         e.velocity[2] * 0.98);
    let (mut nx, mut ny, mut nz) =
        (start[0] + vx, start[1] + vy, start[2] + vz);
    let half = 0.125;
    let mut floor_y: Option<f64> = None;
    for bx in (nx - half).floor() as i32..=(nx + half).floor() as i32 {
        for bz in (nz - half).floor() as i32..=(nz + half).floor() as i32 {
            let mut by = ny.floor() as i32;
            while world.is_solid(bx, by, bz, e.dimension) {
                floor_y = Some(by as f64 + 1.0);
                by += 1;
            }
        }
    }
    if let Some(fy) = floor_y {
        if ny < fy {
            ny = fy;
            if vy < -0.18 {
                vy = -vy * 0.4; // small bounce
                e.on_ground = false;
            } else {
                vy = 0.0;
                e.on_ground = true;
            }
        } else {
            e.on_ground = false;
        }
    } else {
        e.on_ground = false;
    }
    // wall collision: cancel horizontal move into a solid block
    if world.is_solid(nx.floor() as i32, (ny + 0.1).floor() as i32,
                      nz.floor() as i32, e.dimension)
        && ny > ny.floor() + 0.01
    {
        nx = start[0];
        nz = start[2];
        vx = 0.0;
        vz = 0.0;
    }
    if e.on_ground {
        vx *= 0.6;
        vz *= 0.6;
        if vx.abs() < 0.001 {
            vx = 0.0;
        }
        if vz.abs() < 0.001 {
            vz = 0.0;
        }
    }
    e.position = [nx, ny, nz];
    e.velocity = [vx, vy, vz];
}

/// Player who can pick this item up right now (pickup delay expired,
/// in range, not spectator), if any.
pub fn item_pickup_candidate<'a>(e: &ItemEntity,
                                 players: &'a [PlayerView])
    -> Option<&'a PlayerView>
{
    if e.pickup_delay > 0 || e.dead {
        return None;
    }
    players.iter().find(|p| {
        p.spawned && !p.dead && p.dimension == e.dimension
            && p.gamemode != 3
            && (e.position[0] - p.position[0]).abs() <= 1.0
            && (e.position[2] - p.position[2]).abs() <= 1.0
            && p.position[1] - 0.5 <= e.position[1]
            && e.position[1] <= p.position[1] + PLAYER_HEIGHT + 0.5
    })
}

/// Tick dropped items: age/despawn (6000 ticks, nether star exempt),
/// physics, merging identical stacks within 0.75 blocks, pickup.
/// Pickup itself is an event — the server adds to inventory and
/// removes/reduces the entity (full inventory = no pickup).
pub fn tick_item_entities(items: &mut [ItemEntity],
                          world: &dyn BlockAccess,
                          players: &[PlayerView]) -> Vec<EntityEvent> {
    tick_item_entities_with(items, world, players, 6000)
}

/// `despawn_ticks` = item-despawn-seconds * 20 (0 = never despawn).
pub fn tick_item_entities_with(items: &mut [ItemEntity],
                               world: &dyn BlockAccess,
                               players: &[PlayerView],
                               despawn_ticks: u64) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    for e in items.iter_mut() {
        if e.dead {
            continue;
        }
        e.age += 1;
        if e.pickup_delay > 0 {
            e.pickup_delay -= 1;
        }
        if despawn_ticks > 0 && e.age >= despawn_ticks
            && e.stack.name != "minecraft:nether_star" {
            e.dead = true;
            events.push(EntityEvent::RemoveItem { id: e.runtime_id });
            continue;
        }
        tick_item_physics(e, world);
    }
    // merge (sequential; item counts are small)
    for i in 0..items.len() {
        if items[i].dead || items[i].age < 10 {
            continue;
        }
        let limit = max_stack_size(&items[i].stack.name);
        if items[i].stack.count >= limit {
            continue;
        }
        for j in 0..items.len() {
            if i == j || items[j].dead {
                continue;
            }
            let same = items[j].stack.name == items[i].stack.name
                && items[j].stack.meta == items[i].stack.meta;
            if !same || items[j].dimension != items[i].dimension
                || dist(items[j].position, items[i].position) > 0.75
            {
                continue;
            }
            let total = items[j].stack.count + items[i].stack.count;
            if total > limit {
                continue;
            }
            items[i].stack.count = total;
            items[i].pickup_delay =
                items[i].pickup_delay.max(items[j].pickup_delay);
            items[j].dead = true;
            events.push(EntityEvent::RemoveItem {
                id: items[j].runtime_id,
            });
            break;
        }
    }
    for e in items.iter() {
        if let Some(p) = item_pickup_candidate(e, players) {
            events.push(EntityEvent::ItemPickup {
                item_id: e.runtime_id, player_id: p.runtime_id,
            });
        }
    }
    events
}

// ---------------------------------------------------------------------------
// Projectiles (Python `_tick_one_projectile`, `_projectile_hit`)
// ---------------------------------------------------------------------------

/// Tick projectiles against players/mobs/blocks. Mob hits are
/// `MobDamage` events (apply via [`apply_cross_mob_events`]);
/// enderman arrow-dodge is `EndermanDodge`.
pub fn tick_projectiles(projectiles: &mut [Projectile],
                        world: &dyn BlockAccess,
                        players: &[PlayerView], mobs: &[Mob],
                        ctx: &TickContext) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    for e in projectiles.iter_mut() {
        if e.dead {
            continue;
        }
        tick_one_projectile(e, world, players, mobs, ctx, &mut events);
    }
    events
}

fn tick_one_projectile(e: &mut Projectile, world: &dyn BlockAccess,
                       players: &[PlayerView], mobs: &[Mob],
                       ctx: &TickContext, events: &mut Vec<EntityEvent>) {
    e.age += 1;
    if e.in_ground {
        if e.age > 1200 {
            e.dead = true;
            events.push(EntityEvent::RemoveProjectile { id: e.runtime_id });
        }
        return;
    }
    let gravity = match e.kind.as_str() {
        "minecraft:fireball" | "minecraft:small_fireball"
        | "minecraft:shulker_bullet" => 0.0,
        "minecraft:arrow" | "minecraft:splash_potion" => 0.05,
        _ => 0.03,
    };
    let mut drag = 0.99;
    let pos = e.position;
    let (mut vx, mut vy, mut vz) = (e.velocity[0], e.velocity[1],
                                    e.velocity[2]);
    let in_water = matches!(
        &*world.block_name(pos[0].floor() as i32, pos[1].floor() as i32,
                           pos[2].floor() as i32, e.dimension),
        "minecraft:water" | "minecraft:flowing_water");
    if e.kind == "minecraft:fishing_hook" && in_water {
        vy *= 0.5;
        vy += 0.02; // bob on the surface
        if e.catch_tick.is_none() {
            e.catch_tick = Some(ctx.tick + e.rng.randint(100, 600) as u64);
        }
        drag = 0.92;
    }
    if e.kind == "minecraft:shulker_bullet" {
        if let Some(tp) = e.homing_target {
            let d = [tp[0] - pos[0], tp[1] + 1.0 - pos[1],
                     tp[2] - pos[2]];
            let norm = (d[0].powi(2) + d[1].powi(2) + d[2].powi(2))
                .sqrt().max(1e-9);
            vx += d[0] / norm * 0.02;
            vy += d[1] / norm * 0.02;
            vz += d[2] / norm * 0.02;
            let speed = (vx * vx + vy * vy + vz * vz).sqrt().max(1e-9);
            vx = vx / speed * 0.5;
            vy = vy / speed * 0.5;
            vz = vz / speed * 0.5;
        }
    }
    vy = (vy - gravity) * drag;
    vx *= drag;
    vz *= drag;
    let next = [pos[0] + vx, pos[1] + vy, pos[2] + vz];
    e.velocity = [vx, vy, vz];
    let thrower_is_mob = matches!(e.thrower, Some(TargetRef::Mob(_)));
    // player hit
    if !thrower_is_mob
        || matches!(e.kind.as_str(), "minecraft:fireball"
                    | "minecraft:small_fireball"
                    | "minecraft:shulker_bullet"
                    | "minecraft:splash_potion" | "minecraft:arrow")
    {
        for p in players {
            if !p.spawned || p.dead || p.dimension != e.dimension {
                continue;
            }
            if e.thrower == Some(TargetRef::Player(p.runtime_id))
                && e.age < 5
            {
                continue;
            }
            if thrower_is_mob && (p.gamemode == 1 || p.gamemode == 3) {
                continue;
            }
            if (next[0] - p.position[0]).abs() < 0.4
                && (next[2] - p.position[2]).abs() < 0.4
                && p.position[1] - 0.2 <= next[1]
                && next[1] <= p.position[1] + PLAYER_HEIGHT
            {
                projectile_hit(e, Some(TargetRef::Player(p.runtime_id)),
                               next, players, mobs, ctx, events);
                return;
            }
        }
    }
    // mob hit
    for m in mobs {
        if e.thrower == Some(TargetRef::Mob(m.runtime_id)) || m.dead
            || m.dimension != e.dimension
            || m.short == "xp_orb" || m.short == "experience_orb"
        {
            continue;
        }
        let half = m.width() / 2.0 + 0.15;
        if (next[0] - m.position[0]).abs() < half
            && (next[2] - m.position[2]).abs() < half
            && m.position[1] - 0.2 <= next[1]
            && next[1] <= m.position[1] + m.height()
        {
            projectile_hit(e, Some(TargetRef::Mob(m.runtime_id)), next,
                           players, mobs, ctx, events);
            return;
        }
    }
    if world.is_solid(next[0].floor() as i32, next[1].floor() as i32,
                      next[2].floor() as i32, e.dimension)
    {
        projectile_hit(e, None, pos, players, mobs, ctx, events);
        return;
    }
    e.position = next;
    if e.age > 1200 {
        e.dead = true;
        events.push(EntityEvent::RemoveProjectile { id: e.runtime_id });
        return;
    }
    events.push(EntityEvent::ProjectileMoved {
        id: e.runtime_id, position: e.position, on_ground: e.on_ground,
    });
}

fn projectile_hit(e: &mut Projectile, target: Option<TargetRef>,
                  pos: DVec3, players: &[PlayerView], mobs: &[Mob],
                  ctx: &TickContext, events: &mut Vec<EntityEvent>) {
    let dim = e.dimension;
    let thrower = e.thrower;
    let remove = |e: &mut Projectile, events: &mut Vec<EntityEvent>| {
        e.dead = true;
        events.push(EntityEvent::RemoveProjectile { id: e.runtime_id });
    };
    let target_mob_short = match target {
        Some(TargetRef::Mob(id)) => mobs.iter()
            .find(|m| m.runtime_id == id).map(|m| m.short.clone()),
        _ => None,
    };
    match e.kind.as_str() {
        "minecraft:fireball" => {
            remove(e, events);
            events.push(EntityEvent::Explode {
                position: pos, power: 1.0, dimension: dim, griefing: true,
                source: thrower,
            });
        }
        "minecraft:small_fireball" => {
            remove(e, events);
            match target {
                Some(TargetRef::Player(pid)) => {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: 5.0,
                        cause: "fireball".into(),
                        knockback_from: Some(pos),
                        knockback_strength: 0.3,
                    });
                }
                Some(TargetRef::Mob(mid)) => {
                    events.push(EntityEvent::MobDamage {
                        target_id: mid, amount: 5.0, source: thrower,
                        cause: "fireball".into(), knockback: None,
                    });
                    events.push(EntityEvent::MobFire { id: mid, ticks: 100 });
                }
                None => {
                    if ctx.mob_griefing {
                        let (bx, by, bz) = (pos[0].floor() as i32,
                                            pos[1].floor() as i32,
                                            pos[2].floor() as i32);
                        events.push(EntityEvent::SetBlock {
                            x: bx, y: by + 1, z: bz,
                            name: "minecraft:fire".into(), dimension: dim,
                        });
                    }
                }
            }
        }
        "minecraft:shulker_bullet" => {
            remove(e, events);
            match target {
                Some(TargetRef::Player(pid)) => {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: 4.0, cause: "shulker".into(),
                        knockback_from: None, knockback_strength: 0.0,
                    });
                    events.push(EntityEvent::PlayerEffect {
                        player_id: pid, name: "levitation".into(),
                        amplifier: 0, ticks: 200,
                    });
                }
                Some(TargetRef::Mob(mid)) => {
                    events.push(EntityEvent::MobDamage {
                        target_id: mid, amount: 4.0, source: thrower,
                        cause: "shulker".into(), knockback: None,
                    });
                }
                None => {}
            }
        }
        "minecraft:splash_potion" => {
            remove(e, events);
            if let Some((name, amplifier, ticks)) = e.effect.clone() {
                for p in players {
                    if p.dimension == dim && dist(p.position, pos) < 4.0 {
                        if name == "instant_damage" {
                            events.push(EntityEvent::PlayerDamage {
                                player_id: p.runtime_id, amount: 6.0,
                                cause: "magic".into(),
                                knockback_from: None,
                                knockback_strength: 0.0,
                            });
                        } else {
                            events.push(EntityEvent::PlayerEffect {
                                player_id: p.runtime_id, name: name.clone(),
                                amplifier, ticks,
                            });
                        }
                    }
                }
                if name == "instant_damage" {
                    if let Some(TargetRef::Mob(mid)) = target {
                        events.push(EntityEvent::MobDamage {
                            target_id: mid, amount: 6.0, source: thrower,
                            cause: "magic".into(), knockback: None,
                        });
                    }
                }
            }
            events.push(EntityEvent::Particle {
                name: "minecraft:basic_smoke_particle".into(),
                position: pos, dimension: dim,
            });
        }
        "minecraft:arrow" => {
            let speed = (e.velocity[0].powi(2) + e.velocity[1].powi(2)
                         + e.velocity[2].powi(2)).sqrt();
            let dmg = if e.damage != 0.0 {
                (e.damage * (speed / 2.0).min(1.0)).max(1.0)
            } else {
                (speed * 2.0).max(1.0)
            };
            match target {
                Some(TargetRef::Player(pid)) => {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: dmg, cause: "arrow".into(),
                        knockback_from: Some(pos),
                        knockback_strength: 0.3,
                    });
                    remove(e, events);
                }
                Some(TargetRef::Mob(mid)) => {
                    if target_mob_short.as_deref() == Some("enderman") {
                        // endermen dodge projectiles
                        events.push(EntityEvent::EndermanDodge { id: mid });
                        remove(e, events);
                        return;
                    }
                    let norm = (e.velocity[0].powi(2)
                                + e.velocity[2].powi(2)).sqrt().max(1e-9);
                    events.push(EntityEvent::MobDamage {
                        target_id: mid, amount: dmg, source: thrower,
                        cause: "arrow".into(),
                        knockback: Some((e.velocity[0] / norm * 0.4,
                                         e.velocity[2] / norm * 0.4)),
                    });
                    remove(e, events);
                }
                None => {
                    e.position = pos;
                    e.velocity = [0.0; 3];
                    e.in_ground = true;
                    events.push(EntityEvent::ProjectileMoved {
                        id: e.runtime_id, position: pos, on_ground: true,
                    });
                    if let Some(TargetRef::Player(pid)) = thrower {
                        let survival = players.iter()
                            .find(|p| p.runtime_id == pid)
                            .map(|p| p.gamemode != 1).unwrap_or(false);
                        if survival {
                            events.push(EntityEvent::SpawnItem {
                                name: "minecraft:arrow".into(), count: 1,
                                position: pos, velocity: [0.0; 3],
                                pickup_delay: 10, dimension: dim,
                            });
                        }
                    }
                }
            }
        }
        "minecraft:ender_pearl" => {
            remove(e, events);
            if let Some(TargetRef::Player(pid)) = thrower {
                let alive = players.iter()
                    .find(|p| p.runtime_id == pid)
                    .map(|p| !p.dead).unwrap_or(false);
                if alive {
                    events.push(EntityEvent::PlayerTeleport {
                        player_id: pid, position: pos, damage: 5.0,
                    });
                }
            }
        }
        "minecraft:snowball" | "minecraft:egg" => {
            let kind = e.kind.clone();
            match target {
                Some(TargetRef::Player(pid)) => {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: 0.0, cause: kind.clone(),
                        knockback_from: Some(e.position),
                        knockback_strength: 0.3,
                    });
                }
                Some(TargetRef::Mob(mid)) => {
                    let dmg = if target_mob_short.as_deref()
                        == Some("blaze") { 3.0 } else { 0.5 };
                    let norm = (e.velocity[0].powi(2)
                                + e.velocity[2].powi(2)).sqrt().max(1e-9);
                    events.push(EntityEvent::MobDamage {
                        target_id: mid, amount: dmg, source: thrower,
                        cause: kind.rsplit(':').next().unwrap_or("").into(),
                        knockback: Some((e.velocity[0] / norm * 0.4,
                                         e.velocity[2] / norm * 0.4)),
                    });
                }
                None => {}
            }
            if kind == "minecraft:egg" && e.rng.chance(0.125) {
                let count = if e.rng.chance(0.03125) { 4 } else { 1 };
                for _ in 0..count {
                    events.push(EntityEvent::SpawnMob {
                        kind: "minecraft:chicken".into(), position: pos,
                        dimension: dim, baby: true, size: None,
                        persistent: false, natural: false,
                        velocity: [0.0; 3], color: None,
                    });
                }
            }
            remove(e, events);
        }
        "minecraft:xp_bottle" => {
            remove(e, events);
            events.push(EntityEvent::SpawnXp {
                position: pos, total: e.rng.randint(3, 11), dimension: dim,
            });
        }
        _ => remove(e, events),
    }
}

// ---------------------------------------------------------------------------
// XP orbs (Python `_tick_xp_orb`)
// ---------------------------------------------------------------------------

pub fn tick_xp_orbs(orbs: &mut [XpOrb], world: &dyn BlockAccess,
                    players: &[PlayerView]) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    for e in orbs.iter_mut() {
        if e.dead {
            continue;
        }
        e.age += 1;
        if e.age > 6000 {
            e.dead = true;
            events.push(EntityEvent::RemoveMob { id: e.runtime_id });
            continue;
        }
        let mut v = e.velocity;
        let nearest = players.iter()
            .filter(|p| p.spawned && !p.dead && p.dimension == e.dimension)
            .map(|p| (p, dist(p.position, e.position)))
            .filter(|(_, d)| *d < 8.0)
            .min_by(|a, b| a.1.partial_cmp(&b.1)
                    .unwrap_or(Ordering::Equal));
        match nearest {
            Some((p, d)) if d < 1.5 => {
                e.dead = true;
                events.push(EntityEvent::XpPickup {
                    player_id: p.runtime_id, value: e.xp_value,
                    orb_id: e.runtime_id,
                });
                events.push(EntityEvent::RemoveMob { id: e.runtime_id });
                continue;
            }
            Some((p, _)) => {
                let delta = [p.position[0] - e.position[0],
                             p.position[1] + 0.8 - e.position[1],
                             p.position[2] - e.position[2]];
                let norm = (delta[0].powi(2) + delta[1].powi(2)
                            + delta[2].powi(2)).sqrt().max(1e-9);
                for i in 0..3 {
                    v[i] += delta[i] / norm * 0.03;
                }
            }
            None => {
                v[1] = (v[1] - 0.03) * 0.98;
            }
        }
        v[0] *= 0.98;
        v[2] *= 0.98;
        let mv = move_with_collision(world, e.dimension, e.position, v,
                                     0.5, 0.5, true, STEP_HEIGHT, false);
        e.on_ground = mv.hit_down;
        if mv.hit_down {
            v[1] = 0.0;
        }
        e.position = mv.position;
        e.velocity = v;
        events.push(EntityEvent::MobMoved {
            id: e.runtime_id, position: e.position, yaw: 0.0,
            head_yaw: 0.0, pitch: 0.0, on_ground: e.on_ground,
        });
    }
    events
}

// ---------------------------------------------------------------------------
// Natural spawning (Python `_light_level`, `_spawn_types`,
// `_find_ground`, `_natural_spawn_tick`, `_try_natural_spawn`)
// ---------------------------------------------------------------------------

/// Approximate light level (Python `_light_level`).
pub fn light_level(world: &dyn BlockAccess, x: i32, y: i32, z: i32,
                   dimension: i32, ctx: &TickContext) -> i32 {
    if !ctx.lighting {
        return 15; // lighting module off: full daylight everywhere
    }
    let mut base = if dimension == DIM_NETHER {
        7
    } else if dimension == DIM_END {
        0
    } else {
        let surface = world.surface_height(x, z, dimension);
        if y >= surface - 1 {
            let t = ctx.time_of_day;
            let mut b = if (0..12000).contains(&t) {
                15
            } else if t < 13000 || t >= 23000 {
                9
            } else {
                4
            };
            if ctx.weather == Weather::Thunder {
                b = b.min(9);
            }
            b
        } else if y >= surface - 6 {
            4
        } else {
            0
        }
    };
    const EMISSIVE: &[&str] = &[
        "minecraft:torch", "minecraft:wall_torch", "minecraft:lava",
        "minecraft:flowing_lava", "minecraft:glowstone",
        "minecraft:lantern", "minecraft:soul_lantern", "minecraft:fire",
        "minecraft:soul_fire", "minecraft:sea_lantern",
        "minecraft:shroomlight", "minecraft:jack_o_lantern",
        "minecraft:campfire", "minecraft:end_rod",
    ];
    for dx in (-4..=4).step_by(2) {
        for dy in (-2..=2).step_by(2) {
            for dz in (-4..=4).step_by(2) {
                if EMISSIVE.contains(
                    &world.block_name(x + dx, y + dy, z + dz, dimension)
                        .as_ref())
                {
                    base = base.max(12 - dx.abs().max(dz.abs()));
                    return base;
                }
            }
        }
    }
    base
}

/// Weighted natural spawn table (Python `_spawn_types`).
pub fn spawn_types(dimension: i32, biome: i32, light: i32,
                   fortress: bool, end_city: bool, in_water: bool)
    -> Vec<(&'static str, i32)>
{
    use crate::worldgen as wg;
    if in_water {
        return vec![("cod", 4), ("salmon", 3), ("squid", 2)];
    }
    if dimension == DIM_NETHER {
        let mut types = vec![("piglin", 4), ("ghast", 1)];
        if biome == BIOME_CRIMSON_FOREST {
            types.extend([("hoglin", 4), ("piglin", 3)]);
        } else if biome == BIOME_WARPED_FOREST {
            types.push(("enderman", 4));
        } else if biome == BIOME_SOULSAND_VALLEY {
            types.extend([("skeleton", 4), ("ghast", 2)]);
        }
        if fortress {
            types.extend([("blaze", 6), ("skeleton", 2)]);
        }
        return types;
    }
    if dimension == DIM_END {
        let mut types = vec![("enderman", 8)];
        if end_city {
            types.push(("shulker", 4));
        }
        return types;
    }
    if light >= 9 {
        if matches!(biome, wg::BIOME_OCEAN | wg::BIOME_DEEP_OCEAN
                    | wg::BIOME_RIVER | wg::BIOME_WARM_OCEAN
                    | wg::BIOME_LUKEWARM_OCEAN | wg::BIOME_COLD_OCEAN) {
            return Vec::new();
        }
        let mut types = vec![("pig", 4), ("cow", 4), ("sheep", 4),
                             ("chicken", 4)];
        if matches!(biome, wg::BIOME_DESERT | wg::BIOME_SNOWY_PLAINS
                    | wg::BIOME_TAIGA | wg::BIOME_SAVANNA | wg::BIOME_MEADOW) {
            types.push(("rabbit", 3));
        }
        if matches!(biome, wg::BIOME_PLAINS | wg::BIOME_SAVANNA
                    | wg::BIOME_DESERT | wg::BIOME_TAIGA) {
            types.push(("villager", 1));
        }
        return types;
    }
    if light <= 7 && biome != wg::BIOME_MUSHROOM {
        let mut types = vec![("zombie", 5), ("skeleton", 4),
                             ("spider", 4), ("creeper", 4),
                             ("enderman", 1), ("witch", 1)];
        if matches!(biome, wg::BIOME_SWAMP | wg::BIOME_MANGROVE_SWAMP) {
            types.push(("slime", 3));
        }
        return types;
    }
    Vec::new()
}

/// Feet Y for a spawn at column (x,z), or None (Python `_find_ground`).
pub fn find_ground(world: &dyn BlockAccess, x: i32, z: i32,
                   dimension: i32, prefer_y: Option<i32>) -> Option<i32> {
    let clear = |cy: i32| {
        world.is_solid(x, cy - 1, z, dimension)
            && !world.is_solid(x, cy, z, dimension)
            && !world.is_solid(x, cy + 1, z, dimension)
    };
    if dimension == DIM_OVERWORLD {
        let mut y = world.surface_height(x, z, dimension) + 1;
        for cy in (y - 17..=y + 2).rev() {
            if clear(cy) {
                y = cy;
                break;
            }
        }
        if let Some(py) = prefer_y {
            if py < y - 8 {
                for cy in ((py - 40).max(-60)..=py).rev() {
                    if clear(cy) {
                        return Some(cy);
                    }
                }
                return None;
            }
        }
        return Some(y);
    }
    if dimension == DIM_END {
        let top = world.surface_height(x, z, dimension);
        return if top > 0 { Some(top + 1) } else { None };
    }
    // nether: scan for a floor with headroom, avoid lava sea
    let start = prefer_y.unwrap_or(90);
    for cy in (6..=(120.min(start + 20))).rev() {
        if clear(cy) {
            let below = world.block_name(x, cy - 1, z, dimension);
            if &*below != "minecraft:lava" && &*below != "minecraft:bedrock" {
                return Some(cy);
            }
        }
    }
    None
}

fn try_natural_spawn(player: &PlayerView, category: Category,
                     world: &dyn BlockAccess, ctx: &TickContext,
                     rng: &mut Rng,
                     next_id: &mut dyn FnMut() -> i64) -> Vec<Mob> {
    let dim = player.dimension;
    let angle = rng.uniform(0.0, std::f64::consts::TAU);
    let dist = rng.uniform(24.0, 64.0);
    let x = (player.position[0] + angle.cos() * dist).floor() as i32;
    let z = (player.position[2] + angle.sin() * dist).floor() as i32;
    let mut in_water = false;
    let spawn_y = if category == Category::Water {
        let y = world.surface_height(x, z, dim);
        let mut found = None;
        for cy in ((y - 12).max(-60)..=y + 2).rev() {
            if matches!(&*world.block_name(x, cy, z, dim),
                        "minecraft:water" | "minecraft:flowing_water") {
                found = Some(cy);
                break;
            }
        }
        match found {
            Some(cy) => {
                in_water = true;
                cy
            }
            None => return Vec::new(),
        }
    } else {
        let prefer = if dim == DIM_OVERWORLD
            && category == Category::Hostile && rng.chance(0.4)
        {
            Some(player.position[1].floor() as i32 + rng.randint(-16, 8))
        } else {
            None
        };
        match find_ground(world, x, z, dim, prefer) {
            Some(y) => y,
            None => return Vec::new(),
        }
    };
    if category != Category::Water
        && matches!(&*world.block_name(x, spawn_y, z, dim),
                    "minecraft:water" | "minecraft:flowing_water"
                    | "minecraft:lava" | "minecraft:flowing_lava")
    {
        return Vec::new();
    }
    let light = light_level(world, x, spawn_y, z, dim, ctx);
    let biome = world.biome_at(x, z, dim);
    let fortress = dim == DIM_NETHER
        && world.near_structure("nether_fortress", dim, x, z);
    let end_city = dim == DIM_END
        && world.near_structure("end_city", dim, x, z);
    let types = spawn_types(dim, biome, light, fortress, end_city, in_water);
    let filtered: Vec<(&str, i32)> = types.into_iter().filter(|(name, _)| {
        let cat = mob_def(name).map(|d| d.category);
        match category {
            Category::Hostile => matches!(cat, Some(Category::Hostile)
                                          | Some(Category::Neutral)),
            Category::Passive => cat == Some(Category::Passive),
            Category::Water => matches!(cat, Some(Category::Water)
                                        | Some(Category::WaterAmbient)),
            _ => false,
        }
    }).collect();
    if filtered.is_empty() {
        return Vec::new();
    }
    if category == Category::Passive {
        if &*world.block_name(x, spawn_y - 1, z, dim)
            != "minecraft:grass_block" || light < 9
        {
            return Vec::new();
        }
    }
    if category == Category::Hostile && dim == DIM_OVERWORLD && light > 7 {
        return Vec::new();
    }
    let total_weight: i32 = filtered.iter().map(|(_, w)| w).sum();
    let mut roll = rng.randint(0, total_weight - 1);
    let mut name = filtered[0].0;
    for (n, w) in &filtered {
        if roll < *w {
            name = n;
            break;
        }
        roll -= w;
    }
    let pos = [x as f64 + 0.5, spawn_y as f64, z as f64 + 0.5];
    let pack = if matches!(name, "zombie" | "skeleton" | "pig" | "cow"
                           | "sheep" | "chicken" | "piglin" | "hoglin"
                           | "cod" | "salmon") && rng.chance(0.5)
    {
        rng.randint(2, 4)
    } else {
        1
    };
    (0..pack).map(|_| {
        let p = [pos[0] + rng.uniform(-2.0, 2.0), pos[1],
                 pos[2] + rng.uniform(-2.0, 2.0)];
        spawn_mob(next_id(), name, p, dim, true, false, None, None)
    }).collect()
}

/// One natural-spawn attempt round (Python `_natural_spawn_tick`;
/// call every 20 ticks). Returns newly spawned mobs to add.
pub fn natural_spawn_tick(entities: &[Mob], players: &[PlayerView],
                          world: &dyn BlockAccess, ctx: &TickContext,
                          rng: &mut Rng,
                          next_id: &mut dyn FnMut() -> i64) -> Vec<Mob> {
    let mut spawned = Vec::new();
    if !ctx.do_mob_spawning {
        return spawned;
    }
    for player in players {
        if !player.spawned || player.dead {
            continue;
        }
        let dim = player.dimension;
        let mut counts: HashMap<Category, usize> = HashMap::new();
        for e in entities.iter().chain(spawned.iter()) {
            if e.dead || e.persistent || e.dimension != dim {
                continue;
            }
            if let Some(d) = e.def() {
                if dist(e.position, player.position) <= 128.0 {
                    let cat = if d.category == Category::Neutral {
                        Category::Hostile
                    } else {
                        d.category
                    };
                    *counts.entry(cat).or_insert(0) += 1;
                }
            }
        }
        let mut attempts: Vec<Category> = Vec::new();
        if ctx.difficulty > 0 {
            attempts.extend([Category::Hostile; 6]);
        }
        if ctx.tick % 100 == 0 {
            attempts.extend([Category::Passive; 4]);
            attempts.extend([Category::Water; 3]);
        }
        if counts.get(&Category::Passive).copied().unwrap_or(0) == 0
            && dim == DIM_OVERWORLD && ctx.is_day()
        {
            attempts.extend([Category::Passive; 3]);
        }
        for category in attempts {
            let capped = if category == Category::Water {
                counts.get(&Category::Water).copied().unwrap_or(0)
                    >= mob_cap(Category::Water)
                    && counts.get(&Category::WaterAmbient).copied()
                        .unwrap_or(0) >= mob_cap(Category::WaterAmbient)
            } else {
                counts.get(&category).copied().unwrap_or(0)
                    >= mob_cap(category)
            };
            if capped {
                continue;
            }
            let new = try_natural_spawn(player, category, world, ctx, rng,
                                        next_id);
            for m in &new {
                if let Some(d) = m.def() {
                    let cat = if d.category == Category::Neutral {
                        Category::Hostile
                    } else {
                        d.category
                    };
                    *counts.entry(cat).or_insert(0) += 1;
                }
            }
            spawned.extend(new);
        }
    }
    spawned
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::time::Instant;

    /// Flat grass world, surface y=63, optional solid wall blocks and
    /// water columns.
    struct FlatWorld {
        walls: HashSet<(i32, i32, i32)>,
        water: bool,
    }
    impl FlatWorld {
        fn new() -> Self {
            FlatWorld { walls: HashSet::new(), water: false }
        }
    }
    impl BlockAccess for FlatWorld {
        fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            if self.walls.contains(&(x, y, z)) {
                return Cow::Borrowed("minecraft:stone");
            }
            if y < 63 {
                Cow::Borrowed("minecraft:dirt")
            } else if y == 63 {
                Cow::Borrowed("minecraft:grass_block")
            } else if self.water && y <= 66 {
                Cow::Borrowed("minecraft:water")
            } else {
                Cow::Borrowed("minecraft:air")
            }
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            63
        }
    }

    fn night_ctx(tick: u64) -> TickContext {
        TickContext { tick, time_of_day: 18000, ..Default::default() }
    }

    fn run_ticks(mobs: &mut [Mob], world: &dyn BlockAccess,
                 players: &[PlayerView], start_tick: u64, ticks: u64)
        -> Vec<EntityEvent>
    {
        let mut all = Vec::new();
        for t in 0..ticks {
            let ctx = night_ctx(start_tick + t);
            all.extend(tick_mobs(mobs, world, players, &ctx, 0.05));
        }
        all
    }

    #[test]
    fn mob_defs_exact_count_and_values() {
        assert_eq!(MOB_DEFS.len(), 23);
        let z = mob_def("zombie").unwrap();
        assert_eq!((z.hp, z.speed, z.dmg, z.xp), (20.0, 2.35, [2.0, 3.0, 4.0], (5, 5)));
        assert!(z.burns && z.follow == 35.0);
        assert_eq!(z.drops.len(), 4);
        let pig = mob_def("minecraft:pig").unwrap();
        assert_eq!(pig.food, &["minecraft:carrot", "minecraft:potato",
                               "minecraft:beetroot"]);
        let ghast = mob_def("ghast").unwrap();
        assert!(ghast.flies && ghast.fire_immune && ghast.width == 4.0);
        assert_eq!(mob_def("enderman").unwrap().follow, 64.0);
        assert_eq!(mob_cap(Category::Hostile), 70);
        assert_eq!(mob_cap(Category::Passive), 10);
        assert_eq!(mob_cap(Category::WaterAmbient), 20);
        // every def spawns with full hp and packet state
        for (i, d) in MOB_DEFS.iter().enumerate() {
            let m = spawn_mob(100 + i as i64, d.name, [0.5, 64.0, 0.5],
                              0, false, false, None, None);
            assert!(m.is_mob());
            if d.name != "slime" {
                assert_eq!(m.health, d.hp, "{}", d.name);
            }
            let s = m.actor_state();
            assert_eq!(s.attributes.len(), 4);
            assert!(!s.metadata.is_empty());
        }
    }

    #[test]
    fn zombie_chases_and_attacks() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [6.5, 64.0, 0.5]);
        let mut mobs = vec![spawn_mob(2, "zombie", [0.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        let start_dist = dist(mobs[0].position, player.position);
        let events = run_ticks(&mut mobs, &world, &[player.clone()], 0, 80);
        let end_dist = dist(mobs[0].position, player.position);
        assert!(end_dist < start_dist - 3.0,
                "zombie closed in: {} -> {}", start_dist, end_dist);
        assert!(end_dist <= 2.0, "zombie in reach: {}", end_dist);
        let hits: Vec<f64> = events.iter().filter_map(|e| match e {
            EntityEvent::PlayerDamage { amount, cause, .. }
                if cause == "zombie" => Some(*amount),
            _ => None,
        }).collect();
        assert!(!hits.is_empty(), "zombie landed melee hits");
        assert!(hits.iter().all(|a| *a == 3.0),
                "normal difficulty damage: {:?}", hits);
    }

    #[test]
    fn creeper_fuse_explodes() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [2.5, 64.0, 0.5]);
        let mut mobs = vec![spawn_mob(2, "creeper", [0.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        // fuse grows but no explosion before 30 ticks
        let events = run_ticks(&mut mobs, &world, &[player.clone()], 0, 20);
        assert!(mobs[0].fuse >= 15, "fuse counting: {}", mobs[0].fuse);
        assert!(!events.iter().any(|e| matches!(e,
            EntityEvent::Explode { .. })));
        let events = run_ticks(&mut mobs, &world, &[player], 20, 20);
        assert!(mobs[0].dead, "creeper removed by explosion");
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::Explode { power, .. } if *power == 3.0)),
            "explosion event with power 3");
    }

    #[test]
    fn skeleton_shoot_cooldown() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [10.5, 64.0, 0.5]);
        let mut mobs = vec![spawn_mob(2, "skeleton", [0.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        let count_arrows = |evs: &[EntityEvent]| evs.iter().filter(|e|
            matches!(e, EntityEvent::SpawnProjectile { kind, .. }
                     if kind == "minecraft:arrow")).count();
        let first = run_ticks(&mut mobs, &world, &[player.clone()], 0, 1);
        assert_eq!(count_arrows(&first), 1, "shoots immediately in range");
        assert_eq!(mobs[0].shoot_cooldown, 40);
        let quiet = run_ticks(&mut mobs, &world, &[player.clone()], 1, 20);
        assert_eq!(count_arrows(&quiet), 0, "cooldown suppresses shots");
        let later = run_ticks(&mut mobs, &world, &[player], 21, 25);
        assert_eq!(count_arrows(&later), 1, "shoots again after 40 ticks");
    }

    fn metadata_map(bytes: &[u8]) -> HashMap<u64, (u64, Vec<u8>)> {
        use crate::codec::Reader;
        let mut r = Reader::new(bytes);
        let count = r.varuint().unwrap();
        let mut out = HashMap::new();
        for _ in 0..count {
            let key = r.varuint().unwrap();
            let typ = r.varuint().unwrap();
            let value = match typ {
                0 => r.bytes(1).unwrap().to_vec(),
                1 => r.bytes(2).unwrap().to_vec(),
                3 => r.bytes(4).unwrap().to_vec(),
                4 => {
                    let s = r.string().unwrap();
                    s.into_bytes()
                }
                _ => {
                    // varint-valued types (2, 7): re-encode canonically
                    let v = r.varint().unwrap();
                    let mut w = Writer::new();
                    w.varint(v);
                    w.finish()
                }
            };
            out.insert(key, (typ, value));
        }
        assert_eq!(r.remaining(), 0, "metadata must parse exactly");
        out
    }

    #[test]
    fn projectile_metadata_complete_for_all_kinds() {
        // Every audited projectile must spawn with non-empty,
        // exactly-parseable metadata and a valid Bedrock actor id.
        for kind in ["minecraft:splash_potion", "minecraft:arrow",
                     "minecraft:snowball", "minecraft:egg",
                     "minecraft:ender_pearl", "minecraft:fireball",
                     "minecraft:small_fireball",
                     "minecraft:shulker_bullet",
                     "minecraft:fishing_hook", "minecraft:xp_bottle",
                     "minecraft:thrown_trident"] {
            let mut p = Projectile::new(
                9, kind, [0.5, 66.0, 0.5], [0.1, 0.2, 0.3],
                Some(TargetRef::Mob(2)), 1.0, 0);
            p.effect = Some(("poison".into(), 0, 400));
            let s = p.actor_state();
            assert_eq!(s.kind, kind);
            assert_eq!(s.position.1, 66.0, "feet y, no eye offset");
            let meta = metadata_map(&s.metadata);
            assert!(meta.contains_key(&0), "{} flags", kind);
            assert!(meta.contains_key(&53), "{} width", kind);
            assert!(meta.contains_key(&54), "{} height", kind);
            assert!(meta.contains_key(&5), "{} owner", kind);
            if kind.contains("splash_potion") {
                // POTION_AUX_VALUE i16: poison = 25
                assert_eq!(meta[&36].0, 1);
                assert_eq!(i16::from_le_bytes(
                    meta[&36].1.clone().try_into().unwrap()), 25);
            }
            if kind.contains("fireball") {
                for key in [28, 29, 30] {
                    assert_eq!(meta[&key].0, 3, "{} power {}", kind, key);
                }
            }
        }
        assert_eq!(potion_aux_value(Some("slowness")), 17);
        assert_eq!(potion_aux_value(Some("weakness")), 34);
        assert_eq!(potion_aux_value(Some("instant_damage")), 23);
        assert_eq!(potion_aux_value(None), 0);
    }

    #[test]
    fn generic_summoned_entities_have_valid_id_and_metadata() {
        // /summon names that are not Bedrock actor identifiers.
        assert_eq!(normalize_entity_kind("experience_orb"),
                   "minecraft:xp_orb");
        assert_eq!(normalize_entity_kind("minecraft:trident"),
                   "minecraft:thrown_trident");
        assert_eq!(normalize_entity_kind("evoker"),
                   "minecraft:evocation_illager");
        // XP orb: value metadata, default 7 from /summon.
        let orb = spawn_mob(3, "experience_orb", [0.5, 64.0, 0.5],
                            0, false, false, None, None);
        assert_eq!(orb.kind, "minecraft:xp_orb");
        let meta = metadata_map(&orb.actor_state().metadata);
        assert!(meta.contains_key(&15), "xp value key");
        // Primed TNT: fuse length + ignited flag.
        let tnt = spawn_mob(4, "tnt", [0.5, 64.0, 0.5],
                            0, false, false, None, None);
        let meta = metadata_map(&tnt.actor_state().metadata);
        assert!(meta.contains_key(&55), "tnt fuse key");
        // Falling block: display tile runtime id present.
        let fb = spawn_mob(5, "falling_block", [0.5, 70.0, 0.5],
                           0, false, false, None, None);
        let meta = metadata_map(&fb.actor_state().metadata);
        assert!(meta.contains_key(&16), "falling block display key");
        assert_eq!(meta[&18].1, vec![1], "has display");
    }

    #[test]
    fn mob_feet_rest_on_ground_and_actor_state_is_feet() {
        // Ground top is y=64 in FlatWorld (grass at 63). A witch
        // dropped from y=67 must settle with feet at 64, and the
        // AddActor position must be that feet y (MoveActorAbsolute
        // in server.rs sends the same feet y; +1.621 was the
        // floating-mobs bug).
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [30.5, 64.0, 0.5]);
        let mut mobs = vec![spawn_mob(2, "witch", [0.5, 67.0, 0.5],
                                      0, false, false, None, None)];
        let events = run_ticks(&mut mobs, &world, &[player], 0, 60);
        assert!((mobs[0].position[1] - 64.0).abs() < 0.01,
                "witch feet on ground: {}", mobs[0].position[1]);
        assert!(mobs[0].on_ground);
        let s = mobs[0].actor_state();
        assert!((s.position.1 - 64.0).abs() < 0.01,
                "actor_state feet y: {}", s.position.1);
        // Every MobMoved broadcast position is feet too.
        for e in &events {
            if let EntityEvent::MobMoved { position, .. } = e {
                assert!(position[1] <= 67.0 && position[1] >= 63.99,
                        "moved y {} is feet, not feet+eye", position[1]);
            }
        }
    }

    #[test]
    fn pig_follows_carrot() {
        let world = FlatWorld::new();
        let mut player = PlayerView::new(1, [7.5, 64.0, 0.5]);
        player.held_item = Some("minecraft:carrot".into());
        let mut mobs = vec![spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        let start = dist(mobs[0].position, player.position);
        run_ticks(&mut mobs, &world, &[player.clone()], 0, 60);
        let end = dist(mobs[0].position, player.position);
        assert!(end < start - 3.0, "pig tempted: {} -> {}", start, end);
        assert!(end >= 1.0, "pig stops near player, dist {}", end);
        // without food the pig does not beeline to the player
        player.held_item = None;
        let mut mobs2 = vec![spawn_mob(3, "pig", [0.5, 64.0, 0.5], 0,
                                       false, false, None, None)];
        run_ticks(&mut mobs2, &world, &[player], 0, 20);
        assert!(dist(mobs2[0].position, [7.5, 64.0, 0.5]) > 4.0);
    }

    #[test]
    fn item_entity_physics_and_pickup_delay() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [0.5, 64.0, 0.5]);
        let mut items = vec![ItemEntity::new(
            10, ItemStack::new("minecraft:dirt", 3, 0),
            [0.5, 67.0, 0.5], [0.0, 0.0, 0.0], 40, 0)];
        let mut pickup_at = None;
        for t in 0..60 {
            let events = tick_item_entities(&mut items, &world,
                                            &[player.clone()]);
            if pickup_at.is_none()
                && events.iter().any(|e| matches!(e,
                    EntityEvent::ItemPickup { .. }))
            {
                pickup_at = Some(t);
            }
        }
        assert!(items[0].on_ground, "item settled");
        assert!((items[0].position[1] - 64.0).abs() < 0.01,
                "item rests on ground: {}", items[0].position[1]);
        let at = pickup_at.expect("pickup eventually offered");
        assert!(at >= 39, "pickup delay honoured, offered at tick {}", at);
    }

    #[test]
    fn pathfinding_around_wall() {
        let mut world = FlatWorld::new();
        // 2-high wall at x=2 spanning z=-2..=2
        for z in -2..=2 {
            for y in [64, 65] {
                world.walls.insert((2, y, z));
            }
        }
        let path = find_path(&world, 0, "zombie", 2, false,
                             [0.5, 64.0, 0.5], [5.5, 64.0, 0.5])
            .expect("path exists around wall");
        assert!(!path.is_empty());
        assert!(path.iter().all(|wp| !(wp[0] > 2.0 && wp[0] < 3.0
                                       && wp[2].abs() < 2.5)),
                "no waypoint through wall: {:?}", path);
        assert!(path.iter().any(|wp| wp[2].abs() >= 2.5),
                "path detours around wall end: {:?}", path);
        let last = path[path.len() - 1];
        assert!(dist_xz(last, [5.5, 64.0, 0.5]) < 1.6,
                "path reaches goal area: {:?}", last);
        // straight line with no wall is short/direct
        let open = FlatWorld::new();
        let p2 = find_path(&open, 0, "zombie", 2, false,
                           [0.5, 64.0, 0.5], [5.5, 64.0, 0.5]).unwrap();
        assert!(p2.iter().all(|wp| wp[2].abs() < 1.0));
    }

    #[test]
    fn damage_knockback_and_death_drops() {
        let ctx = night_ctx(100);
        let mut pig = spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0, false,
                                false, None, None);
        let (dealt, _) = damage_mob(&mut pig, 4.0,
                                    Some(TargetRef::Player(1)), "melee",
                                    Some((0.4, 0.0)), &ctx, None);
        assert_eq!(dealt, 4.0);
        assert_eq!(pig.health, 6.0);
        assert!(pig.velocity[0] > 0.3 && pig.velocity[1] >= 0.35);
        assert!(pig.panic_until > ctx.tick, "passive panics");
        // invulnerability frames: weaker hit inside window ignored
        let (dealt2, _) = damage_mob(&mut pig, 2.0,
                                     Some(TargetRef::Player(1)), "melee",
                                     None, &ctx, None);
        assert_eq!(dealt2, 0.0);
        // killing blow after window: drops + xp for player killer
        let ctx2 = night_ctx(200);
        let (_, events) = damage_mob(&mut pig, 10.0,
                                     Some(TargetRef::Player(1)), "melee",
                                     None, &ctx2, None);
        assert!(pig.dead);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnItem { name, .. }
            if name == "minecraft:porkchop")), "porkchop drop");
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnXp { total, .. } if (1..=3).contains(total))));
    }

    #[test]
    fn spawn_tables_and_caps() {
        // day + light: passive table; night: hostile table
        let day = spawn_types(0, crate::worldgen::BIOME_PLAINS, 15,
                              false, false, false);
        assert!(day.iter().any(|(n, _)| *n == "pig"));
        let night = spawn_types(0, crate::worldgen::BIOME_PLAINS, 4,
                                false, false, false);
        assert!(night.iter().any(|(n, _)| *n == "zombie"));
        let water = spawn_types(0, crate::worldgen::BIOME_OCEAN, 15,
                                false, false, true);
        assert_eq!(water.len(), 3);
        let nether = spawn_types(1, BIOME_CRIMSON_FOREST, 7, true,
                                 false, false);
        assert!(nether.iter().any(|(n, _)| *n == "hoglin"));
        assert!(nether.iter().any(|(n, _)| *n == "blaze"));
    }

    #[test]
    fn bench_200_mobs_single_vs_parallel() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [0.5, 64.0, 0.5]);
        let make = || -> Vec<Mob> {
            (0..200).map(|i| {
                let x = (i % 20) as f64 * 1.5 - 14.0;
                let z = (i / 20) as f64 * 1.5 - 7.0;
                let kind = ["zombie", "skeleton", "spider", "creeper",
                            "pig"][i % 5];
                spawn_mob(1000 + i as i64, kind, [x, 64.0, z], 0,
                          false, false, None, None)
            }).collect()
        };
        let ticks = 40u64;
        // best of 3 rounds (shared CI CPU is noisy)
        let bench = |parallel: bool| -> f64 {
            let mut best = f64::INFINITY;
            for _ in 0..3 {
                let mut mobs = make();
                let t0 = Instant::now();
                for t in 0..ticks {
                    if parallel {
                        tick_mobs(&mut mobs, &world, &[player.clone()],
                                  &night_ctx(t), 0.05);
                    } else {
                        tick_mobs_single(&mut mobs, &world,
                                         &[player.clone()],
                                         &night_ctx(t), 0.05);
                    }
                }
                best = best.min(t0.elapsed().as_secs_f64() * 1000.0
                                / ticks as f64);
            }
            best
        };
        let single_ms = bench(false);
        let par_ms = bench(true);
        let mut mobs = make();
        for t in 0..ticks {
            tick_mobs(&mut mobs, &world, &[player.clone()],
                      &night_ctx(t), 0.05);
        }
        println!("200 mobs tick: single {:.3} ms/tick, parallel {:.3} \
                  ms/tick (rayon threads {})",
                 single_ms, par_ms, rayon::current_num_threads());
        assert!(single_ms > 0.0 && par_ms > 0.0);
        assert!(mobs.iter().any(|m| dist(m.position, [0.5, 64.0, 0.5])
                                   < 20.0));
    }
}
