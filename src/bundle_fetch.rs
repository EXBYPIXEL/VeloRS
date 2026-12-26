//! Fetch-at-install vanilla data bundle (EXBY decision
//! 2026-12-18): velors downloads the full vanilla bundle from
//! Mojang's official source, uses it locally, and states this
//! officially at the bottom of the repository README. The
//! bundle never goes into the repo or the shipped binary.
//!
//! Three modes, exactly as decided:
//! 1. Bundle beside the server (`<data_dir>/worldgen-bundle`
//!    complete + `<data_dir>/velors-resources/facts.json`):
//!    used as-is, no network touched.
//! 2. Missing + network: one-time download of the pinned
//!    official Java server jar from Mojang's piston hosts,
//!    sha1/size verified against the pins below, datapack
//!    extracted and converted into the bundle maps the
//!    Velors generator reads, loot tables included
//!    (`loot_tables.json`, identifier -> table JSON text)
//!    together with what a loot loader needs to resolve
//!    them: the datapack predicates (`predicates.json`,
//!    from `data/minecraft/predicate/`, referenced by
//!    loot conditions such as
//!    `minecraft:tool/can_silk_touch`) and the tag maps
//!    loot entries/conditions/functions reference by
//!    `#minecraft:...` (`item_tags.json`,
//!    `entity_type_tags.json`, `damage_type_tags.json`,
//!    `enchantment_tags.json`, `instrument_tags.json`,
//!    `structure_tags.json`, beside the block/biome/
//!    fluid/feature tags the generator already reads);
//!    when a JVM is available the
//!    jar's own data generator also produces the reports
//!    (`facts.json` registry + biome parameters +
//!    `items.json` component merge), and with a JDK the
//!    exporter sources shipped with velors
//!    (`src/bundle_exporters/`, our own code, compiled in
//!    the local cache against the downloaded jar) produce
//!    the runtime-only legs: `blocks/structure-blocks.json`
//!    (structure template state transforms) and the
//!    Velors resources `block-behaviours.json`,
//!    `gameplay-facts.json`, `cached-collision.nbt`
//!    (`block-tags.json` needs no JVM: it is the converted
//!    `block_tags.json` map under the resources name).
//!    The pinned GeyserMC mapping tables (MIT) are fetched
//!    the same way. Kept locally under the data dir; later
//!    starts are mode 1, and a partial bundle retries only
//!    its missing legs.
//! 3. Missing + no network/JVM (or any failure): the
//!    bundle stays partial and the missing legs are named
//!    in the log. What happens next is the caller's engine
//!    contract (EXBY 2026-12-23): `worldgenerator=java`
//!    means Velors generation only, so an incomplete
//!    bundle is a clear startup error, never a silent
//!    fallback to local generation. Never fabricated data.
//!
//! Stock loot wiring: the velors-items production loader
//! (`production_loot_items`) reads a datapack tree
//! (`<root>/data/minecraft/loot_table/` + `predicate/` +
//! `tags/item|block/`), never the bundle's flat maps, and
//! it does not know `data_dir` -- so a stock install's
//! fetched `loot_tables.json` used to be produced and then
//! never read. `ensure_bundle` therefore materializes that
//! tree from the already-fetched local maps under
//! `<bundle_dir>/datapack/` and points the loader's own
//! `BH_LOOT_ROOT` override at it (only when the operator
//! set neither `BH_LOOT_ROOT` nor a datapack beside the
//! server; theirs always wins). The tree is a local
//! rearrangement of fetched data, regenerated when the
//! maps change; nothing Mojang is vendored.
//!
//! Honest limit: without a JVM the datapack maps convert
//! fine, but `facts.json` (Java block-state registry) and
//! biome-parameter tables come only from the jar's data
//! generator reports, and the exporter legs additionally
//! need a JDK (`javac`) to compile the shipped exporter
//! sources; without them the bundle stays partial, logged
//! leg by leg. On Android that means mode 1 (bundle
//! copied beside the server) is the complete path today,
//! and `worldgenerator=java` there without a complete
//! bundle is a startup error naming the missing legs.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Pinned vanilla version the vendored Velors generator
/// reads (see `live48::generator` VENDORED_JAVA_VERSION).
pub const BUNDLE_VERSION: &str = "26.3";
/// Official server jar pins (Mojang piston-meta manifest,
/// verified 2026-12-18; a republished/substituted jar with
/// different bytes is refused, never silently accepted).
pub const SERVER_JAR_SHA1: &str =
    "33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c";
pub const SERVER_JAR_SIZE: u64 = 62_294_556;
const MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
/// Only Mojang's own hosts may serve the manifest, version
/// JSON, or jar: a tampered manifest cannot redirect the
/// download to a third party.
const ALLOWED_HOSTS: [&str; 2] =
    ["piston-meta.mojang.com", "piston-data.mojang.com"];

/// Java<->Bedrock translation tables: GeyserMC/mappings,
/// MIT License (Copyright GeyserMC contributors; see
/// README/PROVENANCE/NOTICE). Pinned revision generated for
/// Java 26.3 <-> Bedrock 1.26.70 -- the native-new pairing;
/// states whose Bedrock name the shipped 1.21.50 registry
/// does not carry stay unmapped and fail closed in the
/// mapping audit, never substituted silently. Downloaded
/// at install time like the bundle, kept locally.
pub const GEYSER_MAPPINGS_REV: &str =
    "03224e6f18805cfccff3bea37770320cb62193d2";
const GEYSER_FILES: [(&str, &str); 3] = [
    ("blocks.nbt", "a62af58974b4058f405fc42d5dbdd1645e60408cf52dd7a7cef508bb05d3250e"),
    ("biomes.json", "b6011a937a6470816d42faf4cbcd819e12ad1eb190e78c898ab8c5dfb07af6e6"),
    ("items.json", "89ec17a95b005e5dac170d7834a18da79952c914e8f29201f6fe9a1cdb992179"),
];

/// Loot-table map written by the convert leg from the
/// datapack's `loot_table/` tree: identifier
/// (`minecraft:chests/...`, `minecraft:entities/...`) ->
/// table JSON text, the same shape as every bundle map.
/// Fetched at install from Mojang's jar like the rest of
/// the bundle; never vendored into the repo or binary.
pub const LOOT_TABLES_FILE: &str = "loot_tables.json";

/// Predicate map written by the same convert leg from
/// the datapack's `predicate/` tree: identifier
/// (`minecraft:tool/can_silk_touch`) -> predicate JSON
/// text. Loot conditions in the pinned bundle reference
/// predicates by identifier, so a stock install without
/// this leg has loot tables it cannot evaluate. Fetched
/// at install from Mojang's jar; never vendored.
pub const PREDICATES_FILE: &str = "predicates.json";

/// Tag maps a loot loader needs beside the generator's
/// block/biome/fluid/feature tags: the `#minecraft:...`
/// references inside the pinned bundle's loot tables and
/// predicates resolve in these registries (item
/// entries, entity-type and damage-type conditions,
/// enchantment/instrument function options, exploration
/// map structure destinations). Same identifier ->
/// tag JSON text shape, fetched at install, never
/// vendored.
pub const LOOT_TAG_FILES: [&str; 6] = [
    "item_tags.json",
    "entity_type_tags.json",
    "damage_type_tags.json",
    "enchantment_tags.json",
    "instrument_tags.json",
    "structure_tags.json",
];

/// Bundle map files the generator requires, with the
/// datapack directory each is converted from. A map is a
/// JSON object of identifier -> resource JSON text, exactly
/// the shape `GeneratorData::load` reads.
const BUNDLE_MAPS: [(&str, &str); 27] = [
    ("biomes", "worldgen/biome"),
    ("carvers", "worldgen/carver"),
    ("noises", "worldgen/noise"),
    ("densities", "worldgen/density_function"),
    ("rules", "worldgen/material_rule"),
    ("conditions", "worldgen/material_condition"),
    ("settings", "worldgen/noise_settings"),
    ("world_presets", "worldgen/world_preset"),
    ("features", "worldgen/feature"),
    ("placed_features", "worldgen/placed_feature"),
    ("structures", "worldgen/structure"),
    ("structure_sets", "worldgen/structure_set"),
    ("template_pools", "worldgen/template_pool"),
    ("processor_lists", "worldgen/processor_list"),
    ("state_providers", "worldgen/block_state_provider"),
    ("block_tags", "tags/block"),
    ("biome_tags", "tags/worldgen/biome"),
    ("fluid_tags", "tags/fluid"),
    ("feature_tags", "tags/worldgen/feature"),
    ("loot_tables", "loot_table"),
    // Loot-loader support legs (see LOOT_TAG_FILES):
    // predicates loot conditions reference by id, and
    // the tag registries `#minecraft:...` references in
    // loot tables/predicates resolve against.
    ("predicates", "predicate"),
    ("item_tags", "tags/item"),
    ("entity_type_tags", "tags/entity_type"),
    ("damage_type_tags", "tags/damage_type"),
    ("enchantment_tags", "tags/enchantment"),
    ("instrument_tags", "tags/instrument"),
    ("structure_tags", "tags/worldgen/structure"),
];

/// Structure-template state transforms
/// (`rotate`/`mirror`/`full_block` per Java block state,
/// plus loot-container and block-entity tables), read by
/// the Velors generator's `GeneratorData::load`
/// (`blocks/structure-blocks.json`); without it the
/// structure gate refuses the bundle instead of silently
/// generating structureless terrain. Runtime-only data:
/// produced by the shipped `StructureBlocksExporter`
/// against the downloaded jar, never vendored.
pub const STRUCTURE_BLOCKS_FILE: &str =
    "blocks/structure-blocks.json";

/// Velors prepared-resource legs fetch-at-install is
/// responsible for, beyond `facts.json`: exactly the
/// files `VelorsBridge::load` requires
/// (`velors_world::level::data::REQUIRED_RESOURCE_FILES`)
/// for the production attach in `Game::new`
/// (block tick/redstone/sculk). Without any one of them
/// the bridge does not attach and the native engine runs,
/// so a bundle missing one is partial, never `Present`.
/// `items.json` is deliberately NOT here: its only
/// readers are tests and `Items::load`, which has no
/// production caller (production loot loads an empty
/// catalog plus the datapack tree), so it is produced
/// opportunistically by the datagen leg but never blocks
/// completeness.
pub const VELORS_RESOURCE_LEGS: [&str; 4] = [
    "block-behaviours.json",
    "gameplay-facts.json",
    "block-tags.json",
    "cached-collision.nbt",
];

/// Which of the three decided modes a start landed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundleMode {
    /// Complete bundle already beside the server; the
    /// network was not touched.
    Present,
    /// Bundle was missing and has just been downloaded and
    /// converted; complete enough for the generator probe.
    Downloaded,
    /// Bundle missing/partial and could not be completed.
    /// The string says why and names the missing legs, for
    /// the log line. The caller decides what an incomplete
    /// bundle means for the selected engine: for
    /// `worldgenerator=java` it is a startup error (no
    /// local-generation fallback, EXBY 2026-12-23).
    LocalFallback(String),
    /// Another thread is already installing the bundle for
    /// this data dir (the bedrock-engine boot path installs
    /// it in the background so Bedrock generation/mob AI never
    /// wait on a 62 MiB download they do not use). Callers
    /// that need the bundle synchronously (java engine)
    /// never see this: they are the installing thread.
    InProgress,
}

impl BundleMode {
    pub fn describe(&self) -> String {
        match self {
            Self::Present => {
                "vanilla bundle present beside server, \
                 no network used"
                    .to_string()
            }
            Self::Downloaded => format!(
                "vanilla bundle {BUNDLE_VERSION} downloaded \
                 once from Mojang's official source and \
                 kept locally"
            ),
            Self::LocalFallback(why) => format!(
                "vanilla bundle incomplete ({why})"
            ),
            Self::InProgress => {
                "vanilla bundle install already running in \
                 the background"
                    .to_string()
            },
        }
    }
}

/// A bundle is complete only when no leg fetch-at-install
/// is responsible for is missing. This must stay exactly
/// `missing_legs(..).is_empty()`: a narrower probe here
/// returns mode 1 (`Present`) before `fetch_and_convert`
/// ever runs, so a bundle missing only e.g.
/// `geyser_items.json`, `structure/`, or a decoration map
/// would never be repaired despite the per-leg retry
/// conditions below.
fn bundle_complete(bundle_dir: &Path, resources_dir: &Path) -> bool {
    missing_legs(bundle_dir, resources_dir).is_empty()
}

/// Names of the bundle legs still missing, for the mode-3
/// log line: the operator sees exactly what to copy beside
/// the server (or which leg to let fetch) instead of a
/// generic "partial".
fn missing_legs(
    bundle_dir: &Path,
    resources_dir: &Path,
) -> Vec<String> {
    let mut missing: Vec<String> =
        crate::live48::generator::missing_bundle_files(bundle_dir)
            .iter()
            .map(|n| n.to_string())
            .collect();
    if !file_starts_with(&resources_dir.join("facts.json"), b'{') {
        missing.push("facts.json".to_string());
    }
    // Every map the convert leg writes, not only the
    // loader-required subset above: decoration/structure
    // maps are optional to the loader, but a fetched bundle
    // that lost one is partial and must be repaired.
    for (name, _) in BUNDLE_MAPS {
        let file = format!("{name}.json");
        if !bundle_map_ready(bundle_dir, name)
            && !missing.contains(&file)
        {
            missing.push(file);
        }
    }
    for (file, want) in [
        ("geyser_block_mapping.json", b'['),
        ("geyser_biomes.json", b'{'),
        ("geyser_items.json", b'{'),
    ] {
        if !file_starts_with(&bundle_dir.join(file), want) {
            missing.push(file.to_string());
        }
    }
    if !structure_ready(bundle_dir) {
        missing.push("structure/".to_string());
    }
    if !biome_parameters_ready(bundle_dir) {
        missing.push("biome_parameters/".to_string());
    }
    // Structure transforms: the generator refuses a
    // bundle whose structure definitions have no template
    // resources, so this leg is completeness, not
    // decoration (see STRUCTURE_BLOCKS_FILE).
    if !structure_blocks_ready(bundle_dir, resources_dir) {
        missing.push(STRUCTURE_BLOCKS_FILE.to_string());
    }
    // Velors resources the production bridge attach
    // requires (see VELORS_RESOURCE_LEGS).
    for file in VELORS_RESOURCE_LEGS {
        if !velors_resource_ready(resources_dir, file) {
            missing.push(file.to_string());
        }
    }
    missing
}

/// Registry state count the bundle itself declares, when
/// it can be read cheaply: `block_flags.json` is one
/// `[air, fluid]` pair per state in registry order.
/// `None` when absent/malformed/empty (the datagen leg
/// is then missing anyway and named separately).
fn registry_state_count(bundle_dir: &Path) -> Option<usize> {
    let text =
        std::fs::read_to_string(bundle_dir.join("block_flags.json"))
            .ok()?;
    let flags: Vec<serde_json::Value> =
        serde_json::from_str(&text).ok()?;
    (!flags.is_empty()).then_some(flags.len())
}

/// Validate a `structure-blocks.json` body against the
/// consumer's bar (`StateTransforms::from_json`):
/// `rotate`/`mirror`/`full_block` are per-state tables of
/// equal length, every rotate/mirror entry is a state id
/// inside the table, `full_block` entries are booleans,
/// and when the registry count is known the tables cover
/// exactly that many states. Returns the state count.
fn validate_structure_blocks(
    bytes: &[u8],
    registry_states: Option<usize>,
) -> Result<usize, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("{STRUCTURE_BLOCKS_FILE}: {e}"))?;
    let table = |key: &str| -> Result<&Vec<serde_json::Value>, String> {
        value[key].as_array().ok_or_else(|| {
            format!("{STRUCTURE_BLOCKS_FILE}: missing {key} table")
        })
    };
    let (rotate, mirror, full) = (
        table("rotate")?,
        table("mirror")?,
        table("full_block")?,
    );
    let states = rotate.len();
    if states == 0 || mirror.len() != states || full.len() != states
    {
        return Err(format!(
            "{STRUCTURE_BLOCKS_FILE}: rotate/mirror/full_block \
             lengths {}/{}/{} disagree",
            rotate.len(),
            mirror.len(),
            full.len()
        ));
    }
    if let Some(want) = registry_states {
        if states != want {
            return Err(format!(
                "{STRUCTURE_BLOCKS_FILE}: {states} states, \
                 registry has {want}"
            ));
        }
    }
    let ids_ok = |rows: &[serde_json::Value], width: usize| {
        rows.iter().all(|row| {
            row.as_array().is_some_and(|cells| {
                cells.len() == width
                    && cells.iter().all(|cell| {
                        cell.as_u64().is_some_and(|id| {
                            (id as usize) < states
                        })
                    })
            })
        })
    };
    if !ids_ok(rotate, 3) || !ids_ok(mirror, 2) {
        return Err(format!(
            "{STRUCTURE_BLOCKS_FILE}: rotate/mirror entry \
             outside the state table"
        ));
    }
    if !full.iter().all(|cell| cell.is_boolean()) {
        return Err(format!(
            "{STRUCTURE_BLOCKS_FILE}: full_block entry is \
             not a boolean"
        ));
    }
    Ok(states)
}

/// The structure-transform leg counts only when the file
/// validates in full (it is ~1.4 MB; the probe parses it
/// so a truncated or wrong-registry copy beside the
/// server is a missing leg to repair, never `Present`).
fn structure_blocks_ready(
    bundle_dir: &Path,
    _resources_dir: &Path,
) -> bool {
    let path = bundle_dir.join(STRUCTURE_BLOCKS_FILE);
    // Stat before open, like `file_starts_with`: a FIFO
    // wearing the leg's name must not hang startup.
    if !path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return false;
    }
    std::fs::read(&path).is_ok_and(|bytes| {
        validate_structure_blocks(
            &bytes,
            registry_state_count(bundle_dir),
        )
        .is_ok()
    })
}

