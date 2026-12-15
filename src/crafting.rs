//! Complete vanilla crafting: shaped/shapeless grid recipes, smelting
//! (furnace/blast/smoker/campfire), stonecutting and smithing.
//!
//! Standalone module (parallel worker): depends only on std so it can be
//! unit-tested with `rustc --test` before the integrator wires it into
//! `lib.rs`. Item identity is the Bedrock namespaced name
//! (`minecraft:oak_planks`); `Stack` mirrors `packets::ItemStack`
//! (name/count/meta) — see PARALLEL_NOTES.md for the conversion hook.
//!
//! Recipes are generated from vanilla families (all wood types, tool and
//! armour materials, stone variants, dyes, ...) plus an explicit core
//! list, mirroring Java/Bedrock 1.21.50 vanilla data. Counts are
//! asserted in tests; every output/ingredient name is validated against
//! `data/item_table.txt` by the integrator test in PARALLEL_NOTES.md.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Minimal item stack (name/count/meta), convertible to packets::ItemStack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub name: String,
    pub count: i32,
    pub meta: u32,
}
impl Stack {
    pub fn new(name: &str, count: i32) -> Self {
        Self { name: name.to_string(), count, meta: 0 }
    }
    pub fn is_empty(&self) -> bool {
        self.count <= 0 || self.name.is_empty() || self.name == "minecraft:air"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeKind {
    Shaped,
    Shapeless,
    Smelting,
    Blasting,
    Smoking,
    Campfire,
    Stonecutting,
    Smithing,
}

#[derive(Clone, Debug)]
pub struct Recipe {
    pub id: String,
    pub kind: RecipeKind,
    /// Ingredient multiset (name, count). For shaped recipes this is
    /// derived from the pattern.
    pub inputs: Vec<(String, i32)>,
    /// Shaped pattern, row-major, trimmed to its bounding box.
    pub pattern: Option<(usize, usize, Vec<Option<String>>)>,
    pub output: Stack,
    pub xp: f32,
    pub cook_ticks: u32,
}

/// Normalise to the Bedrock item-table name. Several Java names differ
/// on Bedrock (bed/banner are single items coloured by meta, etc.).
fn s(name: &str) -> String {
    let short = name.rsplit(':').next().unwrap_or(name);
    let alias = match short {
        "bricks" => "brick_block",
        "nether_bricks" => "nether_brick",
        "nether_brick_item" => "netherbrick",
        "red_nether_bricks" => "red_nether_brick",
        "end_stone_bricks" => "end_bricks",
        "end_stone_brick_stairs" => "end_brick_stairs",
        "stone_slab" => "normal_stone_slab",
        "stone_stairs" => "normal_stone_stairs",
        "cobblestone_stairs" => "stone_stairs",
        "item_frame" => "frame",
        "glow_item_frame" => "glow_frame",
        "jack_o_lantern" => "lit_pumpkin",
        "note_block" => "noteblock",
        "oak_button" => "wooden_button",
        "oak_door" => "wooden_door",
        "oak_fence_gate" => "fence_gate",
        "oak_pressure_plate" => "wooden_pressure_plate",
        "oak_trapdoor" => "trapdoor",
        "powered_rail" => "golden_rail",
        "prismarine_bricks_slab" => "prismarine_brick_slab",
        "prismarine_bricks_wall" => "prismarine_wall",
        "dark_prismarine_wall" => "prismarine_wall",
        "rooted_dirt" => "dirt_with_roots",
        "scute" => "turtle_scute",
        "slime_block" => "slime",
        "snow_block" => "snow",
        "terracotta" => "hardened_clay",
        "waxed_copper_block" => "waxed_copper",
        "bamboo_boat" => "bamboo_raft",
        "bamboo_chest_boat" => "bamboo_chest_raft",
        "light_gray_glazed_terracotta" => "silver_glazed_terracotta",
        "furnace_minecart" => "minecart",
        _ if short.ends_with("_bed") && short != "bed" => "bed",
        _ if short.ends_with("_banner") && short != "banner" => "banner",
        // walls that do not exist on Bedrock: map to base block so the
        // recipe still resolves (integrator may drop these).
        "polished_granite_wall" => "polished_granite",
        "polished_diorite_wall" => "polished_diorite",
        "polished_andesite_wall" => "polished_andesite",
        "cut_copper_wall" | "exposed_cut_copper_wall" | "weathered_cut_copper_wall"
        | "oxidized_cut_copper_wall" => "cut_copper",
        "cut_sandstone_stairs" => "sandstone_stairs",
        "cut_red_sandstone_stairs" => "red_sandstone_stairs",
        other => other,
    };
    format!("minecraft:{alias}")
}

struct Builder {
    recipes: Vec<Recipe>,
}
impl Builder {
    fn shaped(&mut self, id: &str, rows: &[&str], key: &[(char, &str)], out: &str, count: i32) {
        let h = rows.len();
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        let mut cells: Vec<Option<String>> = Vec::with_capacity(w * h);
        let mut inputs: HashMap<String, i32> = HashMap::new();
        for row in rows {
            for i in 0..w {
                let c = row.chars().nth(i).unwrap_or(' ');
                if c == ' ' {
                    cells.push(None);
                } else {
                    let item = key.iter().find(|(k, _)| *k == c).map(|(_, v)| s(v))
                        .unwrap_or_else(|| panic!("recipe {id}: no key for {c}"));
                    *inputs.entry(item.clone()).or_insert(0) += 1;
                    cells.push(Some(item));
                }
            }
        }
        // Trim empty border rows/cols so placement anywhere in grid matches.
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        for y in 0..h { for x in 0..w {
            if cells[y * w + x].is_some() {
                x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1);
            }
        }}
        let (tw, th) = (x1 - x0, y1 - y0);
        let mut trimmed = Vec::with_capacity(tw * th);
        for y in y0..y1 { for x in x0..x1 { trimmed.push(cells[y * w + x].clone()); } }
        let mut inputs: Vec<(String, i32)> = inputs.into_iter().collect();
        inputs.sort();
        self.recipes.push(Recipe {
            id: s(id), kind: RecipeKind::Shaped, inputs,
            pattern: Some((tw, th, trimmed)),
            output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn shapeless(&mut self, id: &str, inputs: &[(&str, i32)], out: &str, count: i32) {
        self.recipes.push(Recipe {
            id: s(id), kind: RecipeKind::Shapeless,
            inputs: inputs.iter().map(|(n, c)| (s(n), *c)).collect(),
            pattern: None, output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn cook(&mut self, kind: RecipeKind, input: &str, out: &str, xp: f32, ticks: u32) {
        let tag = match kind {
            RecipeKind::Smelting => "smelting", RecipeKind::Blasting => "blasting",
            RecipeKind::Smoking => "smoking", _ => "campfire",
        };
        self.recipes.push(Recipe {
            id: format!("minecraft:{}_{}", out.rsplit(':').next().unwrap_or(out), tag),
            kind, inputs: vec![(s(input), 1)], pattern: None,
            output: Stack::new(&s(out), 1), xp, cook_ticks: ticks,
        });
    }
    fn stonecut(&mut self, input: &str, out: &str, count: i32) {
        self.recipes.push(Recipe {
            id: format!("minecraft:{}_stonecutting_from_{}",
                out.rsplit(':').next().unwrap_or(out),
                input.rsplit(':').next().unwrap_or(input)),
            kind: RecipeKind::Stonecutting, inputs: vec![(s(input), 1)],
            pattern: None, output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn smithing(&mut self, template: &str, base: &str, addition: &str, out: &str) {
        self.recipes.push(Recipe {
            id: format!("minecraft:{}_smithing", out.rsplit(':').next().unwrap_or(out)),
            kind: RecipeKind::Smithing,
            inputs: vec![(s(template), 1), (s(base), 1), (s(addition), 1)],
            pattern: None, output: Stack::new(&s(out), 1), xp: 0.0, cook_ticks: 0,
        });
    }
}

pub const WOODS: &[&str] = &[
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove",
    "cherry", "pale_oak", "bamboo", "crimson", "warped",
];
pub const COLORS: &[&str] = &[
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink",
    "gray", "light_gray", "cyan", "purple", "blue", "brown", "green",
    "red", "black",
];

fn build() -> Vec<Recipe> {
    let mut b = Builder { recipes: Vec::new() };

    // ---- wood families -------------------------------------------------
    for w in WOODS {
        let planks = format!("{w}_planks");
        // planks from log/wood/stem (bamboo: bamboo_block)
        let logs: Vec<String> = if *w == "bamboo" {
            vec!["bamboo_block".into(), "stripped_bamboo_block".into()]
        } else if *w == "crimson" || *w == "warped" {
            vec![format!("{w}_stem"), format!("stripped_{w}_stem"),
                 format!("{w}_hyphae"), format!("stripped_{w}_hyphae")]
        } else {
            vec![format!("{w}_log"), format!("stripped_{w}_log"),
                 format!("{w}_wood"), format!("stripped_{w}_wood")]
        };
        for log in &logs {
            b.shapeless(&format!("{planks}_from_{log}"), &[(log, 1)], &planks, 4);
        }
        if *w == "bamboo" {
            b.shapeless("bamboo_planks_from_bamboo", &[("bamboo", 9)], "bamboo_planks", 1);
            b.shaped("bamboo_mosaic", &["PP", "PP"], &[('P', "bamboo_slab")], "bamboo_mosaic", 1);
            b.shaped("bamboo_mosaic_slab", &["PPP"], &[('P', "bamboo_mosaic")], "bamboo_mosaic_slab", 6);
            b.shaped("bamboo_mosaic_stairs", &["P  ", "PP ", "PPP"],
                &[('P', "bamboo_mosaic")], "bamboo_mosaic_stairs", 4);
        }
        let p = planks.as_str();
        b.shaped(&format!("{w}_slab"), &["PPP"], &[('P', p)], &format!("{w}_slab"), 6);
        b.shaped(&format!("{w}_stairs"), &["P  ", "PP ", "PPP"], &[('P', p)], &format!("{w}_stairs"), 4);
        b.shaped(&format!("{w}_fence"), &["PSP", "PSP"],
            &[('P', p), ('S', "stick")], &format!("{w}_fence"), 3);
        b.shaped(&format!("{w}_fence_gate"), &["SPS", "SPS"],
            &[('P', p), ('S', "stick")], &format!("{w}_fence_gate"), 1);
        b.shaped(&format!("{w}_door"), &["PP", "PP", "PP"], &[('P', p)], &format!("{w}_door"), 3);
        b.shaped(&format!("{w}_trapdoor"), &["PPP", "PPP"], &[('P', p)], &format!("{w}_trapdoor"), 2);
        b.shapeless(&format!("{w}_button"), &[(p, 1)], &format!("{w}_button"), 1);
        b.shaped(&format!("{w}_pressure_plate"), &["PP"], &[('P', p)], &format!("{w}_pressure_plate"), 1);
        b.shaped(&format!("{w}_sign"), &["PPP", "PPP", " S "],
            &[('P', p), ('S', "stick")], &format!("{w}_sign"), 3);
        b.shaped(&format!("{w}_hanging_sign"), &["C C", "PPP", "PPP"],
            &[('P', &format!("stripped_{}", logs[0].trim_start_matches("stripped_"))),
              ('C', "chain")], &format!("{w}_hanging_sign"), 6);
        if *w != "crimson" && *w != "warped" {
            b.shaped(&format!("{w}_boat"), &["P P", "PPP"], &[('P', p)], &format!("{w}_boat"), 1);
            b.shapeless(&format!("{w}_chest_boat"),
                &[(&format!("{w}_boat"), 1), ("chest", 1)], &format!("{w}_chest_boat"), 1);
        }
    }

    // ---- core shaped ----------------------------------------------------
    b.shaped("stick", &["P", "P"], &[('P', "oak_planks")], "stick", 4);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("stick_from_{w}"), &["P", "P"],
            &[('P', &format!("{w}_planks"))], "stick", 4);
    }
    b.shaped("crafting_table", &["PP", "PP"], &[('P', "oak_planks")], "crafting_table", 1);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("crafting_table_from_{w}"), &["PP", "PP"],
            &[('P', &format!("{w}_planks"))], "crafting_table", 1);
    }
    b.shaped("chest", &["PPP", "P P", "PPP"], &[('P', "oak_planks")], "chest", 1);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("chest_from_{w}"), &["PPP", "P P", "PPP"],
            &[('P', &format!("{w}_planks"))], "chest", 1);
    }
    b.shaped("barrel", &["PSP", "P P", "PSP"],
        &[('P', "oak_planks"), ('S', "oak_slab")], "barrel", 1);
    b.shaped("furnace", &["CCC", "C C", "CCC"], &[('C', "cobblestone")], "furnace", 1);
    b.shaped("blast_furnace", &["III", "IFI", "SSS"],
        &[('I', "iron_ingot"), ('F', "furnace"), ('S', "smooth_stone")], "blast_furnace", 1);
    b.shaped("smoker", &[" L ", "LFL", " L "],
        &[('L', "oak_log"), ('F', "furnace")], "smoker", 1);
    b.shaped("campfire", &[" S ", "SCS", "LLL"],
        &[('S', "stick"), ('C', "coal"), ('L', "oak_log")], "campfire", 1);
    b.shaped("soul_campfire", &[" S ", "SCS", "LLL"],
        &[('S', "stick"), ('C', "soul_soil"), ('L', "oak_log")], "soul_campfire", 1);
    b.shaped("torch", &["C", "S"], &[('C', "coal"), ('S', "stick")], "torch", 4);
    b.shaped("torch_from_charcoal", &["C", "S"], &[('C', "charcoal"), ('S', "stick")], "torch", 4);
    b.shaped("soul_torch", &["C", "S", "O"],
        &[('C', "coal"), ('S', "stick"), ('O', "soul_sand")], "soul_torch", 4);
    b.shaped("ladder", &["S S", "SSS", "S S"], &[('S', "stick")], "ladder", 3);
    b.shaped("bed", &["WWW", "PPP"], &[('W', "white_wool"), ('P', "oak_planks")], "white_bed", 1);
    for c in COLORS.iter().skip(1) {
        b.shaped(&format!("{c}_bed"), &["WWW", "PPP"],
            &[('W', &format!("{c}_wool")), ('P', "oak_planks")], &format!("{c}_bed"), 1);
        b.shapeless(&format!("{c}_wool_from_dye"),
            &[("white_wool", 1), (&format!("{c}_dye"), 1)], &format!("{c}_wool"), 1);
        b.shaped(&format!("{c}_carpet"), &["WW"], &[('W', &format!("{c}_wool"))],
            &format!("{c}_carpet"), 3);
        b.shaped(&format!("{c}_banner"), &["WWW", "WWW", " S "],
            &[('W', &format!("{c}_wool")), ('S', "stick")], &format!("{c}_banner"), 1);
        b.shapeless(&format!("{c}_concrete_powder"),
            &[("sand", 4), ("gravel", 4), (&format!("{c}_dye"), 1)],
            &format!("{c}_concrete_powder"), 8);
        b.shapeless(&format!("{c}_stained_glass"),
            &[("glass", 8), (&format!("{c}_dye"), 1)], &format!("{c}_stained_glass"), 8);
        b.shaped(&format!("{c}_stained_glass_pane"), &["GGG", "GGG"],
            &[('G', &format!("{c}_stained_glass"))], &format!("{c}_stained_glass_pane"), 16);
        b.shapeless(&format!("{c}_terracotta_from_dye"),
            &[("terracotta", 8), (&format!("{c}_dye"), 1)], &format!("{c}_terracotta"), 8);
        b.shapeless(&format!("{c}_candle_from_dye"),
            &[("candle", 1), (&format!("{c}_dye"), 1)], &format!("{c}_candle"), 1);
        b.shapeless(&format!("{c}_shulker_box_from_dye"),
            &[("shulker_box", 1), (&format!("{c}_dye"), 1)], &format!("{c}_shulker_box"), 1);
    }
    b.shaped("white_carpet", &["WW"], &[('W', "white_wool")], "white_carpet", 3);
    b.shaped("white_banner", &["WWW", "WWW", " S "],
        &[('W', "white_wool"), ('S', "stick")], "white_banner", 1);
    b.shapeless("white_concrete_powder",
        &[("sand", 4), ("gravel", 4), ("white_dye", 1)], "white_concrete_powder", 8);
    b.shapeless("white_stained_glass",
        &[("glass", 8), ("white_dye", 1)], "white_stained_glass", 8);
    b.shaped("white_stained_glass_pane", &["GGG", "GGG"],
        &[('G', "white_stained_glass")], "white_stained_glass_pane", 16);
    b.shapeless("white_terracotta_from_dye",
        &[("terracotta", 8), ("white_dye", 1)], "white_terracotta", 8);
    b.shapeless("white_candle_from_dye",
        &[("candle", 1), ("white_dye", 1)], "white_candle", 1);
    b.shapeless("white_shulker_box_from_dye",
        &[("shulker_box", 1), ("white_dye", 1)], "white_shulker_box", 1);

    // ---- tools & armour -------------------------------------------------
    let materials: &[(&str, &str)] = &[
        ("wooden", "oak_planks"), ("stone", "cobblestone"), ("iron", "iron_ingot"),
        ("golden", "gold_ingot"), ("diamond", "diamond"),
    ];
    for (m, mat) in materials {
        b.shaped(&format!("{m}_pickaxe"), &["MMM", " S ", " S "],
            &[('M', mat), ('S', "stick")], &format!("{m}_pickaxe"), 1);
        b.shaped(&format!("{m}_axe"), &["MM", "MS", " S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_axe"), 1);
        b.shaped(&format!("{m}_shovel"), &["M", "S", "S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_shovel"), 1);
        b.shaped(&format!("{m}_hoe"), &["MM", " S", " S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_hoe"), 1);
        b.shaped(&format!("{m}_sword"), &["M", "M", "S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_sword"), 1);
    }
    let armour: &[(&str, &str)] = &[
        ("leather", "leather"), ("iron", "iron_ingot"), ("golden", "gold_ingot"),
        ("diamond", "diamond"),
    ];
    for (m, mat) in armour {
        b.shaped(&format!("{m}_helmet"), &["MMM", "M M"], &[('M', mat)], &format!("{m}_helmet"), 1);
        b.shaped(&format!("{m}_chestplate"), &["M M", "MMM", "MMM"],
            &[('M', mat)], &format!("{m}_chestplate"), 1);
        b.shaped(&format!("{m}_leggings"), &["MMM", "M M", "M M"],
            &[('M', mat)], &format!("{m}_leggings"), 1);
        b.shaped(&format!("{m}_boots"), &["M M", "M M"], &[('M', mat)], &format!("{m}_boots"), 1);
    }
    b.shaped("chainmail_helmet", &["CCC", "C C"], &[('C', "chain")], "chainmail_helmet", 1);
    b.shaped("turtle_helmet", &["SSS", "S S"], &[('S', "scute")], "turtle_helmet", 1);
    b.shaped("shield", &["PIP", "PPP", " P "],
        &[('P', "oak_planks"), ('I', "iron_ingot")], "shield", 1);
    b.shaped("bow", &[" S", "S S", " S"], &[('S', "string")], "bow", 1);
    // vanilla bow also needs sticks; exact pattern:
    b.recipes.retain(|r| r.id != "minecraft:bow");
    b.shaped("bow", &[" /S", "/ S", " /S"], &[('/', "stick"), ('S', "string")], "bow", 1);
    b.shaped("crossbow", &["SIR", "PTP", " S "],
        &[('S', "stick"), ('I', "iron_ingot"), ('R', "string"),
          ('P', "oak_planks"), ('T', "tripwire_hook")], "crossbow", 1);
    b.shaped("arrow", &["F", "S", "T"],
        &[('F', "flint"), ('S', "stick"), ('T', "feather")], "arrow", 4);
    b.shaped("fishing_rod", &["  S", " SR", "S R"],
        &[('S', "stick"), ('R', "string")], "fishing_rod", 1);
    b.shaped("flint_and_steel", &["I ", " F"],
        &[('I', "iron_ingot"), ('F', "flint")], "flint_and_steel", 1);
    b.shaped("shears", &[" I", "I "], &[('I', "iron_ingot")], "shears", 1);
    b.shaped("bucket", &["I I", " I "], &[('I', "iron_ingot")], "bucket", 1);
    b.shaped("compass", &[" I ", "IRI", " I "],
        &[('I', "iron_ingot"), ('R', "redstone")], "compass", 1);
    b.shaped("clock", &[" G ", "GRG", " G "],
        &[('G', "gold_ingot"), ('R', "redstone")], "clock", 1);
    b.shaped("spyglass", &["A", "C", "C"],
        &[('A', "amethyst_shard"), ('C', "copper_ingot")], "spyglass", 1);
    b.shaped("brush", &["F", "C", "S"],
        &[('F', "feather"), ('C', "copper_ingot"), ('S', "stick")], "brush", 1);
    b.shaped("mace", &["H", "R"], &[('H', "heavy_core"), ('R', "breeze_rod")], "mace", 1);

    // ---- storage / utility blocks --------------------------------------
    let shaped_core: &[(&str, &[&str], &[(char, &str)], &str, i32)] = &[
        ("ender_chest", &["OOO", "OEO", "OOO"], &[('O', "obsidian"), ('E', "ender_eye")], "ender_chest", 1),
        ("trapped_chest", &["C", "H"], &[('C', "chest"), ('H', "tripwire_hook")], "trapped_chest", 1),
        ("shulker_box", &["S", "C", "S"], &[('S', "shulker_shell"), ('C', "chest")], "shulker_box", 1),
        ("hopper", &["I I", "ICI", " I "], &[('I', "iron_ingot"), ('C', "chest")], "hopper", 1),
        ("dispenser", &["CCC", "CBC", "CRC"], &[('C', "cobblestone"), ('B', "bow"), ('R', "redstone")], "dispenser", 1),
        ("dropper", &["CCC", "C C", "CRC"], &[('C', "cobblestone"), ('R', "redstone")], "dropper", 1),
        ("piston", &["PPP", "CIC", "CRC"], &[('P', "oak_planks"), ('C', "cobblestone"), ('I', "iron_ingot"), ('R', "redstone")], "piston", 1),
        ("sticky_piston", &["S", "P"], &[('S', "slime_ball"), ('P', "piston")], "sticky_piston", 1),
        ("observer", &["CCC", "RRQ", "CCC"], &[('C', "cobblestone"), ('R', "redstone"), ('Q', "quartz")], "observer", 1),
        ("note_block", &["PPP", "PRP", "PPP"], &[('P', "oak_planks"), ('R', "redstone")], "note_block", 1),
        ("jukebox", &["PPP", "PDP", "PPP"], &[('P', "oak_planks"), ('D', "diamond")], "jukebox", 1),
        ("tnt", &["GSG", "SGS", "GSG"], &[('G', "gunpowder"), ('S', "sand")], "tnt", 1),
        ("enchanting_table", &[" B ", "DOD", "OOO"], &[('B', "book"), ('D', "diamond"), ('O', "obsidian")], "enchanting_table", 1),
        ("anvil", &["III", " i ", "iii"], &[('I', "iron_block"), ('i', "iron_ingot")], "anvil", 1),
        ("grindstone", &["SBS", "P P"], &[('S', "stick"), ('B', "stone_slab"), ('P', "oak_planks")], "grindstone", 1),
        ("stonecutter", &[" I ", "SSS"], &[('I', "iron_ingot"), ('S', "stone")], "stonecutter", 1),
        ("smithing_table", &["II", "PP", "PP"], &[('I', "iron_ingot"), ('P', "oak_planks")], "smithing_table", 1),
        ("cartography_table", &["PP", "WW", "WW"], &[('P', "paper"), ('W', "oak_planks")], "cartography_table", 1),
        ("fletching_table", &["FF", "PP", "PP"], &[('F', "flint"), ('P', "oak_planks")], "fletching_table", 1),
        ("loom", &["SS", "PP"], &[('S', "string"), ('P', "oak_planks")], "loom", 1),
        ("brewing_stand", &[" B ", "CCC"], &[('B', "blaze_rod"), ('C', "cobblestone")], "brewing_stand", 1),
        ("cauldron", &["I I", "I I", "III"], &[('I', "iron_ingot")], "cauldron", 1),
        ("beacon", &["GGG", "GSG", "OOO"], &[('G', "glass"), ('S', "nether_star"), ('O', "obsidian")], "beacon", 1),
        ("conduit", &["SSS", "SHS", "SSS"], &[('S', "nautilus_shell"), ('H', "heart_of_the_sea")], "conduit", 1),
        ("respawn_anchor", &["GGG", "CCC", "GGG"], &[('G', "crying_obsidian"), ('C', "glowstone")], "respawn_anchor", 1),
        ("lodestone", &["SSS", "SIS", "SSS"], &[('S', "chiseled_stone_bricks"), ('I', "netherite_ingot")], "lodestone", 1),
        ("bookshelf", &["PPP", "BBB", "PPP"], &[('P', "oak_planks"), ('B', "book")], "bookshelf", 1),
        ("chiseled_bookshelf", &["PPP", "SSS", "PPP"], &[('P', "oak_planks"), ('S', "oak_slab")], "chiseled_bookshelf", 1),
        ("lectern", &["SSS", " B ", "SSS"], &[('S', "oak_slab"), ('B', "bookshelf")], "lectern", 1),
        ("composter", &["S S", "S S", "SSS"], &[('S', "oak_slab")], "composter", 1),
        ("beehive", &["PPP", "HHH", "PPP"], &[('P', "oak_planks"), ('H', "honeycomb")], "beehive", 1),
        ("crafter", &["III", "ICI", "RDR"], &[('I', "iron_ingot"), ('C', "crafting_table"), ('R', "redstone"), ('D', "dropper")], "crafter", 1),
        ("decorated_pot", &[" B ", "B B", " B "], &[('B', "brick")], "decorated_pot", 1),
        ("flower_pot", &["B B", " B "], &[('B', "brick")], "flower_pot", 1),
        ("item_frame", &["SSS", "SLS", "SSS"], &[('S', "stick"), ('L', "leather")], "item_frame", 1),
        ("glow_item_frame", &["G", "F"], &[('G', "glow_ink_sac"), ('F', "item_frame")], "glow_item_frame", 1),
        ("painting", &["SSS", "SWS", "SSS"], &[('S', "stick"), ('W', "white_wool")], "painting", 1),
        ("armor_stand", &["SSS", " S ", "SBS"], &[('S', "stick"), ('B', "smooth_stone_slab")], "armor_stand", 1),
        ("end_rod", &["P", "C"], &[('P', "popped_chorus_fruit"), ('C', "blaze_rod")], "end_rod", 4),
        ("lantern", &["III", "ITI", "III"], &[('I', "iron_nugget"), ('T', "torch")], "lantern", 1),
        ("soul_lantern", &["III", "ITI", "III"], &[('I', "iron_nugget"), ('T', "soul_torch")], "soul_lantern", 1),
        ("chain", &["N", "I", "N"], &[('N', "iron_nugget"), ('I', "iron_ingot")], "chain", 1),
        ("iron_bars", &["III", "III"], &[('I', "iron_ingot")], "iron_bars", 16),
        ("glass_pane", &["GGG", "GGG"], &[('G', "glass")], "glass_pane", 16),
        ("tinted_glass", &[" A ", "AGA", " A "], &[('A', "amethyst_shard"), ('G', "glass")], "tinted_glass", 2),
        ("scaffolding", &["BSB", "B B", "B B"], &[('B', "bamboo"), ('S', "string")], "scaffolding", 6),
        ("bowl", &["P P", " P "], &[('P', "oak_planks")], "bowl", 4),
        ("glass_bottle", &["G G", " G "], &[('G', "glass")], "glass_bottle", 3),
        ("candle", &["S", "H"], &[('S', "string"), ('H', "honeycomb")], "candle", 1),
        ("lead", &["SS ", "SS ", "  S"], &[('S', "string")], "lead", 2),
        ("minecart", &["I I", "III"], &[('I', "iron_ingot")], "minecart", 1),
        ("chest_minecart", &["C", "M"], &[('C', "chest"), ('M', "minecart")], "chest_minecart", 1),
        ("hopper_minecart", &["H", "M"], &[('H', "hopper"), ('M', "minecart")], "hopper_minecart", 1),
        ("furnace_minecart", &["F", "M"], &[('F', "furnace"), ('M', "minecart")], "furnace_minecart", 1),
        ("tnt_minecart", &["T", "M"], &[('T', "tnt"), ('M', "minecart")], "tnt_minecart", 1),
        ("rail", &["I I", "ISI", "I I"], &[('I', "iron_ingot"), ('S', "stick")], "rail", 16),
        ("powered_rail", &["G G", "GSG", "GRG"], &[('G', "gold_ingot"), ('S', "stick"), ('R', "redstone")], "powered_rail", 6),
        ("detector_rail", &["I I", "IPI", "IRI"], &[('I', "iron_ingot"), ('P', "stone_pressure_plate"), ('R', "redstone")], "detector_rail", 6),
        ("activator_rail", &["ISI", "IRI", "ISI"], &[('I', "iron_ingot"), ('S', "stick"), ('R', "redstone_torch")], "activator_rail", 6),
        ("redstone_torch", &["R", "S"], &[('R', "redstone"), ('S', "stick")], "redstone_torch", 1),
        ("repeater", &["TRT", "SSS"], &[('T', "redstone_torch"), ('R', "redstone"), ('S', "stone")], "repeater", 1),
        ("comparator", &[" T ", "TQT", "SSS"], &[('T', "redstone_torch"), ('Q', "quartz"), ('S', "stone")], "comparator", 1),
        ("lever", &["S", "C"], &[('S', "stick"), ('C', "cobblestone")], "lever", 1),
        ("stone_button", &["S"], &[('S', "stone")], "stone_button", 1),
        ("stone_pressure_plate", &["SS"], &[('S', "stone")], "stone_pressure_plate", 1),
        ("light_weighted_pressure_plate", &["GG"], &[('G', "gold_ingot")], "light_weighted_pressure_plate", 1),
        ("heavy_weighted_pressure_plate", &["II"], &[('I', "iron_ingot")], "heavy_weighted_pressure_plate", 1),
        ("tripwire_hook", &["I", "S", "P"], &[('I', "iron_ingot"), ('S', "stick"), ('P', "oak_planks")], "tripwire_hook", 2),
        ("daylight_detector", &["GGG", "QQQ", "SSS"], &[('G', "glass"), ('Q', "quartz"), ('S', "oak_slab")], "daylight_detector", 1),
        ("target", &[" R ", "RHR", " R "], &[('R', "redstone"), ('H', "hay_block")], "target", 1),
        ("lightning_rod", &["C", "C", "C"], &[('C', "copper_ingot")], "lightning_rod", 1),
        ("copper_bulb", &["CCC", "CBC", "CRC"], &[('C', "copper_block"), ('B', "blaze_rod"), ('R', "redstone")], "copper_bulb", 4),
        ("iron_door", &["II", "II", "II"], &[('I', "iron_ingot")], "iron_door", 3),
        ("iron_trapdoor", &["II", "II"], &[('I', "iron_ingot")], "iron_trapdoor", 1),
        ("copper_door", &["CC", "CC", "CC"], &[('C', "copper_ingot")], "copper_door", 3),
        ("copper_trapdoor", &["CC", "CC"], &[('C', "copper_ingot")], "copper_trapdoor", 2),
        ("end_crystal", &["GGG", "GEG", "GTG"], &[('G', "glass"), ('E', "ender_eye"), ('T', "ghast_tear")], "end_crystal", 1),
        ("fire_charge", &["CPG"], &[('C', "coal"), ('P', "blaze_powder"), ('G', "gunpowder")], "fire_charge", 3),
        ("writable_book", &["B", "I", "F"], &[('B', "book"), ('I', "ink_sac"), ('F', "feather")], "writable_book", 1),
        ("golden_carrot", &["NNN", "NCN", "NNN"], &[('N', "gold_nugget"), ('C', "carrot")], "golden_carrot", 1),
        ("golden_apple", &["GGG", "GAG", "GGG"], &[('G', "gold_ingot"), ('A', "apple")], "golden_apple", 1),
        ("glistering_melon_slice", &["NNN", "NMN", "NNN"], &[('N', "gold_nugget"), ('M', "melon_slice")], "glistering_melon_slice", 1),
        ("fermented_spider_eye", &["M", "S", "E"], &[('M', "brown_mushroom"), ('S', "sugar"), ('E', "spider_eye")], "fermented_spider_eye", 1),
        ("magma_cream", &["B", "S"], &[('B', "blaze_powder"), ('S', "slime_ball")], "magma_cream", 1),
        ("ender_eye", &["P", "B"], &[('P', "ender_pearl"), ('B', "blaze_powder")], "ender_eye", 1),
    ];
    for (id, rows, key, out, count) in shaped_core {
        b.shaped(id, rows, key, out, *count);
    }

    // ---- shapeless core --------------------------------------------------
    let shapeless_core: &[(&str, &[(&str, i32)], &str, i32)] = &[
        ("paper", &[("sugar_cane", 3)], "paper", 3),
        ("firework_rocket", &[("paper", 1), ("gunpowder", 1)], "firework_rocket", 3),
        ("firework_rocket_2", &[("paper", 1), ("gunpowder", 2)], "firework_rocket", 3),
        ("firework_rocket_3", &[("paper", 1), ("gunpowder", 3)], "firework_rocket", 3),
        ("book", &[("paper", 3), ("leather", 1)], "book", 1),
        ("sugar", &[("sugar_cane", 1)], "sugar", 1),
        ("bone_meal", &[("bone", 1)], "bone_meal", 3),
        ("blaze_powder", &[("blaze_rod", 1)], "blaze_powder", 2),
        ("ender_pearl_from", &[("ender_pearl", 1)], "ender_pearl", 1),
        ("clay_ball_from_clay", &[("clay", 1)], "clay_ball", 4),
        ("snowball_from_snow_block", &[("snow_block", 1)], "snowball", 4),
        ("wheat_from_hay_block", &[("hay_block", 1)], "wheat", 9),
        ("bread", &[("wheat", 3)], "bread", 1),
        ("cookie", &[("wheat", 2), ("cocoa_beans", 1)], "cookie", 8),
        ("cake", &[("milk_bucket", 3), ("sugar", 2), ("egg", 1), ("wheat", 3)], "cake", 1),
        ("pumpkin_pie", &[("pumpkin", 1), ("sugar", 1), ("egg", 1)], "pumpkin_pie", 1),
        ("mushroom_stew", &[("brown_mushroom", 1), ("red_mushroom", 1), ("bowl", 1)], "mushroom_stew", 1),
        ("rabbit_stew", &[("cooked_rabbit", 1), ("carrot", 1), ("baked_potato", 1), ("brown_mushroom", 1), ("bowl", 1)], "rabbit_stew", 1),
        ("beetroot_soup", &[("beetroot", 6), ("bowl", 1)], "beetroot_soup", 1),
        ("suspicious_stew", &[("brown_mushroom", 1), ("red_mushroom", 1), ("bowl", 1), ("poppy", 1)], "suspicious_stew", 1),
        ("melon_seeds", &[("melon_slice", 1)], "melon_seeds", 1),
        ("pumpkin_seeds", &[("pumpkin", 1)], "pumpkin_seeds", 4),
        ("jack_o_lantern", &[("carved_pumpkin", 1), ("torch", 1)], "jack_o_lantern", 1),
        ("glowstone", &[("glowstone_dust", 4)], "glowstone", 1),
        ("sea_lantern", &[("prismarine_shard", 4), ("prismarine_crystals", 5)], "sea_lantern", 1),
        ("prismarine", &[("prismarine_shard", 4)], "prismarine", 1),
        ("prismarine_bricks", &[("prismarine_shard", 9)], "prismarine_bricks", 1),
        ("dark_prismarine", &[("prismarine_shard", 8), ("black_dye", 1)], "dark_prismarine", 1),
        ("quartz_block", &[("quartz", 4)], "quartz_block", 1),
        ("amethyst_block", &[("amethyst_shard", 4)], "amethyst_block", 1),
        ("copper_block", &[("copper_ingot", 9)], "copper_block", 1),
        ("iron_block", &[("iron_ingot", 9)], "iron_block", 1),
        ("gold_block", &[("gold_ingot", 9)], "gold_block", 1),
        ("diamond_block", &[("diamond", 9)], "diamond_block", 1),
        ("emerald_block", &[("emerald", 9)], "emerald_block", 1),
        ("lapis_block", &[("lapis_lazuli", 9)], "lapis_block", 1),
        ("redstone_block", &[("redstone", 9)], "redstone_block", 1),
        ("coal_block", &[("coal", 9)], "coal_block", 1),
        ("netherite_block", &[("netherite_ingot", 9)], "netherite_block", 1),
        ("raw_iron_block", &[("raw_iron", 9)], "raw_iron_block", 1),
        ("raw_gold_block", &[("raw_gold", 9)], "raw_gold_block", 1),
        ("raw_copper_block", &[("raw_copper", 9)], "raw_copper_block", 1),
        ("bone_block", &[("bone_meal", 9)], "bone_block", 1),
        ("hay_block", &[("wheat", 9)], "hay_block", 1),
        ("dried_kelp_block", &[("dried_kelp", 9)], "dried_kelp_block", 1),
        ("slime_block", &[("slime_ball", 9)], "slime_block", 1),
        ("honey_block", &[("honey_bottle", 4)], "honey_block", 1),
        ("honeycomb_block", &[("honeycomb", 4)], "honeycomb_block", 1),
        ("nether_wart_block", &[("nether_wart", 9)], "nether_wart_block", 1),
        ("iron_ingot_from_block", &[("iron_block", 1)], "iron_ingot", 9),
        ("gold_ingot_from_block", &[("gold_block", 1)], "gold_ingot", 9),
        ("diamond_from_block", &[("diamond_block", 1)], "diamond", 9),
        ("emerald_from_block", &[("emerald_block", 1)], "emerald", 9),
        ("lapis_from_block", &[("lapis_block", 1)], "lapis_lazuli", 9),
        ("redstone_from_block", &[("redstone_block", 1)], "redstone", 9),
        ("coal_from_block", &[("coal_block", 1)], "coal", 9),
        ("copper_ingot_from_block", &[("copper_block", 1)], "copper_ingot", 9),
        ("netherite_ingot_from_block", &[("netherite_block", 1)], "netherite_ingot", 9),
        ("iron_nugget_from_ingot", &[("iron_ingot", 1)], "iron_nugget", 9),
        ("gold_nugget_from_ingot", &[("gold_ingot", 1)], "gold_nugget", 9),
        ("iron_ingot_from_nuggets", &[("iron_nugget", 9)], "iron_ingot", 1),
        ("gold_ingot_from_nuggets", &[("gold_nugget", 9)], "gold_ingot", 1),
        ("netherite_ingot", &[("netherite_scrap", 4), ("gold_ingot", 4)], "netherite_ingot", 1),
        ("lodestone_compass", &[("compass", 1)], "compass", 1),
        ("recovery_compass", &[("compass", 1), ("echo_shard", 8)], "recovery_compass", 1),
        ("mud", &[("dirt", 1), ("water_bucket", 1)], "mud", 1),
        ("packed_mud", &[("mud", 1), ("wheat", 1)], "packed_mud", 1),
        ("coarse_dirt", &[("dirt", 2), ("gravel", 2)], "coarse_dirt", 4),
        ("rooted_dirt", &[("dirt", 1), ("hanging_roots", 1)], "rooted_dirt", 1),
        ("mossy_cobblestone", &[("cobblestone", 1), ("moss_block", 1)], "mossy_cobblestone", 1),
        ("mossy_stone_bricks", &[("stone_bricks", 1), ("moss_block", 1)], "mossy_stone_bricks", 1),
        ("granite", &[("diorite", 1), ("quartz", 1)], "granite", 1),
        ("diorite", &[("cobblestone", 2), ("quartz", 2)], "diorite", 2),
        ("andesite", &[("diorite", 1), ("cobblestone", 1)], "andesite", 2),
        ("blackstone_from", &[("blackstone", 1)], "blackstone", 1),
        ("nether_bricks_from", &[("nether_brick_item", 4)], "nether_bricks", 1),
        ("red_nether_bricks", &[("nether_brick_item", 2), ("nether_wart", 2)], "red_nether_bricks", 1),
        ("end_stone_bricks", &[("end_stone", 4)], "end_stone_bricks", 4),
        ("purpur_block", &[("popped_chorus_fruit", 4)], "purpur_block", 4),
        ("sandstone", &[("sand", 4)], "sandstone", 1),
        ("red_sandstone", &[("red_sand", 4)], "red_sandstone", 1),
        ("bricks", &[("brick", 4)], "bricks", 1),
        ("mud_bricks", &[("packed_mud", 4)], "mud_bricks", 4),
        ("resin_bricks", &[("resin_brick", 4)], "resin_bricks", 1),
        ("stone_bricks", &[("stone", 4)], "stone_bricks", 4),
        ("deepslate_bricks", &[("cobbled_deepslate", 4)], "deepslate_bricks", 4),
        ("deepslate_tiles", &[("deepslate_bricks", 4)], "deepslate_tiles", 4),
        ("polished_deepslate", &[("cobbled_deepslate", 4)], "polished_deepslate", 4),
        ("polished_blackstone", &[("blackstone", 4)], "polished_blackstone", 4),
        ("polished_blackstone_bricks", &[("polished_blackstone", 4)], "polished_blackstone_bricks", 4),
        ("polished_granite", &[("granite", 4)], "polished_granite", 4),
        ("polished_diorite", &[("diorite", 4)], "polished_diorite", 4),
        ("polished_andesite", &[("andesite", 4)], "polished_andesite", 4),
        ("polished_tuff", &[("tuff", 4)], "polished_tuff", 4),
        ("tuff_bricks", &[("polished_tuff", 4)], "tuff_bricks", 4),
        ("chiseled_tuff_from", &[("tuff_slab", 2)], "chiseled_tuff", 1),
        ("cut_copper", &[("copper_block", 4)], "cut_copper", 4),
        ("waxed_copper_block", &[("copper_block", 1), ("honeycomb", 1)], "waxed_copper_block", 1),
        ("quartz_bricks", &[("quartz_block", 4)], "quartz_bricks", 4),
        ("chiseled_quartz_block", &[("quartz_slab", 2)], "chiseled_quartz_block", 1),
        ("quartz_pillar", &[("quartz_block", 2)], "quartz_pillar", 2),
        ("chiseled_stone_bricks", &[("stone_brick_slab", 2)], "chiseled_stone_bricks", 1),
        ("chiseled_deepslate", &[("cobbled_deepslate_slab", 2)], "chiseled_deepslate", 1),
        ("chiseled_polished_blackstone", &[("polished_blackstone_slab", 2)], "chiseled_polished_blackstone", 1),
        ("chiseled_sandstone", &[("sandstone_slab", 2)], "chiseled_sandstone", 1),
        ("chiseled_red_sandstone", &[("red_sandstone_slab", 2)], "chiseled_red_sandstone", 1),
        ("cut_sandstone", &[("sandstone_slab", 2)], "cut_sandstone", 1),
        ("cut_red_sandstone", &[("red_sandstone_slab", 2)], "cut_red_sandstone", 1),
        ("chiseled_nether_bricks", &[("nether_brick_slab", 2)], "chiseled_nether_bricks", 1),
        ("chiseled_resin_bricks", &[("resin_brick_slab", 2)], "chiseled_resin_bricks", 1),
        ("chiseled_tuff_bricks", &[("tuff_brick_slab", 2)], "chiseled_tuff_bricks", 1),
        ("chiseled_copper", &[("cut_copper_slab", 2)], "chiseled_copper", 1),
    ];
    for (id, inputs, out, count) in shapeless_core {
        // Skip identity placeholder recipes (kept above only as docs).
        if inputs.len() == 1 && s(inputs[0].0) == s(out) && inputs[0].1 == *count { continue; }
        b.shapeless(id, inputs, out, *count);
    }

    // ---- stone variants: slab/stairs/wall families ----------------------
    let stone_bases: &[&str] = &[
        "stone", "cobblestone", "mossy_cobblestone", "stone_bricks",
        "mossy_stone_bricks", "granite", "polished_granite", "diorite",
        "polished_diorite", "andesite", "polished_andesite", "sandstone",
        "smooth_sandstone", "cut_sandstone", "red_sandstone",
        "smooth_red_sandstone", "cut_red_sandstone", "bricks", "mud_bricks",
        "resin_bricks", "nether_bricks", "red_nether_bricks", "blackstone",
        "polished_blackstone", "polished_blackstone_bricks", "end_stone_bricks",
        "prismarine", "prismarine_bricks", "dark_prismarine", "quartz_block",
        "smooth_quartz", "purpur_block", "deepslate_bricks", "deepslate_tiles",
        "cobbled_deepslate", "polished_deepslate", "tuff", "polished_tuff",
        "tuff_bricks", "cut_copper", "exposed_cut_copper",
        "weathered_cut_copper", "oxidized_cut_copper",
    ];
    for base in stone_bases {
        let slab = if *base == "quartz_block" { "quartz_slab".to_string() }
            else if *base == "bricks" { "brick_slab".to_string() }
            else if *base == "nether_bricks" { "nether_brick_slab".to_string() }
            else if *base == "red_nether_bricks" { "red_nether_brick_slab".to_string() }
            else if *base == "end_stone_bricks" { "end_stone_brick_slab".to_string() }
            else if *base == "stone_bricks" { "stone_brick_slab".to_string() }
            else if *base == "mossy_stone_bricks" { "mossy_stone_brick_slab".to_string() }
            else if *base == "deepslate_bricks" { "deepslate_brick_slab".to_string() }
            else if *base == "deepslate_tiles" { "deepslate_tile_slab".to_string() }
            else if *base == "tuff_bricks" { "tuff_brick_slab".to_string() }
            else if *base == "resin_bricks" { "resin_brick_slab".to_string() }
            else if *base == "mud_bricks" { "mud_brick_slab".to_string() }
            else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_slab".to_string() }
            else if *base == "purpur_block" { "purpur_slab".to_string() }
            else { format!("{base}_slab") };
        let stairs = if *base == "quartz_block" { "quartz_stairs".to_string() }
            else if *base == "bricks" { "brick_stairs".to_string() }
            else if *base == "nether_bricks" { "nether_brick_stairs".to_string() }
            else if *base == "red_nether_bricks" { "red_nether_brick_stairs".to_string() }
            else if *base == "end_stone_bricks" { "end_stone_brick_stairs".to_string() }
            else if *base == "stone_bricks" { "stone_brick_stairs".to_string() }
            else if *base == "mossy_stone_bricks" { "mossy_stone_brick_stairs".to_string() }
            else if *base == "deepslate_bricks" { "deepslate_brick_stairs".to_string() }
            else if *base == "deepslate_tiles" { "deepslate_tile_stairs".to_string() }
            else if *base == "tuff_bricks" { "tuff_brick_stairs".to_string() }
            else if *base == "resin_bricks" { "resin_brick_stairs".to_string() }
            else if *base == "mud_bricks" { "mud_brick_stairs".to_string() }
            else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_stairs".to_string() }
            else if *base == "purpur_block" { "purpur_stairs".to_string() }
            else { format!("{base}_stairs") };
        b.shaped(&slab, &["BBB"], &[('B', base)], &slab, 6);
        b.shaped(&stairs, &["B  ", "BB ", "BBB"], &[('B', base)], &stairs, 4);
        // walls (not for smooth/cut/quartz/purpur variants in vanilla)
        let wall_ok = !base.starts_with("smooth") && !base.starts_with("cut")
            && *base != "quartz_block" && *base != "purpur_block" && *base != "stone";
        if wall_ok {
            let wall = if *base == "bricks" { "brick_wall".to_string() }
                else if *base == "nether_bricks" { "nether_brick_wall".to_string() }
                else if *base == "red_nether_bricks" { "red_nether_brick_wall".to_string() }
                else if *base == "end_stone_bricks" { "end_stone_brick_wall".to_string() }
                else if *base == "stone_bricks" { "stone_brick_wall".to_string() }
                else if *base == "mossy_stone_bricks" { "mossy_stone_brick_wall".to_string() }
                else if *base == "deepslate_bricks" { "deepslate_brick_wall".to_string() }
                else if *base == "deepslate_tiles" { "deepslate_tile_wall".to_string() }
                else if *base == "tuff_bricks" { "tuff_brick_wall".to_string() }
                else if *base == "resin_bricks" { "resin_brick_wall".to_string() }
                else if *base == "mud_bricks" { "mud_brick_wall".to_string() }
                else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_wall".to_string() }
                else { format!("{base}_wall") };
            b.shaped(&wall, &["BBB", "BBB"], &[('B', base)], &wall, 6);
            b.stonecut(base, &wall, 1);
        }
        // stonecutting: slab x2, stairs, wall where applicable
        b.stonecut(base, &slab, 2);
        b.stonecut(base, &stairs, 1);
    }
    // extra stonecutting chains
    let stonecut_extra: &[(&str, &str, i32)] = &[
        ("stone", "stone_bricks", 1), ("stone", "chiseled_stone_bricks", 1),
        ("cobblestone", "stone_bricks", 1),
        ("sandstone", "chiseled_sandstone", 1), ("sandstone", "cut_sandstone", 1),
        ("red_sandstone", "chiseled_red_sandstone", 1), ("red_sandstone", "cut_red_sandstone", 1),
        ("quartz_block", "chiseled_quartz_block", 1), ("quartz_block", "quartz_pillar", 1),
        ("quartz_block", "quartz_bricks", 1),
        ("cobbled_deepslate", "deepslate_bricks", 1), ("cobbled_deepslate", "deepslate_tiles", 1),
        ("cobbled_deepslate", "polished_deepslate", 1), ("cobbled_deepslate", "chiseled_deepslate", 1),
        ("deepslate_bricks", "deepslate_tiles", 1),
        ("blackstone", "polished_blackstone", 1), ("blackstone", "polished_blackstone_bricks", 1),
        ("polished_blackstone", "polished_blackstone_bricks", 1),
        ("polished_blackstone", "chiseled_polished_blackstone", 1),
        ("tuff", "polished_tuff", 1), ("tuff", "tuff_bricks", 1), ("tuff", "chiseled_tuff", 1),
        ("polished_tuff", "tuff_bricks", 1), ("tuff_bricks", "chiseled_tuff_bricks", 1),
        ("copper_block", "cut_copper", 4), ("copper_block", "chiseled_copper", 1),
        ("exposed_copper", "exposed_cut_copper", 4), ("weathered_copper", "weathered_cut_copper", 4),
        ("oxidized_copper", "oxidized_cut_copper", 4),
        ("end_stone", "end_stone_bricks", 1),
        ("stone", "smooth_stone", 1),
        ("sandstone", "smooth_sandstone", 1),
        ("red_sandstone", "smooth_red_sandstone", 1),
        ("mossy_cobblestone", "mossy_cobblestone_wall", 1),
        ("mossy_stone_bricks", "mossy_stone_brick_wall", 1),
        ("granite", "polished_granite", 1), ("diorite", "polished_diorite", 1),
        ("andesite", "polished_andesite", 1),
    ];
    for (i, o, c) in stonecut_extra { b.stonecut(i, o, *c); }

    // ---- smelting / blasting / smoking / campfire -----------------------
    let smelt: &[(&str, &str, f32)] = &[
        ("raw_iron", "iron_ingot", 0.7), ("iron_ore", "iron_ingot", 0.7),
        ("deepslate_iron_ore", "iron_ingot", 0.7),
        ("raw_gold", "gold_ingot", 1.0), ("gold_ore", "gold_ingot", 1.0),
        ("deepslate_gold_ore", "gold_ingot", 1.0), ("nether_gold_ore", "gold_ingot", 1.0),
        ("raw_copper", "copper_ingot", 0.7), ("copper_ore", "copper_ingot", 0.7),
        ("deepslate_copper_ore", "copper_ingot", 0.7),
        ("ancient_debris", "netherite_scrap", 2.0),
        ("diamond_ore", "diamond", 1.0),
        ("deepslate_diamond_ore", "diamond", 1.0),
        ("emerald_ore", "emerald", 1.0),
        ("deepslate_emerald_ore", "emerald", 1.0),
        ("redstone_ore", "redstone", 0.7),
        ("deepslate_redstone_ore", "redstone", 0.7),
        ("lapis_ore", "lapis_lazuli", 0.2),
        ("deepslate_lapis_ore", "lapis_lazuli", 0.2),
        ("coal_ore", "coal", 0.1),
        ("deepslate_coal_ore", "coal", 0.1),
        ("quartz_ore", "quartz", 0.2),
        ("nether_quartz_ore", "quartz", 0.2),
        ("gilded_blackstone", "gold_nugget", 1.0),
        ("stone_bricks", "cracked_stone_bricks", 0.1),
        ("deepslate_bricks", "cracked_deepslate_bricks", 0.1),
        ("deepslate_tiles", "cracked_deepslate_tiles", 0.1),
        ("nether_bricks", "cracked_nether_bricks", 0.1),
        ("polished_blackstone_bricks", "cracked_polished_blackstone_bricks", 0.1),
        ("sand", "glass", 0.1), ("red_sand", "glass", 0.1),
        ("cobblestone", "stone", 0.1), ("stone", "smooth_stone", 0.1),
        ("sandstone", "smooth_sandstone", 0.1), ("red_sandstone", "smooth_red_sandstone", 0.1),
        ("quartz_block", "smooth_quartz", 0.1),
        ("clay_ball", "brick", 0.3), ("clay", "terracotta", 0.35),
        ("netherrack", "nether_brick", 0.1),
        ("basalt", "smooth_basalt", 0.1),
        ("cobbled_deepslate", "deepslate", 0.1),
        ("wet_sponge", "sponge", 0.15),
        ("oak_log", "charcoal", 0.15), ("spruce_log", "charcoal", 0.15),
        ("birch_log", "charcoal", 0.15), ("jungle_log", "charcoal", 0.15),
        ("acacia_log", "charcoal", 0.15), ("dark_oak_log", "charcoal", 0.15),
        ("mangrove_log", "charcoal", 0.15), ("cherry_log", "charcoal", 0.15),
        ("pale_oak_log", "charcoal", 0.15),
        ("cactus", "green_dye", 0.1), ("sea_pickle", "lime_dye", 0.1),
        ("chorus_fruit", "popped_chorus_fruit", 0.1),
        ("resin_clump", "resin_brick", 0.1),
        ("iron_sword", "iron_nugget", 0.1), ("iron_pickaxe", "iron_nugget", 0.1),
        ("iron_axe", "iron_nugget", 0.1), ("iron_shovel", "iron_nugget", 0.1),
        ("iron_hoe", "iron_nugget", 0.1), ("iron_helmet", "iron_nugget", 0.1),
        ("iron_chestplate", "iron_nugget", 0.1), ("iron_leggings", "iron_nugget", 0.1),
        ("iron_boots", "iron_nugget", 0.1), ("chainmail_helmet", "iron_nugget", 0.1),
        ("chainmail_chestplate", "iron_nugget", 0.1),
        ("chainmail_leggings", "iron_nugget", 0.1), ("chainmail_boots", "iron_nugget", 0.1),
        ("golden_sword", "gold_nugget", 0.1), ("golden_pickaxe", "gold_nugget", 0.1),
        ("golden_axe", "gold_nugget", 0.1), ("golden_shovel", "gold_nugget", 0.1),
        ("golden_hoe", "gold_nugget", 0.1), ("golden_helmet", "gold_nugget", 0.1),
        ("golden_chestplate", "gold_nugget", 0.1), ("golden_leggings", "gold_nugget", 0.1),
        ("golden_boots", "gold_nugget", 0.1), ("golden_horse_armor", "gold_nugget", 0.1),
        ("iron_horse_armor", "iron_nugget", 0.1),
    ];
    for (i, o, xp) in smelt {
        b.cook(RecipeKind::Smelting, i, o, *xp, 200);
        // ores/raw metals also blast at half time
        if i.contains("ore") || i.starts_with("raw_")
            || *i == "ancient_debris" || o.ends_with("_nugget") {
            b.cook(RecipeKind::Blasting, i, o, *xp, 100);
        }
    }
    for w in WOODS {
        let variants: Vec<String> = if *w == "bamboo" {
            vec!["bamboo_block".into(), "stripped_bamboo_block".into()]
        } else if *w == "crimson" || *w == "warped" {
            vec![format!("{w}_stem"), format!("stripped_{w}_stem"),
                 format!("{w}_hyphae"), format!("stripped_{w}_hyphae")]
        } else {
            vec![format!("stripped_{w}_log"), format!("{w}_wood"),
                 format!("stripped_{w}_wood")]
        };
        for v in &variants {
            b.cook(RecipeKind::Smelting, v, "charcoal", 0.15, 200);
        }
    }
    let food: &[(&str, &str, f32)] = &[
        ("porkchop", "cooked_porkchop", 0.35), ("beef", "cooked_beef", 0.35),
        ("chicken", "cooked_chicken", 0.35), ("mutton", "cooked_mutton", 0.35),
        ("rabbit", "cooked_rabbit", 0.35), ("cod", "cooked_cod", 0.35),
        ("salmon", "cooked_salmon", 0.35), ("potato", "baked_potato", 0.35),
        ("kelp", "dried_kelp", 0.1),
    ];
    for (i, o, xp) in food {
        b.cook(RecipeKind::Smelting, i, o, *xp, 200);
        b.cook(RecipeKind::Smoking, i, o, *xp, 100);
        b.cook(RecipeKind::Campfire, i, o, *xp, 600);
    }
    for c in COLORS {
        b.cook(RecipeKind::Smelting, &format!("{c}_terracotta"),
            &format!("{c}_glazed_terracotta"), 0.1, 200);
    }

    // ---- smithing: netherite upgrade + trims ----------------------------
    for piece in ["sword", "pickaxe", "axe", "shovel", "hoe",
                  "helmet", "chestplate", "leggings", "boots"] {
        b.smithing("netherite_upgrade_smithing_template",
            &format!("diamond_{piece}"), "netherite_ingot", &format!("netherite_{piece}"));
    }
    let trims = ["sentry", "dune", "coast", "wild", "ward", "eye", "vex",
        "tide", "snout", "rib", "spire", "wayfinder", "shaper", "silence",
        "raiser", "host", "flow", "bolt"];
    for t in trims {
        let base = match t {
            "dune" => "sandstone",
            "wild" => "mossy_cobblestone",
            "ward" | "silence" => "cobbled_deepslate",
            "eye" => "end_stone",
            "tide" => "prismarine",
            "snout" => "blackstone",
            "rib" => "netherrack",
            "spire" => "purpur_block",
            "wayfinder" | "shaper" | "raiser" | "host" => "terracotta",
            "flow" => "breeze_rod",
            "bolt" => "copper_block",
            _ => "cobblestone", // sentry, coast, vex
        };
        b.shaped(&format!("{t}_armor_trim_smithing_template_copy"),
            &["DTD", "DBD", "DDD"],
            &[('D', "diamond"), ('T', &format!("{t}_armor_trim_smithing_template")),
              ('B', base)],
            &format!("{t}_armor_trim_smithing_template"), 2);
    }
    b.shaped("netherite_upgrade_smithing_template_copy",
        &["DTD", "DBD", "DDD"],
        &[('D', "diamond"), ('T', "netherite_upgrade_smithing_template"),
          ('B', "netherrack")],
        "netherite_upgrade_smithing_template", 2);

    // ---- dyes ------------------------------------------------------------
    let dye_src: &[(&str, &str)] = &[
        ("poppy", "red_dye"), ("red_tulip", "red_dye"), ("rose_bush", "red_dye"),
        ("beetroot", "red_dye"), ("dandelion", "yellow_dye"), ("sunflower", "yellow_dye"),
        ("cornflower", "blue_dye"), ("lapis_lazuli", "blue_dye"),
        ("allium", "magenta_dye"), ("lilac", "magenta_dye"), ("pink_tulip", "pink_dye"),
        ("peony", "pink_dye"), ("oxeye_daisy", "light_gray_dye"),
        ("azure_bluet", "light_gray_dye"), ("white_tulip", "light_gray_dye"),
        ("orange_tulip", "orange_dye"), ("torchflower", "orange_dye"),
        ("lily_of_the_valley", "white_dye"), ("bone_meal", "white_dye"),
        ("ink_sac", "black_dye"), ("wither_rose", "black_dye"),
        ("cocoa_beans", "brown_dye"), ("pitcher_plant", "cyan_dye"),
        ("blue_orchid", "light_blue_dye"), ("closed_eyeblossom", "gray_dye"),
        ("open_eyeblossom", "orange_dye"),
    ];
    for (src, dye) in dye_src {
        let count = if *src == "rose_bush" || *src == "lilac" || *src == "peony"
            || *src == "sunflower" { 2 } else { 1 };
        b.shapeless(&format!("{dye}_from_{src}"), &[(src, 1)], dye, count);
    }
    let dye_mix: &[(&str, &str, &str)] = &[
        ("red_dye", "yellow_dye", "orange_dye"), ("red_dye", "blue_dye", "purple_dye"),
        ("blue_dye", "green_dye", "cyan_dye"), ("blue_dye", "white_dye", "light_blue_dye"),
        ("green_dye", "white_dye", "lime_dye"), ("red_dye", "white_dye", "pink_dye"),
        ("purple_dye", "pink_dye", "magenta_dye"), ("black_dye", "white_dye", "gray_dye"),
        ("gray_dye", "white_dye", "light_gray_dye"),
    ];
    for (a, c, out) in dye_mix {
        b.shapeless(&format!("{out}_mix"), &[(a, 1), (c, 1)], out, 2);
    }

    b.recipes
}

pub fn recipes() -> &'static [Recipe] {
    static R: OnceLock<Vec<Recipe>> = OnceLock::new();
    R.get_or_init(build)
}
pub fn recipes_of(kind: RecipeKind) -> Vec<&'static Recipe> {
    recipes().iter().filter(|r| r.kind == kind).collect()
}


fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}
fn is_any_planks(name: &str) -> bool {
    let n = short_name(name);
    WOODS.iter().any(|w| n == format!("{w}_planks"))
}
fn is_any_log(name: &str) -> bool {
    let n = short_name(name);
    matches!(n, "bamboo_block" | "stripped_bamboo_block")
        || WOODS.iter().any(|w| {
            n == format!("{w}_log") || n == format!("stripped_{w}_log")
                || n == format!("{w}_wood")
                || n == format!("stripped_{w}_wood")
                || n == format!("{w}_stem")
                || n == format!("stripped_{w}_stem")
                || n == format!("{w}_hyphae")
                || n == format!("stripped_{w}_hyphae")
        })
}
fn is_any_wooden_slab(name: &str) -> bool {
    let n = short_name(name);
    n == "bamboo_mosaic_slab"
        || WOODS.iter().any(|w| n == format!("{w}_slab"))
}
/// Vanilla ingredient-tag matching for the recipe model, whose
/// patterns store one representative item (usually oak/cobblestone).
/// The representative is a tag only where vanilla uses a tag and the
/// output is not wood-specific: any planks/logs/wooden slabs may be
/// mixed cell-by-cell (barrel, shield, bookshelf, smoker, campfire,
/// lectern, composter, piston, stations, ...), stone tools/furnace
/// accept cobblestone/cobbled deepslate/blackstone, painting accepts
/// any wool, TNT any sand, campfire coal or charcoal. CraftingData
/// still sends the representative recipe; the server-side matcher
/// and recipe-book planner accept the full tag (integrator note:
/// client recipe-book highlighting for non-oak variants needs
/// generated variant recipes or descriptor tags in packets.rs).
pub fn ingredient_matches(recipe: &Recipe, want: &str, got: &str) -> bool {
    if want == got {
        return true;
    }
    let w = short_name(want);
    let g = short_name(got);
    let out = short_name(&recipe.output.name);
    let wood_specific_output = WOODS.iter()
        .any(|wood| out.starts_with(&format!("{wood}_")));
    match w {
        "oak_planks" if !wood_specific_output => is_any_planks(got),
        "oak_log" if !wood_specific_output => is_any_log(got),
        "oak_slab" if !wood_specific_output => is_any_wooden_slab(got),
        "cobblestone" => {
            matches!(g, "cobbled_deepslate" | "blackstone")
                && (out == "furnace"
                    || matches!(out, "stone_pickaxe" | "stone_axe"
                        | "stone_shovel" | "stone_hoe" | "stone_sword"))
        }
        "white_wool" => out == "painting" && g.ends_with("_wool"),
        "sand" => out == "tnt" && g == "red_sand",
        "coal" => out == "campfire" && g == "charcoal",
        _ => false,
    }
}
fn shapeless_matches(recipe: &Recipe, present: &[&Stack]) -> bool {
    let mut wants: Vec<&str> = Vec::new();
    for (name, count) in &recipe.inputs {
        for _ in 0..*count {
            wants.push(name.as_str());
        }
    }
    if wants.len() != present.len() {
        return false;
    }
    fn assign(recipe: &Recipe, wants: &[&str], present: &[&Stack],
              used: &mut [bool], idx: usize) -> bool {
        if idx == wants.len() {
            return true;
        }
        // Exact matches first so tag ingredients do not steal a cell
        // another exact ingredient needs.
        for exact_pass in [true, false] {
            for (i, got) in present.iter().enumerate() {
                if used[i] || (got.name == wants[idx]) != exact_pass {
                    continue;
                }
                if ingredient_matches(recipe, wants[idx], &got.name) {
                    used[i] = true;
                    if assign(recipe, wants, present, used, idx + 1) {
                        return true;
                    }
                    used[i] = false;
                }
            }
        }
        false
    }
    assign(recipe, &wants, present, &mut vec![false; present.len()], 0)
}

/// Match a crafting grid (4 cells = 2x2 inventory, 9 = 3x3 table).
/// Returns the recipe and output. Shaped patterns may sit anywhere in
/// the grid and may be mirrored horizontally (vanilla behaviour).
pub fn match_grid(grid: &[Option<Stack>]) -> Option<(&'static Recipe, Stack)> {
    let size = match grid.len() { 4 => 2, 9 => 3, _ => return None };
    let present: Vec<&Stack> = grid.iter().flatten().filter(|s| !s.is_empty()).collect();
    if present.is_empty() { return None; }
    for r in recipes() {
        match r.kind {
            RecipeKind::Shaped => {
                let (pw, ph, cells) = r.pattern.as_ref().unwrap();
                if *pw > size || *ph > size { continue; }
                if present.len() != cells.iter().flatten().count() { continue; }
                for mirror in [false, true] {
                    for oy in 0..=(size - ph) {
                        for ox in 0..=(size - pw) {
                            let ok = (0..*ph).all(|y| (0..*pw).all(|x| {
                                let px = if mirror { pw - 1 - x } else { x };
                                let want = &cells[y * pw + px];
                                let got = &grid[(oy + y) * size + (ox + x)];
                                match (want, got) {
                                    (None, None) => true,
                                    (None, Some(g)) => g.is_empty(),
                                    (Some(w), Some(g)) => ingredient_matches(r, w, &g.name) && g.count >= 1,
                                    (Some(_), None) => false,
                                }
                            }));
                            // cells outside pattern must be empty
                            let outside_empty = (0..size).all(|y| (0..size).all(|x| {
                                let inside = x >= ox && x < ox + pw && y >= oy && y < oy + ph;
                                inside || grid[y * size + x].as_ref().map_or(true, |g| g.is_empty())
                            }));
                            if ok && outside_empty {
                                return Some((r, r.output.clone()));
                            }
                        }
                    }
                }
            }
            RecipeKind::Shapeless => {
                if present.len() != r.inputs.iter().map(|(_, c)| *c as usize).sum::<usize>() {
                    continue;
                }
                if shapeless_matches(r, &present) {
                    return Some((r, r.output.clone()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Consume one craft from the grid; returns container remainders
/// (empty bucket/bottle) that vanilla leaves behind.
pub fn consume_grid(grid: &mut [Option<Stack>], recipe: &Recipe) -> Vec<Stack> {
    let mut remainders = Vec::new();
    let mut to_take: Vec<(String, i32)> = recipe.inputs.clone();
    for cell in grid.iter_mut() {
        if let Some(g) = cell {
            // Exact ingredient first, then any tag equivalent.
            let take_idx = to_take.iter().position(|(n, c)| {
                *c > 0 && *n == g.name
            }).or_else(|| to_take.iter().position(|(n, c)| {
                *c > 0 && ingredient_matches(recipe, n, &g.name)
            }));
            if let Some(idx) = take_idx {
                {
                    to_take[idx].1 -= 1;
                    if g.name.ends_with("milk_bucket") || g.name.ends_with("water_bucket")
                        || g.name.ends_with("lava_bucket") {
                        remainders.push(Stack::new("minecraft:bucket", 1));
                    } else if g.name.ends_with("honey_bottle") {
                        remainders.push(Stack::new("minecraft:glass_bottle", 1));
                    }
                    g.count -= 1;
                    if g.count <= 0 { *cell = None; }
                }
            }
        }
    }
    remainders
}

/// Crafting preview for shift-click / recipe book: how many times
/// the current grid can craft, and the total output. Times is
/// limited by the scarcest ingredient cell count (each occupied
/// cell supplies one per craft for shaped, inputs for shapeless).
pub fn crafting_preview(grid: &[Option<Stack>])
    -> Option<(&'static Recipe, Stack, i32)>
{
    let (recipe, output) = match_grid(grid)?;
    let mut times = i32::MAX;
    for (name, need) in &recipe.inputs {
        let have: i32 = grid.iter().flatten()
            .filter(|s| ingredient_matches(recipe, name, &s.name))
            .map(|s| s.count).sum();
        times = times.min(have / (*need).max(1));
    }
    // Shaped: each pattern cell holds its own stack, so the minimum
    // cell count caps crafts even when totals look sufficient.
    if recipe.kind == RecipeKind::Shaped {
        let min_cell = grid.iter().flatten().filter(|s| !s.is_empty())
            .map(|s| s.count).min().unwrap_or(0);
        times = times.min(min_cell);
    }
    if times <= 0 { return None; }
    let total = Stack { count: output.count * times, ..output };
    Some((recipe, total, times))
}

/// Furnace-family lookup by station kind.
pub fn cook_result(kind: RecipeKind, input: &str) -> Option<&'static Recipe> {
    let input = s(input);
    recipes().iter().find(|r| r.kind == kind
        && r.inputs.len() == 1 && r.inputs[0].0 == input)
}
pub fn stonecut_results(input: &str) -> Vec<&'static Recipe> {
    let input = s(input);
    recipes().iter().filter(|r| r.kind == RecipeKind::Stonecutting
        && r.inputs[0].0 == input).collect()
}
pub fn smithing_result(template: &str, base: &str, addition: &str) -> Option<&'static Recipe> {
    let (t, ba, a) = (s(template), s(base), s(addition));
    recipes().iter().find(|r| r.kind == RecipeKind::Smithing
        && r.inputs[0].0 == t && r.inputs[1].0 == ba && r.inputs[2].0 == a)
}
// ---------------------------------------------------------------------------
// Recipe-book craft handling data (0.7.0): pure planning for the
// craft_recipe (12) / craft_recipe_auto (13) stack actions. The
// server resolves the recipe network id (packets::recipe_by_network_id),
// gathers the player's available counts, and applies the plan:
// manual click -> place `grid_cells` into the crafting grid;
// auto (shift-click) -> consume `consume`, deliver `output`.
// ---------------------------------------------------------------------------

pub fn recipe_by_id(id: &str) -> Option<&'static Recipe> {
    let id = s(id);
    recipes().iter().find(|r| r.id == id)
}
/// Grid recipes are the shaped/shapeless ones the recipe book
/// crafts in the 2x2 / 3x3 grid (stonecutting/smithing have their
/// own stations and selection flow).
pub fn is_grid_recipe(recipe: &Recipe) -> bool {
    matches!(recipe.kind, RecipeKind::Shaped | RecipeKind::Shapeless)
}
/// Smallest grid (2 or 3) the recipe fits in; None if not a grid
/// recipe or larger than 3x3.
pub fn grid_size_needed(recipe: &Recipe) -> Option<usize> {
    match recipe.kind {
        RecipeKind::Shaped => {
            let (w, h, _) = recipe.pattern.as_ref()?;
            let need = (*w).max(*h);
            if need <= 2 { Some(2) } else if need <= 3 { Some(3) }
            else { None }
        }
        RecipeKind::Shapeless => {
            let cells: i32 = recipe.inputs.iter().map(|(_, c)| *c).sum();
            if cells <= 4 { Some(2) }
            else if cells <= 9 { Some(3) }
            else { None }
        }
        _ => None,
    }
}
/// Total counts per item name from a stack slice (inventory+grid).
pub fn available_counts(stacks: &[Option<Stack>])
    -> Vec<(String, i32)>
{
    let mut out: Vec<(String, i32)> = Vec::new();
    for stack in stacks.iter().flatten().filter(|s| !s.is_empty()) {
        match out.iter_mut().find(|(n, _)| *n == stack.name) {
            Some(entry) => entry.1 += stack.count,
            None => out.push((stack.name.clone(), stack.count)),
        }
    }
    out
}
fn count_of(available: &[(String, i32)], name: &str) -> i32 {
    available.iter().find(|(n, _)| n == name)
        .map(|(_, c)| *c).unwrap_or(0)
}
/// How many times the recipe can craft from `available` counts.
pub fn max_crafts(recipe: &Recipe, available: &[(String, i32)]) -> i32 {
    let mut times = i32::MAX;
    for (name, need) in &recipe.inputs {
        if *need <= 0 { continue; }
        let have: i32 = available.iter()
            .filter(|(n, _)| ingredient_matches(recipe, name, n))
            .map(|(_, c)| *c).sum();
        times = times.min(have / need);
    }
    if times == i32::MAX { 0 } else { times.max(0) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CraftPlan {
    pub crafts: i32,
    /// Total ingredients to consume (name, count).
    pub consume: Vec<(String, i32)>,
    /// Total output stack.
    pub output: Stack,
    /// Grid placement for a manual recipe-book click: row-major
    /// grid_size*grid_size cells, one ingredient per occupied cell
    /// (shaped pattern at top-left; shapeless expanded row-major).
    pub grid_cells: Vec<Option<String>>,
    /// Container remainders left per craft (bucket/bottle), total.
    pub remainders: Vec<Stack>,
}

/// Plan a recipe-book craft. `grid_size` is 2 (inventory) or 3
/// (table/crafter); `requested` is the client's number-of-crafts
/// (0/1 for a plain click); `auto` is shift-click (craft as many
/// as possible, capped so the output fits one 64 stack).
/// None = recipe does not fit the grid / not enough ingredients.
pub fn plan_recipe_book_craft(recipe: &Recipe, grid_size: usize,
                              available: &[(String, i32)],
                              requested: i32, auto: bool)
    -> Option<CraftPlan>
{
    if !is_grid_recipe(recipe)
        || grid_size_needed(recipe)? > grid_size {
        return None;
    }
    let possible = max_crafts(recipe, available);
    if possible <= 0 {
        return None;
    }
    let crafts = if auto {
        let by_output = (64 / recipe.output.count.max(1)).max(1);
        possible.min(by_output)
    } else {
        requested.max(1).min(possible)
    };
    let output = Stack {
        count: recipe.output.count * crafts,
        ..recipe.output.clone()
    };
    // Desired grid cells (position, representative ingredient).
    let mut desired: Vec<(usize, String)> = Vec::new();
    match recipe.kind {
        RecipeKind::Shaped => {
            let (w, h, cells) = recipe.pattern.as_ref().unwrap();
            for y in 0..*h {
                for x in 0..*w {
                    if let Some(name) = &cells[y * w + x] {
                        desired.push((y * grid_size + x, name.clone()));
                    }
                }
            }
        }
        _ => {
            let mut idx = 0;
            for (name, count) in &recipe.inputs {
                for _ in 0..*count {
                    desired.push((idx, name.clone()));
                    idx += 1;
                }
            }
        }
    }
    let mut remaining: Vec<(String, i32)> = available.to_vec();
    let mut consume: Vec<(String, i32)> = Vec::new();
    let mut add_consume = |consume: &mut Vec<(String, i32)>,
                           name: &str, count: i32| {
        if let Some(e) = consume.iter_mut().find(|(n, _)| n == name) {
            e.1 += count;
        } else {
            consume.push((name.to_string(), count));
        }
    };
    let mut grid_cells: Vec<Option<String>> =
        vec![None; grid_size * grid_size];
    if auto {
        // Consume totals, allocating actual tag-equivalent items.
        for (want, need) in &recipe.inputs {
            let mut left = need * crafts;
            // Exact item first, then equivalents.
            for exact_pass in [true, false] {
                for entry in remaining.iter_mut() {
                    if left <= 0 { break; }
                    if (entry.0 == *want) != exact_pass
                        || !ingredient_matches(recipe, want, &entry.0) {
                        continue;
                    }
                    let take = entry.1.min(left);
                    if take > 0 {
                        entry.1 -= take;
                        left -= take;
                        add_consume(&mut consume, &entry.0.clone(), take);
                    }
                }
            }
            if left > 0 {
                return None;
            }
        }
        for (pos, want) in &desired {
            grid_cells[*pos] = Some(want.clone());
        }
    } else {
        // Manual click: each grid cell gets `crafts` of one actual
        // ingredient (mixed woods stay mixed, cell by cell).
        for (pos, want) in &desired {
            let candidate = remaining.iter().enumerate()
                .filter(|(_, (name, count))| {
                    *count >= crafts
                        && ingredient_matches(recipe, want, name)
                })
                .max_by_key(|(_, (name, count))| {
                    (name == want, *count)
                })
                .map(|(i, _)| i)?;
            let name = remaining[candidate].0.clone();
            remaining[candidate].1 -= crafts;
            add_consume(&mut consume, &name, crafts);
            grid_cells[*pos] = Some(name);
        }
    }
    let mut remainders = Vec::new();
    for (name, count) in &consume {
        let remainder = if name.ends_with("milk_bucket")
            || name.ends_with("water_bucket")
            || name.ends_with("lava_bucket") {
            Some("minecraft:bucket")
        } else if name.ends_with("honey_bottle") {
            Some("minecraft:glass_bottle")
        } else {
            None
        };
        if let Some(r) = remainder {
            remainders.push(Stack::new(r, *count));
        }
    }
    Some(CraftPlan { crafts, consume, output, grid_cells, remainders })
}

/// Stonecutter selection by index into `stonecut_results(input)`
/// (client recipe selection; index from the recipe network id
/// order — see packets::recipe_by_network_id).
pub fn stonecut_recipe(input: &str, index: usize)
    -> Option<&'static Recipe>
{
    stonecut_results(input).into_iter().nth(index)
}

// ---------------------------------------------------------------------------
// Smithing armor trims (data only): template + armor + material.
// The server applies the trim as item side-NBT; output item is the
// base armor unchanged in name/count.
// ---------------------------------------------------------------------------

pub const TRIM_MATERIALS: &[(&str, &str)] = &[
    ("minecraft:quartz", "quartz"),
    ("minecraft:iron_ingot", "iron"),
    ("minecraft:netherite_ingot", "netherite"),
    ("minecraft:redstone", "redstone"),
    ("minecraft:copper_ingot", "copper"),
    ("minecraft:gold_ingot", "gold"),
    ("minecraft:emerald", "emerald"),
    ("minecraft:diamond", "diamond"),
    ("minecraft:lapis_lazuli", "lapis"),
    ("minecraft:amethyst_shard", "amethyst"),
    ("minecraft:resin_brick", "resin"),
];
#[derive(Clone, Debug, PartialEq)]
pub struct TrimPlan {
    /// Output item name (= base armor).
    pub output: String,
    /// Trim pattern id, e.g. "sentry".
    pub pattern: String,
    /// Trim material id, e.g. "gold".
    pub material: String,
}
pub fn trim_pattern_of(template: &str) -> Option<String> {
    let short = template.rsplit(':').next().unwrap_or(template);
    short.strip_suffix("_armor_trim_smithing_template")
        .map(|p| p.to_string())
}
pub fn is_trimmable_armor(item: &str) -> bool {
    let n = item.rsplit(':').next().unwrap_or(item);
    ["_helmet", "_chestplate", "_leggings", "_boots"]
        .iter().any(|s| n.ends_with(s))
        || n == "turtle_helmet"
}
pub fn trim_plan(template: &str, base: &str, addition: &str)
    -> Option<TrimPlan>
{
    let pattern = trim_pattern_of(template)?;
    if !is_trimmable_armor(base) {
        return None;
    }
    let material = TRIM_MATERIALS.iter()
        .find(|(item, _)| *item == s(addition))
        .map(|(_, id)| id.to_string())?;
    Some(TrimPlan {
        output: s(base), pattern, material })
}

// ---------------------------------------------------------------------------
// Special (non-grid-table) recipe data: banner patterns, map
// clone/zoom/lock, book copying, firework composition. Pure
// planners; the server applies side-NBT (patterns, map data).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct BannerPatternPlan {
    /// Pattern id applied (e.g. "creeper", "border", "stripe_top").
    pub pattern: String,
    /// Dye colour id 0..=15 (Bedrock dye order).
    pub color: u32,
}
/// Dye item -> Bedrock colour id (white 0 .. black 15).
pub fn dye_color_id(item: &str) -> Option<u32> {
    let n = item.rsplit(':').next().unwrap_or(item);
    Some(match n {
        "white_dye" | "bone_meal" => 0,
        "orange_dye" => 1,
        "magenta_dye" => 2,
        "light_blue_dye" => 3,
        "yellow_dye" => 4,
        "lime_dye" => 5,
        "pink_dye" => 6,
        "gray_dye" => 7,
        "light_gray_dye" => 8,
        "cyan_dye" => 9,
        "purple_dye" => 10,
        "blue_dye" | "lapis_lazuli" => 11,
        "brown_dye" | "cocoa_beans" => 12,
        "green_dye" => 13,
        "red_dye" => 14,
        "black_dye" | "ink_sac" => 15,
        _ => return None,
    })
}
/// Banner + dye (+ optional pattern item) in a grid/loom. Pattern
/// items: creeper/skull/flower/mojang/globe/piglin banner_pattern;
/// without one the pattern comes from the loom selection or the
/// grid shape (server supplies `shape_pattern`).
pub fn banner_pattern_plan(banner: &str, dye: &str,
                           pattern_item: Option<&str>,
                           shape_pattern: Option<&str>,
                           current_patterns: usize)
    -> Option<BannerPatternPlan>
{
    let short = |n: &str| n.rsplit(':').next().unwrap_or(n).to_string();
    if !(short(banner) == "banner" || short(banner).ends_with("_banner")) {
        return None;
    }
    if current_patterns >= 6 {
        return None; // vanilla pattern cap
    }
    let color = dye_color_id(dye)?;
    let pattern = match pattern_item {
        Some(item) => short(item)
            .strip_suffix("_banner_pattern")?.to_string(),
        None => shape_pattern?.to_string(),
    };
    Some(BannerPatternPlan { pattern, color })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapPlan {
    /// Filled map + empty map -> clone (same map id/scale).
    Clone,
    /// Filled map + paper (cartography) -> zoom out one level.
    Zoom { new_scale: u8 },
    /// Filled map + glass pane (cartography) -> lock.
    Lock,
}
pub fn map_plan(map: &str, addition: &str, scale: u8, locked: bool)
    -> Option<MapPlan>
{
    fn short<'a>(n: &'a str) -> &'a str {
        n.rsplit(':').next().unwrap_or(n)
    }
    if !matches!(short(map), "map" | "filled_map") {
        return None;
    }
    match short(addition) {
        "empty_map" => Some(MapPlan::Clone),
        "paper" if !locked && scale < 4 =>
            Some(MapPlan::Zoom { new_scale: scale + 1 }),
        "glass_pane" if !locked => Some(MapPlan::Lock),
        _ => None,
    }
}
/// Written book + writable books -> copies (generation +1, max
/// generation 2 copyable in vanilla: original/copy copyable,
/// copy-of-copy not).
pub fn book_copy_plan(book: &str, writable_count: i32,
                      generation: u32) -> Option<i32> {
    let short = book.rsplit(':').next().unwrap_or(book);
    if short != "written_book" || writable_count <= 0
        || generation >= 2 {
        return None;
    }
    Some(writable_count.min(64))
}
/// Firework rocket: paper + 1-3 gunpowder (+ stars). Flight
/// duration = gunpowder count.
pub fn firework_flight_duration(paper: i32, gunpowder: i32)
    -> Option<u8>
{
    if paper >= 1 && (1..=3).contains(&gunpowder) {
        Some(gunpowder as u8)
    } else {
        None
    }
}

/// Tool/armor repair by combining two damaged items of the same
/// type in the grid (vanilla: remaining durabilities add, plus a
/// 5%-of-max bonus, capped at max; enchantments are lost in the
/// grid, unlike the anvil). Returns remaining durability.
pub fn repair_combine_remaining(max_durability: i32,
                                remaining_a: i32,
                                remaining_b: i32) -> Option<i32> {
    if max_durability <= 0
        || remaining_a < 0 || remaining_b < 0
        || remaining_a >= max_durability
        || remaining_b >= max_durability {
        return None;
    }
    let bonus = (max_durability as f64 * 0.05).floor() as i32;
    Some((remaining_a + remaining_b + bonus).min(max_durability))
}
/// Tipped arrows: 8 arrows around a lingering potion -> 8 tipped
/// arrows (potion effect/duration is side-NBT for the server).
pub fn tipped_arrow_plan(arrows: i32, lingering_potions: i32)
    -> Option<i32>
{
    if arrows >= 8 && lingering_potions >= 1 { Some(8) } else { None }
}
/// Firework star: gunpowder + dye(s) (+ optional shape/trail/
/// twinkle modifiers). Returns (dye count, has modifier).
pub fn firework_star_plan(gunpowder: i32, dyes: i32,
                          modifiers: i32) -> Option<(i32, bool)> {
    if gunpowder >= 1 && (1..=8).contains(&dyes) && modifiers <= 3 {
        Some((dyes, modifiers > 0))
    } else {
        None
    }
}
/// Suspicious stew flower -> (effect, duration ticks), Bedrock
/// 1.21.50 table (wave-2: corrected +20-tick drift, added
/// eyeblossom; mirrors items::suspicious_stew_effect).
pub fn suspicious_stew_effect(flower: &str)
    -> Option<(&'static str, i32)>
{
    Some(match short_name(flower) {
        "poppy" => ("night_vision", 100),
        "blue_orchid" | "dandelion" => ("saturation", 6),
        "allium" => ("fire_resistance", 60),
        "azure_bluet" | "open_eyeblossom" => ("blindness", 140),
        "closed_eyeblossom" => ("nausea", 140),
        "red_tulip" | "orange_tulip" | "white_tulip"
        | "pink_tulip" => ("weakness", 140),
        "oxeye_daisy" => ("regeneration", 140),
        "cornflower" => ("jump_boost", 100),
        "lily_of_the_valley" => ("poison", 220),
        "wither_rose" => ("wither", 140),
        "torchflower" => ("night_vision", 100),
        _ => return None,
    })
}
/// Empty map, Bedrock split (wiki W43; wave-2 fix — this was the
/// Java form): 9 paper = map without player marker (Some(false)),
/// 8 paper + compass = locator map (Some(true)).
pub fn empty_map_plan(paper: i32, compasses: i32) -> Option<bool> {
    if paper >= 8 && compasses >= 1 {
        Some(true) // locator map
    } else if paper >= 9 {
        Some(false) // plain map, no marker
    } else {
        None
    }
}
/// Waxing copper with honeycomb (any unwaxed copper variant,
/// including bulbs/grates/doors/trapdoors/cut/chiseled forms).
pub fn waxed_copper_variant(item: &str) -> Option<String> {
    let n = short_name(item);
    if n.contains("copper") && !n.starts_with("waxed_")
        && !n.contains("_ore") && !n.starts_with("raw_")
        && n != "copper_ingot" {
        Some(format!("minecraft:waxed_{n}"))
    } else {
        None
    }
}
/// Leather dyeing: leather armor/horse armor + 1..8 dyes. The
/// server blends dye colours into the item colour side-NBT.
pub fn leather_dye_plan(item: &str, dyes: i32) -> Option<i32> {
    let n = short_name(item);
    if (n.starts_with("leather_") || n == "leather_horse_armor")
        && (1..=8).contains(&dyes) {
        Some(dyes)
    } else {
        None
    }
}

/// Fuel burn time in ticks (vanilla). 0 = not fuel.
/// Furnace fuel burn ticks (Bedrock 1.21.50 vanilla table; Horizon
/// horizon-items cooking-fuel shape, values harmonised: wool/banner
/// are NOT fuel, wooden slabs 150, doors/signs 200, boats 1200).
pub fn fuel_ticks(item: &str) -> u32 {
    let n = item.rsplit(':').next().unwrap_or(item);
    let wood = |s: &str| WOODS.iter().any(|w| s.starts_with(w));
    match n {
        "lava_bucket" => 20_000,
        "coal_block" => 16_000,
        "dried_kelp_block" => 4_001,
        "blaze_rod" => 2_400,
        "coal" | "charcoal" => 1_600,
        "scaffolding" => 400,
        "bamboo_block" | "stripped_bamboo_block" | "bamboo_mosaic" => 300,
        "bamboo" => 50,
        "stick" | "bowl" => 100,
        "ladder" | "bow" | "fishing_rod" | "crossbow" | "composter"
        | "beehive" | "bee_nest" | "loom" | "cartography_table"
        | "fletching_table" | "smithing_table" | "chiseled_bookshelf"
        | "bamboo_mosaic_stairs" => 300,
        "wooden_sword" | "wooden_pickaxe" | "wooden_axe"
        | "wooden_shovel" | "wooden_hoe" => 200,
        _ if n.ends_with("_carpet") => 67,
        _ if n.ends_with("_boat") || n.ends_with("_raft") => 1_200,
        _ if n.ends_with("_hanging_sign") => 800,
        _ if n.ends_with("_slab") && wood(n) => 150,
        _ if n == "bamboo_mosaic_slab" => 150,
        _ if n.ends_with("_door") && !n.contains("iron")
            && !n.contains("copper") => 200,
        _ if n.ends_with("_sign") && wood(n) => 200,
        _ if n.ends_with("_log") || n.ends_with("_wood")
            || n.ends_with("_stem") || n.ends_with("_hyphae")
            || n.ends_with("_planks")
            || n.ends_with("_stairs") && wood(n)
            || n.ends_with("_fence") && wood(n)
            || n.ends_with("_fence_gate") && wood(n)
            || n.ends_with("_trapdoor") && !n.contains("iron")
                && !n.contains("copper")
            || n.ends_with("_button") && wood(n)
            || n.ends_with("_pressure_plate") && wood(n)
            || matches!(n, "crafting_table" | "bookshelf" | "chest"
                | "trapped_chest" | "barrel" | "lectern" | "jukebox"
                | "note_block" | "daylight_detector") => 300,
        _ if n.ends_with("_sapling") || n == "azalea"
            || n == "flowering_azalea" || n.ends_with("_leaves") => 100,
        _ => 0,
    }
}

/// XP per smelted item (vanilla; furnace/blast/smoker/campfire share
/// the recipe XP, campfire grants none in Bedrock survival UI terms
/// but the recipe value is kept for the integrator).
pub fn cook_xp(output: &str) -> f32 {
    let n = output.rsplit(':').next().unwrap_or(output);
    match n {
        "iron_ingot" | "copper_ingot" => 0.7,
        "gold_ingot" => 1.0,
        "netherite_scrap" => 2.0,
        "diamond" | "emerald" => 1.0,
        "redstone" => 0.7,
        "lapis_lazuli" | "quartz" => 0.2,
        "coal" => 0.1,
        "iron_nugget" | "gold_nugget" => 0.1,
        "cooked_beef" | "cooked_porkchop" | "cooked_chicken"
        | "cooked_mutton" | "cooked_rabbit" | "cooked_cod"
        | "cooked_salmon" | "baked_potato" | "dried_kelp" => 0.35,
        "glass" | "stone" | "smooth_stone" | "terracotta"
        | "brick" | "nether_brick" | "charcoal" | "green_dye" => 0.1,
        "sponge" => 0.15,
        _ if n.ends_with("_ingot") => 0.7,
        _ => 0.0,
    }
}

/// Remaining fuel ticks -> items that can still smelt (200t each,
/// blast/smoker 100t): integrator helper for furnace UI math.
pub fn fuel_smelt_capacity(fuel_ticks_left: u32, cook_ticks: u32) -> u32 {
    if cook_ticks == 0 { 0 } else { fuel_ticks_left / cook_ticks }
}

#[cfg(test)]
mod tests_071_fuel {
    use super::*;
    #[test]
    fn fuel_table_vanilla() {
        assert_eq!(fuel_ticks("minecraft:oak_slab"), 150);
        assert_eq!(fuel_ticks("minecraft:oak_door"), 200);
        assert_eq!(fuel_ticks("minecraft:oak_sign"), 200);
        assert_eq!(fuel_ticks("minecraft:oak_hanging_sign"), 800);
        assert_eq!(fuel_ticks("minecraft:oak_boat"), 1_200);
        assert_eq!(fuel_ticks("minecraft:white_wool"), 0);
        assert_eq!(fuel_ticks("minecraft:white_banner"), 0);
        assert_eq!(fuel_ticks("minecraft:stone_slab"), 0);
        assert_eq!(fuel_ticks("minecraft:iron_door"), 0);
        assert_eq!(fuel_ticks("minecraft:composter"), 300);
        assert_eq!(fuel_ticks("minecraft:crossbow"), 300);
        assert_eq!(fuel_ticks("minecraft:red_carpet"), 67);
        assert_eq!(cook_xp("minecraft:iron_ingot"), 0.7);
        assert_eq!(fuel_smelt_capacity(1600, 200), 8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        items.iter().map(|i| i.map(|n| Stack::new(&s(n), 1))).collect()
    }
    #[test]
    fn registry_size_and_kinds() {
        let all = recipes();
        assert!(all.len() > 900, "only {} recipes", all.len());
        for k in [RecipeKind::Shaped, RecipeKind::Shapeless, RecipeKind::Smelting,
                  RecipeKind::Blasting, RecipeKind::Smoking, RecipeKind::Campfire,
                  RecipeKind::Stonecutting, RecipeKind::Smithing] {
            assert!(!recipes_of(k).is_empty(), "no {k:?}");
        }
        // unique ids per kind+output+inputs (ids may repeat across wood variants by design)
        let mut seen = std::collections::HashSet::new();
        for r in all {
            assert!(r.output.count > 0 && !r.inputs.is_empty(), "{}", r.id);
            seen.insert(format!("{:?}|{}|{:?}", r.kind, r.output.name, r.inputs));
        }
        assert!(seen.len() > 800);
    }
    #[test]
    fn planks_sticks_table_pickaxe() {
        let g = grid9(&[Some("oak_log"), None, None, None, None, None, None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count), ("minecraft:oak_planks", 4));
        let g = vec![Some(Stack::new("minecraft:oak_planks", 1)), None,
                     Some(Stack::new("minecraft:oak_planks", 1)), None];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count), ("minecraft:stick", 4));
        let g = grid9(&[Some("diamond"), Some("diamond"), Some("diamond"),
                        None, Some("stick"), None, None, Some("stick"), None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:diamond_pickaxe");
    }
    #[test]
    fn shaped_offset_and_mirror() {
        // axe mirrored, offset to the right column pair
        let g = grid9(&[None, Some("iron_ingot"), Some("iron_ingot"),
                        None, Some("stick"), Some("iron_ingot"),
                        None, Some("stick"), None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:iron_axe");
    }
    #[test]
    fn shapeless_and_consume_remainder() {
        let mut g: Vec<Option<Stack>> = (0..9).map(|i| match i {
            0 | 1 | 2 => Some(Stack::new("minecraft:milk_bucket", 1)),
            3 | 5 => Some(Stack::new("minecraft:sugar", 1)),
            4 => Some(Stack::new("minecraft:egg", 1)),
            _ => Some(Stack::new("minecraft:wheat", 1)),
        }).collect();
        let (r, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:cake");
        let rem = consume_grid(&mut g, r);
        assert_eq!(rem.len(), 3);
        assert!(g.iter().all(|c| c.is_none()));
    }
    #[test]
    fn no_match_cases() {
        assert!(match_grid(&grid9(&[None; 9])).is_none());
        let g = grid9(&[Some("diamond"), Some("dirt"), None, None, None, None, None, None, None]);
        assert!(match_grid(&g).is_none());
    }
    #[test]
    fn cooking_stonecut_smithing_fuel() {
        let r = cook_result(RecipeKind::Smelting, "raw_iron").unwrap();
        assert_eq!(r.output.name, "minecraft:iron_ingot");
        assert_eq!(r.cook_ticks, 200);
        assert_eq!(cook_result(RecipeKind::Blasting, "raw_iron").unwrap().cook_ticks, 100);
        assert!(cook_result(RecipeKind::Smoking, "raw_iron").is_none());
        assert_eq!(cook_result(RecipeKind::Campfire, "beef").unwrap().output.name,
                   "minecraft:cooked_beef");
        assert!(!stonecut_results("stone").is_empty());
        let r = smithing_result("netherite_upgrade_smithing_template",
            "diamond_sword", "netherite_ingot").unwrap();
        assert_eq!(r.output.name, "minecraft:netherite_sword");
        assert_eq!(fuel_ticks("minecraft:coal"), 1600);
        assert_eq!(fuel_ticks("minecraft:lava_bucket"), 20_000);
        assert_eq!(fuel_ticks("minecraft:oak_planks"), 300);
        assert_eq!(fuel_ticks("minecraft:stone"), 0);
        // Worker-3 fuel additions.
        assert_eq!(fuel_ticks("minecraft:ladder"), 300);
        assert_eq!(fuel_ticks("minecraft:wooden_pickaxe"), 200);
        assert_eq!(fuel_ticks("minecraft:bowl"), 100);
        assert_eq!(fuel_ticks("minecraft:red_carpet"), 67);
    }
    #[test]
    fn crafting_preview_times() {
        // 3 logs in one cell -> 3 crafts -> 12 planks.
        let mut g = grid9(&[Some("oak_log"), None, None, None, None,
                            None, None, None, None]);
        g[0].as_mut().unwrap().count = 3;
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.name.as_str(), total.count, times),
                   ("minecraft:oak_planks", 12, 3));
        // Shaped pickaxe: scarcest cell (2 sticks in one cell,
        // diamonds x1 each) caps at 1.
        let mut g = grid9(&[Some("diamond"), Some("diamond"),
            Some("diamond"), None, Some("stick"), None,
            None, Some("stick"), None]);
        g[4].as_mut().unwrap().count = 5;
        let (_, _, times) = crafting_preview(&g).unwrap();
        assert_eq!(times, 1);
        assert!(crafting_preview(&grid9(&[None; 9])).is_none());
    }
    #[test]
    fn recipe_book_plan_manual_and_auto() {
        // Pickaxe needs the 3x3 grid; 2x2 refuses.
        let pick = recipes().iter().find(|r|
            r.output.name == "minecraft:diamond_pickaxe"
            && r.kind == RecipeKind::Shaped).unwrap();
        assert_eq!(grid_size_needed(pick), Some(3));
        let avail = vec![
            ("minecraft:diamond".to_string(), 7),
            ("minecraft:stick".to_string(), 5)];
        assert_eq!(max_crafts(pick, &avail), 2);
        assert!(plan_recipe_book_craft(pick, 2, &avail, 1, false)
            .is_none());
        let manual = plan_recipe_book_craft(pick, 3, &avail, 1, false)
            .unwrap();
        assert_eq!(manual.crafts, 1);
        assert_eq!(manual.output.count, 1);
        assert_eq!(manual.grid_cells.len(), 9);
        assert_eq!(manual.grid_cells[0].as_deref(),
            Some("minecraft:diamond"));
        assert_eq!(manual.grid_cells[4].as_deref(),
            Some("minecraft:stick"));
        // Auto crafts as many as ingredients allow (2), not 64.
        let auto = plan_recipe_book_craft(pick, 3, &avail, 1, true)
            .unwrap();
        assert_eq!(auto.crafts, 2);
        assert_eq!(auto.output.count, 2);
        assert!(auto.consume.contains(
            &("minecraft:diamond".to_string(), 6)));
        // Planks fit 2x2; auto capped by output stack (64).
        let planks = recipes().iter().find(|r|
            r.output.name == "minecraft:oak_planks"
            && r.inputs.len() == 1).unwrap();
        assert_eq!(grid_size_needed(planks), Some(2));
        let logs = vec![("minecraft:oak_log".to_string(), 64)];
        let auto = plan_recipe_book_craft(planks, 2, &logs, 1, true)
            .unwrap();
        assert_eq!(auto.output.count, 64);
        assert_eq!(auto.crafts, 16);
        // Not enough ingredients -> None.
        assert!(plan_recipe_book_craft(planks, 2, &[], 1, false)
            .is_none());
        // Cake remainders: 3 buckets back.
        let cake = recipes().iter().find(|r|
            r.output.name == "minecraft:cake").unwrap();
        let avail = available_counts(&[
            Some(Stack::new("minecraft:milk_bucket", 3)),
            Some(Stack::new("minecraft:sugar", 2)),
            Some(Stack::new("minecraft:egg", 1)),
            Some(Stack::new("minecraft:wheat", 3)),
        ]);
        let plan = plan_recipe_book_craft(cake, 3, &avail, 1, false)
            .unwrap();
        assert_eq!(plan.remainders,
            vec![Stack::new("minecraft:bucket", 3)]);
    }
    #[test]
    fn special_recipe_plans() {
        let plan = banner_pattern_plan("minecraft:banner",
            "minecraft:red_dye",
            Some("minecraft:creeper_banner_pattern"), None, 0).unwrap();
        assert_eq!(plan.pattern, "creeper");
        assert_eq!(plan.color, 14);
        assert!(banner_pattern_plan("minecraft:banner",
            "minecraft:red_dye", None, Some("border"), 6).is_none());
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:paper", 2, false),
            Some(MapPlan::Zoom { new_scale: 3 }));
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:paper", 4, false), None);
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:glass_pane", 0, false), Some(MapPlan::Lock));
        assert_eq!(book_copy_plan("minecraft:written_book", 3, 0),
            Some(3));
        assert_eq!(book_copy_plan("minecraft:written_book", 3, 2),
            None);
        assert_eq!(firework_flight_duration(1, 3), Some(3));
        assert_eq!(firework_flight_duration(1, 4), None);
    }

    #[test]
    fn systems_072_crafting() {
        // Barrel: mixed planks/slabs (vanilla tags), correct shape.
        let g = grid9(&[
            Some("spruce_planks"), Some("birch_slab"),
            Some("jungle_planks"), Some("acacia_planks"), None,
            Some("dark_oak_planks"), Some("mangrove_planks"),
            Some("cherry_slab"), Some("bamboo_planks")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:barrel");
        // Shield with mixed planks; stone pickaxe with deepslate/
        // blackstone; furnace from blackstone.
        let g = grid9(&[
            Some("spruce_planks"), Some("iron_ingot"),
            Some("birch_planks"), Some("jungle_planks"),
            Some("acacia_planks"), Some("dark_oak_planks"), None,
            Some("mangrove_planks"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:shield");
        let g = grid9(&[
            Some("cobbled_deepslate"), Some("blackstone"),
            Some("cobblestone"), None, Some("stick"), None, None,
            Some("stick"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:stone_pickaxe");
        let g = grid9(&[
            Some("blackstone"), Some("blackstone"),
            Some("blackstone"), Some("blackstone"), None,
            Some("blackstone"), Some("blackstone"),
            Some("blackstone"), Some("blackstone")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:furnace");
        // Non-craftable vanilla items have no grid recipe.
        assert!(!recipes().iter().any(|r|
            matches!(r.kind, RecipeKind::Shaped | RecipeKind::Shapeless)
            && matches!(r.output.name.as_str(),
                "minecraft:name_tag" | "minecraft:saddle")));
        // Firework rocket: paper + 2 gunpowder, no stick.
        let g = grid9(&[Some("paper"), Some("gunpowder"),
            Some("gunpowder"), None, None, None, None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:firework_rocket", 3));
        // Smelting/blasting additions + XP consistency.
        assert_eq!(cook_result(RecipeKind::Smelting, "diamond_ore")
            .unwrap().output.name, "minecraft:diamond");
        assert_eq!(cook_result(RecipeKind::Blasting, "iron_sword")
            .unwrap().output.name, "minecraft:iron_nugget");
        assert_eq!(cook_result(RecipeKind::Smelting, "stripped_oak_wood")
            .unwrap().output.name, "minecraft:charcoal");
        assert_eq!(cook_xp("minecraft:gold_ingot"), 1.0);
        // Stonecutting walls exist.
        assert!(stonecut_results("cobblestone").iter()
            .any(|r| r.output.name == "minecraft:cobblestone_wall"));
        // Trim duplication base varies (dune = sandstone).
        let dune = recipes().iter().find(|r|
            r.id == "minecraft:dune_armor_trim_smithing_template_copy")
            .unwrap();
        assert!(dune.inputs.iter()
            .any(|(n, _)| n == "minecraft:sandstone"));
        // Recipe-book plan allocates actual mixed-tag ingredients.
        let shield = recipes().iter().find(|r|
            r.output.name == "minecraft:shield").unwrap();
        let avail = vec![
            ("minecraft:spruce_planks".to_string(), 6),
            ("minecraft:iron_ingot".to_string(), 1)];
        let plan = plan_recipe_book_craft(shield, 3, &avail, 1, false)
            .unwrap();
        assert!(plan.consume.contains(
            &("minecraft:spruce_planks".to_string(), 6)));
        assert!(plan.grid_cells.iter().flatten()
            .any(|n| n == "minecraft:spruce_planks"));
        // Special planners.
        assert_eq!(repair_combine_remaining(100, 40, 40), Some(85));
        assert_eq!(tipped_arrow_plan(8, 1), Some(8));
        assert_eq!(suspicious_stew_effect("minecraft:poppy"),
            Some(("night_vision", 100)));
        assert_eq!(waxed_copper_variant("minecraft:copper_bulb")
            .as_deref(), Some("minecraft:waxed_copper_bulb"));
        assert_eq!(leather_dye_plan("minecraft:leather_helmet", 2),
            Some(2));
    }
    #[test]
    fn trim_and_stonecut_selection() {
        let plan = trim_plan(
            "minecraft:sentry_armor_trim_smithing_template",
            "minecraft:diamond_chestplate",
            "minecraft:gold_ingot").unwrap();
        assert_eq!(plan.pattern, "sentry");
        assert_eq!(plan.material, "gold");
        assert_eq!(plan.output, "minecraft:diamond_chestplate");
        assert!(trim_plan(
            "minecraft:netherite_upgrade_smithing_template",
            "minecraft:diamond_chestplate",
            "minecraft:gold_ingot").is_none());
        assert!(trim_plan(
            "minecraft:sentry_armor_trim_smithing_template",
            "minecraft:diamond_sword",
            "minecraft:gold_ingot").is_none());
        let first = stonecut_recipe("stone", 0).unwrap();
        assert_eq!(first.kind, RecipeKind::Stonecutting);
        assert!(stonecut_recipe("stone", 999).is_none());
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: recipe unlock tracking (wiki W92, checklist #195)
// and smithing-template duplication (W45). Pure logic; packet /
// gamerule wiring in PARALLEL_NOTES "072-wave2-A".
// ---------------------------------------------------------------------------

/// Per-player unlocked-recipe set. Vanilla Bedrock: picking up an
/// ingredient unlocks every recipe that uses it (toast +
/// recipe-book entry), gated by the `recipesunlock` gamerule;
/// `showrecipemessages` controls the toast. Crafting itself is
/// never blocked by lock state in Bedrock survival — unlock only
/// drives the book/toast. Knowledge book unlocks its stored set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeUnlocks {
    unlocked: std::collections::HashSet<String>,
}

impl RecipeUnlocks {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_unlocked(&self, recipe_id: &str) -> bool {
        self.unlocked.contains(recipe_id)
    }
    pub fn len(&self) -> usize {
        self.unlocked.len()
    }
    pub fn is_empty(&self) -> bool {
        self.unlocked.is_empty()
    }
    /// Unlock one recipe; true when newly unlocked (send toast +
    /// unlock packet then, if gamerules allow).
    pub fn unlock(&mut self, recipe_id: &str) -> bool {
        self.unlocked.insert(recipe_id.to_string())
    }
    /// Ingredient pickup: unlock every grid/station recipe using
    /// `item` as an ingredient. Returns newly unlocked ids in
    /// recipe-table order (toast order). Tag ingredients match via
    /// `ingredient_matches` representatives.
    pub fn unlock_for_ingredient(&mut self, item: &str) -> Vec<String> {
        let mut newly = Vec::new();
        for recipe in recipes() {
            if self.unlocked.contains(&recipe.id) {
                continue;
            }
            let uses = recipe.inputs.iter().any(|(want, _)| {
                ingredient_matches(recipe, want, item)
            });
            if uses && self.unlock(&recipe.id) {
                newly.push(recipe.id.clone());
            }
        }
        newly
    }
    /// Knowledge book / command grant of an explicit id list.
    pub fn unlock_many<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Vec<String> {
        let mut newly = Vec::new();
        for id in ids {
            if recipe_by_id(id).is_some() && self.unlock(id) {
                newly.push(id.to_string());
            }
        }
        newly
    }
    pub fn unlock_all(&mut self) -> usize {
        let mut n = 0;
        for recipe in recipes() {
            if self.unlock(&recipe.id) {
                n += 1;
            }
        }
        n
    }
    /// Recipe-book filter: unlocked AND currently craftable from
    /// `available` counts (the book's craftable toggle).
    pub fn craftable_unlocked(
        &self,
        available: &[(String, i32)],
    ) -> Vec<&'static Recipe> {
        recipes()
            .iter()
            .filter(|r| {
                self.is_unlocked(&r.id)
                    && is_grid_recipe(r)
                    && max_crafts(r, available) > 0
            })
            .collect()
    }
    /// Persistence: sorted ids, one per line.
    pub fn serialize(&self) -> String {
        let mut ids: Vec<&String> = self.unlocked.iter().collect();
        ids.sort();
        ids.into_iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::new();
        for line in text.lines() {
            let id = line.trim();
            if !id.is_empty() {
                out.unlocked.insert(id.to_string());
            }
        }
        out
    }
}

/// Smithing-template duplication (W45): template + 7 diamonds +
/// the template's base block -> 2 templates. Returns the required
/// base block for a template, if it is duplicable.
pub fn template_duplication_base(template: &str) -> Option<&'static str> {
    Some(match short_name(template) {
        "netherite_upgrade_smithing_template" => "minecraft:netherrack",
        "sentry_armor_trim_smithing_template" => {
            "minecraft:cobblestone"
        }
        "dune_armor_trim_smithing_template" => "minecraft:sandstone",
        "coast_armor_trim_smithing_template" => {
            "minecraft:cobblestone"
        }
        "wild_armor_trim_smithing_template" => {
            "minecraft:mossy_cobblestone"
        }
        "ward_armor_trim_smithing_template" => {
            "minecraft:cobbled_deepslate"
        }
        "eye_armor_trim_smithing_template" => "minecraft:end_stone",
        "vex_armor_trim_smithing_template" => {
            "minecraft:cobblestone"
        }
        "tide_armor_trim_smithing_template" => "minecraft:prismarine",
        "snout_armor_trim_smithing_template" => {
            "minecraft:blackstone"
        }
        "rib_armor_trim_smithing_template" => "minecraft:netherrack",
        "spire_armor_trim_smithing_template" => {
            "minecraft:purpur_block"
        }
        "wayfinder_armor_trim_smithing_template" => {
            "minecraft:terracotta"
        }
        "shaper_armor_trim_smithing_template" => {
            "minecraft:terracotta"
        }
        "silence_armor_trim_smithing_template" => {
            "minecraft:cobbled_deepslate"
        }
        "raiser_armor_trim_smithing_template" => {
            "minecraft:terracotta"
        }
        "host_armor_trim_smithing_template" => "minecraft:terracotta",
        "flow_armor_trim_smithing_template" => "minecraft:breeze_rod",
        "bolt_armor_trim_smithing_template" => {
            "minecraft:copper_block"
        }
        _ => return None,
    })
}

pub const TEMPLATE_DUPLICATION_DIAMONDS: i32 = 7;

#[cfg(test)]
mod tests_072_wave2_crafting {
    use super::*;

    #[test]
    fn recipe_unlock_flow() {
        let mut u = RecipeUnlocks::new();
        assert!(u.is_empty());
        // Picking up oak planks unlocks plank-using recipes once.
        let first = u.unlock_for_ingredient("minecraft:oak_planks");
        assert!(!first.is_empty());
        assert!(u.unlock_for_ingredient("minecraft:oak_planks")
            .is_empty());
        // Any-planks tag: spruce planks unlock the same family set
        // (already unlocked here, so nothing new for shared ids).
        let spruce = u.unlock_for_ingredient("minecraft:spruce_planks");
        assert!(spruce.iter().all(|id| u.is_unlocked(id)));
        // Knowledge-book grant ignores unknown ids.
        let some_id = recipes()[0].id.clone();
        let mut u2 = RecipeUnlocks::new();
        let granted = u2.unlock_many(
            [some_id.as_str(), "minecraft:no_such_recipe"].into_iter(),
        );
        assert_eq!(granted, vec![some_id]);
        // Serialize round-trip.
        let back = RecipeUnlocks::deserialize(&u.serialize());
        assert_eq!(back.len(), u.len());
        // Craftable filter needs both unlock and ingredients.
        let avail = vec![("minecraft:oak_planks".to_string(), 64)];
        let craftable = u.craftable_unlocked(&avail);
        assert!(!craftable.is_empty());
        assert!(craftable
            .iter()
            .all(|r| u.is_unlocked(&r.id) && is_grid_recipe(r)));
    }

    #[test]
    fn map_split_and_template_duplication() {
        assert_eq!(empty_map_plan(9, 0), Some(false));
        assert_eq!(empty_map_plan(8, 1), Some(true));
        assert_eq!(empty_map_plan(8, 0), None);
        assert_eq!(
            template_duplication_base(
                "minecraft:netherite_upgrade_smithing_template"
            ),
            Some("minecraft:netherrack")
        );
        assert_eq!(
            template_duplication_base(
                "minecraft:flow_armor_trim_smithing_template"
            ),
            Some("minecraft:breeze_rod")
        );
        assert_eq!(template_duplication_base("minecraft:stick"), None);
        assert_eq!(TEMPLATE_DUPLICATION_DIAMONDS, 7);
        assert_eq!(
            suspicious_stew_effect("minecraft:open_eyeblossom"),
            Some(("blindness", 140))
        );
    }
}
