//! Compiled density samplers for Java Edition 26.3.
//!
//! Evaluation primitives and an initial graph compiler; complete terrain
//! generation is pending. Bulk evaluation retains its own floating-point path.
//!
//! Single-owner structure: this module is the one density-sampling owner.
//! Every sampler kind lives here behind [`DensitySampler`], compiled only
//! through [`graph::DensityCompiler`]; shared scalar primitives have one
//! home each (`arithmetic::java_power`/`java_power_f32`/`java_min`/
//! `java_max`/`clamp`, `cache::MAX_CACHE_ID`) and other files route to
//! them instead of restating casts, bounds, or formulas. Two look-alikes
//! are deliberately NOT merged, because merging would change output:
//! `interpolation::lerp` (plain `first + alpha * (second - first)`) vs
//! `selection::interpolate` (alpha 0/1 shortcuts, which differ when the
//! unselected end is NaN/infinite), and scalar `sample_value` vs bulk
//! `sample_volume` (distinct vanilla floating-point paths, above).
//!
//! Production surface (grep of `src/` + `crates/` outside `density/`,
//! tests excluded; demotion pass, no cargo run): defined here and named
//! by root/`horizon-world` production callers are [`DensitySampler`],
//! [`SamplerContext`], [`SampleError`], [`ConstantSampler`],
//! [`GradientSampler`]/[`TilingMode`], [`NoiseSampler`],
//! [`ShiftedNoiseSampler`], [`CellRangeMemo`], [`LatticeSamples`] and
//! `graph`; likewise the beardifier set, the world-field set except
//! `EmptyBlender`, `EndIslandSampler`, `CachingDensitySampler`,
//! `InterpolatedSampler`, `Interval`, `RoundMode`,
//! `CubicSpline`/`SplinePoint`/`SplineSampler`,
//! `FindTopSurfaceSampler`, and
//! `BlendedNoise`/`DistanceMetric`/`ShiftNoiseKind`/
//! `compile_shift_noise`. [`ProbeColumn`] and its
//! `index`/`count`/`fill`/`fill_slot` stay `pub` because
//! `horizon-world`'s mod-density sampler consumes the
//! [`SamplerContext::probe_column`] return; `ProbeColumn::new` and
//! `SamplerContext::with_probe_column` have only the in-crate
//! `surface` caller, so they are `pub(crate)`. [`is_pointwise`] has no
//! external production caller (in-crate `interpolation` plus a
//! `horizon-world` `#[cfg(test)]` caller), so it is `pub(crate)` in
//! production and `pub` only under `test`/`test-support`.
//!
//! Demoted re-exports (no caller at all outside `density/` in `src/` or
//! `crates/`, compile-enforced): `pub(crate)` -- `RoundSampler`,
//! `PowerSampler`, `compile_constant_exponent`, `SliceAxes`,
//! `SliceSampler`, `compile_surface_search`, `BinaryOp`,
//! `BinarySampler`, `UnaryOp`, `UnarySampler`, `DensityValue`,
//! `IntervalSelectSampler`, `InvalidIntervals`, `LerpSampler`,
//! `RangeChoiceSampler`, `DistanceToPointSampler` (all still reached
//! in-crate, chiefly by `graph::compiler`); `#[cfg(test)] pub(crate)`
//! -- `EmptyBlender`, `BlendedFbmSet`, `create_blended_fbm` (in-crate
//! tests only). Demotion removes external surface only; it does not by
//! itself prove in-crate liveness of any sampler kind.
//!
//! Not demotable from this file alone: `IntervalError`,
//! `SplineError` and `MultipointSpline` are named by no external
//! caller, but they are the error/variant surface of the `pub`
//! `Interval`/`CubicSpline`; demoting only these re-exports would leak
//! a private interface, so that waits on the `interval`/`spline`
//! owners. This header and demotion are not a PASS, live, vanilla or
//! phone proof: the BDS gate below is unchanged and a snapshot build
//! is still owed.
//!
//! FLIP TAKEN 2026-12-19 on EXBY's decision: biome climate samples
//! the Horizon router climate roots via `worldgen::Gen::climate_at`
//! (`DensityEngine::climate`, quart-cached). Gate reading EXBY
//! chose: zero biome-id flips vs the former local path, measured
//! on the BDS harvest (261,120 quart cells, 3 seeds, climates
//! bit-identical); the 10,159 flips vs real BDS biomes are the
//! pre-existing mismatch, documented and still owed, and
//! BUILDER_OFFSET stays unverified. The evidence plan below is
//! the historical record of how the flip was gated.
//! The flip is replacing the `climate_at` body with that router sampling
//! (quart inputs only, one cached context owned by that graph alone),
//! then deleting the local climate composition it obsoletes. Evidence
//! required first, none of which exists yet: (1) offline quantized
//! (x10000) agreement of router `climate_sampler` vs `Climate::sample`
//! plus the depth root at surface AND cave quart cells — self-consistency
//! only, not proof; (2) a BDS 1.21.50 black-box harvest for fixed seeds
//! (biome ids / climate targets over surface and underground quart cells)
//! showing zero biome-id flips vs the current local path, with any flip
//! investigated as evaluation-order/cache or depth-root drift, never
//! averaged away; (3) EXBY's phone test before any vanilla claim. Until
//! (2) passes, router climate is not the biome authority and no parity
//! may be claimed. Full plan: `src/density.rs` header, "`climate_sampler`
//! BDS-gated plan". Pinned here toward (1), self-consistency only: the
//! climate-field shape's bulk path agrees with its scalar path at x10000
//! quantization over quart-stepped surface/cave cells, the scalar field
//! is exactly Y-invariant (depth stays a separate root), and the field
//! is pointwise with every bulk value inside its `cell_range` bound
//! (`noise_cell_range_tests`). That is not BDS evidence and does not
//! take the flip. EXBY decision 2026-12-18 04:55 Tehran: build from
//! our own BDS black-box measurements, invent no numbers, do not sit
//! idle — [`bds_climate`] now encodes the stored measured evidence
//! (BDS origin biomes/thresholds, 2026-12-14 harvest baselines) and
//! the flip evaluator (surface + cave quart agreement within one
//! quantized unit, every measured origin biome reproduced through
//! the router path). The `climate_at` caller swap itself stays with
//! the integrator outside `density/`; a `Ready` verdict is support
//! from measured evidence, not a fresh harvest or a vanilla claim.
//!
//! One flip gate, not two: that evaluator alone never saw a BDS
//! biome-id harvest, and the root crate's duplicate
//! `src/density.rs::ClimateFlipEvidence::ready` alone never saw
//! axis agreement or the measured origin biomes, so either passing
//! in isolation could be mistaken for flip authorisation.
//! [`climate_flip_gate`] below is the single reference both must
//! pass together: it runs the evaluator itself on the supplied
//! samples/origins and ANDs that verdict with harvest evidence
//! ready, accepting no precomputed `Ready` from either half alone;
//! [`ClimateFlipEvidence`] here is its canonical evidence type
//! (this crate is the dependency direction the root can re-export,
//! deleting its duplicate — integrator work outside this file).
//! Nothing here activates the flip, supplies harvest counts, or
//! changes `climate_at`; default/empty evidence stays `Blocked`.
use crate::{
    geometry::Axis,
    noise::{DensityError, DensityVolume, Noise},
};
use std::sync::Arc;

pub mod bds_climate;
pub use bds_climate::{ClimateFlipDecision, ClimateFlipReport, QuartClimateSample};

/// BDS-harvest half of the climate flip gate (module header):
/// quart cells whose BDS biome id was compared against the
/// router-climate winner, split surface/cave because the depth
/// axis only bites underground, and how many flipped biome id.
/// Carries no harvest of its own and invents none: the default
/// is the honest current state (nothing harvested), and only
/// counts from a real BDS harvest supplied by the integrator
/// can satisfy [`Self::ready`]. Canonical home for the root
/// crate's duplicate `src/density.rs::ClimateFlipEvidence`
/// (same fields and pass rule), which the integrator replaces
/// with a re-export of this type; until then the two must not
/// be treated as interchangeable evidence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClimateFlipEvidence {
    pub surface_quart_cells: usize,
    pub cave_quart_cells: usize,
    pub biome_id_flips: usize,
}

impl ClimateFlipEvidence {
    /// Quart cells actually compared (surface + cave).
    /// Saturating: caller-supplied counts near `usize::MAX`
    /// must not wrap (release) or panic (debug) into a small
    /// compared count.
    pub const fn compared_quart_cells(&self) -> usize {
        self.surface_quart_cells
            .saturating_add(self.cave_quart_cells)
    }

    /// Harvest pass rule, mechanically: zero biome-id flips
    /// over a harvest that really compared both surface and
    /// cave quart cells, so a vacuous zero-flip count on zero
    /// cells cannot authorise the flip. Necessary, not
    /// sufficient: [`climate_flip_gate`] also requires the
    /// measured-evidence evaluator, and even then the switch
    /// itself is the integrator's, after EXBY's phone test.
    pub const fn ready(&self) -> bool {
        self.surface_quart_cells > 0
            && self.cave_quart_cells > 0
            && self.biome_id_flips == 0
    }
}

