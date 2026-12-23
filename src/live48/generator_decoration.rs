//! Lane `generator_decoration` — transitive-live design + adapter.
//!
//! # Status: production caller present (re-grepped 2026-12-16)
//!
//! `src/worldgen.rs:11634` `decoration_plan` builds this plan once per
//! trees/decoration option pair (`BedrockDecorationPlan::build` at
//! `src/worldgen.rs:11715`, table from `decoration_feature_table` +
//! live48 `feature_sort` selected names, all roots executable), and
//! `decorate_chunk` consumes it: `plan.run_with_structures(...)`
//! `src/worldgen.rs:11951`, dispatching by `plan.name(feature)` to the
//! Bedrock feature bodies that stamp the chunk overlay (trees,
//! vegetation, sugar cane, piles, bamboo, iceberg, ...; unknown name
//! logs and skips after `plan.name(feature)` dispatch at `src/worldgen.rs:11965). That is the
//! production caller + output effect for this adapter. The vendored
//! module itself remains private (below), so this is Route A
//! transitive scheduling, not a direct call into vendored
//! `Decoration`, and no vanilla/phone claim is made here.
//!
//! # Keep-one contract (pass4, decided — not left to the coordinator)
//!
//! Exactly **one** scheduling wrapper exists: the sibling
//! `NamedDecorationPlan` is the keeper, because production already
//! calls it. This file no longer wraps the vendored
//! `FeatureDecorationPlan` itself (pass3 did — that was the duplicate):
//! [`BedrockDecorationPlan`] now *contains* a `NamedDecorationPlan`
//! and delegates identity allocation, step ordering, 3×3 biome
//! selection, reseeding and both decorate entry points to it. The
//! only behaviour this file adds is the unsupported-root policy
//! (slot/seed kept, body never invoked) plus stricter table
//! validation (empty biome/feature table, blank or whitespace-bearing
//! names, blank unsupported reasons, conflicting specs, checked
//! identity count, and a hard — not debug-only — identity-alignment
//! check against the keeper) that the keeper does not do. Grep proof
//! to re-run at claim time: `FeatureDecorationPlan` appears in this file only in docs,
//! never as a constructed/called type.
//!
//! The contract for callers is one entry point per chunk decoration:
//! either the keeper directly (current production), or this policy
//! wrapper *instead of* the keeper call (it calls the keeper exactly
//! once underneath). Calling both for the same chunk still
//! double-schedules and double-reseeds — delegation removes the
//! duplicate *implementation*, it cannot stop a caller from invoking
//! two entry points. `RegionBiomeWorld` is likewise demoted to a
//! `#[cfg(test)]` fixture; production uses the sibling's
//! `BiomeFnWorld` over the precomputed 3x3 biome ids
//! (worldgen decorate_chunk). No cargo was run for this lane; the
//! integrator run is the test proof. Do not report this module as
//! vanilla or phone-proven.
//!
//! # Proof the vendored module cannot be called from `src/`
//!
//! Grep snapshot 2026-12-16 (Tehran), re-run at claim time:
//!
//! ```text
//! $ grep -n generator_decoration crates/horizon-world/src/worldgen.rs
//! 46:pub(crate) mod generator_decoration;
//! $ grep -rn BedrockDecorationPlan src/        # 2026-12-16
//! src/worldgen.rs:11089/11634/11715 (decoration_plan build)
//! $ grep -rn "generator_decoration::" crates/horizon-world/src
//! crates/horizon-world/src/level/feature_world.rs:217: …::loot_table_nbt_for(…)
//! crates/horizon-world/src/worldgen/generator.rs:409:  Option<Arc<super::generator_decoration::Decoration>>
//! crates/horizon-world/src/worldgen/generator/data.rs:450: Decoration::new(self, source)
//! crates/horizon-world/src/worldgen/generator/flat.rs:251: Decoration::new_with(…)
//! … (every caller is inside the `horizon-world` crate itself)
//! ```
//!
//! It is doubly sealed: the module is `pub(crate)`
//! (`crates/horizon-world/src/worldgen.rs:46`) *and* its types are
//! `pub(super)` (`Decoration` at `generator_decoration.rs:61`,
//! `FlatDecoration` at `:126`, `Decoration::{new,new_with,decorate,seed,
//! origins,unsupported}` at `:166/:175/:403/:346/:354/:395`); the free
//! helpers (`loot_table_nbt_for`, `end_crystal_nbt`,
//! `end_gateway_exit_nbt`, `cannot_freeze_fast`, `cannot_snow_fast`) are
//! `pub(crate)` (`:1168/:1185/:1211/:1862/:1877`). A
//! `horizon_world::worldgen::generator_decoration::…` path from this
//! crate is a compile error, not a wiring option. This lane did not edit
//! `crates/` to change that (see the proposal below).
//!
//! # What the vendored module actually does (2,081 lines)
//!
//! FEATURES status over a 3×3 chunk neighbourhood: resolve placed
//! features by name from the bundled (Java) feature registries, build a
//! per-biome/per-step plan, then execute roots in vanilla step order with
//! vanilla decoration/feature seeds. Roots that cannot execute keep
//! their slot in the ordering so later features' seeds are unchanged
//! (module doc, `generator_decoration.rs:1-5`). The scheduling core it
//! delegates to is public and already in the tree:
//! `Decoration { plan: FeatureDecorationPlan, … }` (`:62`), built via
//! `FeatureDecorationPlan::new(plan)` (`:307`) from
//! `worldgen::decoration` (`pub mod decoration`, `worldgen.rs:28`).
//!
//! # Route A (chosen): transitive-live via the public feature API
//!
//! Re-express only the Bedrock-side inputs, run Horizon's scheduling:
//!
//! 1. Coordinator builds the biome → steps → feature-name table **once**
//!    from Bedrock 1.21.50 data (the `biome_params.rs` / `features.rs`
//!    tables), in possible-biome encounter order, preserving empty
//!    steps. [`BedrockDecorationPlan::build`] validates the specs,
//!    then hands the plain name table to the keeper
//!    `NamedDecorationPlan::new`, which allocates `FeatureIdentity`s
//!    by first encounter and runs Horizon's
//!    `feature_sort::build_features_per_step` ordering (via the public
//!    `FeatureDecorationPlan`, `crates/horizon-world/src/worldgen/
//!    decoration.rs:55`). Identity allocation has one owner too.
//! 2. Per chunk, production implements the public `DecorationWorld`
//!    boundary via sibling `BiomeFnWorld::from_min_y(MIN_Y, ...)` over
//!    biome ids precomputed from the real 3x3 chunk columns
//!    (`src/worldgen.rs:8503`). The `RegionBiomeWorld` fixture in
//!    the tests is only a reference for that boundary.
//! 3. [`BedrockDecorationPlan::run_with_structures`] forwards to the
//!    keeper's `decorate`, which forwards to the public
//!    `FeatureDecorationPlan::decorate` (`decoration.rs:121`):
//!    Horizon then owns the 3×3 biome union, step order, structure
//!    callback at each step start, `set_decoration_seed` /
//!    `set_feature_seed(seed, index, step)` reseeding, and the shared
//!    `FeaturePlacer`. That is the part of `generator_decoration` whose
//!    behaviour is output-affecting for every feature, and it goes live
//!    transitively without touching `crates/`.
//! 4. The `place` callback dispatches `FeatureIdentity` → name
//!    ([`BedrockDecorationPlan::name`] in production) → the Bedrock
//!    feature body in `decorate_chunk`. Production currently marks
//!    every table root executable and every name has a dispatch arm;
//!    a future unwired root must be marked
//!    [`FeatureSpec::unsupported`] so it keeps its ordering slot and
//!    seed index but executes nothing — exactly the vendored
//!    module's unsupported-root policy — instead of falling into the
//!    unknown-name log/skip arm.
//!
//! What Route A does **not** make live: the name-resolution half of
//! `generator_decoration` (feature catalog, block/state-provider
//! bindings, weather bindings, post-process marking, `top_layers`,
//! `origins` replay, and the `pub(crate)` NBT/freeze/snow helpers).
//! Those stay vendored-only until their own public-API lanes land;
//! `snow_freeze` / `feature_catalog` / `state_provider` are separate
//! triage rows, not silently covered by this file.
//!
//! # Route B (rejected): transitive via the public generator API
//!
//! `generator` is public (`worldgen.rs:44`-ish, `pub mod generator`),
//! and `GeneratorWorker::decorate(&mut [ProtoChunk; 9])`
//! (`generator.rs:3757`) does reach `generator_decoration` internally,
//! via `OverworldGenerator::new/for_dimension` (`generator.rs:3307/
//! 3316`) over `GeneratorData::load(dir, registry)`
//! (`generator/data.rs:185`). Rejected for the reasons already decided
//! in `docs/GENERATOR_FORK_DECISION.md` (Option 2): the prepared Java
//! 26.3 bundle `GeneratorData::load` requires is not on this disk, the
//! output is Java-shaped (`ProtoChunk` of Java `BlockStateId`s + Java
//! NBT) with no per-state Bedrock translator, and wholesale adoption is
//! all-or-nothing. Route B remains an offline-oracle option only; this
//! file intentionally does not import `generator`.
//!
//! # Route C (proposal only, NOT applied): vendored visibility change
//!
//! If EXBY/coordinator ever wants the vendored `Decoration` itself
//! callable, the minimal diff is pub-ing the module and its
//! types. It is a
//! proposal for a `crates/`-owning lane, not done here — and note it is
//! necessary but **not sufficient**: `Decoration::new` still needs
//! `Arc<GeneratorData>` + `ResolvedBiomeSource`, `GeneratorData`'s
//! `feature_resources` is `pub(in crate::worldgen)`
//! (`generator/data.rs:62`) and is `None` without the prepared bundle
//! (then `Decoration::new` returns `Ok(None)`), and `decorate` needs
//! `WorkerState` + `[ProtoChunk; 9]` + structure state. Visibility
//! alone buys a callable constructor that returns `None` on this disk.
//!
//! # Integration state (shared files, already done by integrator)
//!
//! 1. Module declared (`src/live48/mod.rs:68`); keep-one: sibling
//!    `NamedDecorationPlan` is the sole scheduler, this file
//!    delegates and adds only the unsupported-root policy. Never
//!    call both entry points for one chunk.
//! 2. Table built in production from `decoration_feature_table`
//!    (steps 8/9 populated, 11 steps kept), sorted once by live48
//!    `feature_sort`, then handed to `BedrockDecorationPlan::
//!    build_sorted` which consumes identities/steps/indices
//!    verbatim (single sort/reseed owner, no re-sort).
//! 3. `decorate_chunk` calls `run_with_structures` once per
//!    chunk over the real 3x3 biome ids; structures stamp
//!    per step via `structures::apply_decoration_step`
//!    (centre hook.apply deleted, no double stamp), and
//!    superflat runs `build_flat` in
//!    `generate_flat_or_void_with_flat_biome` behind the
//!    flat-decoration/flat-lakes config keys (default off).
//!    Feature steps 0..=7/10 remain empty.
//! 4. Remaining proof owed outside this lane: integrator cargo/test
//!    run, BDS diff, EXBY phone test. No vanilla claim.

