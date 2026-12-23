use super::*;
use crate::{noise::SimplexNoise, random::LegacyRandom};

/// Java Edition 26.3's outer End island density. The center island is supplied
/// by the surrounding terrain graph, rather than by this sampler.
#[derive(Clone, Debug)]
pub struct EndIslandSampler {
    noise: SimplexNoise,
}
impl EndIslandSampler {
    pub fn new(world_seed: i64) -> Self {
        let mut random = LegacyRandom::new(world_seed);
        random.consume_count(17_292);
        Self {
            noise: SimplexNoise::with_skipped_offsets(&mut random, true),
        }
    }
    /// An island center is eligible outside the central radius whose noise
    /// passes the threshold. One predicate for the scalar and volume paths.
    fn island_eligible(&self, island_x: i64, island_z: i64) -> bool {
        // Literal negation of the former skip condition, so a NaN noise
        // value stays eligible exactly as before.
        !(island_x * island_x + island_z * island_z <= 4096
            || self.noise.get2(island_x as f64, island_z as f64) >= -0.9)
    }
    /// The island scale formula, shared by the scalar and volume paths.
    /// Java computes this in `long` arithmetic
    /// (`(abs(x) * 3439 + abs(z) * 147) % 13 + 9`) and only then casts to
    /// `float`. Doing it in `f32` loses integer precision once
    /// `abs(x) * 3439` passes 2^24 (island |x| >= 4879, block |x| ~78k),
    /// so far-out islands got the wrong scale (e.g. 10 instead of 11 at
    /// island x = 4879, 20 instead of 14 at x = 1_875_000). `u128` keeps
    /// the exact integer result for every `i64` input without overflow.
    fn island_scale(island_x: i64, island_z: i64) -> f32 {
        ((u128::from(island_x.unsigned_abs()) * 3439
            + u128::from(island_z.unsigned_abs()) * 147)
            % 13
            + 9) as f32
    }
    /// One island's clamped height candidate at offset `(dx, dz)`.
    fn island_candidate(dx: f32, dz: f32, scale: f32) -> f32 {
        let candidate = 100.0 - ((dx * dx + dz * dz) as f64).sqrt() as f32 * scale;
        super::arithmetic::clamp(candidate, -100.0, 80.0)
    }
    fn height(&self, x: i32, z: i32) -> f32 {
        // These divisions and remainders truncate toward zero, including for
        // negative coordinates. They are not block/chunk floor conversions.
        let center_x = x / 2;
        let center_z = z / 2;
        let local_x = x % 2;
        let local_z = z % 2;
        let mut height = -100.0;
        for offset_x in -12_i32..=12 {
            for offset_z in -12_i32..=12 {
                let island_x = i64::from(center_x.wrapping_add(offset_x));
                let island_z = i64::from(center_z.wrapping_add(offset_z));
                if !self.island_eligible(island_x, island_z) {
                    continue;
                }
                let scale = Self::island_scale(island_x, island_z);
                let dx = (local_x - offset_x * 2) as f32;
                let dz = (local_z - offset_z * 2) as f32;
                let candidate = Self::island_candidate(dx, dz, scale);
                height = super::arithmetic::java_max(height, candidate);
            }
        }
        height
    }
    // Nearby volume columns visit overlapping 25-by-25 island neighborhoods.
    // Collect the eligible islands once, retaining their original X/Z order.
    // Larger or coordinate-wrapping volumes keep the scalar evaluation path.
    fn volume_islands(&self, volume: DensityVolume) -> Option<Vec<(i32, i32, f32)>> {
        let sizes = volume.sizes();
        if sizes[0] * sizes[2] < 4 {
            return None;
        }
        let minimum = volume.minimum();
        let steps = volume.steps();
        let end = |axis: usize| {
            i32::try_from(
                i64::from(minimum[axis]) + (sizes[axis] - 1) as i64 * i64::from(steps[axis]),
            )
            .ok()
        };
        let first_x = minimum[0] / 8 / 2 - 12;
        let first_z = minimum[2] / 8 / 2 - 12;
        let last_x = end(0)? / 8 / 2 + 12;
        let last_z = end(2)? / 8 / 2 + 12;
        if last_x - first_x >= 64 || last_z - first_z >= 64 {
            return None;
        }
        let mut islands = Vec::new();
        for x in first_x..=last_x {
            for z in first_z..=last_z {
                if !self.island_eligible(i64::from(x), i64::from(z)) {
                    continue;
                }
                let scale = Self::island_scale(i64::from(x), i64::from(z));
                islands.push((x, z, scale));
            }
        }
        Some(islands)
    }
    fn density_from_islands(x: i32, z: i32, islands: &[(i32, i32, f32)]) -> f32 {
        let x = x / 8;
        let z = z / 8;
        let center_x = x / 2;
        let center_z = z / 2;
        let mut height = -100.0;
        for &(island_x, island_z, scale) in islands {
            let offset_x = island_x - center_x;
            let offset_z = island_z - center_z;
            if !(-12..=12).contains(&offset_x) || !(-12..=12).contains(&offset_z) {
                continue;
            }
            let dx = (x % 2 - offset_x * 2) as f32;
            let dz = (z % 2 - offset_z * 2) as f32;
            let candidate = Self::island_candidate(dx, dz, scale);
            height = super::arithmetic::java_max(height, candidate);
        }
        (height - 8.0) / 128.0
    }
    fn density(&self, x: i32, z: i32) -> f32 {
        (self.height(x / 8, z / 8) - 8.0) / 128.0
    }
}
impl DensitySampler for EndIslandSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        _: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // Height is clamped to [-100, 80] and density is (height - 8) / 128,
        // the same bound `DensityGraph::range` gives `GraphNode::EndIslands`.
        // Without it the default `None` rejects terrain tiling for every
        // End graph containing the outer-islands node.
        Some(Interval::new(-0.84375, 0.5625).unwrap().widened())
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        // Pure function of the block position (x/z only); no inputs.
        Some(Vec::new())
    }
    fn sample_value(&self, _: &mut SamplerContext, position: [i32; 3]) -> Result<f32, SampleError> {
        Ok(self.density(position[0], position[2]))
    }
    fn sample_volume(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        let [sx, sy, sz] = volume.sizes();
        let islands = self.volume_islands(volume);
        for z in 0..sz {
            let block_z = volume.block(Axis::Z, z).unwrap();
            for x in 0..sx {
                let block_x = volume.block(Axis::X, x).unwrap();
                let value = match &islands {
                    Some(islands) => Self::density_from_islands(block_x, block_z, islands),
                    None => self.density(block_x, block_z),
                };
                let start = (x + z * sx) * sy;
                buffer[start..start + sy].fill(value);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_island_volumes_match_scalar_at_truncation_and_world_boundaries() {
        let cases = [
            ([5, 3, 5], [0, -64, 0], [4, 8, 4]),
            ([5, 3, 5], [1920, -64, 2240], [8, 8, 8]),
            ([5, 3, 5], [-2049, -64, 3071], [4, 8, 4]),
            ([5, 3, 5], [1023, -64, -1025], [1, 8, 1]),
            ([5, 3, 5], [30_000_000, 0, -30_000_000], [8, 1, 8]),
            ([5, 3, 5], [i32::MIN, 0, i32::MIN], [8, 1, 8]),
            ([5, 3, 5], [i32::MAX - 32, 0, i32::MAX - 32], [8, 1, 8]),
            // Also exercise wrapping, wide, sparse and single-column volumes.
            ([5, 3, 5], [i32::MAX - 12, 0, i32::MAX - 3], [8, 1, 8]),
            ([5, 3, 5], [4096, 0, -8192], [1024, 1, 1024]),
            ([2, 3, 2], [-4096, 0, 8192], [599, 1, 599]),
            ([1, 4, 1], [-15, 0, -17], [1, 1, 1]),
        ];
        for seed in [0, 12345, -1, i64::MIN, i64::MAX] {
            let sampler = EndIslandSampler::new(seed);
            let mut context = SamplerContext::default();
            let mut compare = |volume: DensityVolume| {
                let sentinel = 123.0_f32;
                let mut output = vec![sentinel; volume.size() + 1];
                sampler
                    .sample_volume(&mut context, &mut output, volume)
                    .unwrap();
                visit(volume, |index, position| {
                    let expected = sampler.sample_value(&mut context, position)?;
                    assert_eq!(
                        output[index].to_bits(),
                        expected.to_bits(),
                        "seed {seed}, position {position:?}, volume {volume:?}"
                    );
                    Ok(())
                })
                .unwrap();
                assert_eq!(output[volume.size()], sentinel);
                let mut short = vec![sentinel; volume.size() - 1];
                assert_eq!(
                    sampler.sample_volume(&mut context, &mut short, volume),
                    Err(DensityError::BufferTooShort.into())
                );
                assert!(short.iter().all(|&value| value == sentinel));
            };
            for (sizes, minimum, steps) in cases {
                compare(DensityVolume::new(sizes, minimum, steps).unwrap());
            }
            // Every signed remainder around both coordinate divisions, in a
            // neighborhood that straddles the central-island exclusion circle.
            for offset in -17..=17 {
                compare(
                    DensityVolume::new([5, 2, 5], [1024 + offset, -32, -offset], [3, 16, 5])
                        .unwrap(),
                );
            }
        }
        let sampler = EndIslandSampler::new(12345);
        assert!(
            sampler
                .volume_islands(DensityVolume::new([5, 2, 5], [-2049, 0, 3071], [4, 8, 4]).unwrap())
                .is_some()
        );
        for (sizes, minimum, steps) in [cases[7], cases[8], cases[10]] {
            assert!(
                sampler
                    .volume_islands(DensityVolume::new(sizes, minimum, steps).unwrap())
                    .is_none()
            );
        }
    }

    #[test]
    fn cell_range_is_the_graph_bound_and_sampler_is_pointwise() {
        let sampler = EndIslandSampler::new(12345);
        let cell = DensityVolume::new([4, 8, 4], [1920, 0, 2240], [1, 1, 1]).unwrap();
        let range = sampler
            .cell_range(&SamplerContext::default(), cell, &mut CellRangeMemo::default())
            .expect("end islands are splittable");
        assert!(range.min() <= -0.84375 && range.max() >= 0.5625, "{range:?}");
        let mut context = SamplerContext::default();
        for x in 1920..1924 {
            for z in 2240..2244 {
                let value = sampler.sample_value(&mut context, [x, 0, z]).unwrap();
                assert!(range.contains(value), "{x} {z} {value} {range:?}");
            }
        }
        assert!(is_pointwise(
            &Arc::new(sampler) as Arc<dyn DensitySampler>
        ));
    }

    #[test]
    fn island_scale_is_exact_integer_arithmetic_at_far_coordinates() {
        // Java `long` formula: (abs(x) * 3439 + abs(z) * 147) % 13 + 9.
        // The former `f32` evaluation already diverged at island x = 4879
        // (10.0 instead of 11.0) and at the 30M-block world edge
        // (island x = 1_875_000: 20.0 instead of 14.0).
        for (x, z, expected) in [
            (0_i64, 0_i64, 9.0_f32),
            (100, -200, 14.0),
            (4879, 0, 11.0),
            (-4879, 0, 11.0),
            (1_875_000, 0, 14.0),
            (134_217_728, -134_217_728, 19.0),
            (i64::MIN, i64::MAX, 15.0),
        ] {
            assert_eq!(
                EndIslandSampler::island_scale(x, z),
                expected,
                "island ({x}, {z})"
            );
            let swapped = EndIslandSampler::island_scale(z, x);
            assert!(
                (9.0..=21.0).contains(&swapped) && swapped.fract() == 0.0,
                "scale stays an integer in 9..=21 for island ({z}, {x}): {swapped}"
            );
        }
    }

    #[test]
    fn central_exclusion_zone_is_the_density_floor_for_every_seed_and_height() {
        // Every island center reachable from the origin lies inside the
        // central exclusion radius, so no candidate raises the height above
        // its -100 floor: (-100 - 8) / 128, independent of seed and Y.
        for seed in [0, 12345, -1, i64::MIN, i64::MAX] {
            let sampler = EndIslandSampler::new(seed);
            let mut context = SamplerContext::default();
            for y in [-64, 0, 255] {
                assert_eq!(
                    sampler.sample_value(&mut context, [0, y, 0]).unwrap(),
                    -0.84375,
                    "seed {seed}, y {y}"
                );
            }
        }
    }
}
