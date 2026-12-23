use super::*;

#[derive(Clone, Copy, Debug)]
pub enum RoundMode {
    Floor,
    Round,
    Ceil,
    Truncate,
}
impl RoundMode {
    pub(super) fn integer(self, value: f32) -> f32 {
        match self {
            Self::Floor => (value as f64).floor() as f32,
            Self::Ceil => (value as f64).ceil() as f32,
            Self::Truncate => {
                if value > 0.0 {
                    (value as f64).floor() as f32
                } else {
                    (value as f64).ceil() as f32
                }
            }
            Self::Round => {
                // Java's float rounding: ties go toward positive infinity, NaNs
                // become zero, and the result saturates to Java's int domain.
                let bits = value.to_bits() as i32;
                let shift = 149 - ((bits >> 23) & 0xff);
                let rounded = if (0..32).contains(&shift) {
                    let mut significand = (bits & 0x7f_ffff) | 0x80_0000;
                    if bits < 0 {
                        significand = -significand;
                    }
                    ((significand >> shift) + 1) >> 1
                } else {
                    value as i32
                };
                rounded as f32
            }
        }
    }
    fn apply(self, input: f32, multiple: f32) -> f32 {
        if multiple == 0.0 {
            input
        } else {
            self.integer(input / multiple) * multiple
        }
    }
}

