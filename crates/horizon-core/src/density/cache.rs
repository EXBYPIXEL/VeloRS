use super::*;

/// Largest cache id the bounded API accepts; the single owner of the bound
/// `SampleError::CacheIdOutOfRange`'s message also reports.
pub(super) const MAX_CACHE_ID: usize = 65535;

#[derive(Debug)]
pub(super) struct CacheCell {
    volume: Option<DensityVolume>,
    buffer: Vec<f32>,
    /// Exact last scalar position/value (Horizon/Java CacheOnce stores the
    /// three coordinates separately). A packed BlockPos key would alias
    /// positions 4096 apart in y or 2^26 apart in x/z and return a wrong
    /// cached value; `Option` also lets a legitimately NaN result hit.
    value: Option<([i32; 3], f32)>,
    active: bool,
}
impl Default for CacheCell {
    fn default() -> Self {
        Self {
            volume: None,
            buffer: Vec::new(),
            value: None,
            active: false,
        }
    }
}
impl SamplerContext {
    /// Cache cells belong to this evaluation context, never to shared samplers.
    pub fn cached() -> Self {
        Self {
            caches: Some(Vec::new()),
            ..Self::default()
        }
    }
    /// Far previews evaluate only the supplied lattice. Ordinary generation
    /// retains vanilla's dense strided-volume evaluation and rounding.
    pub fn sparse() -> Self {
        Self {
            sparse: true,
            ..Self::cached()
        }
    }
    /// Keeps each y-fixed slice's plane (a function of x and z only), so that
    /// sampling the same x/z lattice again, at other heights or another
    /// vertical step, reuses it. For one evaluation over one graph: far
    /// previews sample a tile coarsely, then again around its surface.
    pub fn with_planes(mut self) -> Self {
        self.planes = Some(Default::default());
        self
    }
    pub fn clear_caches(&mut self) {
        if let Some(caches) = &mut self.caches {
            for mut cell in caches.drain(..) {
                if cell.buffer.capacity() > 0 {
                    cell.buffer.clear();
                    self.cache_buffers.push(cell.buffer);
                }
            }
        }
    }
    fn prepare_cache(&mut self, id: usize) -> Result<bool, SampleError> {
        let Some(caches) = &mut self.caches else {
            return Ok(false);
        };
        if id >= caches.len() {
            caches.resize_with((id + 16) & !15, CacheCell::default);
        }
        if caches[id].active {
            return Err(SampleError::RecursiveCache);
        }
        Ok(true)
    }
    /// End the evaluation `prepare_cache` started for `id`, returning
    /// whether its cell is still the one that evaluation marked active.
    /// The input runs with `&mut SamplerContext`, so it may clear or
    /// reset the caches mid-evaluation (or panic, leaving the caller to
    /// retry without a reset): the cell can then be gone, or a fresh
    /// cell from the new epoch can sit at `id`. Only a still-active
    /// cell is ours to finish; anything else must neither be indexed
    /// into (the drained vector panics) nor receive this evaluation's
    /// result, which belongs to the epoch the clear ended.
    fn finish_cache(&mut self, id: usize) -> bool {
        match self.caches.as_mut().and_then(|caches| caches.get_mut(id)) {
            Some(cell) if cell.active => {
                cell.active = false;
                true
            }
            _ => false,
        }
    }
}

