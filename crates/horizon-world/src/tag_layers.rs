//! One tag's files over the resource stack, folded as NeoForge 26.3's
//! `TagLoader` folds them: each file's `values` are added, then its `remove`
//! entries (NeoForge's `TagFile.remove`) are removed, in pack order, and a
//! `replace` file drops what the lower files gave, removals included. The
//! readers that resolve tags from JSON build each tag from these layers.
//!
//! Bedrock harmonization: entry ids are canonicalised by the one
//! `horizon_core::identifier::Identifier` owner (`Identifier.parse`), so a
//! bare Bedrock id (`stone`), an empty-namespace id (`:stone`) and a tag
//! reference in either spelling (`#logs`, `#:logs`) all name the same
//! `minecraft:` entry a Java tag file would. A file the tag codec would
//! refuse (no `values` array, a non-boolean `replace`/`required`/`remove`,
//! or an entry that is not a valid identifier) changes nothing at all —
//! in particular its `replace` does not clear the layers below it, as a
//! rejected file leaves the lower stack standing in `TagLoader.load`.
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

mod resolve;

#[cfg(test)]
pub(crate) mod work_budget {
    use std::cell::Cell;

    thread_local! { static REMAINING: Cell<Option<usize>> = const { Cell::new(None) }; }

    pub(crate) fn check_step() {
        REMAINING.with(|budget| {
            if let Some(remaining) = budget.get() {
                budget.set(Some(
                    remaining
                        .checked_sub(1)
                        .expect("tag traversal exceeded its work budget"),
                ));
            }
        });
    }

    pub(crate) fn with_limit<T>(limit: usize, run: impl FnOnce() -> T) -> T {
        // Restore the previous budget even when `run` panics (a blown
        // budget panics in `check_step`), and keep an outer limit
        // standing after a nested one instead of clearing it.
        struct Restore(Option<usize>);
        impl Drop for Restore {
            fn drop(&mut self) {
                REMAINING.with(|budget| budget.set(self.0));
            }
        }
        let _restore = Restore(REMAINING.with(|budget| budget.replace(Some(limit))));
        run()
    }
}

/// A tag's entries over its layers, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagLayers(Vec<Entry>);

/// One tag file entry: an id or `#tag`, whether it removes
/// (`TagLoader.EntryWithSource.remove`), and whether it is `required`
/// (`TagEntry.required`, true unless the entry says `"required": false`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    id: String,
    remove: bool,
    required: bool,
}

/// A tag file entry's id: a string, or an object's `id` (`TagEntry.CODEC`).
pub fn entry_id(entry: &Value) -> Option<&str> {
    entry.as_str().or_else(|| entry.get("id")?.as_str())
}

/// An entry id in canonical form, `#` kept for a tag reference: the
/// identifier owner defaults a missing or empty namespace to `minecraft`
/// and refuses text that is not an identifier at all. Borrowed parts,
/// not an owned `Identifier`: this runs per tag entry at load, and the
/// owned form paid its `Arc`, its boxed canonical string and the Java
/// hash fold only for `format!` to copy it into a second allocation;
/// here the one returned string is the only allocation, sized exactly.
fn canonical_id(id: &str) -> Option<String> {
    let (prefix, name) = id.strip_prefix('#').map_or(("", id), |name| ("#", name));
    let (namespace, path) = horizon_core::identifier::Identifier::borrowed_parse_parts(name)?;
    let mut canonical = String::with_capacity(prefix.len() + namespace.len() + 1 + path.len());
    canonical.push_str(prefix);
    canonical.push_str(namespace);
    canonical.push(':');
    canonical.push_str(path);
    Some(canonical)
}

