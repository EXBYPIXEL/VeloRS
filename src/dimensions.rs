//! Dimensions (Nether + End) and nether portals.
//!
//! Generation follows the staged approach used by Nukkit /
//! PowerNukkitX (biome map -> terrain -> features/population),
//! rewritten in Rust from the algorithms and vanilla parameters,
//! not copied code: nether height 0..127 with 5-layer bedrock
//! floor/ceiling, lava sea at y31, biome-independent cavern terrain
//! (3D density carving) whose surface material/features come from
//! the five nether biomes; end height 0..255, main island, ~1000
//! block void ring, outer highland/midland/barren islands plus
//! small islands between them (Bedrock reports one End biome).
//!
//! Nether: height 0..127, bedrock floor/ceiling, lava sea y31, five
//! biomes, procedural fortress, bastion templates. End: main island
//! with 10 obsidian pillars / exit portal / spawn platform / gateway,
//! ~900-block void gap, outer islands with chorus + end city
//! templates. Chunk generation returns the same `ChunkData` layout as
//! the overworld (blocks indexed by y in [-64, 319]; dimension content
//! occupies y 0..127 / 0..255) and LevelChunk payloads/packets reuse
//! worldgen's paletted-storage encoding, matching Python
//! `dimension_chunk_payload` byte-for-byte (verified by FNV hash
//! against CPython for nether (0,0) and end (0,0)).
//!
//! Portal mechanics are pure functions: the caller supplies a
//! block-name lookup and applies the returned placements, instead of
//! Python's global WORLD_BLOCKS / CREATED_PORTALS mutation.

use crate::codec::Writer;
use crate::registry::{air_hash, registry, StateValue};
use crate::structures::{
    cached_structure_chunk, place_template, template_names, template_size,
    PlaceOpts,
};
use crate::worldgen::{
    biome_storage_into, paletted_storage_into, seed_mix, Bounds,
    ChunkData, Gen, Overlay, PyRandom,
    SeedPart, MIN_Y, PK_LEVEL_CHUNK, SUBCHUNKS,
};
use dashmap::DashMap;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

pub const DIM_OVERWORLD: i32 = 0;
pub const DIM_NETHER: i32 = 1;
pub const DIM_END: i32 = 2;

pub const BIOME_HELL: i32 = 8; // nether wastes
pub const BIOME_THE_END: i32 = 9;
pub const BIOME_SOULSAND_VALLEY: i32 = 178;
pub const BIOME_CRIMSON_FOREST: i32 = 179;
pub const BIOME_WARPED_FOREST: i32 = 180;
pub const BIOME_BASALT_DELTAS: i32 = 181;
pub const NETHER_BIOMES: [i32; 5] = [
    BIOME_HELL, BIOME_SOULSAND_VALLEY, BIOME_CRIMSON_FOREST,
    BIOME_WARPED_FOREST, BIOME_BASALT_DELTAS,
];

pub const NETHER_LAVA_LEVEL: i32 = 31;
pub const END_SPAWN_PLATFORM: (i32, i32, i32) = (100, 49, 0);
pub const END_EXIT_PORTAL_Y: i32 = 64;

/// (x, z, radius, top_y, caged) wiki positions/tops.
pub const END_PILLARS: [(i32, i32, i32, i32, bool); 10] = [
    (42, 0, 3, 76, false), (33, 24, 4, 79, false),
    (12, 39, 5, 82, false), (-12, 39, 6, 85, false),
    (-33, 24, 3, 88, false), (-42, 0, 4, 91, true),
    (-33, -24, 5, 94, false), (-12, -39, 6, 97, false),
    (12, -39, 3, 100, false), (33, -24, 4, 103, true),
];

/// Facing: 0 down, 1 up, 2 north, 3 south, 4 west, 5 east.
pub const FACE_OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0),
];

fn dim_rt_cache() -> &'static DashMap<String, i32> {
    static CACHE: OnceLock<DashMap<String, i32>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `_dim_rt`: default runtime id (hash for unregistered names,
/// no stone fallback unlike overworld `_put`).
pub fn dim_rt(name: &str) -> i32 {
    if let Some(rt) = dim_rt_cache().get(name) {
        return *rt;
    }
    let rt = registry().runtime_id(name, &[]);
    dim_rt_cache().insert(name.to_string(), rt);
    rt
}

/// Python `_dim_put`: bounds + y 0..=255 checked overlay write.
pub fn dim_put(overlay: &mut Overlay, bounds: Bounds,
               x: i32, y: i32, z: i32, name: &str) {
    if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
         && (0..=255).contains(&y))
    {
        return;
    }
    overlay.insert((x, y, z), dim_rt(name));
}

/// Python `_dim_put` with plain states.
pub fn dim_put_states(overlay: &mut Overlay, bounds: Bounds,
                      x: i32, y: i32, z: i32, name: &str,
                      states: &[(String, StateValue)]) {
    if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
         && (0..=255).contains(&y))
    {
        return;
    }
    overlay.insert((x, y, z), registry().runtime_id(name, states));
}

// ---------------------------------------------------------------------------
// Nether biomes + columns (Python `nether_biome_at`, `_nether_column`)
// ---------------------------------------------------------------------------

/// (biome, temperature, humidity, bias): vanilla nether biome
/// selection is a nearest-point climate lookup; the bias keeps
/// nether wastes the most common biome, as in vanilla.
// Vanilla nether biome parameter points (temperature, humidity):
// wastes (0,0), soul sand valley (-0.5,0), crimson forest (0.4,0),
// warped forest (0,0.5), basalt deltas (-0.5,-0.5). The bias keeps
// nether wastes most common, as in vanilla.
const NETHER_BIOME_POINTS: [(i32, f64, f64, f64); 5] = [
    (BIOME_HELL, 0.0, 0.0, -0.06),
    (BIOME_SOULSAND_VALLEY, -0.5, 0.0, 0.0),
    (BIOME_CRIMSON_FOREST, 0.4, 0.0, 0.0),
    (BIOME_WARPED_FOREST, 0.0, 0.5, 0.02),
    (BIOME_BASALT_DELTAS, -0.5, -0.5, 0.02),
];

fn nether_biome_cache() -> &'static DashMap<(i32, i32, i64), i32> {
    static CACHE: OnceLock<DashMap<(i32, i32, i64), i32>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Nearest biome in (temperature, humidity) space, sampled on a
/// 4-block quart grid like vanilla biome noise.
pub fn nether_biome_at(gen: &Gen, x: i32, z: i32) -> i32 {
    let key = (x.div_euclid(4), z.div_euclid(4), gen.seed);
    if let Some(b) = nether_biome_cache().get(&key) {
        return *b;
    }
    if nether_biome_cache().len() > 16384 {
        nether_biome_cache().clear();
    }
    let (qx, qz) = (key.0 * 4, key.1 * 4);
    let temp = gen.fbm(qx as f64, qz as f64,
                       &[(256.0, 1.0), (128.0, 0.5)], 501) * 1.7;
    let humid = gen.fbm(qx as f64, qz as f64,
                        &[(256.0, 1.0), (128.0, 0.5)], 502) * 1.7;
    let mut best = BIOME_HELL;
    let mut best_dist = f64::INFINITY;
    for (candidate, bt, bh, bias) in NETHER_BIOME_POINTS {
        let dist = (temp - bt).powi(2) + (humid - bh).powi(2) + bias;
        if dist < best_dist {
            best = candidate;
            best_dist = dist;
        }
    }
    nether_biome_cache().insert(key, best);
    best
}

/// (floor_y, ceiling_y, biome, pillar) for one nether column.
pub type NetherColumn = (i32, i32, i32, bool);

fn nether_column_cache()
    -> &'static DashMap<(i32, i32, i64), NetherColumn>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i64), NetherColumn>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

pub fn nether_column(gen: &Gen, x: i32, z: i32) -> NetherColumn {
    let key = (x, z, gen.seed);
    if let Some(col) = nether_column_cache().get(&key) {
        return *col;
    }
    if nether_column_cache().len() > 16384 {
        nether_column_cache().clear();
    }
    let biome = nether_biome_at(gen, x, z);
    let mut floor = 36.0 + gen.fbm(x as f64, z as f64,
                                   &[(96.0, 1.0), (32.0, 0.4)], 511) * 30.0;
    if biome == BIOME_SOULSAND_VALLEY {
        floor = 33.0 + (floor - 36.0) * 0.55;
    } else if biome == BIOME_BASALT_DELTAS {
        floor += gen.hash2(x.div_euclid(3), z.div_euclid(3), 513) * 4.0;
    }
    let floor = floor.clamp(14.0, 74.0) as i32;
    let ceiling = 102.0 + gen.fbm(x as f64, z as f64,
                                  &[(96.0, 1.0), (32.0, 0.4)], 512) * 18.0;
    let ceiling = ceiling.min(120.0).max((floor + 18) as f64) as i32;
    let pillar = gen.fbm(x as f64, z as f64, &[(56.0, 1.0)], 514) > 0.52;
    let col = (floor, ceiling, biome, pillar);
    nether_column_cache().insert(key, col);
    col
}

/// Columns of a nether chunk, index lx*16+lz.
pub fn nether_columns(gen: &Gen, cx: i32, cz: i32) -> Vec<NetherColumn> {
    let mut cols = Vec::with_capacity(256);
    for lx in 0..16 {
        for lz in 0..16 {
            cols.push(nether_column(gen, cx * 16 + lx, cz * 16 + lz));
        }
    }
    cols
}