/// One Velors resource leg's readiness. `block-tags.json`
/// parses in full (same identifier -> tag-text shape as
/// the bundle tag maps, ~120 KB). The exporter outputs
/// are validated in full at production time before they
/// are installed (see `run_exporters`); the probe here
/// stays the cheap first/last-byte shape check the other
/// large legs use (`facts.json` is probed the same way),
/// because `gameplay-facts.json` is ~56 MB and
/// `missing_legs` runs several times per start. A
/// truncated copy still fails the closing-bracket check,
/// and a malformed-but-bracketed file fails the bridge
/// load loudly at attach, never silently.
fn velors_resource_ready(resources_dir: &Path, file: &str) -> bool {
    match file {
        // ~2 MB: parse and validate in full, like structure-blocks.
        // A bracketed-but-invalid copy (the falling-fluid-default
        // export) must be repaired, not reported complete.
        "block-behaviours.json" => {
            let path = resources_dir.join(file);
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
                && std::fs::read(&path).is_ok_and(|bytes| {
                    validate_block_behaviours(&bytes, None).is_ok()
                })
        }
        "block-tags.json" => load_bundle_map(
            resources_dir,
            file,
            |value| {
                serde_json::from_str::<serde_json::Value>(value)
                    .is_ok_and(|v| {
                        v.get("values").is_some_and(|values| {
                            values.is_array()
                        })
                    })
            },
        )
        .is_ok(),
        "cached-collision.nbt" => {
            // Uncompressed NBT root compound (0x0A) with a
            // real table behind it, not a stub.
            let path = resources_dir.join(file);
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 4096)
                && std::fs::File::open(&path).is_ok_and(|mut f| {
                    let mut head = [0u8; 1];
                    f.read_exact(&mut head).is_ok()
                        && head[0] == 0x0a
                })
        }
        _ => file_starts_with(&resources_dir.join(file), b'{'),
    }
}

/// Structure templates are nested `.nbt` files, so
/// readiness is any finished (non-`.part`, non-empty)
/// template below `structure/minecraft/` -- the namespace
/// directory the consumer resolves template ids through.
/// Templates at the old `structure/<path>` layout are not
/// ready: counting them would strand mode 1 on a bundle
/// whose templates the loader cannot find, and the
/// convert leg would never repair it. A stray file
/// (`.gitkeep` in a copied bundle, a note) is not a
/// template either.
fn structure_ready(bundle_dir: &Path) -> bool {
    dir_has_finished_file(
        &bundle_dir.join("structure").join("minecraft"),
        true,
        Some("nbt"),
    )
}

/// Multi-noise tables come from the data-generator
/// `biome_parameters/*.json` reports or, equivalently for
/// the loader, a quantized `presets.json` beside them; a
/// bundle carrying the latter must not be sent back to the
/// JVM leg on every start.
fn biome_parameters_ready(bundle_dir: &Path) -> bool {
    dir_has_finished_file(
        &bundle_dir.join("biome_parameters"),
        false,
        Some("json"),
    ) || file_starts_with(&bundle_dir.join("presets.json"), b'{')
}

/// The loot leg counts only when `loot_tables.json`
/// parses as a non-empty identifier -> table-JSON map;
/// `{}` or a truncated write is missing (see above).
fn loot_tables_ready(bundle_dir: &Path) -> bool {
    // Same validation as the loader: a malformed map the
    // loader would refuse must read as a missing leg to
    // repair, never as a complete bundle mode 1 keeps.
    load_loot_tables(bundle_dir).is_ok()
}

/// Feature tags likewise: pinned 26.3 carries exactly
/// one (`can_spawn_from_bone_meal`, under
/// `tags/worldgen/feature/` -- not `placed_feature/`,
/// which does not exist in the datapack), so an empty
/// or malformed `feature_tags.json` is the known
/// wrong-directory defect, a leg to repair.
fn feature_tags_ready(bundle_dir: &Path) -> bool {
    tag_map_ready(bundle_dir, "feature_tags.json")
}

/// One bundle map's readiness, shared by the
/// completeness probe and the convert leg's retry
/// condition so the two can never disagree. Loot
/// tables, predicates, and every tag map are never
/// legitimately empty in the pinned bundle: a `{}`
/// left by an interrupted or wrong-directory convert
/// is a missing leg to repair (named in the mode-3
/// log), not a complete bundle mode 1 may keep
/// forever. The remaining generator maps keep the
/// loader's own bar (a JSON object file is present).
fn bundle_map_ready(bundle_dir: &Path, name: &str) -> bool {
    match name {
        "loot_tables" => loot_tables_ready(bundle_dir),
        "predicates" => load_predicates(bundle_dir).is_ok(),
        _ if name.ends_with("_tags") => {
            tag_map_ready(bundle_dir, &format!("{name}.json"))
        }
        _ => file_starts_with(
            &bundle_dir.join(format!("{name}.json")),
            b'{',
        ),
    }
}

/// A tag map counts only when it parses as a non-empty
/// identifier -> tag-JSON map whose values carry a
/// `values` array, the shape tag consumers read; the
/// same validation `load_tag_map` applies, so a map
/// the loader would refuse is a missing leg to repair.
fn tag_map_ready(bundle_dir: &Path, file: &str) -> bool {
    load_tag_map(bundle_dir, file).is_ok()
}

/// Load the fetched loot tables: identifier
/// (`minecraft:chests/...`) -> table JSON text, exactly
/// as converted from Mojang's datapack at install time.
/// Fails closed on a missing, empty, or malformed map so
/// callers fall back honestly instead of rolling from
/// fabricated or half-written tables.
pub fn load_loot_tables(
    bundle_dir: &Path,
) -> Result<BTreeMap<String, String>, String> {
    let path = bundle_dir.join(LOOT_TABLES_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!("read {}: {e}", path.display())
    })?;
    let map: BTreeMap<String, String> =
        serde_json::from_str(&text).map_err(|e| {
            format!("parse {}: {e}", path.display())
        })?;
    if map.is_empty() {
        return Err(format!(
            "{} is empty; loot leg not fetched",
            path.display()
        ));
    }
    for (id, table) in &map {
        let valid_id = valid_bundle_id(id);
        let valid_table =
            serde_json::from_str::<serde_json::Value>(table)
                .is_ok_and(|v| v.is_object());
        if !valid_id || !valid_table {
            return Err(format!(
                "{}: malformed loot table entry {id}",
                path.display()
            ));
        }
    }
    Ok(map)
}

/// One path segment neither a bundle identifier nor a
/// datapack-relative path may carry, shared by
/// `valid_bundle_id` and `safe_join` so the two can
/// never disagree. Beyond empty/dot segments and the
/// separators themselves: control characters and the
/// characters Windows forbids in file names
/// (`< > " | ? *`) cannot be materialized there, and
/// a segment ending in a dot or space is stripped by
/// Windows when the path resolves -- `.. ` becomes
/// the parent directory (an escape `safe_join` exists
/// to refuse) and `a.`/`a ` alias `a`, so two entries
/// could silently overwrite each other.
fn unsafe_path_segment(part: &str) -> bool {
    part.is_empty()
        || part.ends_with('.')
        || part.ends_with(' ')
        || part.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\\' | ':' | '<' | '>' | '"' | '|' | '?'
                        | '*'
                )
        })
}

/// Identifier shape every converted bundle map carries:
/// `minecraft:<path>` with no unsafe segment (see
/// `unsafe_path_segment`), exactly as `safe_join`
/// refuses them when the stock loot tree is
/// materialized: an id the loader accepts but
/// materialize rejects would read as a complete leg
/// (`bundle_map_ready`) that errors on every start and
/// is never repaired, instead of a malformed leg named
/// missing.
fn valid_bundle_id(id: &str) -> bool {
    id.strip_prefix("minecraft:").is_some_and(|rest| {
        !rest.is_empty()
            && !rest.split('/').any(unsafe_path_segment)
    })
}

/// Shared fail-closed map load: missing, empty, or
/// malformed (bad identifier, or a value `valid_value`
/// refuses) is an error naming the file, never a
/// silently empty map a caller could mistake for
/// "no predicates/tags in vanilla".
fn load_bundle_map(
    bundle_dir: &Path,
    file: &str,
    valid_value: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, String>, String> {
    let path = bundle_dir.join(file);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let map: BTreeMap<String, String> = serde_json::from_str(&text)
        .map_err(|e| format!("parse {}: {e}", path.display()))?;
    if map.is_empty() {
        return Err(format!(
            "{} is empty; leg not fetched",
            path.display()
        ));
    }
    for (id, value) in &map {
        if !valid_bundle_id(id) || !valid_value(value) {
            return Err(format!(
                "{}: malformed entry {id}",
                path.display()
            ));
        }
    }
    Ok(map)
}

/// Load the fetched datapack predicates: identifier
/// (`minecraft:tool/can_silk_touch`) -> predicate JSON
/// text, exactly as converted from Mojang's datapack
/// at install time. A predicate value is one loot
/// condition object (or a list of them); anything else
/// fails closed so loot conditions referencing it are
/// an honest error, not a silently-true roll.
pub fn load_predicates(
    bundle_dir: &Path,
) -> Result<BTreeMap<String, String>, String> {
    load_bundle_map(bundle_dir, PREDICATES_FILE, |value| {
        serde_json::from_str::<serde_json::Value>(value)
            .is_ok_and(|v| v.is_object() || v.is_array())
    })
}

/// Load one fetched tag map (`item_tags.json` and
/// friends, see `LOOT_TAG_FILES`; the generator's
/// block/biome/fluid/feature tag files load the same
/// way): identifier -> tag JSON text with a `values`
/// array. Only the bundle's own `*_tags.json` files
/// are accepted, so a caller-supplied name can never
/// read outside the bundle dir. Fails closed on a
/// missing, empty, or malformed map.
pub fn load_tag_map(
    bundle_dir: &Path,
    file: &str,
) -> Result<BTreeMap<String, String>, String> {
    let known = BUNDLE_MAPS.iter().any(|(name, rel)| {
        rel.starts_with("tags/")
            && file == format!("{name}.json")
    });
    if !known {
        return Err(format!("unknown tag map {file}"));
    }
    load_bundle_map(bundle_dir, file, |value| {
        serde_json::from_str::<serde_json::Value>(value).is_ok_and(
            |v| {
                v.get("values")
                    .is_some_and(|values| values.is_array())
            },
        )
    })
}

/// A directory leg counts only when it holds a finished
/// file: an empty directory, a nested empty directory, a
/// zero-byte file left by a truncated copy beside the
/// server, or only a `.part` file left by an interrupted
/// atomic write is missing, not complete -- the same bar
/// `file_starts_with` sets for single-file legs, which a
/// zero-byte file can never pass. Symlinked directories
/// are not followed, so a cyclic link cannot recurse
/// forever.
fn dir_has_finished_file(
    path: &Path,
    recursive: bool,
    extension: Option<&str>,
) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in entries.flatten() {
        let entry_path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if recursive
                && dir_has_finished_file(
                    &entry_path,
                    recursive,
                    extension,
                )
            {
                return true;
            }
            continue;
        }
        if entry_path
            .extension()
            .is_some_and(|ext| ext == "part")
        {
            continue;
        }
        if extension.is_some_and(|want| {
            entry_path.extension().is_none_or(|ext| ext != want)
        }) {
            continue;
        }
        if entry_path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            return true;
        }
    }
    false
}

/// First+last significant JSON byte probe: an empty or
/// truncated file left by an interrupted copy beside the
/// server counts as missing, never complete. Checking
/// only the first byte let a leg cut down to `{` (or
/// `[1, 2`) pass as finished, so mode 1 kept it forever
/// and the fetch leg never repaired it; the closing
/// bracket must be there too. This stays a probe, not a
/// parse -- interior validity is the loader's bar (and
/// the loot/predicate/tag legs already parse in full) --
/// so it costs two bounded reads however large
/// `facts.json` grows.
fn file_starts_with(path: &Path, want: u8) -> bool {
    use std::io::{Seek, SeekFrom};
    // Stat before open: opening a FIFO left in the bundle
    // dir blocks until a writer appears, hanging startup
    // instead of reporting the leg missing (mode 3).
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let significant = |byte: &u8| {
        !matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
    };
    let mut buf = [0u8; 512];
    let mut first = None;
    while first.is_none() {
        match file.read(&mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                first = buf[..n].iter().copied().find(significant);
            }
        }
    }
    if first != Some(want) {
        return false;
    }
    let close = match want {
        b'{' => b'}',
        b'[' => b']',
        _ => return true,
    };
    // Last significant byte, scanning backwards so any
    // amount of trailing whitespace is skipped without
    // reading the whole file.
    let mut end = meta.len();
    while end > 0 {
        let start = end.saturating_sub(buf.len() as u64);
        let span = (end - start) as usize;
        if file.seek(SeekFrom::Start(start)).is_err()
            || file.read_exact(&mut buf[..span]).is_err()
        {
            return false;
        }
        if let Some(last) =
            buf[..span].iter().rev().copied().find(significant)
        {
            return last == close;
        }
        end = start;
    }
    false
}

/// Ensure the vanilla bundle beside the server, per the
/// three decided modes. `data_dir` holds `worldgen-bundle/`
/// and `velors-resources/`; env overrides
/// (`BH_WORLGEN_BUNDLE` / `BH_VELORS_RESOURCES`) name the
/// exact dirs when set, matching the existing probe.
/// `VELORS_BUNDLE_FETCH=off` disables the download leg
/// (mode 3 by operator choice). Never fatal itself: the
/// returned mode names the outcome and the caller applies
/// the selected engine's contract to it.
pub fn ensure_bundle(data_dir: &Path) -> BundleMode {
    // Once per process per data dir: start_server ensures the
    // bundle for the engine contract and Game::new re-checks
    // it seconds later on the tick thread, which used to
    // re-run the whole probe (and, on a fresh install, repeat
    // the missing-legs spam; with the background install it
    // would also have started a second download). A completed
    // result is reused; a LocalFallback is reused only
    // briefly, so an in-process restart (Android Stop/Start)
    // still retries the download. A concurrent caller gets
    // InProgress instead of blocking or double-downloading.
    use std::sync::Mutex;
    struct EnsureState {
        in_progress: Vec<PathBuf>,
        completed: Vec<(PathBuf, BundleMode, std::time::Instant)>,
    }
    static STATE: std::sync::OnceLock<Mutex<EnsureState>> =
        std::sync::OnceLock::new();
    let state = STATE.get_or_init(|| {
        Mutex::new(EnsureState {
            in_progress: Vec::new(),
            completed: Vec::new(),
        })
    });
    {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.in_progress.iter().any(|d| d == data_dir) {
            return BundleMode::InProgress;
        }
        if let Some((_, mode, at)) = guard
            .completed
            .iter()
            .find(|(d, _, _)| d == data_dir)
        {
            let complete = matches!(
                mode,
                BundleMode::Present | BundleMode::Downloaded
            );
            if complete
                || at.elapsed() < std::time::Duration::from_secs(120)
            {
                return mode.clone();
            }
        }
        guard.in_progress.push(data_dir.to_path_buf());
    }
    let mode = ensure_bundle_inner(data_dir);
    {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_progress.retain(|d| d != data_dir);
        guard.completed.retain(|(d, _, _)| d != data_dir);
        guard.completed.push((
            data_dir.to_path_buf(),
            mode.clone(),
            std::time::Instant::now(),
        ));
    }
    mode
}

/// Pinned Bedrock worldgen commit the sidecar is built from
/// (tools/bedrock-sidecar/install.sh; the hello handshake
/// refuses any other commit).
pub const BEDROCK_WORLDGEN_COMMIT: &str =
    "995e1f2cec685921d338e57bfd71684ae37ca4b1";

/// Registry data files the Bedrock sidecar reads at runtime
/// (`overworld/testdata/` in the pinned checkout), with
/// sha256 pins taken from that checkout. The shipped zip
/// carries them under `.bedrock/` beside the binaries; a lone
/// binary in an empty folder does not, and the sidecar then
/// crashed at boot with "block_palette.nbt not found" -- the
/// server did not create its own necessary contents.
const BEDROCK_REGISTRY_FILES: &[(&str, &str)] = &[
    ("bds_villages.txt",
     "95057eb61f20b287e3bf6ef7842e03fad692d894bebef025afc8c6c0eed5ca4c"),
    ("biomes.json",
     "f5ad7e6a97a7c720ce5ba348ef59a91987f8fab6bd9c410f7c417c6db51f743a"),
    ("block_light.json",
     "782ab2a6307d2813cbdfeb27ede7ac4da7458b120e6c7c4d88abb031b4c96c77"),
    ("block_palette.nbt",
     "f5c6725c8968f6dbc54f37390b3c1357638b12235325fb2876e0627b2f7fc502"),
    ("block_translucency.json",
     "c8662740cf26af312afd2f9bf7a723dfa349510043a72b61796e6288c97da8b4"),
    ("block_types.json",
     "c575c9c9ff2c15c6e6c6d7fe9e47ffbf4c5b8fce9c68e1033753175cce03e829"),
];

/// Bedrock license/notice files kept beside the downloaded
/// data, exactly as the zip ships them (PolyForm
/// Noncommercial: the notices travel with the data).
const BEDROCK_LICENSE_FILES: &[(&str, &str)] = &[
    ("LICENSE",
     "3094bde02dbe9b1ce4e5e02abdf77c7a991eea3043968f9d8690089da26ead38"),
    ("NOTICE.md",
     "d1b13a728c5851799f4513db6ed466bcc2ee569ce71a2613ad92148f88862dd9"),
    ("ADDITIONAL-PERMISSIONS.md",
     "82137a554d05cf2e572e7ea69971f6a5b33c9b1df24e3f11dac823034f158037"),
];

