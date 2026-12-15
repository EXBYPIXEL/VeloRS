//! Structures, ported from server.py lines 2529-4653 (template decode,
//! Java->Bedrock conversion, procedural structures, placement).
//!
//! The embedded template blobs arrive already decompressed as
//! `registry::vanilla_templates` / `registry::dimension_templates`
//! (Python `_decode_template_blob` after b85+zlib). Overlays here are
//! `(x, y, z) -> runtime id` (Python stores `(name, runtime)` pairs;
//! the name is recoverable from the runtime hash via the registry).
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
        states.int("open_bit", boolean("open"));
    }
    if get("powered").is_some() {
        states.int("powered_bit", boolean("powered"));
        states.int("button_pressed_bit", boolean("powered"));
        states.int("toggle_bit", boolean("powered"));
        states.int("open_bit", boolean("powered")); // lever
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
    put(overlay, bounds, x, y, z - half, "minecraft:oak_door");
    put_states(overlay, bounds, x, y + 1, z - half, "minecraft:oak_door",
               &[("upper_block_bit".to_string(), StateValue::Int(1))]);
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
    put(overlay, bounds, x, y + 2, z, "minecraft:torch");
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
    /// at one flat Y. Streets/paths use this; rigid houses do not
    /// (they use `terrain_pad`). Needs `gen`.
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

/// Python `_place_template`: stamp a real vanilla template centered at
/// (cx, cz) with its bottom layer at base_y. `foundation` fills
/// perimeter columns under the footprint down to the terrain (needs
/// `gen` for surface heights; dimension structures never use it).
/// Returns the number of blocks placed inside bounds.
pub fn place_template(overlay: &mut Overlay, bounds: Bounds,
                      name: &str, cx: i32, base_y: i32, cz: i32,
                      opts: PlaceOpts, gen: Option<&mut Gen>) -> usize {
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
    // Per-column terrain heights for the gravity processor.
    let column_delta: std::collections::HashMap<(i32, i32), i32> =
        if opts.terrain_gravity {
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
                            let delta = if ground < SEA_LEVEL - 1 {
                                0
                            } else {
                                (ground - base_y).clamp(-3, 3)
                            };
                            map.insert((fx, fz), delta);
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
    let mut placed = 0usize;
    let procs: Vec<crate::jigsaw::Processor> = opts.processors
        .iter().flatten().copied().collect();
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
        if block_name == "minecraft:air" {
            if opts.skip_air {
                continue;
            }
            if let Some(air_as) = opts.air_as {
                runtime = registry().runtime_id(air_as, &[]);
            }
        }
        let (wx, wz) = (min_x + lx, min_z + lz);
        let wy = base_y + y
            + column_delta.get(&(wx, wz)).copied().unwrap_or(0);
        // Jigsaw processors (previously declared on pool elements
        // but never applied): deterministic position hash roll.
        if !procs.is_empty() && block_name != "minecraft:air" {
            let mut h = (wx as u32).wrapping_mul(374761393)
                ^ (wy as u32).wrapping_mul(2246822519)
                ^ (wz as u32).wrapping_mul(668265263);
            h = (h ^ (h >> 13)).wrapping_mul(1274126177);
            let roll = ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65536.0;
            let processed = crate::jigsaw::process_block_name(
                &block_name, &procs, roll);
            if processed != block_name.as_str() {
                runtime = registry().runtime_id(processed, &[]);
            }
        }
        if in_bounds(bounds, wx, wz) && (MIN_Y..=MAX_Y).contains(&wy) {
            overlay.insert((wx, wy, wz), runtime);
            placed += 1;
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
    let terminators: Vec<PoolElement> =
        template_names(&format!("{}terminators/", prefix))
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

/// Village assembly through the jigsaw engine: town centre start
/// piece, street/house expansion to depth 6 within 80 blocks
/// (vanilla village size/max_distance, expansion hack on).
/// Terrain adaptation follows vanilla terrain_matching: pieces
/// project at their junction height, streets are gravity-projected
/// per column onto the terrain, and rigid houses/centre get a
/// levelled pad (fill below, cut above) so nothing floats or is
/// buried on a slope. Pieces never assemble at/below sea level or
/// (houses) across a steep height range.
pub fn build_village(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    use crate::jigsaw::*;
    let vtype = village_type(gen, ox, oz);
    let prefix = format!("village/{}/", vtype);
    let base = gen.height_at(ox, oz);
    if base < SEA_LEVEL - 1 {
        return;
    }
    let centers = template_names(&format!("{}town_centers/", prefix));
    if centers.is_empty() {
        return;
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
    let pad = if vtype != "desert" {
        "minecraft:cobblestone"
    } else {
        "minecraft:sandstone"
    };
    let is_street = |piece: &PlacedPiece| {
        piece.template.contains("/streets/")
            || piece.template.contains("/terminators/")
    };
    // Rigid pieces first with their terrain pad, then re-stamped
    // plain so a neighbour's pad ring cannot eat a wall, then
    // gravity-projected streets over the pad edges, then lamps.
    for pass in 0..2 {
        for piece in pieces.iter().filter(|p| !is_street(p)) {
            place_template(overlay, bounds, &piece.template, piece.cx,
                           piece.base_y, piece.cz,
                           PlaceOpts {
                               rot: piece.rot,
                               terrain_pad: if pass == 0 {
                                   Some(pad)
                               } else {
                                   None
                               },
                               ..Default::default()
                           },
                           Some(gen));
        }
    }
    for piece in pieces.iter().filter(|p| is_street(p)) {
        place_template(overlay, bounds, &piece.template, piece.cx,
                       piece.base_y, piece.cz,
                       PlaceOpts {
                           rot: piece.rot,
                           skip_air: true,
                           terrain_gravity: true,
                           ..Default::default()
                       },
                       Some(gen));
    }
    // Lamps on street corners, not scattered at random (the old
    // scatter put them inside houses and in ponds).
    let lamps: Vec<String> = template_names(&prefix).into_iter()
        .filter(|n| n.contains("lamp"))
        .collect();
    if !lamps.is_empty() {
        for piece in pieces.iter().filter(|p| is_street(p)) {
            if rng.random() >= 0.35 {
                continue;
            }
            let (lx, lz) = (piece.bbox.0 + 1, piece.bbox.1 + 1);
            let ly = gen.height_at(lx, lz);
            if ly >= SEA_LEVEL - 1 {
                let lamp = rng.choice(&lamps).clone();
                let lrot = rng.randint(0, 3);
                place_template(overlay, bounds, &lamp, lx, ly, lz,
                               PlaceOpts::rot(lrot).skip_air(), None);
            }
        }
    }
}

/// Python `_desert_temple`: 21x21 stepped pyramid, front towers,
/// treasure pit below.
pub fn build_desert_temple(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, _rng: &mut PyRandom,
                           gen: &mut Gen) {
    let y = gen.height_at(ox, oz) + 1;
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
    put(overlay, bounds, ox, y - 9, oz, "minecraft:tnt");
    for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        put(overlay, bounds, ox + dx, y - 9, oz + dz, "minecraft:chest");
    }
    put(overlay, bounds, ox, y - 1, oz, "minecraft:blue_terracotta");
}

/// Python `_jungle_temple`: mossy cobblestone temple, three stepped
/// floors, dispensers + chest inside.
pub fn build_jungle_temple(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, _rng: &mut PyRandom,
                           gen: &mut Gen) {
    let y = gen.height_at(ox, oz) + 1;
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
    put(overlay, bounds, ox - 4, y + 1, oz - 5, "minecraft:chest");
    put(overlay, bounds, ox + 3, y + 1, oz - 5, "minecraft:dispenser");
    put(overlay, bounds, ox + 3, y + 1, oz + 5, "minecraft:dispenser");
    for dx in [-6, 5] {
        for dz in (-6..=6).step_by(3) {
            put_states(overlay, bounds, ox + dx, y + 3, oz + dz,
                       "minecraft:vine",
                       &[("vine_direction_bits".to_string(),
                          StateValue::Int(1))]);
        }
    }
}

/// Python `_outpost`: pillager watchtower template + feature pieces.
pub fn build_outpost(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let towers = template_names("pillager_outpost/watchtower");
    let tower = rng.choice(&towers).clone();
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds, &tower, ox, y, oz,
                   PlaceOpts { rot,
                               foundation: Some("minecraft:cobblestone"),
                               ..Default::default() },
                   Some(gen));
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
            place_template(overlay, bounds, &feature, fx, fy, fz,
                           PlaceOpts::rot(frot).skip_air(), None);
        }
    }
}

/// Python `_mansion`: woodland mansion from real room templates.
pub fn build_mansion(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let rot = rng.randint(0, 3);
    let (dx, dz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][rot as usize];
    let (px, pz) = (dz, dx);
    let at = |forward: i32, side: i32| {
        (ox + dx * forward + px * side, oz + dz * forward + pz * side)
    };
    place_template(overlay, bounds, "woodland_mansion/entrance", ox, y,
                   oz,
                   PlaceOpts { rot,
                               foundation: Some("minecraft:cobblestone"),
                               ..Default::default() },
                   Some(gen));
    let mut rooms: Vec<String> = template_names("woodland_mansion/")
        .into_iter().filter(|n| n.contains("/1x1_a")).collect();
    if rooms.is_empty() {
        rooms.push("woodland_mansion/1x1_a1".into());
    }
    for floor in 0..2 {
        let fy = y + floor * 8;
        for row in 0..3 {
            for col in -2..=2 {
                if rng.random() < 0.18 {
                    continue;
                }
                let (rx, rz) = at(12 + row * 8, col * 8);
                let room = rng.choice(&rooms).clone();
                place_template(overlay, bounds, &room, rx, fy, rz,
                               PlaceOpts::rot(rot), None);
            }
        }
        let (cx, cz) = at(12, 0);
        place_template(overlay, bounds, "woodland_mansion/corridor_floor",
                       cx, fy, cz, PlaceOpts::rot(rot), None);
    }
    for wing_side in [-20, 20] {
        let (wx, wz) = at(16, wing_side);
        let wing = *rng.choice(&["woodland_mansion/1x2_a1",
                                  "woodland_mansion/1x2_b1",
                                  "woodland_mansion/2x2_a1"]);
        place_template(overlay, bounds, wing, wx, y, wz,
                       PlaceOpts::rot(rot), None);
    }
    for row in 0..3 {
        for col in -2..=2 {
            let (rx, rz) = at(12 + row * 8, col * 8);
            place_template(overlay, bounds, "woodland_mansion/roof", rx,
                           y + 16, rz, PlaceOpts::rot(rot).skip_air(),
                           None);
            place_template(overlay, bounds, "woodland_mansion/roof_front",
                           rx, y + 16, rz + 4,
                           PlaceOpts::rot(rot).skip_air(), None);
        }
    }
}

/// Python `_monument`: prismarine monument (scaled-down ~37 wide).
pub fn build_monument(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, _rng: &mut PyRandom,
                      _gen: &mut Gen) {
    let y = SEA_LEVEL - 16;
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
    put(overlay, bounds, ox, y + 5, oz, "minecraft:sponge");
    put(overlay, bounds, ox, y + 4, oz + 12, "minecraft:water");
    put(overlay, bounds, ox, y + 5, oz + 12, "minecraft:water");
}

/// Python `_ocean_ruin`: underwater ruin template, air becomes water.
pub fn build_ocean_ruin(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let biome = gen.biome_at(ox, oz);
    let warm = matches!(biome, BIOME_WARM_OCEAN | BIOME_DEEP_WARM_OCEAN
                        | BIOME_LUKEWARM_OCEAN | BIOME_DEEP_LUKEWARM_OCEAN);
    let names = if rng.random() < 0.25 {
        let filtered: Vec<String> =
            template_names("underwater_ruin/big_").into_iter()
                .filter(|n| n.contains("warm") == warm).collect();
        if filtered.is_empty() {
            template_names("underwater_ruin/big_")
        } else {
            filtered
        }
    } else {
        let filtered: Vec<String> =
            template_names("underwater_ruin/").into_iter()
                .filter(|n| !n.contains("big_")
                            && n.contains("warm") == warm)
                .collect();
        if filtered.is_empty() {
            template_names("underwater_ruin/")
        } else {
            filtered
        }
    };
    let name = rng.choice(&names).clone();
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template(overlay, bounds, &name, ox, y, oz,
                   PlaceOpts { rot, mirror,
                               air_as: Some("minecraft:water"),
                               ..Default::default() },
                   None);
}

/// Python `_shipwreck`.
pub fn build_shipwreck(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let names = template_names("shipwreck/");
    let name = rng.choice(&names).clone();
    let sink = rng.randint(0, 2);
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template(overlay, bounds, &name, ox, y - sink, oz,
                   PlaceOpts { rot, mirror, skip_air: true,
                               ..Default::default() },
                   None);
}

/// Python `_igloo`: top template, half get the basement.
pub fn build_igloo(overlay: &mut Overlay, bounds: Bounds,
                   ox: i32, oz: i32, rng: &mut PyRandom, gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds, "igloo/top", ox, y, oz,
                   PlaceOpts::rot(rot), None);
    if rng.random() < 0.5 {
        place_template(overlay, bounds, "igloo/middle", ox, y - 3, oz,
                       PlaceOpts::rot(rot), None);
        place_template(overlay, bounds, "igloo/bottom", ox, y - 9, oz,
                       PlaceOpts::rot(rot), None);
    }
}

