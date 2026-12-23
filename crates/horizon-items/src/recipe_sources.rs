//! Shared recipe resource merge, conditions and filters.
//!
//! Bedrock status: `qualified` is live -- production callers in
//! `src/{block_tick,commands,containers,crafting,entities,features,
//! gameplay,items,registry,server,structures}.rs` and
//! `enchant::holder_sets` qualify recipe/item/block/entity/tag ids
//! through it, so it is the single owner of bare-id qualification;
//! its validation is Horizon's `Identifier` (horizon-core), not a
//! local copy. The datapack merge is live too: `load_bedrock`
//! reads the operator's `datapacks/` folder (the same resolution
//! `recipe_filters::RecipeFilters::load_bedrock` uses, so filters
//! and recipes come from one folder) and `src/crafting.rs::build`
//! converts each merged recipe into a Bedrock table row -- a
//! datapack recipe replaces the vanilla row of the same id, a new
//! id is appended, an unrepresentable one is logged and skipped
//! with the vanilla row (if any) staying -- before that table's
//! filter and dedup passes, so
//! what loads here is what CraftingData, grid/station matching
//! and the recipe book serve. With no datapack recipe files the
//! table is byte-for-byte the vanilla one. `sources` is the
//! generated-root entry point (content-mod marker namespaces,
//! pack overlay, filters applied inside) but has no production
//! caller yet -- only this module's tests call it, so it (and
//! `load_datapacks` / `load_bedrock_from`, called only from
//! `load_bedrock` and tests) is private to this module; the only
//! externally used items are `qualified` and `load_bedrock`. The
//! operator-pack path discovers every namespace under `data/` instead and leaves
//! filter application to crafting's single pass over the merged
//! table, so a filter set never runs twice on one recipe. On that
//! operator path one bad file never takes its pack with it: an
//! unreadable recipe file, an unreadable namespace folder, a
//! malformed enabled-mods marker, or a recipe whose load
//! condition this load cannot answer (an unknown condition kind,
//! or `neoforge:item_exists` in a pack root holding no
//! `items.json`) is logged and skipped alone, as vanilla's
//! RecipeManager logs a file it cannot load and goes on; the
//! generated-root load keeps failing whole on those, so a broken
//! content root is never silently half-served. Recipe JSON (and
//! the `items.json` the item conditions read) parses through
//! `horizon_world::json_file`, the one JSON reader, so a UTF-8
//! BOM from a Windows/Android editor does not reject an operator
//! recipe raw `serde_json` would have dropped; an unreadable
//! `datapacks/` folder, pack entry, or `data/` namespace scan is
//! warned about, never silently read as empty, and neither is a
//! pack whose `data` is a file or a dangling link (or a pack
//! entry that is itself a dangling link) silently read as no
//! pack at all. Retained
//! duplicate (integrator-owned fold, not this file alone):
//! the datapack-resolution helpers below (`parse_bool`,
//! `cli_data_dir`, `properties_datapacks_enabled`) still have
//! a twin in `recipe_filters.rs` reading the same folder under
//! the same switch (config-key canonicalisation included on
//! both sides); the fold deletes one twin and promotes the
//! survivor to `pub(crate)` in one change.

use crate::Result;
use horizon_world::loot::PackOverlay;
use serde_json::Value;
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    path::Path,
};

/// The items and item tags of the root a recipe load reads, for the
/// `neoforge:item_exists` and `neoforge:tag_empty` conditions. Each
/// fact is read on the first condition that asks for it, so a load
/// without them never reads them, and an `item_exists`-only load
/// never scans the tag folder it does not need (the joined cell
/// this replaces read and parsed every item tag on the first
/// `item_exists` question too).
/// The two facts fail separately: `item_exists` needs only
/// `items.json`, so an unreadable tag folder (a `tags/item` path
/// that is a file, a folder the process cannot list) must not make
/// it unanswerable -- the conditioned recipe was dropped, and
/// tombstoned an earlier pack's, over tags it never asked about.
/// `tag_empty` needs both (a tag counts only members the root
/// holds), so it stays unanswerable when either cannot be read.
struct RootItems<'a> {
    root: &'a Path,
    overlay: PackOverlay<'a>,
    items: OnceCell<Option<HashSet<String>>>,
    tags: OnceCell<Option<HashMap<String, HashSet<String>>>>,
}

impl RootItems<'_> {
    fn items(&self) -> &Option<HashSet<String>> {
        self.items.get_or_init(|| {
            (|| {
                let path = self.root.join("items.json");
                let bytes = std::fs::read(&path).ok()?;
                // Through `json_file`, the one JSON reader: a BOM
                // from a Windows/Android editor round-trip must not
                // make every item condition unanswerable (and its
                // recipes absent) where the same file loads
                // everywhere else.
                let items: HashMap<String, serde::de::IgnoredAny> =
                    horizon_world::json_file::parse(&path, &bytes).ok()?;
                // Canonicalise through `qualified`, the single
                // owner, as every other id in this module is: the
                // condition evaluator asks by the canonical id
                // (`minecraft:stick`) and tag members arrive
                // canonical, so a root whose `items.json` spells
                // a vanilla item bare (`stick`) or in another
                // case answered `item_exists` false and emptied
                // every tag naming it -- the conditioned recipe
                // was left out (and tombstoned an earlier pack's)
                // for an item the root plainly holds. A key no
                // identifier can hold names no item. A key
                // already spelled canonically (nearly every key
                // in a generated root) is kept as the owned
                // string it already is: `qualified` would only
                // rebuild that same text into a second
                // allocation and drop the first, once per item
                // in the root.
                Some(
                    items
                        .into_keys()
                        .map(|id| {
                            if is_canonical(&id) {
                                id
                            } else {
                                qualified(&id)
                            }
                        })
                        .filter(|id| !id.is_empty())
                        .collect::<HashSet<String>>(),
                )
            })()
        })
    }

    fn tags(&self) -> &Option<HashMap<String, HashSet<String>>> {
        self.tags.get_or_init(|| {
            // A tag lists entries for items that may not be there (optional ones);
            // vanilla's tag holds only the items that are, so `tag_empty` counts those.
            // Tag ids canonicalise the same way (an upper-case
            // tag file is the tag the condition names, not a
            // second tag beside it); alias spellings of one
            // tag merge, never overwrite by map order. Without
            // the items the count cannot be taken, so the tags
            // are not even read then; a tag load that fails
            // beside readable items is warned about and leaves
            // only `tag_empty` unanswerable, never silently
            // read as every tag empty.
            let items = self.items().as_ref()?;
            let raw_tags = match crate::items::load_tags(self.root, "item", &self.overlay) {
                Ok(raw_tags) => raw_tags,
                Err(e) => {
                    log::warn!(
                        "Horizon: item tags in {} not loaded: {e}",
                        self.root.display()
                    );
                    return None;
                }
            };
            // Sized for the tags read: growing from empty
            // rehashed every tag already inserted at each
            // doubling, for a count known before the loop.
            let mut tags: HashMap<String, HashSet<String>> =
                HashMap::with_capacity(raw_tags.len());
            for (tag, mut members) in raw_tags {
                // As in `items`: a canonically spelled tag
                // keeps its owned string instead of paying
                // `qualified` to rebuild the same text.
                let tag = if is_canonical(&tag) {
                    tag
                } else {
                    qualified(&tag)
                };
                if tag.is_empty() {
                    continue;
                }
                members.retain(|id| items.contains(id));
                tags.entry(tag).or_default().extend(members);
            }
            Some(tags)
        })
    }
}

impl horizon_world::conditions::ItemFacts for RootItems<'_> {
    fn item_exists(&self, id: &str) -> Option<bool> {
        self.items().as_ref().map(|items| items.contains(id))
    }

    fn item_tag_empty(&self, tag: &str) -> Option<bool> {
        self.tags()
            .as_ref()
            .map(|tags| tags.get(tag).is_none_or(HashSet::is_empty))
    }
}

/// A recipe's whole id from its name in the tables: vanilla's are kept bare
/// (`oak_planks`), everyone else's whole (`mymod:crusher/iron`). The book,
/// the network copy, the advancements' JSON and brewing know a recipe by
/// this id. An empty namespace (`:oak_planks`) is vanilla's too, matching
/// `Identifier.parse`; previously it passed through as the unmatchable
/// `:oak_planks`, so no canonical `minecraft:` lookup could ever hit it.
///
/// Surrounding whitespace and ASCII case are normalized here, the single
/// owner: identifiers are lowercase-only, and only some callers trimmed/
/// lowercased first (the recipe command did; plugin inventory actions,
/// `normalize_entity_kind`, `item_remainder` and `Registry::entity` did
/// not), so `" Minecraft:Stone "` or `"Zombie"` minted an id no canonical
/// table could ever match. Whitespace padding around the colon itself
/// (`"minecraft : stone"`) is trimmed, the same leniency as the
/// surrounding trim; that Bedrock-input leniency is this function's,
/// everything after it is Horizon's.
///
/// Validation itself is not reimplemented here: the trimmed parts go
/// to horizon-core's `Identifier::is_valid_namespace` /
/// `is_valid_path`, the copy of vanilla's
/// `isValidNamespace`/`isValidPath` (namespace `[a-z0-9_.-]` except
/// the lone `..`, path `[a-z0-9/._-]`, an empty namespace stored as
/// `minecraft`) -- the same two checks `Identifier::from_parts`
/// runs, without building the `Identifier` itself: this caller
/// needs only the canonical string, and `from_parts(..).to_string()`
/// allocated its `Arc` storage and boxed canonical string (and
/// folded a Java hash nobody reads) only to copy that string into
/// the result and drop the rest, on a path production callers run
/// per id. The local structural validator this replaces let
/// charset-invalid ids through whole (`minecraft:entry!`,
/// `mine$craft:entry`, `..:entry`, non-ASCII), minting ids no
/// `Identifier.parse` lookup could ever match -- a plugin `set_item`
/// created a stack literally named that. Now an invalid id --
/// empty/whitespace-only, an empty path (`minecraft:`, which the
/// validators alone would accept), a second colon
/// (`minecraft:other:zombie`, whose last segment
/// `normalize_entity_kind` once mistook for a real zombie),
/// whitespace inside a part, or any charset violation -- yields the
/// empty string, which matches no table.
pub fn qualified(id: &str) -> String {
    // Most ids reaching here are already lowercase (every table
    // key, every canonical spelling), and the validators'
    // charsets are lowercase-only, so a spelling that validates
    // as written carries no uppercase to fold: try it first
    // instead of scanning every id for uppercase up front (a
    // whole extra pass over a path production callers run per
    // id) only to borrow it unchanged. Only a spelling the
    // validators refuse pays for the scan, and only one
    // actually carrying ASCII uppercase pays for the owned
    // lowercased copy and a second validation; a refusal with
    // no uppercase in it is final, exactly as the
    // scan-then-validate order this replaces judged it.
    let trimmed = id.trim();
    if let Some(qualified) = qualified_parts(trimmed) {
        return qualified;
    }
    if !trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
        return String::new();
    }
    qualified_parts(&trimmed.to_ascii_lowercase()).unwrap_or_default()
}

/// `qualified` over one already-trimmed, already-case-folded
/// spelling: `None` for an id no identifier can hold (see
/// `qualified`), else the canonical string.
fn qualified_parts(id: &str) -> Option<String> {
    let (namespace, path) = match id.split_once(':') {
        Some((namespace, path)) => (namespace.trim(), path.trim()),
        None => ("", id),
    };
    if path.is_empty()
        || !horizon_core::identifier::Identifier::is_valid_namespace(namespace)
        || !horizon_core::identifier::Identifier::is_valid_path(path)
    {
        return None;
    }
    // The one allocation the result needs, built from the
    // validated parts exactly as `from_parts` canonicalised
    // them (empty namespace defaulted, never an empty path).
    let namespace = if namespace.is_empty() {
        "minecraft"
    } else {
        namespace
    };
    let mut qualified = String::with_capacity(namespace.len() + 1 + path.len());
    qualified.push_str(namespace);
    qualified.push(':');
    qualified.push_str(path);
    Some(qualified)
}

/// Whether `id` is already spelled exactly as `qualified`
/// returns it -- a non-empty valid namespace and a non-empty
/// valid path, which the validators' lowercase,
/// whitespace-free charsets make the whole spelling -- so a
/// caller already holding the owned string (an `items.json`
/// key, a tag id) can keep it instead of rebuilding the same
/// text. Anything else (bare, empty-namespace, padded,
/// upper-case, charset-invalid) is `qualified`'s to judge.
fn is_canonical(id: &str) -> bool {
    id.split_once(':').is_some_and(|(namespace, path)| {
        !namespace.is_empty()
            && !path.is_empty()
            && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
            && horizon_core::identifier::Identifier::is_valid_path(path)
    })
}