fn bedrock_registry_complete(dir: &Path) -> bool {
    BEDROCK_REGISTRY_FILES.iter().all(|(name, pin)| {
        std::fs::read(dir.join(name))
            .is_ok_and(|b| sha256_hex(&b) == *pin)
    })
}

/// Make sure the Bedrock sidecar's registry data exists before
/// it is spawned. Returns `Some(testdata_dir)` when the data
/// lives under `data_dir` (already there, or just downloaded
/// from the pinned Bedrock commit) and the caller must point
/// the sidecar at it (`BEDROCK_DATA_DIR`); `None` when the
/// sidecar's own search (env vars, `./.bedrock`, beside its
/// binary -- the shipped zip layout) already finds it, or on
/// Android where the APK ships the data. Downloading is the
/// same fetch-at-install contract as the vanilla bundle:
/// pinned commit, sha256 per file, kept locally, never
/// vendored into this repo or binary. `VELORS_BUNDLE_FETCH=off`
/// disables it and the error names the manual remedy.
pub fn ensure_bedrock_registry_data(
    data_dir: &Path,
) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "android") {
        return Ok(None);
    }
    // Operator-pinned locations are authoritative: never
    // second-guess or overwrite them.
    if std::env::var_os("BEDROCK_DATA_DIR").is_some()
        || std::env::var_os("BEDROCK_WORLDGEN_DIR").is_some()
    {
        return Ok(None);
    }
    // The sidecar's own search order (bedrockreg.DataDirCandidates):
    // ./.bedrock, beside the sidecar binary, its parent. The
    // velors exe dir is where the sidecar ships, so checking
    // it here mirrors that search closely enough to stay
    // silent on a stock zip install.
    let mut searched: Vec<PathBuf> = vec![PathBuf::from(
        ".velors/bedrock/worldgen/overworld/testdata",
    )];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            searched.push(
                dir.join(".velors/bedrock/worldgen/overworld/testdata"),
            );
            if let Some(parent) = dir.parent() {
                searched.push(
                    parent
                        .join(".velors/bedrock/worldgen/overworld/testdata"),
                );
            }
        }
    }
    if let Some(d) = searched
        .iter()
        .find(|d| d.join("block_palette.nbt").is_file())
    {
        // Point the engine at the packaged internal data dir
        // explicitly; its own default search names differ.
        return Ok(Some(d.clone()));
    }
    let worldgen_dir = data_dir.join(".velors/bedrock").join("worldgen");
    let testdata = worldgen_dir.join("overworld").join("testdata");
    if bedrock_registry_complete(&testdata) {
        return Ok(Some(testdata));
    }
    if std::env::var("VELORS_BUNDLE_FETCH")
        .is_ok_and(|v| v.eq_ignore_ascii_case("off"))
    {
        return Err(format!(
            "bedrock engine data missing ({} has no \
             block_palette.nbt) and downloads are disabled \
             by VELORS_BUNDLE_FETCH=off; let velors download it once with internet access",
            testdata.display()
        ));
    }
    crate::log_line(format!(
        "[velors] engine data missing; downloading it once \
         from the pinned Bedrock commit {} into {}",
        &BEDROCK_WORLDGEN_COMMIT[..12],
        testdata.display()
    ));
    let fetch = |rel: &str, pin: &str, dest: &Path| {
        let ok = std::fs::read(dest)
            .is_ok_and(|b| sha256_hex(&b) == pin);
        if ok {
            return Ok(());
        }
        let url = format!(
            "https://raw.githubusercontent.com/\
             helix-bedrock/worldgen/{BEDROCK_WORLDGEN_COMMIT}/{rel}"
        );
        let resp = http_agent()
            .get(&url)
            .call()
            .map_err(|e| format!("download {url}: {e}"))?;
        let buf = read_capped(
            resp.into_reader(),
            16 * 1024 * 1024,
            &url,
        )?;
        if sha256_hex(&buf) != pin {
            return Err(format!(
                "{rel} failed sha256 verification; refusing it"
            ));
        }
        write_atomic(dest, &buf)
    };
    for (name, pin) in BEDROCK_REGISTRY_FILES {
        fetch(
            &format!("overworld/testdata/{name}"),
            pin,
            &testdata.join(name),
        )
        .map_err(|e| {
            format!(
                "cannot install Bedrock registry data: {e}; \
                 copy the .bedrock folder from the velors zip \
                 beside the server, or set \
                 BEDROCK_WORLDGEN_DIR to a Bedrock worldgen \
                 checkout"
            )
        })?;
    }
    for (name, pin) in BEDROCK_LICENSE_FILES {
        // License files are best-effort beside the data: a
        // failed notice download must not brick generation,
        // but it is named in the log, never silent.
        if let Err(e) = fetch(name, pin, &worldgen_dir.join(name)) {
            crate::log_line(format!(
                "[velors] warning: could not fetch {name} \
                 beside the registry data: {e}"
            ));
        }
    }
    crate::log_line(format!(
        "[velors] registry data installed in {}",
        testdata.display()
    ));
    Ok(Some(testdata))
}

fn ensure_bundle_inner(data_dir: &Path) -> BundleMode {
    let bundle_dir = std::env::var_os("BH_WORLGEN_BUNDLE")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join(".velors/java-bundle"));
    let resources_dir = std::env::var_os("BH_VELORS_RESOURCES")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join(".velors/java-resources"));
    let missing = missing_legs(&bundle_dir, &resources_dir);
    if missing.is_empty() {
        crate::log_line(format!(
            "[bundle] vanilla bundle {BUNDLE_VERSION} complete \
             beside server ({} + {}); no network used",
            bundle_dir.display(),
            resources_dir.display()
        ));
    } else {
        crate::log_line(format!(
            "[bundle] vanilla bundle incomplete; missing: {}",
            missing.join(", ")
        ));
    }
    let mode = if missing.is_empty() {
        BundleMode::Present
    } else if std::env::var("VELORS_BUNDLE_FETCH")
        .is_ok_and(|v| v.eq_ignore_ascii_case("off"))
    {
        local_fallback(
            "download disabled by VELORS_BUNDLE_FETCH=off"
                .to_string(),
            &bundle_dir,
            &resources_dir,
        )
    } else {
        match fetch_and_convert(
            data_dir,
            &bundle_dir,
            &resources_dir,
        ) {
            // A leg can error after the outputs the probe
            // checks are all in place (e.g. datagen wrote
            // facts/flags, then failed on reports a
            // `presets.json` already covers): that start
            // downloaded a complete-enough bundle, and the
            // log must not claim local generation.
            Ok(()) | Err(_)
                if bundle_complete(
                    &bundle_dir,
                    &resources_dir,
                ) =>
            {
                BundleMode::Downloaded
            }
            Ok(()) => local_fallback(
                "bundle fetched but still partial".to_string(),
                &bundle_dir,
                &resources_dir,
            ),
            Err(e) => {
                local_fallback(e, &bundle_dir, &resources_dir)
            }
        }
    };
    // Stock loot wiring on every path, not only a complete
    // bundle: loot maps already beside the server (mode 1,
    // just downloaded, or a partial bundle whose generator
    // legs are missing) must reach the velors-items loot
    // loader, which reads a datapack tree and does not know
    // `data_dir` (see module header). Best-effort and never
    // fatal like the bundle itself; a failure names itself
    // here instead of silently keeping the hand fallback.
    if let Err(e) = install_stock_loot_root(&bundle_dir) {
        crate::log_line(format!(
            "[bundle] stock loot root not installed: {e}; \
             block drops keep the built-in fallback unless \
             an operator datapack is present"
        ));
    }
    mode
}

/// Mode 3, exactly as decided: the log line names what is
/// missing and why, on every fallback path -- operator
/// choice (`VELORS_BUNDLE_FETCH=off`) and fetch failure
/// included, not only the fetched-but-partial path. The
/// missing names are what to copy beside the server.
fn local_fallback(
    why: String,
    bundle_dir: &Path,
    resources_dir: &Path,
) -> BundleMode {
    let missing = missing_legs(bundle_dir, resources_dir);
    if missing.is_empty() {
        BundleMode::LocalFallback(why)
    } else {
        BundleMode::LocalFallback(format!(
            "{why}; missing: {}",
            missing.join(", ")
        ))
    }
}

/// Bundle maps the stock loot datapack tree is built from:
/// map file -> datapack directory under
/// `data/minecraft/`. Exactly the legs a loot loader
/// resolves: tables, the predicates their conditions name,
/// and the tag registries their `#minecraft:...`
/// references name (item/block are what the velors-items
/// production loader installs today; the rest are the
/// already-fetched loot-support legs, materialized in
/// their datapack places so no fetched leg dangles).
const STOCK_LOOT_MAPS: [(&str, &str); 9] = [
    (LOOT_TABLES_FILE, "loot_table"),
    (PREDICATES_FILE, "predicate"),
    ("item_tags.json", "tags/item"),
    ("block_tags.json", "tags/block"),
    ("entity_type_tags.json", "tags/entity_type"),
    ("damage_type_tags.json", "tags/damage_type"),
    ("enchantment_tags.json", "tags/enchantment"),
    ("instrument_tags.json", "tags/instrument"),
    ("structure_tags.json", "tags/worldgen/structure"),
];

/// Marker inside the materialized root naming it ours and
/// pinning the exact map contents it was built from; a
/// root without it is an operator tree we never touch.
const STOCK_LOOT_MARKER: &str = ".velors-stock-loot-root";

/// Serializes materialize/install within the process:
/// `ensure_bundle` runs per `Game::new`, and two games
/// rebuilding the same tree (or racing the env set below)
/// must not interleave renames.
static STOCK_LOOT_LOCK: std::sync::Mutex<()> =
    std::sync::Mutex::new(());

/// Point the velors-items loot loader at the stock
/// bundle's loot tables. That loader
/// (`production_loot_items`, lazy on first block break --
/// after `Game::new` runs `ensure_bundle`) searches
/// `BH_LOOT_ROOT`, then `datapack/` /
/// `.local-bundle/datapack/` beside the working dir, the
/// exe, and the bundle env dirs; it never sees
/// `<data_dir>/worldgen-bundle/loot_tables.json`. So:
/// materialize the datapack tree it reads under
/// `<bundle_dir>/datapack/` from the fetched maps and set
/// its own `BH_LOOT_ROOT` override to that root -- only
/// when the operator set neither `BH_LOOT_ROOT` nor a
/// datapack of their own beside the server (theirs is
/// searched first by design and must keep winning; the
/// env override would jump that queue).
///
/// `Ok(None)` is the honest no-op: operator root wins, or
/// a loot leg is missing/malformed (already named in the
/// mode-3 log line). `Err` is a present-but-unwirable
/// bundle, named by the caller. Never fabricates tables.
fn install_stock_loot_root(
    bundle_dir: &Path,
) -> Result<Option<PathBuf>, String> {
    let _guard = STOCK_LOOT_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if std::env::var_os("BH_LOOT_ROOT")
        .is_some_and(|v| !v.is_empty())
    {
        return Ok(None);
    }
    if operator_datapack_present(bundle_dir) {
        return Ok(None);
    }
    let Some(root) = materialize_stock_loot_root(bundle_dir)?
    else {
        return Ok(None);
    };
    // The loader's designed channel: it is the only reader
    // of `BH_LOOT_ROOT`, and this runs at startup before
    // its first-break lazy load in a stock start.
    std::env::set_var("BH_LOOT_ROOT", &root);
    Ok(Some(root))
}

/// An operator datapack where the velors-items loader
/// would find one without us: mirrors its candidate bases
/// (working dir, exe dir, bundle env dirs and their
/// parents) and its `data/<ns>/loot_table/` gate, minus
/// `BH_LOOT_ROOT` (checked by the caller) and minus our
/// own stock root. Presence is enough to defer, even if
/// that tree later fails to load: silently substituting
/// stock tables for a broken operator datapack would hide
/// their error behind vanilla drops.
fn operator_datapack_present(bundle_dir: &Path) -> bool {
    let stock_root = bundle_dir.join("datapack");
    let mut bases = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            bases.push(dir.to_owned());
        }
    }
    for var in ["BH_WORLGEN_BUNDLE", "BH_VELORS_RESOURCES"] {
        if let Some(dir) =
            std::env::var_os(var).map(PathBuf::from)
        {
            if let Some(parent) = dir.parent() {
                bases.push(parent.to_owned());
            }
            bases.push(dir);
        }
    }
    bases.iter().any(|base| {
        [
            base.join("datapack"),
            base.join(".local-bundle/datapack"),
            base.clone(),
        ]
        .iter()
        .any(|root| {
            root != &stock_root && datapack_root_has_loot(root)
        })
    })
}

/// The loader's gate for one candidate root: some
/// namespace under `data/` carries a `loot_table/` tree.
fn datapack_root_has_loot(root: &Path) -> bool {
    std::fs::read_dir(root.join("data"))
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry.path().join("loot_table").is_dir()
            })
        })
        .unwrap_or(false)
}

/// Every file the maps materialize is still present at
/// its exact length. The marker digest proves only that
/// the source maps are unchanged, not that the tree
/// built from them is still whole: a predicate/tag/loot
/// file deleted or truncated after materializing (a
/// partial copy beside the server, a cleaner) left the
/// `loot_table/` directory standing, so the marker hit
/// kept the half tree forever and the loader rolled
/// from tables whose references no longer resolve.
/// Stat-only (never opens, so a FIFO swapped in cannot
/// block startup), like `file_starts_with`.
fn stock_loot_tree_intact(
    root: &Path,
    maps: &[(&str, BTreeMap<String, String>)],
) -> bool {
    maps.iter().all(|(rel, map)| {
        let base = root.join("data/minecraft").join(rel);
        map.iter().all(|(id, text)| {
            id.strip_prefix("minecraft:")
                .and_then(|path| {
                    safe_join(&base, &format!("{path}.json"))
                })
                .is_some_and(|out| {
                    out.metadata().is_ok_and(|m| {
                        m.is_file()
                            && m.len() == text.len() as u64
                    })
                })
        })
    })
}

/// Build (or refresh) `<bundle_dir>/datapack/` as the
/// datapack tree the loot loader reads, from the fetched
/// bundle maps: `minecraft:blocks/stone` in
/// `loot_tables.json` becomes
/// `data/minecraft/loot_table/blocks/stone.json`, and so
/// on for predicates and tag maps. Local rearrangement
/// of already-fetched data only; nothing is vendored.
///
/// `Ok(None)` when any required map is missing or
/// malformed (the same fail-closed loaders the
/// completeness probe uses, so a tree is never built from
/// a half-fetched bundle). A marker hash of the exact map
/// contents, with every materialized file still present
/// at its exact length, makes later starts a no-op until
/// a re-fetch changes a map or the tree loses a file;
/// a rebuild swaps a fully written staging tree into
/// place, so an interrupted start never leaves
/// a half tree the loader could roll from, and stale
/// entries from older maps never survive a rebuild. A
/// pre-existing root without our marker is an operator
/// tree: refused by name, never deleted or overwritten.
/// Caller holds `STOCK_LOOT_LOCK`.
fn materialize_stock_loot_root(
    bundle_dir: &Path,
) -> Result<Option<PathBuf>, String> {
    let mut maps: Vec<(&str, BTreeMap<String, String>)> =
        Vec::new();
    for (file, rel) in STOCK_LOOT_MAPS {
        let map = match file {
            LOOT_TABLES_FILE => load_loot_tables(bundle_dir),
            PREDICATES_FILE => load_predicates(bundle_dir),
            _ => load_tag_map(bundle_dir, file),
        };
        match map {
            Ok(map) => maps.push((rel, map)),
            // Missing/malformed leg: named by the mode-3
            // log already; no tree from partial data.
            Err(_) => return Ok(None),
        }
    }
    let digest = {
        use sha2::Digest;
        let mut hasher = sha2::Sha256::new();
        hasher.update(BUNDLE_VERSION.as_bytes());
        for (rel, map) in &maps {
            for (id, text) in map {
                hasher.update(rel.as_bytes());
                hasher.update(&[0u8]);
                hasher.update(id.as_bytes());
                hasher.update(&[0u8]);
                hasher.update(text.as_bytes());
                hasher.update(&[0u8]);
            }
        }
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let root = bundle_dir.join("datapack");
    let marker = root.join(STOCK_LOOT_MARKER);
    if std::fs::read_to_string(&marker)
        .is_ok_and(|text| text.trim() == digest)
        && stock_loot_tree_intact(&root, &maps)
    {
        return Ok(Some(root));
    }
    if root.exists() && !marker.is_file() {
        return Err(format!(
            "{} exists without a {STOCK_LOOT_MARKER} marker; \
             refusing to overwrite an operator datapack \
             (rename it or set BH_LOOT_ROOT)",
            root.display()
        ));
    }
    let staging = bundle_dir.join(".datapack-staging");
    let old = bundle_dir.join(".datapack-old");
    for dir in [&staging, &old] {
        if dir.exists() {
            std::fs::remove_dir_all(dir).map_err(|e| {
                format!("clear {}: {e}", dir.display())
            })?;
        }
    }
    let build = (|| -> Result<(), String> {
        for (rel, map) in &maps {
            let base =
                staging.join("data/minecraft").join(rel);
            for (id, text) in map {
                let path = id
                    .strip_prefix("minecraft:")
                    .ok_or_else(|| {
                        format!("non-vanilla bundle id {id}")
                    })?;
                let out = safe_join(
                    &base,
                    &format!("{path}.json"),
                )
                .ok_or_else(|| {
                    format!("unsafe bundle id {id}")
                })?;
                write_atomic(&out, text.as_bytes())?;
            }
        }
        // Marker last: its presence means a complete tree.
        write_atomic(
            &staging.join(STOCK_LOOT_MARKER),
            format!("{digest}\n").as_bytes(),
        )
    })();
    if let Err(e) = build {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    if root.exists() {
        std::fs::rename(&root, &old).map_err(|e| {
            format!("swap {}: {e}", root.display())
        })?;
    }
    if let Err(e) = std::fs::rename(&staging, &root) {
        // Put the previous tree back rather than leave
        // the loader pointing at a missing root.
        if old.exists() {
            let _ = std::fs::rename(&old, &root);
        }
        return Err(format!("install {}: {e}", root.display()));
    }
    if old.exists() {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(Some(root))
}

fn host_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    ALLOWED_HOSTS.contains(&host)
}

/// HTTP agent for every fetch leg: redirects are refused
/// (a redirect could leave the allowed Mojang/GitHub hosts
/// after the URL check), and timeouts are connect/idle-read
/// only -- no overall deadline, so the 62 MB jar can finish
/// on a slow link instead of failing mode 2 every start.
fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(std::time::Duration::from_secs(30))
        .timeout_read(std::time::Duration::from_secs(60))
        .build()
}

fn get_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    if !host_allowed(url) {
        return Err(format!("refusing non-Mojang host: {url}"));
    }
    let resp = http_agent()
        .get(url)
        .call()
        .map_err(|e| format!("download {url}: {e}"))?;
    read_capped(resp.into_reader(), max_bytes, url)
}

