//! `ResourceFilterSection`: the `filter` section of a data pack's
//! `pack.mcmeta`. Its `block` patterns hide the matching files of every pack
//! below it, the game's own data included, as `MultiPackResourceManager`
//! pushes each pack's filter into every namespace's `FallbackResourceManager`
//! (`PackEntry.filterAll`).
//!
//! Bedrock harmonization: Bedrock behavior/resource packs (`manifest.json`)
//! have no `filter` section, so this owner serves Java data packs loaded
//! over the Bedrock data root. Its consumers are already wired
//! (`loot::PackOverlay::hides`, `worldgen::overrides::hide_lower`), but no
//! production loader feeds them yet: `src/config.rs` datapack handling is
//! scan-only ("datapacks are NOT loaded yet") and upstream's feeder
//! (`horizon-client-render/src/datapack.rs`) is not in this tree. Until the
//! integrator lands that loader (parse each enabled pack's `pack.mcmeta`
//! with [`PackFilter::from_meta`] in pack order, pass the filters as
//! `PackOverlay.hidden`, and call `hide_lower` before each higher pack's
//! files), do not count this module completely fully live and do not add a
//! synthetic caller to make it look live. Only [`PackFilter::from_meta`]
//! (and the type itself, named by `loot::PackOverlay::hidden`) is public:
//! `hides`/`hides_file`/`hides_resource`/`any_hides` have no caller outside
//! this crate yet (`hides_file` none outside its tests), so they stay
//! `pub(crate)` until that loader actually calls them.
use crate::pattern::Pattern;

