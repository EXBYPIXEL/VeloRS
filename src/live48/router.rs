//! Bedrock-facing wrapper over Horizon's vendored `NoiseRouter`
//! (`crates/horizon-world/src/worldgen/router.rs`, LGPL-3.0-or-later;
//! attribution in `NOTICE.md`).
//!
//! # Version check: Java 26.3 router vs Bedrock 1.21.50
//!
//! Horizon's router is explicitly "the eight terrain-router fields
//! used by Java Edition 26.3" (`router.rs:1`): `temperature`,
//! `vegetation`, `continents`, `erosion`, `depth`, `ridges`,
//! `chunk_surface_level`, `final_density`. It is only a root-binding
//! layer: `NoiseRouter::from_json` decodes eight density-function
//! roots (inline trees or `"namespace:name"` references) into a
//! caller-owned `DensityRegistry` graph, and `compile` turns them
//! into `RouterSamplers` through one shared `DensityCompiler`. The
//! trees themselves always come from the caller's registry JSON;
//! Horizon ships no drop-in Bedrock 1.21.50 parameter set (already
//! noted in `src/vanilla_noise.rs`), and Bedrock itself has no
//! datapack `noise_router` JSON at all — its values are the fixed
//! 1.21.50 trees/parameters `src/density.rs` encodes.
//!
//! The 1.21-era router (the shape Bedrock 1.21.50 terrain matches)
//! has fifteen slots. Where each one lives in the 26.3 shape:
//!
//! | 1.21.50 slot | 26.3 home |
//! |---|---|
//! | `barrier_noise` | `AquiferConfig` field `barrier` |
//! | `fluid_level_floodedness_noise` | `AquiferConfig` `fluid_level_floodedness` |
//! | `fluid_level_spread_noise` | `AquiferConfig` `fluid_level_spread` |
//! | `lava_noise` | `AquiferConfig` `lava` (plus 26.x-only `exclusion`, bound to constant 0 locally) |
//! | `temperature` | router `temperature` (same name/tree shape) |
//! | `vegetation` | router `vegetation` |
//! | `continents` | router `continents` (noise is `minecraft:continentalness`) |
//! | `erosion` | router `erosion` |
//! | `depth` | router `depth` |
//! | `ridges` | router `ridges` (noise is `minecraft:ridge`) |
//! | `initial_density_without_jaggedness` | **no slot** — keep as separate root `velors:density/initial_density` |
//! | `final_density` | router `final_density` |
//! | `vein_toggle` / `vein_ridged` / `vein_gap` | **no slot** — 26.3 ore veins carry their own feature densities |
//! | preliminary surface level (a scan, not a root, in 1.21) | router `chunk_surface_level`, a `find_top_surface` density root |
//!
//! Two semantic traps in that last row: Horizon's
//! `FindTopSurfaceSampler` tests `density > 0.0`, while the 1.21
//! preliminary scan tests `initial_density > 0.390625`, so the
//! Bedrock binding below feeds it `initial_density - 0.390625`; and
//! it returns `lower_bound` (-64) when nothing qualifies, where
//! 1.21 returns `i32::MAX` — consumers must not treat -64 as a real
//! surface without checking (the local aquifer binding already caps
//! its surface level for the same reason). It also does not
//! quart-snap `(x, z)`; the 1.21 scan does, so callers sample it at
//! quart-snapped columns (as `ClimateSampler` already does).
//!
//! # Viability verdict
//!
//! Replacing the local JSON trees with Horizon's router: **not
//! viable** — the router contains no trees, and feeding it 26.3
//! datapack trees would change terrain values, not just code.
//! Replacing the manual root-id array + compile loop in
//! `density::build_cave_samplers` with this wrapper: done (below).
//! `chunk_surface_level` binds inline as `find_top_surface` over
//! `velors:density/initial_density`, which stays a separate root
//! because 26.3 dropped its slot. The aquifer/vein slots stay where
//! they are (`AquiferConfig`, ore features); this wrapper does not
//! absorb them.
//!
//! # Wiring status (re-grep 2026-12-17; no cargo run in this lane)
//!
//! Mounted as `pub mod router;` in `src/live48/mod.rs:26`. The sole
//! production caller is `src/density.rs`:
//! `build_cave_samplers` registers all eight roots —
//! `velors:density/temperature` = `d_climate("temperature")` and
//! `velors:density/vegetation` = `d_climate("vegetation")` included
//! (shifted noise, xz 0.25, y_scale 0, `shift_a`/`shift_b` over
//! `minecraft:offset`) — with noise parameters identical to
//! `vanilla_noise::Climate` (temperature `-10, [1.5,0,1,0,0,0]`,
//! vegetation `-8, [1,1,0,0,0,0]`; verified by reading both tables,
//! and density's own test asserts router temperature/vegetation
//! match `Climate::sample` within 1e-5). It calls
//! [`BedrockRouter::compile_bedrock_overworld`] at density.rs:3031
//! and compiles the cave/`initial_density` roots through the
//! returned shared compiler. Every field then has a production
//! reader with an output effect: temperature/vegetation via
//! [`BedrockRouter::temperature`] / [`BedrockRouter::vegetation`]
//! (density.rs:3134, 3147, the engine accessors) and via
//! [`BedrockRouter::temperature_vegetation`] (density.rs:3196,
//! inside `climate_ctx`/`column`), continents/erosion/ridges via
//! [`BedrockRouter::sample`] in the same `climate_ctx`, depth via
//! `sample(RouterField::Depth)` (density.rs:3289),
//! `chunk_surface_level` via
//! [`BedrockRouter::preliminary_surface_level`] (density.rs:3332,
//! 3682; aquifer surface root clones the sampler at :3103), and
//! `final_density` via [`BedrockRouter::final_density`]
//! (density.rs:3457, 3617) plus volume sampling through
//! [`BedrockRouter::sampler`] (density.rs:3654, 3743 — the chunk
//! fill grid). Downstream, `worldgen` consumes the preliminary
//! level (worldgen.rs:2133) and the final-density grid/sampler
//! for terrain fill and heights. Counterpart parity: every
//! `NoiseRouter`/`RouterSamplers` method in
//! `crates/horizon-world/src/worldgen/router.rs` is wrapped
//! (`from_json`+`compile` via `compile_json`, `compile_climate`
//! via [`BedrockRouter::compile_climate_json`], `function`,
//! `get` via `sampler`, `climate_sampler`). Honest non-live
//! list: `climate`, `depth`, `function`, `compile_named_roots`,
//! `compile_climate_json` and `SLOT_MAP` have no production
//! caller and are demoted to `#[cfg(all(test, feature =
//! "g5-tests"))]` parity surface pinned by the tests below, not
//! live paths; `climate_sampler` is test-only (g5/core tests).
//! Do not report any of those as wired.
//!
//! # Temperature/vegetation consumer contract
//!
//! The accessors are consumed in production (above), but the
//! **biome-selection authority is still not this router**:
//! `worldgen::Gen::climate_at` (worldgen.rs:2624) ->
//! `vanilla_noise::Climate::sample` at the quart origin
//! (quart-cached) decides biomes, and
//! `live48::biome::climate_sampler_for_seed` composes its own
//! sampler from `Climate::horizon_fields` plus a caller depth;
//! `router().climate_sampler()` likewise has only its
//! quantized-agreement test. [`BedrockRouter::climate`] now
//! supplies the exact five-axis block-column shape
//! `climate_at` returns, so the switch is a caller-side change
//! only — but switching stays
//! BDS-diff-gated (density.rs header plan: offline equivalence,
//! then zero biome-id flips vs BDS 1.21.50 harvest, then switch,
//! then EXBY phone test) because graph `cache` nodes change
//! evaluation order. A future consumer must pick exactly one of
//! the two coordinate contracts below — mixing them shifts the
//! climate by 4x:
//!
//! - Block column (unquantized `f64`, y-invariant for the
//!   production `y_scale: 0` roots): [`BedrockRouter::temperature`]
//!   / [`BedrockRouter::vegetation`] /
//!   [`BedrockRouter::temperature_vegetation`], sampled at
//!   `[x, 0, z]`. This matches `Climate::sample(x, z)[0..2]` and
//!   `DensityEngine::temperature/vegetation(x, z)`; the caller
//!   quart-snaps first if it wants quart values, exactly as
//!   `climate_at` does. Vegetation is the humidity axis
//!   (`Climate::sample[1]`, `TargetPoint::humidity`) — same root,
//!   two names, never a second sample.
//! - Biome quart (quantized `i64` x10000, six axes incl. depth):
//!   [`BedrockRouter::climate_sampler`], whose `sample` takes
//!   quart positions and shifts `<< 2` itself (Horizon
//!   `ClimateSampler`). Never pre-shift, and never feed its
//!   quantized axes to a block-column consumer expecting `f64`.
//!
//! Both contracts share one context rule: the `SamplerContext`
//! must belong to this router's graph alone (cache-node ids are
//! graph-local; sharing with `vanilla_noise::Climate`'s fields or
//! the aquifer context can return another graph's cached shift).
//! One cached context per engine graph, reused across calls, is
//! the intended shape. Missing temperature/vegetation roots fail
//! binding (tests below) — no silent zero. Do not claim the
//! biome climate switch or `climate_sampler` live, and nothing
//! here is phone-verified: this lane ran no cargo (lane rule);
//! tests below pin the wrapper contract only.

