//! The lookup tables of the 1.13-era data fixers (DataVersion 99 to 1631) and the
//! `BlockStateData` table. They are vanilla's data, so they are not in this repository:
//! `horizon-prepare` exports them from the player's own server jar
//! (`VanillaDataFixTablesExporter`) into `datafix-tables.json` of the prepared resources,
//! and [`tables`] reads that file once, the first time data from before 1.13 is upgraded.
//!
//! Maps and sets come sorted by key: every use here is a lookup by key or a membership
//! test, so the order is not part of their meaning. `block_state_data` keeps the order of
//! vanilla's `register` calls (see `block_state_data.rs`).

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The file in the prepared resources.
pub const FILE: &str = "datafix-tables.json";

type Pairs = &'static [(&'static str, &'static str)];
type Strs = &'static [&'static str];
type IntNames = &'static [(i32, &'static str)];

pub struct Tables {
    /// `ItemStackTheFlatteningFix.MAP`: `id.damage` to the flattened item.
    pub item_flattening: Pairs,
    /// `ItemStackTheFlatteningFix.DAMAGE_IDS`: items that keep their damage in `tag.Damage`.
    pub item_damage_ids: Strs,
    /// `EntityBlockStateFix.MAP`: 1.12 block name to numeric id.
    pub block_ids: &'static [(&'static str, i32)],
    /// `ItemIdFix.ITEM_NAMES`: numeric item id to name.
    pub item_ids: IntNames,
    /// `StatsCounterFix`'s tables.
    pub special_objective_criteria: Strs,
    pub stats_skip: Strs,
    pub stats_custom: Pairs,
    pub stats_item_keys: Pairs,
    pub stats_entity_keys: Pairs,
    pub stats_entities: Pairs,
    /// `RecipesFix.RECIPES`, `RecipesRenameningFix.RECIPES`.
    pub recipes: Pairs,
    pub recipes_renamening: Pairs,
    /// `AdvancementsFix.RENAMES`.
    pub advancements: Pairs,
    /// `LevelDataGeneratorOptionsFix.MAP`.
    pub generator_biomes: Pairs,
    /// `ItemStackSpawnEggFix.MAP`.
    pub spawn_eggs: Pairs,
    /// `ItemStackEnchantmentNamesFix.MAP`.
    pub enchantments: IntNames,
    /// `RenamedCoralFix.RENAMED_IDS`, `RenamedCoralFansFix.RENAMED_IDS`.
    pub coral: Pairs,
    pub coral_fans: Pairs,
    /// `EntityTheRenameningFix.RENAMED_IDS`, `RENAMED_BLOCKS`.
    pub the_renamening_entities: Pairs,
    pub the_renamening_blocks: Pairs,
    /// `EntityCodSalmonFix.RENAMED_IDS`, `RENAMED_EGG_IDS`.
    pub cod_salmon: Pairs,
    pub cod_salmon_eggs: Pairs,
    /// The entity ids V1460 registers (V705 has the same ones).
    pub entities_v1460: Strs,
    /// The entity and block entity ids V99 registers.
    pub entities_v99: Strs,
    pub block_entities_v99: Strs,
    /// `ItemSpawnEggFix.ID_TO_ENTITY`: spawn egg damage to entity id.
    pub spawn_egg_entities: IntNames,
    /// `EntityIdFix.ID_MAP`, `BlockEntityIdFix.ID_MAP`.
    pub entity_ids: Pairs,
    pub block_entity_ids: Pairs,
    /// `V99.ITEM_TO_BLOCKENTITY`.
    pub item_to_block_entity_v99: Pairs,
    /// `ItemPotionFix.POTIONS`: damage & 127 to potion (absent: null).
    pub item_potions: IntNames,
    /// `ChunkStructuresTemplateRenameFix.RENAMES`: structure id, child id, template renames.
    pub structure_template_renames: &'static [(&'static str, &'static str, Pairs)],
    /// `BlockStateData`: one line per `register` call, in call order (block_state_data.rs).
    pub block_state_data: Strs,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