/// Smooth 3D value noise in [-1, 1] (trilinear hash lattice),
/// the density field that carves nether caverns/overhangs the way
/// vanilla's 3D density functions do, instead of a pure heightmap.
pub fn noise3(gen: &Gen, x: f64, y: f64, z: f64, salt: i32) -> f64 {
    fn fade(t: f64) -> f64 { t * t * (3.0 - 2.0 * t) }
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (xf, yf, zf) = (x - xi, y - yi, z - zi);
    let (u, v, w) = (fade(xf), fade(yf), fade(zf));
    let h = |dx: i32, dy: i32, dz: i32| {
        gen.hash3(xi as i32 + dx, yi as i32 + dy, zi as i32 + dz, salt)
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    lerp(
        lerp(lerp(h(0,0,0), h(1,0,0), u), lerp(h(0,1,0), h(1,1,0), u), v),
        lerp(lerp(h(0,0,1), h(1,0,1), u), lerp(h(0,1,1), h(1,1,1), u), v),
        w)
}

/// Top of the cavern floor, lava-aware.
pub fn nether_surface_height(gen: &Gen, x: i32, z: i32) -> i32 {
    nether_column(gen, x, z).0.max(NETHER_LAVA_LEVEL)
}

/// Python `_nether_terrain_name`.
pub fn nether_terrain_name(gen: &Gen, x: i32, y: i32, z: i32,
                           col: Option<NetherColumn>) -> &'static str {
    if !(0..=127).contains(&y) {
        return "minecraft:air";
    }
    if y == 0 || y == 127 {
        return "minecraft:bedrock";
    }
    if y <= 4 && gen.hash3(x, y, z, 601) > y as f64 * 0.55 - 1.4 {
        return "minecraft:bedrock";
    }
    if y >= 123
        && gen.hash3(x, y, z, 602) > (127 - y) as f64 * 0.55 - 1.4
    {
        return "minecraft:bedrock";
    }
    let (floor, ceiling, biome, pillar) =
        col.unwrap_or_else(|| nether_column(gen, x, z));
    // 3D density carving: pockets/overhangs inside the solid mass
    // and rock shelves jutting into the cavern, strongest away from
    // the floor/ceiling surfaces so spawn heights stay sane.
    let density = noise3(gen, x as f64 / 24.0, y as f64 / 18.0,
                         z as f64 / 24.0, 615)
        + 0.5 * noise3(gen, x as f64 / 9.0, y as f64 / 7.0,
                       z as f64 / 9.0, 616);
    let carved = !pillar && y > 6 && y < 121
        && ((y < floor - 3 && density > 0.95)
            || (y > ceiling + 3 && density > 0.95));
    if carved {
        return if y <= NETHER_LAVA_LEVEL {
            "minecraft:lava"
        } else {
            "minecraft:air"
        };
    }
    let shelf = !pillar && y > floor + 6 && y < ceiling - 6
        && density < -1.25;
    if y <= floor || y >= ceiling || pillar || shelf {
        if y == floor && !pillar {
            match biome {
                BIOME_CRIMSON_FOREST => {
                    return if gen.hash2(x, z, 603) > -0.55 {
                        "minecraft:crimson_nylium"
                    } else {
                        "minecraft:netherrack"
                    };
                }
                BIOME_WARPED_FOREST => {
                    return if gen.hash2(x, z, 603) > -0.55 {
                        "minecraft:warped_nylium"
                    } else {
                        "minecraft:netherrack"
                    };
                }
                BIOME_SOULSAND_VALLEY => {
                    return if gen.hash2(x, z, 604) > -0.2 {
                        "minecraft:soul_sand"
                    } else {
                        "minecraft:soul_soil"
                    };
                }
                BIOME_BASALT_DELTAS => {
                    return if gen.hash2(x, z, 605) > -0.3 {
                        "minecraft:basalt"
                    } else {
                        "minecraft:blackstone"
                    };
                }
                _ => {
                    // nether wastes: gravel / soul sand near the lava
                    if floor <= NETHER_LAVA_LEVEL + 3 {
                        let h = gen.hash2(x.div_euclid(4),
                                          z.div_euclid(4), 606);
                        if h > 0.45 {
                            return "minecraft:gravel";
                        }
                        if h < -0.55 {
                            return "minecraft:soul_sand";
                        }
                    }
                    return "minecraft:netherrack";
                }
            }
        }
        if biome == BIOME_BASALT_DELTAS && y <= floor {
            return if (y / 3) % 2 == 0 {
                "minecraft:basalt"
            } else {
                "minecraft:blackstone"
            };
        }
        if biome == BIOME_SOULSAND_VALLEY && floor - 3 <= y && y < floor {
            return "minecraft:soul_soil";
        }
        if gen.hash2(x.div_euclid(4) + (y / 8) * 57,
                     z.div_euclid(4) - (y / 8) * 31, 607) > 0.78
        {
            return "minecraft:blackstone";
        }
        // Hidden lava: rare single lava blocks buried in netherrack
        // (vanilla terrain feature), never touching the cavern.
        if y < floor - 2 && y > 8
            && gen.hash3(x, y, z, 617) > 0.9985
        {
            return "minecraft:lava";
        }
        return "minecraft:netherrack";
    }
    if y <= NETHER_LAVA_LEVEL {
        return "minecraft:lava";
    }
    "minecraft:air"
}

// ---------------------------------------------------------------------------
// End terrain (Python `_end_column`)
// ---------------------------------------------------------------------------

/// (top_y, bottom_y) of end stone; top_y = -1 is void.
pub type EndColumn = (i32, i32);

fn end_column_cache() -> &'static DashMap<(i32, i32, i64), EndColumn> {
    static CACHE: OnceLock<DashMap<(i32, i32, i64), EndColumn>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

pub fn end_column(gen: &Gen, x: i32, z: i32) -> EndColumn {
    let key = (x, z, gen.seed);
    if let Some(col) = end_column_cache().get(&key) {
        return *col;
    }
    if end_column_cache().len() > 16384 {
        end_column_cache().clear();
    }
    let r = (x as f64).hypot(z as f64);
    let col = if r < 62.0 {
        let t = r / 62.0;
        let mut top = 64.0 - t * t * 12.0
            + gen.fbm(x as f64, z as f64, &[(32.0, 2.0), (16.0, 1.0)], 711);
        if r < 9.0 {
            top = 63.0; // flat arena around the exit portal
        }
        let thick = 4.0 + 20.0 * (1.0 - t * t);
        (top as i32, (top - thick) as i32)
    } else if r < 1000.0 {
        (-1, 0) // the void ring around the main island
    } else {
        let n = gen.fbm(x as f64, z as f64,
                        &[(180.0, 1.0), (90.0, 0.5), (45.0, 0.25)], 701);
        if n <= 0.02 {
            // Small end islands: tiny floating rocks in the void
            // between the large outer islands.
            let s = gen.fbm(x as f64, z as f64,
                            &[(36.0, 1.0), (18.0, 0.5)], 702);
            if s > 0.62 {
                let top = 52.0 + (s - 0.62) * 30.0;
                (top as i32, (top - 3.0 - (s - 0.62) * 12.0) as i32)
            } else {
                (-1, 0)
            }
        } else if n <= 0.16 {
            (-1, 0)
        } else {
            let top = (58.0 + (n - 0.16) * 70.0
                + gen.fbm(x as f64, z as f64,
                          &[(32.0, 3.0), (16.0, 1.5)], 712))
                .clamp(40.0, 96.0);
            let thick = 3.0 + (n - 0.16) * 45.0;
            (top as i32, (top - thick) as i32)
        }
    };
    end_column_cache().insert(key, col);
    col
}

/// Columns of an end chunk, index lx*16+lz.
pub fn end_columns(gen: &Gen, cx: i32, cz: i32) -> Vec<EndColumn> {
    let mut cols = Vec::with_capacity(256);
    for lx in 0..16 {
        for lz in 0..16 {
            cols.push(end_column(gen, cx * 16 + lx, cz * 16 + lz));
        }
    }
    cols
}

pub fn end_surface_height(gen: &Gen, x: i32, z: i32) -> i32 {
    end_column(gen, x, z).0
}

/// Python `_end_terrain_name`.
pub fn end_terrain_name(gen: &Gen, x: i32, y: i32, z: i32,
                        col: Option<EndColumn>) -> &'static str {
    if !(0..=255).contains(&y) {
        return "minecraft:air";
    }
    let (top, bottom) = col.unwrap_or_else(|| end_column(gen, x, z));
    if top >= 0 && bottom <= y && y <= top {
        "minecraft:end_stone"
    } else {
        "minecraft:air"
    }
}

// ---------------------------------------------------------------------------
// Decoration (Python `_nether_fungus_tree`, `_nether_decorate`,
// `_chorus_tree`, `_end_decorate`)
// ---------------------------------------------------------------------------

fn nether_fungus_tree(overlay: &mut Overlay, bounds: Bounds,
                      x: i32, y: i32, z: i32, kind: &str,
                      rng: &mut PyRandom) {
    let stem = format!("minecraft:{}_stem", kind);
    let cap = if kind == "crimson" {
        "minecraft:nether_wart_block"
    } else {
        "minecraft:warped_wart_block"
    };
    let height = rng.randint(5, 10);
    for dy in 0..height {
        dim_put(overlay, bounds, x, y + dy, z, &stem);
        if dy >= height - 3 {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if rng.random() < 0.5 {
                    dim_put(overlay, bounds, x + dx, y + dy, z + dz,
                            &stem);
                }
            }
        }
    }
    let top = y + height;
    for dy in 0..3i32 {
        let radius: i32 = if dy < 2 { 2 } else { 1 };
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx == 0 && dz == 0 && dy == 0 {
                    continue;
                }
                if dx.abs() == radius && dz.abs() == radius
                    && rng.random() < 0.6
                {
                    continue;
                }
                let block = if rng.random() < 0.12 {
                    "minecraft:shroomlight"
                } else {
                    cap
                };
                dim_put(overlay, bounds, x + dx, top + dy, z + dz, block);
            }
        }
    }
    let vine = if kind == "crimson" {
        "minecraft:weeping_vines"
    } else {
        "minecraft:twisting_vines"
    };
    for _i in 0..rng.randint(2, 5) {
        let vx = x + rng.randint(-2, 2);
        let vz = z + rng.randint(-2, 2);
        let length = rng.randint(2, 6);
        for dy in 0..length {
            dim_put(overlay, bounds, vx, top - 1 - dy, vz, vine);
        }
    }
}