/// The one climate flip gate (module header): `Ready` only
/// when BOTH disconnected halves pass together. This function
/// is the single reference for that conjunction: it runs
/// [`bds_climate::evaluate_climate_flip`] itself on `samples`
/// and `origin_climates` (surface + cave quart agreement
/// within one quantized unit and every measured BDS origin
/// biome reproduced through the router path) and ANDs the
/// verdict with [`ClimateFlipEvidence::ready`] (zero biome-id
/// flips over a real surface + cave BDS harvest). It accepts
/// no precomputed report, so neither half's `Ready` can be
/// presented to it in isolation: axis agreement is not a
/// biome harvest, and harvest counts say nothing about axis
/// drift or origin biomes. The report is returned alongside
/// the decision for diagnosis only; its axis flips are never
/// converted into biome-id flips or vice versa. This gate
/// authorises nothing by itself and activates no flip: the
/// `climate_at` caller swap stays with the integrator, and
/// EXBY's phone test still gates any vanilla claim.
pub fn climate_flip_gate(
    samples: &[QuartClimateSample],
    origin_climates: &[(i64, [f64; 5])],
    evidence: &ClimateFlipEvidence,
) -> (ClimateFlipDecision, ClimateFlipReport) {
    let report = bds_climate::evaluate_climate_flip(samples, origin_climates);
    let decision = if report.decision == ClimateFlipDecision::Ready && evidence.ready() {
        ClimateFlipDecision::Ready
    } else {
        ClimateFlipDecision::Blocked
    };
    (decision, report)
}

mod beardifier;
pub use beardifier::{
    Beardifier, JigsawJunction, KernelJunction, KernelPiece, RigidPiece, StructureBounds,
    TerrainAdjustment, TerrainKernel,
};
mod cache;
mod cells;
mod world_fields;
pub use world_fields::{
    BlendDensitySampler, ContextBoundSampler, DensityBlender, WorldField, WorldFields,
};
#[cfg(test)]
pub(crate) use world_fields::EmptyBlender;
mod end_islands;
pub use end_islands::EndIslandSampler;
pub mod graph;
pub use cache::CachingDensitySampler;
mod arithmetic;
mod interpolation;
mod interval;
pub use interpolation::InterpolatedSampler;
pub use interval::{Interval, IntervalError};
mod rounding;
mod selection;
pub use rounding::RoundMode;
pub(crate) use rounding::RoundSampler;
mod power;
pub(crate) use power::{PowerSampler, compile_constant_exponent};
mod slice;
pub(crate) use slice::{SliceAxes, SliceSampler};
mod spline;
pub use spline::{CubicSpline, MultipointSpline, SplineError, SplinePoint, SplineSampler};
mod surface;
pub use surface::FindTopSurfaceSampler;
pub(crate) use surface::compile_surface_search;
mod terrain_noise;
pub(crate) use arithmetic::{BinaryOp, BinarySampler, UnaryOp, UnarySampler};
pub(crate) use selection::{
    DensityValue, IntervalSelectSampler, InvalidIntervals, LerpSampler, RangeChoiceSampler,
};
pub use terrain_noise::{BlendedNoise, DistanceMetric, ShiftNoiseKind, compile_shift_noise};
pub(crate) use terrain_noise::DistanceToPointSampler;
#[cfg(test)]
pub(crate) use terrain_noise::{BlendedFbmSet, create_blended_fbm};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleError {
    Volume(DensityError),
    ZeroGradientPeriod,
    ExactBufferSizeRequired,
    CacheIdOutOfRange,
    RecursiveCache,
    SurfaceRequiresSingleLayer,
    SurfaceSearchOverflow,
}
impl From<DensityError> for SampleError {
    fn from(value: DensityError) -> Self {
        Self::Volume(value)
    }
}
impl std::fmt::Display for SampleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Volume(error) => error.fmt(f),
            Self::SurfaceRequiresSingleLayer => {
                f.write_str("surface search requires a single Y layer")
            }
            Self::SurfaceSearchOverflow => {
                f.write_str("surface search crossed the integer height domain")
            }
            Self::CacheIdOutOfRange => {
                write!(f, "density cache id exceeds {}", cache::MAX_CACHE_ID)
            }
            Self::RecursiveCache => f.write_str("density cache reentered its own evaluation"),
            Self::ExactBufferSizeRequired => {
                f.write_str("this density sampler requires exactly a volume-sized output")
            }
            Self::ZeroGradientPeriod => {
                f.write_str("repeating gradient has a zero coordinate period")
            }
        }
    }
}
impl std::error::Error for SampleError {}

/// Worker-owned temporary storage. Samplers can be shared across workers; their
/// scratch buffers cannot. World fields are immutable for an evaluation context.
#[derive(Debug, Default)]
pub struct SamplerContext {
    scratch: Vec<Vec<f32>>,
    tiles: Option<cells::Tiles>,
    cache_buffers: Vec<Vec<f32>>,
    caches: Option<Vec<cache::CacheCell>>,
    fields: WorldFields,
    sparse: bool,
    /// Planes of y-fixed slices already sampled (`with_planes`).
    planes: Option<std::collections::HashMap<slice::PlaneKey, Vec<f32>>>,
    /// Lattice samples kept by interpolated samplers' aligned volumes.
    capture: Option<Vec<LatticeSamples>>,
    /// Known lattice samples interpolated samplers may read instead of
    /// sampling their (pointwise) input again.
    lattice: Vec<LatticeSamples>,
    /// The column `find_top_surface` is probing, so a mod density sampler can fill
    /// the whole column once instead of being sampled height by height.
    probe_batch: Option<ProbeBatch>,
}
/// A descending column of heights probed at one x/z: `top`, `top - step`, ..., `count`
/// values in total.
#[derive(Clone, Copy, Debug)]
pub struct ProbeColumn {
    x: i32,
    z: i32,
    top: i32,
    step: i32,
    count: usize,
}
impl ProbeColumn {
    pub(crate) fn new(x: i32, z: i32, top: i32, step: i32, count: usize) -> Self {
        // The one production caller (`surface::find_surface_from`) always
        // passes a positive step and count. Mod samplers consume the
        // column inside sampling, so an invalid
        // column normalizes to empty (inert: no index, zero-size fill)
        // instead of panicking in release builds on the division in
        // `index` or the subtraction in `fill_slot`.
        let (step, count) = if step <= 0 || count == 0 {
            (step.max(1), 0)
        } else {
            (step, count)
        };
        Self {
            x,
            z,
            top,
            step,
            count,
        }
    }
    /// The probe index of `position`, when it is one of this column's heights.
    pub fn index(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        if x != self.x || z != self.z {
            return None;
        }
        let delta = self.top as i64 - y as i64;
        let step = self.step as i64;
        if delta < 0 || delta % step != 0 {
            return None;
        }
        let index = (delta / step) as usize;
        (index < self.count).then_some(index)
    }
    pub fn count(&self) -> usize {
        self.count
    }
    /// `(origin, step, count)` of the one ascending-y fill covering this column.
    pub fn fill(&self) -> ([i32; 3], [i32; 3], [usize; 3]) {
        // Saturate rather than wrap if a hand-built column's bottom leaves
        // the i32 height domain; bounded production columns never reach it.
        let bottom = if self.count == 0 {
            self.top
        } else {
            (self.top as i64 - (self.count as i64 - 1) * self.step as i64)
                .clamp(i32::MIN as i64, i32::MAX as i64) as i32
        };
        (
            [self.x, bottom, self.z],
            [0, self.step, 0],
            [1, self.count, 1],
        )
    }
    /// The slot in a [`Self::fill`] buffer holding probe `index` (fills ascend while probes
    /// descend).
    pub fn fill_slot(&self, index: usize) -> usize {
        self.count.saturating_sub(1).saturating_sub(index)
    }
}
#[derive(Debug)]
struct ProbeBatch {
    column: ProbeColumn,
    values: crate::fast_hash::FxHashMap<usize, Vec<f32>>,
}
/// An interpolated sampler's input values over a volume on its cell lattice.
#[derive(Clone, Debug)]
pub struct LatticeSamples {
    /// The interpolated sampler's identity.
    sampler: (u64, usize),
    volume: DensityVolume,
    values: Arc<[f32]>,
}
impl SamplerContext {
    fn with_buffer<T>(
        &mut self,
        size: usize,
        sample: impl FnOnce(&mut Self, &mut [f32]) -> Result<T, SampleError>,
    ) -> Result<T, SampleError> {
        let mut buffer = self.scratch.pop().unwrap_or_default();
        buffer.resize(size, 0.0);
        let result = sample(self, &mut buffer);
        self.scratch.push(buffer);
        result
    }
    /// Start an independent evaluation, retaining only temporary scratch buffers.
    /// Cached scalar/volume results and world bindings must not cross chunks or
    /// graphs, whose cache IDs can refer to different functions.
    pub fn reset(&mut self) {
        self.clear_caches();
        // Tile corners are cached samples of the previous evaluation, not
        // a mode like `sparse`/`planes`/`caches` (whose containers stay,
        // emptied): they must not cross into the next chunk or graph.
        // Outside `sample_terrain` this is already `None`; clearing also
        // covers a context recovered after a panicking sampler.
        self.tiles = None;
        self.fields = WorldFields::default();
        if let Some(planes) = &mut self.planes {
            for (_, mut buf) in planes.drain() {
                if buf.capacity() > 0 {
                    buf.clear();
                    self.cache_buffers.push(buf);
                }
            }
        }
        self.capture = None;
        self.lattice = Vec::new();
        self.probe_batch = None;
    }
    /// The column `find_top_surface` is probing, if any.
    pub fn probe_column(&self) -> Option<ProbeColumn> {
        self.probe_batch.as_ref().map(|batch| batch.column)
    }
    /// The column's cached fill values for sampler `key`, calling `build` once when that
    /// sampler has not filled the column yet.
    pub fn cached_probe_column(&mut self, key: usize, build: impl FnOnce() -> Vec<f32>) -> &[f32] {
        let batch = self.probe_batch.as_mut().expect("probe column");
        // `entry` already yields the stored value; indexing the map
        // again would hash `key` a second time for the same slot.
        batch.values.entry(key).or_insert_with(build)
    }
    /// Run `probe` with `column` as the active probe column, restoring the previous one
    /// afterwards.
    pub(crate) fn with_probe_column<T>(
        &mut self,
        column: Option<ProbeColumn>,
        probe: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(
            &mut self.probe_batch,
            column.map(|column| ProbeBatch {
                column,
                values: crate::fast_hash::FxHashMap::default(),
            }),
        );
        let result = probe(self);
        self.probe_batch = previous;
        result
    }
    /// Keep the input samples of interpolated samplers sampled on their own
    /// cell lattice from now until [`Self::take_lattice_capture`].
    pub fn capture_lattice(&mut self) {
        self.capture = Some(Vec::new());
    }
    pub fn take_lattice_capture(&mut self) -> Vec<LatticeSamples> {
        self.capture.take().unwrap_or_default()
    }
    /// Lattice samples (captured with the same samplers) that interpolated
    /// samplers with a pointwise input reuse instead of sampling it again.
    pub fn set_lattice(&mut self, lattice: Vec<LatticeSamples>) {
        self.lattice = lattice;
    }
    pub fn clear_lattice(&mut self) {
        self.lattice = Vec::new();
    }
    /// Release retained storage between worlds or after unusually large work.
    /// This is `reset` plus dropping the buffer pools `reset` retains for
    /// reuse: the cache cells, planes, lattice/capture/probe samples and
    /// world-field bindings are cached densities of the previous
    /// evaluation, so keeping them would both retain the megabytes this
    /// call exists to give back (the sole production caller is the
    /// generator worker's `release`) and let a context reused for another
    /// world/graph serve the previous graph's cached values under the
    /// same cache ids. Construction modes survive, exactly as in `reset`:
    /// `sparse`, the (now empty) cache/plane containers, so the context
    /// stays usable and every value is remade on demand. The containers
    /// themselves are replaced, not just emptied: `reset` drains the
    /// cache cells and planes, but a drained `Vec`/`HashMap` keeps its
    /// capacity, and the cache-cell vector alone is sized to the largest
    /// cache id seen (up to 65536 cells), so clearing only the pools
    /// retained that allocation past the release.
    pub fn clear_scratch(&mut self) {
        self.reset();
        self.scratch = Vec::new();
        self.cache_buffers = Vec::new();
        if self.caches.is_some() {
            self.caches = Some(Vec::new());
        }
        if self.planes.is_some() {
            self.planes = Some(Default::default());
        }
    }
}