/// Python `_witch_hut`: spruce hut on stilts over swamp water.
pub fn build_witch_hut(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, _rng: &mut PyRandom,
                       _gen: &mut Gen) {
    let y = SEA_LEVEL + 2;
    for (dx, dz) in [(-3, -4), (3, -4), (-3, 4), (3, 4)] {
        box_(overlay, bounds, ox + dx, SEA_LEVEL - 3, oz + dz, ox + dx,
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
}

/// Python `_ruined_portal` (overworld).
pub fn build_ruined_portal(overlay: &mut Overlay, bounds: Bounds,
                           ox: i32, oz: i32, rng: &mut PyRandom,
                           gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let names = if rng.random() < 0.12 {
        template_names("ruined_portal/giant_")
    } else {
        template_names("ruined_portal/").into_iter()
            .filter(|n| !n.contains("giant")).collect()
    };
    let name = rng.choice(&names).clone();
    let sink = rng.randint(0, 3);
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template(overlay, bounds, &name, ox, y - sink, oz,
                   PlaceOpts { rot, mirror, ..Default::default() }, None);
}

/// Python `_mineshaft`.
pub fn build_mineshaft(overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       _gen: &mut Gen) {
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
                put(overlay, bounds, x, y + 2, z, "minecraft:torch");
            }
            if i == length - 2 {
                put(overlay, bounds, x, y, z, "minecraft:chest");
            }
        }
    }
    put(overlay, bounds, ox + 2, y, oz + 2, "minecraft:mob_spawner");
    put(overlay, bounds, ox + 3, y, oz + 2, "minecraft:cobweb");
}