struct Raw {
    item_flattening: Vec<(String, String)>,
    item_damage_ids: Vec<String>,
    block_ids: Vec<(String, i32)>,
    item_ids: Vec<(i32, String)>,
    special_objective_criteria: Vec<String>,
    stats_skip: Vec<String>,
    stats_custom: Vec<(String, String)>,
    stats_item_keys: Vec<(String, String)>,
    stats_entity_keys: Vec<(String, String)>,
    stats_entities: Vec<(String, String)>,
    recipes: Vec<(String, String)>,
    recipes_renamening: Vec<(String, String)>,
    advancements: Vec<(String, String)>,
    generator_biomes: Vec<(String, String)>,
    spawn_eggs: Vec<(String, String)>,
    enchantments: Vec<(i32, String)>,
    coral: Vec<(String, String)>,
    coral_fans: Vec<(String, String)>,
    the_renamening_entities: Vec<(String, String)>,
    the_renamening_blocks: Vec<(String, String)>,
    cod_salmon: Vec<(String, String)>,
    cod_salmon_eggs: Vec<(String, String)>,
    entities_v1460: Vec<String>,
    entities_v99: Vec<String>,
    block_entities_v99: Vec<String>,
    spawn_egg_entities: Vec<(i32, String)>,
    entity_ids: Vec<(String, String)>,
    block_entity_ids: Vec<(String, String)>,
    item_to_block_entity_v99: Vec<(String, String)>,
    item_potions: Vec<(i32, String)>,
    structure_template_renames: Vec<(String, String, Vec<(String, String)>)>,
    block_state_data: Vec<String>,
}

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Read the tables from the prepared resources at `root` (the game's `--resources`). Without
/// it, the Bedrock server's `BH_HORIZON_RESOURCES` (the root `src/server.rs` attaches the
/// Horizon bridge from), then `HORIZON_RESOURCES`, then the checkout's
/// `.local/horizon-client/<version>` (tests and probes). Only the first call counts, and only
/// before the tables are first read.
pub fn set_resources(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
}

fn root_from(
    explicit: Option<PathBuf>,
    bedrock: Option<PathBuf>,
    horizon: Option<PathBuf>,
) -> PathBuf {
    // An empty root (an exported-but-unset env var, `--resources ""`) is no
    // root at all: joining FILE onto it would silently read a stray
    // `datafix-tables.json` from the working directory and shadow every
    // real prepared root below it.
    let present = |root: Option<PathBuf>| root.filter(|r| !r.as_os_str().is_empty());
    present(explicit)
        .or_else(|| present(bedrock))
        .or_else(|| present(horizon))
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.local/horizon-client")
                .join(horizon_core::version::VANILLA_VERSION)
        })
}

fn path() -> PathBuf {
    root_from(
        ROOT.get().cloned(),
        std::env::var_os("BH_HORIZON_RESOURCES").map(PathBuf::from),
        std::env::var_os("HORIZON_RESOURCES").map(PathBuf::from),
    )
    .join(FILE)
}

/// Whether the prepared tables are there (tests skip without them).
pub fn available() -> bool {
    path().is_file()
}