/// One pack's filter: its `block` list of `IdentifierPattern`s.
#[derive(Clone, Debug)]
pub struct PackFilter {
    /// The entries' patterns split by side (vanilla tests the sides
    /// independently), duplicates removed: a repeated pattern on a side
    /// can never change that side's `any`, so evaluating it again on
    /// every file only costs time. A side some entry leaves
    /// unconstrained keeps no patterns at all (see below).
    namespace_patterns: Vec<Pattern>,
    path_patterns: Vec<Pattern>,
    /// Whether some entry leaves that side unconstrained (`None`): that
    /// side is then filtered for every value, so none of its patterns is
    /// ever evaluated, wherever the unconstrained entry sits in `block`.
    namespace_unconstrained: bool,
    path_unconstrained: bool,
    /// The decoded `block` patterns alone, to compare and hash filters by:
    /// the codec ignores unknown fields and key order, so two sections that
    /// decode to the same patterns are the same filter.
    source: String,
}
impl PartialEq for PackFilter {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}
impl std::hash::Hash for PackFilter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.source.hash(state);
    }
}
impl PackFilter {
    /// `ResourceFilterSection.CODEC` over a `pack.mcmeta`: `None` when it has
    /// no `filter` section, or when the section doesn't decode (no `block`
    /// list, an entry that isn't an object, a pattern that isn't a string or
    /// doesn't compile): `MultiPackResourceManager.getPackFilterSection` logs
    /// that and loads the pack unfiltered.
    pub fn from_meta(pack: &str, meta: &serde_json::Value) -> Option<Self> {
        let section = meta.get("filter")?;
        let parsed = section["block"].as_array().and_then(|block| {
            block
                .iter()
                .map(|entry| {
                    let entry = entry.as_object()?;
                    // Keep each pattern's text beside the compiled form so
                    // the filter's identity is its decoded patterns, not
                    // the raw section (unknown fields, key order).
                    let pattern = |key: &str| match entry.get(key) {
                        None => Some((None, None)),
                        Some(serde_json::Value::String(s)) => {
                            Pattern::new(s).map(|p| (Some(p), Some(s.clone())))
                        }
                        Some(_) => None,
                    };
                    let (namespace, namespace_text) = pattern("namespace")?;
                    let (path, path_text) = pattern("path")?;
                    Some(((namespace, path), (namespace_text, path_text)))
                })
                .collect::<Option<Vec<_>>>()
        });
        let Some(parsed) = parsed else {
            log::error!("Failed to get filter section from pack {pack}");
            return None;
        };
        let (block, texts): (Vec<_>, Vec<_>) = parsed.into_iter().unzip();
        let namespace_unconstrained = block.iter().any(|(ns, _)| ns.is_none());
        let path_unconstrained = block.iter().any(|(_, path)| path.is_none());
        // Split by side, keeping each distinct pattern once (first
        // occurrence, so evaluation order is unchanged). Every pattern
        // above was still compiled and validated, including duplicates
        // and patterns on an unconstrained side, so a section that does
        // not decode still filters nothing; only retention/evaluation
        // of patterns that cannot change the result is dropped.
        // Identity below still comes from the full `texts`, so filters
        // differing only in duplicate count stay distinct, as before.
        let mut namespace_patterns = Vec::new();
        let mut path_patterns = Vec::new();
        let mut seen_namespace = std::collections::HashSet::new();
        let mut seen_path = std::collections::HashSet::new();
        for ((namespace, path), (namespace_text, path_text)) in block.into_iter().zip(&texts) {
            if !namespace_unconstrained {
                if let (Some(pattern), Some(text)) = (namespace, namespace_text.as_deref()) {
                    if seen_namespace.insert(text) {
                        namespace_patterns.push(pattern);
                    }
                }
            }
            if !path_unconstrained {
                if let (Some(pattern), Some(text)) = (path, path_text.as_deref()) {
                    if seen_path.insert(text) {
                        path_patterns.push(pattern);
                    }
                }
            }
        }
        Some(Self {
            namespace_patterns,
            path_patterns,
            namespace_unconstrained,
            path_unconstrained,
            source: format!("{texts:?}"),
        })
    }
    /// Whether a lower pack's file `<namespace>/<path>` (`path` with its
    /// folder and extension, `recipe/stick.json`) is hidden:
    /// `MultiPackResourceManager` gives the pack's path filter to a
    /// namespace's manager only when the namespace is filtered. An empty
    /// namespace is `minecraft`'s, as `Identifier`'s constructor stores
    /// it (the same default [`Self::hides_resource`] applies to a
    /// `:<path>` id, whose split reaches here through
    /// `loot::PackOverlay::hides_id`): vanilla tests the namespace
    /// pattern against `minecraft`, never against the empty string, so
    /// a `^minecraft$` filter must not let `:stick` escape it.
    pub(crate) fn hides(&self, namespace: &str, path: &str) -> bool {
        // Vanilla's `isNamespaceFiltered`/`isPathFiltered` each test
        // every entry independently of which entry matched the other
        // side, so the result is the two sides' conjunction. Namespace
        // first, as `MultiPackResourceManager` only hands a namespace's
        // manager the path filter when the namespace is filtered: a
        // namespace no entry matches pays for no path pattern at all.
        self.namespace_filtered(namespace) && self.path_filtered(path)
    }
    fn namespace_filtered(&self, namespace: &str) -> bool {
        let namespace = if namespace.is_empty() {
            "minecraft"
        } else {
            namespace
        };
        self.namespace_unconstrained
            || self
                .namespace_patterns
                .iter()
                .any(|p| p.is_match(namespace))
    }
    fn path_filtered(&self, path: &str) -> bool {
        self.path_unconstrained || self.path_patterns.iter().any(|p| p.is_match(path))
    }
    /// [`Self::hides`] for a pack file `data/<namespace>/<path>`; other files
    /// (`pack.mcmeta`, `assets/`) are never hidden by a data pack's filter.
    // No caller outside the tests yet (see the module header); kept for the
    // integrator's loader to filter a lower pack's file list with.
    #[allow(dead_code)]
    pub(crate) fn hides_file(&self, file: &str) -> bool {
        // Canonical `data/<namespace>/<path>` (the common archive
        // spelling): match on slices of `file`, with no segment `Vec`
        // and no joined-path allocation. Any spelling needing lexical
        // resolution (a `\\`, an empty/`.`/`..` segment, a leading
        // `./` or `/`) falls through to the resolving path below;
        // dot-prefixed names (`.stick.json`, `.hidden/`) are ordinary
        // segments, not `.`.
        if let Some((namespace, path)) = file
            .strip_prefix("data/")
            .and_then(|rest| rest.split_once('/'))
        {
            if !namespace.is_empty()
                && !matches!(namespace, "." | "..")
                && !path.is_empty()
                && !file.contains('\\')
                && !path.split('/').any(|s| matches!(s, "" | "." | ".."))
            {
                return self.hides(namespace, path);
            }
        }
        // Pack entries are `/`-separated in vanilla, but archives authored
        // on Windows (common for Bedrock `.mcpack`s) may carry `\`, a
        // leading `./` or `/`, and redundant `.`/empty segments; none of
        // those changes which file the entry names, so resolve them
        // lexically before matching (a `..` that escapes the pack root
        // names no pack file at all).
        let normalized;
        let file = if file.contains('\\') {
            normalized = file.replace('\\', "/");
            &normalized
        } else {
            file
        };
        // An entry ending in `/`, `/.` or `/..` names a directory, not
        // the file its resolved segments spell (`.../stick.json/` is the
        // directory entry beside the file, and must not be dropped as
        // though the filter hid the file itself).
        if matches!(file.rsplit('/').next(), Some("" | "." | "..")) {
            return false;
        }
        let mut segments: Vec<&str> = Vec::new();
        for segment in file.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    if segments.pop().is_none() {
                        return false;
                    }
                }
                _ => segments.push(segment),
            }
        }
        let ["data", namespace, path @ ..] = segments.as_slice() else {
            return false;
        };
        !path.is_empty() && self.hides(namespace, &path.join("/"))
    }
    /// [`Self::hides`] for a resource id `<namespace>:<path>` under
    /// `data/<namespace>/<folder>/<path><ext>`. A bare `<path>` (or one
    /// with an empty namespace, `:<path>`) is `minecraft`'s, as
    /// `Identifier.parse` defaults it (and as `PackOverlay::hides_id`
    /// already treats the bare form). An id `Identifier.parse` would
    /// reject — no path, a second `:` in its path, uppercase/space/
    /// backslash in either part, a `/` or the lone `..` as namespace —
    /// names no resource a vanilla filter could hide, so it is never
    /// hidden here either (validity is `Identifier`'s own predicates,
    /// not a second charset copy).
    pub(crate) fn hides_resource(&self, folder: &str, id: &str, ext: &str) -> bool {
        let (namespace, path) = match id.split_once(':') {
            Some(("", path)) => ("minecraft", path),
            Some(pair) => pair,
            None => ("minecraft", id),
        };
        !folder.is_empty()
            && !path.is_empty()
            && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
            && horizon_core::identifier::Identifier::is_valid_path(path)
            // Namespace before building the path string: an unfiltered
            // namespace pays for neither the allocation nor a path
            // pattern. A path side some entry leaves unconstrained
            // (the common namespace-only filter) likewise never looks
            // at the built string, so don't build it at all: the
            // `format!` is only evaluated on the constrained branch.
            && self.namespace_filtered(namespace)
            && (self.path_unconstrained
                || self.path_filtered(&format!("{folder}/{path}{ext}")))
    }
}

