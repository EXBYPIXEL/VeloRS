//! live48 lane: biome-selected feature decoration scheduling.
//!
//! Vendored source (read, not copied): `crates/horizon-world/src/worldgen/`
//! `decoration.rs` (240 lines: `FeatureDecorationPlan`, `DecorationWorld`,
//! `DecorationError`, `DecorationBiome`) and `feature_sort.rs` (121 lines:
//! `build_features_per_step`, `FeatureIdentity`, `StepFeatureData`,
//! `FeatureSortError`). This file is the Bedrock-side adapter: it assigns
//! stable `FeatureIdentity`s to named placed features in first-encounter
//! order (the same scheme `generator_decoration.rs` uses internally),
//! exposes the `feature_sort` per-step order for inspection, and adapts a
//! plain chunk->biome-ids closure to the vendored `DecorationWorld` trait.
//! It schedules features; it does not place blocks. The caller supplies
//! the name->feature-body dispatch in the `place` callback.
//!
//! Production caller (pass8 grep, 2026-12-16):
//! `src/worldgen.rs::decoration_plan` builds four cached
//! `generator_decoration::BedrockDecorationPlan`s (trees x
//! decoration options; that wrapper owns a
//! `NamedDecorationPlan` from this file) from
//! `decoration_feature_table`, with each biome's step lists
//! handed over as the live48 `feature_sort` plan itself
//! (`build_sorted`; identities/steps/indices verbatim,
//! no downstream re-sort), and
//! `Gen::decorate_chunk` (reached from `cached_decoration`)
//! runs `plan.run_with_structures` (delegating to this
//! file's `decorate_vanilla`) with a `BiomeFnWorld` over the
//! precomputed 3x3 biome neighbourhood, dispatching by
//! `plan.name(feature)` to the step-8 fluid_springs body
//! and the 33 dispatch bodies now in that table
//! (giant_mushroom, trees, fallen_tree, vegetation,
//! sugar_cane, pale_moss_patch, eyeblossom, extra
//! brown/red mushroom, pumpkin, the five dead-bush
//! rules, the two cactus rules, forest_rock, sweet and
//! cold sweet berry, bamboo, jungle_vines, melon,
//! ice_spike, the three seagrass rules,
//! waterlily, pile_hay, iceberg, coral, sea_pickle,
//! kelp — entry
//! set and dispatch arms grep-matched in pass8; the
//! other 9 steps are empty in that table, and
//! underground ores/carvers still run in the separate
//! underground overlay, not as plan steps). The full
//! 66-biome table's global step-9 order is pinned by
//! worldgen's `decoration_plan_schedules_generate_chunks`
//! test; this file's pass8 test proves the scheduler
//! side for all 33 entries (merge order over reduced
//! production-shaped rows, dispatch sequence, per-entry
//! reseed, biome-subset selection) — it does not
//! re-derive the production table's order, which stays
//! the integrator's cargo proof. Declared via
//! `pub mod decoration;` in `src/live48/mod.rs`.
//!
//! Reseed single-owner contract (pass3 verified, pass4
//! type-enforced): the vendored
//! `FeatureDecorationPlan::decorate` is the only place
//! that calls `set_decoration_seed` (once per chunk, from
//! world seed + chunk origin) and `set_feature_seed` (per
//! selected feature, with that step's step-local index
//! and the step). No decoration-dispatch caller in `src/`
//! calls either directly (grep: doc mentions only, plus
//! `live48/generator_structures.rs` seeding structures
//! inside its own callback — the separate `decorate`
//! structures contract, not this `decorate_features`
//! path). Since pass4 the callbacks cannot reseed the
//! shared stream even by accident: `place` receives a
//! draw-only [`FeatureRandom`] (no `set_seed`, no
//! `set_decoration_seed`/`set_feature_seed`/
//! `set_large_feature_*`, no `fork`), and the structures
//! callback receives a [`StructureRandom`] whose only
//! reseed is `seed_for(index)`, bound to the plan's own
//! decoration seed and current step — the vanilla
//! per-structure seeding, with no way to inject a foreign
//! seed or step into the shared stream. (Anyone can still
//! construct a private random of their own; the contract
//! covers the shared plan stream, which is what makes
//! feature streams a pure function of (world seed, chunk,
//! step, step-local index) — with one vanilla exception,
//! pass6-pinned: the vendored adapter's Gaussian cache is
//! not reset by `set_seed`, so a cached second Gaussian
//! from an earlier callback is the next callback's first
//! `next_gaussian`, exactly as native `WorldgenRandom`
//! behaves across `setFeatureSeed`.) `decorate_chunk` derives
//! each body's `PyRandom` from one `next_long()` draw on
//! the plan-reseeded stream, and bodies derive
//! `LegacyRandom` sub-streams from that `PyRandom` —
//! derivation from the reseeded stream, not a second
//! reseed owner; the old local chunk-seed/`seed_mix`
//! decoration streams are gone from the dispatch
//! (`seed_mix` remains only in the underground overlay,
//! outside this plan). A feature present in several steps
//! is reseeded once per step with that step's index — see
//! `seed_index_in_step`; plain `seed_index` reports only
//! the first step.
//!
//! Not phone- or BDS-verified in this lane (no cargo run
//! here): wiring above is grep-verified only, golden
//! hashes/BDS diff remain the integrator's, per the
//! worldgen header.
//!
//! Pass8 (2026-12-16): work accounting in
//! [`NamedDecorationPlan::new`] now charges every listed
//! feature occurrence, duplicates included, mirroring the
//! vendored sort (it previously charged only deduped
//! features, so a step repeating one name millions of
//! times looped/hash-looked-up unboundedly under the cap);
//! [`StructureRandom::seed_for`] rejects `index >= 10000`,
//! which aliases the next step's stream under
//! `seed + index + step * 10000` (the symmetric completion
//! of pass6's negative-index rejection; no production
//! caller of `seed_for`/`decorate` exists yet — grep:
//! only `generator_decoration::run_with_structures`,
//! itself uncalled outside live48 — so the structures
//! branch is NOT live, only the feature branch above is);
//! `feature_order` dedupes repeats inside one biome+step
//! (holder-set semantics, as `NamedDecorationPlan` already
//! did) instead of surfacing the vendored sort's spurious
//! self-edge `Cycle`.
//!
//! Pass9 (2026-12-16): the structures branch is still NOT
//! live and production steps 0..=7 and 10 are still empty
//! (only 8/9 carry bodies; structures stamp afterwards via
//! `chunk_overlay`'s centre-chunk hook, ores/carvers in the
//! underground overlay) — this file cannot wire that alone.
//! What it now owns so the integrator patch is one call
//! with no magic numbers: `VANILLA_DECORATION_STEPS`,
//! `NamedDecorationPlan::decorate_vanilla` (test-gated
//! 2026-12-16 until that wiring lands — no production
//! caller, so not production surface) (structures callback at every one of
//! the 11 vanilla steps — empty steps included — and past
//! them if the plan is longer, so a caller can no longer
//! pass `0`/a truncated count and silently keep the branch
//! dead), and `NamedDecorationPlan::populated_steps` /
//! `NamedDecorationPlan::empty_steps` census for the
//! integrator's table assertion. `feature_order` also
//! charges every listed occurrence against the work cap
//! before its dedupe copy (pass8 charged `NamedDecoration
//! Plan::new` only; a repeat flood still allocated an
//! unbounded `HashSet` here). Integrator patch (exact,
//! outside this lane): (1) `generator_decoration`:
//! `run_with_structures` delegates to `decorate_vanilla`
//! and drops its `structure_steps` parameter; (2)
//! `worldgen`: thread the `StructureOverlay` hook through
//! `cached_decoration` into `decorate_chunk` (cache key
//! already carries `options.structures`; hook presence must
//! join it), call `run_with_structures` instead of
//! `run_features`, and delete the centre-chunk `hook.apply`
//! in `chunk_overlay` in the same landing or structures
//! stamp twice; (3) `structures`: add a per-step
//! `apply_decoration_step(step, &mut StructureRandom,
//! overlay, bounds, cx, cz, seed)` that stamps only starts
//! whose reference chunk is `(cx, cz)` and whose
//! `GenerationStep` is `step`, seeding via
//! `seed_for(structure_index_in_step)` — the current
//! whole-overlay `apply` cannot be called per step (it
//! would stamp every structure 11 times, once per
//! neighbouring cached chunk too). Until (1)-(3) land, do
//! not claim the structures branch or the empty steps live.
//!
//! Pass10 (2026-12-16, integrator): (1)-(3) landed.
//! `run_with_structures` delegates to `decorate_vanilla`
//! (promoted to production surface), worldgen threads the
//! `StructureOverlay` hook through `cached_decoration`
//! into `decorate_chunk` (hook presence in the cache key
//! via the structures bit), the centre-chunk `hook.apply`
//! is deleted, and `structures::apply_decoration_step`
//! stamps only its step's starts, clipped to the
//! decoration chunk, seeding via `seed_for`. Steps
//! 0..=7/10 still carry no feature bodies (structures
//! run at 3/4/5; ores/carvers stay in the underground
//! overlay) -- the callback runs at every vanilla step,
//! the empty feature steps remain a stated fact, not a
//! vanilla claim. Unrun in this lane; integrator TEST,
//! golden re-pin, BDS diff and phone test owed.

use horizon_core::{
    position::ChunkPos,
    random::{InvalidBound, RandomSource as _, WorldgenRandom, XoroshiroRandom},
};
use horizon_world::worldgen::{
    decoration::{DecorationBiome, DecorationError, DecorationWorld, FeatureDecorationPlan},
    feature_sort::{build_features_per_step, FeatureIdentity, FeatureSortError, StepFeatureData},
    placement::FeaturePlacer,
};
use std::collections::{HashMap, HashSet};

/// Largest `structure_steps` [`NamedDecorationPlan::decorate`]
/// accepts; past it the call is `DecorationError::WorkLimit`
/// before any world query or callback. Vanilla has 11
/// decoration steps and the vendored sort caps a biome at
/// 8192 steps, so this only stops a caller bug (e.g.
/// `usize::MAX`) from looping the structures callback
/// effectively forever — the vendored plan has no such cap.
pub const MAX_STRUCTURE_STEPS: usize = 8192;

