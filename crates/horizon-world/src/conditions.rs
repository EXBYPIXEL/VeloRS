//! Data-file load conditions (`neoforge:conditions` and `fabric:load_conditions`):
//! a data file that carries either key loads only when every condition in it
//! holds, and is silently absent otherwise (NeoForge's `ICondition` and
//! Fabric's `ResourceCondition`). Mods' packs lean on them for cross-mod
//! recipes — a recipe for another mod's material only makes sense to load
//! when that mod's data is in the root.
//!
//! Bedrock status: copied from Horizon; harmonization is
//! `feature_id`/`resource_id` delegating identifier validation to
//! horizon-core's `Identifier` instead of a local charset/default-
//! namespace copy, malformed condition shapes (including the
//! item/tag/registry conditions' own fields) failing closed with a
//! named diagnostic instead of falling through to a registered
//! handler, a condition's own `type`/`condition` name
//! canonicalised through `Identifier` before the handler lookup
//! (a bare or empty-namespace name is `minecraft:`'s, and a
//! non-identifier name is malformed, never a handler question),
//! each `with_lookup` candidate owning its answer
//! cache, a canonical item/tag/condition id borrowed instead of
//! reformatted into a fresh string, an empty-namespace id whose
//! path no identifier can hold (`:entry!`) still reporting under
//! `minecraft` instead of shifting the resource folder into the
//! namespace slot, absolute diagnostic paths
//! keeping the resource
//! `data/...` suffix when a subpath itself contains a `data`
//! segment, Windows path separators normalised before that
//! reduction, duplicate separators, `.` segments and lexical
//! `..` segments collapsed in that reduction and in
//! `check_resource_errors` folder spellings (`tags/item/`,
//! `tags\item`, `recipe/../tags/item`), current NeoForge
//! built-ins (`always`/`never`, `registered`, and `tag_empty`'s
//! optional `registry`) answered
//! beside Horizon's older `true`/`false`/`item_exists` spellings
//! (a non-item registry stays unknown rather than being answered
//! from item facts), a Fabric item/tag condition with one definitively
//! absent/empty value answering known-false beside an unknown
//! fact instead of falling through to a handler, and
//! multi-segment resource folders (`tags/item`)
//! escalating in `check_resource_errors` instead of only a single
//! folder segment ever matching, and that folder filter requiring
//! the `data/<namespace>/` prefix it reads past instead of
//! escalating any path whose third segment happens to name the
//! folder (`assets/example/recipe/flag.json`), and that folder
//! check matching each diagnostic path segment by segment and
//! joining its messages in place instead of collecting a segment
//! list per path and a message list, and captured feature flags
//! (sorted at capture) answered by binary search against the
//! virtual `namespace:path` spelling instead of a linear scan.
//! The live slice is
//! `LoadConditions::vanilla().allows_id` over the embedded vanilla
//! `jukebox_song` and goat-horn `instrument` definitions in
//! horizon-items `condition_files`, whose comparator/length output
//! drives `src/containers.rs` and `src/server.rs` and whose
//! instrument sound/duration/volume/name output drives
//! `src/animations.rs` and `src/items.rs` (the hand-listed disc and
//! goat-horn tables there are deleted).
//! The datapack loads that also call this module (loot/damage
//! overlays, recipe sources, item registries) are production-compiled
//! but have no prepared resource root in the Bedrock server yet, and
//! registered condition handlers (`with_lookup`) have no production
//! caller; do not count those paths as phone-proven. Feature-flag
//! capture (`for_features`/`feature_flags`), the
//! `allows_parts`/`allows_path` entry points, `has_registered`, and
//! the free `conditions_hold` evaluator likewise have no production
//! caller in `crates/`+`src/` today (tests only); the shared
//! evaluator behind them (`conditions_hold_with_lookup` and its
//! `ConditionLookup`, zero callers outside this file) is
//! `pub(crate)`.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const VANILLA_FEATURE: &str = "minecraft:vanilla";

/// Package IDs and feature flags captured by the engine for one owning data load.
/// Readers share this immutable view instead of inferring it from resource namespaces.
/// Resource selection happens before evaluating ordinary JSON files. Stacked
/// tags and data maps instead evaluate each layer before merge or replace.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LoadConditions {
    mods: Vec<String>,
    features: Option<Arc<[String]>>,
    registered: Option<RegisteredLookup>,
    diagnostics: Diagnostics,
}

impl LoadConditions {
    /// A vanilla data load has the built-in package only.
    pub const fn vanilla() -> Self {
        Self {
            mods: Vec::new(),
            features: None,
            registered: None,
            diagnostics: Diagnostics::new(),
        }
    }

