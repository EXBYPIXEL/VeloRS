//! Vanilla world-generation noise stack: direct calls into the
//! vendored Horizon crates (`horizon-core`, LGPL-3.0-or-later;
//! attribution in NOTICE.md), behind the Bedrock-facing API the
//! density/worldgen code already uses. There is no local RNG,
//! MD5, Perlin, or NormalNoise math left in this file:
//!
//! - [`Xoroshiro`] wraps `horizon_core::random::XoroshiroRandom`
//!   (Xoroshiro128++ with Stafford13 seed mixing).
//! - [`Splitter`] wraps `XoroshiroPositionalRandom`
//!   (`at` / `split_string` -> `from_hash_of`, MD5 name hashing
//!   via `seed_from_hash` inside Horizon).
//! - `ImprovedNoise` (test-only, `#[cfg(test)]`: its sole
//!   consumer is `density.rs`'s blended-noise reference stack;
//!   production blended noise is Horizon's compiled form)
//!   wraps `horizon_core::noise::PerlinNoise`; the smeared
//!   sample wraps `SmearedPerlinNoise`. Likewise
//!   `Xoroshiro::horizon_mut` / `next_bounded` and
//!   `Splitter::at` are `#[cfg(test)]` — caller grep
//!   (2026-12-16) found no production caller for any of them,
//!   only this file's tests and density's aquifer test.
//! - [`NormalNoise`] is Horizon's parity construction
//!   (`NormalNoise::create_parity(..).create(..)` -> `NoiseStack`).
//!
//! Remaining local glue, honestly: [`Climate`]'s Bedrock
//! parameter table (octaves/amplitudes per field) — data, not
//! math — plus [`Climate::sample`]'s fast-path shift
//! arithmetic below, restated from Horizon's compiled
//! `shift_a`/`shift_b` nodes and pinned bit-for-bit to them.
//! Its sampling is Horizon's density graph live: each
//! field is a `ShiftedNoiseSampler` (source xz 0.25, y 0,
//! no y shift) over the parity `NormalNoise` stack, with
//! shift_x = Horizon's compiled `shift_a`
//! (`offset(x*0.25, 0, z*0.25) * 4`) and shift_z = `shift_b`
//! (`offset(z*0.25, x*0.25, 0) * 4`), each wrapped in
//! `CachingDensitySampler`, vanilla's `cache_once`
//! on the shifts, for graph consumers of the fields.
//! [`Climate::sample`] itself evaluates each shared shift
//! once directly on the concrete `minecraft:offset` stack
//! the compiled shift nodes wrap, with the `shift_a` /
//! `shift_b` formulas above (so no cache-cell vector —
//! sized by the allocated cache id — is allocated per
//! sample, no `SamplerContext` is built, and no delegate
//! dyn call is paid) and applies the two shifts to the
//! five source noises directly through their concrete
//! stacks, bit-identical to sampling the field graph —
//! pinned against the compiled nodes themselves in the
//! tests below, so a Horizon shift-semantics change fails
//! there instead of drifting silently. The two cache ids are
//! allocated per `Climate` instance monotonically and are
//! never recycled: they used to be the fixed ids 0/1 for
//! every seed, so one `SamplerContext` reused across two
//! seeds silently served the first seed's shifts to the
//! second at the same position, and recycling a dropped
//! climate's pair had the same failure when the context
//! outlived that climate's fields. Ids stay graph-scoped,
//! though — a compiled Horizon graph allocates its own ids
//! from 0, so mixing these fields with another graph in one
//! context can still collide; use a fresh context per graph
//! there. Once the whole 0..=65535 id space has been
//! allocated, new climates' shifts are built without cache
//! nodes at all
//! (the offset noise is re-evaluated per field, values
//! identical) rather than aliasing another climate's ids:
//! Horizon's cache ids are "shared only for the same
//! function", and a shared fallback pair broke exactly
//! that.
//!
//! Live chain vs router gap (wave5 audit, 2026-12-16; caller
//! grep only, no cargo run in this lane, not phone-verified):
//! [`Climate::sample`] shares [`Climate::horizon_fields`]'
//! source noises and shift nodes (fast path in `sample`),
//! and `sample` is production-
//! live via `worldgen::Gen::climate_at` (the caller quart-
//! snaps, then caches per quart origin), called from the
//! surface-column and cave-biome paths. That is still the
//! biome-climate authority. The router side has since landed
//! beside it, not instead of it: `density.rs` registers all
//! five `d_climate(..)` roots (temperature, vegetation,
//! continentalness, erosion, ridge — same parameter table,
//! same `shift_a`/`shift_b` over `minecraft:offset`, xz 0.25,
//! y 0) and `live48::router::BedrockRouter` compiles them;
//! continents/erosion/ridges (plus depth/final_density) are
//! served live from the router samplers in the density
//! column path, but temperature/vegetation have only test
//! callers through `DensityEngine::temperature/vegetation`,
//! and `BedrockRouter::climate_sampler()` — Horizon's
//! six-field `ClimateSampler` (the five fields plus depth,
//! sampled at quart positions via `<< 2`) — has no production
//! caller, only density's wave5 quantized-agreement test.
//! Switching biome climate to it
//! stays BDS-diff-gated (router/density headers: graph
//! `cache` nodes change evaluation order), and it is not a
//! drop-in swap: [`Climate::sample`] takes block columns the
//! caller already quart-snapped and returns five fields with
//! depth added caller-side as a scalar, while the router
//! sampler takes quart coordinates and owns a depth root —
//! feeding one the other's coordinates would double-snap.
//! `live48::spawn_finder` samples these same
//! [`Climate::horizon_fields`] at runtime: `biome_params`'
//! `VANILLA_SPAWN_TARGET` holds the flipped transcribed
//! target, so fresh-world spawn centres on Horizon's
//! NoiseSpawnFinder column (BDS/phone gate still owed
//! before claiming vanilla spawn). The climate parameter
//! table is single-owner here ([`CLIMATE_NOISE_PARAMS`] +
//! [`OFFSET_NOISE_PARAMS`]); `density.rs` generates its
//! noise-registry JSON from it (duplicate deleted
//! 2026-12-16). Cross-checks remain density's
//! tests pinning all five router roots to [`Climate::sample`]
//! within 1e-5 at three columns for seed 42, and the router
//! `climate_sampler` to the live sample plus engine depth
//! within one quantized (x10000) unit at four quart positions
//! for seed 42 — self-consistency, not bit equality, not
//! other seeds, not BDS proof. Flipping biome climate to
//! the router sampler is the
//! integrator/density lane's call after that BDS diff, not
//! this file's. `ImprovedNoise` likewise survives only as
//! `density.rs`'s test reference stack (`#[cfg(test)]`, not
//! compiled into production) — production blended noise is
//! Horizon's compiled form.
//!
//! Production-path audit (2026-12-16, caller grep only, no
//! cargo in this lane): every production `NormalNoise` here
//! is Horizon's `create_parity(..).create(..)` — `Climate`'s
//! offset + five fields (live via `Gen::climate_at`),
//! `worldgen::surface_noises_for_seed`, `dimensions`'
//! Horizon material surface, and `live48::material_
//! extensions::vanilla_noises`. `density.rs`' production
//! graph builds its noises through Horizon's registry
//! directly; its use of this wrapper (and of `ImprovedNoise`,
//! [`Splitter::at`], [`Xoroshiro::next_bounded`]) is test-only,
//! so those surfaces stay until that lane drops them —
//! deleting them here would break its tests, not production.
//! The empty-amplitudes branch no longer reconstructs the
//! two positional forks and empty stack locally; it goes
//! through Horizon's zero-octave builder parameters and the
//! same `create`, pinned bit-for-bit in the tests below
//! (all-zero amplitudes likewise, stream position included).
//! The y=0 form production surface callers use
//! (`NormalNoise::get(x, 0.0, z)` — vegetation patches, clay
//! pools, bamboo density) is pinned bit-for-bit to Horizon's
//! 2D `NoiseStack::get2`, vanilla's `getValue(x, z)` form.
//!
//! Honest precision note: Horizon interpolates Perlin/Normal
//! noise in `f32` (its pinned vanilla target does), where the
//! previous local stack used `f64` throughout. Samples here are
//! that `f32` value widened to `f64`, so values can differ from
//! the old stack by ~1e-7 relative; RNG streams, seed splitting,
//! permutation tables, and octave layout are bit-identical.
//! Climate values at origin for seeds 20261214/42/12345 still
//! match the BDS black-box biomes (snowy taiga / dark forest /
//! ocean) — see the test at the bottom. Not phone-verified.

use std::sync::{Arc, Mutex, OnceLock};

use dashmap::DashMap;

use horizon_core::density::{
    compile_shift_noise, CachingDensitySampler, DensitySampler, NoiseSampler, SamplerContext,
    ShiftNoiseKind, ShiftedNoiseSampler,
};
#[cfg(all(test, feature = "core-tests"))]
use horizon_core::density::CellRangeMemo;
use horizon_core::noise::{Noise, NoiseStack};
#[cfg(all(test, feature = "core-tests"))]
use horizon_core::noise::{DensityVolume, PerlinNoise, SmearedPerlinNoise};
#[cfg(all(test, feature = "core-tests"))]
use horizon_core::position::BlockPos;
use horizon_core::random::{
    PositionalRandom, RandomSource, XoroshiroPositionalRandom, XoroshiroRandom,
};