/// Vanilla `GenerationStep.Decoration` step count, from the
/// single owner `features::DECORATION_STEPS` (the duplicate
/// name table that lived here was deleted 2026-12-16; names
/// resolve through that table). Production currently
/// populates only 8 (`fluid_springs`) and 9
/// (`vegetal_decoration`); 0..=7 and 10 are empty in the
/// table — structures/ores/carvers/top-layer still run
/// outside this plan (module header).
pub const VANILLA_DECORATION_STEPS: usize =
    crate::features::DECORATION_STEPS.len();

/// Vanilla name of decoration `step`, if it is one
/// (single owner: `features::DECORATION_STEPS`).
#[cfg(all(test, feature = "g2-tests"))]
pub fn vanilla_step_name(step: usize) -> Option<&'static str> {
    crate::features::DECORATION_STEPS.get(step).copied()
}

/// `feature_sort` input caps (single owner there), imported so
/// [`NamedDecorationPlan::new`] can reject oversized tables
/// before cloning names or assigning identities (pass7).
use horizon_world::worldgen::feature_sort::{MAX_BIOMES, MAX_STEPS_PER_BIOME, WORK_LIMIT};

pub use horizon_core::position::ChunkPos as DecorationChunkPos;
pub use horizon_world::worldgen::{
    decoration::{DecorationBiome as BiomeId, DecorationError as PlanDecorationError},
    feature_sort::{FeatureIdentity as PlacedFeatureId, FeatureSortError as PlanSortError},
};

/// The random stream the vendored plan reseeds per feature
/// (`set_decoration_seed` once per chunk, `set_feature_seed` per feature).
/// Callbacks never see this type directly — see [`FeatureRandom`].
pub type DecorationRandom = WorldgenRandom<XoroshiroRandom>;

/// Draw-only view of the plan-reseeded [`DecorationRandom`],
/// handed to the `place` callback. This is the single-owner
/// enforcement: every in-contract draw method of the
/// underlying stream is delegated unchanged (same values,
/// same order, same `count`; out-of-contract widths are
/// clamped, see [`Self::next_bits`]), but there is
/// deliberately no `set_seed`, no
/// `set_decoration_seed`/`set_feature_seed`/
/// `set_large_feature_seed`/`set_large_feature_with_salt`,
/// and no `fork`/`fork_positional`, so a feature body cannot
/// reseed (or clone-and-reseed) the shared stream and break
/// the pure function of (world seed, chunk, step, step-local
/// index). Bodies needing a sub-stream derive one from a
/// draw, as production does: `PyRandom::new(random.next_long()
/// as u64)`. The field is private and there is no public
/// constructor: only this module wraps the plan's stream.
///
/// The no-reseed property is compile-time; these doctests
/// pin it so a future delegated method cannot reopen it
/// silently:
///
/// ```compile_fail
/// use pocketrust::live48::decoration::FeatureRandom;
/// fn reseed(random: &mut FeatureRandom<'_>) {
///     random.set_seed(0);
/// }
/// ```
///
/// ```compile_fail
/// use pocketrust::live48::decoration::FeatureRandom;
/// fn reseed(random: &mut FeatureRandom<'_>) {
///     random.set_feature_seed(0, 0, 0);
/// }
/// ```
///
/// ```compile_fail
/// use pocketrust::live48::decoration::{DecorationRandom, FeatureRandom};
/// fn wrap(inner: &mut DecorationRandom) -> FeatureRandom<'_> {
///     FeatureRandom { inner }
/// }
/// ```
pub struct FeatureRandom<'a> {
    inner: &'a mut DecorationRandom,
}

impl<'a> FeatureRandom<'a> {
    pub fn next_long(&mut self) -> i64 {
        self.inner.next_long()
    }

    pub fn next_int(&mut self) -> i32 {
        self.inner.next_int()
    }

    pub fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        self.inner.next_int_bound(bound)
    }

    pub fn next_boolean(&mut self) -> bool {
        self.inner.next_boolean()
    }

    pub fn next_float(&mut self) -> f32 {
        self.inner.next_float()
    }

    pub fn next_double(&mut self) -> f64 {
        self.inner.next_double()
    }

    /// Vanilla quirk, deliberately preserved: the adapter's
    /// cached second Gaussian survives the plan's reseed, so
    /// this can return a value computed during an earlier
    /// callback (see the module header). Bodies that need a
    /// stream pure in (seed, chunk, step, index) must derive
    /// a sub-stream from a draw instead of calling this.
    pub fn next_gaussian(&mut self) -> f64 {
        self.inner.next_gaussian()
    }

    /// Raw `next(bits)` draw. Vanilla's contract is
    /// `1..=32`; out-of-range values used to reach the
    /// vendored shift arithmetic, where e.g. `0`, `33` and
    /// `-1` silently aliased unrelated widths. They are now
    /// clamped into range (pass6); in-range draws are
    /// bit-identical to the raw stream.
    pub fn next_bits(&mut self, bits: i32) -> i32 {
        self.inner.next_bits(bits.clamp(1, 32))
    }

    /// Draws consumed from the underlying stream so far
    /// (the vendored adapter's counter; read-only here).
    pub fn count(&self) -> i32 {
        self.inner.count()
    }

    /// Skip `count` draws. A negative count is a no-op
    /// (the vendored default iterates an empty range),
    /// never an underflow or a rewind.
    pub fn consume_count(&mut self, count: i32) {
        self.inner.consume_count(count)
    }

    pub fn next_int_between_inclusive(
        &mut self,
        min: i32,
        max: i32,
    ) -> Result<i32, InvalidBound> {
        self.inner.next_int_between_inclusive(min, max)
    }

    pub fn next_int_between(
        &mut self,
        origin: i32,
        bound: i32,
    ) -> Result<i32, InvalidBound> {
        self.inner.next_int_between(origin, bound)
    }

    pub fn triangle(&mut self, mean: f64, deviation: f64) -> f64 {
        self.inner.triangle(mean, deviation)
    }

    pub fn triangle_float(&mut self, mean: f32, deviation: f32) -> f32 {
        self.inner.triangle_float(mean, deviation)
    }
}

/// The structures callback's view of the shared stream.
/// Vanilla structure decoration seeds per structure from the
/// decoration seed, so unlike [`FeatureRandom`] this view
/// has exactly one reseed — [`Self::seed_for`], bound to the
/// plan's own decoration seed and the current step. The
/// caller picks only the structure's index in the step; it
/// cannot inject a foreign seed/step, call
/// `set_decoration_seed`, or `set_seed` the shared stream.
/// Draw methods come from dereferencing to [`FeatureRandom`].
/// Whatever structures draw or seed here is erased for
/// features: the plan reseeds before every feature (the
/// Gaussian cache excepted, as everywhere — module header).
///
/// ```compile_fail
/// use pocketrust::live48::decoration::StructureRandom;
/// fn reseed(random: &mut StructureRandom<'_>) {
///     random.set_decoration_seed(0, 0, 0);
/// }
/// ```
pub struct StructureRandom<'a> {
    random: FeatureRandom<'a>,
    seed: i64,
    step: usize,
}

impl<'a> StructureRandom<'a> {
    /// `set_feature_seed(decoration_seed, index, step)` with
    /// this plan's decoration seed and the current step —
    /// the vanilla per-structure reseed, nothing else.
    ///
    /// Pass6 hardening: `index` is a position in the step's
    /// structure list, so a negative index is rejected
    /// (`false`, stream untouched) instead of aliasing an
    /// earlier step's stream (`seed - 10000 + step * 10000`
    /// is step-1 index 0). A step past `i32::MAX` is likewise
    /// rejected rather than truncated by the `as i32` the
    /// vendored formula needs. Pass8 completes the bound:
    /// `index >= 10000` aliases the NEXT step's stream
    /// (`seed + 10000 + step * 10000` is step+1 index 0), so
    /// it is rejected the same way; a real step's structure
    /// list is nowhere near 10000 entries. Valid indices
    /// reseed exactly as before and return `true`.
    #[must_use = "a rejected seed_for leaves the stream unseeded"]
    pub fn seed_for(&mut self, index: i32) -> bool {
        let Ok(step) = i32::try_from(self.step) else {
            return false;
        };
        if !(0..10_000).contains(&index) {
            return false;
        }
        self.random.inner.set_feature_seed(self.seed, index, step);
        true
    }

    /// The plan's decoration seed for this chunk (the same
    /// value the `decorate` callback also receives).
    pub fn decoration_seed(&self) -> i64 {
        self.seed
    }

    /// The decoration step currently running.
    pub fn step(&self) -> usize {
        self.step
    }
}

impl<'a> std::ops::Deref for StructureRandom<'a> {
    type Target = FeatureRandom<'a>;

    fn deref(&self) -> &Self::Target {
        &self.random
    }
}

impl<'a> std::ops::DerefMut for StructureRandom<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.random
    }
}