/// Per-query results of [`DensitySampler::cell_range`], keyed by sampler
/// identity. One query covers one cell under an unchanging context, so the
/// memo is created fresh for each query and dropped with it: a result from
/// before interpolation corners were captured can never be reused after.
pub type CellRangeMemo = crate::fast_hash::FxHashMap<usize, Option<Interval>>;

pub trait DensitySampler: std::fmt::Debug + Send + Sync {
    /// Bound a terrain cell. None rejects tiling the graph. NAI keeps the
    /// cell on the bulk path. Before capture every child must be checked.
    /// Children are reached through [`Self::cell_range_shared`], adding
    /// `memo` to every entry in the graph.
    fn cell_range(
        &self,
        _context: &SamplerContext,
        _cell: DensityVolume,
        _memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        None
    }
    /// [`Self::cell_range`] with each distinct sampler evaluated at most
    /// once per query. A sampler shared by several parents (the same `Arc`
    /// reached along several paths) is otherwise re-walked on every path,
    /// which turns a shared subgraph into a tree and can cost exponential
    /// time in the sharing depth. Composite samplers must route child
    /// queries through this helper instead of calling `cell_range`.
    fn cell_range_shared(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        let key = std::ptr::from_ref(self) as *const () as usize;
        if let Some(range) = memo.get(&key) {
            return *range;
        }
        let range = self.cell_range(context, cell, memo);
        memo.insert(key, range);
        range
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError>;

    /// The slice length is the logical buffer size. Some samplers fill its tail;
    /// others leave it untouched. A short buffer is rejected before any writes.
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        visit(volume, |index, position| {
            buffer[index] = self.sample_value(context, position)?;
            Ok(())
        })
    }

