//! Recipe filters: data files that remove recipes, or swap one of their
//! inputs or outputs, by what the recipes are rather than by id.
//!
//! A file `data/<ns>/recipe_filter/<path>.json` holds `{"filters": [...]}`.
//! Each filter has match keys, all of which must hold (none matches every
//! recipe), and exactly one action:
//! - `id`: the recipe id, `*` matching any run of characters
//!   (`minecraft:*_planks`);
//! - `type`: the recipe's `type`, with the same `*`;
//! - `input`: an item id or `#tag` among the recipe's inputs;
//! - `output`: an item id among its outputs (under `result`, `results`,
//!   `output` or `outputs`);
//! - `remove: true`, or `replace_input` / `replace_output`
//!   `{"from": ..., "to": ...}`, which swaps every input (or output) that is
//!   `from` for `to`.
//!
//! Filters run on each recipe after the data packs are merged and its load
//! conditions held, so they see the final set and reach every recipe type,
//! mods' own included: they work on the recipe's JSON. Files apply in id
//! order, each file's filters in order. A pack's file replaces a file of the
//! same id, as any data file does. A filter with an unknown key or no action
//! is skipped with a warning, so a typo never matches every recipe.
//!
//! Bedrock harmonization (live): `src/crafting.rs::build` loads
//! `load_bedrock()` -- the operator's `datapacks/` folder (the data
//! dir from `--data-dir`, else `VELORS_DATA_DIR`/
//! `POCKETRUST_DATA_DIR`, else the working directory;
//! `datapacks-enabled` in `server.properties`, overridden by
//! `VELORS_DATAPACKS_ENABLED`/`POCKETRUST_DATAPACKS_ENABLED`,
//! disables it) -- and runs `apply_bedrock` over every row of the
//! Bedrock recipe table before its dedup pass, so a filter removes
//! or rewrites recipes the server actually serves (CraftingData,
//! grid/station matching, recipe book all read that one table).
//! Each immediate subfolder of `datapacks/` holding `data/` is a
//! pack root (as is `datapacks/` itself); every namespace under
//! `data/` is read, packs apply in name order and a later pack's
//! file replaces an earlier file of the same id. With no filter
//! files the table is byte-for-byte the vanilla one. Bedrock rows
//! carry concrete item names, so a swap *to* a `#tag` (or matching
//! or swapping an input/output by tag) cannot be represented and
//! is skipped -- warned about once when the datapack filters load,
//! not once per recipe row -- rather than minting an unresolvable
//! ingredient; output
//! count/meta are the Bedrock row's and survive an output swap.
//! Row items carry Bedrock spellings (`wooden_door`,
//! `normal_stone_slab`) while filter files name the Java item
//! (`oak_door`, `stone_slab`): input/output/`from` matching reads
//! the row through `blocks::bedrock_java_name` (either spelling
//! matches), so aliased items are filterable at all, and a swap's
//! `to` is written back in the Bedrock spelling
//! (`bedrock_row_name`), never the Java one -- `minecraft:oak_door`
//! is not a Bedrock item, so minting it would make the row
//! unencodable in CraftingData and unmatchable in the grid.
//! No duplicate local filter implementation exists: this module is
//! the single owner, and `recipe_sources::sources` reads the same
//! `load`/`apply` crate-internally; its datapack merge is live too
//! (`recipe_sources::load_bedrock`, called by the same
//! `src/crafting.rs::build` just before this filter pass, so
//! datapack rows are filtered as well).
//! Integrator note: `load_bedrock` cannot see the Android JNI
//! data-dir hint or the per-OS fresh-install data dir, and
//! `crafting::recipes` caches its table in a `OnceLock`, so the
//! caller should switch to `load_bedrock_from(config.data_dir,
//! config.datapacks_enabled)` (and rebuild on `/reload`) for the
//! operator's real `datapacks/` to be read on every platform.
//! Until that switch lands, the only production surfaces are
//! `load_bedrock` / `is_empty` / `apply_bedrock` (the crafting
//! caller above). The rest are compile-demoted, public only
//! under `test` / `test-support`: `load` / `apply` are
//! `pub(crate)` in production (read by
//! `recipe_sources::sources`), while `load_datapacks` and
//! `load_bedrock_from` have no caller outside this module and
//! are private in production; `load_bedrock_from` must be
//! re-promoted in the same change that wires a config-holding
//! caller to it.
use horizon_world::loot::PackOverlay;
use serde_json::Value;
use std::path::Path;

/// The keys under which a recipe lists what it makes.
const OUTPUT_KEYS: [&str; 4] = ["result", "results", "output", "outputs"];
/// Keys whose strings are never items: a type, a group, a category, the
/// shaped pattern (its rows are key symbols like `"###"`, so an input
/// filter must neither match nor rewrite them -- rewriting a row without
/// its `key` entry would break the recipe), and the load conditions
/// (their item/tag strings say when the recipe loads, not what it uses).
const NOT_ITEMS: [&str; 7] = [
    "type",
    "group",
    "category",
    "pattern",
    "neoforge:conditions",
    "fabric:load_conditions",
    "conditions",
];

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Remove,
    // `from`, `to`, `to` in Bedrock row spelling
    // (`bedrock_row_name(to)`), and whether the swap can never
    // fire on a Bedrock row (a `#tag` on either side, or the
    // same item under either spelling), resolved once at
    // parse: the conversion scans the alias spellings, and
    // resolving it -- or re-judging the tag/no-op verdict --
    // per recipe row paid that scan for every row a swap
    // fired on, though the answers never change.
    ReplaceInput(String, String, String, bool),
    ReplaceOutput(String, String, String),
}

#[derive(Clone, Debug, PartialEq)]
struct Filter {
    id: Option<String>,
    kind: Option<String>,
    input: Option<String>,
    output: Option<String>,
    action: Action,
}

/// Every recipe filter of a load, in the order they apply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecipeFilters {
    filters: Vec<Filter>,
}

/// One namespace's `recipe_filter/` folder, or `None` when it
/// holds no filters. Only a genuinely missing folder is the
/// silent absence: `json_folder::read` reports it `NotFound`
/// and nothing is there. A folder that is there but cannot be
/// listed -- a plain file or a dangling link where the folder
/// belongs (the link also reports `NotFound`, but
/// `symlink_metadata` still sees it), or a folder the process
/// cannot read -- is warned about and only that namespace is
/// skipped, as `recipe_sources` reads its recipe folders:
/// swallowing the error here (as both loaders once did) dropped
/// every filter in that namespace with nothing said, so a
/// `remove` the pack meant to apply silently never fired.
fn filter_folder(dir: &Path) -> Option<std::sync::Arc<horizon_world::json_folder::Folder>> {
    match horizon_world::json_folder::read(dir) {
        Ok(folder) => Some(folder),
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::fs::symlink_metadata(dir).is_err() =>
        {
            None
        }
        Err(e) => {
            log::warn!("Horizon: recipe filters in {} not read: {e}", dir.display());
            None
        }
    }
}

impl RecipeFilters {
    /// The filters of the content root (`data/<ns>/recipe_filter/`) with
    /// the world's packs' files over them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn load(root: &Path, overlay: &PackOverlay) -> Self { Self::load_impl(root, overlay) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn load(root: &Path, overlay: &PackOverlay) -> Self { Self::load_impl(root, overlay) }
    fn load_impl(root: &Path, overlay: &PackOverlay) -> Self {
        let mut files: std::collections::BTreeMap<String, Vec<u8>> = Default::default();
        // `namespaces` is the content mods' namespaces besides vanilla
        // (it never lists `minecraft`), so the root's own
        // `data/minecraft/recipe_filter/` -- a mod filtering through the
        // vanilla namespace -- must be read explicitly, exactly as
        // `recipe_sources` reads `data/minecraft/recipe` beside the
        // mods' recipe dirs. Without this those files were silently
        // dropped while a pack's `minecraft:` filter file still applied.
        for ns in std::iter::once("minecraft".to_owned())
            .chain(crate::content_namespaces::namespaces(root))
        {
            let dir = root.join("data").join(&ns).join("recipe_filter");
            // Through `json_folder`, the one folder reader: a prepared
            // root holds these files in its data file, not on disk, so
            // walking the directory directly (as this once did) silently
            // found no filters in the shipped root while the recipes
            // themselves loaded from the prepared file. A missing dir
            // is simply no filters; an unreadable folder or file is
            // warned about, not silently dropped -- a silently
            // missing `remove` filter would leave recipes the pack
            // meant to delete.
            if let Some(folder) = filter_folder(&dir) {
                for file in &folder.files {
                    // File ids canonicalise through `qualified`, the
                    // single owner of that rule: an upper-case file
                    // or namespace spelling is the same id a pack
                    // file replaces, not a second file beside it,
                    // and a name no identifier can hold is warned
                    // about and skipped instead of keyed unmatchably.
                    let id = crate::recipe_sources::qualified(&format!("{ns}:{}", file.name));
                    if id.is_empty() {
                        log::warn!(
                            "Horizon: recipe filter {ns}:{} skipped: not a valid id",
                            file.name
                        );
                        continue;
                    }
                    match file.bytes() {
                        Ok(bytes) => {
                            files.insert(id, bytes.to_vec());
                        }
                        Err(e) => {
                            log::warn!("Horizon: recipe filter {id} not read: {e}")
                        }
                    }
                }
            }
        }
        files.retain(|id, _| !overlay.hides_id("recipe_filter", id));
        for (id, versions) in overlay.kind("recipe_filter") {
            // An entry with no versions selects nothing: inserting
            // the empty `PackOverlay::top` would delete the root's
            // file through a parse failure instead. The overlay id
            // canonicalises the same way, so a bare, padded or
            // upper-case spelling replaces the root file it names
            // rather than applying beside it a second time.
            if versions.is_empty() {
                continue;
            }
            let id = crate::recipe_sources::qualified(id);
            if id.is_empty() {
                log::warn!("Horizon: recipe filter overlay entry skipped: not a valid id");
                continue;
            }
            files.insert(id, PackOverlay::top(versions).to_vec());
        }
        Self::parse(files)
    }

