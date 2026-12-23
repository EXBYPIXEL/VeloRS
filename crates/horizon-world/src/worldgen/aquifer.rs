//! Global fluid selection and the 26.3 aquifer terrain paths.
//!
//! Horizon copy: this file is the copied `Aquifer.FluidPicker` /
//! `Aquifer.createDisabled` surface (`GlobalFluidPicker`,
//! `DisabledAquifer`) plus the module index for the copied
//! noise-based aquifer. Bedrock harmonization is at the boundary
//! only: state ids come from the caller's one immutable registry
//! (the generator resolves the Bedrock source-fluid states, the
//! density engine passes sentinel ids it maps back to
//! water/lava/air), and the sea level is the dimension's settings
//! value (63 for the Bedrock overworld) rather than a constant
//! baked in here. The lava level below is vanilla's, shared by
//! both editions.
mod config;
mod noise_based;
use crate::registry::BlockStateId;
pub use config::{AquiferConfig, AquiferField, AquiferSamplers};
pub use noise_based::{
    AquiferBlockStates, AquiferError, NoiseBasedAquifer, RegistryAquiferBlockStates,
};

/// Vanilla global lava level: below this Y the global picker
/// answers lava at this level instead of the default fluid.
pub const LAVA_LEVEL: i32 = -54;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidStatus {
    pub level: i32,
    pub state: BlockStateId,
}
impl FluidStatus {
    #[inline]
    pub const fn at(self, y: i32, air: BlockStateId) -> BlockStateId {
        if y < self.level { self.state } else { air }
    }
}
pub trait FluidPicker: std::fmt::Debug + Send + Sync {
    fn compute(&self, position: [i32; 3]) -> FluidStatus;
    /// The state `compute(position).at(position[1], air)` answers,
    /// for callers (the disabled aquifer, per non-solid block) that
    /// need only the state and never the level. Pickers that can
    /// decide from `y` alone override this to skip building a
    /// `FluidStatus` and re-testing `y` against its level; the
    /// default keeps every existing picker exact.
    #[inline]
    fn compute_state_at(&self, position: [i32; 3], air: BlockStateId) -> BlockStateId {
        self.compute(position).at(position[1], air)
    }
    /// The y above which every non-positive density is air, when the
    /// picker can prove it without a per-block call. Pickers whose
    /// fluid can vary with x/z (or rise above any fixed level) keep
    /// the default `None`, so the fill asks per block.
    fn air_above_y(&self) -> Option<i32> {
        None
    }
}
impl<P: FluidPicker + ?Sized> FluidPicker for &P {
    #[inline]
    fn compute(&self, position: [i32; 3]) -> FluidStatus {
        P::compute(self, position)
    }
    #[inline]
    fn compute_state_at(&self, position: [i32; 3], air: BlockStateId) -> BlockStateId {
        // Forward, not the default: through a reference the
        // picker's own override must still be the one that runs.
        P::compute_state_at(self, position, air)
    }
    #[inline]
    fn air_above_y(&self) -> Option<i32> {
        P::air_above_y(self)
    }
}
/// State IDs must come from one immutable block registry. Default fluid can be
/// any registered block state; vanilla does not validate its material here.
#[derive(Clone, Copy, Debug)]
pub struct GlobalFluidPicker {
    sea_level: i32,
    default_fluid: BlockStateId,
    lava: BlockStateId,
    /// `LAVA_LEVEL.min(sea_level)`, cached at construction: `compute` is called
    /// per non-solid block, so the threshold must not be recomputed there.
    lava_below_y: i32,
}
impl GlobalFluidPicker {
    pub const fn new(
        sea_level: i32,
        default_fluid: BlockStateId,
        lava: BlockStateId,
        // Kept in the signature for existing callers; the disabled-picker
        // branch that returned it had no way to be enabled, so it is not stored.
        _air: BlockStateId,
    ) -> Self {
        Self {
            sea_level,
            default_fluid,
            lava,
            lava_below_y: if sea_level < LAVA_LEVEL { sea_level } else { LAVA_LEVEL },
        }
    }
}
impl FluidPicker for GlobalFluidPicker {
    #[inline]
    fn compute(&self, position: [i32; 3]) -> FluidStatus {
        if position[1] < self.lava_below_y {
            FluidStatus {
                level: LAVA_LEVEL,
                state: self.lava,
            }
        } else {
            FluidStatus {
                level: self.sea_level,
                state: self.default_fluid,
            }
        }
    }
    #[inline]
    fn compute_state_at(&self, position: [i32; 3], air: BlockStateId) -> BlockStateId {
        // Exactly `compute(position).at(y, air)`, without the
        // intermediate status: `lava_below_y` is
        // `min(LAVA_LEVEL, sea_level)`, so `y < lava_below_y`
        // already implies `y < LAVA_LEVEL` and the lava state
        // fills unconditionally there — the old path re-tested
        // that. Above it the status level is the sea level, so
        // one further test decides default fluid vs air. This
        // runs per non-solid block on the disabled-aquifer path.
        let y = position[1];
        if y < self.lava_below_y {
            self.lava
        } else if y < self.sea_level {
            self.default_fluid
        } else {
            air
        }
    }
    #[inline]
    fn air_above_y(&self) -> Option<i32> {
        // At sea level itself the lava branch is already
        // unreachable (it needs y < min(LAVA_LEVEL, sea_level)
        // <= sea_level) and the default fluid fills strictly
        // below its level, so `FluidStatus::at` answers air for
        // every y >= sea_level, whatever states the caller
        // registered. The tight ceiling is therefore one below
        // sea level: reporting sea_level left that whole layer
        // (256 blocks per chunk) on the per-block path. Saturate
        // at i32::MIN, where no lower ceiling is representable
        // and sea_level itself is still a sound bound.
        Some(self.sea_level.saturating_sub(1))
    }
}
#[derive(Debug)]
pub struct DisabledAquifer<P> {
    picker: P,
    air: BlockStateId,
}
impl<P: FluidPicker> DisabledAquifer<P> {
    pub const fn new(picker: P, air: BlockStateId) -> Self {
        Self { picker, air }
    }
    /// None selects the generator's default solid block. Java DCMPL treats NaN
    /// as -1, so NaN and density <= zero call the picker; density > zero does not.
    #[inline]
    pub fn compute_substance(&self, position: [i32; 3], density: f64) -> Option<BlockStateId> {
        if density > 0. {
            None
        } else {
            Some(self.picker.compute_state_at(position, self.air))
        }
    }
    pub const fn should_schedule_fluid_update(&self) -> bool {
        false
    }
    /// Forward the picker's proven air ceiling so the terrain fill
    /// can skip whole non-positive runs above it instead of asking
    /// this aquifer per block. Without this the disabled path
    /// (aquifers off) never reported a ceiling, unlike the
    /// noise-based aquifer.
    #[inline]
    pub fn air_above_y(&self) -> Option<i32> {
        self.picker.air_above_y()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATER: BlockStateId = BlockStateId(0);
    const LAVA: BlockStateId = BlockStateId(1);
    const AIR: BlockStateId = BlockStateId(2);

    #[test]
    fn global_picker_lava_below_level_else_default_fluid_to_sea_level() {
        // Bedrock overworld sea level.
        let picker = GlobalFluidPicker::new(63, WATER, LAVA, AIR);
        assert_eq!(
            picker.compute([0, LAVA_LEVEL - 1, 0]),
            FluidStatus {
                level: LAVA_LEVEL,
                state: LAVA
            }
        );
        // At the lava level itself the default fluid already wins.
        assert_eq!(
            picker.compute([0, LAVA_LEVEL, 0]),
            FluidStatus {
                level: 63,
                state: WATER
            }
        );
        assert_eq!(picker.compute([0, 62, 0]).at(62, AIR), WATER);
        // Fluid fills strictly below its level: at sea level, air.
        assert_eq!(picker.compute([0, 63, 0]).at(63, AIR), AIR);
        assert_eq!(picker.compute([0, -64, 0]).at(-64, AIR), LAVA);
    }

    #[test]
    fn sea_level_below_lava_level_caps_the_lava_threshold() {
        // A dimension whose sea level sits under the lava level:
        // lava only below sea level, never above it.
        let picker = GlobalFluidPicker::new(-60, WATER, LAVA, AIR);
        assert_eq!(picker.compute([0, -61, 0]).state, LAVA);
        assert_eq!(picker.compute([0, -61, 0]).level, LAVA_LEVEL);
        assert_eq!(
            picker.compute([0, -60, 0]),
            FluidStatus {
                level: -60,
                state: WATER
            }
        );
        assert_eq!(picker.compute([0, -55, 0]).state, WATER);
    }

    #[test]
    fn disabled_aquifer_density_gate_and_no_fluid_update() {
        let aquifer = DisabledAquifer::new(GlobalFluidPicker::new(63, WATER, LAVA, AIR), AIR);
        // Positive density keeps the generator's default solid.
        assert_eq!(aquifer.compute_substance([0, 0, 0], 0.5), None);
        // Zero and NaN density (Java DCMPL) call the picker.
        assert_eq!(aquifer.compute_substance([0, 0, 0], 0.0), Some(WATER));
        assert_eq!(aquifer.compute_substance([0, 0, 0], f64::NAN), Some(WATER));
        assert_eq!(aquifer.compute_substance([0, -64, 0], -1.0), Some(LAVA));
        assert_eq!(aquifer.compute_substance([0, 63, 0], -1.0), Some(AIR));
        assert!(!aquifer.should_schedule_fluid_update());
    }

    #[test]
    fn disabled_aquifer_reports_the_global_pickers_air_ceiling() {
        // The fill skips non-positive runs strictly above this y;
        // every such block must really be air, for sea levels on
        // both sides of the lava level. The ceiling is tight:
        // fluid fills strictly below sea level, so the sea-level
        // layer itself is air and must be skipped too, while the
        // layer under it still holds fluid.
        for sea_level in [63, LAVA_LEVEL, -60, -63] {
            let aquifer =
                DisabledAquifer::new(GlobalFluidPicker::new(sea_level, WATER, LAVA, AIR), AIR);
            assert_eq!(aquifer.air_above_y(), Some(sea_level - 1));
            for y in [sea_level, sea_level + 1, sea_level + 64, 319] {
                assert_eq!(aquifer.compute_substance([7, y, -3], -1.0), Some(AIR));
            }
            assert_ne!(
                aquifer.compute_substance([7, sea_level - 1, -3], -1.0),
                Some(AIR)
            );
            // A reference to the picker forwards the same ceiling.
            let picker = GlobalFluidPicker::new(sea_level, WATER, LAVA, AIR);
            assert_eq!((&picker).air_above_y(), Some(sea_level - 1));
        }
        // Extreme sea levels: the ceiling saturates instead of
        // wrapping, and stays sound at both ends of the range.
        let picker = GlobalFluidPicker::new(i32::MIN, WATER, LAVA, AIR);
        assert_eq!(picker.air_above_y(), Some(i32::MIN));
        assert_eq!(picker.compute([0, i32::MIN, 0]).at(i32::MIN, AIR), AIR);
        let picker = GlobalFluidPicker::new(i32::MAX, WATER, LAVA, AIR);
        assert_eq!(picker.air_above_y(), Some(i32::MAX - 1));
        assert_eq!(picker.compute([0, i32::MAX, 0]).at(i32::MAX, AIR), AIR);
        assert_eq!(
            picker.compute([0, i32::MAX - 1, 0]).at(i32::MAX - 1, AIR),
            WATER
        );
    }

    #[test]
    fn compute_state_at_matches_compute_then_at_at_every_boundary() {
        // The fast path must be exactly the old
        // `compute(position).at(y, air)`, including sea levels
        // below/at/above the lava level and both i32 extremes,
        // where the lava threshold is capped by the sea level.
        for sea_level in [
            i32::MIN,
            -65,
            -64,
            -61,
            -60,
            LAVA_LEVEL - 1,
            LAVA_LEVEL,
            LAVA_LEVEL + 1,
            0,
            62,
            63,
            64,
            i32::MAX,
        ] {
            let picker = GlobalFluidPicker::new(sea_level, WATER, LAVA, AIR);
            let aquifer = DisabledAquifer::new(picker, AIR);
            let ys = [
                i32::MIN,
                -100,
                -65,
                -64,
                -61,
                -60,
                LAVA_LEVEL - 1,
                LAVA_LEVEL,
                LAVA_LEVEL + 1,
                -1,
                0,
                62,
                63,
                64,
                319,
                i32::MAX - 1,
                i32::MAX,
                sea_level.saturating_sub(1),
                sea_level,
                sea_level.saturating_add(1),
            ];
            for y in ys {
                let expected = picker.compute([7, y, -3]).at(y, AIR);
                assert_eq!(
                    picker.compute_state_at([7, y, -3], AIR),
                    expected,
                    "sea_level={sea_level} y={y}"
                );
                // Through a reference the override still runs
                // and agrees.
                assert_eq!((&picker).compute_state_at([7, y, -3], AIR), expected);
                assert_eq!(aquifer.compute_substance([7, y, -3], -1.0), Some(expected));
            }
        }
        // A picker without an override keeps the default path:
        // its level alone decides fluid vs air.
        #[derive(Debug)]
        struct FixedPicker;
        impl FluidPicker for FixedPicker {
            fn compute(&self, _: [i32; 3]) -> FluidStatus {
                FluidStatus {
                    level: 10,
                    state: WATER,
                }
            }
        }
        let aquifer = DisabledAquifer::new(FixedPicker, AIR);
        assert_eq!(aquifer.compute_substance([0, 9, 0], 0.0), Some(WATER));
        assert_eq!(aquifer.compute_substance([0, 10, 0], 0.0), Some(AIR));
        assert_eq!(aquifer.air_above_y(), None);
    }
}
