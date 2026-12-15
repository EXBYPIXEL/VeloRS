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
//! Villager professions/trading/gossip, raids, goal priorities
//! and spawn-cap scaling (bottom of file) are adapted from
//! Horizon (horizon-rust/horizon, LGPL-3.0-or-later) — see the
//! attribution block above that section and NOTICE.md.
//!
//! Mob-AI round (2026-12-15): the goal-selector flag arbitration
//! (MOVE/LOOK/JUMP/TARGET, lower priority pre-empts, non-
//! interruptable goals hold their flags), brain memories with
//! expiry + sensors (nearest hostile / hurt-by / walk target),
//! and the stroll/avoid/sensor structure follow Horizon's
//! `crates/horizon-client/src/mobs/{goals.rs,brain.rs,
//! villager_brain/hostile_sensor.rs,goals/stroll.rs}` (HEAD
//! 0e83be0, read as text only; nothing copied or executed).
//! Rewritten for Bedrock 1.21.50 entities/values in velors'
//! own tick path; LGPL-3.0-or-later, see NOTICE.md.
//!
//! 0.7.0 mob-AI/death round: corpse state (`death_ticks`, ~20
//! ticks of fall-over before RemoveMob + poof, following
//! Horizon's `death_time` model in `mobs/ai.rs`), single hurt
//! trigger with health-sync data for the server's
//! UpdateAttributes packet, concurrent Float/LookAt goals in
//! the selector, brain memories that are actually read
//! (walk/look/hurt-by/attack target, villager POIs), villager
//! bed/bell/sleep/farming/breeding/gossip sharing, owner /
//! tame / sit / saddle / lead / ride state, conversions
//! (piglin/hoglin zombify, zombie->drowned, husk->zombie,
//! skeleton->stray, villager->zombie villager, curing,
//! lightning), illager patrols + wandering trader spawners,
//! loot pickup, and per-mob specials. Adapted from Horizon
//! (LGPL-3.0-or-later) goal/brain structure and vanilla
//! values, rewritten for Bedrock; see NOTICE.md.
//!
//! 072 mob/items round (2026-12-15): Looting + player-credit
//! loot/XP, environmental block damage (cactus/berry/magma/
//! campfire/wither-rose/powder-snow freeze/suffocation/drowning/
//! void), status-effect completeness (instant/absorption/fire
//! resistance/invisibility/levitation/slow-falling/water-breathing,
//! vanilla poison/wither/regen intervals), despawn guards, and
//! interact completeness (sheep dye, snow-golem/bogged shear,
//! mooshroom/goat milk + stew, armadillo brush, horse/wolf armor,
//! llama carpet, bucket-catch). Horizon clone was not on disk this
//! round (/tmp/horizon empty; a fresh clone failed the execution-
//! risk check, read as text only, nothing executed/copied);
//! Pumpkin (GPL) used as behaviour/value reference only. Values
//! are vanilla Bedrock 1.21.50, harmonized — not a transplant.
//!
//! 071 mob-AI round (2026-12-15, Horizon HEAD 350c892 read as
//! text only, LGPL-3.0-or-later): visibility-scaled detection
//! (mob heads, `mobs/visibility.rs`), nearest-villager prey
//! selection, hazard-guarded direct steering + need-based A*
//! token priority (navigation reuse, `mobs/nav.rs`), safe
//! staggered ranged strafe, melee circling during attack
//! cooldown, grazer + villager POI stroll (`goals/stroll.rs`
//! interval model), persistent repellent flee memories and a
//! cached panic flee target. Adapted/rewritten for Bedrock
//! 1.21.50; see NOTICE.md / HORIZON_MOB_AI.md.
//!
//! 072 TNT round (2026-12-15): primed TNT is a real entity again
//! (EXBY: no explosion animation — `server::prime_tnt` removed the
//! block and queued an invisible timer, so no actor ever spawned).
//! [`prime_tnt_entity`] / `spawn_mob("tnt", .., size = fuse)` create
//! the actor; [`tick_one_mob`] counts the 80-tick fuse down with
//! vanilla gravity/drag/bounce, smoke particles and per-tick
//! metadata (IGNITED flag, FUSE_LENGTH remaining, scale pulsation
//! in the last 10 ticks — the client white-flash is driven by
//! ignited+fuse), then emits RemoveMob + Explode(power 4).
//! [`explode`] is now the vanilla ray model (16^3 shell rays,
//! blast-resistance decay, water shielding, exposure-scaled
//! damage): TNT blocks caught in the blast chain-prime with a
//! random 10..=29 tick fuse instead of dropping, other blocks drop
//! with chance 1/power, and primed TNT in the blast is pushed, not
//! damaged. Server/packet hooks: PARALLEL_NOTES 072-tnt.
//!
//! 072 mob-AI-deep round (2026-12-15, EXBY: skeletons dumb,
//! creeper no explosion animation, environmental damage far
//! above vanilla): skeleton/stray/bogged/illusioner now draw
//! the bow for 20 ticks with using-item metadata before the
//! first shot (no instant shot on sight), require continuous
//! eye-to-chest line of sight, strafe in a 4..12 band instead
//! of fleeing inside 7, and lead targets by projectile flight
//! time; pillagers charge the crossbow 25 ticks. Creeper fuse
//! keeps swelling while the target stays within 7 blocks once
//! primed inside 3 (vanilla SwellGoal; it used to defuse in
//! the 3..7 band), defuses 1/tick with metadata resent every
//! tick (swell 19 + old-swell 20 + direction 21 + IGNITED
//! flag), hiss only on prime, flint-ignited creepers cannot
//! defuse and explode with no target. Explosion exposure now
//! raycasts against any solid block (was: only blast
//! resistance >= 100, so a stone wall gave no protection) and
//! damage distance is feet-to-centre like vanilla. Mob
//! environmental damage audited to the vanilla table in
//! [`env_damage_spec`] (shared player hook): lava no longer
//! stacks with on-fire damage, cactus contact is a real AABB
//! overlap, fall damage uses ceil(dist-3) with landing-block
//! reductions. Horizon clone on disk this round is a sparse
//! top-level checkout only (README/LICENSE read as text; no
//! crates/, nothing executed or copied) — goal/brain structure
//! follows the Horizon model documented above, values are
//! vanilla Bedrock 1.21.50, harmonized, not a transplant;
//! LGPL-3.0-or-later, see NOTICE.md.
//!
//! Wave-2 lane B (2026-12-15): breeze (Bedrock 16-block range,
//! 30-tick cooldown, 1/1/1.5 wind-charge damage, leap physics,
//! projectile deflection, fall immunity), wind burst (was a
//! power-0 explosion = sound only; now knockback-only burst),
//! creaking (heart-linked invulnerability + resin marker,
//! 60-degree freeze cone, 32-block leash, dawn despawn),
//! villager Bedrock trade demand (2*uses-maxUses), reputation
//! price (positive-only discount), hero discount, restock
//! bed-link, bed POI name fix (`minecraft:bed`, not `*_bed`),
//! iron-golem village spawn rule helper (Bedrock, no Java
//! panic summon), wandering-trader pale-garden offers.
//! Horizon trial/creaking shape adapted, LGPL-3.0-or-later;
//! Bedrock values win. Wiring: PARALLEL_NOTES 072-wave2-B.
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
use crate::packets::{
    max_stack_size, mob_armor_equipment_packet, mob_equipment_raw,
    ActorState, ItemEntityState, ItemStack,
};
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
pub const PATH_BUDGET: usize = 12;
/// A* node cap (Python `_mob_path`).
pub const PATH_NODE_CAP: usize = 768;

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

/// All mob definitions (34 original + full vanilla roster). The original 23 are exact from Python
/// `MOB_DEFS`; Phase D added the vanilla variants that spawn
/// equipment / biome variants need (husk, drowned, stray, wither
/// skeleton, zombified piglin, pillager, magma cube) with wiki
/// health/damage/speed values.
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
    // --- Phase D vanilla variants ---
    mob("husk", 20.0, 2.35, [2.0, 3.0, 4.0], (5, 5), C::Hostile, B::Melee,
        0.6, 1.95, 35.0,
        &[drop("minecraft:rotten_flesh", 0, 2, 1.0, None),
          drop("minecraft:iron_ingot", 1, 1, 0.025, None),
          drop("minecraft:carrot", 1, 1, 0.025, None),
          drop("minecraft:potato", 1, 1, 0.025, None)], &[],
        false, false, false), // husks do not burn in daylight
    mob("drowned", 20.0, 2.35, [2.0, 3.0, 4.0], (5, 5), C::Hostile, B::Melee,
        0.6, 1.95, 35.0,
        &[drop("minecraft:rotten_flesh", 0, 2, 1.0, None),
          drop("minecraft:copper_ingot", 1, 1, 0.11, None),
          drop("minecraft:gold_ingot", 1, 1, 0.025, None)], &[],
        true, false, false),
    mob("stray", 20.0, 2.5, [2.0, 2.0, 2.0], (5, 5), C::Hostile, B::Ranged,
        0.6, 1.99, 16.0,
        &[drop("minecraft:bone", 0, 2, 1.0, None),
          drop("minecraft:arrow", 0, 2, 1.0, None)], &[],
        true, false, false),
    mob("wither_skeleton", 20.0, 2.5, [4.0, 5.0, 9.0], (5, 5),
        C::Hostile, B::Melee, 0.7, 2.4, 16.0,
        &[drop("minecraft:coal", 0, 1, 1.0, None),
          drop("minecraft:bone", 0, 2, 1.0, None),
          drop("minecraft:wither_skeleton_skull", 1, 1, 0.025, None)],
        &[], false, false, true),
    mob("zombified_piglin", 20.0, 2.35, [5.0, 9.0, 13.0], (5, 5),
        C::Neutral, B::Melee, 0.6, 1.95, 35.0,
        &[drop("minecraft:rotten_flesh", 0, 1, 1.0, None),
          drop("minecraft:gold_nugget", 0, 1, 1.0, None)], &[],
        false, false, true),
    mob("pillager", 24.0, 2.5, [0.0, 0.0, 0.0], (5, 5), C::Hostile,
        B::Ranged, 0.6, 1.95, 32.0,
        &[drop("minecraft:arrow", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("magma_cube", 16.0, 1.6, [3.0, 4.0, 6.0], (4, 4), C::Hostile,
        B::Slime, 1.02, 1.02, 16.0,
        &[drop("minecraft:magma_cream", 0, 1, 1.0, None)], &[],
        false, false, true),
    // --- raid mobs (Horizon raid.rs RaiderType; Bedrock values) ---
    mob("vindicator", 24.0, 2.8, [7.0, 13.0, 19.0], (5, 5),
        C::Hostile, B::Melee, 0.6, 1.95, 32.0,
        &[drop("minecraft:emerald", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("evocation_illager", 24.0, 2.5, [0.0, 0.0, 0.0], (10, 10),
        C::Hostile, B::Ranged, 0.6, 1.95, 32.0,
        &[drop("minecraft:totem_of_undying", 1, 1, 1.0, None),
          drop("minecraft:emerald", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("ravager", 100.0, 2.6, [7.0, 12.0, 18.0], (20, 20),
        C::Hostile, B::Melee, 1.95, 2.2, 32.0,
        &[drop("minecraft:saddle", 1, 1, 1.0, None)], &[],
        false, false, false),
    mob("vex", 16.0, 3.2, [5.0, 9.0, 13.0], (3, 3),
        C::Hostile, B::Melee, 0.4, 0.8, 32.0, &[], &[],
        false, true, false),
    // --- full vanilla roster (2026-12-15 mob-AI round) ---
    // Bedrock 1.21.50 health/damage/size values (wiki); speeds are
    // blocks/s approximations of the vanilla movement attribute.
    // Before this, every mob below fell into the generic-gravity
    // path in tick_one_mob: summoned, rendered, and brain-dead.
    mob("mooshroom", 10.0, 1.8, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.9, 1.4, 16.0,
        &[drop("minecraft:beef", 1, 3, 1.0, Some("minecraft:cooked_beef")),
          drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:wheat"], false, false, false),
    mob("horse", 30.0, 5.5, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 1.4, 1.6, 16.0,
        &[drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:golden_carrot", "minecraft:golden_apple",
          "minecraft:apple", "minecraft:hay_block"],
        false, false, false),
    mob("donkey", 30.0, 4.5, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 1.4, 1.5, 16.0,
        &[drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:golden_carrot", "minecraft:golden_apple"],
        false, false, false),
    mob("mule", 30.0, 4.5, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 1.4, 1.6, 16.0,
        &[drop("minecraft:leather", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("skeleton_horse", 15.0, 5.5, [0.0, 0.0, 0.0], (1, 3),
        C::Passive, B::Animal, 1.4, 1.6, 16.0,
        &[drop("minecraft:bone", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("zombie_horse", 15.0, 5.5, [0.0, 0.0, 0.0], (1, 3),
        C::Passive, B::Animal, 1.4, 1.6, 16.0,
        &[drop("minecraft:rotten_flesh", 0, 2, 1.0, None)], &[],
        true, false, false),
    mob("llama", 30.0, 3.2, [1.0, 1.0, 1.0], (1, 3), C::Neutral,
        B::Ranged, 0.9, 1.87, 16.0,
        &[drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:hay_block"], false, false, false),
    mob("trader_llama", 30.0, 3.2, [1.0, 1.0, 1.0], (1, 3),
        C::Neutral, B::Ranged, 0.9, 1.87, 16.0,
        &[drop("minecraft:leather", 0, 2, 1.0, None)],
        &["minecraft:hay_block"], false, false, false),
    mob("wandering_trader", 20.0, 2.0, [0.0, 0.0, 0.0], (0, 0),
        C::Passive, B::Animal, 0.6, 1.95, 32.0, &[], &[],
        false, false, false),
    mob("cat", 10.0, 3.0, [3.0, 3.0, 3.0], (1, 3), C::Passive,
        B::Animal, 0.6, 0.7, 16.0,
        &[drop("minecraft:string", 0, 2, 1.0, None)],
        &["minecraft:cod", "minecraft:salmon"], false, false, false),
    mob("ocelot", 10.0, 3.2, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.6, 0.7, 16.0, &[],
        &["minecraft:cod", "minecraft:salmon"], false, false, false),
    mob("wolf", 20.0, 3.4, [3.0, 4.0, 6.0], (1, 3), C::Neutral,
        B::Melee, 0.6, 0.85, 16.0, &[],
        &["minecraft:bone"], false, false, false),
    mob("fox", 10.0, 3.4, [2.0, 2.0, 3.0], (1, 3), C::Passive,
        B::Animal, 0.6, 0.7, 16.0, &[],
        &["minecraft:sweet_berries", "minecraft:glow_berries"],
        false, false, false),
    mob("bee", 10.0, 3.0, [2.0, 2.0, 3.0], (1, 3), C::Neutral,
        B::Melee, 0.7, 0.6, 16.0, &[],
        &["minecraft:dandelion", "minecraft:poppy"],
        false, true, false),
    mob("parrot", 6.0, 3.0, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.5, 0.9, 16.0,
        &[drop("minecraft:feather", 1, 2, 1.0, None)],
        &["minecraft:wheat_seeds", "minecraft:melon_seeds",
          "minecraft:pumpkin_seeds", "minecraft:beetroot_seeds"],
        false, true, false),
    mob("bat", 6.0, 3.0, [0.0, 0.0, 0.0], (0, 0), C::Passive,
        B::Animal, 0.5, 0.9, 16.0, &[], &[], false, true, false),
    mob("panda", 20.0, 2.2, [4.0, 6.0, 9.0], (1, 3), C::Neutral,
        B::Animal, 1.3, 1.25, 16.0,
        &[drop("minecraft:bamboo", 0, 2, 1.0, None)],
        &["minecraft:bamboo"], false, false, false),
    mob("polar_bear", 30.0, 3.0, [4.0, 6.0, 9.0], (1, 3), C::Neutral,
        B::Melee, 1.4, 1.4, 16.0,
        &[drop("minecraft:cod", 0, 2, 1.0, Some("minecraft:cooked_cod"))],
        &[], false, false, false),
    mob("goat", 10.0, 3.0, [1.0, 2.0, 3.0], (1, 3), C::Neutral,
        B::Melee, 0.9, 1.3, 16.0, &[],
        &["minecraft:wheat"], false, false, false),
    mob("frog", 10.0, 2.4, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.5, 0.5, 16.0, &[],
        &["minecraft:slime_ball"], false, false, false),
    mob("tadpole", 6.0, 1.6, [0.0, 0.0, 0.0], (1, 3),
        C::WaterAmbient, B::Swim, 0.4, 0.3, 16.0, &[], &[],
        false, false, false),
    mob("axolotl", 14.0, 2.4, [2.0, 2.0, 2.0], (1, 3), C::Passive,
        B::Swim, 0.75, 0.42, 16.0, &[],
        &["minecraft:tropical_fish_bucket"], false, false, false),
    mob("allay", 20.0, 3.0, [0.0, 0.0, 0.0], (0, 0), C::Passive,
        B::Animal, 0.35, 0.6, 16.0, &[], &[], false, true, false),
    mob("camel", 32.0, 4.0, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.9, 2.375, 16.0, &[],
        &["minecraft:cactus"], false, false, false),
    mob("sniffer", 14.0, 2.0, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 1.9, 1.75, 16.0, &[],
        &["minecraft:torchflower_seeds"], false, false, false),
    mob("armadillo", 12.0, 2.2, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.7, 0.65, 16.0, &[],
        &["minecraft:spider_eye"], false, false, false),
    mob("turtle", 30.0, 1.2, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 1.2, 0.4, 16.0,
        &[drop("minecraft:seagrass", 0, 2, 1.0, None)],
        &["minecraft:seagrass"], false, false, false),
    mob("dolphin", 10.0, 4.0, [2.0, 3.0, 4.0], (1, 3), C::Neutral,
        B::Swim, 0.9, 0.6, 16.0,
        &[drop("minecraft:cod", 0, 1, 1.0, Some("minecraft:cooked_cod"))],
        &["minecraft:cod", "minecraft:salmon"], false, false, false),
    mob("glow_squid", 10.0, 1.6, [0.0, 0.0, 0.0], (1, 3), C::Water,
        B::Swim, 0.8, 0.8, 16.0,
        &[drop("minecraft:glow_ink_sac", 1, 3, 1.0, None)], &[],
        false, false, false),
    mob("tropical_fish", 3.0, 1.8, [0.0, 0.0, 0.0], (1, 2),
        C::WaterAmbient, B::Swim, 0.5, 0.4, 16.0,
        &[drop("minecraft:tropical_fish", 1, 1, 1.0, None)], &[],
        false, false, false),
    mob("pufferfish", 3.0, 1.6, [1.0, 2.0, 3.0], (1, 2),
        C::WaterAmbient, B::Swim, 0.7, 0.7, 16.0,
        &[drop("minecraft:pufferfish", 1, 1, 1.0, None)], &[],
        false, false, false),
    mob("strider", 20.0, 2.4, [0.0, 0.0, 0.0], (1, 3), C::Passive,
        B::Animal, 0.9, 1.7, 16.0,
        &[drop("minecraft:string", 2, 5, 1.0, None)],
        &["minecraft:warped_fungus"], false, false, true),
    mob("iron_golem", 100.0, 2.5, [7.0, 15.0, 21.0], (0, 0),
        C::Neutral, B::Melee, 1.4, 2.7, 16.0,
        &[drop("minecraft:iron_ingot", 3, 5, 1.0, None),
          drop("minecraft:poppy", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("snow_golem", 4.0, 2.2, [0.0, 0.0, 0.0], (0, 0), C::Passive,
        B::Ranged, 0.7, 1.9, 16.0,
        &[drop("minecraft:snowball", 0, 15, 1.0, None)], &[],
        false, false, false),
    // --- hostile additions ---
    mob("cave_spider", 12.0, 3.4, [2.0, 2.0, 3.0], (5, 5), C::Hostile,
        B::Spider, 0.7, 0.5, 16.0,
        &[drop("minecraft:string", 0, 2, 1.0, None),
          drop("minecraft:spider_eye", 1, 1, 0.33, None)], &[],
        false, false, false),
    mob("zombie_villager", 20.0, 2.35, [2.0, 3.0, 4.0], (5, 5),
        C::Hostile, B::Melee, 0.6, 1.95, 35.0,
        &[drop("minecraft:rotten_flesh", 0, 2, 1.0, None)], &[],
        true, false, false),
    mob("bogged", 16.0, 2.5, [2.0, 2.0, 2.0], (5, 5), C::Hostile,
        B::Ranged, 0.6, 1.99, 16.0,
        &[drop("minecraft:bone", 0, 2, 1.0, None),
          drop("minecraft:arrow", 0, 2, 1.0, None)], &[],
        true, false, false),
    mob("guardian", 30.0, 2.6, [4.0, 6.0, 9.0], (10, 10), C::Hostile,
        B::Ranged, 0.85, 0.85, 16.0,
        &[drop("minecraft:prismarine_shard", 0, 2, 1.0, None),
          drop("minecraft:cod", 0, 1, 1.0, Some("minecraft:cooked_cod"))],
        &[], false, false, false),
    mob("elder_guardian", 80.0, 2.6, [5.0, 8.0, 12.0], (10, 10),
        C::Hostile, B::Ranged, 1.9975, 1.9975, 16.0,
        &[drop("minecraft:wet_sponge", 1, 1, 1.0, None),
          drop("minecraft:prismarine_shard", 0, 2, 1.0, None)], &[],
        false, false, false),
    mob("phantom", 20.0, 3.6, [4.0, 6.0, 9.0], (5, 5), C::Hostile,
        B::Melee, 0.9, 0.5, 64.0,
        &[drop("minecraft:phantom_membrane", 0, 1, 1.0, None)], &[],
        true, true, false),
    mob("piglin_brute", 50.0, 3.2, [7.0, 13.0, 19.0], (20, 20),
        C::Hostile, B::Melee, 0.6, 1.95, 16.0, &[], &[],
        false, false, false),
    mob("zoglin", 40.0, 3.2, [5.0, 8.0, 12.0], (5, 5), C::Hostile,
        B::Melee, 1.4, 1.4, 16.0,
        &[drop("minecraft:rotten_flesh", 1, 3, 1.0, None)], &[],
        false, false, false),
    mob("illusioner", 32.0, 2.5, [0.0, 0.0, 0.0], (5, 5), C::Hostile,
        B::Ranged, 0.6, 1.95, 32.0,
        &[drop("minecraft:emerald", 0, 1, 1.0, None)], &[],
        false, false, false),
    mob("breeze", 30.0, 3.2, [0.0, 0.0, 0.0], (10, 10), C::Hostile,
        B::Ranged, 0.6, 1.77, 24.0,
        &[drop("minecraft:breeze_rod", 1, 2, 1.0, None)], &[],
        false, true, false),
    mob("creaking", 1.0, 2.6, [2.0, 3.0, 4.0], (0, 0), C::Hostile,
        B::Melee, 0.9, 2.7, 32.0, &[], &[], false, false, false),
    mob("warden", 500.0, 3.0, [16.0, 30.0, 45.0], (5, 5), C::Hostile,
        B::Melee, 0.9, 2.9, 16.0,
        &[drop("minecraft:sculk_catalyst", 1, 1, 1.0, None)], &[],
        false, false, false),
    mob("wither", 300.0, 3.0, [0.0, 0.0, 0.0], (50, 50), C::Hostile,
        B::Ranged, 0.9, 3.5, 40.0,
        &[drop("minecraft:nether_star", 1, 1, 1.0, None)], &[],
        false, true, false),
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
        "husk" => "mob.husk",
        "drowned" => "mob.drowned",
        "stray" => "mob.stray",
        "wither_skeleton" => "mob.wither_skeleton",
        "zombified_piglin" => "mob.zombiepig",
        "pillager" => "mob.pillager",
        "magma_cube" => "mob.magmacube",
        "cod" | "salmon" => "mob.fish",
        "wolf" => "mob.wolf", "cat" => "mob.cat",
        "ocelot" => "mob.ocelot", "fox" => "mob.fox",
        "bee" => "mob.bee", "horse" | "donkey" | "mule" => "mob.horse",
        "llama" | "trader_llama" => "mob.llama",
        "iron_golem" => "mob.irongolem",
        "snow_golem" => "mob.snowgolem",
        "guardian" | "elder_guardian" => "mob.guardian",
        "phantom" => "mob.phantom", "warden" => "mob.warden",
        "wither" => "mob.wither", "breeze" => "mob.breeze",
        "frog" => "mob.frog", "axolotl" => "mob.axolotl",
        "allay" => "mob.allay", "camel" => "mob.camel",
        "goat" => "mob.goat", "panda" => "mob.panda",
        "polar_bear" => "mob.polarbear", "dolphin" => "mob.dolphin",
        "turtle" => "mob.turtle", "parrot" => "mob.parrot",
        "bat" => "mob.bat", "mooshroom" => "mob.mooshroom",
        "cave_spider" => "mob.spider",
        "zombie_villager" => "mob.zombie_villager",
        "bogged" => "mob.bogged", "piglin_brute" => "mob.piglin_brute",
        "zoglin" => "mob.zoglin", "creaking" => "mob.creaking",
        "armadillo" => "mob.armadillo", "sniffer" => "mob.sniffer",
        "strider" => "mob.strider", "glow_squid" => "mob.glow_squid",
        "wandering_trader" => "mob.wanderingtrader",
        "vindicator" => "mob.vindicator",
        "evocation_illager" => "mob.evocation_illager",
        "ravager" => "mob.ravager", "vex" => "mob.vex",
        "skeleton_horse" => "mob.skeletonhorse",
        "zombie_horse" => "mob.zombiehorse",
        "tadpole" => "mob.tadpole",
        "tropical_fish" => "mob.fish",
        "pufferfish" => "mob.pufferfish",
        "illusioner" => "mob.illusioner",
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
    /// Enchantments on the held item (name, level): melee enchants
    /// (sharpness/smite/bane/knockback/fire aspect) apply in
    /// player_attack_mob. Filled by player::Player::view.
    pub held_enchants: Vec<(String, i32)>,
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
            held_enchants: Vec::new(),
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
    /// Single hurt trigger (ActorEvent 2) AND health-sync point:
    /// the server reads the mob's current health/max (see
    /// [`Mob::health_sync`]) and broadcasts UpdateAttributes for
    /// the mob alongside the hurt event. Emitted exactly once
    /// per landed hit; the old duplicate raw ActorEvent 2 is
    /// gone. Heals ride `MobMetadataDirty` (same health sync).
    MobHurt { id: i64 },
    /// Death started: health is 0, ActorEvent 3 + drops/XP were
    /// already emitted, and the corpse stays in the mob list
    /// for [`DEATH_TICKS`] ticks (fall-over animation) before
    /// `RemoveMob`. Server must NOT reap `dead` mobs until
    /// [`Mob::is_removable`].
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
    /// Lingering potion landed: server spawns a shrinking cloud
    /// (items::LingeringCloud) applying the effect periodically.
    LingeringCloud { position: DVec3, dimension: i32,
                     name: String, amplifier: i32, ticks: i64 },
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Goal {
    Idle,
    Panic,
    Fuse,
    Wander,
    Combat,
    Tempt,
    Love,
    Flee,
    /// Vanilla FloatGoal: concurrent JUMP-flag goal, land mobs
    /// swim up / bob at the surface instead of sinking.
    Float,
    /// Concurrent LOOK-flag goal: head tracks a nearby player
    /// or the combat target while MOVE goals run.
    LookAt,
    /// Follow owner (tamed) / parent (baby).
    Follow,
    /// Villager sleeping in a claimed bed / bat hanging.
    Sleep,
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
            Goal::Float => "float",
            Goal::LookAt => "look_at",
            Goal::Follow => "follow",
            Goal::Sleep => "sleep",
        }
    }
}

/// Corpse duration in ticks between ActorEvent 3 (death) and
/// RemoveMob: the client plays the fall-over death animation
/// over ~20 ticks (Horizon `death_time` counts to 20; Bedrock
/// vanilla corpse lifetime, verify on phone).
pub const DEATH_TICKS: u32 = 20;

// ---------------------------------------------------------------------------
// Brain memories + goal-selector arbitration.
//
// Structure adapted from Horizon (LGPL-3.0-or-later, HEAD 0e83be0,
// read as text): `mobs/brain.rs` (memories with expiry, forgotten
// at tick start; walk targets; activity schedules) and
// `mobs/goals.rs` `GoalSelector::tick` (a running goal that can no
// longer continue stops; a candidate starts only if every flag it
// needs is free or held by an interruptable lower-priority goal,
// which it then stops). Rewritten for velors' Goal enum and
// Bedrock mobs; sensors below write the memories the decision
// code reads (villager/golem nearest-hostile, warden/bee anger,
// golem-summon cooldown), so this is live state, not decoration.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct BrainMemory {
    pub target: Option<TargetRef>,
    pub pos: Option<DVec3>,
    pub expires: u64,
    /// Scalar payload (food points, anger snapshot, POI kind…).
    pub value: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Brain {
    pub memories: HashMap<&'static str, BrainMemory>,
    /// Warden anger (0..150, hostile at >=80) / bee anger ticks.
    pub anger: i32,
    pub activity: &'static str,
}
impl Brain {
    pub fn set(&mut self, name: &'static str, target: Option<TargetRef>,
               pos: Option<DVec3>, now: u64, ttl: u64) {
        self.set_value(name, target, pos, now, ttl, 0);
    }
    pub fn set_value(&mut self, name: &'static str,
                     target: Option<TargetRef>, pos: Option<DVec3>,
                     now: u64, ttl: u64, value: i32) {
        self.memories.insert(name, BrainMemory {
            target, pos, expires: now + ttl, value });
    }
    pub fn has(&self, name: &str, now: u64) -> bool {
        self.get(name, now).is_some()
    }
    pub fn get(&self, name: &str, now: u64) -> Option<BrainMemory> {
        self.memories.get(name).copied()
            .filter(|m| now <= m.expires)
    }
    pub fn erase(&mut self, name: &str) {
        self.memories.remove(name);
    }
    /// `Brain.forgetOutdatedMemories`, once per tick.
    pub fn forget_outdated(&mut self, now: u64) {
        self.memories.retain(|_, m| now <= m.expires);
    }
}

/// One candidate goal for [`GoalSelector::tick`].
#[derive(Clone, Copy, Debug)]
pub struct GoalCandidate {
    pub goal: Goal,
    pub priority: i32,
    pub flags: u8,
    pub interruptable: bool,
    pub can_use: bool,
    pub can_continue: bool,
}

/// Vanilla/Horizon goal arbitration over MOVE/LOOK/JUMP/TARGET
/// flag locks. Lower priority number wins; a non-interruptable
/// running goal (creeper swell) holds its flags against all
/// lower-priority candidates.
#[derive(Clone, Debug, Default)]
pub struct GoalSelector {
    pub running: Vec<GoalCandidate>,
    pub locked: [Option<Goal>; 4],
    pub disabled: u8,
}
impl GoalSelector {
    pub fn is_running(&self, goal: Goal) -> bool {
        self.running.iter().any(|g| g.goal == goal)
    }
    /// Arbitrate one tick. Returns goals that started this tick.
    pub fn tick(&mut self, candidates: &[GoalCandidate]) -> Vec<Goal> {
        // Stop running goals that can no longer continue (or whose
        // flags were disabled), freeing their locks.
        let cont: HashMap<Goal, bool> = candidates.iter()
            .map(|c| (c.goal, c.can_continue)).collect();
        self.running.retain(|g| {
            g.flags & self.disabled == 0
                && cont.get(&g.goal).copied().unwrap_or(false)
        });
        let running_goals: Vec<Goal> =
            self.running.iter().map(|g| g.goal).collect();
        for slot in &mut self.locked {
            if let Some(g) = *slot {
                if !running_goals.contains(&g) {
                    *slot = None;
                }
            }
        }
        let mut started = Vec::new();
        for cand in candidates {
            if self.is_running(cand.goal) || !cand.can_use
                || cand.flags & self.disabled != 0
            {
                continue;
            }
            // Every needed flag must be free, or held by an
            // interruptable goal of strictly lower priority.
            let replaceable = (0..4)
                .filter(|b| cand.flags & (1 << b) != 0)
                .all(|b| match self.locked[b] {
                    None => true,
                    Some(holder) => self.running.iter()
                        .find(|g| g.goal == holder)
                        .map(|g| g.interruptable
                             && cand.priority < g.priority)
                        .unwrap_or(true),
                });
            if !replaceable {
                continue;
            }
            for b in 0..4 {
                if cand.flags & (1 << b) != 0 {
                    if let Some(holder) = self.locked[b] {
                        self.running.retain(|g| g.goal != holder);
                    }
                    self.locked[b] = Some(cand.goal);
                }
            }
            self.running.push(*cand);
            started.push(cand.goal);
        }
        started
    }
    pub fn stop_all(&mut self) {
        self.running.clear();
        self.locked = [None; 4];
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
    /// Corpse age in ticks once `dead` (0 on the death tick,
    /// counts to [`DEATH_TICKS`], then RemoveMob is emitted).
    /// Instant removals (despawn/peaceful/creeper explosion)
    /// set this to DEATH_TICKS so [`Mob::is_removable`] holds.
    pub death_ticks: u32,
    pub dimension: i32,
    pub no_gravity: bool,
    // --- AI state ---
    pub target: Option<TargetRef>,
    pub goal: Goal,
    pub path: Option<Vec<DVec3>>,
    pub path_index: usize,
    /// Goal the cached `path` was computed for; repathing is
    /// skipped while the goal stays near it (Horizon navigation
    /// keeps a valid path instead of recomputing every few ticks,
    /// which starved the shared A* budget and left most mobs
    /// steering straight into walls).
    pub path_goal: Option<DVec3>,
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
    /// Spawn equipment (Phase D): held item + armor
    /// [helmet, chestplate, leggings, boots], broadcast with
    /// MobEquipment / MobArmourEquipment after AddActor.
    pub held_item: Option<String>,
    pub armor: [Option<String>; 4],
    /// Vanilla knockback resistance 0..1 (zombies 0-0.05,
    /// hoglin 0.6); also sent as the actor attribute.
    pub knockback_resistance: f64,
    pub can_pick_up_loot: bool,
    /// Paper target-goal memory (`mustSee` / unseen ticks): last
    /// tick the current target was actually visible and where it
    /// was then. Mobs chase the last known position, not through
    /// walls, and forget the target after the memory window.
    pub target_last_seen: u64,
    pub target_last_known: Option<DVec3>,
    /// Vehicle state (boat/minecart): runtime id of the controlling
    /// rider, if any. Physics + seat sync live in server.rs
    /// (`tick_vehicles`); the generic gravity tick skips vehicles.
    pub rider_id: Option<i64>,
    /// Painting/item-frame attachment: block face clicked at
    /// placement (2 north, 3 south, 4 west, 5 east, 0 down,
    /// 1 up), -1 = not attached. Attached entities never fall.
    pub attached_face: i32,
    /// Painting motive title (AddPainting), empty for others.
    pub motive: String,
    /// Item frame displayed item (name, meta, rotation 0-7).
    pub displayed_item: Option<(String, u32, i32)>,
    /// Owner player runtime id (tamed wolf/cat/parrot/allay,
    /// broken horse family, camel). None = wild.
    pub owner: Option<i64>,
    /// Sitting (tamed wolf/cat, camel, fox/armadillo rest).
    pub sitting: bool,
    pub saddled: bool,
    /// Player runtime id holding the lead, if leashed.
    pub leashed_by: Option<i64>,
    /// Donkey/mule/llama chest.
    pub chested: bool,
    /// Wolf/horse armour worn (tag-synced from server items).
    pub armored: bool,
    /// Charged creeper (lightning).
    pub charged: bool,
    /// Horse-family temper 0..100 (breaking progress).
    pub temper: i32,
    /// Individual speed multiplier (horse variance, 1.0 norm).
    pub move_speed_mult: f64,
    /// Horse jump strength 0.4..1.0 (ride physics, server).
    pub jump_strength: f64,
    /// Ticks accumulated toward a conversion (zombify/drown/
    /// stray/cure); 0 = not converting.
    pub conversion_ticks: i64,
    /// Weakness effect ticks (zombie-villager curing gate).
    pub weakness_ticks: i64,
    /// Bee carrying nectar back to a hive.
    pub has_nectar: bool,
    /// 072: Looting level of the last player weapon that hit this
    /// mob (set by player_attack_mob; server hook for projectile/
    /// direct damage paths in PARALLEL_NOTES 072).
    pub looting_level: i32,
    /// 072: tick until which a player is credited for loot/XP
    /// (vanilla lastHurtByPlayer window, 100 ticks).
    pub player_credit_until: u64,
    /// 072: powder-snow freeze timer (0..=140, damage at full).
    pub freeze_ticks: i64,
    /// 072: absorption hearts pool (absorbs damage before health).
    pub absorption: f64,
    /// Dinnerbone/Grumm name easter egg state.
    pub upside_down: bool,
    /// Villager profession/trades/gossip (villagers only).
    pub villager: Option<VillagerState>,
    /// Brain memories/sensors/anger (Horizon-style, see above).
    pub brain: Brain,
    /// Goal-selector flag locks for the running goal set.
    pub selector: GoalSelector,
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
        // Primed TNT counts DOWN from the vanilla 80-tick fuse
        // (creeper fuse counts up; the two never share a mob).
        let fuse = if short == "tnt" { TNT_FUSE_TICKS } else { 0 };
        let mut color = 0;
        if short == "sheep" && rng.chance(0.18) {
            color = *rng.choice(&[7, 8, 12, 15, 6]);
        }
        // Wall-attached / static object entities never fall
        // (vanilla painting, item frame, end crystal). Boats and
        // minecarts keep gravity but are ticked by the vehicle
        // physics in server.rs, not the generic gravity path.
        let no_gravity = matches!(
            short.as_str(),
            "painting" | "item_frame" | "glow_item_frame"
                | "end_crystal" | "ender_crystal");
        let villager = if matches!(short.as_str(),
            "villager" | "zombie_villager" | "wandering_trader")
        {
            let mut state = VillagerState::default();
            state.trade_seed = rng.next_u64();
            state.skin_id = crate::packets::villager_skin_id_for_seed(
                state.trade_seed, short == "zombie_villager");
            if short == "wandering_trader" {
                state.profession = "wandering_trader";
                state.refresh_offers();
            }
            Some(state)
        } else {
            None
        };
        // Individual variance: horse-family health/speed/jump
        // and cosmetic variants (cat/fox/parrot/axolotl/frog/
        // panda/llama/horse coat) rolled once at spawn.
        let variant = match short.as_str() {
            "cat" => rng.randint(0, 10),
            "parrot" => rng.randint(0, 4),
            "axolotl" => rng.randint(0, 4),
            "frog" => rng.randint(0, 2),
            "panda" => rng.randint(0, 6),
            "fox" => if rng.chance(0.05) { 1 } else { 0 },
            "horse" => rng.randint(0, 6),
            "llama" | "trader_llama" => rng.randint(0, 3),
            "mooshroom" => if rng.chance(0.0001) { 1 } else { 0 },
            _ => 0,
        };
        let (move_speed_mult, jump_strength) =
            if matches!(short.as_str(),
                        "horse" | "donkey" | "mule" | "camel")
            {
                // Speed/jump vary per individual; health
                // variance rolls on natural spawn (below).
                (rng.uniform(0.8, 1.35), rng.uniform(0.4, 1.0))
            } else {
                (1.0, 0.7)
            };
        Mob {
            runtime_id, kind, short, position,
            velocity: [0.0; 3],
            health: max_health, max_health,
            yaw, pitch: 0.0, head_yaw: yaw,
            age: 0, on_ground: false, custom_name: None,
            tags: HashSet::new(), team: None, dead: false,
            death_ticks: 0, dimension,
            no_gravity, target: None, goal: Goal::Idle,
            path: None, path_index: 0, path_goal: None, repath_tick: 0,
            wander_target: None, idle_until: 0,
            attack_cooldown: 0, shoot_cooldown: 0, fuse,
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
            air_ticks: 0, despawn_idle: 0, variant, jump_cooldown: 0,
            los_until: 0, los_result: false, los_goal: None,
            held_item: None, armor: [None, None, None, None],
            knockback_resistance: 0.0, can_pick_up_loot: false,
            target_last_seen: 0, target_last_known: None,
            rider_id: None, attached_face: -1, motive: String::new(),
            displayed_item: None,
            owner: None, sitting: false, saddled: false,
            leashed_by: None, chested: false, armored: false,
            charged: false, temper: 0, move_speed_mult,
            jump_strength, conversion_ticks: 0, weakness_ticks: 0,
            has_nectar: false, upside_down: false,
            looting_level: 0, player_credit_until: 0,
            freeze_ticks: 0, absorption: 0.0,
            villager,
            brain: Brain::default(),
            selector: GoalSelector::default(),
            rng, path_token: false,
        }
    }

    pub fn def(&self) -> Option<&'static MobDef> {
        mob_def(&self.short)
    }
    pub fn is_mob(&self) -> bool {
        self.def().is_some()
    }
    /// Dead but still present as a corpse playing the death
    /// animation: non-targetable, non-colliding, no AI.
    pub fn is_corpse(&self) -> bool {
        self.dead && self.death_ticks < DEATH_TICKS
    }
    /// Server reap gate: only remove the mob (RemoveActor)
    /// once the corpse has finished, or for instant removals.
    pub fn is_removable(&self) -> bool {
        self.dead && self.death_ticks >= DEATH_TICKS
    }
    pub fn is_tamed(&self) -> bool {
        self.owner.is_some() || self.tags.contains("velors:tamed")
    }
    /// Health attribute triple (min, current, max) for the
    /// server's mob UpdateAttributes packet, sent on MobHurt /
    /// MobMetadataDirty / MobDied. Current is clamped to
    /// [0, max] so the client death state matches the corpse.
    pub fn health_sync(&self) -> (f32, f32, f32) {
        (0.0,
         self.health.clamp(0.0, self.max_health) as f32,
         self.max_health as f32)
    }
    /// All actor attributes (name, min, current, max) for
    /// UpdateAttributes: health + movement/follow/knockback,
    /// mirroring the AddActor set in [`Mob::actor_state`].
    pub fn attribute_sync(&self)
        -> Vec<(&'static str, f32, f32, f32)>
    {
        let mut out = vec![{
            let (min, cur, max) = self.health_sync();
            ("minecraft:health", min, cur, max)
        }];
        if let Some(d) = self.def() {
            out.push(("minecraft:movement", 0.0,
                      (d.speed * self.move_speed_mult / 43.17) as f32,
                      3.4e38));
            out.push(("minecraft:follow_range", 0.0,
                      d.follow as f32, 2048.0));
            out.push(("minecraft:knockback_resistance", 0.0,
                      self.knockback_resistance as f32, 1.0));
        }
        out
    }
    pub fn width(&self) -> f64 {
        self.def().map(|d| d.width).unwrap_or(0.6) * self.scale
    }
    pub fn height(&self) -> f64 {
        self.def().map(|d| d.height).unwrap_or(1.8) * self.scale
    }

    /// MobEquipment + MobArmourEquipment packets for this mob's
    /// spawn equipment, sent right after AddActor (empty when the
    /// mob is ungeared). Without these the client renders a
    /// skeleton with no bow and a piglin with empty hands.
    pub fn equipment_packets(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        // Item frame displayed item rides MobEquipment in Bedrock.
        if let Some((name, meta, _)) = &self.displayed_item {
            let stack = ItemStack::new(name.clone(), 1, *meta);
            out.push(mob_equipment_raw(self.runtime_id, Some(&stack),
                                       0, 0, 0));
        }
        if let Some(held) = &self.held_item {
            let stack = ItemStack::new(held.clone(), 1, 0);
            out.push(mob_equipment_raw(self.runtime_id, Some(&stack),
                                       0, 0, 0));
        }
        if self.armor.iter().any(|a| a.is_some()) {
            let armor: [Option<ItemStack>; 4] = std::array::from_fn(
                |i| self.armor[i].as_ref()
                    .map(|n| ItemStack::new(n.clone(), 1, 0)));
            out.push(mob_armor_equipment_packet(self.runtime_id,
                                                &armor));
        }
        out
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
                 (d.unwrap().speed * self.move_speed_mult
                  / 43.17) as f32, 3.4e38),
                ("minecraft:follow_range".into(), 0.0,
                 d.unwrap().follow as f32, 2048.0),
                ("minecraft:knockback_resistance".into(), 0.0,
                 self.knockback_resistance as f32, 1.0),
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

/// Python `spawn_mob`: baby/slime-size/baby-zombie/piglin-variant
/// rules, at normal difficulty for spawn equipment.
pub fn spawn_mob(runtime_id: i64, kind: &str, position: DVec3,
                 dimension: i32, natural: bool, baby: bool,
                 size: Option<i32>, persistent: Option<bool>) -> Mob {
    spawn_mob_difficulty(runtime_id, kind, position, dimension,
                         natural, baby, size, persistent, 2)
}

/// [`spawn_mob`] with the world difficulty (1 easy, 2 normal,
/// 3 hard) driving vanilla geared-mob equipment chances.
#[allow(clippy::too_many_arguments)]
pub fn spawn_mob_difficulty(runtime_id: i64, kind: &str,
                            position: DVec3, dimension: i32,
                            natural: bool, baby: bool,
                            size: Option<i32>,
                            persistent: Option<bool>,
                            difficulty: i32) -> Mob {
    let mut e = Mob::new(runtime_id, kind, position, dimension);
    e.natural = natural;
    e.persistent = persistent.unwrap_or(!natural);
    if baby {
        e.baby = true;
        e.scale = 0.5;
        e.growth = 0;
    }
    if e.short == "slime" || e.short == "magma_cube" {
        e.size = size.unwrap_or_else(|| *e.rng.choice(&[1, 2, 2, 4]));
        e.scale = e.size as f64 * 0.51;
        e.max_health = (e.size * e.size) as f64;
        e.health = e.max_health;
    }
    if matches!(e.short.as_str(), "zombie" | "husk" | "drowned")
        && natural && e.rng.chance(0.05)
    {
        e.baby = true;
        e.scale = 0.5;
        // Chicken jockey chance: server hook spawns the chicken
        // and links the rider (SetActorLink).
        if e.rng.chance(0.05) {
            e.tags.insert("velors:chicken_jockey".into());
        }
    }
    if e.short == "piglin" && natural && e.rng.chance(0.05) {
        e.baby = true; // Bedrock baby piglin chance
        e.scale = 0.5;
    }
    if natural && matches!(e.short.as_str(),
                           "horse" | "donkey" | "mule" | "camel")
    {
        // Vanilla horse health 15..30 (avg ~22.5).
        e.max_health = 15.0 + e.rng.randint(0, 8) as f64
            + e.rng.randint(0, 7) as f64;
        e.health = e.max_health;
    }
    if e.short == "tnt" {
        // `size` carries the fuse for primed TNT (chain priming
        // passes 10..=29 via EntityEvent::SpawnMob, whose server
        // handler forwards size here); None = vanilla 80.
        if let Some(f) = size {
            e.fuse = f.clamp(1, TNT_FUSE_TICKS as i32) as i64;
        }
        e.yaw = 0.0;
        e.head_yaw = 0.0;
        e.persistent = true;
    }
    roll_spawn_equipment(&mut e, difficulty);
    e
}

/// Armor points of one armor item name (vanilla table).
pub fn armor_points_of(name: &str) -> i32 {
    let short = name.rsplit(':').next().unwrap_or(name);
    if short == "turtle_helmet" {
        return 2;
    }
    const MATS: &[(&str, [i32; 4])] = &[
        ("leather", [1, 3, 2, 1]),
        ("chainmail", [2, 5, 4, 1]),
        ("iron", [2, 6, 5, 2]),
        ("golden", [2, 5, 3, 1]),
        ("diamond", [3, 8, 6, 3]),
        ("netherite", [3, 8, 6, 3]),
    ];
    for (mat, points) in MATS {
        if let Some(piece) = short.strip_prefix(&format!("{mat}_")) {
            let slot = match piece {
                "helmet" => 0,
                "chestplate" => 1,
                "leggings" => 2,
                "boots" => 3,
                _ => continue,
            };
            return points[slot];
        }
    }
    0
}

/// Total armor points: natural armor (zombie family 2) + worn
/// equipment. Used for damage reduction in [`damage_mob`].
pub fn mob_armor_points(e: &Mob) -> i32 {
    let natural = match e.short.as_str() {
        "zombie" | "husk" | "drowned" => 2,
        // Wolf armour / horse armour worn (field or server tag).
        "wolf" if e.armored || e.tags.contains("velors:armored") => 11,
        "horse" | "donkey" | "mule"
            if e.armored || e.tags.contains("velors:armored") => 7,
        _ => 0,
    };
    natural + e.armor.iter().flatten()
        .map(|n| armor_points_of(n)).sum::<i32>()
}

/// Vanilla geared-mob spawn equipment (Minecraft Wiki "Geared
/// mobs", Bedrock piece order helmet->chest->legs->boots):
/// - skeleton/stray: always a bow; armor 0% easy, ~7.5% normal,
///   15% hard (wiki range is 0-15% by regional difficulty, which
///   velors does not track yet; normal uses the midpoint).
/// - zombie/husk/drowned (adult): iron sword/shovel 1% easy/
///   normal, 5% hard; same armor roll. Drowned instead rolls a
///   trident (6.25%).
/// - piglin (adult): golden sword or crossbow 50/50, each golden
///   armor slot independently 10% (34.39% at least one piece).
/// - wither skeleton: stone sword. Zombified piglin: golden
///   sword. Pillager: crossbow. Witch: no permanent held item
///   (vanilla only shows the potion while drinking/throwing).
/// Armor material weights (pre-copper, 1.21.50): leather 37.06%,
/// gold 48.73%, chainmail 12.90%, iron 1.27%, diamond 0.04%.
/// Babies never spawn geared. Also rolls knockback resistance
/// (zombie family uniform 0-5%, hoglin 60%) and can-pick-up-loot.
pub fn roll_spawn_equipment(e: &mut Mob, difficulty: i32) {
    e.knockback_resistance = match e.short.as_str() {
        "zombie" | "husk" | "drowned" | "zombified_piglin" => {
            e.rng.uniform(0.0, 0.05)
        }
        "hoglin" | "zoglin" => 0.6,
        "ravager" => 0.75,
        "iron_golem" => 0.6,
        "warden" => 1.0,
        "wither" => 0.4,
        _ => 0.0,
    };
    if e.baby {
        return;
    }
    let armor_chance = match difficulty {
        1 => 0.0,
        3 => 0.15,
        _ => 0.075,
    };
    let roll_armor = |e: &mut Mob| {
        if !e.rng.chance(armor_chance) {
            return;
        }
        let roll = e.rng.f64();
        let mat = if roll < 0.3706 {
            "leather"
        } else if roll < 0.3706 + 0.4873 {
            "golden"
        } else if roll < 0.3706 + 0.4873 + 0.1290 {
            "chainmail"
        } else if roll < 0.9996 {
            "iron"
        } else {
            "diamond"
        };
        let next_chance = if difficulty == 3 { 0.90 } else { 0.75 };
        for (slot, piece) in ["helmet", "chestplate", "leggings",
                              "boots"].iter().enumerate() {
            if slot > 0 && !e.rng.chance(next_chance) {
                break;
            }
            e.armor[slot] = Some(format!("minecraft:{mat}_{piece}"));
        }
    };
    match e.short.as_str() {
        "skeleton" | "stray" => {
            e.held_item = Some("minecraft:bow".into());
            roll_armor(e);
        }
        "zombie" | "husk" => {
            let weapon_chance = if difficulty == 3 { 0.05 } else { 0.01 };
            if e.rng.chance(weapon_chance) {
                e.held_item = Some(
                    if e.rng.chance(0.5) {
                        "minecraft:iron_sword"
                    } else {
                        "minecraft:iron_shovel"
                    }.into());
            }
            roll_armor(e);
        }
        "drowned" => {
            if e.rng.chance(0.0625) {
                e.held_item = Some("minecraft:trident".into());
            } else if e.rng.chance(
                if difficulty == 3 { 0.05 } else { 0.01 }) {
                e.held_item = Some("minecraft:iron_sword".into());
            }
            roll_armor(e);
        }
        "piglin" => {
            if e.rng.chance(0.5) {
                e.variant = 1;
                e.held_item = Some("minecraft:crossbow".into());
            } else {
                e.variant = 0;
                e.held_item = Some("minecraft:golden_sword".into());
            }
            for (slot, piece) in ["helmet", "chestplate", "leggings",
                                  "boots"].iter().enumerate() {
                if e.rng.chance(0.10) {
                    e.armor[slot] =
                        Some(format!("minecraft:golden_{piece}"));
                }
            }
        }
        "wither_skeleton" => {
            e.held_item = Some("minecraft:stone_sword".into());
        }
        "zombified_piglin" => {
            e.held_item = Some("minecraft:golden_sword".into());
        }
        "pillager" => {
            e.held_item = Some("minecraft:crossbow".into());
        }
        "vindicator" => {
            e.held_item = Some("minecraft:iron_axe".into());
        }
        "vex" => {
            e.held_item = Some("minecraft:iron_sword".into());
        }
        "piglin_brute" => {
            e.held_item = Some("minecraft:golden_axe".into());
        }
        "bogged" | "illusioner" => {
            e.held_item = Some("minecraft:bow".into());
        }
        "zombie_villager" => {
            roll_armor(e);
        }
        _ => {}
    }
    if matches!(e.short.as_str(),
                "zombie" | "husk" | "drowned" | "skeleton" | "stray")
    {
        e.can_pick_up_loot = e.rng.chance(match difficulty {
            1 => 0.0,
            3 => 0.55,
            _ => 0.275,
        });
    }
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
        "ender_crystal" | "end_crystal" => (2.0, 2.0),
        "painting" => (1.0, 1.0),
        "item_frame" | "glow_item_frame" => (0.75, 0.75),
        "lightning_bolt" | "area_effect_cloud" => (0.0, 0.0),
        _ => (0.6, 1.8),
    }
}

/// Rideable vehicle entities (server.rs `tick_vehicles` owns their
/// physics; the generic gravity tick must not fight it).
pub fn is_vehicle(short: &str) -> bool {
    matches!(
        short,
        "boat" | "chest_boat" | "minecart" | "chest_minecart"
            | "hopper_minecart" | "tnt_minecart"
            | "command_block_minecart")
}

// ---------------------------------------------------------------------------
// Primed TNT (072): vanilla Bedrock 1.21.50 values. The actor is a
// generic (non-MOB_DEFS) Mob with short == "tnt"; `fuse` counts down.
// ---------------------------------------------------------------------------

/// Vanilla primed-TNT fuse: 80 ticks (4 s) when lit by redstone,
/// flint & steel, fire charge, fire, dispenser or projectile.
pub const TNT_FUSE_TICKS: i64 = 80;
/// Vanilla TNT explosion power (radius for damage = 2 * power).
pub const TNT_POWER: f64 = 4.0;
/// Chain-primed fuse range: TNT lit by another explosion gets a
/// random fuse of 10..=29 ticks (0.5-1.45 s), not a fresh 80.
pub const TNT_CHAIN_FUSE_MIN: i64 = 10;
pub const TNT_CHAIN_FUSE_MAX: i64 = 29;
/// Fuse hiss at prime time (PlaySound name, Bedrock id).
pub const TNT_PRIME_SOUND: &str = "random.fuse";
/// Explosion boom (PlaySound name, Bedrock id).
pub const EXPLOSION_SOUND: &str = "random.explode";
/// Per-tick smoke wisp while the fuse burns (SpawnParticleEffect).
pub const TNT_SMOKE_PARTICLE: &str = "minecraft:basic_smoke_particle";
/// Explosion flash/smoke burst (SpawnParticleEffect).
pub const EXPLOSION_PARTICLE: &str = "minecraft:explosion_particle";

pub fn tnt_chain_fuse(rng: &mut Rng) -> i64 {
    rng.randint(TNT_CHAIN_FUSE_MIN as i32,
                TNT_CHAIN_FUSE_MAX as i32) as i64
}

/// Initial hop when a TNT block primes (vanilla): small random
/// horizontal nudge, vy = 0.2, so it pops up and settles instead of
/// sitting perfectly still in the cell it occupied as a block.
pub fn tnt_prime_velocity(angle_rad: f64) -> DVec3 {
    [-angle_rad.sin() * 0.02, 0.2, -angle_rad.cos() * 0.02]
}

/// Render scale pulsation in the last 10 fuse ticks (vanilla TNT
/// renderer: grows to ~1.3x on the final tick). Sent as SCALE
/// metadata (key 38); the collision box does not grow.
pub fn tnt_anim_scale(fuse_remaining: i64) -> f64 {
    if fuse_remaining >= 10 {
        return 1.0;
    }
    let g = (1.0 - fuse_remaining.max(0) as f64 / 10.0).clamp(0.0, 1.0);
    1.0 + g.powi(4) * 0.3
}

/// White-flash phase the client shows for ignited TNT: on for
/// 5 ticks, off for 5, driven by the fuse countdown. Exposed for
/// tests / integrator checks; the flash itself is client-side
/// (IGNITED flag + FUSE_LENGTH metadata), no packet per flash.
pub fn tnt_flash_on(fuse_remaining: i64) -> bool {
    fuse_remaining > 0 && (fuse_remaining / 5) % 2 == 0
}

/// Build a primed-TNT actor ready for AddActor: fuse set, prime
/// hop velocity, feet position = block cell bottom centre
/// (`[x + 0.5, y, z + 0.5]` for a block at (x, y, z); packets.rs
/// adds the +0.49 wire Y offset for tnt). `source` is credited for
/// the explosion damage/death messages. The caller broadcasts
/// AddActor + the `random.fuse` PlaySound (see PARALLEL_NOTES
/// 072-tnt for the exact server hook).
pub fn prime_tnt_entity(runtime_id: i64, position: DVec3,
                        dimension: i32, fuse: i64, angle_rad: f64,
                        source: Option<TargetRef>) -> Mob {
    let mut e = Mob::new(runtime_id, "minecraft:tnt", position,
                         dimension);
    e.fuse = fuse.clamp(1, TNT_FUSE_TICKS);
    e.velocity = tnt_prime_velocity(angle_rad);
    e.yaw = 0.0;
    e.head_yaw = 0.0;
    e.persistent = true;
    e.last_hurt_by = source;
    e
}

/// Blast resistance of a block (vanilla table, common blocks;
/// heuristic default for the rest). Infinite = never destroyed.
pub fn blast_resistance(name: &str) -> f64 {
    let s = name.rsplit(':').next().unwrap_or(name);
    match s {
        "bedrock" | "end_portal" | "end_portal_frame"
        | "end_gateway" | "nether_portal" | "portal"
        | "command_block" | "chain_command_block"
        | "repeating_command_block" | "structure_block"
        | "structure_void" | "jigsaw" | "barrier"
        | "light_block" | "reinforced_deepslate" => f64::INFINITY,
        "obsidian" | "crying_obsidian" | "ancient_debris"
        | "netherite_block" | "respawn_anchor" | "anvil"
        | "chipped_anvil" | "damaged_anvil"
        | "enchanting_table" => 1200.0,
        "ender_chest" => 600.0,
        // Fluids shield everything behind them (vanilla 100).
        "water" | "flowing_water" | "lava" | "flowing_lava" => 100.0,
        "tnt" => 0.0,
        "end_stone" | "end_stone_bricks" => 9.0,
        "stone" | "cobblestone" | "mossy_cobblestone"
        | "stone_bricks" | "bricks" | "iron_block" | "gold_block"
        | "diamond_block" | "emerald_block" | "lapis_block"
        | "deepslate" | "cobbled_deepslate" | "blackstone"
        | "basalt" | "smooth_basalt" | "andesite" | "diorite"
        | "granite" | "tuff" | "calcite" | "dripstone_block" => 6.0,
        "sandstone" | "red_sandstone" | "cut_sandstone" => 0.8,
        "netherrack" => 0.4,
        "dirt" | "grass_block" | "podzol" | "mycelium" | "sand"
        | "red_sand" | "gravel" | "clay" | "mud" | "soul_sand"
        | "soul_soil" | "snow" | "snow_layer" | "farmland"
        | "dirt_path" | "coarse_dirt" | "rooted_dirt" => 0.5,
        "glass" | "glass_pane" | "ice" | "packed_ice"
        | "blue_ice" | "frosted_ice" => 0.3,
        s if s.ends_with("_leaves") => 0.2,
        s if s.ends_with("_planks") || s.ends_with("_fence")
            || s.ends_with("_fence_gate") || s.ends_with("_door")
            || s.ends_with("_trapdoor") || s.ends_with("_sign")
            || s.ends_with("_stairs") && s.contains("wood") => 3.0,
        s if s.ends_with("_log") || s.ends_with("_wood")
            || s.ends_with("_stem") || s.ends_with("_hyphae") => 2.0,
        s if s.ends_with("_stairs") || s.ends_with("_slab")
            || s.ends_with("_wall") || s.contains("concrete")
            || s.contains("terracotta") || s.contains("prismarine")
            || s.contains("quartz") || s.contains("purpur") => 6.0,
        "air" | "cave_air" | "void_air" | "fire" | "soul_fire"
        | "redstone_wire" | "torch" | "soul_torch"
        | "redstone_torch" | "unlit_redstone_torch" | "lever"
        | "rail" | "golden_rail" | "detector_rail"
        | "activator_rail" | "tripwire" | "cobweb" => 0.0,
        s if s.ends_with("_button") || s.ends_with("_carpet")
            || s.ends_with("_sapling") || s.ends_with("_flower")
            || s.ends_with("_pressure_plate") => 0.0,
        _ => 3.0,
    }
}

/// Chance a block destroyed by an explosion drops as an item
/// (vanilla drop decay: 1 / power; TNT 4 -> 25%, creeper 3 -> 33%).
pub fn explosion_drop_chance(power: f64) -> f64 {
    if power <= 0.0 { 0.0 } else { (1.0 / power).min(1.0) }
}

/// Wall-attached object entities (no gravity, pop off when the
/// support block goes away).
pub fn is_attached_object(short: &str) -> bool {
    matches!(short, "painting" | "item_frame" | "glow_item_frame")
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
    if e.short == "tnt" && e.fuse > 0 && !e.dead {
        flags |= 1 << 10; // IGNITED (client white-flash driver)
    }
    // Creeper swelling: IGNITED drives the white flash; without
    // it (only swell keys were sent) the client showed no
    // explosion animation at all (EXBY report).
    if e.short == "creeper" && e.fuse > 0 && !e.dead {
        flags |= 1 << 10; // IGNITED
    }
    // Bow/crossbow draw pose: USING_ITEM flag (4) + key 25.
    // `charge` is the draw timer for ranged mobs (see mob_ai).
    let drawing = e.charge > 0 && !e.dead && matches!(
        e.short.as_str(),
        "skeleton" | "stray" | "bogged" | "illusioner"
        | "pillager");
    if drawing {
        flags |= 1 << 4; // USING_ITEM
    }
    // Bedrock actor flags (PocketMine/BDS numbering, consistent
    // with sheared=31 / breathing=35 / collision=48 above):
    if e.saddled || e.tags.contains("velors:saddled") {
        flags |= 1 << 8; // SADDLED
    }
    if e.charged { flags |= 1 << 9; } // POWERED (charged creeper)
    if e.conversion_ticks > 0 { flags |= 1 << 12; } // CONVERTING
    if e.sitting { flags |= 1 << 24; } // SITTING
    if e.is_tamed() { flags |= 1 << 28; } // TAMED
    if e.leashed_by.is_some() || e.tags.contains("velors:leashed") {
        flags |= 1 << 30; // LEASHED
    }
    if e.chested { flags |= 1 << 36; } // CHESTED
    if e.is_corpse() {
        // Corpse: no collision so players/mobs pass through the
        // falling body; gravity stays for the settle.
        flags &= !(1 << 48);
    }
    let (def_w, def_h) = generic_entity_size(&e.short);
    // Primed TNT: the scale pulsation is render-only; the
    // collision box stays 0.98x0.98 (vanilla bbox never grows).
    let (width, height) = if e.short == "tnt" {
        (def_w, def_h)
    } else {
        (d.map(|d| d.width).unwrap_or(def_w) * e.scale,
         d.map(|d| d.height).unwrap_or(def_h) * e.scale)
    };
    let meta_scale = if e.short == "tnt" {
        tnt_anim_scale(e.fuse)
    } else {
        e.scale
    };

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
    enc(38, 3, &|w| { w.lef32(meta_scale as f32); }); // SCALE
    enc(53, 3, &|w| { w.lef32(width as f32); });
    enc(54, 3, &|w| { w.lef32(height as f32); });
    enc(81, 0, &|w| { w.u8(0); });
    // TARGET_EID (key 37): guardian beam / shulker target so
    // the client draws the beam to the right actor.
    let target_eid = if matches!(e.short.as_str(),
            "guardian" | "elder_guardian" | "shulker")
    {
        match e.target {
            Some(TargetRef::Player(id)) | Some(TargetRef::Mob(id)) => id,
            None => -1,
        }
    } else {
        -1
    };
    enc(37, 7, &move |w| { w.varint(target_eid); });
    // LEAD_HOLDER_EID (key 5).
    let lead_holder = e.leashed_by.unwrap_or(-1);
    enc(5, 7, &move |w| { w.varint(lead_holder); });
    enc(6, 7, &|w| { w.varint(-1); });
    enc(7, 1, &|w| { w.lei16(400); });
    enc(42, 1, &|w| { w.lei16(400); });
    if matches!(e.short.as_str(),
                "sheep" | "wolf" | "cat" | "llama" | "trader_llama")
    {
        // COLOR (key 3): wool / collar / carpet colour.
        enc(3, 0, &|w| { w.u8((e.color & 0xFF) as u8); });
    }
    if e.short == "villager" || e.short == "zombie_villager" {
        // 072-villager-skins: profession VARIANT + biome
        // MARK_VARIANT + trade tier badge + skin id (was
        // profession only = plains clothing, no badge).
        let v = e.villager.as_ref();
        // (entries is borrowed by the enc closure; push the
        // pre-encoded skin entries through it instead.)
        for (key, typ, value) in
            crate::packets::villager_skin_metadata_entries(
            &crate::packets::VillagerSkin {
                profession_variant: v
                    .and_then(|v| profession_def(v.profession))
                    .map(|p| p.bedrock_variant).unwrap_or(0),
                biome: v.map(|v| v.biome).unwrap_or_default(),
                trade_level: v.map(|v| v.level).unwrap_or(1),
                trade_xp: v.map(|v| v.xp).unwrap_or(0),
                skin_id: v.map(|v| v.skin_id).unwrap_or(0),
                baby: e.baby,
                zombie: e.short == "zombie_villager",
                converting: e.conversion_ticks > 0,
            })
        {
            enc(key, typ, &move |w| { w.bytes(&value); });
        }
    } else if matches!(e.short.as_str(),
            "cat" | "fox" | "parrot" | "axolotl" | "frog" | "panda"
            | "horse" | "llama" | "trader_llama" | "mooshroom"
            | "pufferfish" | "tropical_fish" | "strider")
    {
        // VARIANT (key 2): coat/pattern/puff state.
        let variant = e.variant as i64;
        enc(2, 2, &move |w| { w.varint(variant); });
    }
    if e.short == "iron_golem" {
        // Crack stage by health fraction (client crack overlay
        // rides the variant in Bedrock golem rendering).
        let frac = if e.max_health > 0.0 {
            e.health / e.max_health
        } else {
            1.0
        };
        let stage = if frac > 0.75 { 0 }
            else if frac > 0.5 { 1 }
            else if frac > 0.25 { 2 } else { 3 };
        enc(2, 2, &move |w| { w.varint(stage); });
    }
    if let Some(name) = &e.custom_name {
        let name = name.clone();
        enc(4, 4, &move |w| { w.string(&name); });
    }
    if e.short == "creeper" {
        // SWELL 19 / OLD_SWELL 20 / SWELL_DIRECTION 21: the
        // client interpolates old->swell for the grow + flash;
        // old-swell was never sent, so the animation had no
        // start point. Direction 1 = swelling, 0 = idle/defuse.
        let swell = e.fuse.clamp(0, CREEPER_FUSE_TICKS);
        enc(19, 2, &|w| { w.varint(swell); });
        enc(20, 2, &|w| { w.varint((swell - 1).max(0)); });
        enc(21, 0, &|w| { w.u8(if swell != 0 { 1 } else { 0 }); });
    }
    if matches!(e.short.as_str(),
        "skeleton" | "stray" | "bogged" | "illusioner"
        | "pillager")
    {
        // Always send key 25 for ranged mobs so lowering the
        // bow clears the pose client-side.
        enc(25, 0, &|w| { w.u8(if drawing { 1 } else { 0 }); });
    }
    if e.short == "shulker" {
        // Shell peek: open (30) while it has a target, closed
        // (0) idle — was a static 30 forever.
        let peek: i64 = if e.target.is_some() && !e.dead {
            30
        } else {
            0
        };
        enc(64, 2, &move |w| { w.varint(peek); });
        enc(65, 0, &|w| { w.u8(0); });
    }
    if e.short == "xp_orb" || e.short == "experience_orb" {
        let v = e.xp_value as i64;
        enc(15, 2, &|w| { w.varint(v); }); // EXPERIENCE_VALUE
    }
    if e.short == "tnt" {
        // FUSE_LENGTH (key 55): ticks REMAINING, resent as it
        // counts down (MobMetadataDirty) so a client that joins
        // mid-fuse, or a chain-primed short fuse, flashes at the
        // right rate instead of restarting at 80.
        let remaining = e.fuse.clamp(0, TNT_FUSE_TICKS);
        enc(55, 2, &move |w| { w.varint(remaining); });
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
    if is_attached_object(&e.short) && e.attached_face >= 0 {
        // ATTACH_FACE (key 65, byte): face of the support block
        // the object hangs on; without it the client orients
        // frames flat against nothing. Frame item rotation rides
        // in VARIANT (key 2, varint 0-7).
        let face = e.attached_face as u8;
        enc(65, 0, &move |w| { w.u8(face); });
        if let Some((_, _, rotation)) = &e.displayed_item {
            let rotation = *rotation as i64;
            enc(2, 2, &move |w| { w.varint(rotation); });
        }
    }
    if is_vehicle(&e.short) {
        // SEAT_OFFSET (key 56, vec3): where the rider sits
        // relative to the vehicle origin. Boat driver sits
        // slightly forward, minecart rider centred; both raised
        // so the sitting pose clears the hull/cart rim.
        let seat: [f32; 3] = if e.short.contains("boat") {
            [0.0, 0.35, -0.2]
        } else {
            [0.0, 0.35, 0.0]
        };
        enc(56, 8, &move |w| {
            w.lef32(seat[0]); w.lef32(seat[1]); w.lef32(seat[2]);
        });
        // CONTROLLING_SEAT_INDEX (key 74, byte) = 0 (driver).
        enc(74, 0, &|w| { w.u8(0); });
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
    mob_walkable_wide(world, dim, short, height_cells, can_open_doors,
                      x, y, z, 0.6)
}

/// Width-aware walkable: every cell overlapped by the mob's
/// footprint (centred on the cell) must be walkable, so wide
/// mobs (spider/hoglin/ravager/iron golem) no longer path
/// through 1-wide gaps and wedge in walls. Horizon navigation
/// node evaluators size nodes by the mob's bounding box; this
/// is the Bedrock-grid equivalent.
#[allow(clippy::too_many_arguments)]
pub fn mob_walkable_wide(world: &dyn BlockAccess, dim: i32, short: &str,
                    height_cells: i32, can_open_doors: bool,
                    x: i32, y: i32, z: i32, width: f64) -> bool {
    if width > 1.0 {
        let half = width / 2.0;
        let cx = x as f64 + 0.5;
        let cz = z as f64 + 0.5;
        for bx in (cx - half).floor() as i32
            ..=(cx + half - 0.001).floor() as i32
        {
            for bz in (cz - half).floor() as i32
                ..=(cz + half - 0.001).floor() as i32
            {
                if (bx, bz) != (x, z) && !mob_walkable_cell(
                    world, dim, short, height_cells, can_open_doors,
                    bx, y, bz)
                {
                    return false;
                }
            }
        }
    }
    mob_walkable_cell(world, dim, short, height_cells,
                      can_open_doors, x, y, z)
}

#[allow(clippy::too_many_arguments)]
fn mob_walkable_cell(world: &dyn BlockAccess, dim: i32, short: &str,
                    height_cells: i32, can_open_doors: bool,
                    x: i32, y: i32, z: i32) -> bool {
    // Vanilla pathfinding danger costs, as hard rejects here:
    // lava/fire/soul fire/cactus/magma/campfire underfoot or at
    // feet, sweet berry bush and powder snow at feet. Fire-immune
    // mobs (blaze/ghast/magma cube/wither skeleton/zombified
    // piglin) may path over lava/magma.
    let fire_immune = mob_def(short).map(|d| d.fire_immune)
        .unwrap_or(false);
    let below = world.block_name(x, y - 1, z, dim);
    if matches!(&*below, "minecraft:fire" | "minecraft:soul_fire"
                | "minecraft:cactus" | "minecraft:campfire"
                | "minecraft:soul_campfire")
        || (!fire_immune && matches!(&*below, "minecraft:lava"
                | "minecraft:flowing_lava" | "minecraft:magma_block"))
    {
        return false;
    }
    let feet = world.block_name(x, y, z, dim);
    if matches!(&*feet, "minecraft:fire" | "minecraft:soul_fire"
                | "minecraft:cactus" | "minecraft:campfire"
                | "minecraft:soul_campfire"
                | "minecraft:sweet_berry_bush"
                | "minecraft:powder_snow")
        || (!fire_immune && matches!(&*feet, "minecraft:lava"
                | "minecraft:flowing_lava"))
    {
        return false;
    }
    let feet_water = matches!(&*feet, "minecraft:water"
                              | "minecraft:flowing_water");
    let below_water = matches!(&*below, "minecraft:water"
                               | "minecraft:flowing_water");
    if !is_solid_block_name(&below) && !below_water {
        return false;
    }
    // Deep water is not walkable for land mobs (vanilla water
    // path cost): wading (water at feet, solid below) is fine,
    // swimming depth is avoided unless the mob belongs in water
    // or is a zombie-family mob that seeks water. Enderman and
    // blaze take water damage and never path into it.
    let aquatic = matches!(short, "squid" | "cod" | "salmon"
                           | "drowned");
    if feet_water && below_water && !aquatic {
        return false;
    }
    if feet_water && matches!(short, "enderman" | "blaze") {
        return false;
    }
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
    find_path_wide(world, dim, short, height_cells, can_open_doors,
                   start_pos, goal, 0.6)
}

/// [`find_path`] sized by the mob's footprint width, with
/// line-of-sight shortcut smoothing of the waypoint list
/// (vanilla navigation follows smoothed path nodes, not every
/// grid cell, so mobs stop zig-zagging cell to cell).
#[allow(clippy::too_many_arguments)]
pub fn find_path_wide(world: &dyn BlockAccess, dim: i32, short: &str,
                 height_cells: i32, can_open_doors: bool,
                 start_pos: DVec3, goal: DVec3, width: f64)
    -> Option<Vec<DVec3>> {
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
            mob_walkable_wide(world, dim, short, height_cells,
                              can_open_doors, x, y, z, width)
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
                // Vanilla path malus: jumping up, falling and
                // wading all cost extra, so A* prefers flat dry
                // routes and only drops off ledges when needed
                // (fall damage starts past 3 blocks).
                let feet = world.block_name(nxt.0, nxt.1, nxt.2, dim);
                let water_cost = if matches!(&*feet, "minecraft:water"
                        | "minecraft:flowing_water") { 1.5 } else { 0.0 };
                let step = ((ddx * ddx + ddz * ddz) as f64).sqrt()
                    + match ddy {
                        1 => 0.6,
                        -1 => 0.2,
                        -2 => 1.2,
                        -3 => 3.0,
                        _ => 0.0,
                    }
                    + water_cost;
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
    Some(smooth_path(world, dim, start_pos, path))
}

/// Greedy LOS shortcut: from the current point, jump to the
/// farthest waypoint still visible at feet+0.5 height.
fn smooth_path(world: &dyn BlockAccess, dim: i32, start: DVec3,
               path: Vec<DVec3>) -> Vec<DVec3> {
    if path.len() <= 2 {
        return path;
    }
    let mut out = Vec::new();
    let mut from = start;
    let mut i = 0;
    while i < path.len() {
        let mut j = path.len() - 1;
        while j > i {
            let a = [from[0], from[1] + 0.5, from[2]];
            let b = [path[j][0], path[j][1] + 0.5, path[j][2]];
            if (path[j][1] - from[1]).abs() <= 1.0
                && line_of_sight(world, dim, a, b)
            {
                break;
            }
            j -= 1;
        }
        out.push(path[j]);
        from = path[j];
        i = j + 1;
    }
    out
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
    pub color: i32,
    pub owner: Option<i64>,
    pub sitting: bool,
    /// Villager POI claims (exclusive workstation/bed), so two
    /// villagers never claim the same block.
    pub claimed_workstation: Option<[i32; 3]>,
    pub claimed_bed: Option<[i32; 3]>,
    /// Villager food points (breeding willingness).
    pub villager_food: i32,
    pub villager_profession: &'static str,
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
        color: m.color,
        owner: m.owner,
        sitting: m.sitting,
        claimed_workstation: m.villager.as_ref()
            .and_then(|v| v.workstation),
        claimed_bed: m.villager.as_ref().and_then(|v| v.bed),
        villager_food: m.villager.as_ref()
            .map(|v| v.food_level).unwrap_or(0),
        villager_profession: m.villager.as_ref()
            .map(|v| v.profession).unwrap_or("none"),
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
            .find(|s| s.runtime_id == id && !s.dead)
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
        // Visibility-scaled detection (Horizon visibility.rs /
        // vanilla getVisibilityPercent): wearing the matching
        // mob head halves this species' detection range (floor
        // 2 blocks), so a skeleton skull actually fools
        // skeletons instead of being pure decoration.
        let head = p.armor[0].as_deref().unwrap_or("");
        let visibility = match (head, e.short.as_str()) {
            ("minecraft:skeleton_skull", "skeleton")
            | ("minecraft:zombie_head", "zombie")
            | ("minecraft:creeper_head", "creeper")
            | ("minecraft:piglin_head", "piglin") => 0.5,
            _ => 1.0,
        };
        if d >= (max_dist * visibility).max(2.0) {
            continue;
        }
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
/// Creaking heart link tag: `velors:heart=x,y,z`. A creaking
/// spawned by a heart carries it (server sets it on spawn from
/// `structures::creaking_heart_state`); a spawn-egg / command
/// creaking has none and is unprotected (1 HP, killable).
pub const CREAKING_HEART_TAG: &str = "velors:heart=";
pub const CREAKING_LEASH: f64 = 32.0;
pub const CREAKING_RESIN_COOLDOWN_TICKS: u64 = 100; // 5 s

pub fn creaking_heart_pos(e: &Mob) -> Option<[i32; 3]> {
    e.tags.iter().find_map(|t| {
        let rest = t.strip_prefix(CREAKING_HEART_TAG)?;
        let mut it = rest.split(',');
        Some([it.next()?.parse().ok()?,
              it.next()?.parse().ok()?,
              it.next()?.parse().ok()?])
    })
}

pub fn link_creaking_heart(e: &mut Mob, heart: [i32; 3]) {
    e.tags.retain(|t| !t.starts_with(CREAKING_HEART_TAG));
    e.tags.insert(format!(
        "{}{},{},{}", CREAKING_HEART_TAG,
        heart[0], heart[1], heart[2]));
    e.persistent = true;
}

/// Resin clump placement spots when a protected creaking is
/// hit: 2-3 clumps on pale-oak logs within 2 blocks of the
/// heart (vanilla), on a free face of the log. Returns
/// (clump cell, face direction bit) pairs for the server to
/// stamp as `minecraft:resin_clump` (`multi_face_direction_
/// bits`); empty when no log face is free. Cooldown (5 s per
/// heart) is the caller's, via the brain memory stamped in
/// `damage_mob`.
pub fn creaking_resin_spots(
    world: &dyn BlockAccess, dimension: i32, heart: [i32; 3],
    rng: &mut Rng,
) -> Vec<([i32; 3], i32)> {
    let mut candidates: Vec<([i32; 3], i32)> = Vec::new();
    for dx in -2..=2i32 {
        for dy in -2..=2i32 {
            for dz in -2..=2i32 {
                let cell = [heart[0] + dx, heart[1] + dy,
                            heart[2] + dz];
                let name = world.block_name(
                    cell[0], cell[1], cell[2], dimension);
                if !crate::structures::is_pale_oak_log(&name) {
                    continue;
                }
                // Free faces: down/up/north/south/west/east
                // bits 0..5 (Bedrock multi-face bits).
                for (bit, off) in [(0, [0, -1, 0]), (1, [0, 1, 0]),
                                   (2, [0, 0, -1]), (3, [0, 0, 1]),
                                   (4, [-1, 0, 0]), (5, [1, 0, 0])]
                {
                    let at = [cell[0] + off[0], cell[1] + off[1],
                              cell[2] + off[2]];
                    let there = world.block_name(
                        at[0], at[1], at[2], dimension);
                    if &*there == "minecraft:air" {
                        candidates.push((at, 1 << bit));
                    }
                }
            }
        }
    }
    for i in (1..candidates.len()).rev() {
        let j = rng.randint(0, i as i32) as usize;
        candidates.swap(i, j);
    }
    candidates.truncate(rng.randint(2, 3) as usize);
    candidates
}

/// Iron-golem village spawn (Bedrock W55): >=20 beds, >=10
/// villagers, >=75% worked in the past day, 100% bed-linked,
/// at most 1 golem per 10 villagers, 1/700 chance per check
/// tick in a 17x13x17 box around the village centre. There
/// is NO Java panic/gossip summon in Bedrock. `roll` is
/// 0.0..1.0; the server runs this per village per tick (or
/// scaled) and spawns on true.
pub fn iron_golem_village_spawn(
    beds: usize, villagers: usize, worked_fraction: f64,
    bed_linked_fraction: f64, existing_golems: usize,
    roll: f64,
) -> bool {
    beds >= 20 && villagers >= 10
        && worked_fraction >= 0.75
        && bed_linked_fraction >= 1.0
        && existing_golems < villagers / 10
        && roll < 1.0 / 700.0
}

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
    // Primed TNT is not damageable (vanilla: punching / shooting /
    // blasting it only pushes it — see explode()); /kill still works.
    if e.short == "tnt" && !cause.starts_with("command") {
        return (0.0, events);
    }
    // Creaking: heart-linked = fully protected (vanilla). The
    // hit still registers: hurt sound, particle trail toward
    // the heart, target memory, and a resin marker for the
    // server (2-3 resin clumps on logs near the heart, 5 s
    // cooldown) — but health never moves. Only breaking the
    // heart (or /kill) ends it. Unlinked creakings take
    // damage normally.
    if e.short == "creaking" && !cause.starts_with("command") {
        if let Some(heart) = creaking_heart_pos(e) {
            e.last_hurt_by = source;
            if matches!(source, Some(TargetRef::Player(_))) {
                e.player_credit_until = ctx.tick + 100;
                e.target = source;
                e.angry = true;
            }
            if let Some(s) = sound_event(e, "hurt", 1.0, None) {
                events.push(s);
            }
            events.push(EntityEvent::Particle {
                name: "minecraft:creaking_trail_particle".into(),
                position: [heart[0] as f64 + 0.5,
                           heart[1] as f64 + 0.5,
                           heart[2] as f64 + 0.5],
                dimension: e.dimension,
            });
            let resin_ready = !e.brain.has(
                "creaking_resin_cooldown", ctx.tick);
            if resin_ready
                && matches!(source, Some(TargetRef::Player(_)))
            {
                e.brain.set("creaking_resin_cooldown", None,
                            None, ctx.tick,
                            CREAKING_RESIN_COOLDOWN_TICKS);
                if let Some(TargetRef::Player(pid)) = source {
                    events.push(EntityEvent::Message {
                        player_id: pid,
                        text: format!(
                            "velors:creaking_hit:{},{},{}",
                            heart[0], heart[1], heart[2]),
                    });
                }
            }
            return (0.0, events);
        }
    }
    // Breezes take no damage from other breezes' wind charges.
    if e.short == "breeze" && cause == "wind_charge" {
        return (0.0, events);
    }
    let d = e.def();
    if cause == "fire" && d.map(|d| d.fire_immune).unwrap_or(false) {
        return (0.0, events);
    }
    // 072: fire resistance blocks fire/lava/campfire/magma damage
    // (vanilla); poison does not affect undead.
    if matches!(cause, "fire" | "lava" | "campfire" | "magma")
        && e.brain.has("effect_fire_resistance", ctx.tick)
    {
        return (0.0, events);
    }
    if cause == "poison"
        && crate::inventory::gameplay::mob_target_class(&e.short)
            == "undead"
    {
        return (0.0, events);
    }
    // 072: player credit window for loot/XP (vanilla
    // lastHurtByPlayer, 100 ticks) — a mob knocked off a cliff
    // by a player still drops XP/loot as a player kill.
    if matches!(source, Some(TargetRef::Player(_))) {
        e.player_credit_until = ctx.tick + 100;
    }
    if e.short == "shulker" && cause != "explosion"
        && !cause.starts_with("command")
    {
        amount *= 0.2; // closed shell: 20 armor points
    }
    if e.short == "armadillo" && e.sitting
        && !cause.starts_with("command")
    {
        amount *= 0.5; // rolled up: shell halves damage
    }
    // Worn + natural armor reduces damage like player armor
    // (4%/point, cap 80%), except causes armor does not stop.
    if !matches!(cause, "fall" | "suffocation" | "drowning"
                 | "void" | "magic" | "starve" | "freeze"
                 | "cactus" | "sweet_berry_bush" | "wither")
        && !cause.starts_with("command")
    {
        let points = mob_armor_points(e);
        if points > 0 {
            amount = damage_player_amount(amount, points, 0);
        }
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
    // 072: Resistance effect (amplifier not stored on mobs yet;
    // level I = -20%, vanilla) then absorption pool absorbs
    // before health (except void, vanilla).
    if e.brain.has("effect_resistance", now)
        && !cause.starts_with("command")
    {
        amount *= 0.8;
    }
    if e.absorption > 0.0 && cause != "void" {
        let absorbed = e.absorption.min(amount);
        e.absorption -= absorbed;
        amount -= absorbed;
    }
    e.health -= amount;
    e.last_hurt_by = source;
    // Brain hurt-by memory (HurtByTargetGoal reads this; also
    // drives wolf-pack / bee group anger in the post-phase).
    e.brain.set("hurt_by", source, Some(e.position), now, 200);
    // Exactly ONE hurt trigger: MobHurt (server sends
    // ActorEvent 2 + UpdateAttributes health). The duplicate
    // raw ActorEvent 2 that used to ride along is gone.
    events.push(EntityEvent::MobHurt { id: e.runtime_id });
    if let Some(s) = sound_event(e, "hurt", 1.0, None) {
        events.push(s);
    }
    if let Some((kx, kz)) = knockback {
        let resist = if e.short == "iron_golem" {
            0.6
        } else {
            e.knockback_resistance
        };
        e.velocity[0] += kx * (1.0 - resist);
        // Vertical launch scales with horizontal strength
        // (sprint / Knockback enchant / hoglin / golem hits
        // pop the mob higher than a plain 0.4 tap).
        let mag = (kx * kx + kz * kz).sqrt();
        let vy = (0.35 + (mag - 0.4).max(0.0) * 0.3).min(0.65);
        e.velocity[1] = e.velocity[1].max(vy * (1.0 - resist));
        e.velocity[2] += kz * (1.0 - resist);
    }
    // Villager gossip: hitting a villager is remembered
    // (minor negative); killing is major negative for
    // witnesses (see villager_witness_kill / post-phase).
    if e.short == "villager" {
        if let Some(TargetRef::Player(pid)) = source {
            if let Some(state) = e.villager.as_mut() {
                state.add_gossip(pid, GossipType::MinorNegative, 25);
            }
        }
        if let Some(state) = e.villager.as_mut() {
            state.sleeping = false;
        }
    }
    // Axolotl play-dead: hurt axolotls flop and regenerate.
    if e.short == "axolotl" && e.health > 0.0
        && e.health < e.max_health * 0.5 && e.rng.chance(0.5)
    {
        e.brain.set("play_dead", None, Some(e.position), now, 200);
        e.target = None;
        e.angry = false;
    }
    // Armadillo rolls up when hurt.
    if e.short == "armadillo" && e.health > 0.0 {
        e.sitting = true;
        e.brain.set("rolled", None, Some(e.position), now, 120);
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
    }
    // Ravager roar on hurt: knockback pulse to nearby players
    // (vanilla roars after a blocked attack; approximated).
    if e.short == "ravager" && e.health > 0.0 && e.rng.chance(0.25) {
        if let Some(s) = sound_event(e, "roar", 2.0, None) {
            events.push(s);
        }
        events.push(EntityEvent::ActorEvent {
            id: e.runtime_id, event: 62, data: 0,
        });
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
                    if e.short == "warden" {
                        e.brain.anger = warden_anger_after(
                            e.brain.anger, "melee");
                    }
                    if e.short == "bee" {
                        e.brain.anger = 400;
                    }
                    if source.is_some() {
                        e.target = source;
                        // HurtByTargetGoal: attacker position is
                        // known even without line of sight.
                        e.target_last_seen = now;
                    }
                    if matches!(e.short.as_str(),
                                "piglin" | "zombified_piglin") {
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
            if matches!(e.short.as_str(), "snow_golem" | "panda")
                && source.is_some()
            {
                e.panic_until = 0;
                e.angry = true;
                e.target = source;
                e.target_last_seen = now;
            }
            if matches!(e.short.as_str(), "squid" | "glow_squid") {
                // Ink cloud + jet escape.
                events.push(EntityEvent::Particle {
                    name: "minecraft:basic_smoke_particle".into(),
                    position: e.position, dimension: e.dimension,
                });
                e.velocity = [e.rng.uniform(-0.5, 0.5), 0.2,
                              e.rng.uniform(-0.5, 0.5)];
            }
            // A sitting tamed mob stands when hurt (vanilla).
            if e.sitting && e.owner.is_some() {
                e.sitting = false;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id,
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
///
/// Death sequence (0.7.0): health -> 0, ONE ActorEvent 3 (death
/// fall-over) + death sound + drops/XP immediately, then the
/// corpse stays in the mob list for [`DEATH_TICKS`] ticks
/// (ticked by [`tick_one_mob`]/[`tick_death_timers`]) before
/// the poof particles + RemoveMob. The old same-tick RemoveMob
/// is what made mobs vanish with no death animation. Instant
/// exceptions: ender crystal (explodes), despawn, and a
/// villager converting to a zombie villager.
pub fn kill_mob(e: &mut Mob, source: Option<TargetRef>, cause: &str,
                ctx: &TickContext) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    if e.dead {
        return events;
    }
    let pos = e.position;
    let dim = e.dimension;
    e.health = 0.0;
    e.target = None;
    e.look_target = None;
    e.angry = false;
    e.goal = Goal::Idle;
    e.selector.stop_all();
    e.sitting = false;
    if let Some(state) = e.villager.as_mut() {
        state.sleeping = false;
        state.trading_with = None;
    }
    // Villager killed by a zombie converts (easy 0%, normal
    // 50%, hard 100% — vanilla). Cause carries the attacker
    // kind for mob melee. No corpse/drops: it transforms.
    if e.short == "villager" && !e.baby
        && matches!(cause, "zombie" | "husk" | "drowned"
                    | "zombie_villager")
    {
        let chance = match ctx.difficulty {
            3 => 1.0,
            2 => 0.5,
            _ => 0.0,
        };
        if e.rng.chance(chance) {
            e.dead = true;
            e.death_ticks = DEATH_TICKS;
            events.push(EntityEvent::SpawnMob {
                kind: "minecraft:zombie_villager".into(),
                position: pos, dimension: dim, baby: false,
                size: None, persistent: true, natural: false,
                velocity: [0.0; 3], color: None,
            });
            events.push(EntityEvent::MobDied {
                id: e.runtime_id, kind: e.kind.clone(), position: pos,
                dimension: dim, cause: cause.to_string(),
            });
            events.push(EntityEvent::RemoveMob { id: e.runtime_id });
            return events;
        }
    }
    events.push(EntityEvent::ActorEvent { id: e.runtime_id, event: 3, data: 0 });
    if let Some(s) = sound_event(e, "death", 1.0, None) {
        events.push(s);
    }
    if matches!(e.short.as_str(), "slime" | "magma_cube")
        && e.size > 1
    {
        for _ in 0..e.rng.randint(2, 4) {
            events.push(EntityEvent::SpawnMob {
                kind: e.kind.clone(),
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
    // 072: Looting + player credit. Looting only counts for a
    // player-credited kill; rare drops gain +1%/level chance,
    // common drops gain +0..=level count (gameplay helpers).
    let player_credited = matches!(source, Some(TargetRef::Player(_)))
        || ctx.tick <= e.player_credit_until;
    let looting = if player_credited { e.looting_level } else { 0 };
    if let Some(d) = e.def() {
        if !e.baby && ctx.do_mob_loot && cause != "despawn" {
            let mut drops: Vec<(String, i32)> = Vec::new();
            for dr in d.drops {
                if matches!(e.short.as_str(), "slime" | "magma_cube")
                    && e.size > 1
                {
                    continue; // only small slimes/cubes drop
                }
                let chance = if crate::inventory::gameplay::
                    looting_is_rare(dr.chance)
                {
                    crate::inventory::gameplay::looting_rare_chance(
                        dr.chance, looting)
                } else {
                    dr.chance
                };
                if e.rng.chance(chance) {
                    let mut count = e.rng.randint(dr.lo, dr.hi);
                    if looting > 0 && count > 0
                        && !crate::inventory::gameplay::
                            looting_is_rare(dr.chance)
                    {
                        count += crate::inventory::gameplay::
                            looting_bonus_count(
                                looting, e.rng.uniform(0.0, 1.0));
                    }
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
            // Skeleton-family arrow kill drops a disc (vanilla:
            // any skeleton/stray/bogged; disc is random in
            // vanilla — 13 kept, table hook in notes).
            if e.short == "creeper"
                && matches!(cause, "skeleton" | "stray" | "bogged")
            {
                drops.push(("minecraft:music_disc_13".into(), 1));
            }
            // Charged creeper killed by a charged-creeper
            // explosion drops a head (cause carries the killer).
            if cause == "charged_creeper"
                && matches!(e.short.as_str(), "zombie" | "skeleton"
                            | "creeper" | "piglin" | "wither_skeleton")
            {
                let head = match e.short.as_str() {
                    "zombie" => "minecraft:zombie_head",
                    "skeleton" => "minecraft:skeleton_skull",
                    "creeper" => "minecraft:creeper_head",
                    "piglin" => "minecraft:piglin_head",
                    _ => "minecraft:wither_skeleton_skull",
                };
                drops.push((head.into(), 1));
            }
            // Picked-up loot always drops (vanilla); spawn gear
            // only at 8.5% (below).
            if e.tags.contains("velors:picked_up_loot") {
                if let Some(held) = e.held_item.take() {
                    drops.push((held, 1));
                }
            }
            // Naturally spawned equipment drops at 8.5% +1%/
            // Looting level per piece on a player-credited kill
            // (vanilla geared-mob rule).
            if player_credited {
                let gear: Vec<String> = e.held_item.iter().cloned()
                    .chain(e.armor.iter().flatten().cloned())
                    .collect();
                for name in gear {
                    if e.rng.chance(crate::inventory::gameplay::
                        equipment_drop_chance(looting)) {
                        drops.push((name, 1));
                    }
                }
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
        if !e.baby && player_credited {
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
    // Wither rose: a mob killed by the wither effect/boss.
    if cause == "wither" && ctx.do_mob_loot && !e.baby {
        events.push(EntityEvent::SpawnItem {
            name: "minecraft:wither_rose".into(), count: 1,
            position: [pos[0], pos[1] + 0.5, pos[2]],
            velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
            dimension: dim,
        });
    }
    if e.short == "ender_dragon" && ctx.do_mob_loot {
        // Dragon death: XP fountain + dragon egg (portal/egg
        // placement is server worldgen work).
        events.push(EntityEvent::SpawnXp {
            position: pos, total: 12000, dimension: dim,
        });
        events.push(EntityEvent::SpawnItem {
            name: "minecraft:dragon_egg".into(), count: 1,
            position: [0.5, 68.0, 0.5], velocity: [0.0; 3],
            pickup_delay: 10, dimension: dim,
        });
    }
    e.dead = true;
    // Corpse state: RemoveMob is deferred DEATH_TICKS ticks
    // (see tick_corpse). Instant only for crystal/despawn.
    let instant = e.short == "ender_crystal" || cause == "despawn"
        || e.def().is_none();
    e.death_ticks = if instant { DEATH_TICKS } else { 0 };
    events.push(EntityEvent::MobDied {
        id: e.runtime_id, kind: e.kind.clone(), position: pos,
        dimension: dim, cause: cause.to_string(),
    });
    if instant {
        events.push(EntityEvent::RemoveMob { id: e.runtime_id });
    }
    events
}

/// Advance one corpse tick: gravity settle + friction, no AI,
/// no collision with other mobs. At [`DEATH_TICKS`] emits the
/// death poof particles + RemoveMob exactly once.
fn tick_corpse(e: &mut Mob, world: Option<&dyn BlockAccess>)
    -> Vec<EntityEvent>
{
    let mut events = Vec::new();
    if !e.dead || e.death_ticks >= DEATH_TICKS {
        return events;
    }
    e.age += 1;
    e.death_ticks += 1;
    if let Some(world) = world {
        // Settle: keep knockback slide, fall to the ground.
        let start = e.position;
        let mut v = e.velocity;
        if !e.no_gravity {
            v[1] = ((v[1] - GRAVITY) * (1.0 - DRAG))
                .max(TERMINAL_VELOCITY);
        }
        v[0] *= 0.8;
        v[2] *= 0.8;
        let mv = move_with_collision(
            world, e.dimension, start, v,
            e.height().max(0.1), e.width().max(0.1),
            true, 0.6, false);
        e.position = mv.position;
        e.on_ground = mv.hit_down;
        if mv.hit_down {
            v[1] = 0.0;
        }
        e.velocity = v;
        if dist(e.position, start) > 0.001 {
            events.push(EntityEvent::MobMoved {
                id: e.runtime_id, position: e.position, yaw: e.yaw,
                head_yaw: e.head_yaw, pitch: e.pitch,
                on_ground: e.on_ground,
            });
        }
    }
    if e.death_ticks >= DEATH_TICKS {
        // Vanilla death poof at corpse expiry.
        events.push(EntityEvent::Particle {
            name: "minecraft:basic_smoke_particle".into(),
            position: [e.position[0],
                       e.position[1] + e.height() * 0.5,
                       e.position[2]],
            dimension: e.dimension,
        });
        events.push(EntityEvent::RemoveMob { id: e.runtime_id });
    }
    events
}

/// Advance corpse timers for mobs the server did NOT tick this
/// tick (simulation-distance far partition), so a corpse never
/// gets stuck when its killer walks away. Call ONLY on the
/// far partition (near mobs advance via `tick_mobs`); returns
/// poof + RemoveMob events to apply.
pub fn tick_death_timers(mobs: &mut [Mob]) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    for e in mobs.iter_mut() {
        if e.is_corpse() {
            events.extend(tick_corpse(e, None));
        }
    }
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

/// Vanilla creeper fuse: 30 ticks (1.5 s) of swell/flash/hiss.
pub const CREEPER_FUSE_TICKS: i64 = 30;
/// Vanilla bow draw before a skeleton-family shot (full draw).
pub const BOW_DRAW_TICKS: i32 = 20;
/// Vanilla crossbow charge before a pillager shot.
pub const CROSSBOW_CHARGE_TICKS: i32 = 25;

/// Vanilla environmental-damage table (Bedrock 1.21.50),
/// shared by the mob tick here and the player hook
/// (player.rs `tick_survival` / server.rs `damage_player`
/// should read amounts/intervals from this table instead of
/// open-coding them — player magma/campfire currently tick
/// every 10 ticks, i.e. double vanilla rate; see
/// PARALLEL_NOTES 072-mob-ai-deep).
/// Returns (amount, interval_ticks, ignite_ticks).
pub fn env_damage_spec(cause: &str) -> Option<(f64, u64, i64)> {
    Some(match cause {
        // On fire: 1 per second while burning.
        "fire" | "on_fire" => (1.0, 20, 0),
        // In fire block: 1 per 0.5 s (i-frames), ignites 8 s.
        "in_fire" => (1.0, 10, 160),
        // Lava: 4 per 0.5 s (i-frames), ignites 15 s. While in
        // lava the on-fire tick does NOT stack on top.
        "lava" => (4.0, 10, 300),
        "cactus" => (1.0, 10, 0),
        "sweet_berry_bush" => (1.0, 10, 0),
        // Magma block: 1 per second standing on it (sneaking /
        // Frost Walker exempt for players).
        "magma" => (1.0, 20, 0),
        "campfire" => (1.0, 20, 160),
        "soul_campfire" => (2.0, 20, 160),
        "suffocation" => (1.0, 10, 0),
        // Drowning: 2 per second once air is gone.
        "drowning" | "drown" => (2.0, 20, 0),
        "freeze" => (1.0, 40, 0),
        "void" => (4.0, 10, 0),
        _ => return None,
    })
}

/// Vanilla fall damage for a mob: ceil(dist - 3), landing
/// blocks reduce/negate (hay/honey 20%, bed halves distance,
/// water/cobweb/powder snow/sweet berry/scaffolding/slime
/// negate), fall-immune species take none. Player hook:
/// player.rs `fall_damage_amount` already matches this.
pub fn mob_fall_damage(short: &str, fall_distance: f64,
                       landing_block: &str) -> f64 {
    if matches!(short, "chicken" | "slime" | "magma_cube"
                | "cat" | "ocelot" | "iron_golem" | "snow_golem"
                | "bat" | "bee" | "parrot" | "allay" | "vex"
                | "wither" | "ender_dragon" | "shulker"
                | "blaze" | "ghast" | "phantom" | "breeze")
    {
        return 0.0;
    }
    let landing = landing_block.strip_prefix("minecraft:")
        .unwrap_or(landing_block);
    if matches!(landing, "water" | "flowing_water"
                | "bubble_column" | "cobweb" | "powder_snow"
                | "sweet_berry_bush" | "scaffolding" | "slime_block"
                | "ladder" | "vine" | "cave_vines"
                | "twisting_vines" | "weeping_vines")
    {
        return 0.0;
    }
    let (mut dist, mult) = match landing {
        "hay_block" | "honey_block" => (fall_distance, 0.2),
        "bed" => (fall_distance * 0.5, 1.0),
        _ => (fall_distance, 1.0),
    };
    if short == "goat" {
        dist = (dist - 10.0).max(0.0); // goat safe fall +10
    }
    let raw = (dist - 3.0) * mult;
    if raw <= 0.0 {
        0.0
    } else {
        (raw - 1e-4).ceil()
    }
}

/// Vanilla explosion damage (Bedrock difficulty scaling:
/// easy dmg/2+1, hard dmg*1.5 — creeper point-blank maxima
/// 22.5 / 43 / 64.5). `exposure` is the unblocked fraction
/// of rays centre->victim; 0 exposure = no damage.
pub fn explosion_damage(power: f64, distance: f64,
                        exposure: f64, difficulty: i32) -> f64 {
    let radius = power * 2.0;
    if radius <= 0.0 || distance >= radius || exposure <= 0.0 {
        return 0.0;
    }
    let impact = ((1.0 - distance / radius) * exposure)
        .clamp(0.0, 1.0);
    let mut dmg = ((impact * impact + impact) / 2.0) * 7.0
        * radius + 1.0;
    if difficulty == 1 {
        dmg = dmg / 2.0 + 1.0;
    } else if difficulty >= 3 {
        dmg *= 1.5;
    }
    dmg
}

/// Explosion, vanilla ray model: 16^3 shell rays with intensity
/// power*(0.7..1.3) decayed by (blast_resistance/5 + 0.3)*0.3 per
/// 0.3-block step decide destroyed blocks, so obsidian/water shield
/// what is behind them and a TNT crater is ragged, not a sphere.
/// Damage falls off over radius 2*power and is scaled by exposure
/// (rays from the centre to the victim not blocked by solid
/// blocks). TNT blocks caught in the blast chain-prime (random
/// 10..=29 tick fuse, prime hop) instead of dropping; other
/// destroyed blocks drop with chance 1/power when doTileDrops.
/// Primed TNT already in the blast is pushed, not damaged.
/// `griefing` is the caller's block-destruction decision: TNT
/// always passes true (mobGriefing does not gate TNT in vanilla;
/// underwater TNT passes false), creeper/fireball pass
/// ctx.mob_griefing at their emission sites.
#[allow(clippy::too_many_arguments)]
/// Blocks a wind burst toggles (vanilla): non-iron doors and
/// trapdoors, buttons, levers, fence gates; lit candles are
/// extinguished instead. The server applies the state flip
/// for blocks within the burst radius.
pub fn wind_burst_toggleable(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    (is_door_block(name) && short != "iron_door")
        || (short.ends_with("_trapdoor") && short != "iron_trapdoor")
        || short.ends_with("_button") || short == "button"
        || short == "lever"
        || short.ends_with("_fence_gate")
}

pub fn explode(entities: &mut [Mob], players: &[PlayerView],
               world: &dyn BlockAccess, pos: DVec3, power: f64,
               dimension: i32, griefing: bool,
               source: Option<TargetRef>, ctx: &TickContext,
               rng: &mut Rng) -> Vec<EntityEvent> {
    // Wind burst sentinel: negative power (breeze -3.0,
    // player -1.2, mace wind-burst enchants may reuse it).
    // Vanilla wind burst is an explosion with NO block damage
    // and NO entity damage — knockback only, scaled by
    // exposure, plus toggling doors/trapdoors/buttons/levers/
    // fence gates and extinguishing candles (server hook via
    // `wind_burst_toggleable`; block state writes are the
    // server's). This used to be power 0.0 = sound only, so
    // wind charges did literally nothing.
    if power < 0.0 {
        let burst = -power;
        let knock_mult = if burst >= 3.0 { 1.0 } else { 1.22 };
        let radius = burst * 1.6;
        let mut events = vec![
            EntityEvent::Sound {
                name: "entity.wind_charge.wind_burst".into(),
                position: pos, volume: 1.0, pitch: 1.0,
                dimension },
            EntityEvent::Particle {
                name: "minecraft:wind_burst_particle".into(),
                position: pos, dimension },
        ];
        for p in players {
            if p.dimension != dimension || !p.spawned || p.dead
                || p.gamemode == 3
            {
                continue;
            }
            let d = dist(p.position, pos);
            if d < radius {
                let strength = (1.0 - d / radius) * knock_mult;
                events.push(EntityEvent::PlayerDamage {
                    player_id: p.runtime_id, amount: 0.0,
                    cause: "wind_burst".into(),
                    knockback_from: Some(pos),
                    knockback_strength: strength,
                });
            }
        }
        for e in entities.iter_mut() {
            if e.dimension != dimension || e.dead {
                continue;
            }
            let d = dist(e.position, pos);
            if d >= radius {
                continue;
            }
            let dx = e.position[0] - pos[0];
            let dz = e.position[2] - pos[2];
            let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
            let strength =
                (1.0 - d / radius) * knock_mult * 0.8;
            e.velocity[0] += dx / norm * strength;
            e.velocity[1] = e.velocity[1]
                .max(strength * 0.7);
            e.velocity[2] += dz / norm * strength;
            e.fall_distance = 0.0;
            events.push(EntityEvent::MobMoved {
                id: e.runtime_id, position: e.position,
                yaw: e.yaw, head_yaw: e.head_yaw,
                pitch: e.pitch, on_ground: e.on_ground,
            });
        }
        return events;
    }
    let mut events = vec![
        EntityEvent::Sound { name: EXPLOSION_SOUND.into(),
                             position: pos, volume: 4.0,
                             pitch: rng.uniform(0.8, 1.0), dimension },
        EntityEvent::Particle { name: EXPLOSION_PARTICLE.into(),
                                position: pos, dimension },
    ];
    if power == 0.0 {
        return events;
    }
    let radius = power * 2.0;
    // Exposure: fraction of sample rays centre->victim bbox that
    // reach it without crossing a solid, blast-stopping block.
    let exposure = |target: DVec3, half_w: f64, height: f64| -> f64 {
        let mut clear = 0;
        let mut total = 0;
        for dx in [-half_w, 0.0, half_w] {
            for dy in [0.1, height * 0.5, height - 0.1] {
                for dz in [-half_w, 0.0, half_w] {
                    total += 1;
                    let end = [target[0] + dx, target[1] + dy,
                               target[2] + dz];
                    let d = dist(pos, end).max(1e-9);
                    let steps = (d / 0.15).ceil() as i32;
                    let mut blocked = false;
                    for i in 1..steps {
                        let t = i as f64 / steps as f64;
                        let p = [pos[0] + (end[0] - pos[0]) * t,
                                 pos[1] + (end[1] - pos[1]) * t,
                                 pos[2] + (end[2] - pos[2]) * t];
                        // Vanilla exposure raycast: ANY solid
                        // block between centre and victim
                        // blocks the ray (stone wall = cover).
                        // The old blast-resistance>=100 gate
                        // meant only obsidian/water shielded,
                        // so explosions dealt near-full damage
                        // through walls (EXBY: far above
                        // vanilla).
                        if world.is_solid(
                            p[0].floor() as i32,
                            p[1].floor() as i32,
                            p[2].floor() as i32, dimension)
                        {
                            blocked = true;
                            break;
                        }
                    }
                    if !blocked {
                        clear += 1;
                    }
                }
            }
        }
        clear as f64 / total as f64
    };
    let dmg_for = |dist_: f64, seen: f64| {
        let impact = ((1.0 - dist_ / radius) * seen)
            .clamp(0.0, 1.0);
        (impact, explosion_damage(power, dist_, seen,
                                  ctx.difficulty))
    };
    for p in players {
        if p.dimension != dimension || !p.spawned
            || !crate::inventory::gameplay::explosion_can_damage_player(
                p.gamemode, p.dead)
        {
            continue;
        }
        // Vanilla distance is explosion centre to the
        // victim's feet position, not the chest (the +0.9
        // centre inflated close-range damage).
        let d = dist(p.position, pos);
        if d < radius {
            let seen = exposure(p.position, 0.3, 1.8);
            if seen <= 0.0 {
                continue;
            }
            let (impact, dmg) = dmg_for(d, seen);
            events.push(EntityEvent::PlayerDamage {
                player_id: p.runtime_id, amount: dmg,
                cause: "explosion".into(), knockback_from: Some(pos),
                knockback_strength: impact,
            });
        }
    }
    for e in entities.iter_mut() {
        if e.dimension != dimension || e.dead
            || e.short == "xp_orb" || e.short == "item"
        {
            continue;
        }
        let centre = [e.position[0], e.position[1] + 0.49,
                      e.position[2]];
        let d = dist(e.position, pos);
        if d >= radius {
            continue;
        }
        let dx = e.position[0] - pos[0];
        let dy = centre[1] - pos[1];
        let dz = e.position[2] - pos[2];
        let norm = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-9);
        if e.short == "tnt" {
            // Blasted primed TNT flies, fuse unchanged (vanilla).
            let seen = exposure(e.position, 0.49, 0.98);
            let impact = (1.0 - d / radius) * seen;
            e.velocity[0] += dx / norm * impact;
            e.velocity[1] += dy / norm * impact;
            e.velocity[2] += dz / norm * impact;
            events.push(EntityEvent::MobMoved {
                id: e.runtime_id, position: e.position, yaw: e.yaw,
                head_yaw: e.head_yaw, pitch: e.pitch,
                on_ground: e.on_ground,
            });
            continue;
        }
        let (w, h) = generic_entity_size(&e.short);
        let seen = exposure(e.position, w / 2.0, h);
        if seen <= 0.0 {
            continue;
        }
        let (impact, dmg) = dmg_for(d, seen);
        let hnorm = (dx * dx + dz * dz).sqrt().max(1e-9);
        let (_, ev) = damage_mob(
            e, dmg, source, "explosion",
            Some((dx / hnorm * impact, dz / hnorm * impact)),
            ctx, Some(world));
        events.extend(ev);
    }
    if griefing {
        // Vanilla ray cast over the 16^3 shell.
        let mut destroyed: HashSet<(i32, i32, i32)> = HashSet::new();
        for i in 0..16 {
            for j in 0..16 {
                for k in 0..16 {
                    if i != 0 && i != 15 && j != 0 && j != 15
                        && k != 0 && k != 15
                    {
                        continue;
                    }
                    let dir = [i as f64 / 7.5 - 1.0,
                               j as f64 / 7.5 - 1.0,
                               k as f64 / 7.5 - 1.0];
                    let len = (dir[0] * dir[0] + dir[1] * dir[1]
                        + dir[2] * dir[2]).sqrt().max(1e-9);
                    let step = [dir[0] / len * 0.3,
                                dir[1] / len * 0.3,
                                dir[2] / len * 0.3];
                    let mut intensity = power * rng.uniform(0.7, 1.3);
                    let mut p = pos;
                    while intensity > 0.0 {
                        let cell = (p[0].floor() as i32,
                                    p[1].floor() as i32,
                                    p[2].floor() as i32);
                        let name = world.block_name(
                            cell.0, cell.1, cell.2, dimension);
                        let res = blast_resistance(&name);
                        if res.is_finite() && !matches!(&*name,
                            "minecraft:air" | "minecraft:cave_air"
                            | "minecraft:void_air")
                        {
                            intensity -= (res / 5.0 + 0.3) * 0.3;
                            if intensity > 0.0 {
                                destroyed.insert(cell);
                            }
                        }
                        p = [p[0] + step[0], p[1] + step[1],
                             p[2] + step[2]];
                        intensity -= 0.3 * 0.75;
                    }
                }
            }
        }
        // Deterministic order (chain primes / drops reproducible).
        let mut cells: Vec<(i32, i32, i32)> =
            destroyed.into_iter().collect();
        cells.sort();
        for (bx, by, bz) in cells {
            let name = world.block_name(bx, by, bz, dimension)
                .into_owned();
            if matches!(name.as_str(), "minecraft:air"
                        | "minecraft:cave_air" | "minecraft:void_air"
                        | "minecraft:water" | "minecraft:flowing_water"
                        | "minecraft:lava" | "minecraft:flowing_lava")
            {
                continue;
            }
            events.push(EntityEvent::SetBlock {
                x: bx, y: by, z: bz,
                name: "minecraft:air".into(), dimension,
            });
            if name == "minecraft:tnt" {
                // Chain prime: short random fuse + hop + hiss,
                // never an item drop.
                let fuse = tnt_chain_fuse(rng);
                let angle = rng.uniform(0.0, std::f64::consts::TAU);
                let at = [bx as f64 + 0.5, by as f64,
                          bz as f64 + 0.5];
                events.push(EntityEvent::Sound {
                    name: TNT_PRIME_SOUND.into(), position: at,
                    volume: 1.0, pitch: 1.0, dimension,
                });
                events.push(EntityEvent::SpawnMob {
                    kind: "minecraft:tnt".into(), position: at,
                    dimension, baby: false,
                    // size = fuse ticks for tnt (see
                    // spawn_mob_difficulty).
                    size: Some(fuse as i32), persistent: true,
                    natural: false,
                    velocity: tnt_prime_velocity(angle),
                    color: None,
                });
            } else if ctx.do_tile_drops
                && rng.chance(explosion_drop_chance(power))
            {
                events.push(EntityEvent::SpawnItem {
                    name, count: 1,
                    position: [bx as f64 + 0.5, by as f64 + 0.5,
                               bz as f64 + 0.5],
                    velocity: [rng.uniform(-0.1, 0.1), 0.2,
                               rng.uniform(-0.1, 0.1)],
                    pickup_delay: 10, dimension,
                });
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
        || !crate::inventory::gameplay::can_attack_mob(
            player.gamemode, player.dead)
    {
        return (false, Vec::new());
    }
    // Vanilla melee incl. weapon enchants (0.6.1: sharpness/smite/
    // bane/knockback/fire-aspect previously applied only in PvP,
    // never against mobs — Fire Aspect swords did not ignite mobs).
    let critical = player.velocity[1] < -0.1 && !player.on_ground
        && !player.sprinting;
    let result = crate::inventory::gameplay::melee_attack(
        player.held_item.as_deref(), &player.held_enchants, critical,
        player.sprinting, player.strength, player.weakness,
        crate::inventory::gameplay::mob_target_class(&e.short));
    let dmg = result.damage;
    let mut events = Vec::new();
    if critical {
        events.push(EntityEvent::Particle {
            name: "minecraft:critical_hit_emitter".into(),
            position: e.position, dimension: e.dimension,
        });
    }
    let dx = e.position[0] - player.position[0];
    let dz = e.position[2] - player.position[2];
    let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
    // melee_attack knockback is velocity-scale (0.4 base); the mob
    // path historically used 0.4/0.7 — keep magnitude comparable.
    let kb = result.knockback;
    // Swing is server::swing_arm (Animate); the old bogus
    // ActorEvent 0 here double-played (072-animations).
    // 072: record Looting for kill_mob (previously the enchant
    // had no effect on mob drops at all).
    e.looting_level = crate::inventory::gameplay::enchant_level(
        &player.held_enchants, "looting");
    let (dealt, ev) = damage_mob(
        e, dmg, Some(TargetRef::Player(player.runtime_id)), "melee",
        Some((dx / norm * kb, dz / norm * kb)), ctx, world);
    events.extend(ev);
    if dealt > 0.0 && result.fire_ticks > 0 && !e.dead {
        // Fire Aspect: 4s per level (fire-immune mobs handled by
        // the fire tick / damage cause checks).
        let immune = e.def().map(|d| d.fire_immune).unwrap_or(false);
        if !immune {
            e.fire_ticks = e.fire_ticks.max(result.fire_ticks);
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id,
            });
        }
    }
    if dealt > 0.0
        && player.held_item.as_deref().and_then(weapon_damage).is_some()
    {
        events.push(EntityEvent::DamageHeld { player_id: player.runtime_id });
    }
    (dealt > 0.0, events)
}

/// Right-click a mob (Python `interact_mob`): feed/breed, shear, milk,
/// barter, ignite creeper, villager message.
/// Mobs a player can saddle/ride (server sends SetActorLink +
/// seat sync when `rider_id` becomes the player; see the
/// `velors:mount` message marker in [`interact_mob`]).
pub fn is_rideable(short: &str) -> bool {
    matches!(short, "horse" | "donkey" | "mule" | "skeleton_horse"
             | "zombie_horse" | "camel" | "pig" | "strider"
             | "llama" | "trader_llama")
}

/// Dye item -> Bedrock colour index (collar/wool).
pub fn dye_color_of(item: &str) -> Option<i32> {
    let short = item.rsplit(':').next().unwrap_or(item);
    let name = short.strip_suffix("_dye")?;
    SHEEP_COLORS.iter().position(|c| *c == name)
        .map(|i| i as i32)
}

/// Apply a status effect to a mob (server splash/lingering
/// hook): weakness gates zombie-villager curing, poison/
/// wither tick via fire-style damage in tick_one_mob timers
/// stored as brain memories.
pub fn apply_mob_effect(e: &mut Mob, name: &str, ticks: i64,
                        ctx: &TickContext) {
    // 072: instant effects + absorption + the timed effects that
    // used to be silently dropped. Amplifier is not in this
    // signature (server hook: pass it for level-scaled values);
    // level-I values are used.
    let undead = crate::inventory::gameplay::mob_target_class(&e.short)
        == "undead";
    match name {
        "weakness" => e.weakness_ticks = e.weakness_ticks.max(ticks),
        // Instant Health heals living, harms undead (vanilla);
        // Instant Damage is the reverse. Level I = 4 / 6.
        "instant_health" | "healing" => {
            if undead {
                let _ = damage_mob(e, 4.0, None, "magic", None,
                                   ctx, None);
            } else if !e.dead {
                e.health = (e.health + 4.0).min(e.max_health);
            }
        }
        "instant_damage" | "harming" => {
            if undead {
                if !e.dead {
                    e.health = (e.health + 4.0).min(e.max_health);
                }
            } else {
                let _ = damage_mob(e, 6.0, None, "magic", None,
                                   ctx, None);
            }
        }
        "absorption" => {
            e.absorption = e.absorption.max(4.0);
            e.brain.set("effect_absorption", None,
                        Some(e.position), ctx.tick,
                        ticks.max(0) as u64);
        }
        "poison" | "wither" | "regeneration" | "slowness"
        | "speed" | "strength" | "fire_resistance"
        | "invisibility" | "levitation" | "slow_falling"
        | "water_breathing" | "resistance" | "jump_boost"
        | "night_vision" | "haste" | "mining_fatigue"
        | "blindness" | "nausea" | "hunger" | "health_boost"
        | "conduit_power" | "dolphins_grace" | "bad_omen"
        | "hero_of_the_village" | "darkness" | "glowing"
        | "luck" | "unluck" | "saturation" => {
            // Poison/regen do not affect undead (vanilla).
            if undead && matches!(name, "poison" | "regeneration") {
                return;
            }
            let key: &'static str = match name {
                "poison" => "effect_poison",
                "wither" => "effect_wither",
                "regeneration" => "effect_regeneration",
                "slowness" => "effect_slowness",
                "speed" => "effect_speed",
                "strength" => "effect_strength",
                "fire_resistance" => "effect_fire_resistance",
                "invisibility" => "effect_invisibility",
                "levitation" => "effect_levitation",
                "slow_falling" => "effect_slow_falling",
                "water_breathing" => "effect_water_breathing",
                "resistance" => "effect_resistance",
                "jump_boost" => "effect_jump_boost",
                "night_vision" => "effect_night_vision",
                "haste" => "effect_haste",
                "mining_fatigue" => "effect_mining_fatigue",
                "blindness" => "effect_blindness",
                "nausea" => "effect_nausea",
                "hunger" => "effect_hunger",
                "health_boost" => "effect_health_boost",
                "conduit_power" => "effect_conduit_power",
                "dolphins_grace" => "effect_dolphins_grace",
                "bad_omen" => "effect_bad_omen",
                "hero_of_the_village" => "effect_hero",
                "darkness" => "effect_darkness",
                "glowing" => "effect_glowing",
                "luck" => "effect_luck",
                "unluck" => "effect_unluck",
                _ => "effect_saturation",
            };
            e.brain.set(key, None, Some(e.position), ctx.tick,
                        ticks.max(0) as u64);
        }
        _ => {}
    }
}

pub fn interact_mob(e: &mut Mob, player: &PlayerView, ctx: &TickContext)
    -> (bool, Vec<EntityEvent>)
{
    let mut events = Vec::new();
    if e.dead || e.dimension != player.dimension
        || dist(player.position, e.position) > 7.0
        || !crate::inventory::gameplay::can_interact_entity(
            player.gamemode, player.dead)
    {
        return (false, events);
    }
    let held = player.held_item.as_deref();
    let pos = e.position;
    // --- owner / tame / sit / collar ---
    if matches!(e.short.as_str(), "wolf" | "cat" | "parrot")
        && e.owner == Some(player.runtime_id)
    {
        if let Some(color) = held.and_then(dye_color_of) {
            e.color = color;
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
        let is_food = held.map(|h| e.def()
            .map(|d| d.food.contains(&h)).unwrap_or(false))
            .unwrap_or(false);
        if is_food && e.health < e.max_health {
            // Feeding a hurt tamed mob heals it (wolf meat).
            e.health = (e.health + 4.0).min(e.max_health);
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 60, data: 0 });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
        if held.is_none() && e.short != "parrot" {
            e.sitting = !e.sitting;
            e.target = None;
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
    }
    // --- lead attach / detach ---
    if held == Some("minecraft:lead")
        && !matches!(e.short.as_str(), "villager" | "wandering_trader")
        && e.leashed_by.is_none()
    {
        e.leashed_by = Some(player.runtime_id);
        e.tags.insert("velors:leashed".into());
        e.persistent = true;
        events.push(EntityEvent::ConsumeHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    if held.is_none() && e.leashed_by == Some(player.runtime_id)
        && !is_rideable(&e.short)
        && e.owner != Some(player.runtime_id)
    {
        e.leashed_by = None;
        e.tags.remove("velors:leashed");
        events.push(EntityEvent::SpawnItem {
            name: "minecraft:lead".into(), count: 1, position: pos,
            velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
            dimension: e.dimension,
        });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // --- saddle / chest / mount / horse breaking ---
    if is_rideable(&e.short) && !e.baby {
        if held == Some("minecraft:saddle") && !e.saddled
            && !matches!(e.short.as_str(), "llama" | "trader_llama")
        {
            e.saddled = true;
            e.tags.insert("velors:saddled".into());
            e.persistent = true;
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
        if held == Some("minecraft:chest") && !e.chested
            && matches!(e.short.as_str(),
                        "donkey" | "mule" | "llama" | "trader_llama")
        {
            e.chested = true;
            e.persistent = true;
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
        if held.is_none() || held == Some("minecraft:carrot_on_a_stick")
            || held == Some("minecraft:warped_fungus_on_a_stick")
        {
            let horse_family = matches!(e.short.as_str(),
                "horse" | "donkey" | "mule" | "camel"
                | "skeleton_horse" | "zombie_horse");
            if horse_family && e.owner.is_none()
                && !matches!(e.short.as_str(),
                             "skeleton_horse" | "zombie_horse")
            {
                // Breaking: each mount attempt raises temper;
                // success chance = temper/100 (vanilla).
                e.temper = (e.temper + 5).min(100);
                if e.rng.chance(e.temper as f64 / 100.0) {
                    e.owner = Some(player.runtime_id);
                    e.persistent = true;
                    e.tags.insert("velors:tamed".into());
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 21, data: 0 });
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                } else {
                    // Bucked off.
                    e.velocity = [e.rng.uniform(-0.3, 0.3), 0.4,
                                  e.rng.uniform(-0.3, 0.3)];
                    if let Some(s) = sound_event(e, "angry", 1.0, None) {
                        events.push(s);
                    }
                    return (true, events);
                }
            }
            if e.saddled || matches!(e.short.as_str(),
                    "llama" | "trader_llama" | "skeleton_horse"
                    | "zombie_horse")
            {
                // Mount: server hook turns rider_id + this
                // marker into SetActorLink/seat packets.
                e.rider_id = Some(player.runtime_id);
                e.sitting = false;
                events.push(EntityEvent::Message {
                    player_id: player.runtime_id,
                    text: format!("velors:mount:{}", e.runtime_id),
                });
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
                return (true, events);
            }
            if horse_family {
                events.push(EntityEvent::Message {
                    player_id: player.runtime_id,
                    text: "Saddle it first to ride".into(),
                });
                return (true, events);
            }
        }
    }
    // Camel sit toggle (owner, empty hand, not riding).
    if e.short == "camel" && held.is_none()
        && e.owner == Some(player.runtime_id)
        && e.rider_id.is_none()
    {
        e.sitting = !e.sitting;
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // --- zombie villager curing: weakness + golden apple ---
    if e.short == "zombie_villager"
        && held == Some("minecraft:golden_apple")
    {
        if e.weakness_ticks > 0 && e.conversion_ticks == 0 {
            e.conversion_ticks = 1; // curing timer runs in AI
            e.brain.set("curing", None, Some(pos), ctx.tick,
                        e.rng.randint(3600, 6000) as u64);
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            if let Some(s) = sound_event(e, "cure", 1.0, None) {
                events.push(s);
            }
        } else {
            events.push(EntityEvent::Message {
                player_id: player.runtime_id,
                text: "It needs weakness first".into(),
            });
        }
        return (true, events);
    }
    // --- allay: give it an item to seek, it bonds to you ---
    if e.short == "allay" {
        if let Some(item) = held {
            e.held_item = Some(item.to_string());
            e.owner = Some(player.runtime_id);
            e.persistent = true;
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 21, data: 0 });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
        if e.held_item.is_some() {
            let item = e.held_item.take().unwrap();
            events.push(EntityEvent::SpawnItem {
                name: item, count: 1, position: pos,
                velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
                dimension: e.dimension,
            });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
            return (true, events);
        }
    }
    // --- mooshroom shear -> cow + mushrooms ---
    if e.short == "mooshroom" && held == Some("minecraft:shears")
        && !e.baby
    {
        events.push(EntityEvent::DamageHeld {
            player_id: player.runtime_id });
        for _ in 0..5 {
            events.push(EntityEvent::SpawnItem {
                name: if e.variant == 1 {
                    "minecraft:brown_mushroom".into()
                } else {
                    "minecraft:red_mushroom".into()
                },
                count: 1, position: pos,
                velocity: [e.rng.uniform(-0.1, 0.1), 0.2,
                           e.rng.uniform(-0.1, 0.1)],
                pickup_delay: 10, dimension: e.dimension,
            });
        }
        events.extend(convert_mob(e, "cow"));
        return (true, events);
    }
    // --- villager food gift (breeding willingness) ---
    if e.short == "villager" && !e.baby {
        let food_value = match held {
            Some("minecraft:bread") => 4,
            Some("minecraft:carrot") | Some("minecraft:potato")
            | Some("minecraft:beetroot") => 1,
            Some("minecraft:cooked_beef")
            | Some("minecraft:cooked_porkchop") => 4,
            _ => 0,
        };
        if food_value > 0 {
            if let Some(state) = e.villager.as_mut() {
                state.food_level += food_value;
            }
            events.push(EntityEvent::ConsumeHeld {
                player_id: player.runtime_id });
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 21, data: 0 });
            return (true, events);
        }
    }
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
    if matches!(e.short.as_str(), "cow" | "mooshroom" | "goat")
        && held == Some("minecraft:bucket") && !e.baby
    {
        // 072: marker for server to swap bucket -> milk_bucket
        // (the old "milk" text leaked into chat if reached).
        events.push(EntityEvent::Message {
            player_id: player.runtime_id,
            text: "velors:replace_held:minecraft:milk_bucket".into(),
        });
        return (true, events);
    }
    // --- 072 interact completeness ---
    // Sheep dye (wool colour; sheared sheep regrow dyed wool —
    // do NOT un-shear, that was a server pre-dispatch bug).
    if e.short == "sheep" {
        if let Some(color) = held.and_then(dye_color_of) {
            if color != e.color {
                e.color = color;
                events.push(EntityEvent::ConsumeHeld {
                    player_id: player.runtime_id });
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
                return (true, events);
            }
            return (false, events);
        }
    }
    // Snow golem shear: carved pumpkin once only.
    if e.short == "snow_golem" && held == Some("minecraft:shears")
        && !e.tags.contains("velors:pumpkin_sheared")
    {
        e.tags.insert("velors:pumpkin_sheared".into());
        events.push(EntityEvent::DamageHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::SpawnItem {
            name: "minecraft:carved_pumpkin".into(), count: 1,
            position: pos, velocity: [0.0, 0.2, 0.0],
            pickup_delay: 10, dimension: e.dimension,
        });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // Bogged shear: mushrooms once only.
    if e.short == "bogged" && held == Some("minecraft:shears")
        && !e.tags.contains("velors:mushrooms_sheared")
    {
        e.tags.insert("velors:mushrooms_sheared".into());
        events.push(EntityEvent::DamageHeld {
            player_id: player.runtime_id });
        for name in ["minecraft:red_mushroom",
                     "minecraft:brown_mushroom"] {
            events.push(EntityEvent::SpawnItem {
                name: name.into(), count: 1, position: pos,
                velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
                dimension: e.dimension,
            });
        }
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // Mooshroom + bowl -> mushroom stew (brown mooshroom with
    // flower stew is NBT-dependent; plain stew here).
    if e.short == "mooshroom" && held == Some("minecraft:bowl")
        && !e.baby
    {
        events.push(EntityEvent::Message {
            player_id: player.runtime_id,
            text: "velors:replace_held:minecraft:mushroom_stew"
                .into(),
        });
        return (true, events);
    }
    // Armadillo brush -> scute (brush takes durability).
    if e.short == "armadillo" && held == Some("minecraft:brush") {
        events.push(EntityEvent::DamageHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::SpawnItem {
            name: "minecraft:armadillo_scute".into(), count: 1,
            position: pos, velocity: [0.0, 0.2, 0.0],
            pickup_delay: 10, dimension: e.dimension,
        });
        if let Some(snd) = sound_event(e, "brush", 1.0, None) {
            events.push(snd);
        }
        return (true, events);
    }
    // Horse armor equip (horse only; stored as tag + armored
    // flag, metadata sync is the server hook).
    if e.short == "horse" && !e.armored
        && held.map(|h| h.ends_with("_horse_armor")).unwrap_or(false)
    {
        e.armored = true;
        e.tags.insert(format!("velors:horse_armor:{}",
                              held.unwrap()));
        e.persistent = true;
        events.push(EntityEvent::ConsumeHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // Wolf armor equip (tamed wolf).
    if e.short == "wolf" && e.owner.is_some() && !e.armored
        && held == Some("minecraft:wolf_armor")
    {
        e.armored = true;
        e.tags.insert("velors:wolf_armor".into());
        events.push(EntityEvent::ConsumeHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    // Llama carpet decoration (colour from carpet dye).
    if matches!(e.short.as_str(), "llama" | "trader_llama") {
        if let Some(h) = held {
            if h.ends_with("_carpet") {
                let dye = h.trim_end_matches("_carpet")
                    .rsplit(':').next().unwrap_or("");
                if let Some(color) = SHEEP_COLORS.iter()
                    .position(|c| *c == dye)
                {
                    e.color = color as i32;
                    e.tags.insert(format!("velors:carpet:{}", h));
                    events.push(EntityEvent::ConsumeHeld {
                        player_id: player.runtime_id });
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                    return (true, events);
                }
            }
        }
    }
    // Bucket-catch aquatic mobs (fish/axolotl/tadpole): mob is
    // removed, held bucket becomes the filled bucket (marker).
    if held == Some("minecraft:bucket") {
        if let Some(filled) = crate::inventory::items::
            bucket_fill(&e.kind)
        {
            if matches!(e.short.as_str(),
                        "cod" | "salmon" | "tropical_fish"
                        | "pufferfish" | "axolotl" | "tadpole")
            {
                e.dead = true;
                e.death_ticks = DEATH_TICKS;
                events.push(EntityEvent::Message {
                    player_id: player.runtime_id,
                    text: format!("velors:replace_held:{}", filled),
                });
                events.push(EntityEvent::RemoveMob {
                    id: e.runtime_id });
                return (true, events);
            }
        }
    }
    if e.short == "creeper" && held == Some("minecraft:flint_and_steel") {
        // Flint-ignited: cannot defuse, explodes even with no
        // target (vanilla). The tag survives the combat branch
        // overwriting goal=Fuse with Combat every tick, which
        // used to silently un-ignite it.
        e.tags.insert("velors:ignited".into());
        if e.fuse == 0 {
            if let Some(snd) = sound_event(e, "fuse", 1.0, None) {
                events.push(snd);
            }
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 32, data: 0,
            }); // creeper prime
        }
        e.fuse = e.fuse.max(1);
        e.goal = Goal::Fuse;
        events.push(EntityEvent::MobMetadataDirty {
            id: e.runtime_id });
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
    if e.short == "villager" || e.short == "wandering_trader" {
        // Trading: mark the partner (villager stands still and
        // faces them); the server builds the Bedrock
        // UpdateTrade packet from `trade_ui_data(e, player)`
        // when it sees the `velors:trade:<id>` marker (and
        // applies execute_trade on the client's trade packet).
        let (profession, level, offers) = {
            let state =
                e.villager.get_or_insert_with(Default::default);
            if !(e.baby || state.profession == "nitwit"
                 || state.profession == "none")
            {
                state.trading_with = Some(player.runtime_id);
                state.sleeping = false;
            }
            (state.profession, state.level,
             state.offers.iter()
                 .filter(|o| !o.is_out_of_stock()).count())
        };
        if e.baby || profession == "nitwit" || profession == "none" {
            if let Some(s) = sound_event(e, "no", 1.0, None) {
                events.push(s);
            }
            events.push(EntityEvent::Message {
                player_id: player.runtime_id,
                text: if e.baby {
                    "Villager: too young to trade".into()
                } else if profession == "nitwit" {
                    "Villager: nitwit, cannot trade".into()
                } else {
                    "Villager: unemployed (no job site claimed)".into()
                },
            });
            return (true, events);
        }
        events.push(EntityEvent::Message {
            player_id: player.runtime_id,
            text: format!("velors:trade:{}", e.runtime_id),
        });
        events.push(EntityEvent::Message {
            player_id: player.runtime_id,
            text: format!(
                "Villager: {} level {} ({} offers in stock)",
                profession, level, offers),
        });
        if let Some(s) = sound_event(e, "haggle", 1.0, None) {
            events.push(s);
        }
        return (true, events);
    }
    if e.short == "iron_golem" && held == Some("minecraft:iron_ingot")
        && e.health < e.max_health
    {
        e.health = (e.health + 25.0).min(e.max_health);
        events.push(EntityEvent::ConsumeHeld {
            player_id: player.runtime_id });
        events.push(EntityEvent::ActorEvent {
            id: e.runtime_id, event: 60, data: 0 });
        // Health sync + crack-stage metadata refresh.
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        return (true, events);
    }
    if matches!(e.short.as_str(), "wolf" | "cat" | "parrot")
        && held.map(|h| e.def().map(|d| d.food.contains(&h))
                        .unwrap_or(false)).unwrap_or(false)
        && e.owner.is_none()
    {
        // Taming attempt (bone/fish/seeds): 1/3 chance, then
        // the mob is owned, persistent, calm and sits (wolf).
        events.push(EntityEvent::ConsumeHeld {
            player_id: player.runtime_id });
        if e.rng.chance(1.0 / 3.0) {
            e.owner = Some(player.runtime_id);
            e.persistent = true;
            e.angry = false;
            e.target = None;
            e.brain.anger = 0;
            e.tags.insert("velors:tamed".into());
            if e.short == "wolf" {
                e.sitting = true;
                e.max_health = 40.0; // tamed wolf health (Bedrock)
                e.health = e.max_health;
            }
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 21, data: 0 });
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        } else {
            events.push(EntityEvent::Particle {
                name: "minecraft:basic_smoke_particle".into(),
                position: pos, dimension: e.dimension,
            });
        }
        return (true, events);
    }
    if let (Some(d), Some(name)) = (e.def(), held) {
        if d.food.contains(&name) {
            if e.baby {
                // Vanilla: feeding a baby cuts remaining growth
                // time by 10% (not a flat amount).
                e.growth += (24000u64.saturating_sub(e.growth)) / 10;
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
    // Brain walk-target memory: every steering decision is
    // recorded (read by investigate/POI logic + plugins).
    e.brain.set("walk_target", None, Some(goal), ctx.tick, 20);
    let mut speed = e.def().map(|d| d.speed).unwrap_or(2.0)
        * speed_mult * e.move_speed_mult;
    if e.brain.has("effect_slowness", ctx.tick) {
        speed *= 0.85;
    }
    if e.brain.has("effect_speed", ctx.tick) {
        speed *= 1.2;
    }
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
    // Direct steering must not walk a straight line over lava /
    // fire / cactus / magma just because the eye line is clear
    // (vanilla navigation costs those cells; A* already rejects
    // them, the LOS shortcut bypassed it). Sample the ground
    // along the segment; a hazard forces the path branch.
    let has_los = has_los && {
        let fire_immune = e.def().map(|d| d.fire_immune)
            .unwrap_or(false);
        let steps = ((d * 2.0) as i32).clamp(1, 24);
        let mut clear = true;
        for i in 1..steps {
            let t = i as f64 / steps as f64;
            let sx = pos[0] + (goal[0] - pos[0]) * t;
            let sz = pos[2] + (goal[2] - pos[2]) * t;
            let sy = (pos[1] + (goal[1] - pos[1]) * t).floor() as i32;
            for yy in [sy, sy - 1] {
                let name = world.block_name(
                    sx.floor() as i32, yy, sz.floor() as i32,
                    e.dimension);
                if matches!(&*name, "minecraft:fire"
                        | "minecraft:soul_fire" | "minecraft:cactus"
                        | "minecraft:campfire"
                        | "minecraft:soul_campfire"
                        | "minecraft:sweet_berry_bush"
                        | "minecraft:powder_snow")
                    || (!fire_immune && matches!(&*name,
                        "minecraft:lava" | "minecraft:flowing_lava"
                        | "minecraft:magma_block"))
                {
                    clear = false;
                }
            }
            if !clear {
                break;
            }
        }
        clear
    };
    if !has_los {
        // Cached path still leads to (near) this goal and has
        // waypoints left: keep following it, push the repath out,
        // and leave the A* budget for mobs that truly need it.
        let cached_ok = e.path.as_ref().map(|path| {
            e.path_index < path.len()
                && e.path_goal.map(|g| dist_xz(g, goal) <= 2.5)
                    .unwrap_or(false)
        }).unwrap_or(false);
        if cached_ok && now >= e.repath_tick {
            e.repath_tick = now + 10;
        }
        if !cached_ok && now >= e.repath_tick && e.path_token {
            e.path_token = false;
            e.repath_tick = now + e.rng.randint(10, 20) as u64;
            let can_doors = e.short == "villager"
                || (e.short == "zombie" && ctx.difficulty == 3);
            e.path = find_path_wide(world, e.dimension, &e.short,
                               e.height().ceil() as i32, can_doors,
                               e.position, goal, e.width());
            e.path_goal = Some(goal);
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
                // Navigation stuck timeout (Horizon nav.rs
                // timeout_node/timer): if the same waypoint is
                // still the target after ~5s, the path is stale
                // (door closed, block placed, wedged corner) —
                // abandon it and force a repath instead of
                // pushing against the obstacle forever.
                let key = [waypoint[0].round(), waypoint[1],
                           waypoint[2].round()];
                match e.brain.get("path_waypoint", now) {
                    Some(mem) if mem.pos == Some(key) => {
                        if now.saturating_sub(mem.value as u64) > 100
                        {
                            e.path = None;
                            e.path_goal = None;
                            e.path_index = 0;
                            e.repath_tick = 0;
                            e.brain.erase("path_waypoint");
                            waypoint = goal;
                        }
                    }
                    _ => {
                        e.brain.set_value("path_waypoint", None,
                                          Some(key), now, 200,
                                          now as i32);
                    }
                }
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

/// Feet Y a mob could stand at in column (x,z) near its current
/// height, or None if the column is lava/deep water/a cliff drop
/// of more than 3 / a wall. Used to validate wander/flee targets.
fn standable_y(e: &Mob, world: &dyn BlockAccess, x: f64, z: f64)
    -> Option<f64>
{
    let (bx, bz) = (x.floor() as i32, z.floor() as i32);
    let base = e.position[1].floor() as i32;
    let height_cells = e.height().ceil() as i32;
    for dy in [0, 1, -1, 2, -2, -3] {
        let y = base + dy;
        if mob_walkable_wide(world, e.dimension, &e.short, height_cells,
                        e.short == "villager", bx, y, bz, e.width())
        {
            return Some(y as f64);
        }
    }
    None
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
        // Pick a destination the mob can actually stand on:
        // vanilla wander uses a land-position search, so targets
        // in lava/deep water/off a cliff are rejected and retried
        // (dumb suicidal wandering was a Phase D bug).
        let mut chosen = None;
        for _ in 0..6 {
            let angle = e.rng.uniform(0.0, std::f64::consts::TAU);
            let d = e.rng.uniform(4.0, 12.0);
            let tx = pos[0] + angle.cos() * d;
            let tz = pos[2] + angle.sin() * d;
            if let Some(ty) = standable_y(e, world, tx, tz) {
                chosen = Some([tx, ty, tz]);
                break;
            }
        }
        match chosen {
            Some(target) => e.wander_target = Some(target),
            None => {
                e.idle_until = now + e.rng.randint(40, 120) as u64;
                e.wander_target = None;
                return Desired::stop();
            }
        }
        e.idle_until = now + e.rng.randint(100, 300) as u64;
        e.path = None;
        e.path_goal = None;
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
    if world.is_solid(target[0].floor() as i32,
                      target[1].floor() as i32,
                      target[2].floor() as i32, e.dimension)
    {
        // Don't wedge into walls: pick a new swim target.
        e.wander_target = None;
        e.idle_until = 0;
        return Desired { vy: Some(0.0), ..Desired::stop() };
    }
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

/// Horizontal knockback vector from `from` toward `to`.
fn knockback_toward(from: DVec3, to: DVec3, strength: f64)
    -> Option<(f64, f64)>
{
    let dx = to[0] - from[0];
    let dz = to[2] - from[2];
    let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
    Some((dx / norm * strength, dz / norm * strength))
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
        // Lead by projectile flight time (dist/speed ticks),
        // not a fixed 6 ticks: point-blank shots used to lead
        // a strafing player by over a block, long shots not
        // at all. Cap the lead so a sprinting target at max
        // range is not over-led into a wall.
        let flight = (dist(eye, aim) / speed.max(0.1)).min(20.0);
        aim[0] += target_velocity[0] * flight;
        aim[2] += target_velocity[2] * flight;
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

/// Flee destination away from a threat that the mob can stand on:
/// try the direct away direction, then rotate in 45-degree steps
/// (panic used to run straight into lava/water/off cliffs).
fn safe_away(e: &Mob, world: &dyn BlockAccess, threat: DVec3)
    -> DVec3
{
    let pos = e.position;
    let dx = pos[0] - threat[0];
    let dz = pos[2] - threat[2];
    let dist = (dx * dx + dz * dz).sqrt().max(1.0);
    let flee_dist = dist.max(8.0);
    let base_angle = dz.atan2(dx);
    for step in [0.0, 0.785, -0.785, 1.571, -1.571, 2.356, -2.356] {
        let angle = base_angle + step;
        let tx = pos[0] + angle.cos() * flee_dist;
        let tz = pos[2] + angle.sin() * flee_dist;
        if let Some(ty) = standable_y(e, world, tx, tz) {
            return [tx, ty, tz];
        }
    }
    away_from(pos, threat)
}

/// Panic/flee steering with a cached destination: recomputing
/// `safe_away` every tick made the flee target flip side to
/// side as the threat moved, so panicking mobs jittered in
/// place instead of running. Reuse the brain flee target while
/// it is still away from the threat and not yet reached.
fn flee_desired(e: &mut Mob, world: &dyn BlockAccess,
                threat: DVec3, speed_mult: f64,
                ctx: &TickContext) -> Desired {
    let now = ctx.tick;
    let pos = e.position;
    let cached = e.brain.get("flee_target", now)
        .and_then(|m| m.pos)
        .filter(|t| dist_xz(*t, pos) > 1.2
            && dist_xz(*t, threat) > dist_xz(pos, threat) + 2.0);
    let target = match cached {
        Some(t) => t,
        None => {
            let t = safe_away(e, world, threat);
            e.brain.set("flee_target", None, Some(t), now, 30);
            t
        }
    };
    move_toward(e, world, target, speed_mult, ctx)
}

/// Sheep wool colour genetics (vanilla dye mixing subset).
pub fn sheep_color_mix(a: i32, b: i32, rng: &mut Rng) -> i32 {
    if a == b {
        return a;
    }
    // (white,black)->gray, (white,red)->pink,
    // (red,yellow)->orange, (blue,white)->light_blue,
    // (blue,green)->cyan, (red,blue)->purple, …
    let pair = (a.min(b), a.max(b));
    match pair {
        (0, 15) => 7,   // white + black = gray
        (0, 14) => 6,   // white + red = pink
        (4, 14) => 1,   // yellow + red = orange
        (0, 11) => 3,   // white + blue = light blue
        (5, 11) => 9,   // lime/green + blue = cyan
        (11, 14) => 10, // blue + red = purple
        (0, 7) => 8,    // white + gray = light gray
        _ => if rng.chance(0.5) { a } else { b },
    }
}

/// Convert a mob into another kind (zombify/drown/cure/…).
/// The client cannot change an actor's type in place, so this
/// spawns the new kind at the same spot and removes the old
/// actor instantly (no corpse). Baby/persistent/colour carry
/// over via SpawnMob; name/equipment/trades do not (server
/// hook could preserve them by intercepting the pair).
pub fn convert_mob(e: &mut Mob, new_short: &str) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    if e.dead || e.short == new_short {
        return events;
    }
    events.push(EntityEvent::SpawnMob {
        kind: format!("minecraft:{}", new_short),
        position: e.position, dimension: e.dimension,
        baby: e.baby, size: None, persistent: e.persistent,
        natural: false, velocity: e.velocity,
        color: Some(e.color),
    });
    events.push(EntityEvent::Particle {
        name: "minecraft:basic_smoke_particle".into(),
        position: e.position, dimension: e.dimension,
    });
    e.dead = true;
    e.death_ticks = DEATH_TICKS;
    e.conversion_ticks = 0;
    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
    events
}

/// Lightning strike on a mob (server hook on lightning bolt):
/// pig -> zombified piglin, villager -> witch, mooshroom
/// red<->brown, creeper -> charged. Returns events.
pub fn lightning_strike_mob(e: &mut Mob) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    if e.dead {
        return events;
    }
    match e.short.as_str() {
        "pig" => events.extend(convert_mob(e, "zombified_piglin")),
        "villager" => events.extend(convert_mob(e, "witch")),
        "mooshroom" => {
            e.variant = if e.variant == 1 { 0 } else { 1 };
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        }
        "creeper" => {
            e.charged = true;
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        }
        _ => {}
    }
    events
}

/// Sync server item tags (velors:saddled/leashed/tamed/
/// armored, set by server.rs item-on-entity) into typed
/// fields, plus name easter eggs. Runs each AI tick; cheap.
fn sync_tag_state(e: &mut Mob, ctx: &TickContext,
                  events: &mut Vec<EntityEvent>) {
    if e.tags.contains("velors:saddled") {
        e.saddled = true;
    }
    if e.tags.contains("velors:armored") {
        e.armored = true;
    }
    if e.tags.contains("velors:tamed") && e.owner.is_none() {
        // Server tamed it without recording the owner (old
        // path): keep it persistent/calm; owner-follow needs
        // the server to set `owner` (reported hook).
        e.persistent = true;
    }
    if e.short == "illusioner" && e.color == -999 {
        e.tags.insert("velors:illusion".into());
        e.max_health = 1.0;
        e.health = e.health.min(1.0);
    }
    match e.custom_name.as_deref() {
        Some("Dinnerbone") | Some("Grumm") => e.upside_down = true,
        Some("jeb_") if e.short == "sheep"
            && ctx.tick % 25 == 0 =>
        {
            e.color = (e.color + 1).rem_euclid(16);
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        }
        _ => {}
    }
}

/// Conversion timers (vanilla): piglin/hoglin/brute zombify
/// after 15s in the overworld, zombie drowns after 30s
/// submerged, husk -> zombie in water, skeleton -> stray in
/// powder snow, zombie villager curing (weakness + apple).
/// Returns true when the mob converted (caller stops AI).
fn conversion_tick(e: &mut Mob, world: &dyn BlockAccess,
                   ctx: &TickContext,
                   events: &mut Vec<EntityEvent>) -> bool {
    let now = ctx.tick;
    if e.weakness_ticks > 0 {
        e.weakness_ticks -= 1;
    }
    // Curing in progress (brain memory expiry = cure time).
    if e.short == "zombie_villager" && e.conversion_ticks > 0 {
        if e.brain.get("curing", now).is_none() {
            // Cured: major-positive gossip is the server's to
            // grant the curer; here the villager returns.
            let ev = convert_mob(e, "villager");
            events.extend(ev);
            return true;
        }
        if now % 20 == 0 {
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        }
        return false;
    }
    let (target, needed): (Option<&str>, i64) = match e.short.as_str() {
        "piglin" | "piglin_brute" if e.dimension == DIM_OVERWORLD =>
            (Some("zombified_piglin"), 300),
        "hoglin" if e.dimension == DIM_OVERWORLD =>
            (Some("zoglin"), 300),
        "zombie" if in_water(e, world) => (Some("drowned"), 600),
        "husk" if in_water(e, world) => (Some("zombie"), 600),
        "skeleton" if matches!(
            &*world.block_name(e.position[0].floor() as i32,
                e.position[1].floor() as i32,
                e.position[2].floor() as i32, e.dimension),
            "minecraft:powder_snow") => (Some("stray"), 140),
        _ => (None, 0),
    };
    match target {
        Some(new_kind) => {
            e.conversion_ticks += 1;
            if e.conversion_ticks >= needed {
                let ev = convert_mob(e, new_kind);
                events.extend(ev);
                return true;
            }
            // Shaking while converting (metadata CONVERTING).
            if e.conversion_ticks == 1
                || (needed - e.conversion_ticks) < 100
                    && now % 20 == 0
            {
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
        None => {
            // Piglin/hoglin timers reset outside the overworld;
            // water/powder-snow conversions pause (bobbing at
            // the surface must not restart the 30s drown timer).
            if e.conversion_ticks > 0
                && matches!(e.short.as_str(),
                            "piglin" | "piglin_brute" | "hoglin")
            {
                e.conversion_ticks = 0;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
    }
    false
}

/// Villager POI scan: claim an unclaimed workstation (when
/// unemployed), bed and bell within 16 blocks; release POIs
/// whose block is gone. Exclusive claims come from the
/// snapshot, so two villagers never take the same block.
fn villager_poi_scan(e: &mut Mob, world: &dyn BlockAccess,
                     snapshots: &[MobSnapshot],
                     events: &mut Vec<EntityEvent>) {
    let pos = e.position;
    let (bx, by, bz) = (pos[0].floor() as i32,
                        pos[1].floor() as i32,
                        pos[2].floor() as i32);
    let claimed_ws: Vec<[i32; 3]> = snapshots.iter()
        .filter(|s| s.runtime_id != e.runtime_id && !s.dead)
        .filter_map(|s| s.claimed_workstation).collect();
    let claimed_beds: Vec<[i32; 3]> = snapshots.iter()
        .filter(|s| s.runtime_id != e.runtime_id && !s.dead)
        .filter_map(|s| s.claimed_bed).collect();
    // Validate existing POIs.
    if let Some(state) = e.villager.as_mut() {
        if let Some(w) = state.workstation {
            let name = world.block_name(w[0], w[1], w[2], e.dimension);
            if profession_for_workstation(&name)
                .map(|d| d.id) != Some(state.profession)
            {
                state.workstation = None;
                if !state.locked && state.profession != "nitwit" {
                    state.profession = "none";
                    state.offers.clear();
                    state.xp = 0;
                    state.level = 1;
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                }
            }
        }
        if let Some(b) = state.bed {
            let name = world.block_name(b[0], b[1], b[2], e.dimension);
            // Bedrock bed id is `minecraft:bed` (colour is
            // block-actor data); `*_bed` is the Java form and
            // never matched, so beds were never claimed.
            if &*name != "minecraft:bed"
                && !name.ends_with("_bed") {
                state.bed = None;
                state.sleeping = false;
            }
        }
        if let Some(b) = state.bell {
            if &*world.block_name(b[0], b[1], b[2], e.dimension)
                != "minecraft:bell"
            {
                state.bell = None;
            }
        }
    }
    let need_ws = !e.baby && e.villager.as_ref().map(|v|
        v.profession == "none" && !v.locked).unwrap_or(false);
    let need_bed = e.villager.as_ref()
        .map(|v| v.bed.is_none()).unwrap_or(false);
    let need_bell = e.villager.as_ref()
        .map(|v| v.bell.is_none()).unwrap_or(false);
    if !need_ws && !need_bed && !need_bell {
        return;
    }
    // Nearest-first scan in expanding rings (bounded).
    let mut best_ws: Option<(i32, [i32; 3], &'static str)> = None;
    let mut best_bed: Option<(i32, [i32; 3])> = None;
    let mut best_bell: Option<(i32, [i32; 3])> = None;
    'scan: for dx in -16..=16i32 {
        for dz in -16..=16i32 {
            if (!need_ws || best_ws.is_some())
                && (!need_bed || best_bed.is_some())
                && (!need_bell || best_bell.is_some())
                && (dx * dx + dz * dz) > 64
            {
                // Everything found reasonably near; stop.
                break 'scan;
            }
            let score = dx * dx + dz * dz;
            for dy in -3..=3i32 {
                let cell = [bx + dx, by + dy, bz + dz];
                let name = world.block_name(
                    cell[0], cell[1], cell[2], e.dimension);
                if need_ws {
                    if let Some(def) =
                        profession_for_workstation(&name)
                    {
                        if !claimed_ws.contains(&cell)
                            && best_ws.map(|(b, _, _)| score < b)
                                .unwrap_or(true)
                        {
                            best_ws = Some((score, cell, def.id));
                        }
                    }
                }
                if need_bed && (&*name == "minecraft:bed"
                    || name.ends_with("_bed"))
                    && !claimed_beds.contains(&cell)
                    && best_bed.map(|(b, _)| score < b)
                        .unwrap_or(true)
                {
                    best_bed = Some((score, cell));
                }
                if need_bell && &*name == "minecraft:bell"
                    && best_bell.map(|(b, _)| score < b)
                        .unwrap_or(true)
                {
                    best_bell = Some((score, cell));
                }
            }
        }
    }
    if let Some(state) = e.villager.as_mut() {
        if let Some((_, cell, prof)) = best_ws {
            if state.set_profession(prof, Some(cell)) {
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
        if let Some((_, cell)) = best_bed {
            state.bed = Some(cell);
            e.home = [cell[0] as f64 + 0.5, cell[1] as f64,
                      cell[2] as f64 + 0.5];
        }
        if let Some((_, cell)) = best_bell {
            state.bell = Some(cell);
        }
    }
}

/// Farmer work: harvest mature crops / plant seeds on empty
/// farmland near the job site. Block names carry no growth
/// stage in this layer, so harvest is cooldown-gated per
/// farmer (brain memory) instead of per-crop maturity.
fn farmer_tick(e: &mut Mob, world: &dyn BlockAccess,
               ctx: &TickContext,
               events: &mut Vec<EntityEvent>) -> Option<Desired> {
    let now = ctx.tick;
    if now % 20 != (e.runtime_id.rem_euclid(20)) as u64 {
        return None;
    }
    let pos = e.position;
    let (bx, by, bz) = (pos[0].floor() as i32,
                        pos[1].floor() as i32,
                        pos[2].floor() as i32);
    let seeds = e.villager.as_ref().map(|v| v.seeds).unwrap_or(0);
    let mut target: Option<(i32, [i32; 3], &'static str)> = None;
    for dx in -6..=6i32 {
        for dz in -6..=6i32 {
            for dy in -1..=1i32 {
                let cell = [bx + dx, by + dy, bz + dz];
                let name = world.block_name(
                    cell[0], cell[1], cell[2], e.dimension);
                let action = match &*name {
                    "minecraft:wheat" => Some("harvest_wheat"),
                    "minecraft:carrots" => Some("harvest_carrot"),
                    "minecraft:potatoes" => Some("harvest_potato"),
                    "minecraft:beetroots" => Some("harvest_beetroot"),
                    "minecraft:farmland" if seeds > 0
                        && &*world.block_name(cell[0], cell[1] + 1,
                            cell[2], e.dimension) == "minecraft:air" =>
                        Some("plant"),
                    _ => None,
                };
                if let Some(action) = action {
                    let score = dx * dx + dz * dz;
                    if target.map(|(b, _, _)| score < b)
                        .unwrap_or(true)
                    {
                        target = Some((score, cell, action));
                    }
                }
            }
        }
    }
    let (_, cell, action) = target?;
    let cell_pos = [cell[0] as f64 + 0.5, cell[1] as f64,
                    cell[2] as f64 + 0.5];
    if dist_xz(cell_pos, pos) > 1.8 {
        e.goal = Goal::Wander;
        e.brain.set("walk_target", None, Some(cell_pos), now, 40);
        return Some(move_toward(e, world, cell_pos, 0.9, ctx));
    }
    if e.brain.has("farm_cooldown", now) {
        return Some(Desired::stop());
    }
    e.brain.set("farm_cooldown", None, Some(cell_pos), now, 40);
    e.goal = Goal::Idle;
    if action == "plant" {
        if let Some(state) = e.villager.as_mut() {
            state.seeds -= 1;
        }
        events.push(EntityEvent::SetBlock {
            x: cell[0], y: cell[1] + 1, z: cell[2],
            name: "minecraft:wheat".into(), dimension: e.dimension,
        });
    } else {
        // Harvest + replant the same crop (farmer keeps the
        // field going); yield becomes food points + seeds.
        let crop = match action {
            "harvest_carrot" => "minecraft:carrots",
            "harvest_potato" => "minecraft:potatoes",
            "harvest_beetroot" => "minecraft:beetroots",
            _ => "minecraft:wheat",
        };
        events.push(EntityEvent::SetBlock {
            x: cell[0], y: cell[1], z: cell[2],
            name: crop.into(), dimension: e.dimension,
        });
        if let Some(state) = e.villager.as_mut() {
            state.food_level += 4;
            state.seeds += 1;
            // Compost excess seeds into food points at the
            // job site (composter is the farmer workstation).
            if state.seeds > 16 {
                state.seeds -= 8;
                state.food_level += 2;
            }
        }
        events.push(EntityEvent::Particle {
            name: "minecraft:villager_happy".into(),
            position: cell_pos, dimension: e.dimension,
        });
    }
    Some(Desired::stop())
}

/// Follow-owner / lead / patrol-anchor / golem-village
/// steering. Returns Some(desired) when it takes over.
#[allow(clippy::too_many_arguments)]
fn follow_desired(e: &mut Mob, world: &dyn BlockAccess,
                  players: &[PlayerView], ctx: &TickContext,
                  events: &mut Vec<EntityEvent>)
    -> Option<Desired>
{
    let pos = e.position;
    // Leashed: follow the holder, teleport if stretched >16.
    if let Some(holder) = e.leashed_by {
        if let Some(p) = players.iter().find(|p|
            p.runtime_id == holder && !p.dead
                && p.dimension == e.dimension)
        {
            let d = dist(p.position, pos);
            if d > 16.0 {
                e.position = [p.position[0] + 1.0, p.position[1],
                              p.position[2] + 1.0];
                e.velocity = [0.0; 3];
                events.push(EntityEvent::MobMoved {
                    id: e.runtime_id, position: e.position,
                    yaw: e.yaw, head_yaw: e.head_yaw,
                    pitch: e.pitch, on_ground: e.on_ground,
                });
                return Some(Desired::stop());
            }
            if d > 3.0 {
                e.goal = Goal::Follow;
                return Some(move_toward(e, world, p.position, 1.3,
                                        ctx));
            }
        }
    }
    // Tamed follow-owner (wolf/cat/parrot/allay): teleport
    // when left far behind, trot when >3 blocks away.
    if let Some(owner) = e.owner {
        if matches!(e.short.as_str(),
                    "wolf" | "cat" | "parrot" | "allay")
            && !e.sitting && e.target.is_none()
        {
            if let Some(p) = players.iter().find(|p|
                p.runtime_id == owner && !p.dead && p.spawned
                    && p.dimension == e.dimension)
            {
                let d = dist(p.position, pos);
                e.look_target =
                    Some(TargetRef::Player(p.runtime_id));
                if d > 12.0 {
                    // Teleport to a spot beside the owner.
                    for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0),
                                     (0.0, 1.0), (0.0, -1.0)] {
                        let tx = p.position[0] + dx;
                        let tz = p.position[2] + dz;
                        if let Some(ty) =
                            standable_y(e, world, tx, tz)
                        {
                            e.position = [tx, ty, tz];
                            e.velocity = [0.0; 3];
                            e.path = None;
                            events.push(EntityEvent::MobMoved {
                                id: e.runtime_id,
                                position: e.position, yaw: e.yaw,
                                head_yaw: e.head_yaw,
                                pitch: e.pitch,
                                on_ground: e.on_ground,
                            });
                            break;
                        }
                    }
                    return Some(Desired::stop());
                }
                if d > 3.0 {
                    e.goal = Goal::Follow;
                    let mut mv = move_toward(
                        e, world, p.position, 1.4, ctx);
                    if e.def().map(|d| d.flies).unwrap_or(false) {
                        mv.vy = Some(((p.position[1] + 1.5
                                       - pos[1]) * 0.08)
                                     .clamp(-0.25, 0.25));
                    }
                    return Some(mv);
                }
                e.goal = Goal::Idle;
                return Some(Desired::stop());
            }
        }
    }
    // Patrol anchor: illagers patrol around their home point
    // (set at spawn near the target village/player).
    if e.tags.contains("velors:patrol") && e.target.is_none() {
        if dist_xz(e.home, pos) > 20.0 {
            e.goal = Goal::Wander;
            return Some(move_toward(e, world, e.home, 1.0, ctx));
        }
    }
    // Iron golem returns to its village anchor when it has
    // wandered too far chasing hostiles.
    if e.short == "iron_golem" && e.target.is_none()
        && dist_xz(e.home, pos) > 32.0
    {
        e.goal = Goal::Wander;
        return Some(move_toward(e, world, e.home, 1.0, ctx));
    }
    None
}

/// Per-mob specials that run before target acquisition.
/// Returns Some(desired) when the special takes over movement.
#[allow(clippy::too_many_arguments)]
fn mob_specials(e: &mut Mob, world: &dyn BlockAccess,
                players: &[PlayerView], snapshots: &[MobSnapshot],
                grid: &SpatialGrid, ctx: &TickContext,
                events: &mut Vec<EntityEvent>) -> Option<Desired> {
    let now = ctx.tick;
    let pos = e.position;
    match e.short.as_str() {
        "bee" => {
            // Pollination: visit flowers, carry nectar to a
            // hive/bee nest, repeat. Group anger is post-phase.
            if e.target.is_none() && now % 20
                == (e.runtime_id.rem_euclid(20)) as u64
            {
                let (bx, by, bz) = (pos[0].floor() as i32,
                                    pos[1].floor() as i32,
                                    pos[2].floor() as i32);
                for dx in -6..=6i32 {
                    for dz in -6..=6i32 {
                        for dy in -3..=3i32 {
                            let name = world.block_name(
                                bx + dx, by + dy, bz + dz,
                                e.dimension);
                            let is_flower = matches!(&*name,
                                "minecraft:dandelion"
                                | "minecraft:poppy"
                                | "minecraft:blue_orchid"
                                | "minecraft:allium"
                                | "minecraft:azure_bluet"
                                | "minecraft:red_tulip"
                                | "minecraft:orange_tulip"
                                | "minecraft:white_tulip"
                                | "minecraft:pink_tulip"
                                | "minecraft:oxeye_daisy"
                                | "minecraft:cornflower"
                                | "minecraft:lily_of_the_valley"
                                | "minecraft:sunflower"
                                | "minecraft:sweet_berry_bush");
                            let is_hive = matches!(&*name,
                                "minecraft:bee_nest"
                                | "minecraft:beehive");
                            let cell = [(bx + dx) as f64 + 0.5,
                                        (by + dy) as f64,
                                        (bz + dz) as f64 + 0.5];
                            if is_hive && e.has_nectar {
                                e.brain.set("hive", None, Some(cell),
                                            now, 1200);
                            }
                            if is_flower && !e.has_nectar {
                                e.brain.set("flower", None,
                                            Some(cell), now, 600);
                            }
                        }
                    }
                }
            }
            if e.target.is_none() {
                let goal_mem = if e.has_nectar { "hive" }
                    else { "flower" };
                if let Some(mem) = e.brain.get(goal_mem, now) {
                    if let Some(cell) = mem.pos {
                        if dist(cell, pos) < 1.5 {
                            if e.has_nectar {
                                e.has_nectar = false;
                                events.push(EntityEvent::Particle {
                                    name: "minecraft:villager_happy"
                                        .into(),
                                    position: pos,
                                    dimension: e.dimension,
                                });
                            } else {
                                e.has_nectar = true;
                            }
                            e.brain.erase(goal_mem);
                            return Some(Desired {
                                vy: Some(0.0), ..Desired::stop() });
                        }
                        e.goal = Goal::Wander;
                        let mut mv = move_toward(
                            e, world, cell, 1.0, ctx);
                        mv.vy = Some(((cell[1] + 1.0 - pos[1])
                                      * 0.08).clamp(-0.2, 0.2));
                        return Some(mv);
                    }
                }
            }
        }
        "goat" => {
            // Ram: charge a player/mob in line, big knockback.
            if e.fuse > 0 {
                e.fuse -= 1;
                if let Some(mem) = e.brain.get("ram_target", now) {
                    if let Some(tp) = mem.pos {
                        if dist(tp, pos) < 1.8 {
                            if let Some(TargetRef::Player(pid)) =
                                mem.target
                            {
                                events.push(
                                    EntityEvent::PlayerDamage {
                                        player_id: pid, amount: 2.0,
                                        cause: "goat".into(),
                                        knockback_from: Some(pos),
                                        knockback_strength: 0.9,
                                    });
                            }
                            e.fuse = 0;
                            e.shoot_cooldown = 200;
                            return Some(Desired::stop());
                        }
                        e.goal = Goal::Combat;
                        return Some(move_toward(
                            e, world, tp, 2.2, ctx));
                    }
                }
            } else if e.shoot_cooldown <= 0 && e.rng.chance(0.002) {
                if let Some(p) = nearest_player(
                    e, world, players, 16.0, true)
                {
                    if dist(p.position, pos) > 4.0 {
                        e.fuse = 60;
                        e.brain.set("ram_target",
                            Some(TargetRef::Player(p.runtime_id)),
                            Some(p.position), now, 80);
                        if let Some(s) =
                            sound_event(e, "ram", 1.0, None)
                        {
                            events.push(s);
                        }
                    }
                }
            }
        }
        "sniffer" => {
            // Dig up ancient seeds on grass/dirt/mud.
            if e.charge > 0 {
                e.charge -= 1;
                e.goal = Goal::Idle;
                if e.charge == 0 {
                    let seed = if e.rng.chance(0.5) {
                        "minecraft:torchflower_seeds"
                    } else {
                        "minecraft:pitcher_pod"
                    };
                    events.push(EntityEvent::SpawnItem {
                        name: seed.into(), count: 1, position: pos,
                        velocity: [0.0, 0.2, 0.0],
                        pickup_delay: 10, dimension: e.dimension,
                    });
                    e.shoot_cooldown = 1200;
                }
                return Some(Desired::stop());
            }
            if e.shoot_cooldown <= 0 && e.on_ground
                && e.rng.chance(0.001)
            {
                let below = world.block_name(
                    pos[0].floor() as i32,
                    pos[1].floor() as i32 - 1,
                    pos[2].floor() as i32, e.dimension);
                if matches!(&*below, "minecraft:grass_block"
                            | "minecraft:dirt" | "minecraft:mud"
                            | "minecraft:moss_block"
                            | "minecraft:podzol")
                {
                    e.charge = 80;
                    if let Some(s) =
                        sound_event(e, "digging", 1.0, None)
                    {
                        events.push(s);
                    }
                    return Some(Desired::stop());
                }
            }
        }
        "panda" => {
            // Baby panda sneeze (rare slime ball).
            if e.baby && e.rng.chance(0.0005) {
                if let Some(s) = sound_event(e, "sneeze", 1.0, None) {
                    events.push(s);
                }
                events.push(EntityEvent::ActorEvent {
                    id: e.runtime_id, event: 63, data: 0,
                });
                if e.rng.chance(0.005) {
                    events.push(EntityEvent::SpawnItem {
                        name: "minecraft:slime_ball".into(),
                        count: 1, position: pos,
                        velocity: [0.0, 0.2, 0.0],
                        pickup_delay: 10, dimension: e.dimension,
                    });
                }
            }
        }
        "bat" => {
            // Hang from a ceiling in daylight, wake near players.
            let ceiling = world.is_solid(
                pos[0].floor() as i32, pos[1].floor() as i32 + 2,
                pos[2].floor() as i32, e.dimension);
            let player_near = nearest_player(
                e, world, players, 4.0, false).is_some();
            if ceiling && ctx.is_day() && !player_near {
                e.goal = Goal::Sleep;
                e.velocity = [0.0; 3];
                return Some(Desired { vy: Some(0.0),
                                      ..Desired::stop() });
            }
        }
        "fox" => {
            // Daytime sleep when idle.
            if ctx.is_day() && e.target.is_none()
                && e.rng.chance(0.001)
            {
                e.sitting = true;
                e.brain.set("rolled", None, Some(pos), now, 600);
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
            if e.sitting && e.brain.has("rolled", now) {
                e.goal = Goal::Sleep;
                return Some(Desired::stop());
            }
            if e.sitting && !e.brain.has("rolled", now) {
                e.sitting = false;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
        "parrot" => {
            // Dance near a jukebox.
            if now % 40 == (e.runtime_id.rem_euclid(40)) as u64 {
                let (bx, by, bz) = (pos[0].floor() as i32,
                                    pos[1].floor() as i32,
                                    pos[2].floor() as i32);
                'scan: for dx in -3..=3i32 {
                    for dz in -3..=3i32 {
                        for dy in -2..=2i32 {
                            if &*world.block_name(bx + dx, by + dy,
                                    bz + dz, e.dimension)
                                == "minecraft:jukebox"
                            {
                                events.push(EntityEvent::Particle {
                                    name: "minecraft:note_particle"
                                        .into(),
                                    position: [pos[0],
                                               pos[1] + 1.0,
                                               pos[2]],
                                    dimension: e.dimension,
                                });
                                e.brain.set("dancing", None,
                                            Some(pos), now, 60);
                                break 'scan;
                            }
                        }
                    }
                }
            }
        }
        "dolphin" => {
            // Dolphin's Grace for nearby swimmers.
            if now % 40 == 0 {
                for p in players {
                    if p.dimension == e.dimension && !p.dead
                        && dist(p.position, pos) < 9.0
                        && matches!(
                            &*world.block_name(
                                p.position[0].floor() as i32,
                                p.position[1].floor() as i32,
                                p.position[2].floor() as i32,
                                e.dimension),
                            "minecraft:water"
                            | "minecraft:flowing_water")
                    {
                        events.push(EntityEvent::PlayerEffect {
                            player_id: p.runtime_id,
                            name: "dolphins_grace".into(),
                            amplifier: 0, ticks: 100,
                        });
                    }
                }
            }
        }
        "elder_guardian" => {
            // Mining fatigue curse pulse.
            if now % 1200 == (e.runtime_id.rem_euclid(1200)) as u64
                && now > 0
            {
                for p in players {
                    if p.dimension == e.dimension && !p.dead
                        && dist(p.position, pos) < 50.0
                    {
                        events.push(EntityEvent::PlayerEffect {
                            player_id: p.runtime_id,
                            name: "mining_fatigue".into(),
                            amplifier: 2, ticks: 6000,
                        });
                        events.push(EntityEvent::ActorEvent {
                            id: e.runtime_id, event: 64, data: 0,
                        });
                    }
                }
            }
        }
        "pufferfish" => {
            // Inflate near players/mobs, poison on touch.
            let threat = nearest_player(e, world, players, 2.5,
                                        false)
                .map(|p| (p.runtime_id, p.position));
            let new_variant = if threat.is_some() { 2 } else { 0 };
            if new_variant != e.variant {
                e.variant = new_variant;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
            if let Some((pid, ppos)) = threat {
                if dist(ppos, pos) < 1.2 && now % 20 == 0 {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: 1.0,
                        cause: "pufferfish".into(),
                        knockback_from: Some(pos),
                        knockback_strength: 0.2,
                    });
                    events.push(EntityEvent::PlayerEffect {
                        player_id: pid, name: "poison".into(),
                        amplifier: 0, ticks: 120,
                    });
                }
            }
        }
        "snow_golem" => {
            // Melt in hot biomes / rain.
            let biome = world.biome_at(pos[0].floor() as i32,
                                       pos[2].floor() as i32,
                                       e.dimension);
            let hot = matches!(biome,
                crate::worldgen::BIOME_DESERT
                | crate::worldgen::BIOME_DESERT_HILLS
                | crate::worldgen::BIOME_JUNGLE
                | crate::worldgen::BIOME_JUNGLE_HILLS);
            if (hot || ctx.weather != Weather::Clear
                    && sky_exposed(e, world))
                && now % 20 == 0
            {
                let (_, ev) = damage_mob(e, 1.0, None, "fire",
                                         None, ctx, Some(world));
                events.extend(ev);
            }
        }
        "cat" => {
            // Morning gift from a tamed cat near its owner.
            if e.owner.is_some() && ctx.time_of_day == 100
                && e.rng.chance(0.7)
            {
                let gift = *e.rng.choice(&[
                    "minecraft:rabbit_foot", "minecraft:string",
                    "minecraft:feather", "minecraft:phantom_membrane",
                    "minecraft:rabbit_hide",
                ]);
                events.push(EntityEvent::SpawnItem {
                    name: gift.into(), count: 1, position: pos,
                    velocity: [0.0, 0.2, 0.0], pickup_delay: 10,
                    dimension: e.dimension,
                });
            }
        }
        "witch" => {
            // Put the potion away after drinking/throwing.
            if e.held_item.as_deref()
                == Some("minecraft:splash_potion")
                && e.shoot_cooldown < 30
            {
                e.held_item = None;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
        "strider" => {
            // Shiver (cold variant) out of lava.
            let cold = if in_lava(e, world) { 0 } else { 1 };
            if cold != e.variant {
                e.variant = cold;
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
        }
        "turtle" => {
            // Return to home beach at night / when far.
            if e.target.is_none() && dist_xz(e.home, pos) > 24.0 {
                e.goal = Goal::Wander;
                let mut mv = move_toward(e, world, e.home, 1.0, ctx);
                if in_water(e, world) {
                    mv.vy = Some(((e.home[1] - pos[1]) * 0.05)
                                 .clamp(-0.08, 0.08));
                }
                return Some(mv);
            }
        }
        "warden" => {
            // Investigate vibrations before full hostility:
            // walk to the last sensed position (brain memory).
            if e.target.is_none() && e.brain.anger > 0 {
                if let Some(mem) = e.brain.get("investigate", now) {
                    if let Some(ip) = mem.pos {
                        if dist_xz(ip, pos) > 2.0 {
                            e.goal = Goal::Wander;
                            return Some(move_toward(
                                e, world, ip, 0.9, ctx));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    let _ = (snapshots, grid);
    None
}

/// Goal AI entry: run the priority chain, then arbitrate the
/// chosen goal through the Horizon-style [`GoalSelector`] flag
/// locks. A non-interruptable running goal (creeper swell) holds
/// MOVE/LOOK against a lower-priority candidate, so e.g. a
/// primed creeper does not wander off mid-fuse; higher-priority
/// goals (flee/panic/combat) pre-empt wander/love/tempt.
#[allow(clippy::too_many_arguments)]
fn mob_ai(e: &mut Mob, world: &dyn BlockAccess, players: &[PlayerView],
          snapshots: &[MobSnapshot], grid: &SpatialGrid,
          ctx: &TickContext, events: &mut Vec<EntityEvent>) -> Desired {
    // Pre-arbitration state for the concurrent goals, sensed
    // BEFORE the decision chain runs (Float/LookAt validity
    // must not depend on side effects of the inner chain).
    let d = e.def();
    let land_mob = d.map(|d| !d.flies
        && d.behavior != Behavior::Swim).unwrap_or(false)
        && e.short != "drowned";
    let float_valid = land_mob && in_water(e, world);
    let desired = mob_ai_inner(e, world, players, snapshots, grid,
                               ctx, events);
    if e.dead {
        e.selector.stop_all();
        return Desired::stop();
    }
    let goal = e.goal;
    // Candidate set: the decision chain's goal plus the
    // concurrent Float (JUMP) and LookAt (LOOK) goals.
    // can_continue is REAL validity now — a running goal that
    // is no longer a candidate stops and frees its flags
    // (previously running goals were fed can_continue: true
    // forever, so a stale Fuse could hold MOVE/LOOK).
    let look_valid = e.look_target.is_some()
        && goal != Goal::Fuse && goal != Goal::Sleep;
    let mut cands = vec![
        GoalCandidate {
            goal: Goal::Float, priority: Goal::Float.priority(),
            flags: Goal::Float.flags(), interruptable: true,
            can_use: float_valid, can_continue: float_valid,
        },
        GoalCandidate {
            goal, priority: goal.priority(), flags: goal.flags(),
            interruptable: goal != Goal::Fuse
                && goal != Goal::Sleep,
            can_use: true, can_continue: true,
        },
        GoalCandidate {
            goal: Goal::LookAt, priority: Goal::LookAt.priority(),
            flags: Goal::LookAt.flags(), interruptable: true,
            can_use: look_valid, can_continue: look_valid,
        },
    ];
    // A still-running non-interruptable goal (creeper swell /
    // sleep) that the chain moved away from keeps its locks
    // until it can no longer continue (fuse defused / woke).
    for g in e.selector.running.clone() {
        if !cands.iter().any(|c| c.goal == g.goal) {
            let can_continue = match g.goal {
                Goal::Fuse => e.fuse > 0,
                Goal::Sleep => e.sitting
                    || e.villager.as_ref()
                        .map(|v| v.sleeping).unwrap_or(false),
                _ => false,
            };
            cands.push(GoalCandidate {
                can_use: false, can_continue, ..g });
        }
    }
    cands.sort_by_key(|c| c.priority);
    e.selector.tick(&cands);
    // Brain look/attack target memories mirror the live state.
    if let Some(lt) = e.look_target {
        let p = resolve_target(Some(lt), players, snapshots)
            .map(|t| t.position);
        e.brain.set("look_target", Some(lt), p, ctx.tick, 20);
    } else {
        e.brain.erase("look_target");
    }
    if let Some(t) = e.target {
        let p = resolve_target(Some(t), players, snapshots)
            .map(|t| t.position);
        e.brain.set("attack_target", Some(t), p, ctx.tick, 40);
    } else {
        e.brain.erase("attack_target");
    }
    if !e.selector.is_running(goal) {
        // Blocked by a non-interruptable holder: stand still.
        return Desired::stop();
    }
    desired
}

/// Goal AI. Priorities (Python): environmental (burn/wet) >
/// panic/flee > love/breed > tempt > combat target > wander/look-at.
#[allow(clippy::too_many_arguments)]
fn mob_ai_inner(e: &mut Mob, world: &dyn BlockAccess, players: &[PlayerView],
          snapshots: &[MobSnapshot], grid: &SpatialGrid,
          ctx: &TickContext, events: &mut Vec<EntityEvent>) -> Desired {
    let d = match e.def() {
        Some(d) => d,
        None => return Desired::stop(),
    };
    let now = ctx.tick;
    let pos = e.position;
    // Flint-ignited creeper with no (or a lost) target still
    // swells and explodes (vanilla); the combat branch below
    // only runs with a resolved target.
    if e.short == "creeper" && e.tags.contains("velors:ignited")
        && ctx.difficulty > 0
        && resolve_target(e.target, players, snapshots).is_none()
    {
        e.goal = Goal::Fuse;
        e.fuse += 1;
        events.push(EntityEvent::MobMetadataDirty {
            id: e.runtime_id });
        if e.fuse >= CREEPER_FUSE_TICKS {
            e.dead = true;
            e.death_ticks = DEATH_TICKS;
            events.push(EntityEvent::RemoveMob {
                id: e.runtime_id });
            events.push(EntityEvent::Explode {
                position: pos,
                power: if e.charged { 6.0 } else { 3.0 },
                dimension: e.dimension,
                griefing: ctx.mob_griefing && !in_water(e, world),
                source: Some(TargetRef::Mob(e.runtime_id)),
            });
        }
        return Desired::stop();
    }
    // Lower a drawn bow when the target is gone, else the
    // using-item pose sticks forever.
    if e.charge > 0 && e.target.is_none()
        && matches!(e.short.as_str(), "skeleton" | "stray"
                    | "bogged" | "illusioner" | "pillager")
    {
        e.charge = 0;
        events.push(EntityEvent::MobMetadataDirty {
            id: e.runtime_id });
    }
    // --- brain sensors (Horizon brain.rs / villager hostile
    // sensor): forget outdated memories, then sense. Staggered
    // by runtime id so a village does not scan on the same tick.
    e.brain.forget_outdated(now);
    e.brain.activity = brain_activity(&e.short, ctx.time_of_day as i64);
    if now % 10 == (e.runtime_id.rem_euclid(10)) as u64 {
        let mut nearest_hostile: Option<(i64, DVec3, f64)> = None;
        for i in grid.query(e.dimension, pos, 24.0) {
            let s = &snapshots[i];
            if s.runtime_id == e.runtime_id || s.dead
                || s.category != Some(Category::Hostile)
            {
                continue;
            }
            // Iron golems do not target creepers (vanilla: avoid
            // blowing up the village they defend).
            if e.short == "iron_golem" && s.short == "creeper" {
                continue;
            }
            let dd = dist(s.position, pos);
            if dd < 24.0 && nearest_hostile
                .map(|(_, _, bd)| dd < bd).unwrap_or(true)
            {
                nearest_hostile = Some((s.runtime_id, s.position, dd));
            }
        }
        match nearest_hostile {
            Some((id, p, _)) => e.brain.set(
                "nearest_hostile", Some(TargetRef::Mob(id)),
                Some(p), now, 30),
            None => e.brain.erase("nearest_hostile"),
        }
        if let Some(pl) = nearest_player(e, world, players, 24.0, false) {
            e.brain.set("nearest_player",
                        Some(TargetRef::Player(pl.runtime_id)),
                        Some(pl.position), now, 30);
        } else {
            e.brain.erase("nearest_player");
        }
    }
    // Warden anger decays 1/s; bee anger counts down and the bee
    // calms (and forgets its target) when it runs out.
    if e.short == "warden" && now % 20 == 0 && e.brain.anger > 0 {
        e.brain.anger = warden_anger_decay(e.brain.anger, 20);
        if !warden_hostile(e.brain.anger) {
            e.target = None;
            e.angry = false;
        }
    }
    if e.short == "bee" && e.brain.anger > 0 {
        e.brain.anger -= 1;
        if e.brain.anger == 0 {
            e.target = None;
            e.angry = false;
        }
    }
    // Tag sync + name easter eggs + conversions + mob effects.
    sync_tag_state(e, ctx, events);
    if conversion_tick(e, world, ctx, events) {
        return Desired::stop();
    }
    // Poison/wither/regeneration effect memories tick down
    // via brain expiry. 072 vanilla level-I intervals: poison
    // 25t (never kills), wither 40t (kills), regen 50t.
    let phase = e.runtime_id.rem_euclid(200) as u64;
    if now % 25 == phase % 25
        && e.brain.has("effect_poison", now) && e.health > 1.0
    {
        let (_, ev) = damage_mob(e, 1.0, None, "poison", None,
                                 ctx, Some(world));
        events.extend(ev);
        if e.dead {
            return Desired::stop();
        }
    }
    if now % 40 == phase % 40 && e.brain.has("effect_wither", now) {
        let (_, ev) = damage_mob(e, 1.0, None, "wither", None,
                                 ctx, Some(world));
        events.extend(ev);
        if e.dead {
            return Desired::stop();
        }
    }
    if now % 50 == phase % 50
        && e.brain.has("effect_regeneration", now)
        && e.health < e.max_health
    {
        e.health = (e.health + 1.0).min(e.max_health);
        events.push(EntityEvent::MobMetadataDirty {
            id: e.runtime_id });
    }
    // Absorption pool expires with its effect memory.
    if e.absorption > 0.0
        && !e.brain.has("effect_absorption", now)
    {
        e.absorption = 0.0;
    }
    // Levitation: rise ~0.9 blocks/s at level I (vanilla);
    // slow falling caps fall speed and cancels fall damage.
    if e.brain.has("effect_levitation", now) {
        e.velocity[1] = (e.velocity[1] + 0.05).min(0.045);
        e.fall_distance = 0.0;
    }
    if e.brain.has("effect_slow_falling", now) {
        e.velocity[1] = e.velocity[1].max(-0.125);
        e.fall_distance = 0.0;
    }
    // Wandering trader + llamas despawn after ~40 min;
    // illusioner clones after 10s.
    if (matches!(e.short.as_str(),
                 "wandering_trader" | "trader_llama")
            && e.age > 48_000)
        || (e.tags.contains("velors:illusion") && e.age > 200)
        || (e.short == "vex" && e.age > 2400)
    {
        e.dead = true;
        e.death_ticks = DEATH_TICKS;
        events.push(EntityEvent::RemoveMob { id: e.runtime_id });
        return Desired::stop();
    }
    // Creaking: heart-linked ones despawn at dawn / when
    // forced past their 32-block leash, and freeze while any
    // survival/adventure player looks at them (vanilla view
    // cone ~60 degrees with line of sight — the old dot>0.98
    // was an 11-degree cone, so it kept walking while stared
    // at). Spectators/creative do not freeze it.
    if e.short == "creaking" {
        if let Some(heart) = creaking_heart_pos(e) {
            let heart_pos = [heart[0] as f64 + 0.5,
                             heart[1] as f64,
                             heart[2] as f64 + 0.5];
            let awake = crate::structures::creaking_active(
                ctx.time_of_day,
                ctx.weather == Weather::Thunder,
                e.dimension == DIM_OVERWORLD);
            if !awake || dist(pos, heart_pos) > CREAKING_LEASH {
                e.dead = true;
                e.death_ticks = DEATH_TICKS;
                events.push(EntityEvent::RemoveMob {
                    id: e.runtime_id });
                return Desired::stop();
            }
        }
        for pl in players {
            if pl.dimension != e.dimension || pl.dead || !pl.spawned
                || pl.gamemode == 1 || pl.gamemode == 3
                || dist(pl.position, pos) > 32.0
            {
                continue;
            }
            let look = pl.look_vector();
            let to = [pos[0] - pl.position[0],
                      pos[1] + 1.4 - (pl.position[1] + EYE_HEIGHT),
                      pos[2] - pl.position[2]];
            let norm = (to[0].powi(2) + to[1].powi(2) + to[2].powi(2))
                .sqrt().max(1e-9);
            let dot = (look[0] * to[0] + look[1] * to[1]
                       + look[2] * to[2]) / norm;
            // cos(60 deg) = 0.5 view cone.
            if dot > 0.5 && line_of_sight(
                world, e.dimension,
                [pl.position[0], pl.position[1] + EYE_HEIGHT,
                 pl.position[2]],
                [pos[0], pos[1] + 1.4, pos[2]])
            {
                e.goal = Goal::Idle;
                e.look_target = Some(TargetRef::Player(pl.runtime_id));
                e.velocity = [0.0, e.velocity[1].min(0.0), 0.0];
                return Desired::stop();
            }
        }
    }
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
    // A stung bee dies when its stung memory expires.
    if e.short == "bee" {
        if let Some(mem) = e.brain.memories.get("stung").copied() {
            if now > mem.expires {
                let ev = kill_mob(e, None, "sting", ctx);
                events.extend(ev);
                return Desired::stop();
            }
        }
    }
    // Snow golems leave a snow layer trail (vanilla, not in heat).
    if e.short == "snow_golem" && e.on_ground && ctx.mob_griefing
        && now % 5 == 0
    {
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32);
        if &*world.block_name(bx, by, bz, e.dimension)
                == "minecraft:air"
            && world.is_solid(bx, by - 1, bz, e.dimension)
        {
            events.push(EntityEvent::SetBlock {
                x: bx, y: by, z: bz,
                name: "minecraft:snow_layer".into(),
                dimension: e.dimension,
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
        let graze_block = world.block_name(bx, by, bz, e.dimension)
            .into_owned();
        let feet_block = world.block_name(
            bx, by + 1, bz, e.dimension).into_owned();
        // Vanilla sheep also graze tall grass / fern at feet.
        let (gx, gy, gz, gname) =
            if graze_block == "minecraft:grass_block" {
                (bx, by, bz, "minecraft:dirt")
            } else if matches!(feet_block.as_str(),
                               "minecraft:tall_grass"
                               | "minecraft:fern"
                               | "minecraft:short_grass")
            {
                (bx, by + 1, bz, "minecraft:air")
            } else {
                (bx, by, bz, "")
            };
        if !gname.is_empty() {
            events.push(EntityEvent::SetBlock {
                x: gx, y: gy, z: gz, name: gname.into(),
                dimension: e.dimension,
            });
            e.sheared = false;
            events.push(EntityEvent::ActorEvent {
                id: e.runtime_id, event: 10, data: 0,
            });
            events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        }
    }
    // daylight burning (zombie/skeleton/stray/drowned); a worn
    // helmet prevents it (vanilla, at helmet durability cost).
    if d.burns && ctx.is_day() && sky_exposed(e, world)
        && !in_water(e, world) && ctx.weather == Weather::Clear
        && e.armor[0].is_none()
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
    // Environmental flee (highest goal priority, vanilla):
    // a mob in lava or on fire runs for water / out of the lava
    // instead of calmly continuing its wander/combat goal.
    if !d.fire_immune && (in_lava(e, world)
            || (e.fire_ticks > 0 && !d.burns))
        && d.behavior != Behavior::Swim
    {
        e.goal = Goal::Flee;
        // Nearest water cell in a small search box.
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32);
        let mut best: Option<(i32, DVec3)> = None;
        for dx in -8..=8i32 {
            for dz in -8..=8i32 {
                for dy in -2..=1i32 {
                    let name = world.block_name(bx + dx, by + dy,
                                                bz + dz, e.dimension);
                    if matches!(&*name, "minecraft:water"
                                | "minecraft:flowing_water") {
                        let score = dx * dx + dz * dz;
                        if best.map(|(b, _)| score < b).unwrap_or(true) {
                            best = Some((score,
                                [(bx + dx) as f64 + 0.5,
                                 (by + dy) as f64,
                                 (bz + dz) as f64 + 0.5]));
                        }
                    }
                }
            }
        }
        if let Some((_, water)) = best {
            return move_toward(e, world, water, 1.7, ctx);
        }
        if in_lava(e, world) {
            // No water nearby: get to the nearest standable land.
            for ring in 1..=6i32 {
                for (dx, dz) in [(ring, 0), (-ring, 0), (0, ring),
                                 (0, -ring), (ring, ring),
                                 (-ring, ring), (ring, -ring),
                                 (-ring, -ring)] {
                    let tx = pos[0] + dx as f64;
                    let tz = pos[2] + dz as f64;
                    if let Some(ty) = standable_y(e, world, tx, tz) {
                        return move_toward(e, world, [tx, ty, tz],
                                           1.7, ctx);
                    }
                }
            }
        }
        return wander(e, world, 1.7, ctx);
    }
    // piglins flee soul fire / soul torches (vanilla repellent).
    // The scan is staggered, but the flee itself rides a brain
    // memory: previously the piglin fled only on its scan tick
    // and walked straight back toward the soul fire on the
    // other nine ticks.
    if e.short == "piglin" {
        if let Some(mem) = e.brain.get("repellent", now) {
            if let Some(threat) = mem.pos {
                if dist(threat, pos) < 8.0 {
                    e.goal = Goal::Flee;
                    return flee_desired(e, world, threat, 1.4, ctx);
                }
            }
        }
    }
    if e.short == "piglin"
        && now % 10 == (e.runtime_id.rem_euclid(10)) as u64
    {
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32);
        for dx in -4..=4i32 {
            for dz in -4..=4i32 {
                for dy in -1..=1i32 {
                    let name = world.block_name(bx + dx, by + dy,
                                                bz + dz, e.dimension);
                    if matches!(&*name, "minecraft:soul_fire"
                                | "minecraft:soul_torch"
                                | "minecraft:soul_lantern"
                                | "minecraft:soul_campfire") {
                        e.goal = Goal::Flee;
                        let threat = [(bx + dx) as f64 + 0.5, pos[1],
                                      (bz + dz) as f64 + 0.5];
                        e.brain.set("repellent", None, Some(threat),
                                    now, 40);
                        return flee_desired(e, world, threat, 1.4, ctx);
                    }
                }
            }
        }
    }
    // FleeSunGoal (Paper): burning undead without a helmet seek
    // shade or water instead of standing in daylight dying.
    if d.burns && ((ctx.is_day() && sky_exposed(e, world)
            && ctx.weather == Weather::Clear && e.armor[0].is_none())
            || e.fire_ticks > 0)
        && !in_water(e, world)
    {
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32,
                            pos[2].floor() as i32);
        let mut best: Option<(i32, DVec3)> = None;
        for dx in -12..=12i32 {
            for dz in -12..=12i32 {
                let (cx, cz) = (bx + dx, bz + dz);
                if let Some(cy) = standable_y(e, world,
                        cx as f64 + 0.5, cz as f64 + 0.5) {
                    let cyi = cy as i32;
                    let roof = (cyi + 2..=cyi + 6).any(|ry| {
                        world.is_solid(cx, ry, cz, e.dimension)
                    });
                    let wet = matches!(
                        &*world.block_name(cx, cyi, cz, e.dimension),
                        "minecraft:water" | "minecraft:flowing_water");
                    if roof || wet {
                        let score = dx * dx + dz * dz;
                        if best.map(|(b, _)| score < b).unwrap_or(true) {
                            best = Some((score,
                                [cx as f64 + 0.5, cy, cz as f64 + 0.5]));
                        }
                    }
                }
            }
        }
        if let Some((_, shade)) = best {
            if dist_xz(shade, pos) > 0.8 {
                e.goal = Goal::Flee;
                return move_toward(e, world, shade, 1.3, ctx);
            }
            return Desired::stop();
        }
    }
    // Endermen take rain damage and teleport away (vanilla).
    if e.short == "enderman" && ctx.weather != Weather::Clear
        && sky_exposed(e, world) && now % 20 == 0
    {
        let (_, ev) = damage_mob(e, 1.0, None, "water", None, ctx,
                                 Some(world));
        events.extend(ev);
        if e.dead {
            return Desired::stop();
        }
        enderman_teleport(e, world, ctx, events);
    }
    // panic / flee
    if now < e.panic_until {
        e.goal = Goal::Panic;
        if let Some(state) = e.villager.as_mut() {
            state.sleeping = false;
        }
        if let Some(threat) = resolve_target(e.last_hurt_by, players,
                                             snapshots) {
            return flee_desired(e, world, threat.position, 1.6, ctx);
        }
        return wander(e, world, 1.6, ctx);
    }
    // Sitting tamed mob / rolled armadillo / play-dead
    // axolotl: stay put (panic above already woke them).
    if e.sitting && e.owner.is_some() {
        e.goal = Goal::Idle;
        e.look_target = e.brain.get("nearest_player", now)
            .and_then(|m| m.target);
        return Desired::stop();
    }
    if e.short == "armadillo" && e.sitting {
        if e.brain.has("rolled", now) {
            e.goal = Goal::Idle;
            return Desired::stop();
        }
        e.sitting = false;
        events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
    }
    if e.short == "axolotl" && e.brain.has("play_dead", now) {
        e.goal = Goal::Idle;
        if now % 20 == 0 && e.health < e.max_health {
            e.health = (e.health + 1.0).min(e.max_health);
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
        }
        return Desired::stop();
    }
    // Ridden mob: server ride physics drives it; no AI.
    if e.rider_id.is_some() && is_rideable(&e.short) {
        e.goal = Goal::Idle;
        return Desired::stop();
    }
    // villager flees hostiles (brain nearest_hostile sensor)
    if e.short == "villager" {
        if let Some(mem) = e.brain.get("nearest_hostile", now) {
            if let Some(state) = e.villager.as_mut() {
                if mem.pos.map(|hp| dist(hp, pos) < 12.0)
                    .unwrap_or(false)
                {
                    state.sleeping = false;
                }
            }
            if let Some(hp) = mem.pos {
                if dist(hp, pos) < 12.0 {
                    // Bedrock: no Java panic-summon of iron
                    // golems (072-wiki); golems spawn from
                    // village population rules elsewhere.
                    e.goal = Goal::Flee;
                    // Panic to the bell / home POI when it is
                    // away from the threat (vanilla), else flee
                    // directly away.
                    let refuge = e.villager.as_ref().and_then(|v| {
                        v.bell.or(v.bed)
                    }).map(|b| [b[0] as f64 + 0.5, b[1] as f64,
                                b[2] as f64 + 0.5])
                        .filter(|r| dist(*r, hp) > 6.0);
                    if let Some(r) = refuge {
                        e.brain.set("panic_refuge", None, Some(r),
                                    now, 100);
                        return move_toward(e, world, r, 1.7, ctx);
                    }
                    let away = safe_away(e, world, hp);
                    return move_toward(e, world, away, 1.7, ctx);
                }
            }
        }
    }
    // Creepers/phantoms avoid cats & ocelots (vanilla avoid goal);
    // cats/ocelots/foxes flee untamed players and wolves.
    if matches!(e.short.as_str(), "creeper" | "phantom") {
        for i in grid.query(e.dimension, pos, 16.0) {
            let s = &snapshots[i];
            if matches!(s.short.as_str(), "cat" | "ocelot") && !s.dead
                && dist(s.position, pos) < 16.0
            {
                e.goal = Goal::Flee;
                if e.fuse > 0
                    && !e.tags.contains("velors:ignited")
                {
                    e.fuse = 0;
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                }
                let away = safe_away(e, world, s.position);
                return move_toward(e, world, away, 1.4, ctx);
            }
        }
    }
    if matches!(e.short.as_str(), "cat" | "ocelot" | "fox") {
        if let Some(near) = nearest_player(e, world, players, 8.0, false) {
            // Tempt food overrides shyness (handled later by tempt
            // only when close); a player holding food may approach.
            let tempted = near.held_item.as_ref()
                .map(|h| d.food.contains(&h.as_str()))
                .unwrap_or(false);
            if !tempted {
                e.goal = Goal::Flee;
                let away = safe_away(e, world, near.position);
                return move_toward(e, world, away, 1.6, ctx);
            }
        }
        if e.short == "fox" {
            for i in grid.query(e.dimension, pos, 12.0) {
                let s = &snapshots[i];
                if s.short == "wolf" && !s.dead
                    && dist(s.position, pos) < 12.0
                {
                    e.goal = Goal::Flee;
                    let away = safe_away(e, world, s.position);
                    return move_toward(e, world, away, 1.7, ctx);
                }
            }
        }
    }
    // Villager schedule (Horizon activity_at + POI brains):
    // trade partner holds it still; Rest -> claimed bed and
    // sleep, Work -> job site (farmer farms), Meet -> bell,
    // Idle/Play wander. POI claims are exclusive via snapshot
    // claims; gossip decay + restock ride along.
    if e.short == "villager" {
        let day = (ctx.tick / 24000) as i64;
        let activity = villager_activity(e.baby, ctx.time_of_day);
        let mut trading_pos = None;
        if let Some(state) = e.villager.as_mut() {
            if state.last_gossip_decay_day != day {
                if state.last_gossip_decay_day >= 0 {
                    state.decay_gossips();
                }
                state.last_gossip_decay_day = day;
            }
            if activity == VillagerActivity::Work {
                state.restock(day);
            }
            if activity != VillagerActivity::Rest {
                state.sleeping = false;
            }
            if let Some(pid) = state.trading_with {
                trading_pos = players.iter()
                    .find(|p| p.runtime_id == pid && !p.dead
                              && p.dimension == e.dimension)
                    .map(|p| p.position);
                if trading_pos
                    .map(|p| dist(p, pos) > 8.0).unwrap_or(true)
                {
                    state.trading_with = None;
                    trading_pos = None;
                }
            }
        }
        if let Some(p) = trading_pos {
            e.goal = Goal::Idle;
            e.look_target = None;
            e.yaw = (p[0] - pos[0]).atan2(p[2] - pos[2])
                .to_degrees();
            e.head_yaw = e.yaw;
            return Desired::stop();
        }
        // POI scan (staggered): claim workstation (unemployed,
        // exclusive), bed (exclusive) and bell (shared meeting
        // point); validate existing POIs still exist.
        if now % 100 == (e.runtime_id.rem_euclid(100)) as u64 {
            villager_poi_scan(e, world, snapshots, events);
        }
        // Mirror POIs into brain memories (read below + panic).
        if let Some(state) = e.villager.as_ref() {
            let poi = |b: Option<[i32; 3]>| b.map(|b|
                [b[0] as f64 + 0.5, b[1] as f64, b[2] as f64 + 0.5]);
            if let Some(p) = poi(state.bed) {
                e.brain.set("home", None, Some(p), now, 200);
            }
            if let Some(p) = poi(state.workstation) {
                e.brain.set("job_site", None, Some(p), now, 200);
            }
            if let Some(p) = poi(state.bell) {
                e.brain.set("meeting_point", None, Some(p), now, 200);
            }
        }
        // Work sound at the job site during Work hours.
        if activity == VillagerActivity::Work
            && now % 200 == (e.runtime_id.rem_euclid(200)) as u64
            && e.rng.chance(0.5)
        {
            if let Some(snd) = e.villager.as_ref()
                .and_then(|v| profession_work_sound(v.profession))
            {
                events.push(EntityEvent::Sound {
                    name: snd.to_string(), position: pos,
                    volume: 0.7, pitch: e.rng.uniform(0.9, 1.1),
                    dimension: e.dimension,
                });
            }
        }
        // Farmer harvests/plants during Work.
        if activity == VillagerActivity::Work && !e.baby
            && e.villager.as_ref()
                .map(|v| v.profession == "farmer").unwrap_or(false)
        {
            if let Some(desired) = farmer_tick(e, world, ctx, events) {
                return desired;
            }
        }
        // Breeding: two willing adults (food >= 12) with a
        // claimed bed nearby during Meet/Idle make a baby;
        // partner food/cooldown reset via BreedComplete.
        if !e.baby && matches!(activity,
                VillagerActivity::Meet | VillagerActivity::Idle)
            && now >= e.villager.as_ref()
                .map(|v| v.breed_cooldown_until).unwrap_or(0)
            && e.villager.as_ref()
                .map(|v| v.food_level >= 12 && v.bed.is_some())
                .unwrap_or(false)
        {
            let partner = grid.query(e.dimension, pos, 4.0)
                .into_iter().map(|i| &snapshots[i])
                .find(|s| s.runtime_id != e.runtime_id
                      && s.short == "villager" && !s.baby && !s.dead
                      && s.villager_food >= 12
                      && dist(s.position, pos) < 3.0)
                .cloned();
            if let Some(partner) = partner {
                if e.runtime_id < partner.runtime_id {
                    if let Some(state) = e.villager.as_mut() {
                        state.food_level -= 12;
                        state.breed_cooldown_until = now + 6000;
                    }
                    events.push(EntityEvent::SpawnMob {
                        kind: "minecraft:villager".into(),
                        position: pos, dimension: e.dimension,
                        baby: true, size: None, persistent: true,
                        natural: false, velocity: [0.0; 3],
                        color: None,
                    });
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 21, data: 0,
                    });
                    events.push(EntityEvent::BreedComplete {
                        parent_a: e.runtime_id,
                        parent_b: partner.runtime_id,
                    });
                }
                e.goal = Goal::Love;
                return Desired::stop();
            }
        }
        let anchor = match activity {
            VillagerActivity::Rest => Some(
                e.brain.get("home", now).and_then(|m| m.pos)
                    .unwrap_or(e.home)),
            VillagerActivity::Work => Some(
                e.brain.get("job_site", now).and_then(|m| m.pos)
                    .unwrap_or(e.home)),
            VillagerActivity::Meet => e.brain
                .get("meeting_point", now).and_then(|m| m.pos),
            _ => None,
        };
        if let Some(anchor) = anchor {
            if dist_xz(anchor, pos) > 2.5 {
                e.goal = Goal::Wander;
                if let Some(state) = e.villager.as_mut() {
                    state.sleeping = false;
                }
                return move_toward(e, world, anchor, 0.9, ctx);
            }
            // At the anchor: sleep in the claimed bed at Rest.
            if activity == VillagerActivity::Rest
                && e.villager.as_ref()
                    .map(|v| v.bed.is_some()).unwrap_or(false)
            {
                let was_sleeping = e.villager.as_ref()
                    .map(|v| v.sleeping).unwrap_or(false);
                if let Some(state) = e.villager.as_mut() {
                    state.sleeping = true;
                }
                if !was_sleeping {
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                }
                e.goal = Goal::Sleep;
                return Desired::stop();
            }
            // At a Work/Meet anchor a villager strolls around
            // its POI (Horizon stroll interval model) instead
            // of standing statue-still all day: pick a
            // standable spot within ~4 blocks of the anchor,
            // walk there slowly, pause, repeat. Rest without a
            // bed keeps the old idle-at-home behaviour.
            if matches!(activity, VillagerActivity::Work
                        | VillagerActivity::Meet)
            {
                let stroll_ok = e.wander_target
                    .map(|t| dist_xz(t, anchor) <= 5.0)
                    .unwrap_or(false);
                if stroll_ok && now < e.idle_until {
                    let t = e.wander_target.unwrap();
                    if dist_xz(t, pos) > 0.8 {
                        e.goal = Goal::Wander;
                        return move_toward(e, world, t, 0.55, ctx);
                    }
                    e.goal = Goal::Idle;
                    e.look_target = e.brain
                        .get("nearest_player", now)
                        .and_then(|m| m.target);
                    return Desired::stop();
                }
                if e.rng.chance(0.02) {
                    for _ in 0..6 {
                        let angle = e.rng.uniform(
                            0.0, std::f64::consts::TAU);
                        let r = e.rng.uniform(1.5, 4.0);
                        let tx = anchor[0] + angle.cos() * r;
                        let tz = anchor[2] + angle.sin() * r;
                        if let Some(ty) =
                            standable_y(e, world, tx, tz)
                        {
                            e.wander_target = Some([tx, ty, tz]);
                            e.idle_until = now
                                + e.rng.randint(100, 240) as u64;
                            e.path = None;
                            e.path_goal = None;
                            e.repath_tick = 0;
                            e.goal = Goal::Wander;
                            return move_toward(
                                e, world, [tx, ty, tz], 0.55, ctx);
                        }
                    }
                }
            }
            e.goal = Goal::Idle;
            e.look_target = e.brain.get("nearest_player", now)
                .and_then(|m| m.target);
            return Desired::stop();
        }
    }
    // Prey flee their predators (vanilla AvoidEntityGoal):
    // sheep from wolves, chickens from foxes/ocelots/cats,
    // rabbits from wolves/foxes. Previously prey calmly
    // grazed while their predator walked up and ate them.
    {
        let predators: &[&str] = match e.short.as_str() {
            "sheep" => &["wolf"],
            "chicken" => &["fox", "ocelot", "cat"],
            "rabbit" => &["wolf", "fox"],
            "pig" => &["wolf"],
            _ => &[],
        };
        if !predators.is_empty() {
            let threat = grid.query(e.dimension, pos, 12.0)
                .into_iter().map(|i| &snapshots[i])
                .filter(|s| predators.contains(&s.short.as_str())
                        && !s.dead && dist(s.position, pos) < 12.0)
                .min_by(|a, b| dist(a.position, pos)
                    .partial_cmp(&dist(b.position, pos))
                    .unwrap_or(std::cmp::Ordering::Equal))
                .map(|s| s.position);
            if let Some(threat) = threat {
                e.goal = Goal::Flee;
                return flee_desired(e, world, threat, 1.6, ctx);
            }
        }
    }
    // rabbit flees nearby players
    if e.short == "rabbit" {
        if let Some(near) = nearest_player(e, world, players, 6.0, false) {
            let away = safe_away(e, world, near.position);
            e.goal = Goal::Flee;
            return move_toward(e, world, away, 1.8, ctx);
        }
    }
    // hoglin flees warped fungus (same persistent-memory flee
    // as piglin repellents; the old raw offset could point
    // into lava/a cliff and only applied on the scan tick)
    if e.short == "hoglin" {
        if let Some(mem) = e.brain.get("repellent", now) {
            if let Some(threat) = mem.pos {
                if dist(threat, pos) < 8.0 {
                    e.goal = Goal::Flee;
                    return flee_desired(e, world, threat, 1.4, ctx);
                }
            }
        }
        if now % 20 == (e.runtime_id.rem_euclid(20)) as u64 {
            for dx in -4..=4 {
                for dz in -4..=4 {
                    if &*world.block_name(pos[0].floor() as i32 + dx,
                                          pos[1].floor() as i32,
                                          pos[2].floor() as i32 + dz,
                                          e.dimension)
                        == "minecraft:warped_fungus"
                    {
                        let threat = [
                            (pos[0].floor() as i32 + dx) as f64 + 0.5,
                            pos[1],
                            (pos[2].floor() as i32 + dz) as f64 + 0.5];
                        e.brain.set("repellent", None, Some(threat),
                                    now, 40);
                        e.goal = Goal::Flee;
                        return flee_desired(e, world, threat, 1.4, ctx);
                    }
                }
            }
        }
    }
    // love: seek partner, breed
    if e.in_love {
        e.goal = Goal::Love;
        // Same species, plus horse x donkey -> mule (vanilla).
        let compatible = |a: &str, b: &str| {
            a == b || matches!((a, b),
                ("horse", "donkey") | ("donkey", "horse"))
        };
        let partner = grid.query(e.dimension, pos, 10.0).into_iter()
            .map(|i| &snapshots[i])
            .find(|s| s.runtime_id != e.runtime_id
                      && compatible(&e.short, &s.short)
                      && s.in_love && !s.baby && !s.dead
                      && dist(s.position, pos) < 10.0)
            .cloned();
        if let Some(partner) = partner {
            if dist(partner.position, pos) < 1.6 {
                if e.runtime_id < partner.runtime_id && now % 50 == 0 {
                    let baby_kind = if e.short != partner.short {
                        "minecraft:mule".to_string()
                    } else {
                        e.kind.clone()
                    };
                    // Sheep colour genetics: same colour
                    // breeds true, mixes blend, else a parent.
                    let baby_color = if e.short == "sheep" {
                        Some(sheep_color_mix(e.color, partner.color,
                                             &mut e.rng))
                    } else {
                        None
                    };
                    events.push(EntityEvent::SpawnMob {
                        kind: baby_kind, position: pos,
                        dimension: e.dimension, baby: true, size: None,
                        persistent: true, natural: false,
                        velocity: [0.0; 3],
                        color: baby_color,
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
    // baby animals follow the nearest adult of their species
    if e.baby && d.category == Category::Passive {
        let parent = grid.query(e.dimension, pos, 10.0).into_iter()
            .map(|i| &snapshots[i])
            .filter(|s| s.runtime_id != e.runtime_id
                    && s.short == e.short && !s.baby && !s.dead
                    && dist(s.position, pos) < 10.0)
            .min_by(|a, b| {
                dist(a.position, pos).partial_cmp(
                    &dist(b.position, pos))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned();
        if let Some(parent) = parent {
            if dist(parent.position, pos) > 1.8 {
                e.goal = Goal::Tempt;
                return move_toward(e, world, parent.position, 1.3,
                                   ctx);
            }
            return Desired::stop();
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
    // Follow owner/lead/patrol/golem anchor, then per-mob
    // specials (bee/goat/sniffer/…), before combat targeting.
    if e.target.is_none() {
        if let Some(desired) = follow_desired(
            e, world, players, ctx, events)
        {
            return desired;
        }
    }
    if let Some(desired) = mob_specials(
        e, world, players, snapshots, grid, ctx, events)
    {
        return desired;
    }
    if e.dead {
        return Desired::stop();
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
    // Only hostile-category mobs auto-acquire players. Neutral
    // mobs (wolf, bee, polar bear, goat, llama, zombified
    // piglin, iron golem...) fight back via hurt-by-target in
    // damage_mob; the old behaviour-only gate made every neutral
    // melee/ranged mob attack on sight, which read as "dumb".
    let auto_aggro = d.category == Category::Hostile
        && e.short != "warden";
    if auto_aggro
        && matches!(behavior, Behavior::Melee | Behavior::Ranged
                | Behavior::Spider | Behavior::Creeper | Behavior::Witch
                | Behavior::Blaze | Behavior::Ghast | Behavior::Shulker
                | Behavior::Slime)
    {
        if e.target.is_none() && ctx.difficulty > 0 {
            // spider is neutral in daylight
            let daylight_neutral = matches!(e.short.as_str(),
                    "spider" | "cave_spider") && ctx.is_day()
                && sky_exposed(e, world);
            if !daylight_neutral {
                if let Some(p) = nearest_player(e, world, players,
                                                d.follow, true) {
                    e.target = Some(TargetRef::Player(p.runtime_id));
                }
            }
        }
        if e.target.is_none() && (e.short == "zombie"
            || matches!(e.short.as_str(), "pillager" | "vindicator"
                | "evocation_illager" | "ravager" | "vex")
            || (e.short == "witch" && e.tags.contains(RAID_TAG)))
        {
            // zombies and illagers hunt villagers (vanilla target
            // goal); raid witches join in, wild witches do not.
            // Nearest villager, not first in grid order: a zombie
            // used to walk past the villager beside it toward
            // one 23 blocks away because of slice ordering.
            let prey = grid.query(e.dimension, pos, 24.0)
                .into_iter().map(|i| &snapshots[i])
                .filter(|s| s.short == "villager" && !s.dead
                        && dist(s.position, pos) < 24.0)
                .min_by(|a, b| dist(a.position, pos)
                    .partial_cmp(&dist(b.position, pos))
                    .unwrap_or(std::cmp::Ordering::Equal));
            if let Some(s) = prey {
                e.target = Some(TargetRef::Mob(s.runtime_id));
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
        // Piglins hunt hoglins for food (vanilla).
        if e.target.is_none() {
            let prey = grid.query(e.dimension, pos, 16.0).into_iter()
                .map(|i| &snapshots[i])
                .filter(|s| s.short == "hoglin" && !s.dead
                        && dist(s.position, pos) < 16.0)
                .min_by(|a, b| dist(a.position, pos)
                    .partial_cmp(&dist(b.position, pos))
                    .unwrap_or(std::cmp::Ordering::Equal));
            if let Some(prey) = prey {
                e.target = Some(TargetRef::Mob(prey.runtime_id));
            }
        }
    }
    // Johnny vindicator attacks everything (vanilla easter egg).
    if e.short == "vindicator"
        && e.custom_name.as_deref() == Some("Johnny")
        && e.target.is_none()
    {
        let prey = grid.query(e.dimension, pos, 16.0).into_iter()
            .map(|i| &snapshots[i])
            .filter(|s| s.runtime_id != e.runtime_id && !s.dead
                    && dist(s.position, pos) < 16.0)
            .min_by(|a, b| dist(a.position, pos)
                .partial_cmp(&dist(b.position, pos))
                .unwrap_or(std::cmp::Ordering::Equal));
        if let Some(s) = prey {
            e.target = Some(TargetRef::Mob(s.runtime_id));
            e.angry = true;
        }
    }
    // Tamed wolf/cat attacks the owner's target (brain memory
    // set by set_owner_target / post-phase on owner damage).
    if matches!(e.short.as_str(), "wolf" | "cat")
        && e.owner.is_some() && e.target.is_none() && !e.sitting
    {
        if let Some(mem) = e.brain.get("owner_target", now) {
            if valid_target(e, mem.target, players, snapshots) {
                e.target = mem.target;
                e.angry = true;
            }
        }
    }
    // Defenders & hunters acquire mob targets from the brain
    // sensor / prey scan (not players).
    if e.target.is_none() && ctx.difficulty > 0 {
        match e.short.as_str() {
            "iron_golem" | "snow_golem" => {
                if let Some(mem) = e.brain.get("nearest_hostile", now) {
                    if mem.pos.map(|p| dist(p, pos) < 24.0)
                        .unwrap_or(false)
                    {
                        e.target = mem.target;
                    }
                }
            }
            "wolf" | "fox" | "cat" | "ocelot" | "axolotl" => {
                let prey: &[&str] = match e.short.as_str() {
                    "wolf" => &["skeleton", "stray", "bogged",
                                "rabbit", "sheep", "fox"],
                    "fox" => &["chicken", "rabbit", "cod", "salmon"],
                    "axolotl" => &["drowned", "guardian",
                                   "elder_guardian", "cod", "salmon",
                                   "tropical_fish", "pufferfish",
                                   "squid", "glow_squid"],
                    _ => &["chicken", "rabbit"],
                };
                let found = grid.query(e.dimension, pos, 16.0)
                    .into_iter().map(|i| &snapshots[i])
                    .filter(|s| prey.contains(&s.short.as_str())
                            && !s.dead && dist(s.position, pos) < 16.0)
                    .min_by(|a, b| dist(a.position, pos)
                        .partial_cmp(&dist(b.position, pos))
                        .unwrap_or(std::cmp::Ordering::Equal));
                if let Some(s) = found {
                    e.target = Some(TargetRef::Mob(s.runtime_id));
                }
            }
            "polar_bear" if !e.baby => {
                // Adults defend cubs: attack players close to a
                // baby polar bear (vanilla), otherwise neutral.
                let cub_near = grid.query(e.dimension, pos, 12.0)
                    .into_iter().map(|i| &snapshots[i])
                    .any(|s| s.short == "polar_bear" && s.baby
                         && !s.dead);
                if cub_near {
                    if let Some(pl) = nearest_player(
                        e, world, players, 12.0, false)
                    {
                        e.target = Some(
                            TargetRef::Player(pl.runtime_id));
                        e.angry = true;
                    }
                }
            }
            "warden" => {
                // Vibration sense: sprinting/close players raise
                // anger; hostile only past the vanilla threshold.
                if let Some(pl) = nearest_player(
                    e, world, players, 16.0, false)
                {
                    let dd = dist(pl.position, pos);
                    if (pl.sprinting && dd < 16.0) || dd < 6.0 {
                        if now % 20 == 0 {
                            e.brain.anger = warden_anger_after(
                                e.brain.anger, "vibration");
                        }
                        e.brain.set("investigate",
                            Some(TargetRef::Player(pl.runtime_id)),
                            Some(pl.position), now, 200);
                        if warden_hostile(e.brain.anger) {
                            e.target = Some(
                                TargetRef::Player(pl.runtime_id));
                            e.angry = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Target memory: track visibility; forget after 60 unseen
    // ticks (180 when hurt by that target), defusing creepers.
    if let Some(t) = resolve_target(e.target, players, snapshots) {
        let eye = [pos[0],
                   pos[1] + d.height * 0.85, pos[2]];
        let seen = dist(t.position, pos) < 4.0
            || line_of_sight(world, e.dimension, eye,
                [t.position[0], t.position[1] + 1.2, t.position[2]]);
        if seen || e.target_last_known.is_none() {
            e.target_last_seen = now;
            e.target_last_known = Some(t.position);
        } else {
            let memory = if e.last_hurt_by == e.target {
                180
            } else {
                60
            };
            if now.saturating_sub(e.target_last_seen) > memory {
                e.target = None;
                e.angry = false;
                if e.fuse > 0
                    && !e.tags.contains("velors:ignited")
                {
                    e.fuse = 0;
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                }
                e.target_last_known = None;
            }
        }
    }
    // ---- combat behaviours ----
    if let Some(target) = resolve_target(e.target, players, snapshots) {
        if ctx.difficulty > 0 {
            let ignited = e.tags.contains("velors:ignited");
            e.goal = Goal::Combat;
            let tdist = dist(target.position, pos);
            e.look_target = Some(target.target_ref);
            let diff_idx = (ctx.difficulty.clamp(1, 3) - 1) as usize;
            let mut melee_dmg = d.dmg[diff_idx];
            if matches!(e.short.as_str(), "slime" | "magma_cube") {
                melee_dmg = [0.0, 2.0, 3.0][diff_idx]
                    * (e.size / 2).max(1) as f64;
                if e.size == 1 && e.short == "slime" {
                    melee_dmg = 0.0; // small slimes are harmless
                }
            }
            // A geared zombie-family mob hits harder with its
            // weapon (piglin/wither-skeleton tables already
            // include their always-held weapon).
            if matches!(e.short.as_str(), "zombie" | "husk" | "drowned")
            {
                if let Some(held) = &e.held_item {
                    if let Some(wd) = weapon_damage(held) {
                        melee_dmg += (wd - 1.0).max(0.0) * 0.5;
                    }
                }
            }
            let reach = 1.6 + d.width / 2.0;
            let target_vel = match target.target_ref {
                TargetRef::Player(id) => players.iter()
                    .find(|p| p.runtime_id == id)
                    .map(|p| p.velocity).unwrap_or([0.0; 3]),
                TargetRef::Mob(_) => [0.0; 3],
            };
            // Unseen target: go to last known position instead of
            // tracking through walls; no attacks/shots blind.
            if now.saturating_sub(e.target_last_seen) > 10
                && !ignited
            {
                if let Some(known) = e.target_last_known {
                    if behavior == Behavior::Creeper && e.fuse > 0 {
                        // Lost sight: defuse 1/tick (vanilla
                        // swell direction -1), resent so the
                        // client shrinks instead of staying
                        // swollen forever.
                        e.fuse = (e.fuse - 1).max(0);
                        events.push(EntityEvent::MobMetadataDirty {
                            id: e.runtime_id });
                    }
                    if dist_xz(known, pos) > 1.2 {
                        return move_toward(e, world, known, 1.0, ctx);
                    }
                    return Desired::stop();
                }
            }
            if behavior == Behavior::Creeper || ignited {
                // Vanilla SwellGoal: prime inside 3 blocks,
                // keep swelling while the target stays within
                // 7 (the old 3..7 defuse band let a player
                // backpedal slightly and cancel every fuse),
                // defuse 1/tick beyond 7 / without sight.
                // Flint-ignited never defuses.
                let swelling = ignited || tdist < 3.0
                    || (e.fuse > 0 && tdist <= 7.0);
                if swelling {
                    e.goal = Goal::Fuse;
                    if e.fuse == 0 {
                        if let Some(snd) =
                            sound_event(e, "fuse", 1.0, None)
                        {
                            events.push(snd);
                        }
                        events.push(EntityEvent::ActorEvent {
                            id: e.runtime_id, event: 32, data: 0,
                        }); // creeper prime (hiss + flash start)
                    }
                    e.fuse += 1;
                    // Metadata EVERY tick: swell/old-swell/
                    // direction + IGNITED drive the client
                    // grow-and-flash; every-2-ticks (and never
                    // on defuse) left it invisible/stuck.
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id,
                    });
                    if e.fuse >= CREEPER_FUSE_TICKS {
                        // Removed without drops, then explode
                        // (charged = double power, vanilla).
                        // Centre in water destroys no blocks.
                        e.dead = true;
                        e.death_ticks = DEATH_TICKS;
                        events.push(EntityEvent::RemoveMob {
                            id: e.runtime_id,
                        });
                        events.push(EntityEvent::Explode {
                            position: pos,
                            power: if e.charged { 6.0 } else { 3.0 },
                            dimension: e.dimension,
                            griefing: ctx.mob_griefing
                                && !in_water(e, world),
                            source: Some(TargetRef::Mob(e.runtime_id)),
                        });
                        return Desired::stop();
                    }
                    return Desired::stop();
                }
                if e.fuse > 0 {
                    e.fuse = (e.fuse - 1).max(0);
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id,
                    });
                }
                return move_toward(e, world, target.position, 1.0, ctx);
            }
            if e.short == "illusioner"
                && !e.tags.contains("velors:illusion")
                && tdist < 16.0 && e.shoot_cooldown <= 0
                && e.rng.chance(0.01)
            {
                // Mirror clones + blindness (vanilla illusioner).
                e.shoot_cooldown = 200;
                for _ in 0..2 {
                    events.push(EntityEvent::SpawnMob {
                        kind: "minecraft:illusioner".into(),
                        position: [pos[0] + e.rng.uniform(-3.0, 3.0),
                                   pos[1],
                                   pos[2] + e.rng.uniform(-3.0, 3.0)],
                        dimension: e.dimension, baby: false,
                        size: None, persistent: false,
                        natural: false, velocity: [0.0; 3],
                        // colour -999 = illusion-clone marker
                        color: Some(-999),
                    });
                }
                if let TargetRef::Player(pid) = target.target_ref {
                    events.push(EntityEvent::PlayerEffect {
                        player_id: pid, name: "blindness".into(),
                        amplifier: 0, ticks: 100,
                    });
                }
            }
            if behavior == Behavior::Ranged
                && e.short == "evocation_illager"
            {
                // Evoker: summon vexes / fang strike instead of
                // shooting (approximation; no fang entity yet).
                if tdist < 16.0 && e.shoot_cooldown <= 0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
                    e.shoot_cooldown = 100;
                    if e.rng.chance(0.5) {
                        for _ in 0..2 {
                            events.push(EntityEvent::SpawnMob {
                                kind: "minecraft:vex".into(),
                                position: [pos[0], pos[1] + 1.0,
                                           pos[2]],
                                dimension: e.dimension, baby: false,
                                size: None, persistent: false,
                                natural: false,
                                velocity: [0.0; 3], color: None,
                            });
                        }
                    } else if let TargetRef::Player(pid) =
                        target.target_ref
                    {
                        events.push(EntityEvent::PlayerDamage {
                            player_id: pid,
                            amount: 6.0,
                            cause: "evocation_illager".into(),
                            knockback_from: Some(pos),
                            knockback_strength: 0.4,
                        });
                    } else {
                        let TargetRef::Mob(mid) = target.target_ref
                        else { unreachable!() };
                        events.push(EntityEvent::MobDamage {
                            target_id: mid,
                            amount: 6.0,
                            source: Some(TargetRef::Mob(e.runtime_id)),
                            cause: "evocation_illager".into(),
                            knockback: knockback_toward(
                                pos, target.position, 0.4),
                        });
                    }
                    // Fang line particles toward the target.
                    for i in 1..=5 {
                        let t = i as f64 / 5.0;
                        events.push(EntityEvent::Particle {
                            name: "minecraft:basic_smoke_particle"
                                .into(),
                            position: [
                                pos[0] + (target.position[0] - pos[0])
                                    * t,
                                target.position[1] + 0.2,
                                pos[2] + (target.position[2] - pos[2])
                                    * t,
                            ],
                            dimension: e.dimension,
                        });
                    }
                }
            } else if behavior == Behavior::Ranged
                && matches!(e.short.as_str(),
                            "guardian" | "elder_guardian")
            {
                // Guardian laser: charge ~3s while keeping line of
                // sight, then beam damage (vanilla GuardianAttack).
                if tdist < 16.0 && line_of_sight(
                    world, e.dimension, pos, target.position)
                {
                    e.charge += 1;
                    if e.charge >= 60 {
                        e.charge = 0;
                        let beam = if e.short == "elder_guardian" {
                            [5.0, 8.0, 12.0][diff_idx]
                        } else {
                            [4.0, 6.0, 9.0][diff_idx]
                        };
                        match target.target_ref {
                            TargetRef::Player(pid) => events.push(
                                EntityEvent::PlayerDamage {
                                    player_id: pid, amount: beam,
                                    cause: e.short.clone(),
                                    knockback_from: Some(pos),
                                    knockback_strength: 0.2 }),
                            TargetRef::Mob(mid) => events.push(
                                EntityEvent::MobDamage {
                                    target_id: mid, amount: beam,
                                    source: Some(TargetRef::Mob(
                                        e.runtime_id)),
                                    cause: e.short.clone(),
                                    knockback: knockback_toward(
                                        pos, target.position, 0.2) }),
                        }
                    }
                } else {
                    e.charge = 0;
                }
                if tdist > 12.0 {
                    let mut mv = move_toward(
                        e, world, target.position, 1.0, ctx);
                    mv.vy = Some(((target.position[1] - pos[1])
                                  * 0.05).clamp(-0.1, 0.1));
                    return mv;
                }
                return Desired { vy: Some(0.0), ..Desired::stop() };
            } else if behavior == Behavior::Ranged {
                // skeleton/stray/bogged/illusioner (bow),
                // pillager (crossbow), snow golem (snowball),
                // llama (spit), breeze (wind charge), wither
                // (skull). Vanilla RangedBowAttackGoal model
                // (Horizon goals structure, Bedrock values):
                // draw/charge first with the using-item pose,
                // continuous eye-to-chest sight required, then
                // shoot; strafe inside the band, approach
                // outside it, back off only point-blank. The
                // old code shot instantly on first sight with
                // no draw pose, feet-to-feet LOS, and fled
                // whenever the target was inside 7 blocks.
                if (now + e.runtime_id.rem_euclid(40) as u64) % 40 == 0
                {
                    e.strafe_dir = *e.rng.choice(&[-1, 1]);
                }
                let pillager = e.short == "pillager";
                let bow = matches!(e.short.as_str(),
                    "skeleton" | "stray" | "bogged" | "illusioner");
                let range = match e.short.as_str() {
                    // Breeze wind-charge range is 16 (vanilla),
                    // not the pillager/wither 24.
                    "breeze" => 16.0,
                    "pillager" | "wither" => 24.0,
                    "snow_golem" => 10.0,
                    "llama" | "trader_llama" => 12.0,
                    _ => 15.0,
                };
                let eye = [pos[0], pos[1] + d.height * 0.85, pos[2]];
                let chest = [target.position[0],
                             target.position[1] + 1.2,
                             target.position[2]];
                let sees = tdist < range
                    && line_of_sight(world, e.dimension, eye, chest);
                // Draw/charge state machine for bow/crossbow.
                let draw_needed = if pillager {
                    CROSSBOW_CHARGE_TICKS
                } else if bow {
                    BOW_DRAW_TICKS
                } else {
                    0
                };
                let mut ready = sees && e.shoot_cooldown <= 0;
                if draw_needed > 0 {
                    if sees && e.shoot_cooldown <= 0 {
                        // Charge first, then dirty: metadata
                        // encoded with charge still 0 never
                        // showed the bow pose (graphical QA).
                        e.charge += 1;
                        if e.charge == 1 {
                            events.push(
                                EntityEvent::MobMetadataDirty {
                                    id: e.runtime_id });
                        }
                        ready = e.charge >= draw_needed;
                    } else {
                        // Lost sight / cooling down: lower the
                        // bow instead of holding a full draw
                        // forever and firing the tick a target
                        // reappears around a corner.
                        if e.charge > 0 {
                            e.charge = 0;
                            events.push(
                                EntityEvent::MobMetadataDirty {
                                    id: e.runtime_id });
                        }
                        ready = false;
                    }
                }
                if ready {
                    e.charge = 0;
                    if draw_needed > 0 {
                        events.push(EntityEvent::MobMetadataDirty {
                            id: e.runtime_id });
                    }
                    // Cycle incl. draw: bow 40 ticks easy/normal,
                    // 20 hard (vanilla skeleton); crossbow
                    // charge 25 + 35 hold; others unchanged.
                    e.shoot_cooldown = match e.short.as_str() {
                        "pillager" => 35,
                        "snow_golem" => 20,
                        "llama" | "trader_llama" => 40,
                        // Bedrock breeze cooldown 30 ticks
                        // (Java 32).
                        "breeze" => 30,
                        "wither" => 20,
                        _ if ctx.difficulty >= 3 => 0,
                        _ => 20,
                    };
                    let arrow_dmg = if pillager {
                        [3.0, 4.0, 5.0][diff_idx]
                    } else {
                        [2.0, 3.0, 4.0][diff_idx]
                    };
                    // Stray: Slowness; bogged: Poison (vanilla).
                    let effect = match e.short.as_str() {
                        "stray" => Some(("slowness".to_string(), 0, 600)),
                        "bogged" => Some(("poison".to_string(), 0, 100)),
                        _ => None,
                    };
                    let (kind, dmg, speed, arc) = match e.short.as_str() {
                        "snow_golem" => ("minecraft:snowball", 0.0, 1.2, 0.01),
                        "llama" | "trader_llama" =>
                            ("minecraft:llama_spit", 1.0, 1.4, 0.01),
                        // Direct-hit damage 1 / 1 / 1.5 by
                        // difficulty; the burst itself only
                        // knocks back (see wind burst below).
                        "breeze" => ("minecraft:wind_charge",
                                     [1.0, 1.0, 1.5][diff_idx],
                                     1.4, 0.0),
                        "wither" => ("minecraft:fireball", 8.0, 1.2, 0.0),
                        _ => ("minecraft:arrow", arrow_dmg, 1.6, 0.015),
                    };
                    // Aim error by difficulty (vanilla skeleton
                    // inaccuracy): easy sloppy, hard tight.
                    let spread = if bow || pillager {
                        [0.05, 0.03, 0.015][diff_idx]
                    } else {
                        0.03
                    };
                    mob_shoot(e, &target, target_vel, kind,
                              speed, dmg, spread, arc, effect, events);
                    if let Some(snd) = sound_event(e, "shoot", 1.0, None) {
                        events.push(snd);
                    }
                }
                // Movement band: approach beyond 12 (bow) /
                // range-1 (others), strafe 4..12, back off
                // only inside 4 — and never while drawing at
                // point blank (vanilla keeps shooting).
                let approach_at = if bow || e.short == "breeze" {
                    12.0
                } else {
                    range - 1.0
                };
                if tdist > approach_at {
                    return move_toward(e, world, target.position, 1.0, ctx);
                }
                if tdist < 4.0
                    && !matches!(e.short.as_str(),
                                 "snow_golem" | "llama" | "trader_llama"
                                 | "breeze" | "wither")
                    && e.charge == 0
                {
                    let away = safe_away(e, world, target.position);
                    return move_toward(e, world, away, 1.0, ctx);
                }
                let dx = target.position[0] - pos[0];
                let dz = target.position[2] - pos[2];
                let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
                // Strafe only onto standable ground: blind
                // strafing walked skeletons into walls, lava
                // and off ledges. Flip once if this side is
                // unsafe; stand and shoot if both are.
                for attempt in 0..2 {
                    let sx = -dz / norm * e.strafe_dir as f64;
                    let sz = dx / norm * e.strafe_dir as f64;
                    if standable_y(e, world, pos[0] + sx * 1.6,
                                   pos[2] + sz * 1.6).is_some()
                    {
                        return Desired {
                            dx: sx, dz: sz,
                            speed: d.speed * 0.6, vy: None,
                        };
                    }
                    if attempt == 0 {
                        e.strafe_dir = -e.strafe_dir;
                    }
                }
                return Desired::stop();
            }
            if behavior == Behavior::Witch {
                if e.fire_ticks > 0 && e.rng.chance(0.05) {
                    // Fire-resistance potion (vanilla witch).
                    e.fire_ticks = 0;
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 29, data: 0,
                    });
                }
                if e.health < e.max_health * 0.5 && e.rng.chance(0.01) {
                    e.health = (e.health + 6.0).min(e.max_health);
                    e.held_item =
                        Some("minecraft:splash_potion".into());
                    events.push(EntityEvent::ActorEvent {
                        id: e.runtime_id, event: 29, data: 0,
                    }); // drink potion
                    events.push(EntityEvent::MobMetadataDirty {
                        id: e.runtime_id });
                }
                if tdist < 12.0 && e.shoot_cooldown <= 0
                    && line_of_sight(world, e.dimension, pos,
                                     target.position)
                {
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
                    let away = safe_away(e, world, target.position);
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
                    let away = safe_away(e, world, target.position);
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
                    let away = safe_away(e, world, target.position);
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
                    let away = safe_away(e, world, target.position);
                    return move_toward(e, world, away, 1.0, ctx);
                }
                return Desired::stop();
            }
            // drowned with a trident throws it at range (vanilla)
            if e.short == "drowned"
                && e.held_item.as_deref() == Some("minecraft:trident")
                && tdist > 4.0 && tdist < 16.0
                && e.shoot_cooldown <= 0
                && line_of_sight(world, e.dimension, pos,
                                 target.position)
            {
                e.shoot_cooldown = 60;
                mob_shoot(e, &target, target_vel,
                          "minecraft:thrown_trident", 1.4, 8.0, 0.02,
                          0.01, None, events);
                return Desired::stop();
            }
            // Warden sonic boom when the target is out of melee
            // reach but in range (vanilla: bypasses armor/shield,
            // approximated as plain damage here).
            if e.short == "warden" && tdist > 4.0 && tdist < 16.0
                && e.shoot_cooldown <= 0
                && line_of_sight(world, e.dimension, pos,
                                 target.position)
            {
                e.shoot_cooldown = 100;
                if let Some(s) = sound_event(e, "sonic_boom", 3.0, None) {
                    events.push(s);
                }
                match target.target_ref {
                    TargetRef::Player(pid) => events.push(
                        EntityEvent::PlayerDamage {
                            player_id: pid, amount: 10.0,
                            cause: "warden".into(),
                            knockback_from: Some(pos),
                            knockback_strength: 0.6 }),
                    TargetRef::Mob(mid) => events.push(
                        EntityEvent::MobDamage {
                            target_id: mid, amount: 10.0,
                            source: Some(TargetRef::Mob(e.runtime_id)),
                            cause: "warden".into(),
                            knockback: knockback_toward(
                                pos, target.position, 0.6) }),
                }
            }
            // melee family (zombie/spider/enderman/slime/hoglin/
            // piglin/silverfish/endermite/wolf/golem/bee/phantom)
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
                            // Husk hunger / wither-skeleton wither.
                            let effect = match e.short.as_str() {
                                "husk" => Some(("hunger", 600)),
                                "wither_skeleton" =>
                                    Some(("wither", 200)),
                                _ => None,
                            };
                            if let Some((name, ticks)) = effect {
                                events.push(EntityEvent::PlayerEffect {
                                    player_id: pid,
                                    name: name.to_string(),
                                    amplifier: 0, ticks,
                                });
                            }
                        }
                        TargetRef::Mob(mid) => {
                            // Mob-on-mob melee knockback (was
                            // None: only players/explosions
                            // knocked mobs back).
                            let kb_strength = match e.short.as_str() {
                                "hoglin" | "zoglin" => 0.9,
                                "iron_golem" | "ravager" => 0.7,
                                "warden" => 0.8,
                                _ => 0.4,
                            };
                            events.push(EntityEvent::MobDamage {
                                target_id: mid, amount: melee_dmg,
                                source: Some(TargetRef::Mob(e.runtime_id)),
                                cause: e.short.clone(),
                                knockback: knockback_toward(
                                    pos, target.position, kb_strength),
                            });
                        }
                    }
                }
                if e.short == "bee" && e.attack_cooldown >= 20 {
                    // A bee that stings loses its stinger and dies
                    // shortly after (vanilla).
                    e.brain.set("stung", None, Some(pos), now, 200);
                    e.target = None;
                    e.angry = false;
                }
                // During the attack cooldown, circle the target
                // at reach instead of standing frozen (vanilla
                // melee mobs keep pressing in; a statue-still
                // zombie between hits reads as dumb). Only onto
                // standable ground, and keep facing via
                // look_target.
                if e.attack_cooldown > 4
                    && !matches!(e.short.as_str(),
                                 "bee" | "warden" | "ravager")
                    && d.behavior == Behavior::Melee
                {
                    if (now + e.runtime_id.rem_euclid(30) as u64)
                        % 30 == 0
                    {
                        e.strafe_dir = *e.rng.choice(&[-1, 1]);
                    }
                    let dx = target.position[0] - pos[0];
                    let dz = target.position[2] - pos[2];
                    let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
                    let sx = -dz / norm * e.strafe_dir as f64;
                    let sz = dx / norm * e.strafe_dir as f64;
                    if standable_y(e, world, pos[0] + sx * 1.4,
                                   pos[2] + sz * 1.4).is_some()
                    {
                        return Desired {
                            dx: sx, dz: sz,
                            speed: d.speed * 0.45, vy: None,
                        };
                    }
                }
                return Desired::stop();
            }
            if matches!(e.short.as_str(),
                        "spider" | "cave_spider" | "fox")
                && tdist > 2.0 && tdist < 5.0
                && e.on_ground && e.rng.chance(0.05)
            {
                let dx = target.position[0] - pos[0];
                let dz = target.position[2] - pos[2];
                let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
                e.velocity = [dx / norm * 0.5, 0.4, dz / norm * 0.5];
            }
            let mut mv = move_toward(e, world, target.position,
                                     1.0, ctx);
            if e.short == "drowned" && in_water(e, world) {
                // True swim chase: track target depth.
                mv.vy = Some(((target.position[1] - pos[1]) * 0.08)
                             .clamp(-0.2, 0.2));
                mv.speed *= 1.2;
            }
            if d.flies {
                // Phantom swoops down at the target then climbs;
                // other flyers (bee/vex/wither) track its height.
                let want_y = if e.short == "phantom"
                    && dist_xz(target.position, pos) > 4.0 {
                    target.position[1] + 6.0
                } else {
                    target.position[1] + 0.5
                };
                mv.vy = Some(((want_y - pos[1]) * 0.08)
                             .clamp(-0.35, 0.25));
            }
            return mv;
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
                e.held_item = Some(name.clone());
                e.held_block = Some(name);
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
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
            e.held_item = None;
            events.push(EntityEvent::MobMetadataDirty {
                id: e.runtime_id });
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
    if behavior == Behavior::Swim
        || (matches!(e.short.as_str(), "guardian" | "elder_guardian"
                     | "turtle" | "frog" | "axolotl")
            && in_water(e, world))
    {
        return swim_wander(e, world, ctx, events);
    }
    // Grazing (sheep/cow/mooshroom/goat): head-down eating on
    // grass between wanders, not only sheared-sheep wool
    // regrowth. Brain memory holds the graze; pitch is set
    // every tick because physics relaxes it toward level.
    if matches!(e.short.as_str(),
                "sheep" | "cow" | "mooshroom" | "goat")
        && e.on_ground && e.target.is_none()
    {
        if e.brain.has("grazing", now) {
            e.goal = Goal::Idle;
            e.look_target = None;
            e.pitch = 45.0;
            return Desired::stop();
        }
        let (bx, by, bz) = (pos[0].floor() as i32,
                            pos[1].floor() as i32 - 1,
                            pos[2].floor() as i32);
        if &*world.block_name(bx, by, bz, e.dimension)
                == "minecraft:grass_block"
            && now % 20 == (e.runtime_id.rem_euclid(20)) as u64
            && e.rng.chance(0.25)
        {
            e.brain.set("grazing", None, Some(pos), now,
                        e.rng.randint(30, 60) as u64);
            e.goal = Goal::Idle;
            e.look_target = None;
            e.pitch = 45.0;
            if e.short == "sheep" && e.sheared && ctx.mob_griefing {
                events.push(EntityEvent::SetBlock {
                    x: bx, y: by, z: bz,
                    name: "minecraft:dirt".into(),
                    dimension: e.dimension,
                });
                e.sheared = false;
                events.push(EntityEvent::ActorEvent {
                    id: e.runtime_id, event: 10, data: 0,
                });
                events.push(EntityEvent::MobMetadataDirty {
                    id: e.runtime_id });
            }
            return Desired::stop();
        }
    }
    // Look at nearby player while idle, from the brain
    // nearest-player sensor memory (fallback: direct scan).
    e.look_target = e.brain.get("nearest_player", now)
        .filter(|m| m.pos.map(|p| dist(p, pos) < 8.0)
            .unwrap_or(false))
        .and_then(|m| m.target)
        .or_else(|| nearest_player(e, world, players, 8.0, false)
            .map(|p| TargetRef::Player(p.runtime_id)));
    e.goal = Goal::Wander;
    wander(e, world, 0.55, ctx)
}

// ---------------------------------------------------------------------------
// Mob physics + tick (Python `_mob_physics`, `_tick_one_mob`,
// `_tick_summoned`, `_tick_dragon`, `_tick_one_summoned`)
// ---------------------------------------------------------------------------

fn mob_physics(e: &mut Mob, desired: Desired, world: &dyn BlockAccess,
               players: &[PlayerView], snapshots: &[MobSnapshot],
               grid: &SpatialGrid,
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
    // Entity separation (vanilla push): mobs do not stack into
    // one point; nearby mobs push each other apart gently.
    for i in grid.query(e.dimension, start, 2.0) {
        let s = &snapshots[i];
        if s.runtime_id == e.runtime_id || s.dead
            || s.dimension != e.dimension
        {
            continue;
        }
        let dx = start[0] - s.position[0];
        let dz = start[2] - s.position[2];
        let d2 = dx * dx + dz * dz;
        if d2 > 0.0001 && d2 < 0.64
            && (start[1] - s.position[1]).abs() < 1.5
        {
            let d = d2.sqrt();
            let push = (0.8 - d) * 0.04;
            want_vx += dx / d * push;
            want_vz += dz / d * push;
        }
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
    // Breeze leap: compress-and-jump movement (vanilla: up to
    // ~15 blocks horizontal / 5 vertical, 10-tick pause
    // between leaps, 2 ticks right after being hurt; in lava
    // only a 1-block hop). It does not walk between leaps.
    if e.short == "breeze" && e.on_ground && desired.speed > 0.0 {
        e.hop_cooldown -= 1;
        if e.hop_cooldown <= 0 {
            e.hop_cooldown =
                if ctx.tick < e.invuln_until { 2 } else { 10 };
            let in_lava = in_lava(e, world);
            vy = if in_lava { 0.42 } else { 0.85 };
            vx = (want_vx * 6.0).clamp(-0.9, 0.9);
            vz = (want_vz * 6.0).clamp(-0.9, 0.9);
            events.push(EntityEvent::Sound {
                name: "mob.breeze.jump".into(),
                position: start, volume: 1.0, pitch: 1.0,
                dimension: e.dimension,
            });
        } else {
            vx *= 0.4;
            vz *= 0.4;
        }
    }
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
    } else if e.short == "strider" && in_lava(e, world) {
        // Striders walk on lava: buoyant + faster there.
        vy = (vy + 0.06).min(0.1) * 0.9;
        vx *= 1.05;
        vz *= 1.05;
    } else if water {
        // FloatGoal (selector JUMP lock): land mobs swim up;
        // stronger push while the head is submerged so they
        // bob at the surface and can climb out on a bank
        // instead of sinking/wedging.
        let head_water = matches!(
            &*world.block_name(start[0].floor() as i32,
                (start[1] + height * 0.85).floor() as i32,
                start[2].floor() as i32, e.dimension),
            "minecraft:water" | "minecraft:flowing_water");
        if head_water {
            vy = (vy + 0.08).min(0.14) * 0.9;
        } else {
            // Bob at the surface: gentle rise only, so the
            // mob stays in the water (conversion timers,
            // swimming) instead of launching out and falling.
            vy = (vy + 0.02).min(0.03) * 0.9;
        }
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
    // Vanilla step height 0.6: full blocks need a jump (below),
    // fences/walls can no longer be stepped onto.
    let mv = move_with_collision(world, e.dimension, start, [vx, vy, vz],
                                 height, width, true, 0.6, passable_doors);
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
        // Vanilla ceil(dist-3) with landing-block reductions
        // (mob_fall_damage); spiders/endermen DO take fall
        // damage in vanilla and are no longer exempt.
        let landing = world.block_name(
            pos[0].floor() as i32, pos[1].floor() as i32 - 1,
            pos[2].floor() as i32, e.dimension).into_owned();
        let feet_block = world.block_name(
            pos[0].floor() as i32, pos[1].floor() as i32,
            pos[2].floor() as i32, e.dimension).into_owned();
        let dmg = mob_fall_damage(&e.short, e.fall_distance,
                                  &landing)
            .min(mob_fall_damage(&e.short, e.fall_distance,
                                 &feet_block));
        if dmg > 0.0 {
            let dmg = dmg;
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
    // Ladder/vine climbing for any land mob steering into it.
    e.climbing = false;
    if desired.speed > 0.0 && !flies {
        let feet = world.block_name(pos[0].floor() as i32,
            pos[1].floor() as i32, pos[2].floor() as i32, e.dimension);
        if matches!(&*feet, "minecraft:ladder" | "minecraft:vine"
                    | "minecraft:scaffolding"
                    | "minecraft:twisting_vines"
                    | "minecraft:weeping_vines"
                    | "minecraft:cave_vines")
        {
            e.climbing = true;
            vy = 0.2;
            pos[1] += 0.15;
            e.on_ground = false;
            e.fall_distance = 0.0;
        }
    }
    // blocked horizontally: jump / climb / door-break
    if (mv.hit_x || mv.hit_z) && desired.speed > 0.0 {
        if matches!(e.short.as_str(), "spider" | "cave_spider") {
            // spider wall climb (cave spiders too, vanilla)
            e.climbing = true;
            vy = 0.2;
            pos[1] += 0.2;
            e.on_ground = false;
        } else if e.on_ground && e.jump_cooldown <= 0 {
            vy = JUMP_VELOCITY;
            e.jump_cooldown = 10;
            e.on_ground = false;
        }
        // Door breaking: zombie (hard only), vindicator and
        // ravager (any difficulty, faster) — vanilla.
        let door_breaker = (e.short == "zombie"
                && ctx.difficulty == 3)
            || matches!(e.short.as_str(), "vindicator" | "ravager");
        if door_breaker && ctx.mob_griefing {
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
                    let needed = if e.short == "ravager" {
                        60
                    } else if e.short == "vindicator" {
                        120
                    } else {
                        240
                    };
                    if e.door_progress >= needed {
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
    // facing: turn at a bounded rate instead of snapping
    // (vanilla look control rotates the head/body over ticks;
    // instant yaw flips read as robotic/dumb).
    fn turn_toward(current: f64, target: f64, max_step: f64) -> f64 {
        let mut diff = (target - current).rem_euclid(360.0);
        if diff > 180.0 {
            diff -= 360.0;
        }
        (current + diff.clamp(-max_step, max_step)).rem_euclid(360.0)
    }
    if desired.speed > 0.1 && (desired.dx != 0.0 || desired.dz != 0.0) {
        let want = (-desired.dx).atan2(desired.dz)
            .to_degrees().rem_euclid(360.0);
        e.yaw = turn_toward(e.yaw, want, 35.0);
        // Concurrent LookAt goal: head tracks the look target
        // while the body follows movement.
        if e.selector.is_running(Goal::LookAt) {
            if let Some(t) = resolve_target(e.look_target, players,
                                            snapshots)
            {
                let look_want = (-(t.position[0] - pos[0]))
                    .atan2(t.position[2] - pos[2]).to_degrees()
                    .rem_euclid(360.0);
                e.head_yaw = turn_toward(e.head_yaw, look_want, 40.0);
            } else {
                e.head_yaw = turn_toward(e.head_yaw, want, 45.0);
            }
        } else {
            e.head_yaw = turn_toward(e.head_yaw, want, 45.0);
        }
    } else if let Some(t) = resolve_target(e.look_target, players,
                                           snapshots) {
        let want = (-(t.position[0] - pos[0]))
            .atan2(t.position[2] - pos[2]).to_degrees()
            .rem_euclid(360.0);
        e.head_yaw = turn_toward(e.head_yaw, want, 30.0);
        e.yaw = turn_toward(e.yaw, e.head_yaw, 15.0);
        // pitch toward the look target's eye level
        let dy = (t.position[1] + 1.4) - (pos[1] + height * 0.85);
        let dxz = dist_xz(t.position, pos).max(0.1);
        let want_pitch = (-dy.atan2(dxz).to_degrees()).clamp(-60.0, 60.0);
        e.pitch += (want_pitch - e.pitch).clamp(-15.0, 15.0);
    } else {
        e.pitch += (0.0 - e.pitch).clamp(-10.0, 10.0);
    }
    // stuck detection -> clear path
    if desired.speed > 0.0 && e.on_ground {
        if dist_xz(pos, start) < 0.005 {
            e.stuck_ticks += 1;
            if e.stuck_ticks > 30 {
                e.stuck_ticks = 0;
                e.path = None;
                e.path_goal = None;
                e.repath_tick = 0;
                e.wander_target = None;
            }
        } else {
            e.stuck_ticks = 0;
        }
    }
}

/// 072: can this mob breathe underwater indefinitely (vanilla
/// canBreatheUnderwater / undead / aquatic)? Others drown.
pub fn can_breathe_underwater(short: &str) -> bool {
    matches!(short,
        "cod" | "salmon" | "tropical_fish" | "pufferfish" | "squid"
        | "glow_squid" | "dolphin" | "turtle" | "axolotl" | "frog"
        | "tadpole" | "guardian" | "elder_guardian" | "drowned"
        | "zombie" | "husk" | "zombie_villager" | "skeleton"
        | "stray" | "wither_skeleton" | "bogged" | "phantom"
        | "wither" | "zombified_piglin" | "skeleton_horse"
        | "zombie_horse" | "allay" | "vex" | "enderman")
}

/// 072: environmental damage tick (vanilla block-contact /
/// suffocation / drowning / freezing / void). Previously mobs
/// took none of these: a zombie pushed into cactus, a cow in a
/// berry bush, a pig buried in stone or held underwater, and
/// anything falling into the void lived forever.
fn environmental_tick(e: &mut Mob, world: &dyn BlockAccess,
                      ctx: &TickContext,
                      events: &mut Vec<EntityEvent>) {
    let now = ctx.tick;
    let (bx, by, bz) = (e.position[0].floor() as i32,
                        e.position[1].floor() as i32,
                        e.position[2].floor() as i32);
    let dim = e.dimension;
    let feet = world.block_name(bx, by, bz, dim).into_owned();
    let below = world.block_name(bx, by - 1, bz, dim).into_owned();
    let eye_y = (e.position[1] + e.height() * 0.85).floor() as i32;
    let head = world.block_name(bx, eye_y, bz, dim).into_owned();
    let fire_immune = e.def().map(|d| d.fire_immune).unwrap_or(false);
    let moving = e.velocity[0].abs() + e.velocity[2].abs() > 0.01;

    // Void: 4 damage/tick below the world (invuln frames
    // throttle to ~2/s in this engine; bosses exempt, vanilla).
    if e.position[1] < -64.0
        && !matches!(e.short.as_str(), "ender_dragon" | "wither")
    {
        let (_, ev) = damage_mob(e, 4.0, None, "void", None, ctx,
                                 Some(world));
        events.extend(ev);
        if e.dead { return; }
    }
    // Block contact (feet / standing-on). Cactus also hurts from
    // the side, approximated by the feet cell + neighbours at
    // feet level when the mob is pressed against it.
    let mut contact: Option<(f64, &'static str, u64)> = None;
    for name in [&feet, &below] {
        if let Some(c) = crate::inventory::items::
            block_contact_damage(name, moving)
        {
            contact = Some(c);
            break;
        }
    }
    if contact.is_none() {
        // Cactus side contact = real AABB overlap with the
        // inset cactus box (0.0625), feet and head level.
        // The old neighbour+fract check hurt mobs merely
        // standing in the next cell (and used the x fraction
        // for z neighbours too).
        let half = e.def().map(|d| d.width).unwrap_or(0.6) / 2.0;
        'cactus: for dy in 0..2 {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let (cx, cy, cz) =
                        (bx + dx, by + dy, bz + dz);
                    if &*world.block_name(cx, cy, cz, dim)
                        != "minecraft:cactus"
                    {
                        continue;
                    }
                    let inset = 0.0625;
                    if e.position[0] + half > cx as f64 + inset
                        && e.position[0] - half
                            < cx as f64 + 1.0 - inset
                        && e.position[2] + half > cz as f64 + inset
                        && e.position[2] - half
                            < cz as f64 + 1.0 - inset
                        && e.position[1] + e.height() > cy as f64
                        && e.position[1] < cy as f64 + 1.0
                    {
                        contact = crate::inventory::items::
                            block_contact_damage(
                                "minecraft:cactus", moving);
                        break 'cactus;
                    }
                }
            }
        }
    }
    if let Some((amount, cause, interval)) = contact {
        let exempt = fire_immune
            && matches!(cause, "magma" | "campfire");
        // Foxes/rabbits etc. still take berry damage in vanilla;
        // only the interval gate applies.
        if !exempt && now % interval
            == (e.runtime_id.rem_euclid(interval as i64)) as u64
        {
            let (_, ev) = damage_mob(e, amount, None, cause, None,
                                     ctx, Some(world));
            events.extend(ev);
            if e.dead { return; }
        }
    }
    // Wither rose: applies wither while standing in it.
    if feet == "minecraft:wither_rose"
        && !matches!(e.short.as_str(), "wither" | "wither_skeleton")
    {
        apply_mob_effect(e, "wither", 40, ctx);
    }
    // Powder snow freezing: timer to 140 (7s), then 1 damage
    // every 2s (vanilla freeze damage; leather armor exempt —
    // mobs wearing leather pieces are exempt too).
    let leather = e.armor.iter().flatten()
        .any(|a| a.contains("leather_"));
    if (feet == "minecraft:powder_snow"
        || head == "minecraft:powder_snow")
        && !leather && e.fire_ticks <= 0 && !fire_immune
        && !matches!(e.short.as_str(),
                     "stray" | "polar_bear" | "snow_golem" | "wither"
                     | "skeleton" | "zombie" | "husk" | "drowned"
                     | "zombie_villager" | "wither_skeleton" | "bogged"
                     | "phantom" | "zombified_piglin")
    {
        e.freeze_ticks = (e.freeze_ticks + 1).min(140);
        if e.freeze_ticks >= 140 && now % 40 == 0 {
            let (_, ev) = damage_mob(e, 1.0, None, "freeze", None,
                                     ctx, Some(world));
            events.extend(ev);
            if e.dead { return; }
        }
    } else if e.freeze_ticks > 0 {
        e.freeze_ticks = (e.freeze_ticks - 2).max(0);
    }
    // Suffocation: head inside an opaque solid block.
    if is_solid_block_name(&head)
        && !matches!(e.short.as_str(), "vex" | "allay" | "bat"
                     | "endermite" | "silverfish")
        && e.rider_id.is_none()
    {
        let (_, ev) = damage_mob(e, 1.0, None, "suffocation",
                                 None, ctx, Some(world));
        events.extend(ev);
        if e.dead { return; }
    }
    // Drowning: head underwater, air 300t (15s), then 2 damage
    // every 20t (vanilla). Water-breathing/conduit exempt.
    let head_in_water = matches!(head.as_str(),
        "minecraft:water" | "minecraft:flowing_water");
    if head_in_water && !can_breathe_underwater(&e.short)
        && !e.brain.has("effect_water_breathing", now)
        && !e.brain.has("effect_conduit_power", now)
    {
        e.air_ticks += 1;
        if e.air_ticks > 300 && e.air_ticks % 20 == 0 {
            let (_, ev) = damage_mob(e, 2.0, None, "drowning",
                                     None, ctx, Some(world));
            events.extend(ev);
            if e.dead { return; }
        }
    } else if e.air_ticks > 0
        && e.def().map(|d| d.behavior) != Some(Behavior::Swim)
    {
        // Air refills fast out of water (vanilla +4/tick);
        // swim mobs manage air_ticks in their flop logic.
        e.air_ticks = (e.air_ticks - 4).max(0);
    }
}


/// One tick of primed TNT (vanilla): fuse counts down from 80
/// (chain-primed 10..=29); gravity 0.04/tick, drag 0.98, ground
/// friction 0.7 horizontal with a -0.5 vertical bounce; smoke
/// particle every tick; metadata resent so FUSE_LENGTH / SCALE /
/// IGNITED stay in sync for the client flash + pulsation. At
/// fuse 0 the actor is removed first, then Explode(power 4)
/// fires at its centre — in water the explosion still damages
/// but destroys no blocks (vanilla).
fn tick_primed_tnt(e: &mut Mob, world: &dyn BlockAccess)
    -> Vec<EntityEvent>
{
    let mut events = Vec::new();
    e.age += 1;
    if e.fuse <= 0 {
        e.fuse = 1; // defensive: a 0-fuse actor still explodes once
    }
    e.fuse -= 1;
    // Motion (also on the final tick, vanilla moves then explodes).
    let centre_block = world.block_name(
        e.position[0].floor() as i32,
        (e.position[1] + 0.49).floor() as i32,
        e.position[2].floor() as i32, e.dimension);
    let in_water = matches!(&*centre_block,
        "minecraft:water" | "minecraft:flowing_water");
    let start = e.position;
    let mut v = e.velocity;
    if in_water {
        // Buoyant drag: sinks slowly, horizontal motion dies fast.
        v[1] = (v[1] - 0.01).max(-0.1);
        v[0] *= 0.8;
        v[2] *= 0.8;
    } else {
        v[1] = (v[1] - 0.04).max(TERMINAL_VELOCITY);
    }
    let mv = move_with_collision(world, e.dimension, start, v,
                                 0.98, 0.98, false, 0.0, false);
    e.position = mv.position;
    e.on_ground = mv.hit_down;
    if mv.hit_down {
        v[0] *= 0.7;
        v[2] *= 0.7;
        v[1] *= -0.5;
        if v[1].abs() < 0.01 {
            v[1] = 0.0;
        }
    }
    if mv.hit_x {
        v[0] = 0.0;
    }
    if mv.hit_z {
        v[2] = 0.0;
    }
    if !in_water {
        v[0] *= 0.98;
        v[1] *= 0.98;
        v[2] *= 0.98;
    }
    e.velocity = v;
    if dist(e.position, start) > 0.0001 {
        events.push(EntityEvent::MobMoved {
            id: e.runtime_id, position: e.position, yaw: e.yaw,
            head_yaw: e.head_yaw, pitch: e.pitch,
            on_ground: e.on_ground,
        });
    }
    if e.fuse <= 0 {
        e.dead = true;
        e.death_ticks = DEATH_TICKS;
        let pos = [e.position[0], e.position[1] + 0.49,
                   e.position[2]];
        // RemoveActor BEFORE the explosion burst so the client
        // never renders the TNT inside its own explosion.
        events.push(EntityEvent::RemoveMob { id: e.runtime_id });
        events.push(EntityEvent::Explode {
            position: pos, power: TNT_POWER, dimension: e.dimension,
            // Underwater TNT destroys no blocks; mobgriefing does
            // not gate TNT (see explode()).
            griefing: !in_water,
            source: e.last_hurt_by,
        });
        return events;
    }
    // Fuse smoke wisp from the top of the block, every tick.
    events.push(EntityEvent::Particle {
        name: TNT_SMOKE_PARTICLE.into(),
        position: [e.position[0], e.position[1] + 1.0,
                   e.position[2]],
        dimension: e.dimension,
    });
    // Metadata sync: every tick in the last 20 (fast flash +
    // scale pulsation), every 5 ticks before that (flash phase /
    // late joiners). Server turns this into SetActorData.
    if e.fuse <= 20 || e.fuse % 5 == 0 {
        events.push(EntityEvent::MobMetadataDirty {
            id: e.runtime_id,
        });
    }
    events
}

fn tick_one_mob(e: &mut Mob, world: &dyn BlockAccess,
                players: &[PlayerView], snapshots: &[MobSnapshot],
                grid: &SpatialGrid, ctx: &TickContext)
    -> Vec<EntityEvent>
{
    let mut events = Vec::new();
    if e.dead {
        // Corpse: settle + count to DEATH_TICKS, then poof +
        // RemoveMob (death animation window).
        return tick_corpse(e, Some(world));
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
    // Primed TNT: fuse countdown + animation metadata + motion.
    if e.short == "tnt" {
        return tick_primed_tnt(e, world);
    }
    // generic /summon entity without AI: simple gravity
    if e.def().is_none() {
        e.age += 1;
        // Vehicles are ticked by server.rs vehicle physics
        // (buoyancy / rails / rider input); attached paintings and
        // frames and other no-gravity objects stay put (vanilla:
        // they only pop off when their support block is removed,
        // handled server-side on block change).
        if e.no_gravity || e.attached_face >= 0
            || is_vehicle(&e.short)
        {
            e.velocity = [0.0; 3];
            return events;
        }
        let start = e.position;
        let mut v = e.velocity;
        v[1] = ((v[1] - GRAVITY) * (1.0 - DRAG)).max(TERMINAL_VELOCITY);
        let (width, height) = generic_entity_size(&e.short);
        let mv = move_with_collision(world, e.dimension, start, v,
                                     height.max(0.1), width.max(0.1),
                                     true, 1.0, false);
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
    // despawn rules (natural mobs only; passive/villager persist;
    // name-tagged / tamed / leashed / saddled mobs never
    // despawn, vanilla)
    if e.natural && !e.persistent && e.custom_name.is_none()
        && e.owner.is_none() && e.leashed_by.is_none()
        && !e.saddled && !e.tags.contains("velors:leashed")
        && !e.tags.contains("velors:patrol")
        // 072 guards: ridden / trading / actively targeting a
        // player / recently hurt by a player mobs do not despawn
        // (vanilla persistence conditions).
        && e.rider_id.is_none()
        && !matches!(e.target, Some(TargetRef::Player(_)))
        && now > e.player_credit_until
        && !e.villager.as_ref()
            .map(|v| v.trading_with.is_some()).unwrap_or(false)
    {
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
            let limit = despawn_limit(d.category);
            match nearest {
                None => {
                    e.dead = true;
                    e.death_ticks = DEATH_TICKS;
                    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
                    return events;
                }
                Some(n) if n > limit => {
                    e.dead = true;
                    e.death_ticks = DEATH_TICKS;
                    events.push(EntityEvent::RemoveMob { id: e.runtime_id });
                    return events;
                }
                Some(n) if n > 32.0 => {
                    e.despawn_idle += 1;
                    if e.despawn_idle > 600 && e.rng.chance(1.0 / 800.0) {
                        e.dead = true;
                        e.death_ticks = DEATH_TICKS;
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
            e.death_ticks = DEATH_TICKS;
            events.push(EntityEvent::RemoveMob { id: e.runtime_id });
            return events;
        }
    }
    // Fire / lava (vanilla table: env_damage_spec). In lava
    // the 4-per-0.5s lava tick supersedes the 1-per-second
    // on-fire tick — they used to stack, and the global
    // `now % 20` phase made every burning mob take damage on
    // the same tick. Phase is per-mob now.
    let lava_now = in_lava(e, world) && !d.fire_immune;
    if e.fire_ticks > 0 {
        if in_water(e, world) {
            e.fire_ticks = 0;
            events.push(EntityEvent::MobMetadataDirty { id: e.runtime_id });
        } else {
            e.fire_ticks -= 1;
            let (amount, interval, _) =
                env_damage_spec("fire").unwrap();
            if !lava_now && !d.fire_immune
                && e.fire_ticks % interval as i64 == 0
            {
                let (_, ev) = damage_mob(e, amount, None, "fire",
                                         None, ctx, Some(world));
                events.extend(ev);
                if e.dead {
                    return events;
                }
            }
        }
    }
    if lava_now {
        e.fire_ticks = e.fire_ticks.max(300);
        let (amount, interval, _) = env_damage_spec("lava").unwrap();
        if (now + e.runtime_id.rem_euclid(interval as i64) as u64)
            % interval == 0
        {
            let (_, ev) = damage_mob(e, amount, None, "lava", None,
                                     ctx, Some(world));
            events.extend(ev);
            if e.dead {
                return events;
            }
        }
    }
    // 072: cactus/berry/magma/campfire/wither-rose/freeze/
    // suffocation/drowning/void.
    environmental_tick(e, world, ctx, &mut events);
    if e.dead {
        return events;
    }
    // ambient sound occasionally (not while sleeping)
    if now % 20 == (e.runtime_id.rem_euclid(20)) as u64
        && e.rng.chance(0.02)
        && !e.villager.as_ref().map(|v| v.sleeping).unwrap_or(false)
    {
        let pitch = e.rng.uniform(0.9, 1.1)
            * if e.baby { 1.5 } else { 1.0 };
        if let Some(s) = sound_event(e, "say", 0.7, Some(pitch)) {
            events.push(s);
        }
    }
    let desired = mob_ai(e, world, players, snapshots, grid, ctx,
                         &mut events);
    if e.dead {
        return events;
    }
    mob_physics(e, desired, world, players, snapshots, grid, ctx,
                &mut events);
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
        // Peaceful clears every mob Horizon/vanilla does not allow
        // there (hostiles plus neutral piglin/enderman/hoglin).
        if step_ctx.difficulty == 0 {
            for e in entities.iter_mut() {
                if !e.dead && e.is_mob()
                    && !allowed_in_peaceful(&e.short)
                {
                    e.dead = true;
                    e.death_ticks = DEATH_TICKS;
                    all_events.push(EntityEvent::RemoveMob {
                        id: e.runtime_id,
                    });
                }
            }
        }
        // Assign A* budget tokens before the parallel phase.
        // Horizon/vanilla goal arbitration: combat, flee and panic
        // goals outrank wander, so they get pathfinding first;
        // slice order used to let idle wanderers starve chasing
        // hostiles, which then steered straight into walls.
        // Within a tier, the most overdue repath wins.
        for e in entities.iter_mut() {
            e.path_token = false;
        }
        let mut order: Vec<usize> = entities.iter().enumerate()
            .filter(|(_, e)| !e.dead && step_ctx.tick >= e.repath_tick)
            .map(|(i, _)| i)
            .collect();
        order.sort_by_key(|&i| {
            let e = &entities[i];
            // Effective priority, not last tick's goal alone: a
            // mob that just acquired a target (goal still
            // Wander) or just started panicking/burning must
            // not queue behind idle wanderers for its first
            // path. Mobs with no usable cached path outrank
            // mobs merely refreshing one, so tokens are not
            // wasted on paths that would be reused anyway.
            let mut prio = e.goal.priority();
            if e.target.is_some() {
                prio = prio.min(Goal::Combat.priority());
            }
            if step_ctx.tick < e.panic_until || e.fire_ticks > 0 {
                prio = prio.min(Goal::Panic.priority());
            }
            let needs_path = e.path.as_ref()
                .map(|p| e.path_index >= p.len())
                .unwrap_or(true);
            (prio, !needs_path,
             std::cmp::Reverse(step_ctx.tick - e.repath_tick))
        });
        // Budget scales with population (capped): a fixed 6/tick
        // starved every mob past the first few in a village.
        let budget = PATH_BUDGET.max(entities.len() / 8).min(32);
        for &i in order.iter().take(budget) {
            entities[i].path_token = true;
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
        // Villager gossip/food sharing (Meet), every 10s.
        if step_ctx.tick % 200 == 0 {
            villager_social_tick(entities);
        }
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
                let mut victim: Option<(String, DVec3, i32, bool,
                                        Option<i64>)> = None;
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *target_id)
                {
                    let (_, ev2) = damage_mob(m, *amount, *source, cause,
                                              *knockback, ctx, Some(world));
                    extra.extend(ev2);
                    victim = Some((m.short.clone(), m.position,
                                   m.dimension, m.dead, m.owner));
                }
                if let Some((short, vpos, vdim, vdead, vowner)) =
                    victim
                {
                    // Group anger: wolves/bees defend their own.
                    if matches!(short.as_str(), "wolf" | "bee")
                        && source.is_some()
                    {
                        for m in entities.iter_mut() {
                            if m.short == short && !m.dead
                                && m.runtime_id != *target_id
                                && m.dimension == vdim
                                && dist(m.position, vpos) < 16.0
                                && m.owner != match source {
                                    Some(TargetRef::Player(pid)) =>
                                        Some(*pid),
                                    _ => None,
                                }
                            {
                                m.angry = true;
                                m.target = *source;
                                m.sitting = false;
                                if short == "bee" {
                                    m.brain.anger = 400;
                                }
                            }
                        }
                    }
                    // Owner's pets join the owner's fight.
                    if let Some(TargetRef::Player(pid)) = source {
                        set_owner_target(entities, *pid,
                            TargetRef::Mob(*target_id), ctx.tick);
                    }
                    // Villager killed by a player: witnesses
                    // gossip major-negative about the killer.
                    if short == "villager" && vdead {
                        if let Some(TargetRef::Player(pid)) = source {
                            villager_witness_kill(
                                entities, vpos, vdim, *pid);
                        }
                    }
                    let _ = vowner;
                }
            }
            EntityEvent::BreedComplete { parent_b, .. } => {
                if let Some(m) = entities.iter_mut()
                    .find(|m| m.runtime_id == *parent_b)
                {
                    m.in_love = false;
                    m.love_until = 0;
                    m.breed_cooldown = ctx.tick + 6000;
                    if let Some(state) = m.villager.as_mut() {
                        // Villager partner pays food + cooldown.
                        state.food_level =
                            (state.food_level - 12).max(0);
                        state.breed_cooldown_until = ctx.tick + 6000;
                    }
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
                    if matches!(m.short.as_str(),
                                "piglin" | "zombified_piglin")
                        && m.dimension == *dimension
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

/// Point a player's tamed wolves/cats at a target (owner
/// attacked it / was attacked). Server hook + post-phase.
pub fn set_owner_target(entities: &mut [Mob], owner: i64,
                        target: TargetRef, now: u64) {
    for m in entities.iter_mut() {
        if m.owner == Some(owner) && !m.dead && !m.sitting
            && matches!(m.short.as_str(), "wolf" | "cat")
            && target != TargetRef::Mob(m.runtime_id)
        {
            m.brain.set("owner_target", Some(target),
                        Some(m.position), now, 200);
        }
    }
}

/// Villagers near a player-killed villager gossip
/// major-negative about the killer (vanilla witness rule).
pub fn villager_witness_kill(entities: &mut [Mob], pos: DVec3,
                             dimension: i32, killer: i64) {
    for m in entities.iter_mut() {
        if m.short == "villager" && !m.dead
            && m.dimension == dimension
            && dist(m.position, pos) < 16.0
        {
            if let Some(state) = m.villager.as_mut() {
                state.add_gossip(killer,
                                 GossipType::MajorNegative, 25);
            }
        }
    }
}

/// Gossip sharing + food sharing between nearby villagers
/// (Meet behaviour): reputations merge toward the max,
/// fed villagers share with hungry ones. Called periodically
/// from tick_mobs post-phase.
pub fn villager_social_tick(entities: &mut [Mob]) {
    let idx: Vec<usize> = entities.iter().enumerate()
        .filter(|(_, m)| m.short == "villager" && !m.dead
                && !m.baby)
        .map(|(i, _)| i).collect();
    for a in 0..idx.len() {
        for b in (a + 1)..idx.len() {
            let (i, j) = (idx[a], idx[b]);
            if entities[i].dimension != entities[j].dimension
                || dist(entities[i].position,
                        entities[j].position) > 8.0
            {
                continue;
            }
            // Merge gossip both ways (max per type/player).
            let (ga, gb) = (
                entities[i].villager.as_ref()
                    .map(|v| v.gossips.clone())
                    .unwrap_or_default(),
                entities[j].villager.as_ref()
                    .map(|v| v.gossips.clone())
                    .unwrap_or_default(),
            );
            for (dst, src) in [(i, &gb), (j, &ga)] {
                if let Some(state) =
                    entities[dst].villager.as_mut()
                {
                    for (player, values) in src {
                        let entry = state.gossips
                            .entry(*player).or_insert([0; 5]);
                        for k in 0..5 {
                            entry[k] = entry[k].max(values[k]);
                        }
                    }
                }
            }
            // Food sharing: rich -> hungry.
            let (fa, fb) = (
                entities[i].villager.as_ref()
                    .map(|v| v.food_level).unwrap_or(0),
                entities[j].villager.as_ref()
                    .map(|v| v.food_level).unwrap_or(0),
            );
            if fa >= 24 && fb < 12 {
                if let Some(s) = entities[i].villager.as_mut() {
                    s.food_level -= 12;
                }
                if let Some(s) = entities[j].villager.as_mut() {
                    s.food_level += 12;
                }
            } else if fb >= 24 && fa < 12 {
                if let Some(s) = entities[j].villager.as_mut() {
                    s.food_level -= 12;
                }
                if let Some(s) = entities[i].villager.as_mut() {
                    s.food_level += 12;
                }
            }
        }
    }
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
            // 072-gamemode: spectator passed through always;
            // creative not hit by mob projectiles.
            if !crate::inventory::gameplay::projectile_can_hit_player(
                    p.gamemode, p.dead)
                && (thrower_is_mob || p.gamemode == 3)
            {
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
    // Breeze projectile deflection (vanilla
    // #deflects_projectiles): every projectile that hits a
    // breeze is sent back at full speed except wind charges
    // (and splash/lingering potions + fireworks, whose blast
    // still affects it). The deflected projectile can hit its
    // shooter; thrower becomes the breeze for credit.
    if target_mob_short.as_deref() == Some("breeze")
        && !matches!(e.kind.as_str(),
                     "minecraft:wind_charge"
                     | "minecraft:splash_potion"
                     | "minecraft:lingering_potion"
                     | "minecraft:firework_rocket")
    {
        e.velocity = [-e.velocity[0], -e.velocity[1].abs()
                      .max(0.1), -e.velocity[2]];
        e.position = [pos[0] + e.velocity[0] * 0.5,
                      pos[1] + 0.2,
                      pos[2] + e.velocity[2] * 0.5];
        e.in_ground = false;
        e.age = 0;
        if let Some(TargetRef::Mob(mid)) = target {
            e.thrower = Some(TargetRef::Mob(mid));
        }
        events.push(EntityEvent::Sound {
            name: "mob.breeze.deflect".into(), position: pos,
            volume: 1.0, pitch: 1.0, dimension: dim,
        });
        events.push(EntityEvent::ProjectileMoved {
            id: e.runtime_id, position: e.position,
            on_ground: false,
        });
        return;
    }
    match e.kind.as_str() {
        "minecraft:fireball" => {
            remove(e, events);
            events.push(EntityEvent::Explode {
                position: pos, power: 1.0, dimension: dim,
                griefing: ctx.mob_griefing, source: thrower,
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
        "minecraft:thrown_trident" => {
            // 8 damage thrown (items::TRIDENT_THROW_DAMAGE);
            // loyalty return is approximated by dropping the
            // trident item at the hit point for pickup.
            match target {
                Some(TargetRef::Player(pid)) => {
                    events.push(EntityEvent::PlayerDamage {
                        player_id: pid, amount: 8.0,
                        cause: "trident".into(),
                        knockback_from: Some(pos),
                        knockback_strength: 0.3,
                    });
                }
                Some(TargetRef::Mob(mid)) => {
                    events.push(EntityEvent::MobDamage {
                        target_id: mid, amount: 8.0, source: thrower,
                        cause: "trident".into(), knockback: None,
                    });
                }
                None => {}
            }
            events.push(EntityEvent::SpawnItem {
                name: "minecraft:trident".into(), count: 1,
                position: pos, velocity: [0.0; 3],
                pickup_delay: 10, dimension: dim,
            });
            remove(e, events);
        }
        "minecraft:wind_charge" => {
            remove(e, events);
            // Direct hit: breeze-thrown charges deal 1/1/1.5
            // (damage set at shoot time); player-thrown deal
            // none. The burst itself is knockback-only.
            if e.damage > 0.0 {
                match target {
                    Some(TargetRef::Player(pid)) => {
                        events.push(EntityEvent::PlayerDamage {
                            player_id: pid, amount: e.damage,
                            cause: "wind_charge".into(),
                            knockback_from: Some(pos),
                            knockback_strength: 0.4,
                        });
                    }
                    Some(TargetRef::Mob(mid))
                        if target_mob_short.as_deref()
                            != Some("breeze") =>
                    {
                        events.push(EntityEvent::MobDamage {
                            target_id: mid, amount: e.damage,
                            source: thrower,
                            cause: "wind_charge".into(),
                            knockback: None,
                        });
                    }
                    _ => {}
                }
            }
            // Wind burst: negative Explode power is the
            // documented sentinel `explode` decodes as a
            // knockback-only burst (no block/entity damage).
            // Breeze burst power 3 / knockback x1.0, player
            // burst power 1.2 / knockback x1.22 (vanilla).
            let breeze_thrown = matches!(
                thrower, Some(TargetRef::Mob(_)));
            events.push(EntityEvent::Explode {
                position: pos,
                power: if breeze_thrown { -3.0 } else { -1.2 },
                dimension: dim, griefing: false,
                source: thrower,
            });
        }
        "minecraft:lingering_potion" => {
            remove(e, events);
            if let Some((name, amplifier, ticks)) = e.effect.clone() {
                events.push(EntityEvent::LingeringCloud {
                    position: pos, dimension: dim,
                    name, amplifier, ticks,
                });
            }
            events.push(EntityEvent::Particle {
                name: "minecraft:basic_smoke_particle".into(),
                position: pos, dimension: dim,
            });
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
        "minecraft:llama_spit" => {
            match target {
                Some(TargetRef::Player(pid)) => events.push(
                    EntityEvent::PlayerDamage {
                        player_id: pid, amount: 1.0,
                        cause: "llama".into(),
                        knockback_from: Some(pos),
                        knockback_strength: 0.2 }),
                Some(TargetRef::Mob(mid)) => events.push(
                    EntityEvent::MobDamage {
                        target_id: mid, amount: 1.0, source: thrower,
                        cause: "llama".into(), knockback: None }),
                None => {}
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
            .filter(|p| p.spawned && !p.dead && p.dimension == e.dimension
                && crate::inventory::gameplay::can_pickup_xp(
                    p.gamemode, p.dead))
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
        if y >= surface {
            // Sky light at the surface: day 15, dawn/dusk 7,
            // night 0 (hostile spawns need light 0 in vanilla
            // Bedrock; the old night=4 model forced a <=7 fudge).
            let t = ctx.time_of_day;
            let mut b = if (0..12000).contains(&t) {
                15
            } else if t < 13000 || t >= 23000 {
                7
            } else {
                0
            };
            if ctx.weather == Weather::Thunder {
                b = b.min(7);
            }
            b
        } else {
            0 // underground/cave: no sky light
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

/// Weighted natural spawn table. Phase D vanilla rules:
/// - overworld hostiles only at light 0 (night/caves), never in
///   mushroom fields; desert zombies are husks, snowy skeletons
///   are strays, swamp gets slimes, ocean/river water gets
///   drowned at night;
/// - passive land animals at light >= 9 on grass (checked by the
///   caller), never villagers (villagers do not natural-spawn),
///   nothing passive in mushroom fields (mooshroom not modelled);
/// - nether biome tables incl. zombified piglin, magma cube and
///   fortress wither skeletons; end enderman/shulker.
pub fn spawn_types(dimension: i32, biome: i32, light: i32,
                   fortress: bool, end_city: bool, in_water: bool)
    -> Vec<(&'static str, i32)>
{
    use crate::worldgen as wg;
    if in_water {
        // Biome water tables (vanilla): warm oceans get tropical
        // fish/pufferfish, cold/deep get glow squid, open ocean
        // dolphins, lush caves axolotls, rivers salmon.
        let mut types = match biome {
            wg::BIOME_WARM_OCEAN | wg::BIOME_DEEP_WARM_OCEAN => vec![
                ("tropical_fish", 6), ("pufferfish", 2),
                ("cod", 2), ("dolphin", 1)],
            wg::BIOME_LUKEWARM_OCEAN | wg::BIOME_DEEP_LUKEWARM_OCEAN =>
                vec![("cod", 4), ("tropical_fish", 3),
                     ("pufferfish", 1), ("dolphin", 1), ("squid", 2)],
            wg::BIOME_DEEP_OCEAN | wg::BIOME_DEEP_COLD_OCEAN
            | wg::BIOME_DEEP_FROZEN_OCEAN => vec![
                ("glow_squid", 3), ("cod", 4), ("salmon", 2),
                ("dolphin", 1)],
            wg::BIOME_LUSH_CAVES => vec![
                ("axolotl", 4), ("tropical_fish", 3), ("glow_squid", 2)],
            wg::BIOME_RIVER | wg::BIOME_FROZEN_RIVER => vec![
                ("salmon", 5), ("cod", 2), ("squid", 1)],
            wg::BIOME_OCEAN | wg::BIOME_COLD_OCEAN
            | wg::BIOME_FROZEN_OCEAN => vec![
                ("cod", 5), ("salmon", 3), ("squid", 2),
                ("dolphin", 1)],
            _ => vec![("cod", 4), ("salmon", 3), ("squid", 2)],
        };
        if dimension == DIM_OVERWORLD && light == 0
            && matches!(biome, wg::BIOME_OCEAN | wg::BIOME_DEEP_OCEAN
                        | wg::BIOME_RIVER | wg::BIOME_WARM_OCEAN
                        | wg::BIOME_LUKEWARM_OCEAN
                        | wg::BIOME_COLD_OCEAN
                        | wg::BIOME_DEEP_LUKEWARM_OCEAN
                        | wg::BIOME_DEEP_COLD_OCEAN
                        | wg::BIOME_FROZEN_OCEAN
                        | wg::BIOME_DEEP_FROZEN_OCEAN)
        {
            types.push(("drowned", 3));
        }
        return types;
    }
    if dimension == DIM_NETHER {
        let mut types = vec![("zombified_piglin", 5), ("piglin", 4),
                             ("ghast", 1), ("magma_cube", 2)];
        if biome == BIOME_CRIMSON_FOREST {
            types.extend([("hoglin", 4), ("piglin", 3)]);
        } else if biome == BIOME_WARPED_FOREST {
            types.push(("enderman", 4));
        } else if biome == BIOME_SOULSAND_VALLEY {
            types.extend([("skeleton", 4), ("ghast", 2)]);
        }
        if fortress {
            types.extend([("blaze", 6), ("wither_skeleton", 4),
                          ("skeleton", 2)]);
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
        if biome == wg::BIOME_MUSHROOM {
            // Mushroom fields: mooshrooms only (vanilla).
            return vec![("mooshroom", 8)];
        }
        if matches!(biome, wg::BIOME_OCEAN | wg::BIOME_DEEP_OCEAN
                    | wg::BIOME_RIVER | wg::BIOME_WARM_OCEAN
                    | wg::BIOME_LUKEWARM_OCEAN | wg::BIOME_COLD_OCEAN
                    | wg::BIOME_DEEP_WARM_OCEAN
                    | wg::BIOME_DEEP_LUKEWARM_OCEAN
                    | wg::BIOME_DEEP_COLD_OCEAN
                    | wg::BIOME_FROZEN_OCEAN
                    | wg::BIOME_DEEP_FROZEN_OCEAN) {
            return Vec::new();
        }
        // Biome passive tables (vanilla spawn potentials,
        // simplified weights): the world should not be only
        // pig/cow/sheep/chicken everywhere.
        let mut types = vec![("pig", 4), ("cow", 4), ("sheep", 4),
                             ("chicken", 4)];
        match biome {
            wg::BIOME_PLAINS | wg::BIOME_SUNFLOWER_PLAINS => {
                types.extend([("horse", 2), ("donkey", 1),
                              ("bee", 1)]);
            }
            wg::BIOME_SAVANNA | wg::BIOME_SAVANNA_PLATEAU
            | wg::BIOME_WINDSWEPT_SAVANNA => {
                types.extend([("horse", 2), ("donkey", 1),
                              ("llama", 2), ("armadillo", 2),
                              ("rabbit", 2)]);
            }
            wg::BIOME_DESERT | wg::BIOME_DESERT_HILLS => {
                types = vec![("rabbit", 4), ("camel", 1)];
            }
            wg::BIOME_TAIGA | wg::BIOME_SNOWY_TAIGA
            | wg::BIOME_OLD_GROWTH_PINE | wg::BIOME_OLD_GROWTH_SPRUCE
            | wg::BIOME_TAIGA_HILLS | wg::BIOME_SNOWY_TAIGA_HILLS => {
                types.extend([("wolf", 3), ("fox", 2),
                              ("rabbit", 2), ("bee", 1)]);
            }
            wg::BIOME_FOREST | wg::BIOME_BIRCH_FOREST
            | wg::BIOME_FLOWER_FOREST | wg::BIOME_DARK_FOREST
            | wg::BIOME_OLD_GROWTH_BIRCH | wg::BIOME_CHERRY_GROVE
            | wg::BIOME_MEADOW => {
                types.extend([("wolf", 1), ("bee", 3),
                              ("rabbit", 1)]);
            }
            wg::BIOME_JUNGLE | wg::BIOME_JUNGLE_HILLS
            | wg::BIOME_SPARSE_JUNGLE => {
                types.extend([("ocelot", 2), ("parrot", 3),
                              ("chicken", 2)]);
            }
            wg::BIOME_BAMBOO_JUNGLE | wg::BIOME_BAMBOO_JUNGLE_HILLS => {
                types.extend([("panda", 3), ("ocelot", 1),
                              ("parrot", 2)]);
            }
            wg::BIOME_SNOWY_PLAINS | wg::BIOME_ICE_SPIKES
            | wg::BIOME_SNOWY_BEACH | wg::BIOME_FROZEN_PEAKS
            | wg::BIOME_GROVE => {
                types = vec![("rabbit", 3), ("polar_bear", 2),
                             ("fox", 1)];
            }
            wg::BIOME_MOUNTAINS | wg::BIOME_WINDSWEPT_HILLS
            | wg::BIOME_JAGGED_PEAKS | wg::BIOME_STONY_PEAKS
            | wg::BIOME_SNOWY_SLOPES => {
                types.extend([("goat", 3), ("llama", 1)]);
            }
            wg::BIOME_SWAMP | wg::BIOME_MANGROVE_SWAMP => {
                types.extend([("frog", 3)]);
            }
            wg::BIOME_BEACH => {
                types = vec![("turtle", 3), ("chicken", 1)];
            }
            wg::BIOME_BADLANDS | wg::BIOME_WOODED_BADLANDS
            | wg::BIOME_BADLANDS_PLATEAU | wg::BIOME_ERODED_BADLANDS => {
                types.extend([("armadillo", 2)]);
            }
            _ => {}
        }
        return types;
    }
    if light == 0 && biome != wg::BIOME_MUSHROOM {
        let zombie_kind = if matches!(biome, wg::BIOME_DESERT
                                      | wg::BIOME_DESERT_HILLS) {
            "husk"
        } else {
            "zombie"
        };
        let skeleton_kind = if matches!(biome, wg::BIOME_SNOWY_PLAINS
                                        | wg::BIOME_SNOWY_TAIGA
                                        | wg::BIOME_SNOWY_SLOPES
                                        | wg::BIOME_GROVE
                                        | wg::BIOME_FROZEN_PEAKS
                                        | wg::BIOME_ICE_SPIKES) {
            "stray"
        } else {
            "skeleton"
        };
        let mut types = vec![(zombie_kind, 5), (skeleton_kind, 4),
                             ("spider", 4), ("creeper", 4),
                             ("enderman", 1), ("witch", 1),
                             ("phantom", 1)];
        if matches!(biome, wg::BIOME_SWAMP | wg::BIOME_MANGROVE_SWAMP) {
            types.extend([("slime", 3), ("bogged", 3)]);
        }
        if biome == wg::BIOME_PALE_GARDEN {
            types.push(("creaking", 2));
        }
        if biome == wg::BIOME_DEEP_DARK {
            // Wardens come from shriekers, not ambient spawning;
            // deep dark ambient table stays sparse (vanilla).
            types.retain(|(n, _)| *n == "enderman");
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
            // Water attempts also roll night drowned (hostile).
            Category::Water => matches!(cat, Some(Category::Water)
                                        | Some(Category::WaterAmbient))
                || *name == "drowned",
            _ => false,
        }
    }).collect();
    if filtered.is_empty() {
        return Vec::new();
    }
    if category == Category::Passive {
        // Vanilla spawnable ground is wider than grass: turtles
        // on sand, polar bears on snow/ice, goats on stone,
        // mooshrooms on mycelium, frogs on mud/dirt.
        let ground = world.block_name(x, spawn_y - 1, z, dim);
        if !matches!(&*ground, "minecraft:grass_block"
                     | "minecraft:dirt" | "minecraft:coarse_dirt"
                     | "minecraft:podzol" | "minecraft:mycelium"
                     | "minecraft:sand" | "minecraft:red_sand"
                     | "minecraft:snow" | "minecraft:snow_block"
                     | "minecraft:ice" | "minecraft:packed_ice"
                     | "minecraft:stone" | "minecraft:gravel"
                     | "minecraft:mud" | "minecraft:moss_block")
            || light < 9
        {
            return Vec::new();
        }
    }
    if category == Category::Hostile && dim == DIM_OVERWORLD
        && light > 0
    {
        return Vec::new();
    }
    // Solid spawn surface, never lava/magma/cactus underfoot.
    if category != Category::Water {
        let below = world.block_name(x, spawn_y - 1, z, dim);
        if matches!(&*below, "minecraft:lava" | "minecraft:flowing_lava"
                    | "minecraft:magma_block" | "minecraft:cactus"
                    | "minecraft:fire" | "minecraft:soul_fire"
                    | "minecraft:bedrock") {
            return Vec::new();
        }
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
    let pack = if matches!(name, "zombie" | "husk" | "drowned"
                           | "skeleton" | "stray" | "pig" | "cow"
                           | "sheep" | "chicken" | "piglin" | "hoglin"
                           | "zombified_piglin" | "cod" | "salmon"
                           | "wolf" | "horse" | "bee" | "tropical_fish"
                           | "glow_squid" | "dolphin" | "frog"
                           | "rabbit" | "llama" | "mooshroom")
        && rng.chance(0.5)
    {
        rng.randint(2, 4)
    } else {
        1
    };
    // Every pack member is validated on its own column (ground,
    // headroom, not in lava/water for land mobs) instead of being
    // scattered blindly around the pack centre.
    let mut out = Vec::new();
    for i in 0..pack {
        let (mx, mz) = if i == 0 {
            (x, z)
        } else {
            (x + rng.randint(-2, 2), z + rng.randint(-2, 2))
        };
        let my = if in_water {
            if matches!(&*world.block_name(mx, spawn_y, mz, dim),
                        "minecraft:water" | "minecraft:flowing_water")
            {
                spawn_y
            } else {
                continue;
            }
        } else {
            match find_ground(world, mx, mz, dim, Some(spawn_y)) {
                Some(gy) if (gy - spawn_y).abs() <= 4 => gy,
                _ => continue,
            }
        };
        if !in_water && matches!(
            &*world.block_name(mx, my, mz, dim),
            "minecraft:water" | "minecraft:flowing_water"
            | "minecraft:lava" | "minecraft:flowing_lava")
        {
            continue;
        }
        // Wide/tall mobs need their whole AABB clear, not just
        // the centre column (spider/hoglin/ghast suffocated in
        // walls); ghasts spawn in open air above the ground.
        let def = mob_def(name);
        let (w, h) = def.map(|d| (d.width, d.height))
            .unwrap_or((0.6, 1.8));
        let mut my = my;
        if name == "ghast" {
            my += rng.randint(6, 14);
        }
        let half = (w / 2.0).ceil() as i32;
        let mut clear = true;
        for dx in -half..=half {
            for dz in -half..=half {
                for dy in 0..(h.ceil() as i32) {
                    if world.is_solid(mx + dx, my + dy, mz + dz, dim) {
                        clear = false;
                    }
                }
            }
        }
        if !clear {
            continue;
        }
        out.push(spawn_mob_difficulty(
            next_id(), name, [mx as f64 + 0.5, my as f64,
                              mz as f64 + 0.5],
            dim, true, false, None, None, ctx.difficulty));
    }
    out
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
        // Horizon/vanilla cap scaling: cap * spawnable_chunks / 289.
        // Each player contributes a 17x17-chunk square; overlapping
        // squares are not de-duplicated (documented approximation,
        // single-player cap is exactly the base cap).
        let spawnable_chunks = 289 * players.iter()
            .filter(|q| q.spawned && !q.dead && q.dimension == dim)
            .count();
        let mut counts: HashMap<Category, usize> = HashMap::new();
        for e in entities.iter().chain(spawned.iter()) {
            // Vanilla caps count every mob in the category within
            // range, persistent/summoned included.
            if e.dead || e.dimension != dim {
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
                    >= mob_cap_scaled(Category::Water, spawnable_chunks)
                    && counts.get(&Category::WaterAmbient).copied()
                        .unwrap_or(0) >= mob_cap_scaled(
                            Category::WaterAmbient, spawnable_chunks)
            } else {
                counts.get(&category).copied().unwrap_or(0)
                    >= mob_cap_scaled(category, spawnable_chunks)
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
            spawned.extend(new.into_iter().filter(|m|
                ctx.difficulty > 0 || allowed_in_peaceful(&m.short)));
        }
    }
    spawned
}

/// Illager patrol spawn (vanilla: daytime, after the first
/// days, a captain with banner + 1-4 pillagers/vindicators
/// patrolling near a player/village). Server calls this on
/// its patrol cadence (e.g. every 12000 ticks with a chance
/// roll); `force` skips the cadence/chance gates for tests
/// and commands. Members carry `velors:patrol`, the captain
/// `velors:raid_leader` + banner helmet, and `home` is the
/// patrol anchor they return to.
pub fn patrol_spawn(players: &[PlayerView], world: &dyn BlockAccess,
                    ctx: &TickContext, rng: &mut Rng,
                    next_id: &mut dyn FnMut() -> i64,
                    force: bool) -> Vec<Mob> {
    let mut out = Vec::new();
    if ctx.difficulty == 0 || !ctx.do_mob_spawning {
        return out;
    }
    if !force && (!ctx.is_day() || !rng.chance(0.2)) {
        return out;
    }
    let Some(player) = players.iter().find(|p|
        p.spawned && !p.dead && p.dimension == DIM_OVERWORLD)
    else {
        return out;
    };
    let angle = rng.uniform(0.0, std::f64::consts::TAU);
    let dist = rng.uniform(32.0, 48.0);
    let cx = (player.position[0] + angle.cos() * dist).floor() as i32;
    let cz = (player.position[2] + angle.sin() * dist).floor() as i32;
    let Some(cy) = find_ground(world, cx, cz, DIM_OVERWORLD, None)
    else {
        return out;
    };
    let anchor = [player.position[0], player.position[1],
                  player.position[2]];
    let members = rng.randint(2, 5);
    for i in 0..members {
        let mx = cx + rng.randint(-2, 2);
        let mz = cz + rng.randint(-2, 2);
        let Some(my) = find_ground(world, mx, mz, DIM_OVERWORLD,
                                   Some(cy))
        else {
            continue;
        };
        let kind = if i == 0 || rng.chance(0.7) {
            "pillager"
        } else {
            "vindicator"
        };
        let mut m = spawn_mob_difficulty(
            next_id(), kind,
            [mx as f64 + 0.5, my as f64, mz as f64 + 0.5],
            DIM_OVERWORLD, true, false, None, Some(true),
            ctx.difficulty);
        m.home = anchor;
        m.tags.insert("velors:patrol".into());
        if i == 0 {
            m.tags.insert(RAID_LEADER_TAG.into());
            m.armor[0] = Some("minecraft:white_banner".into());
        }
        out.push(m);
    }
    out
}

/// Wandering trader + two trader llamas spawn (vanilla:
/// near a player, despawns after ~40 min — age gate in AI).
/// Server calls on its trader cadence; `force` for tests.
pub fn wandering_trader_spawn(players: &[PlayerView],
                              world: &dyn BlockAccess,
                              ctx: &TickContext, rng: &mut Rng,
                              next_id: &mut dyn FnMut() -> i64,
                              force: bool) -> Vec<Mob> {
    let mut out = Vec::new();
    if !ctx.do_mob_spawning || (!force && !rng.chance(0.025)) {
        return out;
    }
    let Some(player) = players.iter().find(|p|
        p.spawned && !p.dead && p.dimension == DIM_OVERWORLD)
    else {
        return out;
    };
    let angle = rng.uniform(0.0, std::f64::consts::TAU);
    let dist = rng.uniform(24.0, 48.0);
    let cx = (player.position[0] + angle.cos() * dist).floor() as i32;
    let cz = (player.position[2] + angle.sin() * dist).floor() as i32;
    let Some(cy) = find_ground(world, cx, cz, DIM_OVERWORLD, None)
    else {
        return out;
    };
    let mut trader = spawn_mob_difficulty(
        next_id(), "wandering_trader",
        [cx as f64 + 0.5, cy as f64, cz as f64 + 0.5],
        DIM_OVERWORLD, true, false, None, Some(true),
        ctx.difficulty);
    trader.home = player.position;
    let trader_id = trader.runtime_id;
    out.push(trader);
    for i in 0..2 {
        let mut llama = spawn_mob_difficulty(
            next_id(), "trader_llama",
            [cx as f64 + 1.5 + i as f64, cy as f64,
             cz as f64 + 0.5],
            DIM_OVERWORLD, true, false, None, Some(true),
            ctx.difficulty);
        llama.leashed_by = Some(trader_id);
        llama.tags.insert("velors:leashed".into());
        llama.home = player.position;
        out.push(llama);
    }
    out
}

/// Mob loot pickup (can_pick_up_loot zombies/skeletons +
/// allay seeking its held item kind). Server calls each tick
/// with the dimension's mobs + item entities; returns events
/// (RemoveItem, SpawnItem for swapped-out gear,
/// MobMetadataDirty — server also resends equipment packets
/// on that). Picked-up gear always drops on death.
pub fn mob_loot_pickup(mobs: &mut [Mob], items: &mut [ItemEntity],
                       ctx: &TickContext) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    for item in items.iter_mut() {
        if item.dead || item.pickup_delay > 0 {
            continue;
        }
        let name = item.stack.name.clone();
        for m in mobs.iter_mut() {
            if m.dead || m.dimension != item.dimension
                || dist(m.position, item.position) > 1.6
            {
                continue;
            }
            // Allay collects more of what it holds for its owner.
            if m.short == "allay"
                && m.held_item.as_deref() == Some(name.as_str())
            {
                item.dead = true;
                events.push(EntityEvent::RemoveItem {
                    id: item.runtime_id });
                events.push(EntityEvent::Particle {
                    name: "minecraft:villager_happy".into(),
                    position: m.position, dimension: m.dimension,
                });
                break;
            }
            if !m.can_pick_up_loot {
                continue;
            }
            let armor_slot = if name.ends_with("_helmet") {
                Some(0)
            } else if name.ends_with("_chestplate") {
                Some(1)
            } else if name.ends_with("_leggings") {
                Some(2)
            } else if name.ends_with("_boots") {
                Some(3)
            } else {
                None
            };
            if let Some(slot) = armor_slot {
                let new_points = armor_points_of(&name);
                let old_points = m.armor[slot].as_deref()
                    .map(armor_points_of).unwrap_or(0);
                if new_points > old_points {
                    if let Some(old) = m.armor[slot].take() {
                        if m.tags.contains("velors:picked_up_loot") {
                            events.push(EntityEvent::SpawnItem {
                                name: old, count: 1,
                                position: m.position,
                                velocity: [0.0, 0.2, 0.0],
                                pickup_delay: 40,
                                dimension: m.dimension,
                            });
                        }
                    }
                    m.armor[slot] = Some(name.clone());
                    m.tags.insert("velors:picked_up_loot".into());
                    item.dead = true;
                    events.push(EntityEvent::RemoveItem {
                        id: item.runtime_id });
                    events.push(EntityEvent::MobMetadataDirty {
                        id: m.runtime_id });
                    break;
                }
                continue;
            }
            if weapon_damage(&name).is_some() {
                let new_dmg = weapon_damage(&name).unwrap_or(0.0);
                let old_dmg = m.held_item.as_deref()
                    .and_then(weapon_damage).unwrap_or(0.0);
                if new_dmg > old_dmg {
                    if let Some(old) = m.held_item.take() {
                        if m.tags.contains("velors:picked_up_loot") {
                            events.push(EntityEvent::SpawnItem {
                                name: old, count: 1,
                                position: m.position,
                                velocity: [0.0, 0.2, 0.0],
                                pickup_delay: 40,
                                dimension: m.dimension,
                            });
                        }
                    }
                    m.held_item = Some(name.clone());
                    m.tags.insert("velors:picked_up_loot".into());
                    item.dead = true;
                    events.push(EntityEvent::RemoveItem {
                        id: item.runtime_id });
                    events.push(EntityEvent::MobMetadataDirty {
                        id: m.runtime_id });
                    break;
                }
            }
        }
    }
    let _ = ctx;
    events
}

// ---------------------------------------------------------------------------
// Villager professions / trading / gossip, raids, goal priorities and
// spawn-cap scaling.
//
// Adapted from Horizon (horizon-rust/horizon, HEAD 9fdce81,
// LGPL-3.0-or-later; velors is LGPL-3.0-or-later too, see NOTICE.md):
//   * profession table + work sounds + farmer requested items:
//     crates/horizon-client/src/mobs/villager_professions.rs
//     (`ResolvedProfessions::vanilla`, `vanilla_definition`)
//   * daily activity schedule: mobs/villager.rs `activity_at`
//   * gossip types/weights/caps/decay: src/gossip.rs `GossipType`
//   * raid waves/omen/bonus wave/enchant odds: src/raid.rs
//     (`RaiderType::spawns`, `num_groups`, `wave_count`,
//     `compose_wave`, `absorb_omen`, `enchant_odds`)
//   * goal flags + priority arbitration model: mobs/goals.rs
//     (`GoalSelector`, MOVE/LOOK/JUMP/TARGET)
//   * spawn categories/caps/128-block range:
//     game/mobs/natural_spawning.rs
// Horizon targets Java 26.3 and loads its trade offers from the
// player's game files (they are not in its repo), so the trade
// tables below are velors' own Bedrock 1.21.50-flavoured subset:
// representative vanilla emerald-economy offers per profession and
// level, without the randomised enchanted-book/armor variants.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfessionDef {
    pub id: &'static str,
    /// Bedrock actor-data VARIANT value for this profession
    /// (0 none, 1 farmer, ..., 14 nitwit).
    pub bedrock_variant: i32,
    /// Job-site block that grants the profession (None: none/nitwit).
    pub workstation: Option<&'static str>,
}

/// The 15 vanilla professions, in Horizon's table order.
pub const PROFESSIONS: &[ProfessionDef] = &[
    ProfessionDef { id: "none", bedrock_variant: 0, workstation: None },
    ProfessionDef { id: "armorer", bedrock_variant: 8,
                    workstation: Some("minecraft:blast_furnace") },
    ProfessionDef { id: "butcher", bedrock_variant: 11,
                    workstation: Some("minecraft:smoker") },
    ProfessionDef { id: "cartographer", bedrock_variant: 6,
                    workstation: Some("minecraft:cartography_table") },
    ProfessionDef { id: "cleric", bedrock_variant: 7,
                    workstation: Some("minecraft:brewing_stand") },
    ProfessionDef { id: "farmer", bedrock_variant: 1,
                    workstation: Some("minecraft:composter") },
    ProfessionDef { id: "fisherman", bedrock_variant: 2,
                    workstation: Some("minecraft:barrel") },
    ProfessionDef { id: "fletcher", bedrock_variant: 4,
                    workstation: Some("minecraft:fletching_table") },
    ProfessionDef { id: "leatherworker", bedrock_variant: 12,
                    workstation: Some("minecraft:cauldron") },
    ProfessionDef { id: "librarian", bedrock_variant: 5,
                    workstation: Some("minecraft:lectern") },
    ProfessionDef { id: "mason", bedrock_variant: 13,
                    workstation: Some("minecraft:stonecutter") },
    ProfessionDef { id: "nitwit", bedrock_variant: 14, workstation: None },
    ProfessionDef { id: "shepherd", bedrock_variant: 3,
                    workstation: Some("minecraft:loom") },
    ProfessionDef { id: "toolsmith", bedrock_variant: 10,
                    workstation: Some("minecraft:smithing_table") },
    ProfessionDef { id: "weaponsmith", bedrock_variant: 9,
                    workstation: Some("minecraft:grindstone") },
];

pub fn profession_def(id: &str) -> Option<&'static ProfessionDef> {
    let short = id.rsplit(':').next().unwrap_or(id);
    PROFESSIONS.iter().find(|p| p.id == short)
}

/// Profession granted by claiming this job-site block, if any.
pub fn profession_for_workstation(block: &str)
    -> Option<&'static ProfessionDef>
{
    PROFESSIONS.iter().find(|p| p.workstation == Some(block))
}

/// Work sound while at the job site (Horizon `work_sound`); Bedrock
/// uses the same `mob.villager.*` family as `mob_sound_base`.
pub fn profession_work_sound(id: &str) -> Option<&'static str> {
    match id {
        "armorer" => Some("mob.villager.work_armorer"),
        "butcher" => Some("mob.villager.work_butcher"),
        "cartographer" => Some("mob.villager.work_cartographer"),
        "cleric" => Some("mob.villager.work_cleric"),
        "farmer" => Some("mob.villager.work_farmer"),
        "fisherman" => Some("mob.villager.work_fisherman"),
        "fletcher" => Some("mob.villager.work_fletcher"),
        "leatherworker" => Some("mob.villager.work_leatherworker"),
        "librarian" => Some("mob.villager.work_librarian"),
        "mason" => Some("mob.villager.work_mason"),
        "shepherd" => Some("mob.villager.work_shepherd"),
        "toolsmith" => Some("mob.villager.work_toolsmith"),
        "weaponsmith" => Some("mob.villager.work_weaponsmith"),
        _ => None,
    }
}

/// Items a villager of this profession picks up / asks neighbours
/// for (Horizon `requestedItems`; only the farmer has any vanilla).
pub fn profession_requested_items(id: &str) -> &'static [&'static str] {
    if id == "farmer" {
        &["minecraft:wheat", "minecraft:wheat_seeds",
          "minecraft:beetroot_seeds", "minecraft:bone_meal"]
    } else {
        &[]
    }
}

/// Villager level (1 novice .. 5 master) for accumulated trade XP
/// (vanilla thresholds 0/10/70/150/250).
pub fn villager_level_for_xp(xp: i32) -> u8 {
    match xp {
        i32::MIN..=9 => 1,
        10..=69 => 2,
        70..=149 => 3,
        150..=249 => 4,
        _ => 5,
    }
}

/// One trade offer. `buy` is what the player pays (usually
/// emeralds or a bulk good), `sell` what the villager gives.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeOffer {
    pub level: u8,
    pub buy: &'static str,
    pub buy_count: i32,
    /// Second buy item (vanilla: enchanted book = emeralds +
    /// book, explorer maps = emeralds + compass, …).
    pub buy_b: Option<&'static str>,
    pub buy_b_count: i32,
    pub sell: &'static str,
    pub sell_count: i32,
    /// Rolled enchantment for enchanted book/armour/tool
    /// offers (name, level), stable per villager.
    pub enchant: Option<(&'static str, i32)>,
    pub uses: i32,
    pub max_uses: i32,
    pub villager_xp: i32,
    /// Demand/reputation price sensitivity (vanilla 0.05 for most
    /// emerald buys, 0.2 for bulk-good buys).
    pub price_multiplier: f64,
    pub demand: i32,
}
impl TradeOffer {
    pub fn is_out_of_stock(&self) -> bool {
        self.uses >= self.max_uses
    }
    /// Price in `buy` items after demand and the player's
    /// reputation (gossip) with this villager: positive reputation
    /// discounts, negative surcharges, never below 1. Simplified
    /// from vanilla's demand + reputation formula.
    pub fn price(&self, reputation: i32) -> i32 {
        self.price_with_hero(reputation, 0)
    }
    /// Bedrock price: demand surcharge
    /// floor(base * max(0,demand) * multiplier), reputation
    /// discount floor(max(0,reputation) * multiplier) —
    /// Bedrock reputation ONLY lowers prices (negative gossip
    /// does not surcharge, unlike Java) — plus Hero of the
    /// Village discount 30% + 6.25% per extra level, clamped
    /// to 1..=64.
    pub fn price_with_hero(&self, reputation: i32,
                           hero_level: i32) -> i32 {
        let demand_adj = (self.buy_count as f64
            * self.demand.max(0) as f64
            * self.price_multiplier).floor() as i32;
        let rep_adj = (reputation.max(0) as f64
            * self.price_multiplier).floor() as i32;
        let hero_adj = if hero_level > 0 {
            (self.buy_count as f64
                * (0.30 + 0.0625 * (hero_level - 1) as f64))
                .floor() as i32
        } else {
            0
        };
        (self.buy_count + demand_adj - rep_adj - hero_adj)
            .clamp(1, 64)
    }
}

/// (level, buy, buy_count, sell, sell_count, max_uses, villager_xp)
type TradeDef = (u8, &'static str, i32, &'static str, i32, i32, i32);
const E: &str = "minecraft:emerald";

/// Representative Bedrock trade table for a profession (two offers
/// per level; vanilla picks a randomised subset and adds enchanted
/// variants — see section header). Empty for none/nitwit.
pub fn trade_table(profession: &str) -> &'static [TradeDef] {
    match profession {
        "farmer" => &[
            (1, "minecraft:wheat", 20, E, 1, 16, 2),
            (1, E, 1, "minecraft:bread", 6, 16, 1),
            (2, "minecraft:potato", 26, E, 1, 16, 5),
            (2, E, 1, "minecraft:pumpkin_pie", 4, 12, 5),
            (3, "minecraft:carrot", 22, E, 1, 16, 10),
            (3, E, 3, "minecraft:cookie", 18, 12, 10),
            (4, "minecraft:beetroot", 15, E, 1, 16, 15),
            (4, E, 1, "minecraft:cake", 1, 12, 15),
            (5, "minecraft:melon", 4, E, 1, 12, 30),
            (5, E, 3, "minecraft:golden_carrot", 3, 12, 30),
        ],
        "fisherman" => &[
            (1, "minecraft:string", 20, E, 1, 16, 2),
            (1, E, 1, "minecraft:cod", 6, 16, 1),
            (2, "minecraft:cod", 15, E, 1, 16, 5),
            (2, E, 1, "minecraft:cooked_cod", 6, 16, 5),
            (3, "minecraft:salmon", 13, E, 1, 16, 10),
            (3, E, 1, "minecraft:cooked_salmon", 6, 16, 10),
            (4, "minecraft:tropical_fish", 6, E, 1, 12, 15),
            (4, E, 8, "minecraft:campfire", 1, 12, 15),
            (5, "minecraft:pufferfish", 4, E, 1, 12, 30),
            (5, E, 3, "minecraft:fishing_rod", 1, 3, 30),
        ],
        "shepherd" => &[
            (1, "minecraft:white_wool", 18, E, 1, 16, 2),
            (1, E, 2, "minecraft:shears", 1, 12, 1),
            (2, "minecraft:brown_dye", 12, E, 1, 16, 5),
            (2, E, 1, "minecraft:white_wool", 1, 16, 5),
            (3, "minecraft:black_dye", 12, E, 1, 16, 10),
            (3, E, 1, "minecraft:white_carpet", 4, 16, 10),
            (4, "minecraft:blue_dye", 12, E, 1, 16, 15),
            (4, E, 2, "minecraft:white_bed", 1, 12, 15),
            (5, "minecraft:pink_dye", 12, E, 1, 16, 30),
            (5, E, 4, "minecraft:painting", 1, 3, 30),
        ],
        "fletcher" => &[
            (1, "minecraft:stick", 32, E, 1, 16, 2),
            (1, E, 1, "minecraft:arrow", 16, 16, 1),
            (2, "minecraft:flint", 26, E, 1, 16, 5),
            (2, E, 2, "minecraft:bow", 1, 12, 5),
            (3, "minecraft:string", 14, E, 1, 16, 10),
            (3, E, 3, "minecraft:crossbow", 1, 3, 10),
            (4, "minecraft:feather", 24, E, 1, 16, 15),
            (4, E, 2, "minecraft:tipped_arrow", 5, 12, 15),
            (5, "minecraft:gravel", 10, E, 1, 16, 30),
            (5, E, 8, "minecraft:bow", 1, 3, 30),
        ],
        "librarian" => &[
            (1, "minecraft:paper", 24, E, 1, 16, 2),
            (1, E, 9, "minecraft:bookshelf", 1, 12, 1),
            (2, "minecraft:book", 4, E, 1, 16, 5),
            (2, E, 1, "minecraft:lantern", 1, 12, 5),
            (3, "minecraft:ink_sac", 5, E, 1, 16, 10),
            (3, E, 1, "minecraft:glass", 4, 16, 10),
            (4, "minecraft:writable_book", 2, E, 1, 12, 15),
            (4, E, 5, "minecraft:clock", 1, 12, 15),
            (5, E, 20, "minecraft:name_tag", 1, 12, 30),
            (5, E, 12, "minecraft:enchanted_book", 1, 3, 30),
        ],
        "cartographer" => &[
            (1, "minecraft:paper", 24, E, 1, 16, 2),
            (1, E, 7, "minecraft:map", 1, 12, 1),
            (2, "minecraft:glass_pane", 11, E, 1, 16, 5),
            (2, E, 13, "minecraft:ocean_explorer_map", 1, 12, 5),
            (3, "minecraft:compass", 1, E, 1, 12, 10),
            (3, E, 14, "minecraft:woodland_explorer_map", 1, 12, 10),
            (4, E, 3, "minecraft:item_frame", 1, 12, 15),
            (4, E, 7, "minecraft:banner_pattern", 1, 12, 15),
            (5, E, 8, "minecraft:globe_banner_pattern", 1, 12, 30),
            (5, E, 4, "minecraft:compass", 1, 12, 30),
        ],
        "cleric" => &[
            (1, "minecraft:rotten_flesh", 32, E, 1, 16, 2),
            (1, E, 1, "minecraft:redstone", 2, 16, 1),
            (2, "minecraft:gold_ingot", 3, E, 1, 16, 5),
            (2, E, 1, "minecraft:lapis_lazuli", 1, 16, 5),
            (3, "minecraft:rabbit_foot", 2, E, 1, 12, 10),
            (3, E, 4, "minecraft:glowstone", 1, 12, 10),
            (4, "minecraft:scute", 4, E, 1, 12, 15),
            (4, E, 5, "minecraft:ender_pearl", 1, 12, 15),
            (5, "minecraft:glass_bottle", 9, E, 1, 16, 30),
            (5, E, 3, "minecraft:experience_bottle", 1, 12, 30),
        ],
        "armorer" => &[
            (1, "minecraft:coal", 15, E, 1, 16, 2),
            (1, E, 5, "minecraft:iron_leggings", 1, 12, 1),
            (2, "minecraft:iron_ingot", 4, E, 1, 16, 5),
            (2, E, 4, "minecraft:chainmail_boots", 1, 12, 5),
            (3, "minecraft:lava_bucket", 1, E, 1, 12, 10),
            (3, E, 7, "minecraft:shield", 1, 12, 10),
            (4, "minecraft:diamond", 1, E, 1, 12, 15),
            (4, E, 13, "minecraft:diamond_leggings", 1, 3, 15),
            (5, E, 19, "minecraft:diamond_chestplate", 1, 3, 30),
            (5, E, 8, "minecraft:bell", 1, 12, 30),
        ],
        "weaponsmith" => &[
            (1, "minecraft:coal", 15, E, 1, 16, 2),
            (1, E, 3, "minecraft:iron_axe", 1, 12, 1),
            (2, "minecraft:iron_ingot", 4, E, 1, 16, 5),
            (2, E, 7, "minecraft:iron_sword", 1, 12, 5),
            (3, "minecraft:flint", 24, E, 1, 16, 10),
            (3, E, 24, "minecraft:diamond_axe", 1, 3, 10),
            (4, "minecraft:diamond", 1, E, 1, 12, 15),
            (4, E, 13, "minecraft:diamond_sword", 1, 3, 15),
            (5, E, 8, "minecraft:bell", 1, 12, 30),
            (5, E, 3, "minecraft:iron_sword", 1, 3, 30),
        ],
        "toolsmith" => &[
            (1, "minecraft:coal", 15, E, 1, 16, 2),
            (1, E, 1, "minecraft:stone_axe", 1, 16, 1),
            (2, "minecraft:iron_ingot", 4, E, 1, 16, 5),
            (2, E, 1, "minecraft:bell", 1, 12, 5),
            (3, "minecraft:flint", 30, E, 1, 16, 10),
            (3, E, 8, "minecraft:diamond_hoe", 1, 3, 10),
            (4, "minecraft:diamond", 1, E, 1, 12, 15),
            (4, E, 13, "minecraft:diamond_axe", 1, 3, 15),
            (5, E, 12, "minecraft:diamond_pickaxe", 1, 3, 30),
            (5, E, 10, "minecraft:diamond_shovel", 1, 3, 30),
        ],
        "butcher" => &[
            (1, "minecraft:chicken", 14, E, 1, 16, 2),
            (1, E, 1, "minecraft:cooked_chicken", 8, 16, 1),
            (2, "minecraft:rabbit", 4, E, 1, 16, 5),
            (2, E, 1, "minecraft:cooked_porkchop", 5, 16, 5),
            (3, "minecraft:porkchop", 7, E, 1, 16, 10),
            (3, E, 1, "minecraft:cooked_beef", 5, 16, 10),
            (4, "minecraft:beef", 10, E, 1, 16, 15),
            (4, E, 6, "minecraft:dried_kelp_block", 1, 12, 15),
            (5, "minecraft:mutton", 7, E, 1, 16, 30),
            (5, E, 1, "minecraft:cooked_mutton", 5, 16, 30),
        ],
        "leatherworker" => &[
            (1, "minecraft:leather", 6, E, 1, 16, 2),
            (1, E, 3, "minecraft:leather_leggings", 1, 12, 1),
            (2, "minecraft:flint", 26, E, 1, 16, 5),
            (2, E, 7, "minecraft:leather_chestplate", 1, 12, 5),
            (3, "minecraft:rabbit_hide", 9, E, 1, 16, 10),
            (3, E, 4, "minecraft:leather_helmet", 1, 12, 10),
            (4, "minecraft:scute", 4, E, 1, 12, 15),
            (4, E, 6, "minecraft:leather_horse_armor", 1, 12, 15),
            (5, E, 8, "minecraft:saddle", 1, 12, 30),
            (5, E, 5, "minecraft:leather_boots", 1, 3, 30),
        ],
        "mason" => &[
            (1, "minecraft:clay_ball", 10, E, 1, 16, 2),
            (1, E, 1, "minecraft:brick", 10, 16, 1),
            (2, "minecraft:stone", 20, E, 1, 16, 5),
            (2, E, 1, "minecraft:chiseled_stone_bricks", 4, 16, 5),
            (3, "minecraft:granite", 16, E, 1, 16, 10),
            (3, E, 1, "minecraft:polished_granite", 4, 16, 10),
            (4, "minecraft:quartz", 12, E, 1, 16, 15),
            (4, E, 1, "minecraft:quartz_block", 1, 16, 15),
            (5, E, 1, "minecraft:glazed_terracotta", 1, 16, 30),
            (5, E, 1, "minecraft:terracotta", 1, 16, 30),
        ],
        // Wandering trader: emerald buys only, one use each for
        // the rare stock (vanilla trader economy).
        "wandering_trader" => &[
            (1, E, 1, "minecraft:fern", 1, 8, 1),
            (1, E, 1, "minecraft:dandelion", 1, 8, 1),
            (1, E, 3, "minecraft:glowstone", 1, 8, 1),
            (1, E, 5, "minecraft:packed_ice", 1, 8, 1),
            (1, E, 1, "minecraft:kelp", 1, 8, 1),
            (1, E, 5, "minecraft:nautilus_shell", 1, 8, 1),
            (1, E, 1, "minecraft:birch_sapling", 1, 8, 1),
            (1, E, 6, "minecraft:blue_ice", 1, 8, 1),
            // 1.21.50 pale-garden stock (W05).
            (1, E, 5, "minecraft:pale_oak_sapling", 1, 8, 1),
            (1, E, 1, "minecraft:closed_eyeblossom", 1, 8, 1),
            (1, E, 1, "minecraft:open_eyeblossom", 1, 8, 1),
            (1, E, 1, "minecraft:pale_moss_block", 1, 8, 1),
            (1, E, 1, "minecraft:pale_hanging_moss", 1, 8, 1),
        ],
        _ => &[],
    }
}

/// Gossip kinds (Horizon `GossipType`, vanilla values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GossipType {
    MajorNegative,
    MinorNegative,
    MinorPositive,
    MajorPositive,
    Trading,
}
impl GossipType {
    pub const ALL: [Self; 5] = [
        Self::MajorNegative, Self::MinorNegative, Self::MinorPositive,
        Self::MajorPositive, Self::Trading,
    ];
    pub fn weight(self) -> i32 {
        match self {
            Self::MajorNegative => -5,
            Self::MinorNegative => -1,
            Self::MinorPositive => 1,
            Self::MajorPositive => 5,
            Self::Trading => 1,
        }
    }
    pub fn max(self) -> i32 {
        match self {
            Self::MajorNegative => 100,
            Self::MinorNegative => 200,
            Self::MinorPositive | Self::Trading => 25,
            Self::MajorPositive => 20,
        }
    }
    pub fn decay_per_day(self) -> i32 {
        match self {
            Self::MajorNegative => 10,
            Self::MinorNegative => 20,
            Self::MinorPositive => 1,
            Self::MajorPositive => 0,
            Self::Trading => 2,
        }
    }
}

/// Per-villager state (profession, trades, gossip). Stored on
/// [`Mob::villager`]; `None` for non-villagers.
#[derive(Clone, Debug)]
pub struct VillagerState {
    pub profession: &'static str,
    pub level: u8,
    pub xp: i32,
    pub offers: Vec<TradeOffer>,
    /// Once traded with, the profession can never change (vanilla).
    pub locked: bool,
    pub workstation: Option<[i32; 3]>,
    /// Claimed bed POI (exclusive) and bell/meeting point
    /// (shared village POI).
    pub bed: Option<[i32; 3]>,
    pub bell: Option<[i32; 3]>,
    pub sleeping: bool,
    /// Seeds carried for planting (farmer).
    pub seeds: i32,
    /// Deterministic per-villager trade randomisation seed
    /// (enchanted book/armour variants stay stable across
    /// restocks instead of rerolling).
    pub trade_seed: u64,
    /// 072-villager-skins: biome clothing (MARK_VARIANT) and
    /// base face roll (SKIN_ID), stable per villager.
    pub biome: crate::packets::VillagerBiome,
    pub skin_id: i32,
    pub breed_cooldown_until: u64,
    pub trading_with: Option<i64>,
    pub restocks_today: u8,
    pub last_restock_day: i64,
    /// Food points in inventory (breed/golem willingness input).
    pub food_level: i32,
    /// player runtime id -> gossip values by `GossipType::ALL` index.
    pub gossips: HashMap<i64, [i32; 5]>,
    pub last_gossip_decay_day: i64,
}
impl Default for VillagerState {
    fn default() -> Self {
        VillagerState {
            profession: "none", level: 1, xp: 0, offers: Vec::new(),
            locked: false, workstation: None, bed: None, bell: None,
            sleeping: false, seeds: 0, trade_seed: 0,
            biome: crate::packets::VillagerBiome::Plains,
            skin_id: 0,
            breed_cooldown_until: 0, trading_with: None,
            restocks_today: 0, last_restock_day: -1, food_level: 0,
            gossips: HashMap::new(), last_gossip_decay_day: -1,
        }
    }
}
impl VillagerState {
    pub fn new(profession: &'static str) -> Self {
        let mut s = VillagerState { profession, ..Default::default() };
        s.refresh_offers();
        s
    }
    /// (Re)build offers for all unlocked levels, preserving use
    /// counts of offers that already existed.
    pub fn refresh_offers(&mut self) {
        let old = std::mem::take(&mut self.offers);
        let seed = self.trade_seed;
        self.offers = trade_table(self.profession).iter()
            .filter(|d| d.0 <= self.level)
            .map(|d| {
                let prev = old.iter()
                    .find(|o| o.level == d.0 && o.buy == d.1
                              && o.sell == d.3);
                let uses = prev.map(|o| o.uses).unwrap_or(0);
                let demand = prev.map(|o| o.demand).unwrap_or(0);
                // Second buy item + rolled enchantment, stable
                // per villager via trade_seed (vanilla randomised
                // enchanted book/armour offers).
                let (buy_b, buy_b_count) = match d.3 {
                    "minecraft:enchanted_book" =>
                        (Some("minecraft:book"), 1),
                    "minecraft:ocean_explorer_map"
                    | "minecraft:woodland_explorer_map" =>
                        (Some("minecraft:compass"), 1),
                    _ => (None, 0),
                };
                let enchant = prev.and_then(|o| o.enchant).or_else(|| {
                    const ENCHANTS: &[(&str, i32)] = &[
                        ("mending", 1), ("unbreaking", 3),
                        ("efficiency", 5), ("sharpness", 5),
                        ("protection", 4), ("fortune", 3),
                        ("silk_touch", 1), ("looting", 3),
                        ("power", 5), ("infinity", 1),
                    ];
                    let h = seed ^ (d.0 as u64).wrapping_mul(
                        0x9E37_79B9_7F4A_7C15)
                        ^ (d.3.len() as u64);
                    match d.3 {
                        "minecraft:enchanted_book" =>
                            Some(ENCHANTS[(h as usize)
                                          % ENCHANTS.len()]),
                        s if s.contains("diamond_")
                            || s == "minecraft:bow"
                            || s == "minecraft:crossbow"
                            || s == "minecraft:fishing_rod" =>
                            Some(ENCHANTS[(h as usize)
                                          % ENCHANTS.len()]),
                        _ => None,
                    }
                });
                TradeOffer {
                    level: d.0, buy: d.1, buy_count: d.2,
                    buy_b, buy_b_count, sell: d.3,
                    sell_count: d.4, enchant, uses, max_uses: d.5,
                    villager_xp: d.6,
                    price_multiplier: if d.1 == E { 0.05 } else { 0.2 },
                    demand,
                }
            }).collect();
    }
    /// Assign a profession from a claimed job site. Refused for
    /// nitwits and once locked by trading (vanilla); a fresh
    /// profession forgets the old offers.
    pub fn set_profession(&mut self, profession: &'static str,
                          workstation: Option<[i32; 3]>) -> bool {
        if self.locked || self.profession == "nitwit"
            || profession_def(profession).is_none()
        {
            return false;
        }
        if self.profession != profession {
            self.profession = profession;
            self.xp = 0;
            self.level = 1;
            self.offers.clear();
            self.refresh_offers();
        }
        self.workstation = workstation;
        true
    }
    pub fn add_gossip(&mut self, player: i64, kind: GossipType,
                      amount: i32) {
        let entry = self.gossips.entry(player).or_insert([0; 5]);
        let i = kind as usize;
        entry[i] = (entry[i] + amount).clamp(0, kind.max());
    }
    /// Weighted reputation of a player with this villager.
    pub fn reputation(&self, player: i64) -> i32 {
        match self.gossips.get(&player) {
            None => 0,
            Some(values) => GossipType::ALL.iter()
                .map(|k| values[*k as usize] * k.weight()).sum(),
        }
    }
    /// Daily gossip decay (values below the discard threshold of
    /// 2 are forgotten, vanilla `GossipContainer`).
    pub fn decay_gossips(&mut self) {
        for values in self.gossips.values_mut() {
            for kind in GossipType::ALL {
                let i = kind as usize;
                values[i] -= kind.decay_per_day();
                if values[i] < 2 {
                    values[i] = 0;
                }
            }
        }
        self.gossips.retain(|_, v| v.iter().any(|x| *x != 0));
    }
    /// Restock at the job site: at most twice per day
    /// (vanilla). Bedrock also requires a linked bed (not
    /// sleep); wandering traders are exempt. Demand update is
    /// vanilla `demand += 2*uses - maxUses` per offer (was
    /// +1, which made prices climb far too slowly and never
    /// fall after a quiet day). Returns true on a restock.
    pub fn restock(&mut self, day: i64) -> bool {
        if day != self.last_restock_day {
            self.last_restock_day = day;
            self.restocks_today = 0;
        }
        if self.restocks_today >= 2
            || !self.offers.iter().any(|o| o.uses > 0)
            || (self.profession != "wandering_trader"
                && self.bed.is_none())
        {
            return false;
        }
        for offer in &mut self.offers {
            offer.demand = (offer.demand + 2 * offer.uses
                            - offer.max_uses)
                .clamp(-offer.max_uses, offer.max_uses * 2);
            offer.uses = 0;
        }
        self.restocks_today += 1;
        true
    }
}

/// Result of one completed trade, for the server to apply to the
/// player's inventory.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeOutcome {
    pub buy: &'static str,
    pub paid: i32,
    pub buy_b: Option<&'static str>,
    pub paid_b: i32,
    pub sell: &'static str,
    pub sell_count: i32,
    pub enchant: Option<(&'static str, i32)>,
    pub leveled_up: bool,
}

/// Packet-ready trade data for the server's Bedrock
/// UpdateTrade packet (protocol 766): everything the trade UI
/// needs, prices already adjusted for demand + reputation.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeUiOffer {
    pub index: usize,
    pub buy: &'static str,
    pub buy_count: i32,
    pub buy_b: Option<&'static str>,
    pub buy_b_count: i32,
    pub sell: &'static str,
    pub sell_count: i32,
    pub enchant: Option<(&'static str, i32)>,
    pub uses: i32,
    pub max_uses: i32,
    pub out_of_stock: bool,
    pub villager_xp: i32,
    pub price_multiplier: f64,
    pub demand: i32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TradeUiData {
    pub villager_id: i64,
    pub profession: &'static str,
    pub level: u8,
    pub xp: i32,
    pub reputation: i32,
    pub offers: Vec<TradeUiOffer>,
}

/// Trade UI data for `player` interacting with villager `e`,
/// or None when it cannot trade (baby/nitwit/unemployed/not a
/// villager). Wandering traders always can.
pub fn trade_ui_data(e: &Mob, player: i64) -> Option<TradeUiData> {
    if e.dead || e.baby {
        return None;
    }
    let state = e.villager.as_ref()?;
    if state.profession == "nitwit" || state.profession == "none" {
        return None;
    }
    let reputation = state.reputation(player);
    Some(TradeUiData {
        villager_id: e.runtime_id,
        profession: state.profession,
        level: state.level,
        xp: state.xp,
        reputation,
        offers: state.offers.iter().enumerate().map(|(index, o)| {
            TradeUiOffer {
                index,
                buy: o.buy,
                buy_count: o.price(reputation),
                buy_b: o.buy_b,
                buy_b_count: o.buy_b_count,
                sell: o.sell,
                sell_count: o.sell_count,
                enchant: o.enchant,
                uses: o.uses,
                max_uses: o.max_uses,
                out_of_stock: o.is_out_of_stock(),
                villager_xp: o.villager_xp,
                price_multiplier: o.price_multiplier,
                demand: o.demand,
            }
        }).collect(),
    })
}

pub fn villager_can_trade(e: &Mob) -> bool {
    trade_ui_data(e, 0).is_some()
}

/// Execute offer `index` for `player` (inventory checks/charges
/// are the server's job; this updates uses, XP, level, gossip and
/// the profession lock). None when out of stock / no such offer.
pub fn execute_trade(state: &mut VillagerState, index: usize,
                     player: i64) -> Option<TradeOutcome> {
    let reputation = state.reputation(player);
    let offer = state.offers.get_mut(index)?;
    if offer.is_out_of_stock() {
        return None;
    }
    let paid = offer.price(reputation);
    offer.uses += 1;
    let (buy, buy_b, paid_b, sell, sell_count, enchant, xp) = (
        offer.buy, offer.buy_b, offer.buy_b_count, offer.sell,
        offer.sell_count, offer.enchant, offer.villager_xp);
    state.locked = true;
    state.xp += xp;
    // Horizon: REPUTATION_CHANGE_PER_TRADE = 2.
    state.add_gossip(player, GossipType::Trading, 2);
    let new_level = villager_level_for_xp(state.xp);
    let leveled_up = new_level > state.level;
    if leveled_up {
        state.level = new_level;
        state.refresh_offers();
    }
    Some(TradeOutcome {
        buy, paid, buy_b, paid_b, sell, sell_count, enchant,
        leveled_up,
    })
}

/// Villager daily activity (Horizon `activity_at`, vanilla
/// schedule; times are time-of-day ticks 0..24000).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VillagerActivity {
    Idle,
    Work,
    Play,
    Meet,
    Rest,
}
pub fn villager_activity(baby: bool, time_of_day: i32)
    -> VillagerActivity
{
    let t = time_of_day.rem_euclid(24000);
    if baby {
        match t {
            10..3000 | 6000..10000 => VillagerActivity::Idle,
            3000..6000 | 10000..12000 => VillagerActivity::Play,
            _ => VillagerActivity::Rest,
        }
    } else {
        match t {
            10..2000 | 11000..12000 => VillagerActivity::Idle,
            2000..9000 => VillagerActivity::Work,
            9000..11000 => VillagerActivity::Meet,
            _ => VillagerActivity::Rest,
        }
    }
}

// ---------------------------------------------------------------------------
// Raids (adapted from Horizon src/raid.rs; Bedrock raider ids)
// ---------------------------------------------------------------------------

pub const RAID_MAX_OMEN_LEVEL: i32 = 5;
pub const RAID_PRE_TICKS: i64 = 300;
pub const RAID_TIMEOUT_TICKS: i64 = 48_000;
pub const RAID_CELEBRATION_TICKS: i64 = 600;
pub const RAID_HERO_DURATION: i32 = 48_000;
/// Raiders further than this from the centre leave the raid.
pub const RAID_REMOVAL_RADIUS: f64 = 112.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaiderType {
    Vindicator,
    Evoker,
    Pillager,
    Witch,
    Ravager,
}
impl RaiderType {
    pub const ALL: [Self; 5] = [
        Self::Vindicator, Self::Evoker, Self::Pillager, Self::Witch,
        Self::Ravager,
    ];
    /// Bedrock actor id (evoker is `evocation_illager` on Bedrock).
    pub fn entity(self) -> &'static str {
        match self {
            Self::Vindicator => "minecraft:vindicator",
            Self::Evoker => "minecraft:evocation_illager",
            Self::Pillager => "minecraft:pillager",
            Self::Witch => "minecraft:witch",
            Self::Ravager => "minecraft:ravager",
        }
    }
    pub fn health(self) -> f64 {
        match self {
            Self::Witch => 26.0,
            Self::Ravager => 100.0,
            _ => 24.0,
        }
    }
    pub fn can_be_leader(self) -> bool {
        !matches!(self, Self::Witch | Self::Ravager)
    }
    /// `spawnsPerWaveBeforeBonus`, indexed by wave (0 unused).
    fn spawns(self) -> [i32; 8] {
        match self {
            Self::Vindicator => [0, 0, 2, 0, 1, 4, 2, 5],
            Self::Evoker => [0, 0, 0, 0, 0, 1, 1, 2],
            Self::Pillager => [0, 4, 3, 3, 4, 4, 4, 2],
            Self::Witch => [0, 0, 0, 0, 3, 0, 0, 1],
            Self::Ravager => [0, 0, 0, 1, 0, 1, 0, 2],
        }
    }
}

/// Waves per difficulty (0 peaceful .. 3 hard).
pub fn raid_num_groups(difficulty: i32) -> i32 {
    match difficulty {
        1 => 3,
        2 => 5,
        3 => 7,
        _ => 0,
    }
}

/// One raider to spawn, with an optional rider (ravagers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaidSpawn {
    pub kind: &'static str,
    pub leader: bool,
    pub rider: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidStatus {
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

/// Side effects for the server (spawn packets, boss bar, hero
/// effect), mirroring Horizon's transport-free `Action` design.
#[derive(Clone, Debug, PartialEq)]
pub enum RaidAction {
    SpawnWave { wave: i32, spawns: Vec<RaidSpawn>, center: [i32; 3] },
    BossBar { progress: f64 },
    Horn,
    Victory { heroes: Vec<i64> },
    Loss,
}

#[derive(Clone, Debug)]
pub struct Raid {
    pub center: [i32; 3],
    pub dimension: i32,
    pub difficulty: i32,
    pub omen_level: i32,
    pub groups_spawned: i32,
    pub num_groups: i32,
    pub cooldown_ticks: i64,
    pub status: RaidStatus,
    pub total_health: f64,
    pub heroes: Vec<i64>,
    pub started_tick: i64,
    post_ticks: i64,
    celebration_ticks: i64,
}
impl Raid {
    pub fn new(center: [i32; 3], dimension: i32, difficulty: i32,
               started_tick: i64) -> Self {
        Raid {
            center, dimension, difficulty, omen_level: 0,
            groups_spawned: 0,
            num_groups: raid_num_groups(difficulty),
            cooldown_ticks: RAID_PRE_TICKS,
            status: RaidStatus::Ongoing, total_health: 0.0,
            heroes: Vec::new(), started_tick, post_ticks: 0,
            celebration_ticks: 0,
        }
    }
    pub fn is_over(&self) -> bool {
        self.status != RaidStatus::Ongoing
    }
    fn has_bonus_wave(&self) -> bool {
        // Bedrock raid (072-wiki W69): waves 3/5/7 by difficulty
        // only; omen level adds NO bonus wave (Java rule removed).
        false
    }
    fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() {
            self.groups_spawned <= self.num_groups
        } else {
            self.groups_spawned < self.num_groups
        }
    }
    /// Absorb a player's raid omen (amplifier 0..4). True when
    /// this omen triggers the raid (no wave spawned yet).
    pub fn absorb_omen(&mut self, amplifier: i32) -> bool {
        self.omen_level = (self.omen_level + amplifier + 1)
            .clamp(0, RAID_MAX_OMEN_LEVEL);
        self.groups_spawned == 0
    }
    /// Bedrock: omen level does not change enchant odds
    /// (Java rule removed, 072-wiki W69).
    pub fn enchant_odds(&self) -> f64 {
        0.0
    }
    pub fn add_hero(&mut self, player: i64) {
        if !self.heroes.contains(&player) {
            self.heroes.push(player);
        }
    }
    fn wave_count(&self, kind: RaiderType, wave: i32, bonus: bool,
                  rng: &mut Rng) -> i32 {
        let index = if bonus { self.num_groups } else { wave };
        let base = kind.spawns()[(index.max(0) as usize).min(7)];
        let easy = self.difficulty == 1;
        let normal = self.difficulty == 2;
        let extra = match kind {
            RaiderType::Vindicator | RaiderType::Pillager => {
                if easy {
                    return base + rng.randint(0, 1);
                } else if normal {
                    1
                } else {
                    2
                }
            }
            RaiderType::Evoker => return base,
            RaiderType::Witch => {
                if easy || wave <= 2 || wave == 4 {
                    return base;
                }
                1
            }
            RaiderType::Ravager => i32::from(!easy && bonus),
        };
        base + if extra > 0 { rng.randint(0, extra) } else { 0 }
    }
    /// Compose one wave: counted spawns per type in vanilla order,
    /// first able raider leads (banner), ravagers carry a pillager
    /// (wave 5) or evoker/vindicators (wave 7+).
    pub fn compose_wave(&self, wave: i32, bonus: bool,
                        rng: &mut Rng) -> Vec<RaidSpawn> {
        let mut out = Vec::new();
        let mut leader_set = false;
        for kind in RaiderType::ALL {
            let count = self.wave_count(kind, wave, bonus, rng);
            let mut ravagers = 0;
            for _ in 0..count {
                let leader = !leader_set && kind.can_be_leader();
                leader_set |= leader;
                let mut rider = None;
                if kind == RaiderType::Ravager {
                    if wave == raid_num_groups(2) {
                        rider = Some(RaiderType::Pillager.entity());
                    } else if wave >= raid_num_groups(3) {
                        rider = Some(if ravagers == 0 {
                            RaiderType::Evoker.entity()
                        } else {
                            RaiderType::Vindicator.entity()
                        });
                    }
                    ravagers += 1;
                }
                out.push(RaidSpawn {
                    kind: kind.entity(), leader, rider,
                });
            }
        }
        out
    }
    /// Advance the raid one tick. The caller reports the living
    /// raiders of this raid and whether any villager remains near
    /// the centre; spawning/boss-bar/hero effects come back as
    /// [`RaidAction`]s.
    pub fn tick(&mut self, now: i64, raiders_alive: usize,
                raiders_health: f64, villagers_alive: usize,
                rng: &mut Rng) -> Vec<RaidAction> {
        let mut actions = Vec::new();
        if self.is_over() {
            return actions;
        }
        if now - self.started_tick > RAID_TIMEOUT_TICKS
            || self.num_groups == 0
        {
            self.status = RaidStatus::Stopped;
            return actions;
        }
        if self.groups_spawned > 0 && villagers_alive == 0 {
            self.status = RaidStatus::Loss;
            actions.push(RaidAction::Loss);
            return actions;
        }
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
            if self.cooldown_ticks == 0 && self.has_more_waves()
                && raiders_alive == 0
            {
                actions.push(RaidAction::Horn);
            }
            return actions;
        }
        if raiders_alive == 0 && self.has_more_waves() {
            let bonus = self.groups_spawned == self.num_groups;
            let wave = self.groups_spawned + 1;
            let spawns = self.compose_wave(wave, bonus, rng);
            self.total_health = spawns.iter()
                .map(|s| RaiderType::ALL.iter()
                    .find(|t| t.entity() == s.kind)
                    .map(|t| t.health()).unwrap_or(24.0)
                    + s.rider.map(|_| 24.0).unwrap_or(0.0))
                .sum();
            self.groups_spawned += 1;
            // Between waves vanilla re-arms a short countdown.
            self.cooldown_ticks = if self.has_more_waves() {
                RAID_PRE_TICKS
            } else {
                0
            };
            actions.push(RaidAction::SpawnWave {
                wave, spawns, center: self.center,
            });
            actions.push(RaidAction::BossBar { progress: 1.0 });
            return actions;
        }
        if raiders_alive == 0 && !self.has_more_waves()
            && self.groups_spawned > 0
        {
            self.post_ticks += 1;
            if self.post_ticks >= 40 {
                self.status = RaidStatus::Victory;
                self.celebration_ticks = RAID_CELEBRATION_TICKS;
                actions.push(RaidAction::Victory {
                    heroes: self.heroes.clone(),
                });
            }
            return actions;
        }
        if self.total_health > 0.0 {
            actions.push(RaidAction::BossBar {
                progress: (raiders_health / self.total_health)
                    .clamp(0.0, 1.0),
            });
        }
        actions
    }
}

/// Wave spawn position: a ring around the centre that closes in
/// as the pre-raid countdown runs down (Horizon `find_spawn_pos`,
/// without its chunk/village checks — the caller validates ground).
pub fn raid_spawn_pos(center: [i32; 3], cooldown_ticks: i64,
                      rng: &mut Rng) -> [i32; 3] {
    let seconds = (cooldown_ticks / 20) as f64;
    let how_far = (0.22 * seconds - 0.24).max(0.0);
    let angle = rng.uniform(0.0, std::f64::consts::TAU);
    [
        center[0] + (angle.cos() * 32.0 * how_far).floor() as i32,
        center[1],
        center[2] + (angle.sin() * 32.0 * how_far).floor() as i32,
    ]
}

/// Tag carried by every raider spawned for a raid (server keeps the
/// [`Raid`] itself; raiders are ordinary mobs in the dim slice).
pub const RAID_TAG: &str = "velors:raid";
pub const RAID_LEADER_TAG: &str = "velors:raid_leader";

/// Drive one raid for one tick against the real mob slice — the
/// entry point `server.rs::tick_entities` calls (see
/// HORIZON_MOB_AI.md hooks). Counts living tagged raiders and
/// villagers near the centre, registers nearby players as heroes,
/// advances the Horizon wave state machine and materialises any
/// SpawnWave action into real mobs (ground-snapped ring spawn,
/// riders included as separate mobs beside their ravager — Bedrock
/// rider seating is a server packet concern). Returns the new mobs
/// to insert plus the remaining actions (boss bar / horn / victory
/// hero effect / loss) for the server to realise as packets.
pub fn tick_raid(raid: &mut Raid, mobs: &[Mob], players: &[PlayerView],
                 world: &dyn BlockAccess, ctx: &TickContext,
                 rng: &mut Rng, next_id: &mut dyn FnMut() -> i64)
    -> (Vec<Mob>, Vec<RaidAction>)
{
    let center = [raid.center[0] as f64 + 0.5,
                  raid.center[1] as f64,
                  raid.center[2] as f64 + 0.5];
    let mut raiders_alive = 0usize;
    let mut raiders_health = 0.0f64;
    let mut villagers_alive = 0usize;
    for m in mobs {
        if m.dead || m.dimension != raid.dimension {
            continue;
        }
        if m.tags.contains(RAID_TAG) {
            raiders_alive += 1;
            raiders_health += m.health.max(0.0);
        } else if m.short == "villager"
            && dist(m.position, center) <= 64.0
        {
            villagers_alive += 1;
        }
    }
    for p in players {
        if p.spawned && !p.dead && p.dimension == raid.dimension
            && dist(p.position, center) <= 64.0
        {
            raid.add_hero(p.runtime_id);
        }
    }
    let actions = raid.tick(ctx.tick as i64, raiders_alive,
                            raiders_health, villagers_alive, rng);
    let mut spawned = Vec::new();
    let mut rest = Vec::new();
    for action in actions {
        match action {
            RaidAction::SpawnWave { spawns, .. } => {
                for spawn in spawns {
                    let kinds: Vec<&str> = std::iter::once(spawn.kind)
                        .chain(spawn.rider).collect();
                    for (i, kind) in kinds.into_iter().enumerate() {
                        let cell = raid_spawn_pos(
                            raid.center, raid.cooldown_ticks, rng);
                        let y = find_ground(world, cell[0], cell[2],
                                            raid.dimension,
                                            Some(raid.center[1]))
                            .unwrap_or(raid.center[1]);
                        let pos = [cell[0] as f64 + 0.5, y as f64,
                                   cell[2] as f64 + 0.5];
                        let mut mob = spawn_mob_difficulty(
                            next_id(), kind, pos, raid.dimension,
                            false, false, None, Some(true),
                            raid.difficulty);
                        mob.tags.insert(RAID_TAG.to_string());
                        if spawn.leader && i == 0 {
                            mob.tags.insert(
                                RAID_LEADER_TAG.to_string());
                        }
                        mob.home = center;
                        spawned.push(mob);
                    }
                }
            }
            other => rest.push(other),
        }
    }
    (spawned, rest)
}

// ---------------------------------------------------------------------------
// Goal priorities (Horizon goals.rs arbitration model)
// ---------------------------------------------------------------------------

/// Goal control flags: a running goal locks its flags; a new goal
/// replaces it only with a strictly lower priority number.
pub const GOAL_MOVE: u8 = 1;
pub const GOAL_LOOK: u8 = 2;
pub const GOAL_JUMP: u8 = 4;
pub const GOAL_TARGET: u8 = 8;

impl Goal {
    /// Vanilla-style priority (lower wins). The early-return order
    /// in `mob_ai` follows this table.
    pub fn priority(&self) -> i32 {
        match self {
            Goal::Float => 0,
            Goal::Flee => 1,
            Goal::Panic => 2,
            Goal::Fuse => 3,
            Goal::Combat => 4,
            Goal::Love => 5,
            Goal::Tempt => 6,
            Goal::Follow => 6,
            Goal::Wander => 7,
            Goal::Sleep => 7,
            Goal::LookAt => 8,
            Goal::Idle => 9,
        }
    }
    pub fn flags(&self) -> u8 {
        // MOVE goals no longer lock LOOK, so the concurrent
        // LookAt goal can track a player/target while moving
        // (vanilla runs float+look+move simultaneously).
        match self {
            Goal::Idle | Goal::LookAt => GOAL_LOOK,
            Goal::Float => GOAL_JUMP,
            Goal::Combat => GOAL_MOVE | GOAL_TARGET,
            Goal::Fuse | Goal::Sleep => GOAL_MOVE | GOAL_LOOK,
            _ => GOAL_MOVE,
        }
    }
}

/// Registered goal set (priority, name) for a mob kind, following
/// vanilla registration order (Float 0 first). Documentation /
/// plugin-API surface; `mob_ai` implements the same order.
pub fn goal_priorities(short: &str) -> &'static [(i32, &'static str)] {
    match short {
        "villager" => &[
            (0, "float"), (1, "panic"), (1, "avoid_hostile"),
            (2, "trade_with_player"), (3, "work_at_job_site"),
            (4, "meet_villagers"), (5, "rest_at_home"),
            (6, "stroll"), (7, "look_at_player"), (8, "look_around"),
        ],
        "zombie" | "husk" | "drowned" | "vindicator" | "ravager"
        | "silverfish" | "endermite" | "wither_skeleton" | "hoglin"
        | "vex" => &[
            (0, "float"), (1, "melee_attack"), (2, "move_towards_target"),
            (3, "stroll"), (4, "look_at_player"), (5, "look_around"),
            (1, "hurt_by_target"), (2, "nearest_attackable_target"),
        ],
        "skeleton" | "stray" | "pillager" | "witch"
        | "evocation_illager" => &[
            (0, "float"), (1, "ranged_attack"), (2, "stroll"),
            (3, "look_at_player"), (4, "look_around"),
            (1, "hurt_by_target"), (2, "nearest_attackable_target"),
        ],
        "creeper" => &[
            (0, "float"), (1, "swell"), (2, "avoid_ocelot_cat"),
            (3, "melee_attack"), (4, "stroll"), (5, "look_at_player"),
            (6, "look_around"), (1, "hurt_by_target"),
            (2, "nearest_attackable_target"),
        ],
        "pig" | "cow" | "sheep" | "chicken" | "rabbit" => &[
            (0, "float"), (1, "panic"), (2, "breed"), (3, "tempt"),
            (4, "follow_parent"), (5, "stroll"), (6, "look_at_player"),
            (7, "look_around"),
        ],
        "iron_golem" | "snow_golem" => &[
            (0, "float"), (1, "melee_attack"), (2, "move_back_to_village"),
            (3, "stroll_in_village"), (4, "look_at_player"),
            (5, "look_around"), (1, "hurt_by_target"),
            (2, "nearest_hostile_target"),
        ],
        "wolf" | "fox" | "cat" | "ocelot" => &[
            (0, "float"), (1, "panic"), (2, "avoid_player"),
            (3, "melee_attack"), (4, "breed"), (5, "tempt"),
            (6, "follow_parent"), (7, "stroll"),
            (8, "look_at_player"), (9, "look_around"),
            (1, "hurt_by_target"), (2, "prey_target"),
        ],
        "warden" => &[
            (0, "brain:dig"), (1, "brain:sonic_boom"),
            (2, "brain:melee_attack"), (3, "brain:investigate"),
            (4, "brain:stroll"), (5, "brain:look_at_player"),
        ],
        "bee" | "parrot" | "bat" | "allay" | "phantom" => &[
            (0, "float"), (1, "panic"), (2, "melee_attack"),
            (3, "breed"), (4, "tempt"), (5, "flying_stroll"),
            (6, "look_at_player"), (7, "look_around"),
            (1, "hurt_by_target"),
        ],
        _ => &[
            (0, "float"), (1, "panic"), (5, "stroll"),
            (6, "look_at_player"), (7, "look_around"),
        ],
    }
}

// ---------------------------------------------------------------------------
// Spawn-cap scaling / peaceful rules (Horizon natural_spawning.rs)
// ---------------------------------------------------------------------------

/// Ticks between natural-spawn passes per category (vanilla:
/// monsters every tick, creatures every 400).
pub fn spawn_pass_interval(category: Category) -> u64 {
    match category {
        Category::Passive => 400,
        _ => 1,
    }
}

/// Category cap scaled by spawnable chunks around players:
/// `cap * chunks / 289` (17x17 chunk square), at least the base
/// cap for a single player area.
pub fn mob_cap_scaled(category: Category, spawnable_chunks: usize)
    -> usize
{
    let base = mob_cap(category);
    (base * spawnable_chunks / 289).max(base)
}

/// Instant-despawn distance from the nearest player (vanilla 128;
/// water-ambient 64). Random despawn starts beyond 32.
pub fn despawn_limit(category: Category) -> f64 {
    if category == Category::WaterAmbient { 64.0 } else { 128.0 }
}

/// Mobs that may exist/spawn on peaceful (Horizon
/// `allowed_in_peaceful`, Bedrock subset).
pub fn allowed_in_peaceful(short: &str) -> bool {
    !matches!(short,
        "zombie" | "husk" | "drowned" | "skeleton" | "stray"
        | "wither_skeleton" | "creeper" | "spider" | "witch"
        | "blaze" | "ghast" | "slime" | "magma_cube" | "silverfish"
        | "endermite" | "shulker" | "pillager" | "vindicator"
        | "evocation_illager" | "ravager" | "vex" | "hoglin"
        | "piglin" | "enderman" | "cave_spider" | "zombie_villager"
        | "bogged" | "guardian" | "elder_guardian" | "phantom"
        | "piglin_brute" | "zoglin" | "illusioner" | "breeze"
        | "creaking" | "warden" | "wither" | "zombified_piglin")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------


// Horizon brain-mob machinery adapted to Bedrock: warden anger and
// villager/piglin activity schedules (vanilla values).
pub fn warden_anger_after(current: i32, stimulus: &str) -> i32 {
    let add = match stimulus { "projectile" => 10, "melee" => 20,
        "vibration" => 35, "sculk_shrieker" => 10, _ => 0 };
    (current + add).clamp(0, 150)
}
pub fn warden_anger_decay(current: i32, ticks: i64) -> i32 {
    (current - (ticks / 20) as i32).max(0) // 1 anger/second
}
pub fn warden_hostile(anger: i32) -> bool { anger >= 80 }
pub fn brain_activity(mob: &str, time_of_day: i64) -> &'static str {
    let t = time_of_day.rem_euclid(24000);
    match mob {
        "villager" => match t { 0..=1999 => "idle", 2000..=8999 => "work",
            9000..=10999 => "meet", 11000..=11999 => "idle", _ => "rest" },
        "piglin" => if t < 12000 { "hunt" } else { "rest" },
        _ => "idle",
    }
}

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
    fn combat_mob_gets_path_budget_before_wanderers() {
        // Regression: A* tokens were handed out in slice order, so
        // idle wanderers starved a chasing zombie, which then
        // steered straight into the wall (dumb mob AI).
        let mut world = FlatWorld::new();
        for z in -10..=10 {
            for y in 64..=66 {
                world.walls.insert((5, y, z));
            }
        }
        let mut mobs: Vec<Mob> = (0..12).map(|i| {
            let mut pig = Mob::new(i + 1, "minecraft:pig",
                [0.5, 64.0, i as f64 - 6.0 + 0.5], 0);
            pig.goal = Goal::Wander;
            pig.wander_target =
                Some([10.5, 64.0, i as f64 - 6.0 + 0.5]);
            pig.idle_until = 10_000;
            pig.repath_tick = 0;
            pig
        }).collect();
        let mut zombie = Mob::new(99, "minecraft:zombie",
            [0.5, 64.0, 0.5], 0);
        zombie.goal = Goal::Combat;
        zombie.target = Some(TargetRef::Player(1));
        zombie.target_last_seen = 100;
        zombie.repath_tick = 0;
        mobs.push(zombie); // last in slice on purpose
        let players = vec![PlayerView::new(1, [10.5, 64.0, 0.5])];
        run_ticks(&mut mobs, &world, &players, 100, 1);
        let z = mobs.last().unwrap();
        assert!(z.path.as_ref().map(|p| !p.is_empty()).unwrap_or(false),
            "combat zombie must receive an A* path around the wall");
        assert_eq!(z.path_goal.map(|g| g[0]), Some(10.5));
    }

    #[test]
    fn mob_ai_071_targeting_graze_repellent_and_circle() {
        let world = FlatWorld::new();
        // 1) Zombie hunts the NEAREST villager, not the first in
        // slice/grid order (far villager deliberately first).
        let mut mobs = vec![
            spawn_mob(10, "villager", [20.5, 64.0, 0.5], 0,
                      false, false, None, None),
            spawn_mob(11, "villager", [5.5, 64.0, 0.5], 0,
                      false, false, None, None),
            spawn_mob(12, "zombie", [0.5, 64.0, 0.5], 0,
                      false, false, None, None),
        ];
        run_ticks(&mut mobs, &world, &[], 0, 1);
        assert_eq!(mobs[2].target, Some(TargetRef::Mob(11)),
                   "zombie picked nearest villager");
        // 2) Skeleton skull halves skeleton detection (Horizon
        // visibility): player at 12 blocks is unseen with the
        // skull (range 16 -> 8), seen without it.
        let mut player = PlayerView::new(1, [12.5, 64.0, 0.5]);
        player.armor[0] = Some("minecraft:skeleton_skull".into());
        let mut skel = vec![spawn_mob(2, "skeleton",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        run_ticks(&mut skel, &world, &[player.clone()], 0, 5);
        assert_eq!(skel[0].target, None,
                   "skull fooled the skeleton at 12 blocks");
        player.armor[0] = None;
        let mut skel2 = vec![spawn_mob(3, "skeleton",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        run_ticks(&mut skel2, &world, &[player], 0, 5);
        assert_eq!(skel2[0].target, Some(TargetRef::Player(1)));
        // 3) Cow grazes head-down on grass (brain memory + pitch).
        let mut cow = vec![spawn_mob(4, "cow", [0.5, 64.0, 0.5],
                                     0, false, false, None, None)];
        cow[0].on_ground = true;
        let mut grazed = false;
        for t in 0..1200u64 {
            let ctx = night_ctx(t);
            tick_mobs(&mut cow, &world, &[], &ctx, 0.05);
            if cow[0].brain.has("grazing", t) && cow[0].pitch > 20.0 {
                grazed = true;
                break;
            }
        }
        assert!(grazed, "cow grazed head-down on grass");
        // 4) Piglin repellent flee persists between scans: seed
        // the memory, it must keep fleeing on non-scan ticks.
        let mut piglin = vec![spawn_mob(5, "piglin",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        piglin[0].brain.set("repellent", None, Some([3.5, 64.0, 0.5]),
                            100, 40);
        let start_x = piglin[0].position[0];
        run_ticks(&mut piglin, &world, &[], 101, 20);
        assert!(piglin[0].position[0] < start_x - 0.5,
                "piglin kept fleeing soul fire: {} -> {}",
                start_x, piglin[0].position[0]);
        // 5) Melee zombie circles during attack cooldown instead
        // of standing frozen at reach.
        let player = PlayerView::new(1, [1.5, 64.0, 0.5]);
        let mut zombie = vec![spawn_mob(6, "zombie",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        zombie[0].target = Some(TargetRef::Player(1));
        zombie[0].target_last_seen = 0;
        zombie[0].attack_cooldown = 18;
        let before = zombie[0].position;
        run_ticks(&mut zombie, &world, &[player], 0, 10);
        assert!(dist(zombie[0].position, before) > 0.15,
                "zombie circled during cooldown: {:?} -> {:?}",
                before, zombie[0].position);
    }

    #[test]
    fn mob_defs_exact_count_and_values() {
        assert_eq!(MOB_DEFS.len(), 81);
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
            if !matches!(d.name, "slime" | "magma_cube") {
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
    fn creeper_keeps_swelling_in_3_to_7_band_and_defuses_beyond() {
        // Vanilla SwellGoal: prime <3, keep swelling to 7,
        // defuse 1/tick beyond 7 with metadata resent.
        let world = FlatWorld::new();
        let mut mobs = vec![spawn_mob(2, "creeper", [0.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        let near = PlayerView::new(1, [2.5, 64.0, 0.5]);
        run_ticks(&mut mobs, &world, &[near], 0, 5);
        assert!(mobs[0].fuse >= 4, "primed: {}", mobs[0].fuse);
        // Player backpedals to 5 blocks: fuse must KEEP growing
        // (old code defused here, so it never exploded).
        let mid = PlayerView::new(1, [5.5, 64.0, 0.5]);
        let ev = run_ticks(&mut mobs, &world, &[mid], 5, 10);
        assert!(mobs[0].fuse >= 14,
                "keeps swelling at 5 blocks: {}", mobs[0].fuse);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::MobMetadataDirty { .. })),
            "swell metadata resent every tick");
        let meta = metadata_map(&mob_metadata_bytes(&mobs[0]));
        for k in [19u64, 20, 21] {
            assert!(meta.contains_key(&k), "swell key {}", k);
        }
        // Beyond 7: defuse 1/tick, no explosion.
        let far = PlayerView::new(1, [12.5, 64.0, 0.5]);
        let before = mobs[0].fuse;
        run_ticks(&mut mobs, &world, &[far], 15, 5);
        assert!(mobs[0].fuse < before && !mobs[0].dead,
                "defusing beyond 7: {} -> {}", before, mobs[0].fuse);
    }

    #[test]
    fn explosion_wall_blocks_damage_and_vanilla_maxima() {
        // Point-blank maxima by difficulty (Bedrock wiki).
        assert!((explosion_damage(3.0, 0.0, 1.0, 1) - 22.5).abs() < 0.01);
        assert!((explosion_damage(3.0, 0.0, 1.0, 2) - 43.0).abs() < 0.01);
        assert!((explosion_damage(3.0, 0.0, 1.0, 3) - 64.5).abs() < 0.01);
        assert_eq!(explosion_damage(3.0, 6.0, 1.0, 2), 0.0);
        assert_eq!(explosion_damage(3.0, 1.0, 0.0, 2), 0.0);
        // Stone wall between explosion and player: exposure 0,
        // no damage (old code: only obsidian/water shielded).
        let mut world = FlatWorld::new();
        for z in -3..=3 {
            for y in 63..=67 {
                world.walls.insert((3, y, z));
            }
        }
        let player = PlayerView::new(1, [5.5, 64.0, 0.5]);
        let ctx = night_ctx(0);
        let mut rng = Rng::new(7);
        let ev = explode(&mut [], &[player.clone()], &world,
                         [0.5, 64.0, 0.5], 3.0, 0, false, None,
                         &ctx, &mut rng);
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::PlayerDamage { .. })),
            "wall fully shields: {:?}", ev.len());
        // Same setup, no wall: damage lands.
        let open = FlatWorld::new();
        let ev = explode(&mut [], &[player], &open,
                         [0.5, 64.0, 0.5], 3.0, 0, false, None,
                         &ctx, &mut rng);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::PlayerDamage { amount, .. }
            if *amount > 1.0 && *amount < 43.0)),
            "open ground damage in vanilla range");
    }

    #[test]
    fn environmental_damage_matches_vanilla_table() {
        assert_eq!(env_damage_spec("lava"), Some((4.0, 10, 300)));
        assert_eq!(env_damage_spec("fire"), Some((1.0, 20, 0)));
        assert_eq!(env_damage_spec("magma"), Some((1.0, 20, 0)));
        assert_eq!(env_damage_spec("campfire"), Some((1.0, 20, 160)));
        assert_eq!(env_damage_spec("soul_campfire"),
                   Some((2.0, 20, 160)));
        assert_eq!(env_damage_spec("cactus"), Some((1.0, 10, 0)));
        // Fall: ceil(dist-3), landing reductions, immunities.
        assert_eq!(mob_fall_damage("zombie", 3.0, "minecraft:stone"), 0.0);
        assert_eq!(mob_fall_damage("zombie", 4.0, "minecraft:stone"), 1.0);
        assert_eq!(mob_fall_damage("zombie", 10.0, "minecraft:stone"), 7.0);
        assert_eq!(mob_fall_damage("zombie", 10.0, "minecraft:hay_block"), 2.0);
        assert_eq!(mob_fall_damage("zombie", 10.0, "minecraft:water"), 0.0);
        assert_eq!(mob_fall_damage("chicken", 50.0, "minecraft:stone"), 0.0);
        assert_eq!(mob_fall_damage("spider", 10.0, "minecraft:stone"), 7.0);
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
        // Vanilla: 20-tick bow draw first (no instant shot on
        // sight), using-item metadata while drawing.
        let first = run_ticks(&mut mobs, &world, &[player.clone()], 0, 10);
        assert_eq!(count_arrows(&first), 0, "still drawing the bow");
        assert!(mobs[0].charge > 0, "draw timer running");
        let meta = metadata_map(&mob_metadata_bytes(&mobs[0]));
        assert!(meta.contains_key(&25), "using-item key while drawing");
        let shot = run_ticks(&mut mobs, &world, &[player.clone()], 10, 15);
        assert_eq!(count_arrows(&shot), 1, "shoots after full draw");
        assert_eq!(mobs[0].charge, 0, "bow lowered after shot");
        // 40-tick cycle incl. draw on normal: next shot ~40
        // ticks after the first, not immediately.
        let quiet = run_ticks(&mut mobs, &world, &[player.clone()], 25, 20);
        assert_eq!(count_arrows(&quiet), 0, "cooldown suppresses shots");
        let later = run_ticks(&mut mobs, &world, &[player], 45, 25);
        assert_eq!(count_arrows(&later), 1, "shoots again on cycle");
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
        let night = spawn_types(0, crate::worldgen::BIOME_PLAINS, 0,
                                false, false, false);
        assert!(night.iter().any(|(n, _)| *n == "zombie"));
        let water = spawn_types(0, crate::worldgen::BIOME_OCEAN, 15,
                                false, false, true);
        assert_eq!(water.len(), 4); // cod/salmon/squid/dolphin
        let nether = spawn_types(1, BIOME_CRIMSON_FOREST, 7, true,
                                 false, false);
        assert!(nether.iter().any(|(n, _)| *n == "hoglin"));
        assert!(nether.iter().any(|(n, _)| *n == "blaze"));
    }


    #[test]
    fn spawn_equipment_vanilla_rules() {
        // Skeleton/stray always hold a bow; armor only above easy.
        for i in 0..200i64 {
            let sk = spawn_mob_difficulty(1000 + i, "skeleton",
                [0.5, 64.0, 0.5], 0, true, false, None, None, 1);
            assert_eq!(sk.held_item.as_deref(), Some("minecraft:bow"));
            assert!(sk.armor.iter().all(|a| a.is_none()),
                    "easy: no armor");
            assert_eq!(sk.equipment_packets().len(), 1);
            assert_eq!(sk.equipment_packets()[0][0], 0x1F);
        }
        let armored = (0..400i64).filter(|i| {
            spawn_mob_difficulty(2000 + i, "skeleton",
                [0.5, 64.0, 0.5], 0, true, false, None, None, 3)
                .armor.iter().any(|a| a.is_some())
        }).count();
        assert!(armored > 20 && armored < 120,
                "hard armor ~15%: {armored}/400");
        // Armor packet id + piece order (helmet first).
        let mut geared = spawn_mob(7, "zombie", [0.5, 64.0, 0.5], 0,
                                   false, false, None, None);
        geared.armor[0] = Some("minecraft:iron_helmet".into());
        let packets = geared.equipment_packets();
        assert_eq!(packets.last().unwrap()[0], 0x20);
        assert_eq!(mob_armor_points(&geared), 2 + 2);
        // Piglin: always armed, gold armor slots ~10% each.
        let mut crossbows = 0;
        let mut gold_pieces = 0;
        for i in 0..400i64 {
            let pg = spawn_mob_difficulty(3000 + i, "piglin",
                [0.5, 64.0, 0.5], 1, true, false, None, None, 2);
            if pg.baby {
                assert!(pg.held_item.is_none());
                continue;
            }
            assert!(matches!(pg.held_item.as_deref(),
                             Some("minecraft:golden_sword")
                             | Some("minecraft:crossbow")));
            if pg.held_item.as_deref() == Some("minecraft:crossbow") {
                crossbows += 1;
                assert_eq!(pg.variant, 1);
            }
            gold_pieces += pg.armor.iter().flatten()
                .filter(|n| n.starts_with("minecraft:golden_"))
                .count();
        }
        assert!(crossbows > 120 && crossbows < 280,
                "piglin crossbow ~50%: {crossbows}");
        assert!(gold_pieces > 80 && gold_pieces < 260,
                "piglin gold pieces ~0.4/mob: {gold_pieces}");
        // Guaranteed weapons.
        for (kind, held) in [("wither_skeleton",
                              "minecraft:stone_sword"),
                             ("zombified_piglin",
                              "minecraft:golden_sword"),
                             ("pillager", "minecraft:crossbow")] {
            let m = spawn_mob(9, kind, [0.5, 64.0, 0.5], 0, false,
                              false, None, None);
            assert_eq!(m.held_item.as_deref(), Some(held), "{kind}");
        }
        // Zombie knockback resistance 0-5%.
        for i in 0..50i64 {
            let z = spawn_mob(4000 + i, "zombie", [0.5, 64.0, 0.5],
                              0, true, false, None, None);
            assert!((0.0..=0.05).contains(&z.knockback_resistance));
        }
    }

    #[test]
    fn armor_reduces_mob_damage_and_helmet_stops_burning() {
        let ctx = night_ctx(100);
        let mut bare = spawn_mob(2, "zombie", [0.5, 64.0, 0.5], 0,
                                 false, false, None, None);
        bare.armor = [None, None, None, None];
        let (dealt_bare, _) = damage_mob(
            &mut bare, 10.0, Some(TargetRef::Player(1)), "melee",
            None, &ctx, None);
        // Natural armor 2 -> 8% reduction.
        assert!((dealt_bare - 9.2).abs() < 0.01, "{dealt_bare}");
        let mut geared = spawn_mob(3, "zombie", [0.5, 64.0, 0.5], 0,
                                   false, false, None, None);
        geared.armor = [Some("minecraft:diamond_helmet".into()),
                        Some("minecraft:diamond_chestplate".into()),
                        Some("minecraft:diamond_leggings".into()),
                        Some("minecraft:diamond_boots".into())];
        let (dealt_geared, _) = damage_mob(
            &mut geared, 10.0, Some(TargetRef::Player(1)), "melee",
            None, &ctx, None);
        assert!(dealt_geared < dealt_bare - 3.0,
                "diamond armor: {dealt_geared} vs {dealt_bare}");
        // Helmet: no daylight burning. Bare zombie burns.
        let world = FlatWorld::new();
        let day = TickContext { tick: 0, time_of_day: 6000,
                                ..Default::default() };
        let mut helmeted = vec![geared];
        for t in 0..40 {
            let c = TickContext { tick: t, ..day.clone() };
            tick_mobs(&mut helmeted, &world, &[], &c, 0.05);
        }
        assert_eq!(helmeted[0].fire_ticks, 0, "helmet prevents burn");
        let mut exposed = vec![spawn_mob(4, "zombie",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        exposed[0].armor = [None, None, None, None];
        exposed[0].held_item = None;
        for t in 0..40 {
            let c = TickContext { tick: t, ..day.clone() };
            tick_mobs(&mut exposed, &world, &[], &c, 0.05);
        }
        assert!(exposed[0].fire_ticks > 0
                || exposed[0].health < exposed[0].max_health,
                "bare zombie burns in daylight");
    }

    /// World with a lava strip east of spawn and water west.
    struct HazardWorld;
    impl BlockAccess for HazardWorld {
        fn block_name(&self, x: i32, y: i32, _z: i32, _d: i32)
            -> Cow<'_, str>
        {
            if y == 63 && x >= 4 {
                Cow::Borrowed("minecraft:lava")
            } else if y == 63 && x <= -6 {
                Cow::Borrowed("minecraft:water")
            } else if y <= 63 {
                Cow::Borrowed("minecraft:grass_block")
            } else {
                Cow::Borrowed("minecraft:air")
            }
        }
        fn surface_height(&self, _x: i32, _z: i32, _d: i32) -> i32 {
            63
        }
    }

    #[test]
    fn mob_behavior_scenario_hazards_and_goals() {
        // 1) Wander never targets lava/deep water; pig stays west
        //    of the lava strip over a long wander.
        let world = HazardWorld;
        let mut pig = vec![spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0,
                                     false, false, None, None)];
        run_ticks(&mut pig, &world, &[], 0, 400);
        assert!(pig[0].position[0] < 4.0,
                "pig avoided lava: {:?}", pig[0].position);
        assert!(!pig[0].dead);
        // 2) Panic flee does not run into lava: hurt pig with the
        //    attacker west (flee direction east = lava) must veer.
        let mut pig2 = vec![spawn_mob(3, "pig", [2.5, 64.0, 0.5], 0,
                                      false, false, None, None)];
        let attacker = PlayerView::new(1, [-2.5, 64.0, 0.5]);
        let ctx = night_ctx(0);
        damage_mob(&mut pig2[0], 1.0, Some(TargetRef::Player(1)),
                   "melee", None, &ctx, Some(&world));
        run_ticks(&mut pig2, &world, &[attacker], 1, 60);
        assert!(pig2[0].position[0] < 4.0,
                "panic avoided lava: {:?}", pig2[0].position);
        // 3) Zombie pathfinding around lava strip to reach player
        //    on the other side via the gap is not required; the
        //    zombie must at least not walk into the lava.
        let mut zombie = vec![spawn_mob(4, "zombie",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        zombie[0].armor = [None, None, None, None];
        let player = PlayerView::new(1, [10.5, 64.0, 0.5]);
        run_ticks(&mut zombie, &world, &[player], 0, 200);
        assert!(zombie[0].position[0] < 4.5
                || zombie[0].position[1] > 63.5,
                "zombie not in lava: {:?}", zombie[0].position);
        // 4) On fire: pig runs west to water and extinguishes.
        let mut burning = vec![spawn_mob(5, "pig",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        burning[0].fire_ticks = 200;
        run_ticks(&mut burning, &world, &[], 0, 200);
        assert!(burning[0].position[0] < -3.0,
                "burning pig reached water side: {:?}",
                burning[0].position);
        // 5) Baby follows parent.
        let flat = FlatWorld::new();
        let mut family = vec![
            spawn_mob(6, "cow", [8.5, 64.0, 0.5], 0, false, false,
                      None, None),
            spawn_mob(7, "cow", [0.5, 64.0, 0.5], 0, false, true,
                      None, None),
        ];
        let start = dist(family[1].position, family[0].position);
        run_ticks(&mut family, &flat, &[], 0, 100);
        let end = dist(family[1].position, family[0].position);
        assert!(end < start - 2.0,
                "baby followed parent: {start} -> {end}");
        // 6) Pillager shoots crossbow arrows at range; stray
        //    arrows carry slowness.
        let player = PlayerView::new(1, [12.5, 64.0, 0.5]);
        let mut pillager = vec![spawn_mob(8, "pillager",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        // Crossbow charge 25 ticks before the shot (vanilla).
        let events = run_ticks(&mut pillager, &flat,
                               &[player.clone()], 0, 40);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnProjectile { kind, damage, .. }
            if kind == "minecraft:arrow" && *damage >= 4.0)),
            "pillager crossbow shot");
        let mut stray = vec![spawn_mob(9, "stray",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        // Bow draw 20 ticks before the shot (vanilla).
        let events = run_ticks(&mut stray, &flat, &[player], 0, 30);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnProjectile { effect, .. }
            if effect.as_ref().map(|(n, _, _)| n.as_str())
                == Some("slowness"))),
            "stray slowness arrow");
    }

    #[test]
    fn spawn_tables_phase_d() {
        use crate::worldgen as wg;
        // Hostiles only at light 0; dusk (7) spawns nothing.
        assert!(spawn_types(0, wg::BIOME_PLAINS, 7, false, false,
                            false).is_empty());
        let desert = spawn_types(0, wg::BIOME_DESERT, 0, false,
                                 false, false);
        assert!(desert.iter().any(|(n, _)| *n == "husk"));
        assert!(!desert.iter().any(|(n, _)| *n == "zombie"));
        let snowy = spawn_types(0, wg::BIOME_SNOWY_PLAINS, 0, false,
                                false, false);
        assert!(snowy.iter().any(|(n, _)| *n == "stray"));
        // No villagers / passive in mushroom fields.
        let day = spawn_types(0, wg::BIOME_PLAINS, 15, false, false,
                              false);
        assert!(!day.iter().any(|(n, _)| *n == "villager"));
        // Mushroom fields: mooshrooms only, no hostiles/passives.
        assert_eq!(spawn_types(0, wg::BIOME_MUSHROOM, 15, false,
                               false, false),
                   vec![("mooshroom", 8)]);
        assert!(spawn_types(0, wg::BIOME_MUSHROOM, 0, false, false,
                            false).is_empty());
        // Night ocean water: drowned joins fish.
        let ocean = spawn_types(0, wg::BIOME_OCEAN, 0, false, false,
                                true);
        assert!(ocean.iter().any(|(n, _)| *n == "drowned"));
        let ocean_day = spawn_types(0, wg::BIOME_OCEAN, 15, false,
                                    false, true);
        assert!(!ocean_day.iter().any(|(n, _)| *n == "drowned"));
        // Nether fortress: wither skeletons.
        let fort = spawn_types(1, BIOME_HELL, 7, true, false, false);
        assert!(fort.iter().any(|(n, _)| *n == "wither_skeleton"));
        assert!(fort.iter().any(|(n, _)| *n == "zombified_piglin"));
    }

    #[test]
    fn paper_ai_memory_shade_witch_creeper_piglin() {
        let flat = FlatWorld::new();
        // Witch does not throw through a wall.
        let mut walls = HashSet::new();
        for y in [64, 65, 66] {
            for z in -6..=6 { walls.insert((3, y, z)); }
        }
        let walled = FlatWorld { walls, water: false };
        let player = PlayerView::new(1, [8.5, 64.0, 0.5]);
        let mut witch = vec![spawn_mob(2, "witch", [0.5, 64.0, 0.5],
                                       0, false, false, None, None)];
        witch[0].target = Some(TargetRef::Player(1));
        witch[0].target_last_seen = 0;
        witch[0].target_last_known = Some(player.position);
        let events = run_ticks(&mut witch, &walled, &[player], 1, 30);
        assert!(!events.iter().any(|e| matches!(e,
            EntityEvent::SpawnProjectile { kind, .. }
            if kind == "minecraft:splash_potion")),
            "witch must not throw through walls");
        // Creeper defuses when target escapes beyond 7 blocks.
        let far = PlayerView::new(1, [12.5, 64.0, 0.5]);
        let mut creeper = vec![spawn_mob(3, "creeper",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        creeper[0].fuse = 20;
        creeper[0].target = Some(TargetRef::Player(1));
        run_ticks(&mut creeper, &flat, &[far], 0, 5);
        assert!(creeper[0].fuse < 20 && !creeper[0].dead,
                "creeper defused: fuse {}", creeper[0].fuse);
        // Target memory expires without line of sight.
        let mut zombie = vec![spawn_mob(4, "zombie",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        zombie[0].target = Some(TargetRef::Player(1));
        zombie[0].target_last_seen = 100;
        zombie[0].target_last_known = Some([8.5, 64.0, 0.5]);
        let hidden = PlayerView::new(1, [8.5, 64.0, 0.5]);
        run_ticks(&mut zombie, &walled, &[hidden], 200, 3);
        assert!(zombie[0].target.is_none(),
                "zombie forgot unseen target");
        // Piglin hunts hoglin when no player is around.
        let mut pair = vec![
            spawn_mob(5, "piglin", [0.5, 64.0, 0.5], 1, false,
                      false, None, None),
            spawn_mob(6, "hoglin", [8.5, 64.0, 0.5], 1, false,
                      false, None, None),
        ];
        pair[0].baby = false;
        pair[0].scale = 1.0;
        run_ticks(&mut pair, &flat, &[], 0, 3);
        assert_eq!(pair[0].target, Some(TargetRef::Mob(6)),
                   "piglin targets hoglin");
        // Burning undead seek shade (roof east) in daylight.
        let mut roof_walls = HashSet::new();
        for x in 6..=10 {
            for z in -2..=2 {
                roof_walls.insert((x, 67, z));
            }
        }
        let roofed = FlatWorld { walls: roof_walls, water: false };
        let mut undead = vec![spawn_mob(7, "zombie",
            [0.5, 64.0, 0.5], 0, false, false, None, None)];
        undead[0].armor = [None, None, None, None];
        for t in 0..160u64 {
            let ctx = TickContext { tick: t, time_of_day: 6000,
                                    ..Default::default() };
            tick_mobs(&mut undead, &roofed, &[], &ctx, 0.05);
        }
        assert!(undead[0].position[0] > 3.0,
                "zombie sought shade: {:?}", undead[0].position);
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

    #[test]
    fn villager_professions_and_workstations() {
        assert_eq!(PROFESSIONS.len(), 15);
        assert_eq!(profession_for_workstation("minecraft:lectern")
                   .unwrap().id, "librarian");
        assert_eq!(profession_for_workstation("minecraft:composter")
                   .unwrap().bedrock_variant, 1);
        assert!(profession_for_workstation("minecraft:stone")
                .is_none());
        assert_eq!(profession_requested_items("farmer").len(), 4);
        assert!(profession_requested_items("cleric").is_empty());
        assert!(profession_work_sound("farmer").is_some());
        assert!(profession_work_sound("nitwit").is_none());
        // every trading profession has 2 offers x 5 levels
        for p in PROFESSIONS {
            let table = trade_table(p.id);
            if matches!(p.id, "none" | "nitwit") {
                assert!(table.is_empty(), "{}", p.id);
            } else {
                assert_eq!(table.len(), 10, "{}", p.id);
                for level in 1..=5u8 {
                    assert_eq!(table.iter()
                               .filter(|d| d.0 == level).count(), 2,
                               "{} level {}", p.id, level);
                }
            }
        }
        assert_eq!(villager_level_for_xp(0), 1);
        assert_eq!(villager_level_for_xp(10), 2);
        assert_eq!(villager_level_for_xp(70), 3);
        assert_eq!(villager_level_for_xp(150), 4);
        assert_eq!(villager_level_for_xp(250), 5);
    }

    #[test]
    fn villager_trading_locks_levels_and_restocks() {
        let mut v = VillagerState::new("farmer");
        assert_eq!(v.offers.len(), 2, "level 1 offers only");
        let out = execute_trade(&mut v, 0, 42).unwrap();
        assert_eq!((out.buy, out.sell), ("minecraft:wheat",
                                         "minecraft:emerald"));
        assert_eq!(out.paid, 20);
        assert!(v.locked, "profession locks after first trade");
        assert!(!v.set_profession("cleric", None));
        assert_eq!(v.reputation(42), 2, "trading gossip +2");
        // exhaust the offer, then restock twice max per day
        for _ in 0..15 {
            execute_trade(&mut v, 0, 42).unwrap();
        }
        assert!(execute_trade(&mut v, 0, 42).is_none(),
                "out of stock at max_uses");
        // Bedrock: no linked bed = no restock (wave-2 lane B).
        assert!(!v.restock(1), "bedless villager never restocks");
        v.bed = Some([0, 64, 0]);
        assert!(v.restock(1));
        assert_eq!(v.offers[0].uses, 0);
        assert!(v.offers[0].demand > 0, "demand rises on restock");
        execute_trade(&mut v, 0, 42).unwrap();
        assert!(v.restock(1), "second restock same day");
        execute_trade(&mut v, 0, 42).unwrap();
        assert!(!v.restock(1), "third restock refused");
        assert!(v.restock(2), "new day restocks again");
        // XP from trades levelled the villager and unlocked offers
        assert!(v.level >= 2, "level {}", v.level);
        assert!(v.offers.len() >= 4);
        // reputation discount: major positive gossip cuts price
        let mut v2 = VillagerState::new("librarian");
        v2.add_gossip(7, GossipType::MajorPositive, 20);
        assert_eq!(v2.reputation(7), 100);
        let price = v2.offers[1].price(v2.reputation(7));
        assert!(price < v2.offers[1].buy_count,
                "hero discount {} < {}", price,
                v2.offers[1].buy_count);
        v2.decay_gossips();
        assert_eq!(v2.reputation(7), 100,
                   "major positive never decays");
        v2.add_gossip(7, GossipType::MinorNegative, 200);
        assert_eq!(v2.reputation(7), -100);
        v2.decay_gossips();
        assert_eq!(v2.reputation(7), -80, "minor negative -20/day");
    }

    #[test]
    fn villager_schedule_and_metadata_variant() {
        assert_eq!(villager_activity(false, 5000),
                   VillagerActivity::Work);
        assert_eq!(villager_activity(false, 10000),
                   VillagerActivity::Meet);
        assert_eq!(villager_activity(false, 14000),
                   VillagerActivity::Rest);
        assert_eq!(villager_activity(true, 4000),
                   VillagerActivity::Play);
        let mut m = spawn_mob(9, "villager", [0.5, 64.0, 0.5], 0,
                              false, false, None, None);
        m.villager.as_mut().unwrap()
            .set_profession("farmer", Some([1, 64, 1]));
        let meta = metadata_map(&m.actor_state().metadata);
        assert_eq!(meta[&2].1, vec![2], "farmer variant 1, zigzag varint");
        // at night the villager heads home instead of wandering off
        let world = FlatWorld::new();
        let mut mobs = vec![m];
        mobs[0].home = [20.5, 64.0, 0.5];
        let start = dist(mobs[0].position, mobs[0].home);
        for t in 0..60u64 {
            let ctx = TickContext {
                tick: t, time_of_day: 14000,
                ..Default::default()
            };
            tick_mobs(&mut mobs, &world, &[], &ctx, 0.05);
        }
        assert!(dist(mobs[0].position, mobs[0].home) < start - 2.0,
                "villager goes home at night");
    }

    #[test]
    fn raid_waves_omen_and_victory() {
        assert_eq!(raid_num_groups(0), 0);
        assert_eq!(raid_num_groups(1), 3);
        assert_eq!(raid_num_groups(2), 5);
        assert_eq!(raid_num_groups(3), 7);
        let mut rng = Rng::new(12345);
        let mut raid = Raid::new([0, 64, 0], 0, 2, 0);
        assert!(raid.absorb_omen(0), "first omen triggers");
        assert_eq!(raid.omen_level, 1);
        assert_eq!(raid.enchant_odds(), 0.0);
        raid.absorb_omen(4);
        assert_eq!(raid.omen_level, 5, "omen clamps at 5");
        assert_eq!(raid.enchant_odds(), 0.0); // Bedrock W69
        // wave 1 normal: pillagers only (4 + 0..1), first leads
        let wave1 = raid.compose_wave(1, false, &mut rng);
        assert!((4..=5).contains(&wave1.len()), "{:?}", wave1);
        assert!(wave1.iter().all(|s| s.kind
                                  == "minecraft:pillager"));
        assert!(wave1[0].leader);
        assert_eq!(wave1.iter().filter(|s| s.leader).count(), 1);
        // wave 5: ravager carries a pillager, evoker present
        let wave5 = raid.compose_wave(5, false, &mut rng);
        assert!(wave5.iter().any(|s| s.kind
                                 == "minecraft:evocation_illager"));
        assert!(wave5.iter().any(|s| s.kind == "minecraft:ravager"
            && s.rider == Some("minecraft:pillager")));
        // full run: omen 1, normal -> 5 waves then victory
        let mut raid = Raid::new([0, 64, 0], 0, 2, 0);
        raid.absorb_omen(0);
        raid.add_hero(42);
        let mut waves = 0;
        let mut victory = false;
        for t in 0..20000i64 {
            let actions = raid.tick(t, 0, 0.0, 3, &mut rng);
            for a in actions {
                match a {
                    RaidAction::SpawnWave { .. } => waves += 1,
                    RaidAction::Victory { heroes } => {
                        victory = true;
                        assert_eq!(heroes, vec![42]);
                    }
                    _ => {}
                }
            }
            if victory {
                break;
            }
        }
        assert_eq!(waves, 5, "normal raid waves");
        assert!(victory);
        assert_eq!(raid.status, RaidStatus::Victory);
        // omen 2 -> still 5 waves on normal (Bedrock W69)
        let mut raid = Raid::new([0, 64, 0], 0, 2, 0);
        raid.absorb_omen(1);
        let mut waves = 0;
        for t in 0..30000i64 {
            for a in raid.tick(t, 0, 0.0, 3, &mut rng) {
                if matches!(a, RaidAction::SpawnWave { .. }) {
                    waves += 1;
                }
            }
            if raid.is_over() {
                break;
            }
        }
        assert_eq!(waves, 5, "Bedrock: no bonus wave (W69)");
        // no villagers left -> loss; peaceful -> stopped
        let mut raid = Raid::new([0, 64, 0], 0, 2, 0);
        raid.groups_spawned = 1;
        let actions = raid.tick(10, 3, 50.0, 0, &mut rng);
        assert!(actions.contains(&RaidAction::Loss));
        let mut raid = Raid::new([0, 64, 0], 0, 0, 0);
        raid.tick(10, 0, 0.0, 3, &mut rng);
        assert_eq!(raid.status, RaidStatus::Stopped);
        // raid mobs exist with vanilla health
        assert_eq!(mob_def("ravager").unwrap().hp, 100.0);
        assert_eq!(mob_def("vindicator").unwrap().hp, 24.0);
        let v = spawn_mob(11, "vindicator", [0.5, 64.0, 0.5], 0,
                          false, false, None, None);
        assert_eq!(v.held_item.as_deref(),
                   Some("minecraft:iron_axe"));
        let r = spawn_mob(12, "ravager", [0.5, 64.0, 0.5], 0,
                          false, false, None, None);
        assert_eq!(r.knockback_resistance, 0.75);
    }

    #[test]
    fn horizon_brain_warden_and_schedule() {
        assert_eq!(warden_anger_after(70, "melee"), 90);
        assert!(warden_hostile(90));
        assert_eq!(warden_anger_decay(90, 200), 80);
        assert_eq!(brain_activity("villager", 3000), "work");
        assert_eq!(brain_activity("villager", 13000), "rest");
        assert_eq!(brain_activity("piglin", 1000), "hunt");
    }

    #[test]
    fn goal_priorities_and_spawn_caps() {
        assert!(Goal::Flee.priority() < Goal::Panic.priority());
        assert!(Goal::Combat.priority() < Goal::Wander.priority());
        // Combat locks MOVE+TARGET; LOOK stays free for the
        // concurrent LookAt goal (vanilla runs them together).
        assert_eq!(Goal::Combat.flags(), GOAL_MOVE | GOAL_TARGET);
        assert_eq!(Goal::LookAt.flags(), GOAL_LOOK);
        assert_eq!(Goal::Float.flags(), GOAL_JUMP);
        assert_eq!(Goal::Float.priority(), 0);
        let villager = goal_priorities("villager");
        assert_eq!(villager[0], (0, "float"));
        assert!(villager.iter().any(|(_, n)| *n == "work_at_job_site"));
        assert_eq!(spawn_pass_interval(Category::Passive), 400);
        assert_eq!(spawn_pass_interval(Category::Hostile), 1);
        assert_eq!(mob_cap_scaled(Category::Hostile, 289), 70);
        assert_eq!(mob_cap_scaled(Category::Hostile, 289 * 4), 280);
        assert_eq!(mob_cap_scaled(Category::Passive, 10), 10,
                   "never below base cap");
        assert_eq!(despawn_limit(Category::Hostile), 128.0);
        assert_eq!(despawn_limit(Category::WaterAmbient), 64.0);
        assert!(!allowed_in_peaceful("zombie"));
        assert!(!allowed_in_peaceful("ravager"));
        assert!(allowed_in_peaceful("villager"));
        assert!(allowed_in_peaceful("pig"));
    }

    #[test]
    fn horizon_wiring_peaceful_and_illager_target() {
        // Peaceful tick clears neutral piglin/enderman too (Horizon
        // allowed_in_peaceful), not just Hostile category.
        let world = FlatWorld::new();
        let mut mobs: Vec<Mob> = ["piglin", "enderman", "zombie",
                                  "villager", "pig"]
            .iter().enumerate().map(|(i, k)| spawn_mob(
                10 + i as i64, k, [i as f64 * 4.0, 64.0, 0.5],
                0, false, false, None, None)).collect();
        let ctx = TickContext { tick: 1, difficulty: 0,
                                ..Default::default() };
        tick_mobs_single(&mut mobs, &world, &[], &ctx, 0.05);
        assert!(mobs[0].dead && mobs[1].dead && mobs[2].dead,
                "piglin/enderman/zombie cleared on peaceful");
        assert!(!mobs[3].dead && !mobs[4].dead,
                "villager/pig survive peaceful");
        // Illagers hunt villagers with no player around (vanilla).
        let mut mobs = vec![
            spawn_mob(20, "vindicator", [0.5, 64.0, 0.5], 0,
                      false, false, None, None),
            spawn_mob(21, "villager", [6.5, 64.0, 0.5], 0,
                      false, false, None, None),
        ];
        let ctx = TickContext { tick: 2, ..Default::default() };
        tick_mobs_single(&mut mobs, &world, &[], &ctx, 0.05);
        assert_eq!(mobs[0].target, Some(TargetRef::Mob(21)),
                   "vindicator targets the villager");
    }

    #[test]
    fn horizon_wiring_villager_claims_workstation() {
        struct JobWorld;
        impl BlockAccess for JobWorld {
            fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> Cow<'_, str>
            {
                if (x, y, z) == (2, 64, 0) {
                    Cow::Borrowed("minecraft:composter")
                } else if y < 63 {
                    Cow::Borrowed("minecraft:dirt")
                } else if y == 63 {
                    Cow::Borrowed("minecraft:grass_block")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32, _dim: i32)
                -> i32 { 63 }
        }
        let mut mobs = vec![spawn_mob(100, "villager",
                                      [0.5, 64.0, 0.5], 0, false,
                                      false, None, None)];
        assert_eq!(mobs[0].villager.as_ref().unwrap().profession,
                   "none");
        // Work hours; tick aligned with the claim-scan throttle.
        let ctx = TickContext { tick: 100, time_of_day: 3000,
                                ..Default::default() };
        let events = tick_mobs_single(&mut mobs, &JobWorld, &[],
                                      &ctx, 0.05);
        let state = mobs[0].villager.as_ref().unwrap();
        assert_eq!(state.profession, "farmer",
                   "composter claimed -> farmer");
        assert_eq!(state.workstation, Some([2, 64, 0]));
        assert!(!state.offers.is_empty(), "farmer offers built");
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::MobMetadataDirty { id: 100 })),
            "variant rebroadcast requested");
    }

    #[test]
    fn horizon_wiring_raid_driver_end_to_end() {
        let world = FlatWorld::new();
        let player = PlayerView::new(7, [4.5, 64.0, 0.5]);
        let mut mobs = vec![spawn_mob(50, "villager",
                                      [0.5, 64.0, 0.5], 0, false,
                                      false, None, None)];
        let mut raid = Raid::new([0, 64, 0], 0, 1, 0);
        assert!(raid.absorb_omen(0));
        let mut rng = Rng::new(999);
        let mut next = 1000i64;
        let mut waves = 0;
        let mut leaders = 0;
        let mut victory_heroes: Vec<i64> = Vec::new();
        for t in 0..6000u64 {
            let ctx = TickContext { tick: t, difficulty: 1,
                                    ..Default::default() };
            let mut alloc = || { let id = next; next += 1; id };
            let (spawned, actions) = tick_raid(
                &mut raid, &mobs, &[player.clone()], &world, &ctx,
                &mut rng, &mut alloc);
            if !spawned.is_empty() {
                waves += 1;
                assert!(spawned.iter().all(|m|
                    m.tags.contains(RAID_TAG) && !m.dead
                    && m.position[1] >= 64.0),
                    "wave mobs tagged + ground-snapped");
                leaders += spawned.iter().filter(|m|
                    m.tags.contains(RAID_LEADER_TAG)).count();
                mobs.extend(spawned);
                // Simulate the wave being killed before next tick.
                mobs.retain(|m| !m.tags.contains(RAID_TAG));
            }
            for a in actions {
                if let RaidAction::Victory { heroes } = a {
                    victory_heroes = heroes;
                }
            }
            if raid.is_over() {
                break;
            }
        }
        assert_eq!(waves, 3, "easy raid = 3 waves");
        assert_eq!(leaders, 3, "one banner leader per wave");
        assert_eq!(raid.status, RaidStatus::Victory);
        assert_eq!(victory_heroes, vec![7],
                   "nearby player registered as hero");
    }

    #[test]
    fn goal_selector_flag_arbitration() {
        // Horizon GoalSelector: lower priority pre-empts an
        // interruptable holder; a non-interruptable holder
        // (creeper fuse) blocks lower-priority candidates.
        let cand = |goal: Goal, prio: i32, inter: bool| GoalCandidate {
            goal, priority: prio, flags: goal.flags(),
            interruptable: inter, can_use: true, can_continue: true };
        let mut sel = GoalSelector::default();
        sel.tick(&[cand(Goal::Wander, 7, true)]);
        assert!(sel.is_running(Goal::Wander));
        sel.tick(&[cand(Goal::Combat, 4, true),
                   GoalCandidate { can_use: false, ..cand(Goal::Wander, 7, true) }]);
        assert!(sel.is_running(Goal::Combat));
        assert!(!sel.is_running(Goal::Wander), "combat pre-empts wander");
        let mut sel2 = GoalSelector::default();
        sel2.tick(&[cand(Goal::Fuse, 3, false)]);
        sel2.tick(&[cand(Goal::Wander, 7, true),
                    GoalCandidate { can_use: false, ..cand(Goal::Fuse, 3, false) }]);
        assert!(sel2.is_running(Goal::Fuse));
        assert!(!sel2.is_running(Goal::Wander),
                "non-interruptable fuse holds MOVE/LOOK");
        // brain memory expiry
        let mut brain = Brain::default();
        brain.set("nearest_hostile", Some(TargetRef::Mob(9)),
                  Some([1.0, 64.0, 1.0]), 100, 30);
        assert!(brain.get("nearest_hostile", 130).is_some());
        assert!(brain.get("nearest_hostile", 131).is_none());
        brain.forget_outdated(131);
        assert!(brain.memories.is_empty());
    }

    #[test]
    fn neutral_mobs_do_not_auto_aggro_but_defenders_hunt_hostiles() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [4.5, 64.0, 0.5]);
        // Wolf/bee/zombified piglin next to a player: no target.
        for kind in ["wolf", "bee", "zombified_piglin", "polar_bear",
                     "llama", "goat"] {
            let mut mobs = vec![spawn_mob(2, kind, [0.5, 64.0, 0.5],
                                          0, false, false, None, None)];
            run_ticks(&mut mobs, &world, &[player.clone()], 0, 30);
            assert!(mobs[0].target.is_none(),
                    "{kind} must not auto-aggro: {:?}", mobs[0].target);
        }
        // Iron golem acquires the zombie, not the player, and hits it.
        let mut mobs = vec![
            spawn_mob(2, "iron_golem", [0.5, 64.0, 0.5], 0,
                      false, false, None, None),
            spawn_mob(3, "zombie", [5.5, 64.0, 0.5], 0,
                      false, false, None, None),
        ];
        let events = run_ticks(&mut mobs, &world, &[player], 0, 120);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::MobDamage { target_id: 3, .. })),
            "golem damaged the zombie");
        assert!(!events.iter().any(|e| matches!(e,
            EntityEvent::PlayerDamage { cause, .. }
            if cause == "iron_golem")),
            "golem never hit the player");
    }

    #[test]
    fn new_roster_mobs_move_and_fight() {
        let world = FlatWorld::new();
        let player = PlayerView::new(1, [30.5, 64.0, 0.5]);
        // Every def: ticks without panic and (ground mobs) can move.
        for (i, d) in MOB_DEFS.iter().enumerate() {
            let mut mobs = vec![spawn_mob(500 + i as i64, d.name,
                [0.5, 70.0, 0.5], 0, false, false, None, None)];
            run_ticks(&mut mobs, &world, &[player.clone()], 0, 40);
            assert!(mobs[0].position.iter().all(|v| v.is_finite()),
                    "{} finite position", d.name);
        }
        // Phantom swoops toward the player and hits.
        let mut mobs = vec![spawn_mob(2, "phantom", [0.5, 74.0, 0.5],
                                      0, false, false, None, None)];
        let p2 = PlayerView::new(1, [6.5, 64.0, 0.5]);
        let events = run_ticks(&mut mobs, &world, &[p2], 0, 200);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::PlayerDamage { cause, .. }
            if cause == "phantom")),
            "phantom landed a swoop hit: pos={:?} target={:?} goal={:?}",
            mobs[0].position, mobs[0].target, mobs[0].goal);
        // Snow golem throws snowballs at a zombie.
        let mut mobs = vec![
            spawn_mob(2, "snow_golem", [0.5, 64.0, 0.5], 0,
                      false, false, None, None),
            spawn_mob(3, "zombie", [6.5, 64.0, 0.5], 0,
                      false, false, None, None),
        ];
        let events = run_ticks(&mut mobs, &world, &[], 0, 60);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnProjectile { kind, .. }
            if kind == "minecraft:snowball")),
            "snow golem threw a snowball");
        // Warden: calm player ignored, sprinting player angers it.
        let mut mobs = vec![spawn_mob(2, "warden", [0.5, 64.0, 0.5],
                                      0, false, false, None, None)];
        let calm = PlayerView::new(1, [10.5, 64.0, 0.5]);
        run_ticks(&mut mobs, &world, &[calm], 0, 60);
        assert!(mobs[0].target.is_none(), "warden ignores calm player");
        let mut sprinter = PlayerView::new(1, [10.5, 64.0, 0.5]);
        sprinter.sprinting = true;
        run_ticks(&mut mobs, &world, &[sprinter], 60, 120);
        assert!(mobs[0].brain.anger >= 80 || mobs[0].target.is_some(),
                "warden angered by sprinting: {}", mobs[0].brain.anger);
    }

    #[test]
    fn wide_mobs_do_not_path_through_one_wide_gaps() {
        // Wall with a 1-wide gap at z=0; a 0.6-wide zombie paths
        // through, a 1.4-wide spider must go around the ends
        // (or fail), never through the gap cell.
        let mut world = FlatWorld::new();
        for z in -6..=6 {
            if z == 0 { continue; }
            for y in 64..=66 {
                world.walls.insert((5, y, z));
            }
        }
        let narrow = find_path_wide(&world, 0, "zombie", 2, false,
            [0.5, 64.0, 0.5], [10.5, 64.0, 0.5], 0.6).unwrap();
        assert!(narrow.iter().any(|w| w[0] > 5.0),
                "zombie reaches past the wall");
        if let Some(wide) = find_path_wide(&world, 0, "spider", 1,
            false, [0.5, 64.0, 0.5], [10.5, 64.0, 0.5], 1.4)
        {
            assert!(!wide.iter().any(|w|
                (w[0] - 5.5).abs() < 0.6 && w[2].abs() < 1.0),
                "spider path must not use the 1-wide gap: {wide:?}");
        }
        // Smoothing keeps endpoints and shortens open-ground paths.
        let open = FlatWorld::new();
        let p = find_path(&open, 0, "zombie", 2, false,
            [0.5, 64.0, 0.5], [10.5, 64.0, 10.5]).unwrap();
        assert!(p.len() <= 3, "smoothed diagonal: {p:?}");
    }

    #[test]
    fn biome_spawn_tables_cover_new_mobs() {
        use crate::worldgen as wg;
        let names = |v: Vec<(&'static str, i32)>|
            v.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert!(names(spawn_types(0, wg::BIOME_MUSHROOM, 15,
                                  false, false, false))
                .contains(&"mooshroom"));
        assert!(names(spawn_types(0, wg::BIOME_TAIGA, 15,
                                  false, false, false))
                .contains(&"wolf"));
        assert!(names(spawn_types(0, wg::BIOME_SAVANNA, 15,
                                  false, false, false))
                .contains(&"armadillo"));
        assert!(names(spawn_types(0, wg::BIOME_WARM_OCEAN, 15,
                                  false, false, true))
                .contains(&"tropical_fish"));
        assert!(names(spawn_types(0, wg::BIOME_SWAMP, 0,
                                  false, false, false))
                .contains(&"bogged"));
        assert!(names(spawn_types(0, wg::BIOME_PALE_GARDEN, 0,
                                  false, false, false))
                .contains(&"creaking"));
        // every spawn-table name is a real def
        for biome in [wg::BIOME_PLAINS, wg::BIOME_DESERT, wg::BIOME_TAIGA,
                      wg::BIOME_JUNGLE, wg::BIOME_BAMBOO_JUNGLE,
                      wg::BIOME_SNOWY_PLAINS, wg::BIOME_MOUNTAINS,
                      wg::BIOME_SWAMP, wg::BIOME_BEACH, wg::BIOME_BADLANDS,
                      wg::BIOME_MUSHROOM, wg::BIOME_WARM_OCEAN,
                      wg::BIOME_DEEP_OCEAN, wg::BIOME_LUSH_CAVES] {
            for (n, _) in spawn_types(0, biome, 15, false, false, false)
                .into_iter()
                .chain(spawn_types(0, biome, 0, false, false, false))
                .chain(spawn_types(0, biome, 15, false, false, true))
            {
                assert!(mob_def(n).is_some(), "spawn def {n}");
            }
        }
    }
    // ---- 0.7.0 mob AI / death ----

    struct BlockWorld {
        blocks: HashMap<(i32, i32, i32), &'static str>,
    }
    impl BlockWorld {
        fn new(blocks: &[((i32, i32, i32), &'static str)]) -> Self {
            BlockWorld { blocks: blocks.iter().copied().collect() }
        }
    }
    impl BlockAccess for BlockWorld {
        fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            if let Some(b) = self.blocks.get(&(x, y, z)) {
                return Cow::Borrowed(b);
            }
            if y < 63 {
                Cow::Borrowed("minecraft:dirt")
            } else if y == 63 {
                Cow::Borrowed("minecraft:grass_block")
            } else {
                Cow::Borrowed("minecraft:air")
            }
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            63
        }
    }

    fn count_actor_event(events: &[EntityEvent], code: u8) -> usize {
        events.iter().filter(|e| matches!(e,
            EntityEvent::ActorEvent { event, .. } if *event == code))
            .count()
    }

    #[test]
    fn death_sequence_corpse_20_ticks() {
        let world = FlatWorld::new();
        let ctx = night_ctx(100);
        let mut pig = spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0,
                                false, false, None, None);
        let (_, events) = damage_mob(
            &mut pig, 50.0, Some(TargetRef::Player(1)), "melee",
            Some((0.4, 0.0)), &ctx, None);
        assert!(pig.dead && pig.is_corpse() && !pig.is_removable());
        assert_eq!(pig.health, 0.0);
        assert_eq!(pig.health_sync(), (0.0, 0.0, 10.0));
        assert_eq!(count_actor_event(&events, 3), 1,
                   "death event exactly once");
        assert_eq!(events.iter().filter(|e| matches!(e,
            EntityEvent::MobHurt { .. })).count(), 1);
        assert!(!events.iter().any(|e| matches!(e,
            EntityEvent::RemoveMob { .. })),
            "no same-tick RemoveMob: corpse must animate");
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnItem { .. })), "drops at death");
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::MobDied { .. })));
        // Corpse cannot be damaged again.
        let (dealt, ev) = damage_mob(&mut pig, 5.0,
            Some(TargetRef::Player(1)), "melee", None, &ctx, None);
        assert_eq!(dealt, 0.0);
        assert!(ev.is_empty());
        // 19 corpse ticks: still present, no removal.
        let mut mobs = vec![pig];
        let ev = run_ticks(&mut mobs, &world, &[], 101, 19);
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::RemoveMob { .. })));
        assert!(mobs[0].is_corpse());
        // Tick 20: poof + RemoveMob exactly once.
        let ev = run_ticks(&mut mobs, &world, &[], 120, 1);
        assert_eq!(ev.iter().filter(|e| matches!(e,
            EntityEvent::RemoveMob { .. })).count(), 1);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Particle { .. })), "death poof");
        assert!(mobs[0].is_removable());
        let ev = run_ticks(&mut mobs, &world, &[], 121, 5);
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::RemoveMob { .. })), "removal only once");
    }

    #[test]
    fn hurt_dedup_and_health_sync() {
        let ctx = night_ctx(100);
        let mut pig = spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0,
                                false, false, None, None);
        let (_, events) = damage_mob(&mut pig, 4.0,
            Some(TargetRef::Player(1)), "melee", None, &ctx, None);
        assert_eq!(events.iter().filter(|e| matches!(e,
            EntityEvent::MobHurt { .. })).count(), 1);
        assert_eq!(count_actor_event(&events, 2), 0,
                   "duplicate ActorEvent 2 gone");
        assert_eq!(pig.health_sync(), (0.0, 6.0, 10.0));
        assert!(pig.attribute_sync().iter().any(|(n, _, cur, max)|
            *n == "minecraft:health" && *cur == 6.0 && *max == 10.0));
        assert!(pig.brain.has("hurt_by", 100));
    }

    #[test]
    fn mob_melee_knockback_and_brain_targets() {
        let world = FlatWorld::new();
        let mut zombie = spawn_mob(10, "zombie", [0.5, 64.0, 0.5],
                                   0, false, false, None, None);
        let villager = spawn_mob(11, "villager", [1.5, 64.0, 0.5],
                                 0, false, false, None, None);
        zombie.target = Some(TargetRef::Mob(11));
        let mut mobs = vec![zombie, villager];
        let events = run_ticks(&mut mobs, &world, &[], 100, 30);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::MobDamage { knockback: Some(_), .. })),
            "mob-on-mob melee carries knockback");
        assert!(mobs[0].brain.has("attack_target", 129)
                || mobs[0].brain.has("walk_target", 129));
    }

    #[test]
    fn float_goal_runs_concurrently() {
        let world = FlatWorld { walls: HashSet::new(), water: true };
        let pig = spawn_mob(2, "pig", [0.5, 64.0, 0.5], 0,
                            false, false, None, None);
        let player = PlayerView::new(1, [3.5, 64.0, 0.5]);
        let mut mobs = vec![pig];
        run_ticks(&mut mobs, &world, &[player], 100, 3);
        assert!(mobs[0].selector.is_running(Goal::Float),
                "land mob in water runs FloatGoal: {:?}",
                mobs[0].selector.running);
    }

    #[test]
    fn goal_selector_real_can_continue() {
        let mut sel = GoalSelector::default();
        let fuse = GoalCandidate {
            goal: Goal::Fuse, priority: 3,
            flags: Goal::Fuse.flags(), interruptable: false,
            can_use: true, can_continue: true,
        };
        sel.tick(&[fuse]);
        assert!(sel.is_running(Goal::Fuse));
        // Wander cannot pre-empt a continuing fuse.
        let wander = GoalCandidate {
            goal: Goal::Wander, priority: 7,
            flags: Goal::Wander.flags(), interruptable: true,
            can_use: true, can_continue: true,
        };
        sel.tick(&[GoalCandidate { can_continue: true, ..fuse },
                   wander]);
        assert!(sel.is_running(Goal::Fuse));
        assert!(!sel.is_running(Goal::Wander));
        // Fuse defused: it stops and wander starts (previously
        // running goals were fed can_continue=true forever).
        sel.tick(&[GoalCandidate { can_use: false,
                                   can_continue: false, ..fuse },
                   wander]);
        assert!(!sel.is_running(Goal::Fuse));
        assert!(sel.is_running(Goal::Wander));
    }

    #[test]
    fn villager_poi_claim_exclusive_and_sleep() {
        let world = BlockWorld::new(&[
            ((1, 64, 0), "minecraft:white_bed"),
            ((4, 64, 0), "minecraft:bell"),
            ((0, 64, 3), "minecraft:composter"),
        ]);
        let v1 = spawn_mob(20, "villager", [0.5, 64.0, 0.5], 0,
                           false, false, None, None);
        let v2 = spawn_mob(21, "villager", [2.5, 64.0, 0.5], 0,
                           false, false, None, None);
        let mut mobs = vec![v1, v2];
        // Rest time (night ctx): claim POIs, go to bed, sleep.
        run_ticks(&mut mobs, &world, &[], 100, 300);
        let beds: Vec<_> = mobs.iter()
            .filter_map(|m| m.villager.as_ref().and_then(|v| v.bed))
            .collect();
        assert!(!beds.is_empty(), "a villager claimed the bed");
        assert!(beds.len() == 1
                || beds[0] != beds[1],
                "bed claim is exclusive: {beds:?}");
        assert!(mobs.iter().any(|m| m.villager.as_ref()
            .map(|v| v.sleeping).unwrap_or(false)),
            "villager sleeps in claimed bed at rest");
        assert!(mobs.iter().any(|m| m.villager.as_ref()
            .map(|v| v.bell.is_some()).unwrap_or(false)),
            "bell meeting point claimed");
    }

    #[test]
    fn farmer_harvests_and_trade_ui_data() {
        let world = BlockWorld::new(&[
            ((1, 64, 0), "minecraft:wheat"),
            ((1, 63, 0), "minecraft:farmland"),
        ]);
        let mut farmer = spawn_mob(30, "villager", [0.5, 64.0, 0.5],
                                   0, false, false, None, None);
        farmer.villager = Some(VillagerState::new("farmer"));
        let mut mobs = vec![farmer];
        for t in 0..200u64 {
            let ctx = TickContext {
                tick: 100 + t, time_of_day: 3000,
                ..Default::default()
            };
            tick_mobs(&mut mobs, &world, &[], &ctx, 0.05);
        }
        let state = mobs[0].villager.as_ref().unwrap();
        assert!(state.food_level > 0 || state.seeds > 0,
                "farmer harvested: food {} seeds {}",
                state.food_level, state.seeds);
        // Trade UI data: second buy + enchant on book offer.
        let mut lib = spawn_mob(31, "villager", [0.5, 64.0, 0.5],
                                0, false, false, None, None);
        let mut state = VillagerState::new("librarian");
        state.level = 5;
        state.trade_seed = 42;
        state.refresh_offers();
        lib.villager = Some(state);
        let ui = trade_ui_data(&lib, 7).expect("trade data");
        let book = ui.offers.iter()
            .find(|o| o.sell == "minecraft:enchanted_book")
            .expect("enchanted book offer");
        assert_eq!(book.buy_b, Some("minecraft:book"));
        assert!(book.enchant.is_some());
        let idx = book.index;
        let outcome = execute_trade(
            lib.villager.as_mut().unwrap(), idx, 7).unwrap();
        assert_eq!(outcome.buy_b, Some("minecraft:book"));
        assert_eq!(outcome.paid_b, 1);
        assert!(outcome.enchant.is_some());
    }

    #[test]
    fn tame_owner_sit_follow_and_horse_mount() {
        let ctx = night_ctx(100);
        let mut wolf = spawn_mob(40, "wolf", [0.5, 64.0, 0.5], 0,
                                 false, false, None, None);
        let mut player = PlayerView::new(9, [1.5, 64.0, 0.5]);
        player.held_item = Some("minecraft:bone".into());
        for _ in 0..60 {
            if wolf.owner.is_some() {
                break;
            }
            interact_mob(&mut wolf, &player, &ctx);
        }
        assert_eq!(wolf.owner, Some(9), "wolf tamed with owner");
        assert!(wolf.sitting, "tamed wolf sits");
        assert_eq!(wolf.max_health, 40.0);
        // Empty-hand interact toggles sit.
        player.held_item = None;
        interact_mob(&mut wolf, &player, &ctx);
        assert!(!wolf.sitting);
        // Follow-owner teleport when left far behind.
        wolf.position = [40.5, 64.0, 0.5];
        let world = FlatWorld::new();
        let mut mobs = vec![wolf];
        run_ticks(&mut mobs, &world, &[player.clone()], 200, 3);
        assert!(dist(mobs[0].position, player.position) < 4.0,
                "wolf teleported to owner: {:?}",
                mobs[0].position);
        // Horse breaking + saddle + mount.
        let mut horse = spawn_mob(41, "horse", [0.5, 64.0, 0.5],
                                  0, false, false, None, None);
        assert!(horse.max_health >= 15.0
                && horse.max_health <= 30.0);
        player.held_item = None;
        for _ in 0..80 {
            if horse.owner.is_some() {
                break;
            }
            interact_mob(&mut horse, &player, &ctx);
        }
        assert_eq!(horse.owner, Some(9), "horse broken");
        player.held_item = Some("minecraft:saddle".into());
        interact_mob(&mut horse, &player, &ctx);
        assert!(horse.saddled);
        player.held_item = None;
        let (_, events) = interact_mob(&mut horse, &player, &ctx);
        assert_eq!(horse.rider_id, Some(9));
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::Message { text, .. }
            if text.starts_with("velors:mount:"))));
    }

    #[test]
    fn conversions_zombify_drown_cure_lightning() {
        let world = FlatWorld::new();
        // Piglin in the overworld zombifies after 15s.
        let piglin = spawn_mob(50, "piglin", [0.5, 64.0, 0.5], 0,
                               false, false, None, None);
        let mut mobs = vec![piglin];
        let events = run_ticks(&mut mobs, &world, &[], 100, 320);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnMob { kind, .. }
            if kind == "minecraft:zombified_piglin")),
            "piglin zombified");
        // Zombie submerged drowns after 30s.
        let wet = FlatWorld { walls: HashSet::new(), water: true };
        let zombie = spawn_mob(51, "zombie", [0.5, 64.0, 0.5], 0,
                               false, false, None, None);
        let mut mobs = vec![zombie];
        // 600 submerged ticks; surface bobbing pauses the
        // timer, so allow extra wall-clock ticks.
        let events = run_ticks(&mut mobs, &wet, &[], 100, 900);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnMob { kind, .. }
            if kind == "minecraft:drowned")), "zombie drowned");
        // Curing: weakness + golden apple, timer expiry.
        let ctx = night_ctx(100);
        let mut zv = spawn_mob(52, "zombie_villager",
                               [0.5, 64.0, 0.5], 0, false, false,
                               None, None);
        apply_mob_effect(&mut zv, "weakness", 600, &ctx);
        let mut player = PlayerView::new(9, [1.5, 64.0, 0.5]);
        player.held_item = Some("minecraft:golden_apple".into());
        let (ok, _) = interact_mob(&mut zv, &player, &ctx);
        assert!(ok && zv.conversion_ticks > 0, "curing started");
        zv.brain.set("curing", None, Some(zv.position), 100, 2);
        let mut mobs = vec![zv];
        let events = run_ticks(&mut mobs, &world, &[], 200, 10);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnMob { kind, .. }
            if kind == "minecraft:villager")), "cured villager");
        // Lightning conversions.
        let mut pig = spawn_mob(53, "pig", [0.5, 64.0, 0.5], 0,
                                false, false, None, None);
        let events = lightning_strike_mob(&mut pig);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::SpawnMob { kind, .. }
            if kind == "minecraft:zombified_piglin")));
        let mut creeper = spawn_mob(54, "creeper", [0.5, 64.0, 0.5],
                                    0, false, false, None, None);
        lightning_strike_mob(&mut creeper);
        assert!(creeper.charged);
    }

    #[test]
    fn patrol_trader_and_loot_pickup() {
        let world = FlatWorld::new();
        let ctx = TickContext { tick: 100, time_of_day: 3000,
                                ..Default::default() };
        let player = PlayerView::new(9, [0.5, 64.0, 0.5]);
        let mut rng = Rng::new(7);
        let mut next = 1000i64;
        let mut alloc = || { next += 1; next };
        let patrol = patrol_spawn(&[player.clone()], &world, &ctx,
                                  &mut rng, &mut alloc, true);
        assert!(patrol.len() >= 2, "patrol members: {}",
                patrol.len());
        assert!(patrol.iter().any(|m|
            m.tags.contains(RAID_LEADER_TAG)
            && m.armor[0].is_some()), "captain with banner");
        assert!(patrol.iter().all(|m|
            m.tags.contains("velors:patrol")));
        let trader = wandering_trader_spawn(
            &[player], &world, &ctx, &mut rng, &mut alloc, true);
        assert_eq!(trader.len(), 3);
        assert!(trade_ui_data(&trader[0], 9).is_some());
        // Loot pickup: geared zombie upgrades its weapon.
        let mut zombie = spawn_mob(60, "zombie", [0.5, 64.0, 0.5],
                                   0, false, false, None, None);
        zombie.can_pick_up_loot = true;
        zombie.held_item = None;
        let mut mobs = vec![zombie];
        let mut items = vec![ItemEntity::new(
            61, ItemStack::new("minecraft:iron_sword", 1, 0),
            [0.5, 64.0, 0.5], [0.0; 3], 0, 0)];
        let events = mob_loot_pickup(&mut mobs, &mut items, &ctx);
        assert_eq!(mobs[0].held_item.as_deref(),
                   Some("minecraft:iron_sword"));
        assert!(items[0].dead);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::RemoveItem { .. })));
    }

    #[test]
    fn gossip_share_witness_and_hurt() {
        let mut v1 = spawn_mob(70, "villager", [0.5, 64.0, 0.5], 0,
                               false, false, None, None);
        let v2 = spawn_mob(71, "villager", [1.5, 64.0, 0.5], 0,
                           false, false, None, None);
        v1.villager.as_mut().unwrap()
            .add_gossip(9, GossipType::MajorNegative, 25);
        v1.villager.as_mut().unwrap().food_level = 24;
        let mut mobs = vec![v1, v2];
        villager_social_tick(&mut mobs);
        assert!(mobs[1].villager.as_ref().unwrap()
            .reputation(9) < 0, "gossip shared");
        assert_eq!(mobs[1].villager.as_ref().unwrap().food_level,
                   12, "food shared");
        villager_witness_kill(&mut mobs, [0.5, 64.0, 0.5], 0, 12);
        assert!(mobs[0].villager.as_ref().unwrap()
            .reputation(12) < 0, "witness gossip");
        // Hitting a villager records minor-negative gossip.
        let ctx = night_ctx(100);
        let mut v = spawn_mob(72, "villager", [0.5, 64.0, 0.5], 0,
                              false, false, None, None);
        damage_mob(&mut v, 2.0, Some(TargetRef::Player(9)),
                   "melee", None, &ctx, None);
        assert!(v.villager.as_ref().unwrap().reputation(9) < 0);
        assert_eq!(sheep_color_mix(0, 15, &mut Rng::new(1)), 7);
        assert_eq!(sheep_color_mix(14, 14, &mut Rng::new(1)), 14);
    }

    #[test]
    fn mob_072_looting_credit_env_effects_interact() {
        let ctx = night_ctx(1000);
        // Player credit: XP even when the killing blow is a fall
        // shortly after a player hit; none without credit.
        let mut z = spawn_mob(900, "zombie", [0.5, 64.0, 0.5], 0,
                              false, false, None, None);
        damage_mob(&mut z, 1.0, Some(TargetRef::Player(9)),
                   "melee", None, &ctx, None);
        assert!(z.player_credit_until >= 1100);
        let ev = kill_mob(&mut z, None, "fall", &ctx);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::SpawnXp { .. })), "credited XP");
        let mut z2 = spawn_mob(901, "zombie", [0.5, 64.0, 0.5], 0,
                               false, false, None, None);
        let ev2 = kill_mob(&mut z2, None, "fall", &ctx);
        assert!(!ev2.iter().any(|e| matches!(e,
            EntityEvent::SpawnXp { .. })), "no credit, no XP");
        // Looting III raises common-drop totals over many kills.
        let total = |looting: i32| -> i32 {
            let mut sum = 0;
            for i in 0..200 {
                let mut m = spawn_mob(1000 + i, "zombie",
                    [0.5, 64.0, 0.5], 0, false, false, None, None);
                m.looting_level = looting;
                m.player_credit_until = 2000;
                for e in kill_mob(&mut m, None, "melee", &ctx) {
                    if let EntityEvent::SpawnItem { name, count, .. }
                        = e
                    {
                        if name == "minecraft:rotten_flesh" {
                            sum += count;
                        }
                    }
                }
            }
            sum
        };
        assert!(total(3) > total(0) + 100,
                "looting adds drops: {} vs {}", total(3), total(0));

        // Environmental damage: magma underfoot, suffocation,
        // drowning, void.
        struct EnvWorld(&'static str);
        impl BlockAccess for EnvWorld {
            fn block_name(&self, _x: i32, y: i32, _z: i32, _d: i32)
                -> Cow<'_, str>
            {
                if y <= 64 { Cow::Borrowed(self.0) }
                else { Cow::Borrowed("minecraft:air") }
            }
            fn surface_height(&self, _x: i32, _z: i32, _d: i32)
                -> i32 { 63 }
        }
        let hurt_after = |block: &'static str, y: f64| -> f64 {
            let world = EnvWorld(block);
            let mut mobs = vec![spawn_mob(2000, "pig",
                [0.5, y, 0.5], 0, false, false, None, None)];
            let hp0 = mobs[0].health;
            run_ticks(&mut mobs, &world, &[], 2000, 60);
            hp0 - mobs[0].health
        };
        assert!(hurt_after("minecraft:magma_block", 65.0) > 0.0,
                "magma hurts");
        assert!(hurt_after("minecraft:stone", 64.0) > 0.0,
                "suffocation hurts");
        // Drowning needs >300t air; pre-fill air_ticks.
        {
            let world = EnvWorld("minecraft:water");
            let mut mobs = vec![spawn_mob(2001, "pig",
                [0.5, 61.0, 0.5], 0, false, false, None, None)];
            mobs[0].air_ticks = 319;
            let hp0 = mobs[0].health;
            run_ticks(&mut mobs, &world, &[], 3000, 10);
            assert!(mobs[0].health < hp0, "drowning hurts");
        }
        assert!(can_breathe_underwater("cod"));
        assert!(!can_breathe_underwater("pig"));

        // Effects: instant health harms undead, absorption
        // absorbs, fire resistance blocks fire.
        let mut z3 = spawn_mob(2100, "zombie", [0.5, 64.0, 0.5], 0,
                               false, false, None, None);
        let hp = z3.health;
        apply_mob_effect(&mut z3, "instant_health", 0, &ctx);
        assert!(z3.health < hp, "instant health harms undead");
        let mut pig = spawn_mob(2101, "pig", [0.5, 64.0, 0.5], 0,
                                false, false, None, None);
        apply_mob_effect(&mut pig, "absorption", 600, &ctx);
        assert_eq!(pig.absorption, 4.0);
        let hp = pig.health;
        damage_mob(&mut pig, 3.0, None, "melee", None, &ctx, None);
        assert_eq!(pig.health, hp, "absorption absorbed");
        assert_eq!(pig.absorption, 1.0);
        apply_mob_effect(&mut pig, "fire_resistance", 600, &ctx);
        let (dealt, _) = damage_mob(&mut pig, 5.0, None, "fire",
                                    None, &ctx, None);
        assert_eq!(dealt, 0.0, "fire resistance blocks fire");

        // Interact: sheep dye, snow-golem shear once, armadillo
        // brush, mooshroom bowl marker.
        let mut player = PlayerView::new(9, [0.5, 64.0, 1.5]);
        player.held_item = Some("minecraft:red_dye".into());
        let mut sheep = spawn_mob(2200, "sheep", [0.5, 64.0, 0.5],
                                  0, false, false, None, None);
        sheep.sheared = true;
        let (ok, _) = interact_mob(&mut sheep, &player, &ctx);
        assert!(ok && sheep.color == 14 && sheep.sheared,
                "dye keeps sheared state");
        player.held_item = Some("minecraft:shears".into());
        let mut golem = spawn_mob(2201, "snow_golem",
            [0.5, 64.0, 0.5], 0, false, false, None, None);
        let (ok, ev) = interact_mob(&mut golem, &player, &ctx);
        assert!(ok && ev.iter().any(|e| matches!(e,
            EntityEvent::SpawnItem { name, .. }
            if name == "minecraft:carved_pumpkin")));
        let (ok2, _) = interact_mob(&mut golem, &player, &ctx);
        assert!(!ok2, "pumpkin shear only once");
        player.held_item = Some("minecraft:brush".into());
        let mut arm = spawn_mob(2202, "armadillo", [0.5, 64.0, 0.5],
                                0, false, false, None, None);
        let (ok, ev) = interact_mob(&mut arm, &player, &ctx);
        assert!(ok && ev.iter().any(|e| matches!(e,
            EntityEvent::SpawnItem { name, .. }
            if name == "minecraft:armadillo_scute")));
        player.held_item = Some("minecraft:bowl".into());
        let mut moo = spawn_mob(2203, "mooshroom", [0.5, 64.0, 0.5],
                                0, false, false, None, None);
        let (ok, ev) = interact_mob(&mut moo, &player, &ctx);
        assert!(ok && ev.iter().any(|e| matches!(e,
            EntityEvent::Message { text, .. }
            if text.contains("mushroom_stew"))));
    }

    // --- 072 TNT ---
    struct TntWorld {
        blocks: HashMap<(i32, i32, i32), &'static str>,
    }
    impl BlockAccess for TntWorld {
        fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            if let Some(n) = self.blocks.get(&(x, y, z)) {
                return Cow::Borrowed(n);
            }
            if y <= 63 {
                Cow::Borrowed("minecraft:stone")
            } else {
                Cow::Borrowed("minecraft:air")
            }
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            63
        }
    }

    #[test]
    fn tnt_072_fuse_80_then_explodes_with_animation_events() {
        let world = FlatWorld::new();
        let mut mobs = vec![prime_tnt_entity(
            10, [0.5, 64.0, 0.5], 0, TNT_FUSE_TICKS, 0.0, None)];
        assert_eq!(mobs[0].fuse, 80);
        assert!((mobs[0].velocity[1] - 0.2).abs() < 1e-9, "prime hop");
        // Metadata at spawn: ignited flag, fuse remaining, scale 1.
        let meta = metadata_map(&mobs[0].actor_state().metadata);
        assert!(meta.contains_key(&55), "fuse key");
        assert!(meta.contains_key(&38), "scale key");
        let flags = {
            let mut r = crate::codec::Reader::new(&meta[&0].1);
            r.varint().unwrap()
        };
        assert!(flags & (1 << 10) != 0, "IGNITED flag set");
        // 79 ticks: still burning, smoke every tick, no explosion.
        let ev = run_ticks(&mut mobs, &world, &[], 0, 79);
        assert!(!mobs[0].dead);
        assert_eq!(mobs[0].fuse, 1);
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::Explode { .. })), "no early explosion");
        let smoke = ev.iter().filter(|e| matches!(e,
            EntityEvent::Particle { name, .. }
            if name == TNT_SMOKE_PARTICLE)).count();
        assert_eq!(smoke, 79, "smoke wisp every fuse tick");
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::MobMetadataDirty { .. })),
            "metadata sync for flash/scale");
        // Scale pulsation is live in the last 10 ticks.
        assert!(tnt_anim_scale(1) > 1.19);
        assert_eq!(tnt_anim_scale(10), 1.0);
        assert!(tnt_flash_on(80) && !tnt_flash_on(75));
        // Tick 80: RemoveMob then Explode power 4.
        let ev = run_ticks(&mut mobs, &world, &[], 79, 1);
        assert!(mobs[0].dead && mobs[0].is_removable());
        let rm = ev.iter().position(|e| matches!(e,
            EntityEvent::RemoveMob { id: 10 })).unwrap();
        let ex = ev.iter().position(|e| matches!(e,
            EntityEvent::Explode { power, griefing: true, .. }
            if *power == TNT_POWER)).unwrap();
        assert!(rm < ex, "actor removed before explosion burst");
    }

    #[test]
    fn tnt_072_motion_gravity_bounce_and_chain_fuse_spawn() {
        let world = FlatWorld::new();
        // Dropped from height: falls, lands on ground top y=64.
        let mut mobs = vec![spawn_mob(11, "tnt", [0.5, 70.0, 0.5],
                                      0, false, false, None, None)];
        run_ticks(&mut mobs, &world, &[], 0, 40);
        assert!((mobs[0].position[1] - 64.0).abs() < 0.05,
                "settles on ground: {}", mobs[0].position[1]);
        assert!(mobs[0].on_ground);
        // Chain fuse via size (SpawnMob path): 10..=29 honoured.
        let chained = spawn_mob(12, "tnt", [0.5, 64.0, 0.5],
                                0, false, false, Some(17), None);
        assert_eq!(chained.fuse, 17);
        let mut rng = Rng::new(42);
        for _ in 0..200 {
            let f = tnt_chain_fuse(&mut rng);
            assert!((10..=29).contains(&f), "chain fuse {}", f);
        }
        // Primed TNT takes no damage (only pushed).
        let mut t = chained;
        let ctx = TickContext::default();
        let (dealt, _) = damage_mob(&mut t, 50.0, None, "explosion",
                                    None, &ctx, None);
        assert_eq!(dealt, 0.0);
        assert!(!t.dead);
    }

    #[test]
    fn tnt_072_explosion_chain_primes_and_shields() {
        // TNT block next to the blast chain-primes; obsidian
        // survives; stone behind obsidian survives; drops decay.
        let mut blocks = HashMap::new();
        blocks.insert((2, 64, 0), "minecraft:tnt");
        blocks.insert((-2, 64, 0), "minecraft:obsidian");
        blocks.insert((-3, 64, 0), "minecraft:stone");
        blocks.insert((0, 64, 2), "minecraft:dirt");
        let world = TntWorld { blocks };
        let ctx = TickContext::default();
        let mut rng = Rng::new(7);
        let mut mobs: Vec<Mob> = Vec::new();
        let player = PlayerView::new(1, [3.5, 64.0, 0.5]);
        let ev = explode(&mut mobs, &[player], &world,
                         [0.5, 64.5, 0.5], TNT_POWER, 0, true, None,
                         &ctx, &mut rng);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Sound { name, .. } if name == EXPLOSION_SOUND)));
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Particle { name, .. }
            if name == EXPLOSION_PARTICLE)));
        // Chain prime, not a drop.
        let chain: Vec<i32> = ev.iter().filter_map(|e| match e {
            EntityEvent::SpawnMob { kind, size, .. }
                if kind == "minecraft:tnt" => *size,
            _ => None,
        }).collect();
        assert_eq!(chain.len(), 1, "one chain-primed TNT: {:?}", chain);
        assert!((10..=29).contains(&chain[0]));
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::SpawnItem { name, .. }
            if name == "minecraft:tnt")), "TNT never drops");
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Sound { name, .. }
            if name == TNT_PRIME_SOUND)), "chain hiss");
        // Obsidian + shielded stone not destroyed.
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::SetBlock { x: -2, y: 64, z: 0, .. })));
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::SetBlock { x: -3, y: 64, z: 0, .. })));
        // Player in range takes explosion damage.
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::PlayerDamage { cause, amount, .. }
            if cause == "explosion" && *amount > 1.0)));
        assert_eq!(explosion_drop_chance(4.0), 0.25);
        assert!(blast_resistance("minecraft:obsidian") > 1000.0);
        assert!(blast_resistance("minecraft:bedrock").is_infinite());
    }

    #[test]
    fn tnt_072_underwater_no_block_damage() {
        let mut blocks = HashMap::new();
        blocks.insert((0, 64, 0), "minecraft:water");
        blocks.insert((0, 65, 0), "minecraft:water");
        let world = TntWorld { blocks };
        let mut mobs = vec![prime_tnt_entity(
            13, [0.5, 64.0, 0.5], 0, 1, 0.0, None)];
        let ev = run_ticks(&mut mobs, &world, &[], 0, 1);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Explode { griefing: false, .. })),
            "underwater TNT: damage only, no crater");
    }
    #[test]
    fn breeze_creaking_wave2_b() {
        assert_eq!(mob_fall_damage("breeze", 30.0, "minecraft:stone"),
                   0.0);
        assert!(wind_burst_toggleable("minecraft:oak_door"));
        assert!(wind_burst_toggleable("minecraft:lever"));
        assert!(!wind_burst_toggleable("minecraft:iron_door"));
        assert!(!wind_burst_toggleable("minecraft:iron_trapdoor"));
        let mut rng = Rng::new(7);
        let world = FlatWorld::new();
        let ctx = night_ctx(0);
        let mut mobs = vec![spawn_mob(
            1, "breeze", [0.5, 65.0, 0.5], 0, false, false,
            None, None)];
        let hp = mobs[0].health;
        let ev = explode(&mut mobs, &[], &world, [0.5, 65.0, 0.5],
                         -3.0, 0, false, None, &ctx, &mut rng);
        assert_eq!(mobs[0].health, hp,
                   "wind burst deals no damage");
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Sound { name, .. }
            if name.contains("wind_burst"))));
        // Unlinked creaking takes damage; heart-linked does not
        // and asks the server for resin once per cooldown.
        let mut c = spawn_mob(2, "creaking", [0.5, 65.0, 0.5], 0,
                              false, false, None, None);
        let (dealt, _) = damage_mob(
            &mut c, 10.0, Some(TargetRef::Player(9)), "player",
            None, &ctx, Some(&world));
        assert_eq!(dealt, 10.0);
        let mut c2 = spawn_mob(3, "creaking", [0.5, 65.0, 0.5], 0,
                               false, false, None, None);
        link_creaking_heart(&mut c2, [5, 64, 5]);
        assert_eq!(creaking_heart_pos(&c2), Some([5, 64, 5]));
        let hp2 = c2.health;
        let (dealt, ev) = damage_mob(
            &mut c2, 10.0, Some(TargetRef::Player(9)), "player",
            None, &ctx, Some(&world));
        assert_eq!(dealt, 0.0);
        assert_eq!(c2.health, hp2);
        assert!(ev.iter().any(|e| matches!(e,
            EntityEvent::Message { text, .. }
            if text == "velors:creaking_hit:5,64,5")),
            "resin marker");
        let (_, ev) = damage_mob(
            &mut c2, 10.0, Some(TargetRef::Player(9)), "player",
            None, &ctx, Some(&world));
        assert!(!ev.iter().any(|e| matches!(e,
            EntityEvent::Message { .. })),
            "resin cooldown suppresses second marker");
        // Resin spots on free faces of pale logs near the heart.
        struct PaleWorld;
        impl BlockAccess for PaleWorld {
            fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> Cow<'_, str>
            {
                if (x, y, z) == (5, 64, 5) {
                    Cow::Borrowed("minecraft:creaking_heart")
                } else if x == 5 && z == 5 && (62..=66).contains(&y) {
                    Cow::Borrowed("minecraft:pale_oak_log")
                } else if y < 60 {
                    Cow::Borrowed("minecraft:stone")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32, _dim: i32)
                -> i32 { 63 }
        }
        let spots = creaking_resin_spots(
            &PaleWorld, 0, [5, 64, 5], &mut rng);
        assert!((2..=3).contains(&spots.len()),
                "resin spots {:?}", spots);
        assert!(spots.iter().all(|(_, bits)| *bits != 0));
        // Iron golem village rule boundaries (Bedrock).
        assert!(iron_golem_village_spawn(20, 10, 0.75, 1.0, 0, 0.0));
        assert!(!iron_golem_village_spawn(19, 10, 1.0, 1.0, 0, 0.0));
        assert!(!iron_golem_village_spawn(20, 10, 0.74, 1.0, 0, 0.0));
        assert!(!iron_golem_village_spawn(20, 10, 1.0, 0.99, 0, 0.0));
        assert!(!iron_golem_village_spawn(30, 10, 1.0, 1.0, 1, 0.0));
    }

    #[test]
    fn trade_price_wave2_b() {
        let mut offer = TradeOffer {
            level: 1, buy: "minecraft:paper", buy_count: 24,
            buy_b: None, buy_b_count: 0,
            sell: "minecraft:emerald", sell_count: 1,
            enchant: None, uses: 0, max_uses: 16, villager_xp: 2,
            price_multiplier: 0.05, demand: 0,
        };
        assert_eq!(offer.price(0), 24);
        offer.demand = 10;
        assert_eq!(offer.price(0), 36, "demand surcharge");
        assert_eq!(offer.price(-100), 36,
                   "Bedrock negative reputation never surcharges");
        assert_eq!(offer.price(100), 31, "reputation discount");
        offer.demand = 0;
        assert_eq!(offer.price_with_hero(0, 1), 17);
        assert_eq!(offer.price_with_hero(0, 5), 11);
        let trader = VillagerState::new("wandering_trader");
        assert!(trader.offers.iter().any(
            |o| o.sell == "minecraft:pale_oak_sapling"));
        assert!(trader.offers.iter().any(
            |o| o.sell == "minecraft:open_eyeblossom"));
    }

}