fn text(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The one place the sorted-by-key contract at the top of this module is
/// enforced. Consumers binary-search these tables (`fixes_legacy::lookup`)
/// and collect them into maps, so an exporter that emits a map in hash
/// order — or repeats a key — would otherwise make lookups miss silently
/// and lose the very data the table maps. Sorting here (stable, first
/// entry wins a repeated key, as a Java map's first `put` would be the
/// one a later export overwrote) makes the contract hold for any file.
fn pairs(v: Vec<(String, String)>) -> Pairs {
    let mut v: Vec<_> = v.into_iter().map(|(a, b)| (text(a), text(b))).collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v.dedup_by(|a, b| a.0 == b.0);
    v.leak()
}

fn strs(v: Vec<String>) -> Strs {
    let mut v: Vec<_> = v.into_iter().map(text).collect();
    v.sort_unstable();
    v.dedup();
    v.leak()
}

/// `block_state_data` alone keeps vanilla's `register` call order.
fn ordered_strs(v: Vec<String>) -> Strs {
    v.into_iter().map(text).collect::<Vec<_>>().leak()
}

fn int_names(v: Vec<(i32, String)>) -> IntNames {
    let mut v: Vec<_> = v.into_iter().map(|(i, s)| (i, text(s))).collect();
    v.sort_by_key(|(i, _)| *i);
    v.dedup_by(|a, b| a.0 == b.0);
    v.leak()
}

fn load(path: &Path) -> std::io::Result<Tables> {
    let r: Raw = crate::json_file::read(path)?;
    // Every exported table is non-empty; an empty one is a damaged or truncated
    // preparation, and upgrading with it would silently lose the data it maps.
    macro_rules! non_empty {
        ($($field:ident),+ $(,)?) => {$(
            if r.$field.is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{}: empty table {}", path.display(), stringify!($field)),
                ));
            }
        )+};
    }
    non_empty!(
        item_flattening,
        item_damage_ids,
        block_ids,
        item_ids,
        special_objective_criteria,
        stats_skip,
        stats_custom,
        stats_item_keys,
        stats_entity_keys,
        stats_entities,
        recipes,
        recipes_renamening,
        advancements,
        generator_biomes,
        spawn_eggs,
        enchantments,
        coral,
        coral_fans,
        the_renamening_entities,
        the_renamening_blocks,
        cod_salmon,
        cod_salmon_eggs,
        entities_v1460,
        entities_v99,
        block_entities_v99,
        spawn_egg_entities,
        entity_ids,
        block_entity_ids,
        item_to_block_entity_v99,
        item_potions,
        structure_template_renames,
        block_state_data
    );
    // `block_state_data` lines are parsed by `block_state_data::data` as
    // `id\tname\t...`, with `id` indexing its 4096-entry legacy-state map
    // (`block << 4 | data`). A damaged line slipping through here would not
    // fail as a damaged preparation: it would panic there (missing name
    // field, unparsable id) or index out of bounds (id >= 4096), naming no
    // file. Refuse it here, where the path is known.
    for line in &r.block_state_data {
        let mut fields = line.split('\t');
        let id = fields.next().unwrap_or_default();
        let name = fields.next().unwrap_or_default();
        if name.is_empty() || id.parse::<usize>().map_or(true, |id| id >= 4096) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{}: malformed block_state_data line {line:?}", path.display()),
            ));
        }
    }
    Ok(Tables {
        item_flattening: pairs(r.item_flattening),
        item_damage_ids: strs(r.item_damage_ids),
        block_ids: {
            let mut v: Vec<_> = r
                .block_ids
                .into_iter()
                .map(|(s, i)| (text(s), i))
                .collect();
            v.sort_by(|a, b| a.0.cmp(b.0));
            v.dedup_by(|a, b| a.0 == b.0);
            v.leak()
        },
        item_ids: int_names(r.item_ids),
        special_objective_criteria: strs(r.special_objective_criteria),
        stats_skip: strs(r.stats_skip),
        stats_custom: pairs(r.stats_custom),
        stats_item_keys: pairs(r.stats_item_keys),
        stats_entity_keys: pairs(r.stats_entity_keys),
        stats_entities: pairs(r.stats_entities),
        recipes: pairs(r.recipes),
        recipes_renamening: pairs(r.recipes_renamening),
        advancements: pairs(r.advancements),
        generator_biomes: pairs(r.generator_biomes),
        spawn_eggs: pairs(r.spawn_eggs),
        enchantments: int_names(r.enchantments),
        coral: pairs(r.coral),
        coral_fans: pairs(r.coral_fans),
        the_renamening_entities: pairs(r.the_renamening_entities),
        the_renamening_blocks: pairs(r.the_renamening_blocks),
        cod_salmon: pairs(r.cod_salmon),
        cod_salmon_eggs: pairs(r.cod_salmon_eggs),
        entities_v1460: strs(r.entities_v1460),
        entities_v99: strs(r.entities_v99),
        block_entities_v99: strs(r.block_entities_v99),
        spawn_egg_entities: int_names(r.spawn_egg_entities),
        entity_ids: pairs(r.entity_ids),
        block_entity_ids: pairs(r.block_entity_ids),
        item_to_block_entity_v99: pairs(r.item_to_block_entity_v99),
        item_potions: int_names(r.item_potions),
        structure_template_renames: {
            let mut v: Vec<_> = r
                .structure_template_renames
                .into_iter()
                .map(|(s, c, t)| (text(s), text(c), pairs(t)))
                .collect();
            v.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
            v.dedup_by(|a, b| (a.0, a.1) == (b.0, b.1));
            v.leak()
        },
        block_state_data: ordered_strs(r.block_state_data),
    })
}