/// A missing multiple selects vanilla's literal-one specialization. A supplied
/// sampler is evaluated even when its value is zero or always one.
#[derive(Clone, Debug)]
pub struct RoundSampler {
    pub mode: RoundMode,
    pub input: Arc<dyn DensitySampler>,
    pub multiple: Option<Arc<dyn DensitySampler>>,
}
impl RoundSampler {
    fn sample_bulk(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: Option<&[u64]>,
    ) -> Result<(), SampleError> {
        if self.multiple.is_some() {
            check_exact_buffer(buffer, volume)?;
        } else {
            check_buffer(buffer, volume)?;
        }
        // A needed output depends on both operands at its own position, so
        // the same mask is forwarded to each child (as in `PowerSampler`).
        match needed {
            Some(needed) => self.input.sample_needed(context, buffer, volume, needed)?,
            None => self.input.sample_volume(context, buffer, volume)?,
        }
        if let Some(multiple) = &self.multiple {
            context.with_buffer(volume.size(), |context, scratch| {
                match needed {
                    Some(needed) => multiple.sample_needed(context, scratch, volume, needed)?,
                    None => multiple.sample_volume(context, scratch, volume)?,
                }
                for (input, multiple) in buffer.iter_mut().zip(scratch) {
                    *input = self.mode.apply(*input, *multiple);
                }
                Ok(())
            })
        } else {
            // Only the volume's own slots: the tail past `volume.size()`
            // keeps whatever the input left there, exactly as the
            // with-multiple path above (whose zip stops at the volume).
            for value in &mut buffer[..volume.size()] {
                *value = self.mode.integer(*value);
            }
            Ok(())
        }
    }
}
impl DensitySampler for RoundSampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        let input = self.input.cell_range_shared(context, cell, memo)?;
        let Some(multiple_sampler) = &self.multiple else {
            // Every mode is monotonic non-decreasing; a NaN endpoint bound
            // (floor/ceil/truncate of an infinite-or-NaN range) is NAI,
            // never a tiling rejection. Mirrors `GraphNode::Round` range.
            return Some(
                input
                    .map_monotonic(|v| self.mode.integer(v))
                    .unwrap_or(Interval::NAI)
                    .widened(),
            );
        };
        let multiple = multiple_sampler.cell_range_shared(context, cell, memo)?;
        // An unprovable operand bound is NAI, never dropped:
        // `encapsulating` below ignores NAI intervals, so without this
        // guard a multiple whose range is NAI (but whose value may be
        // e.g. 100 beside a 1.5 input, ceiling to 100) would be bounded
        // by the input range alone and a tiled cell could sign-fill
        // from a bound the rounded value escapes. Mirrors the NAI
        // guards in `RangeChoiceSampler`/`IntervalSelectSampler`. An
        // exactly-zero multiple is not NAI and still bounds to the
        // input, as `apply` returns it unchanged there.
        if input.is_nai() || multiple.is_nai() {
            return Some(Interval::NAI);
        }
        // Graph range for `Round`, plus the input itself: `apply` returns
        // the input unchanged wherever the multiple is exactly zero, a
        // case the divide/multiply interval path alone cannot bound.
        let rounded = input
            .divide_range(multiple)
            .map_monotonic(|v| self.mode.integer(v))
            .unwrap_or(Interval::NAI)
            .multiply_range(multiple);
        Some(
            Interval::encapsulating(&[input, rounded])
                .unwrap_or(Interval::NAI)
                .widened(),
        )
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        let mut inputs = vec![&self.input];
        if let Some(multiple) = &self.multiple {
            inputs.push(multiple);
        }
        Some(inputs)
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let input = self.input.sample_value(context, position)?;
        Ok(if let Some(multiple) = &self.multiple {
            self.mode
                .apply(input, multiple.sample_value(context, position)?)
        } else {
            self.mode.integer(input)
        })
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        self.sample_bulk(context, buffer, volume, None)
    }
    fn sample_needed(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        self.sample_bulk(context, buffer, volume, Some(needed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Unsplittable;
    impl DensitySampler for Unsplittable {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            Ok(1.5)
        }
    }

    fn cell() -> DensityVolume {
        DensityVolume::new([4, 8, 4], [0, 0, 0], [1, 1, 1]).unwrap()
    }

    #[test]
    fn cell_range_bounds_every_mode_and_propagates_unsplittable() {
        let context = SamplerContext::default();
        for mode in [
            RoundMode::Floor,
            RoundMode::Round,
            RoundMode::Ceil,
            RoundMode::Truncate,
        ] {
            let sampler = RoundSampler {
                mode,
                input: Arc::new(GradientSampler::new(
                    Axis::Y,
                    TilingMode::ClampToEdge,
                    0,
                    7,
                    -1.25,
                    2.75,
                )),
                multiple: None,
            };
            let range = sampler
                .cell_range(&context, cell(), &mut CellRangeMemo::default())
                .expect("round is splittable");
            let mut ctx = SamplerContext::default();
            for y in 0..8 {
                let value = sampler.sample_value(&mut ctx, [0, y, 0]).unwrap();
                assert!(range.contains(value), "{mode:?} y={y} value={value} range={range:?}");
            }
            assert!(is_pointwise(&Arc::new(sampler) as Arc<dyn DensitySampler>));
        }
        // Zero multiple returns the input: the bound must cover it.
        let sampler = RoundSampler {
            mode: RoundMode::Floor,
            input: Arc::new(ConstantSampler(1.5)),
            multiple: Some(Arc::new(ConstantSampler(0.0))),
        };
        let range = sampler
            .cell_range(&context, cell(), &mut CellRangeMemo::default())
            .unwrap();
        assert!(range.contains(1.5), "{range:?}");
        // A multiple with an unprovable (NAI) range must not be bounded
        // by the input alone: ceiling 1.5 to a multiple of 100 is 100,
        // far outside the input range `encapsulating` would keep after
        // dropping the NAI rounded interval.
        #[derive(Debug)]
        struct NaiRange(f32);
        impl DensitySampler for NaiRange {
            fn cell_range(
                &self,
                _: &SamplerContext,
                _: DensityVolume,
                _: &mut CellRangeMemo,
            ) -> Option<Interval> {
                Some(Interval::NAI)
            }
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(self.0)
            }
        }
        let sampler = RoundSampler {
            mode: RoundMode::Ceil,
            input: Arc::new(ConstantSampler(1.5)),
            multiple: Some(Arc::new(NaiRange(100.0))),
        };
        assert_eq!(
            sampler.sample_value(&mut SamplerContext::default(), [0, 0, 0]),
            Ok(100.0)
        );
        let range = sampler
            .cell_range(&context, cell(), &mut CellRangeMemo::default())
            .expect("round is splittable");
        assert!(range.is_nai(), "{range:?}");
        let sampler = RoundSampler {
            mode: RoundMode::Floor,
            input: Arc::new(Unsplittable),
            multiple: None,
        };
        assert!(
            sampler
                .cell_range(&context, cell(), &mut CellRangeMemo::default())
                .is_none()
        );
    }

    #[test]
    fn bulk_rounding_leaves_tail_and_needed_mask_is_forwarded() {
        // Gradient leaves the tail untouched (a constant input would fill
        // it), so the tail assertion isolates the rounding transform.
        let sampler = RoundSampler {
            mode: RoundMode::Floor,
            input: Arc::new(GradientSampler::new(
                Axis::Y,
                TilingMode::ClampToEdge,
                0,
                1,
                1.5,
                1.5,
            )),
            multiple: None,
        };
        let volume = DensityVolume::new([2, 2, 1], [0, 0, 0], [1, 1, 1]).unwrap();
        let mut buffer = vec![9.25; volume.size() + 1];
        sampler
            .sample_volume(&mut SamplerContext::default(), &mut buffer, volume)
            .unwrap();
        assert_eq!(&buffer[..volume.size()], &[1.0; 4]);
        assert_eq!(buffer[volume.size()], 9.25);
        #[derive(Debug)]
        struct Masked(std::sync::Arc<std::sync::Mutex<Vec<u64>>>);
        impl DensitySampler for Masked {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(1.5)
            }
            fn sample_needed(
                &self,
                _: &mut SamplerContext,
                buffer: &mut [f32],
                volume: DensityVolume,
                needed: &[u64],
            ) -> Result<(), SampleError> {
                *self.0.lock().unwrap() = needed.to_vec();
                buffer[..volume.size()].fill(1.5);
                Ok(())
            }
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sampler = RoundSampler {
            mode: RoundMode::Floor,
            input: Arc::new(Masked(seen.clone())),
            multiple: None,
        };
        let mut needed = vec![9.25; volume.size()];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut needed,
                volume,
                &[0b01, 0b10],
            )
            .unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![0b01, 0b10]);
        assert_eq!(needed, vec![1.0, 1.0, 1.0, 1.0]);
    }
}
