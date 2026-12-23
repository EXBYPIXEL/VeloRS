//! Pack-overlay merge for loot-adjacent JSON registries (loot tables,
//! item modifiers, enchantments, recipes, predicates, holder sets).
//!
//! Honest scope: despite the file name this is not loot-condition
//! evaluation; it applies the top pack file per id over the resource
//! root and drops entries whose load conditions
//! (`PackOverlay::conditions`) refuse them. Condition evaluation itself
//! lives with the loot rollers / `conditions.rs`.
use super::*;

/// The canonical id `id` names, or `None` when it names no resource:
/// the `recipe_sources::qualified` rule (trim/lowercase, a bare or
/// empty namespace is `minecraft`'s, `Identifier::from_parts` refuses
/// a structurally or charset-invalid id), plus this overlay's leading
/// slashes, which name no folder on either side of the merge.
fn canonical_id(id: &str) -> Option<String> {
    let id = id.trim().trim_start_matches('/').trim().to_ascii_lowercase();
    let (namespace, path) = match id.split_once(':') {
        Some((namespace, path)) => (namespace.trim(), path.trim().trim_start_matches('/')),
        None => ("", id.as_str()),
    };
    if path.is_empty() {
        return None;
    }
    horizon_core::identifier::Identifier::from_parts(namespace, path)
        .ok()
        .map(|id| id.to_string())
}

/// A kind's overlay files over what the resource root provided: the top
/// pack's file for each id replaces the rest (`SimpleJsonResourceReloadListener`
/// sees one resource per id).
///
/// Bedrock harmonization: loot ids are commonly written bare
/// (`chests/simple_dungeon`) while the resource-root map is keyed by the
/// canonical Java/Horizon id (`minecraft:chests/simple_dungeon`), so an
/// overlay id is canonicalized the way the sibling
/// `condition_files`/`recipe_sources`/`damage_type` overlays read it
/// ([`canonical_id`]: trimmed and lower-cased, a bare path or `:path`
/// is `minecraft`'s, leading slashes name no folder) before it
/// replaces the root entry. An id no `Identifier` can hold
/// (`minecraft:`, `a:b:c`, `minecraft:chests/x!`) names no resource,
/// so it selects nothing: kept as written it would leak an entry no
/// canonical lookup can match beside the root entry it meant to
/// replace, and a padded or upper-case spelling
/// (` Minecraft:Chests/X `, as a Windows/Android-authored pack path
/// spells it) would sit beside `minecraft:chests/x` instead of
/// replacing it. Every spelling of that one id (`path`, `:path`,
/// `minecraft:path`, padded/upper-case/slash-led forms) is a
/// duplicate of the same entry and is removed first, whichever spelling
/// the overlay or the root used: a surviving alias would win the exact
/// lookup in `LootTables::get` and shadow the top pack with the stale
/// root file. The top file is still the only candidate: if it is empty
/// or invalid JSON, the id is removed under every spelling rather than
/// falling back to a lower pack or the root, matching the
/// conditional-file behavior pinned by the loot loader tests. When the
/// overlay carries several spellings of one id, the canonical spelling
/// is the winner regardless of slice order, and within one pass (two
/// aliases, or the same canonical key twice) the greatest entry in
/// (raw id, version bytes) order wins, as in the sibling overlays; a
/// UTF-8 BOM on the top file is stripped as the root loader strips it,
/// and an entry with no pack files (or no id) selects nothing rather
/// than deleting the root. A syntactically valid file that is not a
/// definition of its kind ([`is_definition`]) is malformed the same
/// way the sibling `condition_files`/`recipe_sources` overlays and
/// the root enchantment reader treat it: selected but absent, never
/// a bogus entry standing over (or minting defaults in place of) the
/// root file it replaced, and a root entry of that shape is dropped
/// rather than published.
/// Whether `value` is shaped like a definition of `kind` at all:
/// every registry this merge serves (`loot_table`, `enchantment`,
/// `recipe`, `worldgen/biome`, `worldgen/structure`, `instrument`)
/// is an object codec, so `[]`, `"x"`, `7` or `null` is a malformed
/// definition, not one with every field defaulted -- kept, an
/// enchantment `[]` minted a bogus entry (max level/weight 1) and a
/// loot table `[]` stood present-but-empty over the root table,
/// where Horizon's codec parse failure leaves the id absent. The
/// two list codecs keep their list form: an `item_modifier` file is
/// a loot function or a list of them and a `predicate` file a loot
/// condition or a list of them (the shapes the roll engines read,
/// reference string included); a scalar or `null` there is still no
/// definition (a `null` predicate would otherwise hold always).
fn is_definition(kind: &str, value: &Value) -> bool {
    match kind {
        "item_modifier" | "predicate" => {
            matches!(value, Value::Object(_) | Value::Array(_) | Value::String(_))
        }
        _ => value.is_object(),
    }
}