fn nether_decorate(overlay: &mut Overlay, bounds: Bounds,
                   cx: i32, cz: i32, gen: &Gen) {
    let mut rng = PyRandom::new(seed_mix(
        gen.seed,
        &[SeedPart::Str("nether_decor"), SeedPart::Int(cx as i64),
          SeedPart::Int(cz as i64)],
    ));
    let cols = nether_columns(gen, cx, cz);
    // ores: quartz + gold veins, ancient debris (buried, y8..22)
    for (ore, veins, size, y_lo, y_hi) in [
        ("minecraft:quartz_ore", 16, 7, 10, 117),
        ("minecraft:nether_gold_ore", 10, 6, 10, 117),
        // Ancient debris: one larger buried vein + one small vein.
        ("minecraft:ancient_debris", 1, 3, 8, 22),
        ("minecraft:ancient_debris", 1, 2, 8, 22),
    ] {
        for _v in 0..veins {
            let vx = cx * 16 + rng.randint(0, 15);
            let vz = cz * 16 + rng.randint(0, 15);
            let vy = rng.randint(y_lo, y_hi);
            for _b in 0..rng.randint(1, size) {
                let x = vx + rng.randint(-1, 1);
                let y = (vy + rng.randint(-1, 1)).clamp(5, 122);
                let z = vz + rng.randint(-1, 1);
                if nether_terrain_name(gen, x, y, z, None)
                    != "minecraft:netherrack"
                {
                    continue;
                }
                if ore == "minecraft:ancient_debris"
                    && [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0),
                        (0, 0, 1), (0, 0, -1)]
                        .iter()
                        .any(|&(dx, dy, dz)| {
                            nether_terrain_name(gen, x + dx, y + dy,
                                                z + dz, None)
                                == "minecraft:air"
                        })
                {
                    continue; // debris never generates touching air
                }
                dim_put(overlay, bounds, x, y, z, ore);
            }
        }
    }
    // glowstone clusters hanging from the ceiling
    for _i in 0..rng.randint(2, 6) {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let ceiling = cols[(lx * 16 + lz) as usize].1;
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in 0..rng.randint(1, 3) {
                    if rng.random() < 0.55 {
                        dim_put(overlay, bounds, x + dx,
                                ceiling - 1 - dy, z + dz,
                                "minecraft:glowstone");
                    }
                }
            }
        }
    }
    // surface features per biome
    for _i in 0..28 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let (floor, _ceiling, biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if pillar || floor <= NETHER_LAVA_LEVEL {
            continue;
        }
        let (x, z, y) = (cx * 16 + lx, cz * 16 + lz, floor + 1);
        let roll = rng.random();
        match biome {
            BIOME_CRIMSON_FOREST => {
                if roll < 0.16 {
                    nether_fungus_tree(overlay, bounds, x, y, z,
                                       "crimson", &mut rng);
                } else if roll < 0.45 {
                    let block = *rng.choice(&[
                        "minecraft:crimson_fungus",
                        "minecraft:crimson_roots",
                        "minecraft:nether_sprouts",
                    ]);
                    dim_put(overlay, bounds, x, y, z, block);
                }
            }
            BIOME_WARPED_FOREST => {
                if roll < 0.13 {
                    nether_fungus_tree(overlay, bounds, x, y, z,
                                       "warped", &mut rng);
                } else if roll < 0.42 {
                    let block = *rng.choice(&[
                        "minecraft:warped_fungus",
                        "minecraft:warped_roots",
                        "minecraft:nether_sprouts",
                    ]);
                    dim_put(overlay, bounds, x, y, z, block);
                }
            }
            BIOME_SOULSAND_VALLEY => {
                if roll < 0.03 {
                    // Nether fossil: ribcage of bone blocks.
                    for i in 0..rng.randint(3, 6) {
                        dim_put(overlay, bounds, x + i, y, z,
                                "minecraft:bone_block");
                        dim_put(overlay, bounds, x + i, y + 2, z - 1,
                                "minecraft:bone_block");
                        dim_put(overlay, bounds, x + i, y + 2, z + 1,
                                "minecraft:bone_block");
                        dim_put(overlay, bounds, x + i, y + 3, z,
                                "minecraft:bone_block");
                    }
                } else if roll < 0.10 {
                    dim_put(overlay, bounds, x, y, z,
                            "minecraft:soul_fire");
                } else if roll < 0.16 {
                    for dy in 0..rng.randint(3, 9) {
                        dim_put(overlay, bounds, x, y + dy, z,
                                "minecraft:basalt");
                    }
                } else if roll < 0.19 {
                    for dx in 0..rng.randint(2, 4) {
                        dim_put(overlay, bounds, x + dx, y, z,
                                "minecraft:bone_block");
                    }
                }
            }
            BIOME_BASALT_DELTAS => {
                if roll < 0.07 {
                    // Delta: sheet of lava ringed by magma blocks.
                    for dx in -2..=2i32 {
                        for dz in -2..=2i32 {
                            let edge = dx.abs().max(dz.abs()) == 2;
                            dim_put(overlay, bounds, x + dx, floor,
                                    z + dz,
                                    if edge { "minecraft:magma" }
                                    else { "minecraft:lava" });
                        }
                    }
                } else if roll < 0.14 {
                    dim_put(overlay, bounds, x, floor, z,
                            "minecraft:magma");
                } else if roll < 0.24 {
                    for dy in 0..rng.randint(2, 7) {
                        dim_put(overlay, bounds, x, y + dy, z,
                                "minecraft:basalt");
                    }
                }
            }
            _ => {
                // nether wastes
                if roll < 0.08 {
                    let block = *rng.choice(&[
                        "minecraft:brown_mushroom",
                        "minecraft:red_mushroom",
                    ]);
                    dim_put(overlay, bounds, x, y, z, block);
                } else if roll < 0.13 {
                    dim_put(overlay, bounds, x, y, z, "minecraft:fire");
                } else if roll < 0.17
                    && floor <= NETHER_LAVA_LEVEL + 6
                {
                    dim_put(overlay, bounds, x, floor, z,
                            "minecraft:magma");
                }
            }
        }
    }
    // rare lava fall from the ceiling
    if rng.random() < 0.10 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let (floor, ceiling, _biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if !pillar {
            for y in (floor + 1).max(NETHER_LAVA_LEVEL + 1)..ceiling {
                dim_put(overlay, bounds, cx * 16 + lx, y, cz * 16 + lz,
                        "minecraft:flowing_lava");
            }
        }
    }
}

fn chorus_tree(overlay: &mut Overlay, bounds: Bounds,
               x: i32, y: i32, z: i32, rng: &mut PyRandom) {
    let height = rng.randint(3, 7);
    for dy in 0..height {
        dim_put(overlay, bounds, x, y + dy, z, "minecraft:chorus_plant");
    }
    dim_put(overlay, bounds, x, y + height, z, "minecraft:chorus_flower");
    for _i in 0..rng.randint(1, 3) {
        let (dx, dz) = *rng.choice(&[(1, 0), (-1, 0), (0, 1), (0, -1)]);
        let by = y + rng.randint(1, height - 1);
        let (bx, bz) = (x + dx, z + dz);
        dim_put(overlay, bounds, bx, by, bz, "minecraft:chorus_plant");
        let branch_h = rng.randint(1, 3);
        for dy in 1..=branch_h {
            dim_put(overlay, bounds, bx, by + dy, bz,
                    "minecraft:chorus_plant");
        }
        dim_put(overlay, bounds, bx, by + branch_h + 1, bz,
                "minecraft:chorus_flower");
    }
}

fn end_decorate(overlay: &mut Overlay, bounds: Bounds,
                cx: i32, cz: i32, gen: &Gen) {
    let mut rng = PyRandom::new(seed_mix(
        gen.seed,
        &[SeedPart::Str("end_decor"), SeedPart::Int(cx as i64),
          SeedPart::Int(cz as i64)],
    ));
    let cols = end_columns(gen, cx, cz);
    for _i in 0..10 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let top = cols[(lx * 16 + lz) as usize].0;
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        if top < 62 || (x as f64).hypot(z as f64) < 1000.0 {
            continue; // chorus only on high outer islands
        }
        if rng.random() < 0.55 {
            chorus_tree(overlay, bounds, x, top + 1, z, &mut rng);
        }
    }
}

// ---------------------------------------------------------------------------
// Dimension structures (Python `_fortress`, `_bastion`,
// `_nether_ruined_portal`, `_end_city`, `_end_main_island`)
// ---------------------------------------------------------------------------

