use super::*;

/// The unsliced search primitive. Compiled terrain graphs wrap this in a Y=0
/// slice through `compile_surface_search`, so their upper bound is horizontal.
#[derive(Clone, Debug)]
pub struct FindTopSurfaceSampler {
    density: Arc<dyn DensitySampler>,
    upper_bound: Arc<dyn DensitySampler>,
    lower_bound: i32,
    cell_height: i32,
}
impl FindTopSurfaceSampler {
    pub fn new(
        density: Arc<dyn DensitySampler>,
        upper_bound: Arc<dyn DensitySampler>,
        lower_bound: i32,
        cell_height: i32,
    ) -> Result<Self, SampleError> {
        if cell_height <= 0 {
            return Err(DensityError::NonpositiveSteps.into());
        }
        Ok(Self {
            density,
            upper_bound,
            lower_bound,
            cell_height,
        })
    }
    fn find_surface_from(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
        upper: f32,
    ) -> Result<i32, SampleError> {
        // Java divides the (double) upper bound by the cell height in
        // double precision before `Mth.floor`. Dividing in f32 first can
        // round a quotient just below an integer up to that integer, which
        // starts the search one cell above the floored upper bound and can
        // return a surface higher than the bound itself.
        let quotient = upper as f64 / self.cell_height as f64;
        // `Mth.floor(double)` is `Math.floor` with a saturating
        // double-to-int conversion (NaN becomes zero).
        let floor = quotient.floor() as i32;
        let y = floor.wrapping_mul(self.cell_height);
        if y <= self.lower_bound {
            return Ok(self.lower_bound);
        }
        // The heights this search probes, so a mod density sampler fills the whole column once
        // instead of being sampled height by height. Only bounded columns take the batched path;
        // the probes themselves and every vanilla node keep their scalar evaluation.
        const BATCHED_PROBES_LIMIT: i64 = 16_384;
        let step = self.cell_height as i64;
        let probes = (y as i64 - self.lower_bound as i64) / step + 1;
        let column = (probes <= BATCHED_PROBES_LIMIT)
            .then(|| ProbeColumn::new(x, z, y, self.cell_height, probes as usize));
        context.with_probe_column(column, |context| {
            let mut y = y;
            while y >= self.lower_bound {
                if self.density.sample_value(context, [x, y, z])? > 0.0 {
                    return Ok(y);
                }
                // Malformed manually constructed bounds can otherwise wrap and
                // loop forever; serialized vanilla terrain bounds do not reach this.
                y = y
                    .checked_sub(self.cell_height)
                    .ok_or(SampleError::SurfaceSearchOverflow)?;
            }
            Ok(self.lower_bound)
        })
    }
}
impl DensitySampler for FindTopSurfaceSampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // Both children are checked for splittability even though only the
        // upper bound bounds the result: the density is probed at heights
        // outside `cell`, so an unsplittable density must still reject
        // tiling. The result itself is `lower_bound` or a probed height at
        // or below the (floored) upper bound, the same bound
        // `DensityGraph::range` gives `GraphNode::Surface`. Without it the
        // default `None` rejects terrain tiling for every graph containing
        // `find_top_surface` (preliminary surface level included), even
        // through its Y=0 slice wrapper.
        self.density.cell_range_shared(context, cell, memo)?;
        let upper = self.upper_bound.cell_range_shared(context, cell, memo)?;
        if upper.is_nai() {
            return Some(Interval::NAI);
        }
        let lower = self.lower_bound as f32;
        Some(
            Interval::new(
                lower,
                super::arithmetic::java_max(lower, upper.max()),
            )
            .unwrap_or(Interval::NAI)
            .widened(),
        )
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        [x, y, z]: [i32; 3],
    ) -> Result<f32, SampleError> {
        let upper = self.upper_bound.sample_value(context, [x, y, z])?;
        Ok(self.find_surface_from(context, x, z, upper)? as f32)
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(output, volume)?;
        if volume.sizes()[1] != 1 {
            return Err(SampleError::SurfaceRequiresSingleLayer);
        }
        self.upper_bound.sample_volume(context, output, volume)?;
        visit(volume, |index, [x, _, z]| {
            output[index] = self.find_surface_from(context, x, z, output[index])? as f32;
            Ok(())
        })
    }
}

pub fn compile_surface_search(
    density: Arc<dyn DensitySampler>,
    upper_bound: Arc<dyn DensitySampler>,
    lower_bound: i32,
    cell_height: i32,
) -> Result<SliceSampler, SampleError> {
    Ok(SliceSampler {
        input: Arc::new(FindTopSurfaceSampler::new(
            density,
            upper_bound,
            lower_bound,
            cell_height,
        )?),
        axes: SliceAxes::Y(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Unsplittable;
    impl DensitySampler for Unsplittable {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            Ok(1.0)
        }
    }

    #[test]
    fn cell_range_bounds_surface_and_propagates_unsplittable() {
        let cell = DensityVolume::new([4, 8, 4], [0, 0, 0], [1, 1, 1]).unwrap();
        let context = SamplerContext::default();
        // Density positive only at y <= 8; upper bound 20, cell height 4:
        // probes 20, 16, 12, 8 -> surface 8, inside [lower, upper].
        let sampler = FindTopSurfaceSampler::new(
            Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::ClampToEdge,
                8,
                9,
                1.0,
                -1.0,
            )),
            Arc::new(ConstantSampler(20.0)),
            -64,
            4,
        )
        .unwrap();
        let range = sampler
            .cell_range(&context, cell, &mut CellRangeMemo::default())
            .expect("surface search is splittable");
        let value = sampler
            .sample_value(&mut SamplerContext::default(), [0, 0, 0])
            .unwrap();
        assert_eq!(value, 8.0);
        assert!(range.contains(value), "{range:?}");
        // Through the compiled Y=0 slice wrapper too.
        let sliced = compile_surface_search(
            Arc::new(ConstantSampler(1.0)),
            Arc::new(ConstantSampler(20.0)),
            -64,
            4,
        )
        .unwrap();
        assert!(
            sliced
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .is_some()
        );
        let sampler = FindTopSurfaceSampler::new(
            Arc::new(Unsplittable),
            Arc::new(ConstantSampler(20.0)),
            -64,
            4,
        )
        .unwrap();
        assert!(
            sampler
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .is_none()
        );
    }

    #[test]
    fn first_probe_never_starts_above_the_floored_upper_bound() {
        // 18_874_376 / 9 = 2_097_152.888..., so the floored start height is
        // 2_097_152 * 9 = 18_874_368. In f32 the quotient rounds up to
        // exactly 2_097_153.0, which used to start the search at 18_874_377,
        // above the upper bound. The density is positive throughout
        // 18_874_368..=18_874_377, so the first probe decides the result.
        #[derive(Debug)]
        struct PositiveBand;
        impl DensitySampler for PositiveBand {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                position: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(if (18_874_368..=18_874_377).contains(&position[1]) {
                    1.0
                } else {
                    -1.0
                })
            }
        }
        let sampler = FindTopSurfaceSampler::new(
            Arc::new(PositiveBand),
            Arc::new(ConstantSampler(18_874_376.0)),
            -64,
            9,
        )
        .unwrap();
        assert_eq!(
            sampler.sample_value(&mut SamplerContext::default(), [0, 0, 0]),
            Ok(18_874_368.0)
        );
    }
}