    /// Capture IDs visible to the owning load's side. The engine supplies its
    /// enabled-mod inventory's server view for logical-server data.
    pub fn new<'a>(ids: impl IntoIterator<Item = &'a str>) -> Self {
        let mut mods: Vec<_> = ids
            .into_iter()
            // An empty id names no package: capturing it would let an
            // empty `modid`/`values` entry hold as a loaded mod.
            .filter(|id| !id.is_empty() && *id != "minecraft")
            .map(str::to_owned)
            .collect();
        mods.sort();
        mods.dedup();
        Self {
            mods,
            features: None,
            registered: None,
            diagnostics: Diagnostics::default(),
        }
    }

    /// Capture an owning world's feature flags before registration and resource evaluation.
    /// World-less loads use the built-in vanilla flag through [`Self::new`].
    pub fn for_features<'a>(ids: impl IntoIterator<Item = &'a str>, features: &[String]) -> Self {
        // Capture flags the way `new` captures mod ids and `feature_id`
        // reads a condition's flag: canonicalised through horizon-core's
        // `Identifier` (`vanilla` and `:vanilla` are `minecraft:vanilla`),
        // sorted and deduplicated, so equivalent spellings/orderings of
        // one flag set share one identity and one answer. A flag that is
        // not an identifier is kept verbatim: it can never match a
        // condition's canonical flag, but `feature_flags` still reports
        // what the load was handed.
        let mut flags: Vec<String> = features
            .iter()
            .map(|flag| resource_id(flag).unwrap_or_else(|| flag.clone()))
            .collect();
        flags.sort();
        flags.dedup();
        Self {
            // An empty list is a save's default: vanilla's flag alone.
            features: (!flags.is_empty() && flags != [VANILLA_FEATURE]).then(|| flags.into()),
            ..Self::new(ids)
        }
    }

    /// Explicit flags when the data load differs from vanilla's default feature set.
    pub fn feature_flags(&self) -> Option<&Arc<[String]>> {
        self.features.as_ref()
    }

    /// Use the recipe source's inventory while retaining this candidate's
    /// registered handlers, evaluation cache and diagnostics.
    pub fn with_mod_inventory<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Self {
        let mut view = self.clone();
        view.mods = Self::new(ids).mods;
        if view.mods != self.mods {
            view.diagnostics = match &self.registered {
                Some(registered) => registered
                    .0
                    .inventories
                    .lock()
                    .unwrap()
                    .entry(view.mods.clone())
                    .or_default()
                    .clone(),
                // Without handlers there are no cached answers or errors;
                // keep foreign diagnostic deduplication shared across the candidate.
                None => self.diagnostics.clone(),
            };
        }
        view
    }

    /// Retain unknown-condition diagnostics for a load that must refuse them.
    pub fn with_diagnostics(mut self) -> Self {
        if self.diagnostics.0.is_none() {
            self.diagnostics = Diagnostics::default();
        }
        self
    }

    /// Refuse ordinary errors and unknown conditions belonging to this resource folder.
    /// Other resource folders retain their existing diagnostic policy.
    /// The folder may itself span segments (`tags/item`,
    /// `worldgen/biome`): it matches the segments after
    /// `data/<namespace>/` only when a file segment follows it, so a
    /// folder naming the file itself never matches. The spelling
    /// is normalised the way diagnostic paths are (`tags/item/`,
    /// `./tags//item`, `tags\item` and `recipe/../tags/item` are
    /// the one folder); a folder with no segment left (`""`, `/`,
    /// `.`) matches nothing, and a leading `..` names a folder
    /// outside the resource tree, so it matches nothing either.
    pub fn check_resource_errors(&self, folder: &str) -> Result<(), String> {
        self.check_errors()?;
        if let Some(state) = &self.diagnostics.0 {
            let folder = normalised_segments(folder);
            let state = state.lock().unwrap();
            if folder.is_empty() {
                return Ok(());
            }
            // Match each diagnostic path segment by segment
            // instead of collecting its segments, and join the
            // matching messages as they are found instead of
            // collecting them first: a folder check over many
            // foreign errors allocates only the error it returns.
            // The folder sits after `data/<namespace>/`: a
            // diagnostic path without that prefix (an
            // `assets/...` file, a bare filesystem path) never
            // belongs to a data resource folder, however its
            // third segment is spelled, and a file segment must
            // follow the folder, so a folder naming the file
            // itself never matches.
            let mut errors = String::new();
            let mut found = false;
            for (path, message) in &state.foreign_errors {
                let mut segments = path.split('/');
                let matches = segments.next() == Some("data")
                    && segments.next().is_some()
                    && folder
                        .iter()
                        .all(|segment| segments.next() == Some(*segment))
                    && segments.next().is_some();
                if matches {
                    if found {
                        errors.push_str("; ");
                    }
                    found = true;
                    errors.push_str(message);
                }
            }
            if found {
                return Err(errors);
            }
        }
        Ok(())
    }

    pub fn mod_loaded(&self, id: &str) -> bool {
        !id.is_empty()
            && (id == "minecraft"
                || self
                    .mods
                    .binary_search_by(|loaded| loaded.as_str().cmp(id))
                    .is_ok())
    }

    /// Attach the engine's immutable registration table to this candidate load.
    /// Each attach is a new candidate: it starts with fresh diagnostics
    /// and an empty answer cache, so two candidates cloned from one
    /// base and given different handlers can never read each other's
    /// cached answers or errors. Clones of the returned candidate
    /// share its cache, as one load's readers should.
    pub fn with_lookup(
        mut self,
        owned: BTreeMap<String, String>,
        lookup: impl Fn(&str, &Value) -> Option<Result<bool, String>> + Send + Sync + 'static,
    ) -> Self {
        self.diagnostics = Diagnostics::default();
        self.registered = Some(RegisteredLookup(std::sync::Arc::new(LookupState {
            lookup: Box::new(lookup),
            owned,
            inventories: std::sync::Mutex::new(BTreeMap::from([(
                self.mods.clone(),
                self.diagnostics.clone(),
            )])),
        })));
        self
    }

    /// Whether this candidate has any registered condition handlers.
    pub fn has_registered(&self) -> bool {
        self.registered.is_some()
    }

    /// Unknown condition kinds retain the built-in fail-closed behavior.
    pub fn allows(&self, file: &Value) -> bool {
        self.allows_file(file, "data file")
    }

    /// Evaluate a resource, constructing its path only for registered handlers or diagnostics.
    pub fn allows_id(&self, file: &Value, kind: &str, id: &str) -> bool {
        self.allows_id_with_items(file, kind, id, None)
    }

    /// [`Self::allows_id`] for a load that knows its items and item tags, so
    /// `neoforge:item_exists`, `neoforge:tag_empty`, `fabric:registry_contains`
    /// (`minecraft:item`), `fabric:tags_populated` (`minecraft:item`), and
    /// `fabric:item_tags_populated` are answered.
    pub fn allows_id_with_items(
        &self,
        file: &Value,
        kind: &str,
        id: &str,
        items: Option<&dyn ItemFacts>,
    ) -> bool {
        self.allows_context(file, items, || {
            // Canonicalise through `resource_id`, as every other id
            // in this module is: `entry` and `:entry` are both
            // `minecraft:entry`, where the local split this replaces
            // left `:entry` under an empty namespace
            // (`data//recipe/entry.json`), a second diagnostic/cache
            // path for the same resource. An id no identifier can
            // hold keeps its written split, so the diagnostic names
            // what the caller handed over — except its namespace:
            // an empty one is still vanilla's (`:entry!` is
            // `minecraft`'s, as in `allows_parts`), where keeping
            // it empty built `data//recipe/entry!.json`, whose
            // normalisation shifted `recipe` into the namespace
            // slot and the folder filter never escalated it.
            let canonical = resource_id_cow(id);
            let (namespace, path) = match canonical.as_deref() {
                Some(canonical) => canonical
                    .split_once(':')
                    .expect("a canonical id carries its namespace"),
                None => id.split_once(':').unwrap_or(("minecraft", id)),
            };
            let namespace = if namespace.is_empty() {
                "minecraft"
            } else {
                namespace
            };
            format!("data/{namespace}/{kind}/{path}.json")
        })
    }

    /// Evaluate a resource whose namespace and path are stored separately.
    pub fn allows_parts(&self, file: &Value, kind: &str, namespace: &str, path: &str) -> bool {
        self.allows_context(file, None, || {
            // An empty namespace is vanilla's, as in `allows_id`.
            let namespace = if namespace.is_empty() {
                "minecraft"
            } else {
                namespace
            };
            format!("data/{namespace}/{kind}/{path}.json")
        })
    }

    /// Evaluate a folder resource without joining paths in the no-mod fast path.
    pub fn allows_path(&self, file: &Value, directory: &std::path::Path, name: &str) -> bool {
        self.allows_context(file, None, || {
            directory.join(format!("{name}.json")).display().to_string()
        })
    }

    /// Evaluate once per entry and payload, outside the diagnostics mutex.
    pub fn allows_file(&self, file: &Value, path: &str) -> bool {
        self.allows_context(file, None, || path.to_owned())
    }

    fn allows_context(
        &self,
        file: &Value,
        items: Option<&dyn ItemFacts>,
        context: impl FnOnce() -> String,
    ) -> bool {
        let neoforge = file.get("neoforge:conditions");
        let fabric = file.get("fabric:load_conditions");
        if neoforge.is_none() && fabric.is_none() {
            return true;
        }
        let loaded = |id: &str| self.mod_loaded(id);
        let Some(registered) = &self.registered else {
            // The ordinary path uses only borrowed nodes: no path,
            // cache key or diagnostics lock is needed unless an
            // unknown is named. Collect those names in the same
            // pass that answers (the Vec stays empty, allocating
            // nothing, on the known path), so the load's item facts
            // are asked once and the diagnostic names exactly the
            // unknowns the answer saw, not a second evaluation's.
            let mut names: Vec<String> = Vec::new();
            let answer = evaluate(
                file,
                &loaded,
                self.features.as_deref(),
                items,
                &|_, _| None,
                &BTreeMap::new(),
                &mut |name| names.push(name.to_owned()),
            )
            .expect("empty lookup cannot fail");
            if names.is_empty() {
                return answer;
            }
            // Same `data/...` normalisation the registered branch
            // applies: an absolute `allows_path`/`allows_file` context
            // must land in `foreign_errors` under the resource path
            // `check_resource_errors` filters by folder, not under a
            // filesystem prefix whose third segment is not the folder.
            self.report_unknown(&data_path(&context()), names.into_iter().collect());
            return answer;
        };
        let path = context();
        let path = data_path(&path).into_owned();
        let state = self
            .diagnostics
            .0
            .as_ref()
            .expect("owning candidate diagnostics");
        let answer = || {
            let mut unknown = BTreeSet::new();
            let result = evaluate(
                file,
                &loaded,
                self.features.as_deref(),
                items,
                &*registered.0.lookup,
                &registered.0.owned,
                &mut |name| {
                    unknown.insert(name.to_owned());
                },
            );
            if !unknown.is_empty() {
                self.report_unknown(&path, unknown);
            }
            match result {
                Ok(answer) => answer,
                Err(error) => {
                    let error = format!("{path}: {error}");
                    let mut state = state.lock().unwrap();
                    if !state.errors.contains(&error) {
                        state.errors.push(error);
                    }
                    false
                }
            }
        };
        // Every load that reaches this candidate shares its cache. An answer that
        // asked a load's items holds for those items only, so it isn't kept.
        if items.is_some() {
            return answer();
        }
        let cache_key = match (neoforge, fabric) {
            (Some(nf), None) => nf.to_string(),
            (None, Some(fb)) => format!("fabric:{fb}"),
            (Some(nf), Some(fb)) => format!("{nf}\0fabric:{fb}"),
            (None, None) => unreachable!(),
        };
        let cell = state
            .lock()
            .unwrap()
            .cache
            .entry((path.to_owned(), cache_key))
            .or_default()
            .clone();
        *cell.get_or_init(answer)
    }

    fn report_unknown(&self, path: &str, names: BTreeSet<String>) {
        let diagnostic = || {
            format!(
                "{path}: unknown load conditions [{}]; file left out",
                names.into_iter().collect::<Vec<_>>().join(", ")
            )
        };
        if let Some(state) = &self.diagnostics.0 {
            let mut state = state.lock().unwrap();
            if !state.foreign_errors.contains_key(path) {
                let diagnostic = diagnostic();
                log::error!("{diagnostic}");
                state.foreign_errors.insert(path.to_owned(), diagnostic);
            }
        } else {
            log::error!("{}", diagnostic());
        }
    }

    /// Non-fatal foreign-namespace errors emitted by this candidate, one per file.
    pub fn foreign_errors(&self) -> Vec<String> {
        self.diagnostics
            .0
            .as_ref()
            .map(|state| {
                state
                    .lock()
                    .unwrap()
                    .foreign_errors
                    .values()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Refuse a failed candidate before publishing any of its tables.
    pub fn check_errors(&self) -> Result<(), String> {
        if let Some(state) = self.diagnostics.0.as_ref() {
            let state = state.lock().unwrap();
            if !state.errors.is_empty() {
                return Err(state.errors.join("; "));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct CandidateDiagnostics {
    cache: BTreeMap<(String, String), std::sync::Arc<std::sync::OnceLock<bool>>>,
    foreign_errors: BTreeMap<String, String>,
    errors: Vec<String>,
}
// Diagnostics do not contribute to a resource generation's cache identity.
#[derive(Clone, Debug)]
struct Diagnostics(Option<std::sync::Arc<std::sync::Mutex<CandidateDiagnostics>>>);
impl Diagnostics {
    const fn new() -> Self {
        Self(None)
    }
}
impl Default for Diagnostics {
    fn default() -> Self {
        Self(Some(Default::default()))
    }
}
impl PartialEq for Diagnostics {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Diagnostics {}
impl std::hash::Hash for Diagnostics {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

/// A lower-layer lookup over a raw condition node, including `type`.
/// `None` means the engine has no handler for this name; the engine removes
/// `type` only after finding a handler, avoiding argument copies without mods.
pub(crate) type ConditionLookup<'a> = dyn Fn(&str, &Value) -> Option<Result<bool, String>> + 'a;
type SharedLookup = dyn Fn(&str, &Value) -> Option<Result<bool, String>> + Send + Sync;
struct LookupState {
    inventories: std::sync::Mutex<BTreeMap<Vec<String>, Diagnostics>>,
    lookup: Box<SharedLookup>,
    owned: BTreeMap<String, String>,
}
#[derive(Clone)]
struct RegisteredLookup(std::sync::Arc<LookupState>);
impl std::fmt::Debug for RegisteredLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RegisteredLookup")
    }
}
impl PartialEq for RegisteredLookup {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for RegisteredLookup {}
impl std::hash::Hash for RegisteredLookup {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&std::sync::Arc::as_ptr(&self.0), state);
    }
}

/// Whether a package is enabled for the owning data load.
pub type ModLoaded<'a> = dyn Fn(&str) -> bool + 'a;

/// The items and item tags of the owning data load, which NeoForge's
/// `neoforge:item_exists` (`item`), `neoforge:registered` (`value`, in the
/// item registry), and `neoforge:tag_empty` (`tag`, in the item registry)
/// ask about. `None` means the load can't tell; the condition then stays
/// unknown, as in a load that has no item facts at all.
pub trait ItemFacts {
    fn item_exists(&self, id: &str) -> Option<bool>;
    fn item_tag_empty(&self, tag: &str) -> Option<bool>;
}

/// A condition's item, tag or registry id, canonicalised by
/// horizon-core's `Identifier` exactly as [`feature_id`] canonicalises
/// a feature flag: a missing or empty namespace is vanilla's
/// (`stick` and `:stick` are both `minecraft:stick`), and a
/// charset-invalid or empty-path id (`gem:ruby!`, `..:x`, `a:`,
/// `a:b:c`) is `None`, a shape its codec would refuse. The local
/// default-namespace copy this replaces passed `:stick` through
/// verbatim, an id no item table can ever contain, and passed
/// invalid ids to the load's item facts as ordinary absent items
/// instead of naming them malformed.
fn resource_id(id: &str) -> Option<String> {
    Some(resource_id_cow(id)?.into_owned())
}

/// [`resource_id`] without reformatting an id already spelled
/// canonically (`gem:ruby`): evaluation only reads the canonical
/// form, so it borrows the written one and allocates only for a
/// bare or empty-namespace spelling (`stick`, `:stick`), whose
/// canonical form differs from what was written.
fn resource_id_cow(id: &str) -> Option<std::borrow::Cow<'_, str>> {
    let parsed = feature_id(id)?;
    if id.split_once(':') == Some((parsed.namespace(), parsed.path())) {
        Some(id.into())
    } else {
        Some(format!("{}:{}", parsed.namespace(), parsed.path()).into())
    }
}

/// A condition's `registry` field defaults to `minecraft:item` when
/// omitted (`item` and `:item` name it too), as NeoForge's
/// `registered`/`tag_empty` and Fabric's registry conditions do.
/// `None` is a malformed
/// field (non-string or not an identifier); `Some(false)` is a valid
/// non-item registry, whose condition this load cannot answer.
fn is_item_registry(c: &Value) -> Option<bool> {
    match c.get("registry") {
        None => Some(true),
        // Compare the parsed parts instead of formatting the
        // canonical `namespace:path` string only to compare it
        // against `minecraft:item`: same answer (a namespace or
        // path holds no `:`), one allocation less per condition.
        Some(reg) => {
            let id = feature_id(reg.as_str()?)?;
            Some(id.namespace() == "minecraft" && id.path() == "item")
        }
    }
}

/// The segments of a diagnostic path or resource folder with
/// either separator, duplicate separators and `.` segments
/// dropped, and each `..` resolved against the segment before
/// it. A `..` that would climb past the start (or past a
/// Windows drive root, which has no parent) is kept verbatim:
/// it names somewhere outside the tree, and dropping it would
/// move the path into a folder it never named.
fn normalised_segments(path: &str) -> Vec<&str> {
    fn is_drive(segment: &str) -> bool {
        let bytes = segment.as_bytes();
        bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => match segments.last() {
                Some(&previous) if previous != ".." && !is_drive(previous) => {
                    segments.pop();
                }
                _ => segments.push(segment),
            },
            _ => segments.push(segment),
        }
    }
    segments
}

/// A diagnostic/cache path reduced to its resource form: the last
/// `data/...` suffix of a filesystem path with a resource shape
/// (`data/<namespace>/<kind>/<file...>`), or the path itself when it
/// already is (or contains) no such suffix. Taking the last
/// `/data/` unconditionally truncated a recipe whose own subpath
/// contains a `data` segment (`.../data/example/recipe/deep/data/
/// entry.json` became `data/entry.json`), so the folder filter in
/// `check_resource_errors` never saw it as a recipe; a root that
/// itself sits under a `data` directory still resolves to the
/// innermost well-shaped suffix. Separators are normalised
/// first: an `allows_path` context joined on Windows
/// (`C:\packs\data\example\recipe\flag.json`) contains no `/data/`
/// at all, so the diagnostic stayed under the filesystem path and
/// the folder filter, which splits on `/`, never escalated it.
/// Duplicate separators and `.` segments collapse the same way:
/// `data//example/./recipe/flag.json` (a root spelled with a
/// trailing slash, a `./` segment) is the one resource
/// `data/example/recipe/flag.json`, where keeping the empty or
/// `.` segment put a non-folder segment where the filter reads
/// the folder, and split one file's diagnostic identity in two.
/// A `..` segment resolves lexically against the segment before
/// it for the same reason: `data/example/recipe/../tags/item/
/// flag.json` is the tag file it names, not a recipe, so keeping
/// the `..` both escalated it under `recipe` and hid it from
/// `tags/item`. A `..` with nothing to climb out of (a leading
/// `../`, or one at a Windows drive root) is kept, so a path
/// outside the resource tree never invents a folder inside it.
/// A path already spelled canonically (single `/` separators, no
/// empty, `.` or `..` segment — the `data/...` form `allows_id`
/// builds) is borrowed as-is or by suffix instead of being split
/// and re-joined into a fresh allocation on every evaluation.
fn data_path(path: &str) -> std::borrow::Cow<'_, str> {
    // The innermost well-shaped `data/...` suffix, or the last
    // `/data/` suffix of any shape when none is well-shaped.
    fn resource_suffix(path: &str) -> Option<&str> {
        let mut search = path.len();
        while let Some(index) = path[..search].rfind("/data/") {
            let suffix = &path[index + 1..];
            let mut segments = suffix.split('/');
            let shaped = matches!(
                (segments.next(), segments.next(), segments.next(), segments.next()),
                (Some("data"), Some(namespace), Some(kind), Some(_))
                    if !namespace.is_empty() && !kind.is_empty() && !kind.ends_with(".json")
            );
            if shaped {
                return Some(suffix);
            }
            search = index + 1;
        }
        path.rfind("/data/").map(|index| &path[index + 1..])
    }
    let canonical = !path.is_empty()
        && !path.contains('\\')
        && path.split('/').enumerate().all(|(index, segment)| match segment {
            "" => index == 0,
            "." | ".." => false,
            _ => true,
        });
    if canonical {
        let trimmed = path.strip_prefix('/').unwrap_or(path);
        if trimmed.starts_with("data/") {
            return trimmed.into();
        }
        return match resource_suffix(trimmed) {
            Some(suffix) => suffix.into(),
            // A non-resource absolute path keeps its leading
            // separator, as the normalised form below does.
            None => path.into(),
        };
    }
    let normalised = normalised_segments(path).join("/");
    // A non-resource absolute path keeps its leading separator;
    // a resource path reduces to its `data/...` form either way.
    let normalised = if (path.starts_with('/') || path.starts_with('\\'))
        && !normalised.starts_with("data/")
    {
        format!("/{normalised}")
    } else {
        normalised
    };
    if normalised.starts_with("data/") {
        return normalised.into();
    }
    match resource_suffix(&normalised) {
        Some(suffix) => suffix.to_owned().into(),
        None => normalised.into(),
    }
}

fn feature_enabled(flags: Option<&[String]>, namespace: &str, path: &str) -> bool {
    flags.map_or_else(
        || namespace == "minecraft" && path == "vanilla",
        |flags| {
            // `for_features` is the only constructor that captures
            // flags, and it sorts and deduplicates them, so the
            // answer is a binary search instead of a linear scan
            // over every captured flag per condition flag. Compare
            // each flag against the virtual `namespace:path`
            // spelling byte by byte (no allocation, and string
            // order is byte order) rather than as a
            // `(namespace, path)` tuple: `:` sorts after `-` and
            // `.`, so tuple order and spelling order disagree for
            // prefix namespaces (`a-b:flag` sorts before
            // `a:flag`, where the tuple `("a", _)` sorts before
            // `("a-b", _)`), and a tuple comparator would search
            // the sorted spellings in the wrong order and miss
            // captured flags.
            flags
                .binary_search_by(|flag| {
                    flag.bytes().cmp(
                        namespace
                            .bytes()
                            .chain(std::iter::once(b':'))
                            .chain(path.bytes()),
                    )
                })
                .is_ok()
        },
    )
}

/// A feature flag id: horizon-core's `Identifier` validation (missing
/// or empty namespace defaults to `minecraft`, `..:x`/`a:` refused),
/// plus this lane's nonempty-path requirement (so the empty id, which
/// `try_parse` reads as `minecraft:`, is refused too).
fn feature_id(id: &str) -> Option<horizon_core::identifier::Identifier> {
    let id = horizon_core::identifier::Identifier::try_parse(id)?;
    (!id.path().is_empty()).then_some(id)
}

/// Evaluate built-in conditions with an empty registration lookup.
pub fn conditions_hold(v: &Value, loaded: &ModLoaded) -> bool {
    conditions_hold_with_lookup(v, loaded, &|_, _| None, &BTreeMap::new())
        .expect("empty condition lookup cannot fail")
}

/// The shared evaluator, including engine-provided registered conditions.
/// Unknown nodes propagate through combinators without becoming a passing `not`.
pub(crate) fn conditions_hold_with_lookup(
    v: &Value,
    loaded: &ModLoaded,
    lookup: &ConditionLookup,
    owned: &BTreeMap<String, String>,
) -> Result<bool, String> {
    evaluate(v, loaded, None, None, lookup, owned, &mut |_| {})
}

fn evaluate(
    v: &Value,
    loaded: &ModLoaded,
    features: Option<&[String]>,
    items: Option<&dyn ItemFacts>,
    lookup: &ConditionLookup,
    owned: &BTreeMap<String, String>,
    unknown: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    /// A condition node whose shape its codec would refuse (a non-array
    /// condition list, a missing `type`/`condition`, a combinator
    /// without its `values` array, a known kind missing its field):
    /// unknown, so the file is left out and the diagnostic names the
    /// malformed kind instead of silently loading or vanishing.
    fn malformed(unknown: &mut dyn FnMut(&str), name: &str) -> Option<bool> {
        unknown(&format!("<malformed:{name}>"));
        None
    }
    fn lookup_condition(
        name: &str,
        c: &Value,
        lookup: &ConditionLookup,
        owned: &BTreeMap<String, String>,
        unknown: &mut dyn FnMut(&str),
    ) -> Result<Option<bool>, String> {
        match lookup(name, c) {
            Some(answer) => Ok(Some(answer?)),
            None => {
                if let Some(owner) = name
                    .split_once(':')
                    .and_then(|(namespace, _)| owned.get(namespace))
                {
                    return Err(format!(
                        "unknown condition {name} in namespace registered by mod {owner}"
                    ));
                }
                unknown(name);
                Ok(None)
            }
        }
    }
    fn hold(
        c: &Value,
        loaded: &ModLoaded,
        features: Option<&[String]>,
        items: Option<&dyn ItemFacts>,
        lookup: &ConditionLookup,
        owned: &BTreeMap<String, String>,
        unknown: &mut dyn FnMut(&str),
    ) -> Result<Option<bool>, String> {
        // Read the dispatch name once: the item-shape check below
        // and the dispatch match after it both key on it, and each
        // `c["type"]` is a map lookup in the condition object.
        let type_name = c["type"].as_str();
        // The item conditions' shape is validated before anything
        // answers them: a missing/non-string/invalid `item`/`tag` is
        // malformed even in an item-less load, and a registered
        // handler must not resurrect it. A well-formed condition is
        // answered where the load knows its items; elsewhere (or
        // where the facts cannot tell) it falls through to the lookup
        // below and stays unknown.
        if let Some(
            kind @ ("neoforge:item_exists" | "neoforge:registered" | "neoforge:tag_empty"),
        ) = type_name
        {
            let field = match kind {
                "neoforge:item_exists" => "item",
                "neoforge:registered" => "value",
                _ => "tag",
            };
            let Some(id) = c[field].as_str().and_then(resource_id_cow) else {
                return Ok(malformed(unknown, kind));
            };
            // Current NeoForge `registered`/`tag_empty` carry an
            // optional `registry` (default `minecraft:item`): a
            // malformed one is malformed here, and a valid non-item
            // registry must not be answered from item facts — it
            // falls through to the lookup below and stays unknown,
            // as Fabric's non-item registry conditions do.
            let item_registry = if kind == "neoforge:item_exists" {
                true
            } else {
                match is_item_registry(c) {
                    Some(item_registry) => item_registry,
                    None => return Ok(malformed(unknown, kind)),
                }
            };
            if item_registry {
                let fact = items.and_then(|facts| {
                    if kind == "neoforge:tag_empty" {
                        facts.item_tag_empty(&id)
                    } else {
                        facts.item_exists(&id)
                    }
                });
                if let Some(answer) = fact {
                    return Ok(Some(answer));
                }
            }
        }
        Ok(match type_name {
            // An empty mod id is malformed, as an empty item/tag/
            // feature id is: it names no package, so it must not
            // hold through a captured empty id or vanish silently.
            Some("neoforge:mod_loaded") => match c["modid"].as_str() {
                Some(modid) if !modid.is_empty() => Some(loaded(modid)),
                _ => malformed(unknown, "neoforge:mod_loaded"),
            },
            // Current NeoForge renamed these `always`/`never`;
            // Horizon's `true`/`false` spellings keep answering.
            Some("neoforge:true" | "neoforge:always") => Some(true),
            Some("neoforge:false" | "neoforge:never") => Some(false),
            // An empty flag list holds vacuously, as
            // `fabric:features_enabled` and the other all-of
            // conditions here do; only a missing/non-array `flags`
            // or a non-identifier entry is malformed.
            Some("neoforge:feature_flags_enabled") => match c["flags"].as_array().and_then(|flags| {
                    flags.iter().try_fold(true, |all, flag| {
                        let flag = feature_id(flag.as_str()?)?;
                        Some(all & feature_enabled(features, flag.namespace(), flag.path()))
                    })
                }) {
                Some(answer) => Some(answer),
                None => malformed(unknown, "neoforge:feature_flags_enabled"),
            },
            Some("neoforge:not") => match c.get("value").filter(|value| value.is_object()) {
                Some(value) => {
                    hold(value, loaded, features, items, lookup, owned, unknown)?.map(|v| !v)
                }
                None => malformed(unknown, "neoforge:not"),
            },
            Some(kind @ ("neoforge:and" | "neoforge:or")) => {
                // Visit every child: an unknown node invalidates the whole file,
                // including after a sibling already determines its boolean result.
                let Some(values) = c["values"].as_array() else {
                    return Ok(malformed(unknown, kind));
                };
                let mut answer = kind == "neoforge:and";
                let mut known = true;
                for child in values {
                    match hold(child, loaded, features, items, lookup, owned, unknown)? {
                        Some(value) => {
                            if kind == "neoforge:and" {
                                answer &= value;
                            } else {
                                answer |= value;
                            }
                        }
                        None => known = false,
                    }
                }
                known.then_some(answer)
            }
            // The dispatch name is an identifier, as its codec reads
            // it: `flag` and `:flag` are `minecraft:flag`, so the
            // handler, the owned-namespace refusal and the unknown
            // diagnostic all see the canonical name, and a name no
            // identifier can hold (`""`, `Example:Flag`, `a:b:c`)
            // is malformed here instead of a handler question a
            // registered handler could resurrect.
            Some(name) => {
                return match resource_id_cow(name) {
                    Some(name) => lookup_condition(&name, c, lookup, owned, unknown),
                    None => Ok(malformed(unknown, "neoforge:condition")),
                }
            }
            None => malformed(unknown, "neoforge:condition"),
        })
    }
    fn hold_fabric(
        c: &Value,
        loaded: &ModLoaded,
        features: Option<&[String]>,
        items: Option<&dyn ItemFacts>,
        lookup: &ConditionLookup,
        owned: &BTreeMap<String, String>,
        unknown: &mut dyn FnMut(&str),
    ) -> Result<Option<bool>, String> {
        // Read the dispatch name once, as in `hold`.
        let condition_name = c["condition"].as_str();
        // Item registry/tag conditions, shape first as in `hold`: a
        // missing/non-array `values`, a non-string or invalid id in
        // it, or a malformed `registry` field is malformed in every
        // load, never a lookup question. A well-formed condition is
        // answered where the load knows its items; a valid non-item
        // registry, an item-less load, or facts that cannot tell
        // fall through to the lookup below and stay unknown.
        if let Some(
            kind @ ("fabric:registry_contains"
            | "fabric:item_tags_populated"
            | "fabric:tags_populated"),
        ) = condition_name
        {
            let Some(values) = c["values"].as_array() else {
                return Ok(malformed(unknown, kind));
            };
            let mut ids = Vec::with_capacity(values.len());
            for value in values {
                let Some(id) = value.as_str().and_then(resource_id_cow) else {
                    return Ok(malformed(unknown, kind));
                };
                ids.push(id);
            }
            let item_registry = if kind == "fabric:item_tags_populated" {
                true
            } else {
                match is_item_registry(c) {
                    Some(item_registry) => item_registry,
                    None => return Ok(malformed(unknown, kind)),
                }
            };
            if ids.is_empty() {
                // All-of over no values holds vacuously, item facts
                // or not and item registry or not (the registry
                // shape above is still validated first). Falling
                // through left an empty condition unknown in an
                // item-less load and dropped the file.
                return Ok(Some(true));
            }
            if item_registry {
                let fact = items.and_then(|facts| {
                    // Visit every value: one definitively absent item
                    // (or empty tag) makes the all-of condition false
                    // even when another value's fact is unknown
                    // (`None`). The `try_fold` this replaces discarded
                    // that known false, so the condition fell through
                    // as unknown — a spurious diagnostic, and a
                    // registered handler could resurrect it to true.
                    let mut holds = true;
                    let mut unknown = false;
                    for id in &ids {
                        let fact = if kind == "fabric:registry_contains" {
                            facts.item_exists(id)
                        } else {
                            facts.item_tag_empty(id).map(|empty| !empty)
                        };
                        match fact {
                            Some(false) => holds = false,
                            Some(true) => {}
                            None => unknown = true,
                        }
                    }
                    match (holds, unknown) {
                        (false, _) => Some(false),
                        (true, false) => Some(true),
                        (true, true) => None,
                    }
                });
                if let Some(answer) = fact {
                    return Ok(Some(answer));
                }
            }
        }
        Ok(match condition_name {
            Some("fabric:true") => Some(true),
            Some("fabric:false") => Some(false),
            Some("fabric:all_mods_loaded") => match c["values"].as_array().and_then(|values| {
                values.iter().try_fold(true, |all, value| {
                    Some(all & loaded(value.as_str().filter(|id| !id.is_empty())?))
                })
            }) {
                Some(answer) => Some(answer),
                None => malformed(unknown, "fabric:all_mods_loaded"),
            },
            Some(kind @ ("fabric:any_mod_loaded" | "fabric:any_mods_loaded")) => {
                match c["values"].as_array().and_then(|values| {
                    values.iter().try_fold(false, |any, value| {
                        Some(any | loaded(value.as_str().filter(|id| !id.is_empty())?))
                    })
                }) {
                    Some(answer) => Some(answer),
                    None => malformed(unknown, kind),
                }
            }
            Some("fabric:features_enabled") => match c["features"].as_array().and_then(|flags| {
                flags.iter().try_fold(true, |all, flag| {
                    let flag = feature_id(flag.as_str()?)?;
                    Some(all & feature_enabled(features, flag.namespace(), flag.path()))
                })
            }) {
                Some(answer) => Some(answer),
                None => malformed(unknown, "fabric:features_enabled"),
            },
            Some("fabric:not") => match c.get("value").filter(|value| value.is_object()) {
                Some(value) => {
                    hold_fabric(value, loaded, features, items, lookup, owned, unknown)?
                        .map(|v| !v)
                }
                None => malformed(unknown, "fabric:not"),
            },
            Some(kind @ ("fabric:and" | "fabric:or")) => {
                // Visit every child: an unknown node invalidates the whole file,
                // including after a sibling already determines its boolean result.
                let Some(values) = c["values"].as_array() else {
                    return Ok(malformed(unknown, kind));
                };
                let mut answer = kind == "fabric:and";
                let mut known = true;
                for child in values {
                    match hold_fabric(child, loaded, features, items, lookup, owned, unknown)? {
                        Some(value) => {
                            if kind == "fabric:and" {
                                answer &= value;
                            } else {
                                answer |= value;
                            }
                        }
                        None => known = false,
                    }
                }
                known.then_some(answer)
            }
            // Canonicalised/validated as the NeoForge dispatch name
            // above: `flag`/`:flag` reach a `minecraft:flag`
            // handler, a non-identifier name is malformed.
            Some(name) => {
                return match resource_id_cow(name) {
                    Some(name) => lookup_condition(&name, c, lookup, owned, unknown),
                    None => Ok(malformed(unknown, "fabric:condition")),
                }
            }
            None => malformed(unknown, "fabric:condition"),
        })
    }
    let mut allowed = true;
    // A present-but-non-array condition list is malformed, not absent:
    // it must not load the file the way a missing key does.
    match v.get("neoforge:conditions") {
        None => {}
        Some(Value::Array(conditions)) => {
            for condition in conditions {
                allowed &= hold(condition, loaded, features, items, lookup, owned, unknown)?
                    .unwrap_or(false);
            }
        }
        Some(_) => {
            malformed(unknown, "neoforge:conditions");
            allowed = false;
        }
    }
    match v.get("fabric:load_conditions") {
        None => {}
        Some(Value::Array(conditions)) => {
            for condition in conditions {
                allowed &=
                    hold_fabric(condition, loaded, features, items, lookup, owned, unknown)?
                        .unwrap_or(false);
            }
        }
        Some(_) => {
            malformed(unknown, "fabric:load_conditions");
            allowed = false;
        }
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn load_conditions_capture_package_ids_and_keep_their_generation() {
        let mut enabled = vec!["code_only".to_owned()];
        let old = LoadConditions::new(enabled.iter().map(String::as_str));
        enabled.clear();
        let next = LoadConditions::new(enabled.iter().map(String::as_str));
        let requires_code = json!({"neoforge:conditions":[{
            "type":"neoforge:mod_loaded", "modid":"code_only"
        }]});
        assert!(old.allows(&requires_code));
        assert!(!next.allows(&requires_code));
        assert!(old.mod_loaded("minecraft") && next.mod_loaded("minecraft"));
        assert!(!old.mod_loaded("resource_namespace"));
        assert!(old.allows(&json!({"values":[]})));
        assert!(!old.allows(&json!({"neoforge:conditions":[{"type":"future:condition"}]})));
    }

    #[test]
    fn load_condition_cache_identity_uses_membership_not_input_order() {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let key = |conditions: &LoadConditions| {
            let mut hasher = DefaultHasher::new();
            conditions.hash(&mut hasher);
            hasher.finish()
        };
        assert_eq!(
            key(&LoadConditions::new(["b", "a", "a"])),
            key(&LoadConditions::new(["a", "b"]))
        );
        assert_ne!(
            key(&LoadConditions::new(["a"])),
            key(&LoadConditions::vanilla())
        );
        assert_eq!(
            LoadConditions::new(["minecraft"]),
            LoadConditions::vanilla()
        );
    }

    /// A save with no enabled_features list runs vanilla's default set.
    #[test]
    fn an_empty_feature_list_is_vanilla() {
        let conditions = LoadConditions::for_features(["gem"], &[]);
        assert!(conditions.feature_flags().is_none());
        assert!(conditions.allows(&json!({"neoforge:conditions":[{
            "type":"neoforge:feature_flags_enabled", "flags":["minecraft:vanilla"]
        }]})));
    }

    /// Equivalent spellings/orderings of one flag set capture one
    /// identity: `vanilla`/`:vanilla` are the vanilla default, and a
    /// reordered, duplicated list answers and hashes as the same load.
    #[test]
    fn feature_flag_capture_canonicalises_spelling_order_and_duplicates() {
        for spelling in ["vanilla", ":vanilla", "minecraft:vanilla"] {
            let flags = vec![spelling.to_owned()];
            let conditions = LoadConditions::for_features(["gem"], &flags);
            assert!(conditions.feature_flags().is_none(), "{spelling}");
            assert!(conditions.allows(&json!({"neoforge:conditions":[{
                "type":"neoforge:feature_flags_enabled", "flags":["minecraft:vanilla"]
            }]})));
        }
        let a = LoadConditions::for_features(
            ["gem"],
            &[
                "minecraft:trade_rebalance".to_owned(),
                "vanilla".to_owned(),
                "minecraft:trade_rebalance".to_owned(),
            ],
        );
        let b = LoadConditions::for_features(
            ["gem"],
            &[
                ":vanilla".to_owned(),
                "trade_rebalance".to_owned(),
            ],
        );
        assert_eq!(a, b);
        assert_eq!(
            a.feature_flags().map(|flags| flags.to_vec()),
            Some(vec![
                "minecraft:trade_rebalance".to_owned(),
                "minecraft:vanilla".to_owned()
            ])
        );
        assert!(a.allows(&json!({"fabric:load_conditions":[{
            "condition":"fabric:features_enabled",
            "features":["minecraft:vanilla", "minecraft:trade_rebalance"]
        }]})));
    }

    /// Captured flags are answered by binary search over the
    /// sorted capture, so every captured flag must still answer
    /// enabled and every near miss disabled — including prefix
    /// namespaces whose `-`/`.` sort before the `:` separator
    /// (`a-b:flag` and `a.b:flag` sort before `a:flag` as
    /// spellings, the reverse of tuple order), a verbatim
    /// non-identifier capture sitting in the same sorted list,
    /// and a capture handed over in reverse order.
    #[test]
    fn feature_flag_lookup_answers_every_captured_flag_and_no_near_miss() {
        let mut flags: Vec<String> = (0..64).map(|i| format!("mod{i:03}:flag")).collect();
        flags.extend(
            [
                "a:flag",
                "a-b:flag",
                "a.b:flag",
                "a_b:flag",
                "aa:flag",
                "minecraft:vanilla",
                "z:flag",
            ]
            .map(str::to_owned),
        );
        let captured = flags.clone();
        flags.push("not a flag!".to_owned());
        flags.reverse();
        let conditions = LoadConditions::for_features(["gem"], &flags);
        let allows = |flag: &str| {
            conditions.allows(&json!({"neoforge:conditions":[{
                "type":"neoforge:feature_flags_enabled", "flags":[flag]
            }]}))
        };
        for flag in &captured {
            assert!(allows(flag), "{flag}");
        }
        for near_miss in [
            "a:other",
            "a-b:other",
            "a.b:fla",
            "aa:flag2",
            "b:flag",
            "mod064:flag",
            "minecraft:vanill",
            "z:other",
        ] {
            assert!(!allows(near_miss), "{near_miss}");
        }
        assert!(conditions.allows(&json!({"fabric:load_conditions":[{
            "condition":"fabric:features_enabled",
            "features":["a-b:flag", "a:flag", "mod063:flag"]
        }]})));
    }

    struct GemItems;
    impl ItemFacts for GemItems {
        fn item_exists(&self, id: &str) -> Option<bool> {
            Some(matches!(id, "gem:ruby" | "minecraft:stick"))
        }
        fn item_tag_empty(&self, tag: &str) -> Option<bool> {
            Some(tag != "c:ingots/copper")
        }
    }

    /// NeoForge's item conditions are answered where the load knows its items,
    /// and stay unknown, leaving the file out, where it doesn't.
    #[test]
    fn item_conditions_ask_the_loads_items() {
        let conditions = LoadConditions::new(["gem"]);
        let file = |c: Value| json!({"neoforge:conditions": [c]});
        let allows = |c: Value| {
            conditions.allows_id_with_items(&file(c), "recipe", "gem:x", Some(&GemItems))
        };
        assert!(allows(
            json!({"type": "neoforge:item_exists", "item": "gem:ruby"})
        ));
        assert!(allows(
            json!({"type": "neoforge:item_exists", "item": "stick"})
        ));
        // An empty namespace is vanilla's, as `Identifier.parse` reads
        // it; the old local copy asked the facts for `:stick` verbatim.
        assert!(allows(
            json!({"type": "neoforge:item_exists", "item": ":stick"})
        ));
        assert!(allows(
            json!({"type": "neoforge:tag_empty", "tag": ":ingots/copper"})
        ));
        assert!(!allows(
            json!({"type": "neoforge:item_exists", "item": "gem:topaz"})
        ));
        assert!(!allows(
            json!({"type": "neoforge:tag_empty", "tag": "c:ingots/copper"})
        ));
        assert!(allows(
            json!({"type": "neoforge:tag_empty", "tag": "c:ingots/tin"})
        ));
        assert!(allows(json!({"type": "neoforge:not",
            "value": {"type": "neoforge:tag_empty", "tag": "c:ingots/copper"}})));
        assert!(!allows(json!({"type": "neoforge:false"})));
        let without_items = file(json!({"type": "neoforge:item_exists", "item": "gem:ruby"}));
        assert!(!conditions.allows(&without_items));
    }

    /// Current NeoForge built-ins beside Horizon's older spellings:
    /// `always`/`never` answer without a diagnostic, `registered`
    /// and `tag_empty` read their optional `registry` (default
    /// item), and a non-item registry is unknown — never answered
    /// from item facts — while a malformed one fails closed named.
    #[test]
    fn current_neoforge_builtins_answer_beside_horizon_spellings() {
        let conditions = LoadConditions::new(["gem"]);
        let file = |c: Value| json!({"neoforge:conditions": [c]});
        assert!(conditions.allows(&file(json!({"type": "neoforge:always"}))));
        assert!(!conditions.allows(&file(json!({"type": "neoforge:never"}))));
        assert!(conditions.foreign_errors().is_empty());
        let allows = |c: Value| {
            conditions.allows_id_with_items(&file(c), "recipe", "gem:x", Some(&GemItems))
        };
        // `registered`: item registry by default or named, absent
        // value false, non-item registry unknown even though the
        // item facts know the id.
        assert!(allows(json!({"type": "neoforge:registered", "value": "gem:ruby"})));
        assert!(allows(json!({"type": "neoforge:registered",
            "registry": ":item", "value": ":stick"})));
        assert!(!allows(json!({"type": "neoforge:registered", "value": "gem:topaz"})));
        assert!(!allows(json!({"type": "neoforge:registered",
            "registry": "minecraft:block", "value": "gem:ruby"})));
        // `tag_empty` with a registry: item answers, block does not
        // borrow the item tag's answer.
        assert!(!allows(json!({"type": "neoforge:tag_empty",
            "registry": "minecraft:item", "tag": "c:ingots/copper"})));
        assert!(!allows(json!({"type": "neoforge:tag_empty",
            "registry": "minecraft:block", "tag": "c:ingots/tin"})));
        // Malformed shapes are named, not lookup questions.
        for (c, name) in [
            (json!({"type": "neoforge:registered"}), "<malformed:neoforge:registered>"),
            (json!({"type": "neoforge:registered", "value": "gem:ruby!"}),
             "<malformed:neoforge:registered>"),
            (json!({"type": "neoforge:registered",
                    "registry": "minecraft:item!", "value": "gem:ruby"}),
             "<malformed:neoforge:registered>"),
            (json!({"type": "neoforge:tag_empty",
                    "registry": 7, "tag": "c:ingots/copper"}),
             "<malformed:neoforge:tag_empty>"),
        ] {
            let conditions = LoadConditions::new(["gem"]);
            assert!(
                !conditions.allows_id_with_items(
                    &file(c.clone()), "recipe", "gem:x", Some(&GemItems)),
                "{c}"
            );
            assert_eq!(
                conditions.foreign_errors(),
                [format!(
                    "data/gem/recipe/x.json: unknown load conditions [{name}]; file left out"
                )],
                "{c}"
            );
        }
    }

    struct Present(&'static [&'static str]);
    impl ItemFacts for Present {
        fn item_exists(&self, id: &str) -> Option<bool> {
            Some(self.0.contains(&id))
        }
        fn item_tag_empty(&self, _: &str) -> Option<bool> {
            Some(true)
        }
    }

    /// A candidate with registered handlers caches its answers, and every load that
    /// reaches it shares them: an answer about items holds for the load that asked.
    #[test]
    fn item_answers_hold_for_the_items_that_gave_them() {
        let conditions = LoadConditions::new(["gem"]).with_lookup(BTreeMap::new(), |_, _| None);
        let file = json!({"neoforge:conditions": [
            {"type": "neoforge:item_exists", "item": "gem:ruby"}]});
        let with = Present(&["gem:ruby"]);
        let without = Present(&[]);
        assert!(conditions.allows_id_with_items(&file, "recipe", "gem:x", Some(&with)));
        assert!(!conditions.allows_id_with_items(&file, "recipe", "gem:x", Some(&without)));
    }

    fn loaded(id: &str) -> bool {
        matches!(id, "minecraft" | "create")
    }

    #[test]
    fn a_file_without_conditions_loads() {
        assert!(conditions_hold(
            &json!({"type": "minecraft:crafting"}),
            &loaded
        ));
    }

    #[test]
    fn mod_loaded_follows_the_answer_and_minecraft_always_holds() {
        assert!(conditions_hold(
            &json!({"neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "create"}]}),
            &loaded
        ));
        assert!(!conditions_hold(
            &json!({"neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "ic2"}]}),
            &loaded
        ));
        assert!(conditions_hold(
            &json!({"neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "minecraft"}]}),
            &loaded
        ));
    }

    #[test]
    fn not_and_or_combine_and_all_must_hold() {
        let not = json!({"type": "neoforge:not", "value": {"type": "neoforge:mod_loaded", "modid": "ic2"}});
        let mut c = serde_json::Map::new();
        c.insert("neoforge:conditions".to_owned(), json!([not]));
        assert!(conditions_hold(&Value::Object(c.clone()), &loaded));
        let both = json!([
            {"type": "neoforge:mod_loaded", "modid": "create"},
            {"type": "neoforge:or", "values": [
                {"type": "neoforge:mod_loaded", "modid": "ic2"},
                {"type": "neoforge:true"}
            ]}
        ]);
        c.insert("neoforge:conditions".to_owned(), both);
        assert!(conditions_hold(&Value::Object(c), &loaded));
        // One failing condition in the list fails the file.
        let failing = json!([
            {"type": "neoforge:true"},
            {"type": "neoforge:mod_loaded", "modid": "ic2"}
        ]);
        let mut f = serde_json::Map::new();
        f.insert("neoforge:conditions".to_owned(), failing);
        assert!(!conditions_hold(&Value::Object(f), &loaded));
    }

    #[test]
    fn an_unknown_kind_nested_in_the_tree_leaves_the_file_out() {
        // `not` of `not` of an unknown: the unknown is two levels down.
        let nested_not = json!({
            "neoforge:conditions": [
                {"type": "neoforge:not", "value":
                    {"type": "neoforge:not", "value":
                        {"type": "example:unknown"}}}
            ]
        });
        assert!(!conditions_hold(&nested_not, &loaded));
        // `or` with a `true` beside a `not` of an unknown: one child is
        // known-true, but the other's subtree holds an unknown.
        let nested_or = json!({
            "neoforge:conditions": [
                {"type": "neoforge:or", "values": [
                    {"type": "neoforge:true"},
                    {"type": "neoforge:not", "value":
                        {"type": "example:unknown"}}
                ]}
            ]
        });
        assert!(!conditions_hold(&nested_or, &loaded));
    }

    #[test]
    fn an_unknown_condition_does_not_load_the_file() {
        let mut c = serde_json::Map::new();
        c.insert(
            "neoforge:conditions".to_owned(),
            json!([{"type": "neoforge:future_thing"}]),
        );
        assert!(!conditions_hold(&Value::Object(c), &loaded));
    }

    #[test]
    fn fabric_mod_and_boolean_combinators_evaluate_all_conditions() {
        let file = |conditions: Value| json!({"fabric:load_conditions": conditions});
        assert!(conditions_hold(
            &file(json!([{"condition": "fabric:true"}])),
            &loaded
        ));
        assert!(!conditions_hold(
            &file(json!([{"condition": "fabric:false"}])),
            &loaded
        ));
        assert!(conditions_hold(
            &file(
                json!([{"condition": "fabric:all_mods_loaded", "values": ["minecraft", "create"]}])
            ),
            &loaded
        ));
        assert!(!conditions_hold(
            &file(json!([{"condition": "fabric:all_mods_loaded", "values": ["create", "ic2"]}])),
            &loaded
        ));
        assert!(conditions_hold(
            &file(json!([{"condition": "fabric:all_mods_loaded", "values": []}])),
            &loaded
        ));
        for kind in ["fabric:any_mod_loaded", "fabric:any_mods_loaded"] {
            assert!(conditions_hold(
                &file(json!([{"condition": kind, "values": ["ic2", "create"]}])),
                &loaded
            ));
            assert!(!conditions_hold(
                &file(json!([{"condition": kind, "values": ["ic2", "mekanism"]}])),
                &loaded
            ));
            assert!(!conditions_hold(
                &file(json!([{"condition": kind, "values": []}])),
                &loaded
            ));
        }
        assert!(conditions_hold(
            &file(json!([
                {"condition": "fabric:not", "value": {"condition": "fabric:all_mods_loaded", "values": ["ic2"]}},
                {"condition": "fabric:and", "values": [
                    {"condition": "fabric:or", "values": [
                        {"condition": "fabric:false"},
                        {"condition": "fabric:any_mod_loaded", "values": ["create"]}
                    ]},
                    {"condition": "fabric:true"}
                ]}
            ])),
            &loaded
        ));
        // Unknown nested under `fabric:not` or `fabric:or` fails closed.
        assert!(!conditions_hold(
            &file(json!([{"condition": "fabric:not", "value": {"condition": "example:unknown"}}])),
            &loaded
        ));
        assert!(!conditions_hold(
            &file(json!([{"condition": "fabric:or", "values": [
                {"condition": "fabric:true"},
                {"condition": "example:unknown"}
            ]}])),
            &loaded
        ));
    }

    #[test]
    fn fabric_features_and_item_conditions_use_load_facts() {
        let flags = vec![
            "minecraft:vanilla".to_owned(),
            "minecraft:trade_rebalance".to_owned(),
        ];
        let conditions = LoadConditions::for_features(["gem"], &flags);
        let file = |c: Value| json!({"fabric:load_conditions": [c]});
        assert!(conditions.allows(&file(json!({
            "condition": "fabric:features_enabled",
            "features": ["vanilla", "minecraft:trade_rebalance"]
        }))));
        assert!(!conditions.allows(&file(json!({
            "condition": "fabric:features_enabled",
            "features": ["minecraft:vanilla", "minecraft:redstone_experiments"]
        }))));
        let allows = |c: Value| {
            conditions.allows_id_with_items(&file(c), "recipe", "gem:x", Some(&GemItems))
        };
        assert!(allows(json!({
            "condition": "fabric:registry_contains",
            "values": ["gem:ruby", "stick"]
        })));
        assert!(allows(json!({
            "condition": "fabric:registry_contains",
            "registry": "minecraft:item",
            "values": ["gem:ruby"]
        })));
        assert!(!allows(json!({
            "condition": "fabric:registry_contains",
            "registry": "minecraft:item",
            "values": ["gem:ruby", "gem:topaz"]
        })));
        assert!(allows(json!({
            "condition": "fabric:tags_populated",
            "values": ["c:ingots/copper"]
        })));
        assert!(allows(json!({
            "condition": "fabric:tags_populated",
            "registry": "item",
            "values": ["c:ingots/copper"]
        })));
        // `:item` is the item registry and `:stick` the vanilla item,
        // the empty-namespace spellings `Identifier.parse` accepts.
        assert!(allows(json!({
            "condition": "fabric:registry_contains",
            "registry": ":item",
            "values": [":stick", "gem:ruby"]
        })));
        assert!(!allows(json!({
            "condition": "fabric:tags_populated",
            "values": ["c:ingots/copper", "c:ingots/tin"]
        })));
        assert!(allows(json!({
            "condition": "fabric:item_tags_populated",
            "values": ["c:ingots/copper"]
        })));
        assert!(!allows(json!({
            "condition": "fabric:item_tags_populated",
            "values": ["c:ingots/tin"]
        })));
        // Non-item registries and item-less loads stay unknown and fail closed.
        assert!(!allows(json!({
            "condition": "fabric:registry_contains",
            "registry": "minecraft:block",
            "values": ["minecraft:stone"]
        })));
        assert!(!allows(json!({
            "condition": "fabric:tags_populated",
            "registry": "minecraft:block",
            "values": ["c:ores"]
        })));
        assert!(!conditions.allows(&file(json!({
            "condition": "fabric:registry_contains",
            "values": ["gem:ruby"]
        }))));
        assert!(!conditions.allows(&file(json!({
            "condition": "fabric:item_tags_populated",
            "values": ["c:ingots/copper"]
        }))));
    }

    /// Empty Fabric item/tag conditions hold vacuously even where
    /// the load has no item facts (and for a non-item registry);
    /// a malformed registry field is still malformed.
    #[test]
    fn empty_fabric_item_conditions_hold_without_item_facts() {
        let file = |c: Value| json!({"fabric:load_conditions": [c]});
        for c in [
            json!({"condition": "fabric:registry_contains", "values": []}),
            json!({"condition": "fabric:registry_contains",
                   "registry": "minecraft:block", "values": []}),
            json!({"condition": "fabric:tags_populated", "values": []}),
            json!({"condition": "fabric:item_tags_populated", "values": []}),
        ] {
            assert!(conditions_hold(&file(c.clone()), &loaded), "{c}");
            assert!(LoadConditions::vanilla().allows(&file(c)));
        }
        assert!(!conditions_hold(
            &file(json!({"condition": "fabric:registry_contains",
                         "registry": "minecraft:item!", "values": []})),
            &loaded
        ));
    }

    /// A Fabric item/tag condition with one definitively absent
    /// item (or empty tag) is known-false even when another value's
    /// fact is unknown: it must not fall through as an unknown
    /// condition a registered handler can resurrect. With no known
    /// false, an unknown fact still leaves it unknown.
    #[test]
    fn fabric_item_condition_known_false_outweighs_unknown_fact() {
        struct Partial;
        impl ItemFacts for Partial {
            fn item_exists(&self, id: &str) -> Option<bool> {
                match id {
                    "minecraft:stick" => Some(true),
                    "gem:topaz" => Some(false),
                    _ => None,
                }
            }
            fn item_tag_empty(&self, tag: &str) -> Option<bool> {
                match tag {
                    "c:ingots/copper" => Some(false),
                    "c:ingots/tin" => Some(true),
                    _ => None,
                }
            }
        }
        let file = |c: Value| json!({"fabric:load_conditions": [c]});
        let known_false = [
            // Unknown first and known-absent first: order must not matter.
            json!({"condition": "fabric:registry_contains",
                   "values": ["gem:ruby", "gem:topaz"]}),
            json!({"condition": "fabric:registry_contains",
                   "values": ["gem:topaz", "gem:ruby"]}),
            json!({"condition": "fabric:tags_populated",
                   "values": ["c:unknown", "c:ingots/tin"]}),
            json!({"condition": "fabric:item_tags_populated",
                   "values": ["c:ingots/tin", "c:unknown"]}),
        ];
        for c in known_false {
            let conditions = LoadConditions::new(["gem"]).with_lookup(BTreeMap::new(), |name, _| {
                name.starts_with("fabric:").then_some(Ok(true))
            });
            assert!(
                !conditions.allows_id_with_items(
                    &file(c.clone()),
                    "recipe",
                    "gem:x",
                    Some(&Partial)
                ),
                "{c}"
            );
            assert!(conditions.foreign_errors().is_empty(), "{c}");
            assert_eq!(conditions.check_errors(), Ok(()), "{c}");
        }
        // No known false beside the unknown fact: still unknown.
        let conditions = LoadConditions::new(["gem"]);
        let unknown = json!({"condition": "fabric:registry_contains",
                             "values": ["gem:ruby", "minecraft:stick"]});
        assert!(!conditions.allows_id_with_items(
            &file(unknown),
            "recipe",
            "gem:x",
            Some(&Partial)
        ));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/gem/recipe/x.json: unknown load conditions \
              [fabric:registry_contains]; file left out"]
        );
    }

    /// The unknown-condition diagnostic comes from the answering
    /// pass: the load's item facts are asked once, not re-asked by
    /// a second evaluation collecting the names.
    #[test]
    fn unknown_diagnostic_comes_from_the_answering_pass() {
        struct Counting(std::cell::Cell<usize>);
        impl ItemFacts for Counting {
            fn item_exists(&self, _: &str) -> Option<bool> {
                self.0.set(self.0.get() + 1);
                Some(true)
            }
            fn item_tag_empty(&self, _: &str) -> Option<bool> {
                Some(true)
            }
        }
        let facts = Counting(std::cell::Cell::new(0));
        let conditions = LoadConditions::new(["gem"]);
        let file = json!({"neoforge:conditions": [
            {"type": "neoforge:item_exists", "item": "gem:ruby"},
            {"type": "example:thing"}
        ]});
        assert!(!conditions.allows_id_with_items(&file, "recipe", "gem:x", Some(&facts)));
        assert_eq!(facts.0.get(), 1);
        assert_eq!(
            conditions.foreign_errors(),
            ["data/gem/recipe/x.json: unknown load conditions [example:thing]; file left out"]
        );
    }

    #[test]
    fn neoforge_and_fabric_conditions_must_both_hold_and_cache_independently() {
        let conditions = LoadConditions::new(["create"]).with_lookup(BTreeMap::new(), |_, _| None);
        let both_ok = json!({
            "neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "create"}],
            "fabric:load_conditions": [{"condition": "fabric:all_mods_loaded", "values": ["create"]}]
        });
        let fabric_fails = json!({
            "neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "create"}],
            "fabric:load_conditions": [{"condition": "fabric:all_mods_loaded", "values": ["ic2"]}]
        });
        let neoforge_fails = json!({
            "neoforge:conditions": [{"type": "neoforge:mod_loaded", "modid": "ic2"}],
            "fabric:load_conditions": [{"condition": "fabric:all_mods_loaded", "values": ["create"]}]
        });
        assert!(conditions.allows_file(&both_ok, "data/example/recipe/x.json"));
        assert!(!conditions.allows_file(&fabric_fails, "data/example/recipe/x.json"));
        assert!(!conditions.allows_file(&neoforge_fails, "data/example/recipe/x.json"));
        // Unknown Fabric condition is recorded in foreign_errors.
        let unknown_fabric = json!({
            "fabric:load_conditions": [{"condition": "othermod:fabric_only"}]
        });
        assert!(!conditions.allows_file(&unknown_fabric, "data/example/recipe/unknown.json"));
        assert_eq!(
            conditions.foreign_errors(),
            [
                "data/example/recipe/unknown.json: unknown load conditions [othermod:fabric_only]; file left out"
            ]
        );
    }

    /// Malformed condition shapes fail closed with a diagnostic naming
    /// the malformed kind, instead of loading (a non-array list, an
    /// `and` without `values`) or vanishing silently (a missing
    /// `type`/`condition` or a known kind missing its field).
    #[test]
    fn malformed_conditions_fail_closed_and_are_named() {
        let cases: &[(Value, &str)] = &[
            (
                json!({"neoforge:conditions": {"type": "neoforge:true"}}),
                "<malformed:neoforge:conditions>",
            ),
            (
                json!({"fabric:load_conditions": "fabric:true"}),
                "<malformed:fabric:load_conditions>",
            ),
            (
                json!({"neoforge:conditions": [{"type": "neoforge:and"}]}),
                "<malformed:neoforge:and>",
            ),
            (
                json!({"neoforge:conditions": [{"type": "neoforge:not", "value": true}]}),
                "<malformed:neoforge:not>",
            ),
            (
                json!({"neoforge:conditions": [{"type": "neoforge:mod_loaded"}]}),
                "<malformed:neoforge:mod_loaded>",
            ),
            (
                json!({"neoforge:conditions": [{"modid": "create"}]}),
                "<malformed:neoforge:condition>",
            ),
            (
                json!({"fabric:load_conditions": [{"condition": "fabric:or"}]}),
                "<malformed:fabric:or>",
            ),
            (
                json!({"fabric:load_conditions": [{"condition": "fabric:all_mods_loaded"}]}),
                "<malformed:fabric:all_mods_loaded>",
            ),
            (
                json!({"fabric:load_conditions": [{"values": []}]}),
                "<malformed:fabric:condition>",
            ),
            // A malformed node nested under `not`/`or` still invalidates.
            (
                json!({"neoforge:conditions": [{"type": "neoforge:not",
                    "value": {"type": "neoforge:and"}}]}),
                "<malformed:neoforge:and>",
            ),
            // The item/tag/registry conditions' own fields: missing,
            // non-string or charset-invalid ids are malformed even
            // without item facts, not unknown kinds for the lookup.
            (
                json!({"neoforge:conditions": [{"type": "neoforge:item_exists"}]}),
                "<malformed:neoforge:item_exists>",
            ),
            (
                json!({"neoforge:conditions": [
                    {"type": "neoforge:item_exists", "item": "gem:ruby!"}]}),
                "<malformed:neoforge:item_exists>",
            ),
            (
                json!({"neoforge:conditions": [
                    {"type": "neoforge:tag_empty", "tag": 7}]}),
                "<malformed:neoforge:tag_empty>",
            ),
            (
                json!({"fabric:load_conditions": [
                    {"condition": "fabric:registry_contains"}]}),
                "<malformed:fabric:registry_contains>",
            ),
            (
                json!({"fabric:load_conditions": [{
                    "condition": "fabric:registry_contains",
                    "registry": "minecraft:item!",
                    "values": ["minecraft:stick"]
                }]}),
                "<malformed:fabric:registry_contains>",
            ),
            (
                json!({"fabric:load_conditions": [{
                    "condition": "fabric:item_tags_populated",
                    "values": ["c:ingots/copper", "..:x"]
                }]}),
                "<malformed:fabric:item_tags_populated>",
            ),
            (
                json!({"fabric:load_conditions": [{
                    "condition": "fabric:tags_populated",
                    "registry": 7,
                    "values": ["c:ingots/copper"]
                }]}),
                "<malformed:fabric:tags_populated>",
            ),
        ];
        for (i, (file, name)) in cases.iter().enumerate() {
            let conditions = LoadConditions::new(["create"]);
            let path = format!("data/example/recipe/malformed_{i}.json");
            assert!(!conditions.allows_file(file, &path), "{file}");
            assert!(!conditions_hold(file, &loaded), "{file}");
            assert_eq!(
                conditions.foreign_errors(),
                [format!(
                    "{path}: unknown load conditions [{name}]; file left out"
                )],
                "{file}"
            );
        }
        // A registered handler answering every name still cannot
        // resurrect a malformed built-in item condition.
        let conditions = LoadConditions::new(["create"])
            .with_lookup(BTreeMap::new(), |_, _| Some(Ok(true)));
        let file = json!({"neoforge:conditions": [{"type": "neoforge:item_exists"}]});
        assert!(!conditions.allows_file(&file, "data/example/recipe/handler.json"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/recipe/handler.json: unknown load conditions \
              [<malformed:neoforge:item_exists>]; file left out"]
        );
        // Valid empty combinators keep Horizon's answers.
        assert!(conditions_hold(
            &json!({"neoforge:conditions": [{"type": "neoforge:and", "values": []}]}),
            &loaded
        ));
        assert!(!conditions_hold(
            &json!({"neoforge:conditions": [{"type": "neoforge:or", "values": []}]}),
            &loaded
        ));
    }

    /// An empty mod id names no package: it is not captured as a
    /// loaded mod, and an empty `modid`/`values` entry is malformed
    /// (named, file left out) instead of holding through the
    /// captured empty id or vanishing without a diagnostic.
    #[test]
    fn empty_mod_ids_are_malformed_not_loaded_packages() {
        let conditions = LoadConditions::new(["", "create"]);
        assert!(!conditions.mod_loaded(""));
        assert!(conditions.mod_loaded("create"));
        let cases: &[(Value, &str)] = &[
            (
                json!({"neoforge:conditions": [
                    {"type": "neoforge:mod_loaded", "modid": ""}]}),
                "<malformed:neoforge:mod_loaded>",
            ),
            (
                json!({"fabric:load_conditions": [
                    {"condition": "fabric:all_mods_loaded", "values": ["create", ""]}]}),
                "<malformed:fabric:all_mods_loaded>",
            ),
            (
                json!({"fabric:load_conditions": [
                    {"condition": "fabric:any_mod_loaded", "values": ["create", ""]}]}),
                "<malformed:fabric:any_mod_loaded>",
            ),
        ];
        for (i, (file, name)) in cases.iter().enumerate() {
            let conditions = LoadConditions::new(["", "create"]);
            let path = format!("data/example/recipe/empty_mod_{i}.json");
            assert!(!conditions.allows_file(file, &path), "{file}");
            assert_eq!(
                conditions.foreign_errors(),
                [format!(
                    "{path}: unknown load conditions [{name}]; file left out"
                )],
                "{file}"
            );
        }
        // Real ids beside the empty capture still answer normally.
        assert!(conditions.allows(&json!({"neoforge:conditions": [
            {"type": "neoforge:mod_loaded", "modid": "create"}]})));
        assert!(conditions.allows(&json!({"fabric:load_conditions": [
            {"condition": "fabric:all_mods_loaded", "values": ["create"]}]})));
    }


    /// A condition's own `type`/`condition` name is an identifier:
    /// a bare or empty-namespace spelling reaches the handler (and
    /// the owned-namespace refusal) under its canonical
    /// `minecraft:` name, an unknown bare name is diagnosed
    /// canonically, and a name no identifier can hold is malformed
    /// even where a handler answers every name it is asked.
    #[test]
    fn condition_names_canonicalise_before_the_handler_lookup() {
        fn handler(name: &str, _: &Value) -> Option<Result<bool, String>> {
            (name == "minecraft:flag").then_some(Ok(true))
        }
        for file in [
            json!({"neoforge:conditions": [{"type": "flag"}]}),
            json!({"neoforge:conditions": [{"type": ":flag"}]}),
            json!({"fabric:load_conditions": [{"condition": "flag"}]}),
            json!({"fabric:load_conditions": [{"condition": ":flag"}]}),
        ] {
            let conditions = LoadConditions::new(["create"]).with_lookup(BTreeMap::new(), handler);
            assert!(conditions.allows_file(&file, "data/example/recipe/flag.json"), "{file}");
            assert!(conditions.foreign_errors().is_empty(), "{file}");
        }
        // Unknown bare name: diagnosed under the canonical name.
        let conditions = LoadConditions::new(["create"]);
        let file = json!({"neoforge:conditions": [{"type": "unsupported"}]});
        assert!(!conditions.allows_file(&file, "data/example/recipe/u.json"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/recipe/u.json: unknown load conditions \
              [minecraft:unsupported]; file left out"]
        );
        // The owned-namespace refusal sees the canonical namespace.
        let conditions = LoadConditions::new(["create"]).with_lookup(
            BTreeMap::from([("minecraft".into(), "testmod".into())]),
            |_, _| None,
        );
        assert!(!conditions.allows_file(
            &json!({"neoforge:conditions": [{"type": "flag"}]}),
            "data/example/recipe/owned.json"
        ));
        let error = conditions.check_errors().unwrap_err();
        assert!(error.contains("minecraft:flag") && error.contains("mod testmod"), "{error}");
        // Non-identifier names are malformed, never handler questions.
        for (file, name) in [
            (json!({"neoforge:conditions": [{"type": ""}]}), "<malformed:neoforge:condition>"),
            (json!({"neoforge:conditions": [{"type": "Example:Flag"}]}),
             "<malformed:neoforge:condition>"),
            (json!({"neoforge:conditions": [{"type": "a:b:c"}]}),
             "<malformed:neoforge:condition>"),
            (json!({"fabric:load_conditions": [{"condition": "gem:flag!"}]}),
             "<malformed:fabric:condition>"),
        ] {
            let conditions = LoadConditions::new(["create"])
                .with_lookup(BTreeMap::new(), |_, _| Some(Ok(true)));
            assert!(
                !conditions.allows_file(&file, "data/example/recipe/bad.json"),
                "{file}"
            );
            assert_eq!(
                conditions.foreign_errors(),
                [format!(
                    "data/example/recipe/bad.json: unknown load conditions [{name}]; file left out"
                )],
                "{file}"
            );
        }
    }

    /// Two candidates cloned from one base and given different
    /// handlers answer through their own handler, never through the
    /// sibling candidate's cached answer or errors.
    #[test]
    fn lookup_candidates_from_one_base_do_not_share_answers() {
        let base = LoadConditions::new(["create"]);
        let yes = base
            .clone()
            .with_lookup(BTreeMap::new(), |name, _| {
                (name == "testmod:flag").then_some(Ok(true))
            });
        let no = base.with_lookup(BTreeMap::new(), |name, _| {
            (name == "testmod:flag").then_some(Ok(false))
        });
        let file = json!({"neoforge:conditions": [{"type": "testmod:flag"}]});
        assert!(yes.allows_file(&file, "data/example/recipe/flag.json"));
        assert!(!no.allows_file(&file, "data/example/recipe/flag.json"));
        // Clones of one candidate still share its cache and diagnostics.
        let unknown = json!({"neoforge:conditions": [{"type": "othermod:thing"}]});
        assert!(!yes.clone().allows_file(&unknown, "data/example/recipe/u.json"));
        assert_eq!(yes.foreign_errors().len(), 1);
        assert!(no.foreign_errors().is_empty());
    }

    /// An empty NeoForge flag list holds vacuously, like
    /// `fabric:features_enabled` with no features; it is not a
    /// malformed shape that drops the file.
    #[test]
    fn empty_feature_flag_list_holds_vacuously() {
        let conditions = LoadConditions::vanilla();
        assert!(conditions.allows(&json!({"neoforge:conditions": [{
            "type": "neoforge:feature_flags_enabled", "flags": []
        }]})));
        assert!(conditions.allows(&json!({"fabric:load_conditions": [{
            "condition": "fabric:features_enabled", "features": []
        }]})));
        assert!(conditions.foreign_errors().is_empty());
    }

    /// `feature_id` is horizon-core's `Identifier` plus a nonempty
    /// path: the spellings Horizon's local validator refused stay
    /// refused, and a missing/empty namespace is vanilla's.
    #[test]
    fn feature_flag_ids_use_identifier_validation() {
        let conditions = LoadConditions::vanilla();
        let allows = |flag: &str| {
            conditions.allows(&json!({"neoforge:conditions": [{
                "type": "neoforge:feature_flags_enabled", "flags": [flag]
            }]}))
        };
        assert!(allows("minecraft:vanilla"));
        assert!(allows("vanilla"));
        assert!(allows(":vanilla"));
        for bad in ["", "minecraft:", "a:", "..:vanilla", "Minecraft:vanilla", "a:b:c"] {
            assert!(!allows(bad), "{bad}");
        }
    }
}

#[cfg(test)]
#[path = "condition_registry_tests.rs"]
mod registry_tests;

#[cfg(test)]
#[path = "condition_log_tests.rs"]
mod log_tests;

#[cfg(test)]
mod recipe_error_tests {
    use super::*;
    #[test]
    fn recipe_load_escalates_unknown_conditions_only_for_its_resource_folder() {
        let conditions = LoadConditions::new([])
            .with_diagnostics()
            .with_lookup(BTreeMap::new(), |_, _| None);
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        assert!(!conditions.allows_file(&file, "data/example/tags/item/flag.json"));
        assert_eq!(conditions.check_errors(), Ok(()));
        assert_eq!(conditions.check_resource_errors("recipe"), Ok(()));
        assert!(!conditions.allows_file(&file, "data/example/recipe/deep/data/entry.json"));
        let error = conditions.check_resource_errors("recipe").unwrap_err();
        assert!(
            error.contains("data/example/recipe/deep/data/entry.json")
                && error.contains("absent:condition")
        );
        assert!(!error.contains("tags/item/flag.json"));
    }

    #[test]
    fn empty_namespace_ids_report_under_minecraft_not_an_empty_segment() {
        // `entry`, `:entry` and `minecraft:entry` are one resource:
        // the unknown condition is reported once, under the canonical
        // path the folder filter reads, not again under
        // `data//recipe/entry.json`.
        let conditions = LoadConditions::new([]).with_diagnostics();
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        assert!(!conditions.allows_id(&file, "recipe", ":entry"));
        assert!(!conditions.allows_id(&file, "recipe", "entry"));
        assert!(!conditions.allows_parts(&file, "recipe", "", "entry"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/minecraft/recipe/entry.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
        assert!(conditions.check_resource_errors("recipe").is_err());
        // An empty namespace whose path no identifier can hold is
        // still vanilla's: keeping the written empty namespace
        // built `data//recipe/entry!.json`, whose normalisation
        // shifted `recipe` into the namespace slot, so the unknown
        // condition reported under a `recipe` namespace and the
        // recipe folder filter never escalated it.
        for (id, path) in [
            (":entry!", "data/minecraft/recipe/entry!.json"),
            (":", "data/minecraft/recipe/.json"),
        ] {
            let conditions = LoadConditions::new([]).with_diagnostics();
            assert!(!conditions.allows_id(&file, "recipe", id), "{id}");
            assert_eq!(
                conditions.foreign_errors(),
                [format!(
                    "{path}: unknown load conditions [absent:condition]; file left out"
                )],
                "{id}"
            );
            assert!(conditions.check_resource_errors("recipe").is_err(), "{id}");
            assert_eq!(
                conditions.check_resource_errors("loot_table"),
                Ok(()),
                "{id}"
            );
        }
    }

    #[test]
    fn absolute_paths_report_under_their_resource_path_without_a_lookup() {
        // No registered handlers: the diagnostic still lands under
        // `data/...`, so the folder filter finds it instead of
        // matching the filesystem prefix's segments.
        let conditions = LoadConditions::new([]).with_diagnostics();
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        assert!(!conditions.allows_file(&file, "/srv/packs/data/example/recipe/flag.json"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/recipe/flag.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
        assert!(conditions.check_resource_errors("recipe").is_err());
        assert_eq!(conditions.check_resource_errors("loot_table"), Ok(()));
    }

    #[test]
    fn absolute_paths_keep_the_resource_path_when_a_subpath_contains_data() {
        // The recipe's own subpath has a `data` segment: reducing to
        // the last `/data/` left `data/entry.json`, whose folder is
        // not `recipe`, so the unknown condition never escalated.
        let conditions = LoadConditions::new([]).with_diagnostics();
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        assert!(!conditions.allows_file(
            &file,
            "/srv/packs/data/example/recipe/deep/data/entry.json"
        ));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/recipe/deep/data/entry.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
        assert!(conditions.check_resource_errors("recipe").is_err());
        // A root under a `data` directory still resolves innermost.
        let conditions = LoadConditions::new([]).with_diagnostics();
        assert!(!conditions.allows_file(&file, "/srv/data/packs/data/example/recipe/flag.json"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/recipe/flag.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
    }

    #[test]
    fn windows_paths_report_under_their_resource_path() {
        // A context joined on Windows (`allows_path`) carries
        // backslash separators and no `/data/` segment: the
        // diagnostic must still land under `data/...`, or the
        // folder filter never escalates the unknown condition.
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        for path in [
            r"C:\packs\data\example\recipe\flag.json",
            r"C:\packs/data\example/recipe\flag.json",
        ] {
            let conditions = LoadConditions::new([]).with_diagnostics();
            assert!(!conditions.allows_file(&file, path), "{path}");
            assert_eq!(
                conditions.foreign_errors(),
                ["data/example/recipe/flag.json: unknown load conditions \
                  [absent:condition]; file left out"],
                "{path}"
            );
            assert!(conditions.check_resource_errors("recipe").is_err(), "{path}");
            assert_eq!(conditions.check_resource_errors("loot_table"), Ok(()));
        }
    }

    #[test]
    fn multi_segment_resource_folders_escalate_unknown_conditions() {
        // `allows_id` builds `data/<namespace>/<kind>/<path>.json`
        // with the kind verbatim, so a `tags/item` load's files sit
        // two segments deep; comparing only the segment after the
        // namespace meant that folder could never escalate its
        // unknown conditions.
        let conditions = LoadConditions::new([]).with_diagnostics();
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        assert!(!conditions.allows_id(&file, "tags/item", "example:flag"));
        assert_eq!(
            conditions.foreign_errors(),
            ["data/example/tags/item/flag.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
        assert!(conditions.check_resource_errors("tags/item").is_err());
        assert!(conditions.check_resource_errors("tags").is_err());
        assert_eq!(conditions.check_resource_errors("tags/block"), Ok(()));
        assert_eq!(conditions.check_resource_errors("item"), Ok(()));
        // The file itself is not a folder containing it.
        assert_eq!(
            conditions.check_resource_errors("tags/item/flag.json"),
            Ok(())
        );
    }

    #[test]
    fn duplicate_separators_and_dot_segments_report_under_the_canonical_path() {
        // A root spelled with a trailing slash or a `./` segment
        // joins into a context with empty or `.` segments:
        // `data//example/./recipe/flag.json` is the one resource
        // `data/example/recipe/flag.json`. Keeping those segments
        // put a non-folder segment where the folder filter reads
        // the folder, so the unknown condition never escalated,
        // and the same file under its canonical spelling got a
        // second diagnostic identity.
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        for path in [
            "/srv/packs//data/example/recipe//flag.json",
            "/srv/packs/data/./example/recipe/flag.json",
            "data//example/./recipe/flag.json",
            r"C:\packs\\data\example\.\recipe\flag.json",
        ] {
            let conditions = LoadConditions::new([]).with_diagnostics();
            assert!(!conditions.allows_file(&file, path), "{path}");
            // The canonical spelling of the same file is the same
            // diagnostic, not a second one.
            assert!(
                !conditions.allows_file(&file, "data/example/recipe/flag.json"),
                "{path}"
            );
            assert_eq!(
                conditions.foreign_errors(),
                ["data/example/recipe/flag.json: unknown load conditions \
                  [absent:condition]; file left out"],
                "{path}"
            );
            assert!(conditions.check_resource_errors("recipe").is_err(), "{path}");
            assert!(
                conditions.check_resource_errors("recipe/").is_err(),
                "{path}"
            );
            assert!(
                conditions.check_resource_errors("./recipe").is_err(),
                "{path}"
            );
            assert_eq!(conditions.check_resource_errors("loot_table"), Ok(()));
        }
        // A multi-segment folder's own spelling is normalised
        // too; a folder with no segment left matches nothing.
        let conditions = LoadConditions::new([]).with_diagnostics();
        assert!(!conditions.allows_id(&file, "tags/item", "example:flag"));
        for folder in ["tags/item/", "./tags//item", r"tags\item"] {
            assert!(
                conditions.check_resource_errors(folder).is_err(),
                "{folder}"
            );
        }
        for folder in ["", "/", "."] {
            assert_eq!(conditions.check_resource_errors(folder), Ok(()), "{folder}");
        }
    }

    #[test]
    fn parent_segments_resolve_before_the_folder_filter_reads_the_path() {
        // `..` was the one segment spelling left uncollapsed:
        // `data/example/recipe/../tags/item/flag.json` names the
        // tag file, but keeping the `..` reported it under that
        // spelling, escalated it as a recipe error, and hid it
        // from the `tags/item` load that owns it.
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        for path in [
            "/srv/packs/data/example/recipe/../tags/item/flag.json",
            "data/example/recipe/../tags/item/flag.json",
            r"C:\packs\data\example\recipe\..\tags\item\flag.json",
        ] {
            let conditions = LoadConditions::new([]).with_diagnostics();
            assert!(!conditions.allows_file(&file, path), "{path}");
            // The canonical spelling of the same file is the same
            // diagnostic, not a second one.
            assert!(
                !conditions.allows_file(&file, "data/example/tags/item/flag.json"),
                "{path}"
            );
            assert_eq!(
                conditions.foreign_errors(),
                ["data/example/tags/item/flag.json: unknown load conditions \
                  [absent:condition]; file left out"],
                "{path}"
            );
            assert!(conditions.check_resource_errors("tags/item").is_err(), "{path}");
            // The folder spelling resolves the same way.
            assert!(
                conditions
                    .check_resource_errors("recipe/../tags/item")
                    .is_err(),
                "{path}"
            );
            assert_eq!(conditions.check_resource_errors("recipe"), Ok(()), "{path}");
            assert_eq!(
                conditions.check_resource_errors("../tags/item"),
                Ok(()),
                "{path}"
            );
        }
        // A `..` chain that climbs out of the resource tree
        // invents no folder inside it, and one with nothing to
        // climb out of is kept rather than dropped into the tree.
        let conditions = LoadConditions::new([]).with_diagnostics();
        assert!(!conditions.allows_file(
            &file,
            "/srv/packs/data/example/recipe/../../../flag.json"
        ));
        assert_eq!(
            conditions.foreign_errors(),
            ["/srv/packs/flag.json: unknown load conditions \
              [absent:condition]; file left out"]
        );
        assert_eq!(conditions.check_resource_errors("recipe"), Ok(()));
        assert_eq!(
            data_path("../data/example/recipe/flag.json"),
            "data/example/recipe/flag.json"
        );
        assert_eq!(data_path(r"C:\..\flag.json"), "C:/../flag.json");
    }

    #[test]
    fn non_data_paths_do_not_escalate_as_a_resource_folder() {
        // The folder filter reads the segments after
        // `data/<namespace>/`, but never checked that prefix: an
        // unknown condition in `assets/example/recipe/flag.json`
        // (or any path whose third segment is spelled like the
        // folder) escalated as a recipe error. The diagnostic is
        // still recorded; only the folder escalation is refused.
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        for path in [
            "assets/example/recipe/flag.json",
            "/example/recipe/flag.json",
            "packs/example/tags/item/flag.json",
        ] {
            let conditions = LoadConditions::new([]).with_diagnostics();
            assert!(!conditions.allows_file(&file, path), "{path}");
            assert_eq!(conditions.foreign_errors().len(), 1, "{path}");
            assert_eq!(conditions.check_resource_errors("recipe"), Ok(()), "{path}");
            assert_eq!(conditions.check_resource_errors("tags/item"), Ok(()), "{path}");
        }
        // The same folder under its `data/<namespace>/` prefix
        // still escalates.
        let conditions = LoadConditions::new([]).with_diagnostics();
        assert!(!conditions.allows_file(&file, "data/example/recipe/flag.json"));
        assert!(conditions.check_resource_errors("recipe").is_err());
    }

    #[test]
    fn canonical_data_paths_are_borrowed_not_rejoined() {
        use std::borrow::Cow::{Borrowed, Owned};
        // The form `allows_id` builds, an absolute resource path
        // (including a subpath `data` segment), an unshaped
        // `/data/` suffix, and non-resource paths all borrow.
        for (path, expected) in [
            (
                "data/example/recipe/flag.json",
                "data/example/recipe/flag.json",
            ),
            (
                "/srv/packs/data/example/recipe/flag.json",
                "data/example/recipe/flag.json",
            ),
            (
                "/srv/packs/data/example/recipe/deep/data/entry.json",
                "data/example/recipe/deep/data/entry.json",
            ),
            ("packs/data/flag.json", "data/flag.json"),
            ("/srv/packs/flag.json", "/srv/packs/flag.json"),
            ("packs/flag.json", "packs/flag.json"),
        ] {
            assert!(
                matches!(data_path(path), Borrowed(actual) if actual == expected),
                "{path}"
            );
        }
        // Non-canonical spellings still normalise to the same
        // values as before, as owned strings.
        for (path, expected) in [
            (
                r"C:\packs\data\example\recipe\flag.json",
                "data/example/recipe/flag.json",
            ),
            (
                "data/example/recipe/../tags/item/flag.json",
                "data/example/tags/item/flag.json",
            ),
            (
                "data//example/./recipe/flag.json",
                "data/example/recipe/flag.json",
            ),
            (
                "../data/example/recipe/flag.json",
                "data/example/recipe/flag.json",
            ),
        ] {
            assert!(
                matches!(data_path(path), Owned(ref actual) if actual == expected),
                "{path}"
            );
        }
    }

    /// The allocation-free registry check answers exactly as the
    /// formatted canonical-id comparison it replaces: omitted and
    /// every vanilla spelling of `item` are the item registry, a
    /// same-path registry under another namespace is not, and a
    /// malformed field stays malformed.
    #[test]
    fn item_registry_check_matches_canonical_id_spellings() {
        assert_eq!(is_item_registry(&json!({})), Some(true));
        for spelling in ["item", ":item", "minecraft:item"] {
            assert_eq!(
                is_item_registry(&json!({"registry": spelling})),
                Some(true),
                "{spelling}"
            );
        }
        for spelling in ["minecraft:block", "gem:item", "block"] {
            assert_eq!(
                is_item_registry(&json!({"registry": spelling})),
                Some(false),
                "{spelling}"
            );
        }
        for malformed in [
            json!({"registry": "minecraft:item!"}),
            json!({"registry": 7}),
            json!({"registry": ""}),
            json!({"registry": "minecraft:"}),
        ] {
            assert_eq!(is_item_registry(&malformed), None, "{malformed}");
        }
    }

    /// A canonical id is borrowed as written; only a bare or
    /// empty-namespace spelling allocates its `minecraft:` form,
    /// and a non-identifier stays malformed (`None`) either way.
    #[test]
    fn canonical_resource_ids_are_borrowed_not_reformatted() {
        use std::borrow::Cow::{Borrowed, Owned};
        for spelling in ["gem:ruby", "minecraft:stick", "c:ingots/copper"] {
            assert!(
                matches!(resource_id_cow(spelling), Some(Borrowed(actual)) if actual == spelling),
                "{spelling}"
            );
        }
        for spelling in ["stick", ":stick"] {
            assert!(
                matches!(
                    resource_id_cow(spelling),
                    Some(Owned(ref actual)) if actual == "minecraft:stick"
                ),
                "{spelling}"
            );
            assert_eq!(resource_id(spelling).as_deref(), Some("minecraft:stick"));
        }
        for malformed in ["", "gem:ruby!", "a:", "a:b:c", "..:x"] {
            assert_eq!(resource_id_cow(malformed), None, "{malformed}");
            assert_eq!(resource_id(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn resource_folder_errors_join_matching_diagnostics_in_path_order() {
        // The folder check joins matching messages as it finds
        // them: in the diagnostics map's path order, only the
        // folder's own errors, separated as the collected join
        // separated them.
        let conditions = LoadConditions::new([]).with_diagnostics();
        let file = serde_json::json!({"neoforge:conditions":[{"type":"absent:condition"}]});
        for path in [
            "data/example/recipe/b.json",
            "data/example/loot_table/c.json",
            "data/example/recipe/a.json",
        ] {
            assert!(!conditions.allows_file(&file, path), "{path}");
        }
        let diagnostic = |path: &str| {
            format!("{path}: unknown load conditions [absent:condition]; file left out")
        };
        assert_eq!(
            conditions.check_resource_errors("recipe"),
            Err([
                diagnostic("data/example/recipe/a.json"),
                diagnostic("data/example/recipe/b.json"),
            ]
            .join("; "))
        );
        assert_eq!(
            conditions.check_resource_errors("loot_table"),
            Err(diagnostic("data/example/loot_table/c.json"))
        );
        assert_eq!(conditions.check_resource_errors(""), Ok(()));
    }
}