/// One entry decoded, or `None` when the codec would refuse it: not a
/// string/object-with-`id`, a non-boolean `required`/`remove`, or an id
/// that is not a valid identifier.
fn decode_entry(entry: &Value, remove: bool) -> Option<Entry> {
    // A string entry (the common case) carries no flags, so it takes
    // `remove` from its list and stays required without the two map
    // lookups below, which only an object entry can answer.
    if let Some(id) = entry.as_str() {
        return Some(Entry {
            id: canonical_id(id)?,
            remove,
            required: true,
        });
    }
    let flag = |name: &str| -> Option<Option<bool>> {
        match entry.get(name) {
            None => Some(None),
            Some(value) => value.as_bool().map(Some),
        }
    };
    // Both flags are decoded before `remove` is folded in: an entry in a
    // file's `remove` list carrying a non-boolean `remove` is refused
    // like one in `values`, instead of `true || ..` short-circuiting
    // past the check and letting the refused file apply.
    let remove_flag = flag("remove")?;
    let required_flag = flag("required")?;
    Some(Entry {
        id: canonical_id(entry_id(entry)?)?,
        remove: remove || remove_flag == Some(true),
        required: required_flag != Some(false),
    })
}

/// A whole tag file decoded (`TagFile` + NeoForge's `remove`), or `None`
/// when the codec would refuse it: not an object, no `values` array, a
/// non-boolean `replace`, a non-array `remove`, or any refused entry.
fn decode_file(file: &Value) -> Option<(bool, Vec<Entry>)> {
    if !file.is_object() {
        return None;
    }
    let replace = match file.get("replace") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let values = file.get("values")?.as_array()?;
    let removals = match file.get("remove") {
        None => None,
        Some(remove) => Some(remove.as_array()?),
    };
    // Both lists' lengths are known before decoding, so the entries
    // land in one allocation instead of growing by reallocation.
    let mut entries = Vec::with_capacity(values.len() + removals.map_or(0, |list| list.len()));
    for entry in values {
        entries.push(decode_entry(entry, false)?);
    }
    if let Some(removals) = removals {
        for entry in removals {
            entries.push(decode_entry(entry, true)?);
        }
    }
    Some((replace, entries))
}

impl TagLayers {
    /// The layers of one file.
    pub fn from_file(file: &Value) -> Self {
        let mut layers = Self::default();
        layers.push(file);
        layers
    }

    /// One more file, over the layers below it (conditions already
    /// checked): `replace` drops them, then its `values` and `remove` follow.
    /// Inside `values`, an entry of `{"id": ..., "remove": true}`
    /// (`TagLoader.EntryWithSource.remove`) removes like a `remove` entry,
    /// so one merged file can carry adds and removals in file order.
    ///
    /// The whole file is decoded before anything is applied: a file the
    /// codec refuses (see the module docs) leaves the layers below it
    /// untouched instead of applying the entries that happened to parse.
    pub fn push(&mut self, file: &Value) {
        if let Some(decoded) = decode_file(file) {
            self.apply(decoded);
        }
    }

    /// One decoded file over the layers below it.
    fn apply(&mut self, (replace, next): (bool, Vec<Entry>)) {
        if replace || self.0.is_empty() {
            // Nothing below survives, so take the decoded entries'
            // allocation as-is: `clear` + `extend` would allocate a
            // second buffer and move every entry into it. The empty
            // case is the common one -- the first file of every tag
            // lands on a default `TagLayers`.
            self.0 = next;
        } else {
            self.0.extend(next);
        }
    }