#[cfg(all(test, feature = "g5-tests"))]
use std::collections::BTreeMap;
use std::sync::Arc;

use horizon_core::density::graph::{CompileError, DensityCompiler};
#[cfg(all(test, feature = "g5-tests"))]
use horizon_core::density::graph::FunctionId;
use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
use horizon_world::worldgen::climate::ClimateSampler;
use horizon_world::worldgen::density::DensityRegistry;
use horizon_world::worldgen::router::{NoiseRouter, RouterField, RouterSamplers};
use horizon_world::worldgen::DecodeError;

pub(crate) use horizon_world::worldgen::router::RouterField as Field;

/// Registry roots the production trees are bound under
/// (`src/density.rs` registers them under these names; a test
/// pins every const into [`BEDROCK_OVERWORLD_ROUTER_JSON`], so
/// registration and binding cannot drift silently). Consumers
/// name the field, not the string.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const TEMPERATURE_ROOT: &str = "velors:density/temperature";
/// Registry root for vegetation (= humidity axis; see header).
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const VEGETATION_ROOT: &str = "velors:density/vegetation";
/// Registry root for continents.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const CONTINENTS_ROOT: &str = "velors:density/continents";
/// Registry root for erosion.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const EROSION_ROOT: &str = "velors:density/erosion";
/// Registry root for depth.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const DEPTH_ROOT: &str = "velors:density/depth";
/// Registry root for ridges.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const RIDGES_ROOT: &str = "velors:density/ridges";
/// Registry root for `initial_density_without_jaggedness`, which
/// has no 26.3 router slot (see [`SLOT_MAP`]); the
/// `chunk_surface_level` binding below references it.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const INITIAL_DENSITY_ROOT: &str = "velors:density/initial_density";
/// Registry root for final density.
#[allow(dead_code)] // pinned by tests below; no prod reader
pub(crate) const FINAL_DENSITY_ROOT: &str = "velors:density/final_density";

/// The router JSON binding the Bedrock 1.21.50 overworld roots that
/// `src/density.rs` registers, in Horizon's 26.3 eight-field shape.
/// All eight roots exist in the production registry (see header),
/// including `temperature`/`vegetation` as `d_climate(..)`
/// shifted-noise trees. `chunk_surface_level` reproduces the 1.21
/// preliminary scan: `find_top_surface` over
/// `initial_density - 0.390625` (its threshold is `> 0.0`), upper
/// bound 320, lower bound -64, cell height 8 — sample it only at
/// quart-snapped `(x, z)`, and treat a `-64` result as "none"
/// (1.21 returns `i32::MAX` there;
/// [`BedrockRouter::preliminary_surface_level`] maps it back).
pub(crate) const BEDROCK_OVERWORLD_ROUTER_JSON: &str = r#"{
    "temperature": "velors:density/temperature",
    "vegetation": "velors:density/vegetation",
    "continents": "velors:density/continents",
    "erosion": "velors:density/erosion",
    "depth": "velors:density/depth",
    "ridges": "velors:density/ridges",
    "chunk_surface_level": {
        "type": "minecraft:find_top_surface",
        "density": {
            "type": "minecraft:add",
            "left": "velors:density/initial_density",
            "right": -0.390625
        },
        "upper_bound": 320,
        "lower_bound": -64,
        "cell_height": 8
    },
    "final_density": "velors:density/final_density"
}"#;

