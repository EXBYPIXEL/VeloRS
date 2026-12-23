//! Climate coordinates derived from the six terrain-router climate fields.
//!
//! Bedrock harmonization boundary: this module is the single owner of the
//! climate axis order (temperature, humidity/vegetation,
//! continentalness/continents, erosion, depth, weirdness/ridges), the
//! x10000 quantization, and the quart-cell -> block-position shift.
//! Production Bedrock biome search already reaches `quantize` /
//! `unquantize` / `TargetPoint` through `src/biome_params.rs`, and
//! `climate_target` there delegates its axis assembly to
//! [`bedrock_climate_values`] below. The six-field [`ClimateSampler`]
//! itself is not yet the production biome authority: Bedrock still
//! samples `vanilla_noise::Climate` via `Gen::climate_at` until the
//! BDS-diff gate documented in `src/density.rs` passes, so no caller
//! may switch sampling to it from here.
use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
use horizon_core::noise::DensityVolume;
use std::sync::Arc;
mod codec;
mod debug;
mod index;
pub use codec::{decode_parameter, decode_parameter_point};
pub use debug::{biome_builder_line, peaks_and_valleys_f64};
pub use index::{
    BEDROCK_MAX_QUANTIZED_CLIMATE_MAGNITUDE, ClimateIndex, ClimateSearch, IndexError,
    MAX_CLIMATE_INDEX_ENTRIES, Parameter, ParameterPoint, bedrock_quantized_within_bound,
    bedrock_target_within_bound,
};

