use super::*;

/// Both operands evaluate in base/exponent order, including zero and one bases.
#[derive(Clone, Debug)]
pub struct PowerSampler {
    pub base: Arc<dyn DensitySampler>,
    pub exponent: Arc<dyn DensitySampler>,
}
impl PowerSampler {
    fn sample_bulk(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: Option<&[u64]>,
    ) -> Result<(), SampleError> {
        check_exact_buffer(buffer, volume)?;
        // Both operands evaluate in base/exponent order, as in
        // `sample_value`: no zero/one-base shortcut may skip the exponent.
        // A needed output depends on both operands at its own position, so
        // the same mask is forwarded to each child. Sanitize it first, as
        // selection/spline/noise do: a mask that is too short, longer than
        // the column count, or over more than 64 Ys is unusable and means
        // every value is needed. Forwarding it raw let a child that indexes
        // `needed[column]` read/write past the volume (or panic on an
        // exact-sized buffer) instead of falling back to the full volume.
        let needed = needed.and_then(|needed| usable_mask(needed, volume));
        match needed {
            Some(needed) => self.base.sample_needed(context, buffer, volume, needed)?,
            None => self.base.sample_volume(context, buffer, volume)?,
        }
        context.with_buffer(volume.size(), |context, scratch| {
            match needed {
                Some(needed) => {
                    self.exponent
                        .sample_needed(context, scratch, volume, needed)?
                }
                None => self.exponent.sample_volume(context, scratch, volume)?,
            }
            for (base, exponent) in buffer.iter_mut().zip(scratch) {
                *base = super::arithmetic::java_power_f32(*base, *exponent);
            }
            Ok(())
        })
    }
}
impl DensitySampler for PowerSampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        let base = self.base.cell_range_shared(context, cell, memo)?;
        let exponent = self.exponent.cell_range_shared(context, cell, memo)?;
        // Pure arithmetic is always splittable: an unprovable power bound
        // is NAI (bulk path for this cell), never None. This mirrors
        // `graph::DensityGraph::range`, which bounds `GraphNode::Power`
        // with the same operation.
        Some(base.power(exponent).widened())
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(vec![&self.base, &self.exponent])
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let base = self.base.sample_value(context, position)?;
        let exponent = self.exponent.sample_value(context, position)?;
        Ok(super::arithmetic::java_power_f32(base, exponent))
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

