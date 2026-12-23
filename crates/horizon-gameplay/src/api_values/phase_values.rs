//! Phase vocabulary enters through the same game-local conversion boundary.
//! The two mappings repeat `horizon_client_render::api_context::{load_origin, loop_side}`,
//! which this crate cannot call.
use super::{TryIntoApi, TryIntoEngine};
use horizon_world::native_load_context::{DataLoadOrigin, LoopSide};
use std::convert::Infallible;

impl TryIntoApi for DataLoadOrigin {
    type Api = mod_api::DataLoadOrigin;
    type Error = Infallible;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(match self {
            DataLoadOrigin::ServerDataLoad => mod_api::DataLoadOrigin::ServerDataLoad,
            DataLoadOrigin::ClientPreload => mod_api::DataLoadOrigin::ClientPreload,
            _ => unreachable!("all engine load origins are mapped"),
        })
    }
}
impl TryIntoApi for LoopSide {
    type Api = mod_api::LoopSide;
    type Error = Infallible;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(match self {
            LoopSide::Server => mod_api::LoopSide::Server,
            LoopSide::Client => mod_api::LoopSide::Client,
            _ => unreachable!("all engine loop sides are mapped"),
        })
    }
}

// Mirror of the `TryIntoApi` impls above: without these, phase values
// could enter the API but never cross back into engine state, so
// engine-direction conversions of `mod_api::DataLoadOrigin` /
// `mod_api::LoopSide` (and, through the generic impls, `Option`/`Vec`
// of them) did not compile even though the API direction did. Generic
// over the context like the scalars: a phase needs no registry, so
// restricting it to `()` would break containers under other contexts.
impl<C: ?Sized> TryIntoEngine<C> for mod_api::DataLoadOrigin {
    type Engine = DataLoadOrigin;
    type Error = Infallible;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(match self {
            mod_api::DataLoadOrigin::ServerDataLoad => DataLoadOrigin::ServerDataLoad,
            mod_api::DataLoadOrigin::ClientPreload => DataLoadOrigin::ClientPreload,
            _ => unreachable!("all API load origins are mapped"),
        })
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::LoopSide {
    type Engine = LoopSide;
    type Error = Infallible;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(match self {
            mod_api::LoopSide::Server => LoopSide::Server,
            mod_api::LoopSide::Client => LoopSide::Client,
            _ => unreachable!("all API loop sides are mapped"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_values_round_trip_both_directions() {
        for origin in [
            DataLoadOrigin::ServerDataLoad,
            DataLoadOrigin::ClientPreload,
        ] {
            let api = origin.try_into_api().unwrap();
            assert_eq!(api.try_into_engine(&()).unwrap(), origin);
        }
        for side in [LoopSide::Server, LoopSide::Client] {
            let api = side.try_into_api().unwrap();
            assert_eq!(api.try_into_engine(&()).unwrap(), side);
        }
        // Distinct variants must not collapse onto one API value.
        assert_ne!(
            DataLoadOrigin::ServerDataLoad.try_into_api().unwrap(),
            DataLoadOrigin::ClientPreload.try_into_api().unwrap()
        );
        assert_ne!(
            LoopSide::Server.try_into_api().unwrap(),
            LoopSide::Client.try_into_api().unwrap()
        );
        // Containers cross back under a non-`()` context too.
        let origins = vec![
            mod_api::DataLoadOrigin::ClientPreload,
            mod_api::DataLoadOrigin::ServerDataLoad,
        ];
        assert_eq!(
            origins.try_into_engine(&"not a registry").unwrap(),
            vec![
                DataLoadOrigin::ClientPreload,
                DataLoadOrigin::ServerDataLoad
            ]
        );
        let side = Some(mod_api::LoopSide::Client);
        assert_eq!(
            side.try_into_engine(&"not a registry").unwrap(),
            Some(LoopSide::Client)
        );
    }
}