use crate::live48::decoration::{FeatureRandom, NamedDecorationPlan, StructureRandom};
use crate::live48::feature_sort::SortedFeaturePlan;
use horizon_core::position::ChunkPos;
use horizon_world::worldgen::decoration::{
    DecorationBiome, DecorationError, DecorationWorld,
};
use horizon_world::worldgen::feature_sort::{FeatureIdentity, FeatureSortError};
use horizon_world::worldgen::placement::FeaturePlacer;
use std::collections::HashMap;

/// One placed-feature root in a biome's step list.
///
/// `unsupported` roots keep their identity, ordering slot and seed index
/// (so wiring a body later does not shift other features' seeds) but
/// execute nothing — the vendored module's policy for roots whose
/// algorithm/bindings are not implemented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureSpec {
    pub name: String,
    /// `Some(reason)` = cannot execute yet; `None` = body is wired and
    /// the caller's `place` callback really runs it.
    pub unsupported: Option<String>,
}

impl FeatureSpec {
    pub fn executable(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            unsupported: None,
        }
    }

    #[cfg(all(test, feature = "g3-tests"))]
    pub fn unsupported(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            unsupported: Some(reason.into()),
        }
    }
}

/// `GenerationStep.Decoration` ordinals the vendored flat adjustment
/// treats on their own (`generator_decoration.rs:138-140`).
pub const LAKES_STEP: usize = 1;
pub const UNDERGROUND_STRUCTURES_STEP: usize = 3;
pub const SURFACE_STRUCTURES_STEP: usize = 4;
/// `FlatLevelGeneratorSettings.createLakesList`
/// (vendored `FLAT_LAKES`, `generator_decoration.rs:142-145`).
pub const FLAT_LAKES: [&str; 2] = [
    "minecraft:lake_lava_underground",
    "minecraft:lake_lava_surface",
];

/// Harmonized vendored `FlatDecoration`
/// (`generator_decoration.rs:126-165`): what a superflat world keeps
/// of its biome's generation settings. Pure step-list adjustment;
/// Production caller: worldgen `decorate_flat_chunk`
/// via [`BedrockDecorationPlan::build_flat`].
/// [`BedrockDecorationPlan::build_flat`] is the one-call form:
/// adjustment + explicit lake policy + the structure-only plan a
/// featureless flat world still needs (plain `build` refuses the
/// empty table, vendored `Decoration` does not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockFlatDecoration {
    /// `(!void_gen || biome is the_void) && decoration`.
    pub features: bool,
    /// `addLakes`: the lakes step is `createLakesList`.
    pub lakes: bool,
}

impl BedrockFlatDecoration {
    /// None of the biome's entries: structure pieces alone.
    pub const NONE: Self = Self { features: false, lakes: false };

    pub fn new(features: bool, lakes: bool, void_gen: bool, the_void: bool) -> Self {
        Self { features: (!void_gen || the_void) && features, lakes }
    }

    /// Which of the biome's own entries step `step` keeps
    /// (vendored `keeps_biome_step`).
    pub fn keeps_biome_step(self, step: usize) -> bool {
        self.features
            && step != UNDERGROUND_STRUCTURES_STEP
            && step != SURFACE_STRUCTURES_STEP
            && !(self.lakes && step == LAKES_STEP)
    }

    /// Vendored `new_with` flat branch over one biome's step list:
    /// lakes are prepended at the lakes step (builder takes lakes
    /// first), steps the biome does not keep become empty (step
    /// index preserved for reseeding/structures), and a biome with
    /// at most `LAKES_STEP` steps still grows to hold the lakes
    /// list. Lake roots are executable specs; a caller without lake
    /// bodies must re-mark them unsupported, not drop them (dropping
    /// would shift later seed indices).
    pub fn adjust_steps(self, steps: Vec<Vec<FeatureSpec>>) -> Vec<Vec<FeatureSpec>> {
        let mut out: Vec<Vec<FeatureSpec>> = Vec::with_capacity(steps.len());
        for (index, step) in steps.into_iter().enumerate() {
            let mut list = Vec::new();
            if self.lakes && index == LAKES_STEP {
                list.extend(FLAT_LAKES.iter().map(|n| FeatureSpec::executable(*n)));
            }
            if self.keeps_biome_step(index) {
                list.extend(step);
            }
            out.push(list);
        }
        if self.lakes && out.len() <= LAKES_STEP {
            out.resize_with(LAKES_STEP, Vec::new);
            out.push(FLAT_LAKES.iter().map(|n| FeatureSpec::executable(*n)).collect());
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanBuildError {
    /// No biomes at all: a caller bug, not an empty-but-valid plan.
    EmptyBiomeTable,
    /// Biomes present but zero features across every step: the same
    /// failed-table-load shape as `EmptyBiomeTable`, one level down.
    /// A caller that really wants a noop uses the keeper directly.
    EmptyFeatureTable,
    EmptyFeatureName,
    /// Name is not a vendored identifier (`tags::identifier`):
    /// namespace/path outside `[a-z0-9_.-]` (path also `/`), empty
    /// path, a second `:`, whitespace/control padding. Such a name
    /// would allocate a distinct identity from its canonical twin,
    /// bypass the conflicting-spec check, and never match a feature
    /// body registered under the canonical name. Bare names are not
    /// an error: they canonicalize to `minecraft:<name>` exactly as
    /// vendored (empty namespace too), so `x` and `minecraft:x` are
    /// one identity and can conflict. Empty path is refused here
    /// although vendored accepts `minecraft:` — no body can register
    /// under it.
    InvalidFeatureName { name: String },
    /// Unsupported root with a blank reason: `unsupported()` would
    /// report a root that executes nothing with no explanation.
    EmptyUnsupportedReason { name: String },
    /// The keeper's identity allocation does not match the
    /// first-encounter order this layer validated, so the
    /// unsupported-reason table cannot be indexed by keeper identity.
    /// Refused loudly instead of silently skipping/executing the
    /// wrong roots in release builds.
    IdentityMismatch,
    /// Same feature name declared executable in one biome and
    /// unsupported (or with a different reason) in another. The
    /// vendored code silently keeps the first encounter; we refuse, so
    /// a body cannot be half-wired by accident.
    ConflictingSpec { name: String },
    /// Horizon's own ordering rejected the table (cycle, duplicate
    /// biome, work limit).
    Sort(FeatureSortError),
}

impl std::fmt::Display for PlanBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyBiomeTable => f.write_str("decoration plan: no biomes"),
            Self::EmptyFeatureTable => f.write_str("decoration plan: no features"),
            Self::EmptyFeatureName => f.write_str("decoration plan: empty feature name"),
            Self::InvalidFeatureName { name } => {
                write!(f, "decoration plan: invalid feature identifier {name:?}")
            }
            Self::EmptyUnsupportedReason { name } => {
                write!(f, "decoration plan: blank unsupported reason for {name}")
            }
            Self::IdentityMismatch => {
                f.write_str("decoration plan: keeper identity order mismatch")
            }
            Self::ConflictingSpec { name } => {
                write!(f, "decoration plan: conflicting specs for {name}")
            }
            Self::Sort(e) => write!(f, "decoration plan: {e}"),
        }
    }
}
impl std::error::Error for PlanBuildError {}

