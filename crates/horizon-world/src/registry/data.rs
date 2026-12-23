//! Immutable imported registry data, separate from per-installation worker state.
//!
//! Horizon copy, harmonized to Bedrock at the name boundary: the table keeps
//! Horizon's namespaced ids, while a bare Bedrock name (`stone`) or the
//! empty-namespace spelling (`:stone`) resolves to `minecraft:stone` when no
//! state is registered under the exact spelling. A foreign namespace is
//! never guessed as vanilla.
use super::{BlockState, BlockStateId, named_state_key, state_key};
use std::collections::{BTreeMap, HashMap};

#[derive(PartialEq, Eq)]
pub(super) struct Data {
    pub(super) states: Vec<BlockState>,
    /// Ids by a hash of their state, checked against `states`: 12 bytes per
    /// state instead of a second copy of every name and property map (about
    /// 125 MB for a registry of 190,000 states).
    pub(super) ids: HashMap<u64, u32>,
    /// States whose hash an earlier state already took (none in vanilla).
    pub(super) collided: BTreeMap<BlockState, BlockStateId>,
    pub(super) defaults: BTreeMap<String, BlockStateId>,
}

/// The vanilla id a bare or empty-namespace Bedrock name means, if it has
/// that form at all.
fn bedrock_canonical_name(name: &str) -> Option<String> {
    match name.split_once(':') {
        None if !name.is_empty() => Some(format!("minecraft:{name}")),
        Some(("", path)) if !path.is_empty() => Some(format!("minecraft:{path}")),
        _ => None,
    }
}

impl Data {
    pub(super) fn id(&self, state: &BlockState) -> Option<BlockStateId> {
        match self.ids.get(&state_key(state)) {
            Some(&id) if self.states.get(id as usize) == Some(state) => Some(BlockStateId(id)),
            _ => self.collided.get(state).copied(),
        }
    }

    /// The default state of `name`, with the Bedrock bare-name spelling
    /// resolved as above. An exact registered name always wins, so a mod
    /// block literally named `stone` is not shadowed by `minecraft:stone`.
    pub(super) fn default_id(&self, name: &str) -> Option<BlockStateId> {
        self.defaults.get(name).copied().or_else(|| {
            bedrock_canonical_name(name)
                .and_then(|canonical| self.defaults.get(&canonical).copied())
        })
    }

    pub(super) fn id_by_properties(
        &self,
        name: &str,
        properties: &[(&str, &str)],
    ) -> Option<BlockStateId> {
        self.exact_id_by_properties(name, properties).or_else(|| {
            bedrock_canonical_name(name)
                .and_then(|canonical| self.exact_id_by_properties(&canonical, properties))
        })
    }

    fn exact_id_by_properties(
        &self,
        name: &str,
        properties: &[(&str, &str)],
    ) -> Option<BlockStateId> {
        let matches = |state: &BlockState| {
            state.name == name
                && state
                    .properties
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .eq(properties.iter().copied())
        };
        let &id = self
            .ids
            .get(&named_state_key(name, properties.iter().copied()))?;
        if self.states.get(id as usize).is_some_and(matches) {
            Some(BlockStateId(id))
        } else {
            self.collided
                .iter()
                .find_map(|(state, &id)| matches(state).then_some(id))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_state_properties::BlockProperties;

    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        let mut map = BlockProperties::new();
        for &(key, value) in properties {
            map.insert(key.to_owned(), value.to_owned());
        }
        BlockState {
            name: name.to_owned(),
            properties: map,
        }
    }

    fn data() -> Data {
        let states = vec![
            state("minecraft:stone", &[]),
            state("minecraft:oak_slab", &[("type", "bottom")]),
            state("stone", &[]),
        ];
        let ids = states
            .iter()
            .enumerate()
            .map(|(id, state)| (state_key(state), id as u32))
            .collect();
        Data {
            states,
            ids,
            collided: BTreeMap::new(),
            defaults: BTreeMap::from([
                ("minecraft:stone".to_owned(), BlockStateId(0)),
                ("minecraft:oak_slab".to_owned(), BlockStateId(1)),
                ("stone".to_owned(), BlockStateId(2)),
            ]),
        }
    }

    #[test]
    fn bare_bedrock_names_resolve_without_shadowing_exact_names() {
        let data = data();
        // Exact registered spelling wins for both lookups.
        assert_eq!(data.default_id("stone"), Some(BlockStateId(2)));
        assert_eq!(data.id_by_properties("stone", &[]), Some(BlockStateId(2)));
        // Bare and empty-namespace spellings reach the vanilla table.
        assert_eq!(data.default_id("oak_slab"), Some(BlockStateId(1)));
        assert_eq!(data.default_id(":oak_slab"), Some(BlockStateId(1)));
        assert_eq!(
            data.id_by_properties("oak_slab", &[("type", "bottom")]),
            Some(BlockStateId(1))
        );
        assert_eq!(
            data.id_by_properties(":oak_slab", &[("type", "top")]),
            None
        );
        // Foreign namespaces and empty names are never guessed vanilla.
        assert_eq!(data.default_id("custom:oak_slab"), None);
        assert_eq!(data.default_id(""), None);
        assert_eq!(data.default_id(":"), None);
    }
}