    fn parse(files: std::collections::BTreeMap<String, Vec<u8>>) -> Self {
        let mut filters = Vec::new();
        for (file, bytes) in files {
            let v: Value = match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!("Horizon: recipe filter {file} not loaded: {e}");
                    continue;
                }
            };
            let Some(list) = v["filters"].as_array() else {
                // A malformed container is skipped with a warning like a
                // malformed filter, never silently treated as no filters.
                log::warn!("Horizon: recipe filter {file} not loaded: no `filters` array");
                continue;
            };
            for (i, f) in list.iter().enumerate() {
                match Filter::parse(f) {
                    Ok(f) => filters.push(f),
                    Err(e) => log::warn!("Horizon: recipe filter {file} #{i} skipped: {e}"),
                }
            }
        }
        Self { filters }
    }

    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }

    /// Runs the filters over recipe `id` (`ns:path`): false when one removes
    /// it, else `recipe` with every swap applied.
    #[cfg(any(test, feature = "test-support"))]
    pub fn apply(&self, id: &str, recipe: &mut Value) -> bool { self.apply_impl(id, recipe) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn apply(&self, id: &str, recipe: &mut Value) -> bool { self.apply_impl(id, recipe) }
    fn apply_impl(&self, id: &str, recipe: &mut Value) -> bool {
        for f in &self.filters {
            if !f.matches(id, recipe) {
                continue;
            }
            match &f.action {
                Action::Remove => return false,
                Action::ReplaceInput(from, to, _, _) => replace(recipe, from, to, false, false),
                Action::ReplaceOutput(from, to, _) => replace(recipe, from, to, false, true),
            }
        }
        true
    }

    /// The filters of a Bedrock server's `datapacks/` folder: the
    /// folder itself and each immediate subfolder holding `data/`
    /// are pack roots, applied in name order (a later pack's file
    /// replaces an earlier file of the same id, as in `load`).
    /// Every namespace under a root's `data/` is read -- an operator
    /// pack needs no content-mod marker. A missing folder is simply
    /// no filters.
    #[cfg(any(test, feature = "test-support"))]
    pub fn load_datapacks(datapacks: &Path) -> Self { Self::load_datapacks_impl(datapacks) }
    #[cfg(not(any(test, feature = "test-support")))]
    fn load_datapacks(datapacks: &Path) -> Self { Self::load_datapacks_impl(datapacks) }
    fn load_datapacks_impl(datapacks: &Path) -> Self {
        let mut roots: Vec<std::path::PathBuf> = Vec::new();
        if datapacks.join("data").is_dir() {
            roots.push(datapacks.to_owned());
        }
        match std::fs::read_dir(datapacks) {
            Ok(entries) => {
                let mut packs: Vec<std::path::PathBuf> = entries
                    .filter_map(|entry| match entry {
                        Ok(entry) => Some(entry.path()),
                        // An entry that cannot be read is warned
                        // about, not silently dropped: it may be a
                        // whole pack whose filters then never load
                        // with nothing said (the rule
                        // `recipe_sources::load_datapacks` follows
                        // for the same folder).
                        Err(e) => {
                            log::warn!(
                                "Horizon: datapack entry in {} not read: {e}",
                                datapacks.display()
                            );
                            None
                        }
                    })
                    .filter(|p| p.join("data").is_dir())
                    .collect();
                packs.sort();
                roots.extend(packs);
            }
            // A missing folder is no filters; an unreadable one is
            // warned about, never silently treated as empty (a
            // silently missing `remove` filter would leave recipes
            // the pack meant to delete).
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                log::warn!(
                    "Horizon: recipe filters in {} not read: {e}",
                    datapacks.display()
                );
            }
            Err(_) => {}
        }
        // One pack, one position (as in
        // `recipe_sources::load_datapacks`): a linked alias beside
        // the pack itself, or a link back to the `datapacks/` root,
        // is still that one pack at its first position. Applying it
        // again at the alias's later name would let the earlier
        // pack's filter file replace every pack between the two
        // spellings, inverting the name order above. Identity is
        // the canonical path; a root that cannot be canonicalised
        // keeps its own spelling as its identity.
        let mut seen: std::collections::HashSet<std::path::PathBuf> = Default::default();
        roots.retain(|root| {
            let identity = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            if seen.insert(identity) {
                true
            } else {
                log::warn!(
                    "Horizon: datapack {} is the same pack as an earlier root; skipped",
                    root.display()
                );
                false
            }
        });
        let mut files: std::collections::BTreeMap<String, Vec<u8>> = Default::default();
        for root in &roots {
            // Discovery and its validation are
            // `content_namespaces::datapack_namespaces`' alone (the
            // hand-rolled scan that lived here validated nothing);
            // `minecraft` joins in name order, as the scan listed it.
            let mut namespaces: Vec<String> =
                match crate::content_namespaces::datapack_namespaces(root) {
                    Ok(namespaces) => namespaces,
                    Err(e) => {
                        log::warn!(
                            "Horizon: recipe filters in {} not read: {e}",
                            root.join("data").display()
                        );
                        Vec::new()
                    }
                };
            namespaces.push("minecraft".to_owned());
            namespaces.sort();
            for ns in namespaces {
                let dir = root.join("data").join(&ns).join("recipe_filter");
                if let Some(folder) = filter_folder(&dir) {
                    for file in &folder.files {
                        // Canonical file ids, as in `load`: a later
                        // pack's `Minecraft:Vanilla.json` replaces an
                        // earlier `minecraft:vanilla`, it does not
                        // apply beside it.
                        let id =
                            crate::recipe_sources::qualified(&format!("{ns}:{}", file.name));
                        if id.is_empty() {
                            log::warn!(
                                "Horizon: recipe filter {ns}:{} skipped: not a valid id",
                                file.name
                            );
                            continue;
                        }
                        match file.bytes() {
                            Ok(bytes) => {
                                files.insert(id, bytes.to_vec());
                            }
                            Err(e) => log::warn!(
                                "Horizon: recipe filter {id} not read: {e}"
                            ),
                        }
                    }
                }
            }
        }
        let filters = Self::parse(files);
        filters.warn_unrepresentable_bedrock();
        filters
    }

    /// Bedrock rows hold concrete items only, so a filter matching
    /// or swapping by `#tag` can never fire there. Say so once, at
    /// load, instead of silently never matching (or warning once
    /// per recipe row from `apply_bedrock`).
    fn warn_unrepresentable_bedrock(&self) {
        for f in &self.filters {
            fn tag<'a>(s: &'a Option<String>) -> Option<&'a str> {
                s.as_deref().filter(|s| s.starts_with('#'))
            }
            let swap_tag = match &f.action {
                Action::ReplaceInput(from, to, _, _) | Action::ReplaceOutput(from, to, _) => {
                    [from, to]
                        .into_iter()
                        .find(|s| s.starts_with('#'))
                        .map(String::as_str)
                }
                Action::Remove => None,
            };
            if let Some(t) = tag(&f.input).or_else(|| tag(&f.output)).or(swap_tag) {
                log::warn!(
                    "Horizon: recipe filter naming {t} skipped on Bedrock: recipe rows hold concrete items, not tags"
                );
            }
        }
    }

    /// The live Bedrock load from a resolved data dir: the
    /// integrator entry point (private until wired; see the
    /// module header), for a caller holding the server
    /// config's `data_dir` and `datapacks_enabled` (the Android JNI
    /// hint and the per-OS fresh-install dir are only visible
    /// there). `enabled` false is no filters.
    #[cfg(any(test, feature = "test-support"))]
    pub fn load_bedrock_from(data_dir: &Path, enabled: bool) -> Self {
        Self::load_bedrock_from_impl(data_dir, enabled)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    fn load_bedrock_from(data_dir: &Path, enabled: bool) -> Self {
        Self::load_bedrock_from_impl(data_dir, enabled)
    }
    fn load_bedrock_from_impl(data_dir: &Path, enabled: bool) -> Self {
        if !enabled {
            return Self::default();
        }
        Self::load_datapacks(&data_dir.join("datapacks"))
    }

    /// The live Bedrock load without a config handle: `datapacks/`
    /// under the data dir resolved as `src/config.rs` resolves it
    /// as far as this crate can see -- `--data-dir` (either form,
    /// first one wins) over `VELORS_DATA_DIR`, then
    /// `POCKETRUST_DATA_DIR`, else the working directory -- honouring
    /// `datapacks-enabled` (or its `modules.datapacks` /
    /// `enable-datapacks` aliases, last line wins, the config
    /// parser's boolean spellings) in that dir's
    /// `server.properties`, overridden by
    /// `VELORS_DATAPACKS_ENABLED` / `POCKETRUST_DATAPACKS_ENABLED`
    /// as every property's env form overrides the file. The
    /// Android hint and per-OS default need
    /// [`Self::load_bedrock_from`].
    pub fn load_bedrock() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let data_dir = cli_data_dir(&args)
            .or_else(|| {
                ["VELORS_DATA_DIR", "POCKETRUST_DATA_DIR"]
                    .iter()
                    .filter_map(|k| std::env::var(k).ok())
                    .map(|v| v.trim().to_owned())
                    .find(|v| !v.is_empty())
                    .map(std::path::PathBuf::from)
            })
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let mut enabled = true;
        if let Ok(props) = std::fs::read_to_string(data_dir.join("server.properties")) {
            if let Some(v) = properties_datapacks_enabled(&props) {
                enabled = v;
            }
        }
        for k in ["VELORS_DATAPACKS_ENABLED", "POCKETRUST_DATAPACKS_ENABLED"] {
            if let Ok(v) = std::env::var(k) {
                if v.trim().is_empty() {
                    continue;
                }
                match parse_bool(&v) {
                    Some(v) => enabled = v,
                    // The config loader errors on a bad env boolean
                    // and keeps the file value; never let a typo
                    // silently flip the toggle either way.
                    None => log::warn!(
                        "Horizon: {k}={v:?} is not a boolean; datapacks toggle unchanged"
                    ),
                }
                break;
            }
        }
        Self::load_bedrock_from(&data_dir, enabled)
    }

    /// Runs the filters over one Bedrock recipe row: `id` and
    /// `kind` are qualified (`minecraft:stick`,
    /// `minecraft:crafting_shaped`), `inputs` its ingredient
    /// multiset, `pattern` the shaped cells when it has them, and
    /// `output` the result item name (count/meta stay the row's).
    /// False when a filter removes the recipe. Bare filter strings
    /// (`stick`) name the vanilla id, as `qualified` reads them.
    /// A filter matching or swapping by `#tag` never fires here
    /// (warned about once by `load_datapacks`): Bedrock rows hold
    /// concrete items only.
    pub fn apply_bedrock(
        &self,
        id: &str,
        kind: &str,
        inputs: &mut Vec<(String, i32)>,
        pattern: Option<&mut Vec<Option<String>>>,
        output: &mut String,
    ) -> bool {
        let mut pattern = pattern;
        for f in &self.filters {
            let matched = f.id.as_deref().is_none_or(|p| glob_id(p, id))
                && f.kind.as_deref().is_none_or(|p| glob_id(p, kind))
                && f.input.as_deref().is_none_or(|i| {
                    // The shaped cells are ingredients too, exactly
                    // as the JSON path reads a shaped recipe's `key`
                    // values: an `input` match that read only the
                    // multiset never fired on a row whose multiset
                    // is stale or empty while its cells hold the
                    // item, even though the swap below already
                    // counts the cells.
                    inputs.iter().any(|(n, _)| row_item_matches(n, i))
                        || pattern.as_deref().is_some_and(|cells| {
                            cells
                                .iter()
                                .flatten()
                                .any(|cell| row_item_matches(cell, i))
                        })
                })
                && f.output
                    .as_deref()
                    .is_none_or(|o| row_item_matches(output, o));
            if !matched {
                continue;
            }
            match &f.action {
                Action::Remove => return false,
                Action::ReplaceInput(from, _, bedrock_to, bedrock_skip) => {
                    // A `#tag` on either side cannot be represented
                    // (warned about once at load), and the same item
                    // under either spelling (`oak_door` ->
                    // `wooden_door`) is a no-op that must leave the
                    // row byte-for-byte alone, not rebuild it: both
                    // verdicts resolved once at parse
                    // (`bedrock_skip`), not per row.
                    if *bedrock_skip {
                        continue;
                    }
                    // No separate presence scan: the mutation loops
                    // below test exactly the inputs and cells a
                    // presence check would, so scanning first only
                    // repeated those `row_item_matches` verdicts on
                    // every row actually holding `from` (and the
                    // absent majority pays the same one scan either
                    // way). Absence is the `changed` /
                    // `cell_changed` flags staying false, which
                    // already leaves the row byte-for-byte alone --
                    // no multiset rebuild from the cells, no merge
                    // of duplicate inputs. The cells count too: a
                    // shaped row whose multiset is stale still
                    // swaps (and rebuilds the multiset from the
                    // cells below).
                    let to = bedrock_to;
                    let mut changed = false;
                    for (name, _) in inputs.iter_mut() {
                        if row_item_matches(name, from) {
                            *name = to.clone();
                            changed = true;
                        }
                    }
                    if let Some(cells) = pattern.as_deref_mut() {
                        let mut cell_changed = false;
                        for cell in cells.iter_mut().flatten() {
                            if row_item_matches(cell, from) {
                                *cell = to.clone();
                                cell_changed = true;
                            }
                        }
                        if cell_changed || changed {
                            // The multiset is derived from the cells
                            // for a shaped row; rebuild it so the two
                            // never disagree after a swap. `changed`
                            // alone is a stale multiset naming `from`
                            // the cells do not hold: swapping only the
                            // multiset left a phantom ingredient the
                            // grid never uses, beside cells that say
                            // otherwise, so the cells win there too.
                            let mut counts: std::collections::BTreeMap<String, i32> =
                                Default::default();
                            for cell in cells.iter().flatten() {
                                *counts.entry(cell.clone()).or_insert(0) += 1;
                            }
                            *inputs = counts.into_iter().collect();
                        }
                    } else if changed {
                        // Merge duplicates a swap created, first
                        // occurrence keeping its place.
                        let mut merged: Vec<(String, i32)> = Vec::new();
                        for (name, count) in inputs.drain(..) {
                            match merged.iter_mut().find(|(n, _)| *n == name) {
                                // Saturating: a malformed row's counts
                                // must not panic (debug) or wrap
                                // negative (release) on merge.
                                Some(slot) => slot.1 = slot.1.saturating_add(count),
                                None => merged.push((name, count)),
                            }
                        }
                        *inputs = merged;
                    }
                }
                Action::ReplaceOutput(from, to, bedrock_to) => {
                    if from.starts_with('#') || to.starts_with('#') {
                        continue;
                    }
                    // As above: an `output` match naming `from`
                    // itself already proved this verdict.
                    if f.output.as_deref() == Some(from.as_str())
                        || row_item_matches(output, from)
                    {
                        *output = bedrock_to.clone();
                    }
                }
            }
        }
        true
    }
}