/// Unsupported-root policy over the keeper [`NamedDecorationPlan`]
/// (keep-one contract, module docs). Scheduling, identity allocation,
/// name table, step order and reseeding are the keeper's — this type
/// stores only the per-identity unsupported reasons, aligned with the
/// keeper's first-encounter identities (hard-checked at build time in
/// every profile, and pinned by the equivalence tests below).
///
/// The keeper itself is deliberately **not** exposed: handing out
/// `&NamedDecorationPlan` would hand out its `decorate`/
/// `decorate_features` entry points, letting a caller schedule the
/// same chunk a second time underneath this wrapper and silently
/// bypass the unsupported-root policy. Inspection goes through the
/// read-only passthroughs below (`step_count`, `ordered_names`,
/// `name`, `feature_id`) instead. Pinned so a
/// future accessor cannot reopen it silently:
///
/// ```compile_fail
/// use pocketrust::live48::generator_decoration::BedrockDecorationPlan;
/// fn bypass(plan: &BedrockDecorationPlan) {
///     let _ = plan.keeper();
/// }
/// ```
pub struct BedrockDecorationPlan {
    plan: NamedDecorationPlan,
    unsupported: Vec<Option<String>>,
}

/// The unsupported-reason table is indexed by keeper identity, so
/// keeper identity `i` must name exactly the `i`-th first-encounter
/// name this layer validated — same count, same order.
fn validate_identity_alignment(
    plan: &NamedDecorationPlan,
    names: &[String],
) -> Result<(), PlanBuildError> {
    if names.len() > u32::MAX as usize || plan.feature_count() != names.len()
        || names.iter().enumerate().any(|(index, name)| {
            plan.name(FeatureIdentity(index as u32)) != Some(name.as_str())
        })
    {
        return Err(PlanBuildError::IdentityMismatch);
    }
    Ok(())
}

/// `horizon_core::identifier::Identifier` canonicalization (the one
/// charset owner), applied to every spec name before identity
/// allocation: bare or `:path` names gain the `minecraft` namespace.
/// `None` = invalid identifier (see
/// [`PlanBuildError::InvalidFeatureName`]); the only local constraint
/// kept is a nonempty path.
fn canonical_feature_name(name: &str) -> Option<String> {
    let id = horizon_core::identifier::Identifier::try_parse(name)?;
    (!id.path().is_empty()).then(|| id.to_string())
}

impl BedrockDecorationPlan {
    /// Build from `(biome, steps)` pairs in possible-biome encounter
    /// order. Each inner `Vec` is one generation step's placed features
    /// in holder-set encounter order; empty steps must be kept (step
    /// index is mixed into `set_feature_seed`).
    ///
    /// Validation this layer adds over the keeper: non-empty biome
    /// and feature tables, vendored-identifier names (canonicalized
    /// by [`canonical_feature_name`], so lookup by `seed` /
    /// `identity_of` / dispatch `name` is by canonical name),
    /// non-blank
    /// unsupported reasons (stored trimmed, so padding alone is not a
    /// conflict), no conflicting supported/unsupported spec for one
    /// name, a checked distinct-name count (the keeper's
    /// `names.len() as u32` would wrap past `u32::MAX` names and alias
    /// a new feature onto identity 0). Everything else — first-
    /// encounter identities, within-step dedupe (first occurrence
    /// wins; repeats across steps kept), ordering — is delegated by
    /// handing the plain name table to `NamedDecorationPlan::new`
    /// unchanged, duplicates included, so there is exactly one
    /// implementation of each rule.
    pub fn build(
        biomes: Vec<(DecorationBiome, Vec<Vec<FeatureSpec>>)>,
    ) -> Result<Self, PlanBuildError> {
        if biomes.is_empty() {
            return Err(PlanBuildError::EmptyBiomeTable);
        }
        // Mirror the keeper's caps (live48::decoration MAX_BIOMES /
        // MAX_STEPS_PER_BIOME / MAX_PLAN_WORK) BEFORE this layer
        // clones every name into its own table: without this, an
        // oversized table allocates unboundedly here and only hits
        // the keeper's WorkLimit afterwards. Counting every spec
        // (repeats included) is stricter than the keeper's deduped
        // accounting; production tables are orders of magnitude
        // below the cap.
        const MAX_BIOMES: usize = 8192;
        const MAX_STEPS_PER_BIOME: usize = 8192;
        const MAX_PLAN_WORK: usize = 1 << 20;
        if biomes.len() > MAX_BIOMES
            || biomes.iter().any(|(_, steps)| steps.len() > MAX_STEPS_PER_BIOME)
        {
            return Err(PlanBuildError::Sort(FeatureSortError::WorkLimit));
        }
        let mut work: usize = 0;
        let mut ids: HashMap<String, FeatureIdentity> = HashMap::new();
        let mut names: Vec<String> = Vec::new();
        let mut unsupported: Vec<Option<String>> = Vec::new();
        let mut table: Vec<(u32, Vec<Vec<String>>)> =
            Vec::with_capacity(biomes.len());
        for (biome, steps) in biomes {
            let mut name_steps = Vec::with_capacity(steps.len());
            for step in steps {
                work = work
                    .checked_add(1 + step.len())
                    .filter(|&w| w <= MAX_PLAN_WORK)
                    .ok_or(PlanBuildError::Sort(FeatureSortError::WorkLimit))?;
                let mut name_step = Vec::with_capacity(step.len());
                for spec in step {
                    if spec.name.trim().is_empty() {
                        return Err(PlanBuildError::EmptyFeatureName);
                    }
                    let name = canonical_feature_name(&spec.name).ok_or_else(|| {
                        PlanBuildError::InvalidFeatureName {
                            name: spec.name.clone(),
                        }
                    })?;
                    let reason = match &spec.unsupported {
                        None => None,
                        Some(reason) if reason.trim().is_empty() => {
                            return Err(PlanBuildError::EmptyUnsupportedReason {
                                name: name.clone(),
                            });
                        }
                        Some(reason) => Some(reason.trim().to_owned()),
                    };
                    match ids.get(&name) {
                        Some(&id) => {
                            if unsupported[id.0 as usize] != reason {
                                return Err(PlanBuildError::ConflictingSpec { name });
                            }
                        }
                        None => {
                            let raw = u32::try_from(names.len()).map_err(|_| {
                                PlanBuildError::Sort(FeatureSortError::WorkLimit)
                            })?;
                            ids.insert(name.clone(), FeatureIdentity(raw));
                            names.push(name.clone());
                            unsupported.push(reason);
                        }
                    }
                    name_step.push(name);
                }
                name_steps.push(name_step);
            }
            table.push((biome.0, name_steps));
        }
        if names.is_empty() {
            return Err(PlanBuildError::EmptyFeatureTable);
        }
        let plan = NamedDecorationPlan::new(table).map_err(PlanBuildError::Sort)?;
        // The unsupported vec is indexed by keeper identity; that is
        // sound only while keeper allocation is first-encounter in
        // table order, exactly the order validated above. Hard check
        // in every profile: a debug-only assert would let a keeper
        // allocation change silently skip supported roots and execute
        // unsupported ones in release.
        validate_identity_alignment(&plan, &names)?;
        Ok(Self { plan, unsupported })
    }