// ---------------------------------------------------------- Xoroshiro
/// Bedrock-facing handle on Horizon's `XoroshiroRandom`.
#[derive(Clone)]
pub struct Xoroshiro {
    inner: XoroshiroRandom,
}

impl Xoroshiro {
    /// Vanilla `Xoroshiro128PlusPlus(seed)` (Stafford13 mixing).
    pub fn from_seed(seed: i64) -> Self {
        Self { inner: XoroshiroRandom::new(seed) }
    }
    /// The wrapped Horizon generator. Test-only: no production
    /// caller (grep 2026-12-16); production draws go through
    /// Horizon's own handles (`Splitter::horizon`, density's
    /// compiled graph). Kept for the stream-identity tests.
    #[cfg(all(test, feature = "core-tests"))]
    pub fn horizon_mut(&mut self) -> &mut XoroshiroRandom {
        &mut self.inner
    }
    /// Vanilla bounded `nextInt(bound)`; panics on `bound <= 0`,
    /// matching vanilla's `IllegalArgumentException`. Test-only:
    /// `density.rs`'s aquifer-cell test is the sole consumer.
    #[cfg(all(test, feature = "core-tests"))]
    pub fn next_bounded(&mut self, bound: i32) -> i32 {
        self.inner
            .next_int_bound(bound)
            .expect("bound must be positive")
    }
    /// Vanilla `forkPositional()`.
    pub fn splitter(&mut self) -> Splitter {
        Splitter { inner: self.inner.fork_positional() }
    }
}

/// Bedrock-facing handle on Horizon's `XoroshiroPositionalRandom`
/// (vanilla `PositionalRandomFactory`).
#[derive(Clone, Copy)]
pub struct Splitter {
    inner: XoroshiroPositionalRandom,
}

impl Splitter {
    /// The wrapped Horizon positional factory.
    pub fn horizon(&self) -> &XoroshiroPositionalRandom {
        &self.inner
    }
    /// Vanilla `PositionalRandomFactory.at(x, y, z)`. Test-only:
    /// production positional consumers use `horizon().at(..)`
    /// directly; `density.rs`'s aquifer-cell test is the sole
    /// consumer of this wrapper form.
    #[cfg(all(test, feature = "core-tests"))]
    pub fn at(&self, x: i32, y: i32, z: i32) -> Xoroshiro {
        Xoroshiro { inner: self.inner.at(BlockPos::new(x, y, z)) }
    }
    /// Vanilla `PositionalRandomFactory.fromHashOf(name)` (MD5
    /// name hash inside Horizon).
    pub fn split_string(&self, s: &str) -> Xoroshiro {
        Xoroshiro { inner: self.inner.from_hash_of(s) }
    }
}

// ------------------------------------------------------- ImprovedNoise
/// Vanilla `ImprovedNoise`, Horizon's `PerlinNoise` underneath.
/// Test-only reference stack (see module header): production
/// blended noise is Horizon's compiled form, so this type is
/// not compiled into production at all.
///
/// The smeared variant bakes its y-scale in at construction in
/// Horizon, while this API receives the scale per sample (the
/// test reference stack passes `smear * pow` per octave). So the
/// pre-construction RNG state is kept and a `SmearedPerlinNoise`
/// with the identical table is rebuilt by replaying it, cached
/// for the last scale seen — each blended octave always asks
/// for the same scale, so the cache is built once per octave.
#[cfg(all(test, feature = "core-tests"))]
pub struct ImprovedNoise {
    inner: PerlinNoise,
    /// RNG state before `inner` drew its offsets/permutation;
    /// replaying it reproduces the identical gradient table.
    replay: XoroshiroRandom,
    smeared: Mutex<Option<(u64, SmearedPerlinNoise)>>,
}

#[cfg(all(test, feature = "core-tests"))]
impl Clone for ImprovedNoise {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            replay: self.replay.clone(),
            smeared: Mutex::new(self.smeared.lock().unwrap().clone()),
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
impl ImprovedNoise {
    pub fn new(random: &mut Xoroshiro) -> Self {
        let replay = random.inner.clone();
        let inner = PerlinNoise::new(&mut random.inner);
        Self { inner, replay, smeared: Mutex::new(None) }
    }
    /// Plain sample; Horizon wraps coordinates and interpolates
    /// in `f32`, widened here to `f64`. Private: the only
    /// external consumer of this type is `density.rs`'s test
    /// reference stack, and it calls `get_smeared`.
    fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        f64::from(self.inner.get3(x, y, z))
    }
    /// Smeared sample (vanilla `ImprovedNoise.noise(x, y, z,
    /// yScale, yMax)`), Horizon's `SmearedPerlinNoise`.
    ///
    /// Horizon takes the fudge limit from the y it is handed, so
    /// `y_max` (the caller's pre-wrap scaled y) is passed as
    /// that y: Horizon re-wraps it for the cell lookup, which
    /// reproduces the old `y = wrap(y_max)` cell exactly. For
    /// `y_max >= 0` the fudge limit matches vanilla's
    /// `min(yMax, frac)`; for `y_max < 0` Horizon clamps the
    /// limit to the relative y instead of vanilla's negative
    /// `min` (`compute_fudge_y` in horizon-core) — this wrapper
    /// deliberately keeps Horizon's semantics, since production
    /// blended noise is Horizon's compiled stack and the test
    /// reference stack must agree with it bit for bit. The `y`
    /// argument is therefore only used
    /// for the `y_scale == 0` plain-sample path, where vanilla
    /// applies no fudge (and Horizon would divide by the scale).
    pub fn get_smeared(&self, x: f64, y: f64, z: f64, y_scale: f64, y_max: f64) -> f64 {
        if y_scale == 0.0 {
            return self.get(x, y, z);
        }
        let mut cache = self.smeared.lock().unwrap();
        let stale = cache
            .as_ref()
            .map_or(true, |(bits, _)| *bits != y_scale.to_bits());
        if stale {
            let mut replay = self.replay.clone();
            *cache = Some((
                y_scale.to_bits(),
                SmearedPerlinNoise::new(&mut replay, y_scale),
            ));
        }
        let (_, smeared) = cache.as_ref().unwrap();
        f64::from(smeared.get3(x, y_max, z))
    }
}

// --------------------------------------------------------- NormalNoise
/// Vanilla `NormalNoise` (two Perlin stacks at the 1.0181…
/// input factor), Horizon's parity construction underneath:
/// `create_parity` derives the base amplitude that makes the
/// value distribution match vanilla, `create` forks the two
/// positional factories and seeds each octave `octave_<index>`.
#[derive(Clone)]
pub struct NormalNoise {
    inner: NoiseStack,
}

impl NormalNoise {
    pub fn new(random: &mut Xoroshiro, first_octave: i32, amplitudes: &[f64]) -> Self {
        // `create_parity` rejects an empty amplitude list, where
        // the old local stack produced a silent zero noise while
        // still consuming both positional forks. Horizon's own
        // zero-octave builder parameters reproduce exactly that
        // through `create` (which forks twice even for an empty
        // stack), so no local fork/stack reconstruction remains.
        let params = if amplitudes.is_empty() {
            let mut builder = horizon_core::noise::NormalNoise::builder();
            builder.set_base_octave(first_octave);
            builder
                .set_octave_count(0)
                .expect("zero octave count is in range");
            builder.build()
        } else {
            horizon_core::noise::NormalNoise::create_parity(first_octave, amplitudes)
        };
        let inner = params
            .and_then(|params| params.create(&mut random.inner))
            .expect("valid NormalNoise amplitudes");
        Self { inner }
    }
    /// The wrapped Horizon noise stack.
    pub fn horizon(&self) -> &NoiseStack {
        &self.inner
    }
    pub fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        f64::from(self.inner.get3(x, y, z))
    }
}

// ------------------------------------------------- shift cache ids
/// Allocate the pair of `CachingDensitySampler` ids one
/// [`Climate`] owns for its shift_a/shift_b `cache_once`
/// nodes. Horizon cache ids are context-scoped slots, not
/// sampler identity: two samplers with the same id in one
/// `SamplerContext` share one cache cell, so the second
/// silently returns the first's value at a repeated
/// position. Every `Climate` therefore allocates its own
/// pair, and pairs are never recycled. Recycling a dropped
/// climate's pair was not safe merely because its fields had
/// dropped: a caller-owned context can outlive those fields
/// while still holding their cached shifts, so the next
/// climate reusing the pair would read the previous seed's
/// shifts from that context.
///
/// `None` only once the whole 0..=65535 id space has been
/// allocated (32768 climates): the caller then builds the
/// shifts without cache nodes — slower (offset re-evaluated
/// per field), values identical — instead of aliasing a pair
/// another climate used, which would silently serve that
/// climate's shifts at a repeated position in a shared
/// context. Never panics in world construction.
fn allocate_shift_cache_ids() -> Option<[usize; 2]> {
    static NEXT: Mutex<usize> = Mutex::new(0);
    let mut next = NEXT.lock().unwrap();
    if *next <= 65534 {
        let ids = [*next, *next + 1];
        *next += 2;
        Some(ids)
    } else {
        None
    }
}