/// Whether `key` is already spelled the way [`canonical_id`] would
/// spell it, so canonicalizing it can only yield `key` itself or
/// `None` (an id no `Identifier` can hold, e.g. `a:b:c`): no padding
/// or upper-case to fold, no leading slash on the id or the path for
/// the trims to strip, and a namespace present so the bare-path
/// `minecraft` default cannot apply. Anything else (`chests/x`,
/// `:chests/x`, `//demo:foo`, ` Minecraft:Chests/X `,
/// `minecraft:/chests/x`) may canonicalize to a different spelling
/// and must go through [`canonical_id`].
fn is_canonical_spelling(key: &str) -> bool {
    let Some((namespace, path)) = key.split_once(':') else {
        return false;
    };
    !namespace.is_empty()
        && !namespace.starts_with('/')
        && !path.starts_with('/')
        && key.bytes().all(|byte| {
            matches!(
                byte,
                b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/' | b':'
            )
        })
}

pub(super) fn overlay_map(overlay: &PackOverlay, kind: &str, out: &mut HashMap<String, Value>) {
    // Alias spellings first, the canonical spelling last, so the
    // canonical winner (or its invalid-file absence) is selected
    // regardless of overlay slice order: an invalid alias top must not
    // delete a valid canonical top merely for coming later in the
    // slice, the same rule the `damage_type` overlay applies. An entry
    // with no versions carries no pack file and selects nothing (it is
    // not an empty top file); an id naming no resource (`minecraft:`,
    // `a:b:c`, `minecraft:chests/x!`, whitespace) likewise: it neither
    // leaks beside the root entry nor deletes it. Both are dropped
    // here, canonicalizing each remaining entry exactly once instead
    // of once per alias/canonical pass as the two-pass loop did.
    let mut entries: Vec<(&str, &Vec<Vec<u8>>, String)> = overlay
        .kind(kind)
        .filter_map(|(id, files)| {
            if files.is_empty() {
                None
            } else {
                canonical_id(id).map(|canonical| (id, files, canonical))
            }
        })
        .collect();
    // Within one pass, two entries can still name one id: two aliases
    // (`chests/x` beside `:chests/x`) or the same canonical key twice.
    // Slice order must not decide which file is selected (the same
    // order-independence the canonical-over-alias passes give), so
    // apply entries in a total order -- raw id, then the version
    // bytes -- and let the greatest entry win deterministically in
    // either slice order, malformed winner included.
    entries.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));
    // Index the root aliases once: canonical id -> its non-canonical
    // root spellings. Removing an id used to `retain`-scan all of
    // `out` and re-canonicalize (allocating) every key for every
    // overlay entry -- O(entries * out) on registries with thousands
    // of root ids. Entries only ever insert the canonical spelling,
    // which can never equal a root alias (an alias differs from its
    // own canonical form), so an exact `remove(canonical)` plus this
    // index removes exactly the spellings the scan did. Only aliases
    // of ids an entry actually targets are indexed (unrelated root
    // aliases are never cloned into the index), and with no
    // applicable entry -- or no root -- the index is not built at
    // all; the root-shape `retain` below still runs either way.
    let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
    if !entries.is_empty() && !out.is_empty() {
        use std::collections::HashSet;
        let targets: HashSet<&str> = entries
            .iter()
            .map(|(_, _, canonical)| canonical.as_str())
            .collect();
        for key in out.keys() {
            // A targeted canonical spelling is not an alias of
            // itself; `remove(canonical)` handles it directly. An
            // untargeted key already in canonical spelling is no
            // alias either -- canonicalizing it yields itself or
            // `None`, never a target -- so the thousands of ready
            // canonical root ids skip the lowercase allocation and
            // identifier parse `canonical_id` would spend on each.
            if targets.contains(key.as_str()) || is_canonical_spelling(key) {
                continue;
            }
            if let Some(canonical) = canonical_id(key) {
                if key != &canonical && targets.contains(canonical.as_str()) {
                    aliases.entry(canonical).or_default().push(key.clone());
                }
            }
        }
    }
    // Only the exact canonical spelling runs in the second pass: a
    // slash-led spelling (`//minecraft:chests/x`, `/demo:foo`) is an
    // alias like the padded/upper-case forms, not the canonical
    // entry -- promoting it let a malformed slash-led top delete a
    // valid bare alias that outranks it in the same-pass order,
    // while the same id padded (` //minecraft:chests/x`) stayed an
    // alias. Partitioning the sorted entries keeps each pass in the
    // same total order the two-pass loop applied.
    let (alias_entries, canonical_entries): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|(id, _, canonical)| *id != canonical.as_str());
    for (_id, files, canonical) in alias_entries.into_iter().chain(canonical_entries) {
        // Remove every spelling of this id, not an enumerated few:
        // a root key is the same entry exactly when it
        // canonicalizes to this id, so bare, `:path`, slash-led
        // (`//chests/x`, `///:chests/x`, `//demo:foo`) and
        // padded/upper-case root keys all go, and none survives
        // to shadow the top pack on an exact lookup. The alias
        // list is taken on first removal: root spellings, once
        // removed, are never re-inserted (entries insert only the
        // canonical spelling, removed exactly above), so a later
        // duplicate entry for this id need not re-scan them.
        let mut remove_id = |out: &mut HashMap<String, Value>| {
            out.remove(canonical.as_str());
            if let Some(spellings) = aliases.remove(canonical.as_str()) {
                for spelling in &spellings {
                    out.remove(spelling.as_str());
                }
            }
        };
        // A pack file authored on Windows/Android may carry a UTF-8
        // BOM, which `serde_json` rejects; the resource-root loader
        // strips it, so the top pack file is read the same way
        // instead of counting as invalid and deleting the id.
        let top = PackOverlay::top(files);
        let top = top.strip_prefix(b"\xef\xbb\xbf").unwrap_or(top);
        match serde_json::from_slice::<Value>(top) {
            // A valid-JSON non-definition is the selected file
            // failing its codec: absent under every spelling,
            // with no lower-pack or root fallback, exactly as
            // unparseable JSON above.
            Ok(value) if is_definition(kind, &value) => {
                remove_id(out);
                out.insert(canonical, value);
            }
            _ => remove_id(out),
        }
    }
    // The root side is held to the same shape: a non-definition the
    // root loader read in is dropped, not published beside the
    // definitions (the load conditions below cannot refuse it --
    // a scalar carries no condition fields to fail).
    out.retain(|id, value| {
        is_definition(kind, value) && overlay.conditions.allows_id(value, kind, id)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlay(files: &[(String, Vec<Vec<u8>>)]) -> PackOverlay<'_> {
        PackOverlay::new(files)
    }

    #[test]
    fn top_pack_replaces_root_and_bare_bedrock_id_is_canonicalized() {
        let files = vec![(
            "loot_table/chests/simple_dungeon".to_owned(),
            vec![
                br#"{"pools":[{"rolls":1}]}"#.to_vec(),
                br#"{"pools":[{"rolls":2}]}"#.to_vec(),
            ],
        )];
        let mut out = HashMap::from([
            (
                "minecraft:chests/simple_dungeon".to_owned(),
                serde_json::json!({"pools": []}),
            ),
            (
                "chests/simple_dungeon".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out.get("minecraft:chests/simple_dungeon"),
            Some(&serde_json::json!({"pools": [{"rolls": 2}]}))
        );
        assert!(!out.contains_key("chests/simple_dungeon"));
    }

    #[test]
    fn every_spelling_of_a_minecraft_id_is_one_entry() {
        // A canonical overlay id replaces the root under its bare and
        // `:path` spellings too, and a `:path` overlay id is stored
        // canonical: no alias survives to shadow the top pack on an
        // exact lookup.
        let files = vec![
            (
                "loot_table/minecraft:chests/simple_dungeon".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/:entities/zombie".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/broken".to_owned(),
                vec![b"not json".to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            (
                "chests/simple_dungeon".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                ":chests/simple_dungeon".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                "entities/zombie".to_owned(),
                serde_json::json!({"pools": [{"rolls": 97}]}),
            ),
            (
                "chests/broken".to_owned(),
                serde_json::json!({"pools": [{"rolls": 96}]}),
            ),
            (
                ":chests/broken".to_owned(),
                serde_json::json!({"pools": [{"rolls": 95}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "minecraft:chests/simple_dungeon".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                ),
                (
                    "minecraft:entities/zombie".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 3}]}),
                ),
            ])
        );
    }

    #[test]
    fn invalid_or_conditional_top_pack_has_no_lower_or_root_fallback() {
        let files = vec![
            (
                "loot_table/demo:invalid".to_owned(),
                vec![br#"{"pools":[]}"#.to_vec(), b"not json".to_vec()],
            ),
            (
                "loot_table/demo:conditional".to_owned(),
                vec![
                    br#"{"pools":[]}"#.to_vec(),
                    br#"{"neoforge:conditions":[{"type":"unsupported"}],"pools":[]}"#.to_vec(),
                ],
            ),
            (
                "recipe/demo:invalid".to_owned(),
                vec![br#"{"type":"minecraft:crafting_shapeless"}"#.to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            ("demo:invalid".to_owned(), serde_json::json!({"pools": []})),
            (
                "demo:conditional".to_owned(),
                serde_json::json!({"pools": []}),
            ),
            (
                "demo:root_conditional".to_owned(),
                serde_json::json!({
                    "neoforge:conditions": [{"type": "unsupported"}],
                    "pools": []
                }),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert!(!out.contains_key("demo:invalid"));
        assert!(!out.contains_key("demo:conditional"));
        assert!(!out.contains_key("demo:root_conditional"));
        assert!(!out.contains_key("recipe/demo:invalid"));
    }

    #[test]
    fn canonical_spelling_wins_regardless_of_overlay_order() {
        // The canonical top is authoritative whichever spelling the
        // slice lists first: a later invalid alias must not delete a
        // valid canonical top, and an invalid canonical top leaves no
        // alias fallback.
        for files in [
            vec![
                (
                    "loot_table/chests/x".to_owned(),
                    vec![b"not json".to_vec()],
                ),
                (
                    "loot_table/minecraft:chests/x".to_owned(),
                    vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
                ),
            ],
            vec![
                (
                    "loot_table/minecraft:chests/x".to_owned(),
                    vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
                ),
                (
                    "loot_table/chests/x".to_owned(),
                    vec![b"not json".to_vec()],
                ),
            ],
        ] {
            let mut out = HashMap::from([(
                "/chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            )]);
            overlay_map(&overlay(&files), "loot_table", &mut out);
            assert_eq!(
                out,
                HashMap::from([(
                    "minecraft:chests/x".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                )])
            );
        }
        let files = vec![
            (
                "loot_table/chests/y".to_owned(),
                vec![br#"{"pools":[{"rolls":1}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/y".to_owned(),
                vec![b"not json".to_vec()],
            ),
        ];
        let mut out = HashMap::new();
        overlay_map(&overlay(&files), "loot_table", &mut out);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn bom_top_pack_loads_and_empty_entry_selects_nothing() {
        // A BOM'd top file is the pack's table, not an invalid file
        // deleting the id; an entry with no versions and an id naming
        // no resource leave the root standing.
        let files = vec![
            (
                "loot_table/minecraft:chests/bom".to_owned(),
                vec![b"\xef\xbb\xbf{\"pools\":[{\"rolls\":4}]}".to_vec()],
            ),
            ("loot_table/minecraft:chests/kept".to_owned(), Vec::new()),
            ("loot_table/".to_owned(), vec![br#"{"pools":[]}"#.to_vec()]),
        ];
        let mut out = HashMap::from([(
            "minecraft:chests/kept".to_owned(),
            serde_json::json!({"pools": [{"rolls": 7}]}),
        )]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "minecraft:chests/bom".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 4}]}),
                ),
                (
                    "minecraft:chests/kept".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 7}]}),
                ),
            ])
        );
    }

    #[test]
    fn repeated_leading_slashes_are_the_same_alias() {
        // The overlay side trims however many leading slashes an id
        // carries, so root keys led by repeated slashes are aliases of
        // the same entry: none survives a valid top pack, an invalid
        // top removes them too, and an unrelated slash-led id stands.
        let files = vec![
            (
                "loot_table/minecraft:chests/x".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/demo:foo".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/broken".to_owned(),
                vec![b"not json".to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            (
                "//chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                "///:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                "//minecraft:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 97}]}),
            ),
            (
                "//demo:foo".to_owned(),
                serde_json::json!({"pools": [{"rolls": 96}]}),
            ),
            (
                "//chests/broken".to_owned(),
                serde_json::json!({"pools": [{"rolls": 95}]}),
            ),
            (
                "//minecraft:chests/other".to_owned(),
                serde_json::json!({"pools": [{"rolls": 1}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "minecraft:chests/x".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                ),
                (
                    "demo:foo".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 3}]}),
                ),
                (
                    "//minecraft:chests/other".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 1}]}),
                ),
            ])
        );
    }

    #[test]
    fn same_pass_winner_does_not_depend_on_slice_order() {
        // Two aliases of one id (bare valid beside empty-namespace
        // malformed) and the same canonical key twice: whichever order
        // the overlay slice lists them in, the same entry must be
        // selected, instead of the last-listed alias/duplicate winning
        // by accident (and a malformed alias deleting the valid one
        // merely for coming later).
        let files: Vec<(String, Vec<Vec<u8>>)> = vec![
            (
                "loot_table/chests/entry".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/:chests/entry".to_owned(),
                vec![b"not json".to_vec()],
            ),
            (
                "loot_table/minecraft:chests/both".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/both".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
        ];
        let mut reversed = files.clone();
        reversed.reverse();
        // The greatest entry in (raw id, version bytes) order wins
        // each id: bare `chests/entry` over `:chests/entry`, and the
        // `rolls: 3` bytes over `rolls: 2`.
        let expected = HashMap::from([
            (
                "minecraft:chests/entry".to_owned(),
                serde_json::json!({"pools": [{"rolls": 2}]}),
            ),
            (
                "minecraft:chests/both".to_owned(),
                serde_json::json!({"pools": [{"rolls": 3}]}),
            ),
        ]);
        for files in [&files, &reversed] {
            let mut out = HashMap::from([
                (
                    "minecraft:chests/entry".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 99}]}),
                ),
                (
                    "minecraft:chests/both".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 98}]}),
                ),
            ]);
            overlay_map(&overlay(files), "loot_table", &mut out);
            assert_eq!(out, expected, "slice order decided the winner");
        }
    }

    #[test]
    fn padded_upper_ids_replace_and_invalid_ids_select_nothing() {
        // A padded/upper-case overlay id names the canonical entry:
        // it replaces the root under every spelling instead of
        // sitting beside it. Structurally or charset-invalid ids
        // name no resource, so even a valid top file under one
        // neither leaks an unreachable entry nor deletes the root.
        let mut files = vec![(
            "loot_table/ Minecraft:Chests/X ".to_owned(),
            vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
        )];
        for invalid in [
            "minecraft:",
            "a:b:c",
            "minecraft:chests/x!",
            "mine$craft:chests/x",
            "..:chests/x",
            "   ",
        ] {
            files.push((
                format!("loot_table/{invalid}"),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ));
        }
        let mut out = HashMap::from([
            (
                "minecraft:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                " Minecraft:Chests/X ".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                "chests/kept".to_owned(),
                serde_json::json!({"pools": [{"rolls": 7}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "minecraft:chests/x".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                ),
                (
                    "chests/kept".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 7}]}),
                ),
            ])
        );

        // The exact canonical spelling still beats a folded alias in
        // either slice order, malformed canonical included: the
        // alias pass runs first, so no alias fallback survives.
        for files in [
            vec![
                (
                    "loot_table/ Minecraft:Chests/Y ".to_owned(),
                    vec![br#"{"pools":[{"rolls":1}]}"#.to_vec()],
                ),
                (
                    "loot_table/minecraft:chests/y".to_owned(),
                    vec![b"not json".to_vec()],
                ),
            ],
            vec![
                (
                    "loot_table/minecraft:chests/y".to_owned(),
                    vec![b"not json".to_vec()],
                ),
                (
                    "loot_table/ Minecraft:Chests/Y ".to_owned(),
                    vec![br#"{"pools":[{"rolls":1}]}"#.to_vec()],
                ),
            ],
        ] {
            let mut out = HashMap::new();
            overlay_map(&overlay(&files), "loot_table", &mut out);
            assert!(out.is_empty(), "{out:?}");
        }
    }

    #[test]
    fn non_definition_top_and_root_are_absent_but_list_kinds_keep_lists() {
        // Object-codec kinds: a valid-JSON non-object top file is a
        // malformed definition -- selected but absent under every
        // spelling, no root fallback -- and a non-object root entry
        // is dropped, not published (an enchantment `[]` must not
        // mint a defaulted entry).
        let tops: [&[u8]; 5] = [b"[]", b"\"x\"", b"7", b"null", b"true"];
        for top in tops {
            let files = vec![(
                "enchantment/minecraft:sharpness".to_owned(),
                vec![top.to_vec()],
            )];
            let mut out = HashMap::from([
                (
                    "minecraft:sharpness".to_owned(),
                    serde_json::json!({"max_level": 5}),
                ),
                ("sharpness".to_owned(), serde_json::json!({"max_level": 4})),
                ("minecraft:bogus".to_owned(), serde_json::json!([])),
                (
                    "minecraft:kept".to_owned(),
                    serde_json::json!({"max_level": 1}),
                ),
            ]);
            overlay_map(&overlay(&files), "enchantment", &mut out);
            assert_eq!(
                out,
                HashMap::from([(
                    "minecraft:kept".to_owned(),
                    serde_json::json!({"max_level": 1}),
                )]),
                "top {top:?}"
            );
        }
        // The list codecs keep their list (and reference) form; a
        // scalar/`null` top there is still no definition.
        for kind in ["item_modifier", "predicate"] {
            let files = vec![
                (
                    format!("{kind}/minecraft:list"),
                    vec![br#"[{"type":"minecraft:set_count"}]"#.to_vec()],
                ),
                (format!("{kind}/minecraft:scalar"), vec![b"7".to_vec()]),
                (format!("{kind}/minecraft:null"), vec![b"null".to_vec()]),
            ];
            let mut out = HashMap::from([
                (
                    "minecraft:scalar".to_owned(),
                    serde_json::json!({"type": "minecraft:set_count"}),
                ),
                (
                    "minecraft:null".to_owned(),
                    serde_json::json!({"condition": "minecraft:random_chance"}),
                ),
                ("minecraft:root_scalar".to_owned(), serde_json::json!(7)),
            ]);
            overlay_map(&overlay(&files), kind, &mut out);
            assert_eq!(
                out,
                HashMap::from([(
                    "minecraft:list".to_owned(),
                    serde_json::json!([{"type": "minecraft:set_count"}]),
                )]),
                "{kind}"
            );
        }
    }

    #[test]
    fn alias_index_removes_root_spellings_and_inserted_canonical() {
        // Regression for the one-time alias index replacing the
        // per-entry full scan: an alias-pass entry inserts the
        // canonical spelling, then the malformed canonical top must
        // remove that inserted entry AND every root alias spelling,
        // while unrelated aliases and ids naming no resource stand.
        let files = vec![
            (
                "loot_table/chests/x".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/x".to_owned(),
                vec![b"not json".to_vec()],
            ),
            (
                "loot_table/demo:kept".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            (
                "chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                ":chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                "//Minecraft:Chests/X".to_owned(),
                serde_json::json!({"pools": [{"rolls": 97}]}),
            ),
            (
                "minecraft:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 96}]}),
            ),
            (
                "//demo:kept".to_owned(),
                serde_json::json!({"pools": [{"rolls": 95}]}),
            ),
            (
                "chests/other".to_owned(),
                serde_json::json!({"pools": [{"rolls": 1}]}),
            ),
            (
                "not a resource!".to_owned(),
                serde_json::json!({"pools": [{"rolls": 5}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "demo:kept".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 3}]}),
                ),
                (
                    "chests/other".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 1}]}),
                ),
                (
                    "not a resource!".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 5}]}),
                ),
            ])
        );
    }

    #[test]
    fn slash_led_spelling_is_an_alias_not_the_canonical_entry() {
        // Regression: `//minecraft:chests/x` used to run in the
        // canonical pass (its slashes were trimmed before comparing),
        // so a malformed slash-led top deleted the valid bare alias
        // even though both are aliases and the bare spelling is the
        // greatest in the same-pass (raw id, bytes) order. A
        // slash-led spelling alone still loads under the canonical
        // id, and the exact canonical spelling still beats it.
        for files in [
            vec![
                (
                    "loot_table/chests/x".to_owned(),
                    vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
                ),
                (
                    "loot_table///minecraft:chests/x".to_owned(),
                    vec![b"not json".to_vec()],
                ),
            ],
            vec![
                (
                    "loot_table///minecraft:chests/x".to_owned(),
                    vec![b"not json".to_vec()],
                ),
                (
                    "loot_table/chests/x".to_owned(),
                    vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
                ),
            ],
        ] {
            let mut out = HashMap::from([(
                "minecraft:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            )]);
            overlay_map(&overlay(&files), "loot_table", &mut out);
            assert_eq!(
                out,
                HashMap::from([(
                    "minecraft:chests/x".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                )])
            );
        }
        // Slash-led alone loads canonical; exact canonical malformed
        // beside a valid slash-led alias leaves no fallback.
        let files = vec![(
            "loot_table//demo:foo".to_owned(),
            vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
        )];
        let mut out = HashMap::new();
        overlay_map(&overlay(&files), "loot_table", &mut out);
        assert_eq!(
            out,
            HashMap::from([(
                "demo:foo".to_owned(),
                serde_json::json!({"pools": [{"rolls": 3}]}),
            )])
        );
        let files = vec![
            (
                "loot_table//demo:foo".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
            (
                "loot_table/demo:foo".to_owned(),
                vec![b"not json".to_vec()],
            ),
        ];
        let mut out = HashMap::new();
        overlay_map(&overlay(&files), "loot_table", &mut out);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn no_applicable_entry_leaves_root_but_shape_retain_still_runs() {
        // Entries that select nothing (no versions, an id naming no
        // resource, another kind entirely) are dropped before the
        // alias index is built, so no root spelling is removed --
        // but the root-shape retain after the (skipped) merge must
        // still drop a non-definition root entry.
        let files = vec![
            ("loot_table/minecraft:chests/kept".to_owned(), Vec::new()),
            (
                "loot_table/minecraft:chests/x!".to_owned(),
                vec![br#"{"pools":[{"rolls":3}]}"#.to_vec()],
            ),
            (
                "recipe/minecraft:chests/kept".to_owned(),
                vec![br#"{"pools":[{"rolls":4}]}"#.to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            (
                "chests/kept".to_owned(),
                serde_json::json!({"pools": [{"rolls": 7}]}),
            ),
            (
                "minecraft:chests/kept".to_owned(),
                serde_json::json!({"pools": [{"rolls": 8}]}),
            ),
            ("minecraft:bogus".to_owned(), serde_json::json!([])),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "chests/kept".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 7}]}),
                ),
                (
                    "minecraft:chests/kept".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 8}]}),
                ),
            ])
        );
    }

    #[test]
    fn repeated_removal_of_one_id_keeps_unrelated_alias() {
        // The alias list is taken on first removal: a valid alias
        // inserts the canonical entry, then two malformed canonical
        // duplicates (the greatest in same-pass order last) remove
        // it and every root spelling, and the second removal --
        // with the alias list already taken -- neither resurrects
        // the id nor touches an unrelated root alias, which the
        // target-restricted index never held.
        let files = vec![
            (
                "loot_table/chests/x".to_owned(),
                vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
            ),
            (
                "loot_table/minecraft:chests/x".to_owned(),
                vec![b"not json".to_vec()],
            ),
            (
                "loot_table/minecraft:chests/x".to_owned(),
                vec![b"zzz".to_vec()],
            ),
        ];
        let mut out = HashMap::from([
            (
                "chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                "//minecraft:chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                "chests/other".to_owned(),
                serde_json::json!({"pools": [{"rolls": 1}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([(
                "chests/other".to_owned(),
                serde_json::json!({"pools": [{"rolls": 1}]}),
            )])
        );
    }

    #[test]
    fn canonical_spelling_fast_path_skips_only_non_aliases() {
        // The alias index skips canonicalizing a root key already in
        // canonical spelling: that is sound only where
        // `canonical_id` can yield the key itself or `None`, never a
        // different spelling. Pin both sides of the boundary.
        for key in ["minecraft:chests/x", "demo:bar/baz-1.2_x", "a:b:c", "minecraft:"] {
            assert!(is_canonical_spelling(key), "{key}");
            assert!(
                canonical_id(key).map_or(true, |canonical| canonical == key),
                "{key}"
            );
        }
        for key in [
            "chests/x",
            ":chests/x",
            "//demo:foo",
            "/:chests/x",
            " Minecraft:Chests/X ",
            "minecraft:/chests/x",
            "minecraft:chests/x ",
        ] {
            assert!(!is_canonical_spelling(key), "{key}");
        }

        // Behavior through the merge: untargeted canonical root ids
        // (and canonical-shaped ids naming no resource) stand, while
        // every alias spelling of the targeted id is still removed.
        let files = vec![(
            "loot_table/minecraft:chests/x".to_owned(),
            vec![br#"{"pools":[{"rolls":2}]}"#.to_vec()],
        )];
        let mut out = HashMap::from([
            (
                "minecraft:chests/other".to_owned(),
                serde_json::json!({"pools": [{"rolls": 1}]}),
            ),
            ("a:b:c".to_owned(), serde_json::json!({"pools": [{"rolls": 5}]})),
            (
                "chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 99}]}),
            ),
            (
                "minecraft:/chests/x".to_owned(),
                serde_json::json!({"pools": [{"rolls": 98}]}),
            ),
            (
                " Minecraft:Chests/X ".to_owned(),
                serde_json::json!({"pools": [{"rolls": 97}]}),
            ),
        ]);

        overlay_map(&overlay(&files), "loot_table", &mut out);

        assert_eq!(
            out,
            HashMap::from([
                (
                    "minecraft:chests/x".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 2}]}),
                ),
                (
                    "minecraft:chests/other".to_owned(),
                    serde_json::json!({"pools": [{"rolls": 1}]}),
                ),
                ("a:b:c".to_owned(), serde_json::json!({"pools": [{"rolls": 5}]})),
            ])
        );
    }
}
