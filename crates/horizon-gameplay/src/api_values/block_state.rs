//! Owning-thread, load-bound numeric bridge. Workers receive prepared values instead.
//!
//! Bedrock status: NOT live. `mod block_state;` is private in
//! `api_values.rs` with no re-export, and grep of the live tree
//! (`crates/` + `src/`, excluding docs/snapshots) finds no caller of
//! `bind`, `prepare`, `install`, `clear`, `snapshot`, `current`,
//! `block_listens`, `explosion_resistance_pure`, or
//! `Index::worldgen_listens` outside this file, so `INDEX` is never
//! installed and nothing here affects Bedrock output today; nothing
//! is phone-proven and this is not a PASS claim. The trait impls
//! below are only exercised at compile time by sibling conversions
//! (`block_edit`'s palette conversions and the `landing_write` /
//! `inside_write` bounds), which are themselves caller-less, and at
//! runtime they would answer `Unavailable` while no index is bound.
//! The `mod_api` shim's hook queries also answer `false`
//! unconditionally (no mods are loaded), so the listens/pure queries
//! cannot return `true` in production today either. The surface is
//! `pub(super)` for the parent `api_values` boundary; wiring is
//! integrator-owned shared-caller work outside this file: a load /
//! reload path on the owning game thread must call `bind(registry)`
//! (or `prepare` + `install`), and a production dispatch must
//! actually consume the conversions/queries. No duplicate numeric
//! `BlockStateId` <-> `mod_api::BlockState` index exists elsewhere
//! in the live tree; the parent module's `chunk::BlockState`
//! conversion is a distinct name/property path, not a second owner
//! of this numeric mapping.
use super::{TryIntoApi, TryIntoEngine};
use horizon_world::registry::{BlockRegistry, BlockStateId};
use mod_api::{BlockState, BlockStateError};
use std::{cell::RefCell, sync::Arc};

/// A fully checked index, inert until explicitly installed by the owning game thread.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) struct Index {
    forward: Vec<BlockState>,
    reverse: std::collections::HashMap<mod_api::BlockKey, Vec<Option<BlockStateId>>>,
}
thread_local! {
    static INDEX: RefCell<Option<Arc<Index>>> = const { RefCell::new(None) };
}

/// Routing reads the precomputed key only: no event value is converted here.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn block_listens(hook: mod_api::HookId, state: BlockStateId) -> bool {
    mod_api::__private::has_scoped_hook(hook)
        && INDEX.with_borrow(|index| {
            index
                .as_ref()
                .and_then(|index| index.forward.get(state.0 as usize))
                .is_some_and(|value| mod_api::__private::block_key_listens(hook, value.block()))
        })
}

/// Whether every part on `state` that answers `explosion_resistance` declares the answer pure.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn explosion_resistance_pure(state: BlockStateId) -> bool {
    INDEX.with_borrow(|index| {
        index
            .as_ref()
            .and_then(|index| index.forward.get(state.0 as usize))
            .is_some_and(|value| mod_api::__private::explosion_resistance_key_pure(value.block()))
    })
}

#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn clear() {
    INDEX.with_borrow_mut(|index| *index = None);
}
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn snapshot() -> Result<Box<[BlockState]>, BlockStateError> {
    Ok(current()?.forward.clone().into_boxed_slice())
}
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn bind(registry: &BlockRegistry) -> Result<(), String> {
    // Prepare first: clearing before a refused prepare would drop the
    // old live tables `prepare` promises a refused reload keeps, and
    // `install` already replaces the previous index on success.
    install(prepare(registry)?);
    Ok(())
}

#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn install(prepared: Arc<Index>) {
    INDEX.with_borrow_mut(|index| *index = Some(prepared));
}

/// Prepare without activating thread-local state. A refused reload keeps its old live tables.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn prepare(registry: &BlockRegistry) -> Result<Arc<Index>, String> {
    let forward = (0..registry.len())
        .map(|id| {
            registry
                .state(BlockStateId(id as u32))
                .expect("registry index")
                .try_into_api()
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("block state index: {error:?}"))?;
    let mut reverse = std::collections::HashMap::<_, Vec<Option<BlockStateId>>>::new();
    for (id, state) in forward.iter().enumerate() {
        let states = reverse.entry(state.block()).or_default();
        states.resize(states.len().max(state.ordinal() as usize + 1), None);
        if states[state.ordinal() as usize]
            .replace(BlockStateId(id as u32))
            .is_some()
        {
            return Err("duplicate block state in numeric registry".into());
        }
    }
    Ok(Arc::new(Index { forward, reverse }))
}
/// Capture this registry's immutable index explicitly; never resolves on a worker.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn current() -> Result<Arc<Index>, BlockStateError> {
    INDEX.with_borrow(|index| index.clone().ok_or(BlockStateError::Unavailable))
}
#[allow(dead_code)] // awaiting integrator wiring, see header
impl Index {
    /// Route on workers using the feature-pinned published Parts table, without conversion.
    pub(super) fn worldgen_listens(&self, hook: mod_api::HookId, state: BlockStateId) -> bool {
        self.forward.get(state.0 as usize).is_some_and(|value| {
            mod_api::__private::worldgen_block_key_listens(hook, value.block())
        })
    }

    pub(super) fn to_api(&self, state: BlockStateId) -> Result<BlockState, BlockStateError> {
        self.forward
            .get(state.0 as usize)
            .copied()
            .ok_or(BlockStateError::UnknownState)
    }
    pub(super) fn to_engine(&self, state: BlockState) -> Result<BlockStateId, BlockStateError> {
        let states = self
            .reverse
            .get(&state.block())
            .filter(|states| !states.is_empty())
            .ok_or(BlockStateError::UnknownBlock)?;
        states
            .get(state.ordinal() as usize)
            .copied()
            .flatten()
            .ok_or(BlockStateError::UnknownState)
    }
}
impl TryIntoApi for BlockStateId {
    type Api = BlockState;
    type Error = BlockStateError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        INDEX.with_borrow(|index| {
            index
                .as_ref()
                .ok_or(BlockStateError::Unavailable)?
                .to_api(*self)
        })
    }
}
impl<C: ?Sized> TryIntoEngine<C> for BlockState {
    type Engine = BlockStateId;
    type Error = BlockStateError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        INDEX.with_borrow(|index| {
            index
                .as_ref()
                .ok_or(BlockStateError::Unavailable)?
                .to_engine(*self)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression: `bind` used to `clear()` before `prepare`, so a refused
    // reload destroyed the previously installed index instead of keeping
    // the old live tables. No block-definitions table is installed in the
    // shim, so preparing any non-empty registry is refused today.
    #[test]
    fn refused_bind_keeps_previously_installed_index() {
        clear();
        let key = mod_api::__private::block_key("minecraft:stone").expect("block key");
        let state = BlockState::from(mod_api::BlockStateRecord::new(key, 0));
        install(Arc::new(Index {
            forward: vec![state],
            reverse: std::collections::HashMap::new(),
        }));
        let before = current().expect("installed index");

        let registry = BlockRegistry::from_facts_json(
            br#"{"states":[["minecraft:stone",false,false,null,{"id":"minecraft:stone","properties":{}}]],"defaults":{"minecraft:stone":0}}"#
                .as_slice(),
        )
        .expect("one-state registry");
        assert!(
            bind(&registry).is_err(),
            "prepare is refused without definitions"
        );

        let after = current().expect("old index survives a refused bind");
        assert!(Arc::ptr_eq(&before, &after));
        assert_eq!(after.to_api(BlockStateId(0)), Ok(state));
        clear();
    }
}