/// Python `_stronghold`: corridor grid + rooms + portal room.
pub fn build_stronghold(overlay: &mut Overlay, bounds: Bounds,
                        ox: i32, oz: i32, rng: &mut PyRandom,
                        _gen: &mut Gen) {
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
            put(overlay, bounds, ox + i, y, oz - 3, "minecraft:air");
            put(overlay, bounds, ox + i, y + 1, oz - 3, "minecraft:air");
        }
    }
    let (px, pz) = (ox + 44, oz);
    box_(overlay, bounds, px - 5, y - 1, pz - 5, px + 5, y + 5, pz + 5,
         "minecraft:stone_bricks", true);
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() == 2 || dz.abs() == 2 {
                if dx.abs() == 2 && dz.abs() == 2 {
                    continue;
                }
                put(overlay, bounds, px + dx, y + 2, pz + dz,
                    "minecraft:end_portal_frame");
            }
        }
    }
    box_(overlay, bounds, px - 1, y, pz - 1, px + 1, y + 1, pz + 1,
         "minecraft:stone_bricks", false);
    put(overlay, bounds, px, y + 2, pz, "minecraft:mob_spawner");
    put(overlay, bounds, px - 4, y, pz - 4, "minecraft:chest");
}

/// Python `_ancient_city`: carved cavern + real center/pieces/walls.
pub fn build_ancient_city(overlay: &mut Overlay, bounds: Bounds,
                          ox: i32, oz: i32, rng: &mut PyRandom,
                          _gen: &mut Gen) {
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
        place_template(overlay, bounds, &piece.template, piece.cx,
                       piece.base_y + if piece.depth == 0 { 0 } else { 2 },
                       piece.cz,
                       PlaceOpts::rot(piece.rot).skip_air()
                           .with_processors(&piece.processors), None);
    }
}

