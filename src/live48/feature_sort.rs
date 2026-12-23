//! live48 lane: deterministic placed-feature ordering across biomes.
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/feature_sort.rs` (121 lines:
//! `build_features_per_step`, `FeatureIdentity`, `StepFeatureData`,
//! `FeatureSortError`). Every ordering decision below is that vendored
//! code running directly; this file only adds the Bedrock-side naming
//! layer the vendored API deliberately does not have: stable
//! `FeatureIdentity`s assigned to named placed features in
//! first-encounter order (the same scheme
//! `crates/horizon-world/src/worldgen/generator_decoration.rs` uses
//! internally when it builds its `FeatureDecorationPlan`), plus
//! name/index/seed lookups over the sorted result. It orders
//! features; it does not place blocks, seed RNGs, or schedule chunks.
//!
//! Why the order matters: vanilla mixes a feature's step-local index
//! and its decoration step into `set_feature_seed`, so the sorted
//! per-step order is part of the generated world, not a cosmetic
//! list. A feature shared by several biomes is ordered once,
//! respecting every biome's relative order; contradictory biome
//! orders are `FeatureSortError::Cycle`, never a silently picked
//! winner. Inputs must preserve biome encounter order, step order,
//! and each step list's encounter order, and a biome's lists must
//! not repeat a feature within one step (vanilla holder sets do
//! not; a repeat is a self-edge and surfaces as `Cycle`).
//!
//! LIVE, LIMITED (pass6 grep, 2026-12-16). Production caller:
//! `src/worldgen.rs:11124` `decoration_sorted_rows` (the only
//! `SortedFeaturePlan::build` at :11188 / `selected_names` at
//! :11207 caller outside this file; `src/lib.rs` mounts
//! `live48`, `src/live48/mod.rs` declares this module). It
//! builds an 11-step plan from `decoration_feature_table`:
//! step 8 (`fluid_springs`, the single
//! `bedrock_horizon:fluid_springs` body in every decoration
//! row) and step 9 (`vegetal_decoration`, ~30 synthetic
//! Bedrock bodies -- `trees` / `fallen_tree` /
//! `giant_mushroom` / `vegetation` / `sugar_cane` / mushrooms
//! / pumpkin / cactus / seagrass / coral / kelp / bamboo /
//! vines / melon / `ice_spike` / `iceberg` / `forest_rock`
//! and peers, gated per biome row), not a per-biome vanilla
//! placed-feature table: steps 0-7 and 10 sort empty lists,
//! and underground ores/carvers still run outside this plan.
//! `decorate_chunk` (`src/worldgen.rs:11880`) then executes the sorted
//! names through `live48::generator_decoration::
//! BedrockDecorationPlan::run_features`, dispatching each
//! name to its Bedrock body -- so this sort's order is the
//! execution order and the reseed-index order for steps
//! 8-9: production hands this plan itself to
//! `BedrockDecorationPlan::build_sorted`, and decoration
//! consumes its identities/steps/indices verbatim (no
//! downstream identity reassignment or re-sort). It is
//! not vanilla
//! feature generation, and nothing here is phone-verified.
//!
//! `seed_index` honesty: ZERO production callers (grep
//! `seed_index` outside `src/live48/`: only a `src/jigsaw.rs`
//! comment saying it is not jigsaw-side), but this plan is
//! now the single sort/reseed-index owner: `worldgen`
//! hands it to `BedrockDecorationPlan::build_sorted`,
//! decoration consumes its identities, sorted steps and
//! per-biome indices verbatim via `into_decoration_parts`,
//! and vendored `FeatureDecorationPlan::decorate` reseeds
//! with the CURRENT step's `(index, step)` from those
//! steps directly (`set_feature_seed(seed, index, step)`);
//! its private first-step `seed()` helper is not called by
//! `decorate`. Therefore `seed_index` below (first step
//! containing the feature) is an inspection lookup
//! mirroring that unused helper, NOT the execution seed
//! pair for a feature run in a later step -- use
//! `seed_index_in_step` for that. In the current two-step
//! (8+9) production table no body is listed in both steps,
//! so first-step and execution pairs coincide per feature;
//! the test `production_handoff_keeps_seed_indices` pins
//! the hand-off exactly as `worldgen` performs it
//! (`BedrockDecorationPlan::build_sorted`).
//! Pass4 hardening of that lookup only: the first-step pair
//! is precomputed and cross-checked against each step's
//! ordered positions at build time, out-of-plan identities
//! resolve to `None`, and `seed_index_i32` /
//! `seed_index_in_step_i32` give the checked `i32` pair
//! `set_feature_seed` actually takes instead of a truncating
//! `as i32` cast at the call site. None of that makes this
//! file the reseed owner. Pass5: the precomputed table is
//! non-`Option` per identity -- `build` now fails loudly if
//! any interned feature has no first-step pair or a pair
//! that does not round-trip to that feature in the ordered
//! step, instead of `seed_index` silently returning `None`
//! for a feature the plan claims to own -- and the checked
//! `i32` pair also has by-identity forms
//! (`seed_index_for_id_i32` /
//! `seed_index_in_step_for_id_i32`) so identity holders
//! need neither a name round-trip nor their own cast.
//! Pass6 selection: `selected_ids`/`selected_names` resolve
//! present biome names through a precomputed name->row
//! index instead of scanning every biome row (with a linear
//! `present.contains` inside) per call; union, dedupe,
//! unknown-name, and sorted-order semantics are unchanged
//! and pinned by `selected_resolves_present_biomes_by_index`.
//! Pass7: production line refs above re-grepped (they had
//! drifted ~36 lines); mixed step-count biomes and the
//! blank-name pass-through (sort accepts, downstream
//! `BedrockDecorationPlan::build` rejects) are now pinned
//! by tests instead of only asserted in prose. Selection
//! in production is build-time, once per biome row in
//! `decoration_plan` -- per-chunk biome selection is the
//! decoration plan's, not this file's.
//!
//! G3 pass: inspection lookups with zero production
//! callers (`seed_index*`, `ordered_*`, `id`, `steps`,
//! `feature_count`, `biome_names`, `index_in_step`,
//! `sort_features_per_step`, `decoration_step_name`)
//! are test-only (`g3-tests`); the production surface
//! is `build` + `step_count` + `selected_names` +
//! `into_decoration_parts` (the decoration hand-off).
//!
//! Remaining integrator work (shared files, not this lane):
//! a real per-biome placed-feature name table + name->body
//! dispatch for steps other than 8-9, after which this sort
//! orders those steps too; until then do not describe the
//! empty steps as sorted vanilla features. Name validation
//! (empty/whitespace feature names) likewise stays with the
//! downstream `BedrockDecorationPlan::build`: the vendored
//! `FeatureSortError` has no variant for it, so this adapter
//! cannot reject such names without inventing an error the
//! vendored API does not have.

use std::collections::{BTreeSet, HashMap};

pub use horizon_world::worldgen::feature_sort::{
    build_features_per_step, FeatureIdentity, FeatureSortError, StepFeatureData,
};

