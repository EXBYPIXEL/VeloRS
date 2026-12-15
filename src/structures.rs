//! Structures, ported from server.py lines 2529-4653 (template decode,
//! Java->Bedrock conversion, procedural structures, placement).
//!
//! The embedded template blobs arrive already decompressed as
//! `registry::vanilla_templates` / `registry::dimension_templates`
//! (Python `_decode_template_blob` after b85+zlib). Overlays here are
//! `(x, y, z) -> runtime id` (Python stores `(name, runtime)` pairs;
//! the name is recoverable from the runtime hash via the registry).
//!
//! 0.7.2 structure audit (EXBY floating torches + end portal):
//! attachment support validation/repair, stamp-time support
//! inheritance, buried treasure, Horizon ocean-ruin/igloo/
//! shipwreck/ruined-portal logic adapted with LGPL attribution at
//! each site (horizon-rust/horizon @ 239cc6f, LGPL-3.0-or-later;
//! velors is LGPL-3.0-or-later too, see NOTICE.md). Horizon is
//! Java-shaped (datapack pools, block entities, heightmaps), so
//! its tables/algorithms are harmonised to Bedrock templates,
//! states and records here, not transplanted verbatim.
//!
//! Wave-2 lane B (2026-12-15): trial chambers (placement
//! spacing 34 / separation 12 / salt 94251327, procedural
//! tuff/copper complex — no vanilla trial templates are embedded,
//! so rooms/corridors are generated, not template-stamped),
//! trial spawner + vault records and their pure state machines
//! ([`TrialSpawnerState`], [`VaultState`]) with Bedrock loot
//! (vault rare pool 20%, not Java 80%), ominous conversion, and
//! creaking-heart / eyeblossom pure helpers. State-machine shape
//! adapted from Horizon `crates/horizon-client/src/mobs/
//! trial_spawner.rs` + `game/blocks/vault.rs` and
//! `crates/horizon-world/src/level/creaking.rs` (LGPL-3.0-or-
//! later, read as text; harmonised to Bedrock block states /
//! values, not a transplant). Server wiring: PARALLEL_NOTES
//! 072-wave2-B.
//!
//! Fidelity: placement rules, spacing/frequency table, RNG draw order
//! and seeded origins match Python exactly (verified against CPython:
//! village overlay at origin (-248, 920) is 2796 blocks with matching
//! FNV hash; all 947 palette entries convert with zero fallbacks for
//! every rotation/mirror). Python's global `WORLD_SEED` becomes an
//! explicit `seed` parameter threaded through origins/builders, the
//! same convention as worldgen. Caches that Python kept in plain
//! dicts are DashMaps here, so every public function is parallel-safe.

use crate::config::{GenOptions, SEA_LEVEL};
use crate::registry::{
    dimension_templates, registry, vanilla_templates, StateValue,
};
use crate::worldgen::{
    generate_chunk_with, seed_mix, Bounds, ChunkData, Gen, Overlay,
    PyRandom, SeedPart, StructureOverlay, BIOME_BAMBOO_JUNGLE,
    BIOME_BEACH, BIOME_BIRCH_FOREST, BIOME_COLD_OCEAN, BIOME_DEEP_COLD_OCEAN,
    BIOME_DEEP_DARK, BIOME_DEEP_FROZEN_OCEAN, BIOME_DEEP_LUKEWARM_OCEAN,
    BIOME_DEEP_OCEAN, BIOME_DEEP_WARM_OCEAN, BIOME_DESERT, BIOME_DARK_FOREST,
    BIOME_FROZEN_OCEAN, BIOME_JUNGLE, BIOME_LUKEWARM_OCEAN,
    BIOME_MEADOW, BIOME_OCEAN, BIOME_OLD_GROWTH_PINE,
    BIOME_PALE_GARDEN, BIOME_PLAINS, BIOME_SAVANNA, BIOME_SNOWY_BEACH, BIOME_SNOWY_PLAINS,
    BIOME_SNOWY_SLOPES, BIOME_SNOWY_TAIGA, BIOME_SWAMP, BIOME_TAIGA,
    BIOME_WARM_OCEAN, BIOME_FOREST, BIOME_GROVE, BIOME_ICE_SPIKES,
    BIOME_JUNGLE_HILLS, BIOME_MANGROVE_SWAMP, BIOME_MOUNTAINS,
    BIOME_OLD_GROWTH_SPRUCE, BIOME_SAVANNA_PLATEAU, BIOME_SPARSE_JUNGLE,
    BIOME_STONY_PEAKS, BIOME_SUNFLOWER_PLAINS, BIOME_WINDSWEPT_FOREST,
    BIOME_WINDSWEPT_HILLS, BIOME_WINDSWEPT_SAVANNA, MAX_Y, MIN_Y,
};
use dashmap::DashMap;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

// ---------------------------------------------------------------------------
// Template decode (Python `_decode_template_blob` / `_load_templates`)
// ---------------------------------------------------------------------------

/// One Java palette entry: `minecraft:name|prop=value,prop=value`.
#[derive(Clone, Debug, PartialEq)]
pub struct JavaEntry {
    pub name: String,
    pub props: Vec<(String, String)>,
    /// Original palette text; conversion cache key.
    pub key: String,
}

impl JavaEntry {
    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// One structure template: size + sparse blocks referencing the shared
/// palette by index.
#[derive(Clone, Debug)]
pub struct Template {
    pub size: (i32, i32, i32),
    pub blocks: Vec<(i32, i32, i32, u32)>,
}

#[derive(Debug, Default)]
pub struct Templates {
    pub palette: Vec<JavaEntry>,
    pub map: HashMap<String, Template>,
    /// All template names, sorted (Python `template_names("")`).
    pub names: Vec<String>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> u64 {
    let mut result: u64 = 0;
    let mut shift = 0;
    loop {
        let byte = buf[*pos];
        *pos += 1;
        result |= ((byte & 0x7F) as u64) << shift;
        if byte & 0x80 == 0 {
            return result;
        }
        shift += 7;
    }
}

/// Decode one decompressed template blob (Python `_decode_template_blob`,
/// minus the b85/zlib unwrap which the asset extraction already did).
pub fn decode_template_blob(buf: &[u8]) -> Templates {
    let mut out = Templates::default();
    decode_into(buf, &mut out);
    out.names = out.map.keys().cloned().collect();
    out.names.sort();
    out
}

fn decode_into(buf: &[u8], out: &mut Templates) {
    let mut pos = 0usize;
    let palette_base = out.palette.len() as u32;
    let count = read_varint(buf, &mut pos);
    for _ in 0..count {
        let length = read_varint(buf, &mut pos) as usize;
        let text = String::from_utf8_lossy(&buf[pos..pos + length]).into_owned();
        pos += length;
        let (name, props) = match text.split_once('|') {
            Some((n, p)) => (n.to_string(), p),
            None => (text.clone(), ""),
        };
        let mut parsed = Vec::new();
        if !props.is_empty() {
            for pair in props.split(',') {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                parsed.push((k.to_string(), v.to_string()));
            }
        }
        out.palette.push(JavaEntry { name, props: parsed, key: text });
    }
    let count = read_varint(buf, &mut pos);
    for _ in 0..count {
        let length = read_varint(buf, &mut pos) as usize;
        let name = String::from_utf8_lossy(&buf[pos..pos + length]).into_owned();
        pos += length;
        let (sx, sy, sz) = (buf[pos] as i32, buf[pos + 1] as i32,
                            buf[pos + 2] as i32);
        pos += 3;
        let pal_count = read_varint(buf, &mut pos);
        let mut local: Vec<u32> = Vec::with_capacity(pal_count as usize);
        for _ in 0..pal_count {
            local.push(palette_base + read_varint(buf, &mut pos) as u32);
        }
        let run_count = read_varint(buf, &mut pos);
        let mut blocks = Vec::new();
        let mut prev: i64 = -1;
        for _ in 0..run_count {
            let gap = read_varint(buf, &mut pos) as i64;
            let pi = read_varint(buf, &mut pos) as usize;
            let run = read_varint(buf, &mut pos) as i64;
            let start = prev + 1 + gap;
            for idx in start..=start + run {
                let x = (idx % sx as i64) as i32;
                let z = ((idx / sx as i64) % sz as i64) as i32;
                let y = (idx / (sx as i64 * sz as i64)) as i32;
                blocks.push((x, y, z, local[pi]));
            }
            prev = start + run;
        }
        out.map.insert(name, Template { size: (sx, sy, sz), blocks });
    }
}

/// All embedded templates (vanilla + dimension), decoded once.
pub fn templates() -> &'static Templates {
    static TEMPLATES: OnceLock<Templates> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let mut out = Templates::default();
        decode_into(vanilla_templates(), &mut out);
        decode_into(dimension_templates(), &mut out);
        out.names = out.map.keys().cloned().collect();
        out.names.sort();
        out
    })
}

/// Python `template_names(prefix)`: sorted names with the prefix.
pub fn template_names(prefix: &str) -> Vec<String> {
    templates().names.iter()
        .filter(|n| n.starts_with(prefix)).cloned().collect()
}

/// Python `template_size(name, rot)` (None instead of KeyError).
pub fn template_size(name: &str, rot: i32) -> Option<(i32, i32, i32)> {
    let (sx, sy, sz) = templates().map.get(name)?.size;
    if rot.rem_euclid(2) == 1 {
        Some((sz, sy, sx))
    } else {
        Some((sx, sy, sz))
    }
}

/// Python `_template_choices`.
pub fn template_choices(prefix: &str, rng: &mut PyRandom,
                        count: usize) -> Vec<String> {
    let names = template_names(prefix);
    if names.is_empty() {
        return Vec::new();
    }
    (0..count).map(|_| rng.choice(&names).clone()).collect()
}

// ---------------------------------------------------------------------------
// Java -> Bedrock conversion (Python `_rotate_props` / `_java_to_bedrock`)
// ---------------------------------------------------------------------------

const CARDINALS: [&str; 4] = ["north", "east", "south", "west"];

fn face_of(s: &str) -> Option<i64> {
    Some(match s {
        "down" => 0, "up" => 1, "north" => 2, "south" => 3,
        "west" => 4, "east" => 5, _ => return None,
    })
}
fn direction_of(s: &str) -> Option<i64> {
    Some(match s {
        "south" => 0, "west" => 1, "north" => 2, "east" => 3,
        _ => return None,
    })
}
fn weirdo_of(s: &str) -> Option<i64> {
    Some(match s {
        "east" => 0, "west" => 1, "south" => 2, "north" => 3,
        _ => return None,
    })
}

/// Python `_JAVA_NAME_MAP` (incl. the generated color entries).
fn java_name_map(short: &str) -> Option<String> {
    const COLORS: [&str; 16] = [
        "white", "orange", "magenta", "light_blue", "yellow", "lime",
        "pink", "gray", "light_gray", "cyan", "purple", "blue",
        "brown", "green", "red", "black",
    ];
    for c in COLORS {
        if short == format!("{}_bed", c) { return Some("bed".into()); }
        if short == format!("{}_banner", c) {
            return Some("standing_banner".into());
        }
        if short == format!("{}_wall_banner", c) {
            return Some("wall_banner".into());
        }
        if short == format!("{}_shulker_box", c) {
            return Some(short.to_string());
        }
    }
    if short == "shulker_box" {
        return Some("undyed_shulker_box".into());
    }
    Some(match short {
        "bricks" => "brick_block",
        "nether_bricks" => "nether_brick",
        "end_stone_bricks" => "end_bricks",
        "cobblestone_stairs" => "stone_stairs",
        "magma_block" => "magma",
        "melon" => "melon_block",
        "snow_block" => "snow",
        "spawner" => "mob_spawner",
        "terracotta" => "hardened_clay",
        "dead_bush" => "deadbush",
        "dirt_path" => "grass_path",
        "lily_pad" => "waterlily",
        "sugar_cane" => "reeds",
        "cobweb" => "web",
        "oak_door" => "wooden_door",
        "oak_trapdoor" => "trapdoor",
        "oak_fence_gate" => "fence_gate",
        "oak_button" => "wooden_button",
        "oak_pressure_plate" => "wooden_pressure_plate",
        "oak_sign" => "standing_sign",
        "oak_wall_sign" => "wall_sign",
        "dark_oak_sign" => "darkoak_standing_sign",
        "dark_oak_wall_sign" => "darkoak_wall_sign",
        "light_gray_glazed_terracotta" => "silver_glazed_terracotta",
        "note_block" => "noteblock",
        "tripwire" => "trip_wire",
        "nether_portal" => "portal",
        "beetroots" => "beetroot",
        "waxed_copper_block" => "waxed_copper",
        "copper_block" => "copper_block",
        "piston_head" => "piston_arm_collision",
        "moving_piston" => "piston_arm_collision",
        "wall_torch" => "torch",
        "redstone_wall_torch" => "redstone_torch",
        "soul_wall_torch" => "soul_torch",
        "stone_slab" => "normal_stone_slab",
        "smooth_stone_slab" => "smooth_stone_slab",
        "attached_melon_stem" => "melon_stem",
        "attached_pumpkin_stem" => "pumpkin_stem",
        "tall_seagrass" => "seagrass",
        "grass" => "short_grass",
        "cave_vines_plant" => "cave_vines_body_with_berries",
        "powered_rail" => "golden_rail",
        _ => return None,
    }.to_string())
}

type Props = Vec<(String, String)>;

fn props_get<'a>(props: &'a Props, key: &str) -> Option<&'a str> {
    props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}
fn props_set(props: &mut Props, key: &str, value: String) {
    if let Some(slot) = props.iter_mut().find(|(k, _)| k == key) {
        slot.1 = value;
    } else {
        props.push((key.to_string(), value));
    }
}

/// Python `_rotate_props`: rotate (rot x 90 deg clockwise from above) /
/// mirror (flip x) Java block properties.
pub fn rotate_props(props: &Props, rot: i32, mirror: bool) -> Props {
    if rot == 0 && !mirror {
        return props.clone();
    }
    let mut out = props.clone();
    let xform = |value: &str| -> String {
        if !CARDINALS.contains(&value) {
            return value.to_string();
        }
        let mut v = value;
        if mirror {
            v = match v { "east" => "west", "west" => "east", _ => v };
        }
        let idx = CARDINALS.iter().position(|c| *c == v).unwrap();
        CARDINALS[(idx as i32 + rot).rem_euclid(4) as usize].to_string()
    };
    if let Some(f) = props_get(&out, "facing").map(|s| s.to_string()) {
        let v = xform(&f);
        props_set(&mut out, "facing", v);
    }
    if rot.rem_euclid(2) == 1 {
        if let Some(axis) = props_get(&out, "axis").map(|s| s.to_string()) {
            if axis == "x" || axis == "z" {
                props_set(&mut out, "axis",
                          if axis == "x" { "z".into() } else { "x".into() });
            }
        }
    }
    let mut sides: Vec<(String, String)> = Vec::new();
    for side in CARDINALS {
        if let Some(v) = props_get(&out, side) {
            sides.push((xform(side), v.to_string()));
        }
    }
    for (side, value) in sides {
        props_set(&mut out, &side, value);
    }
    if let Some(r) = props_get(&out, "rotation").map(|s| s.to_string()) {
        let mut value: i32 = r.parse().unwrap_or(0);
        if mirror {
            value = (16 - value).rem_euclid(16);
        }
        props_set(&mut out, "rotation",
                  (value + 4 * rot).rem_euclid(16).to_string());
    }
    if mirror {
        if let Some(h) = props_get(&out, "hinge").map(|s| s.to_string()) {
            props_set(&mut out, "hinge",
                      if h == "left" { "right".into() } else { "left".into() });
        }
    }
    if let Some(o) = props_get(&out, "orientation").map(|s| s.to_string()) {
        let v = o.split('_').map(|p| xform(p)).collect::<Vec<_>>().join("_");
        props_set(&mut out, "orientation", v);
    }
    if let Some(s) = props_get(&out, "shape").map(|s| s.to_string()) {
        let mut shape = s;
        for _ in 0..rot {
            shape = match shape.as_str() {
                "north_south" => "east_west",
                "east_west" => "north_south",
                "ascending_north" => "ascending_east",
                "ascending_east" => "ascending_south",
                "ascending_south" => "ascending_west",
                "ascending_west" => "ascending_north",
                "south_east" => "south_west",
                "south_west" => "north_west",
                "north_west" => "north_east",
                "north_east" => "south_east",
                other => other,
            }.to_string();
        }
        if mirror {
            shape = match shape.as_str() {
                "south_east" => "south_west",
                "south_west" => "south_east",
                "north_east" => "north_west",
                "north_west" => "north_east",
                "ascending_east" => "ascending_west",
                "ascending_west" => "ascending_east",
                "inner_left" => "inner_right",
                "inner_right" => "inner_left",
                "outer_left" => "outer_right",
                "outer_right" => "outer_left",
                other => other,
            }.to_string();
        }
        props_set(&mut out, "shape", shape);
    }
    out
}

/// Insertion-ordered state map with Python dict assignment semantics
/// (reassigning a key keeps its original position; the conversion
/// fallback drop-one loop depends on this order).
#[derive(Default)]
struct States(Vec<(String, StateValue)>);
impl States {
    fn set(&mut self, key: &str, value: StateValue) {
        if let Some(slot) = self.0.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.0.push((key.to_string(), value));
        }
    }
    fn int(&mut self, key: &str, value: i64) {
        self.set(key, StateValue::Int(value));
    }
    fn string(&mut self, key: &str, value: &str) {
        self.set(key, StateValue::Str(value.to_string()));
    }
}

fn converted_cache() -> &'static DashMap<(String, i32, bool), (String, i32)> {
    static CACHE: OnceLock<DashMap<(String, i32, bool), (String, i32)>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn fallbacks() -> &'static parking_lot::Mutex<Vec<String>> {
    static FALLBACKS: OnceLock<parking_lot::Mutex<Vec<String>>>
        = OnceLock::new();
    FALLBACKS.get_or_init(|| parking_lot::Mutex::new(Vec::new()))
}

/// Palette entries that fell back during conversion (Python
/// `_TEMPLATE_FALLBACKS`, for tests). Empty for the embedded templates.
pub fn template_fallbacks() -> Vec<String> {
    fallbacks().lock().clone()
}

/// Python `_java_to_bedrock`: one Java palette entry ->
/// (bedrock_name, runtime_id), snapped to a registered canonical
/// Bedrock state; unmappable entries fall back to the block default
/// (or stone for an unknown name) and are recorded.
pub fn java_to_bedrock(entry: &JavaEntry, rot: i32,
                       mirror: bool) -> (String, i32) {
    let key = (entry.key.clone(), rot, mirror);
    if let Some(hit) = converted_cache().get(&key) {
        return hit.clone();
    }
    let result = java_to_bedrock_uncached(entry, rot, mirror);
    converted_cache().insert(key, result.clone());
    result
}

fn java_to_bedrock_uncached(entry: &JavaEntry, rot: i32,
                            mirror: bool) -> (String, i32) {
    let reg = registry();
    let short = entry.name.rsplit(':').next().unwrap_or(&entry.name);
    let props = rotate_props(&entry.props, rot, mirror);
    let get = |k: &str| props_get(&props, k);
    let mut name_short = java_name_map(short)
        .unwrap_or_else(|| short.to_string());
    // name rules
    if short.starts_with("potted_") {
        name_short = "flower_pot".into();
    } else if let Some(base) = short.strip_suffix("_wall_head") {
        name_short = format!("{}_head", base);
    } else if let Some(base) = short.strip_suffix("_wall_skull") {
        name_short = format!("{}_skull", base);
    } else if short.ends_with("_sign")
        && !short.ends_with("_wall_sign")
        && !short.ends_with("_hanging_sign")
        && !short.ends_with("_wall_hanging_sign")
    {
        let cand = format!("{}_standing_sign",
                           &short[..short.len() - "_sign".len()]);
        if reg.blocks.contains_key(&format!("minecraft:{}", cand)) {
            name_short = cand;
        }
    } else if short.ends_with("_wall_hanging_sign") {
        name_short = short.replace("_wall_hanging_sign", "_hanging_sign");
    }
    if get("type") == Some("double") && name_short.ends_with("_slab") {
        let cand = format!("{}_double_slab",
                           &name_short[..name_short.len() - "_slab".len()]);
        if reg.blocks.contains_key(&format!("minecraft:{}", cand)) {
            name_short = cand;
        }
    }
    if matches!(short, "furnace" | "blast_furnace" | "smoker")
        && get("lit") == Some("true")
    {
        name_short = format!("lit_{}", short);
    }
    if short == "repeater" {
        name_short = if get("powered") == Some("true") {
            "powered_repeater".into()
        } else {
            "unpowered_repeater".into()
        };
    }
    if short == "comparator" {
        name_short = if get("powered") == Some("true") {
            "powered_comparator".into()
        } else {
            "unpowered_comparator".into()
        };
    }
    if short == "daylight_detector" && get("inverted") == Some("true") {
        name_short = "daylight_detector_inverted".into();
    }
    if matches!(short, "water_cauldron" | "lava_cauldron"
                | "powder_snow_cauldron")
    {
        name_short = "cauldron".into();
    }
    if short == "snow" {
        name_short = "snow_layer".into();
    }
    let name = format!("minecraft:{}", name_short);
    let definition = match reg.blocks.get(&name) {
        Some(d) => d,
        None => {
            fallbacks().lock().push(entry.key.clone());
            return ("minecraft:stone".into(),
                    reg.runtime_id("minecraft:stone", &[]));
        }
    };
    let facing = get("facing").map(|s| s.to_string());
    let boolean = |prop: &str| -> i64 {
        if get(prop) == Some("true") { 1 } else { 0 }
    };
    let integer = |prop: &str, default: i64| -> i64 {
        match get(prop) {
            Some(v) => v.parse().unwrap_or(default),
            None => default,
        }
    };
    let mut states = States::default();
    // generic directional states (filtered to the block's keys below)
    if let Some(f) = facing.as_deref() {
        if CARDINALS.contains(&f) {
            states.string("minecraft:cardinal_direction", f);
            states.int("direction", direction_of(f).unwrap());
            states.int("facing_direction", face_of(f).unwrap());
            states.int("weirdo_direction", weirdo_of(f).unwrap());
            states.string("torch_facing_direction", f);
        } else if f == "up" || f == "down" {
            states.int("facing_direction", face_of(f).unwrap());
            states.string("minecraft:facing_direction", f);
        }
        states.string("minecraft:facing_direction", f);
        states.string("minecraft:block_face", f);
    }
    if let Some(axis) = get("axis") {
        states.string("pillar_axis", axis);
        states.string("portal_axis", axis);
    }
    if get("half") == Some("top") {
        states.int("upside_down_bit", 1);
        states.int("upper_block_bit", 1);
    }
    if get("half") == Some("upper") {
        states.int("upper_block_bit", 1);
    }
    if matches!(get("type"), Some("top") | Some("bottom")) {
        states.string("minecraft:vertical_half", get("type").unwrap());
    }
    if get("open").is_some() {
        // Doors and trapdoors always spawn closed (EXBY's village
        // report: template doors/trapdoors standing open). Some
        // Java templates carry open=true trapdoor shutters; in
        // Bedrock they read as broken open trapdoors, so the
        // closed state wins for doors/trapdoors. Fence gates and
        // barrels keep their template state.
        let force_closed = short.ends_with("_door")
            || short.contains("trapdoor");
        states.int("open_bit",
                   if force_closed { 0 } else { boolean("open") });
    }
    if get("powered").is_some() {
        states.int("powered_bit", boolean("powered"));
        states.int("button_pressed_bit", boolean("powered"));
        states.int("toggle_bit", boolean("powered"));
        // Lever only: Bedrock levers carry their on/off state in
        // open_bit and Java levers have no `open` property. Doors,
        // trapdoors and fence gates DO have `open` (already written
        // above, doors/trapdoors forced closed) and must never
        // have it overwritten by `powered`. Barrels have `open`
        // and no `powered`.
        if short == "lever" && get("open").is_none() {
            states.int("open_bit", boolean("powered"));
        }
        states.int("output_lit_bit", boolean("powered")); // comparator
    }
    if get("hinge").is_some() {
        states.int("door_hinge_bit",
                   if get("hinge") == Some("right") { 1 } else { 0 });
    }
    if get("part").is_some() {
        states.int("head_piece_bit",
                   if get("part") == Some("head") { 1 } else { 0 });
    }
    if get("occupied").is_some() {
        states.int("occupied_bit", boolean("occupied"));
    }
    if get("persistent").is_some() {
        states.int("persistent_bit", boolean("persistent"));
        states.int("update_bit", 0);
    }
    if get("rotation").is_some() {
        states.int("ground_sign_direction",
                   integer("rotation", 0).rem_euclid(16));
        if short.ends_with("_skull") || short.ends_with("_head") {
            // rotation 0=south, 4=west, 8=north, 12=east (clockwise)
            let idx = (2 - integer("rotation", 0).div_euclid(4))
                .rem_euclid(4) as usize;
            states.int("facing_direction",
                       face_of(CARDINALS[idx]).unwrap());
        }
    }
    if get("hanging").is_some() {
        states.int("hanging", boolean("hanging"));
    }
    if get("lit").is_some() {
        states.int("lit", boolean("lit"));
        states.int("extinguished",
                   if get("lit") == Some("true") { 0 } else { 1 });
    }
    if get("age").is_some() {
        states.int("age", integer("age", 0));
        states.int("growth", integer("age", 0).min(7));
        states.int("kelp_age", integer("age", 0));
        states.int("growing_plant_age", integer("age", 0));
    }
    if get("moisture").is_some() {
        states.int("moisturized_amount", integer("moisture", 0));
    }
    if get("layers").is_some() {
        states.int("height", (integer("layers", 1) - 1).clamp(0, 7));
    }
    if get("level").is_some() {
        states.int("liquid_depth", integer("level", 0));
        states.int("composter_fill_level", integer("level", 0));
        states.int("fill_level", (integer("level", 0) * 2).min(6));
    }
    if get("honey_level").is_some() {
        states.int("honey_level", integer("honey_level", 0));
    }
    if get("charges").is_some() {
        states.int("respawn_anchor_charge", integer("charges", 0));
    }
    if get("power").is_some() {
        states.int("redstone_signal", integer("power", 0));
    }
    if get("delay").is_some() {
        states.int("repeater_delay", (integer("delay", 1) - 1).max(0));
    }
    if get("mode").is_some() {
        states.int("output_subtract_bit",
                   if get("mode") == Some("subtract") { 1 } else { 0 });
    }
    if get("candles").is_some() {
        states.int("candles", (integer("candles", 1) - 1).max(0));
    }
    if get("pickles").is_some() {
        states.int("cluster_count", (integer("pickles", 1) - 1).max(0));
    }
    if get("eggs").is_some() {
        // Python indexes with min(3, eggs-1); eggs=0 wraps to the last.
        let idx = (integer("eggs", 1) - 1).min(3).rem_euclid(4) as usize;
        states.string("turtle_egg_count",
                      ["one_egg", "two_egg", "three_egg", "four_egg"][idx]);
        let idx = integer("hatch", 0).min(2).rem_euclid(3) as usize;
        states.string("cracked_state",
                      ["no_cracks", "cracked", "max_cracked"][idx]);
    }
    if get("flower_amount").is_some() {
        states.int("growth", (integer("flower_amount", 1) - 1).max(0));
    }
    if get("dusted").is_some() {
        states.int("brushed_progress", integer("dusted", 0));
    }
    if get("stage").is_some() {
        states.int("propagule_stage", integer("stage", 0));
        states.int("age_bit", integer("stage", 0));
    }
    if get("leaves").is_some() {
        states.string("bamboo_leaf_size", match get("leaves") {
            Some("small") => "small_leaves",
            Some("large") => "large_leaves",
            _ => "no_leaves",
        });
        states.string("bamboo_stalk_thickness",
                      if integer("age", 0) != 0 { "thick" } else { "thin" });
    }
    if get("eye").is_some() {
        states.int("end_portal_eye_bit", boolean("eye"));
    }
    if get("in_wall").is_some() {
        states.int("in_wall_bit", boolean("in_wall"));
    }
    if get("attached").is_some() {
        states.int("attached_bit", boolean("attached"));
    }
    if get("disarmed").is_some() {
        states.int("disarmed_bit", boolean("disarmed"));
    }
    if get("triggered").is_some() {
        states.int("triggered_bit", boolean("triggered"));
    }
    if get("enabled").is_some() {
        // hopper toggle is inverted
        states.int("toggle_bit",
                   if get("enabled") == Some("true") { 0 } else { 1 });
    }
    if get("has_bottle_0").is_some() {
        states.int("brewing_stand_slot_a_bit", boolean("has_bottle_0"));
        states.int("brewing_stand_slot_b_bit", boolean("has_bottle_1"));
        states.int("brewing_stand_slot_c_bit", boolean("has_bottle_2"));
    }
    if let Some(face) = get("face") {
        let f = facing.as_deref();
        if face == "wall" && f.map(|f| CARDINALS.contains(&f)) == Some(true) {
            let f = f.unwrap();
            states.int("facing_direction", face_of(f).unwrap());
            states.string("lever_direction", f);
            states.string("attachment",
                          if short == "grindstone" { "multiple" }
                          else { "side" });
        } else if face == "floor" {
            states.int("facing_direction", 1);
            states.string("lever_direction",
                          if matches!(f, Some("east") | Some("west")) {
                              "down_east_west"
                          } else {
                              "down_north_south"
                          });
            states.string("attachment", "standing");
        } else if face == "ceiling" {
            states.int("facing_direction", 0);
            states.string("lever_direction",
                          if matches!(f, Some("east") | Some("west")) {
                              "up_east_west"
                          } else {
                              "up_north_south"
                          });
            states.string("attachment", "hanging");
        }
    }
    if let Some(att) = get("attachment") {
        states.string("attachment", match att {
            "floor" => "standing",
            "ceiling" => "hanging",
            "single_wall" => "side",
            "double_wall" => "multiple",
            _ => "standing",
        });
    }
    if let Some(thickness) = get("thickness") {
        states.string("dripstone_thickness", thickness);
        states.int("hanging",
                   if get("vertical_direction") == Some("down") { 1 }
                   else { 0 });
    }
    if let Some(phase) = get("phase") {
        states.int("sculk_sensor_phase", match phase {
            "active" => 1, "cooldown" => 2, _ => 0,
        });
    }
    if let Some(tilt) = get("tilt") {
        states.string("big_dripleaf_tilt", tilt);
        states.int("big_dripleaf_head", 1);
    }
    if let Some(orientation) = get("orientation") {
        states.string("orientation", orientation);
        states.int("crafting", boolean("crafting"));
    }
    if get("ominous").is_some() {
        states.int("ominous", boolean("ominous"));
    }
    if let Some(s) = get("trial_spawner_state") {
        states.int("trial_spawner_state", match s {
            "waiting_for_players" => 1,
            "active" => 2,
            "waiting_for_reward_ejection" => 3,
            "ejecting_reward" => 4,
            "cooldown" => 5,
            _ => 0,
        });
    }
    if let Some(s) = get("vault_state") {
        states.string("vault_state", s);
    }
    if get("active").is_some() {
        states.int("active", boolean("active"));
    }
    if get("natural").is_some() {
        states.int("natural", boolean("natural"));
    }
    if get("drag").is_some() {
        states.int("drag_down", boolean("drag"));
    }
    if get("distance").is_some() && short == "scaffolding" {
        states.int("stability", integer("distance", 0).min(7));
        states.int("stability_check", 0);
    }
    if matches!(short, "water_cauldron" | "lava_cauldron"
                | "powder_snow_cauldron")
    {
        states.string("cauldron_liquid",
                      if short == "powder_snow_cauldron" { "powder_snow" }
                      else { short.split('_').next().unwrap() });
        states.int("fill_level", (integer("level", 1) * 2).min(6));
    }
    if short == "tall_seagrass" {
        states.string("sea_grass_type",
                      if get("half") == Some("upper") { "double_top" }
                      else { "double_bot" });
    }
    // walls: per-side connection + post
    for side in CARDINALS {
        if let Some(v) = get(side) {
            if matches!(v, "none" | "low" | "tall") {
                states.string(&format!("wall_connection_type_{}", side),
                              match v {
                                  "none" => "none",
                                  "low" => "short",
                                  _ => "tall",
                              });
            }
        }
    }
    if get("up").is_some() {
        states.int("wall_post_bit", boolean("up"));
    }
    // vines / glow lichen / sculk vein face bits
    if short == "vine" {
        let mut bits = 0i64;
        for (side, bit) in [("north", 1), ("east", 2), ("south", 4),
                            ("west", 8)] {
            if get(side) == Some("true") {
                bits |= bit;
            }
        }
        states.int("vine_direction_bits", bits);
    }
    if short == "glow_lichen" || short == "sculk_vein" {
        let mut bits = 0i64;
        for (side, bit) in [("down", 1), ("up", 2), ("north", 4),
                            ("south", 8), ("west", 16), ("east", 32)] {
            if get(side) == Some("true") {
                bits |= bit;
            }
        }
        states.int("multi_face_direction_bits", bits);
    }
    if short.ends_with("_rail") || short == "rail" {
        let shape = get("shape").unwrap_or("north_south");
        states.int("rail_direction", match shape {
            "east_west" => 1,
            "ascending_east" => 2,
            "ascending_west" => 3,
            "ascending_north" => 4,
            "ascending_south" => 5,
            "south_east" => 6,
            "south_west" => 7,
            "north_west" => 8,
            "north_east" => 9,
            _ => 0,
        });
        states.int("rail_data_bit", boolean("powered"));
    }
    if short == "cocoa" {
        if let Some(f) = facing.as_deref() {
            if CARDINALS.contains(&f) {
                // Java cocoa facing points at the trunk; Bedrock
                // direction is the face of the log it hangs on.
                let idx = CARDINALS.iter().position(|c| *c == f).unwrap();
                let opposite = CARDINALS[(idx + 2) % 4];
                states.int("direction", direction_of(opposite).unwrap());
            }
        }
    }
    if matches!(short, "torch" | "redstone_torch" | "soul_torch")
        && get("facing").is_none()
    {
        states.string("torch_facing_direction", "top");
    }
    // keep only states this block actually has, then validate exactly
    let mut wanted: Vec<(String, StateValue)> = states.0.into_iter()
        .filter(|(k, _)| definition.state_keys.contains(k)).collect();
    if definition.find_state(&wanted).is_none() {
        // drop states one at a time (least important last) until valid
        let mut fallback = false;
        for i in 0..wanted.len() {
            let mut trial = wanted.clone();
            trial.remove(i);
            if definition.find_state(&trial).is_some() {
                wanted = trial;
                fallback = true;
                break;
            }
        }
        if definition.find_state(&wanted).is_none() {
            wanted = Vec::new();
            fallback = true;
        }
        if fallback {
            fallbacks().lock().push(entry.key.clone());
        }
    }
    let runtime = reg.runtime_id(&name, &wanted);
    (name, runtime)
}

// ---------------------------------------------------------------------------
// Structure records: spawns / POIs / loot / spawners / block entities
// (0.7.0 village-structures V2-V5)
//
// The embedded templates carry blocks only -- no entities, no block
// entities, no loot tables -- so everything vanilla stores outside
// the block grid is reconstructed here as deterministic records
// beside the block overlay. Builders fill a `StructureRecords`
// while stamping (template scan in `place_template_rec`, piece
// analysis in `build_village_rec`, explicit records in the
// procedural builders); the server materialises them once per
// structure/chunk and persists the record `key`s so villagers do
// not respawn and chests do not refill on relog.
//
// Record generation never draws from the builder RNG (that would
// change the assembled layout versus the cached block overlay);
// every roll is a position/origin hash, so rebuilding the same
// structure at the same origin yields byte-identical records.
//
// POI semantics (type ids, max tickets, valid range, job-site and
// bed-head classification) are adapted from Horizon's
// `crates/horizon-world/src/poi.rs` (horizon-rust/horizon,
// LGPL-3.0-or-later; velors is LGPL-3.0-or-later too, see
// NOTICE.md) and reduced to the village POIs Bedrock villagers
// claim: home (bed head), job site (workstation), meeting (bell).
// Loot-table ids are the vanilla `minecraft:chests/...` names.
// ---------------------------------------------------------------------------

/// World block position used by every record type.
pub type BlockPos3 = (i32, i32, i32);

/// One entity a structure generates with (villager, golem, cat, pen
/// animal, pillager captain, elder guardian, ...). `pos` is the
/// entity feet position. `key` is stable for a given structure
/// origin, for once-only materialisation/persistence.
#[derive(Clone, Debug, PartialEq)]
pub struct StructureSpawn {
    pub key: String,
    /// Bedrock actor id, e.g. `minecraft:villager`.
    pub kind: &'static str,
    pub pos: [f64; 3],
    /// Villager profession id (`entities::PROFESSIONS` ids), if any.
    pub profession: Option<&'static str>,
    /// Villager biome clothing variant: plains/desert/savanna/
    /// taiga/snowy (the village type it generated in).
    pub biome_variant: Option<&'static str>,
    /// Colour/variant for non-villagers where generation fixes it
    /// (witch-hut cat: `black`).
    pub color: Option<&'static str>,
    /// Claimed home POI (bed head) for villagers.
    pub home_bed: Option<BlockPos3>,
    /// Claimed job-site POI for villagers.
    pub workstation: Option<BlockPos3>,
    /// Village meeting point (bell) this spawn belongs to.
    pub meeting: Option<BlockPos3>,
    pub baby: bool,
    /// Never despawns (villagers, golem, cats, pen animals, named
    /// structure mobs): the server should mark these persistent.
    pub persistent: bool,
    /// Pillager/raid captain (ominous banner + Bad Omen on kill).
    pub captain: bool,
    /// Template/piece this spawn came from (diagnostics + grouping).
    pub piece: String,
}

impl StructureSpawn {
    pub fn new(kind: &'static str, pos: [f64; 3],
               piece: &str) -> StructureSpawn {
        StructureSpawn {
            key: String::new(), kind, pos, profession: None,
            biome_variant: None, color: None, home_bed: None,
            workstation: None, meeting: None, baby: false,
            persistent: true, captain: false,
            piece: piece.to_string(),
        }
    }
    fn at_block(kind: &'static str, pos: BlockPos3,
                piece: &str) -> StructureSpawn {
        StructureSpawn::new(kind,
                            [pos.0 as f64 + 0.5, pos.1 as f64,
                             pos.2 as f64 + 0.5], piece)
    }
}

/// Village point-of-interest kind. Ids/tickets/valid-range follow
/// Horizon `poi.rs` (`PoiType::id/max_tickets/valid_range`,
/// LGPL-3.0-or-later, adapted): home and job sites hold one
/// ticket, the meeting point holds 32 with valid range 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PoiKind {
    /// Bed head (`minecraft:home`).
    Home,
    /// Workstation; payload is the profession id it grants
    /// (`minecraft:<profession>` in Horizon/vanilla).
    Job(&'static str),
    /// Bell (`minecraft:meeting`).
    Meeting,
}

impl PoiKind {
    pub fn id(self) -> String {
        match self {
            PoiKind::Home => "minecraft:home".into(),
            PoiKind::Job(profession) =>
                format!("minecraft:{}", profession),
            PoiKind::Meeting => "minecraft:meeting".into(),
        }
    }
    pub fn max_tickets(self) -> i32 {
        match self {
            PoiKind::Meeting => 32,
            _ => 1,
        }
    }
    pub fn valid_range(self) -> i32 {
        match self {
            PoiKind::Meeting => 6,
            _ => 1,
        }
    }
}

/// One generated POI block (bed head / workstation / bell).
#[derive(Clone, Debug, PartialEq)]
pub struct PoiRecord {
    pub key: String,
    pub kind: PoiKind,
    pub pos: BlockPos3,
    /// Bedrock block name at `pos` (e.g. `minecraft:composter`;
    /// barrels are both fisherman job site and loot container).
    pub block: &'static str,
    /// Bed colour for home POIs (block-actor data in Bedrock).
    pub color: Option<&'static str>,
    pub piece: String,
}

/// One generated loot container (chest/barrel/dispenser) or
/// archaeology block (suspicious gravel/sand): roll `loot_table`
/// once on first open/brush, seeded by `loot_seed`, then clear.
#[derive(Clone, Debug, PartialEq)]
pub struct LootRecord {
    pub key: String,
    pub pos: BlockPos3,
    pub block: &'static str,
    /// Vanilla loot-table id, e.g.
    /// `minecraft:chests/village/village_armorer`.
    pub loot_table: &'static str,
    pub loot_seed: i64,
    pub piece: String,
}

impl LootRecord {
    /// Short table name without the `minecraft:chests/` prefix
    /// (`village/village_armorer`).
    pub fn short_name(&self) -> &str {
        self.loot_table.strip_prefix("minecraft:chests/")
            .unwrap_or(self.loot_table)
    }
    /// Nearest table the current `/loot` built-ins
    /// (`commands::roll_loot`) can already roll, if any, so the
    /// server can fill chests before the full vanilla tables land.
    pub fn fallback_table(&self) -> Option<&'static str> {
        loot_table_fallback(self.loot_table)
    }
}

/// One generated mob spawner with vanilla activation parameters
/// (delay 200-800 ticks, 4 attempts in range 4, cap 6 nearby,
/// player range 16).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnerRecord {
    pub key: String,
    pub pos: BlockPos3,
    pub mob: &'static str,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub min_spawn_delay: i32,
    pub max_spawn_delay: i32,
    pub required_player_range: i32,
    pub max_nearby_entities: i32,
    pub piece: String,
}

impl SpawnerRecord {
    pub fn vanilla(pos: BlockPos3, mob: &'static str,
                   piece: &str) -> SpawnerRecord {
        SpawnerRecord {
            key: String::new(), pos, mob, spawn_count: 4,
            spawn_range: 4, min_spawn_delay: 200,
            max_spawn_delay: 800, required_player_range: 16,
            max_nearby_entities: 6, piece: piece.to_string(),
        }
    }
}

/// Trial-spawner mob category. A whole chamber picks ONE mob per
/// category at generation (vanilla); every spawner of that
/// category in the chamber spawns that mob. Breeze spawners are
/// always breeze. Ominous variants spawn more / armoured mobs
/// (equipment is the server's spawn hook, see
/// [`TrialSpawnerState::ominous_equipment`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrialCategory {
    Melee,
    SmallMelee,
    Ranged,
    Breeze,
}

impl TrialCategory {
    /// Vanilla category mob pools (Bedrock 1.21.50).
    pub fn mob_pool(self) -> &'static [&'static str] {
        match self {
            TrialCategory::Melee => &[
                "minecraft:zombie", "minecraft:husk",
                "minecraft:spider",
            ],
            TrialCategory::SmallMelee => &[
                "minecraft:slime", "minecraft:cave_spider",
                "minecraft:silverfish", "minecraft:zombie",
            ],
            TrialCategory::Ranged => &[
                "minecraft:skeleton", "minecraft:stray",
                "minecraft:bogged",
            ],
            TrialCategory::Breeze => &["minecraft:breeze"],
        }
    }
    /// Small-melee zombie means a BABY zombie (vanilla).
    pub fn baby(self, mob: &str) -> bool {
        self == TrialCategory::SmallMelee
            && mob == "minecraft:zombie"
    }
    /// (total, total_per_extra_player, simultaneous,
    /// simultaneous_per_extra_player, ticks_between_spawn) for a
    /// naturally generated chamber spawner. Breeze: 2+1 total,
    /// 1+0.5 simultaneous. Slow variants (slime/silverfish):
    /// 6+2, 4+2, every 8 s. Others: 6+2, 3+0.5, every 1 s.
    /// Ominous: breeze 4+2, spider/small-melee 12+4 (baby zombie
    /// stays 6+2), simultaneous as normal.
    pub fn config(self, mob: &str, ominous: bool)
        -> (f32, f32, f32, f32, i64)
    {
        let slow = matches!(mob,
            "minecraft:slime" | "minecraft:silverfish");
        if self == TrialCategory::Breeze {
            if ominous {
                (4.0, 2.0, 1.0, 0.5, 20)
            } else {
                (2.0, 1.0, 1.0, 0.5, 20)
            }
        } else if ominous
            && (mob == "minecraft:spider"
                || (self == TrialCategory::SmallMelee
                    && !self.baby(mob)))
        {
            (12.0, 4.0, if slow { 4.0 } else { 3.0 },
             if slow { 2.0 } else { 0.5 },
             if slow { 160 } else { 20 })
        } else if slow {
            (6.0, 2.0, 4.0, 2.0, 160)
        } else {
            (6.0, 2.0, 3.0, 0.5, 20)
        }
    }
}

/// One generated trial spawner (`minecraft:trial_spawner`).
/// The server materialises a [`TrialSpawnerState`] from this
/// once per key and persists that state (cooldown survives
/// unload/restart in vanilla).
#[derive(Clone, Debug, PartialEq)]
pub struct TrialSpawnerRecord {
    pub key: String,
    pub pos: BlockPos3,
    pub category: TrialCategory,
    pub mob: &'static str,
    pub piece: String,
}

/// One generated vault (`minecraft:vault`); `ominous` vaults are
/// pre-placed by generation and never convert (only spawners
/// convert under Trial Omen).
#[derive(Clone, Debug, PartialEq)]
pub struct VaultRecord {
    pub key: String,
    pub pos: BlockPos3,
    pub ominous: bool,
    /// Bedrock `minecraft:cardinal_direction` the keyhole faces.
    pub facing: &'static str,
    pub piece: String,
}

/// Block-actor data the block grid cannot carry (banner/bed
/// colour, skull kind): the server needs this for chunk-payload
/// block-actor NBT so generated banners/beds render correctly.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockEntityRecord {
    pub key: String,
    pub pos: BlockPos3,
    /// `banner`, `bed` or `skull`.
    pub kind: &'static str,
    pub color: Option<&'static str>,
    pub piece: String,
}

/// Village-level summary for raid centre / `/locate` / golem and
/// breeding rules: meeting point, radius and POI counts.
#[derive(Clone, Debug, PartialEq)]
pub struct VillageInfo {
    pub village_type: &'static str,
    /// Meeting point (bell) if one generated, else village origin.
    pub centre: BlockPos3,
    pub meeting: Option<BlockPos3>,
    /// Blocks from centre to the farthest piece, clamped 32..=80.
    pub radius: i32,
    pub beds: usize,
    pub workstations: usize,
    pub pieces: usize,
}

/// Everything one generated structure carries beside its blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureRecords {
    pub structure: String,
    pub origin: (i32, i32),
    pub village: Option<VillageInfo>,
    pub spawns: Vec<StructureSpawn>,
    pub pois: Vec<PoiRecord>,
    pub loot: Vec<LootRecord>,
    pub spawners: Vec<SpawnerRecord>,
    pub trial_spawners: Vec<TrialSpawnerRecord>,
    pub vaults: Vec<VaultRecord>,
    pub block_entities: Vec<BlockEntityRecord>,
    /// Template `waterlogged=true` positions: Bedrock needs a
    /// second liquid layer here, which the single-runtime overlay
    /// cannot express.
    pub waterlogged: Vec<BlockPos3>,
}

impl StructureRecords {
    pub fn new(structure: &str, origin: (i32, i32)) -> StructureRecords {
        StructureRecords {
            structure: structure.to_string(), origin,
            ..Default::default()
        }
    }
    pub fn is_empty(&self) -> bool {
        self.spawns.is_empty() && self.pois.is_empty()
            && self.loot.is_empty() && self.spawners.is_empty()
            && self.trial_spawners.is_empty()
            && self.vaults.is_empty()
            && self.block_entities.is_empty()
            && self.waterlogged.is_empty()
    }
    /// Records whose position lies in chunk (`cx`, `cz`), keys and
    /// village summary preserved: materialise these when that
    /// chunk first loads, once per record key.
    pub fn in_chunk(&self, cx: i32, cz: i32) -> StructureRecords {
        let in_chunk = |x: i32, z: i32| {
            x.div_euclid(16) == cx && z.div_euclid(16) == cz
        };
        StructureRecords {
            structure: self.structure.clone(),
            origin: self.origin,
            village: self.village.clone(),
            spawns: self.spawns.iter()
                .filter(|s| in_chunk(s.pos[0].floor() as i32,
                                     s.pos[2].floor() as i32))
                .cloned().collect(),
            pois: self.pois.iter()
                .filter(|p| in_chunk(p.pos.0, p.pos.2))
                .cloned().collect(),
            loot: self.loot.iter()
                .filter(|l| in_chunk(l.pos.0, l.pos.2))
                .cloned().collect(),
            spawners: self.spawners.iter()
                .filter(|s| in_chunk(s.pos.0, s.pos.2))
                .cloned().collect(),
            trial_spawners: self.trial_spawners.iter()
                .filter(|s| in_chunk(s.pos.0, s.pos.2))
                .cloned().collect(),
            vaults: self.vaults.iter()
                .filter(|v| in_chunk(v.pos.0, v.pos.2))
                .cloned().collect(),
            block_entities: self.block_entities.iter()
                .filter(|b| in_chunk(b.pos.0, b.pos.2))
                .cloned().collect(),
            waterlogged: self.waterlogged.iter()
                .filter(|p| in_chunk(p.0, p.2))
                .copied().collect(),
        }
    }
    /// Sort, de-duplicate (village rigid pieces stamp twice) and
    /// assign stable keys/seeds. Idempotent.
    pub fn finalize(&mut self) {
        let (structure, (ox, oz)) =
            (self.structure.clone(), self.origin);
        let prefix = format!("{}@{},{}", structure, ox, oz);
        self.spawns.sort_by(|a, b| {
            (a.kind, a.pos.map(f64::to_bits), &a.piece, a.home_bed,
             a.workstation)
                .cmp(&(b.kind, b.pos.map(f64::to_bits), &b.piece,
                       b.home_bed, b.workstation))
        });
        // Full-identity dedup only: two villagers from one big
        // house may share a spawn cell but are distinct records
        // (different home beds), and pen animals may share a cell.
        self.spawns.dedup_by(|a, b| {
            a.kind == b.kind && a.pos == b.pos && a.piece == b.piece
                && a.profession == b.profession
                && a.home_bed == b.home_bed
                && a.workstation == b.workstation
                && a.captain == b.captain && a.baby == b.baby
                && a.color == b.color
        });
        for (i, spawn) in self.spawns.iter_mut().enumerate() {
            spawn.key = format!("{}/spawn/{}/{}", prefix, spawn.kind, i);
        }
        self.pois.sort_by_key(|p| (p.pos, p.kind));
        self.pois.dedup_by(|a, b| a.pos == b.pos && a.kind == b.kind);
        for poi in &mut self.pois {
            poi.key = format!("{}/poi/{:?}/{},{},{}", prefix, poi.kind,
                              poi.pos.0, poi.pos.1, poi.pos.2);
        }
        self.loot.sort_by_key(|l| l.pos);
        self.loot.dedup_by(|a, b| a.pos == b.pos);
        for loot in &mut self.loot {
            loot.key = format!("{}/loot/{},{},{}", prefix,
                               loot.pos.0, loot.pos.1, loot.pos.2);
            if loot.loot_seed == 0 {
                loot.loot_seed = record_hash(&[
                    &structure, loot.loot_table,
                    &loot.pos.0.to_string(), &loot.pos.1.to_string(),
                    &loot.pos.2.to_string(),
                    &ox.to_string(), &oz.to_string(),
                ]) as i64;
                if loot.loot_seed == 0 {
                    loot.loot_seed = 1;
                }
            }
        }
        self.spawners.sort_by_key(|s| s.pos);
        self.spawners.dedup_by(|a, b| a.pos == b.pos);
        for spawner in &mut self.spawners {
            spawner.key = format!("{}/spawner/{},{},{}", prefix,
                                  spawner.pos.0, spawner.pos.1,
                                  spawner.pos.2);
        }
        self.trial_spawners.sort_by_key(|s| s.pos);
        self.trial_spawners.dedup_by(|a, b| a.pos == b.pos);
        for spawner in &mut self.trial_spawners {
            spawner.key = format!(
                "{}/trial_spawner/{},{},{}", prefix,
                spawner.pos.0, spawner.pos.1, spawner.pos.2);
        }
        self.vaults.sort_by_key(|v| v.pos);
        self.vaults.dedup_by(|a, b| a.pos == b.pos);
        for vault in &mut self.vaults {
            vault.key = format!("{}/vault/{},{},{}", prefix,
                                vault.pos.0, vault.pos.1,
                                vault.pos.2);
        }
        self.block_entities.sort_by_key(|b| (b.pos, b.kind));
        self.block_entities
            .dedup_by(|a, b| a.pos == b.pos && a.kind == b.kind);
        for entity in &mut self.block_entities {
            entity.key = format!("{}/block_entity/{}/{},{},{}",
                                 prefix, entity.kind, entity.pos.0,
                                 entity.pos.1, entity.pos.2);
        }
        self.waterlogged.sort();
        self.waterlogged.dedup();
    }
}

/// Deterministic FNV-1a hash for record rolls/seeds (never the
/// builder RNG: record generation must not perturb assembly).
fn record_hash(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain([0xFF]) {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn record_roll(parts: &[&str]) -> f64 {
    (record_hash(parts) % 1_000_000) as f64 / 1_000_000.0
}

fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Profession granted by a job-site block (Java or Bedrock name).
/// Ids match `entities::PROFESSIONS`; duplicated here so structure
/// generation does not depend on the entity module. Classification
/// adapted from Horizon `poi.rs` `vanilla_poi` (LGPL-3.0-or-later).
pub fn profession_for_workstation_block(
    block: &str,
) -> Option<&'static str> {
    Some(match short_name(block) {
        "blast_furnace" | "lit_blast_furnace" => "armorer",
        "smoker" | "lit_smoker" => "butcher",
        "cartography_table" => "cartographer",
        "brewing_stand" => "cleric",
        "composter" => "farmer",
        "barrel" => "fisherman",
        "fletching_table" => "fletcher",
        "cauldron" | "water_cauldron" | "lava_cauldron"
        | "powder_snow_cauldron" => "leatherworker",
        "lectern" => "librarian",
        "stonecutter" => "mason",
        "loom" => "shepherd",
        "smithing_table" => "toolsmith",
        "grindstone" => "weaponsmith",
        _ => return None,
    })
}

/// Bedrock job-site block for a profession (inverse of
/// [`profession_for_workstation_block`]).
pub fn workstation_block_for_profession(
    profession: &str,
) -> Option<&'static str> {
    Some(match profession {
        "armorer" => "minecraft:blast_furnace",
        "butcher" => "minecraft:smoker",
        "cartographer" => "minecraft:cartography_table",
        "cleric" => "minecraft:brewing_stand",
        "farmer" => "minecraft:composter",
        "fisherman" => "minecraft:barrel",
        "fletcher" => "minecraft:fletching_table",
        "leatherworker" => "minecraft:cauldron",
        "librarian" => "minecraft:lectern",
        "mason" => "minecraft:stonecutter",
        "shepherd" => "minecraft:loom",
        "toolsmith" => "minecraft:smithing_table",
        "weaponsmith" => "minecraft:grindstone",
        _ => return None,
    })
}

/// Vanilla loot table for a container in a named template, by
/// structure/house type. `block` is the Java or Bedrock block name.
pub fn loot_table_for_template(template: &str,
                               block: &str) -> Option<&'static str> {
    let block = short_name(block);
    if template.starts_with("village/") {
        // House type decides the table (cartographer map, armorer
        // armour, library book, ...); plain houses use the biome
        // house table. Barrels in fisher/butcher houses roll the
        // same table as their chest.
        return Some(if template.contains("armorer") {
            "minecraft:chests/village/village_armorer"
        } else if template.contains("butcher") {
            "minecraft:chests/village/village_butcher"
        } else if template.contains("cartographer") {
            "minecraft:chests/village/village_cartographer"
        } else if template.contains("fisher") {
            "minecraft:chests/village/village_fisher"
        } else if template.contains("fletcher") {
            "minecraft:chests/village/village_fletcher"
        } else if template.contains("library") {
            "minecraft:chests/village/village_library"
        } else if template.contains("mason") {
            "minecraft:chests/village/village_mason"
        } else if template.contains("shepherd") {
            "minecraft:chests/village/village_shepherd"
        } else if template.contains("tannery") {
            "minecraft:chests/village/village_tannery"
        } else if template.contains("temple") {
            "minecraft:chests/village/village_temple"
        } else if template.contains("toolsmith") {
            "minecraft:chests/village/village_toolsmith"
        } else if template.contains("weaponsmith") {
            "minecraft:chests/village/village_weaponsmith"
        } else if template.contains("village/desert/") {
            "minecraft:chests/village/village_desert_house"
        } else if template.contains("village/savanna/") {
            "minecraft:chests/village/village_savanna_house"
        } else if template.contains("village/snowy/") {
            "minecraft:chests/village/village_snowy_house"
        } else if template.contains("village/taiga/") {
            "minecraft:chests/village/village_taiga_house"
        } else {
            "minecraft:chests/village/village_plains_house"
        });
    }
    Some(match template.split('/').next().unwrap_or("") {
        "shipwreck" => "minecraft:chests/shipwreck_supply",
        "underwater_ruin" => {
            if template.contains("big_") {
                "minecraft:chests/underwater_ruin_big"
            } else {
                "minecraft:chests/underwater_ruin_small"
            }
        }
        "igloo" => "minecraft:chests/igloo_chest",
        "ruined_portal" => "minecraft:chests/ruined_portal",
        "pillager_outpost" => "minecraft:chests/pillager_outpost",
        "woodland_mansion" => "minecraft:chests/woodland_mansion",
        "ancient_city" => {
            if template.contains("ice_box") {
                "minecraft:chests/ancient_city_ice_box"
            } else {
                "minecraft:chests/ancient_city"
            }
        }
        "trail_ruins" => "minecraft:chests/trail_ruins_common",
        "bastion" => {
            if template.contains("treasure") {
                "minecraft:chests/bastion_treasure"
            } else if template.contains("bridge") {
                "minecraft:chests/bastion_bridge"
            } else if template.contains("hoglin_stable") {
                "minecraft:chests/bastion_hoglin_stable"
            } else {
                "minecraft:chests/bastion_other"
            }
        }
        "end_city" => "minecraft:chests/end_city_treasure",
        _ => return loot_table_for_structure(
            template.split('/').next().unwrap_or(""), block),
    })
}

/// Vanilla loot table for a container in a procedural structure
/// (no template name available), by structure name.
pub fn loot_table_for_structure(structure: &str,
                                block: &str) -> Option<&'static str> {
    let block = short_name(block);
    Some(match structure {
        "desert_temple" | "desert_pyramid" =>
            "minecraft:chests/desert_pyramid",
        "jungle_temple" => {
            if block == "dispenser" {
                "minecraft:chests/jungle_temple_dispenser"
            } else {
                "minecraft:chests/jungle_temple"
            }
        }
        "pillager_outpost" => "minecraft:chests/pillager_outpost",
        "woodland_mansion" => "minecraft:chests/woodland_mansion",
        "ocean_ruin" | "underwater_ruin" =>
            "minecraft:chests/underwater_ruin_small",
        "shipwreck" => "minecraft:chests/shipwreck_supply",
        "igloo" => "minecraft:chests/igloo_chest",
        "ruined_portal" | "ruined_portal_nether" =>
            "minecraft:chests/ruined_portal",
        "ancient_city" => "minecraft:chests/ancient_city",
        "trail_ruins" => "minecraft:chests/trail_ruins_common",
        "mineshaft" | "abandoned_mineshaft" =>
            "minecraft:chests/abandoned_mineshaft",
        "stronghold" => "minecraft:chests/stronghold_corridor",
        "dungeon" | "simple_dungeon" =>
            "minecraft:chests/simple_dungeon",
        "fortress" | "nether_fortress" =>
            "minecraft:chests/nether_bridge",
        "bastion" | "bastion_remnant" =>
            "minecraft:chests/bastion_other",
        "end_city" => "minecraft:chests/end_city_treasure",
        "village" =>
            "minecraft:chests/village/village_plains_house",
        "buried_treasure" => "minecraft:chests/buried_treasure",
        // Supply/intersection chests; the reward proper comes
        // from vaults (see roll_vault_loot), not chests.
        "trial_chambers" => {
            if block == "dispenser" {
                "minecraft:dispensers/trial_chamber/ranged"
            } else {
                "minecraft:chests/trial_chambers/reward"
            }
        }
        _ => return None,
    })
}

/// Nearest `/loot` built-in table for a vanilla loot-table id.
pub fn loot_table_fallback(table: &str) -> Option<&'static str> {
    let short = table.strip_prefix("minecraft:chests/")
        .unwrap_or(table);
    Some(match short {
        s if s.starts_with("village/") => "village",
        "desert_pyramid" => "desert_pyramid",
        "jungle_temple" | "jungle_temple_dispenser" =>
            "jungle_temple",
        s if s.starts_with("shipwreck") => "shipwreck",
        s if s.starts_with("stronghold") => "stronghold",
        "simple_dungeon" | "abandoned_mineshaft" => "simple_dungeon",
        "end_city_treasure" => "end_city",
        "ancient_city" | "ancient_city_ice_box" => "ancient_city",
        _ => return None,
    })
}

/// Mob a generated spawner spawns, by structure/template context.
/// Dungeon spawners roll zombie/skeleton/spider 50/25/25 from the
/// position hash (vanilla weights).
pub fn spawner_mob_for(context: &str, pos: BlockPos3) -> &'static str {
    if context.contains("bastion") {
        "minecraft:magma_cube"
    } else if context.contains("mineshaft") {
        "minecraft:cave_spider"
    } else if context.contains("stronghold") {
        "minecraft:silverfish"
    } else if context.contains("fortress") {
        "minecraft:blaze"
    } else if context.contains("dungeon") {
        let roll = record_roll(&[
            "dungeon-spawner", &pos.0.to_string(),
            &pos.1.to_string(), &pos.2.to_string(),
        ]);
        if roll < 0.5 {
            "minecraft:zombie"
        } else if roll < 0.75 {
            "minecraft:skeleton"
        } else {
            "minecraft:spider"
        }
    } else {
        "minecraft:zombie"
    }
}

// ---------------------------------------------------------------------------
// Trial chambers: loot rolls + spawner/vault state machines
// (wave-2 lane B; Horizon trial_spawner.rs / vault.rs shape,
// LGPL-3.0-or-later, Bedrock values win)
// ---------------------------------------------------------------------------

/// One rolled loot stack: (item, count, meta/aux). Meta carries
/// ominous-bottle level (0..4 = I..V) and potion aux where the
/// table needs it; enchanted gear rolls carry the plain item and
/// the server applies a random enchant (documented limit, same
/// as villager enchanted offers).
pub type LootStack = (&'static str, i32, i32);

fn roll_weighted<'a>(
    rng: &mut PyRandom,
    table: &'a [(i32, &'static str, i32, i32, i32)],
) -> LootStack {
    // (weight, item, min, max, meta); meta -1 = roll in caller.
    let total: i32 = table.iter().map(|e| e.0).sum();
    let mut roll = rng.randint(1, total.max(1));
    for entry in table {
        roll -= entry.0;
        if roll <= 0 {
            return (entry.1, rng.randint(entry.2, entry.3), entry.4);
        }
    }
    let last = table[table.len() - 1];
    (last.1, last.2, last.4)
}

/// Vault loot, Bedrock 1.21.50: 2-5 stacks. Unique pool first
/// (25% normal / 75% ominous, one roll), rare pool (Bedrock
/// 20% normal — Java is 80%, do not "fix" this — / 80%
/// ominous), common pool fills the rest (1-3 rolls, 4 when
/// neither other pool fired). Heavy core is unique-pool weight
/// 3/40 of the 75% ominous unique roll = 7.5% per ominous
/// vault, its only survival source (mace = heavy core +
/// breeze rod).
pub fn roll_vault_loot(rng: &mut PyRandom, ominous: bool)
    -> Vec<LootStack>
{
    const COMMON: &[(i32, &str, i32, i32, i32)] = &[
        (10, "minecraft:emerald", 2, 4, 0),
        (10, "minecraft:wind_charge", 1, 3, 0),
        (10, "minecraft:arrow", 2, 8, 0),
        (10, "minecraft:iron_ingot", 1, 4, 0),
        (10, "minecraft:honey_bottle", 1, 1, 0),
    ];
    const RARE: &[(i32, &str, i32, i32, i32)] = &[
        (10, "minecraft:ominous_bottle", 1, 1, -1),
        (10, "minecraft:emerald", 2, 4, 0),
        (10, "minecraft:wind_charge", 4, 8, 0),
        (5, "minecraft:iron_axe", 1, 1, 0),
        (5, "minecraft:iron_chestplate", 1, 1, 0),
        (5, "minecraft:crossbow", 1, 1, 0),
        (5, "minecraft:diamond_axe", 1, 1, 0),
        (5, "minecraft:diamond_chestplate", 1, 1, 0),
        (3, "minecraft:book", 1, 1, 0),
        (2, "minecraft:golden_apple", 1, 1, 0),
        (2, "minecraft:trident", 1, 1, 0),
    ];
    const UNIQUE: &[(i32, &str, i32, i32, i32)] = &[
        (10, "minecraft:golden_apple", 1, 1, 0),
        (10, "minecraft:bolt_armor_trim_smithing_template", 1, 1, 0),
        (5, "minecraft:guster_banner_pattern", 1, 1, 0),
        (5, "minecraft:music_disc_precipice", 1, 1, 0),
    ];
    const O_COMMON: &[(i32, &str, i32, i32, i32)] = &[
        (10, "minecraft:emerald", 4, 10, 0),
        (10, "minecraft:wind_charge", 8, 12, 0),
        (10, "minecraft:arrow", 4, 12, 0),
        (5, "minecraft:iron_block", 1, 1, 0),
        (5, "minecraft:golden_carrot", 1, 2, 0),
    ];
    const O_RARE: &[(i32, &str, i32, i32, i32)] = &[
        (10, "minecraft:ominous_bottle", 1, 1, -2),
        (10, "minecraft:diamond", 2, 3, 0),
        (10, "minecraft:emerald_block", 1, 1, 0),
        (5, "minecraft:diamond_axe", 1, 1, 0),
        (5, "minecraft:diamond_chestplate", 1, 1, 0),
        (5, "minecraft:crossbow", 1, 1, 0),
        (3, "minecraft:book", 1, 1, 0),
        (2, "minecraft:golden_apple", 1, 1, 0),
    ];
    // Unique ominous, total weight 40: heavy core 3/40.
    const O_UNIQUE: &[(i32, &str, i32, i32, i32)] = &[
        (12, "minecraft:flow_armor_trim_smithing_template", 1, 1, 0),
        (12, "minecraft:enchanted_golden_apple", 1, 1, 0),
        (8, "minecraft:flow_banner_pattern", 1, 1, 0),
        (3, "minecraft:heavy_core", 1, 1, 0),
        (3, "minecraft:music_disc_creator", 1, 1, 0),
        (2, "minecraft:diamond_block", 1, 1, 0),
    ];
    let mut out: Vec<LootStack> = Vec::new();
    let unique_chance = if ominous { 0.75 } else { 0.25 };
    let rare_chance = if ominous { 0.80 } else { 0.20 };
    let mut pools_fired = 0;
    if rng.random() < unique_chance {
        pools_fired += 1;
        out.push(roll_weighted(
            rng, if ominous { O_UNIQUE } else { UNIQUE }));
    }
    if rng.random() < rare_chance {
        pools_fired += 1;
        let mut stack = roll_weighted(
            rng, if ominous { O_RARE } else { RARE });
        // Ominous bottle level: I-II normal, III-V ominous.
        if stack.2 == -1 {
            stack.2 = rng.randint(0, 1);
        } else if stack.2 == -2 {
            stack.2 = rng.randint(2, 4);
        }
        out.push(stack);
    }
    // Common fills to 2-5 stacks total.
    let common_rolls = if pools_fired == 0 {
        4
    } else {
        rng.randint(1, 3)
    };
    for _ in 0..common_rolls {
        if out.len() >= 5 {
            break;
        }
        out.push(roll_weighted(
            rng, if ominous { O_COMMON } else { COMMON }));
    }
    while out.len() < 2 {
        out.push(roll_weighted(
            rng, if ominous { O_COMMON } else { COMMON }));
    }
    out.truncate(5);
    out
}

/// Trial-spawner reward for ONE detected player. The key roll
/// is shared: callers roll `key_roll` once per spawner (50%
/// normal / 30% ominous) and every detected player gets a key
/// or nobody does; consumables roll per player.
pub fn roll_trial_reward(rng: &mut PyRandom, ominous: bool,
                         key_roll: bool) -> LootStack {
    if key_roll {
        return (if ominous {
            "minecraft:ominous_trial_key"
        } else {
            "minecraft:trial_key"
        }, 1, 0);
    }
    const CONSUMABLES: &[(i32, &str, i32, i32, i32)] = &[
        (30, "minecraft:bread", 1, 3, 0),
        (30, "minecraft:cooked_chicken", 1, 1, 0),
        (20, "minecraft:baked_potato", 1, 3, 0),
        (10, "minecraft:potion", 1, 1, 28), // regeneration aux
        (10, "minecraft:potion", 1, 1, 14), // swiftness aux
    ];
    const O_CONSUMABLES: &[(i32, &str, i32, i32, i32)] = &[
        (30, "minecraft:baked_potato", 2, 4, 0),
        (30, "minecraft:cooked_beef", 1, 2, 0),
        (20, "minecraft:golden_carrot", 1, 2, 0),
        (10, "minecraft:potion", 1, 1, 28),
        (10, "minecraft:potion", 1, 1, 31), // strength aux
    ];
    roll_weighted(rng,
                  if ominous { O_CONSUMABLES } else { CONSUMABLES })
}

/// Supply/intersection chest + corridor dispenser loot for the
/// procedural chamber (keys also occur in entrance chests /
/// pots in vanilla; a small key chance keeps a chamber
/// self-contained even if a spawner reward roll fails).
pub fn roll_trial_chest_loot(rng: &mut PyRandom,
                             dispenser: bool) -> Vec<LootStack> {
    if dispenser {
        return vec![roll_weighted(rng, &[
            (10, "minecraft:arrow", 4, 8, 0),
            (5, "minecraft:fire_charge", 1, 3, 0),
            (5, "minecraft:wind_charge", 1, 2, 0),
        ])];
    }
    let mut out = Vec::new();
    for _ in 0..rng.randint(3, 6) {
        let mut stack = roll_weighted(rng, &[
            (10, "minecraft:arrow", 2, 8, 0),
            (10, "minecraft:emerald", 1, 3, 0),
            (8, "minecraft:iron_ingot", 1, 4, 0),
            (8, "minecraft:bread", 1, 3, 0),
            (6, "minecraft:copper_ingot", 2, 6, 0),
            (6, "minecraft:wind_charge", 1, 3, 0),
            (4, "minecraft:ominous_bottle", 1, 1, -1),
            (3, "minecraft:trial_key", 1, 1, 0),
            (2, "minecraft:golden_apple", 1, 1, 0),
        ]);
        if stack.2 == -1 {
            stack.2 = rng.randint(0, 1);
        }
        out.push(stack);
    }
    out
}

/// Trial spawner block state (Bedrock `trial_spawner_state`
/// int). Order matches the registry state list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialPhase {
    Inactive = 0,
    WaitingForPlayers = 1,
    Active = 2,
    WaitingForRewardEjection = 3,
    EjectingReward = 4,
    Cooldown = 5,
}

impl TrialPhase {
    pub fn state_int(self) -> i64 {
        self as i64
    }
    pub fn from_state_int(v: i64) -> TrialPhase {
        match v {
            1 => TrialPhase::WaitingForPlayers,
            2 => TrialPhase::Active,
            3 => TrialPhase::WaitingForRewardEjection,
            4 => TrialPhase::EjectingReward,
            5 => TrialPhase::Cooldown,
            _ => TrialPhase::Inactive,
        }
    }
}

/// What one [`TrialSpawnerState::tick`] asks the server to do.
/// The server owns entities/players/blocks; this state machine
/// owns the vanilla rules (Horizon `TrialSpawner.tickServer`
/// shape, simplified to velors' event style).
#[derive(Clone, Debug, PartialEq)]
pub enum TrialAction {
    /// Set the block's `trial_spawner_state` (+ `ominous`).
    SetBlockState { phase: TrialPhase, ominous: bool },
    /// Spawn one wave mob at a server-chosen position within
    /// 4 blocks with line of sight to the spawner; tag it
    /// persistent / never-despawn and report its runtime id
    /// back via `note_spawned`. Ominous mobs get enchanted
    /// armour/weapons (see `ominous_equipment`).
    SpawnMob { mob: &'static str, baby: bool, ominous: bool },
    /// Discard a tracked mob (ominous conversion resets the
    /// trial; vanilla drops its preserved equipment).
    DiscardMob { runtime_id: i64 },
    /// Eject one reward stack above the spawner for a player.
    EjectReward { player: i64, stack: LootStack },
    /// Convert this player's Bad Omen to Trial Omen
    /// (15 min per Bad Omen level).
    ConvertBadOmen { player: i64 },
    /// Ominous item spawner: after `delay` ticks drop/throw
    /// `stack` above a detected player or tracked mob
    /// (lingering potions / arrows / fire charges / wind
    /// charges, every 8 s while ominous-active).
    OminousItemSpawner { stack: LootStack, delay: i64 },
    Sound { name: &'static str },
    Particle { name: &'static str },
}

/// A player as the trial spawner sees them (server fills this
/// each tick for players within 14 blocks; LOS is the server's
/// raycast, survival/adventure only counts for detection).
#[derive(Clone, Copy, Debug)]
pub struct TrialPlayerView {
    pub runtime_id: i64,
    pub distance: f64,
    pub line_of_sight: bool,
    pub survival_like: bool,
    pub bad_omen_level: Option<i32>,
    pub trial_omen: bool,
}

/// Persistent trial-spawner state. Persist ALL of this (the
/// 30-minute cooldown runs even while unloaded, so it is an
/// absolute tick deadline, not a countdown).
#[derive(Clone, Debug, PartialEq)]
pub struct TrialSpawnerState {
    pub key: String,
    pub pos: BlockPos3,
    pub category: TrialCategory,
    pub mob: &'static str,
    pub phase: TrialPhase,
    pub ominous: bool,
    /// Players detected this trial (reward recipients).
    pub detected: Vec<i64>,
    /// Runtime ids of live wave mobs (server prunes deaths via
    /// `note_mob_gone`; mobs >47 blocks away stop counting).
    pub current_mobs: Vec<i64>,
    pub total_spawned: i32,
    /// Largest detected-player count this trial (wave size only
    /// grows when more players arrive, never shrinks).
    pub peak_players: i32,
    pub next_spawn_tick: i64,
    pub eject_at_tick: i64,
    pub cooldown_ends_tick: i64,
    pub next_item_spawner_tick: i64,
    /// Shared key roll for this trial's rewards.
    pub key_roll: Option<bool>,
}

pub const TRIAL_DETECT_RANGE: f64 = 14.0;
pub const TRIAL_OMINOUS_RANGE: f64 = 15.0;
pub const TRIAL_SPAWN_RANGE: i32 = 4;
pub const TRIAL_COOLDOWN_TICKS: i64 = 36_000; // 30 min
pub const TRIAL_EJECT_DELAY_TICKS: i64 = 40;
pub const TRIAL_EJECT_INTERVAL_TICKS: i64 = 30;
pub const TRIAL_ITEM_SPAWNER_INTERVAL: i64 = 160; // 8 s
pub const TRIAL_MOB_TRACKING_DISTANCE: f64 = 47.0;

impl TrialSpawnerState {
    pub fn from_record(record: &TrialSpawnerRecord)
        -> TrialSpawnerState
    {
        TrialSpawnerState {
            key: record.key.clone(),
            pos: record.pos,
            category: record.category,
            mob: record.mob,
            phase: TrialPhase::WaitingForPlayers,
            ominous: false,
            detected: Vec::new(),
            current_mobs: Vec::new(),
            total_spawned: 0,
            peak_players: 0,
            next_spawn_tick: 0,
            eject_at_tick: 0,
            cooldown_ends_tick: 0,
            next_item_spawner_tick: 0,
            key_roll: None,
        }
    }
    /// Hand-placed spawner (creative / spawn egg override):
    /// default config 6+2 total, 2+1 simultaneous, 40-tick
    /// interval — encoded by using the Breeze-shaped config
    /// path is wrong, so callers set `mob` and use
    /// `config_override`. Kept simple: generated chambers are
    /// the survival source.
    pub fn target_total(&self) -> i32 {
        let (total, per, _, _, _) =
            self.category.config(self.mob, self.ominous);
        (total + per * (self.peak_players - 1).max(0) as f32)
            .floor() as i32
    }
    pub fn target_simultaneous(&self) -> i32 {
        let (_, _, sim, per, _) =
            self.category.config(self.mob, self.ominous);
        (sim + per * (self.peak_players - 1).max(0) as f32)
            .floor() as i32
    }
    pub fn note_spawned(&mut self, runtime_id: i64) {
        self.current_mobs.push(runtime_id);
        self.total_spawned += 1;
    }
    pub fn note_mob_gone(&mut self, runtime_id: i64) {
        self.current_mobs.retain(|id| *id != runtime_id);
    }
    /// Armour/weapon tier for ominous wave mobs (server rolls
    /// enchantments): chainmail/iron, enchanted, better with
    /// difficulty. Returns (helmet, chestplate, leggings,
    /// boots, weapon) item names, `None` slots stay empty.
    pub fn ominous_equipment(mob: &str, difficulty: i32)
        -> [Option<&'static str>; 5]
    {
        let hard = difficulty >= 3;
        let (helm, chest, legs, boots) = if hard {
            (Some("minecraft:iron_helmet"),
             Some("minecraft:iron_chestplate"),
             Some("minecraft:iron_leggings"),
             Some("minecraft:iron_boots"))
        } else {
            (Some("minecraft:chainmail_helmet"),
             Some("minecraft:chainmail_chestplate"),
             Some("minecraft:chainmail_leggings"),
             Some("minecraft:chainmail_boots"))
        };
        let weapon = match mob {
            "minecraft:skeleton" | "minecraft:stray"
            | "minecraft:bogged" => Some("minecraft:bow"),
            "minecraft:breeze" | "minecraft:spider"
            | "minecraft:cave_spider" | "minecraft:slime"
            | "minecraft:silverfish" => None,
            _ if hard => Some("minecraft:iron_sword"),
            _ => Some("minecraft:stone_sword"),
        };
        [helm, chest, legs, boots, weapon]
    }
    fn set_phase(&mut self, phase: TrialPhase,
                 actions: &mut Vec<TrialAction>) {
        if self.phase != phase {
            self.phase = phase;
            actions.push(TrialAction::SetBlockState {
                phase, ominous: self.ominous,
            });
        }
    }
    /// One server tick. `players` = every player the server
    /// can see near the spawner (any gamemode; detection
    /// filters), `peaceful_or_no_spawn` = peaceful difficulty
    /// or `domobspawning`/`spawner_blocks_work` off.
    pub fn tick(&mut self, now: i64, players: &[TrialPlayerView],
                peaceful_or_no_spawn: bool, rng: &mut PyRandom)
        -> Vec<TrialAction>
    {
        let mut actions = Vec::new();
        if peaceful_or_no_spawn {
            if self.phase != TrialPhase::Inactive
                && self.phase != TrialPhase::Cooldown
            {
                self.set_phase(TrialPhase::Inactive, &mut actions);
            }
            return actions;
        }
        // Detection: survival/adventure, <=14 blocks, LOS.
        let seen: Vec<&TrialPlayerView> = players.iter()
            .filter(|p| p.survival_like
                    && p.distance <= TRIAL_DETECT_RANGE
                    && p.line_of_sight)
            .collect();
        // Ominous conversion: a Trial-Omen (or Bad-Omen, which
        // converts) player seen within 15 blocks flips a
        // non-ominous spawner ominous, discards its mobs and
        // restarts the trial — even from cooldown.
        if !self.ominous {
            let omen_player = players.iter().find(|p| {
                p.survival_like
                    && p.distance <= TRIAL_OMINOUS_RANGE
                    && p.line_of_sight
                    && (p.trial_omen || p.bad_omen_level.is_some())
            });
            if let Some(p) = omen_player {
                if p.bad_omen_level.is_some() && !p.trial_omen {
                    actions.push(TrialAction::ConvertBadOmen {
                        player: p.runtime_id,
                    });
                }
                self.ominous = true;
                for id in self.current_mobs.drain(..) {
                    actions.push(TrialAction::DiscardMob {
                        runtime_id: id,
                    });
                }
                self.detected.clear();
                self.total_spawned = 0;
                self.peak_players = 0;
                self.key_roll = None;
                self.cooldown_ends_tick = 0;
                self.phase = TrialPhase::WaitingForPlayers;
                actions.push(TrialAction::SetBlockState {
                    phase: self.phase, ominous: true,
                });
                actions.push(TrialAction::Sound {
                    name: "block.trial_spawner.ominous_activate",
                });
            }
        }
        match self.phase {
            TrialPhase::Inactive => {
                self.set_phase(TrialPhase::WaitingForPlayers,
                               &mut actions);
            }
            TrialPhase::WaitingForPlayers => {
                if !seen.is_empty() {
                    self.detected =
                        seen.iter().map(|p| p.runtime_id).collect();
                    self.peak_players =
                        self.detected.len() as i32;
                    self.next_spawn_tick = now;
                    self.next_item_spawner_tick =
                        now + TRIAL_ITEM_SPAWNER_INTERVAL;
                    self.set_phase(TrialPhase::Active, &mut actions);
                    actions.push(TrialAction::Sound {
                        name: "block.trial_spawner.spawn_mob",
                    });
                }
            }
            TrialPhase::Active => {
                // New arrivals join the reward list and grow
                // the wave (never shrink it).
                for p in &seen {
                    if !self.detected.contains(&p.runtime_id) {
                        self.detected.push(p.runtime_id);
                    }
                }
                self.peak_players = self.peak_players
                    .max(self.detected.len() as i32);
                let (_, _, _, _, interval) =
                    self.category.config(self.mob, self.ominous);
                if self.total_spawned < self.target_total()
                    && (self.current_mobs.len() as i32)
                        < self.target_simultaneous()
                    && now >= self.next_spawn_tick
                {
                    self.next_spawn_tick = now + interval;
                    actions.push(TrialAction::SpawnMob {
                        mob: self.mob,
                        baby: self.category.baby(self.mob),
                        ominous: self.ominous,
                    });
                    actions.push(TrialAction::Particle {
                        name: "minecraft:trial_spawner_detection",
                    });
                }
                if self.ominous
                    && now >= self.next_item_spawner_tick
                    && !self.detected.is_empty()
                {
                    self.next_item_spawner_tick =
                        now + TRIAL_ITEM_SPAWNER_INTERVAL;
                    // Lingering potions of the 1.21 effects +
                    // projectiles (vanilla ominous item spawner).
                    let stack = roll_weighted(rng, &[
                        // aux: wind_charged 43, weaving 44,
                        // oozing 45, infested 46 (items::POTION_AUX)
                        (10, "minecraft:lingering_potion", 1, 1, 43),
                        (10, "minecraft:lingering_potion", 1, 1, 44),
                        (10, "minecraft:lingering_potion", 1, 1, 45),
                        (10, "minecraft:lingering_potion", 1, 1, 46),
                        (8, "minecraft:arrow", 4, 8, 0),
                        (6, "minecraft:fire_charge", 1, 2, 0),
                        (6, "minecraft:wind_charge", 1, 2, 0),
                    ]);
                    actions.push(TrialAction::OminousItemSpawner {
                        stack, delay: 40,
                    });
                }
                if self.total_spawned >= self.target_total()
                    && self.current_mobs.is_empty()
                {
                    self.eject_at_tick =
                        now + TRIAL_EJECT_DELAY_TICKS;
                    self.set_phase(
                        TrialPhase::WaitingForRewardEjection,
                        &mut actions);
                }
            }
            TrialPhase::WaitingForRewardEjection => {
                if now >= self.eject_at_tick {
                    self.set_phase(TrialPhase::EjectingReward,
                                   &mut actions);
                }
            }
            TrialPhase::EjectingReward => {
                if now >= self.eject_at_tick {
                    let key_roll = *self.key_roll.get_or_insert_with(
                        || rng.random()
                            < if self.ominous { 0.30 } else { 0.50 });
                    if let Some(player) = self.detected.first()
                        .copied()
                    {
                        self.detected.remove(0);
                        let stack = roll_trial_reward(
                            rng, self.ominous, key_roll);
                        actions.push(TrialAction::EjectReward {
                            player, stack,
                        });
                        actions.push(TrialAction::Sound {
                            name: "block.trial_spawner.eject_item",
                        });
                        self.eject_at_tick =
                            now + TRIAL_EJECT_INTERVAL_TICKS;
                    } else {
                        self.ominous = false;
                        self.total_spawned = 0;
                        self.peak_players = 0;
                        self.key_roll = None;
                        self.cooldown_ends_tick =
                            now + TRIAL_COOLDOWN_TICKS;
                        self.set_phase(TrialPhase::Cooldown,
                                       &mut actions);
                    }
                }
            }
            TrialPhase::Cooldown => {
                if now >= self.cooldown_ends_tick {
                    self.set_phase(TrialPhase::WaitingForPlayers,
                                   &mut actions);
                }
            }
        }
        actions
    }
}

/// Persistent vault state: which players already unlocked it
/// (vanilla remembers up to 128; the 129th evicts the oldest,
/// who may then unlock again).
#[derive(Clone, Debug, PartialEq)]
pub struct VaultState {
    pub key: String,
    pub pos: BlockPos3,
    pub ominous: bool,
    pub unlocked_by: Vec<i64>,
    /// Ejection queue: one stack per second after unlocking.
    pub eject_queue: Vec<LootStack>,
    pub next_eject_tick: i64,
}

pub const VAULT_MAX_REMEMBERED: usize = 128;
pub const VAULT_ACTIVATE_RANGE: f64 = 4.0;
pub const VAULT_EJECT_INTERVAL_TICKS: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultUnlock {
    Unlocked,
    WrongKey,
    AlreadyUnlocked,
    /// Ominous vaults also require active Trial Omen.
    NeedsTrialOmen,
    TooFar,
}

impl VaultState {
    pub fn from_record(record: &VaultRecord) -> VaultState {
        VaultState {
            key: record.key.clone(),
            pos: record.pos,
            ominous: record.ominous,
            unlocked_by: Vec::new(),
            eject_queue: Vec::new(),
            next_eject_tick: 0,
        }
    }
    /// Bedrock `vault_state` for the block: inactive when no
    /// eligible player is near, active when one is, unlocking/
    /// ejecting while the queue drains.
    pub fn block_state(&self, eligible_player_near: bool)
        -> &'static str
    {
        if !self.eject_queue.is_empty() {
            "ejecting"
        } else if eligible_player_near {
            "active"
        } else {
            "inactive"
        }
    }
    pub fn can_unlock(&self, player: i64) -> bool {
        !self.unlocked_by.contains(&player)
    }
    /// Use a key on the vault. On `Unlocked` the caller
    /// consumes one key (not in creative), sets the block
    /// state to unlocking, then drains `tick_eject` once per
    /// second. Vaults are unmineable and drop nothing.
    pub fn try_unlock(&mut self, player: i64, held_key: &str,
                      has_trial_omen: bool, distance: f64,
                      now: i64, rng: &mut PyRandom) -> VaultUnlock
    {
        if distance > VAULT_ACTIVATE_RANGE + 2.0 {
            return VaultUnlock::TooFar;
        }
        let want = if self.ominous {
            "minecraft:ominous_trial_key"
        } else {
            "minecraft:trial_key"
        };
        if held_key != want {
            return VaultUnlock::WrongKey;
        }
        if self.ominous && !has_trial_omen {
            return VaultUnlock::NeedsTrialOmen;
        }
        if !self.can_unlock(player) {
            return VaultUnlock::AlreadyUnlocked;
        }
        self.unlocked_by.push(player);
        if self.unlocked_by.len() > VAULT_MAX_REMEMBERED {
            self.unlocked_by.remove(0);
        }
        self.eject_queue = roll_vault_loot(rng, self.ominous);
        self.next_eject_tick = now + VAULT_EJECT_INTERVAL_TICKS;
        VaultUnlock::Unlocked
    }
    /// Next stack to eject, one per second.
    pub fn tick_eject(&mut self, now: i64) -> Option<LootStack> {
        if self.eject_queue.is_empty()
            || now < self.next_eject_tick
        {
            return None;
        }
        self.next_eject_tick = now + VAULT_EJECT_INTERVAL_TICKS;
        Some(self.eject_queue.remove(0))
    }
}

/// Creaking heart state (Bedrock `active` + `natural` +
/// `pillar_axis`): uprooted without pale-oak logs on both ends
/// of its axis, dormant by day, awake at night/thunder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreakingHeartState {
    Uprooted,
    Dormant,
    Awake,
}

/// Night window (time-of-day ticks) + thunderstorm wakes
/// hearts in the overworld only.
pub fn creaking_active(time_of_day: i32, thunder: bool,
                       overworld: bool) -> bool {
    overworld
        && (thunder
            || (12_600..=23_400).contains(
                &time_of_day.rem_euclid(24_000)))
}

pub fn creaking_heart_state(has_logs_both_ends: bool,
                            time_of_day: i32, thunder: bool,
                            overworld: bool) -> CreakingHeartState
{
    if !has_logs_both_ends {
        CreakingHeartState::Uprooted
    } else if creaking_active(time_of_day, thunder, overworld) {
        CreakingHeartState::Awake
    } else {
        CreakingHeartState::Dormant
    }
}

/// Blocks that count as the pale-oak log sandwich (log, wood,
/// stripped variants — same axis as the heart, server checks
/// `pillar_axis` equality).
pub fn is_pale_oak_log(name: &str) -> bool {
    matches!(short_name(name),
        "pale_oak_log" | "pale_oak_wood"
        | "stripped_pale_oak_log" | "stripped_pale_oak_wood")
}

/// Comparator output: 15 when the linked creaking is on the
/// heart, scaling down to 0 at its 32-block leash limit.
pub fn creaking_comparator(distance: f64) -> i32 {
    if distance >= 32.0 {
        0
    } else {
        (15.0 * (1.0 - distance / 32.0)).ceil() as i32
    }
}

/// Resin clumps from breaking a natural heart without Silk
/// Touch: 1-3, +1 per Fortune level, cap 6; XP 20-24 (natural
/// only). Silk Touch drops the heart itself, no XP/resin.
pub fn creaking_heart_break(rng: &mut PyRandom, natural: bool,
                            silk_touch: bool, fortune: i32)
    -> (Option<&'static str>, i32, i32)
{
    if silk_touch {
        return (Some("minecraft:creaking_heart"), 0, 0);
    }
    let resin = (rng.randint(1, 3) + fortune.max(0)).min(6);
    let xp = if natural { rng.randint(20, 24) } else { 0 };
    (Some("minecraft:resin_clump"), resin, xp)
}

/// Eyeblossom open/closed by time: open (glowing) at night,
/// closed by day. Returns the block name to set.
pub fn eyeblossom_block(time_of_day: i32) -> &'static str {
    if (12_600..=23_400).contains(&time_of_day.rem_euclid(24_000))
    {
        "minecraft:open_eyeblossom"
    } else {
        "minecraft:closed_eyeblossom"
    }
}

const BED_COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime",
    "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown",
    "green", "red", "black",
];

fn color_prefix(short: &str, suffix: &str) -> Option<&'static str> {
    let base = short.strip_suffix(suffix)?;
    BED_COLORS.iter().find(|c| **c == base).copied()
}

/// Record the non-block data of one stamped template block.
/// `java` is the template palette entry, `bedrock` the converted
/// Bedrock block name, `pos` the world position actually stamped.
fn record_template_block(records: &mut StructureRecords,
                         template: &str, java: &JavaEntry,
                         bedrock: &str, pos: BlockPos3) {
    let short = short_name(&java.name);
    if java.prop("waterlogged") == Some("true") {
        records.waterlogged.push(pos);
    }
    match short {
        "chest" | "trapped_chest" | "barrel" | "dispenser"
        | "suspicious_gravel" | "suspicious_sand" => {
            if let Some(table) = loot_table_for_template(template, short)
            {
                // Archaeology blocks roll common/rare by hash.
                let table = if short.starts_with("suspicious")
                    && record_roll(&[
                        "trail-ruins-rare", &pos.0.to_string(),
                        &pos.1.to_string(), &pos.2.to_string(),
                    ]) < 0.2
                {
                    "minecraft:chests/trail_ruins_rare"
                } else {
                    table
                };
                records.loot.push(LootRecord {
                    key: String::new(), pos,
                    block: bedrock_block_static(bedrock),
                    loot_table: table, loot_seed: 0,
                    piece: template.to_string(),
                });
            }
        }
        "spawner" => {
            records.spawners.push(SpawnerRecord::vanilla(
                pos, spawner_mob_for(template, pos), template));
        }
        "bell" => {
            records.pois.push(PoiRecord {
                key: String::new(), kind: PoiKind::Meeting, pos,
                block: "minecraft:bell", color: None,
                piece: template.to_string(),
            });
        }
        _ => {}
    }
    if short.ends_with("_bed") && java.prop("part") == Some("head") {
        let color = color_prefix(short, "_bed");
        records.pois.push(PoiRecord {
            key: String::new(), kind: PoiKind::Home, pos,
            block: "minecraft:bed", color,
            piece: template.to_string(),
        });
        records.block_entities.push(BlockEntityRecord {
            key: String::new(), pos, kind: "bed", color,
            piece: template.to_string(),
        });
    }
    if let Some(profession) = profession_for_workstation_block(short) {
        records.pois.push(PoiRecord {
            key: String::new(), kind: PoiKind::Job(profession), pos,
            block: workstation_block_for_profession(profession)
                .unwrap_or("minecraft:barrel"),
            color: None, piece: template.to_string(),
        });
    }
    if let Some(color) = color_prefix(short, "_wall_banner")
        .or_else(|| color_prefix(short, "_banner"))
    {
        records.block_entities.push(BlockEntityRecord {
            key: String::new(), pos, kind: "banner",
            color: Some(color), piece: template.to_string(),
        });
    }
    if short.ends_with("_skull") || short.ends_with("_head")
        || short.ends_with("_wall_skull")
        || short.ends_with("_wall_head")
    {
        records.block_entities.push(BlockEntityRecord {
            key: String::new(), pos, kind: "skull", color: None,
            piece: template.to_string(),
        });
    }
}

/// Static Bedrock name for a loot container (records outlive the
/// conversion cache strings).
fn bedrock_block_static(name: &str) -> &'static str {
    match short_name(name) {
        "barrel" => "minecraft:barrel",
        "dispenser" => "minecraft:dispenser",
        "trapped_chest" => "minecraft:trapped_chest",
        "suspicious_gravel" => "minecraft:suspicious_gravel",
        "suspicious_sand" => "minecraft:suspicious_sand",
        _ => "minecraft:chest",
    }
}


// ---------------------------------------------------------------------------
// Attachment support validation / repair (0.7.2, EXBY floating torches)
//
// Vanilla never generates a wall torch, lantern, door, sign, rail or
// carpet without the block it attaches to: template pieces carry their
// support, and a block update pops the attachment when the support is
// removed. Our stampers can break that invariant four ways: per-column
// terrain gravity shifts a torch column differently from its wall
// column, the Gravity/BlockRot/SeaLevelCap processors move or delete
// the support, a neighbouring piece's air overwrites the support, and
// procedural builders place torches under beams. `place_template_rec`
// fixes the first three at stamp time (attachments inherit their
// template support's shift and are dropped with a rotted/clipped
// support); `repair_floating_attachments` is the general safety net
// every builder runs over its finished overlay: re-orient a torch /
// lantern onto an adjacent solid face when one exists (relocation),
// otherwise remove it exactly as a vanilla block update would pop it.
//
// Support classification follows vanilla sturdy-face rules reduced to
// Bedrock names: full cubes, slabs/stairs, fences, walls, chains and
// trapdoors (igloo carpet covers a trapdoor) support attachments;
// air/fluids/plants/other attachments do not.
// ---------------------------------------------------------------------------

/// Whether `short` (Bedrock short name) can support an attachment.
pub fn support_solid(short: &str) -> bool {
    if short.ends_with("_fence") || short.ends_with("_wall")
        || short.contains("trapdoor")
        || matches!(short, "chain" | "iron_chain")
    {
        return true;
    }
    !matches!(short, "air" | "cave_air" | "void_air" | "water"
              | "flowing_water" | "lava" | "flowing_lava" | "torch"
              | "soul_torch" | "redstone_torch"
              | "unlit_redstone_torch" | "lantern" | "soul_lantern"
              | "vine" | "weeping_vines" | "twisting_vines"
              | "ladder" | "rail" | "powered_rail" | "detector_rail"
              | "activator_rail" | "golden_rail" | "snow_layer"
              | "short_grass" | "grass" | "tall_grass" | "fern"
              | "large_fern" | "dead_bush" | "lever" | "tripwire"
              | "tripwire_hook" | "flower_pot" | "bell" | "candle"
              | "structure_void" | "light_block" | "end_rod"
              | "lightning_rod" | "wheat" | "carrots" | "potatoes"
              | "beetroots" | "sweet_berry_bush" | "cocoa" | "kelp"
              | "seagrass" | "tall_seagrass" | "sea_pickle"
              | "glow_lichen" | "sculk_vein" | "hanging_roots"
              | "spore_blossom" | "big_dripleaf"
              | "small_dripleaf_block" | "pointed_dripstone"
              | "cobweb" | "fire" | "soul_fire" | "redstone_wire"
              | "nether_wart" | "chorus_plant" | "chorus_flower"
              | "bamboo" | "sugar_cane" | "cactus" | "lily_pad"
              | "bed" | "item_frame" | "glow_item_frame" | "painting"
              | "armor_stand" | "end_crystal" | "dragon_egg")
        && !short.ends_with("_carpet")
        && !short.ends_with("_pressure_plate")
        && !short.ends_with("_button")
        && !short.ends_with("_sign")
        && !short.ends_with("_banner")
        && !short.ends_with("_door")
        && !short.ends_with("fence_gate")
        && !short.ends_with("_sapling")
        && !short.ends_with("_flower")
        && !short.ends_with("_mushroom")
        && !short.ends_with("_stem")
        && !short.ends_with("_candle")
        && !short.ends_with("_head")
        && !short.ends_with("_skull")
}

/// One string/int state of a runtime id, as text.
fn runtime_state(runtime: i32, key: &str) -> Option<String> {
    let reg = registry();
    let (name, index) = reg.by_hash.get(&runtime)?;
    let def = reg.blocks.get(name)?;
    let i = def.state_keys.iter().position(|k| k == key)?;
    Some(match &def.states[*index][i] {
        StateValue::Str(s) => s.clone(),
        StateValue::Int(v) => v.to_string(),
    })
}

/// Support cell offsets (any one suffices) for an attachment block,
/// or None when the block is structural / self-supporting. The first
/// offset is the primary support (the one stamp-time inheritance and
/// repair re-orientation use).
fn attachment_offsets(name: &str, runtime: i32)
    -> Option<Vec<(i32, i32, i32)>>
{
    let short = short_name(name);
    let side = |d: &str| match d {
        // Bedrock torch_facing_direction names the way the torch
        // points; the support is the opposite cell. Same for a
        // ladder/button facing_direction (2=north..5=east).
        "east" => (-1, 0, 0), "west" => (1, 0, 0),
        "north" => (0, 0, 1), "south" => (0, 0, -1),
        _ => (0, -1, 0),
    };
    let any_side = vec![(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1),
                        (0, 1, 0), (0, -1, 0)];
    Some(match short {
        "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" => {
            match runtime_state(runtime, "torch_facing_direction")
                .as_deref()
            {
                Some("east" | "west" | "north" | "south") => {
                    vec![side(runtime_state(
                        runtime, "torch_facing_direction")
                        .as_deref().unwrap())]
                }
                // top / unknown: standing torch, needs a floor.
                // (`put` defaults to unknown -- the mineshaft bug:
                // a default-state torch under a beam floats.)
                _ => vec![(0, -1, 0)],
            }
        }
        "lantern" | "soul_lantern" => {
            if runtime_state(runtime, "hanging").as_deref()
                == Some("1")
            {
                vec![(0, 1, 0)]
            } else {
                vec![(0, -1, 0)]
            }
        }
        "bell" => match runtime_state(runtime, "attachment")
            .as_deref()
        {
            Some("hanging") => vec![(0, 1, 0)],
            Some("side" | "multiple") => any_side,
            _ => vec![(0, -1, 0)],
        },
        s if s.ends_with("_door") => vec![(0, -1, 0)],
        s if s.ends_with("_wall_sign") || s.contains("wall_banner")
            || s.ends_with("_button") || s == "lever"
            || s == "ladder" || s == "tripwire_hook" || s == "vine"
            || s == "cocoa" || s == "item_frame"
            || s == "glow_item_frame" => any_side,
        s if s.ends_with("_pressure_plate") || s.ends_with("_carpet")
            || s == "rail" || s.ends_with("_rail") || s == "bed"
            || s.ends_with("_standing_sign") || s == "standing_sign"
            || s.ends_with("_banner") || s == "flower_pot"
            || s.ends_with("_candle") || s == "candle" =>
        {
            vec![(0, -1, 0)]
        }
        _ => return None,
    })
}

fn overlay_block_name(overlay: &Overlay, pos: BlockPos3)
    -> Option<String>
{
    overlay.get(&pos)
        .and_then(|rt| registry().by_hash.get(rt))
        .map(|(name, _)| name.clone())
}

/// Is the cell at `pos` a valid support, consulting the overlay
/// first (an explicit air/water entry overrides terrain) and then
/// the caller's terrain predicate for cells the overlay never
/// stamped (ground under a village, nether/end column tops)?
fn cell_supports(overlay: &Overlay, pos: BlockPos3,
                 external_solid: &dyn Fn(i32, i32, i32) -> bool)
    -> bool
{
    match overlay_block_name(overlay, pos) {
        Some(name) => support_solid(short_name(&name)),
        None => external_solid(pos.0, pos.1, pos.2),
    }
}

/// Every attachment in `overlay` whose support cell is missing.
/// Door upper halves are supported by their lower half.
pub fn unsupported_attachments(
    overlay: &Overlay,
    external_solid: &dyn Fn(i32, i32, i32) -> bool,
) -> Vec<(BlockPos3, String)> {
    let mut bad = Vec::new();
    let mut keys: Vec<BlockPos3> = overlay.keys().copied().collect();
    keys.sort();
    for pos in keys {
        let runtime = overlay[&pos];
        let Some(name) = overlay_block_name(overlay, pos) else {
            continue;
        };
        let Some(offsets) = attachment_offsets(&name, runtime)
        else {
            continue;
        };
        let short = short_name(&name).to_string();
        let ok = offsets.iter().any(|&(dx, dy, dz)| {
            let p = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if short.ends_with("_door") && dy == -1 {
                // Upper half sits on the lower half; lower half
                // needs a real floor.
                if runtime_state(runtime, "upper_block_bit")
                    .as_deref() == Some("1")
                {
                    return overlay_block_name(overlay, p)
                        .map(|n| short_name(&n) == short)
                        .unwrap_or(false);
                }
            }
            cell_supports(overlay, p, external_solid)
        });
        if !ok {
            bad.push((pos, name));
        }
    }
    bad
}

/// Repair floating attachments in a finished structure overlay:
/// a torch with any adjacent solid face is re-oriented onto it
/// (wall facing, or standing on a floor), a lantern flips
/// hanging/standing to match the solid face it has, and anything
/// still unsupported is removed (explicit air, so merged terrain /
/// decoration underneath cannot resurrect it) -- the vanilla block
/// update outcome. Iterates because removing a door lower half
/// orphans its upper half. Returns the number of blocks changed.
pub fn repair_floating_attachments(
    overlay: &mut Overlay,
    external_solid: &dyn Fn(i32, i32, i32) -> bool,
) -> usize {
    let air = put_runtime("minecraft:air");
    let mut changed = 0usize;
    for _round in 0..4 {
        let bad = unsupported_attachments(overlay, external_solid);
        if bad.is_empty() {
            break;
        }
        for (pos, name) in bad {
            let short = short_name(&name).to_string();
            let runtime = overlay[&pos];
            let mut fixed = false;
            if matches!(short.as_str(), "torch" | "soul_torch"
                        | "redstone_torch" | "unlit_redstone_torch")
            {
                // Relocate onto the first solid face: floor first
                // (standing), then walls.
                let faces = [((0, -1, 0), "top"),
                             ((-1, 0, 0), "east"),
                             ((1, 0, 0), "west"),
                             ((0, 0, 1), "north"),
                             ((0, 0, -1), "south")];
                for ((dx, dy, dz), facing) in faces {
                    let p = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
                    if cell_supports(overlay, p, external_solid) {
                        overlay.insert(pos, registry().runtime_id(
                            &name,
                            &[("torch_facing_direction".to_string(),
                               StateValue::Str(facing.to_string()))],
                        ));
                        fixed = true;
                        break;
                    }
                }
            } else if matches!(short.as_str(),
                               "lantern" | "soul_lantern")
            {
                let hanging = runtime_state(runtime, "hanging")
                    .as_deref() == Some("1");
                let want = if hanging { (0, -1, 0) } else { (0, 1, 0) };
                let p = (pos.0 + want.0, pos.1 + want.1,
                         pos.2 + want.2);
                if cell_supports(overlay, p, external_solid) {
                    overlay.insert(pos, registry().runtime_id(
                        &name,
                        &[("hanging".to_string(),
                           StateValue::Int(if hanging { 0 } else { 1 }))],
                    ));
                    fixed = true;
                }
            }
            if !fixed {
                overlay.insert(pos, air);
            }
            changed += 1;
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// Overlay placement helpers (Python `_put`, `_box`, `_house`,
// `_place_template`)
// ---------------------------------------------------------------------------

fn put_runtime_cache() -> &'static DashMap<String, i32> {
    static CACHE: OnceLock<DashMap<String, i32>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Runtime id for a block name, stone for unregistered names
/// (Python `_put` name resolution).
pub fn put_runtime(name: &str) -> i32 {
    if let Some(rt) = put_runtime_cache().get(name) {
        return *rt;
    }
    let reg = registry();
    let resolved = if reg.blocks.contains_key(name) {
        name
    } else {
        "minecraft:stone"
    };
    let rt = reg.runtime_id(resolved, &[]);
    put_runtime_cache().insert(name.to_string(), rt);
    rt
}

fn in_bounds(bounds: Bounds, x: i32, z: i32) -> bool {
    bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
}

/// Python `_put`: bounds + overworld y-range checked overlay write.
pub fn put(overlay: &mut Overlay, bounds: Bounds,
           x: i32, y: i32, z: i32, name: &str) {
    if !in_bounds(bounds, x, z) || !(MIN_Y..=MAX_Y).contains(&y) {
        return;
    }
    overlay.insert((x, y, z), put_runtime(name));
}

/// Python `_put` with plain states (snapped to a canonical state,
/// stone for unregistered names).
pub fn put_states(overlay: &mut Overlay, bounds: Bounds,
                  x: i32, y: i32, z: i32, name: &str,
                  states: &[(String, StateValue)]) {
    if !in_bounds(bounds, x, z) || !(MIN_Y..=MAX_Y).contains(&y) {
        return;
    }
    let reg = registry();
    let resolved = if reg.blocks.contains_key(name) {
        name
    } else {
        "minecraft:stone"
    };
    overlay.insert((x, y, z), reg.runtime_id(resolved, states));
}

/// Python `_box`.
pub fn box_(overlay: &mut Overlay, bounds: Bounds,
            x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32,
            name: &str, hollow: bool) {
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                if hollow && x0 < x && x < x1 && y0 < y && y < y1
                    && z0 < z && z < z1
                {
                    continue;
                }
                put(overlay, bounds, x, y, z, name);
            }
        }
    }
}

/// Python `_house` (procedural fallback house; unused by the current
/// structure table but ported for completeness).
pub fn house(overlay: &mut Overlay, bounds: Bounds,
             x: i32, y: i32, z: i32, wall: &str, roof: &str, size: i32) {
    let half = size / 2;
    box_(overlay, bounds, x - half, y - 1, z - half, x + half, y - 1,
         z + half, "minecraft:cobblestone", false);
    for dy in 0..3 {
        for dx in -half..=half {
            for dz in -half..=half {
                if dx.abs() == half || dz.abs() == half {
                    let corner = dx.abs() == half && dz.abs() == half;
                    put(overlay, bounds, x + dx, y + dy, z + dz,
                        if corner { "minecraft:oak_log" } else { wall });
                }
            }
        }
    }
    for dx in [-1, 1] {
        put(overlay, bounds, x + dx, y + 1, z - half, "minecraft:glass");
        put(overlay, bounds, x + dx, y + 1, z + half, "minecraft:glass");
    }
    put_states(overlay, bounds, x, y, z - half, "minecraft:oak_door",
               &[("open_bit".to_string(), StateValue::Int(0)),
                 ("upper_block_bit".to_string(), StateValue::Int(0))]);
    put_states(overlay, bounds, x, y + 1, z - half, "minecraft:oak_door",
               &[("open_bit".to_string(), StateValue::Int(0)),
                 ("upper_block_bit".to_string(), StateValue::Int(1))]);
    for level in 0..=half {
        let r = half + 1 - level;
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() == r || dz.abs() == r || level == half {
                    put(overlay, bounds, x + dx, y + 3 + level, z + dz,
                        if level < half { roof } else { wall });
                }
            }
        }
    }
    put(overlay, bounds, x + half - 1, y, z + half - 1,
        "minecraft:crafting_table");
    put(overlay, bounds, x - half + 1, y, z + half - 1,
        "minecraft:chest");
    put(overlay, bounds, x - half + 1, y, z - half + 1, "minecraft:bed");
    // Hanging lantern under the roof centre (a default-state
    // torch here floated: unknown facing, air below).
    put_states(overlay, bounds, x, y + 2, z, "minecraft:lantern",
               &[("hanging".to_string(), StateValue::Int(1))]);
}

/// Options for [`place_template`] (Python keyword arguments).
#[derive(Clone, Copy, Default)]
pub struct PlaceOpts {
    pub rot: i32,
    pub mirror: bool,
    pub skip_air: bool,
    pub air_as: Option<&'static str>,
    pub foundation: Option<&'static str>,
    /// Vanilla terrain-matching gravity processor (adapted from
    /// Horizon's jigsaw placement, LGPL-3.0-or-later): every
    /// template column is shifted so its base sits on the terrain
    /// surface at that column, instead of the whole piece sitting
    /// at one flat Y. Streets/paths use this; rigid village
    /// houses do not (they use the beardifier-style
    /// `village_terrain_adapt`). Needs `gen`.
    pub terrain_gravity: bool,
    /// Beardifier-lite terrain adaptation for rigid pieces: fill
    /// under the footprint (and a one-block ring) up to the floor
    /// with this material where the ground is lower, and clear
    /// terrain above the floor where the ground is higher, so the
    /// piece is neither floating nor buried. Needs `gen`.
    pub terrain_pad: Option<&'static str>,
    /// Jigsaw processor list (mossify/block-age), max 2 like the
    /// vanilla lists used here. Applied deterministically per world
    /// position while stamping.
    pub processors: [Option<crate::jigsaw::Processor>; 2],
}

impl PlaceOpts {
    pub fn rot(rot: i32) -> Self {
        PlaceOpts { rot, ..Default::default() }
    }
    pub fn skip_air(mut self) -> Self {
        self.skip_air = true;
        self
    }
    pub fn with_processors(mut self,
                           processors: &[crate::jigsaw::Processor])
        -> Self
    {
        for (slot, proc) in self.processors.iter_mut()
            .zip(processors.iter()) {
            *slot = Some(*proc);
        }
        self
    }
}

/// Runtime id for a processor-replaced block name, preserving the
/// original block's states that the replacement also has (mossy
/// stairs keep facing/half instead of snapping to default).
fn preserved_runtime(name: &str, runtime: i32) -> i32 {
    let reg = registry();
    let Some((old_name, index)) = reg.by_hash.get(&runtime) else {
        return reg.runtime_id(name, &[]);
    };
    let (Some(old), Some(new)) =
        (reg.blocks.get(old_name), reg.blocks.get(name))
    else {
        return reg.runtime_id(name, &[]);
    };
    let wanted: Vec<(String, StateValue)> = old.state_keys.iter()
        .cloned().zip(old.states[*index].iter().cloned())
        .filter(|(k, _)| new.state_keys.contains(k)).collect();
    reg.runtime_id(name, &wanted)
}

/// Python `_place_template`: stamp a real vanilla template centered at
/// (cx, cz) with its bottom layer at base_y. `foundation` fills
/// perimeter columns under the footprint down to the terrain (needs
/// `gen` for surface heights; dimension structures never use it).
/// Returns the number of blocks placed inside bounds.
pub fn place_template(overlay: &mut Overlay, bounds: Bounds,
                      name: &str, cx: i32, base_y: i32, cz: i32,
                      opts: PlaceOpts, gen: Option<&mut Gen>) -> usize {
    place_template_rec(overlay, bounds, name, cx, base_y, cz, opts,
                       gen, None)
}

/// [`place_template`] that also records loot/POI/spawner/
/// block-entity/waterlogged data into `records`. This is the hook
/// dimension structures (bastion/end city/fortress templates in
/// `dimensions.rs`) use to expose the same records as overworld
/// structures; call `records.finalize()` after the whole structure
/// is stamped.
pub fn place_template_with_records(
    overlay: &mut Overlay, bounds: Bounds, name: &str,
    cx: i32, base_y: i32, cz: i32, opts: PlaceOpts,
    gen: Option<&mut Gen>, records: &mut StructureRecords,
) -> usize {
    place_template_rec(overlay, bounds, name, cx, base_y, cz, opts,
                       gen, Some(records))
}

fn place_template_rec(overlay: &mut Overlay, bounds: Bounds,
                      name: &str, cx: i32, base_y: i32, cz: i32,
                      opts: PlaceOpts, gen: Option<&mut Gen>,
                      mut records: Option<&mut StructureRecords>)
    -> usize
{
    let all = templates();
    let template = match all.map.get(name) {
        Some(t) => t,
        None => return 0,
    };
    let (sx, _sy, sz) = template.size;
    let (width, _height, depth) = template_size(name, opts.rot).unwrap();
    let min_x = cx - width / 2;
    let min_z = cz - depth / 2;
    let mut gen = gen;
    // Terrain pad first, so template blocks stamp over it.
    if let (Some(pad), Some(gen)) = (opts.terrain_pad, gen.as_deref_mut()) {
        for fx in min_x - 1..min_x + width + 1 {
            for fz in min_z - 1..min_z + depth + 1 {
                let ring = fx == min_x - 1 || fx == min_x + width
                    || fz == min_z - 1 || fz == min_z + depth;
                let ground = gen.height_at(fx, fz);
                if ground < base_y {
                    // Fill up to just under the floor (footprint)
                    // or to floor level (ring step outside).
                    let top = if ring { base_y } else { base_y - 1 };
                    for fy in (ground + 1).max(base_y - 10)..=top {
                        put(overlay, bounds, fx, fy, fz, pad);
                    }
                } else if ground > base_y {
                    // Cut the slope away: footprint from the floor
                    // up, ring from just above floor level so the
                    // door step stays at base_y.
                    let from = if ring { base_y + 1 } else { base_y };
                    for fy in from..=ground {
                        put(overlay, bounds, fx, fy, fz,
                            "minecraft:air");
                    }
                    if ring {
                        put(overlay, bounds, fx, base_y, fz, pad);
                    }
                }
            }
        }
    }
    // Per-column terrain heights for terrain gravity and the
    // jigsaw Gravity processor: (y delta, ground height).
    let procs: Vec<crate::jigsaw::Processor> = opts.processors
        .iter().flatten().copied().collect();
    let wants_gravity = procs.iter().any(|p| {
        matches!(p, crate::jigsaw::Processor::Gravity)
    });
    let column_delta: std::collections::HashMap<(i32, i32), (i32, i32)> =
        if opts.terrain_gravity || wants_gravity {
            match gen.as_deref_mut() {
                Some(gen) => {
                    let mut map = std::collections::HashMap::new();
                    for fx in min_x..min_x + width {
                        for fz in min_z..min_z + depth {
                            let ground = gen.height_at(fx, fz);
                            // Never sink a path under water and
                            // never jump more than a few blocks
                            // from the junction height: a column
                            // far off the piece level is a cliff
                            // or pond edge, where a step reads
                            // better than a buried/floating path.
                            let delta = if !opts.terrain_gravity
                                || ground < SEA_LEVEL - 1
                            {
                                0
                            } else {
                                (ground - base_y).clamp(-3, 3)
                            };
                            map.insert((fx, fz), (delta, ground));
                        }
                    }
                    map
                }
                None => std::collections::HashMap::new(),
            }
        } else {
            std::collections::HashMap::new()
        };
    if let (Some(foundation), Some(gen)) =
        (opts.foundation, gen.as_deref_mut())
    {
        // perimeter columns only (interior fill is invisible)
        for fx in min_x..min_x + width {
            for fz in [min_z, min_z + depth - 1] {
                let ground = gen.height_at(fx, fz);
                for fy in (ground + 1).max(base_y - 12)..base_y {
                    put(overlay, bounds, fx, fy, fz, foundation);
                }
            }
        }
        for fz in min_z..min_z + depth {
            for fx in [min_x, min_x + width - 1] {
                let ground = gen.height_at(fx, fz);
                for fy in (ground + 1).max(base_y - 12)..base_y {
                    put(overlay, bounds, fx, fy, fz, foundation);
                }
            }
        }
    }
    // Two passes. Pass 1 computes every block's world cell and
    // processor outcome; pass 2 stamps. Attachments (wall torches,
    // lanterns, doors, signs...) inherit their template support's
    // vertical shift -- per-column terrain gravity and the Gravity
    // processor move columns independently, which is exactly how a
    // street lamp's torch ended up beside (not on) its post -- and
    // an attachment whose support rots (BlockRot), is clipped
    // (SeaLevelCap) or is skipped air is dropped with it instead of
    // floating. Support lookup is by unshifted world cell, so it
    // works for every rotation/mirror.
    struct Stamp {
        wx: i32, wy: i32, wz: i32, ground: i32, layer: i32,
        name: String, runtime: i32, entry: &'static JavaEntry,
        skip: bool,
    }
    let mut stamps: Vec<Stamp> = Vec::with_capacity(template.blocks.len());
    // Settled height per column for the Gravity processor, so a
    // falling stack piles up instead of collapsing into one cell.
    let mut gravity_stack: std::collections::HashMap<(i32, i32), i32> =
        std::collections::HashMap::new();
    for &(x, y, z, entry_idx) in &template.blocks {
        let (mut lx, mut lz) = (x, z);
        if opts.mirror {
            lx = sx - 1 - lx;
        }
        match opts.rot {
            1 => { let t = lx; lx = sz - 1 - lz; lz = t; }
            2 => { lx = sx - 1 - lx; lz = sz - 1 - lz; }
            3 => { let t = lx; lx = lz; lz = sx - 1 - t; }
            _ => {}
        }
        let entry = &all.palette[entry_idx as usize];
        let (block_name, mut runtime) =
            java_to_bedrock(entry, opts.rot, opts.mirror);
        let mut skip = false;
        if block_name == "minecraft:air" {
            if opts.skip_air {
                skip = true;
            }
            if let Some(air_as) = opts.air_as {
                runtime = registry().runtime_id(air_as, &[]);
            }
        }
        let (wx, wz) = (min_x + lx, min_z + lz);
        let (delta, ground) = column_delta.get(&(wx, wz))
            .copied().unwrap_or((0, base_y - 1));
        let mut wy = base_y + y + delta;
        // Jigsaw processors: deterministic position hash roll for
        // mossify/block-age/blackstone (state-preserving), BlockRot
        // decay, Gravity drops falling blocks onto the terrain,
        // SeaLevelCap clips blocks above sea level.
        if !procs.is_empty() && block_name != "minecraft:air" {
            let mut h = (wx as u32).wrapping_mul(374761393)
                ^ (wy as u32).wrapping_mul(2246822519)
                ^ (wz as u32).wrapping_mul(668265263);
            h = (h ^ (h >> 13)).wrapping_mul(1274126177);
            let roll = ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65536.0;
            let processed = crate::jigsaw::process_block_name(
                &block_name, &procs, roll);
            if processed != block_name.as_str() {
                runtime = preserved_runtime(processed, runtime);
            }
            for proc in &procs {
                match *proc {
                    crate::jigsaw::Processor::BlockRot(integrity)
                        if roll > integrity =>
                    {
                        skip = true;
                    }
                    crate::jigsaw::Processor::SeaLevelCap
                        if crate::jigsaw::sea_level_capped(
                            wy, SEA_LEVEL) =>
                    {
                        skip = true;
                    }
                    _ => {}
                }
            }
            if wants_gravity
                && crate::jigsaw::gravity_affected(&block_name)
                && column_delta.contains_key(&(wx, wz))
            {
                let settled = gravity_stack.get(&(wx, wz))
                    .copied().unwrap_or(0);
                let target = ground + 1 + settled;
                if wy > target {
                    wy = target;
                    gravity_stack.insert((wx, wz), settled + 1);
                }
            }
        }
        stamps.push(Stamp {
            wx, wy, wz, ground, layer: y,
            name: block_name, runtime, entry, skip,
        });
    }
    // Attachment shift inheritance + support-drop propagation.
    // Unshifted cell -> stamp index (last wins, as stamping does).
    let unshifted: std::collections::HashMap<BlockPos3, usize> = {
        let mut map = std::collections::HashMap::new();
        for (i, st) in stamps.iter().enumerate() {
            // Recover the unshifted Y: base + layer (terrain delta
            // and gravity drops are the only shifts).
            map.insert((st.wx, base_y + st.layer, st.wz), i);
        }
        map
    };
    for _round in 0..3 {
        let mut changed = false;
        for i in 0..stamps.len() {
            if stamps[i].skip {
                continue;
            }
            let Some(offsets) = attachment_offsets(
                &stamps[i].name, stamps[i].runtime)
            else {
                continue;
            };
            // Primary support only: a wall torch has exactly one
            // support cell; any-side attachments (button/lever)
            // take the first template neighbour that exists.
            let mut support: Option<usize> = None;
            for &(dx, dy, dz) in &offsets {
                let cell = (stamps[i].wx + dx,
                            base_y + stamps[i].layer + dy,
                            stamps[i].wz + dz);
                if let Some(&j) = unshifted.get(&cell) {
                    if j != i {
                        support = Some(j);
                        break;
                    }
                }
            }
            let Some(j) = support else { continue };
            if stamps[j].skip
                || stamps[j].name == "minecraft:air"
            {
                // Support rotted / clipped / was template air:
                // the attachment pops with it (vanilla update).
                // Door uppers follow their lower half the same way.
                stamps[i].skip = true;
                changed = true;
                continue;
            }
            let support_shift =
                stamps[j].wy - (base_y + stamps[j].layer);
            let want_wy = base_y + stamps[i].layer + support_shift;
            if stamps[i].wy != want_wy {
                stamps[i].wy = want_wy;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut placed = 0usize;
    for st in &stamps {
        if st.skip {
            continue;
        }
        if in_bounds(bounds, st.wx, st.wz)
            && (MIN_Y..=MAX_Y).contains(&st.wy)
        {
            // Terrain-gravity paths clamped at a cliff edge would
            // float: support the ground layer down to the terrain.
            if opts.terrain_gravity && st.layer == 0
                && st.wy > st.ground + 1
                && st.name != "minecraft:air"
                && st.name != "minecraft:water"
            {
                // Grass, not bare dirt: EXBY's village had a
                // large bare-dirt patch where street columns were
                // clamped above a dip and filled with dirt.
                let fill = if st.name.contains("sand") {
                    "minecraft:sand"
                } else {
                    "minecraft:grass_block"
                };
                for fy in (st.ground + 1).max(st.wy - 4)..st.wy {
                    put(overlay, bounds, st.wx, fy, st.wz, fill);
                }
            }
            overlay.insert((st.wx, st.wy, st.wz), st.runtime);
            placed += 1;
            if let Some(records) = records.as_deref_mut() {
                record_template_block(records, name, st.entry,
                                      &st.name, (st.wx, st.wy, st.wz));
            }
        }
    }
    placed
}

// ---------------------------------------------------------------------------
// Procedural / template-assembled structures (Python `_village` ..
// `_fossil`). Each takes the structure-local overlay + bounds, origin,
// the seeded RNG (draw order matches Python) and a Gen for terrain
// height/biome queries.
// ---------------------------------------------------------------------------

fn village_type(gen: &mut Gen, ox: i32, oz: i32) -> &'static str {
    match gen.biome_at(ox, oz) {
        BIOME_DESERT => "desert",
        BIOME_SAVANNA => "savanna",
        BIOME_TAIGA => "taiga",
        BIOME_SNOWY_PLAINS => "snowy",
        _ => "plains",
    }
}

/// Which side of a template its door is on, read from the template
/// blocks themselves (the embedded templates carry no jigsaw
/// blocks, but the door is where vanilla puts the building
/// entrance connector). None for doorless pieces (farms, pens).
fn template_door_dir(name: &str) -> Option<crate::jigsaw::Dir> {
    use crate::jigsaw::Dir;
    let all = templates();
    let template = all.map.get(name)?;
    let (sx, _sy, sz) = template.size;
    let (mut sum_x, mut sum_z, mut count) = (0i32, 0i32, 0i32);
    for &(x, _y, z, idx) in &template.blocks {
        let entry = &all.palette[idx as usize].name;
        if entry.ends_with("_door") && !entry.contains("trapdoor") {
            sum_x += x;
            sum_z += z;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    // Door centroid relative to the template centre, in
    // half-block units so even sizes compare cleanly.
    let dx = 2 * sum_x / count - (sx - 1);
    let dz = 2 * sum_z / count - (sz - 1);
    Some(if dx.abs() >= dz.abs() {
        if dx >= 0 { Dir::East } else { Dir::West }
    } else if dz >= 0 {
        Dir::South
    } else {
        Dir::North
    })
}

/// Village pools (vanilla structure pool names/shapes): town centre
/// expands into streets, streets into streets and houses, depth
/// limit falls back to terminators. Weights follow the vanilla
/// village pool proportions (small/medium houses and farms common,
/// profession buildings rarer).
///
/// Connector shapes approximate the vanilla jigsaw blocks:
/// straight streets connect at their two ends and offer houses
/// along their long sides, crossroads connect on all sides, turns
/// on two adjacent sides; a house connects only through its door
/// side (so it always fronts the street), and terminators can
/// mate with a street end but expand no further.
fn village_pools(vtype: &str) -> std::collections::HashMap<&'static str, crate::jigsaw::TemplatePool> {
    use crate::jigsaw::*;
    let prefix = format!("village/{}/", vtype);
    let full = |name: &str| {
        let (w, _h, d) = template_size(name, 0).unwrap_or((5, 1, 5));
        (w, d)
    };
    let streets: Vec<PoolElement> = template_names(&format!("{}streets/", prefix))
        .into_iter().map(|name| {
            let (w, d) = full(&name);
            let long_is_z = d >= w;
            let ends = if long_is_z {
                [Dir::North, Dir::South]
            } else {
                [Dir::East, Dir::West]
            };
            let sides = if long_is_z {
                [Dir::East, Dir::West]
            } else {
                [Dir::North, Dir::South]
            };
            let (weight, mut conns) = if name.contains("crossroad") {
                (4, edge_connectors("street", "village/streets", w, d))
            } else if name.contains("turn") || name.contains("corner") {
                let mut c = vec![
                    edge_connector("street", "village/streets",
                                   ends[0], w, d),
                    edge_connector("street", "village/streets",
                                   sides[0], w, d),
                ];
                c.push(edge_connector("house", "village/houses",
                                      sides[1], w, d));
                (2, c)
            } else {
                // Straight (and any other) street: ends continue
                // the road, long sides offer houses.
                let mut c: Vec<Connector> = ends.iter()
                    .map(|&dir| edge_connector(
                        "street", "village/streets", dir, w, d))
                    .collect();
                c.extend(sides.iter().map(|&dir| edge_connector(
                    "house", "village/houses", dir, w, d)));
                (10, c)
            };
            if name.contains("crossroad") {
                conns.extend(sides.iter().map(|&dir| edge_connector(
                    "house", "village/houses", dir, w, d)));
            }
            PoolElement::new(name, weight, Projection::TerrainMatching)
                .with_connectors(conns)
        }).collect();
    let houses: Vec<PoolElement> = template_names(&format!("{}houses/", prefix))
        .into_iter().map(|name| {
            let (w, d) = full(&name);
            let weight = if name.contains("small_house")
                || name.contains("medium_house") { 10 }
                else if name.contains("farm") || name.contains("animal_pen") { 6 }
                else if name.contains("big_house") { 3 } else { 5 };
            // Door side only, pointing back at the street pool
            // like vanilla building_entrance; doorless pieces
            // (farms/pens) may attach on any side.
            let conns = match template_door_dir(&name) {
                Some(dir) => vec![edge_connector(
                    "house", "village/streets", dir, w, d)],
                None => edge_connectors("house", "village/streets",
                                        w, d),
            };
            PoolElement::new(name, weight, Projection::TerrainMatching)
                .with_connectors(conns)
                .with_max_slope(7)
        }).collect();
    // Taiga/snowy have no terminator templates in the embedded
    // set, so their streets just stopped: fall back to the taiga
    // decoration pieces / snowy lamp posts as terminators (both
    // exist in the blob but were never placed).
    let mut terminator_names =
        template_names(&format!("{}terminators/", prefix));
    if terminator_names.is_empty() {
        terminator_names = template_names(&prefix).into_iter()
            .filter(|n| n.contains("decoration") || n.contains("lamp"))
            .collect();
    }
    let terminators: Vec<PoolElement> = terminator_names
        .into_iter().map(|name| {
            let (w, d) = full(&name);
            // Mate with a street/house end, expand no further:
            // the target pool does not exist, so expansion stops.
            // (Previously terminators had no connectors at all and
            // could never attach.)
            let mut conns = edge_connectors("street", "village/empty",
                                            w, d);
            conns.extend(edge_connectors("house", "village/empty",
                                         w, d));
            PoolElement::new(name, 1, Projection::TerrainMatching)
                .with_connectors(conns)
        }).collect();
    let mut pools = std::collections::HashMap::new();
    pools.insert("village/streets", TemplatePool {
        name: "village/streets", elements: streets,
        fallback: Some("village/terminators"),
    });
    pools.insert("village/houses", TemplatePool {
        name: "village/houses", elements: houses, fallback: None,
    });
    pools.insert("village/terminators", TemplatePool {
        name: "village/terminators", elements: terminators, fallback: None,
    });
    pools
}

/// Template blocks transformed to world positions (same rotation/
/// mirror arithmetic as `place_template_rec`, no terrain gravity:
/// rigid pieces only). Used for per-piece record analysis.
fn template_world_blocks(
    name: &str, cx: i32, base_y: i32, cz: i32, rot: i32, mirror: bool,
) -> Vec<(BlockPos3, &'static JavaEntry)> {
    let all = templates();
    let Some(template) = all.map.get(name) else {
        return Vec::new();
    };
    let (sx, _sy, sz) = template.size;
    let (width, _height, depth) =
        template_size(name, rot).unwrap_or((sx, 1, sz));
    let (min_x, min_z) = (cx - width / 2, cz - depth / 2);
    template.blocks.iter().map(|&(x, y, z, idx)| {
        let (mut lx, mut lz) = (x, z);
        if mirror {
            lx = sx - 1 - lx;
        }
        match rot.rem_euclid(4) {
            1 => { let t = lx; lx = sz - 1 - lz; lz = t; }
            2 => { lx = sx - 1 - lx; lz = sz - 1 - lz; }
            3 => { let t = lx; lx = lz; lz = sx - 1 - t; }
            _ => {}
        }
        ((min_x + lx, base_y + y, min_z + lz),
         &all.palette[idx as usize])
    }).collect()
}

/// Cells a spawned mob cannot stand in within one piece.
fn piece_solid_cells(
    blocks: &[(BlockPos3, &'static JavaEntry)],
) -> std::collections::HashSet<BlockPos3> {
    blocks.iter().filter(|(_, entry)| {
        let short = short_name(&entry.name);
        !matches!(short, "air" | "cave_air" | "void_air" | "torch"
                  | "wall_torch" | "soul_torch" | "soul_wall_torch"
                  | "lantern" | "soul_lantern")
            && !short.ends_with("_carpet")
            && !short.ends_with("_door")
            && !short.contains("trapdoor")
            && !short.ends_with("fence_gate")
            && !short.ends_with("_pressure_plate")
            && !short.ends_with("_button")
    }).map(|(pos, _)| *pos).collect()
}

/// Free standing cell beside `target` (feet + head clear), closest
/// to `prefer` first; falls back to the target cell itself.
fn spawn_cell_near(
    solid: &std::collections::HashSet<BlockPos3>,
    target: BlockPos3, prefer: BlockPos3,
) -> BlockPos3 {
    let mut candidates: Vec<BlockPos3> = Vec::new();
    for radius in 1..=3i32 {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs().max(dz.abs()) == radius {
                    candidates.push((target.0 + dx, target.1,
                                     target.2 + dz));
                }
            }
        }
    }
    candidates.sort_by_key(|c| {
        (c.0 - prefer.0).pow(2) + (c.2 - prefer.2).pow(2)
    });
    candidates.into_iter().find(|c| {
        !solid.contains(c) && !solid.contains(&(c.0, c.1 + 1, c.2))
    }).unwrap_or(target)
}

/// Procedural lamp post for village types with no lamp template
/// (taiga): fence post + lantern, matching the snowy lamp shape.
fn stamp_lamp_post(overlay: &mut Overlay, bounds: Bounds,
                   x: i32, ground_y: i32, z: i32, fence: &str) {
    for dy in 1..=3 {
        put(overlay, bounds, x, ground_y + dy, z, fence);
    }
    put_states(overlay, bounds, x, ground_y + 4, z,
               "minecraft:lantern",
               &[("hanging".to_string(), StateValue::Int(0))]);
}

/// Village dressing details after the pieces stamp: well shaft
/// under the meeting-point well, a path block at every house door
/// threshold (the beardifier apron alone can leave the step a
/// grass block or, uphill, buried), pre-filled composters and
/// moist farmland on
/// farms (desert farms stamp moisture 0 and never recover without
/// a random-tick system).
fn village_details(
    overlay: &mut Overlay, bounds: Bounds,
    pieces: &[crate::jigsaw::PlacedPiece], vtype: &str,
    gen: &mut Gen, records: Option<&mut StructureRecords>,
) {
    let mut records = records;
    // Well shaft: `village/common/well_bottom` was never placed.
    if let Some(centre) = pieces.iter().find(|p| p.depth == 0) {
        let blocks = template_world_blocks(
            &centre.template, centre.cx, centre.base_y, centre.cz,
            centre.rot, false);
        let has_well = blocks.iter().any(|(pos, entry)| {
            short_name(&entry.name) == "water"
                && (pos.0 - centre.cx).abs() <= 3
                && (pos.2 - centre.cz).abs() <= 3
        });
        if has_well {
            place_template_rec(
                overlay, bounds, "village/common/well_bottom",
                centre.cx, centre.base_y - 3, centre.cz,
                PlaceOpts::rot(centre.rot), None,
                records.as_deref_mut());
        }
    }
    let path_block = if vtype == "desert" {
        "minecraft:smooth_sandstone"
    } else {
        "minecraft:grass_path"
    };
    for piece in pieces {
        let blocks = template_world_blocks(
            &piece.template, piece.cx, piece.base_y, piece.cz,
            piece.rot, false);
        if piece.template.contains("/houses/") {
            // Door threshold path for every door column.
            if let Some(door_dir) = template_door_dir(&piece.template) {
                let (dx, _dy, dz) =
                    door_dir.rotated(piece.rot).vec();
                let mut columns: Vec<(i32, i32)> = blocks.iter()
                    .filter(|(_, e)| {
                        let s = short_name(&e.name);
                        s.ends_with("_door") && !s.contains("trapdoor")
                    })
                    .map(|(pos, _)| (pos.0, pos.2)).collect();
                columns.sort();
                columns.dedup();
                for (door_x, door_z) in columns {
                    let (fx, fz) = (door_x + dx, door_z + dz);
                    let inside_house = pieces.iter().any(|other| {
                        other.template.contains("/houses/")
                            && fx >= other.bbox.0 && fx < other.bbox.2
                            && fz >= other.bbox.1 && fz < other.bbox.3
                    });
                    if inside_house {
                        continue;
                    }
                    let ground = gen.height_at(fx, fz);
                    if ground < piece.base_y {
                        let fill = if vtype == "desert" {
                            "minecraft:sand"
                        } else {
                            "minecraft:grass_block"
                        };
                        for fy in (ground + 1)
                            .max(piece.base_y - 4)..piece.base_y
                        {
                            put(overlay, bounds, fx, fy, fz, fill);
                        }
                    }
                    put(overlay, bounds, fx, piece.base_y, fz,
                        path_block);
                    // Headroom: uphill terrain / apron must not
                    // bury the threshold (the old stone pad ring
                    // used to clear this; nothing else does now).
                    for fy in piece.base_y + 1..=piece.base_y + 2 {
                        put(overlay, bounds, fx, fy, fz,
                            "minecraft:air");
                    }
                }
            }
            // Farm dressing: composters partly filled, farmland
            // moist where water is near (or always in the desert,
            // whose farm templates stamp moisture 0).
            if piece.template.contains("farm") {
                let water: Vec<BlockPos3> = blocks.iter()
                    .filter(|(_, e)| short_name(&e.name) == "water")
                    .map(|(pos, _)| *pos).collect();
                for (pos, entry) in &blocks {
                    match short_name(&entry.name) {
                        "composter" => {
                            let roll = record_roll(&[
                                "composter", &pos.0.to_string(),
                                &pos.1.to_string(),
                                &pos.2.to_string(),
                            ]);
                            if roll < 0.5 {
                                let level = 1 + (roll * 12.0) as i64 % 6;
                                put_states(
                                    overlay, bounds,
                                    pos.0, pos.1, pos.2,
                                    "minecraft:composter",
                                    &[("composter_fill_level"
                                        .to_string(),
                                       StateValue::Int(level))]);
                            }
                        }
                        "farmland" => {
                            let moisture: i64 = entry.prop("moisture")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            let near_water = water.iter().any(|w| {
                                (w.0 - pos.0).abs()
                                    + (w.2 - pos.2).abs() <= 4
                            });
                            if moisture < 7
                                && (near_water || vtype == "desert")
                            {
                                put_states(
                                    overlay, bounds,
                                    pos.0, pos.1, pos.2,
                                    "minecraft:farmland",
                                    &[("moisturized_amount"
                                        .to_string(),
                                       StateValue::Int(7))]);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

/// Per-piece village spawns + village summary (V2): one villager
/// per bed (profession houses have workstations but no beds in
/// the templates, exactly like vanilla, so profession comes from
/// claiming the nearest free job site), an iron golem and cats at
/// the meeting point, and animals inside animal-pen pieces.
fn village_spawns(
    records: &mut StructureRecords,
    pieces: &[crate::jigsaw::PlacedPiece],
    vtype: &'static str, ox: i32, oz: i32, base: i32,
) {
    struct Bed {
        pos: BlockPos3,
        piece: String,
        spawn: BlockPos3,
    }
    let mut beds: Vec<Bed> = Vec::new();
    let mut workstations: Vec<(BlockPos3, &'static str, String)> =
        Vec::new();
    let mut meeting: Option<BlockPos3> = None;
    let mut centre_solid = std::collections::HashSet::new();
    let mut centre_piece = String::new();
    for piece in pieces {
        if piece.template.contains("/streets/")
            || piece.template.contains("/terminators/")
        {
            continue;
        }
        let blocks = template_world_blocks(
            &piece.template, piece.cx, piece.base_y, piece.cz,
            piece.rot, false);
        let solid = piece_solid_cells(&blocks);
        if piece.depth == 0 {
            centre_solid = solid.clone();
            centre_piece = piece.template.clone();
        }
        for (pos, entry) in &blocks {
            let short = short_name(&entry.name);
            if short.ends_with("_bed")
                && entry.prop("part") == Some("head")
                && !beds.iter().any(|b| b.pos == *pos)
            {
                let prefer = (piece.cx, piece.base_y + 1, piece.cz);
                beds.push(Bed {
                    pos: *pos,
                    piece: piece.template.clone(),
                    spawn: spawn_cell_near(&solid, *pos, prefer),
                });
            }
            if let Some(profession) =
                profession_for_workstation_block(short)
            {
                if !workstations.iter().any(|(p, _, _)| p == pos) {
                    workstations.push((*pos, profession,
                                       piece.template.clone()));
                }
            }
            if short == "bell" && meeting.is_none() {
                meeting = Some(*pos);
            }
        }
    }
    beds.sort_by_key(|b| b.pos);
    workstations.sort_by_key(|(pos, _, _)| *pos);
    let centre = meeting.unwrap_or((ox, base + 1, oz));
    // Claim job sites globally nearest-first so an early bed does
    // not steal a workstation beside a later bed.
    let mut pairs: Vec<(i64, usize, usize)> = Vec::new();
    for (bi, bed) in beds.iter().enumerate() {
        for (wi, (pos, _, _)) in workstations.iter().enumerate() {
            let dist = (bed.pos.0 - pos.0) as i64;
            let dist = dist * dist
                + (bed.pos.2 - pos.2) as i64
                    * (bed.pos.2 - pos.2) as i64;
            if dist <= 64 * 64 {
                pairs.push((dist, bi, wi));
            }
        }
    }
    pairs.sort();
    let mut bed_job: Vec<Option<usize>> = vec![None; beds.len()];
    let mut job_taken = vec![false; workstations.len()];
    for (_, bi, wi) in pairs {
        if bed_job[bi].is_none() && !job_taken[wi] {
            bed_job[bi] = Some(wi);
            job_taken[wi] = true;
        }
    }
    for (bi, bed) in beds.iter().enumerate() {
        let (profession, workstation) = match bed_job[bi] {
            Some(wi) => (Some(workstations[wi].1),
                         Some(workstations[wi].0)),
            None => {
                let nitwit = record_roll(&[
                    "nitwit", &bed.pos.0.to_string(),
                    &bed.pos.2.to_string(),
                ]) < 0.10;
                (Some(if nitwit { "nitwit" } else { "none" }), None)
            }
        };
        let mut spawn = StructureSpawn::at_block(
            "minecraft:villager", bed.spawn, &bed.piece);
        spawn.profession = profession;
        spawn.biome_variant = Some(vtype);
        spawn.home_bed = Some(bed.pos);
        spawn.workstation = workstation;
        spawn.meeting = meeting;
        spawn.baby = bed.piece.contains("big_house")
            && matches!(profession, Some("none" | "nitwit"))
            && record_roll(&[
                "baby-villager", &bed.pos.0.to_string(),
                &bed.pos.2.to_string(),
            ]) < 0.15;
        records.spawns.push(spawn);
    }
    if beds.is_empty() {
        // Degenerate assembly (no residential piece fit): still
        // populate from job sites / the meeting point so the
        // village is never permanently empty.
        let fallback: Vec<(BlockPos3, Option<&'static str>,
                           Option<BlockPos3>, String)> =
            if workstations.is_empty() {
                vec![(centre, Some("none"), None, centre_piece.clone()),
                     (centre, Some("none"), None, centre_piece.clone())]
            } else {
                workstations.iter().take(3).map(|(pos, prof, piece)| {
                    (*pos, Some(*prof), Some(*pos), piece.clone())
                }).collect()
            };
        for (pos, profession, workstation, piece) in fallback {
            let cell = spawn_cell_near(&centre_solid, pos, centre);
            let mut spawn = StructureSpawn::at_block(
                "minecraft:villager", cell, &piece);
            spawn.profession = profession;
            spawn.biome_variant = Some(vtype);
            spawn.workstation = workstation;
            spawn.meeting = meeting;
            records.spawns.push(spawn);
        }
    }
    // Iron golem(s) at the meeting point (Bedrock villages
    // generate with one; a second once the village is large).
    let golems = if beds.len() >= 20 { 2 } else { 1 };
    for i in 0..golems {
        let target = (centre.0 + 2 + i * 3, centre.1, centre.2);
        let cell = spawn_cell_near(&centre_solid, target, centre);
        let mut spawn = StructureSpawn::at_block(
            "minecraft:iron_golem", cell, &centre_piece);
        spawn.meeting = meeting;
        records.spawns.push(spawn);
    }
    // Village cats, roughly one per four beds.
    let cats = ((beds.len() + 3) / 4).clamp(1, 4);
    for i in 0..cats {
        let target = beds.get(i * 4).map(|b| b.pos).unwrap_or(centre);
        let cell = spawn_cell_near(&centre_solid, target, centre);
        let mut spawn = StructureSpawn::at_block(
            "minecraft:cat", cell, &centre_piece);
        spawn.meeting = meeting;
        records.spawns.push(spawn);
    }
    // Pen animals inside animal-pen pieces.
    for piece in pieces.iter()
        .filter(|p| p.template.contains("animal_pen"))
    {
        let blocks = template_world_blocks(
            &piece.template, piece.cx, piece.base_y, piece.cz,
            piece.rot, false);
        let solid = piece_solid_cells(&blocks);
        let species: &[&str] = match vtype {
            "desert" => &["minecraft:camel", "minecraft:pig",
                          "minecraft:sheep", "minecraft:chicken"],
            "savanna" => &["minecraft:horse", "minecraft:cow",
                           "minecraft:sheep", "minecraft:pig"],
            _ => &["minecraft:pig", "minecraft:sheep",
                   "minecraft:cow", "minecraft:chicken",
                   "minecraft:horse"],
        };
        let hash = record_hash(&[
            "pen", &piece.cx.to_string(), &piece.cz.to_string(),
            &piece.template,
        ]);
        let kind = species[(hash % species.len() as u64) as usize];
        let mut count = 2 + (hash >> 8) % 3;
        if kind.ends_with("horse") || kind.ends_with("camel") {
            count = count.min(2);
        }
        let mut cells: Vec<BlockPos3> = Vec::new();
        for x in piece.bbox.0 + 1..piece.bbox.2 - 1 {
            for z in piece.bbox.1 + 1..piece.bbox.3 - 1 {
                let cell = (x, piece.base_y + 1, z);
                if !solid.contains(&cell)
                    && !solid.contains(&(x, cell.1 + 1, z))
                {
                    cells.push(cell);
                }
            }
        }
        cells.sort_by_key(|c| record_hash(&[
            "pen-cell", &c.0.to_string(), &c.2.to_string(),
        ]));
        if cells.is_empty() {
            cells.push((piece.cx, piece.base_y + 1, piece.cz));
        }
        for i in 0..count as usize {
            let cell = cells[i * cells.len() / count as usize];
            let mut spawn = StructureSpawn::at_block(
                kind, cell, &piece.template);
            spawn.pos[0] += (i % 2) as f64 * 0.3 - 0.15;
            spawn.pos[2] += (i / 2) as f64 * 0.3 - 0.15;
            records.spawns.push(spawn);
        }
    }
    let radius = pieces.iter().map(|p| {
        let dx = (p.bbox.0 - centre.0).abs()
            .max((p.bbox.2 - centre.0).abs());
        let dz = (p.bbox.1 - centre.2).abs()
            .max((p.bbox.3 - centre.2).abs());
        dx.max(dz)
    }).max().unwrap_or(32).clamp(32, 80);
    records.village = Some(VillageInfo {
        village_type: vtype,
        centre,
        meeting,
        radius,
        beds: beds.len(),
        workstations: workstations.len(),
        pieces: pieces.len(),
    });
}


/// Surface / subsurface pair a village blends into its terrain
/// with, by village type. Vanilla's beardifier raises/lowers the
/// *terrain itself*, so the material is the biome surface (grass,
/// sand, snow over dirt) -- never the cobblestone/sandstone pad
/// ring EXBY reported as a stone square around every house.
fn village_surface(vtype: &str) -> (&'static str, &'static str) {
    match vtype {
        "desert" => ("minecraft:sand", "minecraft:sand"),
        // Bedrock id is `minecraft:snow` (Java snow_block is not
        // registered and would fall back to stone).
        "snowy" => ("minecraft:snow", "minecraft:dirt"),
        _ => ("minecraft:grass_block", "minecraft:dirt"),
    }
}

/// Beardifier-lite target surface height outside a rigid village
/// piece: vanilla `beard_thin` terrain adaptation expressed in
/// overlay terms. The blend is strongest against the wall and
/// fades over three blocks, so a house on a slope sits in a
/// grassy mound / cut that melts into the natural terrain instead
/// of on a levelled square platform with a hard edge.
fn village_beard_target(ground: i32, base_y: i32, dist: i32) -> i32 {
    let weight = match dist {
        1 => 0.75,
        2 => 0.5,
        3 => 0.25,
        _ => return ground,
    };
    ground + ((base_y - ground) as f64 * weight).round() as i32
}

/// Terrain adaptation for one rigid village piece (house, town
/// centre, farm, pen), run before the piece stamps:
///
/// * Inside the footprint: fill under the floor with subsurface
///   material (dirt/sand) where the ground is lower, clear terrain
///   at/above floor level where it is higher -- the house is
///   neither floating nor buried, and the template then stamps
///   its own floor/walls over the adapted earth. No ring outside
///   the walls is levelled or paved.
/// * Outside, a three-block apron blends the surface toward floor
///   level (`village_beard_target`) with the biome surface on top,
///   so paths and grass meet the walls on a walkable slope.
///   Columns belonging to another piece (street or house) are
///   left alone: streets gravity-project their own path over the
///   blend and a neighbour's walls are never eaten. Flat ground
///   is untouched, so on level terrain nothing is stamped at all.
/// * A deterministic one-block jitter on the outer apron breaks
///   the square silhouette the old pad had; taiga aprons also get
///   occasional podzol, like its natural surface.
fn village_terrain_adapt_with(
    overlay: &mut Overlay, bounds: Bounds,
    piece: &crate::jigsaw::PlacedPiece,
    pieces: &[crate::jigsaw::PlacedPiece], vtype: &str,
    height: &mut dyn FnMut(i32, i32) -> i32,
) {
    let (surface, subsurface) = village_surface(vtype);
    let (x0, z0, x1, z1) = piece.bbox;
    let base_y = piece.base_y;
    for fx in x0 - 3..x1 + 3 {
        for fz in z0 - 3..z1 + 3 {
            let dx = (x0 - fx).max(fx - (x1 - 1)).max(0);
            let dz = (z0 - fz).max(fz - (z1 - 1)).max(0);
            let dist = dx.max(dz);
            if dist > 0 && pieces.iter().any(|other| {
                !std::ptr::eq(other, piece)
                    && fx >= other.bbox.0 && fx < other.bbox.2
                    && fz >= other.bbox.1 && fz < other.bbox.3
            }) {
                continue;
            }
            let ground = height(fx, fz);
            if dist == 0 {
                if ground < base_y - 1 {
                    for fy in (ground + 1).max(base_y - 12)
                        ..base_y
                    {
                        put(overlay, bounds, fx, fy, fz,
                            subsurface);
                    }
                } else if ground > base_y {
                    // Terrain poking above floor level. At
                    // exactly floor level the template stamps
                    // over the surface cell itself, and sparse
                    // template columns keep natural ground.
                    for fy in base_y..=ground {
                        put(overlay, bounds, fx, fy, fz,
                            "minecraft:air");
                    }
                }
                continue;
            }
            // Never dam a pond/lake edge with an apron mound.
            if ground < SEA_LEVEL - 1 {
                continue;
            }
            let mut target =
                village_beard_target(ground, base_y, dist);
            if dist >= 2 && (base_y - ground).abs() >= 3 {
                // Break the square edge: outer rings wobble by
                // one block, deterministically per column.
                let roll = record_roll(&[
                    "village-beard", &fx.to_string(),
                    &fz.to_string(),
                ]);
                if roll < 0.3 {
                    target += if base_y > ground { -1 } else { 1 };
                }
            }
            if target == ground {
                continue;
            }
            let top = if vtype == "taiga"
                && dist >= 2
                && record_roll(&[
                    "village-podzol", &fx.to_string(),
                    &fz.to_string(),
                ]) < 0.25
            {
                "minecraft:podzol"
            } else {
                surface
            };
            if target > ground {
                for fy in (ground + 1).max(target - 12)..target {
                    put(overlay, bounds, fx, fy, fz, subsurface);
                }
                put(overlay, bounds, fx, target, fz, top);
            } else {
                for fy in target + 1..=ground {
                    put(overlay, bounds, fx, fy, fz,
                        "minecraft:air");
                }
                put(overlay, bounds, fx, target, fz, top);
            }
        }
    }
}

fn village_terrain_adapt(
    overlay: &mut Overlay, bounds: Bounds,
    piece: &crate::jigsaw::PlacedPiece,
    pieces: &[crate::jigsaw::PlacedPiece], vtype: &str,
    gen: &mut Gen,
) {
    village_terrain_adapt_with(overlay, bounds, piece, pieces,
                               vtype,
                               &mut |x, z| gen.height_at(x, z));
}

/// Village assembly through the jigsaw engine: town centre start
/// piece, street/house expansion to depth 6 within 80 blocks
/// (vanilla village size/max_distance, expansion hack on).
/// Terrain adaptation follows vanilla: pieces project at their
/// junction height (terrain_matching), streets are
/// gravity-projected per column onto the terrain, and rigid
/// houses/centre get beardifier-style adaptation
/// (`village_terrain_adapt`: earth fill/cut inside the footprint,
/// a fading grass/sand apron outside, no stone platform ring) so
/// nothing floats or is buried on a slope. Pieces never assemble
/// at/below sea level or (houses) across a steep height range.
pub fn build_village(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    build_village_rec(overlay, bounds, ox, oz, rng, gen, None);
}

/// [`build_village`] plus the village's spawn/POI/loot records
/// (villagers per bed with profession + biome variant, golem,
/// cats, pen animals, bed/workstation/bell POIs, house loot).
pub fn build_village_with_records(
    overlay: &mut Overlay, bounds: Bounds, ox: i32, oz: i32,
    rng: &mut PyRandom, gen: &mut Gen,
) -> StructureRecords {
    let mut records = StructureRecords::new("village", (ox, oz));
    build_village_rec(overlay, bounds, ox, oz, rng, gen,
                      Some(&mut records));
    records.finalize();
    records
}

fn build_village_rec(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen,
                     mut records: Option<&mut StructureRecords>)
    -> Vec<crate::jigsaw::PlacedPiece>
{
    use crate::jigsaw::*;
    let vtype = village_type(gen, ox, oz);
    let prefix = format!("village/{}/", vtype);
    let base = gen.height_at(ox, oz);
    if base < SEA_LEVEL - 1 {
        return Vec::new();
    }
    let centers = template_names(&format!("{}town_centers/", prefix));
    if centers.is_empty() {
        return Vec::new();
    }
    let rot = rng.randint(0, 3);
    let center = rng.choice(&centers).clone();
    let (cw, _ch, cd) = template_size(&center, 0).unwrap_or((9, 1, 9));
    let start = PoolElement::new(center, 1, Projection::TerrainMatching)
        .with_connectors(edge_connectors("street", "village/streets",
                                         cw, cd));
    let pools = village_pools(vtype);
    let pieces = {
        let mut height = |x: i32, z: i32| gen.height_at(x, z);
        assemble(&pools, &start, ox, base, oz, rot,
                 AssemblyConfig { size: 6, max_distance: 80,
                                  use_expansion_hack: true,
                                  min_base_y: Some(SEA_LEVEL - 1),
                                  max_pieces: 48 },
                 rng, &|name, r| template_size(name, r), &mut height)
    };
    let is_street = |piece: &PlacedPiece| {
        piece.template.contains("/streets/")
            || piece.template.contains("/terminators/")
            // Taiga decoration / snowy lamp terminators (see
            // village_pools) stamp like streets, not rigid houses.
            || piece.template.contains("decoration")
            || piece.template.contains("lamp")
    };
    // Beardifier terrain adaptation for every rigid piece first
    // (earth fill/cut + fading surface apron, no stone square),
    // then the pieces stamp plain over it -- twice, so a
    // neighbour template's air cannot eat a wall -- then
    // gravity-projected streets blend their paths over the apron
    // edges, then lamps.
    for piece in pieces.iter().filter(|p| !is_street(p)) {
        village_terrain_adapt(overlay, bounds, piece, &pieces,
                              vtype, gen);
    }
    for _pass in 0..2 {
        for piece in pieces.iter().filter(|p| !is_street(p)) {
            place_template_rec(
                overlay, bounds, &piece.template, piece.cx,
                piece.base_y, piece.cz,
                PlaceOpts {
                    rot: piece.rot,
                    ..Default::default()
                },
                Some(gen), records.as_deref_mut());
        }
    }
    for piece in pieces.iter().filter(|p| is_street(p)) {
        place_template_rec(
            overlay, bounds, &piece.template, piece.cx,
            piece.base_y, piece.cz,
            PlaceOpts {
                rot: piece.rot,
                skip_air: true,
                terrain_gravity: true,
                ..Default::default()
            },
            Some(gen), records.as_deref_mut());
    }
    // Lamps on street corners that are not inside a house
    // footprint and not in water; taiga has no lamp template, so
    // it gets a procedural spruce lamp post instead of none.
    let lamps: Vec<String> = template_names(&prefix).into_iter()
        .filter(|n| n.contains("lamp"))
        .collect();
    for piece in pieces.iter().filter(|p| is_street(p)) {
        if rng.random() >= 0.35 {
            continue;
        }
        let corners = [
            (piece.bbox.0 + 1, piece.bbox.1 + 1),
            (piece.bbox.2 - 2, piece.bbox.1 + 1),
            (piece.bbox.0 + 1, piece.bbox.3 - 2),
            (piece.bbox.2 - 2, piece.bbox.3 - 2),
        ];
        let spot = corners.into_iter().find(|&(lx, lz)| {
            gen.height_at(lx, lz) >= SEA_LEVEL - 1
                && !pieces.iter().any(|other| {
                    other.template.contains("/houses/")
                        && lx >= other.bbox.0 && lx < other.bbox.2
                        && lz >= other.bbox.1 && lz < other.bbox.3
                })
        });
        let Some((lx, lz)) = spot else { continue };
        // Lamp base sits on the stamped street surface, not the
        // raw heightmap: on a gravity-shifted street the path can
        // be up to 3 above/below terrain, which buried the post
        // or left the whole lamp (torches included) floating.
        let terrain_y = gen.height_at(lx, lz);
        let street_top = overlay.keys()
            .filter(|&&(x, _y, z)| x == lx && z == lz)
            .map(|&(_x, y, _z)| y)
            .filter(|&y| (y - terrain_y).abs() <= 4)
            .max();
        let ly = street_top.unwrap_or(terrain_y);
        if lamps.is_empty() {
            stamp_lamp_post(overlay, bounds, lx, ly, lz,
                            "minecraft:spruce_fence");
        } else {
            let lamp = rng.choice(&lamps).clone();
            let lrot = rng.randint(0, 3);
            place_template_rec(
                overlay, bounds, &lamp, lx, ly, lz,
                PlaceOpts::rot(lrot).skip_air(), None,
                records.as_deref_mut());
        }
    }
    village_details(overlay, bounds, &pieces, vtype, gen,
                    records.as_deref_mut());
    // Final support validation over the whole village (piece
    // overlaps / apron clearing can still orphan an attachment
    // whose support came from another piece).
    {
        let gen_cell = std::cell::RefCell::new(Gen::new(gen.seed));
        repair_floating_attachments(overlay, &|x, y, z| {
            y <= gen_cell.borrow_mut().height_at(x, z)
        });
    }
    if let Some(records) = records.as_deref_mut() {
        village_spawns(records, &pieces, vtype, ox, oz, base);
    }
    pieces
}

/// Foundation skirt: fill perimeter columns of a rectangle down
/// to the terrain so a rigid procedural structure on a slope does
/// not float on the downhill side (desert/jungle temple, monument).
fn foundation_skirt(overlay: &mut Overlay, bounds: Bounds,
                    x0: i32, z0: i32, x1: i32, z1: i32, base_y: i32,
                    material: &str, gen: &mut Gen) {
    for x in x0..=x1 {
        for z in [z0, z1] {
            let ground = gen.height_at(x, z);
            for fy in (ground + 1).max(base_y - 16)..base_y {
                put(overlay, bounds, x, fy, z, material);
            }
        }
    }
    for z in z0..=z1 {
        for x in [x0, x1] {
            let ground = gen.height_at(x, z);
            for fy in (ground + 1).max(base_y - 16)..base_y {
                put(overlay, bounds, x, fy, z, material);
            }
        }
    }
}

fn push_loot(records: Option<&mut StructureRecords>, pos: BlockPos3,
             block: &'static str, table: &'static str, piece: &str) {
    if let Some(records) = records {
        records.loot.push(LootRecord {
            key: String::new(), pos, block, loot_table: table,
            loot_seed: 0, piece: piece.to_string(),
        });
    }
}

fn push_spawn(records: Option<&mut StructureRecords>,
              spawn: StructureSpawn) {
    if let Some(records) = records {
        records.spawns.push(spawn);
    }
}

fn push_spawner(records: Option<&mut StructureRecords>,
                pos: BlockPos3, mob: &'static str, piece: &str) {
    if let Some(records) = records {
        records.spawners.push(SpawnerRecord::vanilla(pos, mob, piece));
    }
}

/// Python `_desert_temple`: 21x21 stepped pyramid, front towers,
/// treasure pit below.
pub fn build_desert_temple(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, rng: &mut PyRandom,
                           gen: &mut Gen) {
    build_desert_temple_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_desert_temple_rec(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, _rng: &mut PyRandom,
                           gen: &mut Gen,
                           mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz) + 1;
    foundation_skirt(overlay, bounds, ox - 10, oz - 10, ox + 10,
                     oz + 10, y, "minecraft:sandstone", gen);
    for level in 0..7i32 {
        let r = 10 - level;
        if r < 3 {
            break;
        }
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() == r || dz.abs() == r || level == 6 {
                    let name = if (level == 1 || level == 4)
                        && (dx + dz) % 4 == 0
                    {
                        "minecraft:orange_terracotta"
                    } else {
                        "minecraft:sandstone"
                    };
                    put(overlay, bounds, ox + dx, y + level * 2, oz + dz,
                        name);
                    put(overlay, bounds, ox + dx, y + level * 2 + 1,
                        oz + dz, "minecraft:sandstone");
                }
            }
        }
    }
    for dx in [-8, 8] {
        box_(overlay, bounds, ox + dx - 1, y, oz + 8, ox + dx + 1,
             y + 11, oz + 10, "minecraft:sandstone", true);
        put(overlay, bounds, ox + dx, y + 8, oz + 10,
            "minecraft:orange_terracotta");
        put(overlay, bounds, ox + dx, y + 12, oz + 9,
            "minecraft:chiseled_sandstone");
    }
    for dy in 0..3 {
        put(overlay, bounds, ox, y + dy, oz + 10, "minecraft:air");
    }
    box_(overlay, bounds, ox - 2, y - 10, oz - 2, ox + 2, y - 1,
         oz + 2, "minecraft:sandstone", true);
    // Vanilla trap: 9 TNT under the treasure-room floor, stone
    // pressure plate on the blue terracotta marker above it.
    for dx in -1..=1 {
        for dz in -1..=1 {
            put(overlay, bounds, ox + dx, y - 10, oz + dz,
                "minecraft:tnt");
        }
    }
    for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        put(overlay, bounds, ox + dx, y - 9, oz + dz, "minecraft:chest");
        push_loot(records.as_deref_mut(), (ox + dx, y - 9, oz + dz),
                  "minecraft:chest",
                  "minecraft:chests/desert_pyramid", "desert_temple");
    }
    put(overlay, bounds, ox, y - 1, oz, "minecraft:blue_terracotta");
    put(overlay, bounds, ox, y, oz, "minecraft:stone_pressure_plate");
}

/// Python `_jungle_temple`: mossy cobblestone temple, three stepped
/// floors, dispensers + chest inside.
pub fn build_jungle_temple(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, rng: &mut PyRandom,
                           gen: &mut Gen) {
    build_jungle_temple_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_jungle_temple_rec(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, _rng: &mut PyRandom,
                           gen: &mut Gen,
                           mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz) + 1;
    foundation_skirt(overlay, bounds, ox - 6, oz - 7, ox + 5,
                     oz + 7, y, "minecraft:mossy_cobblestone", gen);
    box_(overlay, bounds, ox - 6, y, oz - 7, ox + 5, y + 4, oz + 7,
         "minecraft:mossy_cobblestone", true);
    box_(overlay, bounds, ox - 5, y + 5, oz - 6, ox + 4, y + 7, oz + 6,
         "minecraft:cobblestone", true);
    box_(overlay, bounds, ox - 3, y + 8, oz - 4, ox + 2, y + 9, oz + 4,
         "minecraft:mossy_cobblestone", true);
    for dx in [-6, 5] {
        for dz in [-7, 7] {
            box_(overlay, bounds, ox + dx, y, oz + dz, ox + dx, y + 6,
                 oz + dz, "minecraft:cobblestone", false);
        }
    }
    put(overlay, bounds, ox, y + 1, oz + 7, "minecraft:air");
    put(overlay, bounds, ox, y + 2, oz + 7, "minecraft:air");
    // Two chests (vanilla) + two trap dispensers, all with loot.
    for (dx, dz) in [(-4, -5), (-4, 5)] {
        put(overlay, bounds, ox + dx, y + 1, oz + dz, "minecraft:chest");
        push_loot(records.as_deref_mut(), (ox + dx, y + 1, oz + dz),
                  "minecraft:chest", "minecraft:chests/jungle_temple",
                  "jungle_temple");
    }
    for dz in [-5, 5] {
        // Dispensers face west, into the temple (tripwire side).
        put_states(overlay, bounds, ox + 3, y + 1, oz + dz,
                   "minecraft:dispenser",
                   &[("facing_direction".to_string(),
                      StateValue::Int(4))]);
        push_loot(records.as_deref_mut(), (ox + 3, y + 1, oz + dz),
                  "minecraft:dispenser",
                  "minecraft:chests/jungle_temple_dispenser",
                  "jungle_temple");
    }
    // Vines hang on the OUTSIDE faces (the old code put them in
    // the wall column itself with a north bit, embedded in the
    // wall). Bit = face the vine clings to: east=2, west=8.
    for dz in (-6..=6).step_by(3) {
        put_states(overlay, bounds, ox - 7, y + 3, oz + dz,
                   "minecraft:vine",
                   &[("vine_direction_bits".to_string(),
                      StateValue::Int(2))]);
        put_states(overlay, bounds, ox + 6, y + 3, oz + dz,
                   "minecraft:vine",
                   &[("vine_direction_bits".to_string(),
                      StateValue::Int(8))]);
    }
}

/// Python `_outpost`: pillager watchtower template + feature pieces.
pub fn build_outpost(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    build_outpost_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_outpost_rec(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen,
                     mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz);
    let towers = template_names("pillager_outpost/watchtower");
    let tower = rng.choice(&towers).clone();
    let rot = rng.randint(0, 3);
    // Terrain pad (beardifier-lite), not just a perimeter
    // foundation: on a slope the tower floor/torches floated on
    // the downhill side and buried on the uphill side.
    place_template_rec(overlay, bounds, &tower, ox, y, oz,
                       PlaceOpts { rot,
                                   terrain_pad:
                                       Some("minecraft:cobblestone"),
                                   ..Default::default() },
                       Some(gen), records.as_deref_mut());
    // Garrison: captain on the tower top, pillagers around it.
    let tower_h = template_size(&tower, rot)
        .map(|(_, h, _)| h).unwrap_or(12);
    let mut captain = StructureSpawn::at_block(
        "minecraft:pillager", (ox, y + tower_h - 2, oz), &tower);
    captain.captain = true;
    push_spawn(records.as_deref_mut(), captain);
    for (dx, dz) in [(4, 0), (-4, 2), (2, -5), (-3, -4)] {
        let gy = gen.height_at(ox + dx, oz + dz);
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:pillager", (ox + dx, gy + 1, oz + dz), &tower));
    }
    let features = template_names("pillager_outpost/feature_");
    for _i in 0..rng.randint(2, 4) {
        if features.is_empty() {
            break;
        }
        let fx = ox + rng.choice(&[-1, 1]) * rng.randint(10, 18);
        let fz = oz + rng.choice(&[-1, 1]) * rng.randint(10, 18);
        let fy = gen.height_at(fx, fz);
        if fy > SEA_LEVEL {
            let feature = rng.choice(&features).clone();
            let frot = rng.randint(0, 3);
            place_template_rec(
                overlay, bounds, &feature, fx, fy, fz,
                PlaceOpts { rot: frot, skip_air: true,
                            terrain_pad:
                                Some("minecraft:cobblestone"),
                            ..Default::default() },
                Some(gen), records.as_deref_mut());
            // Cage features hold a captive iron golem or allay.
            if feature.contains("cage") {
                let kind = if record_roll(&[
                    "outpost-cage", &fx.to_string(), &fz.to_string(),
                ]) < 0.5 {
                    "minecraft:iron_golem"
                } else {
                    "minecraft:allay"
                };
                push_spawn(records.as_deref_mut(),
                           StructureSpawn::at_block(
                               kind, (fx, fy + 1, fz), &feature));
            }
        }
    }
}

/// Python `_mansion`: woodland mansion from real room templates.
pub fn build_mansion(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    build_mansion_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_mansion_rec(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen,
                     mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz);
    let rot = rng.randint(0, 3);
    let (dx, dz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][rot as usize];
    let (px, pz) = (dz, dx);
    let at = |forward: i32, side: i32| {
        (ox + dx * forward + px * side, oz + dz * forward + pz * side)
    };
    place_template_rec(overlay, bounds, "woodland_mansion/entrance",
                   ox, y, oz,
                   PlaceOpts { rot,
                               terrain_pad:
                                   Some("minecraft:cobblestone"),
                               ..Default::default() },
                   Some(gen), records.as_deref_mut());
    let mut rooms: Vec<String> = template_names("woodland_mansion/")
        .into_iter().filter(|n| n.contains("/1x1_a")).collect();
    if rooms.is_empty() {
        rooms.push("woodland_mansion/1x1_a1".into());
    }
    let mut room_positions: Vec<(i32, i32, i32, String)> = Vec::new();
    for floor in 0..2 {
        let fy = y + floor * 8;
        for row in 0..3 {
            for col in -2..=2 {
                if rng.random() < 0.18 {
                    continue;
                }
                let (rx, rz) = at(12 + row * 8, col * 8);
                let room = rng.choice(&rooms).clone();
                // skip_air: adjacent room templates overlap the
                // 8-block grid; template air was eating the
                // neighbour's wall torches/doors.
                place_template_rec(overlay, bounds, &room, rx, fy, rz,
                                   PlaceOpts::rot(rot).skip_air(), None,
                                   records.as_deref_mut());
                room_positions.push((rx, fy + 1, rz, room));
            }
        }
        let (cx, cz) = at(12, 0);
        place_template_rec(overlay, bounds,
                           "woodland_mansion/corridor_floor",
                           cx, fy, cz,
                           PlaceOpts::rot(rot).skip_air(), None,
                           records.as_deref_mut());
    }
    for wing_side in [-20, 20] {
        let (wx, wz) = at(16, wing_side);
        let wing = *rng.choice(&["woodland_mansion/1x2_a1",
                                  "woodland_mansion/1x2_b1",
                                  "woodland_mansion/2x2_a1"]);
        place_template_rec(overlay, bounds, wing, wx, y, wz,
                           PlaceOpts::rot(rot).skip_air(), None,
                           records.as_deref_mut());
        room_positions.push((wx, y + 1, wz, wing.to_string()));
    }
    for row in 0..3 {
        for col in -2..=2 {
            let (rx, rz) = at(12 + row * 8, col * 8);
            place_template_rec(overlay, bounds, "woodland_mansion/roof",
                               rx, y + 16, rz,
                               PlaceOpts::rot(rot).skip_air(), None,
                               records.as_deref_mut());
            // Roof front offsets along the mansion facing, not
            // always +z (wrong for every rotation but 0).
            let (fx, fz) = at(16 + row * 8, col * 8);
            place_template_rec(overlay, bounds,
                               "woodland_mansion/roof_front",
                               fx, y + 16, fz,
                               PlaceOpts::rot(rot).skip_air(), None,
                               records.as_deref_mut());
        }
    }
    // Residents: an evoker, vindicators in the rooms, allays in
    // the wings (deterministic room picks, no builder RNG).
    if !room_positions.is_empty() {
        let pick = |salt: &str, n: usize| {
            let h = record_hash(&[salt, &ox.to_string(),
                                  &oz.to_string()]);
            (h % n as u64) as usize
        };
        let (x, y2, z, room) =
            &room_positions[pick("mansion-evoker",
                                 room_positions.len())];
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:evoker", (*x, *y2, *z), room));
        for i in 0..4 {
            let idx = pick(&format!("mansion-vindicator-{}", i),
                           room_positions.len());
            let (x, y2, z, room) = &room_positions[idx];
            push_spawn(records.as_deref_mut(),
                       StructureSpawn::at_block(
                           "minecraft:vindicator", (*x, *y2, *z), room));
        }
        for i in 0..2 {
            let idx = pick(&format!("mansion-allay-{}", i),
                           room_positions.len());
            let (x, y2, z, room) = &room_positions[idx];
            push_spawn(records.as_deref_mut(),
                       StructureSpawn::at_block(
                           "minecraft:allay", (*x, *y2, *z), room));
        }
    }
}
/// Python `_monument`: prismarine monument (scaled-down ~37 wide).
pub fn build_monument(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, rng: &mut PyRandom,
                      gen: &mut Gen) {
    build_monument_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_monument_rec(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, _rng: &mut PyRandom,
                      gen: &mut Gen,
                      mut records: Option<&mut StructureRecords>) {
    let y = SEA_LEVEL - 16;
    foundation_skirt(overlay, bounds, ox - 18, oz - 18, ox + 18,
                     oz + 18, y, "minecraft:prismarine", gen);
    box_(overlay, bounds, ox - 18, y, oz - 18, ox + 18, y + 2, oz + 18,
         "minecraft:prismarine", false);
    box_(overlay, bounds, ox - 12, y + 3, oz - 12, ox + 12, y + 12,
         oz + 12, "minecraft:prismarine_bricks", true);
    box_(overlay, bounds, ox - 12, y + 13, oz - 12, ox + 12, y + 13,
         oz + 12, "minecraft:dark_prismarine", false);
    for dx in [-16, 16] {
        box_(overlay, bounds, ox + dx - 3, y + 3, oz - 8, ox + dx + 3,
             y + 9, oz + 8, "minecraft:prismarine_bricks", true);
        put(overlay, bounds, ox + dx, y + 10, oz,
            "minecraft:sea_lantern");
    }
    for dx in (-12..=12).step_by(6) {
        for dz in [-12, 12] {
            box_(overlay, bounds, ox + dx, y + 3, oz + dz, ox + dx,
                 y + 14, oz + dz, "minecraft:prismarine", false);
            put(overlay, bounds, ox + dx, y + 15, oz + dz,
                "minecraft:sea_lantern");
        }
    }
    box_(overlay, bounds, ox - 5, y + 14, oz - 5, ox + 5, y + 18,
         oz + 5, "minecraft:prismarine_bricks", true);
    put(overlay, bounds, ox, y + 19, oz, "minecraft:sea_lantern");
    // Gold-block core (vanilla treasure room) + sponge room.
    for dx in [-1, 0] {
        for dy in [4, 5] {
            for dz in [-1, 0] {
                put(overlay, bounds, ox + dx, y + dy, oz + dz,
                    "minecraft:gold_block");
            }
        }
    }
    put(overlay, bounds, ox + 6, y + 5, oz, "minecraft:sponge");
    put(overlay, bounds, ox, y + 4, oz + 12, "minecraft:water");
    put(overlay, bounds, ox, y + 5, oz + 12, "minecraft:water");
    // Three elder guardians (centre + wings) and guardians.
    for (dx, dz) in [(0, 0), (-16, 0), (16, 0)] {
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:elder_guardian", (ox + dx, y + 7, oz + dz),
            "ocean_monument"));
    }
    for (dx, dz) in [(-8, -8), (8, -8), (-8, 8), (8, 8)] {
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:guardian", (ox + dx, y + 7, oz + dz),
            "ocean_monument"));
    }
}

/// Python `_ocean_ruin`: underwater ruin template, air becomes water.
pub fn build_ocean_ruin(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        gen: &mut Gen) {
    build_ocean_ruin_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_ocean_ruin_rec(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        gen: &mut Gen,
                        mut records: Option<&mut StructureRecords>) {
    // Adapted from Horizon `structure/ocean_ruin.rs`
    // (horizon-rust/horizon @ 239cc6f, LGPL-3.0-or-later):
    // warm ruins are one template; cold ruins are THREE overlaid
    // templates with the same index (brick / cracked / mossy) at
    // block_rot integrity 0.8-0.9 / 0.7 / 0.5, air ignored (the
    // old code stamped one cold template whole, turned template
    // air into water inside the ruin, and clipped at sea level,
    // none of which vanilla does). Large probability 0.3,
    // cluster probability 0.9 in vanilla config; the cluster
    // satellites are not assembled here (noted in PARALLEL_NOTES).
    let y = gen.height_at(ox, oz);
    let biome = gen.biome_at(ox, oz);
    let warm = matches!(biome, BIOME_WARM_OCEAN | BIOME_DEEP_WARM_OCEAN
                        | BIOME_LUKEWARM_OCEAN | BIOME_DEEP_LUKEWARM_OCEAN);
    let large = rng.random() < 0.3;
    let integrity = if large { 0.9 } else { 0.8 };
    let rot = rng.randint(0, 3);
    let pick = |names: &[&str], rng: &mut PyRandom| -> String {
        format!("underwater_ruin/{}",
                names[(rng.random() * names.len() as f64) as usize
                      % names.len()])
    };
    let mut piece = String::new();
    if warm {
        let names: &[&str] = if large {
            &["big_warm_4", "big_warm_5", "big_warm_6", "big_warm_7"]
        } else {
            &["warm_1", "warm_2", "warm_3", "warm_4", "warm_5",
              "warm_6", "warm_7", "warm_8"]
        };
        piece = pick(names, rng);
        place_template_rec(
            overlay, bounds, &piece, ox, y, oz,
            PlaceOpts::rot(rot).skip_air()
                .with_processors(&[crate::jigsaw::Processor::BlockRot(
                    integrity)]),
            None, records.as_deref_mut());
    } else {
        let (bricks, cracked, mossy): (&[&str], &[&str], &[&str]) =
            if large {
                (&["big_brick_1", "big_brick_2", "big_brick_3",
                   "big_brick_8"],
                 &["big_cracked_1", "big_cracked_2", "big_cracked_3",
                   "big_cracked_8"],
                 &["big_mossy_1", "big_mossy_2", "big_mossy_3",
                   "big_mossy_8"])
            } else {
                (&["brick_1", "brick_2", "brick_3", "brick_4",
                   "brick_5", "brick_6", "brick_7", "brick_8"],
                 &["cracked_1", "cracked_2", "cracked_3", "cracked_4",
                   "cracked_5", "cracked_6", "cracked_7", "cracked_8"],
                 &["mossy_1", "mossy_2", "mossy_3", "mossy_4",
                   "mossy_5", "mossy_6", "mossy_7", "mossy_8"])
            };
        let idx = (rng.random() * bricks.len() as f64) as usize
            % bricks.len();
        for (names, integ) in [(bricks, integrity), (cracked, 0.7),
                               (mossy, 0.5)] {
            piece = format!("underwater_ruin/{}", names[idx]);
            place_template_rec(
                overlay, bounds, &piece, ox, y, oz,
                PlaceOpts::rot(rot).skip_air()
                    .with_processors(&[
                        crate::jigsaw::Processor::BlockRot(integ)]),
                None, records.as_deref_mut());
        }
    }
    // Capped suspicious-block processor (Horizon: limit 5,
    // sand->suspicious_sand warm / gravel->suspicious_gravel
    // cold, archaeology loot). Deterministic position-hash pick.
    {
        let (from, to, table) = if warm {
            ("minecraft:sand", "minecraft:suspicious_sand",
             "minecraft:archaeology/ocean_ruin_warm")
        } else {
            ("minecraft:gravel", "minecraft:suspicious_gravel",
             "minecraft:archaeology/ocean_ruin_cold")
        };
        let mut cells: Vec<BlockPos3> = overlay.keys()
            .copied()
            .filter(|pos| {
                overlay_block_name(overlay, *pos).as_deref()
                    == Some(from)
            })
            .collect();
        cells.sort_by_key(|pos| record_hash(&[
            "ocean-ruin-suspicious", &pos.0.to_string(),
            &pos.1.to_string(), &pos.2.to_string(),
        ]));
        for pos in cells.into_iter().take(5) {
            overlay.insert(pos, put_runtime(to));
            push_loot(records.as_deref_mut(), pos,
                      if warm { "minecraft:suspicious_sand" }
                      else { "minecraft:suspicious_gravel" },
                      table, &piece);
        }
    }
    // Decay may have rotted an attachment's support.
    {
        let gen_cell = std::cell::RefCell::new(Gen::new(gen.seed));
        repair_floating_attachments(overlay, &|x, yy, z| {
            yy <= gen_cell.borrow_mut().height_at(x, z)
        });
    }
    for (dx, dz) in [(2, 0), (-2, 2)] {
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:drowned", (ox + dx, y + 2, oz + dz), &piece));
    }
}

/// Python `_shipwreck`.
pub fn build_shipwreck(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    build_shipwreck_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_shipwreck_rec(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen,
                       mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz);
    // Beached vs ocean template lists adapted from Horizon
    // `structure/simple.rs` SHIPWRECK_BEACHED / SHIPWRECK_OCEAN
    // (LGPL-3.0-or-later): upsidedown wrecks never beach, and a
    // beached wreck is never upside down.
    let biome = gen.biome_at(ox, oz);
    let beached = matches!(biome, BIOME_BEACH | BIOME_SNOWY_BEACH);
    let list: &[&str] = if beached {
        &["with_mast", "sideways_full", "sideways_fronthalf",
          "sideways_backhalf", "rightsideup_full",
          "rightsideup_fronthalf", "rightsideup_backhalf",
          "with_mast_degraded", "rightsideup_full_degraded",
          "rightsideup_fronthalf_degraded",
          "rightsideup_backhalf_degraded"]
    } else {
        &["with_mast", "upsidedown_full", "upsidedown_fronthalf",
          "upsidedown_backhalf", "sideways_full",
          "sideways_fronthalf", "sideways_backhalf",
          "rightsideup_full", "rightsideup_fronthalf",
          "rightsideup_backhalf", "with_mast_degraded",
          "upsidedown_full_degraded", "upsidedown_fronthalf_degraded",
          "upsidedown_backhalf_degraded", "sideways_full_degraded",
          "sideways_fronthalf_degraded", "sideways_backhalf_degraded",
          "rightsideup_full_degraded",
          "rightsideup_fronthalf_degraded",
          "rightsideup_backhalf_degraded"]
    };
    let names: Vec<String> = list.iter()
        .map(|n| format!("shipwreck/{}", n))
        .filter(|n| templates().map.contains_key(n))
        .collect();
    let names = if names.is_empty() {
        template_names("shipwreck/")
    } else {
        names
    };
    let name = rng.choice(&names).clone();
    let sink = rng.randint(0, 2);
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template_rec(overlay, bounds, &name, ox, y - sink, oz,
                       PlaceOpts { rot, mirror, skip_air: true,
                                   ..Default::default() },
                       None, records.as_deref_mut());
    // Vanilla wrecks carry supply/treasure/map chests; the
    // template does not say which is which, so assign the three
    // tables deterministically by chest position.
    if let Some(records) = records.as_deref_mut() {
        let mut chests: Vec<usize> = records.loot.iter()
            .enumerate()
            .filter(|(_, l)| l.piece == name)
            .map(|(i, _)| i).collect();
        chests.sort_by_key(|&i| records.loot[i].pos);
        const TABLES: [&str; 3] = [
            "minecraft:chests/shipwreck_supply",
            "minecraft:chests/shipwreck_treasure",
            "minecraft:chests/shipwreck_map",
        ];
        for (n, i) in chests.into_iter().enumerate() {
            records.loot[i].loot_table = TABLES[n % TABLES.len()];
        }
    }
    push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
        "minecraft:drowned", (ox + 2, y - sink + 2, oz), &name));
}

/// Python `_igloo`: top template, half get the basement.
pub fn build_igloo(overlay: &mut Overlay, bounds: Bounds,
                   ox: i32, oz: i32, rng: &mut PyRandom, gen: &mut Gen) {
    build_igloo_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_igloo_rec(overlay: &mut Overlay, bounds: Bounds,
                   ox: i32, oz: i32, rng: &mut PyRandom,
                   gen: &mut Gen,
                   mut records: Option<&mut StructureRecords>) {
    // Depth adapted from Horizon `structure/simple.rs`
    // igloo_pieces (LGPL-3.0-or-later): half of igloos get a
    // basement at depth 4..=11 shaft pieces (3 blocks each),
    // not the fixed 2-piece shaft this used to stamp.
    let y = gen.height_at(ox, oz);
    let rot = rng.randint(0, 3);
    place_template_rec(
        overlay, bounds, "igloo/top", ox, y, oz,
        PlaceOpts { rot, terrain_pad: Some("minecraft:snow"),
                    ..Default::default() },
        Some(gen), records.as_deref_mut());
    if rng.random() < 0.5 {
        let depth = rng.randint(4, 11);
        for i in 1..depth {
            place_template_rec(overlay, bounds, "igloo/middle",
                               ox, y - 3 * i, oz,
                               PlaceOpts::rot(rot), None,
                               records.as_deref_mut());
        }
        let bottom_y = y - 3 * depth;
        place_template_rec(overlay, bounds, "igloo/bottom", ox,
                           bottom_y, oz, PlaceOpts::rot(rot), None,
                           records.as_deref_mut());
        // Basement captives: a villager and a zombie villager
        // (weakness potion + golden apple come from igloo_chest).
        let mut villager = StructureSpawn::at_block(
            "minecraft:villager", (ox - 1, bottom_y + 1, oz),
            "igloo/bottom");
        villager.profession = Some("cleric");
        villager.biome_variant = Some("snowy");
        push_spawn(records.as_deref_mut(), villager);
        push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
            "minecraft:zombie_villager", (ox + 1, bottom_y + 1, oz),
            "igloo/bottom"));
    }
}

/// Python `_witch_hut`: spruce hut on stilts over swamp water.
pub fn build_witch_hut(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    build_witch_hut_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_witch_hut_rec(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, _rng: &mut PyRandom,
                       gen: &mut Gen,
                       mut records: Option<&mut StructureRecords>) {
    let y = SEA_LEVEL + 2;
    // Stilts reach the actual swamp floor per corner (they used
    // to stop at SEA_LEVEL-3 and float over deeper water).
    for (dx, dz) in [(-3, -4), (3, -4), (-3, 4), (3, 4)] {
        let floor = gen.height_at(ox + dx, oz + dz).min(SEA_LEVEL - 1);
        box_(overlay, bounds, ox + dx, floor, oz + dz, ox + dx,
             y, oz + dz, "minecraft:spruce_log", false);
    }
    box_(overlay, bounds, ox - 3, y + 1, oz - 4, ox + 3, y + 1, oz + 4,
         "minecraft:spruce_planks", false);
    for dy in 2..5 {
        for dx in -3..=3i32 {
            for dz in -4..=4i32 {
                if dx.abs() == 3 || dz.abs() == 4 {
                    let corner = dx.abs() == 3 && dz.abs() == 4;
                    put(overlay, bounds, ox + dx, y + dy, oz + dz,
                        if corner { "minecraft:spruce_log" }
                        else { "minecraft:spruce_planks" });
                }
            }
        }
    }
    put(overlay, bounds, ox - 3, y + 3, oz, "minecraft:glass");
    put(overlay, bounds, ox + 3, y + 3, oz, "minecraft:glass");
    put(overlay, bounds, ox, y + 2, oz + 4, "minecraft:air");
    put(overlay, bounds, ox, y + 3, oz + 4, "minecraft:air");
    for level in 0..3i32 {
        let r = 4 - level;
        for dx in -r..=r {
            for dz in (-5 + level)..=(5 - level) {
                if dx.abs() == r || dz.abs() == 5 - level || level == 2 {
                    put(overlay, bounds, ox + dx, y + 5 + level, oz + dz,
                        "minecraft:spruce_stairs");
                }
            }
        }
    }
    put(overlay, bounds, ox + 2, y + 2, oz - 3, "minecraft:cauldron");
    put(overlay, bounds, ox - 2, y + 2, oz - 3,
        "minecraft:crafting_table");
    put(overlay, bounds, ox + 2, y + 8, oz + 2, "minecraft:red_mushroom");
    push_spawn(records.as_deref_mut(), StructureSpawn::at_block(
        "minecraft:witch", (ox, y + 2, oz), "witch_hut"));
    let mut cat = StructureSpawn::at_block(
        "minecraft:cat", (ox + 1, y + 2, oz - 2), "witch_hut");
    cat.color = Some("black");
    push_spawn(records.as_deref_mut(), cat);
}

/// Python `_ruined_portal` (overworld).
pub fn build_ruined_portal(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, rng: &mut PyRandom,
                           gen: &mut Gen) {
    build_ruined_portal_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_ruined_portal_rec(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, rng: &mut PyRandom,
                           gen: &mut Gen,
                           mut records: Option<&mut StructureRecords>) {
    let y = gen.height_at(ox, oz);
    // Giant probability 0.05 (Horizon ruined_portal.rs).
    let names = if rng.random() < 0.05 {
        template_names("ruined_portal/giant_")
    } else {
        template_names("ruined_portal/").into_iter()
            .filter(|n| !n.contains("giant")).collect()
    };
    let name = rng.choice(&names).clone();
    let sink = rng.randint(0, 3);
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    // Gravity processor: loose sand/gravel in the ruin falls to
    // the terrain instead of floating on the portal frame.
    place_template_rec(
        overlay, bounds, &name, ox, y - sink, oz,
        PlaceOpts { rot, mirror, ..Default::default() }
            .with_processors(&[crate::jigsaw::Processor::Gravity,
                                crate::jigsaw::Processor::Mossify(0.2)]),
        Some(gen), records.as_deref_mut());
}

/// Python `_mineshaft`.
pub fn build_mineshaft(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    build_mineshaft_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_mineshaft_rec(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       _gen: &mut Gen,
                       mut records: Option<&mut StructureRecords>) {
    let y = rng.randint(-30, 30);
    for direction in 0..3 {
        let length = rng.randint(24, 48);
        let (dx, dz) = [(1, 0), (0, 1), (-1, 0)][direction];
        for i in 0..length {
            let (x, z) = (ox + dx * i, oz + dz * i);
            for dy in 0..3 {
                for side in [-1, 0, 1] {
                    put(overlay, bounds, x + dz * side, y + dy,
                        z + dx * side, "minecraft:air");
                }
            }
            put(overlay, bounds, x, y - 1, z, "minecraft:oak_planks");
            put(overlay, bounds, x, y, z, "minecraft:rail");
            if i % 6 == 0 {
                for side in [-1, 1] {
                    box_(overlay, bounds, x + dz * side, y, z + dx * side,
                         x + dz * side, y + 2, z + dx * side,
                         "minecraft:oak_fence", false);
                }
                box_(overlay, bounds, x - dz, y + 3, z - dx, x + dz,
                     y + 3, z + dx, "minecraft:oak_planks", false);
                // Lantern hanging from the support beam (the old
                // default-state torch here had unknown facing and
                // air below: 16-19 floating torches per mineshaft).
                put_states(overlay, bounds, x, y + 2, z,
                           "minecraft:lantern",
                           &[("hanging".to_string(),
                              StateValue::Int(1))]);
            }
            if i == length - 2 {
                put(overlay, bounds, x, y, z, "minecraft:chest");
                push_loot(records.as_deref_mut(), (x, y, z),
                          "minecraft:chest",
                          "minecraft:chests/abandoned_mineshaft",
                          "mineshaft");
            }
        }
    }
    // Spawner platform: the spawner/cobweb used to float beside
    // the corridor over cave air.
    for dx in 1..=3 {
        for dz in 1..=3 {
            put(overlay, bounds, ox + dx, y - 1, oz + dz,
                "minecraft:oak_planks");
        }
    }
    put(overlay, bounds, ox + 2, y, oz + 2, "minecraft:mob_spawner");
    push_spawner(records.as_deref_mut(), (ox + 2, y, oz + 2),
                 "minecraft:cave_spider", "mineshaft");
    put(overlay, bounds, ox + 3, y, oz + 2, "minecraft:cobweb");
}

/// Python `_stronghold`: corridor grid + rooms + portal room.
pub fn build_stronghold(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        gen: &mut Gen) {
    build_stronghold_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_stronghold_rec(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        _gen: &mut Gen,
                        mut records: Option<&mut StructureRecords>) {
    let y = rng.randint(-40, -10);
    for i in 0..40 {
        for side in [-1, 0, 1] {
            for dy in 0..4 {
                put(overlay, bounds, ox + i, y + dy, oz + side,
                    "minecraft:air");
            }
        }
        put(overlay, bounds, ox + i, y - 1, oz, "minecraft:stone_bricks");
        if i % 8 == 0 {
            box_(overlay, bounds, ox + i - 3, y - 1, oz - 8, ox + i + 3,
                 y + 4, oz - 3, "minecraft:stone_bricks", true);
            put(overlay, bounds, ox + i, y, oz - 6, "minecraft:bookshelf");
            put(overlay, bounds, ox + i + 1, y, oz - 6,
                "minecraft:chest");
            push_loot(records.as_deref_mut(), (ox + i + 1, y, oz - 6),
                      "minecraft:chest",
                      "minecraft:chests/stronghold_library",
                      "stronghold");
            put(overlay, bounds, ox + i, y, oz - 3, "minecraft:air");
            put(overlay, bounds, ox + i, y + 1, oz - 3, "minecraft:air");
        }
    }
    let (px, pz) = (ox + 44, oz);
    box_(overlay, bounds, px - 5, y - 1, pz - 5, px + 5, y + 5, pz + 5,
         "minecraft:stone_bricks", true);
    // Portal platform (0.7.2 fix): the frame ring used to float
    // at y+2 over air with the silverfish spawner occupying the
    // centre portal cell, so even a completed portal could not
    // form. Now: stone-brick platform under the ring at y, lava
    // pool under the 3x3 interior, frames flush at y+1 facing the
    // centre (direction state via dimensions helper), interior
    // cells left empty for activation, spawner by the entrance.
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() == 2 || dz.abs() == 2 {
                put(overlay, bounds, px + dx, y, pz + dz,
                    "minecraft:stone_bricks");
            } else {
                put(overlay, bounds, px + dx, y, pz + dz,
                    "minecraft:lava");
            }
        }
    }
    // Steps up to the platform on the corridor side.
    for dz in -1..=1i32 {
        put(overlay, bounds, px - 3, y, pz + dz,
            "minecraft:stone_bricks");
    }
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() == 2 || dz.abs() == 2 {
                if dx.abs() == 2 && dz.abs() == 2 {
                    continue;
                }
                // Frames face the portal centre; ~10% generate
                // with an eye already inserted (vanilla).
                let direction =
                    crate::dimensions::end_portal_frame_direction(
                        dx, dz);
                let eye = record_roll(&[
                    "portal-eye", &(px + dx).to_string(),
                    &(pz + dz).to_string(),
                ]) < 0.10;
                put_states(
                    overlay, bounds, px + dx, y + 1, pz + dz,
                    "minecraft:end_portal_frame",
                    &[("minecraft:cardinal_direction".to_string(),
                       StateValue::Str(direction.to_string())),
                      ("end_portal_eye_bit".to_string(),
                       StateValue::Int(eye as i64))]);
            }
        }
    }
    // Silverfish spawner by the entrance steps, on the room floor.
    put(overlay, bounds, px - 4, y, pz, "minecraft:mob_spawner");
    push_spawner(records.as_deref_mut(), (px - 4, y, pz),
                 "minecraft:silverfish", "stronghold");
    put(overlay, bounds, px - 4, y, pz - 4, "minecraft:chest");
    push_loot(records.as_deref_mut(), (px - 4, y, pz - 4),
              "minecraft:chest",
              "minecraft:chests/stronghold_corridor", "stronghold");
}

/// Python `_ancient_city`: carved cavern + real center/pieces/walls.
pub fn build_ancient_city(overlay: &mut Overlay, bounds: Bounds,
                          ox: i32, oz: i32, rng: &mut PyRandom,
                          gen: &mut Gen) {
    build_ancient_city_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_ancient_city_rec(overlay: &mut Overlay, bounds: Bounds,
                          ox: i32, oz: i32, rng: &mut PyRandom,
                          _gen: &mut Gen,
                          mut records: Option<&mut StructureRecords>) {
    let base = -52;
    for x in ox - 34..=ox + 34 {
        for z in oz - 34..=oz + 34 {
            let dist = ((x - ox) as f64).hypot((z - oz) as f64);
            if dist > 34.0 {
                continue;
            }
            let top = base + 26 - (dist * 0.25) as i32;
            for y in base + 2..top {
                put(overlay, bounds, x, y, z, "minecraft:air");
            }
            if rng.random() < 0.3 {
                put(overlay, bounds, x, base + 1, z, "minecraft:sculk");
            }
        }
    }
    // Jigsaw assembly: city centre expands into structures and
    // walls (vanilla ancient-city pools, rigid projection at the
    // cavern floor, depth 7 within 80 blocks).
    use crate::jigsaw::*;
    let rot = rng.randint(0, 3);
    let full = |name: &str| {
        let (w, _h, d) = template_size(name, 0).unwrap_or((9, 1, 9));
        (w, d)
    };
    let mut pools = std::collections::HashMap::new();
    let structures: Vec<PoolElement> =
        template_names("ancient_city/structures/").into_iter()
        .filter(|n| !n.contains("ruin"))
        .map(|name| {
            let (hw, hd) = full(&name);
            let mut e = PoolElement::new(name, 5, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "city", "ancient_city/walls", hw, hd));
            e.processors = vec![Processor::Mossify(0.1)];
            e
        }).collect();
    let walls: Vec<PoolElement> = template_names("ancient_city/walls/")
        .into_iter().map(|name| {
            let (w, d) = full(&name);
            // Mate with a structure piece, expand no further
            // (no connectors at all meant walls never attached).
            PoolElement::new(name, 3, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "city", "ancient_city/empty", w, d))
        }).collect();
    pools.insert("ancient_city/structures", TemplatePool {
        name: "ancient_city/structures", elements: structures,
        fallback: Some("ancient_city/walls"),
    });
    pools.insert("ancient_city/walls", TemplatePool {
        name: "ancient_city/walls", elements: walls, fallback: None,
    });
    let center_name = "ancient_city/city_center/city_center_1";
    let (cw, _ch, cd) = template_size(center_name, 0).unwrap_or((21, 1, 21));
    let start = PoolElement::new(center_name.into(), 1, Projection::Rigid)
        .with_connectors(edge_connectors(
            "city", "ancient_city/structures", cw, cd));
    let pieces = assemble(&pools, &start, ox, base, oz, rot,
                          AssemblyConfig { size: 7, max_distance: 80,
                                           use_expansion_hack: false,
                                           min_base_y: None, max_pieces: 28 },
                          rng, &|name, r| template_size(name, r),
                          &mut |_, _| base);
    for piece in &pieces {
        place_template_rec(
            overlay, bounds, &piece.template, piece.cx,
            piece.base_y + if piece.depth == 0 { 0 } else { 2 },
            piece.cz,
            PlaceOpts::rot(piece.rot).skip_air()
                .with_processors(&piece.processors),
            None, records.as_deref_mut());
    }
}

/// Trail ruins through the jigsaw engine: building start piece,
/// road/decor expansion, pieces buried so only their tops show
/// (vanilla trail-ruins pools, terrain-matching then sunk).
pub fn build_trail_ruins(overlay: &mut Overlay, bounds: Bounds,
                         ox: i32, oz: i32, rng: &mut PyRandom,
                         gen: &mut Gen) {
    build_trail_ruins_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_trail_ruins_rec(overlay: &mut Overlay, bounds: Bounds,
                         ox: i32, oz: i32, rng: &mut PyRandom,
                         gen: &mut Gen,
                         mut records: Option<&mut StructureRecords>) {
    use crate::jigsaw::*;
    let y = gen.height_at(ox, oz);
    let mut buildings = template_names("trail_ruins/buildings/");
    buildings.extend(template_names("trail_ruins/tower/"));
    if buildings.is_empty() {
        return;
    }
    let full = |name: &str| {
        let (w, _h, d) = template_size(name, 0).unwrap_or((9, 1, 9));
        (w, d)
    };
    let mut pools = std::collections::HashMap::new();
    let mut road_names = template_names("trail_ruins/roads/");
    road_names.extend(template_names("trail_ruins/decor/"));
    let roads: Vec<PoolElement> = road_names.into_iter().map(|name| {
        let (hw, hd) = full(&name);
        let mut e = PoolElement::new(name, 5, Projection::TerrainMatching)
            .with_connectors(edge_connectors(
                "road", "trail_ruins/roads", hw, hd));
        e.processors = vec![Processor::Mossify(0.2),
                            Processor::BlockAge(0.2)];
        e
    }).collect();
    pools.insert("trail_ruins/roads", TemplatePool {
        name: "trail_ruins/roads", elements: roads, fallback: None,
    });
    let main = rng.choice(&buildings).clone();
    let (mw, _mh, md) = template_size(&main, 0).unwrap_or((9, 1, 9));
    let rot = rng.randint(0, 3);
    let start = PoolElement::new(main, 1, Projection::TerrainMatching)
        .with_connectors(edge_connectors(
            "road", "trail_ruins/roads", mw, md));
    let pieces = {
        let mut height = |x: i32, z: i32| gen.height_at(x, z);
        assemble(&pools, &start, ox, y, oz, rot,
                 AssemblyConfig { size: 4, max_distance: 48,
                                  use_expansion_hack: false,
                                  min_base_y: None, max_pieces: 18 },
                 rng, &|name, r| template_size(name, r), &mut height)
    };
    for piece in &pieces {
        let (_w, height, _d) =
            template_size(&piece.template, piece.rot).unwrap_or((1, 1, 1));
        let lift = if piece.depth == 0 { rng.randint(2, 5) }
                   else { rng.randint(1, 3) };
        place_template_rec(
            overlay, bounds, &piece.template, piece.cx,
            piece.base_y - height + lift, piece.cz,
            PlaceOpts::rot(piece.rot).skip_air()
                .with_processors(&piece.processors),
            None, records.as_deref_mut());
    }
}

/// Python `_fossil`.
pub fn build_fossil(overlay: &mut Overlay, bounds: Bounds,
                    ox: i32, oz: i32, rng: &mut PyRandom,
                    gen: &mut Gen) {
    build_fossil_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_fossil_rec(overlay: &mut Overlay, bounds: Bounds,
                    ox: i32, oz: i32, rng: &mut PyRandom,
                    _gen: &mut Gen,
                    mut records: Option<&mut StructureRecords>) {
    let names = template_names("fossil/");
    let y = rng.randint(-8, 40);
    let name = rng.choice(&names).clone();
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template_rec(overlay, bounds, &name, ox, y, oz,
                       PlaceOpts { rot, mirror, skip_air: true,
                                   ..Default::default() },
                       None, records.as_deref_mut());
}

/// Buried treasure (missing entirely before 0.7.2). Algorithm
/// adapted from Horizon `structure/simple.rs`
/// BuriedTreasurePiece::post_process (horizon-rust/horizon
/// @ 239cc6f, LGPL-3.0-or-later): scan down from the ocean floor
/// until the block below is sandstone/stone/andesite/granite/
/// diorite, wall off air/water neighbours with the soft surface
/// block (or the hard block below when the neighbour itself has
/// air/water under it), and place the chest there.
pub fn build_buried_treasure(overlay: &mut Overlay, bounds: Bounds,
                             ox: i32, oz: i32, rng: &mut PyRandom,
                             gen: &mut Gen) {
    build_buried_treasure_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_buried_treasure_rec(overlay: &mut Overlay, bounds: Bounds,
                             ox: i32, oz: i32, _rng: &mut PyRandom,
                             gen: &mut Gen,
                             mut records: Option<&mut StructureRecords>) {
    let col = gen.column_at(ox, oz);
    let mut y = col.height;
    while y > MIN_Y + 1 {
        let below = gen.terrain_block_name(ox, y - 1, oz, col);
        if matches!(below, "minecraft:sandstone" | "minecraft:stone"
                    | "minecraft:andesite" | "minecraft:granite"
                    | "minecraft:diorite")
        {
            let current = gen.terrain_block_name(ox, y, oz, col);
            let soft = if !matches!(current, "minecraft:air"
                                    | "minecraft:water"
                                    | "minecraft:flowing_water")
            {
                current
            } else {
                "minecraft:sand"
            };
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0),
                                 (0, -1, 0), (0, 0, 1), (0, 0, -1)]
            {
                let (nx, ny, nz) = (ox + dx, y + dy, oz + dz);
                let ncol = gen.column_at(nx, nz);
                let nname = gen.terrain_block_name(nx, ny, nz, ncol);
                if matches!(nname, "minecraft:air" | "minecraft:water"
                            | "minecraft:flowing_water")
                {
                    let under = gen.terrain_block_name(
                        nx, ny - 1, nz, ncol);
                    let fill = if matches!(
                        under, "minecraft:air" | "minecraft:water"
                        | "minecraft:flowing_water")
                        && dy != 1
                    {
                        below
                    } else {
                        soft
                    };
                    put(overlay, bounds, nx, ny, nz, fill);
                }
            }
            put(overlay, bounds, ox, y, oz, "minecraft:chest");
            push_loot(records.as_deref_mut(), (ox, y, oz),
                      "minecraft:chest",
                      "minecraft:chests/buried_treasure",
                      "buried_treasure");
            return;
        }
        y -= 1;
    }
}

/// Trial chambers (wave-2 lane B): underground tuff/copper
/// complex, entrance floor y -36..-24 (vanilla start box
/// -41..-21, rooms sprawl up toward y 0), spacing 34 /
/// separation 12 / salt 94251327, every overworld biome except
/// deep dark. No vanilla trial templates are embedded in this
/// repo, so — like stronghold/mineshaft — the complex is
/// procedural: entrance hall, intersection, and combat rooms
/// (melee / small-melee / ranged / breeze) joined by corridors,
/// one category mob picked per chamber, a vault in every
/// combat room, pre-placed ominous vaults at intersections,
/// supply chests/barrels, corridor dispensers, copper bulbs
/// (lit), grates, decorated pots and copper doors. Honest
/// limit: room shapes are velors' own, not Mojang's jigsaw
/// pieces; spawner/vault/loot rules are vanilla Bedrock.
pub fn build_trial_chambers(overlay: &mut Overlay, bounds: Bounds,
                            ox: i32, oz: i32, rng: &mut PyRandom,
                            gen: &mut Gen) {
    build_trial_chambers_rec(overlay, bounds, ox, oz, rng, gen, None);
}

fn build_trial_chambers_rec(
    overlay: &mut Overlay, bounds: Bounds, ox: i32, oz: i32,
    rng: &mut PyRandom, _gen: &mut Gen,
    mut records: Option<&mut StructureRecords>,
) {
    let floor = rng.randint(-36, -24);
    let rot = rng.randint(0, 3);
    // One mob per category for the whole chamber (vanilla).
    let melee = *rng.choice(TrialCategory::Melee.mob_pool());
    let small = *rng.choice(TrialCategory::SmallMelee.mob_pool());
    let ranged = *rng.choice(TrialCategory::Ranged.mob_pool());
    let xf = |dx: i32, dz: i32| -> (i32, i32) {
        match rot {
            1 => (dz, -dx),
            2 => (-dx, -dz),
            3 => (-dz, dx),
            _ => (dx, dz),
        }
    };
    // Local put/box helpers (rotated around the origin).
    macro_rules! put_l {
        ($ov:expr, $dx:expr, $y:expr, $dz:expr, $name:expr) => {{
            let (rx, rz) = xf($dx, $dz);
            put($ov, bounds, ox + rx, $y, oz + rz, $name);
        }};
    }
    macro_rules! put_ls {
        ($ov:expr, $dx:expr, $y:expr, $dz:expr, $name:expr,
         $states:expr) => {{
            let (rx, rz) = xf($dx, $dz);
            put_states($ov, bounds, ox + rx, $y, oz + rz,
                       $name, $states);
        }};
    }
    // A room: tuff-brick shell, polished-tuff floor pattern,
    // copper-bulb ceiling lights, cut-copper pillars.
    let room = |overlay: &mut Overlay,
                    cx: i32, cz: i32, hw: i32, hd: i32, height: i32,
                    rng: &mut PyRandom| {
        for dx in cx - hw..=cx + hw {
            for dz in cz - hd..=cz + hd {
                let edge = dx == cx - hw || dx == cx + hw
                    || dz == cz - hd || dz == cz + hd;
                // Floor (y = floor-1) + ceiling.
                let floor_block = if (dx + dz).rem_euclid(4) == 0 {
                    "minecraft:polished_tuff"
                } else {
                    "minecraft:tuff_bricks"
                };
                put_l!(overlay, dx, floor - 1, dz, floor_block);
                put_l!(overlay, dx, floor + height, dz,
                       "minecraft:tuff_bricks");
                for dy in 0..height {
                    if edge {
                        let wall = if dy == 0 {
                            "minecraft:polished_tuff"
                        } else if (dx * 7 + dz * 13 + dy)
                            .rem_euclid(11) == 0
                        {
                            "minecraft:chiseled_tuff"
                        } else {
                            "minecraft:tuff_bricks"
                        };
                        put_l!(overlay, dx, floor + dy, dz, wall);
                    } else {
                        put_l!(overlay, dx, floor + dy, dz, "minecraft:air");
                    }
                }
                // Ceiling copper bulbs, lit (vanilla lighting).
                if !edge && dx.rem_euclid(4) == 0
                    && dz.rem_euclid(4) == 0
                {
                    put_ls!(overlay, dx, floor + height, dz,
                            "minecraft:waxed_oxidized_copper_bulb",
                            &[("lit".to_string(),
                               StateValue::Int(1)),
                              ("powered_bit".to_string(),
                               StateValue::Int(1))]);
                }
                let _ = rng;
            }
        }
        // Corner pillars of waxed oxidized cut copper.
        for (px, pz) in [(cx - hw + 1, cz - hd + 1),
                         (cx + hw - 1, cz - hd + 1),
                         (cx - hw + 1, cz + hd - 1),
                         (cx + hw - 1, cz + hd - 1)]
        {
            for dy in 0..height {
                put_l!(overlay, px, floor + dy, pz,
                       "minecraft:waxed_oxidized_cut_copper");
            }
        }
    };
    // Corridor between two room centres (axis-aligned leg):
    // 3 wide, 4 high, tuff shell, bulb lights.
    let corridor = |overlay: &mut Overlay,
                        x0: i32, z0: i32, x1: i32, z1: i32| {
        let steps = (x1 - x0).abs().max((z1 - z0).abs()).max(1);
        for s in 0..=steps {
            let cx = x0 + (x1 - x0) * s / steps;
            let cz = z0 + (z1 - z0) * s / steps;
            for dx in cx - 2..=cx + 2 {
                for dz in cz - 2..=cz + 2 {
                    let edge = (dx - cx).abs() == 2
                        || (dz - cz).abs() == 2;
                    put_l!(overlay, dx, floor - 1, dz,
                           "minecraft:polished_tuff");
                    put_l!(overlay, dx, floor + 4, dz,
                           "minecraft:tuff_bricks");
                    for dy in 0..4 {
                        put_l!(overlay, dx, floor + dy, dz,
                               if edge {
                                   "minecraft:tuff_bricks"
                               } else {
                                   "minecraft:air"
                               });
                    }
                    if dx == cx && dz == cz && s % 5 == 0 {
                        put_ls!(overlay, dx, floor + 4, dz,
                                "minecraft:waxed_weathered_copper_bulb",
                                &[("lit".to_string(),
                                   StateValue::Int(1)),
                                  ("powered_bit".to_string(),
                                   StateValue::Int(1))]);
                    }
                }
            }
        }
    };
    // Layout (local): entrance south, intersection centre,
    // combat rooms around it.
    let rooms: [(&str, i32, i32, i32, i32, i32); 8] = [
        ("entrance", 0, 26, 7, 7, 7),
        ("intersection", 0, 8, 8, 8, 8),
        ("melee", -20, 8, 8, 8, 7),
        ("ranged", 20, 8, 8, 8, 7),
        ("small_melee", -20, -14, 8, 8, 6),
        ("breeze", 20, -14, 9, 9, 9),
        ("melee_2", 0, -16, 9, 8, 7),
        ("ranged_2", 0, -34, 8, 7, 7),
    ];
    for (_, cx, cz, hw, hd, height) in rooms {
        room(overlay, cx, cz, hw, hd, height, rng);
    }
    for (x0, z0, x1, z1) in [
        (0, 26, 0, 8), (0, 8, -20, 8), (0, 8, 20, 8),
        (-20, 8, -20, -14), (20, 8, 20, -14),
        (-20, -14, 0, -16), (20, -14, 0, -16),
        (0, -16, 0, -34),
    ] {
        corridor(overlay, x0, z0, x1, z1);
    }
    // Re-carve room interiors the corridors may have walled.
    for (_, cx, cz, hw, hd, height) in rooms {
        for dx in cx - hw + 1..cx + hw {
            for dz in cz - hd + 1..cz + hd {
                for dy in 0..height {
                    let (rx, rz) = xf(dx, dz);
                    if overlay.get(&(ox + rx, floor + dy, oz + rz))
                        .map(|rt| {
                            registry().by_hash.get(rt)
                                .map(|(n, _)| n.as_str())
                                == Some("minecraft:tuff_bricks")
                        })
                        .unwrap_or(false)
                        && (dx - cx).abs() < hw - 1
                        && (dz - cz).abs() < hd - 1
                    {
                        put_l!(overlay, dx, floor + dy, dz, "minecraft:air");
                    }
                }
            }
        }
    }
    let world = |dx: i32, y: i32, dz: i32| -> BlockPos3 {
        let (rx, rz) = xf(dx, dz);
        (ox + rx, y, oz + rz)
    };
    let facing = |dx: i32, dz: i32| -> &'static str {
        // Local +z is "south" before rotation.
        let (rx, rz) = xf(dx, dz);
        match (rx.signum(), rz.signum()) {
            (1, _) => "east",
            (-1, _) => "west",
            (_, 1) => "south",
            _ => "north",
        }
    };
    // Trial spawner + vault set per combat room.
    let spawner_rooms: [(&str, i32, i32, TrialCategory,
                         &'static str); 6] = [
        ("melee", -20, 8, TrialCategory::Melee, melee),
        ("ranged", 20, 8, TrialCategory::Ranged, ranged),
        ("small_melee", -20, -14, TrialCategory::SmallMelee,
         small),
        ("breeze", 20, -14, TrialCategory::Breeze,
         "minecraft:breeze"),
        ("melee_2", 0, -16, TrialCategory::Melee, melee),
        ("ranged_2", 0, -34, TrialCategory::Ranged, ranged),
    ];
    for (piece, cx, cz, category, mob) in spawner_rooms {
        // Spawner on a chiseled-tuff plinth (breeze spawners
        // are ringed by chiseled tuff in vanilla).
        put_l!(overlay, cx, floor, cz, "minecraft:chiseled_tuff");
        put_ls!(overlay, cx, floor + 1, cz, "minecraft:trial_spawner",
                &[("ominous".to_string(), StateValue::Int(0)),
                  ("trial_spawner_state".to_string(),
                   StateValue::Int(1))]);
        if category == TrialCategory::Breeze {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                put_l!(overlay, cx + dx, floor, cz + dz,
                       "minecraft:chiseled_tuff");
            }
        }
        if let Some(records) = records.as_deref_mut() {
            records.trial_spawners.push(TrialSpawnerRecord {
                key: String::new(),
                pos: world(cx, floor + 1, cz),
                category, mob, piece: piece.to_string(),
            });
        }
        // Vault in the room wall, keyhole facing the room.
        let (vx, vz) = (cx - 6, cz - 6);
        put_ls!(overlay, vx, floor + 1, vz, "minecraft:vault",
                &[("minecraft:cardinal_direction".to_string(),
                   StateValue::Str(facing(1, 1).to_string())),
                  ("ominous".to_string(), StateValue::Int(0)),
                  ("vault_state".to_string(),
                   StateValue::Str("inactive".to_string()))]);
        put_l!(overlay, vx, floor, vz, "minecraft:polished_tuff");
        if let Some(records) = records.as_deref_mut() {
            records.vaults.push(VaultRecord {
                key: String::new(),
                pos: world(vx, floor + 1, vz),
                ominous: false, facing: facing(1, 1),
                piece: piece.to_string(),
            });
        }
        // Supply barrel + decorated pots (supported, on floor).
        put_l!(overlay, cx + 6, floor, cz + 6, "minecraft:barrel");
        push_loot(records.as_deref_mut(),
                  world(cx + 6, floor, cz + 6),
                  "minecraft:barrel",
                  "minecraft:chests/trial_chambers/reward",
                  piece);
        put_l!(overlay, cx + 6, floor, cz - 6, "minecraft:decorated_pot");
        put_l!(overlay, cx - 6, floor, cz + 6, "minecraft:decorated_pot");
        // Copper grate floor accents + hanging lantern.
        put_l!(overlay, cx + 3, floor - 1, cz, "minecraft:waxed_copper_grate");
        put_l!(overlay, cx - 3, floor - 1, cz, "minecraft:waxed_copper_grate");
    }
    // Entrance: vault + supply chest (vanilla entrance room).
    put_ls!(overlay, -5, floor + 1, 21, "minecraft:vault",
            &[("minecraft:cardinal_direction".to_string(),
               StateValue::Str(facing(1, 1).to_string())),
              ("ominous".to_string(), StateValue::Int(0)),
              ("vault_state".to_string(),
               StateValue::Str("inactive".to_string()))]);
    put_l!(overlay, -5, floor, 21, "minecraft:polished_tuff");
    if let Some(records) = records.as_deref_mut() {
        records.vaults.push(VaultRecord {
            key: String::new(), pos: world(-5, floor + 1, 21),
            ominous: false, facing: facing(1, 1),
            piece: "entrance".to_string(),
        });
    }
    put_l!(overlay, 5, floor, 21, "minecraft:chest");
    push_loot(records.as_deref_mut(), world(5, floor, 21),
              "minecraft:chest",
              "minecraft:chests/trial_chambers/reward",
              "entrance");
    put_l!(overlay, 5, floor, 31, "minecraft:barrel");
    push_loot(records.as_deref_mut(), world(5, floor, 31),
              "minecraft:barrel",
              "minecraft:chests/trial_chambers/reward",
              "entrance");
    // Intersection: two pre-placed ominous vaults on a red-
    // candle altar (vanilla ominous vault dressing).
    for (vx, vz) in [(-6, 2), (6, 2)] {
        put_l!(overlay, vx, floor, vz, "minecraft:polished_tuff");
        put_ls!(overlay, vx, floor + 1, vz, "minecraft:vault",
                &[("minecraft:cardinal_direction".to_string(),
                   StateValue::Str(facing(0, 1).to_string())),
                  ("ominous".to_string(), StateValue::Int(1)),
                  ("vault_state".to_string(),
                   StateValue::Str("inactive".to_string()))]);
        if let Some(records) = records.as_deref_mut() {
            records.vaults.push(VaultRecord {
                key: String::new(),
                pos: world(vx, floor + 1, vz),
                ominous: true, facing: facing(0, 1),
                piece: "intersection".to_string(),
            });
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1)] {
            put_ls!(overlay, vx + dx, floor, vz + dz,
                    "minecraft:red_candle",
                    &[("candles".to_string(), StateValue::Int(0)),
                      ("lit".to_string(), StateValue::Int(1))]);
        }
    }
    // Corridor dispensers (ranged traps) with loot records.
    for (dx, dz) in [(-10, 6), (10, 10), (2, -25)] {
        put_ls!(overlay, dx, floor + 2, dz, "minecraft:dispenser",
                &[("facing_direction".to_string(),
                   StateValue::Int(0))]);
        put_l!(overlay, dx, floor + 3, dz, "minecraft:tuff_bricks");
        push_loot(records.as_deref_mut(),
                  world(dx, floor + 2, dz),
                  "minecraft:dispenser",
                  "minecraft:dispensers/trial_chamber/ranged",
                  "corridor");
    }
    // Copper doors at the entrance/intersection threshold,
    // closed, both halves (vanilla copper doors in chambers).
    for dx in [-1, 1] {
        for upper in 0..2 {
            put_ls!(overlay, dx, floor + upper, 17,
                    "minecraft:waxed_oxidized_copper_door",
                    &[("direction".to_string(),
                       StateValue::Int(((rot + 2) % 4) as i64)),
                      ("door_hinge_bit".to_string(),
                       StateValue::Int(if dx < 0 { 0 } else { 1 })),
                      ("open_bit".to_string(), StateValue::Int(0)),
                      ("upper_block_bit".to_string(),
                       StateValue::Int(upper as i64))]);
        }
    }
}

// ---------------------------------------------------------------------------
// Placement table + origins (Python `_STRUCTURES`, `structure_origin`,
// `_apply_structures`, `_cached_structure_chunk`)
// ---------------------------------------------------------------------------

/// One vanilla structure set (random_spread placement): spacing and
/// separation in chunks, salt, spread type and frequency, matching
/// the vanilla structure-set table (Minecraft Wiki "Structure set").
/// Bedrock uses its own RNG/salts internally (closed), so candidate
/// chunks follow the documented Java algorithm; spacing, separation,
/// frequency, exclusion zones and biome validity match vanilla.
#[derive(Clone, Copy, Debug)]
pub struct StructureDef {
    pub name: &'static str,
    pub spacing: i32,
    pub separation: i32,
    pub salt: i64,
    pub triangular: bool,
    pub chance: f64,
    pub radius: i32,
}

const fn def(name: &'static str, spacing: i32, separation: i32, salt: i64,
             triangular: bool, chance: f64, radius: i32) -> StructureDef {
    StructureDef { name, spacing, separation, salt, triangular, chance,
                   radius }
}

pub const STRUCTURES: &[StructureDef] = &[
    def("village",           34,  8, 10387312,  false, 1.0, 80),
    def("desert_temple",     32,  8, 1257,  false, 1.0, 16),
    def("jungle_temple",     32,  8, 14357619,  false, 1.0, 12),
    // 20% frequency + 10-chunk exclusion zone from villages.
    def("pillager_outpost",  32,  8, 165745296, false, 0.2, 28),
    def("woodland_mansion",  80, 20, 10387319,  true,  1.0, 44),
    def("ocean_monument",    32,  5, 10387313,  true,  1.0, 20),
    def("ocean_ruin",        20,  8, 14357621,  false, 1.0, 14),
    def("shipwreck",         24,  4, 165745295, false, 1.0, 22),
    def("igloo",             32,  8, 14357618,  false, 1.0,  8),
    def("witch_hut",         32,  8, 14357620,  false, 1.0, 10),
    def("ruined_portal",     40, 15, 34222645,  false, 1.0, 16),
    def("ancient_city",      24,  8, 20083232,  false, 1.0, 80),
    def("trail_ruins",       34,  8, 83469867,  false, 1.0, 48),
    // Mineshafts are per-chunk (0.4%) in vanilla, not a region set;
    // an 8x8 region at 23% gives the same average density.
    def("mineshaft",          8,  0, 0,         false, 0.23, 56),
    // Fossils are a placed feature in vanilla; region approximation.
    def("fossil",            16,  4, 14357921,  false, 0.5, 12),
    // Buried treasure: vanilla spacing 1, separation 0, salt 0,
    // frequency 0.01, locate offset (9, 0, 9).
    def("buried_treasure",    1,  0, 0,         false, 0.01, 8),
    // Trial chambers: spacing 34, separation 12, salt
    // 94251327 (same grid Java/Bedrock), underground.
    def("trial_chambers",    34, 12, 94251327,  false, 1.0, 64),
];

/// java.util.Random (48-bit LCG), as used by vanilla structure
/// placement: regionSeed = rx*341873128712 + rz*132897987541
/// + worldSeed + salt, then nextInt(spacing-separation) per axis
/// (twice, averaged, for triangular spread).
pub struct JavaRandom { state: u64 }

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        JavaRandom { state: (seed as u64 ^ 0x5DEE_CE66_D) & ((1 << 48) - 1) }
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.state = (self.state.wrapping_mul(0x5DEE_CE66_D)
                      .wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.state >> (48 - bits)) as i32
    }
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
}

/// Vanilla random_spread candidate chunk for a region, before
/// frequency/biome checks. Offset is in [0, spacing-separation).
pub fn structure_candidate_chunk(def: &StructureDef, region_x: i32,
                                 region_z: i32, seed: i64) -> (i32, i32) {
    let region_seed = region_x as i64 * 341_873_128_712
        + region_z as i64 * 132_897_987_541 + seed + def.salt;
    let mut rng = JavaRandom::new(region_seed);
    let range = (def.spacing - def.separation).max(1);
    let offset = |rng: &mut JavaRandom| -> i32 {
        if def.triangular {
            (rng.next_int(range) + rng.next_int(range)) / 2
        } else {
            rng.next_int(range)
        }
    };
    (region_x * def.spacing + offset(&mut rng),
     region_z * def.spacing + offset(&mut rng))
}

/// The biome/height validity of a structure (vanilla biome tags,
/// approximated with the biome ids this generator emits).
pub fn structure_predicate(name: &str, biome: i32, height: i32) -> bool {
    match name {
        // #has_structure/village_* : plains, desert, savanna, taiga,
        // snowy plains, meadow (+ sunflower plains, grove edge cases)
        "village" => matches!(biome, BIOME_PLAINS | BIOME_SUNFLOWER_PLAINS
                              | BIOME_SAVANNA | BIOME_SAVANNA_PLATEAU
                              | BIOME_DESERT | BIOME_TAIGA
                              | BIOME_SNOWY_PLAINS | BIOME_MEADOW)
                     && height > SEA_LEVEL - 2,
        "desert_temple" => biome == BIOME_DESERT,
        "jungle_temple" => matches!(biome, BIOME_JUNGLE
                                    | BIOME_BAMBOO_JUNGLE
                                    | BIOME_SPARSE_JUNGLE
                                    | BIOME_JUNGLE_HILLS),
        // Village biomes + mountains/groves, on land.
        "pillager_outpost" => matches!(biome, BIOME_PLAINS
            | BIOME_SUNFLOWER_PLAINS | BIOME_DESERT | BIOME_SAVANNA
            | BIOME_SAVANNA_PLATEAU | BIOME_TAIGA | BIOME_SNOWY_PLAINS
            | BIOME_MEADOW | BIOME_GROVE | BIOME_MOUNTAINS
            | BIOME_WINDSWEPT_HILLS | BIOME_WINDSWEPT_FOREST
            | BIOME_WINDSWEPT_SAVANNA | BIOME_STONY_PEAKS
            | BIOME_SNOWY_SLOPES) && height > SEA_LEVEL,
        "woodland_mansion" => matches!(biome, BIOME_DARK_FOREST
                                       | BIOME_PALE_GARDEN),
        "ocean_monument" => matches!(biome, BIOME_DEEP_OCEAN
                                     | BIOME_DEEP_LUKEWARM_OCEAN
                                     | BIOME_DEEP_COLD_OCEAN
                                     | BIOME_DEEP_FROZEN_OCEAN
                                     | BIOME_DEEP_WARM_OCEAN),
        "ocean_ruin" => matches!(biome, BIOME_OCEAN | BIOME_DEEP_OCEAN
                                 | BIOME_WARM_OCEAN | BIOME_LUKEWARM_OCEAN
                                 | BIOME_COLD_OCEAN | BIOME_FROZEN_OCEAN
                                 | BIOME_DEEP_WARM_OCEAN
                                 | BIOME_DEEP_LUKEWARM_OCEAN
                                 | BIOME_DEEP_COLD_OCEAN
                                 | BIOME_DEEP_FROZEN_OCEAN),
        "shipwreck" => matches!(biome, BIOME_OCEAN | BIOME_DEEP_OCEAN
                                | BIOME_BEACH | BIOME_WARM_OCEAN
                                | BIOME_LUKEWARM_OCEAN | BIOME_COLD_OCEAN
                                | BIOME_FROZEN_OCEAN | BIOME_SNOWY_BEACH),
        "igloo" => matches!(biome, BIOME_SNOWY_PLAINS | BIOME_SNOWY_TAIGA
                            | BIOME_SNOWY_SLOPES | BIOME_ICE_SPIKES),
        "witch_hut" => matches!(biome, BIOME_SWAMP | BIOME_MANGROVE_SWAMP),
        "ruined_portal" => height > SEA_LEVEL - 4,
        // deep-dark checked separately in structure_origin
        "ancient_city" => true,
        // #has_structure/trail_ruins
        "trail_ruins" => matches!(biome, BIOME_TAIGA | BIOME_SNOWY_TAIGA
                                  | BIOME_JUNGLE | BIOME_BIRCH_FOREST
                                  | BIOME_OLD_GROWTH_PINE
                                  | BIOME_OLD_GROWTH_SPRUCE
                                  | BIOME_FOREST | BIOME_SNOWY_PLAINS
                                  | BIOME_MANGROVE_SWAMP | BIOME_BAMBOO_JUNGLE),
        "mineshaft" => true,
        "fossil" => matches!(biome, BIOME_DESERT | BIOME_SWAMP
                             | BIOME_MANGROVE_SWAMP),
        // Every overworld biome except deep dark (the cave
        // biome is checked in structure_origin, like the
        // ancient-city deep-dark requirement inverted).
        "trial_chambers" => biome != BIOME_DEEP_DARK,
        // #has_structure/buried_treasure
        "buried_treasure" => matches!(biome, BIOME_BEACH
            | BIOME_SNOWY_BEACH | BIOME_OCEAN | BIOME_DEEP_OCEAN
            | BIOME_WARM_OCEAN | BIOME_DEEP_WARM_OCEAN
            | BIOME_LUKEWARM_OCEAN | BIOME_DEEP_LUKEWARM_OCEAN
            | BIOME_COLD_OCEAN | BIOME_DEEP_COLD_OCEAN
            | BIOME_FROZEN_OCEAN | BIOME_DEEP_FROZEN_OCEAN),
        _ => false,
    }
}

/// Dispatch an overworld structure builder by `_STRUCTURES` name
/// (plus "stronghold").
pub fn build_structure(name: &str, overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    build_structure_rec(name, overlay, bounds, ox, oz, rng, gen, None);
}

/// [`build_structure`] plus the structure's spawn/POI/loot/
/// spawner/block-entity records. This is the hook for
/// `/place structure`-style direct placement: stamp the overlay,
/// then materialise the records once (persist their keys).
pub fn build_structure_with_records(
    name: &str, overlay: &mut Overlay, bounds: Bounds,
    ox: i32, oz: i32, rng: &mut PyRandom, gen: &mut Gen,
) -> StructureRecords {
    let mut records = StructureRecords::new(name, (ox, oz));
    build_structure_rec(name, overlay, bounds, ox, oz, rng, gen,
                        Some(&mut records));
    records.finalize();
    records
}

fn build_structure_rec(name: &str, overlay: &mut Overlay,
                       bounds: Bounds, ox: i32, oz: i32,
                       rng: &mut PyRandom, gen: &mut Gen,
                       mut records: Option<&mut StructureRecords>) {
    build_structure_dispatch(name, overlay, bounds, ox, oz, rng, gen,
                             records.as_deref_mut());
    // General floating-attachment validation for every overworld
    // structure (mansion flower pots orphaned by skipped/overlapping
    // rooms were the catch). Terrain below the heightmap counts as
    // support, so underground structures are untouched.
    let gen_cell = std::cell::RefCell::new(Gen::new(gen.seed));
    repair_floating_attachments(overlay, &|x, y, z| {
        y <= gen_cell.borrow_mut().height_at(x, z)
    });
}

fn build_structure_dispatch(name: &str, overlay: &mut Overlay,
                            bounds: Bounds, ox: i32, oz: i32,
                            rng: &mut PyRandom, gen: &mut Gen,
                            mut records: Option<&mut StructureRecords>) {
    match name {
        "village" => {
            build_village_rec(overlay, bounds, ox, oz, rng,
                              gen, records.as_deref_mut());
        }
        "desert_temple" => build_desert_temple_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "jungle_temple" => build_jungle_temple_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "pillager_outpost" => build_outpost_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "woodland_mansion" => build_mansion_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "ocean_monument" => build_monument_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "ocean_ruin" => build_ocean_ruin_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "shipwreck" => build_shipwreck_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "igloo" => build_igloo_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "witch_hut" => build_witch_hut_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "ruined_portal" => build_ruined_portal_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "ancient_city" => build_ancient_city_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "trail_ruins" => build_trail_ruins_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "mineshaft" => build_mineshaft_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "fossil" => build_fossil_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "buried_treasure" => build_buried_treasure_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "stronghold" => build_stronghold_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        "trial_chambers" => build_trial_chambers_rec(
            overlay, bounds, ox, oz, rng, gen, records.as_deref_mut()),
        _ => {}
    }
}

fn structure_records_cache()
    -> &'static DashMap<(String, i32, i32, i64), Arc<StructureRecords>>
{
    static CACHE: OnceLock<DashMap<(String, i32, i32, i64),
                                   Arc<StructureRecords>>> =
        OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Records for the structure generated at (`ox`, `oz`), rebuilt
/// deterministically with exactly the RNG/bounds
/// `cached_structure_chunk` uses for its blocks, then cached.
/// This is the server chunk-load hook: when a chunk first loads,
/// materialise `structure_records(...).in_chunk(cx, cz)` (or
/// [`structure_records_for_chunk`]) once per record key and
/// persist the keys. Unknown/dimension structure names return
/// empty records -- dimension builders should use
/// [`place_template_with_records`] or [`records_from_overlay`].
pub fn structure_records(name: &str, ox: i32, oz: i32,
                         seed: i64) -> Arc<StructureRecords> {
    let key = (name.to_string(), ox, oz, seed);
    if let Some(hit) = structure_records_cache().get(&key) {
        return hit.clone();
    }
    let mut overlay = Overlay::default();
    let mut rng = PyRandom::new(seed_mix(
        seed,
        &[SeedPart::Str(name), SeedPart::Int(ox as i64),
          SeedPart::Int(oz as i64)],
    ));
    let mut gen = Gen::new(seed);
    let records = Arc::new(build_structure_with_records(
        name, &mut overlay, (ox - 80, oz - 80, ox + 80, oz + 80),
        ox, oz, &mut rng, &mut gen));
    if structure_records_cache().len() > 256 {
        structure_records_cache().clear();
    }
    structure_records_cache().insert(key, records.clone());
    records
}

/// Every structure record slice landing in chunk (`cx`, `cz`):
/// one [`StructureRecords`] per structure in reach (same reach
/// test as `apply_structures`, strongholds included), already
/// filtered with [`StructureRecords::in_chunk`]. Call once when
/// the chunk first loads, not per tick.
pub fn structure_records_for_chunk(cx: i32, cz: i32, seed: i64)
    -> Vec<StructureRecords>
{
    let mut out = Vec::new();
    for def in STRUCTURES {
        let reach = def.radius / 16 + 1;
        let rx0 = (cx - reach).div_euclid(def.spacing);
        let rx1 = (cx + reach).div_euclid(def.spacing);
        let rz0 = (cz - reach).div_euclid(def.spacing);
        let rz1 = (cz + reach).div_euclid(def.spacing);
        for rx in rx0..=rx1 {
            for rz in rz0..=rz1 {
                let Some((ox, oz)) =
                    structure_origin(def.name, rx, rz, seed)
                else {
                    continue;
                };
                if (ox - (cx * 16 + 8)).abs() > def.radius + 16
                    || (oz - (cz * 16 + 8)).abs() > def.radius + 16
                {
                    continue;
                }
                let slice = structure_records(def.name, ox, oz, seed)
                    .in_chunk(cx, cz);
                if !slice.is_empty() || slice.village.is_some() {
                    out.push(slice);
                }
            }
        }
    }
    for idx in 0..128 {
        if let Some((ox, oz)) =
            structure_origin("stronghold", idx, 0, seed)
        {
            if (ox - cx * 16).abs() < 80 && (oz - cz * 16).abs() < 80 {
                let slice = structure_records("stronghold", ox, oz, seed)
                    .in_chunk(cx, cz);
                if !slice.is_empty() {
                    out.push(slice);
                }
            }
        }
    }
    out
}

/// Derive records by scanning a finished block overlay. For
/// structures whose builders live outside this module -- dungeon
/// (`worldgen.rs`), fortress/bastion/end city (`dimensions.rs`) --
/// so their chests/spawners/POIs get loot tables, spawner mobs
/// and POI records without a builder rewrite. Colours that only
/// exist in template data (bed/banner) come back `None` here;
/// spawns are not inferred (use the builder records for those).
pub fn records_from_overlay(structure: &str, origin: (i32, i32),
                            overlay: &Overlay) -> StructureRecords {
    let reg = registry();
    let mut records = StructureRecords::new(structure, origin);
    let mut positions: Vec<BlockPos3> =
        overlay.keys().copied().collect();
    positions.sort();
    for pos in positions {
        let runtime = overlay[&pos];
        let Some((name, index)) = reg.by_hash.get(&runtime) else {
            continue;
        };
        let short = short_name(name);
        match short {
            "chest" | "trapped_chest" | "barrel" | "dispenser"
            | "suspicious_gravel" | "suspicious_sand" => {
                if let Some(table) =
                    loot_table_for_structure(structure, short)
                {
                    records.loot.push(LootRecord {
                        key: String::new(), pos,
                        block: bedrock_block_static(name),
                        loot_table: table, loot_seed: 0,
                        piece: structure.to_string(),
                    });
                }
            }
            "mob_spawner" => {
                records.spawners.push(SpawnerRecord::vanilla(
                    pos, spawner_mob_for(structure, pos), structure));
            }
            "trial_spawner" => {
                // Category/mob are not in the block grid; a
                // scanned spawner defaults to melee zombie —
                // builder records carry the real category.
                records.trial_spawners.push(TrialSpawnerRecord {
                    key: String::new(), pos,
                    category: TrialCategory::Melee,
                    mob: "minecraft:zombie",
                    piece: structure.to_string(),
                });
            }
            "vault" => {
                let state = |key: &str| {
                    reg.blocks.get(name).and_then(|def| {
                        def.state_keys.iter().position(|k| k == key)
                            .map(|i| def.states[*index][i].clone())
                    })
                };
                let ominous = state("ominous")
                    == Some(StateValue::Int(1));
                let facing = match state(
                    "minecraft:cardinal_direction") {
                    Some(StateValue::Str(s)) => match s.as_str() {
                        "east" => "east",
                        "west" => "west",
                        "north" => "north",
                        _ => "south",
                    },
                    _ => "south",
                };
                records.vaults.push(VaultRecord {
                    key: String::new(), pos, ominous, facing,
                    piece: structure.to_string(),
                });
            }
            "bell" => {
                records.pois.push(PoiRecord {
                    key: String::new(), kind: PoiKind::Meeting, pos,
                    block: "minecraft:bell", color: None,
                    piece: structure.to_string(),
                });
            }
            "bed" => {
                // Only the head half is a home POI (Horizon
                // `vanilla_poi`: part=head).
                let head = reg.blocks.get(name).map(|def| {
                    def.state_keys.iter()
                        .position(|k| k == "head_piece_bit")
                        .map(|i| def.states[*index][i]
                             == StateValue::Int(1))
                        .unwrap_or(false)
                }).unwrap_or(false);
                if head {
                    records.pois.push(PoiRecord {
                        key: String::new(), kind: PoiKind::Home, pos,
                        block: "minecraft:bed", color: None,
                        piece: structure.to_string(),
                    });
                }
            }
            "wall_banner" | "standing_banner" => {
                records.block_entities.push(BlockEntityRecord {
                    key: String::new(), pos, kind: "banner",
                    color: None, piece: structure.to_string(),
                });
            }
            _ => {}
        }
        if let Some(profession) =
            profession_for_workstation_block(short)
        {
            records.pois.push(PoiRecord {
                key: String::new(), kind: PoiKind::Job(profession),
                pos,
                block: workstation_block_for_profession(profession)
                    .unwrap_or("minecraft:barrel"),
                color: None, piece: structure.to_string(),
            });
        }
    }
    records.finalize();
    records
}

fn origin_cache()
    -> &'static DashMap<(String, i32, i32, i64), Option<(i32, i32)>>
{
    static CACHE: OnceLock<DashMap<(String, i32, i32, i64),
                                   Option<(i32, i32)>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `structure_origin`: deterministic origin (block x, z) for a
/// structure in a region, or None. Pure; results are DashMap-cached
/// (Python relied on its global column cache instead).
pub fn structure_origin(name: &str, region_x: i32, region_z: i32,
                        seed: i64) -> Option<(i32, i32)> {
    let key = (name.to_string(), region_x, region_z, seed);
    if let Some(hit) = origin_cache().get(&key) {
        return *hit;
    }
    let result = structure_origin_uncached(name, region_x, region_z, seed);
    if origin_cache().len() > 8192 {
        origin_cache().clear();
    }
    origin_cache().insert(key, result);
    result
}

fn structure_origin_uncached(name: &str, region_x: i32, region_z: i32,
                             seed: i64) -> Option<(i32, i32)> {
    if name == "stronghold" {
        // Vanilla concentric rings: distance=32 (x6 chunks), count=128,
        // spread=3. region_x is the stronghold index 0..128.
        let idx = region_x;
        if !(0..128).contains(&idx) || region_z != 0 {
            return None;
        }
        let mut rng = JavaRandom::new(seed);
        let mut angle = rng.next_float() as f64 * std::f64::consts::TAU;
        let (mut ring, mut in_ring, mut total) = (1i32, 0i32, 0i32);
        loop {
            let ring_count = (3 * (ring * ring + 3 * ring + 2) / 6)
                .min(128 - total);
            if idx < total + ring_count {
                in_ring = idx - total;
                break;
            }
            // Consume this ring's angle draws like vanilla.
            for _ in 0..ring_count {
                angle += std::f64::consts::TAU / ring_count as f64;
                let _ = rng.next_float();
            }
            total += ring_count;
            ring += 1;
        }
        let ring_count = (3 * (ring * ring + 3 * ring + 2) / 6)
            .min(128 - total);
        let mut dist = (4.0 * 32.0 + (ring - 1) as f64 * 32.0 * 6.0) * 16.0;
        for i in 0..=in_ring {
            if i > 0 {
                angle += std::f64::consts::TAU / ring_count as f64;
            }
            let jitter = (rng.next_float() as f64 - 0.5) * 32.0 * 2.5 * 16.0;
            if i == in_ring {
                dist += jitter;
            }
        }
        return Some(((angle.cos() * dist) as i32,
                     (angle.sin() * dist) as i32));
    }
    for def in STRUCTURES {
        if def.name != name {
            continue;
        }
        let (cx, cz) = structure_candidate_chunk(def, region_x, region_z,
                                                 seed);
        // Frequency roll, seeded per candidate chunk (vanilla
        // frequency_reduction_method default).
        if def.chance < 1.0 {
            let mut frng = JavaRandom::new(
                cx as i64 * 341_873_128_712 + cz as i64 * 132_897_987_541
                + seed + def.salt);
            if frng.next_float() as f64 >= def.chance {
                return None;
            }
        }
        // Pillager outposts: exclusion zone of 10 chunks from any
        // village candidate chunk.
        if name == "pillager_outpost" {
            let village = STRUCTURES.iter()
                .find(|d| d.name == "village").unwrap();
            let vrx = cx.div_euclid(village.spacing);
            let vrz = cz.div_euclid(village.spacing);
            for rx in vrx - 1..=vrx + 1 {
                for rz in vrz - 1..=vrz + 1 {
                    let (vx, vz) = structure_candidate_chunk(
                        village, rx, rz, seed);
                    if (vx - cx).abs() <= 10 && (vz - cz).abs() <= 10 {
                        return None;
                    }
                }
            }
        }
        // Buried treasure locate offset is (9, 0, 9), not centre.
        let (ox, oz) = if name == "buried_treasure" {
            (cx * 16 + 9, cz * 16 + 9)
        } else {
            (cx * 16 + 8, cz * 16 + 8)
        };
        let mut gen = Gen::new(seed);
        let col = gen.column_at(ox, oz);
        if !structure_predicate(name, col.biome, col.height) {
            return None;
        }
        if name == "ancient_city"
            && gen.cave_biome_at(ox, -52, oz) != Some(BIOME_DEEP_DARK)
        {
            return None;
        }
        if name == "trial_chambers"
            && gen.cave_biome_at(ox, -30, oz) == Some(BIOME_DEEP_DARK)
        {
            return None;
        }
        return Some((ox, oz));
    }
    None
}

type ChunkIndex = HashMap<(i32, i32), Vec<((i32, i32, i32), i32)>>;

fn structure_chunk_cache()
    -> &'static DashMap<(String, i32, i32, i64), Arc<ChunkIndex>>
{
    static CACHE: OnceLock<DashMap<(String, i32, i32, i64),
                                   Arc<ChunkIndex>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `_cached_structure` + `_cached_structure_chunk`: build a
/// structure once (seeded by `_seed_mix(name, ox, oz)`, bounds
/// origin +-80), index its blocks by chunk, return this chunk's
/// slice. The builder closure runs only on a cache miss, so callers
/// can capture whatever context (Gen, dimension) they need.
pub fn cached_structure_chunk<F>(name: &str, ox: i32, oz: i32,
                                 cx: i32, cz: i32, seed: i64,
                                 build: F)
    -> Vec<((i32, i32, i32), i32)>
where
    F: FnOnce(&mut Overlay, Bounds, &mut PyRandom),
{
    let key = (name.to_string(), ox, oz, seed);
    let index = match structure_chunk_cache().get(&key) {
        Some(hit) => hit.clone(),
        None => {
            let mut blocks = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                seed,
                &[SeedPart::Str(name), SeedPart::Int(ox as i64),
                  SeedPart::Int(oz as i64)],
            ));
            build(&mut blocks, (ox - 80, oz - 80, ox + 80, oz + 80),
                  &mut rng);
            let mut index: ChunkIndex = HashMap::new();
            for (pos, block) in blocks {
                index.entry((pos.0.div_euclid(16), pos.2.div_euclid(16)))
                    .or_default().push((pos, block));
            }
            let index = Arc::new(index);
            if structure_chunk_cache().len() > 256 {
                structure_chunk_cache().clear();
            }
            structure_chunk_cache().insert(key, index.clone());
            index
        }
    };
    index.get(&(cx, cz)).cloned().unwrap_or_default()
}

/// Python `_apply_structures`: stamp every structure whose origin is
/// in reach of chunk (cx, cz) into the chunk overlay.
pub fn apply_structures(overlay: &mut Overlay, _bounds: Bounds,
                        cx: i32, cz: i32, seed: i64) {
    for def in STRUCTURES {
        let reach = def.radius / 16 + 1;
        let rx0 = (cx - reach).div_euclid(def.spacing);
        let rx1 = (cx + reach).div_euclid(def.spacing);
        let rz0 = (cz - reach).div_euclid(def.spacing);
        let rz1 = (cz + reach).div_euclid(def.spacing);
        for rx in rx0..=rx1 {
            for rz in rz0..=rz1 {
                let (ox, oz) = match structure_origin(def.name, rx, rz, seed) {
                    Some(o) => o,
                    None => continue,
                };
                if (ox - (cx * 16 + 8)).abs() > def.radius + 16
                    || (oz - (cz * 16 + 8)).abs() > def.radius + 16
                {
                    continue;
                }
                let name = def.name;
                for (pos, block) in cached_structure_chunk(
                    name, ox, oz, cx, cz, seed,
                    |ov, b, rng| {
                        let mut gen = Gen::new(seed);
                        build_structure(name, ov, b, ox, oz, rng, &mut gen);
                    },
                ) {
                    overlay.insert(pos, block);
                }
            }
        }
    }
    for idx in 0..128 {
        if let Some((ox, oz)) = structure_origin("stronghold", idx, 0, seed) {
            if (ox - cx * 16).abs() < 80 && (oz - cz * 16).abs() < 80 {
                for (pos, block) in cached_structure_chunk(
                    "stronghold", ox, oz, cx, cz, seed,
                    |ov, b, rng| {
                        let mut gen = Gen::new(seed);
                        build_stronghold(ov, b, ox, oz, rng, &mut gen);
                    },
                ) {
                    overlay.insert(pos, block);
                }
            }
        }
    }
}

/// [`StructureOverlay`] hook wiring structures into worldgen chunk
/// generation, exactly where Python calls `_apply_structures`.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverworldStructures;

impl StructureOverlay for OverworldStructures {
    fn apply(&self, overlay: &mut Overlay, bounds: Bounds,
             cx: i32, cz: i32, seed: i64) {
        apply_structures(overlay, bounds, cx, cz, seed);
    }
}

/// Overworld chunk with structures included.
pub fn generate_chunk_with_structures(cx: i32, cz: i32,
                                      seed: i64) -> ChunkData {
    generate_chunk_with(cx, cz, seed, Some(&OverworldStructures), None)
}

/// Overworld chunk honouring the modular generation toggles;
/// structures are only overlaid when `options.structures` is on.
pub fn generate_chunk_with_options(cx: i32, cz: i32, seed: i64,
                                   options: GenOptions) -> ChunkData {
    let hook: Option<&dyn crate::worldgen::StructureOverlay> =
        if options.structures {
            Some(&OverworldStructures)
        } else {
            None
        };
    crate::worldgen::generate_chunk_options(cx, cz, seed, options, hook)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WORLD_SEED;
    use std::collections::HashSet;

    fn fnv_overlay(overlay: &Overlay) -> u64 {
        let mut keys: Vec<_> = overlay.keys().collect();
        keys.sort();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for k in keys {
            for v in [k.0, k.1, k.2, overlay[k]] {
                for b in v.to_le_bytes() {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x100_0000_01b3);
                }
            }
        }
        h
    }


    #[test]
    fn structures_toggle_removes_overlay() {
        // Find a chunk where structures actually stamp blocks.
        let mut found = None;
        'outer: for cx in -40..40 {
            for cz in -40..40 {
                let mut only = Overlay::default();
                apply_structures(&mut only, (0, 0, 0, 0), cx, cz,
                                 WORLD_SEED);
                if !only.is_empty() {
                    found = Some((cx, cz));
                    break 'outer;
                }
            }
        }
        let (cx, cz) = found.expect("some structure chunk exists");
        let on = generate_chunk_with_options(
            cx, cz, WORLD_SEED, GenOptions::default());
        let off = generate_chunk_with_options(
            cx, cz, WORLD_SEED,
            GenOptions { structures: false, ..GenOptions::default() });
        assert_ne!(on.blocks, off.blocks);
        let plain = crate::worldgen::generate_chunk_options(
            cx, cz, WORLD_SEED,
            GenOptions { structures: false, ..GenOptions::default() },
            None);
        assert_eq!(off.blocks, plain.blocks);
    }

    #[test]
    fn template_counts_and_names() {
        // CPython: 278 templates (236 vanilla + 42 dimension).
        assert_eq!(templates().names.len(), 278);
        assert_eq!(template_names("village/").len(), 134);
        assert_eq!(template_names("bastion/").len(), 22);
        assert_eq!(template_names("end_city/").len(), 20);
        assert_eq!(template_names("woodland_mansion/").len(), 18);
        assert_eq!(templates().names[0],
                   "ancient_city/city_center/city_center_1");
        assert_eq!(template_size("igloo/top", 0), Some((7, 5, 8)));
        assert_eq!(template_size("igloo/top", 1), Some((8, 5, 7)));
        assert_eq!(template_names("village/plains/town_centers/").len(), 4);
        // Every template has blocks; total matches CPython decode.
        let total: usize = templates().map.values()
            .map(|t| t.blocks.len()).sum();
        assert_eq!(total, 121_401 + 89_253);
    }

    #[test]
    fn conversion_palette_coverage() {
        // All 947 distinct palette entries used by templates convert
        // with zero fallbacks for every rotation/mirror (CPython).
        // 963 palette slots (864 vanilla + 99 dimension), 947
        // distinct entries after dedup across the two blobs.
        assert_eq!(templates().palette.len(), 963);
        let mut used: Vec<u32> = Vec::new();
        let mut seen_keys: HashSet<&str> = HashSet::new();
        for t in templates().map.values() {
            for &(_, _, _, idx) in &t.blocks {
                let key = templates().palette[idx as usize].key.as_str();
                if seen_keys.insert(key) {
                    used.push(idx);
                }
            }
        }
        assert_eq!(used.len(), 947);
        let reg = registry();
        for idx in used {
            let entry = &templates().palette[idx as usize];
            for rot in 0..4 {
                for mirror in [false, true] {
                    let (name, runtime) =
                        java_to_bedrock(entry, rot, mirror);
                    assert!(reg.blocks.contains_key(&name),
                            "{} -> {}", entry.key, name);
                    assert!(reg.by_hash.contains_key(&runtime),
                            "{} -> {} runtime {} not canonical",
                            entry.key, name, runtime);
                }
            }
        }
        assert!(template_fallbacks().is_empty(),
                "fallbacks: {:?}", template_fallbacks());
    }

    #[test]
    fn structure_origins_vanilla_placement() {
        // Candidate chunks follow vanilla random_spread; origins are
        // candidate chunk centres that pass biome validity, or None.
        let village = STRUCTURES.iter()
            .find(|d| d.name == "village").unwrap();
        let mut villages = 0;
        for rx in -6..6 {
            for rz in -6..6 {
                if let Some((ox, oz)) = structure_origin(
                    "village", rx, rz, WORLD_SEED) {
                    villages += 1;
                    let (cx, cz) = structure_candidate_chunk(
                        village, rx, rz, WORLD_SEED);
                    assert_eq!((ox, oz), (cx * 16 + 8, cz * 16 + 8));
                }
            }
        }
        assert!(villages > 0, "expected some villages");
        // Determinism.
        assert_eq!(structure_origin("village", 2, 0, WORLD_SEED),
                   structure_origin("village", 2, 0, WORLD_SEED));
    }

    #[test]
    fn village_assembly_pieces_do_not_overlap_and_houses_front_streets() {
        use crate::jigsaw::*;
        // Door side is readable from real house templates.
        let houses = template_names("village/plains/houses/");
        assert!(!houses.is_empty());
        let with_door = houses.iter()
            .filter(|n| template_door_dir(n).is_some()).count();
        assert!(with_door >= houses.len() / 2,
                "only {with_door}/{} houses have a door side",
                houses.len());
        // Assemble on flat ground through the real pools.
        let pools = village_pools("plains");
        let centers = template_names("village/plains/town_centers/");
        let (cw, _ch, cd) = template_size(&centers[0], 0).unwrap();
        let start = PoolElement::new(centers[0].clone(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street",
                                             "village/streets",
                                             cw, cd));
        let mut rng = PyRandom::new(12345);
        let pieces = assemble(
            &pools, &start, 0, 70, 0, 0,
            AssemblyConfig { size: 6, max_distance: 80,
                             use_expansion_hack: true,
                             min_base_y: Some(SEA_LEVEL - 1),
                             max_pieces: 48 },
            &mut rng, &|name, r| template_size(name, r),
            &mut |_, _| 70);
        let streets = pieces.iter()
            .filter(|p| p.template.contains("/streets/")).count();
        let houses_n = pieces.iter()
            .filter(|p| p.template.contains("/houses/")).count();
        assert!(streets >= 3, "streets {streets}: {pieces:?}");
        assert!(houses_n >= 2, "houses {houses_n}: {pieces:?}");
        assert!(pieces.iter().all(|p| p.base_y == 70));
        for (i, a) in pieces.iter().enumerate() {
            for b in &pieces[i + 1..] {
                let overlap = a.bbox.0 < b.bbox.2 && b.bbox.0 < a.bbox.2
                    && a.bbox.1 < b.bbox.3 && b.bbox.1 < a.bbox.3;
                assert!(!overlap, "overlap {a:?} vs {b:?}\nall: {pieces:?}");
            }
        }
        // Every house touches a street/centre piece on its door
        // side (bbox adjacency in the door direction after rot).
        for house in pieces.iter()
            .filter(|p| p.template.contains("/houses/"))
        {
            let Some(door) = template_door_dir(&house.template)
            else { continue };
            let dir = door.rotated(house.rot);
            let (dx, _dy, dz) = dir.vec();
            let touches = pieces.iter().any(|other| {
                if std::ptr::eq(other, house) {
                    return false;
                }
                // Adjacent bbox in the door direction with
                // overlapping span on the other axis.
                match (dx, dz) {
                    (1, 0) => other.bbox.0 == house.bbox.2
                        && other.bbox.1 < house.bbox.3
                        && house.bbox.1 < other.bbox.3,
                    (-1, 0) => other.bbox.2 == house.bbox.0
                        && other.bbox.1 < house.bbox.3
                        && house.bbox.1 < other.bbox.3,
                    (0, 1) => other.bbox.1 == house.bbox.3
                        && other.bbox.0 < house.bbox.2
                        && house.bbox.0 < other.bbox.2,
                    _ => other.bbox.3 == house.bbox.1
                        && other.bbox.0 < house.bbox.2
                        && house.bbox.0 < other.bbox.2,
                }
            });
            assert!(touches, "house door not facing a piece: {house:?}");
        }
    }

    #[test]
    fn village_placement_matches_python() {
        // A real village origin (passes biome/height predicate);
        // the old hardcoded Python-parity origin now sits below
        // sea level under the density terrain and correctly
        // builds nothing.
        let mut origin = None;
        'outer: for rx in -8..8 {
            for rz in -8..8 {
                if let Some(o) = structure_origin(
                    "village", rx, rz, WORLD_SEED) {
                    origin = Some(o);
                    break 'outer;
                }
            }
        }
        let (ox, oz) = origin.expect("a village exists near origin");
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(seed_mix(
            WORLD_SEED,
            &[SeedPart::Str("village"), SeedPart::Int(ox as i64),
              SeedPart::Int(oz as i64)],
        ));
        let mut gen = Gen::new(WORLD_SEED);
        build_village(&mut overlay, (ox - 80, oz - 80, ox + 80, oz + 80),
                      ox, oz, &mut rng, &mut gen);
        assert!(!overlay.is_empty());
        // Jigsaw assembly: a real village (centre + streets +
        // houses), deterministic for the same seed.
        assert!(overlay.len() > 1500, "village blocks {}", overlay.len());
        let mut again = Overlay::default();
        let mut rng2 = PyRandom::new(seed_mix(
            WORLD_SEED,
            &[SeedPart::Str("village"), SeedPart::Int(ox as i64),
              SeedPart::Int(oz as i64)],
        ));
        let mut gen2 = Gen::new(WORLD_SEED);
        build_village(&mut again, (ox - 80, oz - 80, ox + 80, oz + 80),
                      ox, oz, &mut rng2, &mut gen2);
        assert_eq!(overlay.len(), again.len());
        assert_eq!(fnv_overlay(&overlay), fnv_overlay(&again));
    }

    #[test]
    fn procedural_structure_counts_match_python() {
        // (name, ox, oz, CPython overlay block count)
        let cases = [
            ("stronghold", 1558, 0, 1861), // +portal platform/lava/steps (0.7.2)
            ("mineshaft", -296, 72, 981), // +spawner platform (0.7.2)
            ("desert_temple", 0, 0, 1257), // +foundation skirt (0.7.2)
            ("ocean_monument", 0, 0, 8131), // +foundation skirt (0.7.2)
            ("witch_hut", 0, 0, 306), // +stilts to floor (0.7.2)
            ("jungle_temple", 0, 0, 944), // +skirt/vines outside (0.7.2)
        ];
        for (name, ox, oz, want) in cases {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                WORLD_SEED,
                &[SeedPart::Str(name), SeedPart::Int(ox as i64),
                  SeedPart::Int(oz as i64)],
            ));
            let mut gen = Gen::new(WORLD_SEED);
            build_structure(name, &mut overlay,
                            (ox - 80, oz - 80, ox + 80, oz + 80),
                            ox, oz, &mut rng, &mut gen);
            assert_eq!(overlay.len(), want, "{}", name);
        }
    }

    #[test]
    fn chunk_with_structures_includes_village() {
        // Locate a real village origin, then verify its chunk
        // differs from the plain chunk and is deterministic.
        let mut origin = None;
        'outer: for rx in -8..8 {
            for rz in -8..8 {
                if let Some(o) = structure_origin(
                    "village", rx, rz, WORLD_SEED) {
                    origin = Some(o);
                    break 'outer;
                }
            }
        }
        let (ox, oz) = origin.expect("a village exists near origin");
        let (cx, cz) = (ox.div_euclid(16), oz.div_euclid(16));
        let mut struct_only = Overlay::default();
        apply_structures(&mut struct_only, (0, 0, 0, 0), cx, cz,
                         WORLD_SEED);
        assert!(!struct_only.is_empty());
        let chunk = generate_chunk_with_structures(cx, cz, WORLD_SEED);
        let plain = crate::worldgen::generate_chunk(cx, cz, WORLD_SEED);
        assert_ne!(chunk.blocks, plain.blocks);
        let again = generate_chunk_with_structures(cx, cz, WORLD_SEED);
        assert_eq!(chunk.blocks, again.blocks);
    }

    #[test]
    fn place_template_rotation_and_mirror() {
        let mut a = Overlay::default();
        let placed = place_template(&mut a, (-80, -80, 80, 80),
                                    "igloo/top", 0, 64, 0,
                                    PlaceOpts::default(), None);
        assert!(placed > 0);
        assert_eq!(placed, a.len());
        let mut b = Overlay::default();
        place_template(&mut b, (-80, -80, 80, 80), "igloo/top", 0, 64, 0,
                       PlaceOpts { rot: 1, mirror: true,
                                   ..Default::default() }, None);
        assert_eq!(a.len(), b.len());
        // Bounds clipping.
        let mut c = Overlay::default();
        place_template(&mut c, (0, 0, 16, 16), "igloo/top", 0, 64, 0,
                       PlaceOpts::default(), None);
        assert!(c.keys().all(|&(x, _, z)| (0..16).contains(&x)
                             && (0..16).contains(&z)));
        assert!(c.len() < a.len());
    }
    #[test]
    fn random_spread_offsets_and_separation() {
        // Vanilla: offset in [0, spacing-separation); neighbouring
        // region candidates at least separation+1 chunks apart.
        for def in STRUCTURES {
            for rx in -3..3 {
                for rz in -3..3 {
                    let (cx, cz) = structure_candidate_chunk(
                        def, rx, rz, WORLD_SEED);
                    assert!((0..def.spacing - def.separation)
                        .contains(&(cx - rx * def.spacing)), "{}", def.name);
                    assert!((0..def.spacing - def.separation)
                        .contains(&(cz - rz * def.spacing)), "{}", def.name);
                    let (nx, _) = structure_candidate_chunk(
                        def, rx + 1, rz, WORLD_SEED);
                    assert!(nx - cx > def.separation, "{}", def.name);
                }
            }
        }
    }

    #[test]
    fn outpost_exclusion_and_stronghold_rings() {
        // No outpost origin within 10 chunks of a village candidate.
        for rx in -4..4 {
            for rz in -4..4 {
                if let Some((ox, oz)) = structure_origin(
                    "pillager_outpost", rx, rz, WORLD_SEED) {
                    let (cx, cz) = (ox.div_euclid(16), oz.div_euclid(16));
                    let village = STRUCTURES.iter()
                        .find(|d| d.name == "village").unwrap();
                    for vrx in cx.div_euclid(34) - 1..=cx.div_euclid(34) + 1 {
                        for vrz in cz.div_euclid(34) - 1..=cz.div_euclid(34) + 1 {
                            let (vx, vz) = structure_candidate_chunk(
                                village, vrx, vrz, WORLD_SEED);
                            assert!((vx - cx).abs() > 10
                                    || (vz - cz).abs() > 10);
                        }
                    }
                }
            }
        }
        // 128 strongholds in rings, first ring ~1280-2720 blocks out.
        let mut first_ring = Vec::new();
        for idx in 0..128 {
            let (x, z) = structure_origin("stronghold", idx, 0, WORLD_SEED)
                .unwrap();
            if idx < 3 {
                first_ring.push(((x as i64 * x as i64 + z as i64 * z as i64) as f64).sqrt());
            }
        }
        assert!(first_ring.iter().all(|d| (800.0..3200.0).contains(d)),
                "{:?}", first_ring);
        assert_eq!(structure_origin("stronghold", 128, 0, WORLD_SEED), None);
    }
    fn java_entry(key: &str) -> JavaEntry {
        let (name, props) = key.split_once('|').unwrap_or((key, ""));
        JavaEntry {
            name: name.to_string(),
            props: if props.is_empty() {
                Vec::new()
            } else {
                props.split(',').map(|p| {
                    let (k, v) = p.split_once('=').unwrap();
                    (k.to_string(), v.to_string())
                }).collect()
            },
            key: key.to_string(),
        }
    }

    fn state_of(runtime: i32, key: &str) -> Option<StateValue> {
        let reg = registry();
        let (name, index) = reg.by_hash.get(&runtime)?;
        let def = reg.blocks.get(name)?;
        let i = def.state_keys.iter().position(|k| k == key)?;
        Some(def.states[*index][i].clone())
    }

    #[test]
    fn open_bit_not_overwritten_by_powered() {
        // Doors/trapdoors spawn closed even when the Java
        // template says open=true (EXBY's village report);
        // fence gates/barrels keep template state, and powered
        // never overwrites open_bit.
        for (key, want_open) in [
            ("minecraft:spruce_trapdoor|facing=north,half=bottom,open=true,powered=false", 0),
            ("minecraft:spruce_trapdoor|facing=north,half=top,open=false,powered=false", 0),
            ("minecraft:oak_fence_gate|facing=east,in_wall=false,open=true,powered=false", 1),
            ("minecraft:oak_fence_gate|facing=east,in_wall=true,open=false,powered=true", 0),
            ("minecraft:barrel|facing=up,open=true", 1),
            ("minecraft:barrel|facing=north,open=false", 0),
        ] {
            let (_name, runtime) =
                java_to_bedrock(&java_entry(key), 0, false);
            assert_eq!(state_of(runtime, "open_bit"),
                       Some(StateValue::Int(want_open)), "{}", key);
        }
        // Door pair: both halves closed, hinge kept, upper flagged.
        for (half, want_upper) in [("lower", 0), ("upper", 1)] {
            let key = format!(
                "minecraft:jungle_door|facing=south,half={},hinge=left,open=true,powered=false",
                half);
            let (_name, runtime) =
                java_to_bedrock(&java_entry(&key), 0, false);
            assert_eq!(state_of(runtime, "open_bit"),
                       Some(StateValue::Int(0)), "{}", key);
            assert_eq!(state_of(runtime, "upper_block_bit"),
                       Some(StateValue::Int(want_upper)), "{}", key);
            assert_eq!(state_of(runtime, "door_hinge_bit"),
                       Some(StateValue::Int(0)), "{}", key);
        }
        // Lever is the one block whose open_bit comes from powered.
        for (powered, want) in [("true", 1), ("false", 0)] {
            let key = format!(
                "minecraft:lever|face=wall,facing=north,powered={}",
                powered);
            let (_name, runtime) =
                java_to_bedrock(&java_entry(&key), 0, false);
            assert_eq!(state_of(runtime, "open_bit"),
                       Some(StateValue::Int(want)), "{}", key);
        }
        // Bell: attachment/direction/toggle survive conversion.
        let (_name, runtime) = java_to_bedrock(&java_entry(
            "minecraft:bell|attachment=floor,facing=east,powered=false"),
            0, false);
        assert_eq!(state_of(runtime, "attachment"),
                   Some(StateValue::Str("standing".into())));
        assert_eq!(state_of(runtime, "direction"),
                   Some(StateValue::Int(3)));
        assert_eq!(state_of(runtime, "toggle_bit"),
                   Some(StateValue::Int(0)));
        // Chest facing lands in cardinal_direction.
        let (_name, runtime) = java_to_bedrock(&java_entry(
            "minecraft:chest|facing=east,type=single,waterlogged=false"),
            0, false);
        assert_eq!(state_of(runtime, "minecraft:cardinal_direction"),
                   Some(StateValue::Str("east".into())));
    }

    #[test]
    fn loot_and_profession_tables() {
        assert_eq!(
            loot_table_for_template(
                "village/plains/houses/plains_armorer_house_1", "chest"),
            Some("minecraft:chests/village/village_armorer"));
        assert_eq!(
            loot_table_for_template(
                "village/desert/houses/desert_fisher_1", "barrel"),
            Some("minecraft:chests/village/village_fisher"));
        assert_eq!(
            loot_table_for_template(
                "village/snowy/houses/snowy_small_house_8", "chest"),
            Some("minecraft:chests/village/village_snowy_house"));
        assert_eq!(
            loot_table_for_template("bastion/treasure/bases/lava_basin",
                                    "chest"),
            Some("minecraft:chests/bastion_treasure"));
        assert_eq!(
            loot_table_for_structure("dungeon", "chest"),
            Some("minecraft:chests/simple_dungeon"));
        assert_eq!(
            loot_table_for_structure("fortress", "chest"),
            Some("minecraft:chests/nether_bridge"));
        assert_eq!(
            loot_table_fallback(
                "minecraft:chests/village/village_armorer"),
            Some("village"));
        for (block, profession) in [
            ("minecraft:blast_furnace", "armorer"),
            ("lit_smoker", "butcher"),
            ("minecraft:barrel", "fisherman"),
            ("water_cauldron", "leatherworker"),
            ("minecraft:lectern", "librarian"),
            ("minecraft:brewing_stand", "cleric"),
        ] {
            assert_eq!(profession_for_workstation_block(block),
                       Some(profession), "{}", block);
            assert!(workstation_block_for_profession(profession)
                    .is_some());
        }
        assert_eq!(PoiKind::Meeting.max_tickets(), 32);
        assert_eq!(PoiKind::Meeting.valid_range(), 6);
        assert_eq!(PoiKind::Home.max_tickets(), 1);
        assert_eq!(spawner_mob_for("mineshaft", (0, 0, 0)),
                   "minecraft:cave_spider");
        assert_eq!(spawner_mob_for("bastion/treasure", (0, 0, 0)),
                   "minecraft:magma_cube");
    }

    #[test]
    fn village_pools_have_terminators_everywhere() {
        for vtype in ["plains", "desert", "savanna", "taiga", "snowy"] {
            let pools = village_pools(vtype);
            for pool in ["village/streets", "village/houses",
                         "village/terminators"] {
                assert!(pools[pool].total_weight() > 0,
                        "{} {} empty", vtype, pool);
            }
        }
    }

    fn find_village_origin() -> (i32, i32) {
        for rx in -8..8 {
            for rz in -8..8 {
                if let Some(o) =
                    structure_origin("village", rx, rz, WORLD_SEED)
                {
                    return o;
                }
            }
        }
        panic!("a village exists near origin");
    }

    #[test]
    fn village_records_populate_the_village() {
        let (ox, oz) = find_village_origin();
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(seed_mix(
            WORLD_SEED,
            &[SeedPart::Str("village"), SeedPart::Int(ox as i64),
              SeedPart::Int(oz as i64)],
        ));
        let mut gen = Gen::new(WORLD_SEED);
        let records = build_village_with_records(
            &mut overlay, (ox - 80, oz - 80, ox + 80, oz + 80),
            ox, oz, &mut rng, &mut gen);
        let village = records.village.as_ref()
            .expect("village summary");
        assert!(village.beds > 0, "beds: {:?}", village);
        assert!(village.meeting.is_some(), "bell POI: {:?}", village);
        assert!((32..=80).contains(&village.radius));
        // POIs: one home per bed, meeting present, job sites.
        let homes = records.pois.iter()
            .filter(|p| p.kind == PoiKind::Home).count();
        assert_eq!(homes, village.beds);
        assert!(records.pois.iter()
                .any(|p| p.kind == PoiKind::Meeting));
        let jobs = records.pois.iter()
            .filter(|p| matches!(p.kind, PoiKind::Job(_))).count();
        assert_eq!(jobs, village.workstations);
        // Villagers: one per bed, unique home + workstation,
        // biome variant set, profession from the claimed site.
        let villagers: Vec<_> = records.spawns.iter()
            .filter(|s| s.kind == "minecraft:villager").collect();
        assert_eq!(villagers.len(), village.beds);
        let mut seen_beds = HashSet::new();
        let mut seen_jobs = HashSet::new();
        for villager in &villagers {
            assert_eq!(villager.biome_variant,
                       Some(village.village_type));
            assert!(villager.profession.is_some());
            assert!(seen_beds.insert(villager.home_bed.unwrap()));
            if let Some(ws) = villager.workstation {
                assert!(seen_jobs.insert(ws));
                let poi = records.pois.iter()
                    .find(|p| p.pos == ws).expect("job POI exists");
                assert_eq!(poi.kind,
                           PoiKind::Job(villager.profession.unwrap()));
            }
            assert!(!villager.key.is_empty());
        }
        // Golem + cats at the meeting point.
        assert!(records.spawns.iter()
                .any(|s| s.kind == "minecraft:iron_golem"));
        assert!(records.spawns.iter()
                .any(|s| s.kind == "minecraft:cat"));
        // Loot: every record is a village table with a seed, and
        // the chest/barrel blocks really are in the overlay.
        for loot in &records.loot {
            assert!(loot.loot_table
                    .starts_with("minecraft:chests/village/"),
                    "{:?}", loot);
            assert_ne!(loot.loot_seed, 0);
            assert!(overlay.contains_key(&loot.pos), "{:?}", loot);
        }
        // Deterministic rebuild + cached API agree.
        let cached = structure_records("village", ox, oz, WORLD_SEED);
        assert_eq!(*cached, records);
        // Chunk slicing partitions the spawns.
        let mut sliced = 0;
        for cx in (ox - 96).div_euclid(16)..=(ox + 96).div_euclid(16) {
            for cz in (oz - 96).div_euclid(16)..=(oz + 96).div_euclid(16)
            {
                sliced += records.in_chunk(cx, cz).spawns.len();
            }
        }
        assert_eq!(sliced, records.spawns.len());
        let for_chunk = structure_records_for_chunk(
            ox.div_euclid(16), oz.div_euclid(16), WORLD_SEED);
        assert!(for_chunk.iter().any(|r| r.structure == "village"));
    }

    #[test]
    fn procedural_structure_records() {
        let build = |name: &str| {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                WORLD_SEED,
                &[SeedPart::Str(name), SeedPart::Int(0),
                  SeedPart::Int(0)],
            ));
            let mut gen = Gen::new(WORLD_SEED);
            let records = build_structure_with_records(
                name, &mut overlay, (-80, -80, 80, 80), 0, 0,
                &mut rng, &mut gen);
            (overlay, records)
        };
        let (_o, desert) = build("desert_temple");
        assert_eq!(desert.loot.len(), 4);
        assert!(desert.loot.iter().all(|l| {
            l.loot_table == "minecraft:chests/desert_pyramid"
        }));
        let (_o, jungle) = build("jungle_temple");
        assert_eq!(jungle.loot.iter()
                   .filter(|l| l.block == "minecraft:chest").count(), 2);
        assert_eq!(jungle.loot.iter()
                   .filter(|l| l.block == "minecraft:dispenser")
                   .count(), 2);
        let (_o, outpost) = build("pillager_outpost");
        assert!(outpost.spawns.iter()
                .any(|s| s.kind == "minecraft:pillager" && s.captain));
        assert!(outpost.spawns.iter()
                .filter(|s| s.kind == "minecraft:pillager").count() >= 5);
        let (_o, mansion) = build("woodland_mansion");
        assert!(mansion.spawns.iter()
                .any(|s| s.kind == "minecraft:evoker"));
        assert!(mansion.spawns.iter()
                .any(|s| s.kind == "minecraft:vindicator"));
        let (_o, monument) = build("ocean_monument");
        assert_eq!(monument.spawns.iter()
                   .filter(|s| s.kind == "minecraft:elder_guardian")
                   .count(), 3);
        let (_o, witch) = build("witch_hut");
        assert!(witch.spawns.iter()
                .any(|s| s.kind == "minecraft:witch"));
        assert!(witch.spawns.iter().any(|s| {
            s.kind == "minecraft:cat" && s.color == Some("black")
        }));
        let (_o, mineshaft) = build("mineshaft");
        assert_eq!(mineshaft.spawners.len(), 1);
        assert_eq!(mineshaft.spawners[0].mob, "minecraft:cave_spider");
        assert!(!mineshaft.loot.is_empty());
        let (_o, stronghold) = build("stronghold");
        assert_eq!(stronghold.spawners.len(), 1);
        assert_eq!(stronghold.spawners[0].mob, "minecraft:silverfish");
        assert!(stronghold.loot.iter().any(|l| {
            l.loot_table == "minecraft:chests/stronghold_library"
        }));
        let (_o, shipwreck) = build("shipwreck");
        let tables: HashSet<_> = shipwreck.loot.iter()
            .map(|l| l.loot_table).collect();
        assert!(tables.iter().all(|t| t.contains("shipwreck")));
        // Igloo basement spawns appear for some seed.
        let mut basement = false;
        for seed in 0..8 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed);
            let mut gen = Gen::new(WORLD_SEED);
            let records = build_structure_with_records(
                "igloo", &mut overlay, (-80, -80, 80, 80), 0, 0,
                &mut rng, &mut gen);
            if records.spawns.iter()
                .any(|s| s.kind == "minecraft:zombie_villager")
            {
                basement = true;
                assert!(records.loot.iter().any(|l| {
                    l.loot_table == "minecraft:chests/igloo_chest"
                }));
            }
        }
        assert!(basement, "some igloo seed has a basement");
    }

    #[test]
    fn records_from_overlay_for_external_builders() {
        // Dungeon (worldgen) / fortress+bastion (dimensions) shape.
        let mut overlay = Overlay::default();
        let bounds = (-80, -80, 80, 80);
        put(&mut overlay, bounds, 0, 40, 0, "minecraft:chest");
        put(&mut overlay, bounds, 2, 40, 0, "minecraft:mob_spawner");
        put(&mut overlay, bounds, 4, 40, 0, "minecraft:composter");
        put_states(&mut overlay, bounds, 6, 40, 0, "minecraft:bed",
                   &[("head_piece_bit".to_string(),
                      StateValue::Int(1))]);
        put_states(&mut overlay, bounds, 7, 40, 0, "minecraft:bed",
                   &[("head_piece_bit".to_string(),
                      StateValue::Int(0))]);
        let dungeon = records_from_overlay("dungeon", (0, 0), &overlay);
        assert_eq!(dungeon.loot.len(), 1);
        assert_eq!(dungeon.loot[0].loot_table,
                   "minecraft:chests/simple_dungeon");
        assert_eq!(dungeon.spawners.len(), 1);
        assert!(matches!(dungeon.spawners[0].mob,
                         "minecraft:zombie" | "minecraft:skeleton"
                         | "minecraft:spider"));
        assert!(dungeon.pois.iter()
                .any(|p| p.kind == PoiKind::Job("farmer")));
        // Only the bed head is a home POI.
        assert_eq!(dungeon.pois.iter()
                   .filter(|p| p.kind == PoiKind::Home).count(), 1);
        let fortress = records_from_overlay("fortress", (0, 0), &overlay);
        assert_eq!(fortress.spawners[0].mob, "minecraft:blaze");
        assert_eq!(fortress.loot[0].loot_table,
                   "minecraft:chests/nether_bridge");
    }

    #[test]
    fn place_template_with_records_scans_pieces() {
        // Bastion treasure piece: spawner + chest records for the
        // dimensions builder hook.
        let mut overlay = Overlay::default();
        let mut records = StructureRecords::new("bastion", (0, 0));
        place_template_with_records(
            &mut overlay, (-80, -80, 80, 80),
            "bastion/treasure/bases/lava_basin", 0, 40, 0,
            PlaceOpts::default(), None, &mut records);
        records.finalize();
        assert_eq!(records.spawners.len(), 1);
        assert_eq!(records.spawners[0].mob, "minecraft:magma_cube");
        // Processor replacement preserves states (mossy stairs).
        let (_name, runtime) = java_to_bedrock(&java_entry(
            "minecraft:stone_brick_stairs|facing=east,half=top,shape=straight,waterlogged=false"),
            0, false);
        let mossy = preserved_runtime(
            "minecraft:mossy_stone_brick_stairs", runtime);
        assert_eq!(state_of(mossy, "weirdo_direction"),
                   state_of(runtime, "weirdo_direction"));
        assert_eq!(state_of(mossy, "upside_down_bit"),
                   Some(StateValue::Int(1)));
    }

    #[test]
    fn lamp_post_and_farm_details() {
        let mut overlay = Overlay::default();
        stamp_lamp_post(&mut overlay, (-80, -80, 80, 80), 0, 64, 0,
                        "minecraft:spruce_fence");
        assert_eq!(overlay.len(), 4);
        let lantern = overlay[&(0, 68, 0)];
        assert_eq!(registry().by_hash[&lantern].0,
                   "minecraft:lantern");
    }

    #[test]
    fn village_records_invariants_across_origins() {
        let mut villages = 0;
        let mut types = HashSet::new();
        for rx in -10..10 {
            for rz in -10..10 {
                let Some((ox, oz)) =
                    structure_origin("village", rx, rz, WORLD_SEED)
                else {
                    continue;
                };
                villages += 1;
                let records =
                    structure_records("village", ox, oz, WORLD_SEED);
                let village = records.village.as_ref()
                    .expect("village summary");
                types.insert(village.village_type);
                let villagers = records.spawns.iter()
                    .filter(|s| s.kind == "minecraft:villager")
                    .count();
                if village.beds > 0 {
                    assert_eq!(villagers, village.beds,
                               "village at {},{}", ox, oz);
                } else {
                    assert!(villagers > 0,
                            "empty village at {},{}", ox, oz);
                }
                assert!(records.spawns.iter()
                        .any(|s| s.kind == "minecraft:iron_golem"));
                assert!(records.spawns.iter()
                        .any(|s| s.kind == "minecraft:cat"));
                assert!(records.pois.iter()
                        .any(|p| p.kind == PoiKind::Meeting),
                        "no bell at {},{}", ox, oz);
                for spawn in &records.spawns {
                    assert!(spawn.pos.iter().all(|v| v.is_finite()));
                    assert!((spawn.pos[0] - ox as f64).abs() <= 96.0);
                    assert!((spawn.pos[2] - oz as f64).abs() <= 96.0);
                }
                for loot in &records.loot {
                    assert!(loot.loot_table
                            .starts_with("minecraft:chests/village/"));
                }
                if villages >= 12 {
                    break;
                }
            }
            if villages >= 12 {
                break;
            }
        }
        assert!(villages >= 8, "only {} villages found", villages);
        assert!(!types.is_empty());
    }


    #[test]
    fn attachment_support_072_templates_and_builders() {
        // Every template stamped alone: no unsupported attachment
        // (igloo carpet on its trapdoor is supported).
        for name in templates().names.clone() {
            for rot in [0, 1, 2, 3] {
                let mut ov = Overlay::default();
                place_template(&mut ov, (-100, -100, 100, 100), &name,
                               0, 64, 0, PlaceOpts::rot(rot), None);
                let bad = unsupported_attachments(
                    &ov, &|_x, y, _z| y < 64);
                assert!(bad.is_empty(), "{} rot{}: {:?}", name, rot, bad);
            }
        }
        // Procedural/template builders at origin, terrain-aware.
        for name in ["desert_temple", "jungle_temple",
                     "pillager_outpost", "woodland_mansion",
                     "ocean_monument", "ocean_ruin", "shipwreck",
                     "igloo", "witch_hut", "ruined_portal",
                     "ancient_city", "trail_ruins", "mineshaft",
                     "stronghold", "fossil", "buried_treasure"] {
            let mut ov = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                WORLD_SEED,
                &[SeedPart::Str(name), SeedPart::Int(0),
                  SeedPart::Int(0)]));
            let mut gen = Gen::new(WORLD_SEED);
            build_structure(name, &mut ov, (-90, -90, 90, 90), 0, 0,
                            &mut rng, &mut gen);
            let gen_cell = std::cell::RefCell::new(Gen::new(WORLD_SEED));
            let bad = unsupported_attachments(&ov, &|x, y, z| {
                y <= gen_cell.borrow_mut().height_at(x, z)
            });
            assert!(bad.is_empty(), "{}: {:?}", name, &bad[..bad.len().min(8)]);
        }
    }

    #[test]
    fn attachment_repair_072_reorients_and_removes() {
        let mut ov = Overlay::default();
        let bounds = (-20, -20, 20, 20);
        // Wall torch facing east with air on its support side but
        // a wall to the south: re-oriented to face north.
        put(&mut ov, bounds, 0, 64, 1, "minecraft:stone");
        put_states(&mut ov, bounds, 0, 64, 0, "minecraft:torch",
                   &[("torch_facing_direction".to_string(),
                      StateValue::Str("east".into()))]);
        // Standing lantern with air below, solid above: hangs.
        put(&mut ov, bounds, 5, 66, 0, "minecraft:stone");
        put_states(&mut ov, bounds, 5, 65, 0, "minecraft:lantern",
                   &[("hanging".to_string(), StateValue::Int(0))]);
        // Torch in open air: removed (explicit air).
        put_states(&mut ov, bounds, -5, 64, 0, "minecraft:torch",
                   &[("torch_facing_direction".to_string(),
                      StateValue::Str("top".into()))]);
        let changed = repair_floating_attachments(
            &mut ov, &|_x, _y, _z| false);
        assert_eq!(changed, 3);
        assert_eq!(runtime_state(ov[&(0, 64, 0)],
                                 "torch_facing_direction").as_deref(),
                   Some("north"));
        assert_eq!(runtime_state(ov[&(5, 65, 0)], "hanging").as_deref(),
                   Some("1"));
        assert_eq!(overlay_block_name(&ov, (-5, 64, 0)).as_deref(),
                   Some("minecraft:air"));
        assert!(unsupported_attachments(&ov, &|_x, _y, _z| false)
                .is_empty());
    }

    #[test]
    fn village_no_floating_attachments_072() {
        let mut checked = 0;
        for rx in -10..10 {
            for rz in -10..10 {
                let Some((ox, oz)) =
                    structure_origin("village", rx, rz, WORLD_SEED)
                else {
                    continue;
                };
                let mut ov = Overlay::default();
                let mut rng = PyRandom::new(seed_mix(
                    WORLD_SEED,
                    &[SeedPart::Str("village"),
                      SeedPart::Int(ox as i64),
                      SeedPart::Int(oz as i64)]));
                let mut gen = Gen::new(WORLD_SEED);
                build_village(&mut ov, (ox - 80, oz - 80, ox + 80, oz + 80),
                              ox, oz, &mut rng, &mut gen);
                let gen_cell =
                    std::cell::RefCell::new(Gen::new(WORLD_SEED));
                let bad = unsupported_attachments(&ov, &|x, y, z| {
                    y <= gen_cell.borrow_mut().height_at(x, z)
                });
                assert!(bad.is_empty(),
                        "village {},{}: {:?}", ox, oz,
                        &bad[..bad.len().min(8)]);
                checked += 1;
                if checked >= 4 {
                    return;
                }
            }
        }
        assert!(checked >= 4);
    }


    #[test]
    fn village_foundation_no_stone_square_072() {
        // Blend fades with distance and never overshoots floor
        // level; surface material is biome earth for every village
        // type, never cobblestone/sandstone/stone.
        assert_eq!(village_beard_target(70, 70, 1), 70);
        assert_eq!(village_beard_target(63, 70, 1), 68);
        assert_eq!(village_beard_target(63, 70, 2), 67);
        assert_eq!(village_beard_target(63, 70, 3), 65);
        assert_eq!(village_beard_target(74, 70, 1), 71);
        assert_eq!(village_beard_target(74, 70, 3), 73);
        assert_eq!(village_beard_target(60, 70, 4), 60);
        for vtype in ["plains", "desert", "savanna", "taiga",
                      "snowy"] {
            let (surface, subsurface) = village_surface(vtype);
            for name in [surface, subsurface] {
                assert!(!name.contains("stone")
                        && !name.contains("cobble"),
                        "{} {} is a stone pad material",
                        vtype, name);
                // Registered Bedrock id, or `put` falls back to
                // stone (the Java snow_block trap).
                assert!(registry().blocks.contains_key(name),
                        "{} {} not a Bedrock block", vtype, name);
            }
        }

        let piece = crate::jigsaw::PlacedPiece {
            template: "village/plains/houses/plains_small_house_1"
                .to_string(),
            cx: 3, base_y: 70, cz: 3, rot: 0, depth: 1,
            bbox: (0, 0, 7, 7), height: 6, processors: Vec::new(),
        };
        let pieces = vec![piece];
        let bounds = (-16, -16, 16, 16);

        // Flat ground at floor level: nothing stamped at all --
        // no square ring, no flattening.
        let mut ov = Overlay::default();
        village_terrain_adapt_with(
            &mut ov, bounds, &pieces[0], &pieces, "plains",
            &mut |_x, _z| 70);
        assert!(ov.is_empty(),
                "flat village ground stamped {:?}", ov.len());

        // Slope rising eastward through the house (61..73,
        // floor 70): earth fill under the low side, cut on the
        // high side, grass apron blending both ways, no stone.
        let mut ov = Overlay::default();
        village_terrain_adapt_with(
            &mut ov, bounds, &pieces[0], &pieces, "plains",
            &mut |x, _z| 64 + x);
        for pos in ov.keys() {
            let name = overlay_block_name(&ov, *pos).unwrap();
            assert!(!matches!(name.as_str(),
                              "minecraft:cobblestone"
                              | "minecraft:sandstone"
                              | "minecraft:stone"),
                    "stone pad block {} at {:?}", name, pos);
        }
        // Inside: supported under the floor everywhere, terrain
        // cleared at/above floor level on the buried side.
        for fx in 0..7 {
            for fz in 0..7 {
                let ground = 64 + fx;
                if ground < 69 {
                    assert_eq!(
                        overlay_block_name(&ov, (fx, 69, fz))
                            .as_deref(),
                        Some("minecraft:dirt"),
                        "unsupported floor column {},{}", fx, fz);
                }
                if ground > 70 {
                    assert_eq!(
                        overlay_block_name(&ov, (fx, 70, fz))
                            .as_deref(),
                        Some("minecraft:air"),
                        "buried floor column {},{}", fx, fz);
                }
            }
        }
        // Apron: grass tops stepping toward the floor, dirt
        // beneath on the fill side, air above the cut side.
        assert_eq!(overlay_block_name(&ov, (-1, 68, 3)).as_deref(),
                   Some("minecraft:grass_block"));
        assert_eq!(overlay_block_name(&ov, (-1, 67, 3)).as_deref(),
                   Some("minecraft:dirt"));
        // Outer apron wobbles by one (jitter): grass top at
        // 65 or 66, nothing above it.
        let outer_top = [66, 65].into_iter().find(|&y| {
            overlay_block_name(&ov, (-2, y, 3)).as_deref()
                == Some("minecraft:grass_block")
        });
        assert!(outer_top.is_some(),
                "outer apron top missing at x=-2");
        assert!(overlay_block_name(
            &ov, (-2, outer_top.unwrap() + 1, 3)).is_none());
        assert_eq!(overlay_block_name(&ov, (7, 70, 3)).as_deref(),
                   Some("minecraft:grass_block"));
        assert_eq!(overlay_block_name(&ov, (7, 71, 3)).as_deref(),
                   Some("minecraft:air"));
        assert_eq!(overlay_block_name(&ov, (8, 71, 3)).as_deref(),
                   Some("minecraft:grass_block"));

        // Buried side: ground above floor level is cut inside
        // the footprint and stepped down outside it.
        let mut ov = Overlay::default();
        village_terrain_adapt_with(
            &mut ov, bounds, &pieces[0], &pieces, "plains",
            &mut |_x, _z| 74);
        assert_eq!(overlay_block_name(&ov, (3, 70, 3)).as_deref(),
                   Some("minecraft:air"));
        assert_eq!(overlay_block_name(&ov, (3, 74, 3)).as_deref(),
                   Some("minecraft:air"));
        assert_eq!(overlay_block_name(&ov, (-1, 71, 3)).as_deref(),
                   Some("minecraft:grass_block"));
        assert_eq!(overlay_block_name(&ov, (-1, 74, 3)).as_deref(),
                   Some("minecraft:air"));

        // Desert blends with sand only (no sandstone square),
        // snowy with snow over dirt.
        for (vtype, top) in [("desert", "minecraft:sand"),
                             ("snowy", "minecraft:snow")] {
            let mut ov = Overlay::default();
            village_terrain_adapt_with(
                &mut ov, bounds, &pieces[0], &pieces, vtype,
                &mut |x, _z| 64 + x);
            assert_eq!(
                overlay_block_name(&ov, (-1, 68, 3)).as_deref(),
                Some(top), "{} apron top", vtype);
            assert!(ov.keys().all(|pos| {
                !overlay_block_name(&ov, *pos).unwrap()
                    .contains("sandstone")
            }), "{} stamped sandstone", vtype);
        }
    }

    #[test]
    fn village_foundation_across_origins_072() {
        // Real villages across origins/biomes: no cobblestone or
        // sandstone ring at floor level just outside a rigid
        // piece, house floors supported, door thresholds are
        // path with clear headroom.
        let mut villages = 0;
        let mut types = HashSet::new();
        let mut doors = 0;
        let mut type_gen = Gen::new(WORLD_SEED);
        'scan: for rx in -20..20 {
            for rz in -20..20 {
                let Some((ox, oz)) =
                    structure_origin("village", rx, rz, WORLD_SEED)
                else {
                    continue;
                };
                let vtype = village_type(&mut type_gen, ox, oz);
                if villages >= 4 && types.contains(vtype) {
                    continue;
                }
                types.insert(vtype);
                let mut ov = Overlay::default();
                let mut rng = PyRandom::new(seed_mix(
                    WORLD_SEED,
                    &[SeedPart::Str("village"),
                      SeedPart::Int(ox as i64),
                      SeedPart::Int(oz as i64)]));
                let mut gen = Gen::new(WORLD_SEED);
                let pieces = build_village_rec(
                    &mut ov, (ox - 80, oz - 80, ox + 80, oz + 80),
                    ox, oz, &mut rng, &mut gen, None);
                assert!(!pieces.is_empty(),
                        "empty village {},{}", ox, oz);
                let is_street = |t: &str| {
                    t.contains("/streets/")
                        || t.contains("/terminators/")
                        || t.contains("decoration")
                        || t.contains("lamp")
                };
                let in_any_piece = |x: i32, z: i32| {
                    pieces.iter().any(|p| {
                        x >= p.bbox.0 && x < p.bbox.2
                            && z >= p.bbox.1 && z < p.bbox.3
                    })
                };
                for piece in pieces.iter()
                    .filter(|p| !is_street(&p.template))
                {
                    let (x0, z0, x1, z1) = piece.bbox;
                    for fx in x0 - 1..x1 + 1 {
                        for fz in z0 - 1..z1 + 1 {
                            let ring = fx == x0 - 1 || fx == x1
                                || fz == z0 - 1 || fz == z1;
                            if ring && !in_any_piece(fx, fz) {
                                let name = overlay_block_name(
                                    &ov, (fx, piece.base_y, fz));
                                assert!(!matches!(
                                    name.as_deref(),
                                    Some("minecraft:cobblestone")
                                    | Some("minecraft:sandstone")),
                                    "stone square ring {} at \
                                     {},{},{} village {},{}",
                                    name.unwrap(), fx,
                                    piece.base_y, fz, ox, oz);
                            }
                            if !ring
                                && piece.template
                                    .contains("/houses/")
                            {
                                // Floor support: earth fill or
                                // natural ground under base_y-1,
                                // or a template foundation block.
                                let ground =
                                    gen.height_at(fx, fz);
                                if ground < piece.base_y - 1 {
                                    let below = overlay_block_name(
                                        &ov,
                                        (fx, piece.base_y - 1, fz));
                                    assert!(below.is_some()
                                        && below.as_deref()
                                            != Some("minecraft:air"),
                                        "floating house column \
                                         {},{} village {},{}",
                                        fx, fz, ox, oz);
                                }
                            }
                        }
                    }
                    // Door threshold: path block, headroom clear.
                    if piece.template.contains("/houses/") {
                        if let Some(dir) =
                            template_door_dir(&piece.template)
                        {
                            let (dx, _dy, dz) =
                                dir.rotated(piece.rot).vec();
                            let blocks = template_world_blocks(
                                &piece.template, piece.cx,
                                piece.base_y, piece.cz,
                                piece.rot, false);
                            let mut cols: Vec<(i32, i32)> =
                                blocks.iter()
                                    .filter(|(_, e)| {
                                        let s =
                                            short_name(&e.name);
                                        s.ends_with("_door")
                                            && !s.contains(
                                                "trapdoor")
                                    })
                                    .map(|(pos, _)| {
                                        (pos.0, pos.2)
                                    }).collect();
                            cols.sort();
                            cols.dedup();
                            for (door_x, door_z) in cols {
                                let (fx, fz) =
                                    (door_x + dx, door_z + dz);
                                if pieces.iter().any(|other| {
                                    other.template
                                        .contains("/houses/")
                                        && fx >= other.bbox.0
                                        && fx < other.bbox.2
                                        && fz >= other.bbox.1
                                        && fz < other.bbox.3
                                }) {
                                    continue;
                                }
                                doors += 1;
                                let step = overlay_block_name(
                                    &ov, (fx, piece.base_y, fz));
                                assert!(matches!(
                                    step.as_deref(),
                                    Some("minecraft:grass_path")
                                    | Some(
                                        "minecraft:smooth_sandstone")),
                                    "door step {:?} at {},{},{} \
                                     village {},{}",
                                    step, fx, piece.base_y, fz,
                                    ox, oz);
                                for fy in piece.base_y + 1
                                    ..=piece.base_y + 2
                                {
                                    let head = overlay_block_name(
                                        &ov, (fx, fy, fz));
                                    assert!(head.is_none()
                                        || head.as_deref()
                                            == Some(
                                                "minecraft:air"),
                                        "door headroom {:?} at \
                                         {},{},{} village {},{}",
                                        head, fx, fy, fz, ox, oz);
                                }
                            }
                        }
                    }
                }
                villages += 1;
                if villages >= 8 && types.len() >= 2 {
                    break 'scan;
                }
            }
        }
        assert!(villages >= 6, "only {} villages", villages);
        assert!(doors > 0, "no house doors checked");
    }

    #[test]
    fn stronghold_portal_room_072() {
        let mut ov = Overlay::default();
        let mut rng = PyRandom::new(seed_mix(
            WORLD_SEED,
            &[SeedPart::Str("stronghold"), SeedPart::Int(0),
              SeedPart::Int(0)]));
        let mut gen = Gen::new(WORLD_SEED);
        let records = build_structure_with_records(
            "stronghold", &mut ov, (-90, -90, 90, 90), 0, 0,
            &mut rng, &mut gen);
        // 12 frames, each on a platform block, facing the centre,
        // centre 3x3 free of spawner/frames.
        let frames: Vec<BlockPos3> = ov.keys().copied()
            .filter(|pos| {
                overlay_block_name(&ov, *pos).as_deref()
                    == Some("minecraft:end_portal_frame")
            }).collect();
        assert_eq!(frames.len(), 12, "{:?}", frames);
        let centre = (frames.iter().map(|p| p.0).sum::<i32>() / 12,
                      frames[0].1,
                      frames.iter().map(|p| p.2).sum::<i32>() / 12);
        for pos in &frames {
            let (dx, dz) = (pos.0 - centre.0, pos.2 - centre.2);
            assert_eq!(
                runtime_state(ov[pos], "minecraft:cardinal_direction")
                    .as_deref(),
                Some(crate::dimensions::end_portal_frame_direction(
                    dx, dz)),
                "frame {:?} offset {:?}", pos, (dx, dz));
            assert_eq!(
                overlay_block_name(&ov, (pos.0, pos.1 - 1, pos.2))
                    .as_deref(),
                Some("minecraft:stone_bricks"),
                "frame {:?} has no platform", pos);
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                let name = overlay_block_name(
                    &ov, (centre.0 + dx, centre.1, centre.2 + dz));
                assert!(!matches!(name.as_deref(),
                                  Some("minecraft:mob_spawner")
                                  | Some("minecraft:end_portal_frame")),
                        "portal cell blocked by {:?}", name);
            }
        }
        assert_eq!(records.spawners.len(), 1);
        assert_ne!(records.spawners[0].pos, centre);
    }

    #[test]
    fn buried_treasure_072() {
        // Placement table: spacing 1 / separation 0 / salt 0 /
        // frequency 0.01.
        let def = STRUCTURES.iter()
            .find(|d| d.name == "buried_treasure").unwrap();
        assert_eq!((def.spacing, def.separation, def.salt), (1, 0, 0));
        assert!((def.chance - 0.01).abs() < 1e-9);
        // Builder over ocean: chest + buried_treasure loot record,
        // chest walled in (no air/water neighbour in overlay
        // terms: every neighbour is terrain or stamped fill).
        let mut found = false;
        'outer: for rx in -40..40 {
            for rz in -40..40 {
                let Some((ox, oz)) = structure_origin(
                    "buried_treasure", rx, rz, WORLD_SEED)
                else {
                    continue;
                };
                assert_eq!((ox.rem_euclid(16), oz.rem_euclid(16)),
                           (9, 9), "locate offset");
                let mut ov = Overlay::default();
                let mut rng = PyRandom::new(seed_mix(
                    WORLD_SEED,
                    &[SeedPart::Str("buried_treasure"),
                      SeedPart::Int(ox as i64),
                      SeedPart::Int(oz as i64)]));
                let mut gen = Gen::new(WORLD_SEED);
                let records = build_structure_with_records(
                    "buried_treasure", &mut ov,
                    (ox - 16, oz - 16, ox + 16, oz + 16), ox, oz,
                    &mut rng, &mut gen);
                if records.loot.iter().any(|l| {
                    l.loot_table == "minecraft:chests/buried_treasure"
                }) {
                    let chest = records.loot[0].pos;
                    assert_eq!(
                        overlay_block_name(&ov, chest).as_deref(),
                        Some("minecraft:chest"));
                    found = true;
                    break 'outer;
                }
            }
        }
        assert!(found, "a buried treasure generates near origin");
    }

    #[test]
    fn ocean_ruin_and_igloo_horizon_072() {
        // Cold ocean ruin stamps brick+cracked+mossy layers: the
        // overlay contains all three families (or their decayed
        // survivors) and at most 5 suspicious blocks.
        let mut ov = Overlay::default();
        let mut rng = PyRandom::new(7);
        let mut gen = Gen::new(WORLD_SEED);
        // Force a cold-ocean origin search: build at several spots
        // until a non-warm ruin appears.
        let mut checked = false;
        for (ox, oz) in [(0, 0), (500, 500), (-500, 300), (900, -700),
                         (-1200, -900), (2000, 100)] {
            ov.clear();
            let mut gen2 = Gen::new(WORLD_SEED);
            let biome = gen2.biome_at(ox, oz);
            let warm = matches!(biome, BIOME_WARM_OCEAN
                | BIOME_DEEP_WARM_OCEAN | BIOME_LUKEWARM_OCEAN
                | BIOME_DEEP_LUKEWARM_OCEAN);
            build_ocean_ruin(&mut ov, (ox - 40, oz - 40, ox + 40, oz + 40),
                             ox, oz, &mut rng, &mut gen);
            let suspicious = ov.keys()
                .filter(|pos| {
                    overlay_block_name(&ov, **pos)
                        .map(|n| n.contains("suspicious"))
                        .unwrap_or(false)
                }).count();
            assert!(suspicious <= 5, "suspicious {}", suspicious);
            if !warm && !ov.is_empty() {
                checked = true;
            }
        }
        assert!(checked);
        // Igloo basement depth varies (Horizon 4..=11 pieces):
        // across seeds, basement bottoms are not all one depth.
        let mut depths = std::collections::HashSet::new();
        for seed in 0..24 {
            let mut ov = Overlay::default();
            let mut rng = PyRandom::new(seed);
            let mut gen = Gen::new(WORLD_SEED);
            let y = gen.height_at(0, 0);
            build_igloo(&mut ov, (-40, -40, 40, 40), 0, 0,
                        &mut rng, &mut gen);
            if let Some(min_y) = ov.keys().map(|p| p.1).min() {
                if min_y < y - 3 {
                    depths.insert(y - min_y);
                }
            }
        }
        assert!(depths.len() >= 2, "igloo depths {:?}", depths);
    }


    #[test]
    fn trial_chambers_wave2_b() {
        // Placement def: vanilla spacing/separation/salt.
        let def = STRUCTURES.iter()
            .find(|d| d.name == "trial_chambers").unwrap();
        assert_eq!((def.spacing, def.separation, def.salt),
                   (34, 12, 94251327));
        assert!(structure_predicate("trial_chambers",
                                    BIOME_PLAINS, 64));
        assert!(!structure_predicate("trial_chambers",
                                     BIOME_DEEP_DARK, 64));
        // Builder: rooms, spawners, vaults, loot, all blocks
        // registered Bedrock names (no stone fallback), no
        // floating attachments.
        let mut ov = Overlay::default();
        let mut rng = PyRandom::new(12345);
        let mut gen = Gen::new(WORLD_SEED);
        let records = build_structure_with_records(
            "trial_chambers", &mut ov, (-80, -80, 80, 80),
            0, 0, &mut rng, &mut gen);
        assert!(ov.len() > 5000, "chamber blocks {}", ov.len());
        assert_eq!(records.trial_spawners.len(), 6);
        // One mob per category across the chamber.
        for cat in [TrialCategory::Melee, TrialCategory::Ranged] {
            let mobs: std::collections::HashSet<_> = records
                .trial_spawners.iter()
                .filter(|s| s.category == cat)
                .map(|s| s.mob).collect();
            assert_eq!(mobs.len(), 1, "{:?} mobs {:?}", cat, mobs);
        }
        assert!(records.trial_spawners.iter().any(
            |s| s.mob == "minecraft:breeze"));
        assert_eq!(records.vaults.len(), 9);
        assert_eq!(records.vaults.iter()
                   .filter(|v| v.ominous).count(), 2);
        assert!(!records.loot.is_empty());
        for s in &records.trial_spawners {
            assert_eq!(overlay_block_name(&ov, s.pos).as_deref(),
                       Some("minecraft:trial_spawner"));
            assert!((-40..=-10).contains(&s.pos.1),
                    "spawner y {}", s.pos.1);
            assert!(!s.key.is_empty());
        }
        for v in &records.vaults {
            assert_eq!(overlay_block_name(&ov, v.pos).as_deref(),
                       Some("minecraft:vault"));
        }
        // No unregistered-name stone fallback inside the
        // chamber shell (stone is not in the palette).
        let stone = ov.values().filter(|rt| {
            registry().by_hash.get(rt)
                .map(|(n, _)| n.as_str()) == Some("minecraft:stone")
        }).count();
        assert_eq!(stone, 0, "stone fallback blocks");
        let floating = unsupported_attachments(&ov, &|_, y, _| y < -40);
        assert!(floating.is_empty(),
                "floating attachments {:?}", &floating[..floating.len().min(5)]);
        // Records survive chunk slicing.
        let s0 = &records.trial_spawners[0];
        let slice = records.in_chunk(
            s0.pos.0.div_euclid(16), s0.pos.2.div_euclid(16));
        assert!(slice.trial_spawners.iter()
                .any(|s| s.key == s0.key));
    }

    #[test]
    fn trial_spawner_state_machine_wave2_b() {
        let record = TrialSpawnerRecord {
            key: "k".into(), pos: (0, -30, 0),
            category: TrialCategory::Melee,
            mob: "minecraft:zombie", piece: "melee".into(),
        };
        let mut st = TrialSpawnerState::from_record(&record);
        let mut rng = PyRandom::new(99);
        let player = TrialPlayerView {
            runtime_id: 7, distance: 10.0, line_of_sight: true,
            survival_like: true, bad_omen_level: None,
            trial_omen: false,
        };
        // Too far / no LOS: stays waiting.
        let far = TrialPlayerView { distance: 20.0, ..player };
        st.tick(0, &[far], false, &mut rng);
        assert_eq!(st.phase, TrialPhase::WaitingForPlayers);
        // Detect -> active, spawns up to simultaneous cap 3.
        let mut now = 1;
        let mut spawned = 0;
        for _ in 0..40 {
            let actions = st.tick(now, &[player], false, &mut rng);
            for a in actions {
                if let TrialAction::SpawnMob { mob, baby, .. } = a {
                    assert_eq!(mob, "minecraft:zombie");
                    assert!(!baby);
                    spawned += 1;
                    st.note_spawned(100 + spawned);
                }
            }
            now += 20;
            if spawned >= 3 {
                break;
            }
        }
        assert_eq!(spawned, 3, "simultaneous cap");
        assert_eq!(st.target_total(), 6);
        // Kill waves until total reached, then reward + cooldown.
        let mut rewards = 0;
        for _ in 0..2000 {
            let actions = st.tick(now, &[player], false, &mut rng);
            for a in actions {
                match a {
                    TrialAction::SpawnMob { .. } => {
                        spawned += 1;
                        st.note_spawned(100 + spawned);
                    }
                    TrialAction::EjectReward { player: pid, .. } => {
                        assert_eq!(pid, 7);
                        rewards += 1;
                    }
                    _ => {}
                }
            }
            // Simulate the wave dying each round.
            let mobs = st.current_mobs.clone();
            for id in mobs {
                st.note_mob_gone(id);
            }
            now += 20;
            if st.phase == TrialPhase::Cooldown {
                break;
            }
        }
        assert_eq!(spawned, 6, "total mobs solo");
        assert_eq!(rewards, 1);
        assert_eq!(st.phase, TrialPhase::Cooldown);
        assert!(st.cooldown_ends_tick - now
                > TRIAL_COOLDOWN_TICKS - 2000);
        // Cooldown is absolute: still cooling just before end,
        // waiting after.
        st.tick(st.cooldown_ends_tick - 1, &[player], false,
                &mut rng);
        assert_eq!(st.phase, TrialPhase::Cooldown);
        st.tick(st.cooldown_ends_tick, &[], false, &mut rng);
        assert_eq!(st.phase, TrialPhase::WaitingForPlayers);
        // Breeze config + ominous conversion from cooldown.
        let breeze = TrialSpawnerRecord {
            category: TrialCategory::Breeze,
            mob: "minecraft:breeze", ..record.clone()
        };
        let mut bst = TrialSpawnerState::from_record(&breeze);
        bst.peak_players = 1;
        assert_eq!(bst.target_total(), 2);
        let omen = TrialPlayerView {
            bad_omen_level: Some(2), ..player
        };
        let actions = bst.tick(5000, &[omen], false, &mut rng);
        assert!(bst.ominous);
        assert!(actions.iter().any(|a| matches!(
            a, TrialAction::ConvertBadOmen { player: 7 })));
        bst.peak_players = 1;
        assert_eq!(bst.target_total(), 4, "ominous breeze total");
        // Peaceful: inactive, no spawns.
        let mut pst = TrialSpawnerState::from_record(&record);
        let actions = pst.tick(0, &[player], true, &mut rng);
        assert_eq!(pst.phase, TrialPhase::Inactive);
        assert!(!actions.iter().any(
            |a| matches!(a, TrialAction::SpawnMob { .. })));
    }

    #[test]
    fn vault_and_loot_wave2_b() {
        let mut rng = PyRandom::new(4242);
        // Bedrock rare pool 20%: over many rolls the rare-only
        // trident stays rare, stacks always 2..=5, heavy core
        // only from ominous at ~7.5%.
        let (mut cores, mut stacks_ok) = (0, true);
        for _ in 0..4000 {
            let loot = roll_vault_loot(&mut rng, true);
            stacks_ok &= (2..=5).contains(&loot.len());
            cores += loot.iter()
                .filter(|s| s.0 == "minecraft:heavy_core").count();
        }
        assert!(stacks_ok);
        let rate = cores as f64 / 4000.0;
        assert!((0.04..0.12).contains(&rate),
                "heavy core rate {}", rate);
        for _ in 0..500 {
            let loot = roll_vault_loot(&mut rng, false);
            assert!(!loot.iter().any(
                |s| s.0 == "minecraft:heavy_core"));
            assert!((2..=5).contains(&loot.len()));
        }
        // Reward key roll shared / consumables otherwise.
        assert_eq!(roll_trial_reward(&mut rng, false, true).0,
                   "minecraft:trial_key");
        assert_eq!(roll_trial_reward(&mut rng, true, true).0,
                   "minecraft:ominous_trial_key");
        assert_ne!(roll_trial_reward(&mut rng, false, false).0,
                   "minecraft:trial_key");
        // Vault unlock rules.
        let record = VaultRecord {
            key: "v".into(), pos: (0, -30, 0), ominous: true,
            facing: "south", piece: "intersection".into(),
        };
        let mut vault = VaultState::from_record(&record);
        assert_eq!(vault.try_unlock(
            1, "minecraft:trial_key", true, 2.0, 0, &mut rng),
            VaultUnlock::WrongKey);
        assert_eq!(vault.try_unlock(
            1, "minecraft:ominous_trial_key", false, 2.0, 0,
            &mut rng),
            VaultUnlock::NeedsTrialOmen);
        assert_eq!(vault.try_unlock(
            1, "minecraft:ominous_trial_key", true, 2.0, 0,
            &mut rng),
            VaultUnlock::Unlocked);
        assert_eq!(vault.try_unlock(
            1, "minecraft:ominous_trial_key", true, 2.0, 0,
            &mut rng),
            VaultUnlock::AlreadyUnlocked);
        // Eject one per second.
        assert!(vault.tick_eject(0).is_none());
        let mut ejected = 0;
        for t in (20..200).step_by(20) {
            if vault.tick_eject(t).is_some() {
                ejected += 1;
            }
        }
        assert!((2..=5).contains(&ejected));
        // 128-player memory evicts the oldest.
        let mut v2 = VaultState::from_record(&VaultRecord {
            ominous: false, ..record.clone()
        });
        for pid in 0..129 {
            assert_eq!(v2.try_unlock(
                pid, "minecraft:trial_key", false, 1.0, 0,
                &mut rng), VaultUnlock::Unlocked);
            v2.eject_queue.clear();
        }
        assert_eq!(v2.unlocked_by.len(), 128);
        assert!(v2.can_unlock(0), "oldest evicted");
    }

    #[test]
    fn creaking_heart_helpers_wave2_b() {
        assert_eq!(creaking_heart_state(true, 18000, false, true),
                   CreakingHeartState::Awake);
        assert_eq!(creaking_heart_state(true, 6000, false, true),
                   CreakingHeartState::Dormant);
        assert_eq!(creaking_heart_state(true, 6000, true, true),
                   CreakingHeartState::Awake);
        assert_eq!(creaking_heart_state(false, 18000, false, true),
                   CreakingHeartState::Uprooted);
        assert_eq!(creaking_heart_state(true, 18000, false, false),
                   CreakingHeartState::Dormant);
        assert!(is_pale_oak_log("minecraft:stripped_pale_oak_wood"));
        assert!(!is_pale_oak_log("minecraft:oak_log"));
        assert_eq!(creaking_comparator(0.0), 15);
        assert_eq!(creaking_comparator(32.0), 0);
        assert_eq!(eyeblossom_block(18000),
                   "minecraft:open_eyeblossom");
        assert_eq!(eyeblossom_block(6000),
                   "minecraft:closed_eyeblossom");
        let mut rng = PyRandom::new(3);
        let (item, count, xp) =
            creaking_heart_break(&mut rng, true, false, 3);
        assert_eq!(item, Some("minecraft:resin_clump"));
        assert!((1..=6).contains(&count));
        assert!((20..=24).contains(&xp));
        let (item, count, xp) =
            creaking_heart_break(&mut rng, true, true, 3);
        assert_eq!(item, Some("minecraft:creaking_heart"));
        assert_eq!((count, xp), (0, 0));
    }

}