/// Deterministic per-step feature order across biomes:
/// `feature_sort::build_features_per_step`. Inputs preserve biome order,
/// step order, and each step list's encounter order; a feature appearing
/// in several biomes is ordered once, respecting every biome's relative
/// order (a contradictory pair of orders is `FeatureSortError::Cycle`).
/// A repeat inside one biome+step is one scheduled feature (vanilla
/// holder-set semantics, pass8 — the same dedupe
/// [`NamedDecorationPlan::new`] applies): fed raw to the vendored sort
/// it reads as a self/return edge and reports a spurious `Cycle`.
/// Repeats across steps or biomes are kept. The vendored input caps
/// are checked before the dedupe copy is allocated, and every
/// listed occurrence (duplicates included, pass9 — the same
/// accounting `NamedDecorationPlan::new` got in pass8) is
/// charged against the work cap first, so a repeat flood is
/// `WorkLimit` instead of an unbounded dedupe `HashSet`.
/// This is the ordering that replaces `decoration_order` scheduling:
/// features inside a chunk, not chunks around a player.
#[cfg(all(test, feature = "g2-tests"))]
pub fn feature_order(
    biomes: &[Vec<Vec<FeatureIdentity>>],
) -> Result<Vec<StepFeatureData>, FeatureSortError> {
    if biomes.len() > MAX_BIOMES
        || biomes.iter().any(|steps| steps.len() > MAX_STEPS_PER_BIOME)
    {
        return Err(FeatureSortError::WorkLimit);
    }
    // Charge before allocating: one unit per step plus one
    // per listed occurrence, duplicates included (the
    // vendored sort charges its deduped input the same way,
    // so anything accepted here is accepted there).
    let mut work: usize = 0;
    for steps in biomes {
        for features in steps {
            work = work
                .checked_add(1 + features.len())
                .filter(|&w| w <= WORK_LIMIT)
                .ok_or(FeatureSortError::WorkLimit)?;
        }
    }
    let deduped: Vec<Vec<Vec<FeatureIdentity>>> = biomes
        .iter()
        .map(|steps| {
            steps
                .iter()
                .map(|features| {
                    let mut seen: HashSet<FeatureIdentity> =
                        HashSet::with_capacity(features.len());
                    features
                        .iter()
                        .copied()
                        .filter(|feature| seen.insert(*feature))
                        .collect()
                })
                .collect()
        })
        .collect();
    build_features_per_step(&deduped)
}

/// `feature_order` flattened to plain identity lists, one per step.
#[cfg(all(test, feature = "g2-tests"))]
pub fn ordered_feature_ids(
    biomes: &[Vec<Vec<FeatureIdentity>>],
) -> Result<Vec<Vec<FeatureIdentity>>, FeatureSortError> {
    Ok(feature_order(biomes)?
        .iter()
        .map(|step| step.features().to_vec())
        .collect())
}

/// A `FeatureDecorationPlan` plus the name table its identities were
/// assigned from, so Bedrock dispatch can go name -> body without
/// keeping a parallel registry in sync by hand.
#[derive(Clone, Debug)]
pub struct NamedDecorationPlan {
    plan: FeatureDecorationPlan,
    names: Vec<String>,
    ids: HashMap<String, FeatureIdentity>,
    steps: Vec<StepFeatureData>,
}

impl NamedDecorationPlan {
    /// Build from `(biome_id, steps)` pairs in the generator's
    /// possible-biome encounter order; each step is that biome's placed
    /// features in encounter order. Feature identity is assigned by
    /// first encounter across the whole list, so the same name in two
    /// biomes (or two steps) is one feature, scheduled once per step it
    /// belongs to. Errors, in precedence order: `DuplicateBiome` if a
    /// biome id repeats (checked first, pass7 — the vendored plan
    /// detects it only after sorting, so a duplicate that also
    /// contradicts itself used to report `Cycle`), `WorkLimit` past
    /// the vendored input caps (also enforced here, before cloning
    /// names, so an oversized table cannot allocate unboundedly or
    /// wrap the `u32` identity), then `Cycle` if two biomes order
    /// shared features contradictorily.
    pub fn new(biomes: Vec<(u32, Vec<Vec<String>>)>) -> Result<Self, FeatureSortError> {
        if biomes.len() > MAX_BIOMES {
            return Err(FeatureSortError::WorkLimit);
        }
        let mut seen_biomes: HashSet<u32> = HashSet::with_capacity(biomes.len());
        for (biome, steps) in &biomes {
            if !seen_biomes.insert(*biome) {
                return Err(FeatureSortError::DuplicateBiome);
            }
            if steps.len() > MAX_STEPS_PER_BIOME {
                return Err(FeatureSortError::WorkLimit);
            }
        }
        let mut names: Vec<String> = Vec::new();
        let mut ids: HashMap<String, FeatureIdentity> = HashMap::new();
        let mut plan_input: Vec<(DecorationBiome, Vec<Vec<FeatureIdentity>>)> =
            Vec::with_capacity(biomes.len());
        // Same accounting as the vendored sort: one unit per
        // step plus one per LISTED feature occurrence,
        // duplicates included (pass8: charging only deduped
        // features let a step repeating one name millions of
        // times loop and hash-lookup unboundedly under the
        // cap; the vendored sort charges every occurrence).
        let mut work: usize = 0;
        for (biome, steps) in biomes {
            let mut resolved_steps = Vec::with_capacity(steps.len());
            for features in steps {
                work = work
                    .checked_add(1)
                    .filter(|&w| w <= WORK_LIMIT)
                    .ok_or(FeatureSortError::WorkLimit)?;
                // Cap preallocation at the remaining work
                // budget: a step listing millions of repeats
                // must not preallocate for all of them.
                let capacity = features.len().min(WORK_LIMIT - work);
                let mut resolved = Vec::with_capacity(capacity);
                let mut in_step: HashSet<FeatureIdentity> =
                    HashSet::with_capacity(capacity);
                for name in features {
                    work = work
                        .checked_add(1)
                        .filter(|&w| w <= WORK_LIMIT)
                        .ok_or(FeatureSortError::WorkLimit)?;
                    let id = match ids.get(&name) {
                        Some(&id) => id,
                        None => {
                            let raw = u32::try_from(names.len())
                                .map_err(|_| FeatureSortError::WorkLimit)?;
                            let id = FeatureIdentity(raw);
                            names.push(name.clone());
                            ids.insert(name, id);
                            id
                        }
                    };
                    // Same name twice in one biome+step is one
                    // scheduled feature (vanilla holder-set
                    // semantics); without this dedupe the
                    // vendored sort reads the repeat as a
                    // self/return edge and reports Cycle.
                    // Repeats across steps stay: each step
                    // schedules (and reseeds) it separately.
                    // HashSet, not `resolved.contains`: a huge
                    // step used to dedupe quadratically (pass7).
                    if in_step.insert(id) {
                        resolved.push(id);
                    }
                }
                resolved_steps.push(resolved);
            }
            plan_input.push((DecorationBiome(biome), resolved_steps));
        }
        // Sort exactly once: keep the feature_sort result for
        // dispatch/inspection and hand the same steps (with
        // per-biome indices resolved against them) to the
        // vendored plan, which must not re-sort.
        let ordered: Vec<Vec<Vec<FeatureIdentity>>> =
            plan_input.iter().map(|(_, steps)| steps.clone()).collect();
        let steps = build_features_per_step(&ordered)?;
        let rows: Vec<(DecorationBiome, Vec<Vec<usize>>)> = plan_input
            .into_iter()
            .map(|(biome, per_step)| {
                let resolved = per_step
                    .into_iter()
                    .enumerate()
                    .map(|(step, features)| {
                        features
                            .into_iter()
                            .map(|feature| {
                                steps[step]
                                    .index(feature)
                                    .expect("plan owns complete biome feature lists")
                            })
                            .collect()
                    })
                    .collect();
                (biome, resolved)
            })
            .collect();
        let plan = FeatureDecorationPlan::from_sorted_steps(rows, steps.clone())?;
        Ok(Self {
            plan,
            names,
            ids,
            steps,
        })
    }