    /// Build from the feature_sort plan that already sorted
    /// the table (production path): identities, sorted steps
    /// and per-biome indices are consumed verbatim, so
    /// feature_sort is the single sort/reseed-index owner and
    /// nothing downstream reassigns identities or re-sorts.
    /// Every root is executable (the production table's
    /// policy); `biome_ids` pairs with the sorted plan's
    /// biome rows in input order. Name validation matches
    /// [`Self::build`]: canonical identifiers only, non-empty
    /// biome/feature tables.
    pub fn build_sorted(
        sorted: SortedFeaturePlan,
        biome_ids: &[DecorationBiome],
    ) -> Result<Self, PlanBuildError> {
        if biome_ids.is_empty() || biome_ids.len() != sorted.biome_count() {
            return Err(PlanBuildError::EmptyBiomeTable);
        }
        let (names, steps, rows) = sorted.into_decoration_parts();
        if names.is_empty() {
            return Err(PlanBuildError::EmptyFeatureTable);
        }
        for name in &names {
            if name.trim().is_empty() {
                return Err(PlanBuildError::EmptyFeatureName);
            }
            match canonical_feature_name(name) {
                Some(canonical) if canonical == *name => {}
                _ => {
                    return Err(PlanBuildError::InvalidFeatureName {
                        name: name.clone(),
                    })
                }
            }
        }
        let unsupported = vec![None; names.len()];
        let rows: Vec<(u32, Vec<Vec<usize>>)> = biome_ids
            .iter()
            .map(|biome| biome.0)
            .zip(rows)
            .collect();
        let plan = NamedDecorationPlan::from_sorted_parts(names, steps, rows)
            .map_err(PlanBuildError::Sort)?;
        Ok(Self { plan, unsupported })
    }

    /// Superflat form of [`Self::build`] for the fixed flat biome:
    /// [`BedrockFlatDecoration::adjust_steps`] over the biome's full
    /// step list (pass all 11 steps; step indices are seed inputs),
    /// then build. Lake roots keep the vendored encounter position
    /// (step 1, before later steps' features, so their identities
    /// and seed indices match vendored) and their policy is explicit:
    /// `lake_unsupported_reason = Some(reason)` marks both lakes
    /// unsupported with that reason (slot/seed kept, body never
    /// invoked — the state until lake bodies exist), `None` leaves
    /// them executable for a caller whose dispatch really runs them.
    /// A lake name already unsupported in a kept step with a
    /// different reason still surfaces as `ConflictingSpec`.
    ///
    /// Featureless flat (`!flat.features && !flat.lakes`, e.g.
    /// [`BedrockFlatDecoration::NONE`] or void-gen without
    /// `the_void`) is the one empty table this constructor accepts:
    /// vendored still builds a plan whose steps run structures, so
    /// the result is a structure-only plan preserving the step
    /// count, for [`Self::run_with_structures`]. Features kept but
    /// an empty table remains [`PlanBuildError::EmptyFeatureTable`]
    /// (failed-load shape), exactly as in [`Self::build`].
    pub fn build_flat(
        biome: DecorationBiome,
        steps: Vec<Vec<FeatureSpec>>,
        flat: BedrockFlatDecoration,
        lake_unsupported_reason: Option<&str>,
    ) -> Result<Self, PlanBuildError> {
        const MAX_STEPS_PER_BIOME: usize = 8192;
        if steps.len() > MAX_STEPS_PER_BIOME {
            return Err(PlanBuildError::Sort(FeatureSortError::WorkLimit));
        }
        let step_count = if flat.lakes {
            steps.len().max(LAKES_STEP + 1)
        } else {
            steps.len()
        };
        let mut adjusted = flat.adjust_steps(steps);
        if flat.lakes {
            if let Some(reason) = lake_unsupported_reason {
                if reason.trim().is_empty() {
                    return Err(PlanBuildError::EmptyUnsupportedReason {
                        name: FLAT_LAKES[0].to_owned(),
                    });
                }
                for spec in adjusted.iter_mut().flatten() {
                    if FLAT_LAKES.contains(&spec.name.as_str())
                        && spec.unsupported.is_none()
                    {
                        spec.unsupported = Some(reason.to_owned());
                    }
                }
            }
        }
        if adjusted.iter().all(|step| step.is_empty()) {
            if flat.features || flat.lakes {
                return Err(PlanBuildError::EmptyFeatureTable);
            }
            let plan = NamedDecorationPlan::new(vec![(
                biome.0,
                vec![Vec::new(); step_count],
            )])
            .map_err(PlanBuildError::Sort)?;
            return Ok(Self {
                plan,
                unsupported: Vec::new(),
            });
        }
        Self::build(vec![(biome, adjusted)])
    }

    /// Number of decoration steps, from the keeper. Read-only
    /// inspection passthrough; the keeper itself stays private so
    /// its decorate entry points cannot be called underneath this
    /// wrapper (see the type docs).
    pub fn step_count(&self) -> usize {
        self.plan.step_count()
    }

    /// Feature names of one step in the keeper's scheduled order;
    /// empty past the end.
    pub fn ordered_names(&self, step: usize) -> Vec<&str> {
        self.plan.ordered_names(step)
    }

    #[cfg(all(test, feature = "g3-tests"))]
    pub fn name_of(&self, feature: FeatureIdentity) -> Option<&str> {
        self.plan.name(feature)
    }

    /// Keeper `name` passthrough (read-only; keeper stays private).
    pub fn name(&self, feature: FeatureIdentity) -> Option<&str> {
        self.plan.name(feature)
    }

    /// Keeper `feature_id` passthrough (read-only).
    pub fn feature_id(&self, name: &str) -> Option<FeatureIdentity> {
        self.plan.feature_id(name)
    }

    /// Keeper `seed_index_in_step` passthrough (read-only): the
    /// exact reseed pair for a feature run in `step`.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_in_step(
        &self,
        feature: FeatureIdentity,
        step: usize,
    ) -> Option<(usize, usize)> {
        self.plan.seed_index_in_step(feature, step)
    }

    #[cfg(all(test, feature = "g3-tests"))]
    pub fn identity_of(&self, name: &str) -> Option<FeatureIdentity> {
        self.plan.feature_id(name)
    }

    fn is_supported(&self, feature: FeatureIdentity) -> bool {
        matches!(self.unsupported.get(feature.0 as usize), Some(None))
    }

    /// Roots that keep their slot but execute nothing, with reasons —
    /// the honest counterpart of the vendored `Decoration::unsupported`.
    pub fn unsupported(&self) -> Vec<(&str, &str)> {
        self.unsupported
            .iter()
            .enumerate()
            .filter_map(|(index, reason)| {
                let reason = reason.as_deref()?;
                let name = self.plan.name(FeatureIdentity(index as u32))?;
                Some((name, reason))
            })
            .collect()
    }

    #[cfg(all(test, feature = "g3-tests"))]
    pub fn feature_count(&self) -> usize {
        self.plan.feature_count()
    }

    /// Keeper `seed_index` passthrough (read-only): `(step-local
    /// index, step)` for this feature's FIRST step.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index(&self, feature: FeatureIdentity) -> Option<(usize, usize)> {
        self.plan.seed_index(feature)
    }

    /// Vendored `Decoration::seed(name)` shape
    /// (`crates/horizon-world/src/worldgen/generator_decoration.rs:346`):
    /// `(identity, index, step)` vanilla mixes into
    /// `set_feature_seed`, first step only; `None` for an unknown
    /// name. Later steps of a multi-step feature reseed with that
    /// step's own index — see [`Self::seed_index_in_step`].
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed(&self, name: &str) -> Option<(u32, i32, i32)> {
        let identity = self.plan.feature_id(name)?;
        let (index, step) = self.plan.seed_index(identity)?;
        Some((
            identity.0,
            i32::try_from(index).ok()?,
            i32::try_from(step).ok()?,
        ))
    }

    /// Feature branch only (structures disabled), via the keeper's
    /// `decorate_features`. Unsupported roots are skipped without
    /// invoking `place`; every other root is invoked in Horizon
    /// step/index order with the reseeded random. This is the *only*
    /// delta from calling the keeper directly (equivalence-tested).
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn run_features<W, F>(
        &self,
        world: &mut W,
        chunk: ChunkPos,
        world_seed: i64,
        mut place: F,
    ) -> Result<(), DecorationError<W::Error>>
    where
        W: DecorationWorld,
        F: FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut FeatureRandom<'_>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    {
        self.plan.decorate_features(
            world,
            (chunk.x, chunk.z),
            world_seed,
            |world, placer, random, feature, origin| {
                if self.is_supported(feature) {
                    place(world, placer, random, feature, origin)
                } else {
                    Ok(false)
                }
            },
        )
    }

    /// Full decoration: `structures` runs at the start of
    /// every vanilla step (empty steps included, via the
    /// keeper's `decorate_vanilla` -- pass9 patch (1): no
    /// caller-supplied step count to truncate), before
    /// that step's features (vanilla
    /// `applyBiomeDecoration`). This is the production
    /// entry point (worldgen `decorate_chunk`); it
    /// replaces the feature-only call for that chunk, it
    /// is not an additional pass. `run_features` is for
    /// tests and structure-free dimensions.
    pub fn run_with_structures<W, S, F>(
        &self,
        world: &mut W,
        chunk: ChunkPos,
        world_seed: i64,
        structures: S,
        mut place: F,
    ) -> Result<(), DecorationError<W::Error>>
    where
        W: DecorationWorld,
        S: FnMut(
            &mut W,
            &mut StructureRandom<'_>,
            i64,
            usize,
        ) -> Result<(), W::Error>,
        F: FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut FeatureRandom<'_>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    {
        self.plan.decorate_vanilla(
            world,
            (chunk.x, chunk.z),
            world_seed,
            structures,
            |world, placer, random, feature, origin| {
                if self.is_supported(feature) {
                    place(world, placer, random, feature, origin)
                } else {
                    Ok(false)
                }
            },
        )
    }
}