/// The recipe files the tables are built from, each id once: vanilla's by
/// bare name, then the content mods' as `<ns>:<name>`, the world's packs'
/// over them (`overlay`), parsed, and only those whose load conditions
/// hold.
// No production caller yet (generated-root entry; only this
// module's tests call it), so without this it is a dead_code
// warning in non-test builds. Remove the allow in the same
// change that wires a production caller.
#[allow(dead_code)]
fn sources(root: &Path, overlay: &PackOverlay) -> Result<Vec<(String, Value)>> {
    let namespaces = crate::content_namespaces::namespaces(root);
    Ok(sources_with(root, overlay, &namespaces, true, false)?.0)
}

/// Rows keyed by id, in first-insertion order, with an index
/// so merging a layer is a hash lookup, not a scan of every
/// row already merged: the linear `put` this replaces made a
/// load quadratic in its recipe count (a large operator pack
/// paid a full string-compare walk per file, and the
/// absent-id retain another per merged row).
struct Rows<T> {
    rows: Vec<(String, T)>,
    index: HashMap<String, usize>,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<T> Rows<T> {
    /// Replace-or-push one row by id: the one merge rule every
    /// layer of the recipe stack applies (operator packs over
    /// earlier packs), so no layer restates it. A replacement
    /// keeps the row's first-insertion position. Judged
    /// through the index's `entry`, so a new id -- nearly
    /// every row a load merges -- is hashed once, not twice:
    /// the `get`-then-`insert` this replaces hashed and
    /// probed the index a second time for every id it had
    /// just found absent. The one key clone a new row needs
    /// (index key and row name) is the same either way.
    fn put(&mut self, name: String, value: T) {
        use std::collections::hash_map::Entry;
        match self.index.entry(name) {
            Entry::Occupied(entry) => self.rows[*entry.get()].1 = value,
            Entry::Vacant(entry) => {
                let slot = self.rows.len();
                let name = entry.key().clone();
                entry.insert(slot);
                self.rows.push((name, value));
            }
        }
    }

    fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        // The slot each row from the first removal on moves
        // to (`usize::MAX` for a removed row), recorded while
        // `keep` is judged once per row in order, exactly as
        // the plain `rows.retain` this replaces judged it.
        // Rows before the first removal keep their slot, so
        // nothing is recorded (or allocated) for them -- and
        // a retain that removes nothing, the common sound
        // pack in `load_datapacks`, allocates nothing at
        // all and leaves the already-exact index untouched.
        let mut remap: Vec<usize> = Vec::new();
        let mut remap_from = 0;
        let mut old_slot = 0;
        let mut new_slot = 0;
        self.rows.retain(|(name, _)| {
            let kept = keep(name);
            if kept {
                if !remap.is_empty() {
                    remap.push(new_slot);
                }
                new_slot += 1;
            } else {
                if remap.is_empty() {
                    remap_from = old_slot;
                }
                remap.push(usize::MAX);
            }
            old_slot += 1;
            kept
        });
        if remap.is_empty() {
            return;
        }
        // Re-slot the index in place from the remap: the
        // rebuild this replaces cloned every surviving key
        // into a fresh map and rehashed it, so a pack that
        // tombstoned one id paid a full key-clone walk over
        // every recipe merged from the packs before it --
        // and kept none of the index capacity the packs
        // after it merge into.
        self.index.retain(|_, slot| {
            if *slot < remap_from {
                return true;
            }
            let moved = remap[*slot - remap_from];
            if moved == usize::MAX {
                false
            } else {
                *slot = moved;
                true
            }
        });
    }

    fn into_rows(self) -> Vec<(String, T)> {
        self.rows
    }
}

/// The file layers stacked for one id, top last. Nearly
/// every id has exactly one layer, so that case is stored
/// inline: the `Vec` this replaces allocated a heap buffer
/// per recipe id on every load, even though a second layer
/// (an alias spelling, an overlay version) is the exception.
/// The buffer is only allocated when a second layer stacks.
/// `One(None)` is a single layer already popped (or, inside
/// the `Some`, the unreadable-file absence layer itself);
/// `pop_top`'s outer `None` is exhaustion, so the absence
/// layer is never mistaken for no layer at all.
enum Layers<'a> {
    One(Option<Option<std::borrow::Cow<'a, [u8]>>>),
    Many(Vec<Option<std::borrow::Cow<'a, [u8]>>>),
}

impl<'a> Layers<'a> {
    fn push(&mut self, bytes: Option<std::borrow::Cow<'a, [u8]>>) {
        match self {
            Self::One(first) => match first.take() {
                Some(first) => *self = Self::Many(vec![first, bytes]),
                None => *self = Self::One(Some(bytes)),
            },
            Self::Many(layers) => layers.push(bytes),
        }
    }

    /// The top layer, or `None` once every layer is popped:
    /// parse time walks the stack top-first, falling through
    /// only a layer whose load conditions are known not to
    /// hold.
    fn pop_top(&mut self) -> Option<Option<std::borrow::Cow<'a, [u8]>>> {
        match self {
            Self::One(first) => first.take(),
            Self::Many(layers) => layers.pop(),
        }
    }
}

impl<'a> Rows<Layers<'a>> {
    /// Stack one more file layer for an id, above the layers
    /// already stacked (alias spellings first, the canonical
    /// spelling and the overlay above them): the layers stay
    /// separate until parse time, because which one serves
    /// depends on the top file's load conditions -- a
    /// conditioned-out top file is treated as not there and
    /// the layer under it loads, where merging to one winner
    /// before parsing deleted that lower recipe outright.
    /// Layers borrow their bytes -- the overlay's, and the
    /// root folders' (retained until parse time in
    /// `sources_with`): cloning every version up front copied
    /// each recipe file once more, including the lower
    /// versions a sound top file means are never parsed.
    fn push_layer(&mut self, name: String, bytes: Option<std::borrow::Cow<'a, [u8]>>) {
        // Through `entry`, as in `put`: a new id is hashed
        // once, not found absent and then inserted under a
        // second hash of the same name.
        use std::collections::hash_map::Entry;
        match self.index.entry(name) {
            Entry::Occupied(entry) => self.rows[*entry.get()].1.push(bytes),
            Entry::Vacant(entry) => {
                let slot = self.rows.len();
                let name = entry.key().clone();
                entry.insert(slot);
                self.rows.push((name, Layers::One(Some(bytes))));
            }
        }
    }
}

