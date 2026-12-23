//! Registry-bound freezing and snow-placement eligibility using biome temperature.
//!
//! This module is the single owner of vanilla `Biome.shouldFreeze` /
//! `Biome.shouldSnow` eligibility. The registry-bound
//! [`BiomeWeatherBindings`] answers for worldgen placement contexts, and
//! the plain-facts [`should_freeze_facts`] / [`should_snow_gate`] core
//! answers for live-level callers that already hold Bedrock boundary
//! facts (block identity, fluid kind, block light) instead of registry
//! state ids, so no second copy of the decision chain lives elsewhere.
use super::{
    DecodeError,
    biome_temperature::{BiomeTemperature, Precipitation},
    block_feature::FeatureBlockBindings,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::{fluid::FluidKind, registry::BlockStateId};
use horizon_core::position::BlockPos;
use std::{collections::BTreeSet, sync::Arc};

/// Boundary facts for one `Biome.shouldFreeze(level, pos, requireEdge)`
/// decision, gathered by the caller from its own world representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreezeFacts {
    /// `Biome.warmEnoughToRain(pos, seaLevel)`.
    pub warm_enough_to_rain: bool,
    /// `Level.isInsideBuildHeight(pos)`.
    pub inside_build_height: bool,
    /// Block light at the position (`getBrightness(LightLayer.BLOCK, pos)`).
    pub block_brightness: i32,
    /// The position's fluid state is a water source (`Fluids.WATER`
    /// type exactly; flowing water never freezes, while a
    /// waterlogged block's source fluid passes this gate and is
    /// refused by `is_liquid_block` below). A water-tag test is not
    /// this fact: the tag also holds flowing water.
    pub fluid_is_water: bool,
    /// The position's block is a `LiquidBlock` (water or lava); this is
    /// what excludes waterlogged slabs/stairs and bubble columns.
    pub is_liquid_block: bool,
    /// Vanilla's `requireEdge`: at least one horizontal neighbour must
    /// not hold water.
    pub require_edge: bool,
    /// Whether each horizontal neighbour (west, east, north, south)
    /// holds water fluid; only consulted when `require_edge` is set.
    pub neighbour_water: [bool; 4],
}

/// `Biome.shouldFreeze` over plain facts: cold enough, inside build
/// height, block light below 10, water fluid in a liquid block, and —
/// when an edge is required — a horizontal neighbour without water.
pub fn should_freeze_facts(facts: FreezeFacts) -> bool {
    freeze_gate(
        facts.warm_enough_to_rain,
        facts.inside_build_height,
        facts.block_brightness,
        facts.fluid_is_water,
        facts.is_liquid_block,
    ) && (!facts.require_edge || facts.neighbour_water.iter().any(|water| !water))
}

/// The `shouldFreeze` checks before the edge test, split out so the
/// registry-bound caller can keep vanilla's query order (neighbour
/// water is only asked once every earlier gate has passed).
fn freeze_gate(
    warm_enough_to_rain: bool,
    inside_build_height: bool,
    block_brightness: i32,
    fluid_is_water: bool,
    is_liquid_block: bool,
) -> bool {
    !warm_enough_to_rain
        && inside_build_height
        && block_brightness < 10
        && fluid_is_water
        && is_liquid_block
}

/// The `Biome.shouldSnow` checks before `SnowLayerBlock.canSurvive`:
/// snow precipitation, inside build height, block light below 10, and
/// air or an existing snow layer at the position. The caller ANDs this
/// with its own survival answer, which stays lazy exactly as vanilla's
/// short-circuiting chain keeps it.
pub fn should_snow_gate(
    precipitation: Precipitation,
    inside_build_height: bool,
    block_brightness: i32,
    is_air_or_snow: bool,
) -> bool {
    precipitation == Precipitation::Snow
        && inside_build_height
        && block_brightness < 10
        && is_air_or_snow
}

#[derive(Clone, Debug)]
pub struct BiomeWeatherBindings {
    liquid_blocks: Arc<BTreeSet<BlockStateId>>,
    snow_states: Arc<BTreeSet<BlockStateId>>,
    snow: BlockStateId,
    air: [BlockStateId; 3],
}
/// Vanilla's `isInsideBuildHeight(pos) && getBrightness(BLOCK, pos) < 10`,
/// in that query order: brightness is only asked inside the build
/// height, so a context that cannot answer it outside still answers
/// `false` there instead of failing the whole predicate. `None` is a
/// failed gate; `Some` carries the brightness for the decision core.
fn dim_inside(
    world: &mut impl PlacementContext,
    p: [i32; 3],
) -> Result<Option<i32>, PlacementQueryError> {
    if !world.inside_build_height(p)? {
        return Ok(None);
    }
    let brightness = world.block_brightness(p)?;
    Ok((brightness < 10).then_some(brightness))
}