    /// Build from a `feature_sort::SortedFeaturePlan` hand-off:
    /// `names` is its identity table, `steps` its sorted
    /// per-step order, and `rows` each biome's pre-resolved
    /// step-local indices in the sorted plan's biome order,
    /// paired here with the caller's biome ids. No identity
    /// reassignment and no re-sort: feature_sort is the
    /// single sort/reseed-index owner for this path. The
    /// hand-off is validated before it is trusted, mirroring
    /// the vendored `from_sorted_steps` row checks: a
    /// duplicate name (the `ids` map would keep only the
    /// last identity, so `feature_id` and the scheduled
    /// first identity would disagree), a step feature with
    /// no name row (dispatch would resolve it to `None`
    /// and `ordered_names` would silently drop it), or a
    /// name/step table past the sort's own work cap (which
    /// `new` enforces but this path bypassed, including
    /// the `u32` identity wrap) is refused with
    /// [`FeatureSortError::WorkLimit`] instead of building
    /// a plan whose name table and schedule disagree.
    pub fn from_sorted_parts(
        names: Vec<String>,
        steps: Vec<StepFeatureData>,
        rows: Vec<(u32, Vec<Vec<usize>>)>,
    ) -> Result<Self, FeatureSortError> {
        if names.len() > WORK_LIMIT {
            return Err(FeatureSortError::WorkLimit);
        }
        // Step table charged on its own, not added to the
        // name count: the same features appear in both, and
        // the sort already accepted their occurrences
        // under one cap, so summing would reject an
        // at-cap table the sort handed over legitimately.
        let mut work = 0usize;
        for data in &steps {
            work = work
                .checked_add(1 + data.features().len())
                .filter(|&w| w <= WORK_LIMIT)
                .ok_or(FeatureSortError::WorkLimit)?;
            if data
                .features()
                .iter()
                .any(|feature| feature.0 as usize >= names.len())
            {
                return Err(FeatureSortError::WorkLimit);
            }
        }
        let mut ids: HashMap<String, FeatureIdentity> =
            HashMap::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            let raw = u32::try_from(index)
                .map_err(|_| FeatureSortError::WorkLimit)?;
            if ids.insert(name.clone(), FeatureIdentity(raw)).is_some() {
                return Err(FeatureSortError::WorkLimit);
            }
        }
        let plan = FeatureDecorationPlan::from_sorted_steps(
            rows.into_iter()
                .map(|(biome, indices)| (DecorationBiome(biome), indices))
                .collect(),
            steps.clone(),
        )?;
        Ok(Self { plan, names, ids, steps })
    }

    /// Name an identity was assigned from, if it belongs to this plan.
    pub fn name(&self, feature: FeatureIdentity) -> Option<&str> {
        self.names.get(feature.0 as usize).map(String::as_str)
    }

    /// Identity assigned to `name`, if the plan contains it.
    pub fn feature_id(&self, name: &str) -> Option<FeatureIdentity> {
        self.ids.get(name).copied()
    }

    pub fn feature_count(&self) -> usize {
        self.names.len()
    }

    /// Number of decoration steps (the longest biome step list).
    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    /// Steps carrying at least one scheduled feature, in
    /// order (pass9 census: production is `[8, 9]` today).
    /// The integrator asserts this against the table so an
    /// empty step is a stated fact, not a silent gap.
    #[cfg(all(test, feature = "g2-tests"))]
    pub fn populated_steps(&self) -> Vec<usize> {
        self.steps
            .iter()
            .enumerate()
            .filter(|(_, data)| !data.features().is_empty())
            .map(|(step, _)| step)
            .collect()
    }

    /// Steps in `0..max(step_count, VANILLA_DECORATION_STEPS)`
    /// carrying no feature, in order (pass9 census:
    /// production is `[0..=7, 10]` today). Steps past the
    /// plan but inside the vanilla range count as empty —
    /// the structures callback still runs for them under
    /// [`Self::decorate_vanilla`].
    #[cfg(all(test, feature = "g2-tests"))]
    pub fn empty_steps(&self) -> Vec<usize> {
        (0..self.step_count().max(VANILLA_DECORATION_STEPS))
            .filter(|&step| {
                self.steps
                    .get(step)
                    .is_none_or(|data| data.features().is_empty())
            })
            .collect()
    }

    /// The `feature_sort` order, one entry per step.
    #[cfg(all(test, feature = "g2-tests"))]
    pub fn ordered_steps(&self) -> &[StepFeatureData] {
        &self.steps
    }

    /// Feature names of one step in scheduled order; empty past the end.
    pub fn ordered_names(&self, step: usize) -> Vec<&str> {
        match self.steps.get(step) {
            Some(data) => data
                .features()
                .iter()
                .filter_map(|&feature| self.name(feature))
                .collect(),
            None => Vec::new(),
        }
    }

    /// `(step-local index, step)` vanilla mixes into `set_feature_seed`
    /// for this feature's FIRST step, mirroring the vendored plan's
    /// private `seed()`; `None` for a foreign identity. A feature in
    /// several steps is reseeded per step with that step's own index,
    /// so this alone does not describe later steps — use
    /// [`Self::seed_index_in_step`] for those.
    pub fn seed_index(&self, feature: FeatureIdentity) -> Option<(usize, usize)> {
        self.steps
            .iter()
            .enumerate()
            .find_map(|(step, data)| data.index(feature).map(|index| (index, step)))
    }

    /// `(step-local index, step)` the plan mixes into
    /// `set_feature_seed` when `feature` runs in `step`; `None` if
    /// the feature is not scheduled in that step (or the step is
    /// past the plan). This is the exact reseed input for that
    /// invocation, unlike first-step-only [`Self::seed_index`].
    pub fn seed_index_in_step(
        &self,
        feature: FeatureIdentity,
        step: usize,
    ) -> Option<(usize, usize)> {
        self.steps
            .get(step)?
            .index(feature)
            .map(|index| (index, step))
    }

    /// Execute the feature branch of chunk decoration with structures
    /// disabled. The vendored plan collects biomes over the 3x3
    /// neighbourhood, selects each step's features present in any of
    /// them (each once, in `feature_sort` order), reseeds the shared
    /// stream per feature, and calls `place` with a draw-only
    /// [`FeatureRandom`] (the plan is the single reseed owner) and
    /// the chunk origin `[cx * 16, min_section_y * 16, cz * 16]`.
    /// A `false` result is ignored; an error stops immediately and
    /// leaves the world's currently-generating marker set (see
    /// [`BiomeFnWorld`]).
    pub fn decorate_features<W: DecorationWorld>(
        &self,
        world: &mut W,
        chunk: (i32, i32),
        world_seed: i64,
        mut place: impl FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut FeatureRandom<'_>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    ) -> Result<(), DecorationError<W::Error>> {
        self.plan.decorate_features(
            world,
            ChunkPos::new(chunk.0, chunk.1),
            world_seed,
            |world, placer, random, feature, origin| {
                place(
                    world,
                    placer,
                    &mut FeatureRandom { inner: random },
                    feature,
                    origin,
                )
            },
        )
    }

    /// Like [`Self::decorate_features`], running `structures` at the
    /// start of each of `max(structure_steps, feature steps)` steps,
    /// before that step's features. The callback receives a
    /// [`StructureRandom`] (draws plus `seed_for(index)`, bound to
    /// the plan's decoration seed and current step), the decoration
    /// seed, and the step. The plan reseeds before every feature,
    /// so nothing structures do to the stream leaks into features.
    /// `structure_steps` past [`MAX_STRUCTURE_STEPS`] is
    /// `DecorationError::WorkLimit` before any world query or
    /// callback (pass7; the vendored loop is uncapped).
    pub fn decorate<W: DecorationWorld>(
        &self,
        world: &mut W,
        chunk: (i32, i32),
        world_seed: i64,
        structure_steps: usize,
        mut structures: impl FnMut(
            &mut W,
            &mut StructureRandom<'_>,
            i64,
            usize,
        ) -> Result<(), W::Error>,
        mut place: impl FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut FeatureRandom<'_>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    ) -> Result<(), DecorationError<W::Error>> {
        if structure_steps > MAX_STRUCTURE_STEPS {
            return Err(DecorationError::WorkLimit);
        }
        self.plan.decorate(
            world,
            ChunkPos::new(chunk.0, chunk.1),
            world_seed,
            structure_steps,
            |world, random, seed, step| {
                structures(
                    world,
                    &mut StructureRandom {
                        random: FeatureRandom { inner: random },
                        seed,
                        step,
                    },
                    seed,
                    step,
                )
            },
            |world, placer, random, feature, origin| {
                place(
                    world,
                    placer,
                    &mut FeatureRandom { inner: random },
                    feature,
                    origin,
                )
            },
        )
    }

    /// Full vanilla decoration (pass9): [`Self::decorate`]
    /// with the step count owned here —
    /// `max(VANILLA_DECORATION_STEPS, step_count)` — so the
    /// structures callback runs at the start of every
    /// vanilla step, empty steps (production 0..=7, 10)
    /// included, and a caller cannot keep the branch dead
    /// by passing `0` or a truncated count. This is the
    /// entry point the integrator wires production to
    /// (module header, pass9 patch); feature order, biome
    /// selection and per-feature reseeding are exactly
    /// [`Self::decorate_features`]'s, and whatever
    /// structures draw/seed is erased before each feature.
    pub fn decorate_vanilla<W: DecorationWorld>(
        &self,
        world: &mut W,
        chunk: (i32, i32),
        world_seed: i64,
        structures: impl FnMut(
            &mut W,
            &mut StructureRandom<'_>,
            i64,
            usize,
        ) -> Result<(), W::Error>,
        place: impl FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut FeatureRandom<'_>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    ) -> Result<(), DecorationError<W::Error>> {
        self.decorate(
            world,
            chunk,
            world_seed,
            VANILLA_DECORATION_STEPS.max(self.step_count()),
            structures,
            place,
        )
    }
}

/// `DecorationWorld` adapter over a plain closure: the caller answers
/// "which biome ids are present in this chunk's section palettes" and
/// the adapter tracks the currently-generating marker. Duplicates and
/// ids outside the plan are fine; the vendored plan deduplicates and
/// ignores unknown biomes.
pub struct BiomeFnWorld<F> {
    min_section_y: i32,
    chunk_biomes: F,
    currently_generating: Option<FeatureIdentity>,
}

impl<F> BiomeFnWorld<F> {
    pub fn new(min_section_y: i32, chunk_biomes: F) -> Self {
        Self {
            min_section_y,
            chunk_biomes,
            currently_generating: None,
        }
    }

    /// From a block-space minimum Y (`min_section_y = min_y >> 4`, the
    /// same conversion the vendored generator decoration uses).
    pub fn from_min_y(min_y: i32, chunk_biomes: F) -> Self {
        Self::new(min_y >> 4, chunk_biomes)
    }

    /// Feature the plan is currently placing; cleared on success,
    /// left set when a `place` callback errors (a structures
    /// callback error leaves it untouched — the vendored plan
    /// sets the marker only around feature placement).
    #[cfg(all(test, feature = "g2-tests"))]
    pub fn currently_generating(&self) -> Option<FeatureIdentity> {
        self.currently_generating
    }
}