/// `sources` over an explicit namespace list (besides `minecraft`).
/// `apply_filters` is false on the operator-datapack path, where
/// crafting runs the same filter files once over the merged
/// Bedrock table instead (running the set twice is not idempotent:
/// an `a -> b` swap beside a `b -> a` swap would flip back).
/// The second return is the ids whose winning file is present
/// but malformed (unreadable, unparseable, not an object, no
/// valid `type`, or a load condition this load cannot answer --
/// an unknown/malformed condition kind, an unanswerable item
/// condition, a registered handler's error): the resource
/// stack's top file for an id is the only one
/// `SimpleJsonResourceReloadListener` sees, so a malformed
/// override leaves the recipe absent -- an earlier pack's
/// recipe of the same id must not resurface under it, exactly
/// as a malformed canonical spelling already replaces its
/// alias spellings inside one root. A file whose load
/// conditions are known not to hold is not in that set: a
/// conditioned-out file is treated as not there, so a lower
/// pack's recipe still loads (the NeoForge condition rule) --
/// and the same holds for the layers inside one load: a
/// conditioned-out canonical spelling lets its alias spelling
/// load, and a conditioned-out overlay file lets the layer
/// under it load -- the next pack's version of the same id,
/// then the root recipe -- instead of the pre-parse merge
/// deleting both. An unanswerable condition is not a known-false one: it
/// fails closed in this root, and resurrecting the lower
/// pack's recipe would serve exactly what the top file tried
/// to override, the same resurrection a malformed file's
/// absence prevents.
fn sources_with(
    root: &Path,
    overlay: &PackOverlay,
    namespaces: &[String],
    apply_filters: bool,
    operator_pack: bool,
) -> Result<(Vec<(String, Value)>, Vec<String>)> {
    // Vanilla's recipes by bare name, then content mods' as `<ns>:<name>`.
    // A slot's bytes are `None` when the winning file could not be
    // read: its absence replaces an alias spelling's recipe, the
    // same malformed absence a winning unparseable file leaves.
    let mut sources: Rows<Layers<'_>> = Rows::default();
    // Load conditions: `mod_loaded` asks which mods' data is
    // in this root (`minecraft`, always, and the content mods').
    // `mod_loaded` asks which mods are loaded, not which namespaces
    // they own: a mod that also owns a namespace doesn't make that
    // namespace another mod.
    let inventory = match horizon_mod_package::enabled::EnabledMods::read(root) {
        Ok(inventory) => inventory,
        // An operator pack's malformed marker answers no
        // `mod_loaded` beyond vanilla; it must not lose the
        // pack's recipes with it.
        Err(e) if operator_pack => {
            log::warn!(
                "Horizon: enabled-mods marker in {} not read: {e}",
                root.display()
            );
            Default::default()
        }
        Err(e) => return Err(e.into()),
    };
    let conditions = overlay
        .conditions
        .with_mod_inventory(inventory.server_ids())
        .with_diagnostics();
    // Every entry is keyed by its canonical display name (vanilla
    // bare, everyone else whole) through `qualified`, the single
    // owner of that rule, and layers stack under that one key:
    // two spellings of one id (`Entry` beside `entry`, a bare
    // overlay `entry` beside `minecraft:entry`) are one recipe,
    // never two rows. Alias spellings stack first and the
    // canonical spelling above them, mirroring
    // `condition_files`, so the top layer (or its malformed
    // absence at parse time) never depends on directory/overlay
    // order. A structurally invalid id canonicalizes to "" and
    // names no recipe, so it selects nothing.
    fn display(input: std::borrow::Cow<'_, str>) -> Option<(String, bool)> {
        // Fast path for a spelling that is already its display
        // name (nearly every recipe file): a bare valid path is
        // vanilla's, and a valid non-vanilla `ns:path` is its
        // own display name, so `qualified` would rebuild the
        // same string only for `display_id` to strip/copy it
        // again -- two allocations per vanilla file (the
        // `qualified` build and the stripped copy), and for a
        // namespace file the caller's `format!` plus that
        // rebuild. The validators reject whitespace and
        // uppercase, so a spelling passing them needs no trim
        // or lowercasing either: it is exactly what `qualified`
        // returns (or, bare, exactly its path). Anything else
        // -- an alias spelling, an empty namespace/path, an
        // invalid charset -- falls through to `qualified`, the
        // single owner of the canonicalisation rule. The bool
        // is whether the spelling already was the display name
        // (the canonical layer), as the callers judged it by
        // comparing the two strings.
        if let Some((namespace, path)) = input.split_once(':') {
            if !namespace.is_empty()
                && !path.is_empty()
                && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
                && horizon_core::identifier::Identifier::is_valid_path(path)
            {
                if namespace == "minecraft" {
                    // The display name is the path: strip the
                    // prefix in place, reusing the allocation
                    // instead of copying the path out of it.
                    let mut name = input.into_owned();
                    name.replace_range(.."minecraft:".len(), "");
                    return Some((name, false));
                }
                return Some((input.into_owned(), true));
            }
        } else if !input.is_empty()
            && horizon_core::identifier::Identifier::is_valid_path(&input)
        {
            return Some((input.into_owned(), true));
        }
        let name = display_id(qualified(&input))?;
        let canonical = name.as_str() == &*input;
        Some((name, canonical))
    }
    fn display_id(mut full: String) -> Option<String> {
        if full.is_empty() {
            None
        } else if full.starts_with("minecraft:") {
            // Strip in place (see `display`): the stripped copy
            // this replaces allocated a second string per
            // vanilla overlay entry only to drop the first.
            full.replace_range(.."minecraft:".len(), "");
            Some(full)
        } else {
            Some(full)
        }
    }
    // The full id of a display name (the inverse of
    // `display_id`): the name itself, or the name under the
    // vanilla namespace. The name is already canonical, so
    // this never re-runs `qualified` -- and parse time builds
    // it only for a row that actually needs it (a conditioned
    // file, or a filter pass), not once per recipe row.
    fn full_id(name: &str) -> String {
        if name.contains(':') {
            name.to_owned()
        } else {
            format!("minecraft:{name}")
        }
    }
    // A pack's filter hides the root's own files (`FallbackResourceManager`),
    // judged on the canonical id: a root `Entry.json` is the
    // `minecraft:entry` a filter names, not a distinct recipe.
    // One recipe file's bytes, or its logged absence: vanilla's
    // RecipeManager logs a file it cannot load and goes on, so a
    // single unreadable file never fails the whole load. The
    // bytes borrow the folder they were read from, which the
    // caller retains until parse time (below), so stacking a
    // root layer copies nothing -- the owned copy this
    // replaces duplicated every recipe file in the root once
    // more, alias layers a sound canonical file means are
    // never parsed included, exactly as cloning overlay
    // versions once did.
    fn file_bytes<'a>(
        file: &'a horizon_world::json_folder::File,
        name: &str,
    ) -> Option<&'a [u8]> {
        match file.bytes() {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                log::warn!("Horizon: recipe {name} not loaded: {e}");
                None
            }
        }
    }
    // An operator pack may hold only its own namespace (or only
    // overrides under another): a missing `minecraft/recipe`
    // folder is no vanilla recipes, not a failed load. A recipe
    // folder that exists but cannot be listed -- a file (or a
    // dangling link) where the folder belongs, a folder the
    // process cannot read: on the operator path that namespace
    // alone is skipped with a warning (one bad folder must not
    // lose the pack's other namespaces); the generated root
    // still fails whole. The `is_dir` gate this replaces read
    // every one of those as simply absent, so an operator
    // pack's recipes vanished with nothing said and a generated
    // root silently served no vanilla recipes at all; it also
    // never reached a folder only the prepared data file holds.
    // A genuinely missing folder is the one silent absence:
    // `read` reports it `NotFound` and nothing is there, where
    // a dangling link is there and reports the same kind.
    fn folder(
        dir: &Path,
        operator_pack: bool,
    ) -> Result<Option<std::sync::Arc<horizon_world::json_folder::Folder>>> {
        match horizon_world::json_folder::read(dir) {
            Ok(folder) => Ok(Some(folder)),
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && std::fs::symlink_metadata(dir).is_err() =>
            {
                Ok(None)
            }
            Err(e) if operator_pack => {
                log::warn!("Horizon: recipes in {} not loaded: {e}", dir.display());
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
    // The folders stay alive until parse time below, so the
    // root layers borrow their files' bytes (see
    // `file_bytes`). Vanilla first, then the namespaces in
    // order -- the order the root files, and so the rows'
    // first-insertion order, have always been built in.
    // `None` is vanilla's bare naming; a namespace folder's
    // files are named whole (`<ns>:<name>`).
    let mut folders: Vec<(
        Option<&str>,
        std::sync::Arc<horizon_world::json_folder::Folder>,
    )> = Vec::with_capacity(namespaces.len() + 1);
    let vanilla_dir = root.join("data/minecraft/recipe");
    if let Some(folder) = folder(&vanilla_dir, operator_pack)? {
        folders.push((None, folder));
    }
    for namespace in namespaces {
        let dir = root.join(format!("data/{namespace}/recipe"));
        if let Some(folder) = folder(&dir, operator_pack)? {
            folders.push((Some(namespace.as_str()), folder));
        }
    }
    let mut root_files: Vec<(bool, String, Option<&[u8]>)> =
        Vec::with_capacity(folders.iter().map(|(_, folder)| folder.files.len()).sum());
    for (namespace, folder) in &folders {
        for file in &folder.files {
            let input: std::borrow::Cow<'_, str> = match namespace {
                Some(namespace) => {
                    std::borrow::Cow::Owned(format!("{namespace}:{}", file.name))
                }
                None => std::borrow::Cow::Borrowed(&file.name),
            };
            if let Some((name, canonical)) = display(input) {
                if !overlay.hides_id("recipe", &name) {
                    let bytes = file_bytes(file, &name);
                    root_files.push((canonical, name, bytes));
                }
            }
        }
    }
    // Alias layers first, canonical above them; the layers
    // borrow the retained folders' bytes, so stacking a
    // file copies nothing. Two passes over the one collected
    // vec, taking each name out in place, instead of
    // `partition` into a fresh vec per class: partition
    // allocated both vecs and moved every tuple into one of
    // them, only for the chained walk to move each out
    // again -- two allocations and a double move per recipe
    // file to reach the same alias-then-canonical order a
    // second scan of the collected vec reaches.
    for canonical_pass in [false, true] {
        for (canonical, name, bytes) in &mut root_files {
            if *canonical == canonical_pass {
                sources.push_layer(
                    std::mem::take(name),
                    (*bytes).map(std::borrow::Cow::Borrowed),
                );
            }
        }
    }
    // The world's packs' recipes over the game's own, each pack's
    // version of an id a layer in pack order over the root's: the
    // top pack's file is the one that serves, but a conditioned-out
    // top file is treated as not there, so the next pack's version
    // under it loads before the root recipe does. Stacking only
    // `PackOverlay::top` discarded every lower pack's version, so a
    // conditioned-out top file uncovered the root recipe instead of
    // the lower pack's -- the stack order inverted. (A malformed or
    // unanswerable top file still tombstones every layer under it,
    // lower packs included: only known-false conditions fall
    // through, at parse time below.) The
    // overlay id canonicalizes the same way: previously a bare
    // overlay id was skipped outright and `:entry` / padded /
    // upper-case spellings were pushed beside the root's `entry`
    // as a second recipe instead of replacing it, and an entry
    // with no versions deleted the root recipe through the empty
    // `PackOverlay::top` parse failure instead of selecting
    // nothing.
    let mut overlay_files: Vec<(&str, &Vec<Vec<u8>>)> = overlay.kind("recipe").collect();
    // Within one pass, two entries can still name one id: two
    // aliases (`entry` beside `:entry`) or the same canonical
    // key twice. Slice order must not decide which file is
    // selected (the same order-independence the
    // canonical-over-alias passes give, and the selection
    // `condition_files` makes for its registries), so apply
    // entries in a total order -- raw id, then the version
    // bytes -- and let the greatest entry win deterministically
    // in either slice order, malformed winner included.
    overlay_files.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));
    // Canonicalise each entry once, before the two passes:
    // judging the pass and naming the row each re-ran
    // `qualified` (an allocation and a validation) per entry
    // per pass -- three times for an entry that serves once.
    // An entry with no versions, or naming no recipe,
    // selects nothing and drops out here.
    let mut overlay_files: Vec<(bool, String, &Vec<Vec<u8>>)> = overlay_files
        .into_iter()
        .filter(|(_, files)| !files.is_empty())
        .filter_map(|(id, files)| {
            let full = qualified(id);
            let canonical = full == id;
            display_id(full).map(|name| (canonical, name, files))
        })
        .collect();
    for canonical_pass in [false, true] {
        for (canonical, name, files) in &mut overlay_files {
            if *canonical != canonical_pass {
                continue;
            }
            // The entry's owned name moves into its last
            // version's layer instead of being cloned for it
            // and dropped with the entry: cloning per version
            // paid one extra allocation per overlay entry
            // (the only clone, for the common single-version
            // entry) to rebuild a string this vec already
            // owns. Earlier versions still clone, as each
            // layer is keyed by name. `files` is non-empty
            // here (filtered above), so the last index exists.
            let last = files.len() - 1;
            for (index, version) in files.iter().enumerate() {
                let layer_name = if index == last {
                    std::mem::take(name)
                } else {
                    name.clone()
                };
                sources.push_layer(
                    layer_name,
                    Some(std::borrow::Cow::Borrowed(version.as_slice())),
                );
            }
        }
    }
    let filters = apply_filters.then(|| crate::recipe_filters::RecipeFilters::load(root, overlay));
    let items = RootItems {
        root,
        overlay: *overlay,
        items: OnceCell::new(),
        tags: OnceCell::new(),
    };
    let mut parsed = Vec::with_capacity(sources.rows.len());
    let mut absent: Vec<String> = Vec::new();
    // Top layer first: the first layer that loads serves the
    // id. A malformed or unanswerable top layer leaves the
    // recipe absent (`absent`, so an earlier pack's does not
    // resurface either); only a layer whose load conditions
    // are known not to hold falls through to the layer under
    // it, as if that file were not there.
    for (name, mut layers) in sources.into_rows() {
        // The full id, built on first need and kept across
        // this row's layers: only a conditioned file (the
        // evaluator's diagnostic path) and the filter pass
        // read it, so building it up front allocated a clone
        // (or a `minecraft:`-prefixed copy) for every recipe
        // row -- on the operator path, where filters never
        // run here, nearly every row paid it for nothing, and
        // a row whose top layer is malformed paid it before
        // even being read.
        let mut full: Option<String> = None;
        while let Some(bytes) = layers.pop_top() {
            // The winning file could not be read (logged where it was
            // read): the recipe is absent, an alias spelling's does
            // not resurface under it, and neither does an earlier
            // pack's recipe of the same id (`absent`, below).
            let Some(bytes) = bytes else {
                absent.push(name);
                break;
            };
            // Vanilla's RecipeManager logs a file that does not parse and
            // goes on ("Couldn't parse data file"). Parsed through
            // `json_file`, the one JSON reader, not raw `serde_json`: an
            // operator recipe saved by a Windows/Android editor may
            // carry a UTF-8 BOM, which raw `from_slice` rejects at
            // column 1 -- the recipe silently never loaded where every
            // other operator JSON file in the server does.
            let mut v: Value = match horizon_world::json_file::parse(Path::new(&name), &bytes) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!("Horizon: recipe {name} not loaded: {e}");
                    absent.push(name);
                    break;
                }
            };
            // A recipe is an object codec dispatched on its `type`: a
            // syntactically valid non-object (`[]`, `"x"`, `7`, `null`), a
            // missing/non-string `type`, or a `type` that names no
            // identifier is a malformed definition, logged and skipped
            // like an unparseable file -- never pushed as a recipe row a
            // table builder would choke on or silently misread.
            if !v.is_object() {
                log::warn!("Horizon: recipe {name} not loaded: not an object");
                absent.push(name);
                break;
            }
            // A file whose load conditions are known not to hold is
            // silently absent (and not `absent`: a lower pack's recipe
            // still loads), judged on the raw JSON before the codec's
            // `type` dispatch, so a conditioned-out file is never
            // warned about. A condition this load cannot answer also
            // fails closed here, but it is not known-false: the
            // evaluator records it as a diagnostic (an unknown/
            // malformed kind in `foreign_errors`, a registered
            // handler's refusal in `check_errors`), and that record
            // is what tells the two apart -- the unanswerable file
            // joins `absent`, so a lower pack's recipe does not
            // resurface under it. The snapshot is taken only for a
            // file carrying conditions, so an unconditioned recipe
            // (nearly all of them) pays nothing for the distinction.
            let has_conditions = v.get("neoforge:conditions").is_some()
                || v.get("fabric:load_conditions").is_some();
            let diagnostics_before = has_conditions
                .then(|| (conditions.foreign_errors().len(), conditions.check_errors().err()));
            // An unconditioned file is allowed without asking:
            // the evaluator answers true, with no diagnostic,
            // when neither condition key is present, so asking
            // it only re-looked both keys up and forced the
            // full id's allocation for a verdict already known.
            let allowed = !has_conditions || {
                let full = full.get_or_insert_with(|| full_id(&name));
                conditions.allows_id_with_items(&v, "recipe", full, Some(&items))
            };
            if !allowed {
                let unanswerable = diagnostics_before.is_some_and(|(foreign, errors)| {
                    conditions.foreign_errors().len() > foreign
                        || conditions.check_errors().err() != errors
                });
                if unanswerable {
                    absent.push(name);
                    break;
                }
                // Known not to hold: this file is treated as not
                // there, so the layer under it (an alias spelling,
                // the root recipe under an overlay file) loads.
                continue;
            }
            // A type without a namespace, or with an empty one, is vanilla's:
            // `Identifier.parse` reads `crafting_shaped` and `:crafting_shaped` as
            // `minecraft:crafting_shaped` -- exactly `qualified`, the single
            // owner of that rule (no inline copy here). A type
            // already spelled canonically -- a non-empty valid
            // namespace and a non-empty valid path, which the
            // validators' lowercase, whitespace-free charsets
            // make exactly the string `qualified` would rebuild
            // -- is left in place: rebuilding and reassigning
            // it allocated a fresh string per recipe (nearly
            // every file's type is already `minecraft:...`)
            // only to store the same text back. Anything else
            // (bare, empty-namespace, padded, upper-case,
            // charset-invalid, missing, non-string) still goes
            // through `qualified` once, via the one `get_mut`
            // lookup the read-then-index this replaces paid
            // twice.
            let type_ok = match v.get_mut("type") {
                Some(slot) => match slot.as_str() {
                    Some(raw) if is_canonical(raw) => true,
                    Some(raw) => {
                        let kind = qualified(raw);
                        if kind.is_empty() {
                            false
                        } else {
                            *slot = Value::String(kind);
                            true
                        }
                    }
                    None => false,
                },
                None => false,
            };
            if !type_ok {
                log::warn!("Horizon: recipe {name} not loaded: no valid type");
                absent.push(name);
                break;
            }
            // The data's recipe filters, over the final set: a
            // filtered-out recipe is removed, not replaced by the
            // layer under it.
            if let Some(filters) = &filters {
                let full = full.get_or_insert_with(|| full_id(&name));
                if !filters.apply(full, &mut v) {
                    break;
                }
            }
            parsed.push((name, v));
            break;
        }
    }
    // Unknown/unanswerable load conditions leave their own file
    // out (above); on the operator path they are logged here and
    // the pack's other recipes still load, instead of the whole
    // pack being skipped for one conditioned file. The
    // generated root keeps the whole-load refusal.
    match conditions.check_resource_errors("recipe") {
        Ok(()) => {}
        Err(e) if operator_pack => {
            log::warn!("Horizon: datapack recipes in {}: {e}", root.display());
        }
        Err(e) => return Err(e.into()),
    }
    Ok((parsed, absent))
}