// ------------------------------------------------------------- Climate
/// Vanilla overworld climate router fields, sampled live by
/// Horizon: five `shifted_noise` density functions (temperature,
/// vegetation, continentalness, erosion, ridge — the router's
/// `ridges` field; depth is the caller's y gradient, not a
/// noise) over the `minecraft:offset` shift_a/shift_b pair.
/// Only the noise parameter table below is local data (the
/// vanilla datapack values); every sample runs Horizon's
/// `ShiftedNoiseSampler` + compiled shifts.
/// Single owner of the vanilla climate noise parameter table
/// (name, firstOctave, amplitudes), router order minus depth.
/// `density.rs`'s Horizon registry JSON is generated from this
/// table -- do not restate it there (duplicate deleted
/// 2026-12-16; the test below restates it as an independent pin).
pub const CLIMATE_NOISE_PARAMS: [(&str, i32, &[f64]); 5] = [
    ("temperature", -10, &[1.5, 0.0, 1.0, 0.0, 0.0, 0.0]),
    ("vegetation", -8, &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
    (
        "continentalness",
        -9,
        &[1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0],
    ),
    ("erosion", -9, &[1.0, 1.0, 0.0, 1.0, 1.0]),
    ("ridge", -7, &[1.0, 2.0, 1.0, 0.0, 0.0, 0.0]),
];
/// `minecraft:offset` shift noise parameters, same single-owner
/// rule as [`CLIMATE_NOISE_PARAMS`].
pub const OFFSET_NOISE_PARAMS: (&str, i32, &[f64]) = ("offset", -3, &[1.0, 1.0, 1.0, 0.0]);

pub struct Climate {
    fields: [ShiftedNoiseSampler; 5],
    /// The `minecraft:offset` stack as a concrete stack: the
    /// same allocation the fields' compiled ShiftA/ShiftB
    /// nodes wrap as `Arc<dyn Noise>`, kept concrete so
    /// [`Climate::sample`]'s fast path evaluates the two
    /// shifts with two direct `get3` calls — no
    /// `SamplerContext` construction, no dyn delegate calls
    /// through the plain compiled nodes, no `Result` to
    /// unwrap. Construction is the only writer, so this
    /// cannot drift from the fields' shift noise; the shift
    /// formulas themselves are pinned bit-for-bit against
    /// the compiled nodes in the tests below.
    offset: Arc<NoiseStack>,
    /// The fields' source noises as concrete stacks: the
    /// same allocations `fields[i].source.noise` holds as
    /// `Arc<dyn Noise>`, kept concrete so the fast path's
    /// five `get3` calls skip the vtable. Same
    /// construction-only-writer rule as `offset`.
    sources: [Arc<NoiseStack>; 5],
    /// Whether every field shares field 0's shift nodes, has
    /// no y shift, and carries source scales bitwise equal
    /// to xz 0.25 / y 0.0 — the invariant
    /// [`Climate::sample`]'s fast path relies on to compute
    /// the shifted sample coordinates once for all five
    /// fields, reusing the shifts' own `x * 0.25` /
    /// `z * 0.25` (bitwise, not `==`, so a `-0.0` scale can
    /// never alias `0.0` and flip a signed zero in the
    /// coordinates). Computed once at construction instead
    /// of re-walking all five fields on every sample:
    /// `fields` is private and never mutated after
    /// construction, so the cached value cannot go stale.
    shared_shifts: bool,
}

impl Climate {
    pub fn new(seed: i64) -> Self {
        Self::with_shift_cache_ids(seed, allocate_shift_cache_ids())
    }
    /// `cache_ids: None` is the id-space-exhausted fallback
    /// (see `allocate_shift_cache_ids`); split out so tests
    /// can pin that path without allocating 32768 climates.
    fn with_shift_cache_ids(seed: i64, cache_ids: Option<[usize; 2]>) -> Self {
        let splitter = Xoroshiro::from_seed(seed).splitter();
        let make = |name: &str, first_octave: i32, amps: &[f64]| -> Arc<NoiseStack> {
            Arc::new(
                NormalNoise::new(
                    &mut splitter.split_string(&format!("minecraft:{name}")),
                    first_octave,
                    amps,
                )
                .inner,
            )
        };
        // Vanilla wraps both shifts in cache_once; the Horizon
        // cache nodes keep the shared offset noise at two
        // evaluations per sample. Their ids are this instance's
        // never-recycled allocated pair (see
        // `allocate_shift_cache_ids`), never a fixed 0/1 shared
        // with every other seed's climate. With no pair
        // available (id space exhausted) the shifts are the
        // plain compiled samplers: no cache node, no aliasing.
        let offset = make(OFFSET_NOISE_PARAMS.0, OFFSET_NOISE_PARAMS.1, OFFSET_NOISE_PARAMS.2);
        // Each shift's field slot wraps the plain compiled
        // node in this instance's cache_once pair, or is the
        // plain node itself when no pair is available.
        // `sample` keeps the concrete `offset` stack instead
        // of the plain nodes (see the `offset` field).
        let shift = |kind: ShiftNoiseKind, slot: usize| -> Arc<dyn DensitySampler> {
            let plain = compile_shift_noise(offset.clone(), kind);
            match cache_ids {
                Some(ids) => Arc::new(
                    CachingDensitySampler::new(ids[slot], plain)
                        .expect("shift cache id in range"),
                ) as Arc<dyn DensitySampler>,
                None => plain,
            }
        };
        let shift_x = shift(ShiftNoiseKind::ShiftA, 0);
        let shift_z = shift(ShiftNoiseKind::ShiftB, 1);
        let sources = CLIMATE_NOISE_PARAMS
            .map(|(name, first_octave, amps)| make(name, first_octave, amps));
        let fields = std::array::from_fn(|i| ShiftedNoiseSampler {
            source: NoiseSampler {
                noise: sources[i].clone(),
                xz_scale: 0.25,
                y_scale: 0.0,
            },
            shift_x: shift_x.clone(),
            shift_y: None,
            shift_z: shift_z.clone(),
        });
        let shared_shifts = fields.iter().all(|field| {
            field.shift_y.is_none()
                && Arc::ptr_eq(&field.shift_x, &fields[0].shift_x)
                && Arc::ptr_eq(&field.shift_z, &fields[0].shift_z)
                && field.source.xz_scale.to_bits() == 0.25f64.to_bits()
                && field.source.y_scale.to_bits() == 0.0f64.to_bits()
        });
        Self {
            fields,
            offset,
            sources,
            shared_shifts,
        }
    }
    /// The five Horizon router samplers, in router order minus
    /// depth: temperature, vegetation, continentalness, erosion,
    /// ridges. Graph consumers sample these directly;
    /// [`Climate::sample`] shares their source noises and
    /// offset stack through its fast path, and `sample` is production-
    /// live via `worldgen::Gen::climate_at`, and
    /// `live48::spawn_finder` samples them runtime-live for
    /// the spawn search. `live48::router::BedrockRouter::
    /// climate_sampler` (the router-root composition, a
    /// different sampler over duplicate roots); see the module
    /// header. Block coordinates (the caller
    /// quart-snaps, as `horizon-world`'s `ClimateSampler` does
    /// with `<< 2`). Their shift cache nodes own a
    /// never-recycled allocated id pair (if the id space is
    /// exhausted the shifts have no cache nodes at all), so
    /// one context may sample
    /// several seeds' fields interleaved; but ids remain
    /// graph-scoped, so a
    /// context also sampling a compiled Horizon graph — which
    /// allocates its own ids from 0 — must not be shared with
    /// these fields (a same-position hit would return the
    /// other graph's shift).
    pub fn horizon_fields(&self) -> &[ShiftedNoiseSampler; 5] {
        &self.fields
    }
    /// (temperature, humidity, continentalness, erosion, weirdness)
    /// at a block column: the `ShiftA`/`ShiftB` shifts (see
    /// [`Climate::horizon_fields`]) applied to the five source
    /// noises. The fast path restates the compiled nodes'
    /// shift formulas on the concrete offset stack; pinned
    /// bit-for-bit to those nodes and to the field graph by
    /// `climate_is_direct_horizon_shifted_noise`,
    /// `climate_sample_fast_path_is_bit_identical_to_fields`,
    /// and `climate_fast_path_offset_and_sources_are_the_fields_own`.
    pub fn sample(&self, x: i32, z: i32) -> [f64; 5] {
        // Fast path, bit-identical to sampling all five fields
        // through a fresh cached context: construction shares
        // one shift_x/shift_z node across the fields, never
        // sets shift_y, and gives every field source scales
        // bitwise xz 0.25 / y 0.0, so evaluate each shift
        // once, form the shifted coordinates once (instead of
        // recomputing the same `x * xz_scale + shift_x` /
        // `0.0 * y_scale` / `z * xz_scale + shift_z` per
        // field), and apply them to every field's source
        // noise with `ShiftedNoiseSampler::sample_value`'s
        // own arithmetic. The old route paid per sample a
        // heap allocation for the context's cache-cell
        // vector — sized to this climate's allocated cache
        // id, so it grew with every seed `climate_for_seed`
        // retained — plus eight redundant cache-hit dyn
        // calls for shifts already known; the next route
        // still built a `SamplerContext` and paid three dyn
        // delegate calls (Unary -> NoiseSampler, ShiftB)
        // plus two `Result` unwraps per sample to evaluate
        // the plain compiled shift nodes. Those nodes are
        // exactly `offset.get3(x*0.25, 0, z*0.25) * 4` and
        // `offset.get3(z*0.25, x*0.25, 0) * 4` (f32 multiply,
        // widened after), so the fast path runs them
        // directly on the concrete offset stack the nodes
        // wrap, reusing `x * 0.25` / `z * 0.25` for the
        // source coordinates the `shared_shifts` invariant
        // pins to the same scale, and the sources through
        // their concrete stacks, skipping five more vtable
        // calls. If the shared-shift/scale invariant ever
        // stops holding, fall back to the field graph rather
        // than approximate it. The invariant is checked once
        // at construction (`shared_shifts`), not per sample.
        let fields = self.horizon_fields();
        if !self.shared_shifts {
            let mut context = SamplerContext::cached();
            return std::array::from_fn(|i| {
                f64::from(
                    fields[i]
                        .sample_value(&mut context, [x, 0, z])
                        .expect("climate shifted-noise graph is infallible"),
                )
            });
        }
        let xq = x as f64 * 0.25;
        let zq = z as f64 * 0.25;
        let shift_x = f64::from(self.offset.get3(xq, 0.0, zq) * 4.0);
        let shift_z = f64::from(self.offset.get3(zq, xq, 0.0) * 4.0);
        // One coordinate triple for all five fields: the
        // `shared_shifts` invariant pins every field's scales
        // bitwise to xz 0.25 / y 0.0, so `xq`/`zq` are each
        // field's own `x * xz_scale` / `z * xz_scale`, and
        // the y term `0.0 * y_scale` is `+0.0`.
        let sample_x = xq + shift_x;
        let sample_z = zq + shift_z;
        std::array::from_fn(|i| f64::from(self.sources[i].get3(sample_x, 0.0, sample_z)))
    }
}

/// Single-flight per-seed cache lookup: exactly one caller
/// runs `build` for a seed, however many arrive together;
/// the rest wait on that seed's `OnceLock` and share its
/// instance. The DashMap guard is dropped before `build`
/// runs (only the placeholder slot is inserted under the
/// shard lock), so construction neither blocks other seeds
/// hashing to the shard nor serializes across seeds, while
/// a hit never takes the shard's write lock (the entry API
/// does) — concurrent chunk workers sampling one seed stay
/// parallel. A hit on an already-built seed clones only the
/// value `Arc` while the read guard is held (no user code
/// runs there), skipping the slot `Arc` clone/drop pair —
/// two atomic refcount RMWs on the one cacheline every
/// worker hitting that seed shares. Split out generic so
/// the exactly-one-build property is testable with a
/// counting builder: the old build-outside-then-publish
/// route let every racing first
/// caller build a whole climate (46 Perlin noises) and drop
/// all but one unpublished, burning each dropped climate's
/// never-recycled shift cache-id pair out of the finite
/// 0..=65535 space.
fn get_or_build_cached<T>(
    cache: &DashMap<i64, Arc<OnceLock<Arc<T>>>>,
    seed: i64,
    build: impl FnOnce() -> Arc<T>,
) -> Arc<T> {
    if let Some(entry) = cache.get(&seed) {
        if let Some(value) = entry.value().get() {
            return Arc::clone(value);
        }
        // Slot exists but its build is still in flight (or
        // panicked, leaving it uninitialized): clone the slot
        // and drop the guard explicitly, then wait/build
        // single-flight. Shadowing alone kept the read guard
        // alive to the end of this block (drop runs at scope
        // end, not last use), so a waiting/building caller
        // blocked every writer to this shard -- other seeds'
        // first callers hashing there -- for the whole build.
        let slot = Arc::clone(entry.value());
        drop(entry);
        return Arc::clone(slot.get_or_init(build));
    }
    let slot = Arc::clone(
        cache
            .entry(seed)
            .or_insert_with(|| Arc::new(OnceLock::new()))
            .value(),
    );
    Arc::clone(slot.get_or_init(build))
}

/// Shared per-seed climate (construction builds 46 Perlin
/// noises: zero amplitudes are skipped, two stacks per octave).
pub fn climate_for_seed(seed: i64) -> Arc<Climate> {
    static CACHE: OnceLock<DashMap<i64, Arc<OnceLock<Arc<Climate>>>>> =
        OnceLock::new();
    get_or_build_cached(CACHE.get_or_init(DashMap::new), seed, || {
        Arc::new(Climate::new(seed))
    })
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use horizon_core::noise::Noise as _;
    // No `RandomSource as _` here: check14 flagged it unused
    // because `super::*` already brings the trait
    // in, exactly as it brings `DensitySampler` for the
    // `sample_value` calls below.

    #[test]
    fn rng_stream_is_direct_horizon() {
        // The surviving wrapper surface (from_seed / next_bounded /
        // splitter / split_string), interleaved with draws through
        // horizon_mut(), is bit-identical to calling
        // horizon_core::random::XoroshiroRandom directly — i.e.
        // horizon_mut shares the wrapper's state, not a copy.
        for seed in [0i64, 42, -7179544617146600325, i64::MAX] {
            let mut ours = Xoroshiro::from_seed(seed);
            let mut horizon = XoroshiroRandom::new(seed);
            for _ in 0..64 {
                assert_eq!(ours.horizon_mut().next_long(), horizon.next_long());
                assert_eq!(ours.next_bounded(10), horizon.next_int_bound(10).unwrap());
                assert_eq!(ours.horizon_mut().next_double(), horizon.next_double());
                assert_eq!(ours.horizon_mut().next_gaussian(), horizon.next_gaussian());
            }
            // splitter() consumes the same fork_positional draws.
            let mut a = ours.splitter().split_string("minecraft:aquifer");
            let mut b = horizon.fork_positional().from_hash_of("minecraft:aquifer");
            assert_eq!(a.horizon_mut().next_long(), b.next_long());
        }
    }

    #[test]
    fn positional_is_direct_horizon() {
        let sp = Xoroshiro::from_seed(42).splitter();
        let horizon = XoroshiroRandom::new(42).fork_positional();
        // at(): same position agrees, neighbour differs.
        assert_eq!(
            sp.at(10, -20, 30).horizon_mut().next_long(),
            horizon.at(BlockPos::new(10, -20, 30)).next_long()
        );
        assert_ne!(
            sp.at(10, -20, 30).horizon_mut().next_long(),
            sp.at(11, -20, 30).horizon_mut().next_long()
        );
        assert_eq!(
            sp.split_string("octave_-9").horizon_mut().next_long(),
            horizon.from_hash_of("octave_-9").next_long()
        );
    }

    #[test]
    fn improved_noise_is_direct_horizon() {
        let mut rng = Xoroshiro::from_seed(99);
        let noise = ImprovedNoise::new(&mut rng);
        let horizon = PerlinNoise::new(&mut XoroshiroRandom::new(99));
        // Identical table: offsets and permutation.
        assert_eq!(noise.inner.table().offsets(), horizon.table().offsets());
        assert_eq!(
            noise.inner.table().permutations(),
            horizon.table().permutations()
        );
        for (x, y, z) in [(1.25, 2.5, -3.75), (0.0, 0.0, 0.0), (-100.5, 64.25, 999.75)] {
            assert_eq!(noise.get(x, y, z), f64::from(horizon.get3(x, y, z)));
        }
        // Smeared: identical to a Horizon SmearedPerlinNoise built
        // from the same stream, fed y_max as its y (see get_smeared
        // docs); second call hits the cache, a new scale rebuilds.
        for scale in [0.125f64, 0.125, 4.0, 0.0625] {
            let smeared =
                SmearedPerlinNoise::new(&mut XoroshiroRandom::new(99), scale);
            assert_eq!(
                noise.get_smeared(1.25, 2.5, -3.75, scale, 2.5),
                f64::from(smeared.get3(1.25, 2.5, -3.75)),
                "scale {scale}"
            );
        }
        // Zero scale is the plain sample, exactly.
        assert_eq!(
            noise.get_smeared(1.25, 2.5, -3.75, 0.0, 2.5),
            noise.get(1.25, 2.5, -3.75)
        );
        // Clone keeps table and smeared cache behaviour.
        let cloned = noise.clone();
        assert_eq!(cloned.get(1.25, 2.5, -3.75), noise.get(1.25, 2.5, -3.75));
        assert_eq!(
            cloned.get_smeared(1.25, 2.5, -3.75, 0.125, 2.5),
            noise.get_smeared(1.25, 2.5, -3.75, 0.125, 2.5)
        );
    }

    #[test]
    fn normal_noise_is_direct_horizon_parity() {
        // Climate-shaped parameters, sampled off-origin too.
        let amps = [1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0];
        let mut rng = Xoroshiro::from_seed(20261214);
        let noise = NormalNoise::new(&mut rng, -9, &amps);
        let stack = horizon_core::noise::NormalNoise::create_parity(-9, &amps)
            .unwrap()
            .create(&mut XoroshiroRandom::new(20261214))
            .unwrap();
        for (x, y, z) in [(0.0, 0.0, 0.0), (12.5, 0.0, -40.25), (1000.0, 30.0, 1000.0)] {
            assert_eq!(noise.get(x, y, z), f64::from(stack.get3(x, y, z)));
            assert!(noise.get(x, y, z).is_finite());
        }
        // Construction consumed the same stream (two forks).
        let mut reference = XoroshiroRandom::new(20261214);
        let _ = reference.fork_positional();
        let _ = reference.fork_positional();
        assert_eq!(rng.horizon_mut().next_long(), reference.next_long());
    }

    #[test]
    fn normal_noise_empty_and_zero_amplitudes() {
        // Empty: silent zero, but both positional forks consumed.
        let mut rng = Xoroshiro::from_seed(7);
        let noise = NormalNoise::new(&mut rng, -3, &[]);
        assert_eq!(noise.get(1.0, 2.0, 3.0), 0.0);
        let mut reference = Xoroshiro::from_seed(7);
        let _ = reference.splitter();
        let _ = reference.splitter();
        assert_eq!(
            rng.horizon_mut().next_long(),
            reference.horizon_mut().next_long()
        );
        // And bit-identical to Horizon's zero-octave parameters
        // created directly: same samples, same stream position.
        let mut builder = horizon_core::noise::NormalNoise::builder();
        builder.set_base_octave(-3);
        builder.set_octave_count(0).unwrap();
        let mut horizon_rng = XoroshiroRandom::new(7);
        let stack = builder
            .build()
            .unwrap()
            .create(&mut horizon_rng)
            .unwrap();
        assert_eq!(noise.get(1.0, 2.0, 3.0), f64::from(stack.get3(1.0, 2.0, 3.0)));
        let mut rng = Xoroshiro::from_seed(7);
        let _ = NormalNoise::new(&mut rng, -3, &[]);
        assert_eq!(rng.horizon_mut().next_long(), horizon_rng.next_long());
        // All-zero amplitudes: Horizon parity stack of no octaves.
        // Bit-identical to direct `create_parity(..).create(..)`,
        // samples and stream position alike: a zero-amplitude
        // octave must still consume exactly Horizon's draws, or
        // every noise seeded after it from the same stream shifts.
        let mut rng = Xoroshiro::from_seed(7);
        let noise = NormalNoise::new(&mut rng, -3, &[0.0, 0.0]);
        assert_eq!(noise.get(1.0, 2.0, 3.0), 0.0);
        let mut horizon_rng = XoroshiroRandom::new(7);
        let stack = horizon_core::noise::NormalNoise::create_parity(-3, &[0.0, 0.0])
            .unwrap()
            .create(&mut horizon_rng)
            .unwrap();
        assert_eq!(noise.get(1.0, 2.0, 3.0), f64::from(stack.get3(1.0, 2.0, 3.0)));
        assert_eq!(rng.horizon_mut().next_long(), horizon_rng.next_long());
    }

    #[test]
    fn normal_noise_y0_get_is_horizon_get2() {
        // Production surface callers sample this wrapper as
        // `get(x, 0.0, z)` (worldgen vegetation patches, clay
        // pools, bamboo density over `minecraft:surface`), where
        // vanilla's surface conditions call the 2D
        // `NormalNoise.getValue(x, z)`. Pin the two forms
        // bit-for-bit: Horizon's `NoiseStack::get2` (per-layer
        // `PerlinNoise::get2`, i.e. `get3_y0(wrap(x), wrap(z))`)
        // must equal the wrapper's y=0 `get3` at surface-shaped
        // parameters, negative/far columns included — a drift
        // here silently moves every patch/clay/bamboo decision
        // off vanilla's 2D field while looking like the same call.
        for (first_octave, amps) in [
            (-6, &[1.0, 1.0, 1.0][..]),
            (-9, &[1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0][..]),
            (-2, &[1.0][..]),
        ] {
            let noise = NormalNoise::new(
                &mut Xoroshiro::from_seed(20261214),
                first_octave,
                amps,
            );
            for (x, z) in [
                (0.0, 0.0),
                (12.5, -40.25),
                (-1000.75, 999.5),
                (30_000_000.0, -30_000_000.0),
            ] {
                assert_eq!(
                    noise.get(x, 0.0, z),
                    f64::from(noise.horizon().get2(x, z)),
                    "octave {first_octave} at {x},{z}"
                );
            }
        }
    }

    #[test]
    fn smeared_negative_and_wrapped_y_max() {
        // Blended noise passes y_max = y * pow unwrapped: below
        // y=0 it is negative (fudge falls back to the relative
        // y), far from origin it exceeds the wrap range (cell
        // lookup re-wraps). Both must stay bit-identical to a
        // Horizon SmearedPerlinNoise fed y_max as its y.
        let noise = ImprovedNoise::new(&mut Xoroshiro::from_seed(99));
        for (scale, y_max) in [
            (0.125f64, -3.25f64),
            (0.125, -0.001),
            (4.0, 40_000_000.5),
            (0.0625, -40_000_000.5),
        ] {
            let smeared =
                SmearedPerlinNoise::new(&mut XoroshiroRandom::new(99), scale);
            assert_eq!(
                noise.get_smeared(1.25, 0.0, -3.75, scale, y_max),
                f64::from(smeared.get3(1.25, y_max, -3.75)),
                "scale {scale} y_max {y_max}"
            );
            assert!(noise.get_smeared(1.25, 0.0, -3.75, scale, y_max).is_finite());
        }
        // Negative y_max clamp, pinned: Horizon's fudge limit
        // falls back to the relative y (vanilla's min(yMax,
        // frac) would stay negative), so a negative y_max gives
        // exactly the value of the same wrapped cell reached
        // from a large positive y_max, whose limit is also the
        // relative y. wrap(33_554_428.75) == -3.25 exactly.
        assert_eq!(
            noise.get_smeared(1.25, 0.0, -3.75, 0.125, -3.25),
            noise.get_smeared(1.25, 0.0, -3.75, 0.125, 33_554_428.75)
        );
    }

    #[test]
    fn climate_is_direct_horizon_shifted_noise() {
        // Reference: an independently built Horizon graph --
        // compile_shift_noise(ShiftA/ShiftB) in cache_once nodes
        // feeding ShiftedNoiseSampler (xz 0.25, y 0) -- with the
        // parameter table restated here so a transcription slip
        // in either place fails. No local shift formula: both
        // sides run Horizon's samplers, bit for bit, including
        // negative/far columns. This also pins that sample()
        // fast path agrees with the reference field graph.
        let table: [(&str, i32, &[f64]); 5] = [
            ("temperature", -10, &[1.5, 0.0, 1.0, 0.0, 0.0, 0.0]),
            ("vegetation", -8, &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
            (
                "continentalness",
                -9,
                &[1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0],
            ),
            ("erosion", -9, &[1.0, 1.0, 0.0, 1.0, 1.0]),
            ("ridge", -7, &[1.0, 2.0, 1.0, 0.0, 0.0, 0.0]),
        ];
        for seed in [0i64, 42, 20261214, -7179544617146600325] {
            let splitter = Xoroshiro::from_seed(seed).splitter();
            let make = |name: &str, first_octave: i32, amps: &[f64]| -> Arc<dyn Noise> {
                Arc::new(
                    NormalNoise::new(
                        &mut splitter.split_string(&format!("minecraft:{name}")),
                        first_octave,
                        amps,
                    )
                    .inner,
                )
            };
            let offset = make("offset", -3, &[1.0, 1.0, 1.0, 0.0]);
            let shift = |kind: ShiftNoiseKind, id: usize| -> Arc<dyn DensitySampler> {
                Arc::new(
                    CachingDensitySampler::new(id, compile_shift_noise(offset.clone(), kind))
                        .expect("shift cache id in range"),
                )
            };
            let shift_x = shift(ShiftNoiseKind::ShiftA, 0);
            let shift_z = shift(ShiftNoiseKind::ShiftB, 1);
            let reference: Vec<ShiftedNoiseSampler> = table
                .iter()
                .map(|(name, first_octave, amps)| ShiftedNoiseSampler {
                    source: NoiseSampler {
                        noise: make(name, *first_octave, amps),
                        xz_scale: 0.25,
                        y_scale: 0.0,
                    },
                    shift_x: shift_x.clone(),
                    shift_y: None,
                    shift_z: shift_z.clone(),
                })
                .collect();
            let climate = Climate::new(seed);
            for (x, z) in [
                (0, 0),
                (4, -8),
                (-100, 252),
                (12345, -6789),
                (-30_000_000, 30_000_000),
            ] {
                let mut context = SamplerContext::cached();
                let expected: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(reference[i].sample_value(&mut context, [x, 0, z]).unwrap())
                });
                assert_eq!(climate.sample(x, z), expected, "seed {seed} at {x},{z}");
                assert!(expected.iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn climate_shift_a_b_wiring_is_not_swapped_and_shared() {
        // Production wiring, not just compile_shift_noise in
        // isolation: every field's shift_x is the one shared
        // ShiftA node (offset(x*0.25, 0, z*0.25) * 4) and its
        // shift_z the one shared ShiftB node
        // (offset(z*0.25, x*0.25, 0) * 4), y-invariant, with
        // no y shift and source scales xz 0.25 / y 0. A swapped
        // ShiftA/ShiftB assignment fails the formula checks at
        // any asymmetric column where the two shifts differ
        // (asserted to occur), even though the reference-graph
        // test above restates the same assignment.
        let mut shifts_differ_somewhere = false;
        for seed in [0i64, 42, 20261214, -7179544617146600325] {
            let splitter = Xoroshiro::from_seed(seed).splitter();
            let offset: Arc<dyn Noise> = Arc::new(
                NormalNoise::new(
                    &mut splitter.split_string("minecraft:offset"),
                    -3,
                    &[1.0, 1.0, 1.0, 0.0],
                )
                .inner,
            );
            let climate = Climate::new(seed);
            for field in &climate.fields {
                assert!(Arc::ptr_eq(&field.shift_x, &climate.fields[0].shift_x));
                assert!(Arc::ptr_eq(&field.shift_z, &climate.fields[0].shift_z));
                assert!(!Arc::ptr_eq(&field.shift_x, &field.shift_z));
                assert!(field.shift_y.is_none());
                assert_eq!(field.source.xz_scale, 0.25);
                assert_eq!(field.source.y_scale, 0.0);
            }
            for (x, z) in [
                (4, -8),
                (-100, 252),
                (12345, -6789),
                (-30_000_000, 30_000_000),
            ] {
                // Non-zero y on purpose: both shifts ignore it.
                let shift_a = climate.fields[0]
                    .shift_x
                    .sample_value(&mut SamplerContext::cached(), [x, 319, z])
                    .unwrap();
                let shift_b = climate.fields[0]
                    .shift_z
                    .sample_value(&mut SamplerContext::cached(), [x, -64, z])
                    .unwrap();
                assert_eq!(
                    shift_a,
                    offset.get3(x as f64 * 0.25, 0.0, z as f64 * 0.25) * 4.0,
                    "ShiftA seed {seed} at {x},{z}"
                );
                assert_eq!(
                    shift_b,
                    offset.get3(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0,
                    "ShiftB seed {seed} at {x},{z}"
                );
                shifts_differ_somewhere |= shift_a != shift_b;
            }
        }
        assert!(shifts_differ_somewhere, "swap would be undetectable");
    }

    #[test]
    fn climate_fields_are_y_invariant_and_cache_is_position_keyed() {
        // Depth is not one of the five fields (the router
        // climate_sampler's sixth axis): sampling the fields at
        // any y gives the block-column sample, so a caller
        // adding depth scalar-side cannot double-count y. And
        // the shared shift cache_once nodes (this instance's
        // allocated id pair) are keyed by position: reusing one context across columns, then
        // back, returns each column's own values, not the
        // first column's stuck in the cache.
        let climate = Climate::new(42);
        let mut context = SamplerContext::cached();
        for (x, z) in [(0, 0), (37, -91), (0, 0), (-512, 1024), (37, -91)] {
            let expected = climate.sample(x, z);
            for y in [-64, 0, 319] {
                let got: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(
                        climate.horizon_fields()[i]
                            .sample_value(&mut context, [x, y, z])
                            .unwrap(),
                    )
                });
                assert_eq!(got, expected, "at {x},{y},{z}");
            }
        }
    }

    #[test]
    fn climate_shift_cache_ids_do_not_collide_across_seeds() {
        // Regression: every Climate used to wrap its shifts in
        // cache_once nodes with the fixed ids 0/1, so sampling
        // two seeds' fields through one SamplerContext at the
        // same position silently served the first seed's
        // shifts to the second. Interleaved shared-context
        // samples must equal each seed's fresh-context sample,
        // including fields cloned out of a Climate that has
        // since dropped (id pairs are never recycled, so the
        // next Climate cannot reuse the clone's pair).
        let a = Climate::new(42);
        let b = Climate::new(43);
        let cloned_a: Vec<ShiftedNoiseSampler> = a.horizon_fields().to_vec();
        drop(a);
        let c = Climate::new(20261214);
        let mut context = SamplerContext::cached();
        let mut seeds_differ_somewhere = false;
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (12345, -6789)] {
            let expected_a = Climate::new(42).sample(x, z);
            let expected_b = b.sample(x, z);
            let expected_c = c.sample(x, z);
            seeds_differ_somewhere |= expected_a != expected_b;
            for (fields, expected, label) in [
                (cloned_a.as_slice(), expected_a, "cloned 42"),
                (b.horizon_fields().as_slice(), expected_b, "43"),
                (c.horizon_fields().as_slice(), expected_c, "20261214"),
                // Second round in the same context: cache hits
                // must still be each seed's own shifts.
                (cloned_a.as_slice(), expected_a, "cloned 42 again"),
                (b.horizon_fields().as_slice(), expected_b, "43 again"),
            ] {
                let got: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(fields[i].sample_value(&mut context, [x, 0, z]).unwrap())
                });
                assert_eq!(got, expected, "{label} at {x},{z}");
            }
        }
        assert!(seeds_differ_somewhere, "collision would be undetectable");
    }

    #[test]
    fn climate_shift_cache_ids_are_not_recycled_under_live_context() {
        // Regression: id pairs used to return to a pool when a
        // Climate's fields dropped. A caller-owned context can
        // outlive those fields while still holding their cached
        // shifts, so a later Climate reusing the pair read the
        // previous seed's shifts at a repeated position. Keep
        // one context alive across dropped climates: every new
        // seed's fields must still return its own sample.
        let positions = [(0, 0), (37, -91), (-512, 1024)];
        let mut context = SamplerContext::cached();
        let mut previous: Option<Vec<[f64; 5]>> = None;
        for seed in [42i64, 43, 20261214, 12345] {
            let climate = Climate::new(seed);
            let expected: Vec<[f64; 5]> =
                positions.iter().map(|&(x, z)| climate.sample(x, z)).collect();
            if let Some(previous) = &previous {
                assert_ne!(&expected, previous, "seed {seed} would be undetectable");
            }
            for (&(x, z), expected) in positions.iter().zip(&expected) {
                let got: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(
                        climate.horizon_fields()[i]
                            .sample_value(&mut context, [x, 0, z])
                            .unwrap(),
                    )
                });
                assert_eq!(&got, expected, "seed {seed} at {x},{z}");
            }
            previous = Some(expected);
            drop(climate);
        }
    }

    #[test]
    fn climate_without_shift_cache_ids_never_aliases_another_seed() {
        // Regression: when the 0..=65535 cache-id space was
        // exhausted, the fallback pair was the shared [0, 1],
        // so the new climate's shifts aliased whichever live
        // climate owned ids 0/1 and a shared context served
        // that seed's shifts. The fallback is now uncached
        // shifts: identical values, no cache node to alias.
        // Pinned via the private constructor's None path, so
        // the test needs no 32768 allocated climates.
        let uncached = Climate::with_shift_cache_ids(43, None);
        // No cache node wraps shift_z: Horizon's plain ShiftB
        // sampler is pointwise with no inputs (`Some` of an
        // empty list), where the cache_once wrapper reports
        // exactly its inner sampler -- the plain ShiftB node.
        // (The plain ShiftA unary node also reports an input,
        // so shift_x cannot distinguish the two shapes this
        // way; its values are pinned by the interleave below.)
        let inputs = uncached.fields[0]
            .shift_z
            .pointwise_inputs()
            .expect("plain ShiftB is pointwise");
        assert!(inputs.is_empty(), "uncached shift_z has no cache wrapper");
        let cached = Climate::new(42);
        let cached_inputs = cached.fields[0]
            .shift_z
            .pointwise_inputs()
            .expect("cache_once wrapper is pointwise");
        assert_eq!(cached_inputs.len(), 1, "cached shift_z wraps one input");
        // The wrapped plain ShiftB node is exactly the direct
        // offset formula `sample`'s fast path runs, bit for
        // bit -- the fast path must not drift from the node
        // the graph consumers sample.
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (12345, -6789)] {
            assert_eq!(
                cached_inputs[0]
                    .sample_value(&mut SamplerContext::default(), [x, 0, z])
                    .unwrap(),
                cached.offset.get3(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0,
                "plain ShiftB vs direct offset at {x},{z}"
            );
        }
        // Values identical to the cached construction...
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (12345, -6789)] {
            assert_eq!(uncached.sample(x, z), Climate::new(43).sample(x, z));
        }
        // ...and interleaving both seeds' fields through one
        // context at the same positions returns each seed's
        // own values, twice over (cache hits included).
        let mut context = SamplerContext::cached();
        let mut seeds_differ_somewhere = false;
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (12345, -6789)] {
            let expected_uncached = uncached.sample(x, z);
            let expected_cached = cached.sample(x, z);
            seeds_differ_somewhere |= expected_uncached != expected_cached;
            for (fields, expected, label) in [
                (cached.horizon_fields().as_slice(), expected_cached, "42"),
                (
                    uncached.horizon_fields().as_slice(),
                    expected_uncached,
                    "43 uncached",
                ),
                (cached.horizon_fields().as_slice(), expected_cached, "42 again"),
                (
                    uncached.horizon_fields().as_slice(),
                    expected_uncached,
                    "43 uncached again",
                ),
            ] {
                let got: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(fields[i].sample_value(&mut context, [x, 0, z]).unwrap())
                });
                assert_eq!(got, expected, "{label} at {x},{z}");
            }
        }
        assert!(seeds_differ_somewhere, "aliasing would be undetectable");
    }

    #[test]
    fn climate_shift_cache_once_volume_needed_cell_range_delegate() {
        // Next audit after the sample_value pins above: the
        // shift cache_once nodes also serve sample_volume,
        // sample_needed, and cell_range, and none of those
        // paths had a test. Reference is the same seed built
        // without cache ids, whose shifts are Horizon's plain
        // compiled ShiftA/ShiftB samplers, so every assertion
        // is pure delegation (cached volume fill + cache-hit
        // copy, needed-mask values, interval) and must hold
        // bit for bit; no volume-vs-sample_value claim about
        // Horizon's kernels is made here.
        let cached = Climate::new(42);
        let uncached = Climate::with_shift_cache_ids(42, None);
        // Quart-strided xz, tall y: the shape a biome/climate
        // volume consumer samples, negative origin included.
        let volume = DensityVolume::new([3, 4, 2], [-37, -64, 91], [4, 16, 4]).unwrap();
        let size_y = volume.sizes()[1];
        for (cached_shift, uncached_shift, label) in [
            (
                &cached.fields[0].shift_x,
                &uncached.fields[0].shift_x,
                "ShiftA",
            ),
            (
                &cached.fields[0].shift_z,
                &uncached.fields[0].shift_z,
                "ShiftB",
            ),
        ] {
            // Volume: first fill, then a same-context repeat
            // (the cache_once hit must copy the same buffer),
            // both identical to the uncached shift's volume.
            let mut context = SamplerContext::cached();
            let mut first = vec![f32::NAN; volume.size()];
            cached_shift
                .sample_volume(&mut context, &mut first, volume)
                .unwrap();
            let mut hit = vec![f32::NAN; volume.size()];
            cached_shift
                .sample_volume(&mut context, &mut hit, volume)
                .unwrap();
            let mut plain = vec![f32::NAN; volume.size()];
            uncached_shift
                .sample_volume(&mut SamplerContext::cached(), &mut plain, volume)
                .unwrap();
            assert!(plain.iter().all(|v| v.is_finite()), "{label} volume");
            assert_eq!(first, plain, "{label} volume fill");
            assert_eq!(hit, plain, "{label} volume cache hit");
            // Needed mask: only the masked Ys are contractual
            // (the rest may differ), so assert exactly those,
            // cached against uncached. Buffer layout is
            // Y-innermost, so column = index / size_y.
            let columns = volume.size() / size_y;
            let needed: Vec<u64> = (0..columns).map(|c| 1u64 << (c % size_y)).collect();
            let mut masked = vec![f32::NAN; volume.size()];
            cached_shift
                .sample_needed(&mut SamplerContext::cached(), &mut masked, volume, &needed)
                .unwrap();
            let mut masked_plain = vec![f32::NAN; volume.size()];
            uncached_shift
                .sample_needed(
                    &mut SamplerContext::cached(),
                    &mut masked_plain,
                    volume,
                    &needed,
                )
                .unwrap();
            for (index, (got, expected)) in masked.iter().zip(&masked_plain).enumerate() {
                if (needed[index / size_y] >> (index % size_y)) & 1 == 1 {
                    assert_eq!(got, expected, "{label} needed at {index}");
                    assert_eq!(*got, plain[index], "{label} needed vs volume {index}");
                }
            }
            // Cell range: the cache node delegates to its
            // input's range, so it equals the plain
            // shift's interval for the same cell (fresh memo
            // per query, as the trait contract requires).
            assert_eq!(
                cached_shift.cell_range(
                    &SamplerContext::cached(),
                    volume,
                    &mut CellRangeMemo::default(),
                ),
                uncached_shift.cell_range(
                    &SamplerContext::cached(),
                    volume,
                    &mut CellRangeMemo::default(),
                ),
                "{label} cell_range"
            );
        }
    }

    #[test]
    fn climate_sample_fast_path_is_bit_identical_to_fields() {
        // sample() no longer routes through a fresh cached
        // context (its cache-cell vector allocation was sized
        // by the climate's allocated cache id and grew with every
        // retained seed); it evaluates the two shared shifts
        // once, uncached, and applies them to the five source
        // noises. That must stay bit-identical to sampling the
        // field graph itself — shared context with cache hits,
        // interleaved seeds, a second round at the same
        // positions, and the id-exhausted uncached construction
        // alike — or biome climate silently drifts from the
        // router fields spawn_finder/density sample.
        let climates = [
            Climate::new(42),
            Climate::new(-7179544617146600325),
            Climate::with_shift_cache_ids(20261214, None),
        ];
        let mut shared = SamplerContext::cached();
        for (x, z) in [
            (0, 0),
            (37, -91),
            (-512, 1024),
            (12345, -6789),
            (-30_000_000, 30_000_000),
            (i32::MAX, i32::MIN),
        ] {
            for round in 0..2 {
                for climate in &climates {
                    let expected: [f64; 5] = std::array::from_fn(|i| {
                        f64::from(
                            climate.horizon_fields()[i]
                                .sample_value(&mut shared, [x, 0, z])
                                .unwrap(),
                        )
                    });
                    assert_eq!(
                        climate.sample(x, z),
                        expected,
                        "round {round} at {x},{z}"
                    );
                    assert!(expected.iter().all(|v| v.is_finite()));
                }
            }
        }
    }

    #[test]
    fn climate_fast_path_offset_and_sources_are_the_fields_own() {
        // Regression pin for the fast path's devirtualization:
        // `sample` evaluates the shift formulas directly on
        // the concrete offset stack and the concrete source
        // stacks instead of routing through the fields'
        // cache_once wrappers, the plain compiled shift
        // nodes, and `Arc<dyn Noise>` sources. That is only
        // exact while the direct formulas are bit-identical
        // to the plain nodes the field slots wrap (or the
        // slots themselves, id-exhausted) -- a Horizon
        // shift-semantics change, or a construction drift
        // that built a second offset/source stack for the
        // fast path, would silently sample a different noise
        // than the graph spawn_finder/density read -- and
        // each concrete source is the same allocation its
        // field holds. Shape and values both pinned, cached
        // and id-exhausted constructions.
        for (climate, cached) in [
            (Climate::new(42), true),
            (Climate::with_shift_cache_ids(42, None), false),
        ] {
            // The plain compiled nodes: wrapped by the
            // cache_once slots when cached, the slots
            // themselves when the id space is exhausted.
            let inputs_x = climate.fields[0]
                .shift_x
                .pointwise_inputs()
                .expect("shift_x slot is pointwise");
            let inputs_z = climate.fields[0]
                .shift_z
                .pointwise_inputs()
                .expect("shift_z slot is pointwise");
            assert_eq!(inputs_x.len(), 1, "shift_x slot wraps one input");
            assert_eq!(
                inputs_z.len(),
                usize::from(cached),
                "shift_z slot wraps an input only when cached"
            );
            let plain_x = if cached {
                inputs_x[0]
            } else {
                &climate.fields[0].shift_x
            };
            let plain_z = if cached {
                inputs_z[0]
            } else {
                &climate.fields[0].shift_z
            };
            for i in 0..5 {
                assert_eq!(
                    Arc::as_ptr(&climate.sources[i]) as *const (),
                    Arc::as_ptr(&climate.fields[i].source.noise) as *const (),
                    "source {i} is the field's own allocation"
                );
            }
            for (x, z) in [
                (0, 0),
                (37, -91),
                (-512, 1024),
                (-30_000_000, 30_000_000),
                (i32::MAX, i32::MIN),
            ] {
                // The direct offset formulas equal both the
                // plain compiled nodes and the wrapped slots'
                // values (cache hit included on the second
                // round), bit for bit.
                let direct_x =
                    climate.offset.get3(x as f64 * 0.25, 0.0, z as f64 * 0.25) * 4.0;
                let direct_z =
                    climate.offset.get3(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0;
                assert_eq!(
                    plain_x
                        .sample_value(&mut SamplerContext::default(), [x, 0, z])
                        .unwrap(),
                    direct_x,
                    "plain ShiftA vs direct offset at {x},{z}"
                );
                assert_eq!(
                    plain_z
                        .sample_value(&mut SamplerContext::default(), [x, 0, z])
                        .unwrap(),
                    direct_z,
                    "plain ShiftB vs direct offset at {x},{z}"
                );
                let mut field_context = SamplerContext::cached();
                for _ in 0..2 {
                    assert_eq!(
                        climate.fields[0]
                            .shift_x
                            .sample_value(&mut field_context, [x, 0, z])
                            .unwrap(),
                        direct_x,
                        "ShiftA slot at {x},{z}"
                    );
                    assert_eq!(
                        climate.fields[0]
                            .shift_z
                            .sample_value(&mut field_context, [x, 0, z])
                            .unwrap(),
                        direct_z,
                        "ShiftB slot at {x},{z}"
                    );
                }
                // And the fast path still equals the field graph.
                let mut context = SamplerContext::cached();
                let expected: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(
                        climate.horizon_fields()[i]
                            .sample_value(&mut context, [x, 0, z])
                            .unwrap(),
                    )
                });
                assert_eq!(climate.sample(x, z), expected, "at {x},{z}");
            }
        }
    }

    #[test]
    fn climate_shared_shifts_flag_matches_fields() {
        // `sample` trusts the construction-time `shared_shifts`
        // flag instead of re-walking the fields per sample, so
        // pin it against the invariant recomputed from the
        // fields themselves, for both the cached-id and the
        // id-exhausted uncached constructions. The invariant
        // includes source scales bitwise xz 0.25 / y 0.0,
        // which is what lets the fast path form the shifted
        // coordinates once for all five fields, reusing the
        // shifts' own `x * 0.25` / `z * 0.25`. If a future construction
        // stops sharing the shift nodes or the scales, the flag
        // must say so and `sample` must take the field-graph
        // fallback rather than the fast path.
        for climate in [
            Climate::new(42),
            Climate::with_shift_cache_ids(20261214, None),
        ] {
            let recomputed = climate.fields.iter().all(|field| {
                field.shift_y.is_none()
                    && Arc::ptr_eq(&field.shift_x, &climate.fields[0].shift_x)
                    && Arc::ptr_eq(&field.shift_z, &climate.fields[0].shift_z)
                    && field.source.xz_scale.to_bits() == 0.25f64.to_bits()
                    && field.source.y_scale.to_bits() == 0.0f64.to_bits()
            });
            assert_eq!(climate.shared_shifts, recomputed);
            assert!(climate.shared_shifts, "construction shares shifts");
            for (x, z) in [(0, 0), (37, -91), (-30_000_000, 30_000_000)] {
                let mut context = SamplerContext::cached();
                let expected: [f64; 5] = std::array::from_fn(|i| {
                    f64::from(
                        climate.horizon_fields()[i]
                            .sample_value(&mut context, [x, 0, z])
                            .unwrap(),
                    )
                });
                assert_eq!(climate.sample(x, z), expected, "at {x},{z}");
            }
        }
    }

    #[test]
    fn climate_sample_fallback_when_invariant_does_not_hold() {
        // The fast path forms one shifted coordinate triple
        // for all five fields, which is only exact while the
        // `shared_shifts` invariant holds. No production
        // construction breaks it, so build the broken shape by
        // hand — one field on another seed's shift_x, one with
        // a different xz_scale, one with a `-0.0` y_scale
        // (bitwise different from `0.0`, equal under `==`) —
        // with the flag cleared, and pin `sample` to the field
        // graph itself. If the fallback ever approximated with
        // field 0's shifts/scales, the mutated fields would
        // drift from the graph here.
        let base = Climate::new(42);
        let mut fields = base.fields.clone();
        fields[1].shift_x = Climate::new(43).fields[0].shift_x.clone();
        fields[2].source.xz_scale = 0.5;
        fields[3].source.y_scale = -0.0;
        let broken = Climate {
            fields,
            // Ignored while the flag is cleared: the fallback
            // samples the field graph, not this.
            offset: base.offset.clone(),
            sources: base.sources.clone(),
            shared_shifts: false,
        };
        let mut context = SamplerContext::cached();
        let mut differs_from_base = false;
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (12345, -6789)] {
            let expected: [f64; 5] = std::array::from_fn(|i| {
                f64::from(
                    broken.horizon_fields()[i]
                        .sample_value(&mut context, [x, 0, z])
                        .unwrap(),
                )
            });
            assert_eq!(broken.sample(x, z), expected, "at {x},{z}");
            assert!(expected.iter().all(|v| v.is_finite()));
            differs_from_base |= expected != base.sample(x, z);
        }
        assert!(differs_from_base, "fallback drift would be undetectable");
    }

    #[test]
    fn climate_cache_concurrent_first_callers_share_instance() {
        let seed = 987_654_321i64;
        let instances: Vec<Arc<Climate>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| climate_for_seed(seed)))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for instance in &instances[1..] {
            assert!(Arc::ptr_eq(&instances[0], instance));
        }
    }

    #[test]
    fn climate_cache_single_flight_builds_exactly_once() {
        // Regression: racing first callers for a seed each
        // built a whole climate and dropped all but one
        // unpublished, burning every dropped climate's
        // never-recycled shift cache-id pair. The builder
        // below sleeps so all eight callers are inside the
        // race together; exactly one may run it, all must
        // share its instance, and a later caller (and a
        // different seed) must not rebuild the first seed.
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Barrier;
        let cache: DashMap<i64, Arc<OnceLock<Arc<i64>>>> = DashMap::new();
        let builds = AtomicUsize::new(0);
        let barrier = Barrier::new(8);
        let instances: Vec<Arc<i64>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        get_or_build_cached(&cache, 42, || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(20));
                            Arc::new(42)
                        })
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(builds.load(Ordering::SeqCst), 1, "duplicate builds");
        for instance in &instances[1..] {
            assert!(Arc::ptr_eq(&instances[0], instance));
        }
        assert_eq!(*instances[0], 42);
        // Hit path and another seed: no rebuild of seed 42.
        let again = get_or_build_cached(&cache, 42, || panic!("must not rebuild"));
        assert!(Arc::ptr_eq(&instances[0], &again));
        let other = get_or_build_cached(&cache, 43, || {
            builds.fetch_add(1, Ordering::SeqCst);
            Arc::new(43)
        });
        assert_eq!(*other, 43);
        assert_eq!(builds.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn climate_cache_hit_and_uninitialized_slot_paths() {
        // Regression for the hit fast path in
        // `get_or_build_cached`: an already-built seed must
        // return the shared instance without running the
        // builder (concurrent hits included), and a slot that
        // exists but is still uninitialized — build in flight
        // or panicked — must fall through to the single-flight
        // build and fill that same slot, not a replacement.
        let cache: DashMap<i64, Arc<OnceLock<Arc<i64>>>> = DashMap::new();
        let built = get_or_build_cached(&cache, 42, || Arc::new(42));
        let hits: Vec<Arc<i64>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        get_or_build_cached(&cache, 42, || {
                            panic!("hit must not rebuild")
                        })
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for hit in &hits {
            assert!(Arc::ptr_eq(&built, hit));
        }
        // Uninitialized slot pre-inserted, as a racing or
        // panicked first builder leaves behind.
        let slot = Arc::new(OnceLock::new());
        cache.insert(43, Arc::clone(&slot));
        let filled = get_or_build_cached(&cache, 43, || Arc::new(43));
        assert_eq!(*filled, 43);
        assert!(Arc::ptr_eq(slot.get().unwrap(), &filled));
        // And the filled slot now serves hits builder-free.
        let hit = get_or_build_cached(&cache, 43, || panic!("hit must not rebuild"));
        assert!(Arc::ptr_eq(&filled, &hit));
    }

    #[test]
    fn climate_cache_build_runs_without_dashmap_shard_guard() {
        // Regression: the uninitialized-slot path cloned the
        // slot but kept the DashMap read guard alive across
        // `get_or_init` (drop runs at scope end, not last use),
        // so a waiting/building caller blocked every writer to
        // that shard -- other seeds' first callers hashing
        // there -- for the whole climate build, contrary to
        // the guard-dropped contract on `get_or_build_cached`.
        // Inside the builder the shard must be write-lockable:
        // `try_get_mut` reports Locked while a read guard on
        // the shard is held.
        let cache: DashMap<i64, Arc<OnceLock<Arc<i64>>>> = DashMap::new();
        cache.insert(42, Arc::new(OnceLock::new()));
        let built = get_or_build_cached(&cache, 42, || {
            assert!(
                matches!(
                    cache.try_get_mut(&42),
                    dashmap::try_result::TryResult::Present(_)
                ),
                "builder ran under the DashMap shard guard"
            );
            Arc::new(42)
        });
        assert_eq!(*built, 42);
    }

    #[test]
    fn climate_matches_bds_origin_biomes() {
        // BDS origin biomes: 20261214 snowy taiga (temp low),
        // 42 dark forest (humid), 12345 ocean (cont < -0.19).
        let c = Climate::new(20261214).sample(0, 0);
        assert!(c[0] < -0.45, "temp {c:?}");
        let c = Climate::new(42).sample(0, 0);
        assert!(c[1] > 0.3, "humid {c:?}");
        let c = Climate::new(12345).sample(0, 0);
        assert!(c[2] < -0.19, "cont {c:?}");
        // Deterministic across constructions / cache.
        assert_eq!(
            climate_for_seed(42).sample(100, -200),
            Climate::new(42).sample(100, -200)
        );
        // The cache hands back the same shared instance.
        assert!(Arc::ptr_eq(&climate_for_seed(42), &climate_for_seed(42)));
        assert!(!Arc::ptr_eq(&climate_for_seed(42), &climate_for_seed(43)));
    }
}