impl<F, E> DecorationWorld for BiomeFnWorld<F>
where
    F: FnMut(ChunkPos) -> Result<Vec<u32>, E>,
{
    type Error = E;

    fn min_section_y(&mut self) -> Result<i32, E> {
        Ok(self.min_section_y)
    }

    fn chunk_biomes(&mut self, chunk: ChunkPos) -> Result<Vec<DecorationBiome>, E> {
        Ok((self.chunk_biomes)(chunk)?
            .into_iter()
            .map(DecorationBiome)
            .collect())
    }

    fn set_currently_generating(
        &mut self,
        feature: Option<FeatureIdentity>,
    ) -> Result<(), E> {
        self.currently_generating = feature;
        Ok(())
    }
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    fn biome(id: u32, steps: &[&[&str]]) -> (u32, Vec<Vec<String>>) {
        (
            id,
            steps
                .iter()
                .map(|step| step.iter().map(|name| name.to_string()).collect())
                .collect(),
        )
    }

    /// Two biomes sharing `blob`/`tree`; feature_sort must merge them
    /// into one order per step, not schedule per biome.
    fn plan() -> NamedDecorationPlan {
        NamedDecorationPlan::new(vec![
            biome(1, &[&["ore", "blob"], &["tree"]]),
            biome(2, &[&["blob", "lake"], &["tree", "flower"]]),
        ])
        .expect("plan")
    }

    #[test]
    fn feature_sort_merges_shared_features_across_biomes() {
        let plan = plan();
        assert_eq!(plan.feature_count(), 5);
        assert_eq!(plan.step_count(), 2);
        assert_eq!(plan.ordered_names(0), vec!["ore", "blob", "lake"]);
        assert_eq!(plan.ordered_names(1), vec!["tree", "flower"]);
        assert!(plan.ordered_names(2).is_empty());
        // Identity is first-encounter, shared across biomes.
        assert_eq!(plan.feature_id("blob"), Some(FeatureIdentity(1)));
        assert_eq!(plan.name(FeatureIdentity(4)), Some("flower"));
        assert_eq!(plan.feature_id("nope"), None);
        assert_eq!(plan.name(FeatureIdentity(99)), None);
        // Seed index is (step-local index, step).
        assert_eq!(
            plan.seed_index(plan.feature_id("lake").unwrap()),
            Some((2, 0))
        );
        assert_eq!(
            plan.seed_index(plan.feature_id("flower").unwrap()),
            Some((1, 1))
        );
        assert_eq!(plan.seed_index(FeatureIdentity(99)), None);
    }

    #[test]
    fn feature_order_direct_and_cycle_detection() {
        let (x, y) = (FeatureIdentity(0), FeatureIdentity(1));
        let ordered = ordered_feature_ids(&[vec![vec![x, y]], vec![vec![y]]])
            .expect("order");
        assert_eq!(ordered, vec![vec![x, y]]);
        // Contradictory relative orders across biomes are a cycle.
        let cycle = feature_order(&[vec![vec![x, y]], vec![vec![y, x]]]);
        assert_eq!(cycle.unwrap_err(), FeatureSortError::Cycle);
        // Duplicate biome id is rejected by the vendored plan.
        let dup = NamedDecorationPlan::new(vec![
            biome(7, &[&["ore"]]),
            biome(7, &[&["lake"]]),
        ]);
        assert_eq!(dup.unwrap_err(), FeatureSortError::DuplicateBiome);
    }

    #[test]
    fn decorate_features_visits_selected_once_in_step_order() {
        let plan = plan();
        // Both biomes (plus duplicates and an unknown id) present in
        // every chunk of the 3x3: each feature still runs once.
        let mut world =
            BiomeFnWorld::from_min_y(-64, |_chunk| Ok::<Vec<u32>, String>(vec![1, 2, 2, 99]));
        let mut visited: Vec<(String, [i32; 3])> = Vec::new();
        plan.decorate_features(&mut world, (3, -2), 42, |_w, _placer, _random, feature, origin| {
            visited.push((plan.name(feature).unwrap().to_string(), origin));
            Ok(true)
        })
        .expect("decorate");
        let names: Vec<&str> = visited.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["ore", "blob", "lake", "tree", "flower"]);
        // Origin is chunk * 16 with min_section_y (-64 >> 4) * 16 = -64.
        assert!(visited.iter().all(|(_, origin)| *origin == [48, -64, -32]));
        assert_eq!(world.currently_generating(), None);
    }

    #[test]
    fn decorate_runs_structures_before_each_step() {
        let plan = plan();
        let events = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let structure_events = Rc::clone(&events);
        let feature_events = Rc::clone(&events);
        let dispatch = plan.clone();
        // structure_steps (3) past the feature steps (2): structures
        // still run for the trailing step, features do not repeat.
        plan.decorate(
            &mut world,
            (0, 0),
            7,
            3,
            move |_w, _random, _seed, step| {
                structure_events.borrow_mut().push(format!("s{step}"));
                Ok(())
            },
            move |_w, _placer, _random, feature, _origin| {
                feature_events
                    .borrow_mut()
                    .push(dispatch.name(feature).unwrap().to_string());
                Ok(false)
            },
        )
        .expect("decorate");
        assert_eq!(events.borrow().join(","), "s0,ore,blob,s1,tree,s2");
        assert_eq!(world.currently_generating(), None);
    }

    #[test]
    fn errors_propagate_and_marker_stays_on_feature_error() {
        let plan = plan();
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![2]));
        let result = plan.decorate_features(
            &mut world,
            (0, 0),
            1,
            |_w, _placer, _random, feature, _origin| {
                if plan.name(feature) == Some("lake") {
                    Err("boom".to_string())
                } else {
                    Ok(true)
                }
            },
        );
        match result {
            Err(DecorationError::Feature { feature, error }) => {
                assert_eq!(plan.name(feature), Some("lake"));
                assert_eq!(error, "boom");
            }
            other => panic!("expected feature error, got {other:?}"),
        }
        // Vendored contract: error stops without clearing the marker.
        assert_eq!(
            world.currently_generating(),
            plan.feature_id("lake")
        );

        // Biome lookup failure is a world error, before any placement.
        let mut world = BiomeFnWorld::new(-4, |_chunk| {
            Err::<Vec<u32>, String>("no biomes".to_string())
        });
        let result = plan.decorate_features(
            &mut world,
            (0, 0),
            1,
            |_w, _placer, _random, _feature, _origin| Ok(true),
        );
        assert!(matches!(
            result,
            Err(DecorationError::World(ref e)) if e == "no biomes"
        ));
    }

    #[test]
    fn extreme_chunk_is_work_limit_and_empty_plan_is_noop() {
        let plan = plan();
        let asked = Rc::new(Cell::new(0u32));
        let counter = Rc::clone(&asked);
        let mut world = BiomeFnWorld::new(-4, move |_chunk| {
            counter.set(counter.get() + 1);
            Ok::<Vec<u32>, String>(vec![1])
        });
        let result = plan.decorate_features(
            &mut world,
            (i32::MAX, 0),
            1,
            |_w, _placer, _random, _feature, _origin| Ok(true),
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
        assert_eq!(asked.get(), 0);

        let empty = NamedDecorationPlan::new(Vec::new()).expect("empty plan");
        assert_eq!(empty.step_count(), 0);
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut placed = 0;
        empty
            .decorate_features(&mut world, (0, 0), 1, |_w, _p, _r, _f, _o| {
                placed += 1;
                Ok(true)
            })
            .expect("empty decorate");
        assert_eq!(placed, 0);
        assert_eq!(world.currently_generating(), None);
    }

    #[test]
    fn duplicate_name_in_one_step_schedules_once_not_cycle() {
        // x,x (and x,y,x) in one biome+step used to reach the
        // vendored sort as a self/return edge -> spurious Cycle.
        let plan = NamedDecorationPlan::new(vec![
            biome(1, &[&["x", "x", "y", "x"]]),
            biome(2, &[&["x", "y"]]),
        ])
        .expect("duplicates deduped, order still x<y from biome 1");
        assert_eq!(plan.feature_count(), 2);
        assert_eq!(plan.ordered_names(0), vec!["x", "y"]);
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1, 2]));
        let mut visited = Vec::new();
        plan.decorate_features(&mut world, (0, 0), 3, |_w, _p, _r, feature, _o| {
            visited.push(plan.name(feature).unwrap().to_string());
            Ok(true)
        })
        .expect("decorate");
        assert_eq!(visited, vec!["x", "y"]);
    }

    #[test]
    fn reseed_is_single_owner_and_per_step() {
        use horizon_core::random::RandomSource as _;
        // `shared` runs in both steps; `a` draws extra values to
        // prove the next feature's stream is reset by reseed,
        // not continued from the previous feature.
        let plan = NamedDecorationPlan::new(vec![biome(
            1,
            &[&["shared", "a"], &["shared"]],
        )])
        .expect("plan");
        let shared = plan.feature_id("shared").unwrap();
        assert_eq!(plan.seed_index(shared), Some((0, 0)));
        assert_eq!(plan.seed_index_in_step(shared, 0), Some((0, 0)));
        assert_eq!(plan.seed_index_in_step(shared, 1), Some((0, 1)));
        assert_eq!(plan.seed_index_in_step(shared, 2), None);
        assert_eq!(
            plan.seed_index_in_step(FeatureIdentity(99), 0),
            None
        );

        let (world_seed, chunk) = (42i64, (3, -2));
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut draws: Vec<(String, i64)> = Vec::new();
        plan.decorate_features(
            &mut world,
            chunk,
            world_seed,
            |_w, _p, random, feature, _o| {
                let first = random.next_long();
                // Pollute the stream; reseed must erase this.
                for _ in 0..5 {
                    random.next_long();
                }
                draws.push((
                    plan.name(feature).unwrap().to_string(),
                    first,
                ));
                Ok(true)
            },
        )
        .expect("decorate");

        // Expected: exactly one set_decoration_seed for the
        // chunk, then set_feature_seed(seed, index, step) per
        // invocation — computed independently of the plan.
        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(
            world_seed,
            chunk.0 * 16,
            chunk.1 * 16,
        );
        let expected: Vec<(String, i64)> =
            [("shared", 0, 0), ("a", 1, 0), ("shared", 0, 1)]
                .into_iter()
                .map(|(name, index, step)| {
                    expected_random
                        .set_feature_seed(seed, index, step);
                    (name.to_string(), expected_random.next_long())
                })
                .collect();
        assert_eq!(draws, expected);
        // Same feature, different step: different stream.
        assert_ne!(draws[0].1, draws[2].1);
    }

    #[test]
    fn feature_random_draws_match_raw_reseeded_stream() {
        use horizon_core::random::RandomSource as _;
        // Every delegated draw must be bit-identical to the
        // raw stream the plan reseeded — the wrapper adds no
        // draws, skips none, and reorders none. (That it has
        // no reseed method at all is pinned by the
        // compile_fail doctests on the type, pass6.)
        fn via_feature(random: &mut FeatureRandom<'_>) -> Vec<i64> {
            let mut out = vec![
                random.next_long(),
                random.next_int() as i64,
                random.next_int_bound(10).unwrap() as i64,
                random.next_boolean() as i64,
                random.next_float().to_bits() as i64,
                random.next_double().to_bits() as i64,
                random.next_gaussian().to_bits() as i64,
                random.next_bits(7) as i64,
            ];
            assert!(random.next_int_bound(0).is_err());
            random.consume_count(3);
            // Negative skip: no-op, never a rewind.
            random.consume_count(-3);
            out.push(random.next_int_between_inclusive(2, 5).unwrap() as i64);
            out.push(random.next_int_between(2, 5).unwrap() as i64);
            out.push(random.triangle(1.0, 0.5).to_bits() as i64);
            out.push(random.triangle_float(1.0, 0.5).to_bits() as i64);
            out.push(random.count() as i64);
            out
        }
        fn via_raw(random: &mut DecorationRandom) -> Vec<i64> {
            let mut out = vec![
                random.next_long(),
                random.next_int() as i64,
                random.next_int_bound(10).unwrap() as i64,
                random.next_boolean() as i64,
                random.next_float().to_bits() as i64,
                random.next_double().to_bits() as i64,
                random.next_gaussian().to_bits() as i64,
                random.next_bits(7) as i64,
            ];
            assert!(random.next_int_bound(0).is_err());
            random.consume_count(3);
            // Negative skip: no-op, never a rewind.
            random.consume_count(-3);
            out.push(random.next_int_between_inclusive(2, 5).unwrap() as i64);
            out.push(random.next_int_between(2, 5).unwrap() as i64);
            out.push(random.triangle(1.0, 0.5).to_bits() as i64);
            out.push(random.triangle_float(1.0, 0.5).to_bits() as i64);
            out.push(random.count() as i64);
            out
        }

        let plan =
            NamedDecorationPlan::new(vec![biome(1, &[&["only"]])]).expect("plan");
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut actual = Vec::new();
        plan.decorate_features(&mut world, (3, -2), 42, |_w, _p, random, _f, _o| {
            actual = via_feature(random);
            Ok(true)
        })
        .expect("decorate");

        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(42, 48, -32);
        expected_random.set_feature_seed(seed, 0, 0);
        assert_eq!(actual, via_raw(&mut expected_random));
    }

    #[test]
    fn structures_seed_for_is_bound_and_features_stay_isolated() {
        use horizon_core::random::RandomSource as _;
        // Structures may reseed only via seed_for(index),
        // bound to the plan's decoration seed + current step;
        // however much they then draw, each feature still
        // starts from its own plan reseed.
        let plan = NamedDecorationPlan::new(vec![biome(1, &[&["a"], &["b"]])])
            .expect("plan");
        let events = Rc::new(RefCell::new(Vec::<(String, i64)>::new()));
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let structure_events = Rc::clone(&events);
        let feature_events = Rc::clone(&events);
        let dispatch = plan.clone();
        plan.decorate(
            &mut world,
            (0, 0),
            7,
            2,
            move |_w, random, seed, step| {
                assert_eq!(random.decoration_seed(), seed);
                assert_eq!(random.step(), step);
                assert!(random.seed_for(5));
                let first = random.next_long();
                for _ in 0..7 {
                    random.next_long();
                }
                structure_events
                    .borrow_mut()
                    .push((format!("s{step}"), first));
                Ok(())
            },
            move |_w, _p, random, feature, _o| {
                feature_events.borrow_mut().push((
                    dispatch.name(feature).unwrap().to_string(),
                    random.next_long(),
                ));
                Ok(true)
            },
        )
        .expect("decorate");

        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(7, 0, 0);
        let expected: Vec<(String, i64)> =
            [("s0", 5, 0), ("a", 0, 0), ("s1", 5, 1), ("b", 0, 1)]
                .into_iter()
                .map(|(name, index, step)| {
                    expected_random.set_feature_seed(seed, index, step);
                    (name.to_string(), expected_random.next_long())
                })
                .collect();
        assert_eq!(*events.borrow(), expected);
    }

    #[test]
    fn repeat_decorate_same_chunk_is_pure() {
        // Same (world seed, chunk) decorates identically no
        // matter how much a previous call drew: the plan
        // owns reseeding from scratch on every call.
        fn run(
            plan: &NamedDecorationPlan,
            chunk: (i32, i32),
            world_seed: i64,
            pollute: usize,
        ) -> Vec<(String, i64)> {
            let mut world =
                BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1, 2]));
            let mut draws = Vec::new();
            plan.decorate_features(
                &mut world,
                chunk,
                world_seed,
                |_w, _p, random, feature, _o| {
                    let first = random.next_long();
                    for _ in 0..pollute {
                        random.next_long();
                    }
                    draws.push((
                        plan.name(feature).unwrap().to_string(),
                        first,
                    ));
                    Ok(true)
                },
            )
            .expect("decorate");
            draws
        }

        let plan = plan();
        let first = run(&plan, (3, -2), 42, 9);
        assert_eq!(first, run(&plan, (3, -2), 42, 0));
        assert_ne!(first, run(&plan, (3, -2), 43, 0));
        assert_ne!(first, run(&plan, (-3, 2), 42, 0));
    }

    #[test]
    fn seed_for_rejects_negative_index_and_huge_step() {
        use horizon_core::random::RandomSource as _;
        // Direct construction (same module): a negative index
        // must not alias an earlier step's stream, and a step
        // past i32::MAX must not truncate. Both rejections
        // leave the stream exactly where it was.
        for (index, step) in [
            (-1, 0usize),
            (-10000, 1),
            // Pass8: >= 10000 aliases the next step's stream.
            (10000, 0),
            (10001, 3),
            (i32::MAX, 0),
            (0, i32::MAX as usize + 1),
        ] {
            let mut raw: DecorationRandom =
                WorldgenRandom::new(XoroshiroRandom::new(0));
            let seed = raw.set_decoration_seed(7, 0, 0);
            let mut twin = raw.clone();
            let mut structures = StructureRandom {
                random: FeatureRandom { inner: &mut raw },
                seed,
                step,
            };
            assert!(!structures.seed_for(index), "index {index} step {step}");
            assert_eq!(structures.next_long(), twin.next_long());
            assert_eq!(structures.count(), twin.count());
        }

        // Through the plan: rejected seeds draw from the
        // untouched post-decoration-seed stream, a valid one
        // then reseeds as before, and the feature after is
        // still isolated.
        let plan =
            NamedDecorationPlan::new(vec![biome(1, &[&["a"]])]).expect("plan");
        let events = Rc::new(RefCell::new(Vec::<(String, i64)>::new()));
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let structure_events = Rc::clone(&events);
        let feature_events = Rc::clone(&events);
        plan.decorate(
            &mut world,
            (0, 0),
            7,
            1,
            move |_w, random, _seed, _step| {
                assert!(!random.seed_for(-10000));
                structure_events
                    .borrow_mut()
                    .push(("untouched".to_string(), random.next_long()));
                assert!(random.seed_for(5));
                structure_events
                    .borrow_mut()
                    .push(("seeded".to_string(), random.next_long()));
                Ok(())
            },
            move |_w, _p, random, _feature, _o| {
                feature_events
                    .borrow_mut()
                    .push(("a".to_string(), random.next_long()));
                Ok(true)
            },
        )
        .expect("decorate");

        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(7, 0, 0);
        let untouched = expected_random.next_long();
        expected_random.set_feature_seed(seed, 5, 0);
        let seeded = expected_random.next_long();
        expected_random.set_feature_seed(seed, 0, 0);
        let feature = expected_random.next_long();
        assert_eq!(
            *events.borrow(),
            vec![
                ("untouched".to_string(), untouched),
                ("seeded".to_string(), seeded),
                ("a".to_string(), feature),
            ]
        );
    }

    #[test]
    fn next_bits_clamps_out_of_range_widths() {
        // No RandomSource import: next_bits/set_*_seed are
        // inherent on WorldgenRandom (the trait import was
        // an unused-import warning in the full test build).
        // 0 / negative clamp to 1, past-32 clamps to 32;
        // in-range widths stay bit-identical to the raw
        // reseeded stream, one counted draw each.
        let plan =
            NamedDecorationPlan::new(vec![biome(1, &[&["only"]])]).expect("plan");
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut actual = Vec::new();
        plan.decorate_features(&mut world, (3, -2), 42, |_w, _p, random, _f, _o| {
            actual = [0, -5, 1, 7, 32, 33, i32::MAX]
                .into_iter()
                .map(|bits| random.next_bits(bits))
                .collect();
            Ok(true)
        })
        .expect("decorate");

        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(42, 48, -32);
        expected_random.set_feature_seed(seed, 0, 0);
        let expected: Vec<i32> = [1, 1, 1, 7, 32, 32, 32]
            .into_iter()
            .map(|bits| expected_random.next_bits(bits))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn gaussian_cache_carries_across_reseed_like_vanilla() {
        use horizon_core::random::RandomSource as _;
        // The one impurity in the reseed contract, pinned so
        // nobody "fixes" it away from vanilla: `a` draws one
        // Gaussian, caching the polar pair's second value;
        // the plan reseeds for `b`, but `b`'s first Gaussian
        // is still that cached value, not a draw from `b`'s
        // own stream.
        let plan = NamedDecorationPlan::new(vec![biome(1, &[&["a", "b"]])])
            .expect("plan");
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut draws: Vec<(String, u64)> = Vec::new();
        plan.decorate_features(
            &mut world,
            (0, 0),
            7,
            |_w, _p, random, feature, _o| {
                draws.push((
                    plan.name(feature).unwrap().to_string(),
                    random.next_gaussian().to_bits(),
                ));
                Ok(true)
            },
        )
        .expect("decorate");

        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(7, 0, 0);
        expected_random.set_feature_seed(seed, 0, 0);
        let a = expected_random.next_gaussian().to_bits();
        // Cached second value: returned with no new draws,
        // and it is what `b` sees despite the reseed between.
        let cached = expected_random.next_gaussian().to_bits();
        assert_eq!(draws, vec![("a".to_string(), a), ("b".to_string(), cached)]);
    }

    #[test]
    fn duplicate_biome_beats_cycle_and_caps_are_early() {
        // Pass7: duplicate biome id is reported even when
        // the duplicate's own lists also contradict (the
        // vendored plan sorts first and would say Cycle).
        let dup_cycle = NamedDecorationPlan::new(vec![
            biome(7, &[&["x", "y"]]),
            biome(7, &[&["y", "x"]]),
        ]);
        assert_eq!(dup_cycle.unwrap_err(), FeatureSortError::DuplicateBiome);

        // Vendored caps, enforced before name cloning:
        // too many biomes, and too many steps in one biome.
        let many_biomes: Vec<(u32, Vec<Vec<String>>)> =
            (0..=MAX_BIOMES as u32).map(|id| (id, Vec::new())).collect();
        assert_eq!(
            NamedDecorationPlan::new(many_biomes).unwrap_err(),
            FeatureSortError::WorkLimit
        );
        let many_steps = vec![(1u32, vec![Vec::new(); MAX_STEPS_PER_BIOME + 1])];
        assert_eq!(
            NamedDecorationPlan::new(many_steps).unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // Exactly at the biome cap still builds.
        let at_cap: Vec<(u32, Vec<Vec<String>>)> =
            (0..MAX_BIOMES as u32).map(|id| (id, Vec::new())).collect();
        assert!(NamedDecorationPlan::new(at_cap).is_ok());
    }

    #[test]
    fn huge_structure_steps_is_work_limit_without_callbacks() {
        // Pass7: an uncapped structure_steps would loop the
        // structures callback effectively forever; reject
        // before querying the world or running anything.
        let plan = plan();
        let asked = Rc::new(Cell::new(0u32));
        let counter = Rc::clone(&asked);
        let mut world = BiomeFnWorld::new(-4, move |_chunk| {
            counter.set(counter.get() + 1);
            Ok::<Vec<u32>, String>(vec![1])
        });
        let mut structure_callbacks = 0u32;
        let mut feature_callbacks = 0u32;
        let result = plan.decorate(
            &mut world,
            (0, 0),
            7,
            usize::MAX,
            |_w, _random, _seed, _step| {
                structure_callbacks += 1;
                Ok(())
            },
            |_w, _p, _random, _feature, _o| {
                feature_callbacks += 1;
                Ok(true)
            },
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
        assert_eq!((structure_callbacks, feature_callbacks), (0, 0));
        assert_eq!(asked.get(), 0);
        assert_eq!(world.currently_generating(), None);
    }

    #[test]
    fn production_shaped_step9_entries_merge_dispatch_and_reseed() {
        use horizon_core::random::RandomSource as _;
        // Pass8: all 34 current production step-9 entries
        // (plus step-8 fluid_springs) through this file's
        // scheduler. Rows are reduced production-shaped
        // subsequences of worldgen's
        // `decoration_feature_table` (same per-row entry
        // order, fluid_springs at step 8 in every row,
        // pale garden without the extra mushrooms), in a
        // production-like biome encounter order — not the
        // full 66-biome table, whose global order worldgen's
        // own test pins. What this proves here: the merge
        // order over shared entries, that dispatch visits
        // every entry exactly once in that order (step 8
        // first), each entry's reseed is its step-local
        // index, and a biome subset dispatches only its
        // union, still in global order. Expected merge
        // order is the vendored feature_sort DFS
        // reverse-postorder over these rows (simulated
        // from the vendored algorithm; note iceberg lands
        // after mangrove_dead_bush in this reduced row
        // set — row-set-dependent, not a production-order
        // claim).
        const PREFIX: &str = "bedrock_horizon:";
        fn row(id: u32, step9: &[&str]) -> (u32, Vec<Vec<String>>) {
            let mut steps: Vec<Vec<String>> = vec![Vec::new(); 8];
            steps.push(vec![format!("{PREFIX}fluid_springs")]);
            steps.push(
                step9
                    .iter()
                    .map(|name| format!("{PREFIX}{name}"))
                    .collect(),
            );
            steps.push(Vec::new());
            (id, steps)
        }
        // The row tail most biomes share, in table order.
        const BASE: &[&str] = &[
            "vegetation",
            "sugar_cane",
            "extra_brown_mushroom",
            "extra_red_mushroom",
            "pumpkin",
        ];
        fn with_base<'a>(head: &[&'a str], tail: &[&'a str]) -> Vec<&'a str> {
            head.iter()
                .chain(BASE.iter())
                .chain(tail.iter())
                .copied()
                .collect()
        }
        let rows: Vec<(u32, Vec<Vec<String>>)> = [
            with_base(&[], &["ocean_seagrass", "kelp"]), // ocean
            with_base(&["trees"], &["pile_hay"]),        // plains
            with_base(&[], &["desert_dead_bush", "desert_cactus"]),
            with_base(&["trees", "fallen_tree"], &[]), // forest
            with_base(&["trees", "fallen_tree"], &["sweet_berry_bush"]),
            with_base(&["trees"], &["swamp_dead_bush", "waterlily"]),
            with_base(&[], &["river_seagrass"]), // river
            with_base(&["trees"], &["pile_snow"]), // snowy plains
            with_base(&["giant_mushroom"], &[]), // mushroom
            with_base(
                &["trees", "fallen_tree"],
                &["bamboo", "jungle_vines", "melon"],
            ), // jungle
            with_base(
                &["trees", "fallen_tree"],
                &["cold_sweet_berry_bush", "pile_snow"],
            ), // snowy taiga
            with_base(
                &["trees", "fallen_tree"],
                &["mega_taiga_dead_bush", "forest_rock"],
            ), // old growth
            with_base(&[], &["mesa_dead_bush", "mesa_cactus"]),
            with_base(&[], &["ocean_seagrass", "coral", "sea_pickle"]),
            with_base(&[], &["ocean_seagrass", "kelp"]), // cold ocean
            with_base(&[], &["iceberg"]),                // frozen ocean
            with_base(&["trees"], &["bamboo", "jungle_vines", "melon"]),
            with_base(&[], &["pile_snow", "ice_spike"]), // ice spikes
            with_base(
                &["trees"],
                &["mangrove_dead_bush", "waterlily", "mangrove_seagrass"],
            ), // mangrove swamp
            // Pale garden: no extra mushrooms (table rule).
            vec![
                "trees",
                "vegetation",
                "sugar_cane",
                "pale_moss_patch",
                "eyeblossom",
                "pumpkin",
            ],
        ]
        .iter()
        .enumerate()
        .map(|(index, step9)| row(index as u32 + 1, step9))
        .collect();
        let plan = NamedDecorationPlan::new(rows).expect("production-shaped plan");

        let expected_step9: Vec<String> = [
            "giant_mushroom",
            "trees",
            "fallen_tree",
            "vegetation",
            "sugar_cane",
            "pale_moss_patch",
            "eyeblossom",
            "extra_brown_mushroom",
            "extra_red_mushroom",
            "pumpkin",
            "mangrove_dead_bush",
            "iceberg",
            "mesa_dead_bush",
            "mesa_cactus",
            "mega_taiga_dead_bush",
            "forest_rock",
            "cold_sweet_berry_bush",
            "bamboo",
            "jungle_vines",
            "melon",
            "pile_snow",
            "ice_spike",
            "river_seagrass",
            "swamp_dead_bush",
            "waterlily",
            "mangrove_seagrass",
            "sweet_berry_bush",
            "desert_dead_bush",
            "desert_cactus",
            "pile_hay",
            "ocean_seagrass",
            "coral",
            "sea_pickle",
            "kelp",
        ]
        .iter()
        .map(|name| format!("{PREFIX}{name}"))
        .collect();
        assert_eq!(expected_step9.len(), 34);
        assert_eq!(plan.step_count(), 11);
        assert_eq!(plan.feature_count(), 35);
        assert_eq!(
            plan.ordered_names(8),
            vec![format!("{PREFIX}fluid_springs").as_str()]
        );
        assert_eq!(
            plan.ordered_names(9),
            expected_step9.iter().map(String::as_str).collect::<Vec<_>>()
        );
        for step in 0..11 {
            if step != 8 && step != 9 {
                assert!(plan.ordered_names(step).is_empty(), "step {step}");
            }
        }
        for (index, name) in expected_step9.iter().enumerate() {
            let id = plan.feature_id(name).expect("entry in plan");
            assert_eq!(plan.seed_index_in_step(id, 9), Some((index, 9)), "{name}");
        }

        // Dispatch output: every biome present in the 3x3
        // (plus a duplicate and an unknown id) runs each
        // entry once, fluid_springs first, each with the
        // stream its (index, step) reseed dictates.
        let (world_seed, chunk) = (42i64, (3, -2));
        let run = |present: Vec<u32>| -> Vec<(String, i64, [i32; 3])> {
            let mut world =
                BiomeFnWorld::from_min_y(-64, move |_chunk| Ok::<Vec<u32>, String>(present.clone()));
            let mut placed: Vec<(String, i64, [i32; 3])> = Vec::new();
            plan.decorate_features(
                &mut world,
                chunk,
                world_seed,
                |_w, _placer, random, feature, origin| {
                    placed.push((
                        plan.name(feature).unwrap().to_string(),
                        random.next_long(),
                        origin,
                    ));
                    Ok(true)
                },
            )
            .expect("decorate");
            assert_eq!(world.currently_generating(), None);
            placed
        };
        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(
            world_seed,
            chunk.0 * 16,
            chunk.1 * 16,
        );
        let mut expected: Vec<(String, i64, [i32; 3])> =
            Vec::with_capacity(35);
        expected_random.set_feature_seed(seed, 0, 8);
        expected.push((
            format!("{PREFIX}fluid_springs"),
            expected_random.next_long(),
            [48, -64, -32],
        ));
        for (index, name) in expected_step9.iter().enumerate() {
            expected_random.set_feature_seed(seed, index as i32, 9);
            expected.push((
                name.clone(),
                expected_random.next_long(),
                [48, -64, -32],
            ));
        }
        let all: Vec<u32> = (1..=20).chain([20, 999]).collect();
        assert_eq!(run(all), expected);

        // Biome subset (pale garden id 20 + ice spikes
        // id 18 in the 3x3): only their union dispatches,
        // in global merge order, not row order (the pale
        // row alone would put pumpkin last; the union
        // interleaves the extra mushrooms and pile/ice
        // entries by their global indices).
        let subset: Vec<String> = run(vec![20, 18])
            .into_iter()
            .map(|(name, _, _)| name)
            .collect();
        let expected_subset: Vec<String> = [
            "fluid_springs",
            "trees",
            "vegetation",
            "sugar_cane",
            "pale_moss_patch",
            "eyeblossom",
            "extra_brown_mushroom",
            "extra_red_mushroom",
            "pumpkin",
            "pile_snow",
            "ice_spike",
        ]
        .iter()
        .map(|name| format!("{PREFIX}{name}"))
        .collect();
        assert_eq!(subset, expected_subset);
    }

    #[test]
    fn duplicate_occurrences_are_charged_to_work_cap() {
        // Pass8: vendored accounting charges every listed
        // occurrence. One step (1 unit) repeating one name
        // WORK_LIMIT times is over the cap even though it
        // dedupes to a single scheduled feature; one fewer
        // repeat is exactly at the cap and still builds,
        // scheduling the name once.
        let over = vec![(1u32, vec![vec!["x".to_string(); WORK_LIMIT]])];
        assert_eq!(
            NamedDecorationPlan::new(over).unwrap_err(),
            FeatureSortError::WorkLimit
        );
        let at_cap =
            vec![(1u32, vec![vec!["x".to_string(); WORK_LIMIT - 1]])];
        let plan = NamedDecorationPlan::new(at_cap).expect("at cap builds");
        assert_eq!(plan.feature_count(), 1);
        assert_eq!(plan.ordered_names(0), vec!["x"]);
    }

    #[test]
    fn feature_order_dedupes_repeats_within_biome_step() {
        // Pass8: x,x,y,x in one biome+step is holder-set
        // [x, y], not the vendored sort's self-edge Cycle;
        // a genuine cross-biome contradiction still cycles,
        // and repeats across steps are kept per step.
        let (x, y) = (FeatureIdentity(0), FeatureIdentity(1));
        let ordered =
            ordered_feature_ids(&[vec![vec![x, x, y, x]], vec![vec![x, y]]])
                .expect("repeats deduped, order x<y");
        assert_eq!(ordered, vec![vec![x, y]]);
        let across_steps =
            ordered_feature_ids(&[vec![vec![x], vec![x, x]]])
                .expect("repeat across steps kept");
        assert_eq!(across_steps, vec![vec![x], vec![x]]);
        let cycle = feature_order(&[vec![vec![x, x, y]], vec![vec![y, x]]]);
        assert_eq!(cycle.unwrap_err(), FeatureSortError::Cycle);
    }

    #[test]
    fn seed_for_accepts_9999_and_matches_raw_reseed() {
        use horizon_core::random::RandomSource as _;
        // Pass8 upper bound is exclusive: 9999 is the last
        // index that cannot alias another step, and it
        // reseeds bit-identically to the raw formula.
        let mut raw: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = raw.set_decoration_seed(7, 0, 0);
        let mut structures = StructureRandom {
            random: FeatureRandom { inner: &mut raw },
            seed,
            step: 2,
        };
        assert!(structures.seed_for(9999));
        let actual = structures.next_long();
        let mut expected: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        expected.set_feature_seed(seed, 9999, 2);
        assert_eq!(actual, expected.next_long());
    }

    #[test]
    fn decorate_vanilla_runs_structures_at_every_vanilla_step() {
        use horizon_core::random::RandomSource as _;
        // Pass9: production shape — 11 steps, bodies only
        // at 8/9. decorate_vanilla must still run the
        // structures callback at every step 0..=10 (empty
        // steps included), before that step's features,
        // and feature streams must be bit-identical to the
        // feature-only branch however structures seed/draw.
        assert_eq!(VANILLA_DECORATION_STEPS, 11);
        assert_eq!(vanilla_step_name(8), Some("fluid_springs"));
        assert_eq!(vanilla_step_name(9), Some("vegetal_decoration"));
        assert_eq!(vanilla_step_name(11), None);
        let mut steps: Vec<Vec<String>> = vec![Vec::new(); 8];
        steps.push(vec!["springs".to_string()]);
        steps.push(vec!["trees".to_string(), "veg".to_string()]);
        steps.push(Vec::new());
        let plan = NamedDecorationPlan::new(vec![(1u32, steps)])
            .expect("production-shaped plan");
        assert_eq!(plan.step_count(), 11);
        assert_eq!(plan.populated_steps(), vec![8, 9]);
        assert_eq!(
            plan.empty_steps(),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 10]
        );

        let events = Rc::new(RefCell::new(Vec::<(String, i64)>::new()));
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let structure_events = Rc::clone(&events);
        let feature_events = Rc::clone(&events);
        let dispatch = plan.clone();
        plan.decorate_vanilla(
            &mut world,
            (3, -2),
            42,
            move |_w, random, seed, step| {
                assert_eq!(random.step(), step);
                assert_eq!(random.decoration_seed(), seed);
                // Per-structure reseed, bound to this step.
                assert!(random.seed_for(0));
                let first = random.next_long();
                for _ in 0..3 {
                    random.next_long();
                }
                structure_events
                    .borrow_mut()
                    .push((format!("s{step}"), first));
                Ok(())
            },
            move |_w, _p, random, feature, _o| {
                feature_events.borrow_mut().push((
                    dispatch.name(feature).unwrap().to_string(),
                    random.next_long(),
                ));
                Ok(true)
            },
        )
        .expect("decorate_vanilla");
        assert_eq!(world.currently_generating(), None);

        // Expected sequence: s0..s7, s8, springs, s9,
        // trees, veg, s10 — each draw from its own reseed
        // (structures index 0 of their step; features
        // their step-local index).
        let mut expected_random: DecorationRandom =
            WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = expected_random.set_decoration_seed(42, 48, -32);
        let mut expected: Vec<(String, i64)> = Vec::new();
        for step in 0..11i32 {
            expected_random.set_feature_seed(seed, 0, step);
            expected.push((
                format!("s{step}"),
                expected_random.next_long(),
            ));
            let features: &[(&str, i32)] = match step {
                8 => &[("springs", 0)],
                9 => &[("trees", 0), ("veg", 1)],
                _ => &[],
            };
            for &(name, index) in features {
                expected_random.set_feature_seed(seed, index, step);
                expected.push((
                    name.to_string(),
                    expected_random.next_long(),
                ));
            }
        }
        assert_eq!(*events.borrow(), expected);

        // A plan longer than vanilla: structures run past
        // step 10 too, never truncated to 11.
        let long = NamedDecorationPlan::new(vec![(
            1u32,
            vec![Vec::new(); 13],
        )])
        .expect("long plan");
        assert!(long.populated_steps().is_empty());
        assert_eq!(long.empty_steps(), (0..13).collect::<Vec<_>>());
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut seen_steps = Vec::new();
        long.decorate_vanilla(
            &mut world,
            (0, 0),
            7,
            |_w, _random, _seed, step| {
                seen_steps.push(step);
                Ok(())
            },
            |_w, _p, _r, _f, _o| Ok(true),
        )
        .expect("long decorate_vanilla");
        assert_eq!(seen_steps, (0..13).collect::<Vec<_>>());

        // Short/empty plan: still all 11 vanilla steps.
        let empty = NamedDecorationPlan::new(Vec::new()).expect("empty");
        assert_eq!(empty.empty_steps(), (0..11).collect::<Vec<_>>());
        let mut world =
            BiomeFnWorld::new(-4, |_chunk| Ok::<Vec<u32>, String>(vec![1]));
        let mut seen_steps = Vec::new();
        empty
            .decorate_vanilla(
                &mut world,
                (0, 0),
                7,
                |_w, _random, _seed, step| {
                    seen_steps.push(step);
                    Ok(())
                },
                |_w, _p, _r, _f, _o| Ok(true),
            )
            .expect("empty decorate_vanilla");
        assert_eq!(seen_steps, (0..11).collect::<Vec<_>>());
    }

    #[test]
    fn feature_order_charges_duplicate_occurrences() {
        // Pass9: one step (1 unit) repeating one identity
        // WORK_LIMIT times is over the cap even though
        // it dedupes to one feature; one fewer repeat is
        // exactly at the cap and still orders.
        let x = FeatureIdentity(0);
        let over = vec![vec![vec![x; WORK_LIMIT]]];
        assert_eq!(
            feature_order(&over).unwrap_err(),
            FeatureSortError::WorkLimit
        );
        let at_cap = vec![vec![vec![x; WORK_LIMIT - 1]]];
        assert_eq!(
            ordered_feature_ids(&at_cap).expect("at cap orders"),
            vec![vec![x]]
        );
    }

    #[test]
    fn from_sorted_parts_refuses_mismatched_name_table() {
        // The sorted hand-off must not build a plan whose
        // name table and schedule disagree: a duplicate
        // name would leave `feature_id` pointing at the
        // last identity while the step schedules the
        // first, and a step feature past the name table
        // would dispatch to `None` / vanish from
        // `ordered_names`. Both are WorkLimit, like the
        // vendored row hand-off; the matching parts build
        // and round-trip.
        let steps = build_features_per_step(&[vec![vec![
            FeatureIdentity(0),
            FeatureIdentity(1),
        ]]])
        .expect("steps sort");
        let rows = vec![(1u32, vec![vec![0, 1]])];
        let duplicate = NamedDecorationPlan::from_sorted_parts(
            vec!["trees".to_string(), "trees".to_string()],
            steps.clone(),
            rows.clone(),
        );
        assert_eq!(duplicate.unwrap_err(), FeatureSortError::WorkLimit);
        let unnamed = NamedDecorationPlan::from_sorted_parts(
            vec!["trees".to_string()],
            steps.clone(),
            rows.clone(),
        );
        assert_eq!(unnamed.unwrap_err(), FeatureSortError::WorkLimit);
        let plan = NamedDecorationPlan::from_sorted_parts(
            vec!["trees".to_string(), "veg".to_string()],
            steps,
            rows,
        )
        .expect("matching hand-off builds");
        assert_eq!(plan.ordered_names(0), vec!["trees", "veg"]);
        assert_eq!(
            plan.feature_id("veg"),
            Some(FeatureIdentity(1))
        );
        assert_eq!(plan.name(FeatureIdentity(1)), Some("veg"));
    }
}