/// The recipes of a Bedrock server's `datapacks/` folder: the
/// folder itself and each immediate subfolder holding `data/` are
/// pack roots, applied in name order -- a later pack's recipe
/// replaces an earlier pack's recipe of the same id, as a data
/// file does, and a later pack's malformed file for an id --
/// including one whose load condition this load cannot
/// answer -- leaves that recipe absent instead of letting the
/// earlier pack's resurface (a file whose conditions are
/// known not to hold does let it load).
/// Every namespace under a root's `data/` is read (an
/// operator pack needs no content-mod marker), load conditions
/// are judged per root, and a root that fails to load is logged
/// and skipped rather than taking the server down with it.
/// Recipe filters are not applied here: crafting runs the same
/// folder's filter files once over the merged table. A missing
/// folder is simply no recipes. A pack root is a folder holding
/// a `data/` folder: an entry with no `data` at all is not a
/// pack and is passed over silently (a README beside the packs),
/// but a `data` that is there and is not a folder -- a file, a
/// dangling link -- or a pack entry that is itself a dangling
/// link is a broken pack, warned about and skipped alone, never
/// silently read as no pack (the same rule `sources_with`
/// applies to a recipe folder that is a file). One pack reached twice -- a
/// linked alias beside the pack itself, or a link back to the
/// `datapacks/` root -- is still one pack at its first
/// position: applying it again at the alias's later name would
/// let the earlier pack override every pack between the two
/// spellings, inverting the name order above.
fn load_datapacks(datapacks: &Path) -> Vec<(String, Value)> {
    // Whether `root` is a pack root (see above): the `is_dir`
    // gate this replaces read a `data` file, a dangling `data`
    // link, and a dangling pack link all as simply no pack, so
    // that pack's recipes vanished with nothing said.
    fn is_pack_root(root: &Path) -> bool {
        let data = root.join("data");
        if data.is_dir() {
            return true;
        }
        match std::fs::symlink_metadata(&data) {
            Ok(_) => log::warn!(
                "Horizon: datapack {} not loaded: {} is not a folder",
                root.display(),
                data.display()
            ),
            Err(e) => {
                // No readable `data` there. A plain non-pack
                // entry (a README file: its `data` path fails
                // `NotADirectory`, not `NotFound`) stays silent;
                // warn only for a link naming nothing, or a
                // pack folder whose `data` cannot even be
                // stat'ed (a folder the process cannot enter).
                if std::fs::symlink_metadata(root)
                    .is_ok_and(|meta| meta.file_type().is_symlink())
                    && std::fs::metadata(root).is_err()
                {
                    log::warn!(
                        "Horizon: datapack {} not loaded: dangling link",
                        root.display()
                    );
                } else if e.kind() != std::io::ErrorKind::NotFound && root.is_dir() {
                    log::warn!(
                        "Horizon: datapack {} not loaded: {} not read: {e}",
                        root.display(),
                        data.display()
                    );
                }
            }
        }
        false
    }
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    if is_pack_root(datapacks) {
        roots.push(datapacks.to_owned());
    }
    match std::fs::read_dir(datapacks) {
        Ok(entries) => {
            // An entry that cannot be read is warned about, not
            // silently dropped: it may be a whole pack whose
            // recipes then never load with nothing said (the same
            // rule `RecipeFilters::load_datapacks` follows).
            let mut packs: Vec<std::path::PathBuf> = entries
                .filter_map(|entry| match entry {
                    Ok(entry) => Some(entry.path()),
                    Err(e) => {
                        log::warn!(
                            "Horizon: datapack entry in {} not read: {e}",
                            datapacks.display()
                        );
                        None
                    }
                })
                .filter(|p| is_pack_root(p))
                .collect();
            packs.sort();
            roots.extend(packs);
        }
        // A missing folder is no recipes; an unreadable one is
        // warned about, never silently treated as empty.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!(
                "Horizon: datapacks in {} not read: {e}",
                datapacks.display()
            );
        }
        Err(_) => {}
    }
    // One pack, one position (see above): identity is the
    // canonical path, so a linked alias dedups against the
    // pack it points at; a root that cannot be canonicalised
    // keeps its own spelling as its identity.
    let mut seen: HashSet<std::path::PathBuf> = HashSet::new();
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
    let mut merged: Rows<Value> = Rows::default();
    for root in &roots {
        // Every namespace the pack actually holds, in name order;
        // `minecraft` is the vanilla override folder `sources_with`
        // always reads. Discovery and its validation are
        // `content_namespaces::datapack_namespaces`' alone (the
        // hand-rolled scan that lived here let trailing-dot and
        // Win32 device names through `qualified`).
        // An unreadable `data/` is warned about, not silently
        // read as "no namespaces": the pack's foreign-namespace
        // recipes would vanish with nothing said while its
        // `minecraft/` overrides still load below.
        let namespaces = match crate::content_namespaces::datapack_namespaces(root) {
            Ok(namespaces) => namespaces,
            Err(e) => {
                log::warn!(
                    "Horizon: datapack namespaces in {} not read: {e}",
                    root.join("data").display()
                );
                Vec::new()
            }
        };
        match sources_with(root, &PackOverlay::NONE, &namespaces, false, true) {
            Ok((recipes, absent)) => {
                // A malformed winning file is still this pack's
                // file for the id: the earlier pack's recipe
                // does not resurface under it. A pack that
                // malformed nothing (the common case) skips the
                // set and the walk over every row merged so
                // far, which made many sound packs quadratic.
                if !absent.is_empty() {
                    let absent: HashSet<&str> = absent.iter().map(String::as_str).collect();
                    merged.retain(|name| !absent.contains(name));
                }
                for (name, recipe) in recipes {
                    merged.put(name, recipe);
                }
            }
            Err(e) => {
                log::warn!("Horizon: datapack recipes in {} not loaded: {e}", root.display());
            }
        }
    }
    merged.into_rows()
}

/// The Bedrock load from a resolved data dir, for a caller
/// holding the server
/// config's `data_dir` and `datapacks_enabled` (the Android JNI
/// hint and the per-OS fresh-install dir are only visible
/// there), mirroring `RecipeFilters::load_bedrock_from` so
/// recipes and filters resolve from the same config handle.
/// `enabled` false is no recipes. Private: no caller outside
/// this module yet (`load_bedrock` is the live entry);
/// re-promote in the same change that wires a config-handle
/// caller.
fn load_bedrock_from(data_dir: &Path, enabled: bool) -> Vec<(String, Value)> {
    if !enabled {
        return Vec::new();
    }
    load_datapacks(&data_dir.join("datapacks"))
}

/// The live Bedrock load without a config handle: `datapacks/`
/// under the data dir resolved as `src/config.rs` resolves it
/// as far as this crate can see -- `--data-dir` (either form,
/// first valid one wins) over `VELORS_DATA_DIR`, then
/// `POCKETRUST_DATA_DIR`, else the working directory --
/// honouring `datapacks-enabled` (or its `modules.datapacks` /
/// `enable-datapacks` aliases, in any key spelling the config
/// parser canonicalises to them, last line wins, the config
/// parser's boolean spellings) in that dir's
/// `server.properties`, overridden by
/// `VELORS_DATAPACKS_ENABLED` / `POCKETRUST_DATAPACKS_ENABLED`
/// as every property's env form overrides the file. This is
/// `recipe_filters::RecipeFilters::load_bedrock`'s resolution
/// rule for rule, so the recipe files and the filter files
/// crafting applies to them always come from the same folder
/// under the same switch; previously this copy knew neither
/// `--data-dir` nor the env toggle and let any `=false` line
/// win, so recipes could load from a different folder (or
/// under a different toggle) than their filters. The Android
/// hint and per-OS default need [`load_bedrock_from`]. The two
/// resolutions are a retained twin for the integrator to fold
/// into one owner, not two rules: both canonicalise the
/// datapacks key as the config parser does, so the two
/// switches already agree on every spelling it accepts.
pub fn load_bedrock() -> Vec<(String, Value)> {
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
    match std::fs::read_to_string(data_dir.join("server.properties")) {
        Ok(props) => {
            if let Some(v) = properties_datapacks_enabled(&props) {
                enabled = v;
            }
        }
        // A missing file is the default toggle; an unreadable or
        // non-UTF-8 one is warned about, never silently read as
        // "datapacks enabled" -- it may hold the operator's
        // `datapacks-enabled=false` this load then ignores.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!(
                "Horizon: {} not read, datapacks toggle unchanged: {e}",
                data_dir.join("server.properties").display()
            );
        }
        Err(_) => {}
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
    load_bedrock_from(&data_dir, enabled)
}

/// The config parser's boolean spellings (`src/config.rs`
/// `parse_bool`), as `recipe_filters` reads them. Judged
/// case-insensitively in place: the owned lowercased copy
/// this replaces allocated a `String` for every toggle
/// value read (each matching properties line and the env
/// override), only to compare it against these literals --
/// `eq_ignore_ascii_case` accepts exactly the spellings
/// lowercasing then matching did, non-ASCII included.
fn parse_bool(v: &str) -> Option<bool> {
    let v = v.trim();
    if ["true", "yes", "on", "1"]
        .iter()
        .any(|spelling| v.eq_ignore_ascii_case(spelling))
    {
        Some(true)
    } else if ["false", "no", "off", "0"]
        .iter()
        .any(|spelling| v.eq_ignore_ascii_case(spelling))
    {
        Some(false)
    } else {
        None
    }
}

