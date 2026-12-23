//! Checked landing writes. Vector conversion stages the entire batch before dispatch commits it.
use super::{TryIntoApi, TryIntoEngine};
use horizon_world::{level::LandingWrite as EngineWrite, registry::BlockStateId};
use mod_api::{BlockState, BlockStateError, LandingWrite};

impl TryIntoApi for EngineWrite
where
    BlockStateId: TryIntoApi<Api = BlockState, Error = BlockStateError>,
{
    type Api = LandingWrite;
    type Error = BlockStateError;

    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        match self {
            EngineWrite::SetBlock(state) => Ok(LandingWrite::SetBlock(state.try_into_api()?)),
            EngineWrite::DestroyBlock { drop } => {
                // A destroy carries no state to check, so it used to cross
                // even while the block-state index was unbound and every
                // `SetBlock` was refused as `Unavailable`: a destroy-only
                // batch slipped through a boundary that was not up, while a
                // mixed batch was refused whole. Gate it on the same
                // availability so the checked boundary is all-or-nothing.
                super::block_state::current()?;
                Ok(LandingWrite::DestroyBlock { drop: *drop })
            }
            _ => Err(BlockStateError::Unavailable),
        }
    }
}

impl<C: ?Sized> TryIntoEngine<C> for LandingWrite
where
    BlockState: TryIntoEngine<C, Engine = BlockStateId, Error = BlockStateError>,
{
    type Engine = EngineWrite;
    type Error = BlockStateError;

    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        match self {
            Self::SetBlock(state) => Ok(EngineWrite::SetBlock(state.try_into_engine(context)?)),
            Self::DestroyBlock { drop } => {
                // Same gate as the API direction above: without it a mod's
                // destroy was admitted unchecked while its `SetBlock` was
                // refused as `Unavailable` whenever no index was bound.
                super::block_state::current()?;
                Ok(EngineWrite::DestroyBlock { drop: *drop })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destroy_writes_are_refused_while_the_boundary_is_unavailable() {
        // No index bound on this thread: the state every conversion is in
        // until the owning game thread binds one.
        super::super::block_state::clear();
        assert_eq!(
            EngineWrite::SetBlock(BlockStateId(0)).try_into_api(),
            Err(BlockStateError::Unavailable)
        );
        assert_eq!(
            EngineWrite::DestroyBlock { drop: true }.try_into_api(),
            Err(BlockStateError::Unavailable)
        );
        assert_eq!(
            LandingWrite::DestroyBlock { drop: false }.try_into_engine(&()),
            Err(BlockStateError::Unavailable)
        );
        // A destroy-only batch is refused whole, not staged for dispatch.
        assert_eq!(
            vec![EngineWrite::DestroyBlock { drop: true }].try_into_api(),
            Err(BlockStateError::Unavailable)
        );
    }
}