/// Read at most `max_bytes`; one byte more is an error, so
/// a substituted/compromised endpoint cannot exhaust memory
/// before the sha pins get a chance to refuse it.
fn read_capped(
    reader: impl Read,
    max_bytes: u64,
    what: &str,
) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read {what}: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err(format!(
            "{what} exceeds {max_bytes} bytes; refusing it"
        ));
    }
    Ok(buf)
}

/// Resolve the pinned jar URL through Mojang's manifest,
/// refusing any entry whose sha1/size differ from the pins.
fn pinned_jar_url() -> Result<String, String> {
    let manifest: serde_json::Value = serde_json::from_slice(
        &get_bytes(MANIFEST_URL, 8 * 1024 * 1024)?,
    )
    .map_err(|e| format!("version manifest: {e}"))?;
    let entry = manifest["versions"]
        .as_array()
        .and_then(|vs| {
            vs.iter().find(|v| v["id"] == BUNDLE_VERSION)
        })
        .ok_or_else(|| {
            format!("version {BUNDLE_VERSION} not in manifest")
        })?;
    let version_url = entry["url"]
        .as_str()
        .ok_or("manifest entry has no url")?;
    let version: serde_json::Value = serde_json::from_slice(
        &get_bytes(version_url, 8 * 1024 * 1024)?,
    )
    .map_err(|e| format!("version json: {e}"))?;
    let server = &version["downloads"]["server"];
    let (url, sha1, size) = (
        server["url"].as_str().unwrap_or(""),
        server["sha1"].as_str().unwrap_or(""),
        server["size"].as_u64().unwrap_or(0),
    );
    if sha1 != SERVER_JAR_SHA1 || size != SERVER_JAR_SIZE {
        return Err(format!(
            "manifest jar pin mismatch (sha1 {sha1}, size \
             {size}); refusing download"
        ));
    }
    if !host_allowed(url) {
        return Err(format!("refusing non-Mojang jar host: {url}"));
    }
    Ok(url.to_string())
}

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::Digest;
    sha1::Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Download (once, verified) and convert. The jar is cached
/// under `<data_dir>/.vanilla-bundle/` so a partial convert
/// never re-downloads; everything stays local and out of
/// the repo.
fn fetch_and_convert(
    data_dir: &Path,
    bundle_dir: &Path,
    resources_dir: &Path,
) -> Result<(), String> {
    let cache = data_dir.join(".velors/cache");
    std::fs::create_dir_all(&cache)
        .map_err(|e| format!("create {}: {e}", cache.display()))?;
    // Legs already done are skipped, so a partial bundle
    // (e.g. no JVM for the reports) retries cheaply on the
    // next start instead of re-converting everything, and
    // a bundle missing only the Geyser tables never
    // re-downloads the Mojang jar.
    // Same readiness bar as the completeness probe:
    // a `{}` loot/predicate/tag map re-runs convert
    // instead of being kept as a finished leg.
    let need_convert = BUNDLE_MAPS
        .iter()
        .any(|(name, _)| !bundle_map_ready(bundle_dir, name))
        || !structure_ready(bundle_dir);
    // Every output a leg writes is part of its retry
    // condition: a deleted `block_flags.json` or
    // `geyser_items.json` beside an otherwise complete
    // bundle must regenerate, not strand mode 3 forever.
    let need_geyser = !file_starts_with(
        &bundle_dir.join("geyser_block_mapping.json"),
        b'[',
    ) || !file_starts_with(
        &bundle_dir.join("geyser_biomes.json"),
        b'{',
    ) || !file_starts_with(
        &bundle_dir.join("geyser_items.json"),
        b'{',
    );
    let need_datagen =
        !file_starts_with(&resources_dir.join("facts.json"), b'{')
            || !file_starts_with(
                &bundle_dir.join("block_flags.json"),
                b'[',
            )
            || !biome_parameters_ready(bundle_dir);
    // Exporter legs (runtime-only tables; see
    // STRUCTURE_BLOCKS_FILE / VELORS_RESOURCE_LEGS):
    // structure transforms plus the three Velors
    // resources no datapack/report carries.
    let exporter_needs = ExporterNeeds {
        structure_blocks: !structure_blocks_ready(
            bundle_dir,
            resources_dir,
        ),
        block_behaviours: !velors_resource_ready(
            resources_dir,
            "block-behaviours.json",
        ),
        gameplay_facts: !velors_resource_ready(
            resources_dir,
            "gameplay-facts.json",
        ),
        cached_collision: !velors_resource_ready(
            resources_dir,
            "cached-collision.nbt",
        ),
    };
    let need_exporters = exporter_needs.any();
    // `block-tags.json` is the converted block-tag map
    // under the resources name (byte-identical shape the
    // bridge reads): no JVM, and no jar either when the
    // map is already beside the server.
    let need_block_tags =
        !velors_resource_ready(resources_dir, "block-tags.json");
    // Legs are independent: no JVM (datagen/exporter legs)
    // must not starve the Geyser tables or the datapack
    // convert, and a failed jar download must not either.
    // Every needed leg is attempted; the joined errors are
    // the mode-3 log reason, and legs that succeeded stay
    // done for the next start.
    let mut errors: Vec<String> = Vec::new();
    if need_convert || need_datagen || need_exporters {
        let jar_path =
            cache.join(format!("server-{BUNDLE_VERSION}.jar"));
        match load_or_download_jar(&jar_path) {
            Ok(jar) => {
                if need_convert {
                    crate::log_line(format!(
                        "[bundle] converting datapack from \
                         official jar {BUNDLE_VERSION} into \
                         bundle maps + structure templates"
                    ));
                    match convert_jar(&jar, bundle_dir) {
                        Ok(()) => crate::log_line(format!(
                            "[bundle] datapack convert done: \
                             {} maps + structure/ templates",
                            BUNDLE_MAPS.len()
                        )),
                        Err(e) => errors.push(e),
                    }
                }
                // Reports (registry facts + biome
                // parameters) exist only as data-generator
                // output; run the jar's own generator when
                // a JVM is present, else leave the bundle
                // honestly partial (mode 3 log names it).
                if need_datagen {
                    if let Err(e) = run_datagen(
                        &cache,
                        &jar_path,
                        bundle_dir,
                        resources_dir,
                    ) {
                        errors.push(e);
                    }
                }
                if need_exporters {
                    if let Err(e) = run_exporters(
                        &cache,
                        &jar,
                        bundle_dir,
                        resources_dir,
                        exporter_needs,
                    ) {
                        errors.push(e);
                    }
                }
            }
            Err(e) => errors.push(e),
        }
    }
    if need_block_tags {
        match install_block_tags(bundle_dir, resources_dir) {
            Ok(()) => crate::log_line(format!(
                "[bundle] velors-resources/block-tags.json \
                 installed from converted block_tags.json"
            )),
            Err(e) => errors.push(e),
        }
    }
    if need_geyser {
        crate::log_line(format!(
            "[bundle] fetching pinned GeyserMC mappings \
             (rev {GEYSER_MAPPINGS_REV})"
        ));
        match fetch_geyser_mappings(&cache, bundle_dir) {
            Ok(()) => crate::log_line(format!(
                "[bundle] Geyser mappings done: \
                 geyser_block_mapping.json, \
                 geyser_biomes.json, geyser_items.json"
            )),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Cached jar if it still verifies, else one streamed
/// download to a `.part` file (incremental sha1, hard size
/// cap at the pin), renamed into the cache only after
/// sha1+size match. A failed/interrupted download leaves
/// no jar behind to be mistaken for a good one.
fn load_or_download_jar(jar_path: &Path) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = std::fs::read(jar_path) {
        if bytes.len() as u64 == SERVER_JAR_SIZE
            && sha1_hex(&bytes) == SERVER_JAR_SHA1
        {
            crate::log_line(format!(
                "[bundle] official server jar {BUNDLE_VERSION} \
                 already cached locally; sha1 checksum ok"
            ));
            return Ok(bytes);
        }
    }
    crate::log_line(format!(
        "[bundle] downloading official Mojang server jar \
         {BUNDLE_VERSION} ({SERVER_JAR_SIZE} bytes, pinned \
         sha1) from piston-meta/piston-data"
    ));
    let url = pinned_jar_url()?;
    let resp = http_agent()
        .get(&url)
        .call()
        .map_err(|e| format!("download {url}: {e}"))?;
    let tmp = jar_path.with_extension("jar.part");
    let verified = (|| -> Result<(), String> {
        use sha1::Digest;
        let mut reader = resp.into_reader();
        let mut file = std::fs::File::create(&tmp)
            .map_err(|e| format!("cache jar: {e}"))?;
        let mut hasher = sha1::Sha1::new();
        let mut total: u64 = 0;
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = reader
                .read(&mut chunk)
                .map_err(|e| format!("read {url}: {e}"))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > SERVER_JAR_SIZE {
                return Err(
                    "downloaded jar exceeds pinned size; \
                     refusing it"
                        .to_string(),
                );
            }
            hasher.update(&chunk[..n]);
            file.write_all(&chunk[..n])
                .map_err(|e| format!("cache jar: {e}"))?;
        }
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if total != SERVER_JAR_SIZE || digest != SERVER_JAR_SHA1 {
            return Err(
                "downloaded jar failed sha1/size \
                 verification; refusing it"
                    .to_string(),
            );
        }
        file.flush().map_err(|e| format!("cache jar: {e}"))
    })();
    if let Err(e) = verified {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, jar_path)
        .map_err(|e| format!("cache jar: {e}"))?;
    crate::log_line(format!(
        "[bundle] jar download done; sha1/size checksum ok, \
         cached at {}",
        jar_path.display()
    ));
    std::fs::read(jar_path).map_err(|e| format!("read jar: {e}"))
}

/// Extract the datapack from the bundler jar's nested
/// server jar and write the bundle maps + structure
/// templates. Pure conversion of Mojang's own files; no
/// values invented, unknown shapes fail closed.
/// Datapack entries convert actually reads: the bundle
/// maps plus structure templates, nothing else.
fn bundle_entry_needed(name: &str) -> bool {
    if name.ends_with('/') {
        return false;
    }
    if name.starts_with("data/minecraft/structure/") {
        return true;
    }
    // Allocation-free: this runs for every entry in the
    // nested jar (~10k), so formatting every prefix per
    // entry was pure convert-time waste on Android.
    let Some(rest) = name.strip_prefix("data/minecraft/") else {
        return false;
    };
    rest.ends_with(".json")
        && BUNDLE_MAPS.iter().any(|(_, rel)| {
            rest.strip_prefix(rel)
                .is_some_and(|tail| tail.starts_with('/'))
        })
}

/// One consuming pass over the collected entries,
/// dispatched by prefix into the bundle map each belongs
/// to (slash-terminated, so `worldgen/structure/` never
/// swallows `worldgen/structure_set/`), plus the structure
/// templates as `(relative path, bytes)` in entry order.
/// Consuming the entries moves each JSON text into its map
/// instead of cloning it out of a borrowed entry list, so
/// convert holds one copy of the datapack text, not two --
/// on Android that duplicate was pure peak-memory waste.
/// Entries matching no map and no structure tree are
/// ignored, exactly as the borrowed dispatch ignored them;
/// a duplicate identifier keeps the later entry.
fn split_bundle_entries(
    entries: Vec<(String, Vec<u8>)>,
) -> Result<
    (
        Vec<BTreeMap<String, String>>,
        Vec<(String, Vec<u8>)>,
    ),
    String,
> {
    let mut maps: Vec<BTreeMap<String, String>> =
        BUNDLE_MAPS.iter().map(|_| BTreeMap::new()).collect();
    let mut structures: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, buf) in entries {
        if let Some(rest) =
            name.strip_prefix("data/minecraft/structure/")
        {
            structures.push((rest.to_string(), buf));
            continue;
        }
        let Some(rest) = name.strip_prefix("data/minecraft/")
        else {
            continue;
        };
        let Some((idx, stem)) =
            BUNDLE_MAPS.iter().enumerate().find_map(
                |(idx, (_, rel))| {
                    rest.strip_prefix(rel)
                        .and_then(|tail| {
                            tail.strip_prefix('/')
                        })
                        .and_then(|tail| {
                            tail.strip_suffix(".json")
                        })
                        .map(|stem| (idx, stem))
                },
            )
        else {
            continue;
        };
        let text = String::from_utf8(buf)
            .map_err(|_| format!("{name} is not UTF-8"))?;
        let id = format!("minecraft:{stem}");
        // Fail loud here, before any map is written,
        // rather than convert writing a map whose ids
        // its own loaders refuse (a re-convert loop) or
        // materialize cannot place (see
        // `valid_bundle_id`).
        if !valid_bundle_id(&id) {
            return Err(format!(
                "datapack entry {name} has an unusable \
                 bundle id {id}; refusing partial convert"
            ));
        }
        maps[idx].insert(id, text);
    }
    Ok((maps, structures))
}

fn convert_jar(jar: &[u8], bundle_dir: &Path) -> Result<(), String> {
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(jar))
        .map_err(|e| format!("open server jar: {e}"))?;
    let inner_name = format!(
        "META-INF/versions/{BUNDLE_VERSION}/server-{BUNDLE_VERSION}.jar"
    );
    // Exact bundler path first; fall back to any nested
    // version jar so a bundler layout tweak in a future
    // pin bump fails only if there is truly none.
    let inner_name = if outer.by_name(&inner_name).is_ok() {
        inner_name
    } else {
        (0..outer.len())
            .filter_map(|i| {
                outer.by_index(i).ok().map(|f| f.name().to_string())
            })
            .find(|n| {
                n.starts_with("META-INF/versions/")
                    && n.ends_with(".jar")
            })
            .ok_or("nested server jar not found")?
    };
    let mut inner_bytes = Vec::new();
    outer
        .by_name(&inner_name)
        .map_err(|e| format!("nested server jar: {e}"))?
        .read_to_end(&mut inner_bytes)
        .map_err(|e| format!("read nested jar: {e}"))?;
    let mut inner =
        zip::ZipArchive::new(std::io::Cursor::new(inner_bytes))
            .map_err(|e| format!("open nested jar: {e}"))?;
    std::fs::create_dir_all(bundle_dir).map_err(|e| {
        format!("create {}: {e}", bundle_dir.display())
    })?;
    // Collect only the datapack entries the bundle reads
    // first (zip borrow rules), then write maps. The rest
    // of the datapack (advancements, recipes, and the
    // tag registries no loader reads; most of its
    // ~9.9k entries) is never
    // decompressed into memory -- on Android that is the
    // difference between a convert and an OOM kill.
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total: u64 = 0;
    for i in 0..inner.len() {
        let mut file = inner
            .by_index(i)
            .map_err(|e| format!("jar entry {i}: {e}"))?;
        let name = file.name().to_string();
        if bundle_entry_needed(&name) {
            // Decompression caps: the jar is sha1-pinned,
            // but a future pin bump must not turn convert
            // into an unbounded allocation.
            total += file.size();
            if file.size() > 64 * 1024 * 1024
                || total > 512 * 1024 * 1024
            {
                return Err(format!(
                    "datapack entry {name} too large; refusing"
                ));
            }
            // The declared size is already capped above;
            // reserving it avoids repeated realloc copies
            // while a large JSON entry decompresses.
            let mut buf =
                Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut buf)
                .map_err(|e| format!("read {name}: {e}"))?;
            entries.push((name, buf));
        }
    }
    let (maps, structures) = split_bundle_entries(entries)?;
    // Every bundle map coming out empty means the
    // datapack layout moved; fail closed instead of
    // writing a `{}`. Pinned 26.3 carries entries in
    // every `BUNDLE_MAPS` directory (feature_tags has
    // its one can_spawn_from_bone_meal tag under
    // tags/worldgen/feature; the loot-support legs
    // carry predicates and every tag registry), so an
    // empty map is never a valid bundle. No hand-kept
    // required subset: that list drifted and omitted
    // fluid_tags, whose `{}` the probe refuses, so
    // convert re-ran on every start without ever
    // naming the leg, while the omitted decoration
    // maps' `{}` passed the probe as a silently
    // partial "complete" bundle.
    // Validate every map and structure path before
    // writing anything: checking inside the write
    // loop overwrote the earlier maps first, so a
    // layout change left a mixed old/new bundle the
    // probe could still call complete.
    for ((_, rel), map) in BUNDLE_MAPS.iter().zip(&maps) {
        if map.is_empty() {
            return Err(format!(
                "datapack has no {rel} entries; bundle \
                 layout changed, refusing partial convert"
            ));
        }
    }
    // Same bar for the templates: no structure entries
    // would leave `structure_ready` false forever, so
    // convert re-ran on every start instead of naming
    // the missing leg once.
    if structures.is_empty() {
        return Err(
            "datapack has no structure entries; bundle \
             layout changed, refusing partial convert"
                .to_string(),
        );
    }
    // Structure templates (NBT) keep their datapack paths
    // under their namespace: the consumer
    // (`StructureResources`) resolves a template id
    // `minecraft:<path>` to `structure/minecraft/<path>.nbt`,
    // so writing `structure/<path>` (the old layout) left
    // every template unfindable.
    let structure_outs: Vec<PathBuf> = structures
        .iter()
        .map(|(rest, _)| {
            safe_join(
                &bundle_dir.join("structure").join("minecraft"),
                rest,
            )
                .ok_or_else(|| {
                    format!(
                        "unsafe structure path \
                         data/minecraft/structure/{rest}"
                    )
                })
        })
        .collect::<Result<_, _>>()?;
    for ((map_name, _), map) in BUNDLE_MAPS.iter().zip(&maps) {
        let out = bundle_dir.join(format!("{map_name}.json"));
        write_atomic(
            &out,
            serde_json::to_string(&map)
                .map_err(|e| e.to_string())?
                .as_bytes(),
        )?;
    }
    for ((_, buf), out) in structures.iter().zip(&structure_outs) {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| e.to_string())?;
        }
        write_atomic(out, buf)?;
    }
    Ok(())
}