/// Deterministic per-step feature order across biomes: direct
/// vendored `feature_sort::build_features_per_step`, for callers
/// that already hold `FeatureIdentity`s (the vendored `decoration`
/// plan path). `biomes` is one entry per biome, each a list of
/// decoration steps, each step a list of feature identities in
/// encounter order. The result has one `StepFeatureData` per step
/// up to the longest biome's step count; trailing steps a biome
/// does not declare are simply absent for that biome, and empty
/// steps stay empty in the result.
#[cfg(all(test, feature = "g3-tests"))]
pub fn sort_features_per_step(
    biomes: &[Vec<Vec<FeatureIdentity>>],
) -> Result<Vec<StepFeatureData>, FeatureSortError> {
    build_features_per_step(biomes)
}

/// Vanilla decoration step name for a step index, from the Bedrock
/// table generation already uses (`features::DECORATION_STEPS`:
/// 0 `raw_generation` .. 6 `underground_ores` ..
/// 9 `vegetal_decoration`, 10 `top_layer_modification`).
/// `None` past the last vanilla step; the sort itself accepts any
/// step count, so this is a naming helper, not a validation gate.
#[cfg(all(test, feature = "g3-tests"))]
pub fn decoration_step_name(step: usize) -> Option<&'static str> {
    crate::features::DECORATION_STEPS.get(step).copied()
}

/// One biome's placed features by name, in decoration-step order:
/// `steps[step]` is that step's feature names in encounter order.
/// Names are the stable placed-feature ids (e.g.
/// `"minecraft:ore_coal_upper"`); identity is assigned by first
/// encounter across the whole input, so renaming a feature, or
/// reordering biomes, changes identities and therefore seed
/// indices — treat both as world-generation data, not cosmetics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedBiomeFeatures<'a> {
    pub biome: &'a str,
    pub steps: &'a [&'a [&'a str]],
}

impl<'a> NamedBiomeFeatures<'a> {
    pub const fn new(biome: &'a str, steps: &'a [&'a [&'a str]]) -> Self {
        Self { biome, steps }
    }
}

/// The sorted feature order for a whole biome set, with names.
///
/// Built once per world/preset (the vendored sort is the expensive
/// part; every lookup here is a map/slice read). Holds, per biome
/// and step, the step-local sorted indices of that biome's
/// features, pre-resolved at build time so selection needs
/// no name lookups — the same pre-resolution the vendored
/// `FeatureDecorationPlan` does for its own execution path.
/// Production selects once per biome row while building the
/// decoration plan; per-chunk selection is downstream.
#[derive(Clone, Debug)]
pub struct SortedFeaturePlan {
    steps: Vec<StepFeatureData>,
    /// Identity -> name; `names[id.0 as usize]`.
    names: Vec<String>,
    /// Name -> identity, for `id` / `seed_index` lookups
    /// (test-only surface; production selects by biome row).
    #[cfg_attr(not(all(test, feature = "g3-tests")), allow(dead_code))]
    ids: HashMap<String, FeatureIdentity>,
    /// (biome name, per-step sorted indices) in input order.
    biome_steps: Vec<(String, Vec<Vec<usize>>)>,
    /// Biome name -> row in `biome_steps`, so selection
    /// is a map lookup per present biome instead
    /// of a linear scan of every biome row (with a linear
    /// `present.contains` inside it) on every call.
    biome_index: HashMap<String, usize>,
    /// First-step `(index, step)` per identity, parallel to
    /// `names`; precomputed and cross-checked in `build`.
    /// Non-`Option`: every interned identity is listed in
    /// some biome step, so `build` rejects (panics, like its
    /// other vendored-output guards) a sort that dropped
    /// one rather than letting `seed_index` report `None`
    /// for a feature this plan owns.
    #[cfg_attr(not(all(test, feature = "g3-tests")), allow(dead_code))]
    first_seed_index: Vec<(usize, usize)>,
}

impl SortedFeaturePlan {
    /// Sort `biomes` with the vendored `build_features_per_step`.
    ///
    /// Errors pass through unchanged: `Cycle` for contradictory
    /// biome orders (or a feature repeated within one biome step),
    /// `WorkLimit` past the vendored input caps. A repeated biome
    /// name is `DuplicateBiome`, mirroring the vendored decoration
    /// plan: silently merging two entries for one biome would
    /// change encounter order and therefore seeds.
    pub fn build(biomes: &[NamedBiomeFeatures<'_>]) -> Result<Self, FeatureSortError> {
        // Duplicate check first, preserving the error precedence
        // this adapter has always had (DuplicateBiome over the
        // vendored WorkLimit), then mirror the vendored caps
        // BEFORE interning any name: without this, an over-limit
        // input allocated a String + map entry per distinct
        // feature before `build_features_per_step` ever got to
        // reject it. Caps/accounting are the vendored ones
        // (8192 biomes, 8192 steps per biome, 1<<20 total
        // step+feature entries); the vendored call below still
        // enforces them for direct callers. The cap also keeps
        // `names.len() as u32` identity assignment in range.
        let mut seen_biomes: BTreeSet<&str> = BTreeSet::new();
        for biome in biomes {
            if !seen_biomes.insert(biome.biome) {
                return Err(FeatureSortError::DuplicateBiome);
            }
        }
        horizon_world::worldgen::feature_sort::check_input_limits(
            biomes.len(),
            biomes
                .iter()
                .map(|biome| biome.steps.iter().map(|step| step.len())),
        )?;
        let mut names: Vec<String> = Vec::new();
        let mut ids: HashMap<String, FeatureIdentity> = HashMap::new();
        let mut ordered_input: Vec<Vec<Vec<FeatureIdentity>>> =
            Vec::with_capacity(biomes.len());
        for biome in biomes {
            let mut steps = Vec::with_capacity(biome.steps.len());
            for step in biome.steps {
                let mut features = Vec::with_capacity(step.len());
                for &name in *step {
                    // Look up before allocating: `entry` would
                    // allocate a String for every occurrence,
                    // including repeats of an already-interned
                    // feature (the common case across biomes).
                    let id = match ids.get(name) {
                        Some(&id) => id,
                        None => {
                            let id = FeatureIdentity(names.len() as u32);
                            names.push(name.to_owned());
                            ids.insert(name.to_owned(), id);
                            id
                        }
                    };
                    features.push(id);
                }
                steps.push(features);
            }
            ordered_input.push(steps);
        }
        let steps = build_features_per_step(&ordered_input)?;
        // Pre-resolve each biome's features to step-local sorted
        // indices. Every identity in the input is in `steps` by
        // construction, so the expect cannot fire on vendored
        // output; it guards against a future vendored change
        // silently dropping features from the order.
        let biome_steps: Vec<(String, Vec<Vec<usize>>)> = biomes
            .iter()
            .zip(&ordered_input)
            .map(|(biome, per_step)| {
                let resolved: Vec<Vec<usize>> = per_step
                    .iter()
                    .enumerate()
                    .map(|(step, features)| {
                        features
                            .iter()
                            .map(|feature| {
                                let index = steps[step]
                                    .index(*feature)
                                    .expect("sort owns complete biome feature lists");
                                // The pre-resolved index must point
                                // back at this feature: it is what
                                // selection (and, downstream, the
                                // reseed order) is built from.
                                assert_eq!(
                                    steps[step].features().get(index),
                                    Some(feature),
                                    "sort index round-trips to its feature"
                                );
                                index
                            })
                            .collect()
                    })
                    .collect();
                (biome.biome.to_owned(), resolved)
            })
            .collect();
        // Precompute each identity's first-step seed pair,
        // cross-checking the vendored index map against the
        // ordered position it claims: `seed_index` must never
        // report an index that disagrees with where the
        // feature actually sits in its step's order, since
        // that index is what vanilla mixes into the seed.
        let mut first_seed_slots: Vec<Option<(usize, usize)>> = vec![None; names.len()];
        for (step, data) in steps.iter().enumerate() {
            for (index, &feature) in data.features().iter().enumerate() {
                assert_eq!(
                    data.index(feature),
                    Some(index),
                    "sort seed index matches ordered position"
                );
                let slot = first_seed_slots
                    .get_mut(feature.0 as usize)
                    .expect("sort owns its identities");
                if slot.is_none() {
                    *slot = Some((index, step));
                }
            }
        }
        // Completeness + round-trip: every interned feature
        // must have a first-step pair, and that pair must
        // name the slot this feature actually occupies.
        // Without this a vendored change dropping a feature
        // would surface only as a `None` seed lookup (or,
        // worse, a caller falling back to a default index
        // and silently reseeding with the wrong pair).
        let first_seed_index: Vec<(usize, usize)> = first_seed_slots
            .into_iter()
            .enumerate()
            .map(|(id, slot)| {
                let pair = slot.expect("sort owns every interned feature");
                assert_eq!(
                    steps
                        .get(pair.1)
                        .and_then(|data| data.features().get(pair.0)),
                    Some(&FeatureIdentity(id as u32)),
                    "first seed index round-trips to its feature"
                );
                pair
            })
            .collect();
        debug_assert_eq!(first_seed_index.len(), names.len());
        debug_assert_eq!(ids.len(), names.len());
        // Biome names are unique here (DuplicateBiome above),
        // so this index is a bijection onto `biome_steps` rows.
        let biome_index: HashMap<String, usize> = biome_steps
            .iter()
            .enumerate()
            .map(|(row, (name, _))| (name.clone(), row))
            .collect();
        debug_assert_eq!(biome_index.len(), biome_steps.len());
        Ok(Self {
            steps,
            names,
            ids,
            biome_steps,
            biome_index,
            first_seed_index,
        })
    }

    /// Number of decoration steps in the sorted order (the longest
    /// biome's step count; 0 for an empty biome set).
    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    /// Number of distinct named features across all biomes.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn feature_count(&self) -> usize {
        self.names.len()
    }