/// Procedural nether fortress: nether-brick bridges over the lava
/// with pillars, cross bridge, rooms, spawner + nether-wart farm.
pub fn build_fortress(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, _rng: &mut PyRandom, gen: &Gen) {
    let base = (nether_column(gen, ox, oz).0 + 14).clamp(42, 78);
    let brick = "minecraft:nether_brick";
    let fence = "minecraft:nether_brick_fence";
    for i in -32..=32 {
        for side in -2..=2 {
            dim_put(overlay, bounds, ox + i, base, oz + side, brick);
            if side.abs() == 2 {
                dim_put(overlay, bounds, ox + i, base + 1, oz + side,
                        fence);
            }
            for dy in 1..4 {
                dim_put(overlay, bounds, ox + i, base + dy, oz + side,
                        "minecraft:air");
            }
        }
        if i % 8 == 0 {
            for side in [-2, 2] {
                let mut y = base - 1;
                while y > NETHER_LAVA_LEVEL && y > base - 40 {
                    dim_put(overlay, bounds, ox + i, y, oz + side, brick);
                    y -= 1;
                }
            }
        }
    }
    for i in -24..=24 {
        for side in -2..=2 {
            dim_put(overlay, bounds, ox + side, base, oz + i, brick);
            if side.abs() == 2 {
                dim_put(overlay, bounds, ox + side, base + 1, oz + i,
                        fence);
            }
            for dy in 1..4 {
                dim_put(overlay, bounds, ox + side, base + dy, oz + i,
                        "minecraft:air");
            }
        }
    }
    let rooms = [(ox - 32, oz, "spawner"), (ox + 32, oz, "wart"),
                 (ox, oz - 24, "chest"), (ox, oz + 24, "chest")];
    for (rx, rz, kind) in rooms {
        for dx in -4..=4 {
            for dz in -4..=4 {
                dim_put(overlay, bounds, rx + dx, base, rz + dz, brick);
                dim_put(overlay, bounds, rx + dx, base + 6, rz + dz,
                        brick);
                if dx.abs() == 4 || dz.abs() == 4 {
                    for dy in 1..6 {
                        let block = if dy == 3 && (dx + dz) % 2 == 0 {
                            fence
                        } else {
                            brick
                        };
                        dim_put(overlay, bounds, rx + dx, base + dy,
                                rz + dz, block);
                    }
                } else {
                    for dy in 1..6 {
                        dim_put(overlay, bounds, rx + dx, base + dy,
                                rz + dz, "minecraft:air");
                    }
                }
            }
        }
        let step_x = if rx < ox { 1 } else if rx > ox { -1 } else { 0 };
        let step_z = if rz < oz { 1 } else if rz > oz { -1 } else { 0 };
        for dy in [1, 2] {
            dim_put(overlay, bounds, rx + step_x * 4, base + dy,
                    rz + step_z * 4, "minecraft:air");
        }
        match kind {
            "spawner" => {
                dim_put(overlay, bounds, rx, base + 1, rz,
                        "minecraft:mob_spawner");
                dim_put(overlay, bounds, rx + 2, base + 1, rz + 2,
                        "minecraft:chest");
            }
            "wart" => {
                for dx in -2..=2 {
                    for dz in -2..=2 {
                        dim_put(overlay, bounds, rx + dx, base + 1,
                                rz + dz, "minecraft:soul_sand");
                        dim_put(overlay, bounds, rx + dx, base + 2,
                                rz + dz, "minecraft:nether_wart");
                    }
                }
            }
            _ => {
                dim_put(overlay, bounds, rx + 2, base + 1, rz,
                        "minecraft:chest");
                dim_put(overlay, bounds, rx - 2, base + 1, rz,
                        "minecraft:crafting_table");
            }
        }
    }
    // centre tower
    for dy in 1..13 {
        for (dx, dz) in [(3, 3), (3, -3), (-3, 3), (-3, -3)] {
            dim_put(overlay, bounds, ox + dx, base + dy, oz + dz, brick);
        }
    }
    for dx in -3..=3 {
        for dz in -3..=3 {
            dim_put(overlay, bounds, ox + dx, base + 12, oz + dz, brick);
        }
    }
    dim_put(overlay, bounds, ox, base + 13, oz, "minecraft:chest");
}

/// Bastion remnant assembled from real vanilla templates.
pub fn build_bastion(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom, gen: &Gen) {
    let base = (nether_column(gen, ox, oz).0 + 6).clamp(34, 66);
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds,
                   "bastion/treasure/bases/lava_basin", ox, base, oz,
                   PlaceOpts::rot(rot).skip_air(), None);
    for side in 0..4usize {
        let wx = ox + [0, 15, 0, -15][side];
        let wz = oz + [-15, 0, 15, 0][side];
        place_template(overlay, bounds,
                       &format!("bastion/treasure/walls/bottom/wall_{}",
                                side),
                       wx, base, wz,
                       PlaceOpts::rot((rot + side as i32) % 4).skip_air(),
                       None);
        let cxp = ox + [15, 15, -15, -15][side];
        let czp = oz + [-15, 15, 15, -15][side];
        place_template(
            overlay, bounds,
            &format!("bastion/treasure/corners/bottom/corner_{}",
                     side % 2),
            cxp, base, czp,
            PlaceOpts::rot((rot + side as i32) % 4).skip_air(), None);
    }
    place_template(overlay, bounds,
                   "bastion/treasure/entrances/entrance_0", ox, base,
                   oz - 24, PlaceOpts::rot(rot).skip_air(), None);
    // Extensions through the jigsaw engine (vanilla bastion pool):
    // lava basin expands sideways into fire room / houses / ramparts.
    {
        use crate::jigsaw::*;
        let ext_names = template_names("bastion/treasure/extensions/");
        let elements: Vec<PoolElement> = ext_names.into_iter()
            .map(|name| {
                let (w, _h, d) = template_size(&name, 0)
                    .unwrap_or((9, 1, 9));
                PoolElement::new(name, 5, Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "bastion", "bastion/extensions", w, d))
            }).collect();
        if !elements.is_empty() {
            let mut pools = std::collections::HashMap::new();
            pools.insert("bastion/extensions", TemplatePool {
                name: "bastion/extensions", elements, fallback: None,
            });
            let start = PoolElement::new(
                "bastion/treasure/bases/lava_basin".into(), 1,
                Projection::Rigid)
                .with_connectors(edge_connectors(
                    "bastion", "bastion/extensions", 31, 31));
            let pieces = assemble(
                &pools, &start, ox, base + 4, oz, rot,
                AssemblyConfig { size: 2, max_distance: 48,
                                 use_expansion_hack: false,
                                 min_base_y: None, max_pieces: 12 },
                rng, &|name, r| template_size(name, r),
                &mut |_, _| base + 4);
            for piece in pieces.iter().skip(1) {
                place_template(overlay, bounds, &piece.template,
                               piece.cx, piece.base_y, piece.cz,
                               PlaceOpts::rot(piece.rot).skip_air(),
                               None);
            }
        }
    }
    place_template(overlay, bounds, "bastion/treasure/roofs/center_roof",
                   ox, base + 20, oz, PlaceOpts::rot(rot).skip_air(),
                   None);
    dim_put(overlay, bounds, ox, base + 12, oz, "minecraft:gold_block");
    dim_put(overlay, bounds, ox + 2, base + 12, oz, "minecraft:chest");
}

/// Python `_nether_ruined_portal`.
pub fn build_nether_ruined_portal(overlay: &mut Overlay, bounds: Bounds,
                                  ox: i32, oz: i32, rng: &mut PyRandom,
                                  gen: &Gen) {
    let y = (NETHER_LAVA_LEVEL + 1).max(nether_column(gen, ox, oz).0);
    let names: Vec<String> = template_names("ruined_portal/").into_iter()
        .filter(|n| !n.contains("giant")).collect();
    let name = rng.choice(&names).clone();
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template(overlay, bounds, &name, ox, y, oz,
                   PlaceOpts { rot, mirror, skip_air: true,
                               ..Default::default() },
                   None);
}

/// End city through the jigsaw engine: base floor expands upward
/// into tower floors/roof and sideways into bridge pieces (vanilla
/// end-city pools, rigid projection), plus a side tower and ship.
pub fn build_end_city(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, rng: &mut PyRandom, gen: &Gen) {
    use crate::jigsaw::*;
    let base = end_column(gen, ox, oz).0.max(40);
    let rot = rng.randint(0, 3);
    let up = |target: &'static str, h: i32| {
        vec![Connector::new("tower", target, Dir::Up, (0, h, 0))]
    };
    let floor = |name: &str, target: &'static str| {
        let h = template_size(name, 0).map(|s| s.1).unwrap_or(4);
        let mut conns = vec![Connector::new(
            "tower", "end_city/tower", Dir::Down, (0, 0, 0))];
        conns.extend(up(target, h));
        PoolElement::new(name.into(), 5, Projection::Rigid)
            .with_connectors(conns)
    };
    let mut pools = std::collections::HashMap::new();
    pools.insert("end_city/tower", TemplatePool {
        name: "end_city/tower", fallback: Some("end_city/roof"),
        elements: vec![
            floor("end_city/second_floor_1", "end_city/tower"),
            floor("end_city/third_floor_1", "end_city/tower"),
            floor("end_city/tower_floor", "end_city/tower"),
            floor("end_city/tower_piece", "end_city/tower"),
        ],
    });
    pools.insert("end_city/roof", TemplatePool {
        name: "end_city/roof", fallback: None,
        elements: vec![PoolElement::new(
            "end_city/third_roof".into(), 1, Projection::Rigid)
            .with_connectors(vec![Connector::new(
                "tower", "end_city/roof", Dir::Down, (0, 0, 0))])],
    });
    let base_h = template_size("end_city/base_floor", 0)
        .map(|s| s.1).unwrap_or(4);
    let start = PoolElement::new(
        "end_city/base_floor".into(), 1, Projection::Rigid)
        .with_connectors(up("end_city/tower", base_h));
    let pieces = assemble(&pools, &start, ox, base, oz, rot,
                          AssemblyConfig { size: 5, max_distance: 48,
                                           use_expansion_hack: false,
                                           min_base_y: None, max_pieces: 12 },
                          rng, &|name, r| template_size(name, r),
                          &mut |_, _| base);
    for piece in &pieces {
        place_template(overlay, bounds, &piece.template, piece.cx,
                       piece.base_y, piece.cz,
                       PlaceOpts::rot(piece.rot).skip_air(), None);
    }
    // Side tower, bridge and ship (vanilla end-city attachments).
    let (tx, tz) = (ox + 14, oz + 6);
    let mut ty = end_column(gen, tx, tz).0.max(40);
    for name in ["end_city/tower_base", "end_city/tower_floor",
                 "end_city/tower_piece", "end_city/tower_top"] {
        place_template(overlay, bounds, name, tx, ty, tz,
                       PlaceOpts::rot(rot).skip_air(), None);
        ty += template_size(name, 0).unwrap().1;
    }
    let by = base + 16;
    for i in 0..3 {
        place_template(overlay, bounds, "end_city/bridge_piece",
                       ox + 10 + i * 5, by, oz,
                       PlaceOpts::rot(1).skip_air(), None);
    }
    place_template(overlay, bounds, "end_city/bridge_end", ox + 27, by,
                   oz, PlaceOpts::rot(1).skip_air(), None);
    if rng.random() < 0.45 {
        place_template(overlay, bounds, "end_city/ship", ox + 40,
                       by - 4, oz, PlaceOpts::rot(1).skip_air(), None);
    }
}