/// An item or `#tag` string canonicalised for Bedrock matching:
/// bare ids gain the vanilla namespace through `qualified`, the
/// single owner of that rule.
fn canon_item(s: &str) -> String {
    match s.strip_prefix('#') {
        Some(tag) => format!("#{}", crate::recipe_sources::qualified(tag)),
        None => crate::recipe_sources::qualified(s),
    }
}

/// A swap target `to` as a Bedrock row must carry it: filter
/// files name the Java item (`oak_door`, `stone_slab`, `bricks`),
/// but the row, the grid matcher and CraftingData all speak the
/// Bedrock spelling (`wooden_door`, `normal_stone_slab`,
/// `brick_block`) -- writing the Java name in minted an item no
/// Bedrock table holds. The conversion inverts
/// `blocks::bedrock_java_name`, the single owner of the
/// Bedrock->Java table (no second alias table here): the list
/// below is only the recipe-row Bedrock spellings to invert it
/// over, each verified through that owner, so a name it does not
/// map is never rewritten. A `to` already in Bedrock spelling
/// (`wooden_door`), a name both registries share, and a foreign
/// namespace pass through canonicalised only. The handful of
/// Java item names whose Bedrock row spelling the block-name
/// owner does not map at all (`scute` -> `turtle_scute`,
/// `bamboo_boat` -> `bamboo_raft`, `nether_brick_item` ->
/// `netherbrick`, ...) are the explicit pairs in
/// [`ROW_ALIASES`]: without them a swap *to* those names minted
/// the Java spelling no Bedrock table holds, and matching *by*
/// them never fired on the row. The collapsing families are
/// swap-target only, never matching aliases: every `*_bed` /
/// `*_banner` and both `prismarine_bricks_wall` /
/// `dark_prismarine_wall` are the one meta-less `bed` / `banner`
/// / `prismarine_wall` row name (the crafting table's `s()`
/// rule; colour/meta stays the row's, as an output swap already
/// keeps it), so a swap *to* `red_bed` lands on `bed` instead of
/// minting a Java item no Bedrock table holds -- but matching
/// *by* `red_bed` stays unaliased, since the name-only row
/// cannot tell the colours apart and it would hit every bed.
fn bedrock_row_name(to: &str) -> String {
    const ROW_SPELLINGS: [&str; 28] = [
        "brick_block",
        "nether_brick",
        "red_nether_brick",
        "end_bricks",
        "end_brick_stairs",
        "normal_stone_slab",
        "normal_stone_stairs",
        "stone_stairs",
        "frame",
        "glow_frame",
        "lit_pumpkin",
        "noteblock",
        "wooden_button",
        "wooden_door",
        "fence_gate",
        "wooden_pressure_plate",
        "trapdoor",
        "dirt_with_roots",
        "slime",
        "snow_layer",
        "snow",
        "hardened_clay",
        "waxed_copper",
        "silver_glazed_terracotta",
        "quartz_ore",
        "magma",
        "grass",
        "golden_rail",
    ];
    let to = canon_item(to);
    match to.strip_prefix("minecraft:") {
        Some(path) => {
            // Collapsing families (see above): swap target only.
            let collapsed = match path {
                "prismarine_bricks_wall" | "dark_prismarine_wall" => Some("prismarine_wall"),
                _ if path.ends_with("_bed") && path != "bed" => Some("bed"),
                _ if path.ends_with("_banner") && path != "banner" => Some("banner"),
                _ => None,
            };
            let bedrock = collapsed
                .or_else(|| {
                    ROW_ALIASES
                        .iter()
                        .find(|(java, _)| *java == path)
                        .map(|(_, bedrock)| *bedrock)
                })
                .or_else(|| {
                    ROW_SPELLINGS
                        .iter()
                        .find(|bedrock| crate::blocks::bedrock_java_name(bedrock) == path)
                        .copied()
                });
            match bedrock {
                Some(bedrock) => format!("minecraft:{bedrock}"),
                None => to,
            }
        }
        None => to,
    }
}

/// Java item name -> Bedrock recipe-row spelling for the pairs
/// `blocks::bedrock_java_name` (a block-name table) does not
/// cover but the crafting table's `s()` alias output produces:
/// the single place both directions read, so matching by the
/// Java name and swapping to it can never disagree.
const ROW_ALIASES: [(&str, &str); 5] = [
    ("nether_brick_item", "netherbrick"),
    ("prismarine_bricks_slab", "prismarine_brick_slab"),
    ("scute", "turtle_scute"),
    ("bamboo_boat", "bamboo_raft"),
    ("bamboo_chest_boat", "bamboo_chest_raft"),
];

/// Whether Bedrock row item `row` is the item filter string
/// `filter` names. Row names are Bedrock spellings
/// (`minecraft:wooden_door`, `minecraft:normal_stone_slab`,
/// `minecraft:brick_block` -- the crafting table's `s()` alias
/// output), while a Horizon filter file names the Java item
/// (`minecraft:oak_door`, `minecraft:stone_slab`,
/// `minecraft:bricks`): comparing qualified strings alone made
/// every aliased item silently unmatchable, so `remove` /
/// `replace_*` by input, output or `from` never fired on those
/// rows. The row also reads through
/// `blocks::bedrock_java_name`, the single owner of the
/// Bedrock->Java name table, plus the [`ROW_ALIASES`] pairs it
/// does not cover, and either spelling matches, so an operator
/// writing the Bedrock name keeps working. Foreign namespaces
/// match only exactly:
/// `bedrock_java_name` is a vanilla-name table and must never
/// rewrite another namespace's path. A `#tag` filter never
/// matches a concrete row item.
fn row_item_matches(row: &str, filter: &str) -> bool {
    if filter.starts_with('#') {
        return false;
    }
    // Exact spelling (the common case) needs no canonicalisation:
    // equal strings canonicalise equally.
    if row == filter {
        return true;
    }
    // Canonical spellings (what rows and parsed filters carry)
    // canonicalise to themselves, and a bare path gains only the
    // vanilla namespace, so those comparisons -- the non-matching
    // majority, once per item per filter per row -- need neither
    // `canon_item` allocation nor the `format!` alias strings
    // below. Spellings `qualified` reads differently (inner
    // spaces, an empty namespace, upper case, odd path edges)
    // fall through to it unchanged.
    fn plain(s: &str, slash: bool) -> bool {
        // One pass: this gate runs on both sides of every
        // non-exact row/filter comparison, so the separate
        // `contains` scans it used to make (for `//` and `/.`)
        // on top of the charset scan were repeated work on the
        // same bytes. The verdict is unchanged: same charset,
        // same edge and `//` / `/.` rejections.
        let bytes = s.as_bytes();
        if bytes.is_empty()
            || matches!(bytes[0], b'.' | b'/')
            || matches!(bytes[bytes.len() - 1], b'.' | b'/')
        {
            return false;
        }
        let mut prev = 0u8;
        bytes.iter().all(|&b| {
            let ok = (matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.')
                || (slash && b == b'/'))
                && !(prev == b'/' && matches!(b, b'/' | b'.'));
            prev = b;
            ok
        })
    }
    fn canonical(s: &str) -> Option<(&str, &str)> {
        let (ns, path) = s.split_once(':')?;
        (plain(ns, false) && plain(path, true)).then_some((ns, path))
    }
    fn aliased(row_path: &str, filter_path: &str) -> bool {
        crate::blocks::bedrock_java_name(row_path) == filter_path
            || ROW_ALIASES
                .iter()
                .any(|(java, bedrock)| *bedrock == row_path && filter_path == *java)
    }
    match (canonical(row), canonical(filter)) {
        (Some((row_ns, row_path)), Some((filter_ns, filter_path))) => {
            return row_ns == "minecraft"
                && filter_ns == "minecraft"
                && aliased(row_path, filter_path);
        }
        (Some(("minecraft", row_path)), None) if plain(filter, true) => {
            return row_path == filter || aliased(row_path, filter);
        }
        (None, Some(("minecraft", filter_path))) if plain(row, true) => {
            return row == filter_path || aliased(row, filter_path);
        }
        _ => {}
    }
    let row = canon_item(row);
    let filter = canon_item(filter);
    if row == filter {
        return true;
    }
    match row.strip_prefix("minecraft:") {
        Some(path) => {
            filter == format!("minecraft:{}", crate::blocks::bedrock_java_name(path))
                || ROW_ALIASES.iter().any(|(java, bedrock)| {
                    *bedrock == path && filter == format!("minecraft:{java}")
                })
        }
        None => false,
    }
}

/// The config parser's boolean spellings (`src/config.rs`
/// `parse_bool`): anything else is not a boolean.
fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

/// `--data-dir <path>` / `--data-dir=<path>` from the process
/// args, first valid one wins, mirroring `src/config.rs`
/// `parse_cli`: a missing, empty or (spaced form) flag-like
/// value is not a directory, and neither is a space-padded
/// one -- the config parser rejects `--data-dir " /srv "`
/// rather than creating a
/// padded directory split from the install, so accepting it
/// here read `datapacks/` (and `server.properties`) from a
/// folder the server itself never uses. A rejected padded
/// spaced value is still consumed, as there, so it is not
/// re-read as an argument of its own; a later valid
/// `--data-dir` then still sets the dir, as there. Interior
/// spaces (`/srv/my dir`) stay valid.
fn cli_data_dir(args: &[String]) -> Option<std::path::PathBuf> {
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--data-dir" {
            match args.get(i + 1) {
                Some(v) if !v.trim().is_empty() && !v.starts_with('-') => {
                    if v.trim() == v.as_str() {
                        return Some(std::path::PathBuf::from(v));
                    }
                    i += 1;
                }
                _ => {}
            }
        } else if let Some(v) = arg.strip_prefix("--data-dir=") {
            // The `=` form is how a dash-leading directory stays
            // available (`--data-dir=-foo`): `main.rs` and the
            // config parser accept it verbatim, only the spaced
            // form reads a flag-like value as a missing one.
            // Rejecting it here loaded filters from the env/cwd
            // fallback instead of the server's own data dir.
            if !v.trim().is_empty() && v.trim() == v {
                return Some(std::path::PathBuf::from(v));
            }
        }
        i += 1;
    }
    None
}

/// `datapacks-enabled` (or an alias) from `server.properties`
/// text, as the config parser reads it: BOM and `#`/`!` comments
/// skipped, last valid line wins, a bad boolean leaves the
/// running value. `None` when no line sets it. The key
/// canonicalises as `src/config.rs` `canonical_key` does --
/// surrounding space and BOM, case, and `_` for `-` all name the
/// same property -- so `DATAPACKS_ENABLED=false` or
/// `enable_datapacks=off`, which the config loader honours as
/// disabling datapacks, cannot leave this loader still removing
/// and rewriting recipes from the folder the operator turned off.
fn properties_datapacks_enabled(props: &str) -> Option<bool> {
    let props = props.strip_prefix('\u{feff}').unwrap_or(props);
    let mut enabled = None;
    for line in props.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k
                .trim()
                .trim_start_matches('\u{feff}')
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-");
            if matches!(
                k.as_str(),
                "datapacks-enabled" | "modules.datapacks" | "enable-datapacks"
            ) {
                if let Some(v) = parse_bool(v) {
                    enabled = Some(v);
                }
            }
        }
    }
    enabled
}

/// `glob` for an id/type pattern: a pattern with no namespace also
/// matches the id's path alone (`*_planks`, `crafting_*`), and a
/// bare id/type (a recipe JSON `"type": "crafting_shapeless"`)
/// names the vanilla id, as a bare item string does -- without
/// the second reading a qualified pattern (`minecraft:crafting_*`)
/// fired on the Bedrock row, whose kind is qualified, yet never
/// on the JSON recipe it was merged from. An empty id (a recipe
/// with no `type`, read as `""`) names nothing, so it must not
/// become `minecraft:` for a `minecraft:*` pattern to match.
fn glob_id(pattern: &str, id: &str) -> bool {
    glob(pattern, id)
        || (!pattern.contains(':')
            && id
                .split_once(':')
                .is_some_and(|(_, path)| glob(pattern, path)))
        || (!id.is_empty()
            && !id.contains(':')
            && match pattern
                .strip_prefix("minecraft:")
                .or_else(|| pattern.strip_prefix("*:"))
            {
                // The bare id names `minecraft:{id}`, whose only
                // colon follows the literal namespace: a pattern
                // opening with that namespace (the common
                // qualified filter) or with `*:` (whose star can
                // only consume that namespace) matches exactly
                // when its remainder matches the bare id. Building
                // the qualified string instead allocated once per
                // filter per recipe whose id/type was bare, for a
                // verdict the remainder already decides. Any
                // other pattern shape (`mine*:stick`) still reads
                // the built string unchanged.
                Some(rest) => glob(rest, id),
                None => glob(pattern, &format!("minecraft:{id}")),
            })
}