    /// The `#tags` the entries name, adding or removing: what building
    /// the tag needs built first.
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|entry| entry.id.strip_prefix('#'))
    }

    /// The tag's members (`TagLoader.tryBuildTag`): each entry in order adds
    /// to or removes from an insertion-ordered set; a `#tag` adds or removes
    /// every member `members` gives for it. A removal never fails the tag.
    pub fn build(&self, mut members: impl FnMut(&str) -> Vec<String>) -> Vec<String> {
        self.build_ordered(|tag| members(tag).into_iter().map(Cow::Owned), |_| true)
    }

    /// As [`Self::build`], an element `known` doesn't have adding nothing
    /// (`TagEntry.build`: `lookup.element` gives no value for it).
    fn build_ordered<'a, I: IntoIterator<Item = Cow<'a, str>>>(
        &'a self,
        mut members: impl FnMut(&str) -> I,
        known: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        // The entry count is a capacity hint, not a bound: a `#tag`
        // can expand past it and duplicates/removals can leave fewer
        // uniques, but sizing for the entries avoids rehashing the
        // common direct-entry tag as it grows from empty.
        let mut positions = HashMap::with_capacity(self.0.len());
        let mut next_position = 0;
        for Entry {
            id: entry, remove, ..
        } in &self.0
        {
            let mut apply = |id: Cow<'a, str>| {
                if *remove {
                    positions.remove(id.as_ref());
                } else if let std::collections::hash_map::Entry::Vacant(slot) = positions.entry(id)
                {
                    slot.insert(next_position);
                    next_position += 1;
                }
            };
            if let Some(tag) = entry.strip_prefix('#') {
                members(tag).into_iter().for_each(apply);
            } else if known(entry) {
                apply(Cow::Borrowed(entry));
            }
        }
        // Removed positions stay empty. Re-adding a value gives it a new position.
        let built_len = positions.len();
        let mut ordered = vec![None; next_position];
        for (id, position) in positions {
            ordered[position] = Some(id.into_owned());
        }
        // `flatten` reports a zero lower size hint (an inner iterator
        // may be empty), so collecting straight from it would grow the
        // result by reallocation; the surviving count is already exact.
        let mut built = Vec::with_capacity(built_len);
        built.extend(ordered.into_iter().flatten());
        built
    }
}

