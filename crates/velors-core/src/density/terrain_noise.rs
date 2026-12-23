use super::*;
use crate::{
    noise::{NoiseBuildError, NoiseStack, SmearedPerlinNoise},
    random::RandomSource,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftNoiseKind {
    Shift,
    ShiftA,
    ShiftB,
}

/// Compile the three offset-noise variants without changing their bulk paths.
pub fn compile_shift_noise(noise: Arc<dyn Noise>, kind: ShiftNoiseKind) -> Arc<dyn DensitySampler> {
    if kind == ShiftNoiseKind::ShiftB {
        return Arc::new(ShiftBSampler { noise });
    }
    Arc::new(UnarySampler {
        input: Arc::new(NoiseSampler {
            noise,
            xz_scale: 0.25,
            y_scale: if kind == ShiftNoiseKind::ShiftA {
                0.0
            } else {
                0.25
            },
        }),
        operation: UnaryOp::Multiply(4.0),
    })
}
#[derive(Clone, Debug)]
struct ShiftBSampler {
    noise: Arc<dyn Noise>,
}
impl DensitySampler for ShiftBSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        _: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // Same bound as the graph range analysis for `shift_b`
        // (`graph::DensityGraph::range`): the offset noise range times 4.
        // A NaN noise range is splittable but unprovable (NAI), never a
        // tiling rejection, matching the pure-arithmetic samplers.
        let range = match self.noise.range() {
            Ok([min, max]) => Interval::new(min, max)
                .map(|range| range.multiply_range(Interval::exact(4.0).unwrap()))
                .unwrap_or(Interval::NAI),
            Err(_) => Interval::NAI,
        };
        Some(range.widened())
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        // The value depends only on the block position (x/z), never on the
        // volume or world fields, so lattice samples may be reused.
        Some(Vec::new())
    }
    fn sample_value(
        &self,
        _: &mut SamplerContext,
        [x, _, z]: [i32; 3],
    ) -> Result<f32, SampleError> {
        Ok(self.noise.get3(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0)
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        let [sx, sy, sz] = volume.sizes();
        let [mx, _, mz] = volume.minimum();
        let [dx, _, dz] = volume.steps();
        let transposed = DensityVolume::new([sz as i32, sx as i32, 1], [mz, mx, 0], [dz, dx, 1])?;
        context.with_buffer(transposed.size(), |_, plane| {
            plane.fill(0.0);
            self.noise
                .add_to_volume(plane, transposed, 0.25, 0.25, 4.0)?;
            for z in 0..sz {
                for x in 0..sx {
                    let start = (x + z * sx) * sy;
                    buffer[start..start + sy].fill(plane[x + z * sx]);
                }
            }
            Ok(())
        })
    }
    fn sample_needed(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        // Masked callers (a shifted-noise climate root under a range
        // choice or lerp) read only the set Ys, but the default trait
        // path filled every Y of every column. The value is Y-invariant,
        // so keep the exact bulk plane (needed slots stay bit-identical
        // to `sample_volume`) and write only the needed slots; unneeded
        // slots and the tail stay untouched, which the trait allows.
        // An unusable mask means every value is needed, as elsewhere.
        check_buffer(buffer, volume)?;
        let Some(needed) = usable_mask(needed, volume) else {
            return self.sample_volume(context, buffer, volume);
        };
        if needed.iter().all(|&bits| bits == 0) {
            return Ok(());
        }
        let [sx, sy, sz] = volume.sizes();
        let [mx, _, mz] = volume.minimum();
        let [dx, _, dz] = volume.steps();
        let transposed = DensityVolume::new([sz as i32, sx as i32, 1], [mz, mx, 0], [dz, dx, 1])?;
        context.with_buffer(transposed.size(), |_, plane| {
            plane.fill(0.0);
            self.noise
                .add_to_volume(plane, transposed, 0.25, 0.25, 4.0)?;
            for z in 0..sz {
                for x in 0..sx {
                    let bits = needed[x + z * sx];
                    if bits == 0 {
                        continue;
                    }
                    let start = (x + z * sx) * sy;
                    let value = plane[x + z * sx];
                    for (y, slot) in buffer[start..start + sy].iter_mut().enumerate() {
                        if bits >> y & 1 != 0 {
                            *slot = value;
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

/// Parameters for vanilla's old blended terrain density function. Serialized
/// codec limits and compile-context seed lookup are separate integration work.
#[derive(Clone, Copy, Debug)]
pub struct BlendedNoise {
    pub xz_scale: f64,
    pub y_scale: f64,
    pub xz_factor: f64,
    pub y_factor: f64,
    pub smear_scale_multiplier: f64,
}
#[derive(Clone, Debug)]
pub struct BlendedFbmSet {
    pub min_limit: NoiseStack,
    pub max_limit: NoiseStack,
    pub main: NoiseStack,
}
impl BlendedNoise {
    pub fn create_fbm_set(
        &self,
        random: &mut impl RandomSource,
    ) -> Result<BlendedFbmSet, NoiseBuildError> {
        let smear = (684.412 * self.y_scale) * self.smear_scale_multiplier;
        let main_smear = smear / self.y_factor;
        Ok(BlendedFbmSet {
            min_limit: create_blended_fbm(random, -15, smear, 0.9999847412109375)?,
            max_limit: create_blended_fbm(random, -15, smear, 0.9999847412109375)?,
            main: create_blended_fbm(random, -7, main_smear, 12.75)?,
        })
    }
    pub fn compile(&self, random: &mut impl RandomSource) -> Result<LerpSampler, NoiseBuildError> {
        let layers = self.create_fbm_set(random)?;
        let xz_scale = 684.412 * self.xz_scale;
        let y_scale = 684.412 * self.y_scale;
        let min_limit = Arc::new(NoiseSampler {
            noise: Arc::new(layers.min_limit),
            xz_scale,
            y_scale,
        });
        let max_limit = Arc::new(NoiseSampler {
            noise: Arc::new(layers.max_limit),
            xz_scale,
            y_scale,
        });
        let main = Arc::new(NoiseSampler {
            noise: Arc::new(layers.main),
            xz_scale: xz_scale / self.xz_factor,
            y_scale: y_scale / self.y_factor,
        });
        let shifted = Arc::new(UnarySampler {
            input: main,
            operation: UnaryOp::Add(0.5),
        });
        let alpha = Arc::new(UnarySampler {
            input: shifted,
            operation: UnaryOp::Clamp { min: 0.0, max: 1.0 },
        });
        Ok(LerpSampler {
            alpha,
            first: DensityValue::Sampler(min_limit),
            second: DensityValue::Sampler(max_limit),
        })
    }
    pub fn range(&self) -> Result<Interval, IntervalError> {
        let smear = (684.412 * self.y_scale) * self.smear_scale_multiplier;
        let mut range = Interval::exact(0.0)?;
        let mut frequency = 1.0;
        let mut amplitude = 0.9999847412109375 / 65535.0;
        for _ in 0..16 {
            let base = Interval::symmetric(((smear * frequency).abs() + 2.0) as f32)?;
            range = range.add_range(base.multiply_range(Interval::exact(amplitude as f32)?));
            frequency /= 2.0;
            amplitude *= 2.0;
        }
        Ok(range)
    }
}

/// Construct high-to-low frequency smeared octaves, consuming the caller's
/// stream directly. The public API caps work at 4096 layers before any draws.
pub fn create_blended_fbm(
    random: &mut impl RandomSource,
    first_octave: i32,
    smear: f64,
    amplitude: f64,
) -> Result<NoiseStack, NoiseBuildError> {
    if first_octave > 0 {
        return Err(NoiseBuildError::PositiveLegacyOctaves);
    }
    if first_octave < -4095 {
        return Err(NoiseBuildError::TooManyOctaves);
    }
    let count = 1 - first_octave;
    let power = if count > 1023 {
        f64::INFINITY
    } else {
        f64::from_bits(((count + 1023) as u64) << 52)
    };
    let mut amplitude = amplitude / (power - 1.0);
    let mut frequency = 1.0;
    let mut builder = NoiseStack::builder();
    for _ in 0..count {
        builder.add(
            Arc::new(SmearedPerlinNoise::new(random, smear * frequency)),
            frequency,
            amplitude as f32,
        );
        frequency /= 2.0;
        amplitude *= 2.0;
    }
    Ok(builder.build()?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistanceMetric {
    Euclidean,
    EuclideanSquared,
    Manhattan,
    Chebyshev,
}
impl DistanceMetric {
    pub fn compute2(self, x: f32, y: f32) -> f32 {
        match self {
            Self::Euclidean => ((x * x + y * y) as f64).sqrt() as f32,
            Self::EuclideanSquared => x * x + y * y,
            Self::Manhattan => x.abs() + y.abs(),
            Self::Chebyshev => arithmetic::java_max(x.abs(), y.abs()),
        }
    }
    pub fn compute3(self, x: f32, y: f32, z: f32) -> f32 {
        match self {
            Self::Euclidean => ((x * x + y * y + z * z) as f64).sqrt() as f32,
            Self::EuclideanSquared => x * x + y * y + z * z,
            Self::Manhattan => x.abs() + y.abs() + z.abs(),
            Self::Chebyshev => {
                arithmetic::java_max(arithmetic::java_max(x.abs(), y.abs()), z.abs())
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct DistanceToPointSampler {
    pub point: [i32; 3],
    pub metric: DistanceMetric,
}
impl DistanceToPointSampler {
    /// Per-axis wrapping deltas from `point`, in volume index order:
    /// the one bulk-path owner both `sample_volume` and
    /// `sample_needed` read, so their arithmetic cannot drift apart.
    fn axis_deltas(&self, volume: DensityVolume) -> [Vec<f32>; 3] {
        std::array::from_fn(|axis| {
            (0..volume.sizes()[axis])
                .map(|index| {
                    self.point[axis].wrapping_sub(volume.coordinate(axis, index)) as f32
                })
                .collect()
        })
    }
}
impl DensitySampler for DistanceToPointSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        cell: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // Every metric is monotonic non-decreasing in each |delta|
        // component, and the cell lattice is a Cartesian product, so the
        // componentwise smallest/largest |delta| over each axis are both
        // attained at real cell positions: the bound is exact, including
        // Java's wrapping subtraction in `sample_value`.
        let mut nearest = [0.0_f32; 3];
        let mut farthest = [0.0_f32; 3];
        for axis in 0..3 {
            let mut lo = f32::INFINITY;
            let mut hi = 0.0_f32;
            for index in 0..cell.sizes()[axis] {
                let delta =
                    self.point[axis].wrapping_sub(cell.coordinate(axis, index)) as f32;
                lo = lo.min(delta.abs());
                hi = hi.max(delta.abs());
                // Both extremes are already attained (0 and the largest
                // possible |wrapping delta| as f32); scanning the rest
                // of a wide axis cannot change the exact bound.
                if lo == 0.0 && hi == 2_147_483_648.0 {
                    break;
                }
            }
            nearest[axis] = lo;
            farthest[axis] = hi;
        }
        let min = self.metric.compute3(nearest[0], nearest[1], nearest[2]);
        let max = self.metric.compute3(farthest[0], farthest[1], farthest[2]);
        Some(
            Interval::new(min, max)
                .unwrap_or(Interval::NAI)
                .widened(),
        )
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        // The value depends only on the block position, never on the
        // volume or world fields, so lattice samples may be reused.
        Some(Vec::new())
    }
    fn sample_value(&self, _: &mut SamplerContext, position: [i32; 3]) -> Result<f32, SampleError> {
        let delta: [f32; 3] =
            std::array::from_fn(|i| self.point[i].wrapping_sub(position[i]) as f32);
        Ok(self.metric.compute3(delta[0], delta[1], delta[2]))
    }
    fn sample_volume(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        // The default trait path recomputed all three wrapping deltas
        // per element through `sample_value`. Each axis delta depends
        // only on that axis' index, so resolve the three axes once and
        // run the identical `compute3` arithmetic per element: bulk
        // values stay bit-identical to the scalar path, tail untouched.
        check_buffer(buffer, volume)?;
        let [sx, sy, sz] = volume.sizes();
        let deltas = self.axis_deltas(volume);
        let mut index = 0;
        for z in 0..sz {
            for x in 0..sx {
                for y in 0..sy {
                    buffer[index] =
                        self.metric
                            .compute3(deltas[0][x], deltas[1][y], deltas[2][z]);
                    index += 1;
                }
            }
        }
        Ok(())
    }
    fn sample_needed(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        // Only the set Ys are read downstream; the default path
        // evaluated the whole volume for a masked caller. Needed slots
        // keep the exact `sample_volume` bits, unneeded slots and the
        // tail stay untouched. An unusable mask means every value is
        // needed, as elsewhere.
        check_buffer(buffer, volume)?;
        let Some(needed) = usable_mask(needed, volume) else {
            return self.sample_volume(context, buffer, volume);
        };
        let [sx, sy, sz] = volume.sizes();
        let deltas = self.axis_deltas(volume);
        for z in 0..sz {
            for x in 0..sx {
                let bits = needed[x + z * sx];
                if bits == 0 {
                    continue;
                }
                let start = (x + z * sx) * sy;
                for y in 0..sy {
                    if bits >> y & 1 != 0 {
                        buffer[start + y] =
                            self.metric
                                .compute3(deltas[0][x], deltas[1][y], deltas[2][z]);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{noise::PerlinNoise, random::LegacyRandom};

    #[test]
    fn shift_b_is_pointwise_with_noise_range_bound() {
        let noise = Arc::new(PerlinNoise::new(&mut LegacyRandom::new(0)));
        let [min, max] = noise.range();
        let sampler = compile_shift_noise(noise, ShiftNoiseKind::ShiftB);
        assert!(is_pointwise(&sampler));
        let context = SamplerContext::default();
        let cell = DensityVolume::new([4, 8, 4], [0, -64, 0], [1; 3]).unwrap();
        let range = sampler
            .cell_range(&context, cell, &mut CellRangeMemo::default())
            .expect("shift_b must not reject tiling");
        assert!(range.min() <= min * 4.0 && range.max() >= max * 4.0);
        let mut context = SamplerContext::default();
        for position in [[0, -64, 0], [17, 32, -33], [-1000, 0, 1000]] {
            let value = sampler.sample_value(&mut context, position).unwrap();
            assert!(range.contains(value), "{position:?} {value} {range:?}");
        }
    }

    #[test]
    fn distance_to_point_is_pointwise_with_exact_cell_bound() {
        for metric in [
            DistanceMetric::Euclidean,
            DistanceMetric::EuclideanSquared,
            DistanceMetric::Manhattan,
            DistanceMetric::Chebyshev,
        ] {
            let sampler = Arc::new(DistanceToPointSampler {
                point: [3, 0, -5],
                metric,
            });
            let erased: Arc<dyn DensitySampler> = sampler.clone();
            assert!(is_pointwise(&erased));
            let context = SamplerContext::default();
            // Straddles the point on x/z, stays below it on y, and uses
            // non-unit steps so the lattice (not the box) bounds it.
            let cell = DensityVolume::new([4, 3, 4], [-4, -16, -12], [4, 8, 4]).unwrap();
            let range = sampler
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .expect("distance_to_point must not reject tiling");
            let mut context = SamplerContext::default();
            let mut seen_min = f32::INFINITY;
            let mut seen_max = f32::NEG_INFINITY;
            visit(cell, |_, position| {
                let value = sampler.sample_value(&mut context, position)?;
                assert!(range.contains(value), "{metric:?} {position:?} {value}");
                seen_min = seen_min.min(value);
                seen_max = seen_max.max(value);
                Ok(())
            })
            .unwrap();
            // Exact up to the shared widening margin.
            assert!(range.min() <= seen_min && seen_min - range.min() < 0.01);
            assert!(range.max() >= seen_max && range.max() - seen_max < seen_max * 0.001 + 0.01);
        }
    }

    #[test]
    fn shift_b_sample_needed_writes_only_needed_slots() {
        let noise = Arc::new(PerlinNoise::new(&mut LegacyRandom::new(7)));
        let sampler = compile_shift_noise(noise, ShiftNoiseKind::ShiftB);
        let volume = DensityVolume::new([3, 5, 2], [-17, -64, 32], [4, 8, 16]).unwrap();
        let mut context = SamplerContext::default();
        let mut full = vec![0.0; volume.size()];
        sampler
            .sample_volume(&mut context, &mut full, volume)
            .unwrap();
        // One empty column, partial columns, one full column.
        let needed = [0b1_0101, 0, 0b1_1111, 0b0_0010, 0b1_0000, 0b0_0110];
        let mut masked = vec![19.0; volume.size() + 2];
        sampler
            .sample_needed(&mut context, &mut masked, volume, &needed)
            .unwrap();
        for (column, &bits) in needed.iter().enumerate() {
            for y in 0..5 {
                let index = column * 5 + y;
                if bits >> y & 1 != 0 {
                    assert_eq!(masked[index].to_bits(), full[index].to_bits(), "{index}");
                } else {
                    assert_eq!(masked[index], 19.0, "unneeded slot {index} written");
                }
            }
        }
        assert_eq!(&masked[volume.size()..], &[19.0, 19.0]);
        // An all-zero mask writes nothing; a short mask is unusable and
        // falls back to the full volume; a short buffer is rejected
        // before any write.
        let mut untouched = vec![23.0; volume.size()];
        sampler
            .sample_needed(&mut context, &mut untouched, volume, &[0; 6])
            .unwrap();
        assert!(untouched.iter().all(|&v| v == 23.0));
        let mut fallback = vec![0.0; volume.size()];
        sampler
            .sample_needed(&mut context, &mut fallback, volume, &[0])
            .unwrap();
        assert_eq!(
            fallback.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            full.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        let mut short = [29.0; 2];
        assert!(sampler
            .sample_needed(&mut context, &mut short, volume, &needed)
            .is_err());
        assert_eq!(short, [29.0; 2]);
    }

    #[test]
    fn distance_bulk_and_needed_match_scalar_bits() {
        for metric in [
            DistanceMetric::Euclidean,
            DistanceMetric::EuclideanSquared,
            DistanceMetric::Manhattan,
            DistanceMetric::Chebyshev,
        ] {
            let sampler = DistanceToPointSampler {
                point: [3, 0, -5],
                metric,
            };
            let volume = DensityVolume::new([4, 3, 4], [-4, -16, -12], [4, 8, 4]).unwrap();
            let mut context = SamplerContext::default();
            let mut bulk = vec![19.0; volume.size() + 1];
            sampler
                .sample_volume(&mut context, &mut bulk, volume)
                .unwrap();
            visit(volume, |index, position| {
                let scalar = sampler.sample_value(&mut context, position)?;
                assert_eq!(bulk[index].to_bits(), scalar.to_bits(), "{metric:?} {position:?}");
                Ok(())
            })
            .unwrap();
            assert_eq!(bulk[volume.size()], 19.0);
            let needed: Vec<u64> = (0..16).map(|c| [0b101, 0, 0b111, 0b010][c % 4]).collect();
            let mut masked = vec![23.0; volume.size() + 1];
            sampler
                .sample_needed(&mut context, &mut masked, volume, &needed)
                .unwrap();
            for (column, &bits) in needed.iter().enumerate() {
                for y in 0..3 {
                    let index = column * 3 + y;
                    if bits >> y & 1 != 0 {
                        assert_eq!(masked[index].to_bits(), bulk[index].to_bits(), "{index}");
                    } else {
                        assert_eq!(masked[index], 23.0, "unneeded slot {index} written");
                    }
                }
            }
            assert_eq!(masked[volume.size()], 23.0);
            let mut short = [29.0; 2];
            assert!(sampler
                .sample_needed(&mut context, &mut short, volume, &needed)
                .is_err());
            assert_eq!(short, [29.0; 2]);
        }
    }
}