/// Whether an id/tag string names no path at all (`#`, `:`,
/// `minecraft:`, `#minecraft:`): it could never match a recipe,
/// item or tag, so it is a typo to reject at parse, not a filter
/// that silently never fires. A glob `*` is a path.
fn empty_path(s: &str) -> bool {
    let s = s.strip_prefix('#').unwrap_or(s);
    match s.split_once(':') {
        Some((_, path)) => path.trim().is_empty(),
        None => s.is_empty(),
    }
}

/// Whether an input/output/swap string names a real item or
/// `#tag`. Only `id`/`type` are globs: a `*` here, a space, or a
/// second colon (`a:b:c`) could never match a recipe item, and
/// as a swap `to` it would be written into the recipe (on
/// Bedrock, into the served row) as an item no table holds.
/// Canonicalisation is `qualified`'s alone, through
/// [`canon_item`]: a string it cannot read is not an item.
fn valid_item(s: &str) -> bool {
    !s.contains('*') && !canon_item(s).trim_start_matches('#').is_empty()
}

/// Whether an `id`/`type` glob can ever match. Only the `*`
/// marker is extra over an identifier: a space, a `#`, an empty
/// namespace (`:stick` -- `glob_id` reads a pattern with a colon
/// as a whole id, so it matches neither `minecraft:stick` nor
/// the path alone), a second colon, or any other charset
/// violation could never match a recipe id or type, so it is a
/// typo to skip with a warning like a bad item string, not a
/// filter that silently never fires. Substituting a plain
/// letter for each `*` lets `qualified`, the single owner of
/// the identifier rule, judge the rest.
fn valid_glob(s: &str) -> bool {
    !s.starts_with('#')
        && !s.starts_with(':')
        && !s.chars().any(char::is_whitespace)
        && !crate::recipe_sources::qualified(&s.replace('*', "x")).is_empty()
}

impl Filter {
    fn parse(v: &Value) -> Result<Self, String> {
        let obj = v.as_object().ok_or("not an object")?;
        let text = |k: &str| -> Result<Option<String>, String> {
            match obj.get(k) {
                None => Ok(None),
                // An empty match string is a typo, not a pattern: it
                // would match a recipe with no `type` (read as `""`)
                // or an empty id, so reject it like a bad key.
                // Identifiers are lowercase-only (see
                // `recipe_sources::qualified`, the single owner of that
                // rule for whole ids): an uppercase match string could
                // never match a recipe id, type or item, so it is
                // normalized here instead of silently never firing.
                // The `*` glob marker is unaffected.
                Some(Value::String(s))
                    if !s.trim().is_empty()
                        && !empty_path(s.trim())
                        // `input`/`output` name one item or tag,
                        // never a glob (see `valid_item`); an
                        // `id`/`type` glob must still be an
                        // identifier plus `*`s (see `valid_glob`).
                        && (match k {
                            "id" | "type" => {
                                valid_glob(&s.trim().to_ascii_lowercase())
                            }
                            _ => valid_item(&s.trim().to_ascii_lowercase()),
                        }) =>
                {
                    Ok(Some(s.trim().to_ascii_lowercase()))
                }
                Some(Value::String(_)) => {
                    Err(format!("`{k}` is empty or names no item or path"))
                }
                Some(_) => Err(format!("`{k}` is not a string")),
            }
        };
        let swap = |k: &str| -> Result<Option<(String, String)>, String> {
            let Some(s) = obj.get(k) else {
                return Ok(None);
            };
            // Unknown keys inside the swap are typos too (e.g. `From`),
            // and an empty `from`/`to` would rewrite empty strings in
            // the recipe or blank an item id out; reject both rather
            // than silently widening or corrupting.
            if let Some(swap_obj) = s.as_object() {
                for key in swap_obj.keys() {
                    if !matches!(key.as_str(), "from" | "to") {
                        return Err(format!("unknown key `{key}` in `{k}`"));
                    }
                }
            }
            match (s["from"].as_str(), s["to"].as_str()) {
                // Same lowercase normalization as the match keys: an
                // uppercase `from` could never match an item, and an
                // uppercase `to` would mint an id no table holds.
                // Canonicalise through `canon_item`, not just trim/
                // lowercase: `valid_item` accepts spellings
                // `qualified` reads (`minecraft : bone`, `:torch`,
                // `#c : rods`), and storing those verbatim wrote
                // them into the recipe JSON as ids no loader holds.
                (Some(from), Some(to))
                    if valid_item(&from.trim().to_ascii_lowercase())
                        && valid_item(&to.trim().to_ascii_lowercase()) =>
                {
                    Ok(Some((
                        canon_item(&from.trim().to_ascii_lowercase()),
                        canon_item(&to.trim().to_ascii_lowercase()),
                    )))
                }
                _ => Err(format!(
                    "`{k}` needs `from` and `to` strings naming an item or tag"
                )),
            }
        };
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "id" | "type" | "input" | "output" | "remove" | "replace_input" | "replace_output"
            ) {
                return Err(format!("unknown key `{k}`"));
            }
        }
        let mut actions = Vec::new();
        match obj.get("remove") {
            None | Some(Value::Bool(false)) => {}
            Some(Value::Bool(true)) => actions.push(Action::Remove),
            Some(_) => return Err("`remove` is not a boolean".into()),
        }
        if let Some((from, to)) = swap("replace_input")? {
            let bedrock_to = bedrock_row_name(&to);
            // The Bedrock skip verdict (see `Action`): a `#tag`
            // on either side, or the same item under either
            // spelling. Judged here, once, instead of on every
            // recipe row the filter matches.
            let bedrock_skip = from.starts_with('#')
                || to.starts_with('#')
                || row_item_matches(&bedrock_to, &from);
            actions.push(Action::ReplaceInput(from, to, bedrock_to, bedrock_skip));
        }
        if let Some((from, to)) = swap("replace_output")? {
            let bedrock_to = bedrock_row_name(&to);
            actions.push(Action::ReplaceOutput(from, to, bedrock_to));
        }
        let [action] = <[Action; 1]>::try_from(actions)
            .map_err(|_| "needs exactly one of `remove`, `replace_input`, `replace_output`")?;
        Ok(Self {
            id: text("id")?,
            kind: text("type")?,
            // Canonicalise the match items once, here, exactly as
            // the swap `from`/`to` above: a bare or oddly spelled
            // input/output (`stick`, `:torch`, `minecraft : stick`,
            // `#c : rods`) names the same item on every recipe, so
            // storing it verbatim made `contains` re-run
            // `canon_item` (an allocation plus an identifier
            // parse) for every filter on every recipe. The
            // verdicts are unchanged: every reader of these fields
            // (`contains`, `row_item_matches`, the Bedrock tag
            // warning) already read them through that same
            // canonicalisation.
            input: text("input")?.map(|s| canon_item(&s)),
            output: text("output")?.map(|s| canon_item(&s)),
            action,
        })
    }

    fn matches(&self, id: &str, recipe: &Value) -> bool {
        // Bare id/type patterns match the path alone, exactly as
        // `apply_bedrock` reads them through `glob_id`: the same
        // filter file must not fire on the Bedrock row yet silently
        // never match the JSON recipe it was merged from.
        self.id.as_deref().is_none_or(|p| glob_id(p, id))
            && self
                .kind
                .as_deref()
                .is_none_or(|p| glob_id(p, recipe["type"].as_str().unwrap_or("")))
            && self
                .input
                .as_deref()
                .is_none_or(|i| contains(recipe, i, false, false))
            && self
                .output
                .as_deref()
                .is_none_or(|o| contains(recipe, o, false, true))
    }
}

/// `pattern` with `*` as any run of characters, against `s`.
/// Allocation-free: this runs per filter per recipe row, so the
/// split parts are walked in place instead of collected.
fn glob(pattern: &str, s: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = s.strip_prefix(first) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            // The last part must end the string.
            return rest.len() >= part.len() && rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    false
}

/// The item a string at `key` names: a `tag` key's value is a tag without
/// its `#` (`{"tag": "c:ingots"}`).
fn named(key: Option<&str>, s: &str) -> String {
    if key == Some("tag") {
        format!("#{s}")
    } else {
        s.to_owned()
    }
}

/// Whether the string `s` at `key` names the filter item `item`
/// (whose canonical form is `canon`). Canonical spellings
/// canonicalise to themselves and a bare path gains only the
/// vanilla namespace, so those -- the non-matching majority,
/// once per string node per filter -- compare without the
/// `named`/`canon_item` allocations. The fast path takes only
/// a strict subset (no dots, no empty path segments); any
/// spelling `qualified` might read differently (inner spaces,
/// upper case, odd edges) falls through to it unchanged.
fn item_string_matches(key: Option<&str>, s: &str, item: &str, canon: &str) -> bool {
    // Exact spelling: a `tag` key's value is the tag without
    // its `#`, so it only ever exact-matches a `#tag` filter.
    if (key != Some("tag") && s == item)
        || (key == Some("tag") && item.strip_prefix('#') == Some(s))
    {
        return true;
    }
    fn strict(s: &str, slash: bool) -> bool {
        // One pass, as in `row_item_matches`' gate: the `//`
        // rejection rides the charset scan instead of rescanning
        // the same bytes. The verdict is unchanged.
        let bytes = s.as_bytes();
        if bytes.is_empty() || bytes[0] == b'/' || bytes[bytes.len() - 1] == b'/' {
            return false;
        }
        let mut prev = 0u8;
        bytes.iter().all(|&b| {
            let ok = (matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')
                || (slash && b == b'/'))
                && !(prev == b'/' && b == b'/');
            prev = b;
            ok
        })
    }
    fn canonical(s: &str) -> bool {
        s.split_once(':')
            .is_some_and(|(ns, path)| strict(ns, false) && strict(path, true))
    }
    if key == Some("tag") {
        if canonical(s) {
            return canon.strip_prefix('#') == Some(s);
        }
        if strict(s, true) {
            return canon.strip_prefix("#minecraft:") == Some(s);
        }
    } else {
        if canonical(s) {
            return s == canon;
        }
        if strict(s, true) {
            return canon.strip_prefix("minecraft:") == Some(s);
        }
    }
    canon_item(&named(key, s)) == canon
}

/// Whether `item` is among `v`'s inputs (`outputs` false) or outputs
/// (`outputs` true). `inside` says the walk is already under an output key.
fn contains(v: &Value, item: &str, inside: bool, outputs: bool) -> bool {
    // `item` is already canonical: `Filter::parse` canonicalises
    // the input/output match strings once at load, so this walk
    // (per filter per recipe) neither allocates nor re-parses it.
    let canon = item;
    fn walk(
        v: &Value,
        key: Option<&str>,
        item: &str,
        canon: &str,
        inside: bool,
        outputs: bool,
    ) -> bool {
        // `inside` only ever turns true (under an output key),
        // so an input search (`outputs` false) that has entered
        // an output subtree can never match below it: prune the
        // whole subtree instead of walking every result string
        // for every input filter.
        if inside && !outputs {
            return false;
        }
        match v {
            // Canonical both sides: a bare `stick` in the filter
            // or the recipe names `minecraft:stick`, as on Bedrock.
            // An exact spelling (or a `tag` key's value against
            // the `#tag`) needs no canonicalisation at all.
            Value::String(s) => {
                inside == outputs && item_string_matches(key, s, item, canon)
            }
            Value::Array(a) => a
                .iter()
                .any(|v| walk(v, key, item, canon, inside, outputs)),
            Value::Object(o) => o.iter().any(|(k, v)| {
                !NOT_ITEMS.contains(&k.as_str())
                    && walk(
                        v,
                        Some(k),
                        item,
                        canon,
                        inside || OUTPUT_KEYS.contains(&k.as_str()),
                        outputs,
                    )
            }),
            _ => false,
        }
    }
    walk(v, None, item, canon, inside, outputs)
}

