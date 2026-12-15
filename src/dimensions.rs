//! Dimensions (Nether + End) and nether portals.
//!
//! Generation follows the staged approach used by Nukkit /
//! PowerNukkitX (biome map -> terrain -> features/population),
//! rewritten in Rust from the algorithms and vanilla parameters,
//! not copied code: nether height 0..127 with bedrock-gradient
//! floor/ceiling, lava sea volume at/below y31, biome-independent
//! cavern terrain from a 3D density field (solid under the sea,
//! open cavern band, thick ceiling mass) whose surface material
//! and features come from the five nether biomes; end height
//! 0..255, thick main island, ~1000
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
    cached_structure_chunk, place_template, records_from_overlay,
    repair_floating_attachments, template_names, template_size,
    PlaceOpts, StructureRecords,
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

// ---------------------------------------------------------------------------
// End portal construction / activation (0.7.2, EXBY: portal never
// activated). Pure helpers; the server applies the placements.
//
// SERVER HOOK (exact, integrator): in `try_hand_block`'s
// "end_portal_frame" arm, after `set_block_state_int(...,
// "end_portal_eye_bit", 1)` and consuming the eye, scan the 12
// candidate centres around the clicked frame (the frame is one of
// the 12 ring cells: centre = pos - ring_offset for each ring
// offset), read each ring cell's (name, minecraft:cardinal_direction,
// end_portal_eye_bit) from the world, and call
// `end_portal_activation(centre, &ring)`. On Some(cells), set each
// cell to minecraft:end_portal (broadcast), play the vanilla
// portal-open sound/particles, and do NOT consume the eye when the
// frame already had one (already handled) or when placement would
// be in the End/nether (vanilla frames only activate in the
// overworld). Player-placed frames must get
// `minecraft:cardinal_direction` facing
// the placer (eye slot toward the player), or activation rightly
// fails: check the generic placement direction for
// end_portal_frame in interact/place code.
// ---------------------------------------------------------------------------

/// Bedrock `minecraft:cardinal_direction` state for a frame at
/// ring offset (dx, dz) from the portal centre, facing the
/// centre. (1.21.50 frames carry cardinal_direction, NOT the old
/// `direction` int: the stronghold builder set `direction`, the
/// registry silently dropped it, and every generated frame faced
/// the default south -- a portal that could never activate.)
/// Ring cells are |dx|==2 or |dz|==2, corners excluded.
pub fn end_portal_frame_direction(dx: i32, dz: i32) -> &'static str {
    if dx == -2 {
        "east" // west side faces east, into the portal
    } else if dx == 2 {
        "west" // east side faces west
    } else if dz == -2 {
        "south" // north side faces south
    } else {
        "north" // south side faces north
    }
}

/// The 12 ring offsets of an end portal, corners excluded.
pub const END_PORTAL_RING: [(i32, i32); 12] = [
    (-2, -1), (-2, 0), (-2, 1),
    (2, -1), (2, 0), (2, 1),
    (-1, -2), (0, -2), (1, -2),
    (-1, 2), (0, 2), (1, 2),
];