/// The tables, read on first use. Upgrading data from before 1.13 without them would
/// silently lose blocks and items, so a missing or damaged file stops here.
pub fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let path = path();
        load(&path).unwrap_or_else(|e| {
            panic!(
                "{e} ({}): upgrading data saved before Minecraft 1.13 needs the data fixers' \
                 tables of the prepared resources; prepare them again (horizon-prepare --prepare)",
                path.display()
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_resources_root_wins_over_the_horizon_one() {
        let root = |explicit, bedrock, horizon| {
            root_from(
                explicit.map(PathBuf::from),
                bedrock.map(PathBuf::from),
                horizon.map(PathBuf::from),
            )
        };
        assert_eq!(
            root(Some("/explicit"), Some("/bedrock"), Some("/horizon")),
            PathBuf::from("/explicit")
        );
        assert_eq!(
            root(None, Some("/bedrock"), Some("/horizon")),
            PathBuf::from("/bedrock")
        );
        assert_eq!(
            root(None, None, Some("/horizon")),
            PathBuf::from("/horizon")
        );
        // An empty root is unset, not the working directory.
        assert_eq!(
            root(Some(""), Some(""), Some("/horizon")),
            PathBuf::from("/horizon")
        );
        assert_eq!(
            root(None, Some(""), Some("/horizon")),
            PathBuf::from("/horizon")
        );
    }

    #[test]
    fn loaded_tables_are_sorted_by_key_first_entry_wins() {
        // Consumers binary-search these; export order must not matter.
        let p = pairs(vec![
            ("minecraft:zombie".into(), "z".into()),
            ("minecraft:air".into(), "a".into()),
            ("minecraft:zombie".into(), "duplicate".into()),
        ]);
        assert_eq!(
            p,
            [("minecraft:air", "a"), ("minecraft:zombie", "z")].as_slice()
        );
        assert!(p.binary_search_by(|(k, _)| (*k).cmp("minecraft:zombie")).is_ok());
        let n = int_names(vec![(276, "sword".into()), (1, "stone".into()), (276, "dup".into())]);
        assert_eq!(n, [(1, "stone"), (276, "sword")].as_slice());
        assert_eq!(
            strs(vec!["b".into(), "a".into(), "b".into()]),
            ["a", "b"].as_slice()
        );
        // Register order is meaning for block_state_data: never sorted.
        assert_eq!(
            ordered_strs(vec!["z".into(), "a".into()]),
            ["z", "a"].as_slice()
        );
    }

    #[test]
    fn an_empty_table_is_a_damaged_preparation() {
        let dir = std::env::temp_dir().join(format!(
            "velors-datafix-tables-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        // Every field present (deny_unknown_fields / missing-field would also
        // refuse), but all empty: load must name the first empty table.
        let fields = [
            "ITEM_FLATTENING",
            "ITEM_DAMAGE_IDS",
            "BLOCK_IDS",
            "ITEM_IDS",
            "SPECIAL_OBJECTIVE_CRITERIA",
            "STATS_SKIP",
            "STATS_CUSTOM",
            "STATS_ITEM_KEYS",
            "STATS_ENTITY_KEYS",
            "STATS_ENTITIES",
            "RECIPES",
            "RECIPES_RENAMENING",
            "ADVANCEMENTS",
            "GENERATOR_BIOMES",
            "SPAWN_EGGS",
            "ENCHANTMENTS",
            "CORAL",
            "CORAL_FANS",
            "THE_RENAMENING_ENTITIES",
            "THE_RENAMENING_BLOCKS",
            "COD_SALMON",
            "COD_SALMON_EGGS",
            "ENTITIES_V1460",
            "ENTITIES_V99",
            "BLOCK_ENTITIES_V99",
            "SPAWN_EGG_ENTITIES",
            "ENTITY_IDS",
            "BLOCK_ENTITY_IDS",
            "ITEM_TO_BLOCK_ENTITY_V99",
            "ITEM_POTIONS",
            "STRUCTURE_TEMPLATE_RENAMES",
            "BLOCK_STATE_DATA",
        ];
        let json = format!(
            "{{{}}}",
            fields
                .iter()
                .map(|f| format!("\"{f}\":[]"))
                .collect::<Vec<_>>()
                .join(",")
        );
        std::fs::write(&file, json).unwrap();
        let err = load(&file).err().expect("empty tables refused");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("item_flattening"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_malformed_block_state_data_line_is_a_damaged_preparation() {
        // Every table minimally non-empty, so only the block_state_data
        // line under test can make `load` refuse the file. The line is
        // given JSON-escaped, as it appears in the file.
        let json = |line: &str| {
            let pairs = r#"[["a","b"]]"#;
            let strs = r#"["a"]"#;
            let int_names = r#"[[1,"a"]]"#;
            let fields: Vec<String> = [
                ("ITEM_FLATTENING", pairs),
                ("ITEM_DAMAGE_IDS", strs),
                ("BLOCK_IDS", r#"[["a",1]]"#),
                ("ITEM_IDS", int_names),
                ("SPECIAL_OBJECTIVE_CRITERIA", strs),
                ("STATS_SKIP", strs),
                ("STATS_CUSTOM", pairs),
                ("STATS_ITEM_KEYS", pairs),
                ("STATS_ENTITY_KEYS", pairs),
                ("STATS_ENTITIES", pairs),
                ("RECIPES", pairs),
                ("RECIPES_RENAMENING", pairs),
                ("ADVANCEMENTS", pairs),
                ("GENERATOR_BIOMES", pairs),
                ("SPAWN_EGGS", pairs),
                ("ENCHANTMENTS", int_names),
                ("CORAL", pairs),
                ("CORAL_FANS", pairs),
                ("THE_RENAMENING_ENTITIES", pairs),
                ("THE_RENAMENING_BLOCKS", pairs),
                ("COD_SALMON", pairs),
                ("COD_SALMON_EGGS", pairs),
                ("ENTITIES_V1460", strs),
                ("ENTITIES_V99", strs),
                ("BLOCK_ENTITIES_V99", strs),
                ("SPAWN_EGG_ENTITIES", int_names),
                ("ENTITY_IDS", pairs),
                ("BLOCK_ENTITY_IDS", pairs),
                ("ITEM_TO_BLOCK_ENTITY_V99", pairs),
                ("ITEM_POTIONS", int_names),
                ("STRUCTURE_TEMPLATE_RENAMES", r#"[["a","b",[["c","d"]]]]"#),
            ]
            .iter()
            .map(|(f, v)| format!("\"{f}\":{v}"))
            .chain([format!("\"BLOCK_STATE_DATA\":[\"{line}\"]")])
            .collect();
            format!("{{{}}}", fields.join(","))
        };
        let dir = std::env::temp_dir().join(format!(
            "velors-datafix-tables-bsd-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        // Positive control: a well-formed line loads.
        std::fs::write(&file, json(r"0\tminecraft:air\t")).unwrap();
        assert!(load(&file).is_ok());
        // No name field, an id past the consumer's 4096-entry map, an
        // empty name, and an empty line are each refused here instead of
        // panicking in `block_state_data::data`.
        for line in ["bogus", r"4096\tminecraft:stone", r"1\t", ""] {
            std::fs::write(&file, json(line)).unwrap();
            let err = load(&file).err().expect("malformed line refused");
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
            assert!(err.to_string().contains("block_state_data"), "{err}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The prepared file holds every table, each non-empty, and `BlockStateData` registers
    /// air at id 0 first, as its `bootstrap0` does.
    #[test]
    fn prepared_tables_load() {
        if !available() {
            eprintln!("skipping: no {FILE} at {}", path().display());
            return;
        }
        let t = tables();
        assert!(t.block_state_data[0].starts_with("0\tminecraft:air\t"));
        let id = |name: &str| {
            t.block_ids
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, i)| *i)
        };
        assert_eq!(id("minecraft:stone"), Some(1));
        assert_eq!(
            t.item_ids.iter().find(|(i, _)| *i == 276).map(|(_, n)| *n),
            Some("minecraft:diamond_sword")
        );
    }
}