impl BiomeWeatherBindings {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let mut liquids = BTreeSet::new();
        // WATER and LAVA are the pinned vanilla registry's LiquidBlock instances.
        for name in ["minecraft:water", "minecraft:lava"] {
            let states = bindings
                .blocks
                .get(name)
                .filter(|states| !states.is_empty())
                .ok_or(DecodeError::Field("weather liquid blocks"))?;
            liquids.extend(states.iter().copied());
        }
        let snow_states = bindings
            .blocks
            .get("minecraft:snow")
            .cloned()
            .ok_or(DecodeError::Field("weather snow states"))?;
        let snow = bindings
            .registry()
            .default_state("minecraft:snow")
            .ok_or(DecodeError::Field("weather snow state"))?;
        // A snow set that does not hold the default snow state is a
        // corrupt binding, not a world where existing snow never
        // counts as snow: refuse it here, where callers already
        // treat a failed binding as weather-unavailable, instead of
        // silently answering `should_snow == false` on snow layers.
        if !snow_states.contains(&snow) {
            return Err(DecodeError::Field("weather snow states"));
        }
        Ok(Self {
            liquid_blocks: Arc::new(liquids),
            snow_states,
            snow,
            air: bindings.air,
        })
    }
    pub fn should_freeze(
        &self,
        world: &mut impl PlacementContext,
        temperature: &mut BiomeTemperature,
        p: [i32; 3],
        require_edge: bool,
    ) -> Result<bool, PlacementQueryError> {
        let warm = temperature
            .warm_enough_to_rain(BlockPos::new(p[0], p[1], p[2]), world.sea_level()?);
        if warm {
            return Ok(false);
        }
        let Some(brightness) = dim_inside(world, p)? else {
            return Ok(false);
        };
        let state = world.block_state(p)?;
        // A non-liquid block already answers `false` (a waterlogged
        // slab holds water fluid yet never freezes), so the fluid
        // query — a second region read on the snow/freeze path,
        // where most positions are solid ground — is only asked for
        // liquid blocks, where it separates a water source (the
        // only fluid vanilla freezes; flowing water never does)
        // from lava. Like `dim_inside`, a context that cannot
        // answer the fluid still answers `false` here instead of
        // failing the whole predicate.
        let is_liquid_block = self.liquid_blocks.contains(&state);
        let fluid_is_water_source =
            is_liquid_block && world.fluid_state(p)?.kind() == FluidKind::Water;
        if !freeze_gate(
            warm,
            true,
            brightness,
            fluid_is_water_source,
            is_liquid_block,
        ) {
            return Ok(false);
        }
        if !require_edge {
            return Ok(true);
        }
        // The edge test of `should_freeze_facts`, applied here in
        // vanilla's query order so neighbour water is only asked
        // until the first dry side answers.
        for d in [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]] {
            if !world.water_at(std::array::from_fn(|i| p[i].wrapping_add(d[i])))? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn should_snow(
        &self,
        world: &mut impl PlacementContext,
        temperature: &mut BiomeTemperature,
        p: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        let precipitation =
            temperature.precipitation_at(BlockPos::new(p[0], p[1], p[2]), world.sea_level()?);
        if precipitation != Precipitation::Snow {
            return Ok(false);
        }
        let Some(brightness) = dim_inside(world, p)? else {
            return Ok(false);
        };
        let state = world.block_state(p)?;
        if !should_snow_gate(
            precipitation,
            true,
            brightness,
            self.air.contains(&state) || self.snow_states.contains(&state),
        ) {
            return Ok(false);
        }
        world.block_survives(self.snow, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cold_water() -> FreezeFacts {
        FreezeFacts {
            warm_enough_to_rain: false,
            inside_build_height: true,
            block_brightness: 0,
            fluid_is_water: true,
            is_liquid_block: true,
            require_edge: false,
            neighbour_water: [true; 4],
        }
    }

    /// State 1 is the one liquid block, state 2 the snow layer,
    /// state 0 air; every other state is ordinary solid ground.
    fn bindings() -> BiomeWeatherBindings {
        BiomeWeatherBindings {
            liquid_blocks: Arc::new(BTreeSet::from([BlockStateId(1)])),
            snow_states: Arc::new(BTreeSet::from([BlockStateId(2)])),
            snow: BlockStateId(2),
            air: [BlockStateId(0); 3],
        }
    }

    fn cold() -> BiomeTemperature {
        use super::super::biome_temperature::{BiomeTemperatureSettings, TemperatureModifier};
        BiomeTemperature::new(BiomeTemperatureSettings {
            base_temperature: -0.5,
            modifier: TemperatureModifier::None,
            has_precipitation: true,
            downfall: 0.5,
        })
    }

    #[test]
    fn freeze_facts_follow_vanilla_gates() {
        // Cold source water in a liquid block freezes without an edge.
        assert!(should_freeze_facts(cold_water()));
        // Warm, outside build height, or block light 10 each refuse.
        assert!(!should_freeze_facts(FreezeFacts {
            warm_enough_to_rain: true,
            ..cold_water()
        }));
        assert!(!should_freeze_facts(FreezeFacts {
            inside_build_height: false,
            ..cold_water()
        }));
        assert!(!should_freeze_facts(FreezeFacts {
            block_brightness: 10,
            ..cold_water()
        }));
        assert!(should_freeze_facts(FreezeFacts {
            block_brightness: 9,
            ..cold_water()
        }));
        // Lava is a liquid block but its fluid is not water.
        assert!(!should_freeze_facts(FreezeFacts {
            fluid_is_water: false,
            ..cold_water()
        }));
        // A waterlogged block holds water fluid but is no LiquidBlock.
        assert!(!should_freeze_facts(FreezeFacts {
            is_liquid_block: false,
            ..cold_water()
        }));
        // requireEdge: surrounded by water refuses, one dry side allows.
        assert!(!should_freeze_facts(FreezeFacts {
            require_edge: true,
            ..cold_water()
        }));
        assert!(should_freeze_facts(FreezeFacts {
            require_edge: true,
            neighbour_water: [true, false, true, true],
            ..cold_water()
        }));
    }

    /// Outside the build height, with no brightness answer at all:
    /// vanilla's short-circuit never asks for brightness there, so
    /// both predicates answer `false` instead of erroring.
    struct OutsideHeight;
    impl PlacementContext for OutsideHeight {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
        fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(63)
        }
        fn inside_build_height(
            &mut self,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(false)
        }
        fn block_brightness(
            &mut self,
            _position: [i32; 3],
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
    }

    #[test]
    fn outside_build_height_never_asks_brightness() {
        let bindings = bindings();
        let mut world = OutsideHeight;
        assert_eq!(
            bindings.should_freeze(&mut world, &mut cold(), [0, 400, 0], true),
            Ok(false)
        );
        assert_eq!(
            bindings.should_snow(&mut world, &mut cold(), [0, 400, 0]),
            Ok(false)
        );
    }

    /// Inside the build height and dim, holding one block state;
    /// `fluid: None` is a context with no fluid answer at all.
    struct Dim {
        state: BlockStateId,
        fluid: Option<crate::fluid::FluidState>,
    }
    impl PlacementContext for Dim {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
        fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(63)
        }
        fn inside_build_height(
            &mut self,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(true)
        }
        fn block_brightness(
            &mut self,
            _position: [i32; 3],
        ) -> Result<i32, PlacementQueryError> {
            Ok(0)
        }
        fn block_state(
            &mut self,
            _position: [i32; 3],
        ) -> Result<BlockStateId, PlacementQueryError> {
            Ok(self.state)
        }
        fn fluid_state(
            &mut self,
            _position: [i32; 3],
        ) -> Result<crate::fluid::FluidState, PlacementQueryError> {
            self.fluid.ok_or(PlacementQueryError::Unavailable)
        }
    }

    /// A non-liquid block already answers `should_freeze == false`,
    /// so the fluid query is never asked there: solid ground with
    /// no fluid answer still answers `false` instead of erroring.
    /// A liquid block still asks, since only the fluid separates a
    /// freezing water source from lava — and from flowing water,
    /// which vanilla never freezes.
    #[test]
    fn non_liquid_block_never_asks_fluid() {
        use crate::fluid::FluidState;
        let bindings = bindings();
        let freeze = |state: u32, fluid: Option<FluidState>| {
            bindings.should_freeze(
                &mut Dim {
                    state: BlockStateId(state),
                    fluid,
                },
                &mut cold(),
                [0, 64, 0],
                false,
            )
        };
        // Solid ground, no fluid answer: not asked, plain `false`.
        assert_eq!(freeze(9, None), Ok(false));
        // Liquid block, no fluid answer: still asked, so it errors.
        assert_eq!(freeze(1, None), Err(PlacementQueryError::Unavailable));
        // Liquid water source freezes; flowing water and lava do not.
        assert_eq!(
            freeze(1, Some(FluidState::new(FluidKind::Water, 8, false))),
            Ok(true)
        );
        assert_eq!(
            freeze(1, Some(FluidState::new(FluidKind::FlowingWater, 7, false))),
            Ok(false)
        );
        assert_eq!(
            freeze(1, Some(FluidState::new(FluidKind::Lava, 8, false))),
            Ok(false)
        );
    }

    #[test]
    fn snow_gate_follows_vanilla_gates() {
        assert!(should_snow_gate(Precipitation::Snow, true, 0, true));
        assert!(!should_snow_gate(Precipitation::Rain, true, 0, true));
        assert!(!should_snow_gate(Precipitation::None, true, 0, true));
        assert!(!should_snow_gate(Precipitation::Snow, false, 0, true));
        assert!(!should_snow_gate(Precipitation::Snow, true, 10, true));
        assert!(should_snow_gate(Precipitation::Snow, true, 9, true));
        assert!(!should_snow_gate(Precipitation::Snow, true, 0, false));
    }
}
