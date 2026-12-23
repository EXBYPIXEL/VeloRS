//! Load-owned holder-set binding for enchantment definitions.
//! Sole production caller is `Enchantments::load_with` in the
//! parent module; no gameplay or registry-sync code calls it
//! directly, so it is live only through that load path.
use serde_json::Value;
use std::{collections::HashMap, path::Path};

/// Complete ordered registry and tag snapshots for enchantment holder-set fields.
pub struct HolderSetBinding {
    items: Vec<String>,
    enchantments: Vec<String>,
    item_tags: HashMap<String, Vec<String>>,
    enchantment_tags: HashMap<String, Vec<String>>,
}
impl HolderSetBinding {
    /// Capture the same item universe used by `Items::load`, including mod defaults.
    pub fn load(
        root: &Path,
        overlay: &horizon_world::loot::PackOverlay,
        defaults: &horizon_world::item_defaults::ItemDefaults,
        enchantments: Vec<String>,
    ) -> crate::Result<Self> {
        // Universes publish in the same canonical spelling `entry` and
        // tag members resolve to: a Bedrock catalog may key an item bare
        // (`stick`) where a definition writes `minecraft:stick`, and
        // `any`/`not` must name that entry once, in the spelling the
        // membership checks compare against.
        let mut items: Vec<String> = defaults
            .entries()
            .keys()
            .map(|id| crate::recipe_sources::qualified(id))
            .filter(|id| !id.is_empty())
            .collect();
        items.sort();
        items.dedup();
        let mut enchantments: Vec<String> = enchantments
            .iter()
            .map(|id| crate::recipe_sources::qualified(id))
            .filter(|id| !id.is_empty())
            .collect();
        enchantments.sort();
        enchantments.dedup();
        let item_tags =
            Self::canonical_tags(crate::items::load_tag_lists(root, "item", overlay)?);
        let enchantment_tags =
            Self::canonical_tags(crate::items::load_tag_lists(root, "enchantment", overlay)?);
        Ok(Self {
            items,
            enchantments,
            item_tags,
            enchantment_tags,
        })
    }
    /// Tag lists keyed by the canonical spelling a reference resolves
    /// to. `load_tag_lists` keys a tag by its folder spelling (a
    /// discovered `TestMod/` namespace, a capitalised file name), but
    /// `bind` looks the reference up qualified (`testmod:ordered`),
    /// so such a tag silently resolved empty while its members and
    /// the universes beside it were already canonical. Two folder
    /// spellings of one tag merge in sorted-key order (the holder-set
    /// resolver dedups members); a key no identifier parses was
    /// unreachable by any qualified lookup and drops.
    fn canonical_tags(tags: HashMap<String, Vec<String>>) -> HashMap<String, Vec<String>> {
        let mut rows: Vec<_> = tags.into_iter().collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for (id, members) in rows {
            let name = crate::recipe_sources::qualified(&id);
            if !name.is_empty() {
                out.entry(name).or_default().extend(members);
            }
        }
        out
    }
    /// Whether a definition needs binding; plain vanilla forms remain untouched.
    pub fn needed(value: &Value) -> bool {
        ["supported_items", "primary_items", "exclusive_set"]
            .iter()
            .any(|field| value[*field].is_object())
    }
    /// Validate objects once and replace them with ordered resolved IDs before publication.
    pub fn bind(&self, id: &str, value: &mut Value) -> crate::Result<()> {
        for field in ["supported_items", "primary_items", "exclusive_set"] {
            if !value[field].is_object() {
                continue;
            }
            let (registry, ids, tags) = if field == "exclusive_set" {
                ("enchantment", &self.enchantments, &self.enchantment_tags)
            } else {
                ("item", &self.items, &self.item_tags)
            };
            let universe = || ids.clone();
            // Tag members publish canonical too: a Bedrock-authored tag
            // file may list bare ids, and `exclusive_set` membership is
            // an exact compare against the namespaced enchantment id,
            // so a bare member would silently exclude nothing. An
            // unknown-but-valid tag stays empty (loot binding parity:
            // optional pack content), but a name no identifier parses
            // refuses instead of publishing a dead empty set.
            let tag = |tag: &str| {
                let name = crate::recipe_sources::qualified(tag);
                if name.is_empty() {
                    return Err(format!("invalid {registry} tag {tag:?}"));
                }
                Ok(tags
                    .get(&name)
                    .map(|members| {
                        members
                            .iter()
                            .map(|member| crate::recipe_sources::qualified(member))
                            .filter(|member| !member.is_empty())
                            .collect()
                    })
                    .unwrap_or_default())
            };
            let entry = |id: &str| {
                let name = crate::recipe_sources::qualified(id);
                if name.is_empty() {
                    Err(format!("invalid {registry} id {id:?}"))
                } else {
                    Ok(vec![name])
                }
            };
            let lookup = horizon_world::holder_set::StringLookup {
                what: registry,
                ids: Some(&universe),
                tag: &tag,
                entry: &entry,
            };
            let resolved = horizon_world::holder_set::resolve(&value[field], &lookup)
                .map_err(|error| format!("enchantment {id} {field}: {error}"))?;
            value[field] = Value::Array(resolved.into_iter().map(Value::String).collect());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binding() -> HolderSetBinding {
        HolderSetBinding {
            items: vec!["minecraft:stick".into(), "test:tool".into()],
            enchantments: vec!["test:a".into(), "test:b".into(), "test:c".into()],
            item_tags: HashMap::from([(
                "test:ordered".into(),
                vec!["test:tool".into(), "minecraft:stick".into()],
            )]),
            enchantment_tags: HashMap::new(),
        }
    }
    #[test]
    fn complete_universes_and_ordered_tags_are_bound_before_membership() {
        let mut definition = json!({
            "supported_items": {"type": "neoforge:any"},
            "primary_items": {"type": "neoforge:or", "values": ["#test:ordered", "test:tool"]},
            "exclusive_set": {"type": "neoforge:not", "value": "test:a"}
        });
        binding().bind("test:a", &mut definition).unwrap();
        assert_eq!(
            definition["supported_items"],
            json!(["minecraft:stick", "test:tool"])
        );
        assert_eq!(
            definition["primary_items"],
            json!(["test:tool", "minecraft:stick"])
        );
        assert_eq!(definition["exclusive_set"], json!(["test:b", "test:c"]));
        let entry =
            super::super::parse_entry("test:a", &definition, &HashMap::new(), &HashMap::new())
                .unwrap();
        let items = crate::items::Items::for_tests(HashMap::new());
        assert!(super::super::Enchantments::item_in(
            &items,
            &entry.supported,
            "test:tool"
        ));
        assert!(!super::super::Enchantments::item_in(
            &items,
            &entry.supported,
            "test:missing"
        ));
        let mut all = json!({"exclusive_set": {"type": "neoforge:any"}});
        binding().bind("test:a", &mut all).unwrap();
        assert_eq!(all["exclusive_set"], json!(["test:a", "test:b", "test:c"]));
    }
    #[test]
    fn bare_tag_members_publish_canonical_and_collapse_with_namespaced_twins() {
        // A Bedrock-authored tag file lists bare ids; the bound set must
        // still match the namespaced ids membership compares against,
        // and the bare/namespaced twin of one entry publishes once.
        let mut binding = binding();
        binding.enchantment_tags.insert(
            "test:bare".into(),
            vec!["b".into(), "minecraft:b".into(), "test:c".into()],
        );
        let mut definition = json!({
            "exclusive_set": {"type": "neoforge:or", "values": ["#test:bare", "test:a"]}
        });
        binding.bind("test:a", &mut definition).unwrap();
        assert_eq!(
            definition["exclusive_set"],
            json!(["minecraft:b", "test:c", "test:a"])
        );
        let entry =
            super::super::parse_entry("test:a", &definition, &HashMap::new(), &HashMap::new())
                .unwrap();
        assert!(entry.exclusive.contains("test:c"));
    }
    #[test]
    fn folder_spelling_tag_keys_resolve_under_their_canonical_reference() {
        // `load_tag_lists` keys by folder spelling; the qualified
        // reference lookup must still find the tag, and two spellings
        // of one tag merge (sorted-key order) instead of one shadowing
        // the other into a silently empty or partial set.
        let mut binding = binding();
        binding.item_tags = HolderSetBinding::canonical_tags(HashMap::from([
            ("Test:Ordered".into(), vec!["test:tool".into()]),
            ("test:ordered".into(), vec!["minecraft:stick".into()]),
            ("minecraft:other:bad".into(), vec!["test:tool".into()]),
        ]));
        for reference in ["#test:ordered", "#Test:Ordered"] {
            let mut definition = json!({
                "supported_items": {"type": "neoforge:or", "values": [reference]}
            });
            binding.bind("test:a", &mut definition).unwrap();
            assert_eq!(
                definition["supported_items"],
                json!(["test:tool", "minecraft:stick"]),
                "{reference}"
            );
        }
    }
    #[test]
    fn invalid_ids_and_tags_refuse_instead_of_publishing_dead_members() {
        for (definition, needle) in [
            (
                json!({"supported_items": {"type": "neoforge:or", "values": ["minecraft:other:stick"]}}),
                "invalid item id",
            ),
            (
                json!({"exclusive_set": {"type": "neoforge:not", "value": "#minecraft:other:set"}}),
                "invalid enchantment tag",
            ),
        ] {
            let mut definition = definition;
            let error = binding()
                .bind("test:broken", &mut definition)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("test:broken") && error.contains(needle),
                "{error}"
            );
        }
    }
    #[test]
    fn malformed_objects_refuse_with_definition_and_field_before_publication() {
        let mut definition = json!({"supported_items": {"type": "neoforge:or", "values": 42}});
        let error = binding()
            .bind("test:broken", &mut definition)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("test:broken")
                && error.contains("supported_items")
                && error.contains("no values"),
            "{error}"
        );
    }
}
