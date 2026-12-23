//! live48 lane: vendored Horizon `worldgen::spawn_finder`
//! (`crates/horizon-world/src/worldgen/spawn_finder.rs`, 128
//! lines) — NoiseSpawnFinder, the column a new world's spawn
//! search starts from.
//!
//! LIVE (group E flip, 2026-12-16; no cargo in this lane,
//! BDS/phone gate still owed). The caller chain is
//! `worldgen::Gen::spawn_point` -> spiral centred on
//! `biome_params::vanilla_spawn_search_centre(seed)` ->
//! this module, and `biome_params::VANILLA_SPAWN_TARGET`
//! now holds exactly [`FLIPPED_VANILLA_SPAWN_TARGET`]
//! (bit-for-bit, pinned by
//! `live_caller_satisfies_flip_contract_never_diverged`
//! taking its Flipped arm), so fresh-world spawn centres
//! on Horizon's NoiseSpawnFinder column instead of always
//! `[0, 0]`. [`VANILLA_SPAWN_TARGET`] is transcribed
//! candidate data (provenance on the constant), not
//! pinned 1.21.50/BDS-verified data: until a BDS spawn
//! comparison across seeds plus EXBY's phone join pass,
//! do not claim vanilla spawn. Pass 6 also fixed a
//! silent-fitness hole in this wrapper: a `NaN`/infinite
//! interval bound used to pass vendored `Parameter::span`
//! (`NaN > max` is false) and quantize to `0`/saturate, and
//! a duplicated climate field double-counted in fitness —
//! both now rejected in `target_point` before any
//! sampling, with tests. `spawn_target_flip` classifies
//! the caller's constant as `SpawnTargetFlip::NotFlipped`
//! (`None`), `SpawnTargetFlip::Flipped` (exactly
//! [`VANILLA_SPAWN_TARGET`], today), or
//! `SpawnTargetFlip::Diverged` (anything else — a partial
//! or edited target must never pass as the vanilla flip).
//!
//! What the vendored code does (read in full): given the noise
//! settings' `spawn_target` points (`SpawnTargetPoint` =
//! climate intervals over named density functions),
//! `find_spawn_position` runs a coarse radial search (rings
//! 512 apart out to radius 2048) then a fine one (32 apart out
//! to 512) around the best column so far. Fitness is the best
//! target's summed squared quantized interval distance at the
//! column's quart corner, scaled by 2048^2 plus squared
//! distance to 0 0, so origin distance only breaks ties. It
//! returns a column `[x, z]` only: no Y, no biome check, no
//! safe-ground fixup. In vendored Horizon its only caller is
//! `OverworldGenerator::spawn_column`/`origin`
//! (`worldgen/generator.rs:838-855,3539-3548`), which caches
//! the result in a `OnceLock`, answers `[0, 0]` when the
//! settings have no `spawn_target`, and otherwise samples with
//! a fresh `SamplerContext::cached()`. [`spawn_column`] below
//! mirrors exactly those semantics; the radial search itself
//! is never reimplemented here. The Bedrock adaptation stays
//! caller-side: `Gen::spawn_point`'s biome allow-list
//! (plains/forest/birch/savanna), `SEA_LEVEL < height < 90`
//! band and Y choice are what the finder deliberately does
//! not provide (docs/GENERATOR_FORK_DECISION.md step 8:
//! "`spawn_finder` adapted to Bedrock spawn rules (not
//! transplanted)"), and `server.rs` lets a saved NBT
//! level-state spawn override the result — but a KV-loaded
//! world (`level-snapshot.txt`, `from_nbt == false`) does
//! NOT override it (spawn is only meaningful from NBT
//! there), so the finder also decides the spawn of a
//! KV-loaded existing world, not fresh worlds only
//! (production audit below).
//!
//! Why this wrapper is real: the density functions a
//! `spawn_target` names are the climate router fields, and the
//! live Bedrock pipeline already samples those exact fields
//! through vendored Horizon —
//! `crate::vanilla_noise::Climate::horizon_fields()` returns
//! the five `ShiftedNoiseSampler`s (temperature, vegetation,
//! continentalness, erosion, ridges) that `Climate::sample`
//! itself routes through, and `ShiftedNoiseSampler: Clone +
//! DensitySampler`. So `target_point` builds a genuine
//! `SpawnTargetPoint` from live samplers.
//!
//! Context caveat for the integrator: each live climate's
//! shift nodes own a pooled cache-id pair unique among live
//! climates (`vanilla_noise.rs` `ShiftCacheIds`; cloned
//! fields keep the pair reserved), but ids are still
//! graph-scoped slots, so the finder must sample in its own
//! fresh `SamplerContext::cached()` — which
//! [`spawn_column`] does, matching vendored
//! `generator.rs:849` — never a context shared with a
//! compiled Horizon graph allocating its own ids from 0. Cache the column per seed at the
//! call site if `spawn_point` is ever called repeatedly
//! (vendored Horizon `OnceLock`s it; the radial search is
//! ~900 fitness samples, each one interval sample per named
//! field).
//!
//! Production-path audit (2026-12-16, caller grep + read,
//! no cargo in this lane): the only production entry is
//! server startup, which calls `world.spawn_point()`
//! unconditionally once and only then applies a saved
//! spawn — and only from NBT level state
//! (`load_world_state_record` returns `(record, from_nbt)`;
//! the override is inside `if from_nbt`, and its docs say
//! spawn is only meaningful then). So: fresh world and
//! KV-loaded world (`level-snapshot.txt` fallback, incl.
//! corrupt-NBT fallback) keep this finder's result; an
//! NBT-loaded world computes it and discards it for the
//! saved spawn. Chain: `World::spawn_point` (fresh `Gen`,
//! then a safe-ground lift/nearby-column search over the
//! real chunk) -> `Gen::spawn_point` (void/flat bypass the
//! finder with a fixed column; otherwise the Bedrock spiral
//! above, centre via
//! `biome_params::vanilla_spawn_search_centre` =
//! `spawn_search_centre(seed, VANILLA_SPAWN_TARGET)` with
//! the constant holding [`FLIPPED_VANILLA_SPAWN_TARGET`])
//! -> [`spawn_column_for_seed`] here.
//! [`spawn_column_for_seed`] now caches its column per
//! (seed, exact target structure) in a bounded in-module
//! cache — vendored Horizon's `OnceLock` parity — so a
//! repeated production call never re-runs the ~900-sample
//! radial search; a respawn/new-player path must still
//! reuse the stored world spawn, not re-derive it.
//! `Gen::spawn_point` logs any `SpawnFinderError` before
//! falling back to `[0, 0]` (the constant target itself
//! cannot fail validation, pinned below, so only a
//! vendored sampler error could take that path).
//! Production surface is exactly the live entries
//! (`spawn_column`, [`spawn_column_for_seed`],
//! [`FLIPPED_VANILLA_SPAWN_TARGET`] and the interval/error
//! types `biome_params` re-exports); the flip-contract
//! helpers (`spawn_target_flip`, `vanilla_spawn_column`)
//! and `target_point`/`origin_chunk` are test-only.