    /// Biome names in input (encounter) order.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn biome_names(&self) -> impl Iterator<Item = &str> {
        self.biome_steps.iter().map(|(name, _)| name.as_str())
    }

    /// The vendored per-step order, one entry per step.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn steps(&self) -> &[StepFeatureData] {
        &self.steps
    }

    /// Feature identities of one step in sorted order; empty for a
    /// step past the end or with no features.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn ordered_ids(&self, step: usize) -> &[FeatureIdentity] {
        self.steps.get(step).map_or(&[], StepFeatureData::features)
    }

    /// Feature names of one step in sorted order.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn ordered_names(&self, step: usize) -> Vec<&str> {
        self.ordered_ids(step)
            .iter()
            .map(|&id| self.name(id).expect("plan owns its identities"))
            .collect()
    }

    /// Name of an identity this plan assigned; `None` for an
    /// identity from another plan/registry snapshot.
    fn name(&self, feature: FeatureIdentity) -> Option<&str> {
        self.names.get(feature.0 as usize).map(String::as_str)
    }

    /// Identity assigned to a feature name; `None` if no biome in
    /// the plan lists it.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn id(&self, name: &str) -> Option<FeatureIdentity> {
        self.ids.get(name).copied()
    }

    /// Step-local sorted index of a feature within one step — the
    /// index vanilla mixes into `set_feature_seed` for that step.
    /// `None` for a step past the end, a feature not listed in
    /// `step`, or an identity outside this plan's range (a
    /// foreign identity that happens to fall inside the range
    /// is indistinguishable, as with [`Self::name`]).
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn index_in_step(&self, step: usize, feature: FeatureIdentity) -> Option<usize> {
        self.name(feature)?;
        self.steps.get(step).and_then(|data| data.index(feature))
    }

    /// First-step `(index, step)` pair for a named feature:
    /// the lowest step whose sorted order contains it. This
    /// mirrors the vendored decoration plan's private `seed()`
    /// helper, which `decorate` does NOT call -- execution
    /// reseeds per current step (see module header). So this
    /// is an inspection lookup, not the execution seed pair
    /// for a feature also listed in a later step; use
    /// [`Self::seed_index_in_step`] for the pair a run in a
    /// given step actually seeds with. Zero production
    /// callers today; the decoration plan owns reseeding.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index(&self, name: &str) -> Option<(usize, usize)> {
        self.seed_index_for_id(self.id(name)?)
    }

    /// [`Self::seed_index`] for a caller already holding this
    /// plan's identity (e.g. from [`Self::ordered_ids`]), with
    /// no name round-trip. `None` for an identity outside this
    /// plan's range.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_for_id(&self, feature: FeatureIdentity) -> Option<(usize, usize)> {
        // In-range identities always resolve: `build`
        // proved the table complete. `None` here means
        // only "identity outside this plan's range".
        self.first_seed_index.get(feature.0 as usize).copied()
    }

    /// The `(index, step)` pair execution mixes into
    /// `set_feature_seed` when `name` runs in `step`: its
    /// step-local sorted index in that step, paired with that
    /// step. `None` if the feature is unknown or not listed
    /// in `step`. For a feature in several steps this differs
    /// per step, unlike first-step [`Self::seed_index`].
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_in_step(&self, name: &str, step: usize) -> Option<(usize, usize)> {
        self.seed_index_in_step_for_id(self.id(name)?, step)
    }

    /// [`Self::seed_index_in_step`] by identity; `None` for an
    /// identity outside this plan's range, a feature not listed
    /// in `step`, or a step past the end.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_in_step_for_id(
        &self,
        feature: FeatureIdentity,
        step: usize,
    ) -> Option<(usize, usize)> {
        self.index_in_step(step, feature).map(|index| (index, step))
    }

    /// [`Self::seed_index`] as the checked `(i32, i32)` pair
    /// `set_feature_seed(seed, index, step)` takes. The build
    /// caps (8192 steps, 1<<20 total entries) keep both values
    /// far inside `i32` today; the checked conversion means a
    /// future cap raise yields `None` here instead of a
    /// silently truncating `as i32` cast changing the seed.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_i32(&self, name: &str) -> Option<(i32, i32)> {
        self.seed_index_for_id_i32(self.id(name)?)
    }

    /// [`Self::seed_index_i32`] by identity, for a caller
    /// already holding this plan's identity; `None` for an
    /// identity outside this plan's range.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_for_id_i32(&self, feature: FeatureIdentity) -> Option<(i32, i32)> {
        seed_pair_i32(self.seed_index_for_id(feature)?)
    }

    /// [`Self::seed_index_in_step`] as the checked `(i32, i32)`
    /// reseed pair for a run in `step`; see
    /// [`Self::seed_index_i32`] for why the conversion is
    /// checked rather than cast.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_in_step_i32(&self, name: &str, step: usize) -> Option<(i32, i32)> {
        self.seed_index_in_step_for_id_i32(self.id(name)?, step)
    }

    /// [`Self::seed_index_in_step_i32`] by identity; `None`
    /// for an identity outside this plan's range, a feature
    /// not listed in `step`, or a step past the end.
    #[cfg(all(test, feature = "g3-tests"))]
    pub fn seed_index_in_step_for_id_i32(
        &self,
        feature: FeatureIdentity,
        step: usize,
    ) -> Option<(i32, i32)> {
        seed_pair_i32(self.seed_index_in_step_for_id(feature, step)?)
    }

    /// Identities selected for one step by the biomes present
    /// around a chunk: the union of those biomes' features for the
    /// step, each once, in sorted order. Unknown biome names and
    /// repeats in `present` are ignored, mirroring the vendored
    /// decoration plan's treatment of biome ids outside the plan.
    fn selected_ids(&self, step: usize, present: &[&str]) -> Vec<FeatureIdentity> {
        let Some(data) = self.steps.get(step) else {
            return Vec::new();
        };
        // Resolve present names through the precomputed
        // index: unknown names and repeats collapse here,
        // and cost is per present biome, not per plan biome.
        let rows: BTreeSet<usize> = present
            .iter()
            .filter_map(|name| self.biome_index.get(*name).copied())
            .collect();
        let mut selected = BTreeSet::new();
        for row in rows {
            if let Some(indices) = self.biome_steps[row].1.get(step) {
                selected.extend(indices.iter().copied());
            }
        }
        selected
            .into_iter()
            .map(|index| {
                *data
                    .features()
                    .get(index)
                    .expect("selected index round-trips to its feature")
            })
            .collect()
    }

    /// Consume the plan into the parts the decoration plan
    /// schedules from: identity->name table, the sorted
    /// per-step order, and each biome row's pre-resolved
    /// step-local indices (input biome order). This is the
    /// single sort/reseed owner hand-off: downstream
    /// decoration consumes these verbatim and must not
    /// reassign identities or re-run the sort.
    pub(crate) fn into_decoration_parts(
        self,
    ) -> (Vec<String>, Vec<StepFeatureData>, Vec<Vec<Vec<usize>>>) {
        let rows = self
            .biome_steps
            .into_iter()
            .map(|(_, indices)| indices)
            .collect();
        (self.names, self.steps, rows)
    }

    /// Number of biome rows in input order.
    pub(crate) fn biome_count(&self) -> usize {
        self.biome_steps.len()
    }

    /// [`Self::selected_ids`] as feature names, in sorted order:
    /// the per-chunk, per-step run list for a caller keeping its
    /// own name->body dispatch.
    pub fn selected_names(&self, step: usize, present: &[&str]) -> Vec<&str> {
        self.selected_ids(step, present)
            .into_iter()
            .map(|id| self.name(id).expect("plan owns its identities"))
            .collect()
    }
}