/// Exit portal + obsidian pillars (bedrock caps, iron-bar cages on
/// two; Python places no end-crystal blocks) + spawn platform +
/// gateway. Bounds are widened like Python so the platform/gateway
/// outside +-80 are included.
pub fn build_end_main_island(overlay: &mut Overlay, _bounds: Bounds,
                             _ox: i32, _oz: i32, _rng: &mut PyRandom,
                             _gen: &Gen) {
    let bounds: Bounds = (-130, -130, 140, 130);
    for dx in -3..=3i32 {
        for dz in -3..=3i32 {
            if dx.abs().max(dz.abs()) <= 1 {
                dim_put(overlay, bounds, dx, END_EXIT_PORTAL_Y, dz,
                        "minecraft:end_portal");
            }
            dim_put(overlay, bounds, dx, END_EXIT_PORTAL_Y - 1, dz,
                    "minecraft:bedrock");
        }
    }
    for dy in 1..5 {
        dim_put(overlay, bounds, 0, END_EXIT_PORTAL_Y + dy, 0,
                "minecraft:bedrock");
    }
    dim_put(overlay, bounds, 0, END_EXIT_PORTAL_Y + 5, 0,
            "minecraft:dragon_egg");
    for (px, pz, radius, top, caged) in END_PILLARS {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz > radius * radius + radius {
                    continue;
                }
                for y in 0..top {
                    dim_put(overlay, bounds, px + dx, y, pz + dz,
                            "minecraft:obsidian");
                }
            }
        }
        dim_put(overlay, bounds, px, top, pz, "minecraft:bedrock");
        if caged {
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    for dy in 1..5 {
                        if dx.abs().max(dz.abs()) == 2 || dy == 4 {
                            dim_put(overlay, bounds, px + dx, top + dy,
                                    pz + dz, "minecraft:iron_bars");
                        }
                    }
                }
            }
        }
    }
    let (sx, sy, sz) = END_SPAWN_PLATFORM;
    for dx in -2..=2 {
        for dz in -2..=2 {
            dim_put(overlay, bounds, sx + dx, sy, sz + dz,
                    "minecraft:obsidian");
            for dy in 1..4 {
                dim_put(overlay, bounds, sx + dx, sy + dy, sz + dz,
                        "minecraft:air");
            }
        }
    }
    // 20 end gateways in a ring at radius 96 (one per dragon kill
    // in vanilla; all present here like the exit portal).
    for i in 0..20 {
        let angle = std::f64::consts::TAU * i as f64 / 20.0;
        let gx = (96.0 * angle.cos()).round() as i32;
        let gz = (96.0 * angle.sin()).round() as i32;
        let gy = 74;
        for (dx, dy) in [(0, 2), (0, -2), (2, 0), (-2, 0), (1, 1),
                         (1, -1), (-1, 1), (-1, -1)] {
            dim_put(overlay, bounds, gx, gy + dy, gz + dx,
                    "minecraft:bedrock");
        }
        dim_put(overlay, bounds, gx, gy, gz, "minecraft:end_gateway");
    }
}

