use super::*;

/// Coordinates fixed by the compiled single-axis or combined XZ slice node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceAxes {
    X(i32),
    Y(i32),
    Z(i32),
    Xz { x: i32, z: i32 },
}
impl SliceAxes {
    fn coordinates(self) -> [Option<i32>; 3] {
        match self {
            Self::X(x) => [Some(x), None, None],
            Self::Y(y) => [None, Some(y), None],
            Self::Z(z) => [None, None, Some(z)],
            Self::Xz { x, z } => [Some(x), None, Some(z)],
        }
    }
}

/// A y-fixed slice's plane: its input, the plane's corner (y fixed), and
/// its x/z sizes and steps (`SamplerContext::with_planes`). The input is
/// held weakly, not by raw address: the weak reference keeps the input's
/// allocation from being recycled by a different sampler while the plane
/// is kept, so a dropped sampler reused at the same address cannot
/// inherit a plane, yet the graph itself is not kept alive. The slice
/// node needs no identity of its own: two y-fixed slices over the same
/// input at the same coordinate (the corner's y) read the same plane.
#[derive(Clone, Debug)]
pub(super) struct PlaneKey {
    input: std::sync::Weak<dyn DensitySampler>,
    minimum: [i32; 3],
    sizes: [usize; 2],
    steps: [i32; 2],
}
impl PartialEq for PlaneKey {
    fn eq(&self, other: &Self) -> bool {
        self.input.ptr_eq(&other.input)
            && self.minimum == other.minimum
            && self.sizes == other.sizes
            && self.steps == other.steps
    }
}
impl Eq for PlaneKey {}
impl std::hash::Hash for PlaneKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        use std::hash::Hash as _;
        (self.input.as_ptr() as *const () as usize).hash(state);
        self.minimum.hash(state);
        self.sizes.hash(state);
        self.steps.hash(state);
    }
}

#[derive(Clone, Debug)]
pub struct SliceSampler {
    pub input: Arc<dyn DensitySampler>,
    pub axes: SliceAxes,
}
impl SliceSampler {
    /// The volume the input actually reads for `volume`: fixed axes collapse
    /// to size 1 at their coordinate, keeping the original steps, even on
    /// fixed axes, so cached children observe the complete descriptor.
    fn reduced(&self, volume: DensityVolume) -> Result<DensityVolume, SampleError> {
        let mut sizes = volume.sizes().map(|size| size as i32);
        let mut minimum = volume.minimum();
        for (axis, coordinate) in self.axes.coordinates().into_iter().enumerate() {
            if let Some(coordinate) = coordinate {
                sizes[axis] = 1;
                minimum[axis] = coordinate;
            }
        }
        Ok(DensityVolume::new(sizes, minimum, volume.steps())?)
    }
}
impl DensitySampler for SliceSampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        _memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // The slice's values over `cell` are exactly the input's values over
        // the reduced cell, so its bound is the input's bound there. Without
        // this the default `None` rejects terrain tiling for every graph
        // containing a slice (vanilla `minecraft:slice`, the surface search's
        // Y=0 wrapper, and the compiler's uniform-axis slices alike). A
        // fresh memo is required: the shared memo is keyed by sampler
        // identity for one cell, and recording reduced-cell bounds in it
        // would serve them to parents querying the same child over the
        // original cell.
        let reduced = self.reduced(cell).ok()?;
        self.input
            .cell_range_shared(context, reduced, &mut CellRangeMemo::default())
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(vec![&self.input])
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        mut position: [i32; 3],
    ) -> Result<f32, SampleError> {
        for (axis, fixed) in self.axes.coordinates().into_iter().enumerate() {
            if let Some(coordinate) = fixed {
                position[axis] = coordinate;
            }
        }
        self.input.sample_value(context, position)
    }

    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        let fixed = self.axes.coordinates();
        // An unchanged slice delegates directly and therefore retains the
        // child's tail and partial-write behavior.
        let reduced = self.reduced(volume)?;
        if reduced == volume {
            return self.input.sample_volume(context, buffer, volume);
        }
        let plane = (fixed[1].is_some() && context.planes.is_some()).then(|| {
            let [rx, _, rz] = reduced.sizes();
            let [step_x, _, step_z] = volume.steps();
            PlaneKey {
                input: Arc::downgrade(&self.input),
                minimum: reduced.minimum(),
                sizes: [rx, rz],
                steps: [step_x, step_z],
            }
        });
        if let Some(key) = &plane
            && let Some(samples) = context.planes.as_ref().and_then(|p| p.get(key))
        {
            spread(fixed, volume, reduced, samples, buffer);
            return Ok(());
        }
        context.with_buffer(reduced.size(), |context, samples| {
            self.input.sample_volume(context, samples, reduced)?;
            spread(fixed, volume, reduced, samples, buffer);
            if let (Some(key), Some(planes)) = (plane, &mut context.planes) {
                let mut stored = context.cache_buffers.pop().unwrap_or_default();
                stored.clear();
                stored.extend_from_slice(&samples[..reduced.size()]);
                planes.insert(key, stored);
            }
            Ok(())
        })
    }
}
/// Copies the `reduced` samples along the fixed axes of `volume`.
fn spread(
    fixed: [Option<i32>; 3],
    volume: DensityVolume,
    reduced: DensityVolume,
    samples: &[f32],
    buffer: &mut [f32],
) {
    let [sx, sy, sz] = volume.sizes();
    let [rx, ry, _] = reduced.sizes();
    for z in 0..sz {
        let source_z = if fixed[2].is_some() { 0 } else { z };
        for x in 0..sx {
            let source_x = if fixed[0].is_some() { 0 } else { x };
            let source = (source_x + source_z * rx) * ry;
            let target = (x + z * sx) * sy;
            let column = &mut buffer[target..target + sy];
            if fixed[1].is_some() {
                column.fill(samples[source]);
            } else {
                column.copy_from_slice(&samples[source..source + sy]);
            }
        }
    }
}