/// Test-fixture `DecorationWorld` over an explicit 3×3 biome map.
///
/// `#[cfg(test)]` under the keep-one contract: the production world
/// adapter is the sibling's `BiomeFnWorld` / worldgen's own, and this
/// must not become a second one. Production must answer
/// `chunk_biomes` from the resident chunks' real section biome
/// palettes (duplicates allowed, values outside the possible-biome
/// set allowed), and `min_section_y` from the dimension's build range.
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Debug, Default)]
pub struct RegionBiomeWorld {
    pub min_section_y: i32,
    /// Biome ids present per chunk; absent chunk = no biomes reported.
    pub chunks: HashMap<(i32, i32), Vec<DecorationBiome>>,
    /// Last `set_currently_generating` value, for assertions/reporting.
    pub currently_generating: Option<FeatureIdentity>,
    /// Every `set_currently_generating` call, in order.
    pub generating_history: Vec<Option<FeatureIdentity>>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl RegionBiomeWorld {
    pub fn new(min_section_y: i32) -> Self {
        Self {
            min_section_y,
            ..Self::default()
        }
    }

    pub fn with_chunk(mut self, x: i32, z: i32, biomes: Vec<DecorationBiome>) -> Self {
        self.chunks.insert((x, z), biomes);
        self
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl DecorationWorld for RegionBiomeWorld {
    type Error = String;

    fn min_section_y(&mut self) -> Result<i32, Self::Error> {
        Ok(self.min_section_y)
    }

    fn chunk_biomes(&mut self, chunk: ChunkPos) -> Result<Vec<DecorationBiome>, Self::Error> {
        Ok(self
            .chunks
            .get(&(chunk.x, chunk.z))
            .cloned()
            .unwrap_or_default())
    }

    fn set_currently_generating(
        &mut self,
        feature: Option<FeatureIdentity>,
    ) -> Result<(), Self::Error> {
        self.currently_generating = feature;
        self.generating_history.push(feature);
        Ok(())
    }
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    //! Never executed by this lane (lane rule: no cargo), although
    //! the file is mounted now. First coordinator run must execute
    //! these before any claim.
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn biome(id: u32) -> DecorationBiome {
        DecorationBiome(id)
    }

    fn two_biome_plan() -> BedrockDecorationPlan {
        BedrockDecorationPlan::build(vec![
            (
                biome(1),
                vec![
                    vec![FeatureSpec::executable("minecraft:ore_coal")],
                    vec![],
                    vec![
                        FeatureSpec::unsupported(
                            "minecraft:trees_plains",
                            "tree lane not wired",
                        ),
                        FeatureSpec::executable("minecraft:flower_plain"),
                    ],
                ],
            ),
            (
                biome(2),
                vec![vec![
                    FeatureSpec::executable("minecraft:ore_coal"),
                    FeatureSpec::executable("minecraft:ore_iron"),
                ]],
            ),
        ])
        .expect("plan builds")
    }

    #[test]
    fn identities_allocate_by_first_encounter_and_dedupe_by_name() {
        let plan = two_biome_plan();
        assert_eq!(plan.feature_count(), 4);
        assert_eq!(plan.identity_of("minecraft:ore_coal"), Some(FeatureIdentity(0)));
        assert_eq!(
            plan.identity_of("minecraft:trees_plains"),
            Some(FeatureIdentity(1))
        );
        assert_eq!(
            plan.identity_of("minecraft:flower_plain"),
            Some(FeatureIdentity(2))
        );
        assert_eq!(plan.identity_of("minecraft:ore_iron"), Some(FeatureIdentity(3)));
        assert_eq!(plan.name_of(FeatureIdentity(3)), Some("minecraft:ore_iron"));
        assert_eq!(plan.name_of(FeatureIdentity(99)), None);
        assert_eq!(
            plan.unsupported(),
            vec![("minecraft:trees_plains", "tree lane not wired")]
        );
    }

    #[test]
    fn unsupported_root_keeps_slot_but_never_executes() {
        let plan = two_biome_plan();
        let mut world = RegionBiomeWorld::new(-4).with_chunk(0, 0, vec![biome(1)]);
        let placed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&placed);
        plan.run_features(&mut world, ChunkPos::new(0, 0), 42, move |_, _, _, feature, origin| {
            sink.borrow_mut().push((feature, origin));
            Ok(true)
        })
        .expect("decoration runs");
        // Step 0 ore, then step 2 flower; the unsupported tree root in
        // step 2 is skipped, not shifted into another step.
        assert_eq!(
            *placed.borrow(),
            vec![
                (FeatureIdentity(0), [0, -64, 0]),
                (FeatureIdentity(2), [0, -64, 0]),
            ]
        );
        assert_eq!(world.currently_generating, None);
        // The plan sets the generating marker before our callback
        // skips the unsupported root, so history includes identity 1
        // even though it never executed; final marker is cleared.
        assert_eq!(
            world.generating_history,
            vec![
                Some(FeatureIdentity(0)),
                Some(FeatureIdentity(1)),
                Some(FeatureIdentity(2)),
                None,
            ]
        );
    }

    #[test]
    fn neighbour_chunk_biome_selects_features_over_3x3() {
        let plan = two_biome_plan();
        // Center chunk reports no biome; a corner neighbour reports
        // biome 2, whose step-0 features must still be selected.
        let mut world = RegionBiomeWorld::new(0).with_chunk(1, 1, vec![biome(2)]);
        let placed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&placed);
        plan.run_features(&mut world, ChunkPos::new(0, 0), 7, move |_, _, _, feature, _| {
            sink.borrow_mut().push(feature);
            Ok(true)
        })
        .expect("decoration runs");
        assert_eq!(
            *placed.borrow(),
            vec![FeatureIdentity(0), FeatureIdentity(3)]
        );
    }

    #[test]
    fn structures_callback_runs_at_each_step_start() {
        let plan = two_biome_plan();
        let mut world = RegionBiomeWorld::new(0).with_chunk(2, -3, vec![biome(1)]);
        let log = Rc::new(RefCell::new(Vec::new()));
        let structures_log = Rc::clone(&log);
        let place_log = Rc::clone(&log);
        plan.run_with_structures(
            &mut world,
            ChunkPos::new(2, -3),
            99,
            move |_, _, _seed, step| {
                structures_log.borrow_mut().push(format!("structures@{step}"));
                Ok(())
            },
            move |_, _, _, feature, origin| {
                assert_eq!(origin, [32, 0, -48]);
                place_log.borrow_mut().push(format!("feature{}", feature.0));
                Ok(true)
            },
        )
        .expect("decoration runs");
        // decorate_vanilla: structures at every vanilla
        // step, features interleaved at their steps.
        assert_eq!(
            *log.borrow(),
            vec![
                "structures@0",
                "feature0",
                "structures@1",
                "structures@2",
                "feature2",
                "structures@3",
                "structures@4",
                "structures@5",
                "structures@6",
                "structures@7",
                "structures@8",
                "structures@9",
                "structures@10",
            ]
        );
    }

    #[test]
    fn build_rejects_empty_conflicting_and_duplicate_inputs() {
        assert_eq!(
            BedrockDecorationPlan::build(vec![]).err(),
            Some(PlanBuildError::EmptyBiomeTable)
        );
        assert_eq!(
            BedrockDecorationPlan::build(vec![(
                biome(1),
                vec![vec![FeatureSpec::executable("")]],
            )])
            .err(),
            Some(PlanBuildError::EmptyFeatureName)
        );
        assert_eq!(
            BedrockDecorationPlan::build(vec![
                (biome(1), vec![vec![FeatureSpec::executable("minecraft:x")]]),
                (
                    biome(2),
                    vec![vec![FeatureSpec::unsupported("minecraft:x", "no body")]],
                ),
            ])
            .err(),
            Some(PlanBuildError::ConflictingSpec {
                name: "minecraft:x".to_owned(),
            })
        );
        assert_eq!(
            BedrockDecorationPlan::build(vec![
                (biome(1), vec![vec![FeatureSpec::executable("minecraft:x")]]),
                (biome(1), vec![vec![FeatureSpec::executable("minecraft:y")]]),
            ])
            .err(),
            Some(PlanBuildError::Sort(FeatureSortError::DuplicateBiome))
        );
    }

    #[test]
    fn duplicate_feature_in_one_step_dedupes_not_spurious_cycle() {
        // x, y, x in one step: build forwards the repeat unchanged
        // (keep-one: one dedupe implementation), and the keeper's
        // within-step dedupe keeps first occurrence, order x then y,
        // each placed once — without it feature_sort would read the
        // repeat as x→y→x and report Cycle.
        let plan = BedrockDecorationPlan::build(vec![(
            biome(1),
            vec![vec![
                FeatureSpec::executable("minecraft:x"),
                FeatureSpec::executable("minecraft:y"),
                FeatureSpec::executable("minecraft:x"),
                FeatureSpec::executable("minecraft:y"),
            ]],
        )])
        .expect("duplicates dedupe, not Cycle");
        assert_eq!(plan.feature_count(), 2);
        let mut world = RegionBiomeWorld::new(0).with_chunk(0, 0, vec![biome(1)]);
        let placed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&placed);
        plan.run_features(&mut world, ChunkPos::new(0, 0), 3, move |_, _, _, feature, _| {
            sink.borrow_mut().push(feature);
            Ok(true)
        })
        .expect("decoration runs");
        assert_eq!(*placed.borrow(), vec![FeatureIdentity(0), FeatureIdentity(1)]);
        // Same feature in different steps is legal and kept in both.
        let plan = BedrockDecorationPlan::build(vec![(
            biome(1),
            vec![
                vec![FeatureSpec::executable("minecraft:x")],
                vec![FeatureSpec::executable("minecraft:x")],
            ],
        )])
        .expect("same feature across steps builds");
        assert_eq!(plan.feature_count(), 1);
    }