/// Dispatch a dimension structure builder by name.
pub fn build_dimension_structure(name: &str, overlay: &mut Overlay,
                                 bounds: Bounds, ox: i32, oz: i32,
                                 rng: &mut PyRandom, gen: &Gen) {
    match name {
        "nether_fortress" => build_fortress(overlay, bounds, ox, oz, rng, gen),
        "bastion_remnant" => build_bastion(overlay, bounds, ox, oz, rng, gen),
        "ruined_portal_nether" => {
            build_nether_ruined_portal(overlay, bounds, ox, oz, rng, gen)
        }
        "end_city" => build_end_city(overlay, bounds, ox, oz, rng, gen),
        "end_main_island" => {
            build_end_main_island(overlay, bounds, ox, oz, rng, gen)
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Dimension structure placement (Python `dimension_structure_origin`,
// `_DIM_STRUCTURES`, `_dim_decor`, `_dim_chunk_overlay`)
// ---------------------------------------------------------------------------

fn dim_origin_cache()
    -> &'static DashMap<(String, i32, i32, i64), Option<(i32, i32)>>
{
    static CACHE: OnceLock<DashMap<(String, i32, i32, i64),
                                   Option<(i32, i32)>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Deterministic (x, z) origin for dimension structures, or None.
/// Fortress/bastion share the vanilla nether-complex spacing.
pub fn dimension_structure_origin(name: &str, region_x: i32,
                                  region_z: i32,
                                  seed: i64) -> Option<(i32, i32)> {
    let key = (name.to_string(), region_x, region_z, seed);
    if let Some(hit) = dim_origin_cache().get(&key) {
        return *hit;
    }
    let result = dimension_structure_origin_uncached(
        name, region_x, region_z, seed);
    if dim_origin_cache().len() > 8192 {
        dim_origin_cache().clear();
    }
    dim_origin_cache().insert(key, result);
    result
}

fn dimension_structure_origin_uncached(name: &str, region_x: i32,
                                       region_z: i32,
                                       seed: i64) -> Option<(i32, i32)> {
    let gen = Gen::new(seed);
    if name == "nether_fortress" || name == "bastion_remnant" {
        let spacing = 27; // vanilla nether-complex spacing
        let mut rng = PyRandom::new(seed_mix(
            seed,
            &[SeedPart::Str("nether_complex"),
              SeedPart::Int(region_x as i64),
              SeedPart::Int(region_z as i64)],
        ));
        let ox = (region_x * spacing + rng.randint(2, spacing - 5)) * 16 + 8;
        let oz = (region_z * spacing + rng.randint(2, spacing - 5)) * 16 + 8;
        // Vanilla: 2/5 fortress, 3/5 bastion in the shared set.
        let is_fortress = rng.random() < 0.4;
        if (name == "nether_fortress") != is_fortress {
            return None;
        }
        if name == "bastion_remnant"
            && nether_biome_at(&gen, ox, oz) == BIOME_BASALT_DELTAS
        {
            return None;
        }
        return Some((ox, oz));
    }
    if name == "ruined_portal_nether" {
        let spacing = 40;
        let mut rng = PyRandom::new(seed_mix(
            seed,
            &[SeedPart::Str("ruined_portal_nether"),
              SeedPart::Int(region_x as i64),
              SeedPart::Int(region_z as i64)],
        ));
        return Some((
            (region_x * spacing + rng.randint(2, spacing - 16)) * 16 + 8,
            (region_z * spacing + rng.randint(2, spacing - 16)) * 16 + 8,
        ));
    }
    if name == "end_city" {
        let spacing = 20;
        let mut rng = PyRandom::new(seed_mix(
            seed,
            &[SeedPart::Str("end_city"), SeedPart::Int(region_x as i64),
              SeedPart::Int(region_z as i64)],
        ));
        let ox = (region_x * spacing + rng.randint(2, spacing - 12)) * 16 + 8;
        let oz = (region_z * spacing + rng.randint(2, spacing - 12)) * 16 + 8;
        if (ox as f64).hypot(oz as f64) < 1000.0 {
            return None;
        }
        if end_column(&gen, ox, oz).0 < 62 {
            return None; // cities only on high outer islands
        }
        return Some((ox, oz));
    }
    None
}

/// (name, radius) per dimension; spacing is derived in
/// `dim_chunk_overlay` like Python.
fn dim_structures(dim: i32) -> &'static [(&'static str, i32)] {
    match dim {
        DIM_NETHER => &[("nether_fortress", 56), ("bastion_remnant", 56),
                        ("ruined_portal_nether", 24)],
        DIM_END => &[("end_city", 72)],
        _ => &[],
    }
}

fn dim_decor_cache()
    -> &'static DashMap<(i32, i32, i32, i64), Arc<Overlay>>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i32, i64), Arc<Overlay>>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn dim_decor(dim: i32, cx: i32, cz: i32, seed: i64) -> Arc<Overlay> {
    let key = (dim, cx, cz, seed);
    if let Some(hit) = dim_decor_cache().get(&key) {
        return hit.clone();
    }
    let mut blocks = Overlay::default();
    let bounds = (cx * 16 - 6, cz * 16 - 6, cx * 16 + 22, cz * 16 + 22);
    let gen = Gen::new(seed);
    if dim == DIM_NETHER {
        nether_decorate(&mut blocks, bounds, cx, cz, &gen);
    } else {
        end_decorate(&mut blocks, bounds, cx, cz, &gen);
    }
    let blocks = Arc::new(blocks);
    if dim_decor_cache().len() > 1024 {
        dim_decor_cache().clear();
    }
    dim_decor_cache().insert(key, blocks.clone());
    blocks
}

fn dim_overlay_cache()
    -> &'static DashMap<(i32, i32, i32, i64), Arc<Overlay>>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i32, i64), Arc<Overlay>>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `_dim_chunk_overlay`: decoration (3x3) + structures for one
/// dimension chunk, DashMap-cached.
pub fn dim_chunk_overlay(dim: i32, cx: i32, cz: i32,
                         seed: i64) -> Arc<Overlay> {
    let key = (dim, cx, cz, seed);
    if let Some(hit) = dim_overlay_cache().get(&key) {
        return hit.clone();
    }
    let mut overlay = Overlay::default();
    let bounds: Bounds = (cx * 16, cz * 16, cx * 16 + 16, cz * 16 + 16);
    for dcx in [-1, 0, 1] {
        for dcz in [-1, 0, 1] {
            for (&pos, &block) in
                dim_decor(dim, cx + dcx, cz + dcz, seed).iter()
            {
                if bounds.0 <= pos.0 && pos.0 < bounds.2
                    && bounds.1 <= pos.2 && pos.2 < bounds.3
                {
                    overlay.insert(pos, block);
                }
            }
        }
    }
    for &(name, radius) in dim_structures(dim) {
        let spacing = match name {
            "nether_fortress" | "bastion_remnant" => 27,
            "ruined_portal_nether" => 40,
            _ => 20,
        };
        let reach = radius / 16 + 1;
        for rx in (cx - reach).div_euclid(spacing)
            ..=(cx + reach).div_euclid(spacing)
        {
            for rz in (cz - reach).div_euclid(spacing)
                ..=(cz + reach).div_euclid(spacing)
            {
                let (ox, oz) = match dimension_structure_origin(
                    name, rx, rz, seed)
                {
                    Some(o) => o,
                    None => continue,
                };
                if (ox - (cx * 16 + 8)).abs() > radius + 16
                    || (oz - (cz * 16 + 8)).abs() > radius + 16
                {
                    continue;
                }
                for (pos, block) in cached_structure_chunk(
                    name, ox, oz, cx, cz, seed,
                    |ov, b, rng| {
                        let gen = Gen::new(seed);
                        build_dimension_structure(name, ov, b, ox, oz,
                                                  rng, &gen);
                    },
                ) {
                    overlay.insert(pos, block);
                }
            }
        }
    }
    if dim == DIM_END && cx.abs() <= 7 && cz.abs() <= 7 {
        for (pos, block) in cached_structure_chunk(
            "end_main_island", 0, 0, cx, cz, seed,
            |ov, b, rng| {
                let gen = Gen::new(seed);
                build_end_main_island(ov, b, 0, 0, rng, &gen);
            },
        ) {
            overlay.insert(pos, block);
        }
    }
    let overlay = Arc::new(overlay);
    if dim_overlay_cache().len() > 512 {
        dim_overlay_cache().clear();
    }
    dim_overlay_cache().insert(key, overlay.clone());
    overlay
}

/// Python `dimension_generated_block`: (name, runtime) before edits.
/// Overlay names are recovered from the runtime hash.
pub fn dimension_generated_block(x: i32, y: i32, z: i32, dim: i32,
                                 seed: i64) -> (String, i32) {
    let overlay = dim_chunk_overlay(dim, x.div_euclid(16),
                                    z.div_euclid(16), seed);
    if let Some(&rt) = overlay.get(&(x, y, z)) {
        let name = registry().by_hash.get(&rt)
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| "minecraft:stone".into());
        return (name, rt);
    }
    let gen = Gen::new(seed);
    let name = if dim == DIM_NETHER {
        nether_terrain_name(&gen, x, y, z, None)
    } else {
        end_terrain_name(&gen, x, y, z, None)
    };
    (name.to_string(), dim_rt(name))
}

// ---------------------------------------------------------------------------
// Dimension chunk generation + encoding (Python
// `dimension_chunk_payload`)
// ---------------------------------------------------------------------------

/// Generate one nether/end chunk as `ChunkData` (same block layout
/// as the overworld; content at y 0..127 nether / 0..255 end,
/// heights = floor/top per column, biomes per column, `top_y` as in
/// Python's payload rule: 127 nether, max(63, overlay top) end).
pub fn generate_dimension_chunk(cx: i32, cz: i32, dim: i32,
                                seed: i64) -> ChunkData {
    generate_dimension_chunk_options(cx, cz, dim, seed,
                                     crate::config::GenOptions::default(),
                                     true)
}

/// Dimension chunk honouring generation toggles: generation off /
/// flat / void, or the dimension itself disabled, yields the same
/// flat/void fallback as the overworld.
pub fn generate_dimension_chunk_options(
    cx: i32, cz: i32, dim: i32, seed: i64,
    options: crate::config::GenOptions, dimension_enabled: bool,
) -> ChunkData {
    if !dimension_enabled || options.is_flat_or_void() {
        let mut opts = options;
        if !dimension_enabled {
            opts.void = true;
            opts.flat = false;
        }
        return crate::worldgen::Gen::with_options(seed, opts)
            .generate_flat_or_void(cx, cz);
    }
    let gen = Gen::new(seed);
    let overlay = dim_chunk_overlay(dim, cx, cz, seed);
    let rt_air = air_hash();
    let mut blocks = vec![rt_air; SUBCHUNKS * 4096];
    let mut heights = [0i32; 256];
    let mut biomes = [0i32; 256];
    let y_max = if dim == DIM_NETHER { 127 } else { 255 };
    for lx in 0..16i32 {
        for lz in 0..16i32 {
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            let idx = (lx * 16 + lz) as usize;
            // Column computed once per (x,z); the y loop below
            // previously recomputed it for every block (128/256x).
            let nether_col = if dim == DIM_NETHER {
                Some(nether_column(&gen, x, z))
            } else { None };
            let end_col = if dim == DIM_NETHER {
                None
            } else { Some(end_column(&gen, x, z)) };
            let (height, biome) = match nether_col {
                Some(col) => (col.0.max(NETHER_LAVA_LEVEL), col.2),
                None => (end_col.unwrap().0, BIOME_THE_END),
            };
            heights[idx] = height;
            biomes[idx] = biome;
            for y in 0..=y_max {
                let runtime = match overlay.get(&(x, y, z)) {
                    Some(&rt) => rt,
                    None => {
                        let name = if dim == DIM_NETHER {
                            nether_terrain_name(&gen, x, y, z,
                                                nether_col)
                        } else {
                            end_terrain_name(&gen, x, y, z, end_col)
                        };
                        dim_rt(name)
                    }
                };
                let sub = ((y - MIN_Y) / 16) as usize;
                let ly = ((y - MIN_Y) % 16) as usize;
                blocks[sub * 4096 | (lx as usize) << 8
                       | (lz as usize) << 4 | ly] = runtime;
            }
        }
    }
    let top_y = if dim == DIM_NETHER {
        127
    } else {
        overlay.keys().map(|k| k.1).max().unwrap_or(63).max(63)
    };
    let mut chunk = ChunkData {
        cx, cz, seed, blocks, heights, biomes,
        cave_biomes: [None; 256], top_y,
    };
    chunk.truncate();
    chunk
}

/// Python `dimension_chunk_payload`: (subchunk_count, payload) for
/// nether (8 subchunks y0..127, 8 biome subchunks) / end (subchunks
/// y0..top, 16 biome subchunks). Edits and biome overrides are
/// applied like Python's WORLD_BLOCKS_BY_DIM / BIOME_OVERRIDES_BY_DIM.
pub fn dimension_chunk_payload(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
) -> (usize, Vec<u8>) {
    let mut chunk = generate_dimension_chunk(cx, cz, dim, seed);
    if let Some(edits) = edits {
        chunk.apply_edits(edits);
    }
    let sub_ys: Vec<i32> = if dim == DIM_NETHER {
        (0..8).collect()
    } else {
        (0..=chunk.top_y.div_euclid(16)).collect()
    };
    let rt_air = air_hash();
    let mut payload = Vec::with_capacity(16 * 1024);
    for &sub_y in &sub_ys {
        let sub = (sub_y - MIN_Y / 16) as usize; // sub_y + 4
        let values = chunk.blocks.get(sub * 4096..(sub + 1) * 4096);
        if values.map(|v| v.iter().all(|&b| b == rt_air))
            .unwrap_or(true) {
            payload.extend_from_slice(&[0x08, 0x00]);
        } else {
            payload.extend_from_slice(&[0x08, 0x01]);
            paletted_storage_into(&mut payload, values.unwrap());
        }
    }
    let biome_subs = if dim == DIM_NETHER { 8 } else { 16 };
    // Constant over y: without overrides encode once, repeat.
    let overrides = biome_overrides.filter(|o| !o.is_empty());
    match overrides {
        None => {
            let mut storage = Vec::new();
            biome_storage_into(&mut storage, &chunk.biomes);
            for _ in 0..biome_subs {
                payload.extend_from_slice(&storage);
            }
        }
        Some(overrides) => {
            for sub in 0..biome_subs {
                let mut biome_values = [0i32; 4096];
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        let biome = chunk.biomes[(lx * 16 + lz) as usize];
                        let base_idx = ((lx << 8) | (lz << 4)) as usize;
                        biome_values[base_idx..base_idx + 16].fill(biome);
                        for ly in 0..16i32 {
                            if let Some(&ov) = overrides.get(&(
                                cx * 16 + lx, sub * 16 + ly,
                                cz * 16 + lz)) {
                                biome_values[base_idx + ly as usize] = ov;
                            }
                        }
                    }
                }
                paletted_storage_into(&mut payload, &biome_values);
            }
        }
    }
    payload.push(0x00); // border blocks count
    (sub_ys.len(), payload)
}

/// LevelChunk packet for a dimension chunk (worldgen encoding,
/// dimension field set).
pub fn dimension_level_chunk_packet(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
) -> Vec<u8> {
    let (sub_count, payload) =
        dimension_chunk_payload(cx, cz, dim, seed, edits, biome_overrides);
    let mut w = Writer::with_capacity(payload.len() + 16);
    w.packet(PK_LEVEL_CHUNK);
    w.varint(cx as i64);
    w.varint(cz as i64);
    w.varint(dim as i64);
    w.varuint(sub_count as u64);
    w.bool(false); // blob cache disabled
    w.varuint(payload.len() as u64);
    w.bytes(&payload);
    w.finish()
}

// ---------------------------------------------------------------------------
// Nether portals (Python `find_portal_frame`, `fill_portal_frame`,
// `build_portal`, `find_destination_portal`, `safe_portal_y`) as pure
// functions over a caller-supplied block-name lookup.
// ---------------------------------------------------------------------------

pub const PORTAL_INTERIOR: [&str; 4] = [
    "minecraft:air", "minecraft:fire", "minecraft:portal",
    "minecraft:cave_air",
];

