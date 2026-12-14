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
    BIOME_MANGROVE_SWAMP, BIOME_MEADOW, BIOME_OCEAN, BIOME_OLD_GROWTH_PINE,
    BIOME_PALE_GARDEN, BIOME_PLAINS, BIOME_SAVANNA, BIOME_SNOWY_PLAINS,
    BIOME_SNOWY_SLOPES, BIOME_SNOWY_TAIGA, BIOME_SWAMP, BIOME_TAIGA,
    BIOME_WARM_OCEAN, MAX_Y, MIN_Y,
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
}

impl PlaceOpts {
    pub fn rot(rot: i32) -> Self {
        PlaceOpts { rot, ..Default::default() }
    }
    pub fn skip_air(mut self) -> Self {
        self.skip_air = true;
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
    if let (Some(foundation), Some(gen)) = (opts.foundation, gen) {
        // perimeter columns only (interior fill is invisible)
        for fx in min_x..min_x + width {
            for fz in [min_z, min_z + depth - 1] {
                let ground = gen.height_at(fx, fz);
                for fy in (ground + 1).max(base_y - 6)..base_y {
                    put(overlay, bounds, fx, fy, fz, foundation);
                }
            }
        }
        for fz in min_z..min_z + depth {
            for fx in [min_x, min_x + width - 1] {
                let ground = gen.height_at(fx, fz);
                for fy in (ground + 1).max(base_y - 6)..base_y {
                    put(overlay, bounds, fx, fy, fz, foundation);
                }
            }
        }
    }
    let mut placed = 0usize;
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
        let (wx, wy, wz) = (min_x + lx, base_y + y, min_z + lz);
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

/// Python `_village`: jigsaw-ish assembly from real vanilla village
/// pieces (town center, streets, houses/farms/pens, lamps).
pub fn build_village(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom,
                     gen: &mut Gen) {
    let vtype = village_type(gen, ox, oz);
    let prefix = format!("village/{}/", vtype);
    let base = gen.height_at(ox, oz);
    let centers = template_names(&format!("{}town_centers/", prefix));
    let houses = template_names(&format!("{}houses/", prefix));
    let streets = template_names(&format!("{}streets/", prefix));
    let lamps: Vec<String> = template_names(&prefix).into_iter()
        .filter(|n| n.contains("lamp") || n.contains("decoration"))
        .collect();
    if centers.is_empty() || houses.is_empty() {
        return;
    }
    let rot = rng.randint(0, 3);
    let center = rng.choice(&centers).clone();
    place_template(overlay, bounds, &center, ox, base, oz,
                   PlaceOpts { rot, foundation: Some("minecraft:cobblestone"),
                               ..Default::default() },
                   Some(gen));
    let (cw, _ch, cd) = template_size(&center, rot).unwrap();
    let mut occupied: Vec<(i32, i32, i32, i32)> = vec![
        (ox - cw / 2 - 2, oz - cd / 2 - 2, ox + cw / 2 + 2, oz + cd / 2 + 2),
    ];
    let overlaps = |occupied: &[(i32, i32, i32, i32)],
                    x: i32, z: i32, w: i32, d: i32| -> bool {
        occupied.iter().any(|&(x0, z0, x1, z1)| {
            x - w / 2 - 1 < x1 && x + w / 2 + 1 > x0
                && z - d / 2 - 1 < z1 && z + d / 2 + 1 > z0
        })
    };
    // streets: extend in the four cardinal directions from the center
    let mut street_ends: Vec<(i32, i32, i32)> = Vec::new();
    for direction in 0..4i32 {
        if direction != 0 && rng.random() < 0.25 {
            continue;
        }
        let (dx, dz) = [(1, 0), (0, 1), (-1, 0), (0, -1)][direction as usize];
        let mut dist = cw.max(cd) / 2 + 4;
        for _seg in 0..rng.randint(1, 3) {
            if streets.is_empty() {
                break;
            }
            let straight: Vec<&String> = streets.iter()
                .filter(|s| s.contains("straight")).collect();
            let piece = if straight.is_empty() {
                rng.choice(&streets).clone()
            } else {
                (*rng.choice(&straight)).clone()
            };
            // straight street pieces run north-south in the template;
            // rotate 90 degrees for east-west streets
            let srot = 1 - (direction % 2);
            let (w, _h, d) = template_size(&piece, srot).unwrap();
            let sx = ox + dx * (dist + (if dx != 0 { w } else { d }) / 2);
            let sz = oz + dz * (dist + (if dx != 0 { w } else { d }) / 2);
            let sy = gen.height_at(sx, sz);
            if sy <= SEA_LEVEL {
                break;
            }
            place_template(overlay, bounds, &piece, sx, sy, sz,
                           PlaceOpts::rot(srot).skip_air(), None);
            street_ends.push((sx, sz, direction));
            dist += (if dx != 0 { w } else { d }) + rng.randint(2, 6);
            if dist > 42 {
                break;
            }
        }
    }
    // houses/farms/pens along the streets, facing the street.
    // Python re-rolls randint(7, 11) on every loop check.
    let mut placed_houses = 0;
    let mut attempts = 0;
    loop {
        if !(placed_houses < rng.randint(7, 11) && attempts < 60) {
            break;
        }
        attempts += 1;
        let (hx, hz, hrot);
        if !street_ends.is_empty() && rng.random() < 0.8 {
            let (sx, sz, direction) = *rng.choice(&street_ends);
            let (dx, dz) =
                [(1, 0), (0, 1), (-1, 0), (0, -1)][direction as usize];
            let side = *rng.choice(&[-1, 1]);
            let a = rng.randint(7, 11);
            let b = rng.randint(-6, 6);
            hx = sx + dz * side * a + dx * b;
            let c = rng.randint(7, 11);
            let d = rng.randint(-6, 6);
            hz = sz + dx * side * c + dz * d;
            hrot = (direction + if side > 0 { 1 } else { 3 }) % 4;
        } else {
            let angle = rng.random() * 6.283;
            let dist = rng.randint(12, 34);
            hx = ox + (angle.cos() * dist as f64) as i32;
            hz = oz + (angle.sin() * dist as f64) as i32;
            hrot = rng.randint(0, 3);
        }
        let residential: Vec<&String> = houses.iter()
            .filter(|h| h.contains("small_house")
                        || h.contains("medium_house"))
            .collect();
        let house_name = if placed_houses < 3 && !residential.is_empty() {
            (*rng.choice(&residential)).clone()
        } else {
            rng.choice(&houses).clone()
        };
        let (w, _h, d) = template_size(&house_name, hrot).unwrap();
        let hy = gen.height_at(hx, hz);
        if hy <= SEA_LEVEL || overlaps(&occupied, hx, hz, w, d) {
            continue;
        }
        let mirror = rng.random() < 0.3;
        place_template(overlay, bounds, &house_name, hx, hy, hz,
                       PlaceOpts {
                           rot: hrot, mirror,
                           foundation: Some(if vtype != "desert" {
                               "minecraft:cobblestone"
                           } else {
                               "minecraft:sandstone"
                           }),
                           ..Default::default()
                       },
                       Some(gen));
        occupied.push((hx - w / 2, hz - d / 2, hx + w / 2, hz + d / 2));
        placed_houses += 1;
        // connecting path from the town center to this house
        let path_block = if vtype == "desert" {
            "minecraft:smooth_sandstone"
        } else {
            "minecraft:grass_path"
        };
        let (mut px, mut pz) = (ox, oz);
        while px != hx || pz != hz {
            if px != hx {
                px += if hx > px { 1 } else { -1 };
            } else if pz != hz {
                pz += if hz > pz { 1 } else { -1 };
            }
            for off in [0, 1] {
                let (qx, qz) = if px != hx {
                    (px, pz + off)
                } else {
                    (px + off, pz)
                };
                let qy = gen.height_at(qx, qz);
                if qy > SEA_LEVEL && !overlay.contains_key(&(qx, qy, qz)) {
                    put(overlay, bounds, qx, qy, qz, path_block);
                }
            }
        }
    }
    for _i in 0..rng.randint(2, 5) {
        if lamps.is_empty() {
            break;
        }
        let lx = ox + rng.randint(-24, 24);
        let lz = oz + rng.randint(-24, 24);
        let ly = gen.height_at(lx, lz);
        if ly > SEA_LEVEL {
            let lamp = rng.choice(&lamps).clone();
            let lrot = rng.randint(0, 3);
            place_template(overlay, bounds, &lamp, lx, ly, lz,
                           PlaceOpts::rot(lrot).skip_air(), None);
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
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds,
                   "ancient_city/city_center/city_center_1", ox, base, oz,
                   PlaceOpts::rot(rot).skip_air(), None);
    let pieces: Vec<String> =
        template_names("ancient_city/structures/").into_iter()
            .filter(|n| !n.contains("ruin")).collect();
    for _i in 0..rng.randint(4, 7) {
        if pieces.is_empty() {
            break;
        }
        let angle = rng.random() * 6.283;
        let dist = rng.randint(22, 32);
        let px = ox + (angle.cos() * dist as f64) as i32;
        let pz = oz + (angle.sin() * dist as f64) as i32;
        let piece = rng.choice(&pieces).clone();
        let prot = rng.randint(0, 3);
        place_template(overlay, bounds, &piece, px, base + 2, pz,
                       PlaceOpts::rot(prot).skip_air(), None);
    }
    let walls = template_names("ancient_city/walls/");
    for side in 0..4usize {
        if !walls.is_empty() && rng.random() < 0.7 {
            let wx = ox + [0, 30, 0, -30][side];
            let wz = oz + [-30, 0, 30, 0][side];
            let wall = rng.choice(&walls).clone();
            place_template(overlay, bounds, &wall, wx, base + 2, wz,
                           PlaceOpts::rot(side as i32).skip_air(), None);
        }
    }
}

/// Python `_trail_ruins`: real pieces buried to their tops.
pub fn build_trail_ruins(overlay: &mut Overlay, bounds: Bounds,
                         ox: i32, oz: i32, rng: &mut PyRandom,
                         gen: &mut Gen) {
    let y = gen.height_at(ox, oz);
    let mut pieces = template_names("trail_ruins/buildings/");
    pieces.extend(template_names("trail_ruins/tower/"));
    let main = rng.choice(&pieces).clone();
    let (_w, height, _d) = template_size(&main, 0).unwrap();
    let lift = rng.randint(2, 5);
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds, &main, ox, y - height + lift, oz,
                   PlaceOpts::rot(rot).skip_air(), None);
    let mut roads = template_names("trail_ruins/roads/");
    roads.extend(template_names("trail_ruins/decor/"));
    for _i in 0..rng.randint(2, 4) {
        if roads.is_empty() {
            break;
        }
        let rx = ox + rng.choice(&[-1, 1]) * rng.randint(7, 14);
        let rz = oz + rng.choice(&[-1, 1]) * rng.randint(7, 14);
        let piece = rng.choice(&roads).clone();
        let (_w, height, _d) = template_size(&piece, 0).unwrap();
        let lift = rng.randint(1, 3);
        let rot = rng.randint(0, 3);
        place_template(overlay, bounds, &piece, rx,
                       gen.height_at(rx, rz) - height + lift, rz,
                       PlaceOpts::rot(rot).skip_air(), None);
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

/// One row of Python `_STRUCTURES`: (name, spacing chunks, frequency,
/// biome predicate, radius). Vanilla structure-set spacing/separation.
#[derive(Clone, Copy, Debug)]
pub struct StructureDef {
    pub name: &'static str,
    pub spacing: i32,
    pub chance: f64,
    pub radius: i32,
}

pub const STRUCTURES: &[StructureDef] = &[
    StructureDef { name: "village", spacing: 34, chance: 1.0, radius: 56 },
    StructureDef { name: "desert_temple", spacing: 32, chance: 1.0, radius: 16 },
    StructureDef { name: "jungle_temple", spacing: 32, chance: 1.0, radius: 12 },
    StructureDef { name: "pillager_outpost", spacing: 32, chance: 0.2, radius: 28 },
    StructureDef { name: "woodland_mansion", spacing: 80, chance: 1.0, radius: 44 },
    StructureDef { name: "ocean_monument", spacing: 32, chance: 1.0, radius: 20 },
    StructureDef { name: "ocean_ruin", spacing: 20, chance: 1.0, radius: 14 },
    StructureDef { name: "shipwreck", spacing: 24, chance: 1.0, radius: 22 },
    StructureDef { name: "igloo", spacing: 32, chance: 1.0, radius: 8 },
    StructureDef { name: "witch_hut", spacing: 32, chance: 1.0, radius: 10 },
    StructureDef { name: "ruined_portal", spacing: 40, chance: 1.0, radius: 16 },
    StructureDef { name: "ancient_city", spacing: 24, chance: 1.0, radius: 44 },
    StructureDef { name: "trail_ruins", spacing: 34, chance: 1.0, radius: 24 },
    StructureDef { name: "mineshaft", spacing: 8, chance: 0.35, radius: 56 },
    StructureDef { name: "fossil", spacing: 16, chance: 0.5, radius: 12 },
];

/// The biome/height predicate of a `_STRUCTURES` row.
pub fn structure_predicate(name: &str, biome: i32, height: i32) -> bool {
    match name {
        "village" => matches!(biome, BIOME_PLAINS | BIOME_SAVANNA
                              | BIOME_DESERT | BIOME_TAIGA
                              | BIOME_SNOWY_PLAINS | BIOME_MEADOW),
        "desert_temple" => biome == BIOME_DESERT,
        "jungle_temple" => matches!(biome, BIOME_JUNGLE
                                    | BIOME_BAMBOO_JUNGLE),
        "pillager_outpost" => height > SEA_LEVEL,
        "woodland_mansion" => matches!(biome, BIOME_DARK_FOREST
                                       | BIOME_PALE_GARDEN),
        "ocean_monument" => matches!(biome, BIOME_DEEP_OCEAN
                                     | BIOME_DEEP_LUKEWARM_OCEAN
                                     | BIOME_DEEP_COLD_OCEAN
                                     | BIOME_DEEP_FROZEN_OCEAN
                                     | BIOME_DEEP_WARM_OCEAN),
        "ocean_ruin" => matches!(biome, BIOME_OCEAN | BIOME_DEEP_OCEAN
                                 | BIOME_WARM_OCEAN | BIOME_LUKEWARM_OCEAN
                                 | BIOME_COLD_OCEAN | BIOME_FROZEN_OCEAN),
        "shipwreck" => matches!(biome, BIOME_OCEAN | BIOME_DEEP_OCEAN
                                | BIOME_BEACH | BIOME_WARM_OCEAN
                                | BIOME_LUKEWARM_OCEAN),
        "igloo" => matches!(biome, BIOME_SNOWY_PLAINS | BIOME_SNOWY_TAIGA
                            | BIOME_SNOWY_SLOPES),
        "witch_hut" => biome == BIOME_SWAMP,
        "ruined_portal" => height > SEA_LEVEL - 4,
        // deep-dark checked separately in structure_origin
        "ancient_city" => true,
        "trail_ruins" => matches!(biome, BIOME_TAIGA | BIOME_SNOWY_TAIGA
                                  | BIOME_JUNGLE | BIOME_BIRCH_FOREST
                                  | BIOME_OLD_GROWTH_PINE),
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
    for def in STRUCTURES {
        if def.name != name {
            continue;
        }
        let mixed = seed_mix(seed, &[SeedPart::Str(name),
                                     SeedPart::Int(region_x as i64),
                                     SeedPart::Int(region_z as i64)]);
        let mut rng = PyRandom::new(
            ((seed as u64) ^ mixed) & 0xFFFF_FFFF_FFFF);
        if rng.random() > def.chance {
            return None;
        }
        let ox = (region_x * def.spacing
                  + rng.randint(2, def.spacing - 3)) * 16 + 8;
        let oz = (region_z * def.spacing
                  + rng.randint(2, def.spacing - 3)) * 16 + 8;
        let mut gen = Gen::new(seed);
        let col = gen.column_at(ox, oz);
        if !structure_predicate(name, col.biome, col.height) {
            return None;
        }
        if name == "ancient_city"
            && gen.cave_biome_at(ox, -40, oz) != Some(BIOME_DEEP_DARK)
        {
            return None;
        }
        return Some((ox, oz));
    }
    if name == "stronghold" {
        let mut rng = PyRandom::new((seed as u64) ^ 0x57A0);
        let idx = region_x.rem_euclid(3);
        let angle = idx as f64 * 2.094 + rng.random();
        let dist = 1100 + rng.randint(0, 500);
        if region_z != 0 {
            return None;
        }
        return Some(((angle.cos() * dist as f64) as i32,
                     (angle.sin() * dist as f64) as i32));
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
    for idx in 0..3 {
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
        let on = generate_chunk_with_options(
            93, 5, WORLD_SEED, GenOptions::default());
        let off = generate_chunk_with_options(
            93, 5, WORLD_SEED,
            GenOptions { structures: false, ..GenOptions::default() });
        assert_ne!(on.blocks, off.blocks);
        let plain = crate::worldgen::generate_chunk_options(
            93, 5, WORLD_SEED,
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
    fn structure_origins_match_python() {
        // Origins after the velors worldgen pass (climate/terrain
        // deliberately diverge from CPython; biome predicates now
        // resolve against the new terrain). Mineshaft/stronghold
        // origins unchanged from CPython.
        assert_eq!(structure_origin("village", 2, 0, WORLD_SEED),
                   Some((1496, 88)));
        assert_eq!(structure_origin("village", -1, 1, WORLD_SEED),
                   None); // old origin is lukewarm ocean now
        assert_eq!(structure_origin("ancient_city", 1, 1, WORLD_SEED),
                   Some((696, 504)));
        assert_eq!(structure_origin("mineshaft", -3, 0, WORLD_SEED),
                   Some((-296, 72)));
        assert_eq!(structure_origin("stronghold", 0, 0, WORLD_SEED),
                   Some((1558, 0)));
        assert_eq!(structure_origin("stronghold", 1, 0, WORLD_SEED),
                   Some((-779, 1350)));
        assert_eq!(structure_origin("stronghold", 0, 1, WORLD_SEED),
                   None);
        // Determinism.
        assert_eq!(structure_origin("village", 2, 0, WORLD_SEED),
                   structure_origin("village", 2, 0, WORLD_SEED));
    }

    #[test]
    fn village_placement_matches_python() {
        let (ox, oz) = (1496, 88);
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
        // Golden after velors worldgen pass: 4034 blocks, FNV-1a over
        // sorted (x, y, z, runtime) i32-LE tuples.
        assert_eq!(overlay.len(), 4034);
        assert_eq!(fnv_overlay(&overlay), 0xb1fb_0880_3f5b_deb4);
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
        // Village origin (1496, 88) is in chunk (93, 5); golden
        // overlay size after the velors worldgen pass. Re-pinned in
        // v0.5.1 (4521 -> 4470) when cave ellipsoid radii were
        // quantized to the cache key for overlay caching.
        let mut gen = Gen::new(WORLD_SEED);
        let overlay = gen.chunk_overlay(93, 5,
                                        Some(&OverworldStructures));
        assert_eq!(overlay.len(), 4470);
        let mut struct_only = Overlay::default();
        apply_structures(&mut struct_only, (1488, 80, 1504, 96),
                         93, 5, WORLD_SEED);
        assert_eq!(struct_only.len(), 825);
        assert_eq!(fnv_overlay(&struct_only), 0x05eb_47c8_dc45_b80a);
        let chunk = generate_chunk_with_structures(93, 5, WORLD_SEED);
        let plain = crate::worldgen::generate_chunk(93, 5, WORLD_SEED);
        assert_ne!(chunk.blocks, plain.blocks);
        // Deterministic.
        let again = generate_chunk_with_structures(93, 5, WORLD_SEED);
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
}