/// Join a datapack-relative path under `base`, refusing
/// absolute paths and `..` escapes (zip entries are data,
/// never a licence to write outside the bundle dir).
fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    for part in rel.split('/') {
        // Backslash/colon too: on Windows `..\..\x` is a
        // traversal and `C:x` a drive-relative path, even
        // though neither contains a `/` segment above.
        // `unsafe_path_segment` also refuses the segments
        // Windows strips or forbids (`.. `, `a.`, `<`...),
        // which would escape or alias under `base` there
        // while looking like plain names here.
        if unsafe_path_segment(part) {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// Write via a sibling `.part` file + rename, so an
/// interrupted convert never leaves a truncated file the
/// completeness probe could mistake for a finished one.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    // Append, never replace the extension: `a.nbt` and
    // `a.json` in one directory must not share a tmp file.
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    tmp_name.push(".part");
    let tmp = path.with_file_name(tmp_name);
    // Never write through a pre-existing `.part`: a
    // symlink planted in a copied bundle would be
    // followed, clobbering its target outside the bundle
    // and leaving `path` itself a symlink, and a FIFO
    // there would block startup on open (the hang
    // `file_starts_with` already refuses). Unlink the
    // stale/planted entry itself (never its target),
    // then `create_new`, so anything recreated in the
    // gap fails closed instead of being followed.
    match std::fs::symlink_metadata(&tmp) {
        Ok(meta) if meta.is_dir() => {
            return Err(format!(
                "write {}: {} is a directory",
                path.display(),
                tmp.display()
            ));
        }
        Ok(_) => std::fs::remove_file(&tmp).map_err(|e| {
            format!("write {}: {e}", path.display())
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "write {}: {e}",
                path.display()
            ));
        }
    }
    let done = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write {}: {e}", path.display()));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Download the pinned GeyserMC mappings (MIT, attribution
/// in README/PROVENANCE/NOTICE), verify sha256 per file,
/// and convert `blocks.nbt` (gzip NBT: one entry per Java
/// block state id, in registry order) into
/// `geyser_block_mapping.json`: a JSON array indexed by
/// Java state id of `{bedrock_identifier, state}` --
/// exactly Geyser's own shape, no values invented. The
/// biome/item tables are kept beside it verbatim.
fn fetch_geyser_mappings(
    cache: &Path,
    bundle_dir: &Path,
) -> Result<(), String> {
    let dir = cache.join("geyser-mappings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, pin) in GEYSER_FILES {
        let path = dir.join(name);
        let ok = std::fs::read(&path)
            .is_ok_and(|b| sha256_hex(&b) == pin);
        if !ok {
            let url = format!(
                "https://raw.githubusercontent.com/GeyserMC/mappings/{GEYSER_MAPPINGS_REV}/{name}"
            );
            let resp = http_agent()
                .get(&url)
                .call()
                .map_err(|e| format!("download {url}: {e}"))?;
            let buf = read_capped(
                resp.into_reader(),
                64 * 1024 * 1024,
                &url,
            )?;
            if sha256_hex(&buf) != pin {
                return Err(format!(
                    "{name} failed sha256 verification; refusing it"
                ));
            }
            write_atomic(&path, &buf)?;
        }
    }
    let gz = std::fs::read(dir.join("blocks.nbt"))
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut raw)
        .map_err(|e| format!("blocks.nbt gunzip: {e}"))?;
    let (named, _) = velors_core::nbt::read_named(
        &raw,
        velors_core::nbt::Limits::default(),
    )
    .map_err(|e| format!("blocks.nbt parse: {e:?}"))?;
    let entries = match named.tag.get("bedrock_mappings") {
        Some(velors_core::nbt::Tag::List(list)) => list,
        _ => return Err("blocks.nbt has no bedrock_mappings".into()),
    };
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut obj = serde_json::Map::new();
        if let Some(velors_core::nbt::Tag::String(name)) =
            entry.get("bedrock_identifier")
        {
            obj.insert(
                "bedrock_identifier".into(),
                serde_json::Value::String(name.to_string_lossy()),
            );
        }
        if let Some(state) = entry.get("state") {
            obj.insert("state".into(), tag_to_json(state));
        }
        out.push(serde_json::Value::Object(obj));
    }
    write_json(
        &bundle_dir.join("geyser_block_mapping.json"),
        &serde_json::Value::Array(out),
    )?;
    for name in ["biomes.json", "items.json"] {
        let bytes = std::fs::read(dir.join(name))
            .map_err(|e| e.to_string())?;
        write_atomic(&bundle_dir.join(format!("geyser_{name}")), &bytes)?;
    }
    Ok(())
}

fn tag_to_json(tag: &velors_core::nbt::Tag) -> serde_json::Value {
    use velors_core::nbt::Tag;
    match tag {
        Tag::Byte(v) => serde_json::json!(*v),
        Tag::Short(v) => serde_json::json!(*v),
        Tag::Int(v) => serde_json::json!(*v),
        Tag::Long(v) => serde_json::json!(*v),
        // Float/Double hold IEEE bit patterns in
        // velors-core's Tag, not the values themselves.
        Tag::Float(bits) => {
            serde_json::json!(f32::from_bits(*bits))
        }
        Tag::Double(bits) => {
            serde_json::json!(f64::from_bits(*bits))
        }
        Tag::ByteArray(v) => serde_json::json!(v),
        Tag::IntArray(v) => serde_json::json!(v),
        Tag::LongArray(v) => serde_json::json!(v),
        Tag::String(v) => {
            serde_json::Value::String(v.to_string_lossy())
        }
        Tag::List(list) => serde_json::Value::Array(
            list.iter().map(tag_to_json).collect(),
        ),
        Tag::Compound(map) => serde_json::Value::Object(
            map.iter()
                .map(|(k, v)| {
                    (k.to_string_lossy(), tag_to_json(v))
                })
                .collect(),
        ),
        _ => serde_json::Value::Null,
    }
}

/// Locate a JDK/JRE tool (`java` / `javac`): `JAVA_HOME`
/// first, then the bare name on `PATH`. Windows tools
/// carry `.exe`; the bare name resolves there too, but a
/// `JAVA_HOME` path must name the real file.
fn java_tool(name: &str) -> PathBuf {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let bin = PathBuf::from(home).join("bin");
        for candidate in [bin.join(name), bin.join(format!("{name}.exe"))] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

/// Run the jar's own data generator (needs a JVM) and turn
/// its reports into `facts.json`, `block_flags.json`, the
/// biome-parameter tables, and the merged `items.json`
/// component report. No JVM = honest partial bundle; the
/// caller logs mode 3.
fn run_datagen(
    cache: &Path,
    jar_path: &Path,
    bundle_dir: &Path,
    resources_dir: &Path,
) -> Result<(), String> {
    let java = java_tool("java");
    crate::log_line(format!(
        "[bundle] running official data generator (JVM) for \
         facts.json + block_flags.json + biome_parameters/ \
         + items.json"
    ));
    let out = cache.join("datagen-out");
    let status = std::process::Command::new(&java)
        .arg("-DbundlerMainClass=net.minecraft.data.Main")
        .arg("-jar")
        .arg(jar_path)
        .args(["--all", "--output"])
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => {
            return Err(format!(
                "data generator exited with {s}; bundle \
                 partial (facts.json/block_flags.json/\
                 biome_parameters missing)"
            ))
        }
        Err(e) => {
            return Err(format!(
                "no JVM available for data-generator \
                 reports ({e}); install a JDK 25 or copy a \
                 complete bundle beside the server; bundle \
                 partial (facts.json/block_flags.json/\
                 biome_parameters missing)"
            ))
        }
    }
    let blocks: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out.join("reports/blocks.json"))
            .map_err(|e| format!("blocks report: {e}"))?,
    )
    .map_err(|e| format!("blocks report: {e}"))?;
    let mut rows: Vec<(u64, serde_json::Value)> = Vec::new();
    let mut defaults = BTreeMap::new();
    let obj = blocks
        .as_object()
        .ok_or("blocks report is not an object")?;
    for (name, info) in obj {
        for state in info["states"].as_array().into_iter().flatten()
        {
            let id = state["id"].as_u64().ok_or("state id")?;
            let props = state
                .get("properties")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            let air = matches!(
                name.as_str(),
                "minecraft:air"
                    | "minecraft:cave_air"
                    | "minecraft:void_air"
            );
            let fluid = matches!(
                name.as_str(),
                "minecraft:water" | "minecraft:lava"
            ) || props["waterlogged"] == "true";
            if state["default"] == true {
                defaults.insert(name.clone(), id);
            }
            rows.push((
                id,
                serde_json::json!([
                    name,
                    air,
                    fluid,
                    "",
                    {"id": name, "properties": props}
                ]),
            ));
        }
    }
    rows.sort_by_key(|(id, _)| *id);
    if rows.iter().enumerate().any(|(i, (id, _))| *id != i as u64)
    {
        return Err(
            "blocks report state ids are not contiguous; \
             refusing registry"
                .to_string(),
        );
    }
    let state_count = rows.len();
    let flags: Vec<serde_json::Value> = rows
        .iter()
        .map(|(_, r)| serde_json::json!([r[1], r[2]]))
        .collect();
    let facts = serde_json::json!({
        "states": rows.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
        "defaults": defaults,
    });
    std::fs::create_dir_all(resources_dir)
        .map_err(|e| e.to_string())?;
    write_json(&resources_dir.join("facts.json"), &facts)?;
    write_json(
        &bundle_dir.join("block_flags.json"),
        &serde_json::Value::Array(flags),
    )?;
    let params_src =
        out.join("reports/biome_parameters/minecraft");
    let params_dst = bundle_dir.join("biome_parameters");
    std::fs::create_dir_all(&params_dst)
        .map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(&params_src)
        .map_err(|e| format!("biome parameters: {e}"))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let bytes = std::fs::read(entry.path())
            .map_err(|e| e.to_string())?;
        write_atomic(&params_dst.join(entry.file_name()), &bytes)?;
    }
    // `items.json`: merge the per-item component reports
    // (`reports/minecraft/components/item/<item>.json`)
    // into the identifier -> components map the Velors
    // item-defaults codec reads. Opportunistic leg (no
    // production consumer today; see
    // VELORS_RESOURCE_LEGS): a missing report tree is
    // logged, never fatal to the datagen leg.
    match merge_item_components(&out, resources_dir) {
        Ok(count) => crate::log_line(format!(
            "[bundle] velors-resources/items.json merged \
             from data-generator reports ({count} items)"
        )),
        Err(e) => crate::log_line(format!(
            "[bundle] items.json not produced ({e}); no \
             production consumer reads it today"
        )),
    }
    crate::log_line(format!(
        "[bundle] data generator done: facts.json \
         ({state_count} states) + block_flags.json + \
         biome_parameters/"
    ));
    Ok(())
}

/// Merge `reports/minecraft/components/item/*.json` into
/// `<resources>/items.json` (`minecraft:<stem>` ->
/// component object), the shape
/// `velors_world::item_defaults::read` decodes.
fn merge_item_components(
    datagen_out: &Path,
    resources_dir: &Path,
) -> Result<usize, String> {
    let src = datagen_out.join("reports/minecraft/components/item");
    let mut items = BTreeMap::new();
    for entry in std::fs::read_dir(&src)
        .map_err(|e| format!("item components: {e}"))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("item component file name")?;
        let value: serde_json::Value = serde_json::from_slice(
            &std::fs::read(&path).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("item component {stem}: {e}"))?;
        if !value.is_object() {
            return Err(format!(
                "item component {stem} is not an object"
            ));
        }
        items.insert(format!("minecraft:{stem}"), value);
    }
    if items.is_empty() {
        return Err("no item component reports".to_string());
    }
    let count = items.len();
    write_json(
        &resources_dir.join("items.json"),
        &serde_json::Value::Object(items.into_iter().collect()),
    )?;
    Ok(count)
}

/// Install `velors-resources/block-tags.json` from the
/// converted bundle `block_tags.json` map: identical
/// identifier -> tag-JSON-text shape, so this is a local
/// copy of already-fetched data, no JVM and (when the map
/// is present) no network.
fn install_block_tags(
    bundle_dir: &Path,
    resources_dir: &Path,
) -> Result<(), String> {
    let map = load_tag_map(bundle_dir, "block_tags.json")
        .map_err(|e| format!("block-tags leg: {e}"))?;
    std::fs::create_dir_all(resources_dir)
        .map_err(|e| e.to_string())?;
    write_atomic(
        &resources_dir.join("block-tags.json"),
        serde_json::to_string(&map)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
}

/// Which exporter legs are missing this start. Each leg
/// is produced by one shipped exporter source (below)
/// run against the downloaded official jar.
#[derive(Debug, Clone, Copy, Default)]
struct ExporterNeeds {
    structure_blocks: bool,
    block_behaviours: bool,
    gameplay_facts: bool,
    cached_collision: bool,
}

impl ExporterNeeds {
    fn any(self) -> bool {
        self.structure_blocks
            || self.block_behaviours
            || self.gameplay_facts
            || self.cached_collision
    }

    fn names(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.structure_blocks {
            names.push(STRUCTURE_BLOCKS_FILE);
        }
        if self.block_behaviours {
            names.push("block-behaviours.json");
        }
        if self.gameplay_facts {
            names.push("gameplay-facts.json");
        }
        if self.cached_collision {
            names.push("cached-collision.nbt");
        }
        names
    }
}

/// Exporter sources shipped with velors (our own code,
/// not Mojang data): compiled in the local cache against
/// the downloaded jar at install time, exactly like the
/// bundle itself is fetched, never vendored outputs.
/// `(cache-relative source path, main class, source)`.
const EXPORTER_SOURCES: [(&str, &str, &str); 4] = [
    (
        "StructureBlocksExporter.java",
        "StructureBlocksExporter",
        include_str!("bundle_exporters/StructureBlocksExporter.java"),
    ),
    (
        "dev/velorslab/parity/VanillaBlockBehaviourExporter.java",
        "dev.velorslab.parity.VanillaBlockBehaviourExporter",
        include_str!(
            "bundle_exporters/VanillaBlockBehaviourExporter.java"
        ),
    ),
    (
        "dev/velorslab/parity/VanillaGameplayFactsExporter.java",
        "dev.velorslab.parity.VanillaGameplayFactsExporter",
        include_str!(
            "bundle_exporters/VanillaGameplayFactsExporter.java"
        ),
    ),
    (
        "dev/velorslab/parity/VanillaCollisionOracle.java",
        "dev.velorslab.parity.VanillaCollisionOracle",
        include_str!("bundle_exporters/VanillaCollisionOracle.java"),
    ),
];

/// Extract the bundler jar's nested server jar + library
/// jars into the cache and return the classpath naming
/// them: the exact jars Mojang's bundler would unpack,
/// kept local under the data dir. Already-extracted jars
/// of the right size are reused.
fn bundler_classpath(
    cache: &Path,
    jar: &[u8],
) -> Result<String, String> {
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(jar))
        .map_err(|e| format!("open server jar: {e}"))?;
    let root = cache.join("bundler");
    let mut jars: Vec<PathBuf> = Vec::new();
    for i in 0..outer.len() {
        let mut file = outer
            .by_index(i)
            .map_err(|e| format!("jar entry {i}: {e}"))?;
        let name = file.name().to_string();
        let Some(rel) = name.strip_prefix("META-INF/") else {
            continue;
        };
        let wanted = (rel.starts_with("versions/")
            || rel.starts_with("libraries/"))
            && rel.ends_with(".jar");
        if !wanted {
            continue;
        }
        let out = safe_join(&root, rel)
            .ok_or_else(|| format!("unsafe bundler path {name}"))?;
        let size = file.size();
        if !out
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == size)
        {
            let mut bytes = Vec::with_capacity(size as usize);
            file.read_to_end(&mut bytes)
                .map_err(|e| format!("read {name}: {e}"))?;
            write_atomic(&out, &bytes)?;
        }
        jars.push(out);
    }
    if jars.is_empty() {
        return Err(
            "bundler jar carries no nested server/library \
             jars; exporter legs cannot run"
                .to_string(),
        );
    }
    // Nested server jar first, libraries after: the same
    // order Mojang's bundler classpath uses.
    jars.sort_by_key(|p| {
        !p.to_string_lossy().contains("versions")
    });
    let separator = if cfg!(windows) { ";" } else { ":" };
    Ok(jars
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(separator))
}

