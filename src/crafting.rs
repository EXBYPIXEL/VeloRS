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
    b.shaped("barrel", &["P P", "P P", "PPP"], &[('P', "oak_planks")], "barrel", 1);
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
        ("grindstone", &["S S", "PPP"], &[('S', "stick"), ('P', "oak_planks")], "grindstone", 1),
        ("stonecutter", &[" I ", "SSS"], &[('I', "iron_ingot"), ('S', "stone")], "stonecutter", 1),
        ("smithing_table", &["II", "PP", "PP"], &[('I', "iron_ingot"), ('P', "oak_planks")], "smithing_table", 1),
        ("cartography_table", &["PP", "PP", "PP"], &[('P', "paper")], "cartography_table", 1),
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
        ("armor_stand", &["SSS", " S ", "S S"], &[('S', "stick")], "armor_stand", 1),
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
        ("name_tag", &[" P", "P "], &[('P', "paper")], "name_tag", 1),
        ("saddle", &["LLL", "L L"], &[('L', "leather")], "saddle", 1),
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
        ("firework_rocket", &["P", "G", "S"], &[('P', "paper"), ('G', "gunpowder"), ('S', "stick")], "firework_rocket", 3),
    ];
    for (id, rows, key, out, count) in shaped_core {
        b.shaped(id, rows, key, out, *count);
    }

    // ---- shapeless core --------------------------------------------------
    let shapeless_core: &[(&str, &[(&str, i32)], &str, i32)] = &[
        ("paper", &[("sugar_cane", 3)], "paper", 3),
        ("book", &[("paper", 3), ("leather", 1)], "book", 1),
        ("sugar", &[("sugar_cane", 1)], "sugar", 1),
        ("bone_meal", &[("bone", 1)], "bone_meal", 3),
        ("blaze_powder", &[("blaze_rod", 1)], "blaze_powder", 2),
        ("ender_pearl_from", &[("ender_pearl", 1)], "ender_pearl", 1),
        ("flint_from_gravel", &[("gravel", 1)], "flint", 1),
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
        ("warped_wart_block", &[("warped_roots", 9)], "warped_wart_block", 1),
        ("shroomlight", &[("glowstone_dust", 1)], "shroomlight", 1),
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
        ("tinted_glass_from", &[("glass", 1), ("amethyst_shard", 4)], "tinted_glass", 2),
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
        ("soul_soil_from", &[("soul_sand", 1)], "soul_soil", 1),
        ("nether_bricks_from", &[("nether_brick_item", 4)], "nether_bricks", 1),
        ("red_nether_bricks", &[("nether_brick_item", 2), ("nether_wart", 2)], "red_nether_bricks", 1),
        ("end_stone_bricks", &[("end_stone", 4)], "end_stone_bricks", 4),
        ("purpur_block", &[("popped_chorus_fruit", 4)], "purpur_block", 4),
        ("sandstone", &[("sand", 4)], "sandstone", 1),
        ("red_sandstone", &[("red_sand", 4)], "red_sandstone", 1),
        ("smooth_sandstone_from", &[("sandstone", 1)], "smooth_sandstone", 1),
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
        ("smooth_quartz_from", &[("quartz_block", 1)], "smooth_quartz", 1),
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
        ("ochre_froglight", &[("pearlescent_froglight", 1)], "ochre_froglight", 1),
        ("verdant_froglight", &[("ochre_froglight", 1)], "verdant_froglight", 1),
        ("pearlescent_froglight", &[("verdant_froglight", 1)], "pearlescent_froglight", 1),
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
        if i.contains("ore") || i.starts_with("raw_") || *i == "ancient_debris" {
            b.cook(RecipeKind::Blasting, i, o, *xp, 100);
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
        b.shaped(&format!("{t}_armor_trim_smithing_template_copy"),
            &["DTD", "DBD", "DDD"],
            &[('D', "diamond"), ('T', &format!("{t}_armor_trim_smithing_template")),
              ('B', "cobblestone")],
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
                                    (Some(w), Some(g)) => &g.name == w && g.count >= 1,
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
                let mut need: HashMap<&str, i32> = HashMap::new();
                for (n, c) in &r.inputs { *need.entry(n.as_str()).or_insert(0) += c; }
                let mut ok = true;
                for g in &present {
                    match need.get_mut(g.name.as_str()) {
                        Some(n) if *n > 0 => *n -= 1,
                        _ => { ok = false; break; }
                    }
                }
                if ok && need.values().all(|n| *n == 0) {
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
    let mut to_take: HashMap<&str, i32> = HashMap::new();
    for (n, c) in &recipe.inputs { *to_take.entry(n.as_str()).or_insert(0) += c; }
    for cell in grid.iter_mut() {
        if let Some(g) = cell {
            if let Some(n) = to_take.get_mut(g.name.as_str()) {
                if *n > 0 {
                    *n -= 1;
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
            .filter(|s| &s.name == name).map(|s| s.count).sum();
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
/// Fuel burn time in ticks (vanilla). 0 = not fuel.
pub fn fuel_ticks(item: &str) -> u32 {
    let n = item.rsplit(':').next().unwrap_or(item);
    match n {
        "lava_bucket" => 20_000,
        "coal_block" => 16_000,
        "dried_kelp_block" => 4_001,
        "blaze_rod" => 2_400,
        "coal" | "charcoal" => 1_600,
        "bamboo_block" | "stripped_bamboo_block" => 300,
        "scaffolding" => 400,
        "bamboo" => 50,
        "stick" | "bowl" => 100,
        // Worker-3 vanilla fuel additions (were 0 = not fuel).
        "ladder" | "bow" | "fishing_rod" => 300,
        "wooden_sword" | "wooden_pickaxe" | "wooden_axe"
        | "wooden_shovel" | "wooden_hoe" => 200,
        _ if n.ends_with("_carpet") => 67,
        _ if n.ends_with("_log") || n.ends_with("_wood") || n.ends_with("_stem")
            || n.ends_with("_hyphae") || n.ends_with("_planks")
            || n.ends_with("_slab") && !n.contains("stone") && !n.contains("brick")
            || n.ends_with("_stairs") && WOODS.iter().any(|w| n.starts_with(w))
            || n.ends_with("_fence") || n.ends_with("_fence_gate")
            || n.ends_with("_door") && !n.contains("iron") && !n.contains("copper")
            || n.ends_with("_trapdoor") && !n.contains("iron") && !n.contains("copper")
            || n.ends_with("_sign") || n.ends_with("_boat") && !n.contains("chest")
            || n.ends_with("_button") && WOODS.iter().any(|w| n.starts_with(w))
            || n == "crafting_table" || n == "bookshelf" || n == "chest"
            || n == "trapped_chest" || n == "barrel" || n == "lectern"
            || n == "jukebox" || n == "note_block" || n == "daylight_detector"
            || n == "banner" || n.ends_with("_banner")
            || n.ends_with("_wool") || n.ends_with("_carpet") => 300,
        _ if n.ends_with("_sapling") || n == "azalea" || n == "flowering_azalea" => 100,
        _ => 0,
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
}