use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
use horizon_world::worldgen::climate::{IndexError, Parameter};
use horizon_world::worldgen::spawn_finder::find_spawn_position;
use std::sync::{Arc, Mutex, OnceLock};

use horizon_world::worldgen::spawn_finder::SpawnTargetPoint;

/// One climate router field a `spawn_target` interval can name,
/// in `crate::vanilla_noise::Climate::horizon_fields` order
/// (temperature, vegetation, continentalness, erosion,
/// ridges — the router order minus depth, which is a Y
/// gradient, not a noise, and is never a spawn target).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimateField {
    Temperature,
    Vegetation,
    Continentalness,
    Erosion,
    Ridges,
}

impl ClimateField {
    /// Index into `Climate::horizon_fields()`.
    pub const fn index(self) -> usize {
        match self {
            Self::Temperature => 0,
            Self::Vegetation => 1,
            Self::Continentalness => 2,
            Self::Erosion => 3,
            Self::Ridges => 4,
        }
    }
}

/// One caller-supplied `spawn_target` interval: `field`'s
/// sampled value should land in `[min, max]` (unquantized
/// climate units; quantization is vendored
/// `Parameter::span`/`climate::quantize`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetInterval {
    pub field: ClimateField,
    pub min: f32,
    pub max: f32,
}

impl TargetInterval {
    pub const fn new(field: ClimateField, min: f32, max: f32) -> Self {
        Self { field, min, max }
    }
}

/// Wrapper failure: an inverted, non-finite, unquantizable
/// or duplicated interval, or a vendored sampler error
/// during the radial search. Non-finite/unquantizable/
/// duplicate are rejected here, not by vendored code:
/// `Parameter::span` only checks `min > max` (false for
/// `NaN`, so a `NaN` bound would quantize to 0 and an
/// infinite one saturate — a silently wrong fitness), a
/// finite bound past [`MAX_FITNESS_SAFE_BOUND`] wraps the
/// vendored squared-distance fitness (scaled by `2048^2`)
/// negative long before `bound * 10_000` saturates the
/// `i64` cast — e.g. `[1000, 1001]` against a sample near
/// 0 — making a terrible column win the search, and a
/// vanilla `spawn_target` point is a JSON object keyed by
/// density-function name, so one field can never appear
/// twice in it; a duplicate here would double-count that
/// field's fitness distance.
#[derive(Debug)]
pub enum SpawnFinderError {
    Interval(IndexError),
    NonFiniteInterval {
        field: ClimateField,
        min: f32,
        max: f32,
    },
    /// Finite bound(s) past [`MAX_FITNESS_SAFE_BOUND`]:
    /// quantizable in isolation, but the vendored
    /// squared-distance fitness would wrap `i64`.
    UnquantizableInterval {
        field: ClimateField,
        min: f32,
        max: f32,
    },
    DuplicateField(ClimateField),
    Sample(SampleError),
}

impl std::fmt::Display for SpawnFinderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Interval(e) => write!(f, "spawn target interval: {e}"),
            Self::NonFiniteInterval { field, min, max } => write!(
                f,
                "spawn target interval for {field:?} is not finite: [{min}, {max}]"
            ),
            Self::UnquantizableInterval { field, min, max } => write!(
                f,
                "spawn target interval for {field:?} exceeds the \
                 fitness-safe bound {MAX_FITNESS_SAFE_BOUND}: [{min}, {max}]"
            ),
            Self::DuplicateField(field) => {
                write!(f, "spawn target names {field:?} twice in one point")
            }
            Self::Sample(e) => write!(f, "spawn target sample: {e}"),
        }
    }
}
impl std::error::Error for SpawnFinderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interval(e) => Some(e),
            Self::Sample(e) => Some(e),
            Self::NonFiniteInterval { .. }
            | Self::UnquantizableInterval { .. }
            | Self::DuplicateField(_) => None,
        }
    }
}
impl From<IndexError> for SpawnFinderError {
    fn from(value: IndexError) -> Self {
        Self::Interval(value)
    }
}
impl From<SampleError> for SpawnFinderError {
    fn from(value: SampleError) -> Self {
        Self::Sample(value)
    }
}

/// Largest interval-bound magnitude whose vendored fitness
/// cannot wrap `i64`. Vendored `sample_fitness` sums squared
/// quantized distances over at most the five climate fields
/// and `fitness` then multiplies by `2048^2` and adds the
/// origin-distance bias (<= ~1.31e7 inside the radial
/// bound), so the summed squares must stay under
/// `i64::MAX / 2048^2` ~= 2.199e12. A bound of 32 quantizes
/// to 320_000; even against an opposite-sign live climate
/// sample of magnitude 32 (the normalized climate noises
/// stay within a few units), each distance is <= 640_000
/// and `5 * 640_000^2 = 2.048e12`, inside the budget with
/// margin. The previous check only rejected bounds whose
/// `bound * 10_000` saturated the `i64` cast (~9.2e14), so
/// e.g. `[1000, 1001]` passed and its ~1e7 quantized
/// distance squared, scaled by `2048^2`, wrapped negative.
pub(crate) const MAX_FITNESS_SAFE_BOUND: f32 = 32.0;