/// A valid obsidian frame; interior bounds along `axis` ("x"/"z")
/// in plane `plane`, u in [u0, u1], y in [y0, y1].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalFrame {
    pub axis: char,
    pub plane: i32,
    pub u0: i32,
    pub u1: i32,
    pub y0: i32,
    pub y1: i32,
}

fn portal_cell(axis: char, plane: i32, u: i32, v: i32) -> (i32, i32, i32) {
    if axis == 'x' {
        (u, v, plane)
    } else {
        (plane, v, u)
    }
}

/// Valid obsidian frame whose interior contains `cell`, or None.
/// Outer size 4x5..23x23, corners optional.
pub fn find_portal_frame<F>(dim: i32, cell: (i32, i32, i32),
                            name_at: F) -> Option<PortalFrame>
where
    F: Fn(i32, i32, i32) -> String,
{
    if dim == DIM_END {
        return None;
    }
    for axis in ['x', 'z'] {
        let plane = if axis == 'x' { cell.2 } else { cell.0 };
        let cu = if axis == 'x' { cell.0 } else { cell.2 };
        let name = |u: i32, v: i32| {
            let (x, y, z) = portal_cell(axis, plane, u, v);
            name_at(x, y, z)
        };
        let interior = |u: i32, v: i32| {
            PORTAL_INTERIOR.contains(&name(u, v).as_str())
        };
        if !interior(cu, cell.1) {
            continue;
        }
        let mut y0 = cell.1;
        while y0 > cell.1 - 22 && interior(cu, y0 - 1) {
            y0 -= 1;
        }
        if name(cu, y0 - 1) != "minecraft:obsidian" {
            continue;
        }
        let mut u0 = cu;
        while u0 > cu - 22 && interior(u0 - 1, y0) {
            u0 -= 1;
        }
        let mut u1 = cu;
        while u1 < cu + 22 && interior(u1 + 1, y0) {
            u1 += 1;
        }
        if !(2..=21).contains(&(u1 - u0 + 1)) {
            continue;
        }
        let mut y1 = y0;
        while y1 < y0 + 21
            && (u0..=u1).all(|u| interior(u, y1 + 1))
        {
            y1 += 1;
        }
        if !(3..=21).contains(&(y1 - y0 + 1)) {
            continue;
        }
        let mut ok = true;
        for u in u0..=u1 {
            if name(u, y0 - 1) != "minecraft:obsidian"
                || name(u, y1 + 1) != "minecraft:obsidian"
            {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        for v in y0..=y1 {
            if name(u0 - 1, v) != "minecraft:obsidian"
                || name(u1 + 1, v) != "minecraft:obsidian"
            {
                ok = false;
                break;
            }
            for u in u0..=u1 {
                if !interior(u, v) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok {
            return Some(PortalFrame { axis, plane, u0, u1, y0, y1 });
        }
    }
    None
}

/// Python `portal_block_runtime`: portal block with axis state.
pub fn portal_block_runtime(axis: char) -> i32 {
    let reg = registry();
    let mut states: Vec<(String, StateValue)> = reg
        .blocks.get("minecraft:portal")
        .map(|d| d.default_states())
        .unwrap_or_default();
    let axis_str = axis.to_string();
    if let Some(slot) = states.iter_mut().find(|(k, _)| k == "portal_axis") {
        slot.1 = StateValue::Str(axis_str);
    } else {
        states.push(("portal_axis".into(), StateValue::Str(axis_str)));
    }
    reg.runtime_id("minecraft:portal", &states)
}

/// Positions to fill with portal blocks for a frame (Python
/// `fill_portal_frame` minus the world mutation).
pub fn fill_portal_frame(frame: &PortalFrame) -> Vec<(i32, i32, i32)> {
    let mut positions = Vec::new();
    for u in frame.u0..=frame.u1 {
        for v in frame.y0..=frame.y1 {
            positions.push(portal_cell(frame.axis, frame.plane, u, v));
        }
    }
    positions
}

/// One placement from [`build_portal`]: (pos, block name, runtime).
pub type PortalPlacement = ((i32, i32, i32), &'static str, i32);

/// Create a 4x5 obsidian portal with interior bottom-left at
/// (x, y, z) plus a safe obsidian platform; returns
/// (arrival feet pos, placements in Python's write order). The
/// platform air-clearing checks `name_at` for existing
/// obsidian/portal, like Python.
pub fn build_portal<F>(x: i32, y: i32, z: i32, axis: char,
                       name_at: F)
    -> ((f64, f64, f64), Vec<PortalPlacement>)
where
    F: Fn(i32, i32, i32) -> String,
{
    let runtime = portal_block_runtime(axis);
    let plane = if axis == 'x' { z } else { x };
    let u_start = if axis == 'x' { x } else { z };
    let obsidian = dim_rt("minecraft:obsidian");
    let mut placements: Vec<PortalPlacement> = Vec::new();
    for du in -1..3 {
        for dv in -1..4 {
            let pos = portal_cell(axis, plane, u_start + du, y + dv);
            if du == -1 || du == 2 || dv == -1 || dv == 3 {
                placements.push((pos, "minecraft:obsidian", obsidian));
            } else {
                placements.push((pos, "minecraft:portal", runtime));
            }
        }
    }
    for side in [-1, 1] {
        for du in -1..3 {
            let base = portal_cell(axis, plane + side, u_start + du, y - 1);
            placements.push((base, "minecraft:obsidian", obsidian));
            for dv in 0..3 {
                let pos = portal_cell(axis, plane + side, u_start + du,
                                      y + dv);
                let existing = name_at(pos.0, pos.1, pos.2);
                if existing != "minecraft:obsidian"
                    && existing != "minecraft:portal"
                {
                    placements.push((pos, "minecraft:air", air_hash()));
                }
            }
        }
    }
    let centre_u = u_start as f64 + 0.5;
    let arrival = if axis == 'x' {
        (centre_u + 0.5, y as f64, plane as f64 + 0.5)
    } else {
        (plane as f64 + 0.5, y as f64, centre_u + 0.5)
    };
    (arrival, placements)
}

/// Nearest existing portal block in `dim` within the vanilla search
/// radius of `target` (128 overworld / 16 nether); returns arrival
/// feet pos or None. `candidates` is Python's CREATED_PORTALS[dim]
/// followed by edited-block positions in that dimension, in order.
pub fn find_destination_portal<F>(
    dim: i32, target: (i32, i32, i32),
    candidates: &[(i32, i32, i32)], name_at: F,
) -> Option<(f64, f64, f64)>
where
    F: Fn(i32, i32, i32) -> String,
{
    let radius: i64 = if dim == DIM_OVERWORLD { 128 } else { 16 };
    let mut best: Option<(i32, i32, i32)> = None;
    let mut best_dist: Option<i64> = None;
    let mut seen: HashSet<(i32, i32, i32)> = HashSet::new();
    for &(x, y, z) in candidates {
        if !seen.insert((x, y, z)) {
            continue;
        }
        if name_at(x, y, z) != "minecraft:portal" {
            continue;
        }
        let dist = (x as i64 - target.0 as i64).pow(2)
            + (z as i64 - target.2 as i64).pow(2);
        if dist > radius * radius {
            continue;
        }
        if best_dist.map_or(true, |bd| dist < bd) {
            best = Some((x, y, z));
            best_dist = Some(dist);
        }
    }
    let (x, mut y, z) = best?;
    while name_at(x, y - 1, z) == "minecraft:portal" {
        y -= 1;
    }
    Some((x as f64 + 0.5, y as f64, z as f64 + 0.5))
}

/// Y for a created portal interior bottom at (x, z).
pub fn safe_portal_y(dim: i32, x: i32, z: i32, seed: i64) -> i32 {
    let mut gen = Gen::new(seed);
    if dim == DIM_NETHER {
        let (floor, ceiling, _biome, _pillar) = nether_column(&gen, x, z);
        let y = (NETHER_LAVA_LEVEL + 1).max(floor + 1);
        y.min(ceiling - 6).min(110).max(33)
    } else {
        (gen.height_at(x, z) + 1).max(5)
    }
}

/// 8:1 coordinate scaling between overworld and nether (portal
/// destination target before search/creation).
pub fn portal_target(dim: i32, x: f64, y: f64, z: f64)
    -> (i32, (f64, f64, f64))
{
    if dim == DIM_NETHER {
        (DIM_OVERWORLD, (x * 8.0, y, z * 8.0))
    } else {
        (DIM_NETHER, (x / 8.0, y, z / 8.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WORLD_SEED;
    use std::collections::HashSet;

    fn fnv_bytes(data: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }

    #[test]
    fn dimension_origins_vanilla_spacing() {
        // Shared nether-complex set: exactly one of fortress/bastion
        // per region (bastion excluded from basalt deltas aside).
        for rx in -3..3 {
            for rz in -3..3 {
                let f = dimension_structure_origin("nether_fortress", rx, rz, WORLD_SEED);
                let b = dimension_structure_origin("bastion_remnant", rx, rz, WORLD_SEED);
                assert!(f.is_none() || b.is_none());
                if let Some((ox, oz)) = f.or(b) {
                    assert!((rx * 27 * 16..(rx + 1) * 27 * 16).contains(&ox));
                    assert!((rz * 27 * 16..(rz + 1) * 27 * 16).contains(&oz));
                }
            }
        }
        assert!(dimension_structure_origin("ruined_portal_nether", -3, -3, WORLD_SEED).is_some());
        assert_eq!(dimension_structure_origin("end_city", 0, 0, WORLD_SEED), None);
    }

    #[test]
    fn nether_columns_and_biome_variety() {
        let gen = Gen::new(WORLD_SEED);
        // Column sanity: floor below ceiling, inside 0..127.
        for (x, z) in [(0, 0), (100, 50), (-300, 200), (1000, -1000)] {
            let (floor, ceiling, biome, _) = nether_column(&gen, x, z);
            assert!((14..=74).contains(&floor), "{}", floor);
            assert!(ceiling > floor && ceiling <= 120);
            assert!(NETHER_BIOMES.contains(&biome));
        }
        // All five biomes appear over a wide sample.
        let mut seen = HashSet::new();
        for x in (-2000..2000).step_by(37) {
            for z in (-2000..2000).step_by(41) {
                seen.insert(nether_biome_at(&gen, x, z));
            }
        }
        assert_eq!(seen.len(), 5);
        for b in NETHER_BIOMES {
            assert!(seen.contains(&b), "biome {} missing", b);
        }
        // Lava sea at y31 where the floor is below it.
        // Floor 27 at (-500, -445): lava sea fills up to y31.
        // Somewhere the floor dips under the lava sea.
        let mut lava_seen = false;
        for x in (-800..800).step_by(13) {
            for z in (-800..800).step_by(17) {
                if nether_terrain_name(&gen, x, 31, z, None) == "minecraft:lava" {
                    lava_seen = true;
                }
            }
        }
        assert!(lava_seen);
        assert_eq!(nether_terrain_name(&gen, 0, 0, 0, None),
                   "minecraft:bedrock");
        assert_eq!(nether_terrain_name(&gen, 0, 127, 0, None),
                   "minecraft:bedrock");
    }

    #[test]
    fn end_columns_match_python() {
        let gen = Gen::new(WORLD_SEED);
        assert_eq!(end_column(&gen, 0, 0), (63, 39));
        assert_eq!(end_column(&gen, 50, 0), (56, 45));
        assert_eq!(end_column(&gen, 100, 0), (-1, 0)); // void gap
        assert_eq!(end_column(&gen, 500, 0), (-1, 0));
        // Outer islands exist somewhere beyond the gap.
        let mut islands = 0;
        for x in (900..3000).step_by(53) {
            for z in (-1500..1500).step_by(61) {
                if end_column(&gen, x, z).0 >= 0 {
                    islands += 1;
                }
            }
        }
        assert!(islands > 20, "outer islands: {}", islands);
    }

    #[test]
    fn dimension_chunks_deterministic() {
        let (n, payload) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!(n, 8);
        assert!(payload.len() > 1000);
        let (n2, payload2) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!((n, fnv_bytes(&payload)), (n2, fnv_bytes(&payload2)));
        let (n, payload) = dimension_chunk_payload(
            0, 0, DIM_END, WORLD_SEED, None, None);
        assert!(n >= 5 && payload.len() > 500);
        // Determinism + seed sensitivity.
        let a = generate_dimension_chunk(3, -2, DIM_NETHER, WORLD_SEED);
        let b = generate_dimension_chunk(3, -2, DIM_NETHER, WORLD_SEED);
        assert_eq!(a.blocks, b.blocks);
        assert_eq!(a.biomes, b.biomes);
        let c = generate_dimension_chunk(3, -2, DIM_NETHER,
                                         WORLD_SEED + 1);
        assert_ne!(a.blocks, c.blocks);
        let e1 = generate_dimension_chunk(0, 0, DIM_END, WORLD_SEED);
        let e2 = generate_dimension_chunk(0, 0, DIM_END, WORLD_SEED);
        assert_eq!(e1.blocks, e2.blocks);
        // Main island: exit portal + obsidian pillar in chunk (0,0)
        // area; spawn platform chunk has obsidian at y49.
        let (name, _) = dimension_generated_block(0, 64, 0, DIM_END,
                                                  WORLD_SEED);
        assert_eq!(name, "minecraft:end_portal");
        let (name, _) = dimension_generated_block(100, 49, 0, DIM_END,
                                                  WORLD_SEED);
        assert_eq!(name, "minecraft:obsidian");
        // Packet framing.
        let packet = dimension_level_chunk_packet(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!(packet[0], PK_LEVEL_CHUNK as u8);
        assert!(packet.len() > 1000);
    }

    #[test]
    fn dimension_structure_counts() {
        // CPython builders with rng = Random(_seed_mix(name, ox, oz))
        // using the names below (fortress/bastion/end_main as called
        // directly in the ground-truth script).
        let gen = Gen::new(WORLD_SEED);
        let cases: [(&str, i32, i32, usize); 4] = [
            ("fortress", 0, 0, 3000),
            ("bastion", 0, 0, 5000),
            ("end_main", 0, 0, 60000),
            ("end_city", 1032, 1160, 1000),
        ];
        for (name, ox, oz, want) in cases {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                WORLD_SEED,
                &[SeedPart::Str(name), SeedPart::Int(ox as i64),
                  SeedPart::Int(oz as i64)],
            ));
            let bounds = (ox - 80, oz - 80, ox + 80, oz + 80);
            match name {
                "fortress" => build_fortress(&mut overlay, bounds, ox, oz,
                                             &mut rng, &gen),
                "bastion" => build_bastion(&mut overlay, bounds, ox, oz,
                                           &mut rng, &gen),
                "end_main" => build_end_main_island(
                    &mut overlay, bounds, ox, oz, &mut rng, &gen),
                _ => build_end_city(&mut overlay, bounds, ox, oz,
                                    &mut rng, &gen),
            }
            assert!(overlay.len() > want, "{} {}", name, overlay.len());
        }
    }

    #[test]
    fn portal_frame_detection_fill_and_destination() {
        // Build a 4x5 frame (interior x 10..11, y 64..66, z 20)
        // in a fake world and detect it from an interior cell.
        let mut world: HashMap<(i32, i32, i32), String> = HashMap::new();
        for x in 9..=12 {
            world.insert((x, 63, 20), "minecraft:obsidian".into());
            world.insert((x, 67, 20), "minecraft:obsidian".into());
        }
        for y in 64..=66 {
            world.insert((9, y, 20), "minecraft:obsidian".into());
            world.insert((12, y, 20), "minecraft:obsidian".into());
        }
        fn lookup<'a>(world: &'a HashMap<(i32, i32, i32), String>)
            -> impl Fn(i32, i32, i32) -> String + 'a
        {
            move |x, y, z| world.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        }
        let name_at = lookup(&world);
        let frame = find_portal_frame(DIM_OVERWORLD, (10, 64, 20),
                                      &name_at)
            .expect("frame should be detected");
        assert_eq!(frame, PortalFrame { axis: 'x', plane: 20, u0: 10,
                                        u1: 11, y0: 64, y1: 66 });
        assert_eq!(fill_portal_frame(&frame).len(), 6);
        // No frame in the end, and none from a random air cell.
        assert!(find_portal_frame(DIM_END, (10, 64, 20), &name_at)
                .is_none());
        assert!(find_portal_frame(DIM_OVERWORLD, (0, 64, 0), &name_at)
                .is_none());
        // Broken frame (missing sill block) is rejected.
        drop(name_at);
        world.remove(&(11, 63, 20));
        assert!(find_portal_frame(DIM_OVERWORLD, (10, 64, 20),
                                  lookup(&world)).is_none());
        // Corners optional: remove corner obsidian, still valid.
        world.insert((11, 63, 20), "minecraft:obsidian".into());
        for corner in [(9, 63, 20), (12, 63, 20), (9, 67, 20),
                       (12, 67, 20)] {
            world.remove(&corner);
        }
        assert!(find_portal_frame(DIM_OVERWORLD, (11, 66, 20),
                                  lookup(&world)).is_some());
        // build_portal placements + arrival.
        let (arrival, placements) = build_portal(
            10, 64, 20, 'x', |_, _, _| "minecraft:air".to_string());
        assert_eq!(arrival, (11.0, 64.0, 20.5));
        let portal_cells = placements.iter()
            .filter(|p| p.1 == "minecraft:portal").count();
        assert_eq!(portal_cells, 6);
        // Destination search finds the lowest portal block.
        let mut world2: HashMap<(i32, i32, i32), String> = HashMap::new();
        for y in 64..=66 {
            world2.insert((10, y, 20), "minecraft:portal".into());
        }
        let name2 = |x: i32, y: i32, z: i32| {
            world2.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        };
        assert_eq!(find_destination_portal(
                       DIM_NETHER, (12, 64, 22), &[(10, 66, 20)], &name2),
                   Some((10.5, 64.0, 20.5)));
        assert_eq!(find_destination_portal(
                       DIM_NETHER, (500, 64, 500), &[(10, 66, 20)],
                       &name2),
                   None);
        // Scaling + safe Y sanity.
        assert_eq!(portal_target(DIM_OVERWORLD, 80.0, 64.0, -16.0),
                   (DIM_NETHER, (10.0, 64.0, -2.0)));
        let y = safe_portal_y(DIM_NETHER, 0, 0, WORLD_SEED);
        assert!((33..=110).contains(&y));
    }
    #[test]
    fn vanilla_dimension_features() {
        let gen = Gen::new(WORLD_SEED);
        // noise3 bounded + deterministic
        for x in (-100..100).step_by(17) {
            let n = noise3(&gen, x as f64 / 24.0, 3.0, 1.0, 615);
            assert!((-1.01..=1.01).contains(&n));
            assert_eq!(n, noise3(&gen, x as f64 / 24.0, 3.0, 1.0, 615));
        }
        // 20 gateways on the radius-96 ring
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        build_end_main_island(&mut overlay, (0,0,0,0), 0, 0, &mut rng, &gen);
        let gateways = overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:end_gateway")).count();
        assert_eq!(gateways, 20);
        // void ring: no terrain between main island and r=1000
        assert_eq!(end_column(&gen, 500, 300).0, -1);
        assert_eq!(end_column(&gen, -999, 0).0, -1);
        // nether wastes is the most common biome in a wide sample
        let mut counts = std::collections::HashMap::new();
        for x in (-3000..3000).step_by(29) {
            for z in (-3000..3000).step_by(31) {
                *counts.entry(nether_biome_at(&gen, x, z)).or_insert(0) += 1;
            }
        }
        let wastes = counts[&BIOME_HELL];
        assert!(counts.values().all(|&c| wastes >= c), "{:?}", counts);
    }
}
