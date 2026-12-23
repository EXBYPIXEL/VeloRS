//! Immutable property membership carried by menu loop generations.
//!
//! Horizon copy, harmonized for Bedrock: velors loads no Horizon native
//! mods, so nothing installs these sets and no station recipe projection
//! queries them yet — the same plugin-parked boundary as the parent
//! `native_load_context` module. Do not fabricate an installer or a
//! query caller to make this look live; wiring belongs with a real
//! native-mod/plugin load boundary.
//!
//! The Bedrock harmonization is id canonicalization through the single
//! owner `horizon_core::identifier::parse_or_keep`: velors' live item
//! names are bare (`emerald`) where a Horizon-shaped installer writes
//! namespaced ids (`minecraft:emerald`), so both spellings must land in
//! the same set instead of silently missing. Foreign namespaces are
//! never guessed vanilla, and text that is not an identifier is kept
//! exactly as written.
use super::LoopContext;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
impl LoopContext {
    /// Install the owning resource generation's mod-created property sets.
    /// Readers already holding another context keep their previous generation.
    pub fn set_recipe_properties(&mut self, sets: Arc<HashMap<String, HashSet<String>>>) {
        self.recipe_properties = canonical_sets(sets);
    }
    /// Membership of a mod-created set, without allocation or registry scans
    /// on the already-canonical fast path.
    /// Vanilla acceptance is handled by the owning station's recipe projection.
    pub fn mod_recipe_property_contains(&self, set: &str, item: &str) -> bool {
        if let Some(items) = self.recipe_properties.get(set) {
            if items.contains(item) {
                return true;
            }
        }
        // Bedrock boundary: a bare item (or set) spelling resolves to the
        // canonical namespaced form the installer stored.
        let canonical_set = horizon_core::identifier::parse_or_keep(set);
        let canonical_item = horizon_core::identifier::parse_or_keep(item);
        if canonical_set == set && canonical_item == item {
            return false;
        }
        self.recipe_properties
            .get(&canonical_set)
            .is_some_and(|items| items.contains(&canonical_item))
    }
}

/// The sets with every set/item id canonicalized, merging spellings that
/// canonicalize to the same set. An already-canonical generation is kept
/// as the exact `Arc` the installer handed over.
fn canonical_sets(
    sets: Arc<HashMap<String, HashSet<String>>>,
) -> Arc<HashMap<String, HashSet<String>>> {
    let already_canonical = sets.iter().all(|(set, items)| {
        horizon_core::identifier::parse_or_keep(set) == *set
            && items
                .iter()
                .all(|item| horizon_core::identifier::parse_or_keep(item) == *item)
    });
    if already_canonical {
        return sets;
    }
    let mut canonical: HashMap<String, HashSet<String>> = HashMap::new();
    for (set, items) in sets.iter() {
        canonical
            .entry(horizon_core::identifier::parse_or_keep(set))
            .or_default()
            .extend(
                items
                    .iter()
                    .map(|item| horizon_core::identifier::parse_or_keep(item)),
            );
    }
    Arc::new(canonical)
}

#[cfg(test)]
mod tests {
    use super::super::{DataLoadOrigin, LoadContext, LoadInputs, LoopSide};
    use super::*;
    fn context() -> super::LoopContext {
        let load = LoadContext::new(
            DataLoadOrigin::ServerDataLoad,
            Arc::new(LoadInputs::new(Default::default(), Default::default())),
            [],
        );
        load.loop_context(LoopSide::Server, [])
    }
    #[test]
    fn captured_loop_keeps_its_membership_after_replacement() {
        let mut current = context();
        current.set_recipe_properties(Arc::new(HashMap::from([(
            "pot:input".into(),
            HashSet::from(["minecraft:emerald".into()]),
        )])));
        let captured = current.clone();
        current.set_recipe_properties(Default::default());
        assert!(!current.mod_recipe_property_contains("pot:input", "minecraft:emerald"));
        assert!(captured.mod_recipe_property_contains("pot:input", "minecraft:emerald"));
        assert!(!captured.mod_recipe_property_contains("pot:input", "minecraft:diamond"));
        assert!(!captured.mod_recipe_property_contains("missing:input", "minecraft:emerald"));
    }
    #[test]
    fn bedrock_bare_spellings_resolve_to_the_namespaced_set() {
        let mut current = context();
        // Installer writes one set under a bare id and bare items, another
        // under the canonical spelling; both are the same generation set.
        current.set_recipe_properties(Arc::new(HashMap::from([
            ("input".into(), HashSet::from(["emerald".into()])),
            (
                "minecraft:input".into(),
                HashSet::from(["minecraft:diamond".into()]),
            ),
            (
                "custom:input".into(),
                HashSet::from(["custom:gem".into()]),
            ),
        ])));
        assert!(current.mod_recipe_property_contains("minecraft:input", "minecraft:emerald"));
        assert!(current.mod_recipe_property_contains("input", "emerald"));
        assert!(current.mod_recipe_property_contains("minecraft:input", "diamond"));
        // A foreign namespace is never guessed vanilla.
        assert!(!current.mod_recipe_property_contains("minecraft:input", "custom:gem"));
        assert!(current.mod_recipe_property_contains("custom:input", "custom:gem"));
        assert!(!current.mod_recipe_property_contains("custom:input", "gem"));
    }
}