    /// [`Self::sample_volume`] for a caller that reads only the Ys set in `needed`: bit `y` of
    /// `needed[column]`, X/Z columns in buffer order. The other values may differ. A mask with
    /// no bit for every Y of every column (more than 64 Ys, or too few columns) means every
    /// value is needed: implementations must fall back to the full volume, never index or
    /// shift past the mask (see `usable_mask`).
    fn sample_needed(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        _needed: &[u64],
    ) -> Result<(), SampleError> {
        self.sample_volume(context, buffer, volume)
    }
    /// `Some(inputs)` when each value `sample_volume` writes depends only on
    /// its own block position and on the same values of `inputs`: never on
    /// the volume's origin, extent or other samples, nor on world fields.
    /// Values of a pointwise graph (see [`is_pointwise`]) can then be taken
    /// from another volume over the same lattice. `None` (the default) is the
    /// conservative answer.
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        None
    }
}
/// Whether every sampler reachable from `root` is pointwise.
// No external production caller (see module header): `pub(crate)` in
// production, `pub` only for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn is_pointwise(root: &Arc<dyn DensitySampler>) -> bool {
    is_pointwise_inner(root)
}
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn is_pointwise(root: &Arc<dyn DensitySampler>) -> bool {
    is_pointwise_inner(root)
}
fn is_pointwise_inner(root: &Arc<dyn DensitySampler>) -> bool {
    let mut seen = crate::fast_hash::FxHashSet::default();
    let mut stack = vec![root];
    while let Some(sampler) = stack.pop() {
        if !seen.insert(Arc::as_ptr(sampler) as *const () as usize) {
            continue;
        }
        match sampler.pointwise_inputs() {
            Some(inputs) => stack.extend(inputs),
            None => return false,
        }
    }
    true
}
/// `sample_needed` with a mask of needed Ys, `sample_volume` without one.
fn sample_with(
    sampler: &dyn DensitySampler,
    context: &mut SamplerContext,
    buffer: &mut [f32],
    volume: DensityVolume,
    needed: Option<&[u64]>,
) -> Result<(), SampleError> {
    match needed {
        Some(needed) => sampler.sample_needed(context, buffer, volume, needed),
        None => sampler.sample_volume(context, buffer, volume),
    }
}
/// A [`DensitySampler::sample_needed`] mask that has a bit for every Y of every column of
/// `volume`; any other mask means every value is needed. Entries past the
/// volume's column count are dropped: a longer mask (a reused caller
/// buffer) is usable, but forwarding it raw let a downstream sampler or
/// `Noise::add_to_needed` that iterates the mask write columns outside
/// the volume -- into the buffer tail, or past an exact-sized buffer.
fn usable_mask(needed: &[u64], volume: DensityVolume) -> Option<&[u64]> {
    let [size_x, size_y, size_z] = volume.sizes();
    let columns = size_x * size_z;
    (size_y <= 64 && needed.len() >= columns).then(|| &needed[..columns])
}
/// The Ys of each column (one bit per Y, if at most 64) a caller that needs `needed` (all of
/// them without a mask) reads from a sampler it consults only where `reads(values[index])`.
fn needed_where(
    values: &[f32],
    volume: DensityVolume,
    needed: Option<&[u64]>,
    reads: impl Fn(f32) -> bool,
) -> Option<Vec<u64>> {
    let size_y = volume.sizes()[1];
    if size_y > 64 {
        return None;
    }
    let columns = values[..volume.size()].chunks_exact(size_y);
    Some(
        columns
            .enumerate()
            .map(|(column, values)| {
                let mask = needed.map_or(u64::MAX, |needed| needed[column]);
                if mask == 0 {
                    // Nothing in this column is read downstream, so
                    // scanning its values with `reads` cannot change
                    // the (zero) result.
                    return 0;
                }
                let read = (values.iter().enumerate())
                    .fold(0, |bits, (y, &value)| bits | u64::from(reads(value)) << y);
                read & mask
            })
            .collect(),
    )
}
fn check_buffer(buffer: &[f32], volume: DensityVolume) -> Result<(), SampleError> {
    if buffer.len() < volume.size() {
        Err(DensityError::BufferTooShort.into())
    } else {
        Ok(())
    }
}
fn check_exact_buffer(buffer: &[f32], volume: DensityVolume) -> Result<(), SampleError> {
    check_buffer(buffer, volume)?;
    if buffer.len() != volume.size() {
        Err(SampleError::ExactBufferSizeRequired)
    } else {
        Ok(())
    }
}
fn visit(
    volume: DensityVolume,
    mut cell: impl FnMut(usize, [i32; 3]) -> Result<(), SampleError>,
) -> Result<(), SampleError> {
    let [sx, sy, sz] = volume.sizes();
    let mut index = 0;
    for z in 0..sz {
        // Loop indices are in range by construction, so `coordinate`
        // (the computation `block` wraps) needs no bounds check or
        // `unwrap` per cell on this default bulk path.
        let bz = volume.coordinate(2, z);
        for x in 0..sx {
            let bx = volume.coordinate(0, x);
            for y in 0..sy {
                cell(index, [bx, volume.coordinate(1, y), bz])?;
                index += 1;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct ConstantSampler(pub f32);
impl DensitySampler for ConstantSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        _: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // A NaN constant is splittable but unprovable (NAI), never a
        // tiling rejection, matching `noise_cell_range` and the gradient
        // sampler's non-finite bound; sign fills never fire on NAI, so
        // tiled cells still sample it exactly.
        Some(Interval::exact(self.0).map_or(Interval::NAI, Interval::widened))
    }

    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(Vec::new())
    }
    fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
        Ok(self.0)
    }
    fn sample_volume(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        buffer.fill(self.0);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TilingMode {
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

#[derive(Clone, Copy, Debug)]
pub struct GradientSampler {
    axis: Axis,
    tiling: TilingMode,
    from: i32,
    to: i32,
    period: i32,
    value: f32,
    factor: f32,
}
impl GradientSampler {
    pub fn new(
        axis: Axis,
        tiling: TilingMode,
        from: i32,
        to: i32,
        from_value: f32,
        to_value: f32,
    ) -> Self {
        let period = to.wrapping_sub(from);
        Self {
            axis,
            tiling,
            from,
            to,
            period,
            value: from_value,
            // A zero period clamps every coordinate onto `from` (distance
            // 0), so the factor must be 0: dividing by the period made it
            // infinite/NaN and `value + 0 * factor` NaN at every position.
            // Repeat modes reject the zero period in `compute` instead.
            factor: if period == 0 {
                0.0
            } else {
                (to_value - from_value) / period as f32
            },
        }
    }
    pub fn compute(&self, coordinate: i32) -> Result<f32, SampleError> {
        let distance = match self.tiling {
            TilingMode::ClampToEdge => coordinate
                .clamp(self.from.min(self.to), self.from.max(self.to))
                .wrapping_sub(self.from),
            TilingMode::Repeat | TilingMode::MirroredRepeat => {
                if self.period == 0 {
                    return Err(SampleError::ZeroGradientPeriod);
                }
                let delta = coordinate.wrapping_sub(self.from);
                // Java floorDiv/floorMod wrap MIN / -1, and round toward -infinity.
                let mut cycle = delta.wrapping_div(self.period);
                let mut remainder = delta.wrapping_rem(self.period);
                if remainder != 0 && (delta ^ self.period) < 0 {
                    cycle = cycle.wrapping_sub(1);
                    remainder = remainder.wrapping_add(self.period);
                }
                if self.tiling == TilingMode::MirroredRepeat && cycle & 1 != 0 {
                    self.period.wrapping_sub(remainder)
                } else {
                    remainder
                }
            }
        };
        Ok(self.value + distance as f32 * self.factor)
    }
}
impl DensitySampler for GradientSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        cell: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        let axis = self.axis as usize;
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for i in 0..cell.sizes()[axis] {
            let v = self.compute(cell.coordinate(axis, i)).ok()?;
            if !v.is_finite() {
                return Some(Interval::NAI);
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
        Some(Interval::new(lo, hi).ok()?.widened())
    }

    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(Vec::new())
    }
    fn sample_value(&self, _: &mut SamplerContext, position: [i32; 3]) -> Result<f32, SampleError> {
        self.compute(position[self.axis as usize])
    }
    fn sample_volume(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        let [sx, sy, sz] = volume.sizes();
        if self.axis == Axis::Y {
            // Columns are contiguous along y: compute the first, copy it.
            let columns = sx * sz;
            for y in 0..sy {
                let value = self.compute(volume.coordinate(1, y))?;
                if columns != 0 {
                    buffer[y] = value;
                }
            }
            for column in 1..columns {
                buffer.copy_within(0..sy, column * sy);
            }
            return Ok(());
        }
        for coordinate in 0..volume.sizes()[self.axis as usize] {
            let value = self.compute(volume.coordinate(self.axis as usize, coordinate))?;
            match self.axis {
                Axis::X => {
                    for z in 0..sz {
                        let start = (coordinate + z * sx) * sy;
                        buffer[start..start + sy].fill(value);
                    }
                }
                Axis::Y => unreachable!("filled above"),
                Axis::Z => {
                    let start = coordinate * sx * sy;
                    buffer[start..start + sx * sy].fill(value);
                }
            }
        }
        Ok(())
    }
}

/// Global output bound of a noise, as the graph range analysis already
/// bounds a `Noise` node (`graph::DensityGraph::range`): the noise's own
/// declared range, widened like every other `cell_range`. A NaN range is
/// splittable but unprovable (NAI), never a tiling rejection, matching
/// `terrain_noise::ShiftBSampler`. This proves nothing about BDS parity;
/// it only stops noise-bearing graphs (every climate field included)
/// from rejecting `sample_terrain` tiling outright.
fn noise_cell_range(noise: &dyn Noise) -> Interval {
    match noise.range() {
        Ok([min, max]) => Interval::new(min, max).unwrap_or(Interval::NAI),
        Err(_) => Interval::NAI,
    }
    .widened()
}

/// [`noise_cell_range`] for a scaled sampler. Scales move the sample
/// point, never the output range — but only while the point stays
/// finite: a NaN/infinite scale (or one so large the scaled coordinate
/// overflows) makes the point NaN/infinite, the noise's periodic wrap
/// of that is NaN, and the sampled value escapes the declared range.
/// That is splittable but unprovable (NAI), never a tiling rejection,
/// matching the NaN-constant and non-finite-gradient bounds. The
/// `2^32` factor bounds the worst scaled coordinate (`|coord| <= 2^31`)
/// to half the f64 range, so adding a finite shift stays finite too.
fn scaled_noise_cell_range(sampler: &NoiseSampler) -> Interval {
    let finite_point = |scale: f64| (scale * 4_294_967_296.0).is_finite();
    if finite_point(sampler.xz_scale) && finite_point(sampler.y_scale) {
        noise_cell_range(sampler.noise.as_ref())
    } else {
        Interval::NAI
    }
}

#[derive(Clone, Debug)]
pub struct NoiseSampler {
    pub noise: Arc<dyn Noise>,
    pub xz_scale: f64,
    pub y_scale: f64,
}
impl DensitySampler for NoiseSampler {
    fn cell_range(
        &self,
        _: &SamplerContext,
        _: DensityVolume,
        _: &mut CellRangeMemo,
    ) -> Option<Interval> {
        Some(scaled_noise_cell_range(self))
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(Vec::new())
    }
    fn sample_value(
        &self,
        _: &mut SamplerContext,
        [x, y, z]: [i32; 3],
    ) -> Result<f32, SampleError> {
        Ok(self.noise.get3(
            x as f64 * self.xz_scale,
            y as f64 * self.y_scale,
            z as f64 * self.xz_scale,
        ))
    }
    fn sample_volume(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        self.fill_noise(buffer, volume, None)
    }
    fn sample_needed(
        &self,
        _: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        // Same fallback as the shifted/selection/spline samplers: an
        // unusable mask means every value is needed. Forwarding it raw
        // let a `Noise` impl that indexes `needed[column]` (the trait
        // doc promises a bit per column) panic on a short mask, or
        // shift past bit 63 on a taller-than-64 volume; the in-tree
        // noises filter internally, so their output is unchanged.
        self.fill_noise(buffer, volume, usable_mask(needed, volume))
    }
}
impl NoiseSampler {
    /// The one bulk-fill owner for `sample_volume`/`sample_needed`:
    /// reject a short buffer before any write, zero the whole buffer
    /// (tail included, as both paths always did), then add the noise
    /// at amplitude 1.0 -- masked to `needed` Ys when a mask is given,
    /// every Y otherwise. The two trait paths must not restate this
    /// prologue: a path that skipped the zero-fill would add noise
    /// onto stale caller values instead of replacing them.
    fn fill_noise(
        &self,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: Option<&[u64]>,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        buffer.fill(0.0);
        match needed {
            Some(needed) => Ok(self.noise.add_to_needed(
                buffer,
                volume,
                self.xz_scale,
                self.y_scale,
                1.0,
                needed,
            )?),
            None => Ok(self
                .noise
                .add_to_volume(buffer, volume, self.xz_scale, self.y_scale, 1.0)?),
        }
    }
}

/// Compiled XZ or XYZ shifted noise. `None` selects vanilla's XZ specialization;
/// it must not add a synthetic zero Y shift (that would change signed zeros).
#[derive(Clone, Debug)]
pub struct ShiftedNoiseSampler {
    pub source: NoiseSampler,
    pub shift_x: Arc<dyn DensitySampler>,
    pub shift_y: Option<Arc<dyn DensitySampler>>,
    pub shift_z: Arc<dyn DensitySampler>,
}
impl DensitySampler for ShiftedNoiseSampler {
    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        // Every shift child must be checked before capture: a shift that
        // cannot be split rejects tiling even though its bound is unused,
        // because shifts only move the sample point and the output stays
        // within the source noise's range. This is the climate-field
        // shape (`compile_shift_noise` ShiftA/ShiftB over a shifted
        // source), so climate roots no longer reject tiling by default.
        // The bound is not wholly unused, though: a shift whose bound is
        // NAI or non-finite may move the point to NaN/infinity, where
        // the sampled value escapes the source range (see
        // `scaled_noise_cell_range`), so the result is then NAI —
        // splittable, sampled exactly, never sign-filled from a bound
        // the NaN sample does not satisfy. All children are still
        // checked first, so an unsplittable shift rejects tiling even
        // beside an unprovable one.
        let shift_x = self.shift_x.cell_range_shared(context, cell, memo)?;
        let shift_y = match &self.shift_y {
            Some(shift_y) => Some(shift_y.cell_range_shared(context, cell, memo)?),
            None => None,
        };
        let shift_z = self.shift_z.cell_range_shared(context, cell, memo)?;
        let finite_shift = |range: Interval| {
            !range.is_nai() && range.min().is_finite() && range.max().is_finite()
        };
        if finite_shift(shift_x) && shift_y.is_none_or(finite_shift) && finite_shift(shift_z) {
            Some(scaled_noise_cell_range(&self.source))
        } else {
            Some(Interval::NAI)
        }
    }
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(
            [
                Some(&self.shift_x),
                self.shift_y.as_ref(),
                Some(&self.shift_z),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let x = position[0] as f64 * self.source.xz_scale
            + self.shift_x.sample_value(context, position)? as f64;
        let mut y = position[1] as f64 * self.source.y_scale;
        if let Some(shift) = &self.shift_y {
            y += shift.sample_value(context, position)? as f64;
        }
        let z = position[2] as f64 * self.source.xz_scale
            + self.shift_z.sample_value(context, position)? as f64;
        Ok(self.source.noise.get3(x, y, z))
    }
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        self.sample_shifted(context, buffer, volume, None)
    }
    fn sample_needed(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        // The output at a position reads only the three shifts at that
        // same position, so the mask forwards unchanged: a shift that
        // honours it (a spline coordinate, a masked noise) no longer
        // evaluates the whole volume for a masked caller, and the
        // final noise evaluation itself is likewise restricted to the
        // needed positions. The needed positions stay bit-exact
        // against `sample_volume` because their shifts are exact
        // there. Unneeded positions may carry whatever the shifts
        // left there, as the trait allows.
        // An unusable mask (taller than 64, or short) falls back to the
        // full volume, like every other masked sampler here.
        self.sample_shifted(context, buffer, volume, usable_mask(needed, volume))
    }
}
impl ShiftedNoiseSampler {
    fn sample_shifted(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
        needed: Option<&[u64]>,
    ) -> Result<(), SampleError> {
        check_buffer(buffer, volume)?;
        sample_with(&*self.shift_x, context, buffer, volume, needed)?;
        if let Some(shift_y) = &self.shift_y {
            context.with_buffer(volume.size(), |context, y| {
                sample_with(&**shift_y, context, y, volume, needed)?;
                context.with_buffer(volume.size(), |context, z| {
                    sample_with(&*self.shift_z, context, z, volume, needed)?;
                    self.sample_shifted_volume(buffer, volume, Some(y), z, needed)
                })
            })
        } else {
            context.with_buffer(volume.size(), |context, z| {
                sample_with(&*self.shift_z, context, z, volume, needed)?;
                self.sample_shifted_volume(buffer, volume, None, z, needed)
            })
        }
    }
    fn sample_shifted_volume(
        &self,
        buffer: &mut [f32],
        volume: DensityVolume,
        shift_y: Option<&[f32]>,
        shift_z: &[f32],
        needed: Option<&[u64]>,
    ) -> Result<(), SampleError> {
        const CHUNK: usize = 64;
        let [sx, sy, sz] = volume.sizes();
        // A mask needing every Y of every column is the full volume:
        // keep the contiguous direct-write batch path for it (and for
        // the unmasked caller) instead of paying the scatter below.
        // `usable_mask` already guaranteed `sy <= 64` and one entry
        // per column when a mask is present.
        let needed = needed.filter(|needed| {
            let full = if sy == 64 { u64::MAX } else { (1_u64 << sy) - 1 };
            needed.iter().any(|&bits| bits & full != full)
        });
        let xz_scale = self.source.xz_scale;
        let y_scale = self.source.y_scale;
        let mut xs = [0.0_f64; CHUNK];
        let mut ys = [0.0_f64; CHUNK];
        let mut zs = [0.0_f64; CHUNK];
        let mut indices = [0_usize; CHUNK];
        let mut batch_len = 0;
        let mut index = 0;
        for z_i in 0..sz {
            let base_z = f64::from(volume.coordinate(2, z_i)) * xz_scale;
            for x_i in 0..sx {
                let base_x = f64::from(volume.coordinate(0, x_i)) * xz_scale;
                // No mask means every Y is needed; do not synthesise
                // `u64::MAX` and shift it by `y_i`: `sy` may exceed 64
                // (a valid volume, and the unusable-mask fallback), where
                // the shift overflows and panics in debug builds. A real
                // mask is only present when `usable_mask` proved
                // `sy <= 64`, so shifting its bits is in range.
                let bits = needed.map(|needed| needed[z_i * sx + x_i]);
                for y_i in 0..sy {
                    if bits.is_some_and(|bits| bits >> y_i & 1 == 0) {
                        // Unneeded: skip the noise evaluation entirely;
                        // the slot keeps its shift-x value, which the
                        // `sample_needed` contract allows to differ.
                        index += 1;
                        continue;
                    }
                    xs[batch_len] = base_x + f64::from(buffer[index]);
                    let mut y = f64::from(volume.coordinate(1, y_i)) * y_scale;
                    if let Some(shift) = shift_y {
                        y += f64::from(shift[index]);
                    }
                    ys[batch_len] = y;
                    zs[batch_len] = base_z + f64::from(shift_z[index]);
                    indices[batch_len] = index;
                    batch_len += 1;
                    index += 1;
                    if batch_len == CHUNK {
                        self.flush_shifted_batch(
                            buffer,
                            &xs,
                            &ys,
                            &zs,
                            &indices,
                            needed.is_some(),
                        );
                        batch_len = 0;
                    }
                }
            }
        }
        if batch_len > 0 {
            self.flush_shifted_batch(
                buffer,
                &xs[..batch_len],
                &ys[..batch_len],
                &zs[..batch_len],
                &indices[..batch_len],
                needed.is_some(),
            );
        }
        Ok(())
    }
    /// Evaluate one batch of shifted points. Unmasked batches are
    /// consecutive buffer slots and are written directly, as before;
    /// masked batches skip unneeded slots, so their results land in
    /// a scratch array first and scatter to the recorded indices.
    fn flush_shifted_batch(
        &self,
        buffer: &mut [f32],
        xs: &[f64],
        ys: &[f64],
        zs: &[f64],
        indices: &[usize],
        masked: bool,
    ) {
        if masked {
            let mut out = [0.0_f32; 64];
            self.source
                .noise
                .sample_points(xs, ys, zs, &mut out[..xs.len()]);
            for (&index, &value) in indices.iter().zip(&out) {
                buffer[index] = value;
            }
        } else {
            let start = indices[0];
            self.source
                .noise
                .sample_points(xs, ys, zs, &mut buffer[start..start + xs.len()]);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod noise_cell_range_tests {
    use super::*;
    use crate::{
        noise::{NanRange, PerlinNoise},
        random::LegacyRandom,
    };

    fn perlin(seed: i64) -> Arc<dyn Noise> {
        Arc::new(PerlinNoise::new(&mut LegacyRandom::new(seed)))
    }

    fn cell() -> DensityVolume {
        DensityVolume::new([4, 8, 4], [0, -64, 0], [1; 3]).unwrap()
    }

    fn bound(sampler: &dyn DensitySampler) -> Interval {
        sampler
            .cell_range(
                &SamplerContext::default(),
                cell(),
                &mut CellRangeMemo::default(),
            )
            .expect("unprovable is splittable, not a tiling rejection")
    }

    /// The climate-field shape: ShiftA/ShiftB offset shifts over a
    /// quart-scaled source, exactly as `vanilla_noise::Climate` builds
    /// its five fields and the router compiles its climate roots.
    fn climate_field() -> ShiftedNoiseSampler {
        let offset = perlin(7);
        ShiftedNoiseSampler {
            source: NoiseSampler {
                noise: perlin(42),
                xz_scale: 0.25,
                y_scale: 0.0,
            },
            shift_x: compile_shift_noise(offset.clone(), ShiftNoiseKind::ShiftA),
            shift_y: None,
            shift_z: compile_shift_noise(offset, ShiftNoiseKind::ShiftB),
        }
    }

    #[test]
    fn noise_and_climate_field_bound_their_samples_without_rejecting_tiling() {
        let cell = cell();
        let context = SamplerContext::default();
        let field = climate_field();
        let [min, max] = field.source.noise.range().unwrap();
        for sampler in [
            &field.source as &dyn DensitySampler,
            &field as &dyn DensitySampler,
        ] {
            let range = sampler
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .expect("noise must not reject tiling");
            assert!(range.min() <= min && range.max() >= max, "{range:?}");
            let mut context = SamplerContext::default();
            for position in [[0, -64, 0], [17, 32, -33], [-1000, 0, 1000], [4, 64, -8]] {
                let value = sampler.sample_value(&mut context, position).unwrap();
                assert!(range.contains(value), "{position:?} {value} {range:?}");
            }
        }
        // An XYZ shift is checked the same way and changes no bound.
        let mut xyz = climate_field();
        xyz.shift_y = Some(Arc::new(ConstantSampler(0.5)));
        assert!(
            xyz.cell_range(&context, cell, &mut CellRangeMemo::default())
                .is_some()
        );
    }

    #[test]
    fn unsplittable_shift_still_rejects_tiling_and_nan_range_is_nai() {
        #[derive(Debug)]
        struct Unsplittable;
        impl DensitySampler for Unsplittable {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(0.0)
            }
        }
        #[derive(Debug)]
        struct NanNoise;
        impl Noise for NanNoise {
            fn range(&self) -> Result<[f32; 2], NanRange> {
                Err(NanRange)
            }
            fn get2(&self, _: f64, _: f64) -> f32 {
                0.0
            }
            fn get3(&self, _: f64, _: f64, _: f64) -> f32 {
                0.0
            }
        }
        let cell = cell();
        let context = SamplerContext::default();
        let mut field = climate_field();
        field.shift_y = Some(Arc::new(Unsplittable));
        assert!(
            field
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .is_none(),
            "an unsplittable shift child must reject tiling"
        );
        let nan = NoiseSampler {
            noise: Arc::new(NanNoise),
            xz_scale: 0.25,
            y_scale: 0.0,
        };
        let range = nan
            .cell_range(&context, cell, &mut CellRangeMemo::default())
            .expect("NaN range is splittable but unprovable");
        assert!(range.is_nai());
    }

    #[test]
    fn non_finite_scale_or_shift_bounds_as_nai_instead_of_the_noise_range() {
        // A NaN/infinite scale or shift moves the sample point to
        // NaN/infinity, whose wrapped noise value is NaN — outside the
        // declared range the bound used to claim, so a tiled cell could
        // sign-fill over the NaN. NAI keeps it splittable and exact.
        for scale in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300] {
            for sampler in [
                NoiseSampler {
                    noise: perlin(42),
                    xz_scale: scale,
                    y_scale: 0.0,
                },
                NoiseSampler {
                    noise: perlin(42),
                    xz_scale: 0.25,
                    y_scale: scale,
                },
            ] {
                assert!(bound(&sampler).is_nai(), "scale {scale}");
            }
        }
        // A large but finite scale keeps the provable noise bound.
        let large = NoiseSampler {
            noise: perlin(42),
            xz_scale: 1e6,
            y_scale: 1e6,
        };
        assert!(!bound(&large).is_nai());
        // Non-finite shifts on any axis, including the optional Y shift.
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut field = climate_field();
            field.shift_x = Arc::new(ConstantSampler(value));
            assert!(bound(&field).is_nai(), "shift_x {value}");
            assert!(
                field
                    .sample_value(&mut SamplerContext::default(), [0, 0, 0])
                    .unwrap()
                    .is_nan(),
                "shift_x {value} samples outside any finite bound"
            );
            let mut field = climate_field();
            field.shift_y = Some(Arc::new(ConstantSampler(value)));
            assert!(bound(&field).is_nai(), "shift_y {value}");
            let mut field = climate_field();
            field.shift_z = Arc::new(ConstantSampler(value));
            assert!(bound(&field).is_nai(), "shift_z {value}");
        }
        // Finite shifts keep exactly the source noise bound.
        assert_eq!(bound(&climate_field()), bound(&climate_field().source));
    }

    #[test]
    fn climate_field_bulk_matches_scalar_quantized_and_scalar_is_y_invariant() {
        // BDS-gate evidence (1) prerequisite, self-consistency only (see
        // module header): before router climate can be compared against
        // `Climate::sample` or any BDS harvest, its own bulk and scalar
        // paths must agree at the gate's x10000 quantization, and the
        // five axes must not drift with Y between cave and surface quart
        // cells (depth is a separate root). Bulk keeps its own
        // floating-point path, so agreement is quantized, not bitwise;
        // scalar Y-invariance is exact (XZ shifts, `y_scale` 0).
        let field = climate_field();
        // Quart-stepped (step 4) x/z across negative origins, Y spanning
        // cave (-64) to surface (32); 100 cells crosses the 64-wide
        // `sample_points` batch in `sample_shifted_volume` plus remainder.
        let volume = DensityVolume::new([5, 4, 5], [-8, -64, -12], [4, 32, 4]).unwrap();
        let mut bulk = vec![f32::NAN; volume.size()];
        field
            .sample_volume(&mut SamplerContext::default(), &mut bulk, volume)
            .unwrap();
        assert!(
            bulk.iter().any(|value| *value != bulk[0]),
            "climate field must not be degenerate over the volume"
        );
        let range = field
            .cell_range(
                &SamplerContext::default(),
                volume,
                &mut CellRangeMemo::default(),
            )
            .expect("climate field must not reject tiling");
        let mut context = SamplerContext::default();
        visit(volume, |index, position| {
            let scalar = field.sample_value(&mut context, position)?;
            assert!(range.contains(bulk[index]), "{position:?} {}", bulk[index]);
            let quantized = |value: f32| (value * 10000.0).round();
            assert!(
                (quantized(bulk[index]) - quantized(scalar)).abs() <= 1.0,
                "{position:?} bulk {} scalar {scalar}",
                bulk[index]
            );
            assert!(
                (bulk[index] - scalar).abs() < 1e-4,
                "{position:?} bulk {} scalar {scalar}",
                bulk[index]
            );
            for y in [-64, -32, 0, 64, 128] {
                let at_y = field.sample_value(&mut context, [position[0], y, position[2]])?;
                assert_eq!(at_y, scalar, "{position:?} y={y}");
            }
            Ok(())
        })
        .unwrap();
        // Pointwise, so lattice/quart reuse of climate samples is sound.
        let erased: Arc<dyn DensitySampler> = Arc::new(climate_field());
        assert!(is_pointwise(&erased));
    }

    #[test]
    fn sample_terrain_tiles_a_climate_shaped_graph_instead_of_falling_back() {
        // 10 + climate field is provably positive from the noise bound
        // alone, so tiled cells take the sign fill; the untiled fallback
        // would leave exact ~10 values everywhere. The first tile column
        // is always sampled exactly (`cells::sample_tiles`).
        let sampler = BinarySampler {
            left: Arc::new(ConstantSampler(10.0)),
            right: Arc::new(climate_field()),
            operation: BinaryOp::Add,
        };
        let volume = DensityVolume::new([16, 16, 16], [0, -64, 0], [1; 3]).unwrap();
        let mut output = vec![0.0; volume.size()];
        let mut context = SamplerContext::default();
        context
            .sample_terrain(&sampler, &mut output, volume, i32::MIN)
            .unwrap();
        for z in 0..16 {
            for x in 0..16 {
                for y in 0..16 {
                    let value = output[(z * 16 + x) * 16 + y];
                    if x < 4 && z < 4 {
                        assert!(value > 1.0, "exact first tile {x} {y} {z} {value}");
                    } else {
                        assert_eq!(value, 1.0, "sign-filled tile {x} {y} {z}");
                    }
                }
            }
        }
    }

    #[test]
    fn noise_bulk_and_needed_share_one_zero_fill() {
        // `sample_volume` and `sample_needed` route through the one
        // `fill_noise` owner: both replace (never add onto) stale
        // caller values, tail included, and a short buffer is
        // rejected before any write on either path.
        let sampler = climate_field().source;
        let volume = cell();
        let mut bulk = vec![9.0; volume.size() + 2];
        sampler
            .sample_volume(&mut SamplerContext::default(), &mut bulk, volume)
            .unwrap();
        assert_eq!(&bulk[volume.size()..], &[0.0, 0.0], "tail zero-filled");
        assert!(bulk[..volume.size()].iter().any(|&value| value != 0.0));
        // Every Y needed: identical values to the unmasked bulk path.
        let mut needed = vec![9.0; volume.size() + 2];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut needed,
                volume,
                &[0xff; 16],
            )
            .unwrap();
        assert_eq!(needed, bulk);
        // No Y needed: the zero-fill is all that remains.
        let mut none = vec![9.0; volume.size()];
        sampler
            .sample_needed(&mut SamplerContext::default(), &mut none, volume, &[0; 16])
            .unwrap();
        assert!(none.iter().all(|&value| value == 0.0), "{none:?}");
        // Short buffers: rejected untouched on both paths.
        for masked in [false, true] {
            let mut short = vec![9.0; volume.size() - 1];
            let result = if masked {
                sampler.sample_needed(
                    &mut SamplerContext::default(),
                    &mut short,
                    volume,
                    &[0xff; 16],
                )
            } else {
                sampler.sample_volume(&mut SamplerContext::default(), &mut short, volume)
            };
            assert!(result.is_err(), "masked={masked}");
            assert!(short.iter().all(|&value| value == 9.0), "masked={masked}");
        }
    }

    #[test]
    fn noise_sampler_unusable_mask_falls_back_to_full_volume() {
        // `NoiseSampler::sample_needed` used to forward the raw mask to
        // `Noise::add_to_needed`, unlike the shifted/selection/spline
        // samplers. This noise trusts the documented mask shape (one
        // entry per column, one bit per Y): a short mask panics its
        // indexing and a taller-than-64 volume shifts past bit 63.
        // Both must instead take the full-volume path, exactly like
        // `sample_volume`; a usable mask still reaches `add_to_needed`.
        #[derive(Debug)]
        struct MaskStrictNoise {
            seen: std::sync::Arc<std::sync::Mutex<Vec<Option<usize>>>>,
        }
        impl Noise for MaskStrictNoise {
            fn range(&self) -> Result<[f32; 2], crate::noise::NanRange> {
                Ok([-2.0, 2.0])
            }
            fn get2(&self, _: f64, _: f64) -> f32 {
                1.0
            }
            fn get3(&self, _: f64, _: f64, _: f64) -> f32 {
                1.0
            }
            fn add_to_volume(
                &self,
                buffer: &mut [f32],
                volume: DensityVolume,
                _: f64,
                _: f64,
                amplitude: f32,
            ) -> Result<(), DensityError> {
                self.seen.lock().unwrap().push(None);
                for value in &mut buffer[..volume.size()] {
                    *value += amplitude;
                }
                Ok(())
            }
            fn add_to_needed(
                &self,
                buffer: &mut [f32],
                volume: DensityVolume,
                _: f64,
                _: f64,
                amplitude: f32,
                needed: &[u64],
            ) -> Result<(), DensityError> {
                self.seen.lock().unwrap().push(Some(needed.len()));
                let size_y = volume.sizes()[1];
                for (column, bits) in needed.iter().enumerate() {
                    for y in 0..size_y {
                        if bits >> y & 1 == 1 {
                            buffer[column * size_y + y] += 2.0 * amplitude;
                        }
                    }
                }
                Ok(())
            }
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sampler = NoiseSampler {
            noise: std::sync::Arc::new(MaskStrictNoise { seen: seen.clone() }),
            xz_scale: 0.25,
            y_scale: 0.0,
        };
        let volume = cell();
        // Usable mask: masked path, every Y set.
        let mut masked = vec![9.0; volume.size()];
        sampler
            .sample_needed(&mut SamplerContext::default(), &mut masked, volume, &[0xff; 16])
            .unwrap();
        assert!(masked.iter().all(|&value| value == 2.0), "{masked:?}");
        // Longer-than-columns mask (reused caller buffer): still usable,
        // but only the volume's 16 columns may reach `add_to_needed` --
        // forwarding all 20 entries made the strict noise above write
        // columns 16..20 past this exact-sized buffer.
        let mut long = vec![9.0; volume.size()];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut long,
                volume,
                &[0xff; 20],
            )
            .unwrap();
        assert!(long.iter().all(|&value| value == 2.0), "{long:?}");
        // Short mask: full volume, no indexing past the mask.
        let mut short = vec![9.0; volume.size()];
        sampler
            .sample_needed(&mut SamplerContext::default(), &mut short, volume, &[1])
            .unwrap();
        assert!(short.iter().all(|&value| value == 1.0), "{short:?}");
        // Taller than 64 Ys: no bit exists for the top Ys, full volume.
        let tall = DensityVolume::new([1, 65, 1], [0, 0, 0], [1; 3]).unwrap();
        let mut tall_out = vec![9.0; tall.size()];
        sampler
            .sample_needed(
                &mut SamplerContext::default(),
                &mut tall_out,
                tall,
                &[u64::MAX],
            )
            .unwrap();
        assert!(tall_out.iter().all(|&value| value == 1.0), "{tall_out:?}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [Some(16), Some(16), None, None].as_slice(),
            "only the usable mask, trimmed to the column count, reaches add_to_needed"
        );
    }
}