/// Swaps every input (`outputs` false) or output that is `from` for `to`.
fn replace(v: &mut Value, from: &str, to: &str, inside: bool, outputs: bool) {
    // `from` is already canonical: the swap parse canonicalises
    // it once at load, so this walk (per matched filter per
    // recipe) neither allocates nor re-parses it.
    let canon_from = from;
    fn walk(
        v: &mut Value,
        key: Option<&str>,
        from: &str,
        canon_from: &str,
        to: &str,
        inside: bool,
        outputs: bool,
    ) {
        // As in `contains`: `inside` only ever turns true, so
        // an input swap (`outputs` false) inside an output
        // subtree can neither match a string nor rename an
        // `item`/`tag` key below it. Prune the subtree instead
        // of walking every result node for every input swap.
        if inside && !outputs {
            return;
        }
        match v {
            Value::String(s) => {
                if inside == outputs && item_string_matches(key, s, from, canon_from) {
                    // A `tag` key holds the tag without its `#`.
                    *s = match key {
                        Some("tag") => to.trim_start_matches('#').to_owned(),
                        _ => to.to_owned(),
                    };
                }
            }
            Value::Array(a) => a
                .iter_mut()
                .for_each(|v| walk(v, key, from, canon_from, to, inside, outputs)),
            Value::Object(o) => {
                // An ingredient object names its kind in the key:
                // `{"item": "minecraft:stick"}` vs `{"tag": "c:rods"}`.
                // Swapping across kinds must rename the key too, or the
                // result names a tag after an item (or an item `#tag`),
                // which no loader reads as the intended ingredient.
                let rename = ["item", "tag"].into_iter().find_map(|k| {
                    let s = o.get(k)?.as_str()?;
                    let want = if to.starts_with('#') { "tag" } else { "item" };
                    (inside == outputs
                        && item_string_matches(Some(k), s, from, canon_from)
                        && k != want
                        && !o.contains_key(want))
                    .then_some((k, want))
                });
                if let Some((old, new)) = rename {
                    o.remove(old);
                    o.insert(
                        new.to_owned(),
                        Value::String(to.trim_start_matches('#').to_owned()),
                    );
                }
                // An object naming both `item` and `tag` is malformed;
                // when a cross-kind swap cannot rename (the target key
                // is taken) the string walk below would still rewrite
                // the matched value in place, minting `{"item": "#tag"}`
                // beside the existing `tag`. Skip only that cross-kind
                // rewrite: a same-kind swap (`item` -> item, `tag` ->
                // tag) rewrites in place safely and still applies.
                let both_kinds = o.contains_key("item") && o.contains_key("tag");
                for (k, v) in o.iter_mut() {
                    if both_kinds
                        && ((k == "item" && to.starts_with('#'))
                            || (k == "tag" && !to.starts_with('#')))
                    {
                        continue;
                    }
                    if !NOT_ITEMS.contains(&k.as_str()) {
                        let inside = inside || OUTPUT_KEYS.contains(&k.as_str());
                        walk(v, Some(k), from, canon_from, to, inside, outputs);
                    }
                }
            }
            _ => {}
        }
    }
    walk(v, None, from, canon_from, to, inside, outputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn filters(v: Value) -> RecipeFilters {
        RecipeFilters::parse([("test:f".to_owned(), v.to_string().into_bytes())].into())
    }

    #[test]
    fn globs_match_runs() {
        assert!(glob("minecraft:*_planks", "minecraft:oak_planks"));
        assert!(glob("*", "anything"));
        assert!(glob("a*b*c", "a-x-b-y-c"));
        assert!(!glob("a*b*c", "a-x-c"));
        assert!(!glob("minecraft:oak", "minecraft:oak_planks"));
        assert!(glob("*:oak_*", "mod:oak_log"));
        assert!(!glob("ab*ba", "aba"));
        // Consecutive and repeated stars (the allocation-free walk
        // must keep the collected-parts semantics).
        assert!(glob("a**c", "abc"));
        assert!(glob("**", "anything"));
        assert!(glob("a*b*b", "abb"));
        assert!(!glob("a*b*b", "ab"));
        assert!(glob("*a*a", "aa"));
        assert!(!glob("*a*a", "a"));
    }

    #[test]
    fn remove_by_id_type_and_items() {
        let planks = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["#minecraft:oak_logs"], "result": {"id": "minecraft:oak_planks", "count": 4}});
        let f = filters(json!({"filters": [{"id": "minecraft:*_planks", "remove": true}]}));
        assert!(!f.apply("minecraft:oak_planks", &mut planks.clone()));
        assert!(f.apply("minecraft:stick", &mut planks.clone()));
        // The input and output keys look on their own side only.
        let f = filters(json!({"filters": [{"output": "#minecraft:oak_logs", "remove": true}]}));
        assert!(f.apply("x:y", &mut planks.clone()));
        let f = filters(json!({"filters": [{"input": "#minecraft:oak_logs",
            "type": "minecraft:crafting_*", "remove": true}]}));
        assert!(!f.apply("x:y", &mut planks.clone()));
        let f = filters(
            json!({"filters": [{"output": "minecraft:oak_planks", "type": "minecraft:smelting", "remove": true}]}),
        );
        assert!(f.apply("x:y", &mut planks.clone()));
    }

    #[test]
    fn bare_ids_match_json_recipes_as_on_bedrock() {
        // The Bedrock row path canonicalises bare ids/types; the
        // JSON path used to compare raw strings, so the same
        // filter fired on the served row but never on the recipe
        // JSON `recipe_sources` merged.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:stick", {"tag": "planks"}],
            "result": {"id": "torch"}});
        let f = filters(json!({"filters": [
            {"id": "*_torch", "type": "crafting_*", "input": "stick",
             "output": "minecraft:torch",
             "replace_input": {"from": "minecraft:stick", "to": "minecraft:bone"}},
            {"replace_input": {"from": "#minecraft:planks", "to": "#minecraft:logs"}}
        ]}));
        assert!(f.apply("minecraft:torch", &mut recipe));
        assert_eq!(recipe["ingredients"][0], "minecraft:bone");
        assert_eq!(recipe["ingredients"][1], json!({"tag": "minecraft:logs"}));
    }

    #[test]
    fn qualified_patterns_match_bare_recipe_id_and_type() {
        // The mirror of the bare-pattern reading above: a bare
        // recipe id/type names the vanilla id, so a qualified
        // pattern fires on it exactly as on the qualified
        // Bedrock row. A foreign namespace still does not match
        // the bare name, and a recipe with no `type` (read as
        // `""`) is not `minecraft:` for `minecraft:*` to match.
        let mut recipe = json!({"type": "crafting_shapeless",
            "ingredients": ["minecraft:oak_planks"],
            "result": {"id": "minecraft:stick"}});
        let f = filters(json!({"filters": [
            {"id": "minecraft:stick", "type": "minecraft:crafting_*",
             "remove": true}
        ]}));
        assert!(!f.apply("stick", &mut recipe));
        let f = filters(json!({"filters": [
            {"id": "other:stick", "remove": true},
            {"type": "minecraft:*", "remove": true}
        ]}));
        assert!(f.apply("stick", &mut json!({})));
        assert!(glob_id("*:stick", "stick"));
        assert!(!glob_id("minecraft:stick", "other:stick"));
        // The allocation-free bare-id readings keep every
        // verdict of matching against `minecraft:{id}`: the
        // literal-namespace and `*:` remainders decide, a
        // second literal colon can never match the bare id,
        // and other pattern shapes still read the built
        // qualified string.
        assert!(glob_id("minecraft:crafting_*", "crafting_shaped"));
        assert!(!glob_id("minecraft:crafting_*", "smelting"));
        assert!(glob_id("*:*_planks", "oak_planks"));
        assert!(!glob_id("*:torch", "stick"));
        assert!(!glob_id("minecraft:*:stick", "stick"));
        assert!(!glob_id("minecraft:*", ""));
        assert!(glob_id("mine*:stick", "stick"));
        assert!(!glob_id("other*:stick", "stick"));
    }

    #[test]
    fn swaps_reach_mod_types_and_tag_objects() {
        let mut machine = json!({"type": "gtceu:macerator",
            "inputs": {"item": [{"tag": "c:ingots/iron"}, "minecraft:iron_ingot"]},
            "outputs": {"item": ["minecraft:iron_ingot"]}});
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "#c:ingots/iron", "to": "#c:ingots/gold"}},
            {"type": "gtceu:*", "replace_output": {"from": "minecraft:iron_ingot", "to": "gtceu:iron_dust"}}
        ]}));
        assert!(f.apply("gtceu:macerator/iron", &mut machine));
        assert_eq!(machine["inputs"]["item"][0]["tag"], "c:ingots/gold");
        // Only outputs were swapped for the item: the input stays.
        assert_eq!(machine["inputs"]["item"][1], "minecraft:iron_ingot");
        assert_eq!(machine["outputs"]["item"][0], "gtceu:iron_dust");
        // `type` is never an item.
        assert_eq!(machine["type"], "gtceu:macerator");
    }

    #[test]
    fn swaps_across_item_and_tag_rename_the_key() {
        // `{"tag": ...}` swapped to an item must become `{"item": ...}`,
        // not a tag named after the item; and the reverse.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": [{"tag": "c:rods"}, {"item": "minecraft:iron_ingot"}],
            "result": {"id": "minecraft:stick"}});
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "#c:rods", "to": "minecraft:stick"}},
            {"replace_input": {"from": "minecraft:iron_ingot", "to": "#c:ingots/iron"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(recipe["ingredients"][0], json!({"item": "minecraft:stick"}));
        assert_eq!(recipe["ingredients"][1], json!({"tag": "c:ingots/iron"}));
    }

    #[test]
    fn pattern_rows_and_conditions_are_not_items() {
        // The shaped pattern's rows are key symbols, and condition
        // strings say when the recipe loads: neither is an input, so
        // neither matches nor is rewritten.
        let mut shaped = json!({"type": "minecraft:crafting_shaped",
            "pattern": ["###"],
            "key": {"#": "minecraft:oak_planks"},
            "fabric:load_conditions": [{"condition": "fabric:item_tags_populated",
                "values": ["#minecraft:oak_planks"]}],
            "result": {"id": "minecraft:crafting_table"}});
        let f = filters(json!({"filters": [
            {"input": "###", "remove": true},
            {"replace_input": {"from": "###", "to": "minecraft:stick"}},
            {"replace_input": {"from": "#minecraft:oak_planks", "to": "#minecraft:logs"}}
        ]}));
        assert!(f.apply("minecraft:crafting_table", &mut shaped));
        assert_eq!(shaped["pattern"], json!(["###"]));
        assert_eq!(
            shaped["fabric:load_conditions"][0]["values"],
            json!(["#minecraft:oak_planks"])
        );
    }

    #[test]
    fn uppercase_filter_strings_normalize_to_identifiers() {
        // Identifiers are lowercase-only: an uppercase filter used to
        // silently never match, and an uppercase `to` minted an id no
        // table holds.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:stick"], "result": {"id": "minecraft:torch"}});
        let f = filters(json!({"filters": [
            {"id": "Minecraft:*", "input": " Minecraft:Stick ",
             "replace_output": {"from": "MINECRAFT:TORCH", "to": "Minecraft:Soul_Torch"}}
        ]}));
        assert!(f.apply("minecraft:torch", &mut recipe));
        assert_eq!(recipe["result"]["id"], "minecraft:soul_torch");
        // Whitespace-only match strings are empty, not a pattern that
        // matches a recipe with no `type`.
        let f = filters(json!({"filters": [{"type": "  ", "remove": true}]}));
        assert!(f.is_empty());
    }

    #[test]
    fn swap_targets_are_canonicalised_not_written_verbatim() {
        // `valid_item` accepts spellings `qualified` reads (inner
        // spaces, an empty namespace); storing the swap verbatim
        // wrote `minecraft : bone` / `:soul_torch` / `c : sticks`
        // into the recipe JSON as ids no loader holds.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:stick", {"item": "minecraft:iron_ingot"}],
            "result": {"id": "minecraft:torch"}});
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": " Minecraft : Bone "}},
            {"replace_input": {"from": "minecraft:iron_ingot", "to": "#c : sticks"}},
            {"replace_output": {"from": "minecraft:torch", "to": ":soul_torch"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(recipe["ingredients"][0], "minecraft:bone");
        assert_eq!(recipe["ingredients"][1], json!({"tag": "c:sticks"}));
        assert_eq!(recipe["result"]["id"], "minecraft:soul_torch");
    }

    #[test]
    fn an_object_naming_both_item_and_tag_is_left_alone() {
        // A cross-kind swap cannot rename when the target key is
        // taken; rewriting in place would mint `{"item": "#tag"}`
        // beside the existing `tag`.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": [{"item": "minecraft:stick", "tag": "c:rods"}],
            "result": {"id": "minecraft:torch"}});
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "#c:sticks"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(
            recipe["ingredients"][0],
            json!({"item": "minecraft:stick", "tag": "c:rods"})
        );
        // A same-kind swap rewrites in place safely and applies.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:torch"}},
            {"replace_input": {"from": "#c:rods", "to": "#c:sticks"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(
            recipe["ingredients"][0],
            json!({"item": "minecraft:torch", "tag": "c:sticks"})
        );
    }

    #[test]
    fn bad_filters_are_skipped_not_widened() {
        let f = filters(json!({"filters": [
            {"Id": "minecraft:stick", "remove": true},
            {"id": "minecraft:stick"},
            {"remove": true, "replace_input": {"from": "a:b", "to": "c:d"}},
            {"replace_input": {"from": "a:b"}},
            {"type": "", "remove": true},
            {"replace_input": {"from": "", "to": "c:d"}},
            {"replace_output": {"from": "a:b", "to": ""}},
            {"replace_input": {"from": "a:b", "to": "c:d", "From": "e:f"}},
            {"input": "#", "remove": true},
            {"input": "minecraft:", "remove": true},
            {"replace_input": {"from": "#minecraft:", "to": "c:d"}},
            {"replace_output": {"from": "a:b", "to": ":"}},
            // Only `id`/`type` are globs: a `*`, a space or a
            // second colon in an item string never matches, and
            // as a swap target would mint an item no table holds.
            {"input": "minecraft:*_planks", "remove": true},
            {"output": "minecraft:oak planks", "remove": true},
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:*"}},
            {"replace_output": {"from": "a:b:c", "to": "c:d"}},
            {"replace_output": {"from": "a:b", "to": "#c:tags *"}},
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:oak planks"}}
        ]}));
        assert!(f.is_empty());
        assert!(RecipeFilters::parse([("t:f".to_owned(), b"{nope".to_vec())].into()).is_empty());
    }

    #[test]
    fn invalid_id_and_type_globs_are_skipped_not_silently_dead() {
        // `id`/`type` bypassed item validation, so a glob that is
        // no identifier plus `*`s loaded yet could never match:
        // a space, a `#`, an empty namespace, a second colon.
        let f = filters(json!({"filters": [
            {"id": "minecraft:oak planks", "remove": true},
            {"id": ":stick", "remove": true},
            {"id": "a:b:c", "remove": true},
            {"type": "#minecraft:crafting_shaped", "remove": true},
            {"type": "minecraft : crafting_*", "remove": true}
        ]}));
        assert!(f.is_empty());
        // Real globs still load and fire, bare and qualified.
        let f = filters(json!({"filters": [
            {"id": "*_planks", "type": "crafting_*", "remove": true},
            {"id": "*:*", "remove": true}
        ]}));
        assert_eq!(f.filters.len(), 2);
        let mut recipe = json!({"type": "minecraft:crafting_shapeless"});
        assert!(!f.apply("minecraft:oak_planks", &mut recipe));
    }

    #[test]
    fn packs_replace_a_mods_file_and_files_apply_in_id_order() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-filters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("data/mymod/recipe_filter");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            root.join(crate::content_namespaces::MARKER),
            json!(["mymod"]).to_string(),
        )
        .unwrap();
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        std::fs::write(dir.join("a.json"), remove_sticks.to_string()).unwrap();
        let swap = json!({"filters": [{"replace_output": {"from": "minecraft:stone", "to": "minecraft:dirt"}}]});
        std::fs::write(dir.join("b.json"), swap.to_string()).unwrap();
        let mut stone = json!({"type": "minecraft:smelting", "ingredient": "minecraft:cobblestone", "result": {"id": "minecraft:stone"}});
        let f = RecipeFilters::load(&root, &PackOverlay::NONE);
        assert!(!f.apply("minecraft:stick", &mut json!({})));
        assert!(f.apply("minecraft:stone", &mut stone));
        assert_eq!(stone["result"]["id"], "minecraft:dirt");
        // A pack's file of the same id replaces the mod's: sticks stay.
        let files = vec![(
            "recipe_filter/mymod:a".to_owned(),
            vec![json!({"filters": []}).to_string().into_bytes()],
        )];
        let f = RecipeFilters::load(&root, &PackOverlay::new(&files));
        assert!(f.apply("minecraft:stick", &mut json!({})));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The root's `data/minecraft/recipe_filter/` loads even with no
    /// content-mod marker (`namespaces` never lists `minecraft`), and a
    /// pack's file of the same `minecraft:` id replaces it.
    #[test]
    fn root_minecraft_namespace_filters_load() {
        let root = std::env::temp_dir()
            .join(format!("horizon-recipe-filters-mc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe_filter");
        std::fs::create_dir_all(&dir).unwrap();
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        std::fs::write(dir.join("vanilla.json"), remove_sticks.to_string()).unwrap();
        let f = RecipeFilters::load(&root, &PackOverlay::NONE);
        assert!(!f.apply("minecraft:stick", &mut json!({})));
        let files = vec![(
            "recipe_filter/minecraft:vanilla".to_owned(),
            vec![json!({"filters": []}).to_string().into_bytes()],
        )];
        let f = RecipeFilters::load(&root, &PackOverlay::new(&files));
        assert!(f.apply("minecraft:stick", &mut json!({})));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A `recipe_filter` that is there but cannot be listed (a
    /// plain file where the folder belongs) skips only its own
    /// namespace -- warned about by `filter_folder`, not silently
    /// read as absent -- while another namespace's filters in
    /// the same pack still load. A genuinely missing folder is
    /// the silent absence.
    #[test]
    fn unlistable_filter_folder_skips_only_its_namespace() {
        let root = std::env::temp_dir()
            .join(format!("horizon-recipe-filters-baddir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bad = root.join("datapacks/data/minecraft/recipe_filter");
        std::fs::create_dir_all(bad.parent().unwrap()).unwrap();
        std::fs::write(&bad, "not a folder").unwrap();
        let good = root.join("datapacks/data/mymod/recipe_filter");
        std::fs::create_dir_all(&good).unwrap();
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        std::fs::write(good.join("a.json"), remove_sticks.to_string()).unwrap();
        assert!(filter_folder(&root.join("datapacks/data/nope/recipe_filter")).is_none());
        assert!(filter_folder(&bad).is_none());
        assert!(filter_folder(&good).is_some());
        let f = RecipeFilters::load_datapacks(&root.join("datapacks"));
        assert!(!f.apply("minecraft:stick", &mut json!({})));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Bedrock row form: bare ids/types match, an input swap
    /// rewrites pattern cells and the derived multiset together, an
    /// output swap renames only the item, a `#tag` target is
    /// skipped, and `remove` drops the row.
    #[test]
    fn bedrock_rows_are_filtered_in_place() {
        let f = filters(json!({"filters": [
            {"input": "oak_planks", "replace_input": {"from": "minecraft:oak_planks", "to": "birch_planks"}},
            {"type": "crafting_*", "replace_output": {"from": "stick", "to": "minecraft:torch"}},
            {"replace_input": {"from": "minecraft:birch_planks", "to": "#minecraft:planks"}}
        ]}));
        let mut inputs = vec![("minecraft:oak_planks".to_owned(), 2)];
        let mut cells = vec![
            Some("minecraft:oak_planks".to_owned()),
            Some("minecraft:oak_planks".to_owned()),
        ];
        let mut output = "minecraft:stick".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:stick",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:birch_planks".to_owned(), 2)]);
        assert!(cells
            .iter()
            .flatten()
            .all(|c| c == "minecraft:birch_planks"));
        assert_eq!(output, "minecraft:torch");
        // Shapeless duplicates a swap creates merge into one entry.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:torch"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:stick".to_owned(), 1),
            ("minecraft:torch".to_owned(), 2),
        ];
        let mut output = "minecraft:stone".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:torch".to_owned(), 3)]);
        let f = filters(json!({"filters": [{"id": "*_planks", "remove": true}]}));
        assert!(!f.apply_bedrock(
            "minecraft:oak_planks",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
    }

    /// Operator packs under `datapacks/`: every namespace is read
    /// with no marker, and a later pack's file replaces an earlier
    /// pack's file of the same id.
    #[test]
    fn datapack_folders_load_without_a_marker() {
        let root = std::env::temp_dir()
            .join(format!("horizon-recipe-filters-dp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        for (pack, body) in [
            ("a-pack", remove_sticks.to_string()),
            ("b-pack", json!({"filters": []}).to_string()),
        ] {
            let dir = root.join(pack).join("data/minecraft/recipe_filter");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("vanilla.json"), body).unwrap();
        }
        // b-pack's empty file replaced a-pack's: sticks stay.
        let f = RecipeFilters::load_datapacks(&root);
        assert!(f.is_empty());
        std::fs::remove_dir_all(root.join("b-pack")).unwrap();
        let f = RecipeFilters::load_datapacks(&root);
        let mut inputs = vec![("minecraft:oak_planks".to_owned(), 1)];
        let mut output = "minecraft:stick".to_owned();
        assert!(!f.apply_bedrock(
            "minecraft:stick",
            "minecraft:crafting_shaped",
            &mut inputs,
            None,
            &mut output,
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A linked alias of an earlier pack is that pack at its first
    /// position, not a second application at the alias's later
    /// name: without the dedup, `z-alias` -> `a-pack` re-applied
    /// a-pack's file over b-pack's replacement, inverting the name
    /// order (the rule `recipe_sources::load_datapacks` follows).
    #[cfg(unix)]
    #[test]
    fn datapack_linked_alias_does_not_reapply_over_later_packs() {
        let root = std::env::temp_dir()
            .join(format!("horizon-recipe-filters-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        for (pack, body) in [
            ("a-pack", remove_sticks.to_string()),
            ("b-pack", json!({"filters": []}).to_string()),
        ] {
            let dir = root.join(pack).join("data/minecraft/recipe_filter");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("vanilla.json"), body).unwrap();
        }
        std::os::unix::fs::symlink(root.join("a-pack"), root.join("z-alias")).unwrap();
        // b-pack's empty file is the last word: sticks stay.
        let f = RecipeFilters::load_datapacks(&root);
        assert!(f.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A swap whose `from` is absent leaves the Bedrock row
    /// untouched: no multiset rebuild reordering a shaped row, no
    /// merging of pre-existing duplicate inputs. A `#tag` filter
    /// never fires on a concrete row.
    #[test]
    fn bedrock_noop_swap_leaves_row_untouched() {
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stone", "to": "minecraft:dirt"}},
            {"input": "#minecraft:planks", "remove": true},
            {"replace_input": {"from": "#minecraft:planks", "to": "minecraft:stick"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:oak_planks".to_owned(), 1),
            ("minecraft:stick".to_owned(), 1),
            ("minecraft:oak_planks".to_owned(), 1),
        ];
        let mut cells = vec![
            Some("minecraft:oak_planks".to_owned()),
            Some("minecraft:stick".to_owned()),
            Some("minecraft:oak_planks".to_owned()),
        ];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(inputs[0].0, "minecraft:oak_planks");
        assert_eq!(inputs.len(), 3);
        assert_eq!(output, "minecraft:torch");
    }

    /// Overlay entries canonicalise and empty version lists select
    /// nothing, exactly as the recipe merge reads them: neither
    /// applies beside, nor deletes, the root's file.
    #[test]
    fn overlay_ids_canonicalise_and_empty_versions_select_nothing() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-filters-ov-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe_filter");
        std::fs::create_dir_all(&dir).unwrap();
        let remove_sticks = json!({"filters": [{"id": "minecraft:stick", "remove": true}]});
        std::fs::write(dir.join("vanilla.json"), remove_sticks.to_string()).unwrap();
        // No versions: the root file still applies.
        let files = vec![("recipe_filter/minecraft:vanilla".to_owned(), Vec::new())];
        let f = RecipeFilters::load(&root, &PackOverlay::new(&files));
        assert!(!f.apply("minecraft:stick", &mut json!({})));
        // A bare overlay id replaces the root file it names.
        let files = vec![(
            "recipe_filter/vanilla".to_owned(),
            vec![json!({"filters": []}).to_string().into_bytes()],
        )];
        let f = RecipeFilters::load(&root, &PackOverlay::new(&files));
        assert!(f.apply("minecraft:stick", &mut json!({})));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Horizon filter files name Java items; Bedrock rows carry
    /// Bedrock spellings (`wooden_door`, `normal_stone_slab`,
    /// `brick_block`). Input/output/`from` matching reads the row
    /// through `blocks::bedrock_java_name` so the Java name fires,
    /// and the Bedrock spelling keeps matching too.
    #[test]
    fn bedrock_aliased_rows_match_java_filter_names() {
        let f = filters(json!({"filters": [
            {"output": "minecraft:oak_door", "remove": true}
        ]}));
        let mut inputs = vec![("minecraft:oak_planks".to_owned(), 6)];
        let mut output = "minecraft:wooden_door".to_owned();
        assert!(!f.apply_bedrock(
            "minecraft:oak_door",
            "minecraft:crafting_shaped",
            &mut inputs,
            None,
            &mut output,
        ));
        // Input match and swap `from` in Java spelling, cells and
        // the derived multiset together.
        let f = filters(json!({"filters": [
            {"input": "minecraft:bricks",
             "replace_input": {"from": "minecraft:stone_slab", "to": "minecraft:oak_slab"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:brick_block".to_owned(), 1),
            ("minecraft:normal_stone_slab".to_owned(), 2),
        ];
        let mut cells = vec![
            Some("minecraft:brick_block".to_owned()),
            Some("minecraft:normal_stone_slab".to_owned()),
            Some("minecraft:normal_stone_slab".to_owned()),
        ];
        let mut output = "minecraft:stone".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(
            inputs,
            vec![
                ("minecraft:brick_block".to_owned(), 1),
                ("minecraft:oak_slab".to_owned(), 2),
            ]
        );
        assert!(cells.iter().flatten().all(|c| c == "minecraft:oak_slab"));
        // The Bedrock spelling still matches, a foreign namespace
        // is never rewritten through the vanilla alias table, and
        // an unrelated Java name does not fire.
        assert!(row_item_matches("minecraft:wooden_door", "wooden_door"));
        // Pairs the block-name owner does not cover still match by
        // their Java name, and `powered_rail` reads the
        // `golden_rail` row.
        assert!(row_item_matches("minecraft:turtle_scute", "minecraft:scute"));
        assert!(row_item_matches("minecraft:bamboo_raft", "minecraft:bamboo_boat"));
        assert!(row_item_matches(
            "minecraft:netherbrick",
            "minecraft:nether_brick_item"
        ));
        assert!(row_item_matches("minecraft:golden_rail", "minecraft:powered_rail"));
        assert!(!row_item_matches("other:wooden_door", "minecraft:oak_door"));
        assert!(!row_item_matches("minecraft:wooden_door", "minecraft:iron_door"));
        assert!(!row_item_matches("minecraft:oak_planks", "#minecraft:planks"));
    }

    /// The config semantics `load_bedrock` mirrors: `--data-dir`
    /// forms, boolean spellings, aliases, last line wins, comments
    /// and BOM; and the integrator entry point's disabled switch.
    #[test]
    fn bedrock_config_semantics() {
        let args: Vec<String> = ["--data-dir=/srv/velors", "--data-dir", "/other"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            cli_data_dir(&args),
            Some(std::path::PathBuf::from("/srv/velors"))
        );
        let args: Vec<String> = ["--data-dir", "--port", "19133"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(cli_data_dir(&args), None);
        // Space-padded values are rejected, as `parse_cli`
        // rejects them: accepting one read filters from a
        // padded folder the server never uses. A later valid
        // `--data-dir` still wins; interior spaces stay valid.
        for padded in [
            vec!["--data-dir", " /srv/velors "],
            vec!["--data-dir= /srv/velors"],
            vec!["--data-dir=/srv/velors "],
        ] {
            let args: Vec<String> = padded.iter().map(|s| s.to_string()).collect();
            assert_eq!(cli_data_dir(&args), None);
        }
        let args: Vec<String> = ["--data-dir", " /srv/padded ", "--data-dir=/srv/my dir"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            cli_data_dir(&args),
            Some(std::path::PathBuf::from("/srv/my dir"))
        );
        // A dash-leading directory stays available in the `=`
        // form (`--data-dir=-foo`), as `main.rs` and the config
        // parser accept it: rejecting it loaded filters from the
        // env/cwd fallback, not the server's data dir. The
        // spaced form above still reads a flag-like value as a
        // missing one, and the first `--data-dir` still wins.
        for (flag_like, dir) in [("--data-dir=--port", "--port"), ("--data-dir=-", "-")] {
            let args: Vec<String> = [flag_like].iter().map(|s| s.to_string()).collect();
            assert_eq!(cli_data_dir(&args), Some(std::path::PathBuf::from(dir)));
        }
        let args: Vec<String> = ["--data-dir=-foo", "--data-dir=/srv/velors"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            cli_data_dir(&args),
            Some(std::path::PathBuf::from("-foo"))
        );
        assert_eq!(
            properties_datapacks_enabled(
                "\u{feff}# datapacks-enabled=false\n! modules.datapacks=off\n\
                 datapacks-enabled = no\ndatapacks-enabled=true\n"
            ),
            Some(true)
        );
        assert_eq!(
            properties_datapacks_enabled("enable-datapacks=0\n"),
            Some(false)
        );
        assert_eq!(
            properties_datapacks_enabled("datapacks-enabled=banana\n"),
            None
        );
        // Key spellings the config parser canonicalises to the
        // same property (case, `_` for `-`) disable here too:
        // exact matching left filters live from a folder the
        // operator had turned off.
        for spelling in [
            "DATAPACKS_ENABLED=false\n",
            "Datapacks-Enabled = off\n",
            "enable_datapacks=no\n",
            "MODULES.DATAPACKS=0\n",
        ] {
            assert_eq!(properties_datapacks_enabled(spelling), Some(false));
        }
        assert!(RecipeFilters::load_bedrock_from(Path::new("/nonexistent"), false).is_empty());
        assert!(RecipeFilters::load_bedrock_from(Path::new("/nonexistent"), true).is_empty());
    }

    /// The exact-spelling fast paths keep a `tag` value apart
    /// from an item filter of the same spelling (a tag named
    /// `minecraft:stick` is not the stick item), and the Bedrock
    /// input swap's presence check counts the pattern cells, so
    /// a shaped row whose multiset is stale still swaps and
    /// rebuilds, while an absent `from` leaves the row exactly
    /// as it was (order and duplicates included).
    #[test]
    fn tag_values_do_not_match_item_filters_and_cell_only_swap_fires() {
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": [{"tag": "minecraft:stick"}],
            "result": {"id": "minecraft:torch"}});
        let f = filters(json!({"filters": [
            {"input": "minecraft:stick", "remove": true},
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:bone"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(recipe["ingredients"][0], json!({"tag": "minecraft:stick"}));
        // The `#tag` filter still matches that same value exactly.
        let f = filters(json!({"filters": [
            {"input": "#minecraft:stick", "remove": true}
        ]}));
        assert!(!f.apply("x:y", &mut recipe.clone()));
        // Cell-only presence on a Bedrock shaped row.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:stone_slab"}}
        ]}));
        let mut inputs = vec![("minecraft:torch".to_owned(), 1)];
        let mut cells = vec![Some("minecraft:stick".to_owned())];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(cells, vec![Some("minecraft:normal_stone_slab".to_owned())]);
        assert_eq!(inputs, vec![("minecraft:normal_stone_slab".to_owned(), 1)]);
        // Absent `from`: no conversion, no rebuild, no merge.
        let mut inputs = vec![
            ("minecraft:torch".to_owned(), 1),
            ("minecraft:torch".to_owned(), 2),
        ];
        let mut cells = vec![Some("minecraft:torch".to_owned())];
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[1].1, 2);
        assert_eq!(cells, vec![Some("minecraft:torch".to_owned())]);
    }

    /// A swap's `to` names the Java item, as Horizon filter files
    /// do, but the Bedrock row must carry the Bedrock spelling:
    /// `oak_door`/`stone_slab`/`bricks` written in verbatim are
    /// items no Bedrock table holds. A `to` already in Bedrock
    /// spelling, a shared name and a foreign namespace pass
    /// through, and an alias identity swap leaves the row alone.
    #[test]
    fn bedrock_swap_targets_use_bedrock_spelling() {
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:stone_slab"}},
            {"replace_output": {"from": "minecraft:torch", "to": "oak_door"}}
        ]}));
        let mut inputs = vec![("minecraft:stick".to_owned(), 1)];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:normal_stone_slab".to_owned(), 1)]);
        assert_eq!(output, "minecraft:wooden_door");
        assert_eq!(bedrock_row_name("minecraft:bricks"), "minecraft:brick_block");
        // Swap targets the block-name owner does not map land on
        // the row spelling too, never the Java name.
        assert_eq!(bedrock_row_name("minecraft:scute"), "minecraft:turtle_scute");
        assert_eq!(
            bedrock_row_name("minecraft:bamboo_chest_boat"),
            "minecraft:bamboo_chest_raft"
        );
        assert_eq!(
            bedrock_row_name("minecraft:nether_brick_item"),
            "minecraft:netherbrick"
        );
        assert_eq!(
            bedrock_row_name("minecraft:prismarine_bricks_slab"),
            "minecraft:prismarine_brick_slab"
        );
        assert_eq!(
            bedrock_row_name("minecraft:powered_rail"),
            "minecraft:golden_rail"
        );
        // Collapsing families land on the one meta-less row name
        // a swap target must carry, never the Java colour name;
        // matching by that name stays unaliased (the name-only
        // row cannot tell colours/walls apart).
        assert_eq!(bedrock_row_name("minecraft:red_bed"), "minecraft:bed");
        assert_eq!(bedrock_row_name("minecraft:blue_banner"), "minecraft:banner");
        assert_eq!(
            bedrock_row_name("minecraft:prismarine_bricks_wall"),
            "minecraft:prismarine_wall"
        );
        assert_eq!(
            bedrock_row_name("minecraft:dark_prismarine_wall"),
            "minecraft:prismarine_wall"
        );
        assert_eq!(bedrock_row_name("minecraft:bed"), "minecraft:bed");
        assert_eq!(
            bedrock_row_name("minecraft:creeper_banner_pattern"),
            "minecraft:creeper_banner_pattern"
        );
        assert!(!row_item_matches("minecraft:bed", "minecraft:red_bed"));
        assert!(!row_item_matches(
            "minecraft:prismarine_wall",
            "minecraft:dark_prismarine_wall"
        ));
        assert_eq!(bedrock_row_name("wooden_door"), "minecraft:wooden_door");
        assert_eq!(bedrock_row_name("minecraft:stick"), "minecraft:stick");
        assert_eq!(bedrock_row_name("other:oak_door"), "other:oak_door");
        // `oak_door` -> `wooden_door` is the same item: no rebuild
        // reordering the shaped row's derived multiset.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:oak_door", "to": "minecraft:wooden_door"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:wooden_door".to_owned(), 1),
            ("minecraft:stick".to_owned(), 1),
        ];
        let mut cells = vec![
            Some("minecraft:wooden_door".to_owned()),
            Some("minecraft:stick".to_owned()),
        ];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(inputs[0].0, "minecraft:wooden_door");
        assert_eq!(inputs.len(), 2);
    }

    /// The allocation-free canonical comparison in
    /// `row_item_matches` keeps every spelling's verdict: aliased
    /// and bare names match, canonical non-matches and foreign
    /// namespaces do not, and a spelling only `qualified` reads
    /// still falls through to it. A shaped row whose stale
    /// multiset alone names the swap `from` rebuilds that
    /// multiset from its cells instead of leaving a phantom
    /// swapped ingredient beside unchanged cells.
    #[test]
    fn canonical_row_matches_and_input_only_stale_swap_rebuilds() {
        assert!(row_item_matches("minecraft:wooden_door", "oak_door"));
        assert!(row_item_matches("wooden_door", "minecraft:oak_door"));
        assert!(row_item_matches("minecraft:turtle_scute", "minecraft:scute"));
        assert!(!row_item_matches("minecraft:stick", "torch"));
        assert!(!row_item_matches("minecraft:stick", "minecraft:torch"));
        assert!(!row_item_matches("other:stick", "minecraft:stick"));
        assert!(!row_item_matches("other:wooden_door", "oak_door"));
        assert!(row_item_matches(
            "minecraft:wooden_door",
            "minecraft : oak_door"
        ));
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:bone"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:stick".to_owned(), 1),
            ("minecraft:torch".to_owned(), 2),
        ];
        let mut cells = vec![
            Some("minecraft:torch".to_owned()),
            Some("minecraft:torch".to_owned()),
        ];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:torch".to_owned(), 2)]);
        assert!(cells.iter().flatten().all(|c| c == "minecraft:torch"));
    }

    /// An `input` match reads the shaped pattern cells, not only
    /// the ingredient multiset: a row whose multiset is empty (or
    /// stale) while its cells hold the item still matches, as the
    /// JSON path matches a shaped recipe through its `key`
    /// values and as the swap itself already did.
    /// Reading only the multiset left a `remove` by input
    /// silently never firing on such a row.
    #[test]
    fn bedrock_input_match_reads_pattern_cells() {
        let f = filters(json!({"filters": [
            {"input": "minecraft:stick", "remove": true}
        ]}));
        let mut inputs: Vec<(String, i32)> = Vec::new();
        let mut cells = vec![Some("minecraft:stick".to_owned()), None];
        let mut output = "minecraft:torch".to_owned();
        assert!(!f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        // The same match gates a swap: stale multiset, live cells.
        let f = filters(json!({"filters": [
            {"input": "minecraft:oak_door",
             "replace_output": {"from": "minecraft:torch", "to": "minecraft:bone"}}
        ]}));
        let mut inputs = vec![("minecraft:stone".to_owned(), 1)];
        let mut cells = vec![Some("minecraft:wooden_door".to_owned())];
        assert!(f.apply_bedrock(
            "x:y",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(output, "minecraft:bone");
        // Neither side holding the item still does not match.
        let f = filters(json!({"filters": [
            {"input": "minecraft:stick", "remove": true}
        ]}));
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
    }

    /// The allocation-free item-string comparison keeps every
    /// spelling's verdict: canonical and bare items/tags match
    /// their canonical filter, a tag value never matches an
    /// item filter of the same spelling (nor the reverse), a
    /// foreign namespace is not the vanilla item, and a
    /// spelling only `qualified` reads still falls through.
    #[test]
    fn item_string_fast_path_keeps_every_verdict() {
        // Canonical and bare, item and tag.
        assert!(item_string_matches(
            None,
            "minecraft:stick",
            "stick",
            "minecraft:stick"
        ));
        assert!(item_string_matches(
            None,
            "stick",
            "minecraft:stick",
            "minecraft:stick"
        ));
        assert!(item_string_matches(
            Some("tag"),
            "planks",
            "#minecraft:planks",
            "#minecraft:planks"
        ));
        assert!(item_string_matches(
            Some("tag"),
            "c:rods",
            "#c:rods",
            "#c:rods"
        ));
        // Item/tag kind and namespace stay distinct.
        assert!(!item_string_matches(
            Some("tag"),
            "minecraft:stick",
            "minecraft:stick",
            "minecraft:stick"
        ));
        assert!(!item_string_matches(
            None,
            "minecraft:stick",
            "#minecraft:stick",
            "#minecraft:stick"
        ));
        assert!(!item_string_matches(
            None,
            "other:stick",
            "stick",
            "minecraft:stick"
        ));
        assert!(!item_string_matches(
            None,
            "stick",
            "other:stick",
            "other:stick"
        ));
        assert!(!item_string_matches(
            None,
            "minecraft:torch",
            "stick",
            "minecraft:stick"
        ));
        // A spelling only `qualified` reads falls through to it.
        assert!(item_string_matches(
            None,
            "minecraft : stick",
            "minecraft:stick",
            "minecraft:stick"
        ));
        // End to end: bare/tag/weird recipe strings swap, the
        // foreign namesake and the output side stay apart.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["bone", {"tag": "planks"}, "other:bone",
                "minecraft : torch"],
            "result": {"id": "torch"}});
        let f = filters(json!({"filters": [
            {"input": "minecraft:bone",
             "replace_input": {"from": "bone", "to": "minecraft:arrow"}},
            {"replace_input": {"from": "#minecraft:planks", "to": "#minecraft:logs"}},
            {"replace_input": {"from": "minecraft:torch", "to": "minecraft:soul_torch"}},
            {"output": "minecraft:torch",
             "replace_output": {"from": "torch", "to": "minecraft:lantern"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(recipe["ingredients"][0], "minecraft:arrow");
        assert_eq!(recipe["ingredients"][1], json!({"tag": "minecraft:logs"}));
        assert_eq!(recipe["ingredients"][2], "other:bone");
        assert_eq!(recipe["ingredients"][3], "minecraft:soul_torch");
        assert_eq!(recipe["result"]["id"], "minecraft:lantern");
    }

    /// An input search/swap prunes output subtrees (it can never
    /// match or rewrite below an output key), without losing the
    /// output side: an item held only in a nested `result` does
    /// not fire an `input` remove, an input swap leaves every
    /// result string alone, and an `output` match/swap still
    /// reaches the nested result strings. The one-pass
    /// canonical gates keep their slash/dot verdicts too.
    #[test]
    fn input_filters_prune_output_subtrees_without_losing_output_side() {
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:bone"],
            "result": {"id": "minecraft:stick",
                "extra": [{"id": "minecraft:stick"}]}});
        let f = filters(json!({"filters": [
            {"input": "minecraft:stick", "remove": true}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:stick", "to": "minecraft:arrow"}},
            {"output": "minecraft:stick",
             "replace_output": {"from": "minecraft:stick", "to": "minecraft:lantern"}}
        ]}));
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(
            recipe,
            json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:bone"],
                "result": {"id": "minecraft:lantern",
                    "extra": [{"id": "minecraft:lantern"}]}})
        );
        // Slash/dot canonical spellings through the one-pass gates.
        assert!(row_item_matches("minecraft:foo/bar", "foo/bar"));
        assert!(row_item_matches("minecraft:foo.bar", "foo.bar"));
        assert!(!row_item_matches("minecraft:foo/bar", "minecraft:foo/baz"));
        assert!(!row_item_matches("other:foo/bar", "foo/bar"));
        assert!(item_string_matches(
            None,
            "minecraft:foo/bar",
            "foo/bar",
            "minecraft:foo/bar"
        ));
        assert!(!item_string_matches(
            None,
            "minecraft:foo/bar",
            "foo/baz",
            "minecraft:foo/baz"
        ));
    }

    /// The input/output match strings canonicalise once at parse
    /// (as the swap `from`/`to` always did), so `contains` and
    /// `replace` walk with the stored string instead of
    /// re-running `canon_item` per filter per recipe. Bare and
    /// oddly spelled match strings keep every verdict: they
    /// still match the qualified recipe string, the bare recipe
    /// string, the tag object and the aliased Bedrock row, and a
    /// foreign namesake still does not match.
    #[test]
    fn input_output_match_strings_canonicalise_at_parse() {
        let f = filters(json!({"filters": [
            {"input": " Minecraft : Stick ", "output": ":torch", "remove": true}
        ]}));
        assert_eq!(f.filters[0].input.as_deref(), Some("minecraft:stick"));
        assert_eq!(f.filters[0].output.as_deref(), Some("minecraft:torch"));
        // Qualified input, bare output: both sides still match.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:stick"], "result": {"id": "torch"}});
        assert!(!f.apply("x:y", &mut recipe));
        // A foreign namesake input does not match.
        let mut recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["other:stick"], "result": {"id": "minecraft:torch"}});
        assert!(f.apply("x:y", &mut recipe));
        // A tag match string canonicalises with its `#`, matches
        // the tag object, and does not collapse to the vanilla
        // tag of the same path.
        let f = filters(json!({"filters": [
            {"input": "#c : rods", "remove": true}
        ]}));
        assert_eq!(f.filters[0].input.as_deref(), Some("#c:rods"));
        let mut recipe = json!({"ingredients": [{"tag": "c:rods"}]});
        assert!(!f.apply("x:y", &mut recipe));
        let mut recipe = json!({"ingredients": [{"tag": "rods"}]});
        assert!(f.apply("x:y", &mut recipe));
        // The bare Java name still matches the aliased Bedrock row.
        let f = filters(json!({"filters": [
            {"input": "oak_door", "remove": true}
        ]}));
        assert_eq!(f.filters[0].input.as_deref(), Some("minecraft:oak_door"));
        let mut inputs = vec![("minecraft:wooden_door".to_owned(), 1)];
        let mut output = "minecraft:torch".to_owned();
        assert!(!f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
        // A swap whose `from` was bare still rewrites both the
        // bare and the qualified recipe string.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "stick", "to": "bone"}}
        ]}));
        let mut recipe = json!({"ingredients": ["stick", "minecraft:stick", "other:stick"]});
        assert!(f.apply("x:y", &mut recipe));
        assert_eq!(
            recipe["ingredients"],
            json!(["minecraft:bone", "minecraft:bone", "other:stick"])
        );
    }

    /// The Bedrock spelling of a swap target resolves once at
    /// parse, and a match naming `from` itself still swaps on
    /// cell-only presence: aliased input (proven by the pattern
    /// cells alone) and aliased output swaps still land in
    /// Bedrock spelling, and merging duplicate inputs saturates
    /// instead of overflowing.
    #[test]
    fn bedrock_swap_target_resolves_at_parse_and_cell_only_presence_swaps() {
        let f = filters(json!({"filters": [
            {"input": "oak_door",
             "replace_input": {"from": "oak_door", "to": "stone_slab"}},
            {"output": "bricks",
             "replace_output": {"from": "bricks", "to": "oak_door"}}
        ]}));
        // Presence proven by the cells only; the stale multiset
        // is rebuilt from them after the swap.
        let mut inputs = vec![("minecraft:stick".to_owned(), 1)];
        let mut cells = vec![Some("minecraft:wooden_door".to_owned()), None];
        let mut output = "minecraft:brick_block".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(cells[0].as_deref(), Some("minecraft:normal_stone_slab"));
        assert_eq!(
            inputs,
            vec![("minecraft:normal_stone_slab".to_owned(), 1)]
        );
        assert_eq!(output, "minecraft:wooden_door");
        // A row the match does not prove still needs `from`
        // present: no input match, no swap, row untouched.
        let mut inputs = vec![("minecraft:stick".to_owned(), 1)];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:stick".to_owned(), 1)]);
        assert_eq!(output, "minecraft:torch");
        // Merging a swap-created duplicate saturates.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "torch", "to": "stick"}}
        ]}));
        let mut inputs = vec![
            ("minecraft:stick".to_owned(), i32::MAX),
            ("minecraft:torch".to_owned(), 1),
        ];
        let mut output = "minecraft:stone".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:stone",
            "minecraft:crafting_shapeless",
            &mut inputs,
            None,
            &mut output,
        ));
        assert_eq!(inputs, vec![("minecraft:stick".to_owned(), i32::MAX)]);
    }

    /// The Bedrock input swap runs no separate presence scan:
    /// the mutation loops' own flags are the absence verdict.
    /// A matched filter whose `from` is absent (the `input`
    /// gate names a different item the row does hold) leaves
    /// duplicate inputs unmerged and the cells untouched, a
    /// present `from` still swaps through cells and multiset,
    /// and the tag/no-op skip verdict is resolved at parse.
    #[test]
    fn bedrock_input_swap_without_presence_scan_keeps_absent_row_untouched() {
        let f = filters(json!({"filters": [
            {"input": "minecraft:stick",
             "replace_input": {"from": "minecraft:torch", "to": "minecraft:bone"}}
        ]}));
        assert!(matches!(
            &f.filters[0].action,
            Action::ReplaceInput(_, _, _, false)
        ));
        // Gate matches, `from` absent: no merge, no rebuild.
        let mut inputs = vec![
            ("minecraft:stick".to_owned(), 1),
            ("minecraft:stick".to_owned(), 2),
        ];
        let mut cells = vec![Some("minecraft:stick".to_owned()), None];
        let mut output = "minecraft:torch".to_owned();
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(
            inputs,
            vec![
                ("minecraft:stick".to_owned(), 1),
                ("minecraft:stick".to_owned(), 2),
            ]
        );
        assert_eq!(cells, vec![Some("minecraft:stick".to_owned()), None]);
        // `from` present beside the gate item: swaps everywhere.
        let mut inputs = vec![
            ("minecraft:stick".to_owned(), 1),
            ("minecraft:torch".to_owned(), 1),
        ];
        let mut cells = vec![
            Some("minecraft:stick".to_owned()),
            Some("minecraft:torch".to_owned()),
        ];
        assert!(f.apply_bedrock(
            "minecraft:torch",
            "minecraft:crafting_shaped",
            &mut inputs,
            Some(&mut cells),
            &mut output,
        ));
        assert_eq!(
            cells,
            vec![
                Some("minecraft:stick".to_owned()),
                Some("minecraft:bone".to_owned()),
            ]
        );
        assert_eq!(
            inputs,
            vec![
                ("minecraft:bone".to_owned(), 1),
                ("minecraft:stick".to_owned(), 1),
            ]
        );
        // Alias no-op and tag swaps carry the skip from parse.
        let f = filters(json!({"filters": [
            {"replace_input": {"from": "minecraft:oak_door", "to": "minecraft:wooden_door"}},
            {"replace_input": {"from": "#c:rods", "to": "minecraft:stick"}},
            {"replace_input": {"from": "minecraft:stick", "to": "#c:rods"}}
        ]}));
        for filter in &f.filters {
            assert!(matches!(
                &filter.action,
                Action::ReplaceInput(_, _, _, true)
            ));
        }
    }
}
