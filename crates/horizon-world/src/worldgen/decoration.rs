//! Biome-selected feature scheduling. Structure decoration is a separate stage.
//!
//! Horizon copy (`ChunkGenerator.applyBiomeDecoration`): the 3x3
//! biome scan, per-step union of the present biomes' features,
//! `set_decoration_seed` once per chunk and `set_feature_seed`
//! per feature are retained. Bedrock harmonization is the
//! boundary only: the caller supplies the dimension's
//! `min_section_y` (overworld -4, i.e. origin y -64; nether/end
//! 0) and biome ids in the caller's own table (Bedrock numeric
//! biome ids in production, validated against known names by
//! the caller; ids with no plan row select nothing, as vanilla
//! ignores biomes outside the generator's possible set).
//! Production caller: `src/worldgen.rs` `decorate_chunk` via
//! the live48 decoration plan, and the Horizon generator's
//! FEATURES stage (`generator_decoration::Decoration`); both
//! dispatch through `decorate` below, the single scheduling
//! and reseeding owner.
use super::{
    feature_sort::{
        FeatureIdentity, FeatureSortError, MAX_STEPS_PER_BIOME, StepFeatureData, WORK_LIMIT,
        build_features_per_step, check_input_limits,
    },
    placement::FeaturePlacer,
};
use horizon_core::{
    fast_hash::FxHashMap,
    position::ChunkPos,
    random::{WorldgenRandom, XoroshiroRandom},
};
pub use super::biome::BiomeId as DecorationBiome;

/// Largest `structure_steps` [`FeatureDecorationPlan::decorate`]
/// accepts; past it the call is [`DecorationError::WorkLimit`]
/// before any world query or callback. Vanilla has 11
/// decoration steps and the feature sort caps a biome at
/// [`MAX_STEPS_PER_BIOME`] steps, so this only stops a caller
/// bug (e.g. `usize::MAX`) from looping the structures
/// callback effectively forever.
pub const MAX_STRUCTURE_STEPS: usize = MAX_STEPS_PER_BIOME;

/// Cap on remembered biome ids past the seen bitset
/// (id >= [`SEEN_BITSET_IDS`]) that are not in the plan.
/// The spill set used to grow one tree node per distinct
/// such id, so a buggy caller returning the accepted
/// 65536 values for each of
/// the 9 scanned chunks paid up to ~590k node allocations
/// per decorated chunk just to remember ids that select
/// nothing. Present plan biomes are always remembered
/// (bounded by the plan's own biome count, so a present row
/// is never pushed twice); unknown ids past this cap are
/// simply not remembered and a repeat pays one plan hash
/// lookup instead, which changes no output.
const SEEN_SPILL_LIMIT: usize = 1024;

/// Biome ids below this are remembered in the seen bitset;
/// ids at or past it go through the spill set (or the
/// `has_spill_biomes` fast skip when no plan biome is that
/// high), so the threshold changes no output, only which
/// structure remembers an id. It is 1024, not 8192: the
/// bitset is zeroed on the stack for every decorated
/// chunk, and production Bedrock biome ids sit far below
/// 1024, so 16 words remember every id the scan can
/// present where 128 words (1 KiB of stack zeroing per
/// chunk) remembered mostly ids that never occur.
const SEEN_BITSET_IDS: u32 = 1024;

/// Transport for resident section palettes and generation progress.
pub trait DecorationWorld {
    type Error;
    fn min_section_y(&mut self) -> Result<i32, Self::Error>;
    /// Return values present in every section's biome palette, including values
    /// outside the generator's possible-biome set. Duplicates are allowed.
    fn chunk_biomes(&mut self, chunk: ChunkPos) -> Result<Vec<DecorationBiome>, Self::Error>;
    fn set_currently_generating(
        &mut self,
        feature: Option<FeatureIdentity>,
    ) -> Result<(), Self::Error>;
}