#[cfg(test)]
mod sampler_edge_tests {
    use super::*;

    #[test]
    fn zero_period_clamped_gradient_is_its_from_value_not_nan() {
        // from == to clamps every coordinate onto `from`; the factor used
        // to be (to_value - from_value) / 0, so `value + 0 * factor` was
        // NaN everywhere, scalar, bulk, and in the cell bound.
        let sampler = GradientSampler::new(Axis::Y, TilingMode::ClampToEdge, 64, 64, 1.5, -2.0);
        let mut context = SamplerContext::default();
        for y in [i32::MIN, 0, 63, 64, 65, i32::MAX] {
            assert_eq!(sampler.sample_value(&mut context, [0, y, 0]).unwrap(), 1.5);
        }
        let volume = DensityVolume::new([2, 3, 2], [0, 60, 0], [1; 3]).unwrap();
        let mut buffer = vec![9.0; volume.size() + 2];
        sampler
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        assert!(buffer[..volume.size()].iter().all(|&value| value == 1.5));
        assert!(
            buffer[volume.size()..].iter().all(|&value| value == 9.0),
            "tail untouched"
        );
        let range = sampler
            .cell_range(&context, volume, &mut CellRangeMemo::default())
            .expect("zero-period clamp must not reject tiling");
        assert!(range.contains(1.5), "{range:?}");
        // Repeat modes still reject the zero period explicitly.
        for tiling in [TilingMode::Repeat, TilingMode::MirroredRepeat] {
            let repeating = GradientSampler::new(Axis::Y, tiling, 64, 64, 1.5, -2.0);
            assert_eq!(
                repeating.compute(64),
                Err(SampleError::ZeroGradientPeriod),
                "{tiling:?}"
            );
        }
    }