/// Vanilla `Climate.quantizeCoord` scale; the one owner of the literal.
pub const QUANTIZE_SCALE: f32 = 10_000.0;
/// Vanilla multiplies in float precision before the saturating Java long cast.
pub fn quantize(value: f32) -> i64 {
    (value * QUANTIZE_SCALE) as i64
}
pub fn unquantize(value: i64) -> f32 {
    value as f32 / QUANTIZE_SCALE
}
/// Block position of a biome quart cell: vanilla samples climate at
/// `(qx << 2, qy << 2, qz << 2)`, wrapping like Java int shifts.
pub const fn quart_block_position(quart: [i32; 3]) -> [i32; 3] {
    // Single owner: horizon-core biome `block_from_quart`
    // (local wrapping_shl duplicate deleted).
    horizon_core::biome::block_from_quart(quart)
}
/// Assemble the six climate axes from a Bedrock five-field sample
/// `[temperature, humidity, continentalness, erosion, weirdness]`
/// (the `vanilla_noise::Climate::sample` / `Gen::climate_at` order)
/// plus the caller's depth value, which sits between erosion and
/// weirdness. Single owner of that insertion; callers must not
/// restate the axis order.
pub const fn bedrock_climate_values(sample: [f64; 5], depth: f64) -> [f64; 6] {
    [
        sample[0], sample[1], sample[2], sample[3], depth, sample[4],
    ]
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetPoint {
    pub temperature: i64,
    pub humidity: i64,
    pub continentalness: i64,
    pub erosion: i64,
    pub depth: i64,
    pub weirdness: i64,
}
impl TargetPoint {
    /// Bedrock five-field sample plus depth (see
    /// [`bedrock_climate_values`]); vanilla narrows each f64 lane to
    /// f32 before quantizing.
    pub fn from_bedrock_sample(sample: [f64; 5], depth: f64) -> Self {
        Self::from_values(bedrock_climate_values(sample, depth).map(|v| v as f32))
    }
    pub fn from_values(values: [f32; 6]) -> Self {
        let [
            temperature,
            humidity,
            continentalness,
            erosion,
            depth,
            weirdness,
        ] = values.map(quantize);
        Self {
            temperature,
            humidity,
            continentalness,
            erosion,
            depth,
            weirdness,
        }
    }
    /// The seventh parameter is the zero offset used by biome nearest searches.
    pub const fn parameters(self) -> [i64; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            0,
        ]
    }
}
#[derive(Clone, Debug)]
pub struct ClimateSampler {
    samplers: [Arc<dyn DensitySampler>; 6],
}
impl ClimateSampler {
    /// Temperature, humidity, continentalness, erosion, depth, weirdness.
    pub fn new(samplers: [Arc<dyn DensitySampler>; 6]) -> Self {
        Self { samplers }
    }
    /// Coordinates are biome quart positions, converted with wrapped << 2.
    /// Every child uses the same context and runs in field declaration order.
    pub fn sample(
        &self,
        context: &mut SamplerContext,
        quart: [i32; 3],
    ) -> Result<TargetPoint, SampleError> {
        let position = quart_block_position(quart);
        let mut values = [0.; 6];
        for (sampler, value) in self.samplers.iter().zip(&mut values) {
            *value = sampler.sample_value(context, position)?;
        }
        Ok(TargetPoint::from_values(values))
    }
    /// Prepare all six field buffers in declaration order on the quart lattice.
    /// Lookup quantizes the retained bulk values rather than resampling scalars.
    pub fn sample_volume(
        &self,
        context: &mut SamplerContext,
        quart_minimum: [i32; 3],
        extents: [i32; 3],
    ) -> Result<ClimateVolume, SampleError> {
        let mut storage: [Vec<f32>; 6] = Default::default();
        self.sample_volume_with_buffers(context, quart_minimum, extents, &mut storage)
    }
    /// [`Self::sample_volume`] reusing caller-owned field buffers (`ClimateVolume::recycle`).
    pub(crate) fn sample_volume_with_buffers(
        &self,
        context: &mut SamplerContext,
        quart_minimum: [i32; 3],
        extents: [i32; 3],
        storage: &mut [Vec<f32>; 6],
    ) -> Result<ClimateVolume, SampleError> {
        let volume = DensityVolume::new(extents, quart_block_position(quart_minimum), [4; 3])?;
        let size = volume.size();
        let mut fields = std::mem::take(storage);
        for (sampler, field) in self.samplers.iter().zip(&mut fields) {
            field.resize(size, 0.0);
            field.fill(0.0);
            if let Err(error) = sampler.sample_volume(context, field, volume) {
                *storage = fields;
                return Err(error);
            }
        }
        Ok(ClimateVolume {
            quart_minimum,
            volume,
            fields,
        })
    }
}
#[derive(Debug)]
pub struct ClimateVolume {
    quart_minimum: [i32; 3],
    volume: DensityVolume,
    fields: [Vec<f32>; 6],
}
impl ClimateVolume {
    /// Return the six field buffers to `storage` for reuse by the next volume.
    pub(crate) fn recycle(self, storage: &mut [Vec<f32>; 6]) {
        *storage = self.fields;
    }
    /// Coordinates must be inside the prepared quart volume. The bounded Rust
    /// API rejects invalid coordinates instead of Java's unchecked buffer alias.
    #[inline]
    pub fn target(&self, quart: [i32; 3]) -> Option<TargetPoint> {
        let relative =
            std::array::from_fn(|i| quart[i].wrapping_sub(self.quart_minimum[i]) as usize);
        let index = self.volume.index(relative)?;
        Some(TargetPoint::from_values(std::array::from_fn(|i| {
            self.fields[i][index]
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::{
        density::{GradientSampler, TilingMode},
        geometry::Axis,
    };

    #[test]
    fn sample_volume_with_buffers_matches_sample_volume_and_recycles_storage() {
        let sampler = ClimateSampler::new([
            Arc::new(GradientSampler::new(
                Axis::X,
                TilingMode::ClampToEdge,
                -32,
                32,
                -1.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::ClampToEdge,
                -64,
                64,
                -0.5,
                0.75,
            )),
            Arc::new(GradientSampler::new(
                Axis::Z,
                TilingMode::ClampToEdge,
                -32,
                32,
                0.0,
                1.5,
            )),
            Arc::new(GradientSampler::new(
                Axis::X,
                TilingMode::ClampToEdge,
                0,
                64,
                1.0,
                -1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::ClampToEdge,
                -16,
                48,
                -0.25,
                0.25,
            )),
            Arc::new(GradientSampler::new(
                Axis::Z,
                TilingMode::ClampToEdge,
                -16,
                16,
                0.5,
                -0.5,
            )),
        ]);
        let mut storage: [Vec<f32>; 6] = std::array::from_fn(|_| Vec::new());
        let mut ctx_pooled = SamplerContext::cached();
        let mut ctx_fresh = SamplerContext::cached();

        for (minimum, extents) in [
            ([-2, -4, 3], [2, 3, 2]),
            ([0, -2, -1], [4, 5, 4]),
            ([5, 1, -3], [1, 2, 1]),
        ] {
            let expected = sampler
                .sample_volume(&mut ctx_fresh, minimum, extents)
                .unwrap();
            let actual = sampler
                .sample_volume_with_buffers(&mut ctx_pooled, minimum, extents, &mut storage)
                .unwrap();
            for qx in minimum[0]..minimum[0] + extents[0] {
                for qy in minimum[1]..minimum[1] + extents[1] {
                    for qz in minimum[2]..minimum[2] + extents[2] {
                        let quart = [qx, qy, qz];
                        assert_eq!(actual.target(quart), expected.target(quart), "{quart:?}");
                    }
                }
            }
            actual.recycle(&mut storage);
            let needed = (extents[0] * extents[1] * extents[2]) as usize;
            assert!(storage.iter().all(|buf| buf.capacity() >= needed));
        }

        // An error during sampling must restore `storage` without discarding capacities.
        let capacities: [usize; 6] = std::array::from_fn(|i| storage[i].capacity());
        let failing = ClimateSampler::new([
            Arc::new(GradientSampler::new(
                Axis::X,
                TilingMode::ClampToEdge,
                0,
                16,
                0.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::Repeat,
                0,
                0,
                0.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Z,
                TilingMode::ClampToEdge,
                0,
                16,
                0.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::X,
                TilingMode::ClampToEdge,
                0,
                16,
                0.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::ClampToEdge,
                0,
                16,
                0.0,
                1.0,
            )),
            Arc::new(GradientSampler::new(
                Axis::Z,
                TilingMode::ClampToEdge,
                0,
                16,
                0.0,
                1.0,
            )),
        ]);
        assert_eq!(
            failing
                .sample_volume_with_buffers(&mut ctx_pooled, [0, 0, 0], [2, 2, 2], &mut storage)
                .unwrap_err(),
            SampleError::ZeroGradientPeriod
        );
        for (buf, cap) in storage.iter().zip(capacities) {
            assert!(buf.capacity() >= cap);
        }
    }

    #[test]
    fn bedrock_sample_inserts_depth_between_erosion_and_weirdness() {
        let values = bedrock_climate_values([0.1, 0.2, 0.3, 0.4, 0.6], 0.5);
        assert_eq!(values, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        let target = TargetPoint::from_bedrock_sample([0.1, -0.2, 0.3, -0.4, 0.6], -0.5);
        assert_eq!(
            target.parameters(),
            [1000, -2000, 3000, -4000, -5000, 6000, 0]
        );
        // NaN lane quantizes to 0 and huge lanes saturate, as Java casts do.
        let edge = TargetPoint::from_bedrock_sample([f64::NAN, 1e30, -1e30, 0.0, 0.0], 0.0);
        assert_eq!(edge.temperature, 0);
        assert_eq!(edge.humidity, i64::MAX);
        assert_eq!(edge.continentalness, i64::MIN);
    }

    #[test]
    fn quart_block_position_wraps_like_java() {
        assert_eq!(quart_block_position([1, -2, 3]), [4, -8, 12]);
        assert_eq!(quart_block_position([i32::MAX, i32::MIN, 0]), [-4, 0, 0]);
        assert_eq!(quantize(1.5), 15_000);
        assert_eq!(unquantize(-2500), -0.25);
    }
}