/// Validate one point's intervals before any sampling:
/// non-finite, unquantizable, duplicated-field and
/// inverted bounds are all rejected here, in that
/// per-interval order (inverted with vendored
/// `Parameter::span`'s own `IndexError::InvertedSpan`, so
/// first-error order across a whole target list is the
/// caller's list order). The magnitude bound is arithmetic,
/// not a climate-plausibility limit: see
/// [`MAX_FITNESS_SAFE_BOUND`].
fn validate_intervals(intervals: &[TargetInterval]) -> Result<(), SpawnFinderError> {
    let mut seen = [false; 5];
    for interval in intervals {
        if !interval.min.is_finite() || !interval.max.is_finite() {
            return Err(SpawnFinderError::NonFiniteInterval {
                field: interval.field,
                min: interval.min,
                max: interval.max,
            });
        }
        let quantizable = |bound: f32| bound.abs() <= MAX_FITNESS_SAFE_BOUND;
        if !quantizable(interval.min) || !quantizable(interval.max) {
            return Err(SpawnFinderError::UnquantizableInterval {
                field: interval.field,
                min: interval.min,
                max: interval.max,
            });
        }
        if seen[interval.field.index()] {
            return Err(SpawnFinderError::DuplicateField(interval.field));
        }
        seen[interval.field.index()] = true;
        if interval.min > interval.max {
            return Err(SpawnFinderError::Interval(IndexError::InvertedSpan));
        }
    }
    Ok(())
}

/// Build vendored points from pre-validated intervals over
/// one seed's live climate samplers (single
/// `climate_for_seed` fetch for the whole list).
fn build_points(
    seed: i64,
    points: &[&[TargetInterval]],
) -> Result<Vec<SpawnTargetPoint>, SpawnFinderError> {
    let climate = crate::vanilla_noise::climate_for_seed(seed);
    let fields = climate.horizon_fields();
    points
        .iter()
        .map(|intervals| {
            let parameters = intervals
                .iter()
                .map(|interval| {
                    let sampler: Arc<dyn DensitySampler> =
                        Arc::new(fields[interval.field.index()].clone());
                    Ok((sampler, Parameter::span(interval.min, interval.max)?))
                })
                .collect::<Result<Vec<_>, SpawnFinderError>>()?;
            Ok(SpawnTargetPoint { parameters })
        })
        .collect()
}

/// Build one vendored `SpawnTargetPoint` for `seed` from
/// intervals over the live climate samplers
/// (`crate::vanilla_noise::climate_for_seed`).
#[cfg(all(test, feature = "g5-tests"))]
pub fn target_point(
    seed: i64,
    intervals: &[TargetInterval],
) -> Result<SpawnTargetPoint, SpawnFinderError> {
    validate_intervals(intervals)?;
    Ok(build_points(seed, &[intervals])?.pop().expect("one point"))
}

/// Build the full `spawn_target` list (one point per entry;
/// fitness takes the best-fitting point, per vendored
/// `getSpawnPositionAndFitness`). The whole list is
/// validated before the climate cache is touched: an
/// invalid later point must not leave earlier points built
/// (whole-list error, no partial search).
fn target_points(
    seed: i64,
    points: &[&[TargetInterval]],
) -> Result<Vec<SpawnTargetPoint>, SpawnFinderError> {
    for point in points {
        validate_intervals(point)?;
    }
    build_points(seed, points)
}

/// NoiseSpawnFinder column for already-built targets, with
/// vendored `OverworldGenerator::spawn_column` semantics:
/// no targets -> `[0, 0]` (`ChunkGenerator.getOrigin`
/// without a spawn target); otherwise the vendored radial
/// search in a fresh cached context.
pub fn spawn_column(
    targets: &[SpawnTargetPoint],
) -> Result<[i32; 2], SpawnFinderError> {
    if targets.is_empty() {
        return Ok([0, 0]);
    }
    Ok(find_spawn_position(targets, &mut SamplerContext::cached())?)
}

/// Exact cache key for one [`spawn_column_for_seed`] call:
/// the seed plus every point's (field, min bits, max bits)
/// in order — structurally different targets never share a
/// column, and a one-ulp bound edit is a different key.
type SpawnColumnKey = (i64, Vec<Vec<(usize, u32, u32)>>);

fn spawn_column_key(seed: i64, points: &[&[TargetInterval]]) -> SpawnColumnKey {
    (
        seed,
        points
            .iter()
            .map(|point| {
                point
                    .iter()
                    .map(|i| (i.field.index(), i.min.to_bits(), i.max.to_bits()))
                    .collect()
            })
            .collect(),
    )
}

/// Bounded column cache (vendored `OverworldGenerator`
/// `OnceLock` parity, header): at most this many
/// (seed, target) columns are kept; a new key past the cap
/// clears the cache rather than growing without bound in a
/// long-lived server that somehow searches many seeds.
const SPAWN_COLUMN_CACHE_CAP: usize = 256;

fn spawn_column_cache() -> &'static Mutex<Vec<(SpawnColumnKey, [i32; 2])>> {
    static CACHE: OnceLock<Mutex<Vec<(SpawnColumnKey, [i32; 2])>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cached_spawn_column(key: &SpawnColumnKey) -> Option<[i32; 2]> {
    let cache = spawn_column_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.iter().find(|(k, _)| k == key).map(|(_, column)| *column)
}

fn store_spawn_column(key: SpawnColumnKey, column: [i32; 2]) {
    let mut cache = spawn_column_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cache.iter().any(|(k, _)| *k == key) {
        return;
    }
    if cache.len() >= SPAWN_COLUMN_CACHE_CAP {
        cache.clear();
    }
    cache.push((key, column));
}

/// [`spawn_column`] from a seed and interval points: the
/// exact call `biome_params::spawn_search_centre` makes.
/// Successful columns are cached per (seed, exact target)
/// — see [`SPAWN_COLUMN_CACHE_CAP`] — so repeat production
/// calls return the identical column without re-running
/// the radial search; errors are never cached, and the
/// empty target list keeps vendored no-target `[0, 0]`
/// semantics without touching the cache. The search itself
/// runs outside the cache lock (a concurrent duplicate
/// search is benign: same inputs, same column).
pub fn spawn_column_for_seed(
    seed: i64,
    points: &[&[TargetInterval]],
) -> Result<[i32; 2], SpawnFinderError> {
    if points.is_empty() {
        return Ok([0, 0]);
    }
    let key = spawn_column_key(seed, points);
    if let Some(column) = cached_spawn_column(&key) {
        return Ok(column);
    }
    let column = spawn_column(&target_points(seed, points)?)?;
    store_spawn_column(key, column);
    Ok(column)
}

