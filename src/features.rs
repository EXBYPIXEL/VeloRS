//! Feature placement rules + generation metrics (generation worker 2).
//!
//! Scope: caves / ores / surface features / trees toward Bedrock
//! vanilla, and *no floating spawns*. This module is deliberately
//! separate from `worldgen.rs` (worker 1 owns terrain/biomes there)
//! so the two generation workers never edit the same file.
//!
//! What lives here:
//! - Vanilla ore-batch and carver tables (the same numbers
//!   `worldgen::ORE_BATCHES` / carver probabilities use, exposed for
//!   docs, config and tests instead of being private constants).
//! - Placement/support rules for every generated feature family:
//!   gravity blocks, plants, tall plants, snow, cactus, reeds,
//!   bamboo, underwater plants/coral (the "dry seagrass" bug),
//!   lily pads, vines/cocoa/bee nests, propagules, dripstone,
//!   glow lichen / sculk vein, amethyst buds, hanging roots,
//!   spore blossom, chorus, nether wart, floating logs/leaves.
//! - `audit_chunk` metrics over a generated chunk (floating count,
//!   dry-underwater count, ore counts, cave-air fraction, logs).
//! - `fix_chunk`: removes every block the audit flags, so the
//!   integrator can run it as a final pass after decoration +
//!   structures (see PARALLEL_NOTES.md). `worldgen` already runs
//!   its own `validate_chunk_features`; this pass is the stricter
//!   superset (logs, dripstone, lichen, buds, chorus, ...).
//!
//! Honest limit: Bedrock generation is closed-source. These tables
//! follow the documented Java/Bedrock-shared feature data (wiki +
//! vanilla data packs) and observed Bedrock behaviour; they are
//! not byte-for-byte Mojang code.

use std::collections::HashMap;

use crate::registry::registry;
use crate::worldgen::{ChunkData, MIN_Y};

/// Vanilla sea-level datum; top water block is y=62.
pub const SEA_LEVEL: i32 = 63;

// ---------------------------------------------------------------------------
// Vanilla feature tables
// ---------------------------------------------------------------------------

/// One ore batch: (ore, attempts/chunk, vein size, y_lo, y_hi,
/// triangle peak, air-exposure discard chance, biome gate).
/// Mirrors `worldgen::ORE_BATCHES` (vanilla ore distribution).
pub struct OreBatch {
    pub ore: &'static str,
    pub attempts: i32,
    pub size: i32,
    pub y_lo: i32,
    pub y_hi: i32,
    pub peak: Option<i32>,
    pub air_discard: f64,
    pub biome_gate: Option<&'static str>,
}

pub const ORE_BATCHES: &[OreBatch] = &[
    OreBatch { ore: "coal_ore", attempts: 20, size: 17, y_lo: 0, y_hi: 192, peak: Some(96), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "coal_ore", attempts: 30, size: 17, y_lo: 136, y_hi: 320, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "copper_ore", attempts: 16, size: 10, y_lo: -16, y_hi: 112, peak: Some(48), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 10, size: 4, y_lo: -64, y_hi: 72, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 10, size: 10, y_lo: -24, y_hi: 56, peak: Some(16), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 90, size: 9, y_lo: 80, y_hi: 320, peak: Some(232), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "gold_ore", attempts: 4, size: 9, y_lo: -64, y_hi: 32, peak: Some(-16), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "gold_ore", attempts: 50, size: 9, y_lo: 32, y_hi: 256, peak: None, air_discard: 0.0, biome_gate: Some("badlands") },
    OreBatch { ore: "redstone_ore", attempts: 4, size: 8, y_lo: -64, y_hi: 15, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "redstone_ore", attempts: 8, size: 8, y_lo: -96, y_hi: -32, peak: Some(-64), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "lapis_ore", attempts: 2, size: 7, y_lo: -32, y_hi: 32, peak: Some(0), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "lapis_ore", attempts: 4, size: 7, y_lo: -64, y_hi: 64, peak: None, air_discard: 1.0, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 7, size: 4, y_lo: -144, y_hi: 16, peak: Some(-64), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 4, size: 8, y_lo: -144, y_hi: 16, peak: Some(-64), air_discard: 1.0, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 2, size: 8, y_lo: -64, y_hi: -4, peak: None, air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "emerald_ore", attempts: 100, size: 3, y_lo: -16, y_hi: 320, peak: Some(232), air_discard: 0.0, biome_gate: Some("mountains") },
    // gold_lower: 0.5 tries/chunk in worldgen (gate rolls the half).
    OreBatch { ore: "gold_ore", attempts: 1, size: 9, y_lo: -64, y_hi: -48, peak: None, air_discard: 0.5, biome_gate: Some("gold_lower_half") },
    OreBatch { ore: "infested_stone", attempts: 14, size: 8, y_lo: 0, y_hi: 64, peak: None, air_discard: 0.0, biome_gate: Some("mountains") },
];