/// Where one 1.21.50 router slot lives in the 26.3 shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(all(test, feature = "g5-tests"))]
pub(crate) enum SlotHome {
    /// A field of Horizon's eight-field `NoiseRouter`.
    Router(RouterField),
    /// A field of Horizon's `AquiferConfig` (name as in its JSON).
    Aquifer(&'static str),
    /// No 26.3 slot; keep it outside the router.
    Separate(&'static str),
}

/// One row of the version map in the module header.
#[derive(Clone, Copy, Debug)]
#[cfg(all(test, feature = "g5-tests"))]
pub(crate) struct SlotMapping {
    pub bedrock_1_21_50: &'static str,
    pub home: SlotHome,
}

/// All fifteen 1.21.50 router slots plus the preliminary-surface
/// scan, mapped to their 26.3 homes. Order is the 1.21 record order.
#[cfg(all(test, feature = "g5-tests"))]
pub(crate) const SLOT_MAP: &[SlotMapping] = &[
    SlotMapping { bedrock_1_21_50: "barrier_noise", home: SlotHome::Aquifer("barrier") },
    SlotMapping {
        bedrock_1_21_50: "fluid_level_floodedness_noise",
        home: SlotHome::Aquifer("fluid_level_floodedness"),
    },
    SlotMapping {
        bedrock_1_21_50: "fluid_level_spread_noise",
        home: SlotHome::Aquifer("fluid_level_spread"),
    },
    SlotMapping { bedrock_1_21_50: "lava_noise", home: SlotHome::Aquifer("lava") },
    SlotMapping {
        bedrock_1_21_50: "temperature",
        home: SlotHome::Router(RouterField::Temperature),
    },
    SlotMapping {
        bedrock_1_21_50: "vegetation",
        home: SlotHome::Router(RouterField::Vegetation),
    },
    SlotMapping {
        bedrock_1_21_50: "continents",
        home: SlotHome::Router(RouterField::Continents),
    },
    SlotMapping {
        bedrock_1_21_50: "erosion",
        home: SlotHome::Router(RouterField::Erosion),
    },
    SlotMapping { bedrock_1_21_50: "depth", home: SlotHome::Router(RouterField::Depth) },
    SlotMapping {
        bedrock_1_21_50: "ridges",
        home: SlotHome::Router(RouterField::Ridges),
    },
    SlotMapping {
        bedrock_1_21_50: "initial_density_without_jaggedness",
        home: SlotHome::Separate(INITIAL_DENSITY_ROOT),
    },
    SlotMapping {
        bedrock_1_21_50: "final_density",
        home: SlotHome::Router(RouterField::FinalDensity),
    },
    SlotMapping {
        bedrock_1_21_50: "vein_toggle",
        home: SlotHome::Separate("ore-vein feature density"),
    },
    SlotMapping {
        bedrock_1_21_50: "vein_ridged",
        home: SlotHome::Separate("ore-vein feature density"),
    },
    SlotMapping {
        bedrock_1_21_50: "vein_gap",
        home: SlotHome::Separate("ore-vein feature density"),
    },
    SlotMapping {
        bedrock_1_21_50: "preliminary_surface_level (scan)",
        home: SlotHome::Router(RouterField::ChunkSurfaceLevel),
    },
];

/// Failure to decode or compile a router against a registry.
#[derive(Debug)]
pub(crate) enum RouterError {
    Decode(DecodeError),
    Compile(CompileError),
    /// A named root the caller asked to bind is not in the registry.
    UnknownRoot(&'static str),
    /// The same router field was bound twice (another field would
    /// be missing); rejected instead of panicking on the absent one.
    DuplicateField(&'static str),
    /// A root name outside the registry identifier charset
    /// (`namespace:path`, `[a-z0-9_.-]` plus `/` in the path), so it
    /// cannot be embedded in the binding JSON safely.
    InvalidRootName(&'static str),
}

impl std::fmt::Display for RouterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "noise router decode: {error}"),
            Self::Compile(error) => write!(f, "noise router compile: {error}"),
            Self::UnknownRoot(name) => write!(f, "noise router root not registered: {name}"),
            Self::DuplicateField(name) => write!(f, "noise router field bound twice: {name}"),
            Self::InvalidRootName(name) => write!(f, "noise router root name invalid: {name}"),
        }
    }
}
impl std::error::Error for RouterError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            Self::Compile(error) => Some(error),
            Self::UnknownRoot(_) | Self::DuplicateField(_) | Self::InvalidRootName(_) => None,
        }
    }
}
impl From<DecodeError> for RouterError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}
impl From<CompileError> for RouterError {
    fn from(error: CompileError) -> Self {
        Self::Compile(error)
    }
}

/// Compiled Horizon router samplers behind Bedrock-facing accessors.
/// The samplers share the caller's compiler cache namespace, so a
/// `SamplerContext` sampling them must belong to that graph alone
/// (same contract `src/density.rs` already follows).
#[derive(Debug)]
pub struct BedrockRouter {
    // Read only by the cfg-gated `function` parity accessor.
    #[cfg_attr(not(all(test, feature = "g5-tests")), allow(dead_code))]
    router: NoiseRouter,
    samplers: RouterSamplers,
}

impl BedrockRouter {
    /// Decode `json` (Horizon's eight-field shape) into `registry`,
    /// then compile all eight roots through a fresh seeded compiler
    /// built from that registry's graph. The compiler is returned
    /// so the caller compiles its remaining roots (caves,
    /// `initial_density`, aquifer) through the same shared cache
    /// namespace. Taking the registry by value is required: root
    /// ids belong to its graph, so a compiler built before decoding
    /// could not resolve them.
    pub(crate) fn compile_json(
        json: &str,
        mut registry: DensityRegistry,
        seed: i64,
        use_legacy_random: bool,
    ) -> Result<(Self, DensityCompiler), RouterError> {
        let router = NoiseRouter::from_json(json, &mut registry)?;
        let mut compiler =
            DensityCompiler::new_seeded(registry.into_graph(), seed, use_legacy_random);
        let samplers = router.compile(&mut compiler)?;
        Ok((Self { router, samplers }, compiler))
    }

    /// Bind the production Bedrock overworld roots
    /// ([`BEDROCK_OVERWORLD_ROUTER_JSON`]). Fails if any of the
    /// eight roots (temperature/vegetation included) is missing
    /// from the registry — no silent zero substitution.
    pub(crate) fn compile_bedrock_overworld(
        registry: DensityRegistry,
        seed: i64,
        use_legacy_random: bool,
    ) -> Result<(Self, DensityCompiler), RouterError> {
        Self::compile_json(BEDROCK_OVERWORLD_ROUTER_JSON, registry, seed, use_legacy_random)
    }

    /// Counterpart parity for Horizon's
    /// `NoiseRouter::compile_climate`: decode `json`, then compile
    /// only the six climate roots (temperature..ridges, vanilla
    /// sampler-binding order) — `chunk_surface_level` and
    /// `final_density` are decoded but not compiled, so a caller
    /// that only needs biome climate never pays their compile
    /// cost. They must still be present and decode: Horizon's
    /// `from_json` decodes all eight roots atomically, so a
    /// missing or invalid terrain root fails here too (pinned by
    /// test) — this is not a way to bind a six-field JSON. The
    /// shared compiler is returned for the
    /// caller's remaining roots, exactly as in
    /// [`Self::compile_json`]. No production caller today (module
    /// header); the live engine compiles all eight roots.
    #[cfg(all(test, feature = "g5-tests"))]
    pub(crate) fn compile_climate_json(
        json: &str,
        mut registry: DensityRegistry,
        seed: i64,
        use_legacy_random: bool,
    ) -> Result<(ClimateSampler, DensityCompiler), RouterError> {
        let router = NoiseRouter::from_json(json, &mut registry)?;
        let mut compiler =
            DensityCompiler::new_seeded(registry.into_graph(), seed, use_legacy_random);
        let sampler = router.compile_climate(&mut compiler)?;
        Ok((sampler, compiler))
    }