/// `--data-dir <path>` / `--data-dir=<path>` from the process
/// args, first valid one wins, mirroring `src/config.rs`
/// `parse_cli` (and `recipe_filters`' twin, rule for rule): a
/// missing, empty or (spaced form) flag-like value is not a
/// directory, and neither is a space-padded one -- the config
/// parser rejects `--data-dir " /srv "` rather than using a
/// padded directory split from the install, so accepting it
/// here read `datapacks/` (and `server.properties`) from a
/// folder the server and its recipe filters never use. A
/// rejected padded spaced value is still consumed, as there,
/// so it is not re-read as an argument of its own; a later
/// valid `--data-dir` then still sets the dir, as there.
/// Interior spaces (`/srv/my dir`) stay valid.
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
            // Rejecting it here loaded recipes from the env/cwd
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
/// text, as the config parser reads it: BOM and `#`/`!`
/// comments skipped, last valid line wins, a bad boolean
/// leaves the running value. `None` when no line sets it.
/// The key is canonicalised as `src/config.rs::canonical_key`
/// canonicalises it -- surrounding space, a BOM, case and
/// underscores (`Datapacks_Enabled`, `MODULES.DATAPACKS`,
/// `Enable_Datapacks`) all name the same property there, so
/// they must here too: previously only the exact lowercase
/// hyphenated spellings counted, and an operator who disabled
/// datapacks in a spelling the config accepted still had
/// datapack recipes load through this path. A spelling the
/// config does not canonicalise to the toggle
/// (`modules_datapacks`, which folds to the unknown
/// `modules-datapacks`) is not invented here either.
fn properties_datapacks_enabled(props: &str) -> Option<bool> {
    let props = props.strip_prefix('\u{feff}').unwrap_or(props);
    let mut enabled = None;
    for line in props.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            // Canonicalised in place, not into an owned key:
            // lowercasing and the `_` -> `-` fold are both
            // length-preserving byte maps, so comparing the
            // trimmed key byte by byte under that map accepts
            // exactly the spellings building the canonical
            // `String` did. Building it allocated twice
            // (`to_ascii_lowercase`, then `replace`) for every
            // `key=value` line in the file, toggle or not --
            // nearly every line is some other property.
            let key = k.trim().trim_start_matches('\u{feff}').trim();
            let is_toggle = ["datapacks-enabled", "modules.datapacks", "enable-datapacks"]
                .iter()
                .any(|toggle| {
                    key.len() == toggle.len()
                        && key.bytes().zip(toggle.bytes()).all(|(byte, want)| {
                            let byte = if byte == b'_' {
                                b'-'
                            } else {
                                byte.to_ascii_lowercase()
                            };
                            byte == want
                        })
                });
            if is_toggle {
                if let Some(v) = parse_bool(v) {
                    enabled = Some(v);
                }
            }
        }
    }
    enabled
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    /// The one live entry point: bare ids gain the vanilla namespace,
    /// qualified ids pass through untouched.
    #[test]
    fn qualified_adds_vanilla_namespace_only_to_bare_ids() {
        assert_eq!(qualified("oak_planks"), "minecraft:oak_planks");
        assert_eq!(qualified("minecraft:oak_planks"), "minecraft:oak_planks");
        assert_eq!(qualified("mymod:crusher/iron"), "mymod:crusher/iron");
        // Empty namespace is vanilla's (`Identifier.parse`), not a
        // distinct unmatchable `:oak_planks` id.
        assert_eq!(qualified(":oak_planks"), "minecraft:oak_planks");
        // Whitespace/case from plugin/command input canonicalizes to
        // the same id the tables are keyed by.
        assert_eq!(qualified("  Minecraft:Oak_Planks "), "minecraft:oak_planks");
        assert_eq!(qualified("Zombie"), "minecraft:zombie");
        assert_eq!(qualified(" :oak_planks"), "minecraft:oak_planks");
        assert_eq!(qualified("minecraft : oak_planks"), "minecraft:oak_planks");
        // Structurally invalid ids match nothing (empty), never a
        // minted `minecraft:` or a second-colon id whose last
        // segment a caller could mistake for a real vanilla id.
        // Charset-invalid ids are Horizon's `Identifier` refusal,
        // not a local rule: namespace `[a-z0-9_.-]` except `..`,
        // path `[a-z0-9/._-]`.
        for bad in [
            "",
            "   ",
            ":",
            "minecraft:",
            "minecraft:other:zombie",
            "minecraft::zombie",
            "oak planks",
            "mine craft:stone",
            "minecraft:entry!",
            "mine$craft:entry",
            "..:entry",
            "minecraft:stöne",
            "a/b:entry",
        ] {
            assert_eq!(qualified(bad), "", "{bad:?}");
        }
        // The full valid charset passes: dots/dashes in both parts,
        // slashes in the path (tag and recipe paths).
        assert_eq!(qualified("c:ingots/copper"), "c:ingots/copper");
        assert_eq!(qualified("my-mod.v2:a.b-c_d/e"), "my-mod.v2:a.b-c_d/e");
    }

    /// The borrowed-validator build in `qualified` (no
    /// `Identifier` constructed) renders exactly what
    /// `Identifier::from_parts(..).to_string()` rendered,
    /// including the corners a direct build could get wrong:
    /// the empty namespace defaults instead of rendering a
    /// leading colon, `..` is a valid path but never a
    /// namespace, and a lone `.` is valid in both parts.
    #[test]
    fn qualified_direct_build_matches_from_parts_rendering() {
        for (id, expected) in [
            ("stone", "minecraft:stone"),
            (":stone", "minecraft:stone"),
            (" : stone ", "minecraft:stone"),
            ("MINECRAFT : Stone", "minecraft:stone"),
            ("minecraft:..", "minecraft:.."),
            ("..", "minecraft:.."),
            ("minecraft:.", "minecraft:."),
            (".:stone", ".:stone"),
            ("..:stone", ""),
            ("minecraft:", ""),
            (":", ""),
            ("a:b:c", ""),
        ] {
            assert_eq!(qualified(id), expected, "{id:?}");
        }
    }

    /// The validate-first order in `qualified` (no upfront
    /// uppercase scan on a spelling that already validates)
    /// judges every spelling exactly as scan-then-validate
    /// did: an upper-case spelling is refused as written,
    /// folded, and revalidated, so case alone never saves an
    /// id that is invalid for another reason (empty path,
    /// second colon, charset, the `..` namespace), and a
    /// non-ASCII capital the ASCII fold cannot touch stays
    /// refused.
    #[test]
    fn qualified_uppercase_retry_matches_scan_then_validate() {
        for (id, expected) in [
            ("stone", "minecraft:stone"),
            ("Stone", "minecraft:stone"),
            ("My-Mod.V2:A.B-C_D/E", "my-mod.v2:a.b-c_d/e"),
            ("MINECRAFT : Stone", "minecraft:stone"),
            ("MINECRAFT:", ""),
            ("Minecraft:Other:Zombie", ""),
            ("Minecraft:Entry!", ""),
            ("Mine$Craft:Entry", ""),
            ("..:Entry", ""),
            ("A/B:Entry", ""),
            ("Minecraft:Stöne", ""),
            ("MİNECRAFT:stone", ""),
        ] {
            assert_eq!(qualified(id), expected, "{id:?}");
        }
    }

    /// `Rows::retain` keeps the index exact whether or not it
    /// removed anything: a no-op retain (every sound pack in
    /// `load_datapacks`) leaves the index untouched, and a
    /// later `put` still replaces in place instead of
    /// appending a second row; after a real removal the
    /// re-slotted index likewise replaces the survivor and
    /// appends the removed id afresh at the end.
    #[test]
    fn rows_retain_keeps_index_exact_with_and_without_removal() {
        let mut rows: Rows<i32> = Rows::default();
        rows.put("a".to_owned(), 1);
        rows.put("b".to_owned(), 2);
        rows.retain(|_| true);
        rows.put("b".to_owned(), 3);
        assert_eq!(rows.rows, [("a".to_owned(), 1), ("b".to_owned(), 3)]);
        rows.retain(|name| name != "a");
        rows.put("b".to_owned(), 4);
        rows.put("a".to_owned(), 5);
        assert_eq!(rows.into_rows(), [("b".to_owned(), 4), ("a".to_owned(), 5)]);
    }

    /// The in-place re-slot in `Rows::retain` (the remap
    /// recorded from the first removal on, instead of
    /// cloning every surviving key into a rebuilt index)
    /// keeps every survivor's slot exact: rows before the
    /// first removal do not move, rows after it shift onto
    /// their new slots, removed ids leave the index, and
    /// `keep` is still judged once per row in row order.
    /// Removing everything empties the index too, so a
    /// later `put` appends afresh instead of replacing a
    /// row that is no longer there.
    #[test]
    fn rows_retain_reslots_the_suffix_after_the_first_removal() {
        let mut rows: Rows<i32> = Rows::default();
        for (name, value) in [("a", 1), ("b", 2), ("c", 3), ("d", 4), ("e", 5), ("f", 6)] {
            rows.put(name.to_owned(), value);
        }
        let mut judged: Vec<String> = Vec::new();
        rows.retain(|name| {
            judged.push(name.to_owned());
            !matches!(name, "c" | "e")
        });
        assert_eq!(judged, ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(
            rows.rows,
            [
                ("a".to_owned(), 1),
                ("b".to_owned(), 2),
                ("d".to_owned(), 4),
                ("f".to_owned(), 6)
            ]
        );
        assert_eq!(rows.index.len(), 4);
        assert_eq!(rows.index["a"], 0);
        assert_eq!(rows.index["b"], 1);
        assert_eq!(rows.index["d"], 2);
        assert_eq!(rows.index["f"], 3);
        assert!(!rows.index.contains_key("c"));
        assert!(!rows.index.contains_key("e"));
        // A survivor after the first removal replaces on
        // its shifted slot, one before it on its unmoved
        // slot, and a removed id appends at the end.
        rows.put("d".to_owned(), 40);
        rows.put("a".to_owned(), 10);
        rows.put("c".to_owned(), 30);
        assert_eq!(
            rows.rows,
            [
                ("a".to_owned(), 10),
                ("b".to_owned(), 2),
                ("d".to_owned(), 40),
                ("f".to_owned(), 6),
                ("c".to_owned(), 30)
            ]
        );
        rows.retain(|_| false);
        assert!(rows.rows.is_empty());
        assert!(rows.index.is_empty());
        rows.put("a".to_owned(), 1);
        assert_eq!(rows.into_rows(), [("a".to_owned(), 1)]);
    }

    /// The single-hash `entry` merge in `put` and
    /// `push_layer` keeps replace-or-append exact: a known
    /// id replaces (or stacks) in its first-insertion row,
    /// never a second row, and a new id appends -- the
    /// `get`-then-`insert` this replaces judged the same,
    /// so a merge that appended a duplicate or moved a row
    /// would serve the wrong layer order. (The two-pass
    /// alias-then-canonical stacking over `root_files` is
    /// guarded by the display-name and borrowed-root tests
    /// below, which pin that row order.)
    #[test]
    fn rows_entry_merge_replaces_or_appends_by_id() {
        let mut rows: Rows<i32> = Rows::default();
        rows.put("a".to_owned(), 1);
        rows.put("b".to_owned(), 2);
        rows.put("a".to_owned(), 3);
        rows.put("c".to_owned(), 4);
        assert_eq!(
            rows.into_rows(),
            [
                ("a".to_owned(), 3),
                ("b".to_owned(), 2),
                ("c".to_owned(), 4)
            ]
        );
        use std::borrow::Cow;
        let mut layered: Rows<Layers<'_>> = Rows::default();
        layered.push_layer("a".to_owned(), Some(Cow::Borrowed(&b"root"[..])));
        layered.push_layer("b".to_owned(), Some(Cow::Borrowed(&b"root"[..])));
        layered.push_layer("a".to_owned(), Some(Cow::Borrowed(&b"top"[..])));
        let mut layered = layered.into_rows().into_iter();
        let (name, mut layers) = layered.next().unwrap();
        assert_eq!(name, "a");
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"top"[..]))));
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"root"[..]))));
        assert_eq!(layers.pop_top(), None);
        let (name, mut layers) = layered.next().unwrap();
        assert_eq!(name, "b");
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"root"[..]))));
        assert_eq!(layers.pop_top(), None);
        assert!(layered.next().is_none());
    }

    /// Malformed definitions are logged and skipped, never pushed as
    /// recipe rows: a non-object, a missing/non-string `type`, and a
    /// `type` naming no identifier. A conditioned-out file stays
    /// silently absent even when its `type` is malformed. A type
    /// already spelled canonically (the parse loop's no-rebuild
    /// fast path) serves exactly as written, non-vanilla namespace
    /// included, while a padded upper-case alias still
    /// canonicalises through `qualified`.
    #[test]
    fn malformed_recipes_are_skipped_not_pushed() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-malformed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/recipe")).unwrap();
        let write = |name: &str, body: &str| {
            fs::write(root.join(format!("data/minecraft/recipe/{name}.json")), body).unwrap();
        };
        write("kept", r#"{"type":"crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#);
        write("canonical", r#"{"type":"mymod:crusher/iron","ingredients":[],"result":{"id":"minecraft:stick"}}"#);
        write("shouted", r#"{"type":" Minecraft:Crafting_Shaped ","ingredients":[],"result":{"id":"minecraft:stick"}}"#);
        write("array", "[]");
        write("scalar", "7");
        write("no_type", r#"{"ingredients":[]}"#);
        write("numeric_type", r#"{"type":7}"#);
        write("bad_type", r#"{"type":"minecraft:crafting shaped"}"#);
        write(
            "conditioned_out",
            r#"{"type":7,"neoforge:conditions":[{"type":"neoforge:false"}]}"#,
        );
        let mut loaded: Vec<(String, String)> = sources(&root, &PackOverlay::NONE)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["type"].as_str().unwrap().to_owned()))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                ("canonical".to_owned(), "mymod:crusher/iron".to_owned()),
                ("kept".to_owned(), "minecraft:crafting_shapeless".to_owned()),
                ("shouted".to_owned(), "minecraft:crafting_shaped".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A pack's `filter` hides the root's own recipes, and the pack's stay.
    #[test]
    fn a_pack_filter_hides_the_roots_recipes() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-filter-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/recipe")).unwrap();
        let recipe = json!({"type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:stick"], "result": {"id": "minecraft:stick"}});
        for name in ["hidden", "kept"] {
            fs::write(
                root.join(format!("data/minecraft/recipe/{name}.json")),
                recipe.to_string(),
            )
            .unwrap();
        }
        let filter = horizon_world::pack_filter::PackFilter::from_meta(
            "file/test",
            &json!({"filter": {"block": [{"namespace": "minecraft", "path": "recipe/hidden"}]}}),
        )
        .unwrap();
        let files = [(
            "recipe/minecraft:own".to_owned(),
            vec![recipe.to_string().into_bytes()],
        )];
        let overlay = PackOverlay {
            files: &files,
            hidden: &[filter],
            ..PackOverlay::NONE
        };
        let mut loaded: Vec<String> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        loaded.sort();
        assert_eq!(loaded, ["kept", "own"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// Overlay spellings of one id replace the root recipe once:
    /// a bare id is vanilla's (not skipped), alias spellings lose
    /// to the canonical one regardless of overlay order, and an
    /// entry with no versions selects nothing instead of deleting
    /// the root recipe.
    #[test]
    fn overlay_aliases_replace_the_root_recipe_once() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-alias-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/recipe")).unwrap();
        let recipe = |result: &str| {
            json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}})
            .to_string()
            .into_bytes()
        };
        for name in ["entry", "kept", "both"] {
            fs::write(
                root.join(format!("data/minecraft/recipe/{name}.json")),
                recipe("minecraft:stick"),
            )
            .unwrap();
        }
        // Canonical first in the slice, alias after it: the
        // canonical winner must still be the one selected.
        let files = [
            (
                "recipe/minecraft:both".to_owned(),
                vec![recipe("minecraft:canonical")],
            ),
            ("recipe/:both".to_owned(), vec![recipe("minecraft:alias")]),
            ("recipe/entry".to_owned(), vec![recipe("minecraft:bare")]),
            ("recipe/minecraft:kept".to_owned(), Vec::new()),
            ("recipe/minecraft:".to_owned(), vec![recipe("minecraft:bad")]),
        ];
        let overlay = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        let mut loaded: Vec<(String, String)> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                ("both".to_owned(), "minecraft:canonical".to_owned()),
                ("entry".to_owned(), "minecraft:bare".to_owned()),
                ("kept".to_owned(), "minecraft:stick".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A content mod's recipes guarded by NeoForge's item conditions are
    /// answered from the root's items and item tags, and the load goes on.
    #[test]
    fn recipes_with_item_conditions_load() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-conditions-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, v: &Value| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, serde_json::to_vec(v).unwrap()).unwrap();
        };
        let enabled = horizon_mod_package::enabled::EnabledMods::new([(
            "gem".to_owned(),
            horizon_mod_package::manifest::Side::Both,
        )]);
        write(
            horizon_mod_package::enabled::MARKER,
            &serde_json::to_value(&enabled).unwrap(),
        );
        write(crate::content_namespaces::MARKER, &json!(["gem"]));
        write(
            "items.json",
            &json!({"minecraft:stick": {}, "gem:ruby": {}}),
        );
        write(
            "data/c/tags/item/ingots/copper.json",
            &json!({"values": ["minecraft:stick"]}),
        );
        write(
            "data/c/tags/item/ingots/silver.json",
            &json!({"values": [{"id": "gem:silver_ingot", "required": false}]}),
        );
        fs::create_dir_all(root.join("data/minecraft/recipe")).unwrap();
        for (name, condition) in [
            (
                "ruby",
                json!({"type": "neoforge:item_exists", "item": "gem:ruby"}),
            ),
            (
                "topaz",
                json!({"type": "neoforge:item_exists", "item": "gem:topaz"}),
            ),
            (
                "from_copper",
                json!({"type": "neoforge:not",
                "value": {"type": "neoforge:tag_empty", "tag": "c:ingots/copper"}}),
            ),
            (
                "copper_fallback",
                json!({"type": "neoforge:tag_empty", "tag": "c:ingots/copper"}),
            ),
            (
                "tin_fallback",
                json!({"type": "neoforge:tag_empty", "tag": "c:ingots/tin"}),
            ),
            (
                "silver_fallback",
                json!({"type": "neoforge:tag_empty", "tag": "c:ingots/silver"}),
            ),
            ("never", json!({"type": "neoforge:false"})),
        ] {
            let recipe = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": "gem:ruby"},
                "neoforge:conditions": [condition]});
            write(&format!("data/gem/recipe/{name}.json"), &recipe);
        }
        let mut loaded: Vec<String> = sources(&root, &PackOverlay::NONE)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                "gem:from_copper",
                "gem:ruby",
                "gem:silver_fallback",
                "gem:tin_fallback"
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A conditioned-out top layer is treated as not there
    /// inside one load too, not only across operator packs:
    /// the alias spelling under a conditioned-out canonical
    /// file loads, and the root recipe under a conditioned-out
    /// overlay file loads. Previously the pre-parse merge kept
    /// only the top file per id, so both lower recipes were
    /// deleted by a file whose conditions did not hold. A
    /// malformed canonical file still tombstones its alias:
    /// only known-false conditions fall through.
    #[test]
    fn conditioned_out_top_layer_lets_the_layer_under_it_load() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-layer-fallthrough-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let recipe = |result: &str, conditioned_out: bool| {
            let mut v = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            if conditioned_out {
                v["neoforge:conditions"] = json!([{"type": "neoforge:false"}]);
            }
            v.to_string()
        };
        // Canonical spelling conditioned out, alias beside it.
        fs::write(dir.join("entry.json"), recipe("minecraft:canonical", true)).unwrap();
        fs::write(dir.join("Entry.json"), recipe("minecraft:alias", false)).unwrap();
        // Root recipe under a conditioned-out overlay file.
        fs::write(dir.join("kept.json"), recipe("minecraft:stick", false)).unwrap();
        // Malformed canonical file: its alias does not resurface.
        fs::write(dir.join("both.json"), "not json").unwrap();
        fs::write(dir.join("Both.json"), recipe("minecraft:alias", false)).unwrap();
        let files = [(
            "recipe/minecraft:kept".to_owned(),
            vec![recipe("minecraft:torch", true).into_bytes()],
        )];
        let overlay = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        let mut loaded: Vec<(String, String)> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                ("entry".to_owned(), "minecraft:alias".to_owned()),
                ("kept".to_owned(), "minecraft:stick".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// Every pack version in an overlay entry is a layer, not
    /// only the top: a conditioned-out top file lets the next
    /// pack's version of the same id load (not the root recipe
    /// under both), while a malformed top file still
    /// tombstones the lower pack's version and the root alike.
    /// Previously only `PackOverlay::top` was stacked, so the
    /// lower pack's recipe was discarded before parsing and a
    /// conditioned-out top file uncovered the root recipe.
    #[test]
    fn conditioned_out_overlay_top_lets_the_lower_pack_version_load() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-overlay-layers-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let recipe = |result: &str, conditioned_out: bool| {
            let mut v = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            if conditioned_out {
                v["neoforge:conditions"] = json!([{"type": "neoforge:false"}]);
            }
            v.to_string().into_bytes()
        };
        for name in ["entry", "kept", "both"] {
            fs::write(dir.join(format!("{name}.json")), recipe("minecraft:stick", false))
                .unwrap();
        }
        let files = [
            // Lower pack loads under a conditioned-out top pack,
            // ahead of the root recipe.
            (
                "recipe/minecraft:entry".to_owned(),
                vec![
                    recipe("minecraft:birch_planks", false),
                    recipe("minecraft:torch", true),
                ],
            ),
            // Malformed top pack: neither the lower pack's
            // version nor the root recipe resurfaces.
            (
                "recipe/minecraft:kept".to_owned(),
                vec![recipe("minecraft:birch_planks", false), b"not json".to_vec()],
            ),
            // Sound top pack over a conditioned-out lower one.
            (
                "recipe/minecraft:both".to_owned(),
                vec![
                    recipe("minecraft:torch", true),
                    recipe("minecraft:oak_planks", false),
                ],
            ),
        ];
        let overlay = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        let mut loaded: Vec<(String, String)> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                ("both".to_owned(), "minecraft:oak_planks".to_owned()),
                ("entry".to_owned(), "minecraft:birch_planks".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// Operator datapacks: every namespace under `data/` loads
    /// with no content-mod marker, a pack with no
    /// `minecraft/recipe` folder still loads, a vanilla override
    /// keeps its bare name, and a later pack (name order)
    /// replaces an earlier pack's recipe of the same id.
    #[test]
    fn datapacks_load_every_namespace_and_later_pack_wins() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-datapacks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, result: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let recipe = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            fs::write(file, recipe.to_string()).unwrap();
        };
        // First pack: foreign namespace only, no minecraft folder.
        write("a_pack/data/gem/recipe/ruby.json", "gem:ruby");
        write("a_pack/data/minecraft/recipe/stick.json", "minecraft:oak_planks");
        // Later pack replaces the vanilla override, adds its own.
        write("b_pack/data/minecraft/recipe/stick.json", "minecraft:birch_planks");
        write("b_pack/data/gem/recipe/topaz.json", "gem:topaz");
        let mut loaded: Vec<(String, String)> = load_datapacks(&root)
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            [
                ("gem:ruby".to_owned(), "gem:ruby".to_owned()),
                ("gem:topaz".to_owned(), "gem:topaz".to_owned()),
                ("stick".to_owned(), "minecraft:birch_planks".to_owned()),
            ]
        );
        // A missing folder is no recipes, never an error.
        assert!(load_datapacks(&root.join("absent")).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    /// One bad file never takes its operator pack with it: a
    /// recipe whose load condition this load cannot answer (an
    /// unknown kind, or `item_exists` in a pack root with no
    /// `items.json`) and a malformed enabled-mods marker are
    /// logged and skipped alone; the pack's other recipes load.
    /// Previously the condition error failed the whole root, so
    /// `load_datapacks` skipped every recipe in the pack.
    #[test]
    fn one_bad_datapack_file_does_not_lose_the_pack() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-isolation-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("pack/data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let recipe = |extra: &str| {
            format!(
                r#"{{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{{"id":"minecraft:stick"}}{extra}}}"#
            )
        };
        fs::write(dir.join("kept.json"), recipe("")).unwrap();
        fs::write(
            dir.join("unknown_condition.json"),
            recipe(r#","neoforge:conditions":[{"type":"absent:condition"}]"#),
        )
        .unwrap();
        fs::write(
            dir.join("item_condition.json"),
            recipe(
                r#","neoforge:conditions":[{"type":"neoforge:item_exists","item":"minecraft:stick"}]"#,
            ),
        )
        .unwrap();
        fs::write(
            root.join("pack").join(horizon_mod_package::enabled::MARKER),
            "not json",
        )
        .unwrap();
        let loaded: Vec<String> = load_datapacks(&root)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["kept"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// A later pack's malformed file for an id is still that
    /// pack's file for the id (the resource stack's top): the
    /// earlier pack's recipe does not resurface under an
    /// unparseable override, one with no valid `type`, or one
    /// whose load condition this load cannot answer (an
    /// unknown kind, or `item_exists` in a pack root holding
    /// no `items.json` -- fail-closed is not known-false). A
    /// conditioned-out override is treated as not there, so
    /// the earlier pack's recipe still loads.
    #[test]
    fn malformed_later_pack_recipe_does_not_resurrect_earlier() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-tombstone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, body: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        let recipe = r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#;
        write("a_pack/data/minecraft/recipe/stick.json", recipe);
        write("a_pack/data/minecraft/recipe/torch.json", recipe);
        write("a_pack/data/gem/recipe/ruby.json", recipe);
        write("a_pack/data/gem/recipe/topaz.json", recipe);
        write("a_pack/data/gem/recipe/emerald.json", recipe);
        write("b_pack/data/minecraft/recipe/stick.json", "not json");
        write(
            "b_pack/data/minecraft/recipe/torch.json",
            r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:torch"},"neoforge:conditions":[{"type":"neoforge:item_exists","item":"minecraft:stick"}]}"#,
        );
        write(
            "b_pack/data/gem/recipe/ruby.json",
            r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"gem:ruby"},"neoforge:conditions":[{"type":"neoforge:false"}]}"#,
        );
        write("b_pack/data/gem/recipe/topaz.json", r#"{"type":7}"#);
        write(
            "b_pack/data/gem/recipe/emerald.json",
            r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"gem:emerald"},"neoforge:conditions":[{"type":"absent:condition"}]}"#,
        );
        let loaded: Vec<String> = load_datapacks(&root)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["gem:ruby"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// An operator recipe file carrying a UTF-8 BOM (a
    /// Windows/Android editor round-trip) loads like every other
    /// operator JSON file; raw `serde_json::from_slice` rejected
    /// it at column 1 and the recipe silently never served.
    #[test]
    fn bom_datapack_recipe_loads() {
        let root =
            std::env::temp_dir().join(format!("horizon-recipe-bom-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("pack/data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let mut bytes = b"\xef\xbb\xbf".to_vec();
        bytes.extend_from_slice(
            br#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#,
        );
        fs::write(dir.join("stick.json"), bytes).unwrap();
        let loaded: Vec<String> = load_datapacks(&root)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["stick"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// Item-condition facts canonicalise like every other id in
    /// this module: an operator pack root's `items.json` may spell
    /// a vanilla item bare (`stick`) and its tag file upper-case
    /// (`Sticks.json`), while the condition evaluator asks by the
    /// canonical `minecraft:stick` / `minecraft:sticks` and tag
    /// members arrive canonical -- raw keys answered
    /// `item_exists` false and emptied the tag, so both recipes
    /// were conditioned out (and tombstoned an earlier pack's).
    #[test]
    fn item_condition_facts_canonicalise_bare_and_alias_spellings() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-item-facts-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, body: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        write("pack/items.json", r#"{"stick":{}}"#);
        write(
            "pack/data/minecraft/tags/item/Sticks.json",
            r#"{"values":["stick"]}"#,
        );
        let recipe = |condition: &str| {
            format!(
                r#"{{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{{"id":"minecraft:stick"}},"neoforge:conditions":[{condition}]}}"#
            )
        };
        write(
            "pack/data/minecraft/recipe/by_item.json",
            &recipe(r#"{"type":"neoforge:item_exists","item":"minecraft:stick"}"#),
        );
        write(
            "pack/data/minecraft/recipe/by_tag.json",
            &recipe(
                r#"{"type":"neoforge:not","value":{"type":"neoforge:tag_empty","tag":"minecraft:sticks"}}"#,
            ),
        );
        let mut loaded: Vec<String> = load_datapacks(&root)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        loaded.sort();
        assert_eq!(loaded, ["by_item", "by_tag"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// The Bedrock resolution matches `recipe_filters` rule for
    /// rule: `--data-dir` both forms (first valid wins, flag-like
    /// and space-padded values rejected), the properties toggle's aliases /
    /// boolean spellings / last-line-wins, and
    /// `load_bedrock_from` honouring the config handle's toggle.
    #[test]
    fn bedrock_resolution_matches_recipe_filters() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            cli_data_dir(&args(&["--data-dir", "/srv/a", "--data-dir=/srv/b"])),
            Some(std::path::PathBuf::from("/srv/a"))
        );
        assert_eq!(
            cli_data_dir(&args(&["--data-dir=/srv/b"])),
            Some(std::path::PathBuf::from("/srv/b"))
        );
        assert_eq!(cli_data_dir(&args(&["--data-dir", "--flag"])), None);
        assert_eq!(cli_data_dir(&args(&["--data-dir="])), None);
        assert_eq!(cli_data_dir(&args(&[])), None);
        // Space-padded values are not a directory in either
        // form, as in `parse_cli` and `recipe_filters`: this
        // copy used to accept them verbatim, so recipes (and
        // the toggle) loaded from a padded folder the server
        // and its filters never use. A later valid
        // `--data-dir` still sets the dir; interior spaces
        // and a dash-leading `=` value stay valid.
        for padded in [
            vec!["--data-dir", " /srv/velors "],
            vec!["--data-dir= /srv/velors"],
            vec!["--data-dir=/srv/velors "],
        ] {
            assert_eq!(cli_data_dir(&args(&padded)), None, "{padded:?}");
        }
        assert_eq!(
            cli_data_dir(&args(&["--data-dir", " /srv/padded ", "--data-dir=/srv/b"])),
            Some(std::path::PathBuf::from("/srv/b"))
        );
        assert_eq!(
            cli_data_dir(&args(&["--data-dir= /srv/padded", "--data-dir", "/srv/b"])),
            Some(std::path::PathBuf::from("/srv/b"))
        );
        assert_eq!(
            cli_data_dir(&args(&["--data-dir", "/srv/my dir"])),
            Some(std::path::PathBuf::from("/srv/my dir"))
        );
        assert_eq!(
            cli_data_dir(&args(&["--data-dir=-foo"])),
            Some(std::path::PathBuf::from("-foo"))
        );

        assert_eq!(properties_datapacks_enabled(""), None);
        assert_eq!(
            properties_datapacks_enabled("# datapacks-enabled=false\n! enable-datapacks=off\n"),
            None
        );
        // Last valid line wins, aliases and spellings included;
        // a bad boolean leaves the running value.
        assert_eq!(
            properties_datapacks_enabled(
                "\u{feff}datapacks-enabled=false\nmodules.datapacks=yes\n"
            ),
            Some(true)
        );
        assert_eq!(
            properties_datapacks_enabled("enable-datapacks=0\ndatapacks-enabled=maybe\n"),
            Some(false)
        );
        // Key spellings the config parser canonicalises to the
        // toggle (case, underscores, a BOM before the key) name
        // it here too; a spelling it leaves unknown
        // (`modules_datapacks` -> `modules-datapacks`) does not.
        for props in [
            "Datapacks_Enabled=false\n",
            "MODULES.DATAPACKS=off\n",
            "Enable_Datapacks=0\n",
            "x=1\n\u{feff}datapacks-enabled=false\n",
            // Combined spellings config canonicalises the same
            // way: surrounding space, BOM before the key, case
            // and underscores together, on every alias.
            "  DATAPACKS_ENABLED  =  false  \n",
            "\u{feff} Modules.Datapacks = off\n",
            "x=1\n\u{feff} ENABLE_DATAPACKS=0\n",
        ] {
            assert_eq!(properties_datapacks_enabled(props), Some(false), "{props:?}");
        }
        // Spellings `canonical_key` leaves unknown name no
        // toggle here either; inventing them would disable
        // datapack recipes the config loader kept enabled.
        for props in [
            "modules_datapacks=false\n",
            "modules-datapacks=false\n",
            "enable.datapacks=false\n",
            "datapacks=false\n",
        ] {
            assert_eq!(properties_datapacks_enabled(props), None, "{props:?}");
        }

        let root =
            std::env::temp_dir().join(format!("horizon-recipe-bedrock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("datapacks/data/minecraft/recipe")).unwrap();
        fs::write(
            root.join("datapacks/data/minecraft/recipe/stick.json"),
            r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#,
        )
        .unwrap();
        assert_eq!(load_bedrock_from(&root, true).len(), 1);
        assert!(load_bedrock_from(&root, false).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    /// The allocation-free toggle reading (case-insensitive
    /// `parse_bool`, byte-mapped key comparison) accepts
    /// exactly the spellings the owned lowercased/folded
    /// strings did: every boolean spelling in any ASCII case
    /// and padding, the toggle keys under case/underscore/BOM
    /// canonicalisation amid unrelated properties, and no
    /// near-miss key (`modules_datapacks` folds to the unknown
    /// `modules-datapacks`, a dot is not an underscore, a
    /// longer/shorter/non-ASCII key names nothing).
    #[test]
    fn datapacks_toggle_reading_is_case_and_fold_exact() {
        for v in ["true", "True", "TRUE", " YeS ", "ON", "oN", "1"] {
            assert_eq!(parse_bool(v), Some(true), "{v:?}");
        }
        for v in ["false", "False", "FALSE", " No ", "OFF", "oFf", "0"] {
            assert_eq!(parse_bool(v), Some(false), "{v:?}");
        }
        for v in ["", "  ", "2", "truthy", "yes please", "tür", "-1"] {
            assert_eq!(parse_bool(v), None, "{v:?}");
        }
        assert_eq!(
            properties_datapacks_enabled(
                "server-port=19132\nmotd=hello_world\nDATAPACKS_ENABLED=YeS\n"
            ),
            Some(true)
        );
        assert_eq!(
            properties_datapacks_enabled("\u{feff} Modules.Datapacks = OFF\n"),
            Some(false)
        );
        assert_eq!(
            properties_datapacks_enabled("enable_datapacks=off\ndatapacks-enabled=maybe\n"),
            Some(false)
        );
        for props in [
            "modules_datapacks=false\n",
            "enable.datapacks=false\n",
            "datapacks-enabledx=false\n",
            "datapacks-enable=false\n",
            "datapacks_-enabled=false\n",
            "datapacks-enabled\u{e9}=false\n",
            "d\u{e4}tapacks-enabled=false\n",
        ] {
            assert_eq!(properties_datapacks_enabled(props), None, "{props:?}");
        }
    }

    /// Item and tag facts fail separately: a later pack whose
    /// `tags/item` path cannot be listed (here a file where the
    /// folder belongs) still answers `neoforge:item_exists` from
    /// its `items.json`, so its conditioned override loads and
    /// replaces the earlier pack's recipe; only `tag_empty`,
    /// which counts tag members against those items, stays
    /// unanswerable there and tombstones the earlier recipe.
    /// Previously the tag-load error voided both facts, so the
    /// `item_exists` override was dropped (and tombstoned the
    /// earlier recipe) over tags it never asked about.
    #[test]
    fn unreadable_item_tags_do_not_void_item_exists() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-tag-facts-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, body: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        let recipe = |result: &str, condition: &str| {
            format!(
                r#"{{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{{"id":"{result}"}}{condition}}}"#
            )
        };
        write(
            "a_pack/data/minecraft/recipe/stick.json",
            &recipe("minecraft:oak_planks", ""),
        );
        write(
            "a_pack/data/minecraft/recipe/torch.json",
            &recipe("minecraft:torch", ""),
        );
        write("b_pack/items.json", r#"{"minecraft:stick":{}}"#);
        write("b_pack/data/minecraft/tags/item", "not a folder");
        write(
            "b_pack/data/minecraft/recipe/stick.json",
            &recipe(
                "minecraft:birch_planks",
                r#","neoforge:conditions":[{"type":"neoforge:item_exists","item":"minecraft:stick"}]"#,
            ),
        );
        write(
            "b_pack/data/minecraft/recipe/torch.json",
            &recipe(
                "minecraft:torch",
                r#","neoforge:conditions":[{"type":"neoforge:tag_empty","tag":"minecraft:sticks"}]"#,
            ),
        );
        let loaded: Vec<(String, String)> = load_datapacks(&root)
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [("stick".to_owned(), "minecraft:birch_planks".to_owned())]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// `item_exists` alone never reads the tag folder: with a
    /// broken `tags/item` path in place it still answers from
    /// `items.json`, and the tags are only read when a
    /// `tag_empty` question actually asks (here after the folder
    /// is repaired, so the answer reflects the repaired folder).
    /// The joined facts cell this replaces scanned and parsed
    /// every item tag on the first `item_exists` question and
    /// cached that broken tag load for the whole recipe load.
    #[test]
    fn item_exists_does_not_read_item_tags_until_asked() {
        use horizon_world::conditions::ItemFacts as _;
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-lazy-tags-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/tags")).unwrap();
        fs::write(root.join("items.json"), r#"{"minecraft:stick":{}}"#).unwrap();
        fs::write(root.join("data/minecraft/tags/item"), "not a folder").unwrap();
        let facts = RootItems {
            root: &root,
            overlay: PackOverlay::NONE,
            items: OnceCell::new(),
            tags: OnceCell::new(),
        };
        assert_eq!(facts.item_exists("minecraft:stick"), Some(true));
        // Repair the tag folder; a tag read deferred until now
        // sees it, where an eager read at `item_exists` time
        // would have cached the failure above as unanswerable.
        fs::remove_file(root.join("data/minecraft/tags/item")).unwrap();
        fs::create_dir_all(root.join("data/minecraft/tags/item")).unwrap();
        fs::write(
            root.join("data/minecraft/tags/item/sticks.json"),
            r#"{"values":["minecraft:stick"]}"#,
        )
        .unwrap();
        assert_eq!(facts.item_tag_empty("minecraft:sticks"), Some(false));
        let _ = fs::remove_dir_all(&root);
    }

    /// The canonical-spelling fast path (`is_canonical`, which
    /// lets `items`/`tags` keep an owned key instead of
    /// rebuilding it through `qualified`) accepts exactly the
    /// spellings `qualified` returns unchanged, and a root
    /// mixing canonical, bare, empty-namespace, padded,
    /// upper-case and invalid keys still answers
    /// `item_exists` by the canonical id alone.
    #[test]
    fn canonical_item_keys_are_kept_and_aliases_still_canonicalise() {
        use horizon_world::conditions::ItemFacts as _;
        for id in ["minecraft:stick", "gem:ruby", "mymod:a/b.c-d_e"] {
            assert!(is_canonical(id), "{id}");
            assert_eq!(qualified(id), id);
        }
        for id in [
            "stick",
            ":stick",
            "minecraft:",
            "Minecraft:Stone",
            " minecraft:stick",
            "minecraft:stick ",
            "minecraft : stick",
            "minecraft:st ick",
            "minecraft:a:b",
            "..:stick",
            "",
        ] {
            assert!(!is_canonical(id), "{id}");
        }
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-canonical-items-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("items.json"),
            r#"{"minecraft:stick":{},"gem:ruby":{},"torch":{},
                ":apple":{},"Minecraft:Stone":{}," padded:gem ":{},
                "bad!id":{},"minecraft:":{}}"#,
        )
        .unwrap();
        let facts = RootItems {
            root: &root,
            overlay: PackOverlay::NONE,
            items: OnceCell::new(),
            tags: OnceCell::new(),
        };
        for id in [
            "minecraft:stick",
            "gem:ruby",
            "minecraft:torch",
            "minecraft:apple",
            "minecraft:stone",
            "padded:gem",
        ] {
            assert_eq!(facts.item_exists(id), Some(true), "{id}");
        }
        assert_eq!(facts.item_exists("minecraft:bad"), Some(false));
        assert_eq!(facts.item_exists("bad!id"), Some(false));
        let _ = fs::remove_dir_all(&root);
    }

    /// A file where a recipe folder belongs is an unreadable
    /// namespace folder, not an absent one: the generated root
    /// fails whole instead of silently serving no vanilla
    /// recipes, and an operator pack skips that namespace alone
    /// (warned about) while its other namespaces still load.
    /// The `is_dir` gate this replaces read both as simply
    /// missing, so the recipes vanished with nothing said. A
    /// genuinely missing folder stays the silent absence the
    /// datapack test above relies on.
    #[test]
    fn recipe_folder_that_is_a_file_is_not_silently_absent() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-folder-file-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, body: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        let recipe = r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#;
        // Generated root: `data/minecraft/recipe` is a file.
        write("gen/data/minecraft/recipe", "not a folder");
        assert!(sources(&root.join("gen"), &PackOverlay::NONE).is_err());
        // Operator pack: same broken vanilla folder beside a
        // sound foreign namespace, which still loads.
        write("packs/pack/data/minecraft/recipe", "not a folder");
        write("packs/pack/data/gem/recipe/ruby.json", recipe);
        let loaded: Vec<String> = load_datapacks(&root.join("packs"))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["gem:ruby"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// Two overlay entries naming one id within the same pass --
    /// two aliases (`entry` beside `:entry`), or the same
    /// canonical key twice -- select the same winner in either
    /// slice order. Previously `put` let whichever entry came
    /// last in the overlay slice win, so reversing the slice
    /// silently swapped the served recipe.
    #[test]
    fn overlay_same_pass_winner_does_not_depend_on_slice_order() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-overlay-order-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/recipe")).unwrap();
        let recipe = |result: &str| {
            json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}})
            .to_string()
            .into_bytes()
        };
        for name in ["entry", "both"] {
            fs::write(
                root.join(format!("data/minecraft/recipe/{name}.json")),
                recipe("minecraft:stick"),
            )
            .unwrap();
        }
        let files: Vec<(String, Vec<Vec<u8>>)> = vec![
            (
                "recipe/:entry".to_owned(),
                vec![recipe("minecraft:alias_colon")],
            ),
            (
                "recipe/entry".to_owned(),
                vec![recipe("minecraft:alias_bare")],
            ),
            (
                "recipe/minecraft:both".to_owned(),
                vec![recipe("minecraft:canonical_a")],
            ),
            (
                "recipe/minecraft:both".to_owned(),
                vec![recipe("minecraft:canonical_b")],
            ),
        ];
        let mut reversed = files.clone();
        reversed.reverse();
        // The greatest entry in (raw id, version bytes) order
        // wins each id: `entry` over `:entry`, and the
        // `canonical_b` bytes over `canonical_a`.
        let expected = [
            ("both".to_owned(), "minecraft:canonical_b".to_owned()),
            ("entry".to_owned(), "minecraft:alias_bare".to_owned()),
        ];
        for files in [&files, &reversed] {
            let overlay = PackOverlay {
                files,
                ..PackOverlay::NONE
            };
            let mut loaded: Vec<(String, String)> = sources(&root, &overlay)
                .unwrap()
                .into_iter()
                .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
                .collect();
            loaded.sort();
            assert_eq!(loaded, expected);
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// One pack reached twice is one pack at its first
    /// position: a linked alias sorting after another pack
    /// must not re-apply the earlier pack over it. Previously
    /// `z_link` loaded `a_pack` a second time, after `b_pack`,
    /// so the earliest pack's recipe won the merge.
    #[cfg(unix)]
    #[test]
    fn linked_alias_of_a_pack_does_not_reapply_it_later() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-pack-alias-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, result: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let recipe = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            fs::write(file, recipe.to_string()).unwrap();
        };
        write("a_pack/data/minecraft/recipe/stick.json", "minecraft:oak_planks");
        write("b_pack/data/minecraft/recipe/stick.json", "minecraft:birch_planks");
        std::os::unix::fs::symlink(root.join("a_pack"), root.join("z_link")).unwrap();
        let loaded: Vec<(String, String)> = load_datapacks(&root)
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [("stick".to_owned(), "minecraft:birch_planks".to_owned())]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A broken pack is warned about and skipped alone, never
    /// silently read as no pack: a `data` that is a file (in a
    /// subfolder pack, and in the `datapacks/` root itself)
    /// beside a sound pack, whose recipes still load. The
    /// `is_dir` discovery gate this replaces dropped such a
    /// pack with nothing said, so its recipes vanished exactly
    /// as if the operator had never installed it.
    #[test]
    fn pack_with_data_file_is_skipped_not_silent() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-data-file-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, body: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        let recipe = r#"{"type":"minecraft:crafting_shapeless","ingredients":[],"result":{"id":"minecraft:stick"}}"#;
        // Broken subfolder pack beside a sound one; a plain
        // non-pack entry beside them stays silent and ignored.
        write("packs/a_broken/data", "not a folder");
        write("packs/b_pack/data/minecraft/recipe/stick.json", recipe);
        write("packs/README.md", "packs go here");
        let loaded: Vec<String> = load_datapacks(&root.join("packs"))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["stick"]);
        // The `datapacks/` root itself holding a `data` file:
        // not a pack root, and its subfolder pack still loads.
        write("rooted/data", "not a folder");
        write("rooted/pack/data/gem/recipe/ruby.json", recipe);
        let loaded: Vec<String> = load_datapacks(&root.join("rooted"))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(loaded, ["gem:ruby"]);
        let _ = fs::remove_dir_all(&root);
    }

    /// Borrowed overlay layers keep the stack order the owned
    /// clones had: a conditioned-out canonical overlay file
    /// is treated as not there and the alias overlay layer
    /// under it loads, ahead of the root recipe under both;
    /// a malformed canonical overlay file still tombstones
    /// the alias layer and the root alike. Guards the
    /// `Cow::Borrowed` layer stack (no per-version clone)
    /// against an ordering or fall-through regression.
    #[test]
    fn conditioned_out_canonical_overlay_lets_alias_overlay_load() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-overlay-alias-layers-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let recipe = |result: &str, conditioned_out: bool| {
            let mut v = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            if conditioned_out {
                v["neoforge:conditions"] = json!([{"type": "neoforge:false"}]);
            }
            v.to_string().into_bytes()
        };
        for name in ["entry", "kept"] {
            fs::write(dir.join(format!("{name}.json")), recipe("minecraft:stick", false))
                .unwrap();
        }
        let files = [
            ("recipe/entry".to_owned(), vec![recipe("minecraft:alias", false)]),
            (
                "recipe/minecraft:entry".to_owned(),
                vec![recipe("minecraft:canonical", true)],
            ),
            ("recipe/:kept".to_owned(), vec![recipe("minecraft:alias", false)]),
            ("recipe/minecraft:kept".to_owned(), vec![b"not json".to_vec()]),
        ];
        let overlay = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        let loaded: Vec<(String, String)> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [("entry".to_owned(), "minecraft:alias".to_owned())]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// Multi-version overlay entries stack every version in
    /// order, alias entries under canonical ones, with rows
    /// in first-insertion (alias-pass) order: the owned name
    /// moving into an entry's last version's layer (instead
    /// of a clone per version) must not empty the name the
    /// earlier versions clone, reorder the stack, or move a
    /// row. A conditioned-out canonical stack falls through
    /// both its versions to the alias entry's top version,
    /// and a conditioned-out top version of a canonical-only
    /// entry lets its lower version load.
    #[test]
    fn multi_version_overlay_entries_stack_in_order() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-overlay-multi-version-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/recipe");
        fs::create_dir_all(&dir).unwrap();
        let recipe = |result: &str, conditioned_out: bool| {
            let mut v = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            if conditioned_out {
                v["neoforge:conditions"] = json!([{"type": "neoforge:false"}]);
            }
            v.to_string().into_bytes()
        };
        for name in ["entry", "kept", "both"] {
            fs::write(dir.join(format!("{name}.json")), recipe("minecraft:stick", false))
                .unwrap();
        }
        let files = [
            // Alias entry under a canonical entry whose two
            // versions are both conditioned out: the alias
            // top version serves.
            (
                "recipe/entry".to_owned(),
                vec![
                    recipe("minecraft:alias_lower", false),
                    recipe("minecraft:alias_top", false),
                ],
            ),
            (
                "recipe/minecraft:entry".to_owned(),
                vec![
                    recipe("minecraft:canonical_lower", true),
                    recipe("minecraft:canonical_top", true),
                ],
            ),
            // Sound canonical version over two alias versions.
            (
                "recipe/kept".to_owned(),
                vec![
                    recipe("minecraft:alias_lower", false),
                    recipe("minecraft:alias_top", false),
                ],
            ),
            (
                "recipe/minecraft:kept".to_owned(),
                vec![recipe("minecraft:canonical", false)],
            ),
            // Canonical-only entry: conditioned-out top
            // version, lower version serves.
            (
                "recipe/minecraft:both".to_owned(),
                vec![
                    recipe("minecraft:lower", false),
                    recipe("minecraft:top", true),
                ],
            ),
        ];
        let overlay = PackOverlay {
            files: &files,
            ..PackOverlay::NONE
        };
        // Exact row order, not sorted: alias rows insert
        // first (`entry`, `kept`), the canonical-only row
        // (`both`) after them, canonical versions stacking
        // onto the alias rows without moving them.
        let loaded: Vec<(String, String)> = sources(&root, &overlay)
            .unwrap()
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [
                ("entry".to_owned(), "minecraft:alias_top".to_owned()),
                ("kept".to_owned(), "minecraft:canonical".to_owned()),
                ("both".to_owned(), "minecraft:lower".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// Display names keep their spelling class through the
    /// `display` fast path: a canonical bare vanilla file and
    /// a canonical namespace file serve under their own names,
    /// an upper-case alias spelling of each serves under the
    /// canonical name, and alias rows still insert before
    /// canonical rows (the layer order the stack relies on),
    /// whatever order the folders list their files in.
    /// Previously every file paid a `qualified` rebuild plus a
    /// stripped copy to reach these same names; this guards
    /// the names and order that rebuild produced.
    #[test]
    fn display_names_keep_canonical_and_alias_spellings() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-display-names-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, result: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let recipe = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            fs::write(file, recipe.to_string()).unwrap();
        };
        write(
            "pack/data/minecraft/recipe/entry.json",
            "minecraft:stick",
        );
        write("pack/data/minecraft/recipe/Kept.json", "minecraft:torch");
        write("pack/data/gem/recipe/ruby.json", "gem:ruby");
        write("pack/data/gem/recipe/Topaz.json", "gem:topaz");
        let loaded: Vec<(String, String)> = load_datapacks(&root)
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [
                ("kept".to_owned(), "minecraft:torch".to_owned()),
                ("gem:topaz".to_owned(), "gem:topaz".to_owned()),
                ("entry".to_owned(), "minecraft:stick".to_owned()),
                ("gem:ruby".to_owned(), "gem:ruby".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// The inline single layer pops exactly as the one-element
    /// `Vec` it replaces did, and stacking a second layer
    /// keeps the whole stack top-first -- the unreadable-file
    /// absence (`Some(None)`) included, never read as
    /// exhaustion -- without moving the id's row from its
    /// first-insertion position. Guards the per-id heap
    /// buffer a lone layer no longer allocates.
    #[test]
    fn layers_pop_top_first_with_and_without_stacking() {
        use std::borrow::Cow;
        let mut rows: Rows<Layers<'_>> = Rows::default();
        rows.push_layer("single".to_owned(), Some(Cow::Borrowed(&b"root"[..])));
        rows.push_layer("stacked".to_owned(), Some(Cow::Borrowed(&b"root"[..])));
        rows.push_layer("stacked".to_owned(), None);
        rows.push_layer("stacked".to_owned(), Some(Cow::Borrowed(&b"top"[..])));
        let mut rows = rows.into_rows().into_iter();
        let (name, mut layers) = rows.next().unwrap();
        assert_eq!(name, "single");
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"root"[..]))));
        assert_eq!(layers.pop_top(), None);
        assert_eq!(layers.pop_top(), None);
        let (name, mut layers) = rows.next().unwrap();
        assert_eq!(name, "stacked");
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"top"[..]))));
        assert_eq!(layers.pop_top(), Some(None));
        assert_eq!(layers.pop_top(), Some(Some(Cow::Borrowed(&b"root"[..]))));
        assert_eq!(layers.pop_top(), None);
        assert!(rows.next().is_none());
    }

    /// Root layers borrow the retained folders' bytes (no
    /// per-file copy out of the folder): the vanilla folder
    /// still names its files bare and a namespace folder
    /// whole, an alias spelling still stacks under its
    /// canonical file (so a conditioned-out canonical file
    /// lets the alias load), row order is still alias rows
    /// before canonical rows, and a later pack still
    /// overrides one id in place. Guards the folder
    /// retention the borrowed layers rely on against a
    /// namespace/order mix-up in the two-phase collect.
    #[test]
    fn borrowed_root_layers_keep_vanilla_namespace_and_alias_stack() {
        let root = std::env::temp_dir().join(format!(
            "horizon-recipe-borrowed-root-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let recipe = |result: &str, conditioned_out: bool| {
            let mut v = json!({"type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:stick"], "result": {"id": result}});
            if conditioned_out {
                v["neoforge:conditions"] = json!([{"type": "neoforge:false"}]);
            }
            v.to_string()
        };
        let write = |path: &str, body: String| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        };
        write(
            "a_pack/data/minecraft/recipe/entry.json",
            recipe("minecraft:canonical", true),
        );
        write(
            "a_pack/data/minecraft/recipe/Entry.json",
            recipe("minecraft:alias", false),
        );
        write(
            "a_pack/data/gem/recipe/ruby.json",
            recipe("gem:ruby", false),
        );
        write(
            "a_pack/data/gem/recipe/Topaz.json",
            recipe("gem:topaz", false),
        );
        write(
            "b_pack/data/gem/recipe/ruby.json",
            recipe("gem:ruby_block", false),
        );
        let loaded: Vec<(String, String)> = load_datapacks(&root)
            .into_iter()
            .map(|(name, v)| (name, v["result"]["id"].as_str().unwrap().to_owned()))
            .collect();
        assert_eq!(
            loaded,
            [
                ("entry".to_owned(), "minecraft:alias".to_owned()),
                ("gem:topaz".to_owned(), "gem:topaz".to_owned()),
                ("gem:ruby".to_owned(), "gem:ruby_block".to_owned()),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }
}