/// Rough expected ore blocks per chunk for a batch (veins lose
/// blocks to air/caves/discard; used for metric sanity ranges).
pub fn expected_ore_blocks(batch: &OreBatch) -> f64 {
    batch.attempts as f64 * batch.size as f64
        * (1.0 - batch.air_discard * 0.5) * 0.55
}

/// Cave carver kinds with vanilla probabilities / y ranges.
pub struct CarverConfig {
    pub kind: &'static str,
    pub probability: f64,
    pub y_lo: i32,
    pub y_hi: i32,
}

pub const CARVERS: &[CarverConfig] = &[
    CarverConfig { kind: "cave", probability: 0.15, y_lo: -56, y_hi: 180 },
    CarverConfig { kind: "cave_extra_underground", probability: 0.07, y_lo: -56, y_hi: 47 },
    CarverConfig { kind: "canyon", probability: 0.01, y_lo: 10, y_hi: 67 },
];

/// One underground stone blob batch. Mirrors the `BLOBS` table
/// in `worldgen::underground_features_uncached` (vanilla
/// attempts/y-ranges/targets; ellipsoid radii calibrated so the
/// placed counts match BDS histograms — size-64 granite/
/// diorite/andesite/tuff ran 15-40% low at the old radii).
pub struct BlobBatch {
    pub block: &'static str,
    pub attempts: i32,
    pub y_lo: i32,
    pub y_hi: i32,
    /// Horizontal ellipsoid radius range.
    pub rx: (f64, f64),
    /// Vertical ellipsoid radius range.
    pub ry: (f64, f64),
    /// 0 = stone only, 1 = deepslate only, 2 = either.
    pub target: u8,
}

pub const STONE_BLOBS: &[BlobBatch] = &[
    BlobBatch { block: "granite", attempts: 2, y_lo: 0, y_hi: 60, rx: (4.0, 8.0), ry: (3.0, 6.0), target: 0 },
    BlobBatch { block: "diorite", attempts: 2, y_lo: 0, y_hi: 60, rx: (4.0, 8.0), ry: (3.0, 6.0), target: 0 },
    BlobBatch { block: "andesite", attempts: 2, y_lo: 0, y_hi: 60, rx: (4.0, 8.0), ry: (3.0, 6.0), target: 0 },
    BlobBatch { block: "tuff", attempts: 2, y_lo: -64, y_hi: 0, rx: (4.2, 8.4), ry: (3.15, 6.3), target: 1 },
    BlobBatch { block: "dirt", attempts: 7, y_lo: 0, y_hi: 160, rx: (2.6, 4.2), ry: (1.9, 3.4), target: 0 },
    BlobBatch { block: "gravel", attempts: 14, y_lo: -64, y_hi: 320, rx: (2.6, 4.2), ry: (1.9, 3.4), target: 2 },
];

/// Mean ellipsoid volume of a blob batch before clipping.
pub fn blob_mean_volume(batch: &BlobBatch) -> f64 {
    let rx = (batch.rx.0 + batch.rx.1) / 2.0;
    let ry = (batch.ry.0 + batch.ry.1) / 2.0;
    4.0 / 3.0 * std::f64::consts::PI * rx * ry * rx
}