    /// Bind eight already-registered named roots, one per field, in
    /// `RouterField::ALL` order. This is the direct replacement for
    /// the hand-listed root-id array in `build_cave_samplers`: the
    /// names are checked against the registry first so a typo fails
    /// as [`RouterError::UnknownRoot`] instead of a decode error.
    #[cfg(all(test, feature = "g5-tests"))]
    pub(crate) fn compile_named_roots(
        roots: [(RouterField, &'static str); 8],
        registry: DensityRegistry,
        seed: i64,
        use_legacy_random: bool,
    ) -> Result<(Self, DensityCompiler), RouterError> {
        let mut fields: BTreeMap<&'static str, String> = BTreeMap::new();
        for (field, name) in roots {
            // Same normalization + charset as Horizon's registry
            // `identifier()` (density.rs:17), delegated to
            // horizon-core's `Identifier`: a missing or empty
            // namespace defaults to `minecraft`, because the
            // registry stores roots under the normalized name and
            // `reference`/`value` look up exactly. The charset
            // check also makes the name safe to embed quoted in
            // JSON below (a quote/backslash would otherwise break
            // out of it). Two local constraints are kept: the path
            // must be nonempty, and a lone `..` namespace — which
            // this check never refused, unlike vanilla — still
            // proceeds to the registry lookup below (so `..:path`
            // is `UnknownRoot`, not `InvalidRootName`).
            let normalized = match horizon_core::identifier::Identifier::try_parse(name) {
                Some(id) if !id.path().is_empty() => id.to_string(),
                _ => match name.strip_prefix("..:") {
                    Some(path)
                        if !path.is_empty()
                            && horizon_core::identifier::Identifier::is_valid_path(path) =>
                    {
                        name.to_owned()
                    }
                    _ => return Err(RouterError::InvalidRootName(name)),
                },
            };
            if registry.reference(&normalized).is_none()
                && registry.value(&normalized).is_none()
            {
                return Err(RouterError::UnknownRoot(name));
            }
            let name = normalized;
            // Eight entries over eight variants: a duplicate means
            // some field is missing. Reject it here; indexing the
            // map for the absent field below would panic. Binding
            // two fields to one root name stays allowed (shared
            // holder, as Horizon's own router test does).
            if fields.insert(field.name(), name).is_some() {
                return Err(RouterError::DuplicateField(field.name()));
            }
        }
        let json = format!(
            "{{{}}}",
            RouterField::ALL
                .iter()
                .map(|field| format!("\"{}\":\"{}\"", field.name(), fields[field.name()]))
                .collect::<Vec<_>>()
                .join(",")
        );
        Self::compile_json(&json, registry, seed, use_legacy_random)
    }

    /// The graph root id bound to `field` (for callers compiling
    /// extra roots, e.g. `initial_density`, in the same graph).
    #[cfg(all(test, feature = "g5-tests"))]
    pub(crate) fn function(&self, field: RouterField) -> FunctionId {
        self.router.function(field)
    }

    /// The compiled sampler for `field`.
    pub(crate) fn sampler(&self, field: RouterField) -> &Arc<dyn DensitySampler> {
        self.samplers.get(field)
    }

    /// Horizon's six-field climate sampler (temperature, vegetation,
    /// continents, erosion, depth, ridges) over the same roots.
    /// Samples at quart positions (`<< 2`), unlike
    /// `vanilla_noise::Climate::sample` (block columns) — see the
    /// header's BDS-diff gate before switching biome climate to it.
    #[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
    pub(crate) fn climate_sampler(&self) -> ClimateSampler {
        self.samplers.climate_sampler()
    }

    /// Router `temperature` at a **block** column (contract in the
    /// module header): sampled at `[x, 0, z]`, unquantized, no
    /// quart shift — the caller quart-snaps first if it wants the
    /// quart-origin value `Climate::sample`/`climate_at` use.
    /// y-invariance holds for the production root (`y_scale: 0`);
    /// a generic router root is simply evaluated at y = 0.
    pub(crate) fn temperature(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
    ) -> Result<f64, SampleError> {
        self.sample(RouterField::Temperature, context, [x, 0, z])
    }

    /// Router `vegetation` at a block column; see
    /// [`Self::temperature`]. This is the humidity axis
    /// (`Climate::sample[1]` / `TargetPoint::humidity`).
    pub(crate) fn vegetation(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
    ) -> Result<f64, SampleError> {
        self.sample(RouterField::Vegetation, context, [x, 0, z])
    }

    /// `[temperature, vegetation]` at a block column, in
    /// `Climate::sample[0..2]` order, through one shared context.
    /// Block-column contract; for quantized biome-quart axes use
    /// [`Self::climate_sampler`] instead — never both for one
    /// query.
    pub(crate) fn temperature_vegetation(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
    ) -> Result<[f64; 2], SampleError> {
        Ok([
            self.temperature(context, x, z)?,
            self.vegetation(context, x, z)?,
        ])
    }

    /// All five block-column climate axes at `(x, z)`, in
    /// `vanilla_noise::Climate::sample` / `worldgen::Gen::climate_at`
    /// order `[temperature, vegetation/humidity, continents,
    /// erosion, ridges]`, through one shared context so the
    /// `shift_a`/`shift_b` subtrees evaluate once. This is the
    /// single sampling site `DensityEngine::climate_ctx` currently
    /// hand-assembles from [`Self::temperature_vegetation`] plus
    /// three [`Self::sample`] calls, and the exact drop-in shape
    /// for `climate_at` once its BDS-diff gate passes (module
    /// header) — until then it is not the biome authority.
    /// Block-column contract: no quart shift, no quantization;
    /// the caller quart-snaps first, exactly as `climate_at` does.
    #[cfg(all(test, feature = "g5-tests"))]
    pub(crate) fn climate(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
    ) -> Result<[f64; 5], SampleError> {
        let [temperature, vegetation] = self.temperature_vegetation(context, x, z)?;
        Ok([
            temperature,
            vegetation,
            self.sample(RouterField::Continents, context, [x, 0, z])?,
            self.sample(RouterField::Erosion, context, [x, 0, z])?,
            self.sample(RouterField::Ridges, context, [x, 0, z])?,
        ])
    }

    /// Router `depth` at a block position (y gradient plus the
    /// offset spline in the production root); the named accessor
    /// for the `sample(RouterField::Depth, ..)` call
    /// `DensityEngine::depth` makes today.
    #[cfg(all(test, feature = "g5-tests"))]
    pub(crate) fn depth(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f64, SampleError> {
        self.sample(RouterField::Depth, context, position)
    }

    /// Sample one field at a block position, widened to `f64` like
    /// the rest of the density engine. The context must belong to
    /// this router's graph alone.
    pub(crate) fn sample(
        &self,
        field: RouterField,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f64, SampleError> {
        Ok(f64::from(
            self.sampler(field).sample_value(context, position)?,
        ))
    }

    /// `final_density` at a block position (solid iff `> 0`, the
    /// convention `worldgen`'s chunk fill already uses).
    pub(crate) fn final_density(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f64, SampleError> {
        self.sample(RouterField::FinalDensity, context, position)
    }

    /// Preliminary surface level at a column, 1.21 semantics as far
    /// as the 26.3 root allows: quart-snaps `(x, z)` like the local
    /// scan, and maps the root's `lower_bound` (-64) "none" result
    /// back to `i32::MAX`. A real surface exactly at -64 is
    /// therefore reported as none — the same ambiguity the local
    /// aquifer cap already accepts, disclosed here. A level
    /// at/above `i32::MAX` (only from a generic root; the
    /// production root is bounded by 320) clamps to
    /// `i32::MAX - 1`, so it cannot alias that "none" sentinel.
    pub(crate) fn preliminary_surface_level(
        &self,
        context: &mut SamplerContext,
        x: i32,
        z: i32,
    ) -> Result<i32, SampleError> {
        let level = self.sample(
            RouterField::ChunkSurfaceLevel,
            context,
            [crate::biome_params::quart_origin(x), 0,
             crate::biome_params::quart_origin(z)],
        )?;
        // The production root returns an integral probe y (or the
        // -64 "none"); floor first (Java `Mth.floor`, not
        // truncation toward zero), then map anything at/below the
        // -64 lower bound to "none" — checking before the floor
        // would return a fractional -63.5 as a real -64 surface,
        // exactly the ambiguous value consumers treat as none.
        // A non-finite level is "none" too, rather than letting
        // `as i32` silently turn NaN into 0.
        if !level.is_finite() {
            return Ok(i32::MAX);
        }
        let level = level.floor();
        Ok(if level <= -64.0 {
            i32::MAX
        } else if level >= f64::from(i32::MAX) {
            // `i32::MAX` is the reserved "none" sentinel above; a
            // saturating `as i32` cast would alias a huge finite
            // surface (generic root, e.g. a `mul` past 2^31) to it.
            i32::MAX - 1
        } else {
            level as i32
        })
    }
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;

    fn registry_with(roots: &[(&str, &str)]) -> DensityRegistry {
        let densities: BTreeMap<String, String> = roots
            .iter()
            .map(|(name, json)| (name.to_string(), json.to_string()))
            .collect();
        DensityRegistry::from_json(&BTreeMap::new(), &densities).unwrap()
    }

    #[test]
    fn slot_map_covers_every_1_21_50_slot_exactly_once() {
        assert_eq!(SLOT_MAP.len(), 16);
        let mut names: Vec<_> = SLOT_MAP.iter().map(|row| row.bedrock_1_21_50).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 16);
        // Every 26.3 router field is claimed by exactly one 1.21 slot.
        for field in RouterField::ALL {
            let claims = SLOT_MAP
                .iter()
                .filter(|row| row.home == SlotHome::Router(field))
                .count();
            assert_eq!(claims, 1, "field {}", field.name());
        }
        // The dropped slots stay separate, never silently aliased.
        for dropped in [
            "initial_density_without_jaggedness",
            "vein_toggle",
            "vein_ridged",
            "vein_gap",
        ] {
            let row = SLOT_MAP
                .iter()
                .find(|row| row.bedrock_1_21_50 == dropped)
                .unwrap();
            assert!(matches!(row.home, SlotHome::Separate(_)), "{dropped}");
        }
        // The four aquifer slots keep their exact AquiferConfig
        // JSON names (header table); a rename there must not pass
        // as a still-correct map.
        for (slot, aquifer_field) in [
            ("barrier_noise", "barrier"),
            ("fluid_level_floodedness_noise", "fluid_level_floodedness"),
            ("fluid_level_spread_noise", "fluid_level_spread"),
            ("lava_noise", "lava"),
        ] {
            let row = SLOT_MAP
                .iter()
                .find(|row| row.bedrock_1_21_50 == slot)
                .unwrap();
            assert_eq!(row.home, SlotHome::Aquifer(aquifer_field), "{slot}");
        }
        // The one Separate root that is a real registry name (not a
        // prose placeholder) is the const the binding JSON uses.
        let initial = SLOT_MAP
            .iter()
            .find(|row| row.bedrock_1_21_50 == "initial_density_without_jaggedness")
            .unwrap();
        assert_eq!(initial.home, SlotHome::Separate(INITIAL_DENSITY_ROOT));
    }

    #[test]
    fn router_error_display_names_the_offending_root_or_field() {
        // Binding errors carry the name verbatim (callers surface
        // these in logs); decode/compile chaining is pinned in
        // compile_named_roots_normalizes_default_namespace.
        assert_eq!(
            RouterError::UnknownRoot("velors:density/temperature").to_string(),
            "noise router root not registered: velors:density/temperature"
        );
        assert_eq!(
            RouterError::DuplicateField("vegetation").to_string(),
            "noise router field bound twice: vegetation"
        );
        assert_eq!(
            RouterError::InvalidRootName("Bad Name").to_string(),
            "noise router root name invalid: Bad Name"
        );
    }

    #[test]
    fn bedrock_json_names_all_eight_26_3_fields() {
        for field in RouterField::ALL {
            assert!(
                BEDROCK_OVERWORLD_ROUTER_JSON.contains(&format!("\"{}\"", field.name())),
                "missing {}",
                field.name()
            );
        }
        // The 1.21 threshold is folded into the surface root, and no
        // 26.3 datapack tree is smuggled in: every leaf is a local
        // `velors:density/*` root or the threshold constant.
        assert!(BEDROCK_OVERWORLD_ROUTER_JSON.contains("-0.390625"));
        assert!(!BEDROCK_OVERWORLD_ROUTER_JSON.contains("minecraft:overworld"));
        // Every root const is the exact string the JSON binds, in
        // its own field (initial_density inside the surface root):
        // registration-side names cannot drift from the binding.
        for (field, root) in [
            ("temperature", TEMPERATURE_ROOT),
            ("vegetation", VEGETATION_ROOT),
            ("continents", CONTINENTS_ROOT),
            ("erosion", EROSION_ROOT),
            ("depth", DEPTH_ROOT),
            ("ridges", RIDGES_ROOT),
            ("final_density", FINAL_DENSITY_ROOT),
        ] {
            assert!(
                BEDROCK_OVERWORLD_ROUTER_JSON
                    .contains(&format!("\"{field}\": \"{root}\"")),
                "{field} root drift"
            );
        }
        assert!(BEDROCK_OVERWORLD_ROUTER_JSON
            .contains(&format!("\"left\": \"{INITIAL_DENSITY_ROOT}\"")));
    }

    #[test]
    fn compile_json_samples_each_field_from_its_own_root() {
        // Distinct constants per field prove the binding order.
        let json = r#"{"temperature":1,"vegetation":2,"continents":3,
            "erosion":4,"depth":5,"ridges":6,"chunk_surface_level":64,
            "final_density":-0.25}"#;
        let (bedrock, _compiler) =
            BedrockRouter::compile_json(json, registry_with(&[]), 42, false).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in [
            (RouterField::Temperature, 1.0),
            (RouterField::Vegetation, 2.0),
            (RouterField::Continents, 3.0),
            (RouterField::Erosion, 4.0),
            (RouterField::Depth, 5.0),
            (RouterField::Ridges, 6.0),
            (RouterField::FinalDensity, -0.25),
        ] {
            assert_eq!(
                bedrock.sample(field, &mut context, [10, 70, -3]).unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
        assert_eq!(
            bedrock.preliminary_surface_level(&mut context, 10, -3).unwrap(),
            64
        );
    }

    #[test]
    fn preliminary_surface_none_maps_back_to_i32_max() {
        let json = r#"{"temperature":0,"vegetation":0,"continents":0,
            "erosion":0,"depth":0,"ridges":0,"chunk_surface_level":-64,
            "final_density":0}"#;
        let (bedrock, _compiler) =
            BedrockRouter::compile_json(json, registry_with(&[]), 0, false).unwrap();
        let mut context = SamplerContext::cached();
        assert_eq!(
            bedrock.preliminary_surface_level(&mut context, 5, 5).unwrap(),
            i32::MAX
        );
    }

    #[test]
    fn compile_named_roots_rejects_unregistered_root() {
        let registry = registry_with(&[("velors:density/final_density", "0.5")]);
        let roots = RouterField::ALL.map(|field| (field, "velors:density/final_density"));
        // final_density exists, but the check runs per root name; use
        // a missing name to prove the error path.
        let mut roots = roots;
        roots[0].1 = "velors:density/temperature";
        let error =
            BedrockRouter::compile_named_roots(roots, registry, 0, false)
                .unwrap_err();
        assert!(matches!(
            error,
            RouterError::UnknownRoot("velors:density/temperature")
        ));
    }

    #[test]
    fn bedrock_overworld_json_compiles_against_local_root_shape() {
        // Stand-in registry with the production root names (constant
        // trees): proves the JSON shape decodes/compiles through
        // Horizon, including the inline find_top_surface root.
        // Temperature/vegetation carry distinct constants so a
        // swapped temp/veg binding cannot pass (pass3: both roots
        // are registered in density.rs as d_climate trees).
        let roots: [(&str, &str); 8] = [
            ("velors:density/temperature", "0.11"),
            ("velors:density/vegetation", "-0.22"),
            ("velors:density/continents", "1"),
            ("velors:density/erosion", "1"),
            ("velors:density/depth", "1"),
            ("velors:density/ridges", "1"),
            ("velors:density/initial_density", "1"),
            ("velors:density/final_density", "1"),
        ];
        let (bedrock, _compiler) = BedrockRouter::compile_bedrock_overworld(
            registry_with(&roots),
            7,
            false,
        )
        .unwrap();
        let mut context = SamplerContext::cached();
        // f32 widening of the constants, hence the tolerance.
        let temperature = bedrock
            .sample(RouterField::Temperature, &mut context, [0, 64, 0])
            .unwrap();
        let vegetation = bedrock
            .sample(RouterField::Vegetation, &mut context, [0, 64, 0])
            .unwrap();
        assert!((temperature - 0.11).abs() < 1e-6, "{temperature}");
        assert!((vegetation - -0.22).abs() < 1e-6, "{vegetation}");
        assert_ne!(
            bedrock.function(RouterField::Temperature),
            bedrock.function(RouterField::Vegetation)
        );
        assert_eq!(bedrock.final_density(&mut context, [0, 64, 0]).unwrap(), 1.0);
        // initial_density = 1 > 0.390625 everywhere, so the surface
        // search returns its first probe: floor(320/8)*8 = 320.
        assert_eq!(
            bedrock.preliminary_surface_level(&mut context, 0, 0).unwrap(),
            320
        );
    }

    #[test]
    fn bedrock_overworld_without_temperature_root_fails() {
        // Every production root except temperature: binding must
        // fail, never substitute a silent zero for the climate root.
        let roots: [(&str, &str); 7] = [
            ("velors:density/vegetation", "0"),
            ("velors:density/continents", "0"),
            ("velors:density/erosion", "0"),
            ("velors:density/depth", "0"),
            ("velors:density/ridges", "0"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        assert!(
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).is_err()
        );
    }

    #[test]
    fn compile_named_roots_rejects_duplicate_field_and_bad_name() {
        // Duplicate field (vegetation bound twice, temperature
        // absent) must error, not panic on the missing field.
        let registry = registry_with(&[("velors:density/final_density", "0.5")]);
        let mut roots =
            RouterField::ALL.map(|field| (field, "velors:density/final_density"));
        roots[0].0 = RouterField::Vegetation;
        let error =
            BedrockRouter::compile_named_roots(roots, registry, 0, false).unwrap_err();
        assert!(matches!(error, RouterError::DuplicateField("vegetation")));

        // A name that would break out of the quoted JSON embedding.
        let registry = registry_with(&[("velors:density/final_density", "0.5")]);
        let mut roots =
            RouterField::ALL.map(|field| (field, "velors:density/final_density"));
        roots[0].1 = "velors:density/temperature\",\"final_density\":0,\"x\":\"";
        let error =
            BedrockRouter::compile_named_roots(roots, registry, 0, false).unwrap_err();
        assert!(matches!(error, RouterError::InvalidRootName(_)));
    }

    #[test]
    fn preliminary_surface_floors_fractional_level() {
        // Generic (non-find_top_surface) root returning a fractional
        // level: floor like Java Mth.floor, not truncation (-1).
        let json = r#"{"temperature":0,"vegetation":0,"continents":0,
            "erosion":0,"depth":0,"ridges":0,"chunk_surface_level":-1.5,
            "final_density":0}"#;
        let (bedrock, _compiler) =
            BedrockRouter::compile_json(json, registry_with(&[]), 0, false).unwrap();
        let mut context = SamplerContext::cached();
        assert_eq!(
            bedrock.preliminary_surface_level(&mut context, 5, 5).unwrap(),
            -2
        );
    }

    #[test]
    fn temperature_vegetation_block_column_contract() {
        // Position-sensitive roots: temperature varies with x,
        // vegetation with z. Pins (a) block column, no quart
        // shift, (b) y = 0 evaluation, (c) pair order
        // [temperature, vegetation] = Climate::sample[0..2],
        // (d) vegetation is not temperature re-sampled.
        let roots: [(&str, &str); 8] = [
            (
                TEMPERATURE_ROOT,
                r#"{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}"#,
            ),
            (
                VEGETATION_ROOT,
                r#"{"type":"gradient","axis":"z","from_coordinate":0,"to_coordinate":16,"from_value":1,"to_value":-1}"#,
            ),
            ("velors:density/continents", "0"),
            ("velors:density/erosion", "0"),
            ("velors:density/depth", "0"),
            ("velors:density/ridges", "0"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        let (bedrock, _compiler) =
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).unwrap();
        let mut context = SamplerContext::cached();
        // Delegation: exactly the generic sampler at [x, 0, z].
        assert_eq!(
            bedrock.temperature(&mut context, 4, 12).unwrap(),
            bedrock
                .sample(RouterField::Temperature, &mut context, [4, 0, 12])
                .unwrap()
        );
        assert_eq!(
            bedrock.vegetation(&mut context, 4, 12).unwrap(),
            bedrock
                .sample(RouterField::Vegetation, &mut context, [4, 0, 12])
                .unwrap()
        );
        // No quart shift: x=4 must not read the x=16 (4<<2) value,
        // and likewise z for vegetation.
        assert_ne!(
            bedrock.temperature(&mut context, 4, 12).unwrap(),
            bedrock.temperature(&mut context, 16, 12).unwrap()
        );
        assert_ne!(
            bedrock.vegetation(&mut context, 4, 4).unwrap(),
            bedrock.vegetation(&mut context, 4, 16).unwrap()
        );
        // Pair order and distinct axes at one column. (4, 12) cannot
        // be used here: the mirrored gradients coincide there
        // (temperature x=4 and vegetation z=12 are both -0.5), so
        // distinctness would fail on correct code. At (4, 4) the
        // exact binary-fraction values pin order, axis, and the
        // absence of a quart shift (shifted reads would be 1 / -1).
        let pair = bedrock.temperature_vegetation(&mut context, 4, 4).unwrap();
        assert_eq!(pair, [-0.5, 0.5]);
        assert_eq!(pair[0], bedrock.temperature(&mut context, 4, 4).unwrap());
        assert_eq!(pair[1], bedrock.vegetation(&mut context, 4, 4).unwrap());
        assert_ne!(pair[0], pair[1]);
        // Root-name consts are what the binding JSON references.
        assert!(BEDROCK_OVERWORLD_ROUTER_JSON
            .contains(&format!("\"temperature\": \"{TEMPERATURE_ROOT}\"")));
        assert!(BEDROCK_OVERWORLD_ROUTER_JSON
            .contains(&format!("\"vegetation\": \"{VEGETATION_ROOT}\"")));
    }

    #[test]
    fn climate_sampler_quantizes_temperature_and_humidity() {
        // Quart contract counterpart: climate_sampler shifts
        // quart << 2 itself and quantizes x10000 (Horizon
        // TargetPoint); vegetation surfaces as humidity.
        // Binary-exact constants so quantization is exact.
        let roots: [(&str, &str); 8] = [
            (TEMPERATURE_ROOT, "0.125"),
            (VEGETATION_ROOT, "-0.25"),
            ("velors:density/continents", "0"),
            ("velors:density/erosion", "0"),
            ("velors:density/depth", "0"),
            ("velors:density/ridges", "0"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        let (bedrock, _compiler) =
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).unwrap();
        let mut context = SamplerContext::cached();
        let target = bedrock
            .climate_sampler()
            .sample(&mut context, [3, 16, -5])
            .unwrap();
        assert_eq!(target.temperature, 1250);
        assert_eq!(target.humidity, -2500);
        // Same roots through the block-column contract stay
        // unquantized f64.
        assert_eq!(
            bedrock.temperature_vegetation(&mut context, 12, -20).unwrap(),
            [0.125, -0.25]
        );
    }

    #[test]
    fn bedrock_overworld_without_vegetation_root_fails() {
        // Symmetric to the temperature case: no silent zero for
        // the humidity root either.
        let roots: [(&str, &str); 7] = [
            (TEMPERATURE_ROOT, "0"),
            ("velors:density/continents", "0"),
            ("velors:density/erosion", "0"),
            ("velors:density/depth", "0"),
            ("velors:density/ridges", "0"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        assert!(
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).is_err()
        );
    }

    #[test]
    fn climate_five_axes_order_and_depth_accessor() {
        // Distinct binary-exact constants per climate field pin
        // the Climate::sample order; depth is a y gradient so the
        // accessor must pass the position through, not [x, 0, z].
        let roots: [(&str, &str); 8] = [
            (TEMPERATURE_ROOT, "0.125"),
            (VEGETATION_ROOT, "-0.25"),
            ("velors:density/continents", "0.5"),
            ("velors:density/erosion", "-0.625"),
            (
                "velors:density/depth",
                r#"{"type":"gradient","axis":"y","from_coordinate":-64,"to_coordinate":320,"from_value":1.5,"to_value":-1.5}"#,
            ),
            ("velors:density/ridges", "0.75"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        let (bedrock, _compiler) =
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).unwrap();
        let mut context = SamplerContext::cached();
        assert_eq!(
            bedrock.climate(&mut context, 12, -20).unwrap(),
            [0.125, -0.25, 0.5, -0.625, 0.75]
        );
        // climate()[0..2] is exactly the pair accessor.
        let pair = bedrock.temperature_vegetation(&mut context, 12, -20).unwrap();
        assert_eq!(&bedrock.climate(&mut context, 12, -20).unwrap()[..2], &pair);
        assert_eq!(bedrock.depth(&mut context, [12, -64, -20]).unwrap(), 1.5);
        assert_eq!(bedrock.depth(&mut context, [12, 320, -20]).unwrap(), -1.5);
        assert_eq!(
            bedrock.depth(&mut context, [12, 128, -20]).unwrap(),
            bedrock
                .sample(RouterField::Depth, &mut context, [12, 128, -20])
                .unwrap()
        );
    }

    #[test]
    fn compile_named_roots_normalizes_default_namespace() {
        // Horizon identifier(): "shared" and ":shared" both mean
        // minecraft:shared, which is how the registry stored it.
        let registry = registry_with(&[("minecraft:shared", "0.5")]);
        let mut roots = RouterField::ALL.map(|field| (field, "shared"));
        roots[1].1 = ":shared";
        let (bedrock, _compiler) =
            BedrockRouter::compile_named_roots(roots, registry, 0, false).unwrap();
        let mut context = SamplerContext::cached();
        for field in RouterField::ALL {
            assert_eq!(bedrock.sample(field, &mut context, [0, 0, 0]).unwrap(), 0.5);
        }
        // A second colon is outside the path charset: invalid,
        // not an unknown root.
        let registry = registry_with(&[("minecraft:shared", "0.5")]);
        let mut roots = RouterField::ALL.map(|field| (field, "shared"));
        roots[0].1 = "minecraft:a:b";
        let error =
            BedrockRouter::compile_named_roots(roots, registry, 0, false).unwrap_err();
        assert!(matches!(error, RouterError::InvalidRootName(_)));
        // Error chaining: decode/compile carry a source, the
        // binding errors do not.
        use std::error::Error as _;
        assert!(error.source().is_none());
    }

    #[test]
    fn compile_climate_json_compiles_only_climate_axes() {
        // Counterpart compile_climate parity: six climate roots in
        // binding order, quantized x10000 at quart positions;
        // surface/final roots are present in the JSON (decode
        // requires all eight) but are not part of the sampler.
        let json = r#"{"temperature":0.125,"vegetation":-0.25,
            "continents":0.5,"erosion":-0.625,"depth":0.75,
            "ridges":-0.875,"chunk_surface_level":64,
            "final_density":-0.25}"#;
        let (sampler, _compiler) =
            BedrockRouter::compile_climate_json(json, registry_with(&[]), 7, false)
                .unwrap();
        let mut context = SamplerContext::cached();
        let target = sampler.sample(&mut context, [3, 16, -5]).unwrap();
        assert_eq!(target.temperature, 1250);
        assert_eq!(target.humidity, -2500);
        assert_eq!(target.continentalness, 5000);
        assert_eq!(target.erosion, -6250);
        assert_eq!(target.depth, 7500);
        assert_eq!(target.weirdness, -8750);
        // Missing a climate field still fails decode, exactly as
        // the eight-field compile does — no silent zero axis.
        let missing = r#"{"temperature":0,"vegetation":0,
            "continents":0,"erosion":0,"ridges":0,
            "chunk_surface_level":0,"final_density":0}"#;
        assert!(
            BedrockRouter::compile_climate_json(missing, registry_with(&[]), 7, false)
                .is_err()
        );
        // Terrain roots are not compiled, but decode is atomic
        // over all eight: a missing final_density fails too, so
        // compile_climate_json cannot bind a six-field JSON.
        let missing_terrain = r#"{"temperature":0,"vegetation":0,
            "continents":0,"erosion":0,"depth":0,"ridges":0,
            "chunk_surface_level":0}"#;
        assert!(
            BedrockRouter::compile_climate_json(
                missing_terrain,
                registry_with(&[]),
                7,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn block_climate_plus_depth_equals_quantized_quart_target() {
        // The BDS-gated switch's offline-equivalence shape: for
        // y-invariant climate roots (production y_scale: 0), the
        // quantized six-axis quart target is exactly the
        // block-column climate() at the quart origin with depth()
        // inserted at index 4, sampled at the quart y << 2.
        // Position-sensitive temperature/vegetation/depth roots
        // pin the << 2 on x, z, and y respectively; every value
        // is binary-exact so quantization truncation is exact.
        let roots: [(&str, &str); 8] = [
            (
                TEMPERATURE_ROOT,
                r#"{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}"#,
            ),
            (
                VEGETATION_ROOT,
                r#"{"type":"gradient","axis":"z","from_coordinate":-32,"to_coordinate":0,"from_value":-1,"to_value":1}"#,
            ),
            ("velors:density/continents", "0.375"),
            ("velors:density/erosion", "-0.625"),
            (
                "velors:density/depth",
                r#"{"type":"gradient","axis":"y","from_coordinate":0,"to_coordinate":128,"from_value":1,"to_value":-1}"#,
            ),
            ("velors:density/ridges", "0.75"),
            ("velors:density/initial_density", "0"),
            ("velors:density/final_density", "0"),
        ];
        let (bedrock, _compiler) =
            BedrockRouter::compile_bedrock_overworld(registry_with(&roots), 7, false).unwrap();
        let mut context = SamplerContext::cached();
        // Quart [3, 16, -5] is block column (12, -20), depth y 64.
        let climate = bedrock.climate(&mut context, 12, -20).unwrap();
        assert_eq!(climate, [0.5, -0.25, 0.375, -0.625, 0.75]);
        let depth = bedrock.depth(&mut context, [12, 64, -20]).unwrap();
        assert_eq!(depth, 0.0);
        let target = bedrock
            .climate_sampler()
            .sample(&mut context, [3, 16, -5])
            .unwrap();
        let quantized = |value: f64| (value * 10_000.0) as i64;
        assert_eq!(target.temperature, quantized(climate[0]));
        assert_eq!(target.humidity, quantized(climate[1]));
        assert_eq!(target.continentalness, quantized(climate[2]));
        assert_eq!(target.erosion, quantized(climate[3]));
        assert_eq!(target.depth, quantized(depth));
        assert_eq!(target.weirdness, quantized(climate[4]));
        // Unshifted reads would differ on all three gradient
        // axes, so the equalities above cannot pass by accident.
        assert_ne!(
            bedrock.temperature(&mut context, 3, -20).unwrap(),
            climate[0]
        );
        assert_ne!(bedrock.depth(&mut context, [12, 16, -20]).unwrap(), depth);
    }

    #[test]
    fn preliminary_surface_fractional_none_and_quart_snap() {
        // A fractional level in (-64, -63) floors to the -64
        // "none" sentinel and must report i32::MAX, never a real
        // -64 surface; exactly -63 is a real surface one above
        // the sentinel, and -62.5 floors to a real -63.
        for (level, expected) in [("-63.5", i32::MAX), ("-63", -63), ("-62.5", -63)] {
            let json = format!(
                r#"{{"temperature":0,"vegetation":0,"continents":0,
                "erosion":0,"depth":0,"ridges":0,
                "chunk_surface_level":{level},"final_density":0}}"#
            );
            let (bedrock, _compiler) =
                BedrockRouter::compile_json(&json, registry_with(&[]), 0, false).unwrap();
            let mut context = SamplerContext::cached();
            assert_eq!(
                bedrock.preliminary_surface_level(&mut context, 5, 5).unwrap(),
                expected,
                "level {level}"
            );
        }
        // Quart snap is toward negative infinity (arithmetic
        // shift), not truncation: the surface root echoes the
        // snapped x, so -1 reads the -4 column and -5 the -8 one.
        let json = r#"{"temperature":0,"vegetation":0,"continents":0,
            "erosion":0,"depth":0,"ridges":0,
            "chunk_surface_level":{"type":"gradient","axis":"x",
            "from_coordinate":-16,"to_coordinate":16,
            "from_value":-16,"to_value":16},
            "final_density":0}"#;
        let (bedrock, _compiler) =
            BedrockRouter::compile_json(json, registry_with(&[]), 0, false).unwrap();
        let mut context = SamplerContext::cached();
        for (x, expected) in [(5, 4), (4, 4), (-1, -4), (-4, -4), (-5, -8)] {
            assert_eq!(
                bedrock.preliminary_surface_level(&mut context, x, 0).unwrap(),
                expected,
                "x {x}"
            );
        }
    }

    #[test]
    fn preliminary_surface_huge_level_does_not_alias_none_sentinel() {
        // Constants decode bounded to +-1e6, but a generic `mul`
        // root can still return a finite level past i32::MAX
        // (65536 * 32768 = 2^31 exactly; 100000^2 = 1e10). The
        // saturating `as i32` cast used to report both as
        // i32::MAX, the reserved "none" sentinel; they must clamp
        // to i32::MAX - 1 instead. The production find_top_surface
        // root (upper bound 320) never reaches this.
        for (left, right) in [(65536, 32768), (100000, 100000)] {
            let json = format!(
                r#"{{"temperature":0,"vegetation":0,"continents":0,
                "erosion":0,"depth":0,"ridges":0,
                "chunk_surface_level":{{"type":"minecraft:mul",
                "left":{left},"right":{right}}},"final_density":0}}"#
            );
            let (bedrock, _compiler) =
                BedrockRouter::compile_json(&json, registry_with(&[]), 0, false).unwrap();
            let mut context = SamplerContext::cached();
            let level = bedrock.preliminary_surface_level(&mut context, 5, 5).unwrap();
            assert_eq!(level, i32::MAX - 1, "{left} * {right}");
            assert_ne!(level, i32::MAX);
        }
    }
}
