//! Inside-write conversions between the engine and mod-API records.
//!
//! Bedrock status: NOT live. Grep of the live tree (`crates/` + `src/`)
//! finds no caller of either conversion outside this file: the engine's
//! `entity_inside` writes directly through the level and never produces
//! an `InsideWrite`, and no dispatch consumes the API form, so nothing
//! here stages or commits a batch in production today and nothing is
//! phone-proven. `SetBlock` also cannot succeed yet: it resolves through
//! `block_state`'s thread-local index, which no load path binds, so it
//! answers `Unavailable` rather than fabricating a state. `DestroyBlock`
//! needs no index and converts its `drop` flag verbatim in both
//! directions. Wiring (binding the index and a real dispatch caller) is
//! integrator-owned shared-caller work outside this file.
use super::{TryIntoApi, TryIntoEngine};
use horizon_world::{level::InsideWrite as EngineWrite, registry::BlockStateId};
use mod_api::{BlockState, BlockStateError, InsideWrite};

impl TryIntoApi for EngineWrite
where
    BlockStateId: TryIntoApi<Api = BlockState, Error = BlockStateError>,
{
    type Api = InsideWrite;
    type Error = BlockStateError;

    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        match self {
            EngineWrite::SetBlock(state) => Ok(InsideWrite::SetBlock(state.try_into_api()?)),
            EngineWrite::DestroyBlock { drop } => Ok(InsideWrite::DestroyBlock { drop: *drop }),
            // The engine enum is `#[non_exhaustive]`: a future variant this
            // boundary does not know must fail closed, never be silently
            // rewritten as a set/destroy the engine did not ask for.
            _ => Err(BlockStateError::Unavailable),
        }
    }
}

impl<C: ?Sized> TryIntoEngine<C> for InsideWrite
where
    BlockState: TryIntoEngine<C, Engine = BlockStateId, Error = BlockStateError>,
{
    type Engine = EngineWrite;
    type Error = BlockStateError;

    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        match self {
            Self::SetBlock(state) => Ok(EngineWrite::SetBlock(state.try_into_engine(context)?)),
            Self::DestroyBlock { drop } => Ok(EngineWrite::DestroyBlock { drop: *drop }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression: the header used to claim checked writes staged before a
    // dispatch commits them, but no dispatch or caller exists and the
    // block-state index is never bound. Pin the honest contract instead:
    // `DestroyBlock` converts verbatim without an index, `SetBlock`
    // refuses with `Unavailable` (no fabricated state) in both
    // directions, and a batch containing an unconvertible `SetBlock`
    // fails whole rather than yielding a partial batch. Each test runs
    // on a fresh thread, so the thread-local index starts unbound.
    #[test]
    fn destroy_converts_without_index_and_set_block_refuses_unbound() {
        for drop in [true, false] {
            assert_eq!(
                EngineWrite::DestroyBlock { drop }.try_into_api(),
                Ok(InsideWrite::DestroyBlock { drop })
            );
            assert_eq!(
                InsideWrite::DestroyBlock { drop }.try_into_engine(&()),
                Ok(EngineWrite::DestroyBlock { drop })
            );
        }

        assert_eq!(
            EngineWrite::SetBlock(BlockStateId(0)).try_into_api(),
            Err(BlockStateError::Unavailable)
        );
        let key = mod_api::__private::block_key("minecraft:stone").expect("block key");
        let state = BlockState::from(mod_api::BlockStateRecord::new(key, 0));
        assert_eq!(
            InsideWrite::SetBlock(state).try_into_engine(&()),
            Err(BlockStateError::Unavailable)
        );

        assert_eq!(
            vec![
                EngineWrite::DestroyBlock { drop: true },
                EngineWrite::SetBlock(BlockStateId(0)),
            ]
            .try_into_api(),
            Err(BlockStateError::Unavailable)
        );
        assert_eq!(
            vec![
                InsideWrite::DestroyBlock { drop: true },
                InsideWrite::SetBlock(state),
            ]
            .try_into_engine(&()),
            Err(BlockStateError::Unavailable)
        );
    }
}