// ---------------------------------------------------------------------------
// Placement / support rules
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IssueKind {
    GravityFloating,
    UnsupportedPlant,
    DryUnderwater,
    FloatingLog,
    FloatingLeaves,
    HangingUnsupported,
    AdjacentUnsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issue {
    pub lx: i32,
    pub y: i32,
    pub lz: i32,
    pub kind: IssueKind,
}

const SOIL: &[&str] = &[
    "grass_block", "dirt", "podzol", "mycelium", "coarse_dirt",
    "rooted_dirt", "moss_block", "pale_moss_block", "mud",
    "muddy_mangrove_roots", "farmland", "grass_path", "dirt_path",
];

const FLOWERS: &[&str] = &[
    "dandelion", "poppy", "blue_orchid", "allium", "azure_bluet",
    "red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
    "oxeye_daisy", "cornflower", "lily_of_the_valley", "wither_rose",
    "torchflower", "pitcher_plant", "eyeblossom", "closed_eyeblossom",
    "open_eyeblossom", "wildflowers", "cactus_flower", "firefly_bush",
];

fn is_air(s: &str) -> bool {
    matches!(s, "air" | "cave_air" | "void_air" | "")
}
fn is_water(s: &str) -> bool {
    matches!(s, "water" | "flowing_water")
}
fn is_log(s: &str) -> bool {
    s.ends_with("_log") || s.ends_with("_wood") || s.ends_with("_stem")
        || s.ends_with("_hyphae") || s == "bamboo_block"
        || s == "stripped_bamboo_block"
}
fn is_leaves(s: &str) -> bool {
    s.ends_with("_leaves") || s == "mangrove_roots"
}
fn is_solid(s: &str) -> bool {
    !is_air(s) && !is_water(s)
        && !matches!(s, "lava" | "flowing_lava")
}

/// Audit a name grid. `name(lx, y, lz)` returns the short block
/// name ("grass_block", "air", ...); out-of-chunk columns should
/// return "air" (border blocks get the benefit of the doubt for
/// horizontal-support rules, matching worldgen's validator).
pub fn audit_names<F: Fn(i32, i32, i32) -> &'static str>(
    name: F, top_y: i32,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    for y in MIN_Y + 1..=top_y {
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let s = name(lx, y, lz);
                if is_air(s) {
                    continue;
                }
                let below = name(lx, y - 1, lz);
                let above = name(lx, y + 1, lz);
                let border = lx == 0 || lx == 15 || lz == 0 || lz == 15;
                let horiz = [name(lx + 1, y, lz), name(lx - 1, y, lz),
                             name(lx, y, lz + 1), name(lx, y, lz - 1)];
                let kind = if matches!(s, "sand" | "red_sand" | "gravel"
                                       | "suspicious_sand"
                                       | "suspicious_gravel"
                                       | "concrete_powder"
                                       | "white_concrete_powder")
                    || s.ends_with("_concrete_powder")
                {
                    (is_air(below) || is_water(below)
                     || matches!(below, "lava" | "flowing_lava"))
                        .then_some(IssueKind::GravityFloating)
                } else if is_log(s) {
                    // A trunk segment needs log/soil below or a
                    // horizontal log (branches); a lone log in air
                    // is a floating-tree remnant.
                    (!is_solid(below)
                     && !( -1..=1).any(|dx| (-1..=0).any(|dy| (-1..=1).any(|dz|
                         !(dx==0&&dy==0&&dz==0) && is_log(name(lx+dx,y+dy,lz+dz)))))
                     && !border)
                        .then_some(IssueKind::FloatingLog)
                } else if is_leaves(s) {
                    (!border
                     && !horiz.iter().any(|n| is_leaves(n) || is_log(n))
                     && !is_leaves(below) && !is_log(below)
                     && !is_leaves(above) && !is_log(above))
                        .then_some(IssueKind::FloatingLeaves)
                } else if matches!(s, "short_grass" | "fern" | "deadbush"
                                   | "sweet_berry_bush" | "brown_mushroom"
                                   | "red_mushroom" | "pink_petals"
                                   | "azalea" | "flowering_azalea"
                                   | "small_dripleaf_block" | "moss_carpet"
                                   | "pale_moss_carpet" | "leaf_litter"
                                   | "bush" | "short_dry_grass"
                                   | "tall_dry_grass")
                    || FLOWERS.contains(&s)
                    || s.ends_with("_sapling")
                {
                    let ok = if s == "deadbush" {
                        matches!(below, "sand" | "red_sand" | "terracotta"
                                 | "hardened_clay")
                            || SOIL.contains(&below)
                    } else if matches!(s, "moss_carpet"
                                       | "pale_moss_carpet" | "leaf_litter") {
                        is_solid(below)
                    } else if matches!(s, "brown_mushroom"
                                       | "red_mushroom") {
                        SOIL.contains(&below)
                            || matches!(below, "stone" | "deepslate"
                                        | "netherrack" | "sculk"
                                        | "soul_soil")
                    } else if s == "small_dripleaf_block" {
                        SOIL.contains(&below) || below == "clay"
                    } else {
                        SOIL.contains(&below)
                    };
                    (!ok).then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "tall_grass" | "large_fern"
                                   | "sunflower" | "lilac" | "rose_bush"
                                   | "peony" | "pitcher_plant") {
                    (below != s && !SOIL.contains(&below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "snow_layer" {
                    (is_air(below) || is_water(below)
                     || below == "snow_layer")
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "cactus" {
                    (!matches!(below, "sand" | "red_sand" | "cactus")
                     || horiz.iter().any(|n| is_solid(n)))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "reeds" {
                    (below != "reeds"
                     && (!SOIL.contains(&below)
                         && !matches!(below, "sand" | "red_sand" | "clay")
                         || (!border && ![(1, 0), (-1, 0), (0, 1), (0, -1)]
                             .iter().any(|&(dx, dz)| {
                                 is_water(name(lx + dx, y - 1, lz + dz))
                             }))))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "bamboo" || s == "bamboo_sapling" {
                    (below != "bamboo" && !SOIL.contains(&below)
                     && !matches!(below, "sand" | "red_sand" | "gravel"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "seagrass" | "kelp" | "sea_pickle"
                                   | "tall_seagrass")
                    || s.ends_with("_coral_block")
                    || s.ends_with("_coral")
                    || s.ends_with("_coral_fan")
                {
                    // The dry-seagrass bug: underwater plants above
                    // sea level or with air below them.
                    (y >= SEA_LEVEL || is_air(below))
                        .then_some(IssueKind::DryUnderwater)
                } else if s == "waterlily" {
                    (!is_water(below)).then_some(IssueKind::DryUnderwater)
                } else if matches!(s, "vine" | "cocoa" | "bee_nest"
                                   | "pale_hanging_moss" | "cave_vines"
                                   | "cave_vines_body_with_berries"
                                   | "cave_vines_head_with_berries"
                                   | "twisting_vines" | "weeping_vines"
                                   | "hanging_roots" | "spore_blossom")
                {
                    let ok = border
                        || horiz.iter().any(|n| is_solid(n))
                        || is_log(above) || is_leaves(above)
                        || above == s || is_solid(above)
                        || is_solid(below);
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "mangrove_propagule" {
                    (!is_leaves(above) && above != "mangrove_propagule"
                     && !SOIL.contains(&below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "pointed_dripstone" {
                    (above != "dripstone_block"
                     && below != "dripstone_block"
                     && above != "pointed_dripstone"
                     && below != "pointed_dripstone")
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "glow_lichen" | "sculk_vein") {
                    (!border
                     && !horiz.iter().any(|n| is_solid(n))
                     && !is_solid(above) && !is_solid(below))
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if s.ends_with("_amethyst_bud")
                    || s == "amethyst_cluster"
                {
                    let adjacent = horiz.iter().chain([&above, &below])
                        .any(|n| *n == "amethyst_block"
                             || *n == "budding_amethyst");
                    (!border && !adjacent)
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "chorus_plant" | "chorus_flower") {
                    (below != "end_stone" && below != "chorus_plant"
                     && !horiz.iter().any(|n| *n == "chorus_plant"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "nether_wart" {
                    (below != "soul_sand")
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "crimson_fungus" | "warped_fungus"
                                   | "crimson_roots" | "warped_roots"
                                   | "nether_sprouts") {
                    (!matches!(below, "crimson_nylium" | "warped_nylium"
                               | "netherrack" | "soul_soil"
                               | "soul_sand"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "big_dripleaf" {
                    (below != "big_dripleaf" && !SOIL.contains(&below)
                     && below != "clay" && !is_water(below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    issues.push(Issue { lx, y, lz, kind });
                }
            }
        }
    }
    issues
}

// ---------------------------------------------------------------------------
// Chunk metrics + fix pass
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ChunkMetrics {
    pub issues: usize,
    pub gravity_floating: usize,
    pub dry_underwater: usize,
    pub unsupported_plants: usize,
    pub floating_logs: usize,
    pub floating_leaves: usize,
    pub hanging_unsupported: usize,
    pub adjacent_unsupported: usize,
    /// Ore block counts by short name (incl. deepslate variants
    /// folded into the base ore name).
    pub ores: HashMap<&'static str, usize>,
    pub logs: usize,
    pub leaves: usize,
    /// Air fraction below the surface height (cave volume proxy).
    pub cave_air_fraction: f64,
}

fn short(name: &str) -> &'static str {
    // Registry names are &'static in practice via leak in worldgen;
    // here we leak once per distinct runtime id through a cache in
    // the caller. This helper only strips the namespace.
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    // SAFETY of leak: bounded by distinct block names (<= 1253).
    Box::leak(s.to_string().into_boxed_str())
}

fn name_map(chunk: &ChunkData) -> HashMap<i32, &'static str> {
    let reg = registry();
    let mut map: HashMap<i32, &'static str> = HashMap::new();
    for &rt in &chunk.blocks {
        map.entry(rt).or_insert_with(|| {
            reg.by_hash.get(&rt).map(|(n, _)| short(n)).unwrap_or("air")
        });
    }
    map
}

pub fn audit_chunk(chunk: &ChunkData) -> ChunkMetrics {
    let names = name_map(chunk);
    let name_of = |lx: i32, y: i32, lz: i32| -> &'static str {
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return "air";
        }
        names.get(&chunk.block_at(lx, y, lz)).copied().unwrap_or("air")
    };
    let issues = audit_names(name_of, chunk.top_y);
    let mut m = ChunkMetrics {
        issues: issues.len(),
        ..Default::default()
    };
    for issue in &issues {
        match issue.kind {
            IssueKind::GravityFloating => m.gravity_floating += 1,
            IssueKind::DryUnderwater => m.dry_underwater += 1,
            IssueKind::UnsupportedPlant => m.unsupported_plants += 1,
            IssueKind::FloatingLog => m.floating_logs += 1,
            IssueKind::FloatingLeaves => m.floating_leaves += 1,
            IssueKind::HangingUnsupported => m.hanging_unsupported += 1,
            IssueKind::AdjacentUnsupported => m.adjacent_unsupported += 1,
        }
    }
    let (mut below_total, mut below_air) = (0usize, 0usize);
    for lx in 0..16i32 {
        for lz in 0..16i32 {
            let h = chunk.heights[(lx * 16 + lz) as usize];
            for y in MIN_Y..=chunk.top_y {
                let s = name_of(lx, y, lz);
                if is_log(s) {
                    m.logs += 1;
                } else if is_leaves(s) {
                    m.leaves += 1;
                }
                if s.ends_with("_ore") {
                    let base = s.strip_prefix("deepslate_").unwrap_or(s);
                    *m.ores.entry(base).or_default() += 1;
                }
                if y < h - 2 {
                    below_total += 1;
                    if is_air(s) {
                        below_air += 1;
                    }
                }
            }
        }
    }
    m.cave_air_fraction = if below_total > 0 {
        below_air as f64 / below_total as f64
    } else {
        0.0
    };
    m
}

/// Remove every flagged block (set to air). Returns removed count.
/// Run as the final generation pass; iterate twice so cascades
/// (plant on a removed floating log, etc.) also clear.
pub fn fix_chunk(chunk: &mut ChunkData) -> usize {
    let air = crate::registry::air_hash();
    let mut removed = 0;
    for _ in 0..2 {
        let names = name_map(chunk);
        let issues = {
            let name_of = |lx: i32, y: i32, lz: i32| -> &'static str {
                if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
                    return "air";
                }
                names.get(&chunk.block_at(lx, y, lz))
                    .copied().unwrap_or("air")
            };
            audit_names(name_of, chunk.top_y)
        };
        if issues.is_empty() {
            break;
        }
        for issue in &issues {
            chunk.set_block(issue.lx, issue.y, issue.lz, air);
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::generate_chunk;

    fn grid(cells: &[((i32, i32, i32), &'static str)])
        -> impl Fn(i32, i32, i32) -> &'static str
    {
        let map: HashMap<(i32, i32, i32), &'static str> =
            cells.iter().copied().collect();
        move |x, y, z| map.get(&(x, y, z)).copied().unwrap_or("air")
    }

    #[test]
    fn floating_tree_and_dry_seagrass_flagged() {
        let g = grid(&[
            ((8, 80, 8), "oak_log"),
            ((8, 81, 8), "oak_log"),
            ((4, 70, 4), "seagrass"),
            ((5, 60, 5), "sand"),
            ((6, 64, 6), "short_grass"),
            ((7, 64, 7), "grass_block"),
            ((7, 65, 7), "short_grass"),
        ]);
        let issues = audit_names(g, 90);
        let kinds: Vec<IssueKind> = issues.iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&IssueKind::FloatingLog), "{issues:?}");
        assert!(kinds.contains(&IssueKind::DryUnderwater), "{issues:?}");
        assert!(kinds.contains(&IssueKind::GravityFloating), "{issues:?}");
        assert!(kinds.contains(&IssueKind::UnsupportedPlant), "{issues:?}");
        assert_eq!(issues.len(), 4, "{issues:?}");
    }

    #[test]
    fn supported_features_pass() {
        let g = grid(&[
            ((8, 63, 8), "grass_block"),
            ((8, 64, 8), "oak_log"),
            ((8, 65, 8), "oak_log"),
            ((7, 66, 8), "oak_leaves"),
            ((8, 66, 8), "oak_leaves"),
            ((4, 49, 4), "stone"),
            ((4, 50, 4), "sand"),
            ((4, 51, 4), "seagrass"),
            ((4, 52, 4), "water"),
            ((5, 62, 5), "stone"),
            ((5, 63, 5), "sand"),
            ((5, 64, 5), "cactus"),
            ((6, 62, 6), "water"),
            ((6, 63, 6), "waterlily"),
        ]);
        let issues = audit_names(g, 80);
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn generated_chunks_have_no_floating_after_fix() {
        let (mut total_removed, mut ores, mut cave) = (0, 0, 0.0);
        let n = 6;
        for i in 0..n {
            let mut chunk = generate_chunk(i * 7 - 10, i * 3 + 2, 42);
            let before = audit_chunk(&chunk);
            total_removed += fix_chunk(&mut chunk);
            let after = audit_chunk(&chunk);
            assert_eq!(after.gravity_floating, 0, "chunk {i}: {before:?}");
            assert_eq!(after.dry_underwater, 0, "chunk {i}");
            assert_eq!(after.unsupported_plants, 0, "chunk {i}");
            assert_eq!(after.floating_logs, 0, "chunk {i}");
            ores += after.ores.values().sum::<usize>();
            cave += after.cave_air_fraction;
        }
        // Metrics sanity: ores present, caves exist but not hollow.
        assert!(ores > 100, "ores={ores}");
        let cave = cave / n as f64;
        assert!((0.005..0.25).contains(&cave), "cave fraction {cave}");
        println!("removed={total_removed} ores={ores} cave={cave:.3}");
    }

    #[test]
    fn ore_table_sane() {
        for b in ORE_BATCHES {
            assert!(b.attempts > 0 && b.size > 0);
            assert!(b.y_lo < b.y_hi);
            assert!(expected_ore_blocks(b) > 0.0);
        }
        assert_eq!(CARVERS.len(), 3);
    }

    #[test]
    fn blob_table_and_cold_surface_support() {
        // Blob table mirrors worldgen: size-64 stone blobs are
        // much larger than size-33 dirt/gravel, tuff is the
        // deepslate-target batch.
        assert_eq!(STONE_BLOBS.len(), 6);
        for b in STONE_BLOBS {
            assert!(b.attempts > 0 && b.y_lo < b.y_hi, "{}", b.block);
            assert!(blob_mean_volume(b) > 100.0, "{}", b.block);
        }
        let tuff = STONE_BLOBS.iter().find(|b| b.block == "tuff").unwrap();
        assert_eq!(tuff.target, 1);
        assert!(blob_mean_volume(tuff) > 600.0);
        // freeze_top_layer output must survive the audit: snow
        // layer on spruce canopy and on packed ice, pointed
        // dripstone stacked on a dripstone_block base (floor
        // stalagmite and ceiling stalactite), moss carpet on
        // moss block.
        let g = grid(&[
            ((8, 69, 8), "grass_block"),
            ((8, 70, 8), "spruce_log"),
            ((8, 71, 8), "spruce_leaves"),
            ((7, 71, 8), "spruce_leaves"),
            ((8, 72, 8), "snow_layer"),
            ((4, 62, 4), "packed_ice"),
            ((4, 63, 4), "snow_layer"),
            ((5, 40, 5), "dripstone_block"),
            ((5, 41, 5), "pointed_dripstone"),
            ((5, 42, 5), "pointed_dripstone"),
            ((6, 50, 6), "dripstone_block"),
            ((6, 49, 6), "pointed_dripstone"),
            ((6, 48, 6), "pointed_dripstone"),
            ((9, 30, 9), "moss_block"),
            ((9, 31, 9), "moss_carpet"),
        ]);
        let issues = audit_names(g, 90);
        assert!(issues.is_empty(), "{issues:?}");
    }
}