/// A compiled acyclic cache node. IDs are allocated by the graph compiler and
/// shared only for the same function. The bounded API accepts IDs 0..=65535.
#[derive(Clone, Debug)]
pub struct CachingDensitySampler {
    id: usize,
    input: Arc<dyn DensitySampler>,
}
impl CachingDensitySampler {
    pub fn new(id: usize, input: Arc<dyn DensitySampler>) -> Result<Self, SampleError> {
        if id > MAX_CACHE_ID {
            return Err(SampleError::CacheIdOutOfRange);
        }
        Ok(Self { id, input })
    }
    pub fn id(&self) -> usize {
        self.id
    }
}
impl DensitySampler for CachingDensitySampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        self.input.cell_range_shared(context, cell, memo)
    }

    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(vec![&self.input])
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        if !context.prepare_cache(self.id)? {
            return self.input.sample_value(context, position);
        }
        let cell = &mut context.caches.as_mut().unwrap()[self.id];
        if let Some((cached_position, value)) = cell.value
            && cached_position == position
        {
            return Ok(value);
        }
        if let Some(volume) = cell.volume
            && let Some(index) = volume.index_of_block(position)
        {
            return Ok(cell.buffer[index]);
        }
        cell.active = true;
        // A panicking input must not leave `active` set: every later
        // sample of this id would fail with `RecursiveCache` until a
        // reset, even though no evaluation is running any more.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.input.sample_value(&mut *context, position)
        }));
        let ours = context.finish_cache(self.id);
        let result = match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        };
        if ours
            && let Ok(value) = result
        {
            context.caches.as_mut().unwrap()[self.id].value = Some((position, value));
        }
        result
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        if !context.prepare_cache(self.id)? {
            return self.input.sample_volume(context, buffer, volume);
        }
        check_exact_buffer(buffer, volume)?;
        let cell = &mut context.caches.as_mut().unwrap()[self.id];
        if cell.volume == Some(volume) {
            buffer.copy_from_slice(&cell.buffer);
            return Ok(());
        }
        let mut cached = std::mem::take(&mut cell.buffer);
        if cached.capacity() == 0
            && let Some(recycled) = context.cache_buffers.pop()
        {
            cached = recycled;
        }
        // `resize` already zero-fills a fresh/recycled (cleared) buffer
        // and any growth beyond the reused length; only that reused
        // prefix still holds stale values that must be zeroed so
        // unwritten values stay deterministic. Zeroing just the prefix
        // avoids rewriting the growth `resize` just zero-filled.
        // Differential error tests use a reference arena with the same
        // zero-initialization.
        let stale = cached.len().min(volume.size());
        cached.resize(volume.size(), 0.0);
        cached[..stale].fill(0.0);
        // The buffer is about to be overwritten, so any previous volume
        // no longer describes it. Publish the new volume only on success:
        // recording it before evaluation made a failed fill (partial or
        // zero values) a permanent cache hit for later volume and scalar
        // samples instead of retrying the input.
        cell.volume = None;
        cell.active = true;
        // As in `sample_value`, a panicking input must not leave
        // `active` set (or lose the taken buffer).
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.input.sample_volume(&mut *context, &mut cached, volume)
        }));
        let ours = context.finish_cache(self.id);
        if let Ok(Ok(())) = &result {
            buffer.copy_from_slice(&cached);
        }
        if ours {
            let cell = &mut context.caches.as_mut().unwrap()[self.id];
            cell.buffer = cached;
            if matches!(&result, Ok(Ok(()))) {
                cell.volume = Some(volume);
            }
        } else if cached.capacity() > 0 {
            // The caches were cleared mid-evaluation, so this buffer
            // belongs to no cell; recycle it instead of dropping the
            // allocation, exactly as `clear_caches` would have.
            cached.clear();
            context.cache_buffers.push(cached);
        }
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Fails its first volume fill after writing a partial value, then
    /// succeeds; scalar samples always succeed with a distinct value.
    #[derive(Debug)]
    struct FlakyVolume {
        volume_calls: Arc<AtomicUsize>,
    }
    impl DensitySampler for FlakyVolume {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(7.0)
        }
        fn sample_volume(
            &self,
            _: &mut SamplerContext,
            buffer: &mut [f32],
            _: DensityVolume,
        ) -> Result<(), SampleError> {
            if self.volume_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                buffer[0] = 9.0;
                return Err(SampleError::RecursiveCache);
            }
            buffer.fill(7.0);
            Ok(())
        }
    }

    /// Fills the whole buffer on its first volume call after each reset,
    /// then writes only the first value, leaving the rest unwritten.
    #[derive(Debug)]
    struct ShrinkingWrites {
        volume_calls: Arc<AtomicUsize>,
    }
    impl DensitySampler for ShrinkingWrites {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(7.0)
        }
        fn sample_volume(
            &self,
            _: &mut SamplerContext,
            buffer: &mut [f32],
            _: DensityVolume,
        ) -> Result<(), SampleError> {
            if self.volume_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                buffer.fill(7.0);
            } else {
                buffer[0] = 8.0;
            }
            Ok(())
        }
    }

    #[test]
    fn failed_volume_fill_is_not_cached() {
        let volume_calls = Arc::new(AtomicUsize::new(0));
        let cached = CachingDensitySampler::new(
            0,
            Arc::new(FlakyVolume {
                volume_calls: volume_calls.clone(),
            }),
        )
        .unwrap();
        let mut context = SamplerContext::cached();
        let volume = DensityVolume::new([2, 1, 1], [0; 3], [1; 3]).unwrap();
        let mut buffer = vec![-1.0; 2];

        assert_eq!(
            cached.sample_volume(&mut context, &mut buffer, volume),
            Err(SampleError::RecursiveCache)
        );
        assert_eq!(buffer, [-1.0, -1.0]);
        // The partial 9.0 from the failed fill must not be served as a
        // scalar cache hit; the input is evaluated instead.
        assert_eq!(cached.sample_value(&mut context, [0, 0, 0]).unwrap(), 7.0);
        // Retrying the same volume re-evaluates the input rather than
        // returning the failed fill as a successful hit.
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(buffer, [7.0, 7.0]);
        assert_eq!(volume_calls.load(Ordering::Relaxed), 2);
        // A successful fill is cached as before.
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(volume_calls.load(Ordering::Relaxed), 2);
        // A different volume reuses the non-empty buffer and refills it.
        let wider = DensityVolume::new([3, 1, 1], [0; 3], [1; 3]).unwrap();
        let mut wide_buffer = vec![-1.0; 3];
        cached
            .sample_volume(&mut context, &mut wide_buffer, wider)
            .unwrap();
        assert_eq!(wide_buffer, [7.0, 7.0, 7.0]);
        assert_eq!(volume_calls.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn unwritten_volume_values_stay_zero_when_buffer_grows_or_shrinks() {
        let volume_calls = Arc::new(AtomicUsize::new(0));
        let cached = CachingDensitySampler::new(
            0,
            Arc::new(ShrinkingWrites {
                volume_calls: volume_calls.clone(),
            }),
        )
        .unwrap();
        let mut context = SamplerContext::cached();
        let narrow = DensityVolume::new([2, 1, 1], [0; 3], [1; 3]).unwrap();
        let wide = DensityVolume::new([4, 1, 1], [0; 3], [1; 3]).unwrap();

        // Grow: the reused prefix held [7.0, 7.0]; only the first value
        // is rewritten, so the stale second value must read as zero,
        // like the growth `resize` zero-filled.
        let mut buffer = vec![-1.0; 2];
        cached
            .sample_volume(&mut context, &mut buffer, narrow)
            .unwrap();
        assert_eq!(buffer, [7.0, 7.0]);
        let mut wide_buffer = vec![-1.0; 4];
        cached
            .sample_volume(&mut context, &mut wide_buffer, wide)
            .unwrap();
        assert_eq!(wide_buffer, [8.0, 0.0, 0.0, 0.0]);

        // Shrink: refill a wider buffer fully, then reuse it for the
        // narrow volume writing only the first value.
        volume_calls.store(0, Ordering::Relaxed);
        let mid = DensityVolume::new([3, 1, 1], [0; 3], [1; 3]).unwrap();
        let mut mid_buffer = vec![-1.0; 3];
        cached
            .sample_volume(&mut context, &mut mid_buffer, mid)
            .unwrap();
        assert_eq!(mid_buffer, [7.0, 7.0, 7.0]);
        cached
            .sample_volume(&mut context, &mut buffer, narrow)
            .unwrap();
        assert_eq!(buffer, [8.0, 0.0]);
    }

    /// Panics on its first scalar and first volume call, then succeeds.
    #[derive(Debug)]
    struct PanicsOnce {
        value_calls: Arc<AtomicUsize>,
        volume_calls: Arc<AtomicUsize>,
    }
    impl DensitySampler for PanicsOnce {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            if self.value_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                panic!("scalar boom");
            }
            Ok(7.0)
        }
        fn sample_volume(
            &self,
            _: &mut SamplerContext,
            buffer: &mut [f32],
            _: DensityVolume,
        ) -> Result<(), SampleError> {
            if self.volume_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                panic!("volume boom");
            }
            buffer.fill(7.0);
            Ok(())
        }
    }

    #[test]
    fn panicking_input_does_not_leave_cache_active() {
        let value_calls = Arc::new(AtomicUsize::new(0));
        let volume_calls = Arc::new(AtomicUsize::new(0));
        let cached = CachingDensitySampler::new(
            0,
            Arc::new(PanicsOnce {
                value_calls: value_calls.clone(),
                volume_calls: volume_calls.clone(),
            }),
        )
        .unwrap();
        let mut context = SamplerContext::cached();

        // Retrying without a reset must re-evaluate, not report a
        // recursion that is no longer running.
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cached.sample_value(&mut context, [0; 3])
        }))
        .is_err());
        assert_eq!(cached.sample_value(&mut context, [0; 3]).unwrap(), 7.0);
        assert_eq!(value_calls.load(Ordering::Relaxed), 2);

        let volume = DensityVolume::new([2, 1, 1], [0; 3], [1; 3]).unwrap();
        let mut buffer = vec![-1.0; 2];
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cached.sample_volume(&mut context, &mut buffer, volume)
        }))
        .is_err());
        assert_eq!(buffer, [-1.0, -1.0]);
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(buffer, [7.0, 7.0]);
        assert_eq!(volume_calls.load(Ordering::Relaxed), 2);
    }

    /// Clears the context's caches during its first scalar and first
    /// volume evaluation, then behaves like a plain constant.
    #[derive(Debug)]
    struct ClearsOnce {
        value_calls: Arc<AtomicUsize>,
        volume_calls: Arc<AtomicUsize>,
    }
    impl DensitySampler for ClearsOnce {
        fn sample_value(
            &self,
            context: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            if self.value_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                context.clear_caches();
            }
            Ok(7.0)
        }
        fn sample_volume(
            &self,
            context: &mut SamplerContext,
            buffer: &mut [f32],
            _: DensityVolume,
        ) -> Result<(), SampleError> {
            if self.volume_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                context.clear_caches();
            }
            buffer.fill(7.0);
            Ok(())
        }
    }

    #[test]
    fn clearing_caches_mid_evaluation_neither_panics_nor_caches() {
        let value_calls = Arc::new(AtomicUsize::new(0));
        let volume_calls = Arc::new(AtomicUsize::new(0));
        let cached = CachingDensitySampler::new(
            0,
            Arc::new(ClearsOnce {
                value_calls: value_calls.clone(),
                volume_calls: volume_calls.clone(),
            }),
        )
        .unwrap();
        let mut context = SamplerContext::cached();

        // The result belongs to the epoch the clear ended, so the next
        // sample re-evaluates; that evaluation caches normally.
        assert_eq!(cached.sample_value(&mut context, [0; 3]).unwrap(), 7.0);
        assert_eq!(cached.sample_value(&mut context, [0; 3]).unwrap(), 7.0);
        assert_eq!(value_calls.load(Ordering::Relaxed), 2);
        assert_eq!(cached.sample_value(&mut context, [0; 3]).unwrap(), 7.0);
        assert_eq!(value_calls.load(Ordering::Relaxed), 2);

        let volume = DensityVolume::new([2, 1, 1], [0; 3], [1; 3]).unwrap();
        let mut buffer = vec![-1.0; 2];
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(buffer, [7.0, 7.0]);
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(volume_calls.load(Ordering::Relaxed), 2);
        cached
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert_eq!(volume_calls.load(Ordering::Relaxed), 2);
    }
}