/// Every loose `.json` tag file of `kind` across every namespace under
/// `root/data/<ns>/tags/<kind>` (including nested paths), in sorted path order.
pub fn paths(root: &Path, kind: &str) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let data_dir = root.join("data");
    if data_dir.is_dir() {
        for namespace in crate::json_folder::namespaces(&data_dir) {
            let dir = data_dir.join(namespace).join("tags").join(kind);
            if dir.is_dir() {
                out.extend(
                    crate::json_folder::list(&dir)?
                        .into_iter()
                        .map(|(_, path)| path),
                );
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Load and resolve every tag file of `kind` (`"fluid"`, `"block"`, ...) across
/// every namespace under `root/data/<ns>/tags/<kind>`, including nested paths
/// and prepared `horizon-data.bin` entries. Unreadable or malformed tag files
/// are logged and skipped instead of aborting the load (`TagLoader.load`).
pub fn load(
    root: &Path,
    kind: &str,
    known: impl Fn(&str) -> bool,
) -> io::Result<HashMap<String, Vec<String>>> {
    let mut raw: HashMap<String, TagLayers> = HashMap::new();
    for namespace in crate::json_folder::namespaces(&root.join("data")) {
        let dir = root.join("data").join(&namespace).join("tags").join(kind);
        let folder = match crate::json_folder::read(&dir) {
            Ok(folder) => folder,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for file in &folder.files {
            // The tag exists even when its only file is unreadable,
            // malformed, or refused by the codec: `TagLoader.load` puts
            // the (still empty) entry list for every resource it found,
            // so the tag builds empty and a tag requiring it builds too,
            // as the other readers here get from `from_file` on a refused
            // file. Only the file's entries are skipped; in particular a
            // refused `replace` clears nothing below it.
            let slot = raw
                .entry(format!("{namespace}:{}", file.name))
                .or_default();
            let bytes = match file.bytes() {
                Ok(bytes) => bytes,
                Err(e) => {
                    log::warn!(
                        "Horizon: skipping unreadable {kind} tag {namespace}:{}: {e}",
                        file.name
                    );
                    continue;
                }
            };
            // Through the one JSON owner, not raw `serde_json`: a tag
            // file saved by a Windows/Android editor may carry a UTF-8
            // BOM, which `json_file::parse` strips (as the other pack
            // readers here do) instead of this load logging the file
            // malformed and publishing its tag empty.
            let v: Value = match crate::json_file::parse(&file.path, bytes) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!(
                        "Horizon: skipping malformed {kind} tag {namespace}:{}: {e}",
                        file.name
                    );
                    continue;
                }
            };
            let Some(decoded) = decode_file(&v) else {
                log::warn!(
                    "Horizon: skipping malformed {kind} tag {namespace}:{}",
                    file.name
                );
                continue;
            };
            slot.apply(decoded);
        }
    }
    Ok(TagLayers::resolve_all(raw, known))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn one_file_adds_and_removes_the_same_entry_and_remove_objects_apply_in_order() {
        let things = TagLayers::from_file(&json!({
            "values": [
                "minecraft:stone",
                {"id": "minecraft:stone", "remove": true},
                "minecraft:dirt",
                {"id": "minecraft:gravel", "remove": true, "required": false}
            ]
        }));
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:dirt"]);
    }

    #[test]
    fn removals_apply_in_layer_order_and_replace_drops_them() {
        let mut things =
            TagLayers::from_file(&json!({"values": ["minecraft:stone", "minecraft:dirt"]}));
        things.push(&json!({"values": [], "remove": ["minecraft:dirt", "#test:other"]}));
        let other =
            TagLayers::from_file(&json!({"values": [{"id": "minecraft:sand", "required": false}]}));
        let tags = HashMap::from([("test:other", other.clone())]);
        let members = |tag: &str| {
            tags.get(tag)
                .map(|t| t.build(|_| Vec::new()))
                .unwrap_or_default()
        };
        things.push(&json!({"values": ["minecraft:sand", "minecraft:gravel"]}));
        // The sand the removal of `#test:other` took out is added back above it.
        assert_eq!(
            things.build(members),
            ["minecraft:stone", "minecraft:sand", "minecraft:gravel"]
        );
        let mut removed = things.clone();
        removed.push(&json!({"values": [], "remove": ["#test:other", "minecraft:missing"]}));
        assert_eq!(
            removed.build(members),
            ["minecraft:stone", "minecraft:gravel"]
        );
        assert_eq!(
            removed.tags().collect::<Vec<_>>(),
            ["test:other", "test:other"]
        );
        things.push(&json!({"replace": true, "values": ["minecraft:dirt"]}));
        assert_eq!(things.build(members), ["minecraft:dirt"]);
    }

    #[test]
    fn bare_and_empty_namespace_ids_name_the_minecraft_entry() {
        let things = TagLayers::from_file(&json!({
            "values": ["stone", ":dirt", "#logs", "#:planks", "test:gravel"],
            "remove": [":stone"]
        }));
        assert_eq!(
            things.tags().collect::<Vec<_>>(),
            ["minecraft:logs", "minecraft:planks"]
        );
        assert_eq!(
            things.build(|tag| match tag {
                "minecraft:logs" => vec!["minecraft:oak_log".to_owned()],
                "minecraft:planks" => vec!["minecraft:oak_planks".to_owned()],
                _ => Vec::new(),
            }),
            [
                "minecraft:dirt",
                "minecraft:oak_log",
                "minecraft:oak_planks",
                "test:gravel"
            ]
        );
    }

    #[test]
    fn canonical_id_matches_identifier_parse_on_boundary_spellings() {
        // The borrowed-parts assembly must agree with the owned
        // `Identifier::try_parse` it replaced on every boundary, the
        // `#` kept: a missing/empty namespace defaults, and the empty
        // text is `minecraft:` (an empty path is valid) while a
        // trailing `:` is refused -- that asymmetry is `parse`'s, and
        // the faster path must not "fix" either side of it.
        for (id, expected) in [
            ("", "minecraft:"),
            ("#", "#minecraft:"),
            ("stone", "minecraft:stone"),
            (":stone", "minecraft:stone"),
            ("minecraft:stone", "minecraft:stone"),
            ("#logs", "#minecraft:logs"),
            ("#:logs", "#minecraft:logs"),
            ("#minecraft:logs", "#minecraft:logs"),
            ("test:dir/stone", "test:dir/stone"),
            ("../diamond", "minecraft:../diamond"),
        ] {
            assert_eq!(canonical_id(id).as_deref(), Some(expected), "{id}");
        }
        for id in [
            ":",
            "#:",
            "minecraft:",
            "#minecraft:",
            "a:b:c",
            "#a:b:c",
            "..:x",
            "Diamond",
            "#Diamond",
            "Not An Id",
            "##logs",
        ] {
            assert_eq!(canonical_id(id), None, "{id}");
        }
    }

    #[test]
    fn a_refused_file_changes_nothing_below_it() {
        let mut things = TagLayers::from_file(&json!({"values": ["minecraft:stone"]}));
        for refused in [
            // A `replace` the codec refuses must not clear the lower layer.
            json!({"replace": true, "values": ["minecraft:dirt", "Not An Id"]}),
            json!({"replace": "yes", "values": ["minecraft:dirt"]}),
            json!({"values": "minecraft:dirt"}),
            json!({"remove": ["minecraft:stone"]}),
            json!({"values": [{"id": "minecraft:dirt", "required": "no"}]}),
            json!({"values": [{"id": "minecraft:dirt", "remove": 1}]}),
            // A non-boolean `remove` inside the `remove` list itself is
            // refused too: it must not remove the entry below it.
            json!({"values": [], "remove": [{"id": "minecraft:stone", "remove": "yes"}]}),
            json!({"values": [42]}),
            json!(["minecraft:dirt"]),
        ] {
            things.push(&refused);
            assert_eq!(things.build(|_| Vec::new()), ["minecraft:stone"], "{refused}");
        }
    }

    #[test]
    fn a_refused_or_malformed_file_alone_publishes_an_empty_tag() {
        let root = std::env::temp_dir().join(format!(
            "velors-tag-layers-refused-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("data/minecraft/tags/fluid");
        std::fs::create_dir_all(&dir).unwrap();
        // Valid JSON the tag codec refuses (no `values` array).
        std::fs::write(dir.join("broken.json"), r#"{"replace":true}"#).unwrap();
        std::fs::write(
            dir.join("needs.json"),
            r##"{"values":["#minecraft:broken","minecraft:water"]}"##,
        )
        .unwrap();
        std::fs::write(dir.join("malformed.json"), "{not json").unwrap();
        std::fs::write(dir.join("good.json"), r#"{"values":["minecraft:water"]}"#).unwrap();
        let resolved = load(&root, "fluid", |_| true).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        // The resources exist, so their tags build empty (as in
        // `TagLoader.load`) and a tag requiring one still builds.
        assert_eq!(resolved["minecraft:broken"], Vec::<String>::new());
        assert_eq!(resolved["minecraft:malformed"], Vec::<String>::new());
        assert_eq!(resolved["minecraft:needs"], ["minecraft:water"]);
        assert_eq!(resolved["minecraft:good"], ["minecraft:water"]);
    }

    #[test]
    fn a_bom_tag_file_loads_its_entries_instead_of_publishing_empty() {
        let root = std::env::temp_dir().join(format!(
            "velors-tag-layers-bom-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("data/minecraft/tags/fluid");
        std::fs::create_dir_all(&dir).unwrap();
        // A UTF-8 BOM, as a Windows/Android editor writes it, is not
        // part of the JSON document: the file's entries load, and a tag
        // requiring it sees them, instead of the tag publishing empty.
        std::fs::write(
            dir.join("bom.json"),
            "\u{feff}{\"values\":[\"minecraft:lava\"]}",
        )
        .unwrap();
        std::fs::write(
            dir.join("needs.json"),
            r##"{"values":["#minecraft:bom","minecraft:water"]}"##,
        )
        .unwrap();
        let resolved = load(&root, "fluid", |_| true).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(resolved["minecraft:bom"], ["minecraft:lava"]);
        assert_eq!(
            resolved["minecraft:needs"],
            ["minecraft:lava", "minecraft:water"]
        );
    }

    #[test]
    fn string_entries_take_remove_from_their_list_and_stay_required() {
        // The string fast path in `decode_entry`: a bare id has no
        // flags to read, so `remove` comes from the list it sits in
        // and `required` stays true, while an object entry beside it
        // still has its flags decoded (and refused when non-boolean).
        let mut things = TagLayers::from_file(&json!({
            "values": ["minecraft:stone", {"id": "minecraft:dirt", "required": false}],
            "remove": ["minecraft:stone"]
        }));
        let flags: Vec<(&str, bool, bool)> = things
            .0
            .iter()
            .map(|entry| (entry.id.as_str(), entry.remove, entry.required))
            .collect();
        assert_eq!(
            flags,
            [
                ("minecraft:stone", false, true),
                ("minecraft:dirt", false, false),
                ("minecraft:stone", true, true),
            ]
        );
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:dirt"]);
        things.push(&json!({"values": [{"id": "minecraft:gravel", "required": "no"}]}));
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:dirt"]);
    }

    #[test]
    fn build_capacity_hints_keep_order_across_duplicates_removal_and_readd() {
        // Guards the capacity hints in `build_ordered`: the `#tag`
        // expands to more members than there are entries (the hint is
        // not a cap), a duplicate keeps its first position, a removed
        // member leaves a gap, and re-adding it lands at the end.
        let mut things = TagLayers::from_file(&json!({
            "values": ["#test:many", "minecraft:stone"],
            "remove": ["minecraft:dirt"]
        }));
        things.push(&json!({"values": ["minecraft:dirt"]}));
        assert_eq!(
            things.build(|tag| match tag {
                "test:many" => vec![
                    "minecraft:dirt".to_owned(),
                    "minecraft:gravel".to_owned(),
                    "minecraft:stone".to_owned(),
                    "minecraft:sand".to_owned(),
                    "minecraft:gravel".to_owned(),
                ],
                _ => Vec::new(),
            }),
            ["minecraft:gravel", "minecraft:stone", "minecraft:sand", "minecraft:dirt"]
        );
    }

    #[test]
    fn apply_steals_the_decoded_allocation_only_when_nothing_survives() {
        // Guards the allocation steal in `apply`: the first file
        // (empty target), a `replace` over live layers, and a push
        // after a `replace` emptied the tag all take the decoded
        // entries as-is, while a plain push over live layers still
        // appends instead of overwriting them.
        let mut things = TagLayers::from_file(&json!({"values": ["minecraft:stone"]}));
        things.push(&json!({"values": ["minecraft:dirt"]}));
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:stone", "minecraft:dirt"]);
        things.push(&json!({"replace": true, "values": ["minecraft:sand"]}));
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:sand"]);
        things.push(&json!({"replace": true, "values": []}));
        assert_eq!(things.build(|_| Vec::new()), Vec::<String>::new());
        things.push(&json!({"values": ["minecraft:gravel"], "remove": ["minecraft:gravel"]}));
        assert_eq!(things.build(|_| Vec::new()), Vec::<String>::new());
        things.push(&json!({"values": ["minecraft:gravel"]}));
        assert_eq!(things.build(|_| Vec::new()), ["minecraft:gravel"]);
    }

    #[test]
    fn work_budget_restores_the_outer_limit_after_nesting_and_panics() {
        work_budget::with_limit(2, || {
            // A nested blown budget panics without clearing the outer one.
            assert!(std::panic::catch_unwind(|| {
                work_budget::with_limit(0, work_budget::check_step)
            })
            .is_err());
            work_budget::check_step();
            work_budget::check_step();
            assert!(std::panic::catch_unwind(work_budget::check_step).is_err());
        });
        // No budget leaks past the outermost limit.
        work_budget::check_step();
    }
}