/// Vanilla overworld `spawn_target`: the two climate points
/// a fresh world's spawn search prefers — land
/// (continentalness from -0.11, i.e. not ocean) with ridges
/// away from 0, one point per ridges side; temperature,
/// vegetation and erosion are the full [-1, 1] range.
///
/// Provenance (transcribed 2026-12-16, pass 3; this data was
/// the blocker — it exists nowhere else in this repo, grep
/// over `data/ datapacks/ config/ src/ crates/` finds only
/// Horizon's decoder in `generator/noise_settings.rs:130-151`
/// and the caller's `None`): the vanilla overworld noise
/// settings' `spawn_target` list as published in full at
/// <https://datapack.wiki/wiki/worldgen/custom-worldgen>
/// (noise-settings example, both points: continents
/// [-0.11, 1], erosion [-1, 1], ridges [-1, -0.16] /
/// [0.16, 1], temperature [-1, 1], vegetation [-1, 1]),
/// cross-checked against
/// <https://kore.ayfri.com/docs/data-driven/worldgen/noise>
/// ("Vanilla's overworld prefers land (`continents` from
/// `-0.11`) away from the `ridges` values near `0`, so it has
/// one point per side", first point identical). The 1.21-era
/// form of the same list is climate `ParameterPoint`s
/// (temperature/humidity/continentalness/erosion/depth/
/// weirdness/offset) with depth 0 and offset 0; both are
/// degenerate zero-fitness axes (the finder samples depth
/// against 0), so omitting them here — this module has no
/// depth field by design — changes no fitness. The
/// full-range fields are kept, not dropped: a climate sample
/// can exceed [-1, 1], and vanilla penalizes that excess, so
/// dropping them would change fitness at extreme columns.
///
/// Shape matches `biome_params::VANILLA_SPAWN_TARGET`'s
/// `Option<&[&[TargetInterval]]>` payload exactly; flipped
/// live by group E (2026-12-16, header). Still candidate
/// data until the BDS/phone gate passes.
pub(crate) const VANILLA_SPAWN_TARGET: &[&[TargetInterval]] = &[
    &[
        TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
        TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
        TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
        TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
        TargetInterval::new(ClimateField::Ridges, -1.0, -0.16),
    ],
    &[
        TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
        TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
        TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
        TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
        TargetInterval::new(ClimateField::Ridges, 0.16, 1.0),
    ],
];

/// NoiseSpawnFinder column for [`VANILLA_SPAWN_TARGET`] at
/// `seed`: exactly what
/// `biome_params::vanilla_spawn_search_centre` returns
/// since the group E flip (header); the Bedrock spiral/Y
/// fixup stays in `worldgen`.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn vanilla_spawn_column(seed: i64) -> Result<[i32; 2], SpawnFinderError> {
    spawn_column_for_seed(seed, VANILLA_SPAWN_TARGET)
}

/// The exact payload the integrator flip installs in
/// `biome_params::VANILLA_SPAWN_TARGET` (header): that
/// constant's type is `Option<&[&[TargetInterval]]>`, so the
/// flip is `= crate::live48::spawn_finder::FLIPPED_VANILLA_SPAWN_TARGET;`
/// (equivalently `Some(VANILLA_SPAWN_TARGET)`), installed
/// in `biome_params` by group E (2026-12-16) so the flip
/// has one named, testable value instead of a prose
/// snippet that can drift from the data.
pub const FLIPPED_VANILLA_SPAWN_TARGET: Option<&[&[TargetInterval]]> =
    Some(VANILLA_SPAWN_TARGET);

/// State of the spawn-target flip, as seen from the caller's
/// constant (`biome_params::VANILLA_SPAWN_TARGET`). The
/// contract has exactly two acceptable states; the third is
/// how a silent spawn change would otherwise sneak in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub enum SpawnTargetFlip {
    /// Caller constant is `None`: no target wired, live
    /// centre is `[0, 0]` for every seed. Not today: the
    /// group E flip installed the exact payload, so the
    /// live caller classifies as `SpawnTargetFlip::Flipped`
    /// (pinned by
    /// `live_caller_satisfies_flip_contract_never_diverged`).
    NotFlipped,
    /// Caller constant is exactly [`VANILLA_SPAWN_TARGET`]
    /// (same points, same order, interval bounds bit-for-
    /// bit): the flip landed as specified, and the live
    /// centre is `vanilla_spawn_column` per seed. Flipped
    /// is a wiring fact only — vanilla spawn still needs the
    /// BDS + phone gate (header) before it can be claimed.
    Flipped,
    /// Caller constant is `Some(..)` but not exactly
    /// [`VANILLA_SPAWN_TARGET`]: an empty list, one point
    /// dropped, a bound nudged, points reordered — any of
    /// these moves (or fails to move) fresh-world spawn on
    /// data that is not the transcribed target. Never
    /// acceptable as "the flip"; either install the exact
    /// payload or re-transcribe/re-pin this module first.
    Diverged,
}

/// Classify a caller-side spawn-target constant against the
/// flip contract (see `SpawnTargetFlip`). Bounds compare
/// by `f32::to_bits`, so `-0.0`/`NaN`-style near-misses and
/// one-ulp edits count as diverged, not flipped.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn spawn_target_flip(
    caller_target: Option<&[&[TargetInterval]]>,
) -> SpawnTargetFlip {
    match caller_target {
        None => SpawnTargetFlip::NotFlipped,
        Some(points) if spawn_target_points_equal(points, VANILLA_SPAWN_TARGET) => {
            SpawnTargetFlip::Flipped
        }
        Some(_) => SpawnTargetFlip::Diverged,
    }
}