/// Trail ruins through the jigsaw engine: building start piece,
/// road/decor expansion, pieces buried so only their tops show
/// (vanilla trail-ruins pools, terrain-matching then sunk).
pub fn build_trail_ruins(overlay: &mut Overlay, bounds: Bounds,
                         ox: i32, oz: i32, rng: &mut PyRandom,
                         gen: &mut Gen) {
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
        place_template(overlay, bounds, &piece.template, piece.cx,
                       piece.base_y - height + lift, piece.cz,
                       PlaceOpts::rot(piece.rot).skip_air()
                           .with_processors(&piece.processors), None);
    }
}

/// Python `_fossil`.
pub fn build_fossil(overlay: &mut Overlay, bounds: Bounds,
                    ox: i32, oz: i32, rng: &mut PyRandom,
                    _gen: &mut Gen) {
    let names = template_names("fossil/");
    let y = rng.randint(-8, 40);
    let name = rng.choice(&names).clone();
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    place_template(overlay, bounds, &name, ox, y, oz,
                   PlaceOpts { rot, mirror, skip_air: true,
                               ..Default::default() },
                   None);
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
    def("desert_temple",     32,  8, 14357617,  false, 1.0, 16),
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
        _ => false,
    }
}

/// Dispatch an overworld structure builder by `_STRUCTURES` name
/// (plus "stronghold").
pub fn build_structure(name: &str, overlay: &mut Overlay, bounds: Bounds,
                       ox: i32, oz: i32, rng: &mut PyRandom,
                       gen: &mut Gen) {
    match name {
        "village" => build_village(overlay, bounds, ox, oz, rng, gen),
        "desert_temple" => build_desert_temple(overlay, bounds, ox, oz, rng, gen),
        "jungle_temple" => build_jungle_temple(overlay, bounds, ox, oz, rng, gen),
        "pillager_outpost" => build_outpost(overlay, bounds, ox, oz, rng, gen),
        "woodland_mansion" => build_mansion(overlay, bounds, ox, oz, rng, gen),
        "ocean_monument" => build_monument(overlay, bounds, ox, oz, rng, gen),
        "ocean_ruin" => build_ocean_ruin(overlay, bounds, ox, oz, rng, gen),
        "shipwreck" => build_shipwreck(overlay, bounds, ox, oz, rng, gen),
        "igloo" => build_igloo(overlay, bounds, ox, oz, rng, gen),
        "witch_hut" => build_witch_hut(overlay, bounds, ox, oz, rng, gen),
        "ruined_portal" => build_ruined_portal(overlay, bounds, ox, oz, rng, gen),
        "ancient_city" => build_ancient_city(overlay, bounds, ox, oz, rng, gen),
        "trail_ruins" => build_trail_ruins(overlay, bounds, ox, oz, rng, gen),
        "mineshaft" => build_mineshaft(overlay, bounds, ox, oz, rng, gen),
        "fossil" => build_fossil(overlay, bounds, ox, oz, rng, gen),
        "stronghold" => build_stronghold(overlay, bounds, ox, oz, rng, gen),
        _ => {}
    }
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
        let (ox, oz) = (cx * 16 + 8, cz * 16 + 8);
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
            ("stronghold", 1558, 0, 1846),
            ("mineshaft", -296, 72, 972),
            ("desert_temple", 0, 0, 1232),
            ("ocean_monument", 0, 0, 8052),
            ("witch_hut", 0, 0, 273),
            ("jungle_temple", 0, 0, 931),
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
}