#[derive(Debug)]
pub enum DecorationError<E> {
    World(E),
    Feature { feature: FeatureIdentity, error: E },
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for DecorationError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Feature { feature, error } => write!(f, "feature {}: {error}", feature.0),
            Self::WorkLimit => f.write_str("decoration work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for DecorationError<E> {}

/// Sort each step row ascending and drop duplicate indices, once
/// at plan construction. A biome row is a set: the per-chunk
/// union already dispatched each index once in ascending order,
/// so this changes no output. It stops every chunk from
/// re-setting the same union bits for a feature a biome lists
/// twice, and lets the single-present-biome case in
/// [`FeatureDecorationPlan::decorate`] walk its row directly
/// instead of building a bitset just to read the same indices
/// back in the same order.
fn normalize_rows(rows: &mut [Vec<usize>]) {
    for row in rows {
        row.sort_unstable();
        row.dedup();
    }
}

/// The single reseed/marker/place owner for one dispatched
/// feature, shared by the single-present-biome walk, the
/// two-present-biome merge, and the multi-biome union walk in
/// [`FeatureDecorationPlan::decorate`] so they can never drift
/// in seeding or error behavior.
fn dispatch_one<W: DecorationWorld>(
    world: &mut W,
    placer: &mut FeaturePlacer,
    random: &mut WorldgenRandom<XoroshiroRandom>,
    place: &mut impl FnMut(
        &mut W,
        &mut FeaturePlacer,
        &mut WorldgenRandom<XoroshiroRandom>,
        FeatureIdentity,
        [i32; 3],
    ) -> Result<bool, W::Error>,
    feature: FeatureIdentity,
    seed: i64,
    index: usize,
    step: usize,
    origin: [i32; 3],
) -> Result<(), DecorationError<W::Error>> {
    random.set_feature_seed(seed, index as i32, step as i32);
    world
        .set_currently_generating(Some(feature))
        .map_err(|error| DecorationError::Feature { feature, error })?;
    place(world, placer, random, feature, origin)
        .map_err(|error| DecorationError::Feature { feature, error })?;
    Ok(())
}

/// One plan biome's step rows in the plan arena, so a biome
/// lookup resolves to a stable index instead of a hash-map
/// value the low-id table below could not point at.
#[derive(Clone, Debug)]
struct BiomeRows {
    biome: DecorationBiome,
    rows: Vec<Vec<usize>>,
    /// Bit `s` set when step `s`'s row is non-empty, for
    /// `s < 64` (vanilla has 11 steps). `decorate` ORs the
    /// present biomes' masks once during the 3x3 scan and
    /// then skips any step below 64 whose bit is clear:
    /// no present biome can dispatch there, yet the union
    /// walk still zeroed its bitset and visited every
    /// present row for such a step whenever some absent
    /// biome gave the step features. Steps at or past 64
    /// are never mask-skipped, so the mask changes no
    /// output, only which empty steps are walked.
    nonempty_steps: u64,
}

/// The [`BiomeRows::nonempty_steps`] mask for one biome's
/// rows, computed once at plan construction.
fn nonempty_step_mask(rows: &[Vec<usize>]) -> u64 {
    rows.iter()
        .take(64)
        .enumerate()
        .fold(0u64, |mask, (step, row)| {
            if row.is_empty() {
                mask
            } else {
                mask | (1u64 << step)
            }
        })
}

#[derive(Clone, Debug)]
pub struct FeatureDecorationPlan {
    /// Step-local feature indices for each biome and step, pre-resolved at
    /// plan construction so per-chunk decoration needs no `BTreeMap` lookups.
    /// Each row is sorted ascending and deduplicated (see
    /// [`normalize_rows`]): a row is a set, and the per-chunk union
    /// dispatches in ascending index order either way.
    biome_rows: Vec<BiomeRows>,
    /// Arena index by biome id; only consulted for ids at or
    /// past [`SEEN_BITSET_IDS`], which the low table cannot hold.
    biome_index: FxHashMap<DecorationBiome, usize>,
    /// Direct arena index by biome id for ids below
    /// [`SEEN_BITSET_IDS`], sized to the highest such plan id
    /// (`usize::MAX` = no plan row; an id past the end has no
    /// row either). The 3x3 scan resolved every distinct id
    /// through the hash map -- a hash and a probe per distinct
    /// palette value per decorated chunk -- although production
    /// Bedrock biome ids all sit in this range, where one array
    /// read now answers present and unknown ids alike. Ids past
    /// the bitset keep the hash lookup, so the table changes no
    /// output, only how a present row is found.
    low_biome_index: Vec<usize>,
    steps: Vec<StepFeatureData>,
    /// Whether any plan biome id is at or past
    /// [`SEEN_BITSET_IDS`]. When false (the production table:
    /// Bedrock biome ids are far below it), a scanned id past
    /// the bitset cannot be in the plan, so `decorate` skips
    /// it without the spill-set and plan hash lookups a
    /// repeat would otherwise pay per occurrence.
    has_spill_biomes: bool,
}
impl FeatureDecorationPlan {
    /// The list must preserve the generator's possible-biome encounter order.
    /// Each biome identity occurs once; feature identity is allocation identity.
    pub fn new(
        biomes: Vec<(DecorationBiome, Vec<Vec<FeatureIdentity>>)>,
    ) -> Result<Self, FeatureSortError> {
        // Move the rows out instead of cloning every biome's
        // feature lists just to hand the sort a slice.
        let (biome_ids, ordered): (Vec<_>, Vec<_>) = biomes.into_iter().unzip();
        let steps = build_features_per_step(&ordered)?;
        let mut biome_rows = Vec::with_capacity(biome_ids.len());
        let mut biome_index = FxHashMap::default();
        biome_index.reserve(biome_ids.len());
        for (biome, per_step) in biome_ids.into_iter().zip(ordered) {
            let mut resolved: Vec<Vec<usize>> = per_step
                .into_iter()
                .enumerate()
                .map(|(step, features)| {
                    let data = &steps[step];
                    features
                        .into_iter()
                        .map(|feature| {
                            data.index(feature)
                                .expect("plan owns complete biome feature lists")
                        })
                        .collect()
                })
                .collect();
            normalize_rows(&mut resolved);
            if biome_index.insert(biome, biome_rows.len()).is_some() {
                return Err(FeatureSortError::DuplicateBiome);
            }
            let nonempty_steps = nonempty_step_mask(&resolved);
            biome_rows.push(BiomeRows {
                biome,
                rows: resolved,
                nonempty_steps,
            });
        }
        Ok(Self::finish(biome_rows, biome_index, steps))
    }

    /// Build from an already-sorted per-step order: `steps` is the
    /// output of `build_features_per_step` and each biome row holds
    /// step-local indices into it. The caller that sorted owns the
    /// ordering and the reseed indices; this constructor does not
    /// re-sort or reassign identities. A mismatched hand-off
    /// (row step or index outside `steps`, or a table past the
    /// feature sort's own caps) is refused with
    /// [`FeatureSortError::WorkLimit`] instead of panicking:
    /// the rows arrive from another owner's table, so a skew
    /// between the two must surface as a plan-build error the
    /// caller can report, not crash chunk generation.
    pub fn from_sorted_steps(
        biome_steps: Vec<(DecorationBiome, Vec<Vec<usize>>)>,
        steps: Vec<StepFeatureData>,
    ) -> Result<Self, FeatureSortError> {
        if steps.len() > MAX_STEPS_PER_BIOME {
            return Err(FeatureSortError::WorkLimit);
        }
        // The step table itself must also fit the sort's cap:
        // genuine sorted output holds at most the input's
        // feature occurrences plus one per step, which
        // `check_input_limits` already bounded by `WORK_LIMIT`,
        // so this never refuses a real hand-off. Without it a
        // skewed table (e.g. one large step cloned thousands of
        // times, still under the step-count cap) was accepted
        // and every chunk then paid union scans over all of it.
        let mut remaining = WORK_LIMIT;
        for data in &steps {
            let cost = data
                .features()
                .len()
                .checked_add(1)
                .ok_or(FeatureSortError::WorkLimit)?;
            remaining = remaining
                .checked_sub(cost)
                .ok_or(FeatureSortError::WorkLimit)?;
        }
        check_input_limits(
            biome_steps.len(),
            biome_steps
                .iter()
                .map(|(_, per_step)| per_step.iter().map(Vec::len)),
        )?;
        let mut biome_rows = Vec::with_capacity(biome_steps.len());
        let mut biome_index = FxHashMap::default();
        biome_index.reserve(biome_steps.len());
        for (biome, mut per_step) in biome_steps {
            for (step, indices) in per_step.iter().enumerate() {
                let data = steps.get(step).ok_or(FeatureSortError::WorkLimit)?;
                if indices.iter().any(|&index| index >= data.features().len()) {
                    return Err(FeatureSortError::WorkLimit);
                }
            }
            normalize_rows(&mut per_step);
            if biome_index.insert(biome, biome_rows.len()).is_some() {
                return Err(FeatureSortError::DuplicateBiome);
            }
            let nonempty_steps = nonempty_step_mask(&per_step);
            biome_rows.push(BiomeRows {
                biome,
                rows: per_step,
                nonempty_steps,
            });
        }
        Ok(Self::finish(biome_rows, biome_index, steps))
    }

    /// Shared plan finalization for both constructors: derive
    /// `has_spill_biomes` and the low-id direct table from the
    /// arena, so the two construction paths can never disagree
    /// about which ids the table or the spill path answers.
    fn finish(
        biome_rows: Vec<BiomeRows>,
        biome_index: FxHashMap<DecorationBiome, usize>,
        steps: Vec<StepFeatureData>,
    ) -> Self {
        let has_spill_biomes = biome_rows
            .iter()
            .any(|entry| entry.biome.0 >= SEEN_BITSET_IDS);
        let low_len = biome_rows
            .iter()
            .map(|entry| entry.biome.0)
            .filter(|id| *id < SEEN_BITSET_IDS)
            .max()
            .map_or(0, |id| id as usize + 1);
        let mut low_biome_index = vec![usize::MAX; low_len];
        for (index, entry) in biome_rows.iter().enumerate() {
            if entry.biome.0 < SEEN_BITSET_IDS {
                low_biome_index[entry.biome.0 as usize] = index;
            }
        }
        Self {
            biome_rows,
            biome_index,
            low_biome_index,
            steps,
            has_spill_biomes,
        }
    }

    /// The plan rows for `id`, if present: one array read for
    /// ids below [`SEEN_BITSET_IDS`] (past the table's end or
    /// on a `usize::MAX` slot means no row, with no hash
    /// lookup), the hash map only for spill ids.
    fn rows_for(&self, id: DecorationBiome) -> Option<&[Vec<usize>]> {
        self.entry_for(id).map(|entry| entry.rows.as_slice())
    }

    /// The plan entry for `id`, if present, resolved exactly
    /// as [`Self::rows_for`] describes; the scan uses it so
    /// a present biome's rows and step mask come from the
    /// same single lookup.
    fn entry_for(&self, id: DecorationBiome) -> Option<&BiomeRows> {
        if id.0 < SEEN_BITSET_IDS {
            match self.low_biome_index.get(id.0 as usize) {
                Some(&index) if index != usize::MAX => Some(&self.biome_rows[index]),
                _ => None,
            }
        } else {
            self.biome_index
                .get(&id)
                .map(|&index| &self.biome_rows[index])
        }
    }

    /// The step-local index and the step vanilla mixes into
    /// `set_feature_seed(seed, index, step)`, in that order.
    pub(super) fn seed(&self, feature: FeatureIdentity) -> Option<(usize, usize)> {
        self.steps
            .iter()
            .enumerate()
            .find_map(|(step, data)| data.index(feature).map(|index| (index, step)))
    }

    /// Execute the feature branch of chunk decoration with structures disabled.
    /// The callback must place the identified root with a biome-check context.
    /// It receives one shared placer and the correctly reseeded random stream;
    /// false results are ignored. Errors stop immediately without clearing the
    /// current-feature marker. A subsequent call starts with fresh placer state.
    pub fn decorate_features<W: DecorationWorld>(
        &self,
        world: &mut W,
        chunk: ChunkPos,
        world_seed: i64,
        place: impl FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut WorldgenRandom<XoroshiroRandom>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    ) -> Result<(), DecorationError<W::Error>> {
        self.decorate(world, chunk, world_seed, 0, |_, _, _, _| Ok(()), place)
    }

    /// Like `decorate_features`, running `structures` at the start of each of
    /// `max(structure_steps, feature steps)` steps, before that step's
    /// features (vanilla applyBiomeDecoration). It receives the shared random
    /// and decoration seed; it seeds per structure itself.
    pub fn decorate<W: DecorationWorld>(
        &self,
        world: &mut W,
        chunk: ChunkPos,
        world_seed: i64,
        structure_steps: usize,
        mut structures: impl FnMut(
            &mut W,
            &mut WorldgenRandom<XoroshiroRandom>,
            i64,
            usize,
        ) -> Result<(), W::Error>,
        mut place: impl FnMut(
            &mut W,
            &mut FeaturePlacer,
            &mut WorldgenRandom<XoroshiroRandom>,
            FeatureIdentity,
            [i32; 3],
        ) -> Result<bool, W::Error>,
    ) -> Result<(), DecorationError<W::Error>> {
        // Bound unsupported work before any world query or
        // callback: an unbounded structure-step count would
        // loop the structures callback forever, and
        // ChunkPos.rangeClosed overflows into a huge reversed
        // traversal at the extreme i32 chunk coordinates.
        if structure_steps > MAX_STRUCTURE_STEPS
            || [chunk.x, chunk.z]
                .iter()
                .any(|v| *v == i32::MIN || *v == i32::MAX)
        {
            return Err(DecorationError::WorkLimit);
        }
        // Block-space origin; checked, so an absurd chunk or
        // section coordinate refuses instead of wrapping the
        // origin onto a different chunk (Bedrock chunk
        // coordinates stay far inside this range). Both
        // horizontal checks run before the `min_section_y`
        // query: x already refused query-free, but z was
        // checked after it, so an absurd z still queried the
        // world before the same `WorkLimit` refusal.
        let origin_x = chunk.x.checked_mul(16).ok_or(DecorationError::WorkLimit)?;
        let origin_z = chunk.z.checked_mul(16).ok_or(DecorationError::WorkLimit)?;
        let origin = [
            origin_x,
            world
                .min_section_y()
                .map_err(DecorationError::World)?
                .checked_mul(16)
                .ok_or(DecorationError::WorkLimit)?,
            origin_z,
        ];
        let mut random = WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = random.set_decoration_seed(world_seed, origin[0], origin[2]);
        // Present-biome rows on the stack in the common case:
        // a 3x3 scan rarely meets more than a handful of
        // distinct biomes, and a `Vec::with_capacity` here paid
        // one heap allocation for every decorated chunk even
        // when a single biome was present. Past the stack rows
        // the spill `Vec` keeps encounter order, so the union
        // below sees exactly the same rows in the same order
        // either way; it stays allocation-free until then.
        let mut present_stack: [Option<&[Vec<usize>]>; 16] = [None; 16];
        let mut present_len = 0usize;
        // OR of the present biomes' step masks, gathered in
        // the same scan pass that collects their rows.
        let mut present_steps = 0u64;
        let mut present_spill: Vec<&[Vec<usize>]> = Vec::new();
        let mut seen = [0u64; (SEEN_BITSET_IDS / 64) as usize];
        let mut seen_spill: FxHashMap<DecorationBiome, ()> = FxHashMap::default();
        for z in chunk.z - 1..=chunk.z + 1 {
            for x in chunk.x - 1..=chunk.x + 1 {
                let values = world
                    .chunk_biomes(ChunkPos::new(x, z))
                    .map_err(DecorationError::World)?;
                if values.len() > 65536 {
                    return Err(DecorationError::WorkLimit);
                }
                for id in values {
                    let word = id.0 as usize / 64;
                    // `spilled`: id past the bitset, not yet
                    // remembered. It is remembered below only
                    // if present in the plan, or while the
                    // spill is under `SEEN_SPILL_LIMIT`.
                    let spilled = if let Some(bits) = seen.get_mut(word) {
                        let mask = 1u64 << (id.0 % 64);
                        if *bits & mask != 0 {
                            continue;
                        }
                        *bits |= mask;
                        false
                    } else if !self.has_spill_biomes {
                        // No plan biome is past the bitset, so
                        // this id selects nothing; skipping it
                        // here avoids a spill-set lookup, a plan
                        // lookup, and spill growth for every
                        // occurrence of an id that can never
                        // dispatch. Output is unchanged.
                        continue;
                    } else if seen_spill.get(&id).is_some() {
                        continue;
                    } else {
                        true
                    };
                    if let Some(entry) = self.entry_for(id) {
                        if spilled {
                            let _ = seen_spill.insert(id, ());
                        }
                        present_steps |= entry.nonempty_steps;
                        if present_len < present_stack.len() {
                            present_stack[present_len] = Some(&entry.rows);
                        } else {
                            present_spill.push(&entry.rows);
                        }
                        present_len += 1;
                    } else if spilled && seen_spill.len() < SEEN_SPILL_LIMIT {
                        let _ = seen_spill.insert(id, ());
                    }
                }
            }
        }
        let mut placer = FeaturePlacer::new();
        let mut selected_bits: Vec<u64> = Vec::new();
        for step in 0..structure_steps.max(self.steps.len()) {
            structures(world, &mut random, seed, step).map_err(DecorationError::World)?;
            let Some(data) = self.steps.get(step) else {
                continue;
            };
            let features = data.features();
            if features.is_empty() {
                // Most of the vanilla eleven steps carry no
                // feature in the production table; an empty
                // step dispatches nothing, so skip walking
                // every present biome to build an empty union.
                // The structures callback above already ran.
                continue;
            }
            // No present biome is in the plan: nothing can
            // dispatch this step, so skip building an empty
            // union. The structures callback above already ran.
            if present_len == 0 {
                continue;
            }
            // No present biome has a feature in this step
            // (its features belong to absent biomes), so the
            // direct/merge/union walks below would dispatch
            // nothing; skip them. The structures callback
            // above already ran. Steps at or past the mask
            // width are never skipped this way.
            if step < 64 && present_steps & (1u64 << step) == 0 {
                continue;
            }
            // One present biome (the common interior-chunk
            // case): its row was sorted and deduplicated at
            // plan construction, so walking it directly is
            // exactly the union below -- same indices, same
            // ascending order, dispatched once -- without
            // zeroing a bitset, setting every bit, and
            // scanning the words back per step.
            if present_len == 1 {
                if let Some(indices) = present_stack[0].and_then(|rows| rows.get(step)) {
                    for &index in indices {
                        dispatch_one(
                            world,
                            &mut placer,
                            &mut random,
                            &mut place,
                            features[index],
                            seed,
                            index,
                            step,
                            origin,
                        )?;
                    }
                }
                continue;
            }
            // Two present biomes (the common border case: the
            // 3x3 scan meets a neighbour biome even when the
            // centre chunk is uniform): both rows are sorted
            // and deduplicated, so a merge walk dispatches
            // exactly the union below -- same indices, same
            // ascending order, shared indices once -- without
            // zeroing a bitset, setting every bit, and
            // scanning the words back per step. Selection had
            // no side effects and the rows cannot change
            // during the call (the plan is borrowed shared and
            // the callback never sees it), so dispatching
            // during the merge keeps reseeding, marker, and
            // error-stop behavior identical. A row shorter
            // than the step count reads as empty, as in the
            // union walk.
            if present_len == 2 {
                let mut a = present_stack[0]
                    .and_then(|rows| rows.get(step))
                    .map_or(&[][..], Vec::as_slice);
                let mut b = present_stack[1]
                    .and_then(|rows| rows.get(step))
                    .map_or(&[][..], Vec::as_slice);
                loop {
                    let index = match (a.first(), b.first()) {
                        (Some(&x), Some(&y)) if x < y => {
                            a = &a[1..];
                            x
                        }
                        (Some(&x), Some(&y)) if x > y => {
                            b = &b[1..];
                            y
                        }
                        (Some(&x), Some(_)) => {
                            a = &a[1..];
                            b = &b[1..];
                            x
                        }
                        (Some(&x), None) => {
                            a = &a[1..];
                            x
                        }
                        (None, Some(&y)) => {
                            b = &b[1..];
                            y
                        }
                        (None, None) => break,
                    };
                    dispatch_one(
                        world,
                        &mut placer,
                        &mut random,
                        &mut place,
                        features[index],
                        seed,
                        index,
                        step,
                        origin,
                    )?;
                }
                continue;
            }
            // Union of the present biomes' step-local indices,
            // ascending, as a bitset: on the stack while the
            // step is small, in a buffer reused across steps
            // past that (a fresh ordered set per chunk paid a
            // node allocation and a tree walk per index).
            // Dispatch walks the set bits directly instead of
            // first materializing the selected indices into a
            // per-chunk `Vec`: building that list had no side
            // effects, so fusing selection and dispatch keeps
            // the order, reseeding, marker, and error-stop
            // behavior identical while dropping one heap
            // allocation (and a push per feature) from every
            // decorated chunk. `dispatch_one` remains the
            // single reseed/marker/place owner.
            let mut stack_bits = [0u64; 8];
            let words: &mut [u64] = if features.len() <= 512 {
                &mut stack_bits[..features.len().div_ceil(64)]
            } else {
                selected_bits.clear();
                selected_bits.resize(features.len().div_ceil(64), 0);
                &mut selected_bits
            };
            for biome_steps in present_stack[..present_len.min(present_stack.len())]
                .iter()
                .copied()
                .flatten()
                .chain(present_spill.iter().copied())
            {
                if let Some(indices) = biome_steps.get(step) {
                    for &index in indices {
                        words[index / 64] |= 1u64 << (index % 64);
                    }
                }
            }
            for (word_idx, &word) in words.iter().enumerate() {
                let mut w = word;
                while w != 0 {
                    let bit = w.trailing_zeros() as usize;
                    w &= w - 1;
                    let index = word_idx * 64 + bit;
                    dispatch_one(
                        world,
                        &mut placer,
                        &mut random,
                        &mut place,
                        features[index],
                        seed,
                        index,
                        step,
                        origin,
                    )?;
                }
            }
        }
        world
            .set_currently_generating(None)
            .map_err(DecorationError::World)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct World {
        queries: usize,
        markers: Vec<Option<FeatureIdentity>>,
        biomes: Vec<DecorationBiome>,
    }
    impl DecorationWorld for World {
        type Error = String;
        fn min_section_y(&mut self) -> Result<i32, String> {
            self.queries += 1;
            Ok(-4)
        }
        fn chunk_biomes(
            &mut self,
            _chunk: ChunkPos,
        ) -> Result<Vec<DecorationBiome>, String> {
            self.queries += 1;
            if self.biomes.is_empty() {
                Ok(vec![DecorationBiome(1), DecorationBiome(1), DecorationBiome(99)])
            } else {
                Ok(self.biomes.clone())
            }
        }
        fn set_currently_generating(
            &mut self,
            feature: Option<FeatureIdentity>,
        ) -> Result<(), String> {
            self.markers.push(feature);
            Ok(())
        }
    }

    fn plan() -> FeatureDecorationPlan {
        // Step 8/9 shape like production: empty steps, then
        // bodies; the second biome repeats a feature so the
        // union must dispatch it once.
        let mut steps = vec![Vec::new(); 11];
        steps[8] = vec![FeatureIdentity(10), FeatureIdentity(11)];
        steps[9] = vec![FeatureIdentity(12)];
        FeatureDecorationPlan::new(vec![
            (DecorationBiome(1), steps.clone()),
            (DecorationBiome(2), steps),
        ])
        .expect("plan builds")
    }

    #[test]
    fn bedrock_origin_and_union_dispatch_once_in_step_order() {
        let mut world = World::default();
        let mut placed = Vec::new();
        plan()
            .decorate_features(&mut world, ChunkPos::new(3, -2), 42, |_, _, _, f, origin| {
                assert_eq!(origin, [48, -64, -32]);
                placed.push(f);
                Ok::<bool, String>(true)
            })
            .expect("decorate");
        assert_eq!(
            placed,
            vec![FeatureIdentity(10), FeatureIdentity(11), FeatureIdentity(12)]
        );
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn large_step_union_dispatches_once_ascending() {
        // Past the 512-feature stack bitset: the reused-buffer
        // union must still dispatch each feature once, in
        // step-local index order, across the present biomes.
        // Three present biomes keep this on the union path;
        // two would take the merge walk instead.
        let features: Vec<FeatureIdentity> = (0..600).map(FeatureIdentity).collect();
        let evens: Vec<FeatureIdentity> = features.iter().step_by(2).copied().collect();
        let plan = FeatureDecorationPlan::new(vec![
            (DecorationBiome(1), vec![features.clone()]),
            (DecorationBiome(2), vec![evens.clone()]),
            (DecorationBiome(3), vec![evens]),
        ])
        .expect("plan builds");
        let mut world = World {
            biomes: vec![DecorationBiome(1), DecorationBiome(2), DecorationBiome(3)],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(placed, features);
    }

    #[test]
    fn sparse_stack_bitset_dispatches_across_word_boundaries_once() {
        // Regression for dispatching straight from the union
        // bitset (no materialized selected list): a sparse
        // subset straddling 64-bit word boundaries, repeated
        // by the other present biomes, must still dispatch
        // each feature exactly once in ascending step-local
        // index order, including the last index of the
        // 512-wide stack bitset. Three present biomes keep
        // this on the union path; two would merge instead.
        let features: Vec<FeatureIdentity> = (0..512).map(FeatureIdentity).collect();
        // Ascending, as the full biome's chain requires: a
        // descending repeat would be an ordering cycle.
        let sparse = vec![
            FeatureIdentity(0),
            FeatureIdentity(63),
            FeatureIdentity(64),
            FeatureIdentity(128),
            FeatureIdentity(511),
        ];
        let plan = FeatureDecorationPlan::new(vec![
            (DecorationBiome(1), vec![features]),
            (DecorationBiome(2), vec![sparse.clone()]),
            (DecorationBiome(3), vec![sparse.clone()]),
            (DecorationBiome(4), vec![sparse]),
        ])
        .expect("plan builds");
        let mut world = World {
            biomes: vec![DecorationBiome(2), DecorationBiome(3), DecorationBiome(4)],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(
            placed,
            vec![
                FeatureIdentity(0),
                FeatureIdentity(63),
                FeatureIdentity(64),
                FeatureIdentity(128),
                FeatureIdentity(511),
            ]
        );
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn two_present_biomes_merge_dispatch_once_ascending_and_stop_on_error() {
        // Regression for the two-present-biome merge walk:
        // interleaved rows with shared indices must dispatch
        // exactly the union -- each feature once, ascending --
        // a biome row shorter than the step count reads as
        // empty for the later step, and a placement error
        // stops the merge at the same feature, with the same
        // marker left set, as the union walk did.
        let steps = FeatureDecorationPlan::new(vec![(
            DecorationBiome(1),
            vec![
                (0..11).map(FeatureIdentity).collect(),
                vec![FeatureIdentity(20)],
            ],
        )])
        .expect("plan builds")
        .steps;
        let plan = FeatureDecorationPlan::from_sorted_steps(
            vec![
                (DecorationBiome(1), vec![vec![0, 2, 5, 9], vec![0]]),
                (DecorationBiome(2), vec![vec![1, 2, 3, 9, 10]]),
            ],
            steps,
        )
        .expect("plan builds");

        let mut world = World {
            biomes: vec![DecorationBiome(1), DecorationBiome(2)],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(
            placed,
            vec![
                FeatureIdentity(0),
                FeatureIdentity(1),
                FeatureIdentity(2),
                FeatureIdentity(3),
                FeatureIdentity(5),
                FeatureIdentity(9),
                FeatureIdentity(10),
                FeatureIdentity(20),
            ]
        );
        assert_eq!(world.markers.last(), Some(&None));

        let mut world = World {
            biomes: vec![DecorationBiome(1), DecorationBiome(2)],
            ..World::default()
        };
        let mut placed = Vec::new();
        let result = plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            if f == FeatureIdentity(5) {
                return Err::<bool, String>("boom".to_string());
            }
            placed.push(f);
            Ok::<bool, String>(true)
        });
        assert!(matches!(
            result,
            Err(DecorationError::Feature {
                feature: FeatureIdentity(5),
                error,
            }) if error == "boom"
        ));
        assert_eq!(
            placed,
            vec![
                FeatureIdentity(0),
                FeatureIdentity(1),
                FeatureIdentity(2),
                FeatureIdentity(3),
            ]
        );
        assert_eq!(world.markers.last(), Some(&Some(FeatureIdentity(5))));
    }

    #[test]
    fn present_biomes_past_stack_rows_dispatch_union_once() {
        // Regression for the stack-resident present list: more
        // distinct present biomes than stack rows must spill
        // without dropping rows -- the last biomes' features
        // exist only in spilled rows -- and a feature shared
        // by a stack-row biome and a spilled biome still
        // dispatches exactly once.
        let shared = FeatureIdentity(1000);
        let biomes: Vec<_> = (0..20u32)
            .map(|i| {
                let mut features = vec![FeatureIdentity(i)];
                if i == 0 || i == 19 {
                    features.push(shared);
                }
                (DecorationBiome(i + 1), vec![features])
            })
            .collect();
        let plan = FeatureDecorationPlan::new(biomes).expect("plan builds");
        let mut world = World {
            biomes: (1..=20u32).map(DecorationBiome).collect(),
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        placed.sort_unstable();
        let mut expected: Vec<FeatureIdentity> = (0..20u32).map(FeatureIdentity).collect();
        expected.push(shared);
        assert_eq!(placed, expected);
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn single_present_biome_row_normalized_and_dispatched_once_ascending() {
        // Regression for construction-time row normalization
        // plus the single-present-biome direct walk: a row
        // handed over unsorted with duplicates (sorted-steps
        // path) and a biome listing one feature twice (new
        // path) must both store the sorted, deduplicated set,
        // and the direct walk must dispatch exactly what the
        // union bitset did -- each feature once, ascending.
        let steps = FeatureDecorationPlan::new(vec![(
            DecorationBiome(1),
            vec![vec![
                FeatureIdentity(10),
                FeatureIdentity(11),
                FeatureIdentity(12),
            ]],
        )])
        .expect("plan builds")
        .steps;
        let plan = FeatureDecorationPlan::from_sorted_steps(
            vec![(DecorationBiome(1), vec![vec![2, 0, 2, 1, 0]])],
            steps,
        )
        .expect("plan builds");
        assert_eq!(
            plan.rows_for(DecorationBiome(1)).expect("row")[0],
            vec![0, 1, 2]
        );

        let repeated = FeatureDecorationPlan::new(vec![(
            DecorationBiome(1),
            vec![vec![
                FeatureIdentity(10),
                FeatureIdentity(10),
                FeatureIdentity(11),
            ]],
        )])
        .expect("plan builds");
        assert_eq!(
            repeated.rows_for(DecorationBiome(1)).expect("row")[0],
            vec![0, 1]
        );

        let mut world = World {
            biomes: vec![DecorationBiome(1)],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(
            placed,
            vec![FeatureIdentity(10), FeatureIdentity(11), FeatureIdentity(12)]
        );
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn oversized_structure_steps_refused_before_any_query() {
        let mut world = World::default();
        let result = plan().decorate(
            &mut world,
            ChunkPos::new(0, 0),
            1,
            MAX_STRUCTURE_STEPS + 1,
            |_, _, _, _| Ok::<(), String>(()),
            |_, _, _, _, _| Ok::<bool, String>(true),
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
        assert_eq!(world.queries, 0);
        assert!(world.markers.is_empty());
    }

    #[test]
    fn mismatched_sorted_handoff_refused_not_panicked() {
        let steps = plan().steps;
        // Row step past the sorted steps.
        let mut rows = vec![Vec::new(); steps.len() + 1];
        rows[steps.len()] = vec![0];
        assert_eq!(
            FeatureDecorationPlan::from_sorted_steps(
                vec![(DecorationBiome(1), rows)],
                steps.clone(),
            )
            .unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // Index past the step's features.
        let mut rows = vec![Vec::new(); steps.len()];
        rows[8] = vec![steps[8].features().len()];
        assert_eq!(
            FeatureDecorationPlan::from_sorted_steps(
                vec![(DecorationBiome(1), rows)],
                steps.clone(),
            )
            .unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // More steps than the feature sort would ever produce.
        let oversized = vec![steps[0].clone(); MAX_STEPS_PER_BIOME + 1];
        assert_eq!(
            FeatureDecorationPlan::from_sorted_steps(Vec::new(), oversized).unwrap_err(),
            FeatureSortError::WorkLimit
        );
        // The matching hand-off still builds.
        let mut rows = vec![Vec::new(); steps.len()];
        rows[8] = vec![0, 1];
        rows[9] = vec![0];
        assert!(
            FeatureDecorationPlan::from_sorted_steps(vec![(DecorationBiome(1), rows)], steps)
                .is_ok()
        );
    }

    #[test]
    fn sorted_handoff_past_feature_cap_refused() {
        // One large step cloned past WORK_LIMIT total features
        // stays under the step-count cap, so only the table-size
        // check can refuse it; genuine sorted output can never
        // exceed the cap its input was checked against.
        let features: Vec<FeatureIdentity> = (0..8192).map(FeatureIdentity).collect();
        let step = FeatureDecorationPlan::new(vec![(DecorationBiome(1), vec![features])])
            .expect("plan builds")
            .steps
            .into_iter()
            .next()
            .expect("one step");
        let clones = WORK_LIMIT / (step.features().len() + 1) + 1;
        assert!(clones <= MAX_STEPS_PER_BIOME);
        assert_eq!(
            FeatureDecorationPlan::from_sorted_steps(Vec::new(), vec![step; clones])
                .unwrap_err(),
            FeatureSortError::WorkLimit
        );
    }

    #[test]
    fn overflowing_chunk_z_refused_before_any_query() {
        // Regression: origin x was checked before the
        // `min_section_y` query but z after it, so an absurd
        // z queried the world once before the `WorkLimit`
        // refusal the guard above promises query-free.
        let mut world = World::default();
        let result = plan().decorate_features(
            &mut world,
            ChunkPos::new(0, i32::MAX / 16 + 1),
            1,
            |_, _, _, _, _| Ok::<bool, String>(true),
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
        assert_eq!(world.queries, 0);
        assert!(world.markers.is_empty());
    }

    #[test]
    fn high_biome_ids_past_spill_limit_dispatch_present_once() {
        // Regression for the bounded seen spill: more
        // distinct unknown ids past the bitset than
        // `SEEN_SPILL_LIMIT` must neither grow the spill
        // without bound nor lose the present high biomes
        // listed after them; the test world repeats the
        // same list for all 9 scanned chunks, and each
        // present feature still dispatches exactly once.
        let plan = FeatureDecorationPlan::new(vec![
            (DecorationBiome(9000), vec![vec![FeatureIdentity(10)]]),
            (DecorationBiome(9001), vec![vec![FeatureIdentity(11)]]),
        ])
        .expect("plan builds");
        let mut biomes: Vec<DecorationBiome> = (0..SEEN_SPILL_LIMIT as u32 + 500)
            .map(|i| DecorationBiome(100_000 + i))
            .collect();
        biomes.push(DecorationBiome(9000));
        biomes.push(DecorationBiome(9001));
        let mut world = World {
            biomes,
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(placed, vec![FeatureIdentity(10), FeatureIdentity(11)]);
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn high_unknown_ids_without_high_plan_biomes_dispatch_low_once() {
        // Regression for the `has_spill_biomes` fast skip: a
        // plan whose biomes are all below the seen bitset
        // must still dispatch its present low biome exactly
        // once when the scan is flooded with distinct ids
        // past the bitset (repeated for all 9 chunks by the
        // test world), and both constructors must set the
        // flag from their own biome table -- a flag wrongly
        // clear on a high plan would drop its present biome,
        // which `high_biome_ids_past_spill_limit_*` covers.
        let plan = FeatureDecorationPlan::new(vec![(
            DecorationBiome(1),
            vec![vec![FeatureIdentity(10)]],
        )])
        .expect("plan builds");
        assert!(!plan.has_spill_biomes);
        let sorted = FeatureDecorationPlan::from_sorted_steps(
            vec![(DecorationBiome(SEEN_BITSET_IDS), vec![vec![0]])],
            plan.steps.clone(),
        )
        .expect("plan builds");
        assert!(sorted.has_spill_biomes);

        let mut biomes: Vec<DecorationBiome> = (0..SEEN_SPILL_LIMIT as u32 + 500)
            .map(|i| DecorationBiome(100_000 + i))
            .collect();
        biomes.push(DecorationBiome(1));
        let mut world = World {
            biomes,
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        assert_eq!(placed, vec![FeatureIdentity(10)]);
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn seen_bitset_boundary_ids_dispatch_present_once() {
        // Regression for shrinking the seen bitset from
        // 8192 ids (128 stack words zeroed per decorated
        // chunk) to 1024 ids (16 words): the last bitset id
        // and the first spill id must both dispatch exactly
        // once when present, unknown ids at and past the
        // boundary must select nothing, and a plan with no
        // spill biome must fast-skip the boundary id
        // instead of remembering it. The test world repeats
        // the same list for all 9 scanned chunks.
        assert_eq!(SEEN_BITSET_IDS, 1024);
        let plan = FeatureDecorationPlan::new(vec![
            (
                DecorationBiome(SEEN_BITSET_IDS - 1),
                vec![vec![FeatureIdentity(10)]],
            ),
            (
                DecorationBiome(SEEN_BITSET_IDS),
                vec![vec![FeatureIdentity(11)]],
            ),
        ])
        .expect("plan builds");
        assert!(plan.has_spill_biomes);
        let mut world = World {
            biomes: vec![
                DecorationBiome(SEEN_BITSET_IDS),
                DecorationBiome(SEEN_BITSET_IDS + 1),
                DecorationBiome(SEEN_BITSET_IDS - 1),
                DecorationBiome(SEEN_BITSET_IDS),
                DecorationBiome(SEEN_BITSET_IDS - 1),
                DecorationBiome(5000),
            ],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        placed.sort_unstable();
        assert_eq!(placed, vec![FeatureIdentity(10), FeatureIdentity(11)]);
        assert_eq!(world.markers.last(), Some(&None));

        let low_only = FeatureDecorationPlan::new(vec![(
            DecorationBiome(SEEN_BITSET_IDS - 1),
            vec![vec![FeatureIdentity(10)]],
        )])
        .expect("plan builds");
        assert!(!low_only.has_spill_biomes);
        let mut world = World {
            biomes: vec![
                DecorationBiome(SEEN_BITSET_IDS),
                DecorationBiome(SEEN_BITSET_IDS - 1),
                DecorationBiome(SEEN_BITSET_IDS),
                DecorationBiome(SEEN_BITSET_IDS - 1),
            ],
            ..World::default()
        };
        let mut placed = Vec::new();
        low_only
            .decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
                placed.push(f);
                Ok::<bool, String>(true)
            })
            .expect("decorate");
        assert_eq!(placed, vec![FeatureIdentity(10)]);
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn low_id_direct_table_resolves_present_and_unknown_ids() {
        // Regression for the low-id direct table replacing the
        // per-distinct-id hash lookup in the 3x3 scan: present
        // ids at both table ends (0 and the last bitset id),
        // unknown low ids inside and past the table, and a
        // present spill id answered by the hash map must all
        // resolve exactly as the hash map did, in both
        // constructors, and dispatch once each. The test world
        // repeats the same list for all 9 scanned chunks.
        let plan = FeatureDecorationPlan::new(vec![
            (DecorationBiome(0), vec![vec![FeatureIdentity(10)]]),
            (DecorationBiome(5), vec![vec![FeatureIdentity(11)]]),
            (
                DecorationBiome(SEEN_BITSET_IDS - 1),
                vec![vec![FeatureIdentity(12)]],
            ),
            (
                DecorationBiome(SEEN_BITSET_IDS),
                vec![vec![FeatureIdentity(13)]],
            ),
        ])
        .expect("plan builds");
        assert_eq!(plan.low_biome_index.len(), SEEN_BITSET_IDS as usize);
        assert!(plan.rows_for(DecorationBiome(0)).is_some());
        assert!(plan.rows_for(DecorationBiome(5)).is_some());
        assert!(plan.rows_for(DecorationBiome(SEEN_BITSET_IDS - 1)).is_some());
        assert!(plan.rows_for(DecorationBiome(SEEN_BITSET_IDS)).is_some());
        assert!(plan.rows_for(DecorationBiome(1)).is_none());
        assert!(plan.rows_for(DecorationBiome(6)).is_none());
        assert!(plan.rows_for(DecorationBiome(SEEN_BITSET_IDS - 2)).is_none());
        assert!(plan.rows_for(DecorationBiome(SEEN_BITSET_IDS + 1)).is_none());

        // The sorted-steps constructor sizes the table to its
        // own highest low id, so a low id past that end is
        // absent without a hash lookup, and its spill biome
        // still resolves through the map.
        let sorted = FeatureDecorationPlan::from_sorted_steps(
            vec![
                (DecorationBiome(3), vec![vec![0]]),
                (DecorationBiome(2000), vec![vec![1]]),
            ],
            plan.steps.clone(),
        )
        .expect("plan builds");
        assert_eq!(sorted.low_biome_index.len(), 4);
        assert!(sorted.rows_for(DecorationBiome(3)).is_some());
        assert!(sorted.rows_for(DecorationBiome(4)).is_none());
        assert!(sorted.rows_for(DecorationBiome(2000)).is_some());
        assert!(sorted.rows_for(DecorationBiome(2001)).is_none());

        let mut world = World {
            biomes: vec![
                DecorationBiome(6),
                DecorationBiome(SEEN_BITSET_IDS),
                DecorationBiome(0),
                DecorationBiome(1),
                DecorationBiome(5),
                DecorationBiome(SEEN_BITSET_IDS - 1),
                DecorationBiome(SEEN_BITSET_IDS + 1),
                DecorationBiome(5),
                DecorationBiome(0),
            ],
            ..World::default()
        };
        let mut placed = Vec::new();
        plan.decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
            placed.push(f);
            Ok::<bool, String>(true)
        })
        .expect("decorate");
        placed.sort_unstable();
        assert_eq!(
            placed,
            vec![
                FeatureIdentity(10),
                FeatureIdentity(11),
                FeatureIdentity(12),
                FeatureIdentity(13),
            ]
        );
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn present_step_mask_skips_absent_only_steps_but_not_past_mask() {
        // Regression for the present-biome step mask: three
        // present biomes (union path) carry features only in
        // step 0 while an absent biome gives step 1 its
        // feature, so step 1 must dispatch nothing yet the
        // structures callback still runs for it; and a
        // feature at a step past the 64-bit mask must still
        // dispatch, never mask-skipped. The test world
        // repeats the same list for all 9 scanned chunks.
        let plan = FeatureDecorationPlan::new(vec![
            (
                DecorationBiome(1),
                vec![vec![FeatureIdentity(10)], Vec::new()],
            ),
            (
                DecorationBiome(2),
                vec![vec![FeatureIdentity(10), FeatureIdentity(11)], Vec::new()],
            ),
            (
                DecorationBiome(3),
                vec![vec![FeatureIdentity(12)], Vec::new()],
            ),
            (
                DecorationBiome(4),
                vec![Vec::new(), vec![FeatureIdentity(13)]],
            ),
        ])
        .expect("plan builds");
        assert_eq!(plan.biome_rows[0].nonempty_steps, 0b01);
        assert_eq!(plan.biome_rows[3].nonempty_steps, 0b10);

        let mut world = World {
            biomes: vec![DecorationBiome(1), DecorationBiome(2), DecorationBiome(3)],
            ..World::default()
        };
        let mut structure_steps = Vec::new();
        let mut placed = Vec::new();
        plan.decorate(
            &mut world,
            ChunkPos::new(0, 0),
            7,
            0,
            |_, _, _, step| {
                structure_steps.push(step);
                Ok::<(), String>(())
            },
            |_, _, _, f, _| {
                placed.push(f);
                Ok::<bool, String>(true)
            },
        )
        .expect("decorate");
        assert_eq!(structure_steps, vec![0, 1]);
        assert_eq!(
            placed,
            vec![FeatureIdentity(10), FeatureIdentity(11), FeatureIdentity(12)]
        );
        assert_eq!(world.markers.last(), Some(&None));

        let mut steps = vec![Vec::new(); 70];
        steps[69] = vec![FeatureIdentity(77)];
        let past_mask =
            FeatureDecorationPlan::new(vec![(DecorationBiome(1), steps)]).expect("plan builds");
        assert_eq!(past_mask.biome_rows[0].nonempty_steps, 0);
        let mut world = World {
            biomes: vec![DecorationBiome(1)],
            ..World::default()
        };
        let mut placed = Vec::new();
        past_mask
            .decorate_features(&mut world, ChunkPos::new(0, 0), 7, |_, _, _, f, _| {
                placed.push(f);
                Ok::<bool, String>(true)
            })
            .expect("decorate");
        assert_eq!(placed, vec![FeatureIdentity(77)]);
        assert_eq!(world.markers.last(), Some(&None));
    }

    #[test]
    fn extreme_chunk_refused_before_any_query() {
        let mut world = World::default();
        let result = plan().decorate_features(
            &mut world,
            ChunkPos::new(i32::MAX, 0),
            1,
            |_, _, _, _, _| Ok::<bool, String>(true),
        );
        assert!(matches!(result, Err(DecorationError::WorkLimit)));
        assert_eq!(world.queries, 0);
    }
}