    #[test]
    fn nan_constant_bounds_as_nai_instead_of_rejecting_tiling() {
        let cell = DensityVolume::new([4, 8, 4], [0, -64, 0], [1; 3]).unwrap();
        let context = SamplerContext::default();
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let range = ConstantSampler(value)
                .cell_range(&context, cell, &mut CellRangeMemo::default())
                .expect("non-finite constant is splittable but unprovable");
            assert!(range.is_nai(), "{value} {range:?}");
        }
        let range = ConstantSampler(2.0)
            .cell_range(&context, cell, &mut CellRangeMemo::default())
            .unwrap();
        assert!(range.contains(2.0) && !range.is_nai(), "{range:?}");
    }

    #[test]
    fn invalid_probe_column_is_empty_and_valid_column_is_unchanged() {
        // Crate-private constructor: a zero/negative step or zero count used to
        // panic in release builds (division by zero in `index`, underflow
        // in `fill_slot`); it now normalizes to an inert empty column.
        for column in [
            ProbeColumn::new(3, -2, 64, 0, 4),
            ProbeColumn::new(3, -2, 64, -8, 4),
            ProbeColumn::new(3, -2, 64, 8, 0),
        ] {
            assert_eq!(column.count(), 0);
            assert_eq!(column.index([3, 64, -2]), None);
            let (origin, _, sizes) = column.fill();
            assert_eq!(origin, [3, 64, -2]);
            assert_eq!(sizes, [1, 0, 1]);
            assert_eq!(column.fill_slot(0), 0);
        }
        let column = ProbeColumn::new(3, -2, 64, 8, 4);
        assert_eq!(column.count(), 4);
        assert_eq!(column.index([3, 64, -2]), Some(0));
        assert_eq!(column.index([3, 48, -2]), Some(2));
        assert_eq!(column.index([3, 40, -2]), Some(3));
        assert_eq!(column.index([3, 52, -2]), None, "off-step height");
        assert_eq!(column.index([3, 32, -2]), None, "below the column");
        assert_eq!(column.index([4, 64, -2]), None, "other column");
        assert_eq!(column.fill(), ([3, 40, -2], [0, 8, 0], [1, 4, 1]));
        assert_eq!(column.fill_slot(0), 3);
        assert_eq!(column.fill_slot(3), 0);
    }

    #[test]
    fn reset_drops_tile_corners_but_keeps_context_modes() {
        // Tile corners are cached samples of the previous evaluation and
        // must not cross `reset` into another chunk/graph; `sparse` is a
        // construction mode and stays, like the emptied cache/plane
        // containers.
        let mut context = SamplerContext::sparse();
        context.tiles = Some(super::cells::Tiles {
            coarse: DensityVolume::new([5, 3, 5], [0, -64, 0], [4, 8, 4]).unwrap(),
            corners: vec![(1, vec![1.0])],
        });
        context.reset();
        assert!(context.tiles.is_none());
        assert!(context.sparse);
    }

    #[test]
    fn clear_scratch_releases_cached_densities_but_keeps_context_modes() {
        // `clear_scratch` used to drop only the scratch/cache-buffer
        // pools, retaining the cache cells (the volume-sized buffers
        // the generator worker's `release` exists to give back),
        // planes, lattice/capture/probe samples and tile corners --
        // and a context reused for another world/graph would serve
        // the previous graph's cached values under the same cache
        // ids. It is now `reset` plus dropping the pools.
        #[derive(Debug)]
        struct Counting(std::sync::Arc<std::sync::atomic::AtomicUsize>);
        impl DensitySampler for Counting {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok(3.0)
            }
        }
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cached =
            CachingDensitySampler::new(0, std::sync::Arc::new(Counting(calls.clone()))).unwrap();
        let mut context = SamplerContext::sparse().with_planes();
        assert_eq!(cached.sample_value(&mut context, [1, 2, 3]).unwrap(), 3.0);
        assert_eq!(cached.sample_value(&mut context, [1, 2, 3]).unwrap(), 3.0);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        context
            .planes
            .as_mut()
            .unwrap()
            .insert((1, 2, [0; 3], [1, 1], [1, 1]), vec![1.0]);
        context.tiles = Some(super::cells::Tiles {
            coarse: DensityVolume::new([5, 3, 5], [0, -64, 0], [4, 8, 4]).unwrap(),
            corners: vec![(1, vec![1.0])],
        });
        context.capture_lattice();
        context.set_lattice(vec![LatticeSamples {
            sampler: (1, 0),
            volume: DensityVolume::new([1, 1, 1], [0, 0, 0], [1; 3]).unwrap(),
            values: std::sync::Arc::from([1.0]),
        }]);
        context.probe_batch = Some(ProbeBatch {
            column: ProbeColumn::new(0, 0, 64, 8, 2),
            values: crate::fast_hash::FxHashMap::default(),
        });
        context.scratch.push(vec![1.0]);
        context.cache_buffers.push(vec![1.0]);

        context.clear_scratch();

        assert!(context.scratch.is_empty() && context.cache_buffers.is_empty());
        assert!(context.caches.as_ref().is_some_and(|c| c.is_empty()));
        assert!(context.planes.as_ref().is_some_and(|p| p.is_empty()));
        // Draining alone kept every container's capacity (the cache
        // vector is sized to the largest cache id seen), so the
        // release retained those allocations; they are replaced.
        assert_eq!(context.scratch.capacity(), 0);
        assert_eq!(context.cache_buffers.capacity(), 0);
        assert_eq!(context.caches.as_ref().unwrap().capacity(), 0);
        assert_eq!(context.planes.as_ref().unwrap().capacity(), 0);
        assert!(context.tiles.is_none());
        assert!(context.capture.is_none() && context.lattice.is_empty());
        assert!(context.probe_column().is_none());
        // Modes survive: sparse stays, and caching still works, but
        // the previously cached value is remade, not served stale.
        assert!(context.sparse);
        assert_eq!(cached.sample_value(&mut context, [1, 2, 3]).unwrap(), 3.0);
        assert_eq!(cached.sample_value(&mut context, [1, 2, 3]).unwrap(), 3.0);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn shifted_noise_forwards_needed_mask_to_shifts_and_keeps_needed_exact() {
        // Shifted noise used to inherit the trait's `sample_needed`,
        // which samples the whole volume: every masked caller paid
        // full shift evaluation. The mask now forwards to all three
        // shifts; needed positions must stay bit-exact vs bulk even
        // when a shift spoils its unneeded values with NaN.
        #[derive(Debug)]
        struct MaskedShift {
            value: f32,
            seen: std::sync::Arc<std::sync::Mutex<Vec<Option<Vec<u64>>>>>,
        }
        impl DensitySampler for MaskedShift {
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
                check_buffer(buffer, volume)?;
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
                check_buffer(buffer, volume)?;
                self.seen.lock().unwrap().push(Some(needed.to_vec()));
                let size_y = volume.sizes()[1];
                for (column, bits) in needed.iter().enumerate() {
                    for y in 0..size_y {
                        buffer[column * size_y + y] =
                            if bits >> y & 1 == 1 { self.value } else { f32::NAN };
                    }
                }
                Ok(())
            }
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shift = |value: f32| -> Arc<dyn DensitySampler> {
            Arc::new(MaskedShift {
                value,
                seen: seen.clone(),
            })
        };
        let field = ShiftedNoiseSampler {
            source: NoiseSampler {
                noise: Arc::new(crate::noise::PerlinNoise::new(
                    &mut crate::random::LegacyRandom::new(42),
                )),
                xz_scale: 0.25,
                y_scale: 0.5,
            },
            shift_x: shift(0.25),
            shift_y: Some(shift(-0.5)),
            shift_z: shift(0.75),
        };
        let volume = DensityVolume::new([2, 3, 2], [-4, -64, 8], [4, 8, 4]).unwrap();
        let mut bulk = vec![0.0; volume.size()];
        field
            .sample_volume(&mut SamplerContext::default(), &mut bulk, volume)
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [None::<Vec<u64>>, None, None].as_slice()
        );
        seen.lock().unwrap().clear();

        let mask = [0b101_u64, 0b010, 0, 0b111];
        let mut masked = vec![0.0; volume.size()];
        field
            .sample_needed(&mut SamplerContext::default(), &mut masked, volume, &mask)
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                Some(mask.to_vec()),
                Some(mask.to_vec()),
                Some(mask.to_vec())
            ]
            .as_slice(),
            "all three shifts receive the caller's mask"
        );
        for (column, bits) in mask.iter().enumerate() {
            for y in 0..3 {
                if bits >> y & 1 == 1 {
                    assert_eq!(
                        masked[column * 3 + y].to_bits(),
                        bulk[column * 3 + y].to_bits(),
                        "needed column {column} y {y} must match bulk exactly"
                    );
                }
            }
        }
        // An unusable (short) mask falls back to the full volume:
        // shifts see `sample_volume` and every value is exact.
        seen.lock().unwrap().clear();
        let mut fallback = vec![0.0; volume.size()];
        field
            .sample_needed(&mut SamplerContext::default(), &mut fallback, volume, &[1])
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [None::<Vec<u64>>, None, None].as_slice()
        );
        assert_eq!(fallback, bulk);
    }

    #[test]
    fn shifted_noise_needed_mask_skips_noise_at_unneeded_positions() {
        // The mask used to reach only the shifts: the final noise
        // evaluation still ran at every position of the volume, so a
        // masked caller paid full noise cost. The shift-x constant
        // sits far outside the noise's output range, so an unneeded
        // slot still holding it proves the noise never wrote there;
        // needed slots must stay bit-exact against the bulk path.
        let field = ShiftedNoiseSampler {
            source: NoiseSampler {
                noise: Arc::new(crate::noise::PerlinNoise::new(
                    &mut crate::random::LegacyRandom::new(42),
                )),
                xz_scale: 0.25,
                y_scale: 0.5,
            },
            shift_x: Arc::new(ConstantSampler(123.5)),
            shift_y: None,
            shift_z: Arc::new(ConstantSampler(0.75)),
        };
        let volume = DensityVolume::new([2, 3, 2], [-4, -64, 8], [4, 8, 4]).unwrap();
        let mut bulk = vec![0.0; volume.size()];
        field
            .sample_volume(&mut SamplerContext::default(), &mut bulk, volume)
            .unwrap();
        assert!(bulk.iter().all(|&value| value != 123.5), "{bulk:?}");

        let mask = [0b101_u64, 0b010, 0, 0b111];
        let mut masked = vec![0.0; volume.size()];
        field
            .sample_needed(&mut SamplerContext::default(), &mut masked, volume, &mask)
            .unwrap();
        for (column, bits) in mask.iter().enumerate() {
            for y in 0..3 {
                let index = column * 3 + y;
                if bits >> y & 1 == 1 {
                    assert_eq!(
                        masked[index].to_bits(),
                        bulk[index].to_bits(),
                        "needed column {column} y {y} must match bulk exactly"
                    );
                } else {
                    assert_eq!(
                        masked[index], 123.5,
                        "unneeded column {column} y {y} must not be noise-evaluated"
                    );
                }
            }
        }
        // Nothing needed: no noise evaluation anywhere.
        let mut none = vec![0.0; volume.size()];
        field
            .sample_needed(&mut SamplerContext::default(), &mut none, volume, &[0; 4])
            .unwrap();
        assert!(none.iter().all(|&value| value == 123.5), "{none:?}");
        // Everything needed: exactly the bulk result.
        let mut all = vec![0.0; volume.size()];
        field
            .sample_needed(
                &mut SamplerContext::default(),
                &mut all,
                volume,
                &[0b111; 4],
            )
            .unwrap();
        assert_eq!(all, bulk);
    }

    #[test]
    fn shifted_noise_taller_than_64_samples_every_y_unmasked_and_on_fallback() {
        // Regression: the unmasked path synthesised `u64::MAX` as the
        // needed-bits and shifted it by `y_i`, so a valid volume taller
        // than 64 Ys (also reached via the unusable-mask fallback)
        // overflowed the shift and panicked in debug builds. The
        // shift-x sentinel proves every slot was noise-evaluated, and
        // the fallback must stay bit-exact against the bulk path.
        let field = ShiftedNoiseSampler {
            source: NoiseSampler {
                noise: Arc::new(crate::noise::PerlinNoise::new(
                    &mut crate::random::LegacyRandom::new(42),
                )),
                xz_scale: 0.25,
                y_scale: 0.5,
            },
            shift_x: Arc::new(ConstantSampler(123.5)),
            shift_y: None,
            shift_z: Arc::new(ConstantSampler(0.75)),
        };
        let volume = DensityVolume::new([2, 65, 2], [-4, -64, 8], [4, 8, 4]).unwrap();
        let mut bulk = vec![0.0; volume.size()];
        field
            .sample_volume(&mut SamplerContext::default(), &mut bulk, volume)
            .unwrap();
        assert!(bulk.iter().all(|&value| value != 123.5), "{bulk:?}");
        let mut fallback = vec![0.0; volume.size()];
        field
            .sample_needed(
                &mut SamplerContext::default(),
                &mut fallback,
                volume,
                &[1; 4],
            )
            .unwrap();
        assert_eq!(fallback, bulk);
    }
}