/// Exact structural equality of two spawn-target point
/// lists: same point count and order, same interval count
/// and field order per point, bounds bit-for-bit.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
fn spawn_target_points_equal(
    a: &[&[TargetInterval]],
    b: &[&[TargetInterval]],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(point_a, point_b)| {
            point_a.len() == point_b.len()
                && point_a.iter().zip(point_b.iter()).all(|(x, y)| {
                    x.field == y.field
                        && x.min.to_bits() == y.min.to_bits()
                        && x.max.to_bits() == y.max.to_bits()
                })
        })
}

/// `NoiseBasedChunkGenerator.getOrigin`: the chunk the spawn
/// search starts from (`column >> 4` per axis, vendored
/// `generator.rs:3541-3543`; arithmetic shift, so negative
/// columns floor into their chunk).
#[cfg(all(test, feature = "g5-tests"))]
pub const fn origin_chunk(column: [i32; 2]) -> [i32; 2] {
    [column[0] >> 4, column[1] >> 4]
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;

    #[test]
    fn no_targets_is_origin_like_vendored_generator() {
        assert_eq!(spawn_column(&[]).unwrap(), [0, 0]);
        assert_eq!(spawn_column_for_seed(42, &[]).unwrap(), [0, 0]);
        assert_eq!(origin_chunk([0, 0]), [0, 0]);
    }

    #[test]
    fn live_spawn_centre_is_horizon_finder_column_after_flip() {
        // Group E flip pin: the candidate data IS wired.
        // `biome_params::VANILLA_SPAWN_TARGET` holds exactly
        // the flipped payload, so the live centre
        // `worldgen::Gen::spawn_point` spirals from is
        // Horizon's finder column per seed. No-target
        // semantics ([0, 0]) still hold for explicit
        // None/empty below. BDS/phone gate still owed
        // before claiming vanilla spawn (header).
        assert_eq!(
            spawn_target_flip(crate::biome_params::VANILLA_SPAWN_TARGET),
            SpawnTargetFlip::Flipped);
        for seed in [0i64, 42, 20261214, -7179544617146600325, i64::MIN] {
            assert_eq!(
                crate::biome_params::vanilla_spawn_search_centre(seed).unwrap(),
                vanilla_spawn_column(seed).unwrap(),
                "seed {seed}"
            );
            assert_eq!(
                crate::biome_params::spawn_search_centre(seed, None).unwrap(),
                [0, 0],
                "seed {seed}"
            );
            assert_eq!(
                crate::biome_params::spawn_search_centre(seed, Some(&[])).unwrap(),
                [0, 0],
                "seed {seed}"
            );
        }
    }

    #[test]
    fn empty_interval_point_fits_everywhere_so_origin_wins() {
        // One target point with no intervals: vendored
        // fitness sums over zero parameters = 0 at every
        // column, so the distance tie-break picks 0 0. (The
        // empty target *list* never reaches the vendored
        // search — `spawn_column` guards it to `[0, 0]`.)
        for seed in [0i64, 42, -7179544617146600325] {
            assert_eq!(spawn_column_for_seed(seed, &[&[]]).unwrap(), [0, 0]);
        }
        assert!(target_points(42, &[]).unwrap().is_empty());
    }

    #[test]
    fn origin_chunk_floors_negative_columns() {
        assert_eq!(origin_chunk([-1, 15]), [-1, 0]);
        assert_eq!(origin_chunk([16, -17]), [1, -2]);
        assert_eq!(origin_chunk([-16, -16]), [-1, -1]);
    }

    #[test]
    fn field_indices_match_live_climate_order() {
        // vanilla_noise::Climate fields: temperature,
        // vegetation, continentalness, erosion, ridge.
        assert_eq!(ClimateField::Temperature.index(), 0);
        assert_eq!(ClimateField::Vegetation.index(), 1);
        assert_eq!(ClimateField::Continentalness.index(), 2);
        assert_eq!(ClimateField::Erosion.index(), 3);
        assert_eq!(ClimateField::Ridges.index(), 4);
    }

    #[test]
    fn wide_interval_fits_everywhere_so_origin_wins() {
        // Fitness 0 at every column -> the squared-distance
        // tie-break picks 0 0 exactly, for any seed. This
        // exercises the real live climate sampler end to end
        // without asserting any vanilla interval value.
        let points: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Continentalness,
            -10.0,
            10.0,
        )]];
        for seed in [0i64, 42, 20261214, -7179544617146600325] {
            assert_eq!(spawn_column_for_seed(seed, points).unwrap(), [0, 0]);
        }
    }

    #[test]
    fn impossible_interval_is_bounded_and_deterministic() {
        // Temperature never reaches 10: fitness > 0
        // everywhere, but the search still returns the best
        // column inside its radial bound (2048 coarse ring
        // plus the 512 fine ring around it), repeatably.
        let points: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Temperature,
            10.0,
            11.0,
        )]];
        let first = spawn_column_for_seed(42, points).unwrap();
        let second = spawn_column_for_seed(42, points).unwrap();
        assert_eq!(first, second);
        assert!(first[0].abs() <= 2560 && first[1].abs() <= 2560, "{first:?}");
    }

    #[test]
    fn inverted_interval_is_rejected() {
        let bad = [TargetInterval::new(ClimateField::Erosion, 1.0, -1.0)];
        assert!(matches!(
            target_point(42, &bad),
            Err(SpawnFinderError::Interval(IndexError::InvertedSpan))
        ));
    }

    #[test]
    fn non_finite_interval_is_rejected_not_quantized() {
        // Pass-6 fix: vendored `Parameter::span` checks only
        // `min > max`, which is false for NaN, so a NaN bound
        // used to quantize to 0 (and an infinite one
        // saturate) — a silently wrong fitness moving spawn.
        // Every non-finite bound, either side, is an error,
        // through both entry points.
        for (min, max) in [
            (f32::NAN, 1.0),
            (-1.0, f32::NAN),
            (f32::NAN, f32::NAN),
            (f32::NEG_INFINITY, 1.0),
            (-1.0, f32::INFINITY),
        ] {
            let bad = [TargetInterval::new(ClimateField::Ridges, min, max)];
            assert!(
                matches!(
                    target_point(42, &bad),
                    Err(SpawnFinderError::NonFiniteInterval {
                        field: ClimateField::Ridges,
                        ..
                    })
                ),
                "[{min}, {max}]"
            );
            assert!(
                matches!(
                    spawn_column_for_seed(42, &[&bad]),
                    Err(SpawnFinderError::NonFiniteInterval { .. })
                ),
                "[{min}, {max}]"
            );
        }
        // A NaN bound in a caller payload is likewise never
        // the flip (bit-for-bit contract).
        let nan_payload: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Continentalness,
            f32::NAN,
            1.0,
        )]];
        assert_eq!(
            spawn_target_flip(Some(nan_payload)),
            SpawnTargetFlip::Diverged
        );
    }

    #[test]
    fn duplicate_field_in_one_point_is_rejected() {
        // A vanilla spawn_target point is keyed by density
        // function name, so a field appears at most once;
        // a duplicate here would double-count its fitness.
        let bad = [
            TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
            TargetInterval::new(ClimateField::Ridges, 0.16, 1.0),
            TargetInterval::new(ClimateField::Continentalness, 0.0, 1.0),
        ];
        assert!(matches!(
            target_point(42, &bad),
            Err(SpawnFinderError::DuplicateField(
                ClimateField::Continentalness
            ))
        ));
        // The same field in *different* points is the vanilla
        // shape (one point per ridges side) and stays legal.
        target_points(42, VANILLA_SPAWN_TARGET).unwrap();
    }

    #[test]
    fn built_target_samples_live_climate_with_zero_fitness_in_span() {
        let point = target_point(
            42,
            &[TargetInterval::new(ClimateField::Temperature, -10.0, 10.0)],
        )
        .unwrap();
        let fitness = point
            .sample_fitness(&mut SamplerContext::cached(), [0, 0, 0])
            .unwrap();
        assert_eq!(fitness, 0);
    }

    #[test]
    fn vanilla_spawn_target_is_the_transcribed_two_points() {
        // Pin the data, not just the shape: land from
        // continentalness -0.11, ridges split at +-0.16,
        // everything else full range (see constant docs for
        // provenance). Any edit here is a spawn change and
        // must re-pin against the source.
        assert_eq!(VANILLA_SPAWN_TARGET.len(), 2);
        let fields = [
            ClimateField::Temperature,
            ClimateField::Vegetation,
            ClimateField::Continentalness,
            ClimateField::Erosion,
            ClimateField::Ridges,
        ];
        for (point, ridges) in VANILLA_SPAWN_TARGET
            .iter()
            .zip([(-1.0, -0.16), (0.16, 1.0)])
        {
            assert_eq!(point.len(), fields.len());
            for (interval, field) in point.iter().zip(fields) {
                assert_eq!(interval.field, field);
                assert!(interval.min <= interval.max);
            }
            assert_eq!((point[0].min, point[0].max), (-1.0, 1.0));
            assert_eq!((point[1].min, point[1].max), (-1.0, 1.0));
            assert_eq!((point[2].min, point[2].max), (-0.11, 1.0));
            assert_eq!((point[3].min, point[3].max), (-1.0, 1.0));
            assert_eq!((point[4].min, point[4].max), ridges);
            // Every interval must build against live samplers.
            target_point(42, point).unwrap();
        }
    }

    #[test]
    fn vanilla_spawn_column_is_bounded_and_deterministic() {
        // Wrapper semantics only — never vanilla spawn proof
        // (that gate is BDS + phone, header). The column
        // stays inside the radial bound (2048 coarse + 512
        // fine) and repeats exactly per seed.
        for seed in [0i64, 42, 20261214, -7179544617146600325] {
            let first = vanilla_spawn_column(seed).unwrap();
            let second = vanilla_spawn_column(seed).unwrap();
            assert_eq!(first, second, "seed {seed}");
            assert!(
                first[0].abs() <= 2560 && first[1].abs() <= 2560,
                "seed {seed}: {first:?}"
            );
            assert_eq!(
                first,
                spawn_column_for_seed(seed, VANILLA_SPAWN_TARGET).unwrap()
            );
        }
    }

    #[test]
    fn flip_contract_classifies_none_exact_and_diverged() {
        assert_eq!(spawn_target_flip(None), SpawnTargetFlip::NotFlipped);
        assert_eq!(
            spawn_target_flip(FLIPPED_VANILLA_SPAWN_TARGET),
            SpawnTargetFlip::Flipped
        );
        assert_eq!(
            spawn_target_flip(Some(VANILLA_SPAWN_TARGET)),
            SpawnTargetFlip::Flipped
        );
        // A structurally identical copy (not the same slice)
        // is still the flip: the contract is on the data,
        // not on pointer identity.
        let copy: &[&[TargetInterval]] = &[
            &[
                TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
                TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
                TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
                TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
                TargetInterval::new(ClimateField::Ridges, -1.0, -0.16),
            ],
            &[
                TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
                TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
                TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
                TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
                TargetInterval::new(ClimateField::Ridges, 0.16, 1.0),
            ],
        ];
        assert_eq!(spawn_target_flip(Some(copy)), SpawnTargetFlip::Flipped);
        // Everything else diverges, including shapes the
        // caller would silently treat as no-target or as a
        // working-but-different search.
        assert_eq!(spawn_target_flip(Some(&[])), SpawnTargetFlip::Diverged);
        assert_eq!(
            spawn_target_flip(Some(&VANILLA_SPAWN_TARGET[..1])),
            SpawnTargetFlip::Diverged,
            "one ridges side dropped"
        );
        let swapped: &[&[TargetInterval]] =
            &[VANILLA_SPAWN_TARGET[1], VANILLA_SPAWN_TARGET[0]];
        assert_eq!(
            spawn_target_flip(Some(swapped)),
            SpawnTargetFlip::Diverged,
            "points reordered"
        );
        let nudged: &[&[TargetInterval]] = &[
            &[
                TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
                TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
                // Continentalness -0.10 instead of -0.11.
                TargetInterval::new(ClimateField::Continentalness, -0.10, 1.0),
                TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
                TargetInterval::new(ClimateField::Ridges, -1.0, -0.16),
            ],
            VANILLA_SPAWN_TARGET[1],
        ];
        assert_eq!(
            spawn_target_flip(Some(nudged)),
            SpawnTargetFlip::Diverged,
            "one bound nudged"
        );
    }

    #[test]
    fn flipped_payload_through_real_caller_is_vanilla_spawn_column() {
        // Simulate the integrator flip without touching the
        // caller's constant: drive the real
        // `biome_params::spawn_search_centre` (the function
        // `vanilla_spawn_search_centre` forwards the constant
        // to, and `Gen::spawn_point` spirals from) with the
        // exact flipped payload. Post-flip, the live centre
        // must be `vanilla_spawn_column(seed)` — no other
        // centre, no extra transform in between. This proves
        // wiring semantics only; whether that column is
        // vanilla spawn is the BDS + phone gate (header).
        for seed in [0i64, 42, 20261214, -7179544617146600325, i64::MIN] {
            assert_eq!(
                crate::biome_params::spawn_search_centre(
                    seed,
                    FLIPPED_VANILLA_SPAWN_TARGET,
                )
                .unwrap(),
                vanilla_spawn_column(seed).unwrap(),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn live_caller_satisfies_flip_contract_never_diverged() {
        // The contract test that survives the flip: whatever
        // state the caller's constant is in, it must be one
        // of the two acceptable states, and the live centre
        // must match that state's centre exactly. Since the
        // group E flip this takes the Flipped arm. Diverged
        // always fails, in either era.
        let caller = crate::biome_params::VANILLA_SPAWN_TARGET;
        for seed in [0i64, 42, 20261214, -7179544617146600325] {
            let live =
                crate::biome_params::vanilla_spawn_search_centre(seed).unwrap();
            match spawn_target_flip(caller) {
                SpawnTargetFlip::NotFlipped => {
                    assert_eq!(live, [0, 0], "seed {seed}")
                }
                SpawnTargetFlip::Flipped => assert_eq!(
                    live,
                    vanilla_spawn_column(seed).unwrap(),
                    "seed {seed}"
                ),
                SpawnTargetFlip::Diverged => panic!(
                    "biome_params::VANILLA_SPAWN_TARGET diverged from \
                     live48::spawn_finder::VANILLA_SPAWN_TARGET; install \
                     FLIPPED_VANILLA_SPAWN_TARGET exactly or re-pin the \
                     transcription before claiming the flip"
                ),
            }
        }
    }

    #[test]
    fn spawn_column_cache_hits_exact_key_only() {
        // Unique seed: no other test populates these keys, so
        // cache state here is this test's own (tests run in
        // parallel against the shared cache).
        let seed = 9_876_543_210_123i64;
        let wide: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Continentalness,
            -10.0,
            10.0,
        )]];
        let key = spawn_column_key(seed, wide);
        assert_eq!(cached_spawn_column(&key), None);
        assert_eq!(spawn_column_for_seed(seed, wide).unwrap(), [0, 0]);
        assert_eq!(cached_spawn_column(&key), Some([0, 0]));
        // Same seed, different target: different key, not a
        // hit on the wide target's column.
        let narrow: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Continentalness,
            -10.0,
            9.0,
        )]];
        assert_eq!(cached_spawn_column(&spawn_column_key(seed, narrow)), None);
        // Same target, different seed: different key.
        assert_eq!(cached_spawn_column(&spawn_column_key(seed + 1, wide)), None);
        // Repeat call returns the cached column identically.
        assert_eq!(spawn_column_for_seed(seed, wide).unwrap(), [0, 0]);
        // Errors are never cached: an invalid target errors
        // every time and stores nothing.
        let bad: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Ridges,
            f32::NAN,
            1.0,
        )]];
        assert!(spawn_column_for_seed(seed, bad).is_err());
        assert_eq!(cached_spawn_column(&spawn_column_key(seed, bad)), None);
    }

    #[test]
    fn whole_list_validated_before_any_point_builds() {
        // Invalid second point (duplicate field) and invalid
        // first point (inverted) both error whole-list; the
        // first error in list order wins.
        let good = [TargetInterval::new(ClimateField::Ridges, 0.16, 1.0)];
        let duplicated = [
            TargetInterval::new(ClimateField::Ridges, 0.16, 1.0),
            TargetInterval::new(ClimateField::Ridges, 0.0, 1.0),
        ];
        assert!(matches!(
            target_points(42, &[&good, &duplicated]),
            Err(SpawnFinderError::DuplicateField(ClimateField::Ridges))
        ));
        let inverted = [TargetInterval::new(ClimateField::Erosion, 1.0, -1.0)];
        let nan = [TargetInterval::new(ClimateField::Ridges, f32::NAN, 1.0)];
        assert!(matches!(
            target_points(42, &[&inverted, &nan]),
            Err(SpawnFinderError::Interval(IndexError::InvertedSpan))
        ));
        assert!(matches!(
            target_points(42, &[&nan, &inverted]),
            Err(SpawnFinderError::NonFiniteInterval { .. })
        ));
    }

    #[test]
    fn unquantizable_finite_interval_is_rejected_not_saturated() {
        // Finite but past the fitness-safe bound: the
        // squared-distance fitness (scaled by 2048^2) would
        // wrap i64. [1000, 1001] is the regression case: it
        // quantizes without saturating, yet its ~1e7
        // distance from a near-0 sample wrapped negative
        // and could win the radial search.
        for (min, max) in [
            (1.0e30, 2.0e30),
            (-2.0e30, -1.0e30),
            (0.0, 1.0e30),
            (1000.0, 1001.0),
            (-1001.0, -1000.0),
            (0.0, 33.0),
        ] {
            let bad = [TargetInterval::new(ClimateField::Temperature, min, max)];
            assert!(
                matches!(
                    target_point(42, &bad),
                    Err(SpawnFinderError::UnquantizableInterval {
                        field: ClimateField::Temperature,
                        ..
                    })
                ),
                "[{min}, {max}]"
            );
            assert!(matches!(
                spawn_column_for_seed(42, &[&bad]),
                Err(SpawnFinderError::UnquantizableInterval { .. })
            ));
        }
        // The bound itself stays legal (arithmetic limit,
        // not a climate-plausibility one): exactly +-32
        // builds, and a +-32 wide interval fits everywhere,
        // so the origin wins through the real search.
        target_point(
            42,
            &[TargetInterval::new(ClimateField::Temperature, -32.0, 32.0)],
        )
        .unwrap();
        let wide: &[&[TargetInterval]] = &[&[TargetInterval::new(
            ClimateField::Temperature,
            -32.0,
            32.0,
        )]];
        assert_eq!(spawn_column_for_seed(42, wide).unwrap(), [0, 0]);
        // One ulp past the bound, either side, is rejected.
        let past = f32::from_bits(32.0f32.to_bits() + 1);
        for (min, max) in [(0.0, past), (-past, 0.0)] {
            let bad = [TargetInterval::new(ClimateField::Temperature, min, max)];
            assert!(
                matches!(
                    target_point(42, &bad),
                    Err(SpawnFinderError::UnquantizableInterval { .. })
                ),
                "[{min}, {max}]"
            );
        }
        // The arithmetic the bound rests on: worst-case
        // five-field summed squares, scaled by 2048^2 plus
        // the largest origin bias inside the radial bound,
        // stays inside i64.
        let worst = 5i64 * 640_000i64.pow(2);
        assert!(
            worst.checked_mul(2048 * 2048).unwrap() + 2 * 2560i64.pow(2) < i64::MAX
        );
    }

    #[test]
    fn validation_precedence_is_nonfinite_unquantizable_duplicate_inverted() {
        // One interval violating several rules reports the
        // earliest rule in validate_intervals' order.
        let nan_inverted = [TargetInterval::new(ClimateField::Ridges, f32::NAN, -1.0)];
        assert!(matches!(
            target_point(42, &nan_inverted),
            Err(SpawnFinderError::NonFiniteInterval { .. })
        ));
        let huge_inverted = [TargetInterval::new(ClimateField::Ridges, 2.0e30, 1.0e30)];
        assert!(matches!(
            target_point(42, &huge_inverted),
            Err(SpawnFinderError::UnquantizableInterval { .. })
        ));
        let duplicated_inverted = [
            TargetInterval::new(ClimateField::Ridges, 0.16, 1.0),
            TargetInterval::new(ClimateField::Ridges, 1.0, -1.0),
        ];
        assert!(matches!(
            target_point(42, &duplicated_inverted),
            Err(SpawnFinderError::DuplicateField(ClimateField::Ridges))
        ));
    }

    #[test]
    fn error_source_and_display_cover_every_variant() {
        use std::error::Error as _;
        let interval = SpawnFinderError::Interval(IndexError::InvertedSpan);
        assert!(interval.source().is_some());
        assert!(interval.to_string().contains("inverted"));
        let sample = SpawnFinderError::Sample(SampleError::CacheIdOutOfRange);
        assert!(sample.source().is_some());
        assert!(sample.to_string().contains("65535"));
        for err in [
            SpawnFinderError::NonFiniteInterval {
                field: ClimateField::Erosion,
                min: f32::NAN,
                max: 1.0,
            },
            SpawnFinderError::UnquantizableInterval {
                field: ClimateField::Erosion,
                min: 0.0,
                max: 1.0e30,
            },
            SpawnFinderError::DuplicateField(ClimateField::Erosion),
        ] {
            assert!(err.source().is_none(), "{err}");
            assert!(err.to_string().contains("Erosion"), "{err}");
        }
    }

    #[test]
    fn flip_contract_rejects_field_reorder_signed_zero_and_extra_interval() {
        // Same bounds, fields reordered within a point.
        let reordered: &[&[TargetInterval]] = &[
            &[
                TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
                TargetInterval::new(ClimateField::Temperature, -1.0, 1.0),
                TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
                TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
                TargetInterval::new(ClimateField::Ridges, -1.0, -0.16),
            ],
            VANILLA_SPAWN_TARGET[1],
        ];
        assert_eq!(spawn_target_flip(Some(reordered)), SpawnTargetFlip::Diverged);
        // -0.0 where the transcription has a bound is a
        // different bit pattern, hence diverged, not flipped.
        let signed_zero: &[&[TargetInterval]] = &[
            &[
                TargetInterval::new(ClimateField::Temperature, -0.0, 1.0),
                TargetInterval::new(ClimateField::Vegetation, -1.0, 1.0),
                TargetInterval::new(ClimateField::Continentalness, -0.11, 1.0),
                TargetInterval::new(ClimateField::Erosion, -1.0, 1.0),
                TargetInterval::new(ClimateField::Ridges, -1.0, -0.16),
            ],
            VANILLA_SPAWN_TARGET[1],
        ];
        assert_eq!(spawn_target_flip(Some(signed_zero)), SpawnTargetFlip::Diverged);
        // An extra point appended to the exact payload.
        let extra: &[&[TargetInterval]] = &[
            VANILLA_SPAWN_TARGET[0],
            VANILLA_SPAWN_TARGET[1],
            VANILLA_SPAWN_TARGET[0],
        ];
        assert_eq!(spawn_target_flip(Some(extra)), SpawnTargetFlip::Diverged);
    }

    #[test]
    fn cache_key_is_bit_exact_and_order_sensitive() {
        let a: &[&[TargetInterval]] =
            &[&[TargetInterval::new(ClimateField::Ridges, -0.0, 1.0)]];
        let b: &[&[TargetInterval]] =
            &[&[TargetInterval::new(ClimateField::Ridges, 0.0, 1.0)]];
        assert_ne!(spawn_column_key(7, a), spawn_column_key(7, b));
        let two: &[&[TargetInterval]] = &[
            &[TargetInterval::new(ClimateField::Ridges, 0.16, 1.0)],
            &[TargetInterval::new(ClimateField::Erosion, -1.0, 1.0)],
        ];
        let swapped: &[&[TargetInterval]] = &[two[1], two[0]];
        assert_ne!(spawn_column_key(7, two), spawn_column_key(7, swapped));
        assert_eq!(spawn_column_key(7, two), spawn_column_key(7, two));
    }

    #[test]
    fn built_empty_point_and_origin_chunk_extremes() {
        // A built point with zero parameters reaches the
        // vendored search (unlike the empty target list):
        // fitness 0 everywhere, distance tie-break -> origin.
        let point = SpawnTargetPoint { parameters: Vec::new() };
        assert_eq!(spawn_column(&[point]).unwrap(), [0, 0]);
        assert_eq!(origin_chunk([i32::MIN, i32::MAX]), [i32::MIN >> 4, i32::MAX >> 4]);
    }
}