/// Checked `(index, step)` conversion to the `i32` pair
/// `set_feature_seed` takes; `None` past `i32::MAX` on either
/// component, never a wrapped/truncated seed input.
#[cfg(all(test, feature = "g3-tests"))]
fn seed_pair_i32(pair: (usize, usize)) -> Option<(i32, i32)> {
    Some((i32::try_from(pair.0).ok()?, i32::try_from(pair.1).ok()?))
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    fn plan() -> SortedFeaturePlan {
        // plains and forest share ore_iron (step 0) and tree_oak
        // (step 2); the merged order must respect both biomes.
        let plains: &[&[&str]] = &[
            &["minecraft:ore_coal_upper", "minecraft:ore_iron_upper"],
            &[],
            &["minecraft:tree_oak"],
        ];
        let forest: &[&[&str]] = &[
            &["minecraft:ore_iron_upper", "minecraft:ore_gold"],
            &[],
            &["minecraft:flower_default", "minecraft:tree_oak"],
        ];
        SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("minecraft:plains", plains),
            NamedBiomeFeatures::new("minecraft:forest", forest),
        ])
        .expect("acyclic biome orders sort")
    }

    #[test]
    fn shared_features_merge_in_vendored_order() {
        let plan = plan();
        assert_eq!(plan.step_count(), 3);
        assert_eq!(plan.feature_count(), 5);
        assert_eq!(
            plan.ordered_names(0),
            [
                "minecraft:ore_coal_upper",
                "minecraft:ore_iron_upper",
                "minecraft:ore_gold"
            ]
        );
        // Empty steps stay empty and keep their step number.
        assert!(plan.ordered_names(1).is_empty());
        assert_eq!(
            plan.ordered_names(2),
            ["minecraft:flower_default", "minecraft:tree_oak"]
        );
        assert!(plan.ordered_names(3).is_empty());
    }

    #[test]
    fn identities_follow_first_encounter_order() {
        let plan = plan();
        assert_eq!(plan.id("minecraft:ore_coal_upper"), Some(FeatureIdentity(0)));
        assert_eq!(plan.id("minecraft:ore_iron_upper"), Some(FeatureIdentity(1)));
        assert_eq!(plan.id("minecraft:tree_oak"), Some(FeatureIdentity(2)));
        assert_eq!(plan.id("minecraft:ore_gold"), Some(FeatureIdentity(3)));
        assert_eq!(plan.id("minecraft:flower_default"), Some(FeatureIdentity(4)));
        assert_eq!(plan.id("minecraft:ore_diamond"), None);
        assert_eq!(plan.name(FeatureIdentity(3)), Some("minecraft:ore_gold"));
        assert_eq!(plan.name(FeatureIdentity(99)), None);
        assert_eq!(
            plan.biome_names().collect::<Vec<_>>(),
            ["minecraft:plains", "minecraft:forest"]
        );
    }

    #[test]
    fn seed_index_is_step_local_index_and_step() {
        let plan = plan();
        assert_eq!(plan.seed_index("minecraft:ore_coal_upper"), Some((0, 0)));
        assert_eq!(plan.seed_index("minecraft:ore_iron_upper"), Some((1, 0)));
        assert_eq!(plan.seed_index("minecraft:flower_default"), Some((0, 2)));
        assert_eq!(plan.seed_index("minecraft:tree_oak"), Some((1, 2)));
        assert_eq!(plan.seed_index("minecraft:ore_diamond"), None);
        let iron = plan.id("minecraft:ore_iron_upper").unwrap();
        assert_eq!(plan.index_in_step(0, iron), Some(1));
        assert_eq!(plan.index_in_step(2, iron), None);
        assert_eq!(plan.index_in_step(99, iron), None);
    }

    #[test]
    fn selected_is_union_in_sorted_order() {
        let plan = plan();
        assert_eq!(
            plan.selected_names(0, &["minecraft:plains", "minecraft:forest"]),
            [
                "minecraft:ore_coal_upper",
                "minecraft:ore_iron_upper",
                "minecraft:ore_gold"
            ]
        );
        // One biome present: only its features, still sorted order.
        assert_eq!(
            plan.selected_names(0, &["minecraft:forest"]),
            ["minecraft:ore_iron_upper", "minecraft:ore_gold"]
        );
        assert_eq!(
            plan.selected_names(2, &["minecraft:plains"]),
            ["minecraft:tree_oak"]
        );
        // Unknown and repeated present biomes are ignored.
        assert_eq!(
            plan.selected_names(2, &["minecraft:desert", "minecraft:plains", "minecraft:plains"]),
            ["minecraft:tree_oak"]
        );
        assert!(plan.selected_names(0, &[]).is_empty());
        assert!(plan.selected_names(99, &["minecraft:plains"]).is_empty());
    }

    #[test]
    fn vendored_order_is_not_encounter_order() {
        // a<b (biome 1) and b<d, b<c across steps: the vendored
        // topological order puts d before c in step 1 even though
        // c was encountered first. Pinning this guards against a
        // future "helpful" re-sort by encounter order, which would
        // change seed indices away from vanilla.
        let one: &[&[&str]] = &[&["a", "b"], &["c"]];
        let two: &[&[&str]] = &[&["b"], &["d"]];
        let plan = SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("one", one),
            NamedBiomeFeatures::new("two", two),
        ])
        .unwrap();
        assert_eq!(plan.ordered_names(0), ["a", "b"]);
        assert_eq!(plan.ordered_names(1), ["d", "c"]);
        assert_eq!(plan.seed_index("c"), Some((1, 1)));
    }

    #[test]
    fn contradictory_biome_orders_are_a_cycle() {
        let one: &[&[&str]] = &[&["x", "y"]];
        let two: &[&[&str]] = &[&["y", "z"]];
        let three: &[&[&str]] = &[&["z", "x"]];
        let err = SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("one", one),
            NamedBiomeFeatures::new("two", two),
            NamedBiomeFeatures::new("three", three),
        ])
        .unwrap_err();
        assert_eq!(err, FeatureSortError::Cycle);
    }

    #[test]
    fn repeated_feature_in_one_step_is_a_cycle() {
        let biome: &[&[&str]] = &[&["a", "a"]];
        let err = SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", biome)])
            .unwrap_err();
        assert_eq!(err, FeatureSortError::Cycle);
    }

    #[test]
    fn duplicate_biome_is_rejected() {
        let steps: &[&[&str]] = &[&["a"]];
        let err = SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("minecraft:plains", steps),
            NamedBiomeFeatures::new("minecraft:plains", steps),
        ])
        .unwrap_err();
        assert_eq!(err, FeatureSortError::DuplicateBiome);
    }

    #[test]
    fn empty_inputs_sort_to_empty_plan() {
        let plan = SortedFeaturePlan::build(&[]).unwrap();
        assert_eq!(plan.step_count(), 0);
        assert_eq!(plan.feature_count(), 0);
        assert!(plan.selected_names(0, &["minecraft:plains"]).is_empty());

        let no_steps: &[&[&str]] = &[];
        let plan = SortedFeaturePlan::build(&[NamedBiomeFeatures::new("void", no_steps)])
            .unwrap();
        assert_eq!(plan.step_count(), 0);

        // A biome declaring only empty steps still sets step count.
        let empty_steps: &[&[&str]] = &[&[], &[]];
        let plan =
            SortedFeaturePlan::build(&[NamedBiomeFeatures::new("void", empty_steps)])
                .unwrap();
        assert_eq!(plan.step_count(), 2);
        assert!(plan.ordered_names(1).is_empty());
    }

    #[test]
    fn identity_level_entry_matches_vendored() {
        let biomes = vec![
            vec![vec![FeatureIdentity(0), FeatureIdentity(1)]],
            vec![vec![FeatureIdentity(1), FeatureIdentity(2)]],
        ];
        let sorted = sort_features_per_step(&biomes).unwrap();
        assert_eq!(sorted.len(), 1);
        assert_eq!(
            sorted[0].features(),
            [FeatureIdentity(0), FeatureIdentity(1), FeatureIdentity(2)]
        );
        assert_eq!(sorted[0].index(FeatureIdentity(1)), Some(1));
        assert_eq!(sorted[0].index(FeatureIdentity(9)), None);
    }

    #[test]
    fn work_limit_passes_through() {
        // Vendored cap: more than 8192 biomes is WorkLimit, however
        // empty each one is.
        let steps: &[&[&str]] = &[];
        let names: Vec<String> = (0..8193).map(|i| format!("biome_{i}")).collect();
        let biomes: Vec<NamedBiomeFeatures<'_>> = names
            .iter()
            .map(|name| NamedBiomeFeatures::new(name, steps))
            .collect();
        assert_eq!(
            SortedFeaturePlan::build(&biomes).unwrap_err(),
            FeatureSortError::WorkLimit
        );
    }

    #[test]
    fn seed_index_is_first_step_not_execution_pair() {
        // `shared` runs in steps 1 and 3. Execution reseeds
        // with the current step's pair, so the first-step
        // seed_index must not be passed off as the step-3
        // seed pair; seed_index_in_step is that pair.
        let biome: &[&[&str]] = &[&[], &["shared"], &[], &["other", "shared"]];
        let plan = SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", biome)])
            .unwrap();
        assert_eq!(plan.ordered_names(3), ["other", "shared"]);
        assert_eq!(plan.seed_index("shared"), Some((0, 1)));
        assert_eq!(plan.seed_index_in_step("shared", 1), Some((0, 1)));
        assert_eq!(plan.seed_index_in_step("shared", 3), Some((1, 3)));
        assert_eq!(plan.seed_index_in_step("shared", 2), None);
        assert_eq!(plan.seed_index_in_step("missing", 1), None);
        assert_eq!(plan.seed_index_in_step("other", 3), Some((0, 3)));
    }

    #[test]
    fn production_handoff_keeps_seed_indices() {
        // Production shape (worldgen decoration_plan): this
        // plan sorts an 11-step table with bodies only at
        // step 8 (fluid_springs, every decoration row) and
        // step 9 (vegetal bodies, per-biome subsets), then
        // worldgen hands THIS plan to
        // BedrockDecorationPlan::build_sorted; decoration
        // consumes its identities/steps/indices verbatim
        // (single sort/reseed owner, no re-sort). Pin that
        // the hand-off preserves order, identities and
        // seed_index_in_step for both steps.
        fn steps89(
            step9: &[&'static str],
        ) -> Vec<Vec<&'static str>> {
            let mut steps = vec![Vec::new(); 8];
            steps.push(vec!["bedrock_horizon:fluid_springs"]);
            steps.push(step9.to_vec());
            steps.push(Vec::new());
            steps
        }
        let table: Vec<(&str, Vec<Vec<&str>>)> = vec![
            ("plains", steps89(&["bedrock_horizon:trees",
                "bedrock_horizon:vegetation", "bedrock_horizon:sugar_cane"])),
            ("forest", steps89(&["bedrock_horizon:trees",
                "bedrock_horizon:fallen_tree", "bedrock_horizon:vegetation",
                "bedrock_horizon:sugar_cane", "bedrock_horizon:forest_rock"])),
            ("mushroom_fields", steps89(&["bedrock_horizon:trees",
                "bedrock_horizon:giant_mushroom", "bedrock_horizon:vegetation",
                "bedrock_horizon:sugar_cane"])),
            ("ocean", steps89(&["bedrock_horizon:vegetation",
                "bedrock_horizon:sugar_cane", "bedrock_horizon:kelp"])),
        ];
        let ref_store: Vec<Vec<&[&str]>> = table
            .iter()
            .map(|(_, steps)| steps.iter().map(|s| s.as_slice()).collect())
            .collect();
        let named: Vec<NamedBiomeFeatures<'_>> = table
            .iter()
            .zip(&ref_store)
            .map(|((biome, _), refs)| NamedBiomeFeatures::new(biome, refs.as_slice()))
            .collect();
        let sorted = SortedFeaturePlan::build(&named).unwrap();
        assert_eq!(sorted.step_count(), 11);
        assert_eq!(sorted.ordered_names(8),
                   ["bedrock_horizon:fluid_springs"]);
        assert_eq!(sorted.seed_index("bedrock_horizon:fluid_springs"),
                   Some((0, 8)));
        // Vendored DFS topological order, not table/encounter
        // order: giant_mushroom (first met in the third biome)
        // sorts before fallen_tree (second biome); kelp and
        // forest_rock trail sugar_cane in DFS order.
        assert_eq!(
            sorted.ordered_names(9),
            ["bedrock_horizon:trees", "bedrock_horizon:giant_mushroom",
             "bedrock_horizon:fallen_tree", "bedrock_horizon:vegetation",
             "bedrock_horizon:sugar_cane", "bedrock_horizon:kelp",
             "bedrock_horizon:forest_rock"]
        );
        for step in 0..11 {
            if step != 8 && step != 9 {
                assert!(sorted.ordered_names(step).is_empty(), "step {step}");
            }
        }
        // Exactly worldgen's hand-off: this plan ->
        // BedrockDecorationPlan::build_sorted(biome ids).
        // Capture expectations before the plan is consumed.
        let want_order: Vec<Vec<String>> = [8usize, 9]
            .iter()
            .map(|&step| {
                sorted.ordered_names(step).iter().map(|n| n.to_string()).collect()
            })
            .collect();
        let want_pairs: Vec<(String, usize, Option<(usize, usize)>)> = [8usize, 9]
            .iter()
            .flat_map(|&step| {
                sorted
                    .ordered_names(step)
                    .iter()
                    .map(|name| {
                        (name.to_string(), step, sorted.seed_index_in_step(name, step))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        use crate::live48::generator_decoration::BedrockDecorationPlan;
        use horizon_world::worldgen::decoration::DecorationBiome;
        let biome_ids: Vec<DecorationBiome> = (0..table.len())
            .map(|i| DecorationBiome(i as u32))
            .collect();
        let decoration =
            BedrockDecorationPlan::build_sorted(sorted, &biome_ids).unwrap();
        assert_eq!(decoration.step_count(), 11);
        for (slot, step) in [8usize, 9].into_iter().enumerate() {
            assert_eq!(decoration.ordered_names(step),
                       want_order[slot], "step {step}");
        }
        for (name, step, pair) in &want_pairs {
            let id = decoration.feature_id(name).unwrap();
            // Execution reseed pair downstream is this
            // plan's per-step pair, verbatim.
            assert_eq!(
                decoration.seed_index_in_step(id, *step),
                *pair,
                "{name} step {step}"
            );
        }
        // Cross-step isolation: a step-9 body has no step-8
        // seed pair downstream either, and vice versa.
        let trees = decoration.feature_id("bedrock_horizon:trees").unwrap();
        assert_eq!(decoration.seed_index_in_step(trees, 8), None);
        let springs = decoration
            .feature_id("bedrock_horizon:fluid_springs").unwrap();
        assert_eq!(decoration.seed_index_in_step(springs, 9), None);
        assert_eq!(decoration.seed_index_in_step(springs, 8), Some((0, 8)));
    }

    #[test]
    fn work_limit_caps_precede_interning() {
        // >8192 steps in one biome: WorkLimit, however empty.
        let steps: Vec<&[&str]> = vec![&[]; 8193];
        assert_eq!(
            SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", &steps)])
                .unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // Total step+feature entries past 1<<20: WorkLimit
        // even though the repeat would also be a Cycle (the
        // vendored accounting runs before cycle detection).
        let features: Vec<&str> = vec!["a"; 1 << 20];
        let one_step: &[&[&str]] = &[&features];
        assert_eq!(
            SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", one_step)])
                .unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // DuplicateBiome precedence over WorkLimit is kept.
        assert_eq!(
            SortedFeaturePlan::build(&[
                NamedBiomeFeatures::new("dup", &steps),
                NamedBiomeFeatures::new("dup", &steps),
            ])
            .unwrap_err(),
            FeatureSortError::DuplicateBiome
        );
    }

    #[test]
    fn seed_index_for_id_matches_name_and_rejects_foreign() {
        let plan = plan();
        for step in 0..plan.step_count() {
            for &feature in plan.ordered_ids(step) {
                let name = plan.name(feature).unwrap();
                assert_eq!(plan.seed_index_for_id(feature), plan.seed_index(name));
                assert_eq!(
                    plan.seed_index_in_step_for_id(feature, step),
                    plan.seed_index_in_step(name, step)
                );
            }
        }
        // Out-of-plan identities never resolve, however large.
        for foreign in [FeatureIdentity(99), FeatureIdentity(u32::MAX)] {
            assert_eq!(plan.seed_index_for_id(foreign), None);
            assert_eq!(plan.seed_index_in_step_for_id(foreign, 0), None);
            assert_eq!(plan.index_in_step(0, foreign), None);
        }
        // A real identity in a step that does not list it, and
        // any identity in an empty plan, are likewise None.
        let iron = plan.id("minecraft:ore_iron_upper").unwrap();
        assert_eq!(plan.seed_index_in_step_for_id(iron, 2), None);
        assert_eq!(plan.seed_index_in_step_for_id(iron, usize::MAX), None);
        let empty = SortedFeaturePlan::build(&[]).unwrap();
        assert_eq!(empty.seed_index("minecraft:ore_iron_upper"), None);
        assert_eq!(empty.seed_index_for_id(FeatureIdentity(0)), None);
        assert_eq!(empty.seed_index_i32("minecraft:ore_iron_upper"), None);
    }

    #[test]
    fn first_seed_index_agrees_with_ordered_positions() {
        // Precomputed first-step pair vs a fresh scan of the
        // ordered steps, including a feature in two steps:
        // seed_index must name the lowest containing step and
        // the position the feature holds in that step.
        let biome: &[&[&str]] = &[&["b", "a"], &["a", "c"], &[], &["c", "b"]];
        let plan = SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", biome)])
            .unwrap();
        for name in ["a", "b", "c"] {
            let scanned = (0..plan.step_count()).find_map(|step| {
                plan.ordered_names(step)
                    .iter()
                    .position(|&ordered| ordered == name)
                    .map(|index| (index, step))
            });
            assert_eq!(plan.seed_index(name), scanned, "{name}");
            assert!(scanned.is_some(), "{name} is listed");
        }
        for step in 0..plan.step_count() {
            for (index, &name) in plan.ordered_names(step).iter().enumerate() {
                assert_eq!(plan.seed_index_in_step(name, step), Some((index, step)));
                let (first_index, first_step) = plan.seed_index(name).unwrap();
                assert!(first_step <= step, "{name}");
                if first_step == step {
                    assert_eq!(first_index, index, "{name}");
                }
            }
        }
    }

    #[test]
    fn seed_index_i32_is_checked_not_cast() {
        let plan = plan();
        assert_eq!(plan.seed_index_i32("minecraft:ore_iron_upper"), Some((1, 0)));
        assert_eq!(plan.seed_index_i32("minecraft:tree_oak"), Some((1, 2)));
        assert_eq!(plan.seed_index_i32("minecraft:ore_diamond"), None);
        assert_eq!(
            plan.seed_index_in_step_i32("minecraft:tree_oak", 2),
            Some((1, 2))
        );
        assert_eq!(plan.seed_index_in_step_i32("minecraft:tree_oak", 0), None);
        assert_eq!(
            plan.seed_index_in_step_i32("minecraft:tree_oak", usize::MAX),
            None
        );
        // Boundary of the checked conversion itself: at
        // i32::MAX it passes, one past it is None on either
        // component instead of wrapping to a negative seed.
        let max = i32::MAX as usize;
        assert_eq!(seed_pair_i32((0, 0)), Some((0, 0)));
        assert_eq!(seed_pair_i32((max, max)), Some((i32::MAX, i32::MAX)));
        assert_eq!(seed_pair_i32((max + 1, 0)), None);
        assert_eq!(seed_pair_i32((0, max + 1)), None);
        assert_eq!(seed_pair_i32((usize::MAX, usize::MAX)), None);
    }

    #[test]
    fn every_owned_identity_has_a_round_tripping_seed_index() {
        // Completeness invariant (pass5): no identity in
        // range may resolve to None, and its pair must name
        // the slot it occupies in that step's order -- the
        // exact pair a caller would mix into the seed.
        let plan = plan();
        for id in 0..plan.feature_count() {
            let feature = FeatureIdentity(id as u32);
            let (index, step) = plan
                .seed_index_for_id(feature)
                .unwrap_or_else(|| panic!("owned identity {id} has a seed index"));
            assert_eq!(plan.ordered_ids(step).get(index), Some(&feature));
            assert_eq!(plan.index_in_step(step, feature), Some(index));
            assert_eq!(
                plan.seed_index_for_id_i32(feature),
                Some((index as i32, step as i32))
            );
            // No earlier step contains it (first-step means first).
            for earlier in 0..step {
                assert_eq!(plan.index_in_step(earlier, feature), None);
            }
        }
        // Just past the owned range is foreign, not a
        // default/zero seed pair.
        let past_end = FeatureIdentity(plan.feature_count() as u32);
        assert_eq!(plan.seed_index_for_id(past_end), None);
        assert_eq!(plan.seed_index_for_id_i32(past_end), None);
        assert_eq!(plan.seed_index_in_step_for_id_i32(past_end, 0), None);
    }

    #[test]
    fn seed_index_i32_by_id_matches_by_name() {
        let plan = plan();
        for step in 0..plan.step_count() {
            for &feature in plan.ordered_ids(step) {
                let name = plan.name(feature).unwrap();
                assert_eq!(
                    plan.seed_index_for_id_i32(feature),
                    plan.seed_index_i32(name)
                );
                assert_eq!(
                    plan.seed_index_in_step_for_id_i32(feature, step),
                    plan.seed_index_in_step_i32(name, step)
                );
                // A step not listing it stays None in i32 form
                // too, never (0, step) by default.
                assert_eq!(
                    plan.seed_index_in_step_for_id_i32(feature, usize::MAX),
                    None
                );
            }
        }
        let iron = plan.id("minecraft:ore_iron_upper").unwrap();
        assert_eq!(plan.seed_index_for_id_i32(iron), Some((1, 0)));
        assert_eq!(plan.seed_index_in_step_for_id_i32(iron, 2), None);
        assert_eq!(
            plan.seed_index_for_id_i32(FeatureIdentity(u32::MAX)),
            None
        );
    }

    #[test]
    fn seed_index_name_lookup_is_exact() {
        // No fuzzy matching: case, whitespace, prefix, or
        // empty-name lookups must not borrow another
        // feature's seed pair.
        let plan = plan();
        for miss in [
            "",
            "minecraft:ore_iron",
            "minecraft:ore_iron_upper ",
            " minecraft:ore_iron_upper",
            "Minecraft:ore_iron_upper",
            "minecraft:ORE_IRON_UPPER",
            "ore_iron_upper",
        ] {
            assert_eq!(plan.seed_index(miss), None, "{miss:?}");
            assert_eq!(plan.seed_index_i32(miss), None, "{miss:?}");
            assert_eq!(plan.seed_index_in_step(miss, 0), None, "{miss:?}");
        }
    }

    #[test]
    fn seed_indices_are_stable_across_rebuild_and_clone() {
        // Same input, same seed pairs: rebuilding (or
        // cloning) the plan must not drift indices, since
        // drift is a different generated world.
        let first = plan();
        let rebuilt = plan();
        let cloned = first.clone();
        for step in 0..first.step_count() {
            assert_eq!(first.ordered_names(step), rebuilt.ordered_names(step));
            assert_eq!(first.ordered_names(step), cloned.ordered_names(step));
            for &feature in first.ordered_ids(step) {
                assert_eq!(
                    first.seed_index_for_id(feature),
                    rebuilt.seed_index_for_id(feature)
                );
                assert_eq!(
                    first.seed_index_for_id(feature),
                    cloned.seed_index_for_id(feature)
                );
                assert_eq!(
                    first.seed_index_in_step_for_id(feature, step),
                    rebuilt.seed_index_in_step_for_id(feature, step)
                );
            }
        }
    }

    #[test]
    fn seed_index_handles_large_step_and_feature_indices() {
        // Feature in the last allowed step (8192 steps):
        // step index 8191, checked i32 form included.
        let mut steps: Vec<&[&str]> = vec![&[]; 8191];
        steps.push(&["last_step_feature"]);
        let plan = SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", &steps)])
            .unwrap();
        assert_eq!(plan.step_count(), 8192);
        assert_eq!(plan.seed_index("last_step_feature"), Some((0, 8191)));
        assert_eq!(plan.seed_index_i32("last_step_feature"), Some((0, 8191)));
        assert_eq!(
            plan.seed_index_in_step("last_step_feature", 8190),
            None
        );

        // Thousands of features in one step: the last one's
        // step-local index is exact, not truncated/wrapped,
        // and single-biome encounter order is the order.
        let names: Vec<String> = (0..5000).map(|i| format!("feature_{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let one_step: &[&[&str]] = &[&refs];
        let plan =
            SortedFeaturePlan::build(&[NamedBiomeFeatures::new("one", one_step)]).unwrap();
        assert_eq!(plan.feature_count(), 5000);
        assert_eq!(plan.seed_index("feature_0"), Some((0, 0)));
        assert_eq!(plan.seed_index("feature_4999"), Some((4999, 0)));
        assert_eq!(plan.seed_index_i32("feature_4999"), Some((4999, 0)));
        assert_eq!(plan.ordered_names(0).first(), Some(&"feature_0"));
        assert_eq!(plan.ordered_names(0).last(), Some(&"feature_4999"));
    }

    #[test]
    fn decoration_step_names_match_bedrock_table() {
        assert_eq!(decoration_step_name(0), Some("raw_generation"));
        assert_eq!(decoration_step_name(6), Some("underground_ores"));
        assert_eq!(decoration_step_name(8), Some("fluid_springs"));
        assert_eq!(decoration_step_name(9), Some("vegetal_decoration"));
        assert_eq!(decoration_step_name(10), Some("top_layer_modification"));
        assert_eq!(decoration_step_name(11), None);
        assert_eq!(decoration_step_name(usize::MAX), None);
    }

    #[test]
    fn selected_resolves_present_biomes_by_index() {
        // Many biomes, selection naming only the first and
        // last rows (reversed, repeated, plus an unknown):
        // the union is exactly those rows' features, each
        // once, in sorted order -- the indexed lookup must
        // not drop, duplicate, or reorder anything the old
        // full scan returned.
        let biome_names: Vec<String> =
            (0..256).map(|i| format!("biome_{i}")).collect();
        let feature_names: Vec<String> =
            (0..256).map(|i| format!("feature_{i}")).collect();
        let rows: Vec<Vec<&str>> = feature_names
            .iter()
            .map(|name| vec!["shared", name.as_str()])
            .collect();
        let ref_store: Vec<Vec<&[&str]>> =
            rows.iter().map(|row| vec![row.as_slice()]).collect();
        let named: Vec<NamedBiomeFeatures<'_>> = biome_names
            .iter()
            .zip(&ref_store)
            .map(|(biome, refs)| NamedBiomeFeatures::new(biome, refs.as_slice()))
            .collect();
        let plan = SortedFeaturePlan::build(&named).unwrap();
        assert_eq!(plan.biome_names().count(), 256);
        let want = ["shared", "feature_0", "feature_255"];
        let expected: Vec<&str> = plan
            .ordered_names(0)
            .into_iter()
            .filter(|name| want.contains(name))
            .collect();
        assert_eq!(expected.len(), 3);
        assert_eq!(
            plan.selected_names(
                0,
                &["biome_255", "biome_0", "biome_255", "biome_unknown"]
            ),
            expected
        );
        // A single late row selects only its own features.
        let last = plan.selected_names(0, &["biome_255"]);
        assert_eq!(last.len(), 2);
        assert!(last.contains(&"shared"));
        assert!(last.contains(&"feature_255"));
        assert!(plan.selected_names(0, &["biome_unknown"]).is_empty());
    }

    #[test]
    fn biome_count_cap_boundary_is_accepted() {
        // Exactly 8192 biomes is inside the vendored cap
        // (8193 is WorkLimit, pinned above): the mirrored
        // pre-interning check must not reject the boundary.
        let steps: &[&[&str]] = &[];
        let names: Vec<String> = (0..8192).map(|i| format!("biome_{i}")).collect();
        let biomes: Vec<NamedBiomeFeatures<'_>> = names
            .iter()
            .map(|name| NamedBiomeFeatures::new(name, steps))
            .collect();
        let plan = SortedFeaturePlan::build(&biomes).unwrap();
        assert_eq!(plan.step_count(), 0);
        assert_eq!(plan.biome_names().count(), 8192);
        assert!(plan.selected_names(0, &["biome_8191"]).is_empty());
    }

    #[test]
    fn selected_handles_mixed_step_counts() {
        // Biomes may declare different step counts: a biome
        // with fewer steps contributes nothing to later
        // steps (not a panic, not another biome's features),
        // and its own steps still select in sorted order.
        let short: &[&[&str]] = &[&["a"]];
        let long: &[&[&str]] = &[&["a", "b"], &[], &["c"]];
        let plan = SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("short", short),
            NamedBiomeFeatures::new("long", long),
        ])
        .unwrap();
        assert_eq!(plan.step_count(), 3);
        assert_eq!(plan.selected_names(0, &["short"]), ["a"]);
        assert!(plan.selected_names(2, &["short"]).is_empty());
        assert_eq!(plan.selected_names(2, &["short", "long"]), ["c"]);
        assert_eq!(plan.selected_names(0, &["long"]), ["a", "b"]);
        // Seed pairs still resolve for the long biome's
        // late-step feature.
        assert_eq!(plan.seed_index("c"), Some((0, 2)));
    }

    #[test]
    fn blank_names_pass_sort_but_downstream_rejects() {
        // Honesty pin for the header's name-validation gap:
        // this adapter has no vendored error variant for a
        // blank feature name, so it sorts one like any
        // other name; the production hand-off must (and
        // does) reject it in BedrockDecorationPlan::build.
        // If either side changes, this fails instead of a
        // blank body silently reaching dispatch.
        let biome: &[&[&str]] = &[&["  "]];
        let plan = SortedFeaturePlan::build(&[
            NamedBiomeFeatures::new("one", biome),
        ])
        .unwrap();
        assert_eq!(plan.selected_names(0, &["one"]), ["  "]);
        use crate::live48::generator_decoration::{
            BedrockDecorationPlan, FeatureSpec};
        use horizon_world::worldgen::decoration::DecorationBiome;
        // `match`, not `unwrap_err`: the Ok type
        // (`BedrockDecorationPlan`) is not `Debug`, which
        // `unwrap_err` requires; the error type is.
        let err = match BedrockDecorationPlan::build(vec![(
            DecorationBiome(0),
            vec![vec![FeatureSpec::executable("  ".to_string())]],
        )]) {
            Ok(_) => panic!("downstream must reject blank name"),
            Err(err) => err,
        };
        assert!(
            format!("{err:?}").contains("EmptyFeatureName"),
            "downstream rejects blank name: {err:?}"
        );
    }
}