#[cfg(test)]
mod climate_flip_gate_tests {
    use super::bds_climate::{quantize, QuartClimateSample, MAX_QUANTIZED_DELTA};
    use super::{climate_flip_gate, ClimateFlipDecision, ClimateFlipEvidence};

    // Synthetic evaluator inputs only (same shape as the
    // `bds_climate` tests); the harvest counts below are
    // synthetic gate inputs too, never BDS measurements.
    fn agreeing(quart: [i32; 3]) -> QuartClimateSample {
        let live = [-0.5, 0.4, -0.3, 0.1, 0.0, 0.2];
        QuartClimateSample {
            quart,
            router_quantized: live.map(quantize),
            live,
        }
    }

    fn origins() -> [(i64, [f64; 5]); 3] {
        [
            (20261214, [-0.5, 0.0, 0.0, 0.0, 0.0]),
            (42, [0.0, 0.4, 0.0, 0.0, 0.0]),
            (12345, [0.0, 0.0, -0.3, 0.0, 0.0]),
        ]
    }

    fn harvest(surface: usize, cave: usize, flips: usize) -> ClimateFlipEvidence {
        ClimateFlipEvidence {
            surface_quart_cells: surface,
            cave_quart_cells: cave,
            biome_id_flips: flips,
        }
    }

