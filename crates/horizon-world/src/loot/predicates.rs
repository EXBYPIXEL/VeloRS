//! `Registries.PREDICATE`: the reloadable registry a loot condition's string
//! form names (`LootItemCondition.CODEC`, a `RegistryFileCodec` over the
//! predicate registry), read from `data/<ns>/predicate/` of the resource root
//! and the packs over it. A pack replaces a built-in predicate
//! (`minecraft:tool/can_silk_touch`) or adds its own, and block tables, item
//! modifiers and entity tables all reference those ids.
use super::{PackOverlay, load_kind, overlay_map};
use serde_json::Value;
use std::collections::HashMap;
use std::io;
use std::path::Path;

/// Every predicate id (`minecraft:tool/can_silk_touch`, `mypack:my_silk`) of
/// every namespace in `root`'s `data/`, with `overlay`'s files over them: the
/// top pack's file for an id replaces the rest, as
/// `SimpleJsonResourceReloadListener` sees one resource per id.
pub fn load_predicates(root: &Path, overlay: &PackOverlay) -> io::Result<HashMap<String, Value>> {
    let mut predicates = HashMap::new();
    load_kind(&root.join("data"), "predicate", &mut predicates, overlay)?;
    overlay_map(overlay, "predicate", &mut predicates);
    Ok(predicates)
}

/// The id a condition string names, read the way `Identifier.parse`
/// reads it: Bedrock-side tables and pack authors write the bare path
/// (`tool/can_silk_touch`, or `:tool/can_silk_touch`) for `minecraft`'s
/// predicate, while the registry map is keyed by the canonical
/// `minecraft:tool/can_silk_touch`. An id the parse refuses is kept as
/// written, so it simply misses instead of being guessed at.
pub fn canonical_predicate_id(id: &str) -> String {
    horizon_core::identifier::parse_or_keep(id)
}

/// The predicate `id` names in a loaded registry: an exact key wins,
/// otherwise the canonical form. This is the one lookup owner for both
/// condition engines (this crate's loot rolls and horizon-items' block
/// drops); neither re-implements the exact-then-canonical resolution.
pub fn predicate<'a>(predicates: &'a HashMap<String, Value>, id: &str) -> Option<&'a Value> {
    predicates
        .get(id)
        .or_else(|| predicates.get(&canonical_predicate_id(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bare_bedrock_ids_resolve_to_the_namespaced_predicate() {
        let predicates = HashMap::from([
            (
                "minecraft:tool/can_silk_touch".to_owned(),
                json!({"condition": "minecraft:match_tool"}),
            ),
            ("mypack:my_silk".to_owned(), json!({"condition": "mypack:x"})),
            // An exact key, however written, still wins over canonicalizing.
            ("tool/can_shear".to_owned(), json!({"condition": "exact"})),
            (
                "minecraft:tool/can_shear".to_owned(),
                json!({"condition": "canonical"}),
            ),
        ]);
        for id in [
            "minecraft:tool/can_silk_touch",
            "tool/can_silk_touch",
            ":tool/can_silk_touch",
        ] {
            assert_eq!(
                predicate(&predicates, id),
                Some(&json!({"condition": "minecraft:match_tool"})),
                "{id}"
            );
        }
        assert_eq!(
            predicate(&predicates, "mypack:my_silk"),
            Some(&json!({"condition": "mypack:x"}))
        );
        assert_eq!(
            predicate(&predicates, "tool/can_shear"),
            Some(&json!({"condition": "exact"}))
        );
        // Unknown and unparsable ids miss; nothing is guessed vanilla.
        assert_eq!(predicate(&predicates, "tool/can_fortune"), None);
        assert_eq!(predicate(&predicates, "Not A Predicate!"), None);
        assert_eq!(canonical_predicate_id("tool/can_silk_touch"), "minecraft:tool/can_silk_touch");
    }
}