/// Whether any of `filters` hides `<namespace>/<path>`.
pub(crate) fn any_hides(filters: &[PackFilter], namespace: &str, path: &str) -> bool {
    filters.iter().any(|f| f.hides(namespace, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(json: &str) -> Option<PackFilter> {
        PackFilter::from_meta("test", &serde_json::from_str(json).unwrap())
    }

    #[test]
    fn namespace_and_path_patterns_match_independently() {
        // Vanilla tests the namespace against every entry and the path
        // against every entry: these two entries also hide `a:y` and `b:x`.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"},{"namespace":"^b$","path":"^y"}]}}"#,
        )
        .unwrap();
        assert!(f.hides("a", "x.json"));
        assert!(f.hides("a", "y.json"));
        assert!(f.hides("b", "x.json"));
        assert!(!f.hides("c", "x.json"));
        assert!(!f.hides("a", "z.json"));
        // An unanchored pattern finds a match anywhere (`Pattern.asPredicate`).
        let f = filter(r#"{"filter":{"block":[{"path":"recipe/"}]}}"#).unwrap();
        assert!(f.hides_file("data/minecraft/recipe/stick.json"));
        assert!(f.hides_file("data/other/recipe/a/b.json"));
        assert!(!f.hides_file("data/minecraft/loot_table/a.json"));
        assert!(!f.hides_file("pack.mcmeta"));
    }

    #[test]
    fn bare_ids_and_archive_entry_spellings_resolve_the_same() {
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^minecraft$","path":"^recipe/stick"}]}}"#,
        )
        .unwrap();
        assert!(f.hides_resource("recipe", "stick", ".json"));
        assert!(f.hides_resource("recipe", "minecraft:stick", ".json"));
        // The empty namespace a `:stick` split yields is `minecraft`'s
        // on the direct `hides`/`any_hides` path too, not a namespace
        // of its own that a `^minecraft$` filter misses.
        assert!(f.hides("", "recipe/stick.json"));
        assert!(any_hides(std::slice::from_ref(&f), "", "recipe/stick.json"));
        assert!(!f.hides_resource("recipe", "other:stick", ".json"));
        assert!(f.hides_file("data\\minecraft\\recipe\\stick.json"));
        assert!(f.hides_file("./data/minecraft/recipe/stick.json"));
        assert!(!f.hides_file("./assets/minecraft/recipe/stick.json"));
        // Redundant spellings of the same entry resolve to the same file;
        // an entry escaping the pack root, or naming no file, does not.
        assert!(f.hides_file("././data//minecraft/./recipe/stick.json"));
        assert!(f.hides_file("/data/minecraft/loot_table/../recipe/stick.json"));
        assert!(!f.hides_file("../data/minecraft/recipe/stick.json"));
        assert!(!f.hides_file("data/minecraft/"));
        // Directory entries are not the file they are named after.
        assert!(!f.hides_file("data/minecraft/recipe/stick.json/"));
        assert!(!f.hides_file("data/minecraft/recipe/stick.json/."));
        assert!(!f.hides_file("data/minecraft/recipe/stick.json/.."));
        assert!(!f.hides_file("data\\minecraft\\recipe\\stick.json\\"));
        assert!(f.hides_file("data//minecraft/recipe/stick.json"));
        // An empty namespace defaults to `minecraft`; a pathless or
        // double-colon id names no resource.
        assert!(f.hides_resource("recipe", ":stick", ".json"));
        assert!(!f.hides_resource("recipe", "minecraft:", ".json"));
        assert!(!f.hides_resource("recipe", "", ".json"));
        assert!(!f.hides_resource("recipe", "minecraft:a:b", ".json"));
        // An id `Identifier.parse` rejects names no resource, so even a
        // block-everything entry (`{}`) cannot hide it; ids using the
        // full valid punctuation still hide (only the lone `..`
        // namespace is refused, `...` is a valid namespace).
        let all = filter(r#"{"filter":{"block":[{}]}}"#).unwrap();
        assert!(all.hides_resource("recipe", "minecraft:stick", ".json"));
        assert!(!all.hides_resource("recipe", "Minecraft:stick", ".json"));
        assert!(!all.hides_resource("recipe", "minecraft:Stick", ".json"));
        assert!(!all.hides_resource("recipe", "..:stick", ".json"));
        assert!(!all.hides_resource("recipe", "a/b:stick", ".json"));
        assert!(!all.hides_resource("recipe", "minecraft:stick json", ".json"));
        assert!(!all.hides_resource("recipe", r"minecraft:stick\x", ".json"));
        assert!(all.hides_resource("recipe", "my-mod.v2:foo/bar_baz-1.2", ".json"));
        assert!(all.hides_resource("recipe", "...:stick", ".json"));
    }

    #[test]
    fn cross_entry_matches_and_canonical_files_stay_exact() {
        // The single-pass `hides` must keep vanilla's independence: the
        // path matches only the first entry here, the namespace only
        // the second (and vice versa), and neither side may stop the
        // other from being tested against the remaining entries.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^b$","path":"^x"},{"namespace":"^a$","path":"^y"}]}}"#,
        )
        .unwrap();
        assert!(f.hides("a", "x.json"));
        assert!(f.hides("b", "y.json"));
        assert!(!f.hides("a", "z.json"));
        assert!(!f.hides("c", "x.json"));
        // Canonical files take the slice fast path; dot-prefixed
        // segments are names, not `.`/`..`, so they stay canonical.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^minecraft$","path":"^recipe/"}]}}"#,
        )
        .unwrap();
        assert!(f.hides_file("data/minecraft/recipe/stick.json"));
        assert!(f.hides_file("data/minecraft/recipe/.stick.json"));
        assert!(f.hides_file("data/minecraft/recipe/..stick.json"));
        assert!(f.hides_file("data/minecraft/recipe/.hidden/stick.json"));
        assert!(!f.hides_file("data/minecraft/loot_table/stick.json"));
        assert!(!f.hides_file("data/minecraft"));
        assert!(!f.hides_file("data/minecraft/"));
        // Spellings needing resolution must not be matched literally
        // by the fast path: `./`, `//` and `a/../` resolve first, and
        // a trailing `/` still names a directory, not the file.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^minecraft$","path":"^recipe/stick"}]}}"#,
        )
        .unwrap();
        assert!(f.hides_file("data/minecraft/recipe/./stick.json"));
        assert!(f.hides_file("data/minecraft/recipe//stick.json"));
        assert!(f.hides_file("data/minecraft/loot_table/../recipe/stick.json"));
        assert!(!f.hides_file("data/minecraft/recipe/stick.json/"));
    }

    #[test]
    fn identity_is_the_decoded_patterns_not_the_raw_section() {
        // The codec ignores unknown fields and key order, so these decode
        // to the same filter and must compare and hash alike (a loader
        // deduplicating filters must not keep both copies).
        let a = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"}],"note":1}}"#,
        )
        .unwrap();
        let b = filter(
            r#"{"filter":{"block":[{"path":"^x","namespace":"^a$","extra":true}]}}"#,
        )
        .unwrap();
        assert_eq!(a, b);
        let hash = |f: &PackFilter| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            f.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(&a), hash(&b));
        assert_ne!(
            a,
            filter(r#"{"filter":{"block":[{"namespace":"^a$"}]}}"#).unwrap()
        );
    }

    #[test]
    fn unconstrained_side_and_namespace_mismatch_short_circuit() {
        // An entry leaving a side unconstrained filters that side for
        // every value, even after entries whose patterns on that side
        // do not match; the other side still decides.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"},{"path":"^y"}]}}"#,
        )
        .unwrap();
        assert!(f.hides("b", "y.json"));
        assert!(f.hides("b", "x.json"));
        assert!(!f.hides("b", "z.json"));
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"},{"namespace":"^b$"}]}}"#,
        )
        .unwrap();
        assert!(f.hides("b", "z.json"));
        assert!(f.hides("a", "z.json"));
        assert!(!f.hides("c", "z.json"));
        // A namespace mismatch hides nothing however well the path
        // matches, on either entry point: the path side never decides
        // alone.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^minecraft$","path":"^recipe/"}]}}"#,
        )
        .unwrap();
        assert!(!f.hides("other", "recipe/stick.json"));
        assert!(!f.hides_resource("recipe", "other:stick", ".json"));
        assert!(f.hides_resource("recipe", "minecraft:stick", ".json"));
    }

    #[test]
    fn duplicate_and_unconstrained_side_patterns_are_not_retained() {
        // A repeated pattern on a side cannot change that side's `any`:
        // it is kept (and therefore evaluated) once, first occurrence
        // first, while the other side's distinct patterns all stay.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"},{"namespace":"^a$","path":"^x"},{"namespace":"^b$","path":"^x"}]}}"#,
        )
        .unwrap();
        assert_eq!(f.namespace_patterns.len(), 2);
        assert_eq!(f.path_patterns.len(), 1);
        assert!(f.hides("a", "x.json"));
        assert!(f.hides("b", "x.json"));
        assert!(!f.hides("c", "x.json"));
        assert!(!f.hides("a", "y.json"));
        // Identity still counts the duplicates, as before: deduplication
        // is retention/evaluation only, not a change of filter identity.
        assert_ne!(
            f,
            filter(r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"}]}}"#).unwrap()
        );
        // A side an entry leaves unconstrained is filtered for every
        // value, so its patterns are never evaluated and none is kept;
        // the constrained side keeps its distinct patterns and decides.
        let f = filter(
            r#"{"filter":{"block":[{"namespace":"^a$","path":"^x"},{"path":"^y"}]}}"#,
        )
        .unwrap();
        assert!(f.namespace_patterns.is_empty());
        assert_eq!(f.path_patterns.len(), 2);
        assert!(f.hides("anything", "y.json"));
        assert!(!f.hides("anything", "z.json"));
        // Dropping retention must not skip validation: an uncompilable
        // pattern still fails the whole section, even a duplicate of
        // one, and even on a side another entry leaves unconstrained.
        assert!(filter(r#"{"filter":{"block":[{"path":"("},{"path":"("}]}}"#).is_none());
        assert!(
            filter(r#"{"filter":{"block":[{"path":"^y"},{"namespace":"(","path":"^x"}]}}"#)
                .is_none()
        );
    }

    #[test]
    fn namespace_only_filter_hides_every_resource_path() {
        // The path side is unconstrained, so `hides_resource` decides
        // on the namespace alone (and builds no path string): every
        // folder/path/extension under the filtered namespace hides,
        // and no path under another namespace does, however it is
        // spelled. The constrained branch still builds and tests the
        // path, and a block-everything entry hides any valid id.
        let f = filter(r#"{"filter":{"block":[{"namespace":"^minecraft$"}]}}"#).unwrap();
        assert!(f.path_unconstrained);
        assert!(f.hides_resource("recipe", "stick", ".json"));
        assert!(f.hides_resource("loot_table", "minecraft:chests/simple_dungeon", ".json"));
        assert!(f.hides_resource("advancement", ":root", ".json"));
        assert!(!f.hides_resource("recipe", "other:stick", ".json"));
        let f = filter(r#"{"filter":{"block":[{"path":"^recipe/"}]}}"#).unwrap();
        assert!(!f.path_unconstrained);
        assert!(f.hides_resource("recipe", "other:stick", ".json"));
        assert!(!f.hides_resource("loot_table", "other:stick", ".json"));
        let all = filter(r#"{"filter":{"block":[{}]}}"#).unwrap();
        assert!(all.hides_resource("recipe", "other:stick", ".json"));
    }

    #[test]
    fn a_section_that_does_not_decode_filters_nothing() {
        assert!(filter(r#"{"pack":{}}"#).is_none());
        assert!(filter(r#"{"filter":{}}"#).is_none());
        assert!(filter(r#"{"filter":{"block":[{"path":3}]}}"#).is_none());
        assert!(filter(r#"{"filter":{"block":["x"]}}"#).is_none());
        // An empty list decodes and hides nothing.
        assert!(
            !filter(r#"{"filter":{"block":[]}}"#)
                .unwrap()
                .hides("a", "b")
        );
    }
}