/// One ring cell as the server reads it from the world:
/// (is_end_portal_frame, minecraft:cardinal_direction, has_eye).
pub type EndPortalRingCell = (bool, &'static str, bool);

/// Vanilla activation check: all 12 frames present, every frame
/// facing the centre, every eye inserted. Returns the 3x3 portal
/// cells to fill with `minecraft:end_portal` at the centre's Y.
pub fn end_portal_activation(
    centre: (i32, i32, i32),
    ring: &[EndPortalRingCell; 12],
) -> Option<[(i32, i32, i32); 9]> {
    for (i, &(dx, dz)) in END_PORTAL_RING.iter().enumerate() {
        let (is_frame, direction, has_eye) = ring[i];
        if !is_frame || !has_eye
            || direction != end_portal_frame_direction(dx, dz)
        {
            return None;
        }
    }
    let mut cells = [(0, 0, 0); 9];
    let mut n = 0;
    for dx in -1..=1 {
        for dz in -1..=1 {
            cells[n] = (centre.0 + dx, centre.1, centre.2 + dz);
            n += 1;
        }
    }
    Some(cells)
}

/// Cells of the End spawn platform as (pos, block name): 5x5
/// obsidian at END_SPAWN_PLATFORM with 3 air layers above.
/// SERVER HOOK: vanilla regenerates this platform on every End
/// entry (clearing blocks players placed in the air layers);
/// apply these placements in `travel_end_portal` / the
/// `/dimension the_end` path before `change_dimension`, and spawn
/// the player at (100.5, 50.0, 0.5) facing west toward the island.
pub fn end_spawn_platform_cells() -> Vec<((i32, i32, i32), &'static str)> {
    let (sx, sy, sz) = END_SPAWN_PLATFORM;
    let mut cells = Vec::with_capacity(100);
    for dx in -2..=2 {
        for dz in -2..=2 {
            cells.push(((sx + dx, sy, sz + dz), "minecraft:obsidian"));
            for dy in 1..=3 {
                cells.push(((sx + dx, sy + dy, sz + dz),
                            "minecraft:air"));
            }
        }
    }
    cells
}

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
// Biases tuned against the BDS black-box census (docs/gaps-070/
// generation-070.md): warped forest was 8.5% at the measured origin
// vs 49.1% in BDS, so warped/crimson get a small pull and wastes a
// smaller one; wastes stays the most common biome overall, basalt
// deltas stays the rarest.
const NETHER_BIOME_POINTS: [(i32, f64, f64, f64); 5] = [
    (BIOME_HELL, 0.0, 0.0, -0.03),
    (BIOME_SOULSAND_VALLEY, -0.5, 0.0, -0.01),
    (BIOME_CRIMSON_FOREST, 0.4, 0.0, -0.02),
    (BIOME_WARPED_FOREST, 0.0, 0.5, -0.04),
    (BIOME_BASALT_DELTAS, -0.5, -0.5, -0.01),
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
                        &[(256.0, 1.0), (128.0, 0.5)], 502) * 1.9;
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

/// Vertical density bias of the nether cavern field, piecewise
/// linear in y. Vanilla nether terrain is a 3D density field, not a
/// floor/ceiling heightmap: solid probability is high under the
/// lava sea, lowest in the open cavern band around y40-55, then
/// rises steadily into the thick ceiling mass. The old heightmap
/// model had no lava-sea volume (solid below y32, 1.1% lava-surface
/// columns vs BDS 99.3% at the measured origin) and an empty
/// y64-95 band (0.2% solid vs BDS 65%); these knots target the BDS
/// band census 70/13/65/97% solid (y0-31/32-63/64-95/96-127,
/// docs/gaps-070/generation-070.md) without fitting one seed: the
/// origin sample is a lava ocean under a high warped plateau, so
/// the mid band is aimed a little above its 13%.
fn nether_density_bias(y: i32) -> f64 {
    const KNOTS: [(f64, f64); 11] = [
        (0.0, 0.70), (12.0, 0.30), (24.0, 0.08), (31.0, -0.06),
        (40.0, -0.28), (52.0, -0.42), (64.0, -0.18), (76.0, 0.05),
        (88.0, 0.32), (100.0, 0.60), (127.0, 1.20),
    ];
    let y = y as f64;
    for w in KNOTS.windows(2) {
        if y <= w[1].0 {
            let t = (y - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    1.20
}

/// 3D density of nether terrain at a block; > 0 is solid rock.
/// Non-solid at y <= 31 is the lava sea (full volume, not just a
/// surface), non-solid above it is cavern air. The two noise
/// octaves carve shelves, overhangs, pillars and layered caverns
/// inside the ceiling mass the way vanilla's density functions do.
pub fn nether_density(gen: &Gen, x: i32, y: i32, z: i32) -> f64 {
    noise3(gen, x as f64 / 34.0, y as f64 / 24.0, z as f64 / 34.0, 615)
        + 0.45 * noise3(gen, x as f64 / 12.0, y as f64 / 9.0,
                        z as f64 / 12.0, 616)
        + nether_density_bias(y)
}

pub fn nether_solid(gen: &Gen, x: i32, y: i32, z: i32) -> bool {
    (0..=127).contains(&y) && nether_density(gen, x, y, z) > 0.0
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
    // Density profile of the column, sampled once.
    let mut solid = [false; 128];
    for (y, s) in solid.iter_mut().enumerate() {
        *s = nether_density(gen, x, y as i32, z) > 0.0;
    }
    // Cavern floor: highest walkable surface (solid with 3 air
    // above) at or below y100, matching the BDS metric definition;
    // the lava surface y31 when the column is open lava ocean.
    let mut floor = NETHER_LAVA_LEVEL;
    for y in (NETHER_LAVA_LEVEL + 1..=100).rev() {
        if solid[y as usize]
            && !solid[y as usize + 1]
            && !solid[y as usize + 2]
            && !solid[y as usize + 3]
        {
            floor = y;
            break;
        }
    }
    // Ceiling underside: bottom of the contiguous solid run that
    // touches y127 (121 when the run is broken near the roof).
    let mut ceiling = 121;
    if solid[127] {
        let mut y = 127;
        while y > 0 && solid[y as usize - 1] {
            y -= 1;
        }
        ceiling = y.clamp(40, 121);
    }
    // Pillar: no walkable surface and the ceiling mass reaches
    // down toward the lava (solid through the cavern band).
    let pillar = floor <= NETHER_LAVA_LEVEL && ceiling < 70;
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

/// Terrain block at a nether position: bedrock gradients at floor
/// and roof (BDS-measured ~3.5 and ~3.0 bedrock per column), then
/// the density field decides solid vs lava-sea/air, then surface
/// material by biome on every exposed cavern floor (not just one
/// heightmap floor: warped nylium was 16/chunk vs BDS 219 partly
/// because shelf surfaces inside the ceiling mass got netherrack).
pub fn nether_terrain_name(gen: &Gen, x: i32, y: i32, z: i32,
                           col: Option<NetherColumn>) -> &'static str {
    if !(0..=127).contains(&y) {
        return "minecraft:air";
    }
    // Bedrock floor/roof gradients.
    let bedrock = match y {
        0 | 127 => true,
        1 => gen.hash3(x, y, z, 601) > -0.8,
        2 => gen.hash3(x, y, z, 601) > -0.5,
        3 => gen.hash3(x, y, z, 601) > -0.1,
        4 => gen.hash3(x, y, z, 601) > 0.4,
        123 => gen.hash3(x, y, z, 602) > 0.7,
        124 => gen.hash3(x, y, z, 602) > 0.3,
        125 => gen.hash3(x, y, z, 602) > -0.3,
        126 => gen.hash3(x, y, z, 602) > -0.7,
        _ => false,
    };
    if bedrock {
        return "minecraft:bedrock";
    }
    if !nether_solid(gen, x, y, z) {
        // Open volume: lava sea at/below y31 (full depth wherever
        // the rock dips under it), cavern air above.
        return if y <= NETHER_LAVA_LEVEL {
            "minecraft:lava"
        } else {
            "minecraft:air"
        };
    }
    let (_floor, _ceiling, biome, _pillar) =
        col.unwrap_or_else(|| nether_column(gen, x, z));
    // Exposed surface: non-solid (air or lava) directly above.
    let surface = y < 121 && !nether_solid(gen, x, y + 1, z);
    if surface && y >= NETHER_LAVA_LEVEL + 1 {
        match biome {
            BIOME_CRIMSON_FOREST => {
                return if gen.hash2(x, z, 603) > -0.5 {
                    "minecraft:crimson_nylium"
                } else {
                    "minecraft:netherrack"
                };
            }
            BIOME_WARPED_FOREST => {
                return if gen.hash2(x, z, 603) > -0.5 {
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
                let h = gen.hash2(x.div_euclid(3), z.div_euclid(3), 605);
                return if h > 0.55 {
                    "minecraft:magma"
                } else if h > -0.35 {
                    "minecraft:basalt"
                } else {
                    "minecraft:blackstone"
                };
            }
            _ => {
                // Nether wastes lava shore: gravel and magma
                // patches where the rock meets the sea (BDS origin:
                // gravel 116/chunk, magma 72/chunk, soul sand 0;
                // the old model made 5 and 0.3). Patches are
                // 3-block cells so shores read as patches, not
                // speckle.
                if y <= NETHER_LAVA_LEVEL + 5 {
                    let h = gen.hash2(x.div_euclid(3),
                                      z.div_euclid(3), 606);
                    if h > -0.1 {
                        return "minecraft:gravel";
                    }
                    return "minecraft:magma";
                }
                return "minecraft:netherrack";
            }
        }
    }
    if surface && y >= 24 {
        // Shore rock under the lava surface: magma/gravel crust
        // where the sea floor rises toward y31.
        let h = gen.hash2(x.div_euclid(3), z.div_euclid(3), 606);
        if biome == BIOME_BASALT_DELTAS || h <= -0.1 {
            return "minecraft:magma";
        }
        if biome == BIOME_HELL {
            return "minecraft:gravel";
        }
        return "minecraft:netherrack";
    }
    // Subsurface.
    if biome == BIOME_BASALT_DELTAS {
        // Delta interior: mostly basalt, blackstone in thinner
        // bands than the old every-other-layer rule.
        return if (y / 3) % 3 == 0 {
            "minecraft:blackstone"
        } else {
            "minecraft:basalt"
        };
    }
    if biome == BIOME_SOULSAND_VALLEY && surface {
        return "minecraft:soul_soil";
    }
    // Gravel disks buried in the sea floor (wastes, below the
    // lava): BDS counts 116 gravel/chunk at the origin, shore
    // patches alone only reach about half of that.
    if biome == BIOME_HELL && y < 36
        && gen.hash3(x.div_euclid(2), y.div_euclid(3),
                     z.div_euclid(2), 608) > 0.982
    {
        return "minecraft:gravel";
    }
    // Blackstone blobs outside deltas are rare in vanilla (BDS
    // origin 125/chunk with no delta biome present; the old
    // 4x8-cell rule at >0.78 made 1,626/chunk, 13x too much).
    if gen.hash3(x.div_euclid(2), y.div_euclid(4), z.div_euclid(2),
                 607) > 0.987
    {
        return "minecraft:blackstone";
    }
    // Hidden lava: rare single lava blocks buried in netherrack
    // (vanilla terrain feature), never touching the cavern.
    if y > 8 && y < 110 && !surface
        && gen.hash3(x, y, z, 617) > 0.9985
    {
        return "minecraft:lava";
    }
    "minecraft:netherrack"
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
    let col = if r < 66.0 {
        // Main island: BDS main-island chunks carry 8,354 end stone
        // per chunk vs the old model's 2,889 on identical coords —
        // the island was a thin shell. Vanilla's island is a thick
        // lens: ~48 blocks at the centre tapering to a blunt rim,
        // top sloping from y63 at the portal to ~y52 at the edge.
        let t = r / 66.0;
        let mut top = 64.5 - t * t * 13.0
            + gen.fbm(x as f64, z as f64, &[(32.0, 2.5), (16.0, 1.2)], 711);
        if r < 9.0 {
            top = 63.0; // flat arena around the exit portal
        }
        let thick = 8.0 + 38.0 * (1.0 - t * t).powf(0.75)
            + gen.fbm(x as f64, z as f64, &[(40.0, 1.0)], 713) * 5.0;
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
            // Outer islands are the same thick lens shape as the
            // main island, not the old 3-15 block shell.
            let thick = 7.0 + (n - 0.16) * 75.0;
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
    if kind == "crimson" {
        // Weeping vines hang from the cap: only start a strand
        // where a cap block actually stamped above it (corner cap
        // cells are randomly skipped, which left floating vines).
        for _i in 0..rng.randint(2, 5) {
            let vx = x + rng.randint(-2, 2);
            let vz = z + rng.randint(-2, 2);
            if !overlay.contains_key(&(vx, top, vz)) {
                continue;
            }
            let length = rng.randint(2, 6);
            for dy in 0..length {
                dim_put(overlay, bounds, vx, top - 1 - dy, vz,
                        "minecraft:weeping_vines");
            }
        }
    } else {
        // Twisting vines grow UP from the ground in vanilla;
        // they were hanging from the warped cap like weeping.
        for _i in 0..rng.randint(2, 5) {
            let vx = x + rng.randint(-2, 2);
            let vz = z + rng.randint(-2, 2);
            let length = rng.randint(2, 6);
            for dy in 0..length {
                dim_put(overlay, bounds, vx, y + dy, vz,
                        "minecraft:twisting_vines");
            }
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
    // Ores: quartz + gold veins (vanilla counts/sizes: quartz 16
    // veins of up to 14, gold 10 of up to 10; the old size 7/6 gave
    // quartz 22.8/chunk vs BDS 115.8), ancient debris (buried).
    for (ore, veins, size, y_lo, y_hi) in [
        ("minecraft:quartz_ore", 16, 14, 10, 117),
        ("minecraft:nether_gold_ore", 10, 10, 10, 117),
        // Ancient debris: one larger buried vein + one small vein.
        ("minecraft:ancient_debris", 1, 3, 8, 22),
        ("minecraft:ancient_debris", 1, 2, 8, 22),
    ] {
        for _v in 0..veins {
            let vx = cx * 16 + rng.randint(0, 15);
            let vz = cz * 16 + rng.randint(0, 15);
            let vy = rng.randint(y_lo, y_hi);
            // Vanilla vein size is the blob size, not a 1..size
            // roll; large veins spread over a 5x5x5 box.
            let spread = if size > 6 { 2 } else { 1 };
            for _b in 0..size {
                let x = vx + rng.randint(-spread, spread);
                let y = (vy + rng.randint(-spread, spread)).clamp(5, 122);
                let z = vz + rng.randint(-spread, spread);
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
    // Glowstone clusters hanging from the ceiling: usually none or
    // one small cluster per chunk (BDS 6.4/chunk; the old 2-6 big
    // clusters made 40.2/chunk). Only into open cavern air.
    let clusters = if rng.random() < 0.30 {
        0
    } else if rng.random() < 0.85 {
        1
    } else {
        2
    };
    for _i in 0..clusters {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let ceiling = cols[(lx * 16 + lz) as usize].1;
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1),
                         (1, 1), (-1, -1), (1, -1), (-1, 1)] {
            for dy in 0..rng.randint(1, 3) {
                let (gx, gy, gz) = (x + dx, ceiling - 1 - dy, z + dz);
                if rng.random() < 0.45
                    && nether_terrain_name(gen, gx, gy, gz, None)
                        == "minecraft:air"
                {
                    dim_put(overlay, bounds, gx, gy, gz,
                            "minecraft:glowstone");
                }
            }
        }
    }
    // surface features per biome
    for _i in 0..28 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let (floor, ceiling, biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if pillar || floor <= NETHER_LAVA_LEVEL {
            continue;
        }
        let (x, z, y) = (cx * 16 + lx, cz * 16 + lz, floor + 1);
        let roll = rng.random();
        // Huge fungi need headroom under the ceiling mass; on low
        // shelf floors only ground cover grows.
        let headroom = ceiling - floor >= 14;
        match biome {
            BIOME_CRIMSON_FOREST => {
                if roll < 0.16 && headroom {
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
                if roll < 0.13 && headroom {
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
    // Overlapping bastion pieces (walls/corners/extensions stamped
    // over each other) can orphan lanterns/banners: validate.
    repair_floating_attachments(overlay, &|x, y, z| {
        y <= nether_column(gen, x, z).0
    });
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
    // Nether ruined portals use the blackstone-replace variant
    // with mossiness decay (Horizon ruined_portal.rs setups).
    place_template(
        overlay, bounds, &name, ox, y, oz,
        PlaceOpts { rot, mirror, skip_air: true, ..Default::default() }
            .with_processors(&[
                crate::jigsaw::Processor::BlackstoneReplace,
                crate::jigsaw::Processor::Mossify(0.2),
            ]),
        None);
    repair_floating_attachments(overlay, &|x, yy, z| {
        yy <= nether_column(gen, x, z).0
    });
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
    repair_floating_attachments(overlay, &|x, y, z| {
        y <= end_column(gen, x, z).0
    });
}

/// Exit portal + obsidian pillars (bedrock caps, iron-bar cages on
/// two; Python places no end-crystal blocks) + spawn platform +
/// gateway. Bounds are widened like Python so the platform/gateway
/// outside +-80 are included.
///
/// NOTE (server state): vanilla's exit portal is inactive (bedrock
/// fountain, no portal blocks, no dragon egg) until the dragon
/// dies. This builder has no dragon state, so it stamps the
/// post-dragon form; the server must clear the 3x3 portal cells
/// and the egg on first End entry and restore them on dragon
/// death, or accept the always-open exit as a deliberate
/// simplification. Do not silently ship either without deciding.
pub fn build_end_main_island(overlay: &mut Overlay, _bounds: Bounds,
                             _ox: i32, _oz: i32, _rng: &mut PyRandom,
                             gen: &Gen) {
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
                // Exact disc radius, and the pillar foot sits at
                // the island underside instead of running to y0:
                // BDS main-island chunks carry 3,019 obsidian/chunk
                // vs the old model's 5,402 on identical coords.
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let foot = (end_column(gen, px + dx, pz + dz).1 - 2)
                    .max(12);
                for y in foot..top {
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

/// Which dimension structure (if any) reaches chunk (`cx`, `cz`),
/// with its origin. SERVER HOOK (loot/spawner correctness): the
/// chunk materialiser's fallback scan currently gives every
/// nether chest `nether_fortress` loot and every nether spawner
/// blaze, so bastion chests/spawners are wrong. Use this to name
/// the structure, then `structures::records_from_overlay(name,
/// origin, overlay)` / `loot_table_for_structure` /
/// `spawner_mob_for` for the exact vanilla table/mob
/// (bastion_other + magma_cube, nether_bridge + blaze,
/// end_city_treasure, ruined_portal).
pub fn dimension_structure_at(dim: i32, cx: i32, cz: i32, seed: i64)
    -> Option<(&'static str, (i32, i32))>
{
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
                if let Some((ox, oz)) =
                    dimension_structure_origin(name, rx, rz, seed)
                {
                    if (ox - (cx * 16 + 8)).abs() <= radius + 16
                        && (oz - (cz * 16 + 8)).abs() <= radius + 16
                    {
                        return Some((name, (ox, oz)));
                    }
                }
            }
        }
    }
    None
}

/// Structure records (loot/spawners/POIs) for the dimension
/// structure reaching chunk (`cx`, `cz`), derived from its
/// stamped overlay slice — the one-call server hook that
/// replaces the materialiser fallback scan (every nether
/// chest = fortress loot, every spawner = blaze). Returns
/// records already filtered to this chunk; materialise once
/// per record key, exactly like overworld
/// `structure_records_for_chunk`. Wave-2 lane B.
pub fn dimension_structure_records(
    dim: i32, cx: i32, cz: i32, seed: i64, overlay: &Overlay,
) -> Option<StructureRecords> {
    let (name, origin) = dimension_structure_at(dim, cx, cz, seed)?;
    let records = records_from_overlay(name, origin, overlay)
        .in_chunk(cx, cz);
    if records.is_empty() {
        None
    } else {
        Some(records)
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
    dimension_level_chunk_packet_with_tail(
        cx, cz, dim, seed, edits, biome_overrides, &[])
}

/// Dimension LevelChunk with block-entity NBT tail (0.7.0): the
/// tail is appended after the border-blocks byte, mirroring
/// `worldgen::level_chunk_packet_with_tail`.
pub fn dimension_level_chunk_packet_with_tail(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
    block_entity_tail: &[u8],
) -> Vec<u8> {
    let (sub_count, mut payload) =
        dimension_chunk_payload(cx, cz, dim, seed, edits, biome_overrides);
    payload.extend_from_slice(block_entity_tail);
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
/// radius of `target` (Bedrock: 128 in BOTH dimensions,
/// 072-wiki W104; Java 128/16 was leakage); returns arrival
/// feet pos or None. `candidates` is Python's CREATED_PORTALS[dim]
/// followed by edited-block positions in that dimension, in order.
pub fn find_destination_portal<F>(
    dim: i32, target: (i32, i32, i32),
    candidates: &[(i32, i32, i32)], name_at: F,
) -> Option<(f64, f64, f64)>
where
    F: Fn(i32, i32, i32) -> String,
{
    let _ = dim;
    let radius: i64 = 128;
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
        // Interior bottom just above the cavern floor (or the lava
        // surface); the floor scan guarantees 3 air above a real
        // floor, and the ceiling cap only applies when it still
        // leaves the portal above the floor.
        let y = (floor + 1).clamp(NETHER_LAVA_LEVEL + 2, 110);
        if ceiling - 4 >= y {
            y.min(ceiling - 4)
        } else {
            y
        }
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
        // Column sanity: cavern floor is the lava surface or a
        // walkable shelf at/below y100, ceiling underside above it.
        for (x, z) in [(0, 0), (100, 50), (-300, 200), (1000, -1000)] {
            let (floor, ceiling, biome, _) = nether_column(&gen, x, z);
            assert!((31..=100).contains(&floor), "{}", floor);
            assert!(ceiling > floor && ceiling <= 121,
                    "floor {} ceiling {}", floor, ceiling);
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
    fn end_columns_thick_main_island() {
        let gen = Gen::new(WORLD_SEED);
        // Thick lens island (was (63, 39) / (56, 45) in the thin
        // shell model; BDS end_stone/chunk was 2.9x the old model).
        let (top, bottom) = end_column(&gen, 0, 0);
        assert_eq!(top, 63);
        assert!(top - bottom >= 40, "centre thickness {}", top - bottom);
        let (top, bottom) = end_column(&gen, 50, 0);
        assert!((52..=62).contains(&top), "top {}", top);
        assert!(top - bottom >= 22, "r50 thickness {}", top - bottom);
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
            // Pillars now foot at the island underside (BDS
            // obsidian/chunk), so the overlay is smaller than the
            // old run-to-y0 pillars.
            ("end_main", 0, 0, 35000),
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

    /// Distributional regression vs the BDS black-box census in
    /// docs/gaps-070/generation-070.md (seed 20261214, nether origin
    /// 28 chunks / end main island 10 chunks, same-coord subsets).
    /// Bounds are directional with wide margins, not seed-fitted
    /// exact values: BDS nether blocks/chunk 22,538, lava 2,404,
    /// lava-surface cols 99.3%, blackstone 125, warped nylium 219,
    /// magma 72, gravel 116, quartz 116, glowstone 6.4, band solid
    /// 70/13/65/97%, air y5-122 33.9%, warped biome 49.1% there.
    /// Old velors: 17,006 / 10 / 1.1% / 1,626 / 16 / 0.3 / 5 / 22.8
    /// / 40.2 / 100-24-0.2-83 / 52.2% / 8.5%. End BDS end_stone
    /// 8,354 + obsidian 3,019 per chunk; old velors 2,889 / 5,402.
    #[test]
    fn dimension_distribution_vs_bds_census() {
        use std::collections::HashMap;
        fn census(dim: i32, seed: i64, range: std::ops::RangeInclusive<i32>)
            -> (HashMap<String, u64>, [u64; 4], u64, u64, HashMap<i32, u64>, usize)
        {
            let reg = registry();
            let mut hist: HashMap<String, u64> = HashMap::new();
            let mut band_solid = [0u64; 4];
            let mut lava_surface = 0u64;
            let mut air_mid = 0u64;
            let mut biomes: HashMap<i32, u64> = HashMap::new();
            let mut chunks = 0usize;
            for cx in range.clone() {
                for cz in range.clone() {
                    chunks += 1;
                    let chunk = generate_dimension_chunk(cx, cz, dim, seed);
                    for &b in &chunk.biomes {
                        *biomes.entry(b).or_default() += 1;
                    }
                    for lx in 0..16 {
                        for lz in 0..16 {
                            let name_at = |y: i32| {
                                reg.by_hash.get(&chunk.block_at(lx, y, lz))
                                    .map(|(n, _)| n.as_str())
                                    .unwrap_or("?")
                            };
                            if dim == DIM_NETHER
                                && name_at(31) == "minecraft:lava"
                                && name_at(32) == "minecraft:air"
                            {
                                lava_surface += 1;
                            }
                            for y in 0..=127 {
                                let name = name_at(y);
                                if name == "minecraft:air" {
                                    if (5..=122).contains(&y) {
                                        air_mid += 1;
                                    }
                                    continue;
                                }
                                *hist.entry(name.to_string())
                                    .or_default() += 1;
                                if dim == DIM_NETHER
                                    && name != "minecraft:lava"
                                    && name != "minecraft:flowing_lava"
                                {
                                    band_solid[(y / 32) as usize] += 1;
                                }
                            }
                            if dim == DIM_END {
                                for y in 128..=160 {
                                    let name = name_at(y);
                                    if name != "minecraft:air" {
                                        *hist.entry(name.to_string())
                                            .or_default() += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            (hist, band_solid, lava_surface, air_mid, biomes, chunks)
        }
        let per = |hist: &HashMap<String, u64>, chunks: usize, name: &str| {
            *hist.get(name).unwrap_or(&0) as f64 / chunks as f64
        };
        // Nether origin area, measured seed.
        let (hist, bands, lava_surf, air_mid, biomes, chunks) =
            census(DIM_NETHER, WORLD_SEED, -2..=2);
        let cols = (chunks * 256) as f64;
        let blocks: u64 = hist.values().sum();
        let band_pct: Vec<f64> = bands.iter()
            .map(|&b| 100.0 * b as f64 / (cols * 32.0)).collect();
        eprintln!("nether origin: blocks/chunk {:.0} lava {:.0} \
                   lava_surf {:.1}% blackstone {:.0} warped_nylium {:.0} \
                   magma {:.0} gravel {:.0} quartz {:.0} glowstone {:.1} \
                   bands {:?} air {:.1}% biomes {:?}",
                  blocks as f64 / chunks as f64,
                  per(&hist, chunks, "minecraft:lava"),
                  100.0 * lava_surf as f64 / cols,
                  per(&hist, chunks, "minecraft:blackstone"),
                  per(&hist, chunks, "minecraft:warped_nylium"),
                  per(&hist, chunks, "minecraft:magma"),
                  per(&hist, chunks, "minecraft:gravel"),
                  per(&hist, chunks, "minecraft:quartz_ore"),
                  per(&hist, chunks, "minecraft:glowstone"),
                  band_pct.iter().map(|v| format!("{v:.0}"))
                      .collect::<Vec<_>>(),
                  100.0 * air_mid as f64 / (cols * 118.0),
                  biomes.iter().map(|(b, n)| (*b, format!(
                      "{:.1}%", 100.0 * *n as f64 / cols)))
                      .collect::<Vec<_>>());
        assert!(blocks as f64 / chunks as f64 > 19_000.0);
        assert!(per(&hist, chunks, "minecraft:lava") > 900.0,
                "lava sea volume");
        assert!(100.0 * lava_surf as f64 / cols > 25.0,
                "lava surface columns");
        assert!(per(&hist, chunks, "minecraft:blackstone") < 450.0);
        assert!(band_pct[2] > 35.0, "ceiling mass band y64-95");
        assert!(band_pct[0] < 92.0, "under-lava volume not all rock");
        assert!(100.0 * air_mid as f64 / (cols * 118.0) < 46.0);
        assert!(per(&hist, chunks, "minecraft:glowstone") < 20.0);
        assert!(per(&hist, chunks, "minecraft:quartz_ore") > 45.0);
        // Same shape on an unrelated seed (not origin-fitted).
        let (hist, bands, lava_surf, _, _, chunks) =
            census(DIM_NETHER, 42, -1..=1);
        let cols = (chunks * 256) as f64;
        eprintln!("nether seed42: lava/chunk {:.0} lava_surf {:.1}% \
                   blackstone {:.0} band64-95 {:.0}%",
                  per(&hist, chunks, "minecraft:lava"),
                  100.0 * lava_surf as f64 / cols,
                  per(&hist, chunks, "minecraft:blackstone"),
                  100.0 * bands[2] as f64 / (cols * 32.0));
        assert!(per(&hist, chunks, "minecraft:lava") > 700.0);
        assert!(100.0 * bands[2] as f64 / (cols * 32.0) > 30.0);
        assert!(per(&hist, chunks, "minecraft:blackstone") < 600.0);
        // Warped share over a wide sample (not just the origin):
        // clearly above the old ~8-15%, wastes still most common.
        let gen = Gen::new(WORLD_SEED);
        let mut counts: HashMap<i32, u64> = HashMap::new();
        for x in (-3000..3000).step_by(29) {
            for z in (-3000..3000).step_by(31) {
                *counts.entry(nether_biome_at(&gen, x, z))
                    .or_default() += 1;
            }
        }
        let total: u64 = counts.values().sum();
        let warped = 100.0 * counts[&BIOME_WARPED_FOREST] as f64
            / total as f64;
        eprintln!("biome shares: {:?}", counts.iter().map(|(b, n)| {
            (*b, format!("{:.1}%", 100.0 * *n as f64 / total as f64))
        }).collect::<Vec<_>>());
        assert!(warped > 13.0, "warped share {warped:.1}%");
        assert!(counts[&BIOME_HELL] >= counts[&BIOME_WARPED_FOREST]);
        // End main island totals over the whole island footprint
        // (pillars sit at r42-45, outside the central chunks; BDS
        // per-chunk figures are over its 10 sampled island chunks).
        let (hist, _, _, _, _, chunks) =
            census(DIM_END, WORLD_SEED, -3..=3);
        let end_stone = *hist.get("minecraft:end_stone").unwrap_or(&0);
        let obsidian = *hist.get("minecraft:obsidian").unwrap_or(&0);
        eprintln!("end main totals ({chunks} chunks): end_stone \
                   {end_stone} obsidian {obsidian}");
        assert!(end_stone > 300_000, "main island thickness");
        assert!((20_000..55_000).contains(&obsidian),
                "pillar volume {obsidian}");
    }

    #[test]
    fn end_portal_activation_072() {
        let centre = (44, -20, 0);
        let good: [EndPortalRingCell; 12] = END_PORTAL_RING.map(
            |(dx, dz)| (true, end_portal_frame_direction(dx, dz), true));
        let cells = end_portal_activation(centre, &good)
            .expect("complete ring activates");
        assert_eq!(cells.len(), 9);
        assert!(cells.contains(&centre));
        assert!(cells.iter().all(|c| c.1 == centre.1));
        // Missing eye, wrong facing, missing frame: no activation.
        for i in 0..12 {
            let mut ring = good;
            ring[i].2 = false;
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "eye {} missing", i);
            let mut ring = good;
            ring[i].1 = match ring[i].1 {
                "east" => "south", "south" => "west",
                "west" => "north", _ => "east",
            };
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "frame {} misdirected", i);
            let mut ring = good;
            ring[i].0 = false;
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "frame {} missing", i);
        }
        // Direction encoding faces the centre on every side.
        assert_eq!(end_portal_frame_direction(-2, 0), "east");
        assert_eq!(end_portal_frame_direction(2, 0), "west");
        assert_eq!(end_portal_frame_direction(0, -2), "south");
        assert_eq!(end_portal_frame_direction(0, 2), "north");
    }

    #[test]
    fn end_spawn_platform_072() {
        let cells = end_spawn_platform_cells();
        assert_eq!(cells.len(), 100);
        let obsidian = cells.iter()
            .filter(|(_, n)| *n == "minecraft:obsidian").count();
        assert_eq!(obsidian, 25);
        assert!(cells.iter().all(|((x, y, z), n)| {
            (98..=102).contains(x) && (-2..=2).contains(z)
                && if *n == "minecraft:obsidian" {
                    *y == END_SPAWN_PLATFORM.1
                } else {
                    (END_SPAWN_PLATFORM.1 + 1
                     ..=END_SPAWN_PLATFORM.1 + 3).contains(y)
                }
        }));
        // The generated main island actually contains the platform
        // and the exit portal.
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        let gen = Gen::new(WORLD_SEED);
        build_end_main_island(&mut overlay, (-130, -130, 140, 130),
                              0, 0, &mut rng, &gen);
        let name_at = |pos: (i32, i32, i32)| {
            overlay.get(&pos)
                .and_then(|rt| registry().by_hash.get(rt))
                .map(|(n, _)| n.as_str())
        };
        assert_eq!(name_at(END_SPAWN_PLATFORM),
                   Some("minecraft:obsidian"));
        assert_eq!(name_at((0, END_EXIT_PORTAL_Y, 0)),
                   Some("minecraft:end_portal"));
    }


    #[test]
    fn dimension_structure_records_wave2_b() {
        // Empty overlay / no structure: no records, no panic.
        let overlay = Overlay::default();
        assert!(dimension_structure_records(
            DIM_OVERWORLD, 0, 0, WORLD_SEED, &overlay).is_none());
        // A fortress chunk overlay yields fortress-named loot /
        // blaze spawner records through the one-call hook.
        let mut found = false;
        'outer: for cx in -40..40 {
            for cz in -40..40 {
                if let Some((name, _)) = dimension_structure_at(
                    DIM_NETHER, cx, cz, WORLD_SEED)
                {
                    if name != "nether_fortress" {
                        continue;
                    }
                    let ov = dim_chunk_overlay(
                        DIM_NETHER, cx, cz, WORLD_SEED);
                    if let Some(records) = dimension_structure_records(
                        DIM_NETHER, cx, cz, WORLD_SEED, &ov)
                    {
                        assert!(records.loot.iter().all(
                            |l| l.loot_table.contains("nether")));
                        assert!(records.spawners.iter().all(
                            |s| s.mob == "minecraft:blaze"));
                        found = true;
                        break 'outer;
                    }
                }
            }
        }
        assert!(found, "a fortress chunk with records exists");
    }

}