/// Only sqrt/identity/square/cube receive the negative-exponent reciprocal.
/// Other exponents return directly from vanilla's signed fallback sampler.
pub fn compile_constant_exponent(
    base: Arc<dyn DensitySampler>,
    exponent: f32,
) -> Arc<dyn DensitySampler> {
    let positive: Arc<dyn DensitySampler> = match exponent.abs() {
        0.5 => Arc::new(UnarySampler {
            input: base,
            operation: UnaryOp::Sqrt,
        }),
        1.0 => base,
        2.0 => Arc::new(UnarySampler {
            input: base,
            operation: UnaryOp::Square,
        }),
        3.0 => Arc::new(UnarySampler {
            input: base,
            operation: UnaryOp::Cube,
        }),
        _ => {
            return Arc::new(UnarySampler {
                input: base,
                operation: UnaryOp::PowerExponent(exponent as f64),
            });
        }
    };
    if exponent < 0.0 {
        Arc::new(UnarySampler {
            input: positive,
            operation: UnaryOp::Reciprocal,
        })
    } else {
        positive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct UnboundedSampler;
    impl DensitySampler for UnboundedSampler {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(1.0)
        }
    }

    #[test]
    fn power_is_splittable_pointwise_and_forwards_needed_mask() {
        let sampler: Arc<dyn DensitySampler> = Arc::new(PowerSampler {
            base: Arc::new(ConstantSampler(2.0)),
            exponent: Arc::new(ConstantSampler(3.0)),
        });
        assert!(is_pointwise(&sampler));
        let volume = DensityVolume::new([1; 3], [0; 3], [1; 3]).unwrap();
        let range = sampler
            .cell_range(&SamplerContext::default(), volume, &mut CellRangeMemo::default())
            .expect("pure arithmetic must not reject tiling");
        assert!(!range.is_nai());
        assert!(range.min() <= 8.0 && range.max() >= 8.0);
        let mut output = [0.0];
        sampler
            .sample_needed(&mut SamplerContext::default(), &mut output, volume, &[1])
            .unwrap();
        assert_eq!(output, [8.0]);

        // A child that rejects tiling still rejects the whole power node.
        let unbounded = PowerSampler {
            base: Arc::new(ConstantSampler(2.0)),
            exponent: Arc::new(UnboundedSampler),
        };
        assert_eq!(
            unbounded.cell_range(
                &SamplerContext::default(),
                volume,
                &mut CellRangeMemo::default()
            ),
            None
        );
    }
    #[test]
    fn power_sanitizes_needed_mask_before_forwarding_to_children() {
        // Records whether each child got the full volume (`None`) or a
        // needed mask (`Some`), and fills its constant either way.
        #[derive(Debug)]
        struct Recorder {
            value: f32,
            seen: std::sync::Arc<std::sync::Mutex<Vec<Option<Vec<u64>>>>>,
        }
        impl DensitySampler for Recorder {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(self.value)
            }
            fn sample_volume(
                &self,
                _: &mut SamplerContext,
                buffer: &mut [f32],
                volume: DensityVolume,
            ) -> Result<(), SampleError> {
                self.seen.lock().unwrap().push(None);
                buffer[..volume.size()].fill(self.value);
                Ok(())
            }
            fn sample_needed(
                &self,
                _: &mut SamplerContext,
                buffer: &mut [f32],
                volume: DensityVolume,
                needed: &[u64],
            ) -> Result<(), SampleError> {
                self.seen.lock().unwrap().push(Some(needed.to_vec()));
                buffer[..volume.size()].fill(self.value);
                Ok(())
            }
        }
        let make = |value: f32| {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            (
                Arc::new(Recorder {
                    value,
                    seen: seen.clone(),
                }) as Arc<dyn DensitySampler>,
                seen,
            )
        };
        let (base, base_seen) = make(2.0);
        let (exponent, exponent_seen) = make(3.0);
        let sampler = PowerSampler { base, exponent };

        // Oversized mask over a 2-column volume: only the volume's own
        // columns may reach either child, in base/exponent order.
        let volume = DensityVolume::new([2, 2, 1], [0; 3], [1; 3]).unwrap();
        let mut output = [0.0; 4];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut output,
                volume,
                &[0b01, 0b10, u64::MAX, u64::MAX],
            )
            .unwrap();
        assert_eq!(output, [8.0; 4]);
        assert_eq!(*base_seen.lock().unwrap(), [Some(vec![0b01, 0b10])]);
        assert_eq!(*exponent_seen.lock().unwrap(), [Some(vec![0b01, 0b10])]);

        // Too-short mask: unusable, so both children fall back to the
        // full volume instead of indexing past the mask.
        sampler
            .sample_needed(&mut SamplerContext::default(), &mut output, volume, &[1])
            .unwrap();
        assert_eq!(output, [8.0; 4]);
        assert_eq!(base_seen.lock().unwrap()[1], None);
        assert_eq!(exponent_seen.lock().unwrap()[1], None);

        // More than 64 Ys cannot be masked at all: same full fallback.
        let tall = DensityVolume::new([1, 65, 1], [0; 3], [1; 3]).unwrap();
        let mut tall_output = [0.0; 65];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut tall_output,
                tall,
                &[u64::MAX],
            )
            .unwrap();
        assert_eq!(tall_output, [8.0; 65]);
        assert_eq!(base_seen.lock().unwrap()[2], None);
        assert_eq!(exponent_seen.lock().unwrap()[2], None);
    }

}