/// Run one exporter main class, capturing output; a
/// non-zero exit is an error naming the leg and the
/// exporter's own last words, never a silent partial.
fn run_exporter(
    java: &Path,
    classpath: &str,
    main_class: &str,
    args: &[&Path],
    leg: &str,
) -> Result<(), String> {
    crate::log_line(format!("[bundle] exporter leg {leg}: running {main_class}"));
    let output = std::process::Command::new(java)
        .arg("-Xmx1g")
        .arg("-Dvelors.prepare.reuse=true")
        .arg("-cp")
        .arg(classpath)
        .arg(main_class)
        .args(args)
        .output()
        .map_err(|e| format!("exporter {leg}: spawn JVM: {e}"))?;
    if !output.status.success() {
        let tail = String::from_utf8_lossy(&output.stderr);
        let tail: String = tail
            .lines()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!(
            "exporter {leg} exited with {}: {tail}",
            output.status
        ));
    }
    Ok(())
}

/// Validate + install one exporter output: the staging
/// file must pass the leg's full validation before it
/// replaces anything beside the server.
fn install_exporter_output(
    staging: &Path,
    destination: &Path,
    leg: &str,
    validate: impl Fn(&[u8]) -> Result<String, String>,
) -> Result<(), String> {
    let bytes = std::fs::read(staging)
        .map_err(|e| format!("exporter {leg} output: {e}"))?;
    let summary = validate(&bytes)?;
    write_atomic(destination, &bytes)?;
    crate::log_line(format!("[bundle] exporter leg {leg} done: {summary}"));
    Ok(())
}

/// Produce the missing exporter legs from the downloaded
/// jar. Needs a JDK: `javac` compiles the shipped
/// exporter sources in the cache, `java` runs them
/// against the bundler classpath. No JDK (or JRE only)
/// is a named error and the bundle stays partial; the
/// datapack/datagen/Geyser legs are unaffected.
fn run_exporters(
    cache: &Path,
    jar: &[u8],
    bundle_dir: &Path,
    resources_dir: &Path,
    needs: ExporterNeeds,
) -> Result<(), String> {
    let java = java_tool("java");
    let javac = java_tool("javac");
    // Probe both tools before extracting anything: a
    // JRE-only install must fail with the exact remedy,
    // not halfway through a leg.
    for (tool, name) in [(&java, "java"), (&javac, "javac")] {
        let probe = std::process::Command::new(tool)
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if !probe.is_ok_and(|s| s.success()) {
            return Err(format!(
                "no JDK available for exporter legs {} \
                 ({name} not runnable); install a JDK 25 \
                 or copy a complete bundle beside the \
                 server; bundle partial",
                needs.names().join(", ")
            ));
        }
    }
    crate::log_line(format!(
        "[bundle] exporter legs {}: compiling shipped \
         exporter sources against official jar {BUNDLE_VERSION}",
        needs.names().join(", ")
    ));
    let classpath = bundler_classpath(cache, jar)?;
    let src_root = cache.join("exporters/src");
    let class_root = cache.join("exporters/classes");
    std::fs::create_dir_all(&class_root)
        .map_err(|e| e.to_string())?;
    let mut sources: Vec<PathBuf> = Vec::new();
    for (rel, _, source) in EXPORTER_SOURCES {
        let path = src_root.join(rel);
        write_atomic(&path, source.as_bytes())?;
        sources.push(path);
    }
    let compile = std::process::Command::new(&javac)
        .arg("-cp")
        .arg(&classpath)
        .arg("-d")
        .arg(&class_root)
        .args(&sources)
        .output()
        .map_err(|e| format!("exporter compile: spawn javac: {e}"))?;
    if !compile.status.success() {
        let tail = String::from_utf8_lossy(&compile.stderr);
        return Err(format!(
            "exporter compile failed ({}): {}",
            compile.status,
            tail.lines().take(5).collect::<Vec<_>>().join(" | ")
        ));
    }
    let separator = if cfg!(windows) { ";" } else { ":" };
    let run_classpath =
        format!("{}{separator}{classpath}", class_root.display());
    let out_root = cache.join("exporters/out");
    std::fs::create_dir_all(&out_root).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(resources_dir)
        .map_err(|e| e.to_string())?;
    let registry_states = registry_state_count(bundle_dir);
    let mut errors: Vec<String> = Vec::new();
    // Each leg independent: one exporter failing must not
    // starve the others; successes stay installed.
    if needs.structure_blocks {
        let staging = out_root.join("structure-blocks.json");
        let leg = STRUCTURE_BLOCKS_FILE;
        let done = run_exporter(
            &java,
            &run_classpath,
            "StructureBlocksExporter",
            &[&staging],
            leg,
        )
        .and_then(|()| {
            install_exporter_output(
                &staging,
                &bundle_dir.join(STRUCTURE_BLOCKS_FILE),
                leg,
                |bytes| {
                    validate_structure_blocks(bytes, registry_states)
                        .map(|n| {
                            format!(
                                "rotate/mirror/full_block \
                                 tables for {n} states"
                            )
                        })
                },
            )
        });
        if let Err(e) = done {
            errors.push(e);
        }
    }
    if needs.block_behaviours {
        let staging = out_root.join("block-behaviours.json");
        let leg = "block-behaviours.json";
        let done = run_exporter(
            &java,
            &run_classpath,
            "dev.velorslab.parity.VanillaBlockBehaviourExporter",
            &[&staging],
            leg,
        )
        .and_then(|()| {
            install_exporter_output(
                &staging,
                &resources_dir.join(leg),
                leg,
                |bytes| validate_block_behaviours(bytes, registry_states),
            )
        });
        if let Err(e) = done {
            errors.push(e);
        }
    }
    if needs.gameplay_facts {
        let staging = out_root.join("gameplay-facts.json");
        let leg = "gameplay-facts.json";
        let done = run_exporter(
            &java,
            &run_classpath,
            "dev.velorslab.parity.VanillaGameplayFactsExporter",
            &[&staging],
            leg,
        )
        .and_then(|()| {
            install_exporter_output(
                &staging,
                &resources_dir.join(leg),
                leg,
                |bytes| validate_gameplay_facts(bytes, registry_states),
            )
        });
        if let Err(e) = done {
            errors.push(e);
        }
    }
    if needs.cached_collision {
        // The collision exporter writes a directory:
        // `cached-collision.nbt` plus a registry table the
        // bridge does not read (kept in the cache only).
        let staging_dir = out_root.join("collision");
        let leg = "cached-collision.nbt";
        let done = std::fs::create_dir_all(&staging_dir)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                run_exporter(
                    &java,
                    &run_classpath,
                    "dev.velorslab.parity.VanillaCollisionOracle",
                    &[Path::new("generate"), &staging_dir],
                    leg,
                )
            })
            .and_then(|()| {
                install_exporter_output(
                    &staging_dir.join(leg),
                    &resources_dir.join(leg),
                    leg,
                    |bytes| {
                        validate_cached_collision(
                            bytes,
                            registry_states,
                        )
                    },
                )
            });
        if let Err(e) = done {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Full production-time validation of
/// `block-behaviours.json` against the bridge loader's
/// bar: block/state tables present, state rows covering
/// the registry, fluid registry present.
fn validate_block_behaviours(
    bytes: &[u8],
    registry_states: Option<usize>,
) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("block-behaviours.json: {e}"))?;
    let blocks = value["blocks"].as_array().ok_or(
        "block-behaviours.json: missing blocks table",
    )?;
    let states = value["states"].as_array().ok_or(
        "block-behaviours.json: missing states table",
    )?;
    if blocks.is_empty() || states.is_empty() {
        return Err(
            "block-behaviours.json: empty blocks/states table"
                .to_string(),
        );
    }
    if let Some(want) = registry_states {
        if states.len() != want {
            return Err(format!(
                "block-behaviours.json: {} state rows, \
                 registry has {want}",
                states.len()
            ));
        }
    }
    if value["fluids"].as_array().is_none_or(|f| f.is_empty()) {
        return Err(
            "block-behaviours.json: missing fluid registry"
                .to_string(),
        );
    }
    // The bridge loader refuses a preparation whose fluid defaults
    // are not the registered defaults (not falling; flowing forms
    // at level 1). An exporter once wrote falling=true for every
    // fluid and the completeness probe still called the bundle
    // complete, so the java engine reported live and died on the
    // first chunk. Validate it here so such a bundle is a missing
    // leg to repair, never Present.
    let definitions = value["fluid_state_definitions"]
        .as_object()
        .ok_or_else(|| {
            "block-behaviours.json: missing fluid_state_definitions"
                .to_string()
        })?;
    for (id, definition) in definitions {
        let props = &definition["default"]["properties"];
        if props["falling"].as_str() == Some("true") {
            return Err(format!(
                "block-behaviours.json: fluid {id} default is falling"
            ));
        }
        if id.contains("flowing")
            && props["level"].as_str() != Some("1")
        {
            return Err(format!(
                "block-behaviours.json: fluid {id} default level is not 1"
            ));
        }
    }
    Ok(format!(
        "{} blocks, {} state rows",
        blocks.len(),
        states.len()
    ))
}

/// Full production-time validation of
/// `gameplay-facts.json`: one facts row per registry
/// state, ids dense from 0.
fn validate_gameplay_facts(
    bytes: &[u8],
    registry_states: Option<usize>,
) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("gameplay-facts.json: {e}"))?;
    let states = value["states"].as_array().ok_or(
        "gameplay-facts.json: missing states table",
    )?;
    if states.is_empty()
        || states.iter().enumerate().any(|(i, row)| {
            row["id"].as_u64() != Some(i as u64)
        })
    {
        return Err(
            "gameplay-facts.json: state ids are not dense \
             from 0"
                .to_string(),
        );
    }
    if let Some(want) = registry_states {
        if states.len() != want {
            return Err(format!(
                "gameplay-facts.json: {} state rows, \
                 registry has {want}",
                states.len()
            ));
        }
    }
    Ok(format!("{} state rows", states.len()))
}

/// Full production-time validation of
/// `cached-collision.nbt`: parses as the prepared table
/// the bridge opens, with a cached-shape row per state.
fn validate_cached_collision(
    bytes: &[u8],
    registry_states: Option<usize>,
) -> Result<String, String> {
    let (named, _) = velors_core::nbt::read_named(
        bytes,
        velors_core::nbt::Limits::tables(),
    )
    .map_err(|e| format!("cached-collision.nbt: {e:?}"))?;
    let states = match named.tag.get("states") {
        Some(velors_core::nbt::Tag::List(list)) => list.len(),
        _ => {
            return Err(
                "cached-collision.nbt: missing states table"
                    .to_string(),
            )
        }
    };
    let cached = match named.tag.get("cached_shapes") {
        Some(velors_core::nbt::Tag::IntArray(rows)) => rows.len(),
        _ => {
            return Err(
                "cached-collision.nbt: missing cached_shapes \
                 table"
                    .to_string(),
            )
        }
    };
    if states == 0 || cached != states {
        return Err(format!(
            "cached-collision.nbt: {cached} cached-shape \
             rows for {states} states"
        ));
    }
    if let Some(want) = registry_states {
        if states != want {
            return Err(format!(
                "cached-collision.nbt: {states} states, \
                 registry has {want}"
            ));
        }
    }
    Ok(format!("collision table for {states} states"))
}

fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    write_atomic(
        path,
        serde_json::to_string(value)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mojang_hosts_are_allowed() {
        assert!(host_allowed(
            "https://piston-data.mojang.com/v1/objects/x/server.jar"
        ));
        assert!(!host_allowed("https://example.com/server.jar"));
        assert!(!host_allowed(
            "http://piston-data.mojang.com/server.jar"
        ));
        // Userinfo/port/subdomain lookalikes never match
        // the exact host list.
        assert!(!host_allowed(
            "https://piston-data.mojang.com@evil.example/x"
        ));
        assert!(!host_allowed(
            "https://piston-data.mojang.com.evil.example/x"
        ));
        assert!(!host_allowed(
            "https://piston-data.mojang.com:443/x"
        ));
    }

    #[test]
    fn safe_join_refuses_escapes() {
        let base = Path::new("/bundle/structure");
        assert_eq!(
            safe_join(base, "village/plains/houses/a.nbt"),
            Some(base.join("village/plains/houses/a.nbt"))
        );
        assert_eq!(safe_join(base, "../facts.json"), None);
        assert_eq!(safe_join(base, "a/../../b"), None);
        assert_eq!(safe_join(base, "/etc/passwd"), None);
        assert_eq!(safe_join(base, ""), None);
        // Windows separators/drives escape just as surely.
        assert_eq!(safe_join(base, "..\\..\\evil.nbt"), None);
        assert_eq!(safe_join(base, "a\\b.nbt"), None);
        assert_eq!(safe_join(base, "C:/evil.nbt"), None);
        // Regression: Windows strips a trailing dot or
        // space from each segment when resolving, so
        // `.. ` is a parent traversal and `a.`/`a `
        // alias `a` (silent overwrite) even though no
        // segment is literally `.` or `..`; control
        // characters and Windows-forbidden name
        // characters cannot be materialized there at
        // all. All must refuse here, as `valid_bundle_id`
        // refuses them, so loader and materialize agree.
        assert_eq!(safe_join(base, ".. /evil.nbt"), None);
        assert_eq!(safe_join(base, ".../evil.nbt"), None);
        assert_eq!(safe_join(base, "a./b.nbt"), None);
        assert_eq!(safe_join(base, "a /b.nbt"), None);
        assert_eq!(safe_join(base, "a<b.nbt"), None);
        assert_eq!(safe_join(base, "a>b.nbt"), None);
        assert_eq!(safe_join(base, "a\"b.nbt"), None);
        assert_eq!(safe_join(base, "a|b.nbt"), None);
        assert_eq!(safe_join(base, "a?b.nbt"), None);
        assert_eq!(safe_join(base, "a*b.nbt"), None);
        assert_eq!(safe_join(base, "a\u{1f}b.nbt"), None);
        // Internal dots/spaces stay legal: only the
        // trailing ones Windows strips are refused.
        assert_eq!(
            safe_join(base, "village/a.b/c d.nbt"),
            Some(base.join("village/a.b/c d.nbt"))
        );
        assert!(valid_bundle_id("minecraft:blocks/a.b"));
        assert!(!valid_bundle_id("minecraft:blocks/a."));
        assert!(!valid_bundle_id("minecraft:blocks/a "));
    }

    #[test]
    fn read_capped_refuses_oversize() {
        assert_eq!(
            read_capped(&b"abc"[..], 3, "x").unwrap(),
            b"abc"
        );
        assert!(read_capped(&b"abcd"[..], 3, "x").is_err());
    }

    #[test]
    fn tag_to_json_decodes_float_bits_and_arrays() {
        use velors_core::nbt::Tag;
        assert_eq!(
            tag_to_json(&Tag::Float(1.5f32.to_bits())),
            serde_json::json!(1.5)
        );
        assert_eq!(
            tag_to_json(&Tag::Double((-2.25f64).to_bits())),
            serde_json::json!(-2.25)
        );
        assert_eq!(
            tag_to_json(&Tag::IntArray(vec![1, -2])),
            serde_json::json!([1, -2])
        );
        assert_eq!(
            tag_to_json(&Tag::ByteArray(vec![0, 255])),
            serde_json::json!([0, 255])
        );
    }

    #[test]
    fn truncated_registry_is_not_complete() {
        // Mode 1 must not fire on an empty facts.json or
        // mapping left by an interrupted convert.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-test-{}",
            std::process::id()
        ));
        let bundle = dir.join(".velors/java-bundle");
        let resources = dir.join(".velors/java-resources");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        for name in crate::live48::generator::REQUIRED_BUNDLE_FILES
        {
            let body = if name == "block_flags.json" {
                "[]"
            } else {
                "{}"
            };
            std::fs::write(bundle.join(name), body).unwrap();
        }
        for (name, _) in BUNDLE_MAPS {
            // Loot tables, predicates, and tag maps must
            // be non-empty valid maps to count as
            // finished legs (see bundle_map_ready).
            // Synthetic fixture entries, not vanilla
            // datapack content.
            let body = if name == "loot_tables" {
                serde_json::json!({
                    "minecraft:chests/x": "{\"pools\":[]}"
                })
                .to_string()
            } else if name == "predicates" {
                serde_json::json!({
                    "minecraft:example_predicate":
                        "{\"type\":\"minecraft:example\"}"
                })
                .to_string()
            } else if name.ends_with("_tags") {
                serde_json::json!({
                    "minecraft:example_tag":
                        "{\"values\":[\"minecraft:example\"]}"
                })
                .to_string()
            } else {
                "{}".to_string()
            };
            std::fs::write(bundle.join(format!("{name}.json")), body)
                .unwrap();
        }
        std::fs::write(
            bundle.join("geyser_block_mapping.json"),
            "[]",
        )
        .unwrap();
        std::fs::write(bundle.join("geyser_biomes.json"), "{}")
            .unwrap();
        std::fs::write(bundle.join("geyser_items.json"), "{}")
            .unwrap();
        std::fs::create_dir_all(bundle.join("structure/minecraft/village"))
            .unwrap();
        std::fs::write(
            bundle.join("structure/minecraft/village/a.nbt"),
            b"nbt",
        )
        .unwrap();
        std::fs::create_dir_all(bundle.join("biome_parameters"))
            .unwrap();
        std::fs::write(
            bundle.join("biome_parameters/overworld.json"),
            "{}",
        )
        .unwrap();
        std::fs::write(resources.join("facts.json"), "").unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        std::fs::write(resources.join("facts.json"), "{}").unwrap();
        // Exporter/Velors-resource legs are completeness
        // too: without them the bundle is partial by name
        // (structure gate refuses, bridge never attaches),
        // so mode 1 must not keep it. Synthetic fixtures.
        for leg in [STRUCTURE_BLOCKS_FILE]
            .into_iter()
            .chain(VELORS_RESOURCE_LEGS)
        {
            assert!(
                missing_legs(&bundle, &resources)
                    .contains(&leg.to_string()),
                "{leg}"
            );
        }
        std::fs::create_dir_all(bundle.join("blocks")).unwrap();
        std::fs::write(
            bundle.join(STRUCTURE_BLOCKS_FILE),
            serde_json::json!({
                "rotate": [[0, 0, 0]],
                "mirror": [[0, 0]],
                "full_block": [true],
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            resources.join("block-behaviours.json"),
            r#"{"blocks":[{}],"states":[[]],"fluids":["minecraft:empty"],
            "fluid_state_definitions":{"minecraft:empty":{"default":{"properties":{}}}}}"#,
        )
        .unwrap();
        std::fs::write(
            resources.join("gameplay-facts.json"),
            "{\"states\":[{\"id\":0}]}",
        )
        .unwrap();
        std::fs::write(
            resources.join("block-tags.json"),
            serde_json::json!({
                "minecraft:example_tag":
                    "{\"values\":[\"minecraft:example\"]}"
            })
            .to_string(),
        )
        .unwrap();
        let mut collision = vec![0x0a_u8];
        collision.resize(8192, 0);
        std::fs::write(
            resources.join("cached-collision.nbt"),
            collision,
        )
        .unwrap();
        assert!(bundle_complete(&bundle, &resources));
        // A structure table whose rows disagree, or that
        // names a state outside itself, is a missing leg.
        std::fs::write(
            bundle.join(STRUCTURE_BLOCKS_FILE),
            serde_json::json!({
                "rotate": [[0, 0, 0], [1, 1, 1]],
                "mirror": [[0, 0]],
                "full_block": [true, false],
            })
            .to_string(),
        )
        .unwrap();
        assert!(missing_legs(&bundle, &resources)
            .contains(&STRUCTURE_BLOCKS_FILE.to_string()));
        std::fs::write(
            bundle.join(STRUCTURE_BLOCKS_FILE),
            serde_json::json!({
                "rotate": [[9, 0, 0]],
                "mirror": [[0, 0]],
                "full_block": [true],
            })
            .to_string(),
        )
        .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        std::fs::write(
            bundle.join(STRUCTURE_BLOCKS_FILE),
            serde_json::json!({
                "rotate": [[0, 0, 0]],
                "mirror": [[0, 0]],
                "full_block": [true],
            })
            .to_string(),
        )
        .unwrap();
        assert!(bundle_complete(&bundle, &resources));
        // Regression: legs outside the loader-required core
        // used to pass the completeness probe, so mode 1
        // returned and they were never re-fetched.
        std::fs::remove_file(bundle.join("geyser_items.json"))
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        assert!(missing_legs(&bundle, &resources)
            .contains(&"geyser_items.json".to_string()));
        std::fs::write(bundle.join("geyser_items.json"), "{}")
            .unwrap();
        std::fs::remove_file(bundle.join("features.json")).unwrap();
        assert!(missing_legs(&bundle, &resources)
            .contains(&"features.json".to_string()));
        std::fs::write(bundle.join("features.json"), "{}").unwrap();
        // Loot leg: deleted or emptied loot_tables.json is
        // a missing leg mode 1 must not keep, so the next
        // start re-runs the convert leg and repairs it.
        std::fs::remove_file(bundle.join(LOOT_TABLES_FILE))
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        assert!(missing_legs(&bundle, &resources)
            .contains(&LOOT_TABLES_FILE.to_string()));
        std::fs::write(bundle.join(LOOT_TABLES_FILE), "{}").unwrap();
        assert!(missing_legs(&bundle, &resources)
            .contains(&LOOT_TABLES_FILE.to_string()));
        std::fs::write(
            bundle.join(LOOT_TABLES_FILE),
            serde_json::json!({
                "minecraft:chests/x": "{\"pools\":[]}"
            })
            .to_string(),
        )
        .unwrap();
        assert!(bundle_complete(&bundle, &resources));
        // Loot-support legs: a bundle fetched before
        // predicates/tags were legs (or emptied since)
        // is partial by name, so the next start repairs
        // exactly those legs instead of mode 1 keeping
        // loot tables whose references dangle.
        for file in [PREDICATES_FILE]
            .into_iter()
            .chain(LOOT_TAG_FILES)
        {
            std::fs::write(bundle.join(file), "{}").unwrap();
            assert!(!bundle_complete(&bundle, &resources), "{file}");
            assert!(
                missing_legs(&bundle, &resources)
                    .contains(&file.to_string()),
                "{file}"
            );
            let body = if file == PREDICATES_FILE {
                serde_json::json!({
                    "minecraft:example_predicate":
                        "{\"type\":\"minecraft:example\"}"
                })
            } else {
                serde_json::json!({
                    "minecraft:example_tag":
                        "{\"values\":[\"minecraft:example\"]}"
                })
            };
            std::fs::write(bundle.join(file), body.to_string())
                .unwrap();
        }
        assert!(bundle_complete(&bundle, &resources));
        // Feature-tag leg: the `{}` the wrong-directory
        // convert wrote is a missing leg mode 1 must not
        // keep, so the next start repairs it.
        std::fs::write(bundle.join("feature_tags.json"), "{}")
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        assert!(missing_legs(&bundle, &resources)
            .contains(&"feature_tags.json".to_string()));
        std::fs::write(
            bundle.join("feature_tags.json"),
            serde_json::json!({
                "minecraft:example_tag":
                    "{\"values\":[\"minecraft:example_feature\"]}"
            })
            .to_string(),
        )
        .unwrap();
        assert!(bundle_complete(&bundle, &resources));
        std::fs::remove_dir_all(bundle.join("structure")).unwrap();
        assert!(missing_legs(&bundle, &resources)
            .contains(&"structure/".to_string()));
        std::fs::create_dir_all(bundle.join("structure/minecraft")).unwrap();
        std::fs::write(bundle.join("structure/minecraft/a.nbt.part"), b"x")
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        // A stray non-template file, or a zero-byte
        // template from a truncated copy, is still a
        // missing leg mode 1 must not keep forever.
        std::fs::write(bundle.join("structure/minecraft/.gitkeep"), b"x")
            .unwrap();
        assert!(missing_legs(&bundle, &resources)
            .contains(&"structure/".to_string()));
        std::fs::write(bundle.join("structure/minecraft/a.nbt"), b"")
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        std::fs::write(bundle.join("structure/minecraft/a.nbt"), b"nbt")
            .unwrap();
        assert!(bundle_complete(&bundle, &resources));
        // `presets.json` is the loader's equivalent of the
        // biome-parameter reports, not a missing leg.
        std::fs::remove_dir_all(bundle.join("biome_parameters"))
            .unwrap();
        assert!(!bundle_complete(&bundle, &resources));
        std::fs::write(bundle.join("presets.json"), "{}").unwrap();
        assert!(bundle_complete(&bundle, &resources));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn probe_does_not_block_on_fifo() {
        // A FIFO where a bundle file belongs is a missing
        // leg, not a startup hang: open() would block
        // until a writer appears.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-fifo-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("facts.json");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|st| st.success());
        if made {
            assert!(!file_starts_with(&fifo, b'{'));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_leg_probe_refuses_truncated_files() {
        // Regression: the probe checked only the first
        // significant byte, so a leg truncated by an
        // interrupted copy beside the server (`{`,
        // `[1, 2`) counted as finished -- mode 1 kept it
        // forever and the fetch leg never repaired it.
        // The closing bracket must be present too, while
        // surrounding whitespace of any length stays fine.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-truncated-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let probe = |body: &str, want: u8| {
            let path = dir.join("leg.json");
            std::fs::write(&path, body).unwrap();
            file_starts_with(&path, want)
        };
        assert!(!probe("{", b'{'));
        assert!(!probe("{\"a\": 1", b'{'));
        assert!(!probe("[1, 2", b'['));
        assert!(!probe("{} garbage", b'{'));
        assert!(!probe("[]", b'{'));
        assert!(probe("{}", b'{'));
        assert!(probe("  {\"a\": 1}\n", b'{'));
        assert!(probe("[1, 2]  ", b'['));
        assert!(probe(&format!("{{}}{}", " ".repeat(600)), b'{'));
        assert!(probe(&format!("{}{{}}", " ".repeat(600)), b'{'));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_reads_only_bundle_entries() {
        assert!(bundle_entry_needed(
            "data/minecraft/worldgen/biome/plains.json"
        ));
        assert!(bundle_entry_needed(
            "data/minecraft/tags/block/logs.json"
        ));
        assert!(bundle_entry_needed(
            "data/minecraft/structure/village/a.nbt"
        ));
        // Loot tables are a fetched leg, nested paths too.
        assert!(bundle_entry_needed(
            "data/minecraft/loot_table/blocks/stone.json"
        ));
        assert!(bundle_entry_needed(
            "data/minecraft/loot_table/chests/village/village_plains.json"
        ));
        assert!(!bundle_entry_needed(
            "data/minecraft/loot_table/blocks/stone.txt"
        ));
        // Loot-support legs: predicates and the tag
        // registries loot references resolve against.
        for entry in [
            "data/minecraft/predicate/tool/example.json",
            "data/minecraft/tags/item/example.json",
            "data/minecraft/tags/entity_type/example.json",
            "data/minecraft/tags/damage_type/example.json",
            "data/minecraft/tags/enchantment/example.json",
            "data/minecraft/tags/instrument/example.json",
            "data/minecraft/tags/worldgen/structure/example.json",
        ] {
            assert!(bundle_entry_needed(entry), "{entry}");
        }
        assert!(!bundle_entry_needed(
            "data/minecraft/predicatex/example.json"
        ));
        assert!(!bundle_entry_needed(
            "data/minecraft/tags/itemx/example.json"
        ));
        // The bulk of the datapack is never decompressed.
        assert!(!bundle_entry_needed(
            "data/minecraft/advancement/recipes/x.json"
        ));
        assert!(!bundle_entry_needed(
            "data/minecraft/worldgen/biome/"
        ));
        assert!(!bundle_entry_needed(
            "data/minecraft/worldgen/biome/plains.txt"
        ));
        // Prefix boundary: a sibling dir sharing a map's
        // name prefix is not that map.
        assert!(!bundle_entry_needed(
            "data/minecraft/loot_tablex/a.json"
        ));
        assert!(bundle_entry_needed(
            "data/minecraft/worldgen/structure_set/a.json"
        ));
        assert!(bundle_entry_needed(
            "data/minecraft/worldgen/structure/a.json"
        ));
    }

    #[test]
    fn split_bundle_entries_moves_text_and_keeps_order() {
        // The consuming dispatch must preserve the old
        // borrowed one's semantics exactly: map text by
        // identifier (later duplicate wins), structure
        // templates in entry order with bytes untouched
        // (NBT is not UTF-8), `structure_set` is a map
        // not a template, and unrelated entries ignored.
        let entries = vec![
            (
                "data/minecraft/worldgen/biome/plains.json"
                    .to_string(),
                b"{\"old\":true}".to_vec(),
            ),
            (
                "data/minecraft/structure/village/a.nbt"
                    .to_string(),
                vec![0xff, 0x00],
            ),
            (
                "data/minecraft/worldgen/structure_set/v.json"
                    .to_string(),
                b"{}".to_vec(),
            ),
            (
                "data/minecraft/worldgen/biome/plains.json"
                    .to_string(),
                b"{\"new\":true}".to_vec(),
            ),
            (
                "data/minecraft/advancement/x.json".to_string(),
                b"{}".to_vec(),
            ),
            (
                "data/minecraft/structure/village/b.nbt"
                    .to_string(),
                b"nbt".to_vec(),
            ),
        ];
        let (maps, structures) =
            split_bundle_entries(entries).unwrap();
        let biome_idx = BUNDLE_MAPS
            .iter()
            .position(|(name, _)| *name == "biomes")
            .unwrap();
        assert_eq!(
            maps[biome_idx]["minecraft:plains"],
            "{\"new\":true}"
        );
        let set_idx = BUNDLE_MAPS
            .iter()
            .position(|(name, _)| *name == "structure_sets")
            .unwrap();
        assert!(maps[set_idx].contains_key("minecraft:v"));
        assert_eq!(
            structures,
            vec![
                ("village/a.nbt".to_string(), vec![0xff, 0x00]),
                ("village/b.nbt".to_string(), b"nbt".to_vec()),
            ]
        );
        // Fail-closed errors are unchanged: non-UTF-8 map
        // text and an unusable identifier both refuse.
        let err = split_bundle_entries(vec![(
            "data/minecraft/worldgen/biome/x.json".to_string(),
            vec![0xff],
        )])
        .unwrap_err();
        assert!(err.contains("not UTF-8"), "{err}");
        let err = split_bundle_entries(vec![(
            "data/minecraft/worldgen/biome/../x.json"
                .to_string(),
            b"{}".to_vec(),
        )])
        .unwrap_err();
        assert!(err.contains("unusable bundle id"), "{err}");
    }

    #[test]
    fn feature_tags_come_from_configured_feature_tag_dir() {
        // Regression: feature_tags was read from
        // tags/worldgen/placed_feature, a directory the
        // pinned datapack does not have, so convert
        // silently wrote `{}` and dropped the sole tag
        // (can_spawn_from_bone_meal, under
        // tags/worldgen/feature per scripts/bundle_tags.py
        // and scripts/bundle_convert.py).
        assert_eq!(
            BUNDLE_MAPS
                .iter()
                .find(|(name, _)| *name == "feature_tags")
                .map(|(_, rel)| *rel),
            Some("tags/worldgen/feature")
        );
        assert!(bundle_entry_needed(
            "data/minecraft/tags/worldgen/feature/can_spawn_from_bone_meal.json"
        ));
        assert!(!bundle_entry_needed(
            "data/minecraft/tags/worldgen/placed_feature/can_spawn_from_bone_meal.json"
        ));
        // Empty/malformed maps are a missing leg; a
        // well-formed tag map is ready. Synthetic
        // fixture, not vanilla tag content.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-feature-tags-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!feature_tags_ready(&dir));
        std::fs::write(dir.join("feature_tags.json"), "{}")
            .unwrap();
        assert!(!feature_tags_ready(&dir));
        std::fs::write(
            dir.join("feature_tags.json"),
            serde_json::json!({
                "minecraft:example_tag":
                    "{\"values\":[\"minecraft:example_feature\"]}"
            })
            .to_string(),
        )
        .unwrap();
        assert!(feature_tags_ready(&dir));
        std::fs::write(
            dir.join("feature_tags.json"),
            serde_json::json!({
                "minecraft:example_tag": "{\"values\":1}"
            })
            .to_string(),
        )
        .unwrap();
        assert!(!feature_tags_ready(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_creates_parents_without_tmp_collision() {
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-atomic-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let nbt = dir.join("deep/a.nbt");
        let json = dir.join("deep/a.json");
        write_atomic(&nbt, b"nbt").unwrap();
        write_atomic(&json, b"{}").unwrap();
        assert_eq!(std::fs::read(&nbt).unwrap(), b"nbt");
        assert_eq!(std::fs::read(&json).unwrap(), b"{}");
        assert!(!dir.join("deep/a.nbt.part").exists());
        assert!(!dir.join("deep/a.json.part").exists());
        assert!(dir_has_finished_file(&dir.join("deep"), true, None));
        assert!(!dir_has_finished_file(
            &dir.join("missing"),
            true,
            None
        ));
        // Only an interrupted `.part` write (or a nested
        // empty directory) is not a finished leg.
        let partial = dir.join("partial/nested");
        std::fs::create_dir_all(&partial).unwrap();
        std::fs::write(partial.join("a.nbt.part"), b"x").unwrap();
        assert!(!dir_has_finished_file(
            &dir.join("partial"),
            true,
            None
        ));
        assert!(!dir_has_finished_file(
            &dir.join("partial"),
            false,
            Some("json")
        ));
        // A zero-byte finished-looking file (truncated
        // copy) is not a finished leg either.
        std::fs::write(partial.join("empty.json"), b"").unwrap();
        assert!(!dir_has_finished_file(
            &dir.join("partial"),
            true,
            Some("json")
        ));
        // Regression: a `.part` already sitting in a
        // copied bundle must never be written through.
        // A planted symlink there used to be followed --
        // its target outside the bundle clobbered, the
        // output itself left a symlink -- and a planted
        // FIFO blocked startup on open. Both are unlinked
        // and replaced by a fresh regular file.
        #[cfg(unix)]
        {
            let victim = dir.join("victim.txt");
            std::fs::write(&victim, b"original").unwrap();
            std::os::unix::fs::symlink(
                &victim,
                dir.join("deep/biomes.json.part"),
            )
            .unwrap();
            let out = dir.join("deep/biomes.json");
            write_atomic(&out, b"{\"new\":1}").unwrap();
            assert_eq!(
                std::fs::read(&victim).unwrap(),
                b"original"
            );
            assert!(!std::fs::symlink_metadata(&out)
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(
                std::fs::read(&out).unwrap(),
                b"{\"new\":1}"
            );
            let fifo = dir.join("deep/facts.json.part");
            let made = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .is_ok_and(|st| st.success());
            if made {
                let out = dir.join("deep/facts.json");
                write_atomic(&out, b"{}").unwrap();
                assert_eq!(std::fs::read(&out).unwrap(), b"{}");
                assert!(!fifo.exists());
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_loot_tables_fails_closed() {
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-loot-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Missing and empty maps are not a fetched leg.
        assert!(load_loot_tables(&dir).is_err());
        assert!(!loot_tables_ready(&dir));
        std::fs::write(dir.join(LOOT_TABLES_FILE), "{}").unwrap();
        assert!(load_loot_tables(&dir).is_err());
        // Malformed table text / identifier fail closed.
        std::fs::write(
            dir.join(LOOT_TABLES_FILE),
            serde_json::json!({"minecraft:chests/x": "nope"})
                .to_string(),
        )
        .unwrap();
        assert!(load_loot_tables(&dir).is_err());
        std::fs::write(
            dir.join(LOOT_TABLES_FILE),
            serde_json::json!({"../x": "{}"}).to_string(),
        )
        .unwrap();
        assert!(load_loot_tables(&dir).is_err());
        // Regression: ids `safe_join` refuses when the
        // stock loot tree is materialized (backslash /
        // colon segments) must fail here too, so the leg
        // reads as missing and is repaired instead of
        // counting complete while materialize errors on
        // every start.
        for bad_id in [
            "minecraft:blocks\\stone",
            "minecraft:blocks:stone",
            "minecraft:blocks/sto\u{0}ne",
            // Windows strips trailing dots/spaces and
            // forbids these name characters, so the
            // stock tree could never materialize them.
            "minecraft:blocks/stone.",
            "minecraft:blocks/stone ",
            "minecraft:blocks/sto<ne",
            "minecraft:blocks/sto?ne",
        ] {
            std::fs::write(
                dir.join(LOOT_TABLES_FILE),
                serde_json::to_string(&BTreeMap::from([(
                    bad_id, "{}",
                )]))
                .unwrap(),
            )
            .unwrap();
            assert!(
                load_loot_tables(&dir).is_err(),
                "{bad_id:?}"
            );
            assert!(!loot_tables_ready(&dir), "{bad_id:?}");
        }
        // A converted map round-trips identifier -> text.
        std::fs::write(
            dir.join(LOOT_TABLES_FILE),
            serde_json::json!({
                "minecraft:entities/zombie":
                    "{\"pools\":[{\"rolls\":1}]}"
            })
            .to_string(),
        )
        .unwrap();
        let map = load_loot_tables(&dir).unwrap();
        assert!(loot_tables_ready(&dir));
        assert_eq!(map.len(), 1);
        assert!(map["minecraft:entities/zombie"]
            .contains("\"rolls\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_writes_loot_predicates_and_tags() {
        // Regression: a stock install fetched loot
        // tables whose condition/tag references had no
        // legs to resolve against. Convert must write
        // predicates + loot tag maps from the datapack
        // (synthetic entries here, never vanilla data),
        // and a datapack missing one must fail loud
        // naming it instead of writing a partial bundle.
        fn zip_bytes(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
            use std::io::Write as _;
            let mut writer =
                zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in entries {
                writer.start_file(name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap().into_inner()
        }
        fn synthetic_jar(skip: Option<&str>) -> Vec<u8> {
            let mut inner: Vec<(String, Vec<u8>)> = Vec::new();
            for (name, rel) in BUNDLE_MAPS {
                if skip == Some(name) {
                    continue;
                }
                let body = if name.ends_with("_tags") {
                    "{\"values\":[\"minecraft:example\"]}"
                } else {
                    "{\"pools\":[]}"
                };
                inner.push((
                    format!("data/minecraft/{rel}/example.json"),
                    body.as_bytes().to_vec(),
                ));
            }
            if skip != Some("structure_templates") {
                inner.push((
                    "data/minecraft/structure/example.nbt"
                        .to_string(),
                    b"nbt".to_vec(),
                ));
            }
            zip_bytes(&[(
                format!(
                    "META-INF/versions/{BUNDLE_VERSION}/\
                     server-{BUNDLE_VERSION}.jar"
                ),
                zip_bytes(&inner),
            )])
        }
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-loot-convert-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join(".velors/java-bundle");
        convert_jar(&synthetic_jar(None), &bundle).unwrap();
        assert!(load_loot_tables(&bundle)
            .unwrap()
            .contains_key("minecraft:example"));
        assert!(load_predicates(&bundle)
            .unwrap()
            .contains_key("minecraft:example"));
        for file in LOOT_TAG_FILES {
            assert!(
                load_tag_map(&bundle, file)
                    .unwrap()
                    .contains_key("minecraft:example"),
                "{file}"
            );
        }
        // Converted legs are not named missing; the
        // still-absent legs (facts, Geyser) are.
        let missing = missing_legs(
            &bundle,
            &dir.join(".velors/java-resources"),
        );
        for file in [LOOT_TABLES_FILE, PREDICATES_FILE]
            .into_iter()
            .chain(LOOT_TAG_FILES)
        {
            assert!(!missing.contains(&file.to_string()), "{file}");
        }
        assert!(missing.contains(&"facts.json".to_string()));
        // Loaders fail closed: emptied/malformed maps
        // and non-tag file names are errors, not
        // silently empty registries.
        std::fs::write(bundle.join(PREDICATES_FILE), "{}").unwrap();
        assert!(load_predicates(&bundle).is_err());
        std::fs::write(
            bundle.join("item_tags.json"),
            serde_json::json!({
                "minecraft:example_tag": "{\"values\":1}"
            })
            .to_string(),
        )
        .unwrap();
        assert!(load_tag_map(&bundle, "item_tags.json").is_err());
        assert!(load_tag_map(&bundle, "../facts.json").is_err());
        assert!(load_tag_map(&bundle, LOOT_TABLES_FILE).is_err());
        // A datapack without the predicate tree fails
        // the convert leg naming the missing leg, and
        // writes nothing: validation runs before the
        // write loop, so an existing bundle is not left
        // mixed old/new by the refused convert.
        let partial = dir.join("partial-bundle");
        std::fs::create_dir_all(&partial).unwrap();
        std::fs::write(partial.join("biomes.json"), "sentinel")
            .unwrap();
        let err = convert_jar(
            &synthetic_jar(Some("predicates")),
            &partial,
        )
        .unwrap_err();
        assert!(err.contains("predicate"), "{err}");
        assert_eq!(
            std::fs::read_to_string(partial.join("biomes.json"))
                .unwrap(),
            "sentinel"
        );
        assert!(!partial.join(PREDICATES_FILE).exists());
        assert!(!partial.join("structure").exists());
        // Regression: the hand-kept required-map list
        // omitted fluid_tags and the decoration maps.
        // A datapack missing fluid entries converted
        // "successfully" to a `{}` the probe refuses,
        // so convert re-ran on every start without
        // naming the leg; a missing features tree wrote
        // a `{}` the probe accepted as complete. Every
        // bundle map is non-empty in the pinned
        // datapack, so each empty one now fails loud
        // naming its directory and writes nothing.
        for (skip, rel) in [
            ("fluid_tags", "tags/fluid"),
            ("features", "worldgen/feature"),
        ] {
            let err = convert_jar(
                &synthetic_jar(Some(skip)),
                &partial,
            )
            .unwrap_err();
            assert!(err.contains(rel), "{skip}: {err}");
            assert_eq!(
                std::fs::read_to_string(
                    partial.join("biomes.json")
                )
                .unwrap(),
                "sentinel",
                "{skip}"
            );
            assert!(
                !partial.join(format!("{skip}.json")).exists(),
                "{skip}"
            );
        }
        // Likewise no structure templates: writing the
        // maps alone left `structure_ready` false, so
        // convert re-ran every start instead of naming
        // the missing leg.
        let err = convert_jar(
            &synthetic_jar(Some("structure_templates")),
            &partial,
        )
        .unwrap_err();
        assert!(err.contains("structure entries"), "{err}");
        assert_eq!(
            std::fs::read_to_string(partial.join("biomes.json"))
                .unwrap(),
            "sentinel"
        );
        assert!(!partial.join("structure").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stock_loot_root_materializes_datapack_tree() {
        // Regression: a stock install fetched
        // loot_tables.json but the velors-items loader
        // only reads a datapack tree it can find, so the
        // fetched tables were never read. The materialized
        // root must carry tables, predicates and item/block
        // tags at the exact datapack paths that loader
        // reads. Synthetic entries, never vanilla data.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-stock-loot-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join(".velors/java-bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        let write_maps = |stone: &str| {
            for (file, _) in STOCK_LOOT_MAPS {
                let body = match file {
                    LOOT_TABLES_FILE => serde_json::json!({
                        "minecraft:blocks/stone": stone,
                        "minecraft:chests/x":
                            "{\"pools\":[]}",
                    }),
                    PREDICATES_FILE => serde_json::json!({
                        "minecraft:tool/example":
                            "{\"condition\":\"minecraft:example\"}",
                    }),
                    _ => serde_json::json!({
                        "minecraft:example_tag":
                            "{\"values\":[\"minecraft:example\"]}",
                    }),
                };
                std::fs::write(
                    bundle.join(file),
                    body.to_string(),
                )
                .unwrap();
            }
        };
        // A missing leg builds nothing, honestly.
        assert_eq!(
            materialize_stock_loot_root(&bundle).unwrap(),
            None
        );
        assert!(!bundle.join("datapack").exists());
        write_maps("{\"pools\":[{\"rolls\":1}]}");
        let root = materialize_stock_loot_root(&bundle)
            .unwrap()
            .expect("stock root");
        assert_eq!(root, bundle.join("datapack"));
        assert!(datapack_root_has_loot(&root));
        for rel in [
            "data/minecraft/loot_table/blocks/stone.json",
            "data/minecraft/loot_table/chests/x.json",
            "data/minecraft/predicate/tool/example.json",
            "data/minecraft/tags/item/example_tag.json",
            "data/minecraft/tags/block/example_tag.json",
            "data/minecraft/tags/entity_type/example_tag.json",
        ] {
            assert!(root.join(rel).is_file(), "{rel}");
        }
        assert_eq!(
            std::fs::read_to_string(root.join(
                "data/minecraft/loot_table/blocks/stone.json"
            ))
            .unwrap(),
            "{\"pools\":[{\"rolls\":1}]}"
        );
        // Unchanged maps: marker hit, same root, tree kept.
        let marker =
            std::fs::read_to_string(root.join(STOCK_LOOT_MARKER))
                .unwrap();
        assert_eq!(
            materialize_stock_loot_root(&bundle).unwrap(),
            Some(root.clone())
        );
        assert_eq!(
            std::fs::read_to_string(root.join(STOCK_LOOT_MARKER))
                .unwrap(),
            marker
        );
        // Regression: the marker proves the source maps
        // are unchanged, not that the tree is whole. A
        // predicate file deleted (or a tag file
        // truncated) after materializing used to pass
        // the marker hit -- the loot_table directory
        // still stood -- so the half tree was kept
        // forever. It must rebuild and restore both.
        let predicate = root.join(
            "data/minecraft/predicate/tool/example.json",
        );
        let item_tag = root.join(
            "data/minecraft/tags/item/example_tag.json",
        );
        std::fs::remove_file(&predicate).unwrap();
        std::fs::write(&item_tag, "{}").unwrap();
        materialize_stock_loot_root(&bundle).unwrap();
        assert_eq!(
            std::fs::read_to_string(&predicate).unwrap(),
            "{\"condition\":\"minecraft:example\"}"
        );
        assert_eq!(
            std::fs::read_to_string(&item_tag).unwrap(),
            "{\"values\":[\"minecraft:example\"]}"
        );
        // Changed maps rebuild: new content in, and an
        // entry dropped from the map does not survive as
        // a stale file the loader could still roll.
        write_maps("{\"pools\":[{\"rolls\":2}]}");
        std::fs::write(
            bundle.join(LOOT_TABLES_FILE),
            serde_json::json!({
                "minecraft:blocks/stone":
                    "{\"pools\":[{\"rolls\":2}]}",
            })
            .to_string(),
        )
        .unwrap();
        materialize_stock_loot_root(&bundle).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(
                "data/minecraft/loot_table/blocks/stone.json"
            ))
            .unwrap(),
            "{\"pools\":[{\"rolls\":2}]}"
        );
        assert!(!root
            .join("data/minecraft/loot_table/chests/x.json")
            .exists());
        assert!(!bundle.join(".datapack-staging").exists());
        assert!(!bundle.join(".datapack-old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stock_loot_root_refuses_operator_tree() {
        // A datapack the operator placed at the stock root
        // path (no marker) is never deleted or overwritten
        // to make room for fetched tables.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-stock-loot-op-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join(".velors/java-bundle");
        let operator = bundle
            .join("datapack/data/minecraft/loot_table");
        std::fs::create_dir_all(&operator).unwrap();
        std::fs::write(operator.join("mine.json"), "{}")
            .unwrap();
        for (file, _) in STOCK_LOOT_MAPS {
            let body = match file {
                LOOT_TABLES_FILE | PREDICATES_FILE => {
                    serde_json::json!({
                        "minecraft:example": "{}",
                    })
                }
                _ => serde_json::json!({
                    "minecraft:example_tag":
                        "{\"values\":[]}",
                }),
            };
            std::fs::write(bundle.join(file), body.to_string())
                .unwrap();
        }
        let err =
            materialize_stock_loot_root(&bundle).unwrap_err();
        assert!(err.contains("BH_LOOT_ROOT"), "{err}");
        assert_eq!(
            std::fs::read_to_string(operator.join("mine.json"))
                .unwrap(),
            "{}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_bundle_without_network_is_local_fallback() {
        // Mode 3 shape: describe() names the incomplete
        // bundle; the engine contract (java = startup
        // error, no local fallback) is the caller's.
        let mode =
            BundleMode::LocalFallback("no network".to_string());
        assert!(mode.describe().contains("incomplete"));
        assert!(!mode.describe().contains("local generation"));
        assert!(BundleMode::Present
            .describe()
            .contains("no network used"));
        // Every fallback path (fetch failure, operator
        // `off`) names what is missing and why, so the
        // operator knows what to copy beside the server.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-fallback-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mode = local_fallback(
            "no network".to_string(),
            &dir.join(".velors/java-bundle"),
            &dir.join(".velors/java-resources"),
        );
        let line = mode.describe();
        assert!(line.contains("no network"), "{line}");
        assert!(line.contains("missing:"), "{line}");
        assert!(line.contains("loot_tables.json"), "{line}");
        assert!(line.contains("predicates.json"), "{line}");
        assert!(line.contains("item_tags.json"), "{line}");
        assert!(line.contains("facts.json"), "{line}");
        // Exporter/Velors-resource legs are named too.
        assert!(line.contains(STRUCTURE_BLOCKS_FILE), "{line}");
        for leg in VELORS_RESOURCE_LEGS {
            assert!(line.contains(leg), "{leg}: {line}");
        }
        // `items.json` has no production consumer, so it
        // is never a completeness leg.
        assert!(!line.contains(", items.json"), "{line}");
    }

    #[test]
    fn exporter_legs_validate_against_registry() {
        // Structure transforms: lengths must agree with
        // each other and with the registry count.
        let body = serde_json::json!({
            "rotate": [[0, 0, 0], [1, 1, 1]],
            "mirror": [[0, 0], [1, 1]],
            "full_block": [true, false],
        })
        .to_string();
        assert_eq!(
            validate_structure_blocks(body.as_bytes(), Some(2))
                .unwrap(),
            2
        );
        assert!(
            validate_structure_blocks(body.as_bytes(), Some(3))
                .is_err()
        );
        // Gameplay/behaviour rows must cover the registry.
        let gameplay = "{\"states\":[{\"id\":0},{\"id\":1}]}";
        assert!(validate_gameplay_facts(gameplay.as_bytes(), Some(2)).is_ok());
        assert!(validate_gameplay_facts(gameplay.as_bytes(), Some(3)).is_err());
        let behaviours = r#"{"blocks":[{}],"states":[[],[]],"fluids":["minecraft:empty"],
            "fluid_state_definitions":{"minecraft:empty":{"default":{"properties":{}}}}}"#;
        assert!(validate_block_behaviours(behaviours.as_bytes(), Some(2)).is_ok());
        assert!(validate_block_behaviours(behaviours.as_bytes(), Some(1)).is_err());
        // Collision table: garbage is not a table.
        assert!(validate_cached_collision(b"nope", None).is_err());
        // Shipped exporter sources are present and name
        // their main classes (they ship with the software;
        // outputs never do).
        for (_, main, source) in EXPORTER_SOURCES {
            assert!(source.contains("class"), "{main}");
            assert!(source.contains("main"), "{main}");
        }
        // Block-tags installs from the converted map with
        // no JVM/jar, and refuses when the map is absent.
        let dir = std::env::temp_dir().join(format!(
            "velors-bundle-fetch-block-tags-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join(".velors/java-bundle");
        let resources = dir.join(".velors/java-resources");
        std::fs::create_dir_all(&bundle).unwrap();
        assert!(install_block_tags(&bundle, &resources).is_err());
        std::fs::write(
            bundle.join("block_tags.json"),
            serde_json::json!({
                "minecraft:example_tag":
                    "{\"values\":[\"minecraft:example\"]}"
            })
            .to_string(),
        )
        .unwrap();
        install_block_tags(&bundle, &resources).unwrap();
        assert!(velors_resource_ready(
            &resources,
            "block-tags.json"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
