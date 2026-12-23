//! Version-pinned tag codecs, resource-stack merging and dependency resolution.
use super::{DecodeError, Object, optional, required};
use horizon_core::java_hash_map::java_string_hash;
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagEntry {
    pub id: String,
    pub tag: bool,
    pub required: bool,
}
impl TagEntry {
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        Ok(Self::from_json_with_remove(json)?.0)
    }
    /// As `from_json`, plus NeoForge's per-entry `remove` flag, read in the
    /// same parse. A non-boolean `remove` is a codec error, like `required`.
    fn from_json_with_remove(json: &str) -> Result<(Self, bool), DecodeError> {
        let raw: Box<RawValue> = serde_json::from_str(json)?;
        let (name, mandatory, remove) = if raw.get().starts_with('"') {
            (serde_json::from_str::<String>(raw.get())?, true, false)
        } else {
            let object: Object = serde_json::from_str(raw.get())?;
            (
                serde_json::from_str(required(&object, "id")?.get())?,
                optional(&object, "required")
                    .map(|v| serde_json::from_str(v.get()))
                    .transpose()?
                    .unwrap_or(true),
                optional(&object, "remove")
                    .map(|v| serde_json::from_str(v.get()))
                    .transpose()?
                    .unwrap_or(false),
            )
        };
        let (tag, name) = name
            .strip_prefix('#')
            .map_or((false, name.as_str()), |s| (true, s));
        Ok((
            Self {
                id: identifier(name)?,
                tag,
                required: mandatory,
            },
            remove,
        ))
    }
    pub fn display(&self) -> String {
        format!(
            "{}{}{}",
            if self.tag { "#" } else { "" },
            self.id,
            if self.required { "" } else { "?" }
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagFile {
    pub entries: Vec<TagEntry>,
    pub replace: bool,
    /// NeoForge's `TagFile.remove`: entries taken out after this file's `entries`.
    pub remove: Vec<TagEntry>,
    entry_removals: Vec<bool>,
}
impl TagFile {
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        // One parse of `values`: each entry carries its own `remove` flag,
        // so no separate `Vec<Value>` pass over the array is needed.
        let list = |raw: &RawValue| -> Result<Vec<(TagEntry, bool)>, DecodeError> {
            let values: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
            values
                .iter()
                .map(|v| TagEntry::from_json_with_remove(v.get()))
                .collect()
        };
        let (entries, entry_removals): (Vec<TagEntry>, Vec<bool>) =
            list(required(&object, "values")?)?.into_iter().unzip();
        let replace = optional(&object, "replace")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or(false);
        let remove = optional(&object, "remove")
            .map(list)
            .transpose()?
            .map(|pairs| pairs.into_iter().map(|(entry, _)| entry).collect());
        Ok(Self {
            entries,
            replace,
            remove: remove.unwrap_or_default(),
            entry_removals,
        })
    }
}
// Identifier.CODEC permits the empty path as well as an omitted namespace.
pub(crate) fn identifier(name: &str) -> Result<String, DecodeError> {
    // horizon-core `Identifier` owns the charset rules (including the
    // `..` namespace refusal); no second local copy.
    horizon_core::identifier::Identifier::parse(name)
        .map(|id| id.to_string())
        .map_err(|_| {
            DecodeError::Registry(format!("invalid tag identifier: {name}"))
        })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagEntryWithSource {
    pub entry: TagEntry,
    pub source: String,
    /// A `remove` entry (NeoForge's `TagLoader.EntryWithSource.remove`).
    pub remove: bool,
}
#[derive(Clone, Debug, Default)]
pub struct TagDefinitions {
    entries: BTreeMap<String, Vec<TagEntryWithSource>>,
    insertion_order: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct BuiltTags<T> {
    pub tags: BTreeMap<String, Vec<T>>,
    pub missing: BTreeMap<String, Vec<TagEntryWithSource>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagBuildError {
    HashTreeBucket,
}
impl std::fmt::Display for TagBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::HashTreeBucket => "tag identifiers require an unsupported Java hash tree bucket",
        })
    }
}
impl std::error::Error for TagBuildError {}
impl TagDefinitions {
    /// Apply resources in their pack priority order. A successfully decoded
    /// replace file clears earlier entries; a rejected file changes nothing.
    pub fn add(&mut self, name: &str, source: &str, file: TagFile) -> Result<(), DecodeError> {
        let name = identifier(name)?;
        if !self.entries.contains_key(&name) {
            self.insertion_order.push(name.clone());
        }
        let entries = self.entries.entry(name).or_default();
        if file.replace {
            entries.clear();
        }
        entries.extend(file.entries.into_iter().zip(file.entry_removals).map(
            |(mut entry, remove)| {
                if remove {
                    entry.required = false;
                }
                TagEntryWithSource {
                    entry,
                    source: source.into(),
                    remove,
                }
            },
        ));
        // Removals are optional: a missing id or tag removes nothing.
        entries.extend(file.remove.into_iter().map(|entry| TagEntryWithSource {
            entry: TagEntry {
                required: false,
                ..entry
            },
            source: source.into(),
            remove: true,
        }));
        Ok(())
    }
    /// A valid JSON resource with a codec error still creates an empty tag in
    /// vanilla's resource loader; existing entries are retained on that error.
    pub fn apply_json(&mut self, name: &str, source: &str, json: &str) -> Result<(), DecodeError> {
        let _: Box<RawValue> = serde_json::from_str(json)?;
        let name = identifier(name)?;
        if !self.entries.contains_key(&name) {
            self.insertion_order.push(name.clone());
            self.entries.insert(name.clone(), Vec::new());
        }
        self.add(&name, source, TagFile::from_json(json)?)
    }
    pub fn definitions(&self) -> &BTreeMap<String, Vec<TagEntryWithSource>> {
        &self.entries
    }
    /// Missing required references invalidate their own tags, not unrelated tags.
    /// Element lookup receives the entry's required flag, as in vanilla.
    pub fn build<T: Clone + Ord>(
        &self,
        mut lookup: impl FnMut(&str, bool) -> Option<T>,
    ) -> Result<BuiltTags<T>, TagBuildError> {
        // DependencySorter owns a fresh default-sized HashMap. Required edges
        // are inserted for every tag before any optional edge is considered.
        // The resource loader creates keys with HashMap.computeIfAbsent,
        // which inserts at the head of a bucket. DependencySorter then copies
        // that map with put (tail insertion), retaining the reversed order of
        // colliding resource keys. Resizing preserves each split chain's order.
        let order = java_bucket_order(self.insertion_order.iter().rev().map(String::as_str), 16)?;
        let mut edges: HashMap<&str, Vec<&str>> = HashMap::new();
        // Edges already added: a duplicate #reference (the same tag named
        // again by another pack, or required in one and optional in the
        // next) cannot change the graph, so it must not repeat the
        // reaches() cycle search over the child's whole subtree. A
        // reference pruned as a cycle is not recorded, so a later copy is
        // reconsidered exactly as before.
        let mut seen_edges: HashSet<(&str, &str)> = HashSet::new();
        for mandatory in [true, false] {
            for &name in &order {
                for entry in &self.entries[name] {
                    let e = &entry.entry;
                    if e.tag
                        && e.required == mandatory
                        && !seen_edges.contains(&(name, e.id.as_str()))
                        && !reaches(&edges, &e.id, name)
                    {
                        seen_edges.insert((name, &e.id));
                        edges.entry(name).or_default().push(&e.id);
                    }
                }
            }
        }
        // Guava HashMultimap value sets start with capacity four (two expected
        // values). Their native bucket order matters when cycles are pruned.
        let edges = edges
            .into_iter()
            .map(|(key, children)| Ok((key, java_bucket_order(children, 4)?)))
            .collect::<Result<BTreeMap<_, _>, TagBuildError>>()?;
        let sorted = visit(order, &edges);
        let mut result: BuiltTags<T> = BuiltTags {
            tags: BTreeMap::new(),
            missing: BTreeMap::new(),
        };
        for name in sorted {
            let Some(entries) = self.entries.get(name) else {
                continue;
            };
            let mut seen = BTreeSet::new();
            let mut values = Vec::new();
            let mut missing = Vec::new();
            for sourced in entries {
                let entry = &sourced.entry;
                if entry.tag {
                    if let Some(children) = result.tags.get(&entry.id) {
                        for value in children {
                            apply(&mut values, &mut seen, value, sourced.remove);
                        }
                    } else if entry.required {
                        missing.push(sourced.clone());
                    }
                } else if let Some(value) = lookup(&entry.id, entry.required) {
                    apply(&mut values, &mut seen, &value, sourced.remove);
                } else if entry.required {
                    missing.push(sourced.clone());
                }
            }
            if missing.is_empty() {
                result.tags.insert(name.into(), values);
            } else {
                result.missing.insert(name.into(), missing);
            }
        }
        Ok(result)
    }
}
/// One entry's value into a tag being built: added at the end, or removed
/// (`values::add` or NeoForge's `values::remove` on the tag's ordered set).
fn apply<T: Clone + Ord>(values: &mut Vec<T>, seen: &mut BTreeSet<T>, value: &T, remove: bool) {
    if !remove {
        if seen.insert(value.clone()) {
            values.push(value.clone());
        }
    } else if seen.remove(value) {
        values.retain(|v| v != value);
    }
}
fn reaches<'a>(edges: &HashMap<&'a str, Vec<&'a str>>, from: &'a str, target: &str) -> bool {
    let mut visited = HashSet::from([from]);
    let mut pending = vec![from];
    while let Some(tag) = pending.pop() {
        #[cfg(test)]
        crate::tag_layers::work_budget::check_step();
        if let Some(children) = edges.get(tag) {
            for &child in children {
                if child == target {
                    return true;
                }
                if visited.insert(child) {
                    pending.push(child);
                }
            }
        }
    }
    false
}
fn visit<'a>(
    roots: impl IntoIterator<Item = &'a str>,
    edges: &BTreeMap<&'a str, Vec<&'a str>>,
) -> Vec<&'a str> {
    enum Step<'a> {
        Enter(&'a str),
        Exit(&'a str),
    }
    let mut visited = HashSet::new();
    let mut sorted = Vec::new();
    let mut stack = Vec::new();
    for root in roots {
        if visited.contains(root) {
            continue;
        }
        stack.push(Step::Enter(root));
        while let Some(step) = stack.pop() {
            #[cfg(test)]
            crate::tag_layers::work_budget::check_step();
            match step {
                Step::Enter(name) if visited.insert(name) => {
                    stack.push(Step::Exit(name));
                    if let Some(children) = edges.get(name) {
                        for &child in children.iter().rev() {
                            if !visited.contains(child) {
                                stack.push(Step::Enter(child));
                            }
                        }
                    }
                }
                Step::Exit(name) => sorted.push(name),
                Step::Enter(_) => {}
            }
        }
    }
    sorted
}
fn hash(name: &str) -> u32 {
    let (namespace, path) = name.split_once(':').expect("canonical tag identifier");
    let raw = java_string_hash(namespace)
        .wrapping_mul(31)
        .wrapping_add(java_string_hash(path)) as u32;
    raw ^ (raw >> 16)
}
fn bucket_counts(hashes: &[u32], capacity: usize) -> Vec<u32> {
    let mut counts = vec![0; capacity];
    for &hash in hashes {
        counts[hash as usize & (capacity - 1)] += 1;
    }
    counts
}
fn java_bucket_order<'a>(
    names: impl IntoIterator<Item = &'a str>,
    initial: usize,
) -> Result<Vec<&'a str>, TagBuildError> {
    let names: Vec<_> = names.into_iter().collect();
    let hashes: Vec<u32> = names.iter().map(|name| hash(name)).collect();
    let mut capacity = initial;
    // Bucket occupancy of the prefix processed so far at the current
    // capacity, rebuilt only when a doubling changes the capacity. This
    // keeps the simulation of HashMap's resizing and treeify threshold
    // linear instead of rescanning the prefix for every entry.
    let mut counts = vec![0; capacity];
    for (index, &entry_hash) in hashes.iter().enumerate() {
        let count = index + 1;
        let bucket = entry_hash as usize & (capacity - 1);
        counts[bucket] += 1;
        if counts[bucket] >= 9 {
            if capacity < 64 {
                capacity *= 2;
                counts = bucket_counts(&hashes[..count], capacity);
            } else {
                return Err(TagBuildError::HashTreeBucket);
            }
        }
        if count > capacity * 3 / 4 {
            capacity *= 2;
            counts = bucket_counts(&hashes[..count], capacity);
        }
    }
    let mut ordered: Vec<_> = names.into_iter().zip(hashes).collect();
    ordered.sort_by_key(|&(_, entry_hash)| entry_hash as usize & (capacity - 1));
    Ok(ordered.into_iter().map(|(name, _)| name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tag_layers::work_budget;
    use serde_json::json;

    #[test]
    fn optional_edge_into_deep_diamond_visits_shared_descendants_once_per_search() {
        let mut definitions = TagDefinitions::default();
        let mut add = |name: &str, definition: serde_json::Value| {
            definitions
                .apply_json(name, "fixture", &definition.to_string())
                .unwrap();
        };
        for depth in 0..40 {
            for side in ["left", "right"] {
                add(
                    &format!("test:{side}/{depth}"),
                    json!({"values": [format!("#test:join/{}", depth + 1)]}),
                );
            }
            add(
                &format!("test:join/{depth}"),
                json!({"values": [format!("#test:left/{depth}"), format!("#test:right/{depth}")]}),
            );
        }
        add("test:join/40", json!({"values": ["test:damage"]}));
        add(
            "test:probe",
            json!({"values": [{"id": "#test:join/0", "required": false}]}),
        );

        let built =
            work_budget::with_limit(25_000, || definitions.build(|id, _| Some(id.to_owned())))
                .unwrap();
        assert_eq!(built.tags["test:probe"], ["test:damage"]);
        assert!(built.missing.is_empty());
    }

    #[test]
    fn duplicate_tag_references_do_not_repeat_the_cycle_search() {
        // The same #reference arriving from many packs (once required, then
        // optional copies) adds its dependency edge on the first sighting;
        // later copies must not re-run the reaches() cycle search over the
        // whole chain each time. Unfixed, the 512 copies alone walk the
        // 128-tag chain 512 times and blow this budget many times over.
        const CHAIN_LEN: usize = 128;
        const DUPLICATES: usize = 512;
        let mut definitions = TagDefinitions::default();
        for index in 0..CHAIN_LEN {
            let values = if index + 1 < CHAIN_LEN {
                json!([format!("#test:chain/{}", index + 1)])
            } else {
                json!(["test:damage"])
            };
            definitions
                .apply_json(
                    &format!("test:chain/{index}"),
                    "fixture",
                    &json!({"values": values}).to_string(),
                )
                .unwrap();
        }
        let mut probe_values = vec![json!("#test:chain/0")];
        probe_values.extend(
            (0..DUPLICATES).map(|_| json!({"id": "#test:chain/0", "required": false})),
        );
        definitions
            .apply_json(
                "test:probe",
                "fixture",
                &json!({"values": probe_values}).to_string(),
            )
            .unwrap();

        let built =
            work_budget::with_limit(10_000, || definitions.build(|id, _| Some(id.to_owned())))
                .unwrap();
        assert_eq!(built.tags["test:probe"], ["test:damage"]);
        assert!(built.missing.is_empty());
    }

    #[test]
    fn invalid_replacement_keeps_entries_and_codec_error_can_create_empty_tag() {
        let mut definitions = TagDefinitions::default();
        definitions
            .apply_json("a", "first", r##"{"values":["one","two","one"]}"##)
            .unwrap();
        assert!(
            definitions
                .apply_json("a", "bad", r##"{"replace":true,"values":[false]}"##)
                .is_err()
        );
        assert!(definitions.apply_json("empty", "bad", "{}").is_err());
        assert!(definitions.apply_json("syntax", "bad", "{").is_err());
        let built = definitions.build(|id, _| Some(id.to_owned())).unwrap();
        assert_eq!(
            built.tags["minecraft:a"],
            vec!["minecraft:one", "minecraft:two"]
        );
        assert_eq!(built.tags["minecraft:empty"], Vec::<String>::new());
        assert!(!built.tags.contains_key("minecraft:syntax"));
        definitions
            .apply_json(
                "a",
                "replacement",
                r##"{"replace":true,"values":["three"]}"##,
            )
            .unwrap();
        let built = definitions.build(|id, _| Some(id.to_owned())).unwrap();
        assert_eq!(built.tags["minecraft:a"], vec!["minecraft:three"]);
    }
    #[test]
    fn a_higher_packs_remove_takes_entries_and_tag_members_out() {
        let mut definitions = TagDefinitions::default();
        for (name, source, json) in [
            ("things", "a", r##"{"values":["stone","dirt","#other"]}"##),
            ("other", "a", r##"{"values":["sand"]}"##),
            (
                "things",
                "b",
                r##"{"values":[],"remove":["dirt","#other",{"id":"absent","required":true}]}"##,
            ),
        ] {
            definitions.apply_json(name, source, json).unwrap();
        }
        let built = definitions
            .build(|id, _| (!id.ends_with("absent")).then(|| id.to_owned()))
            .unwrap();
        assert_eq!(built.tags["minecraft:things"], vec!["minecraft:stone"]);
        assert!(built.missing.is_empty());
    }
    #[test]
    fn ordered_removal_objects_survive_the_worldgen_codec() {
        let mut definitions = TagDefinitions::default();
        definitions.apply_json("things", "fixture", r##"{"values":["stone", {"id":"stone","remove":true}, "stone", {"id":"stone","remove":true}, {"id":"absent","remove":true}]}"##).unwrap();
        let built = definitions
            .build(|id, _| (!id.ends_with("absent")).then(|| id.to_owned()))
            .unwrap();
        assert!(built.tags["minecraft:things"].is_empty());
        assert!(built.missing.is_empty());
    }

    #[test]
    fn non_boolean_entry_remove_is_a_codec_error_not_silently_ignored() {
        // Before the single-parse fix, `values` was pre-scanned as generic
        // JSON and only `remove == true` counted, so `"remove":"yes"` was
        // silently treated as a plain entry instead of failing the codec
        // the way a non-boolean `required` does.
        let mut definitions = TagDefinitions::default();
        assert!(
            definitions
                .apply_json(
                    "things",
                    "fixture",
                    r##"{"values":["stone", {"id":"stone","remove":"yes"}]}"##
                )
                .is_err()
        );
        // Codec error on a syntactically valid file still creates the
        // (empty) tag, and no entry from the rejected file leaks in.
        let built = definitions.build(|id, _| Some(id.to_owned())).unwrap();
        assert_eq!(built.tags["minecraft:things"], Vec::<String>::new());
        assert!(built.missing.is_empty());
    }

    #[test]
    fn required_edges_precede_optional_edges_and_missing_tags_do_not_poison_siblings() {
        let mut definitions = TagDefinitions::default();
        for (name, json) in [
            ("a", r##"{"values":[{"id":"#b","required":false},"one"]}"##),
            ("b", r##"{"values":["#a","two"]}"##),
            ("bad", r##"{"values":["absent","also_absent"]}"##),
            (
                "c",
                r##"{"values":[{"id":"#bad","required":false},"two"]}"##,
            ),
        ] {
            definitions.apply_json(name, "fixture", json).unwrap();
        }
        let built = definitions
            .build(|id, _| (!id.ends_with("absent")).then(|| id.to_owned()))
            .unwrap();
        assert_eq!(built.tags["minecraft:a"], vec!["minecraft:one"]);
        assert_eq!(
            built.tags["minecraft:b"],
            vec!["minecraft:one", "minecraft:two"]
        );
        assert_eq!(built.tags["minecraft:c"], vec!["minecraft:two"]);
        assert_eq!(
            built.missing["minecraft:bad"]
                .iter()
                .map(|e| e.entry.id.as_str())
                .collect::<Vec<_>>(),
            vec!["minecraft:absent", "minecraft:also_absent"]
        );
    }

    #[test]
    fn builds_more_than_8192_block_tag_definitions_in_full() {
        let mut definitions = TagDefinitions::default();
        for index in 0..8193 {
            definitions
                .apply_json(
                    &format!("test:block_tag/{index}"),
                    "fixture",
                    &format!(r##"{{"values":["test:block/{index}"]}}"##),
                )
                .unwrap();
        }
        let built = definitions.build(|id, _| Some(id.to_owned())).unwrap();
        assert_eq!(built.tags.len(), 8193);
        assert!(built.missing.is_empty());
        assert_eq!(built.tags["test:block_tag/0"], ["test:block/0"]);
        assert_eq!(built.tags["test:block_tag/8192"], ["test:block/8192"]);
    }

    #[test]
    fn builds_more_than_8192_fluid_tag_definitions_in_full() {
        let mut definitions = TagDefinitions::default();
        for index in 0..8193 {
            definitions
                .apply_json(
                    &format!("test:fluid_tag/{index}"),
                    "fixture",
                    &format!(r##"{{"values":["test:fluid/{index}"]}}"##),
                )
                .unwrap();
        }
        let built = definitions
            .build(|id, _| {
                id.rsplit('/')
                    .next()
                    .and_then(|suffix| suffix.parse::<u32>().ok())
            })
            .unwrap();
        assert_eq!(built.tags.len(), 8193);
        assert!(built.missing.is_empty());
        assert_eq!(built.tags["test:fluid_tag/0"], [0]);
        assert_eq!(built.tags["test:fluid_tag/8192"], [8192]);
    }

    #[test]
    fn builds_deep_tag_chain_in_large_bundle_preserving_order_and_missing_refusals() {
        const CHAIN_LEN: usize = 300;
        const TOTAL_TAGS: usize = 8193;

        let mut definitions = TagDefinitions::default();
        for index in 0..CHAIN_LEN {
            let values = if index + 1 < CHAIN_LEN {
                json!([
                    format!("#test:chain/{}", index + 1),
                    format!("test:item/{index}")
                ])
            } else {
                json!([format!("test:item/{index}")])
            };
            definitions
                .apply_json(
                    &format!("test:chain/{index}"),
                    "fixture",
                    &json!({"values": values}).to_string(),
                )
                .unwrap();
        }
        definitions
            .apply_json(
                "test:broken_chain",
                "fixture",
                &json!({"values": ["#test:chain/0", "test:absent"]}).to_string(),
            )
            .unwrap();
        definitions
            .apply_json(
                "test:depends_on_broken",
                "fixture",
                &json!({"values": ["#test:broken_chain", "test:item/ok"]}).to_string(),
            )
            .unwrap();
        definitions
            .apply_json(
                "test:optional_on_broken",
                "fixture",
                &json!({"values": [{"id": "#test:broken_chain", "required": false}, "test:item/ok"]})
                    .to_string(),
            )
            .unwrap();
        for index in (CHAIN_LEN + 3)..TOTAL_TAGS {
            definitions
                .apply_json(
                    &format!("test:extra/{index}"),
                    "fixture",
                    &json!({"values": [format!("test:item/extra/{index}")]}).to_string(),
                )
                .unwrap();
        }

        let built = definitions
            .build(|id, _| (id != "test:absent").then(|| id.to_owned()))
            .unwrap();
        let expected_chain: Vec<String> = (0..CHAIN_LEN)
            .rev()
            .map(|index| format!("test:item/{index}"))
            .collect();
        assert_eq!(built.tags["test:chain/0"], expected_chain);
        assert_eq!(built.tags["test:optional_on_broken"], ["test:item/ok"]);
        assert!(!built.tags.contains_key("test:broken_chain"));
        assert!(!built.tags.contains_key("test:depends_on_broken"));
        assert_eq!(
            built.missing["test:broken_chain"]
                .iter()
                .map(|entry| entry.entry.id.as_str())
                .collect::<Vec<_>>(),
            ["test:absent"]
        );
        assert_eq!(
            built.missing["test:depends_on_broken"]
                .iter()
                .map(|entry| entry.entry.id.as_str())
                .collect::<Vec<_>>(),
            ["test:broken_chain"]
        );
        assert_eq!(built.tags.len() + built.missing.len(), TOTAL_TAGS);
    }
}