    #[test]
    fn whitespace_only_name_is_empty_name() {
        assert_eq!(
            BedrockDecorationPlan::build(vec![(
                biome(1),
                vec![vec![FeatureSpec::executable("  ")]],
            )])
            .err(),
            Some(PlanBuildError::EmptyFeatureName)
        );
    }

    #[test]
    fn extreme_chunk_coordinate_is_work_limit_not_a_hang() {
        let plan = two_biome_plan();
        let mut world = RegionBiomeWorld::new(0);
        let result = plan.run_features(
            &mut world,
            ChunkPos::new(i32::MAX, 0),
            1,
            |_, _, _, _, _| Ok(true),
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
    }

    /// Plain-name twin of `two_biome_plan`'s table, for building the
    /// keeper directly. Same biomes, steps, encounter order.
    fn keeper_table() -> Vec<(u32, Vec<Vec<String>>)> {
        vec![
            (
                1,
                vec![
                    vec!["minecraft:ore_coal".to_owned()],
                    vec![],
                    vec![
                        "minecraft:trees_plains".to_owned(),
                        "minecraft:flower_plain".to_owned(),
                    ],
                ],
            ),
            (
                2,
                vec![vec![
                    "minecraft:ore_coal".to_owned(),
                    "minecraft:ore_iron".to_owned(),
                ]],
            ),
        ]
    }

    fn record_keeper(
        plan: &NamedDecorationPlan,
    ) -> (Vec<(FeatureIdentity, [i32; 3], i64)>, Vec<Option<FeatureIdentity>>) {
        let mut world =
            RegionBiomeWorld::new(-4).with_chunk(0, 0, vec![biome(1), biome(2)]);
        let placed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&placed);
        plan.decorate_features(&mut world, (0, 0), 42, move |_, _, random, feature, origin| {
            sink.borrow_mut().push((feature, origin, random.next_long()));
            Ok(true)
        })
        .expect("keeper decoration runs");
        let placed = placed.borrow().clone();
        (placed, world.generating_history)
    }