    #[test]
    fn climate_flip_gate_requires_both_halves_together() {
        let samples = [agreeing([0, 16, 0]), agreeing([9, -8, -23])];
        let ready_harvest = harvest(1, 1, 0);
        assert!(ready_harvest.ready());
        assert_eq!(ready_harvest.compared_quart_cells(), 2);

        // Both halves together through the one gate: the only
        // Ready. The evaluator half is Ready inside the report,
        // but that alone (below) never authorises anything.
        let (decision, report) = climate_flip_gate(&samples, &origins(), &ready_harvest);
        assert_eq!(report.decision, ClimateFlipDecision::Ready);
        assert_eq!(decision, ClimateFlipDecision::Ready);

        // Evaluator Ready alone is not a biome harvest: empty,
        // surface-only, cave-only and flipping evidence all
        // block, so zero flips can never pass vacuously.
        for evidence in [
            ClimateFlipEvidence::default(),
            harvest(1, 0, 0),
            harvest(0, 1, 0),
            harvest(1, 1, 1),
        ] {
            assert!(!evidence.ready(), "{evidence:?}");
            let (decision, report) = climate_flip_gate(&samples, &origins(), &evidence);
            assert_eq!(report.decision, ClimateFlipDecision::Ready);
            assert_eq!(decision, ClimateFlipDecision::Blocked, "{evidence:?}");
        }

        // Harvest ready alone says nothing about axis drift or
        // origin biomes: a surface-only evaluator report and
        // an axis-flipping report both block despite it.
        let (decision, report) = climate_flip_gate(&samples[..1], &origins(), &ready_harvest);
        assert_eq!(report.decision, ClimateFlipDecision::Blocked);
        assert_eq!(decision, ClimateFlipDecision::Blocked);
        let mut flipped = samples;
        flipped[1].router_quantized[4] += MAX_QUANTIZED_DELTA + 1;
        let (decision, report) = climate_flip_gate(&flipped, &origins(), &ready_harvest);
        assert_eq!(report.axis_flips, 1);
        assert_eq!(decision, ClimateFlipDecision::Blocked);

        // Compared count saturates instead of wrapping.
        assert_eq!(
            harvest(usize::MAX, 1, 0).compared_quart_cells(),
            usize::MAX
        );
    }
}