    fn record_policy(
        plan: &BedrockDecorationPlan,
    ) -> (Vec<(FeatureIdentity, [i32; 3], i64)>, Vec<Option<FeatureIdentity>>) {
        let mut world =
            RegionBiomeWorld::new(-4).with_chunk(0, 0, vec![biome(1), biome(2)]);
        let placed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&placed);
        plan.run_features(
            &mut world,
            ChunkPos::new(0, 0),
            42,
            move |_, _, random, feature, origin| {
                sink.borrow_mut().push((feature, origin, random.next_long()));
                Ok(true)
            },
        )
        .expect("policy decoration runs");
        let placed = placed.borrow().clone();
        (placed, world.generating_history)
    }

    #[test]
    fn keep_one_all_executable_is_identical_to_keeper_direct() {
        // The delegation proof: with nothing unsupported, this layer
        // must be indistinguishable from calling the keeper — same
        // identities, visit order, origins, reseeded draws and
        // generating-marker history. Any drift means a second
        // scheduler has crept back in.
        let policy = BedrockDecorationPlan::build(vec![
            (
                biome(1),
                vec![
                    vec![FeatureSpec::executable("minecraft:ore_coal")],
                    vec![],
                    vec![
                        FeatureSpec::executable("minecraft:trees_plains"),
                        FeatureSpec::executable("minecraft:flower_plain"),
                    ],
                ],
            ),
            (
                biome(2),
                vec![vec![
                    FeatureSpec::executable("minecraft:ore_coal"),
                    FeatureSpec::executable("minecraft:ore_iron"),
                ]],
            ),
        ])
        .expect("policy plan builds");
        let keeper = NamedDecorationPlan::new(keeper_table()).expect("keeper builds");
        assert_eq!(policy.feature_count(), keeper.feature_count());
        for index in 0..keeper.feature_count() {
            let feature = FeatureIdentity(index as u32);
            assert_eq!(policy.name_of(feature), keeper.name(feature));
            assert_eq!(
                policy.identity_of(keeper.name(feature).unwrap()),
                Some(feature)
            );
        }
        assert_eq!(policy.step_count(), keeper.step_count());
        assert_eq!(
            policy.ordered_names(2),
            vec!["minecraft:trees_plains", "minecraft:flower_plain"]
        );
        let (policy_placed, policy_history) = record_policy(&policy);
        let (keeper_placed, keeper_history) = record_keeper(&keeper);
        assert!(!keeper_placed.is_empty());
        assert_eq!(policy_placed, keeper_placed);
        assert_eq!(policy_history, keeper_history);
    }

    #[test]
    fn keep_one_unsupported_skip_is_the_only_delta() {
        // With the tree root unsupported, the policy run must equal
        // the keeper run with exactly that one invocation removed —
        // including the *draws* of the features after it, proving the
        // skipped root kept its ordering slot and seed index instead
        // of shifting later features onto different streams.
        let policy = two_biome_plan();
        let keeper = NamedDecorationPlan::new(keeper_table()).expect("keeper builds");
        let (policy_placed, policy_history) = record_policy(&policy);
        let (keeper_placed, keeper_history) = record_keeper(&keeper);
        let expected: Vec<_> = keeper_placed
            .into_iter()
            .filter(|(feature, _, _)| *feature != FeatureIdentity(1))
            .collect();
        assert_eq!(policy_placed, expected);
        // Marker history is untouched by the skip: the keeper sets
        // the marker before this layer declines to place.
        assert_eq!(policy_history, keeper_history);
        assert!(policy_history.contains(&Some(FeatureIdentity(1))));
    }

    #[test]
    fn stricter_names_reasons_and_empty_feature_table() {
        // Padded/internal-whitespace names would allocate a second
        // identity for the same feature and dodge conflict checks.
        for bad in [" minecraft:x", "minecraft:x ", "minecraft: x", "minecraft:\tx"] {
            assert_eq!(
                BedrockDecorationPlan::build(vec![(
                    biome(1),
                    vec![vec![FeatureSpec::executable(bad)]],
                )])
                .err(),
                Some(PlanBuildError::InvalidFeatureName {
                    name: bad.to_owned(),
                }),
                "{bad:?}"
            );
        }
        // Blank unsupported reason: a root that never executes must
        // say why.
        assert_eq!(
            BedrockDecorationPlan::build(vec![(
                biome(1),
                vec![vec![FeatureSpec::unsupported("minecraft:x", "  ")]],
            )])
            .err(),
            Some(PlanBuildError::EmptyUnsupportedReason {
                name: "minecraft:x".to_owned(),
            })
        );
        // Reason padding alone is not a conflict, and the stored
        // reason is trimmed.
        let plan = BedrockDecorationPlan::build(vec![
            (
                biome(1),
                vec![vec![FeatureSpec::unsupported("minecraft:x", " no body ")]],
            ),
            (
                biome(2),
                vec![vec![FeatureSpec::unsupported("minecraft:x", "no body")]],
            ),
        ])
        .expect("padded reason is the same spec");
        assert_eq!(plan.unsupported(), vec![("minecraft:x", "no body")]);
        // Biomes with no features at all: failed-load shape, refused
        // like the empty biome table (keeper direct is the noop path).
        for steps in [vec![], vec![vec![]], vec![vec![], vec![]]] {
            assert_eq!(
                BedrockDecorationPlan::build(vec![(biome(1), steps)]).err(),
                Some(PlanBuildError::EmptyFeatureTable)
            );
        }
    }

    #[test]
    fn identity_alignment_mismatch_is_error_not_silent_skip() {
        // Keeper built in y,x encounter order; this layer validated
        // x,y. Indexing unsupported reasons by keeper identity would
        // swap which root is skipped, so alignment must refuse.
        let keeper = NamedDecorationPlan::new(vec![(
            1,
            vec![vec!["minecraft:y".to_owned(), "minecraft:x".to_owned()]],
        )])
        .expect("keeper builds");
        assert_eq!(
            validate_identity_alignment(
                &keeper,
                &["minecraft:x".to_owned(), "minecraft:y".to_owned()],
            ),
            Err(PlanBuildError::IdentityMismatch)
        );
        assert_eq!(
            validate_identity_alignment(&keeper, &["minecraft:y".to_owned()]),
            Err(PlanBuildError::IdentityMismatch)
        );
        assert_eq!(
            validate_identity_alignment(
                &keeper,
                &["minecraft:y".to_owned(), "minecraft:x".to_owned()],
            ),
            Ok(())
        );
    }

    #[test]
    fn seed_matches_vendored_shape_first_step() {
        let plan = two_biome_plan();
        // ore_coal: identity 0, first in step 0. trees_plains:
        // identity 1, step 2; its step-local index is whatever the
        // keeper scheduled — seed() must agree with seed_index and
        // seed_index_in_step for that first step, not invent one.
        assert_eq!(plan.seed("minecraft:ore_coal"), Some((0, 0, 0)));
        let (id, index, step) = plan.seed("minecraft:trees_plains").expect("known");
        assert_eq!(id, 1);
        assert_eq!(step, 2);
        assert_eq!(
            plan.seed_index(FeatureIdentity(id)),
            Some((index as usize, step as usize))
        );
        assert_eq!(
            plan.seed_index_in_step(FeatureIdentity(id), step as usize),
            Some((index as usize, step as usize))
        );
        assert_eq!(plan.seed("minecraft:nope"), None);
        assert_eq!(plan.seed_index(FeatureIdentity(99)), None);
    }

    #[test]
    fn flat_decoration_adjusts_steps_like_vendored() {
        let spec = |n: &str| FeatureSpec::executable(n);
        let steps = || {
            vec![
                vec![spec("minecraft:a")],
                vec![spec("minecraft:b")],
                vec![spec("minecraft:c")],
                vec![spec("minecraft:d")],
                vec![spec("minecraft:e")],
            ]
        };
        let names = |v: Vec<Vec<FeatureSpec>>| -> Vec<Vec<String>> {
            v.into_iter().map(|s| s.into_iter().map(|f| f.name).collect()).collect()
        };
        // features+lakes: lakes replace step 1, structure steps 3/4
        // emptied but kept, other steps untouched.
        let flat = BedrockFlatDecoration::new(true, true, false, false);
        assert_eq!(
            names(flat.adjust_steps(steps())),
            vec![
                vec!["minecraft:a".to_owned()],
                vec![
                    "minecraft:lake_lava_underground".to_owned(),
                    "minecraft:lake_lava_surface".to_owned()
                ],
                vec!["minecraft:c".to_owned()],
                vec![],
                vec![],
            ]
        );
        // void_gen without the_void kills features; lakes still run.
        let flat = BedrockFlatDecoration::new(true, true, true, false);
        assert!(!flat.features);
        assert_eq!(names(flat.adjust_steps(steps()))[1].len(), 2);
        assert!(names(flat.adjust_steps(steps()))[0].is_empty());
        // the_void keeps features even in void_gen; NONE keeps none.
        assert!(BedrockFlatDecoration::new(true, false, true, true).features);
        assert!(names(BedrockFlatDecoration::NONE.adjust_steps(steps()))
            .iter().all(|s| s.is_empty()));
        // Short biome still grows to hold the lakes list at step 1.
        let flat = BedrockFlatDecoration::new(true, true, false, false);
        let grown = names(flat.adjust_steps(vec![vec![spec("minecraft:a")]]));
        assert_eq!(grown.len(), 2);
        assert_eq!(grown[1].len(), 2);
        // No lakes: step 1 is an ordinary kept step.
        let flat = BedrockFlatDecoration::new(true, false, false, false);
        assert_eq!(names(flat.adjust_steps(steps()))[1], vec!["minecraft:b".to_owned()]);
    }

    #[test]
    fn control_character_name_and_oversized_table_rejected() {
        for bad in ["minecraft:x\u{0}", "minecraft:\u{1b}x", "\u{7f}minecraft:x"] {
            assert_eq!(
                BedrockDecorationPlan::build(vec![(
                    biome(1),
                    vec![vec![FeatureSpec::executable(bad)]],
                )])
                .err(),
                Some(PlanBuildError::InvalidFeatureName {
                    name: bad.to_owned(),
                }),
                "{bad:?}"
            );
        }
        // Past the keeper's biome cap: WorkLimit from this layer,
        // before cloning, not EmptyFeatureTable.
        let many: Vec<(DecorationBiome, Vec<Vec<FeatureSpec>>)> =
            (0..=8192u32).map(|id| (biome(id), Vec::new())).collect();
        assert_eq!(
            BedrockDecorationPlan::build(many).err(),
            Some(PlanBuildError::Sort(FeatureSortError::WorkLimit))
        );
        // Past the step cap for one biome: same.
        assert_eq!(
            BedrockDecorationPlan::build(vec![(
                biome(1),
                vec![Vec::new(); 8193],
            )])
            .err(),
            Some(PlanBuildError::Sort(FeatureSortError::WorkLimit))
        );
    }

    #[test]
    fn identifier_canonicalization_matches_vendored() {
        // Bare and `:path` names gain the minecraft namespace
        // (vendored tags::identifier), so they are the same identity
        // as the qualified twin — deduped in one step, conflicting
        // across biomes — instead of allocating a second slot that
        // shifts later seed indices. Lookup is by canonical name.
        let plan = BedrockDecorationPlan::build(vec![(
            biome(1),
            vec![vec![
                FeatureSpec::executable("x"),
                FeatureSpec::executable("minecraft:x"),
                FeatureSpec::executable(":y"),
                FeatureSpec::executable("bedrock_horizon:a/b-c.d_e"),
            ]],
        )])
        .expect("canonical names build");
        assert_eq!(plan.feature_count(), 3);
        assert_eq!(plan.identity_of("minecraft:x"), Some(FeatureIdentity(0)));
        assert_eq!(plan.identity_of("x"), None);
        assert_eq!(plan.name_of(FeatureIdentity(1)), Some("minecraft:y"));
        assert_eq!(plan.seed("minecraft:x"), Some((0, 0, 0)));
        assert_eq!(plan.seed("x"), None);
        assert_eq!(
            BedrockDecorationPlan::build(vec![
                (biome(1), vec![vec![FeatureSpec::executable("x")]]),
                (
                    biome(2),
                    vec![vec![FeatureSpec::unsupported("minecraft:x", "no body")]],
                ),
            ])
            .err(),
            Some(PlanBuildError::ConflictingSpec {
                name: "minecraft:x".to_owned(),
            })
        );
        for bad in [
            "Minecraft:x",
            "minecraft:X",
            "minecraft:",
            ":",
            "a:b:c",
            "minecraft:x!",
            "mine craft:x",
            "minecraft:x/y:z",
        ] {
            assert_eq!(
                BedrockDecorationPlan::build(vec![(
                    biome(1),
                    vec![vec![FeatureSpec::executable(bad)]],
                )])
                .err(),
                Some(PlanBuildError::InvalidFeatureName {
                    name: bad.to_owned(),
                }),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn seed_is_first_step_only_for_multi_step_feature() {
        // x runs in steps 1 and 2 (different step-local indices);
        // vendored seed() reports the first step only, while
        // seed_index_in_step gives each invocation's exact reseed.
        // Unsupported roots still have a seed: identity exists
        // whether or not a body runs.
        let plan = BedrockDecorationPlan::build(vec![(
            biome(1),
            vec![
                vec![FeatureSpec::executable("minecraft:y")],
                vec![FeatureSpec::unsupported("minecraft:x", "no body")],
                vec![
                    FeatureSpec::executable("minecraft:z"),
                    FeatureSpec::unsupported("minecraft:x", "no body"),
                ],
            ],
        )])
        .expect("multi-step plan builds");
        assert_eq!(plan.seed("minecraft:x"), Some((1, 0, 1)));
        assert_eq!(
            plan.seed_index_in_step(FeatureIdentity(1), 1),
            Some((0, 1))
        );
        assert_eq!(
            plan.seed_index_in_step(FeatureIdentity(1), 2),
            Some((1, 2))
        );
        assert_eq!(plan.seed_index_in_step(FeatureIdentity(1), 0), None);
        assert!(!plan.is_supported(FeatureIdentity(1)));
    }

    fn flat_steps() -> Vec<Vec<FeatureSpec>> {
        let spec = |n: &str| FeatureSpec::executable(n);
        vec![
            vec![spec("minecraft:a")],
            vec![spec("minecraft:b")],
            vec![spec("minecraft:c")],
            vec![spec("minecraft:d")],
            vec![spec("minecraft:e")],
        ]
    }

    #[test]
    fn build_flat_lakes_keep_vendored_identity_and_seed_slot() {
        // Lakes are encountered at step 1 (after step 0's a, before
        // step 2's c); structure steps 3/4 drop d/e entirely.
        let flat = BedrockFlatDecoration::new(true, true, false, false);
        let plan = BedrockDecorationPlan::build_flat(
            biome(1),
            flat_steps(),
            flat,
            Some("no lake body yet"),
        )
        .expect("flat plan builds");
        assert_eq!(plan.step_count(), 5);
        assert_eq!(plan.feature_count(), 4);
        assert_eq!(plan.identity_of("minecraft:a"), Some(FeatureIdentity(0)));
        assert_eq!(
            plan.seed("minecraft:lake_lava_underground"),
            Some((1, 0, 1))
        );
        assert_eq!(plan.seed("minecraft:lake_lava_surface"), Some((2, 1, 1)));
        assert_eq!(plan.seed("minecraft:c"), Some((3, 0, 2)));
        assert_eq!(plan.identity_of("minecraft:d"), None);
        assert_eq!(plan.identity_of("minecraft:b"), None);
        assert_eq!(
            plan.unsupported(),
            vec![
                ("minecraft:lake_lava_underground", "no lake body yet"),
                ("minecraft:lake_lava_surface", "no lake body yet"),
            ]
        );
        // Unsupported lakes are the only delta from executable
        // lakes: a/c keep their draws, proving the lake slots and
        // seed indices were kept, not compacted away.
        let executable = BedrockDecorationPlan::build_flat(biome(1), flat_steps(), flat, None)
            .expect("executable-lake flat plan builds");
        let record = |plan: &BedrockDecorationPlan| {
            let mut world = RegionBiomeWorld::new(0).with_chunk(0, 0, vec![biome(1)]);
            let placed = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&placed);
            plan.run_features(&mut world, ChunkPos::new(0, 0), 5, move |_, _, random, feature, _| {
                sink.borrow_mut().push((feature, random.next_long()));
                Ok(true)
            })
            .expect("flat decoration runs");
            let recorded: Vec<_> = placed.borrow().clone();
            recorded
        };
        let expected: Vec<_> = record(&executable)
            .into_iter()
            .filter(|(feature, _)| !matches!(feature.0, 1 | 2))
            .collect();
        assert_eq!(record(&plan), expected);
        // Blank lake reason is refused like any unsupported root.
        assert_eq!(
            BedrockDecorationPlan::build_flat(biome(1), flat_steps(), flat, Some("  ")).err(),
            Some(PlanBuildError::EmptyUnsupportedReason {
                name: "minecraft:lake_lava_underground".to_owned(),
            })
        );
        // Adjustment preserves an unsupported spec in a kept step.
        let adjusted = BedrockFlatDecoration::new(true, false, false, false).adjust_steps(vec![
            vec![],
            vec![],
            vec![FeatureSpec::unsupported("minecraft:c", "no body")],
        ]);
        assert_eq!(adjusted[2][0].unsupported.as_deref(), Some("no body"));
    }

    #[test]
    fn build_flat_featureless_is_structure_only_plan() {
        // NONE (and void-gen without the_void): plain build would
        // refuse the empty table, vendored still runs structure
        // steps. build_flat preserves the 11 steps, runs structures
        // at each, and never places a feature.
        for flat in [
            BedrockFlatDecoration::NONE,
            BedrockFlatDecoration::new(true, false, true, false),
        ] {
            let steps = vec![vec![FeatureSpec::executable("minecraft:a")]; 11];
            let plan = BedrockDecorationPlan::build_flat(biome(1), steps, flat, None)
                .expect("structure-only flat plan builds");
            assert_eq!(plan.step_count(), 11);
            assert_eq!(plan.feature_count(), 0);
            assert_eq!(plan.seed("minecraft:a"), None);
            let mut world = RegionBiomeWorld::new(0).with_chunk(0, 0, vec![biome(1)]);
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            plan.run_with_structures(
                &mut world,
                ChunkPos::new(0, 0),
                9,
                move |_, _, _seed, step| {
                    sink.borrow_mut().push(step);
                    Ok(())
                },
                |_, _, _, _, _| Ok(true),
            )
            .expect("structure-only decoration runs");
            assert_eq!(*seen.borrow(), (0..11).collect::<Vec<_>>());
        }
        // Features kept but table empty: still the failed-load
        // shape, refused exactly as in build.
        assert_eq!(
            BedrockDecorationPlan::build_flat(
                biome(1),
                vec![Vec::new(); 11],
                BedrockFlatDecoration::new(true, false, false, false),
                None,
            )
            .err(),
            Some(PlanBuildError::EmptyFeatureTable)
        );
    }

    #[test]
    fn keep_one_contract_and_stricter_validation() {
        // The keeper accepts an empty table (empty plan is a noop
        // there); this layer refuses it, so a production table that
        // failed to load cannot silently decorate nothing.
        assert!(NamedDecorationPlan::new(Vec::new()).is_ok());
        assert_eq!(
            BedrockDecorationPlan::build(vec![]).err(),
            Some(PlanBuildError::EmptyBiomeTable)
        );
    }
}
