//! Packed-ice seeding and 200 ordered blue-ice growth attempts.
//!
//! Horizon copy (`BlueIceFeature.place`: sea-level gate, water at/below,
//! packed-ice neighbour with down excluded, origin write, then 200 ordered
//! growth attempts) with one Bedrock harmonization in [`BlueIceFeature::new`]:
//! Bedrock splits water into `minecraft:water` and `minecraft:flowing_water`
//! where Java has the single `minecraft:water` block, so the water set is
//! the union of both spellings when the registry carries the flowing form
//! (a Java-shaped registry without it still binds). Without the union a
//! flowing-water origin failed the seeding gate and flowing cells were not
//! replaceable growth targets, unlike the live Bedrock classifier.
//!
//! Every probe `place` makes lands in one small volume around the origin
//! (growth targets at `dx,dz in -2..=2`, `dy in -5..=4`, plus their six
//! neighbours), yet the 200 attempts re-probe the same cells again and
//! again — up to ~1,400 probes into at most 588 distinct cells. Growth
//! only ever asks two questions of a cell (replaceable target? blue-ice
//! neighbour?), so [`LocalCells`] caches those two membership bits per
//! cell instead of its state: each cell is read through `world.block`
//! and classified against the membership sets at most once per call,
//! where caching the state still paid a binary search on every one of
//! the ~1,400 probes. Four 588-bit sets (320 bytes) also replace the
//! 588 cached states plus their known-set (2,432 bytes), so building
//! the cache zeroes about an eighth as much. That is exact under the vanilla
//! flag-2 write used here (no neighbour updates, so nothing else in
//! the volume changes behind the cache, and this feature's own accepted
//! writes fold their precomputed bits in); a rejected write
//! (`Ok(false)`) leaves the cached bits in place, matching a fresh
//! re-read. The cache is only built once the seeding gates pass — most
//! attempts reject there and would otherwise pay to zero it for
//! nothing — with the gate probes folded in, so seeding still reads
//! each cell once.
//!
//! Cells on the cache border (`|dx| = 3`, `|dz| = 3`, `dy = -6` or
//! `dy = 5`) are only ever neighbours, never growth targets, so their
//! first probe skips the replaceable binary search entirely; the
//! cached replaceable bit there is a placeholder no target query can
//! reach. That is 338 of the 588 cells whose replaceable answer was
//! previously computed and then never read.
//!
//! A replaceable target whose six neighbours held no blue ice is
//! remembered in the fourth bitset (`dead`): a repeat attempt on it
//! answers with one bit test instead of re-probing all six neighbours
//! through `classify`. That stays exact because a neighbour's blue bit
//! can only change through this feature's own accepted writes, and
//! every accepted growth write clears the dead bits of its six
//! neighbours, so a target that gains a blue neighbour is rescanned
//! on its next attempt. A rejected write clears nothing and marks
//! nothing dead, matching a fresh rescan. A non-replaceable target
//! is marked dead too: only a write to the cell itself could make
//! it replaceable, and a growth write to it would first have to
//! pass the replaceable check it just failed, so repeat attempts on
//! it (already-written blue cells included) are no-ops until a
//! neighbour write clears the bit and it rechecks once. Repeat
//! attempts on a dead target answer from that one bit test alone,
//! before classifying: its bits cannot change while dead (only a
//! write to the cell itself could change them, and the dead skip
//! prevents exactly that; neighbour writes clear the bit instead),
//! and the cell is already known, so the classify that used to run
//! first could neither read nor fail. The world position of an
//! attempt is likewise only computed once a blue neighbour is
//! found and a write is actually issued, not for every one of the
//! 200 attempts. Neighbour
//! scans likewise derive each neighbour's cache index by stride
//! (±1/±7/±49) from the target index instead of re-running the
//! wrapping bounds test per neighbour, falling back to the delta
//! index outside the growth-target box so a widened attempt
//! geometry stays exact instead of wrapping a row. A neighbour
//! already in the cache answers its blue bit directly, without
//! building its delta or loading the replaceable bit the scan
//! never reads; only an unknown neighbour pays for the delta and
//! the classifying read. An accepted write whose output is not
//! itself replaceable (the normal registry) also marks its own
//! cell dead at once, instead of letting the first repeat attempt
//! on it re-run the classify just to learn that and mark it then:
//! the same non-replaceable argument above makes the skip exact,
//! and a neighbour write still clears the bit for one recheck.
//!
//! Membership sets are frozen as sorted `Arc<[BlockStateId]>` slices:
//! classifying a cell binary-searches them over one contiguous slice
//! instead of chasing `BTreeSet` nodes, and cloning the feature is
//! four refcount bumps instead of a deep `replaceable` copy.
//!
//! Caller: `feature_graph` decodes `minecraft:blue_ice` into this feature
//! and dispatches `place`. Honest limit: the production Bedrock chunk path
//! still stamps blue ice through the `src/live48/blue_ice.rs` duplicate
//! (`Gen::place_blue_ice` in `src/worldgen.rs`); deleting that duplicate and
//! routing chunk generation through this owner is integrator work outside
//! this sole file, so this module is not claimed completely fully live.
use super::{
    DecodeError,
    block_feature::FeatureBlockBindings,
    block_predicate::PredicateBlockResolver,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::Direction,
    random::{InvalidBound, RandomSource},
};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct BlueIceFeature {
    water: Arc<[BlockStateId]>,
    packed: Arc<[BlockStateId]>,
    blue: Arc<[BlockStateId]>,
    replaceable: Arc<[BlockStateId]>,
    output: BlockStateId,
}
#[derive(Debug)]
pub enum BlueIceError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
}
impl<E: std::fmt::Display> std::fmt::Display for BlueIceError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlueIceError<E> {}
impl BlueIceFeature {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let mut water_ids: Vec<_> = bindings
            .predicate_block_set(r#""minecraft:water""#)?
            .iter()
            .copied()
            .collect();
        // Bedrock harmonization: flowing water is its own block id there,
        // the same water Java spells `minecraft:water`. Optional so a
        // Java-shaped registry without the flowing form still binds.
        if let Some(flowing) = bindings.blocks.get("minecraft:flowing_water") {
            water_ids.extend(flowing.iter().copied());
        }
        let water = sorted_ids(water_ids);
        let packed = sorted_ids(
            bindings
                .predicate_block_set(r#""minecraft:packed_ice""#)?
                .iter()
                .copied()
                .collect(),
        );
        let blue = sorted_ids(
            bindings
                .predicate_block_set(r#""minecraft:blue_ice""#)?
                .iter()
                .copied()
                .collect(),
        );
        let mut replaceable_ids: Vec<_> = bindings.air.into_iter().collect();
        replaceable_ids.extend(water.iter().copied());
        replaceable_ids.extend(packed.iter().copied());
        replaceable_ids.extend(
            bindings
                .predicate_block_set(r#""minecraft:ice""#)?
                .iter()
                .copied(),
        );
        let replaceable = sorted_ids(replaceable_ids);
        Ok(Self {
            water,
            packed,
            blue,
            replaceable,
            output: bindings
                .registry()
                .default_state("minecraft:blue_ice")
                .ok_or(DecodeError::Field("blue ice block"))?,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BlueIceError<W::Error>> {
        if above_sea_gate(
            origin[1],
            world.sea_level().map_err(BlueIceError::Query)?,
        ) {
            return Ok(false);
        }
        // Seeding gates probe at most seven cells (origin, below, five
        // neighbours); keep them so the growth cache can be seeded with
        // them instead of re-reading, and only pay for that cache once
        // the gates pass.
        let mut probed = [([0, 0, 0], BlockStateId(0)); 7];
        let mut probed_len = 0;
        let mut probe = |world: &mut W, delta: [i32; 3]| {
            let state = world
                .block(offset(origin, delta))
                .map_err(BlueIceError::World)?;
            probed[probed_len] = (delta, state);
            probed_len += 1;
            Ok::<_, BlueIceError<W::Error>>(state)
        };
        if !contains(&self.water, probe(world, [0, 0, 0])?)
            && !contains(&self.water, probe(world, [0, -1, 0])?)
        {
            return Ok(false);
        }
        let mut nearby = false;
        for direction in Direction::ALL {
            if direction == Direction::Down {
                continue;
            }
            if contains(&self.packed, probe(world, direction.normal())?) {
                nearby = true;
                break;
            }
        }
        if !nearby {
            return Ok(false);
        }
        let mut cells = LocalCells::new();
        for (delta, state) in &probed[..probed_len] {
            cells.note(
                *delta,
                contains(&self.replaceable, *state),
                contains(&self.blue, *state),
            );
        }
        // The output state's two membership bits, classified once here
        // instead of on every accepted write and every later probe of a
        // written cell. Computed from the sets rather than assumed, so
        // a registry whose blue-ice default sits outside the predicate
        // set still caches exactly what a fresh probe would answer.
        let output_bits = (
            contains(&self.replaceable, self.output),
            contains(&self.blue, self.output),
        );
        if world
            .set_block(origin, self.output, 2)
            .map_err(BlueIceError::World)?
        {
            cells.note([0, 0, 0], output_bits.0, output_bits.1);
            // A non-replaceable output can never be a growth
            // target, so the seeded origin is dead until a
            // neighbour write clears the bit for one recheck;
            // marking it now saves that first repeat attempt a
            // classify whose only job was to mark it.
            if !output_bits.0 {
                if let Some(index) = LocalCells::index([0, 0, 0]) {
                    cells.mark_dead(index);
                }
            }
        }
        for _ in 0..200 {
            let dy = random.next_int_bound(5).map_err(BlueIceError::Random)?
                - random.next_int_bound(6).map_err(BlueIceError::Random)?;
            let mut radius = 3;
            if dy < 2 {
                radius += dy / 2;
            }
            if radius < 1 {
                continue;
            }
            let dx = random
                .next_int_bound(radius)
                .map_err(BlueIceError::Random)?
                - random
                    .next_int_bound(radius)
                    .map_err(BlueIceError::Random)?;
            let dz = random
                .next_int_bound(radius)
                .map_err(BlueIceError::Random)?
                - random
                    .next_int_bound(radius)
                    .map_err(BlueIceError::Random)?;
            let delta = [dx, dy, dz];
            // Growth targets always land inside the cache volume, so
            // this is `Some` today; `None` keeps the uncached path
            // exact if the attempt geometry ever widens.
            let target_index = LocalCells::index(delta);
            // Dead first: a dead target was either replaceable with
            // no blue neighbour or not replaceable at all when
            // marked, and its bits cannot change while dead (only a
            // write to the cell itself could change them, which
            // this skip prevents; neighbour writes clear the dead
            // bit), and it is already known, so classifying it
            // first was a pure bit test with no read or error to
            // preserve.
            if target_index.is_some_and(|index| cells.is_dead(index)) {
                continue;
            }
            let (replaceable, _) = cells
                .classify_at(
                    world,
                    origin,
                    delta,
                    target_index,
                    &self.replaceable,
                    &self.blue,
                )
                .map_err(BlueIceError::World)?;
            if !replaceable {
                // Mark it dead like a replaceable target with no
                // blue neighbour: only a write to this cell could
                // make it replaceable, and that write would first
                // have to pass this same check, so repeat attempts
                // (on stone, or on blue cells this call already
                // wrote) skip the classify until a neighbour write
                // clears the bit and it rechecks once.
                if let Some(index) = target_index {
                    cells.mark_dead(index);
                }
                continue;
            }
            // Neighbour indices by stride from the target index,
            // but only inside the growth-target box where strides
            // cannot wrap a row; outside it (unreachable today) the
            // neighbour delta index keeps the scan exact.
            let stride_base = target_index.filter(|_| {
                (-2..=2).contains(&delta[0])
                    && (-2..=2).contains(&delta[2])
                    && (-5..=4).contains(&delta[1])
            });
            let mut found_blue = false;
            for direction in Direction::ALL {
                let normal = direction.normal();
                let neighbour_index = match stride_base {
                    Some(index) => Some(LocalCells::neighbour_index(index, normal)),
                    None => LocalCells::index([
                        delta[0] + normal[0],
                        delta[1] + normal[1],
                        delta[2] + normal[2],
                    ]),
                };
                // A known neighbour answers its blue bit alone:
                // building its delta and loading the replaceable
                // bit through `classify_at` was work the scan
                // never read. Only an unknown (or uncached)
                // neighbour builds the delta and classifies.
                let blue = match neighbour_index.and_then(|index| cells.known_blue(index)) {
                    Some(blue) => blue,
                    None => {
                        let neighbour = [
                            delta[0] + normal[0],
                            delta[1] + normal[1],
                            delta[2] + normal[2],
                        ];
                        cells
                            .classify_at(
                                world,
                                origin,
                                neighbour,
                                neighbour_index,
                                &self.replaceable,
                                &self.blue,
                            )
                            .map_err(BlueIceError::World)?
                            .1
                    }
                };
                if blue {
                    found_blue = true;
                    // The attempt's world position is only needed
                    // for this write; computing it for all 200
                    // attempts paid three wrapping adds on every
                    // dead, non-replaceable, and no-blue attempt
                    // that never writes.
                    if world
                        .set_block(offset(origin, delta), self.output, 2)
                        .map_err(BlueIceError::World)?
                    {
                        cells.note(delta, output_bits.0, output_bits.1);
                        if let Some(index) = target_index {
                            // A non-replaceable output is dead as a
                            // target from this write on (see the
                            // seeded origin); clearing the
                            // neighbours below does not clear it.
                            if !output_bits.0 {
                                cells.mark_dead(index);
                            }
                            // This write may have given a dead
                            // neighbour its first blue adjacency;
                            // let it rescan.
                            cells.clear_dead_neighbours(index);
                        }
                    }
                    break;
                }
            }
            if !found_blue {
                if let Some(index) = target_index {
                    cells.mark_dead(index);
                }
            }
        }
        Ok(true)
    }
}
/// First-probe classification cache over the only volume `place` can
/// probe, keyed by delta from the origin: `dx,dz in -3..=3` (growth
/// target plus one neighbour step) and `dy in -6..=5`. Only the two
/// answers growth needs are kept — replaceable target, blue-ice
/// neighbour — as bitsets beside the known-set and the dead-target
/// set, so a repeat probe is two bit tests instead of a state load
/// plus a binary search, and the whole cache is 320 bytes to zero
/// instead of 2,432. Keying by
/// delta rather than the wrapped world position keeps the cache exact
/// even at `i32` extremes, where distinct deltas still map to the
/// positions `offset` computes. A delta outside the volume
/// (unreachable from `place` today) bypasses the cache instead of
/// panicking.
struct LocalCells {
    known: [u64; Self::WORDS],
    replaceable: [u64; Self::WORDS],
    blue: [u64; Self::WORDS],
    dead: [u64; Self::WORDS],
}
impl LocalCells {
    const CELLS: usize = 7 * 12 * 7;
    const WORDS: usize = Self::CELLS.div_ceil(64);
    fn new() -> Self {
        Self {
            known: [0; Self::WORDS],
            replaceable: [0; Self::WORDS],
            blue: [0; Self::WORDS],
            dead: [0; Self::WORDS],
        }
    }
    fn index(delta: [i32; 3]) -> Option<usize> {
        // Wrapping-then-unsigned range test: exact for every `i32`
        // (values that wrap land far above the bound), with no
        // checked-add branches on the per-probe path.
        let x = delta[0].wrapping_add(3) as u32;
        let y = delta[1].wrapping_add(6) as u32;
        let z = delta[2].wrapping_add(3) as u32;
        if x >= 7 || y >= 12 || z >= 7 {
            return None;
        }
        Some(((y * 7 + x) * 7 + z) as usize)
    }
    /// Cache index of the neighbour of a growth target at `index`
    /// in direction `normal`, by stride over the index layout
    /// (`z` ±1, `x` ±7, `y` ±49) instead of re-deriving it from the
    /// neighbour delta with wrapping adds and bounds tests on every
    /// scan. Only called with a growth-target index (`dx,dz in
    /// -2..=2`, `dy in -5..=4`), whose neighbours all lie inside the
    /// cache volume; `place` falls back to [`Self::index`] outside
    /// that box, so a widened attempt geometry stays exact instead
    /// of wrapping a row.
    fn neighbour_index(index: usize, normal: [i32; 3]) -> usize {
        (index as i32 + normal[1] * 49 + normal[0] * 7 + normal[2]) as usize
    }
    /// The cell's `(replaceable, blue)` membership bits. The first
    /// probe of a cell reads and classifies it; later probes answer
    /// from the bitsets. The replaceable bit is only meaningful for
    /// growth-target deltas (`dx,dz in -2..=2`, `dy in -5..=4`):
    /// border cells are neighbours only, so their first probe skips
    /// the replaceable binary search and caches a `false` placeholder
    /// no target query can reach (the blue bit is always exact). A
    /// failed read caches nothing, so the next probe retries exactly
    /// as an uncached `place` would. Test-only: `place` always has
    /// the index already (target, or neighbour by stride) and calls
    /// [`Self::classify_at`] directly.
    #[cfg(test)]
    fn classify<W: FeatureWorld>(
        &mut self,
        world: &mut W,
        origin: [i32; 3],
        delta: [i32; 3],
        replaceable: &[BlockStateId],
        blue: &[BlockStateId],
    ) -> Result<(bool, bool), W::Error> {
        self.classify_at(world, origin, delta, Self::index(delta), replaceable, blue)
    }
    /// Classification with the cache index already computed, so
    /// `place` can reuse the target index for the dead-target bits
    /// and derive neighbour indices by stride instead of deriving
    /// each index from its delta again.
    fn classify_at<W: FeatureWorld>(
        &mut self,
        world: &mut W,
        origin: [i32; 3],
        delta: [i32; 3],
        index: Option<usize>,
        replaceable: &[BlockStateId],
        blue: &[BlockStateId],
    ) -> Result<(bool, bool), W::Error> {
        let Some(index) = index else {
            let state = world.block(offset(origin, delta))?;
            return Ok((contains(replaceable, state), contains(blue, state)));
        };
        let word = index >> 6;
        let mask = 1u64 << (index & 63);
        if self.known[word] & mask != 0 {
            return Ok((
                self.replaceable[word] & mask != 0,
                self.blue[word] & mask != 0,
            ));
        }
        let state = world.block(offset(origin, delta))?;
        let target_capable = (-2..=2).contains(&delta[0])
            && (-2..=2).contains(&delta[2])
            && (-5..=4).contains(&delta[1]);
        let bits = (
            target_capable && contains(replaceable, state),
            contains(blue, state),
        );
        self.note_at(index, bits.0, bits.1);
        Ok(bits)
    }
    /// Fold known membership bits into the cache: an accepted write,
    /// or a seeding-gate probe seeding the cache. Callers skip this
    /// for a rejected write so the probed bits stay authoritative.
    fn note(&mut self, delta: [i32; 3], replaceable: bool, blue: bool) {
        if let Some(index) = Self::index(delta) {
            self.note_at(index, replaceable, blue);
        }
    }
    fn note_at(&mut self, index: usize, replaceable: bool, blue: bool) {
        let word = index >> 6;
        let mask = 1u64 << (index & 63);
        self.known[word] |= mask;
        self.replaceable[word] =
            (self.replaceable[word] & !mask) | if replaceable { mask } else { 0 };
        self.blue[word] = (self.blue[word] & !mask) | if blue { mask } else { 0 };
    }
    /// The cached blue bit of a known cell, or `None` if the cell
    /// was never probed or written in this call. Neighbour scans
    /// need only this bit, so a known neighbour answers here
    /// without its delta being built or its replaceable bit being
    /// loaded; `None` is the caller's cue to classify (and read)
    /// exactly as an uncached scan would.
    fn known_blue(&self, index: usize) -> Option<bool> {
        let word = index >> 6;
        let mask = 1u64 << (index & 63);
        (self.known[word] & mask != 0).then(|| self.blue[word] & mask != 0)
    }
    /// Whether an attempt on this target is already known to be a
    /// no-op in this call — it scanned all six neighbours and
    /// found no blue ice, or it was not replaceable at all — with
    /// no accepted write next to it since (see
    /// [`Self::clear_dead_neighbours`]).
    fn is_dead(&self, index: usize) -> bool {
        self.dead[index >> 6] & (1u64 << (index & 63)) != 0
    }
    fn mark_dead(&mut self, index: usize) {
        self.dead[index >> 6] |= 1u64 << (index & 63);
    }
    /// Clear the dead bits of the six neighbours of an accepted
    /// growth write at `index`: the write may be their first blue
    /// adjacency, so their next attempt must rescan. Only called
    /// with a growth-target index (`dx,dz in -2..=2`, `dy in -5..=4`),
    /// whose neighbours all lie inside the cache volume, so the
    /// index strides (`z` ±1, `x` ±7, `y` ±49) cannot wrap a row.
    fn clear_dead_neighbours(&mut self, index: usize) {
        for neighbour in [
            index - 49,
            index - 7,
            index - 1,
            index + 1,
            index + 7,
            index + 49,
        ] {
            self.dead[neighbour >> 6] &= !(1u64 << (neighbour & 63));
        }
    }
}
/// Freeze ids as a strictly sorted slice for [`contains`]; duplicates
/// (a state reachable under two spellings) collapse to one entry.
fn sorted_ids(mut ids: Vec<BlockStateId>) -> Arc<[BlockStateId]> {
    ids.sort_unstable();
    ids.dedup();
    ids.into()
}
/// Vanilla sea-level gate `origin_y > sea_level - 1`, spelled without
/// the subtraction: the two forms agree for every integer pair, but
/// `sea_level.wrapping_sub(1)` wraps to `i32::MAX` at
/// `sea_level == i32::MIN`, where the old spelling rejected nothing and
/// blue ice could seed at any height.
fn above_sea_gate(origin_y: i32, sea_level: i32) -> bool {
    origin_y >= sea_level
}
fn contains(set: &[BlockStateId], id: BlockStateId) -> bool {
    set.binary_search(&id).is_ok()
}
fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| p[i].wrapping_add(d[i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockRegistry;
    use horizon_core::nbt::Tag;
    use std::collections::{BTreeMap, BTreeSet};

    fn feature(names: &[&str]) -> (BlockRegistry, BlueIceFeature) {
        let states: Vec<Tag> = names
            .iter()
            .map(|name| Tag::compound([("id", Tag::String((*name).into()))]))
            .collect();
        let defaults: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap();
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        let feature = BlueIceFeature::new(&bindings).unwrap();
        (registry, feature)
    }

    #[test]
    fn bedrock_flowing_water_seeds_and_is_replaceable() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let flowing = registry.default_state("minecraft:flowing_water").unwrap();
        assert!(feature.water.contains(&flowing));
        assert!(feature.replaceable.contains(&flowing));
        // Blue ice itself is growth adjacency, never a replaceable target.
        let blue = registry.default_state("minecraft:blue_ice").unwrap();
        assert!(!feature.replaceable.contains(&blue));
    }

    #[test]
    fn membership_sets_are_sorted_deduped_and_exact() {
        let names = [
            "minecraft:stone",
            "minecraft:ice",
            "minecraft:blue_ice",
            "minecraft:packed_ice",
            "minecraft:flowing_water",
            "minecraft:water",
            "minecraft:void_air",
            "minecraft:cave_air",
            "minecraft:air",
        ];
        let (registry, feature) = feature(&names);
        for set in [
            &feature.water,
            &feature.packed,
            &feature.blue,
            &feature.replaceable,
        ] {
            assert!(set.windows(2).all(|w| w[0] < w[1]), "not strictly sorted");
        }
        let id = |name| registry.default_state(name).unwrap();
        assert!(contains(&feature.water, id("minecraft:water")));
        assert!(contains(&feature.water, id("minecraft:flowing_water")));
        assert!(contains(&feature.packed, id("minecraft:packed_ice")));
        assert!(contains(&feature.blue, id("minecraft:blue_ice")));
        for name in [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:packed_ice",
            "minecraft:ice",
        ] {
            assert!(contains(&feature.replaceable, id(name)), "{name}");
        }
        // Non-members stay out of every set, blue ice included.
        for set in [
            &feature.water,
            &feature.packed,
            &feature.blue,
            &feature.replaceable,
        ] {
            assert!(!contains(set, id("minecraft:stone")));
        }
        assert!(!contains(&feature.replaceable, id("minecraft:blue_ice")));
        // Clone shares the frozen slices instead of deep-copying them.
        let cloned = feature.clone();
        assert!(Arc::ptr_eq(&feature.replaceable, &cloned.replaceable));
        assert!(Arc::ptr_eq(&feature.water, &cloned.water));
    }

    #[test]
    fn java_shaped_registry_without_flowing_water_still_binds() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let water = registry.default_state("minecraft:water").unwrap();
        assert!(feature.water.contains(&water));
        assert!(feature.replaceable.contains(&water));
    }

    #[test]
    fn sea_gate_matches_vanilla_math_at_i32_extremes() {
        // Ordinary sea level: one below passes, sea level itself rejects.
        assert!(!above_sea_gate(62, 63));
        assert!(above_sea_gate(63, 63));
        // Regression: `sea_level.wrapping_sub(1)` wrapped to i32::MAX at
        // sea_level == i32::MIN, so nothing was ever rejected there.
        assert!(above_sea_gate(i32::MIN, i32::MIN));
        assert!(above_sea_gate(0, i32::MIN));
        assert!(!above_sea_gate(i32::MAX - 1, i32::MAX));
        assert!(above_sea_gate(i32::MAX, i32::MAX));
        // Exact equivalence with the vanilla form evaluated in i64,
        // where `sea_level - 1` cannot wrap.
        for sea_level in [i32::MIN, i32::MIN + 1, -64, 0, 63, 64, i32::MAX - 1, i32::MAX] {
            for origin_y in [i32::MIN, -65, -64, 0, 62, 63, 64, i32::MAX] {
                assert_eq!(
                    above_sea_gate(origin_y, sea_level),
                    origin_y as i64 > sea_level as i64 - 1,
                    "origin_y={origin_y} sea_level={sea_level}"
                );
            }
        }
    }

    struct CountingWorld {
        cells: BTreeMap<[i32; 3], BlockStateId>,
        air: BlockStateId,
        reads: Vec<[i32; 3]>,
        writes: Vec<([i32; 3], BlockStateId)>,
    }
    impl FeatureWorld for CountingWorld {
        type Error = std::convert::Infallible;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            self.reads.push(position);
            Ok(self.cells.get(&position).copied().unwrap_or(self.air))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.writes.push((position, state));
            self.cells.insert(position, state);
            Ok(true)
        }
    }
    impl PlacementContext for CountingWorld {
        fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
            crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(0)
        }
        fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(63)
        }
    }

    #[test]
    fn growth_reads_each_local_cell_at_most_once() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let id = |name| registry.default_state(name).unwrap();
        let origin = [0, 62, 0];
        let run = || {
            let mut world = CountingWorld {
                cells: BTreeMap::from([
                    (origin, id("minecraft:water")),
                    ([1, 62, 0], id("minecraft:packed_ice")),
                ]),
                air: id("minecraft:air"),
                reads: Vec::new(),
                writes: Vec::new(),
            };
            let mut random = horizon_core::random::LegacyRandom::new(42);
            assert!(feature.place(&mut world, &mut random, origin).unwrap());
            world
        };
        let world = run();
        // Regression: the 200 attempts used to re-read the same cells
        // through `world.block` (up to ~1,400 reads); the local cache
        // reads every probed cell exactly once, so no position repeats
        // and the total is bounded by the 7x12x7 probe volume.
        let mut unique = world.reads.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), world.reads.len(), "duplicate cell reads");
        assert!(world.reads.len() <= LocalCells::CELLS);
        // Outcome unchanged: origin seeded first, every write is blue
        // ice inside the growth volume, and a fresh same-seed run
        // writes exactly the same cells in the same order.
        assert_eq!(
            world.writes.first(),
            Some(&(origin, id("minecraft:blue_ice")))
        );
        for (position, state) in &world.writes {
            assert_eq!(*state, id("minecraft:blue_ice"));
            assert!((-2..=2).contains(&(position[0] - origin[0])));
            assert!((-5..=4).contains(&(position[1] - origin[1])));
            assert!((-2..=2).contains(&(position[2] - origin[2])));
        }
        assert_eq!(run().writes, world.writes);
    }

    #[test]
    fn local_cells_cache_membership_bits_not_states() {
        // Regression: the cache used to store every probed cell's
        // `BlockStateId` (588 states + known-set = 2,432 bytes to
        // zero per seeded call) and `place` still binary-searched the
        // membership sets on each of its up to ~1,400 probes. Growth
        // only needs the two membership bits, so the cache is now
        // four 588-bit sets (known, both bits, dead targets) and
        // each cell is classified once.
        assert_eq!(std::mem::size_of::<LocalCells>(), 4 * LocalCells::WORDS * 8);
        assert!(std::mem::size_of::<LocalCells>() < LocalCells::CELLS * 4);
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let id = |name| registry.default_state(name).unwrap();
        let origin = [0, 62, 0];
        let mut world = CountingWorld {
            cells: BTreeMap::from([
                ([1, 62, 0], id("minecraft:packed_ice")),
                ([2, 62, 0], id("minecraft:blue_ice")),
            ]),
            air: id("minecraft:air"),
            reads: Vec::new(),
            writes: Vec::new(),
        };
        let mut cells = LocalCells::new();
        let classify = |cells: &mut LocalCells, world: &mut CountingWorld, delta| {
            cells
                .classify(world, origin, delta, &feature.replaceable, &feature.blue)
                .unwrap()
        };
        // Packed ice: replaceable target, not blue adjacency. The
        // repeat probe answers from the bits without re-reading.
        assert_eq!(classify(&mut cells, &mut world, [1, 0, 0]), (true, false));
        assert_eq!(classify(&mut cells, &mut world, [1, 0, 0]), (true, false));
        // Blue ice: adjacency, never a replaceable target.
        assert_eq!(classify(&mut cells, &mut world, [2, 0, 0]), (false, true));
        assert_eq!(classify(&mut cells, &mut world, [2, 0, 0]), (false, true));
        // Air (the world default): replaceable, not blue.
        assert_eq!(classify(&mut cells, &mut world, [0, 1, 0]), (true, false));
        assert_eq!(world.reads, [[1, 62, 0], [2, 62, 0], [0, 63, 0]]);
        // An accepted write folds its bits in: the packed cell now
        // answers as blue ice, still without a re-read.
        cells.note([1, 0, 0], false, true);
        assert_eq!(classify(&mut cells, &mut world, [1, 0, 0]), (false, true));
        assert_eq!(world.reads.len(), 3);
        // Outside the probe volume the cache is bypassed and every
        // probe reads through, exactly as before.
        assert_eq!(classify(&mut cells, &mut world, [4, 0, 0]), (true, false));
        assert_eq!(classify(&mut cells, &mut world, [4, 0, 0]), (true, false));
        assert_eq!(world.reads.len(), 5);
    }

    #[test]
    fn border_cells_skip_replaceable_classification() {
        // Regression: border cells (|dx| = 3, |dz| = 3, dy = -6 or 5)
        // are only ever neighbours, never growth targets, yet their
        // first probe used to binary-search the replaceable set for a
        // bit no target query could read. The search is now skipped
        // and the cached replaceable bit is a `false` placeholder,
        // while the blue bit stays exact and target-capable cells
        // still classify replaceable exactly.
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let id = |name| registry.default_state(name).unwrap();
        let origin = [0, 62, 0];
        let mut world = CountingWorld {
            cells: BTreeMap::from([
                // Border packed ice: replaceable in truth, but the
                // placeholder must answer `false` without the search.
                ([3, 62, 0], id("minecraft:packed_ice")),
                ([0, 56, 0], id("minecraft:packed_ice")),
                // Border blue ice: adjacency bit still exact.
                ([0, 67, 0], id("minecraft:blue_ice")),
                // Target-capable packed ice: exact replaceable bit.
                ([2, 62, 0], id("minecraft:packed_ice")),
            ]),
            air: id("minecraft:air"),
            reads: Vec::new(),
            writes: Vec::new(),
        };
        let mut cells = LocalCells::new();
        let mut classify = |cells: &mut LocalCells, delta| {
            cells
                .classify(&mut world, origin, delta, &feature.replaceable, &feature.blue)
                .unwrap()
        };
        assert_eq!(classify(&mut cells, [3, 0, 0]), (false, false));
        assert_eq!(classify(&mut cells, [3, 0, 0]), (false, false));
        assert_eq!(classify(&mut cells, [0, -6, 0]), (false, false));
        assert_eq!(classify(&mut cells, [0, 5, 0]), (false, true));
        assert_eq!(classify(&mut cells, [2, 0, 0]), (true, false));
        // Each cell still read exactly once; repeats hit the bitsets.
        assert_eq!(
            world.reads,
            [[3, 62, 0], [0, 56, 0], [0, 67, 0], [2, 62, 0]]
        );
        // The wrapping index test stays exact at i32 extremes and on
        // the volume corners.
        assert_eq!(LocalCells::index([i32::MAX, 0, 0]), None);
        assert_eq!(LocalCells::index([i32::MIN, 0, 0]), None);
        assert_eq!(LocalCells::index([0, i32::MAX, 0]), None);
        assert_eq!(LocalCells::index([0, i32::MIN, 0]), None);
        assert_eq!(LocalCells::index([-3, -6, -3]), Some(0));
        assert_eq!(
            LocalCells::index([3, 5, 3]),
            Some(LocalCells::CELLS - 1)
        );
    }

    #[test]
    fn dead_targets_clear_exactly_the_six_neighbours_of_a_write() {
        // Regression: a replaceable target with no blue neighbour
        // used to re-probe all six neighbours through `classify` on
        // every repeat attempt. It is now marked dead after the
        // first full scan and skipped with one bit test, and an
        // accepted write next to it must clear exactly its dead bit
        // (no more, or unrelated targets rescan for nothing; no
        // less, or a target that just gained blue adjacency would
        // stay skipped and never grow). Checked exhaustively over
        // every growth-target delta against `index` of the six
        // neighbour deltas, so the stride arithmetic in
        // `clear_dead_neighbours` cannot silently wrap a row.
        let normals = [
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ];
        for dx in -2..=2 {
            for dy in -5..=4 {
                for dz in -2..=2 {
                    let delta = [dx, dy, dz];
                    let index = LocalCells::index(delta).unwrap();
                    let mut cells = LocalCells::new();
                    assert!(!cells.is_dead(index));
                    for cell in 0..LocalCells::CELLS {
                        cells.mark_dead(cell);
                    }
                    cells.clear_dead_neighbours(index);
                    let cleared: Vec<usize> = (0..LocalCells::CELLS)
                        .filter(|cell| !cells.is_dead(*cell))
                        .collect();
                    let mut expected: Vec<usize> = normals
                        .iter()
                        .map(|normal| {
                            LocalCells::index([
                                delta[0] + normal[0],
                                delta[1] + normal[1],
                                delta[2] + normal[2],
                            ])
                            .unwrap()
                        })
                        .collect();
                    expected.sort_unstable();
                    assert_eq!(cleared, expected, "delta {delta:?}");
                    // The written cell itself is not a neighbour of
                    // itself: its dead bit is untouched (in `place`
                    // it was never marked, since its scan found blue).
                    assert!(cells.is_dead(index), "delta {delta:?}");
                }
            }
        }
    }

    #[test]
    fn neighbour_stride_index_matches_delta_index_for_every_target() {
        // Regression: neighbour scans used to re-derive each
        // neighbour's cache index from its delta (wrapping adds,
        // bounds tests, multiply) on every one of up to six scans
        // per attempt. They now stride from the target index
        // (±1/±7/±49), which is only exact inside the growth-target
        // box; checked exhaustively over every target delta and
        // every direction against `index` of the neighbour delta,
        // so the stride arithmetic cannot silently wrap a row at a
        // box face. `place` falls back to the delta index outside
        // the box, keeping a widened geometry exact.
        let normals = [
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ];
        for dx in -2..=2 {
            for dy in -5..=4 {
                for dz in -2..=2 {
                    let delta = [dx, dy, dz];
                    let index = LocalCells::index(delta).unwrap();
                    for normal in normals {
                        let neighbour = [
                            delta[0] + normal[0],
                            delta[1] + normal[1],
                            delta[2] + normal[2],
                        ];
                        let strided = LocalCells::neighbour_index(index, normal);
                        assert_eq!(
                            Some(strided),
                            LocalCells::index(neighbour),
                            "delta {delta:?} normal {normal:?}"
                        );
                        assert!(strided < LocalCells::CELLS);
                    }
                }
            }
        }
    }

    #[test]
    fn seeding_gates_probe_once_and_seed_the_growth_cache() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let id = |name| registry.default_state(name).unwrap();
        let origin = [0, 62, 0];
        let world_with = |cells: BTreeMap<[i32; 3], BlockStateId>| CountingWorld {
            cells,
            air: id("minecraft:air"),
            reads: Vec::new(),
            writes: Vec::new(),
        };
        // Regression: the growth cache used to be zeroed before the
        // seeding gates, so every rejected attempt paid for 588 cells
        // it never used. Rejection now probes only the gate cells, in
        // vanilla order, and writes nothing.
        let mut world = world_with(BTreeMap::new());
        let mut random = horizon_core::random::LegacyRandom::new(42);
        assert!(!feature.place(&mut world, &mut random, origin).unwrap());
        assert_eq!(world.reads, [origin, [0, 61, 0]]);
        assert!(world.writes.is_empty());
        // Water at the origin but no packed neighbour (down excluded):
        // origin plus the five probed neighbours, still no writes.
        let mut world = world_with(BTreeMap::from([(origin, id("minecraft:water"))]));
        assert!(!feature.place(&mut world, &mut random, origin).unwrap());
        assert_eq!(
            world.reads,
            [origin, [0, 63, 0], [0, 62, -1], [0, 62, 1], [-1, 62, 0], [1, 62, 0]]
        );
        assert!(world.writes.is_empty());
        // Packed ice found at the last probed neighbour: the gate
        // probes seed the growth cache, so none of those cells is
        // re-read during the 200 growth attempts.
        let mut world = world_with(BTreeMap::from([
            (origin, id("minecraft:water")),
            ([1, 62, 0], id("minecraft:packed_ice")),
        ]));
        assert!(feature.place(&mut world, &mut random, origin).unwrap());
        for gate_cell in [
            origin,
            [0, 63, 0],
            [0, 62, -1],
            [0, 62, 1],
            [-1, 62, 0],
            [1, 62, 0],
        ] {
            assert_eq!(
                world.reads.iter().filter(|read| **read == gate_cell).count(),
                1,
                "gate cell {gate_cell:?} re-read"
            );
        }
        assert_eq!(
            world.writes.first(),
            Some(&(origin, id("minecraft:blue_ice")))
        );
    }

    #[test]
    fn non_replaceable_targets_stay_exact_under_dead_skip() {
        // Regression: repeat attempts on a non-replaceable target
        // (stone here, or a blue cell this call already wrote) used
        // to re-run `classify_at` for its known replaceable bit on
        // every attempt. They are now marked dead on the first
        // probe and skipped with the one dead bit test, exactly
        // like a replaceable target with no blue neighbour: only a
        // write to the cell itself could make it replaceable, and
        // that write would first have to pass the replaceable
        // check, while a neighbour write clears the bit and forces
        // one recheck. In a stone volume the only cells that can
        // ever be written are the seeded origin and the packed
        // gate neighbour next to it, whatever the random attempts
        // draw, so the outcome below is seed-independent.
        let names = [
            "minecraft:stone",
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:ice",
        ];
        let (registry, feature) = feature(&names);
        let id = |name| registry.default_state(name).unwrap();
        let origin = [0, 62, 0];
        let packed = [1, 62, 0];
        let run = || {
            let mut world = CountingWorld {
                cells: BTreeMap::from([
                    (origin, id("minecraft:water")),
                    (packed, id("minecraft:packed_ice")),
                ]),
                // Every other cell is stone: not replaceable, not
                // blue, so growth can only ever write the origin
                // and the packed neighbour beside it.
                air: id("minecraft:stone"),
                reads: Vec::new(),
                writes: Vec::new(),
            };
            let mut random = horizon_core::random::LegacyRandom::new(42);
            assert!(feature.place(&mut world, &mut random, origin).unwrap());
            world
        };
        let world = run();
        assert_eq!(
            world.writes.first(),
            Some(&(origin, id("minecraft:blue_ice")))
        );
        for (position, state) in &world.writes {
            assert_eq!(*state, id("minecraft:blue_ice"));
            assert!(
                *position == origin || *position == packed,
                "write outside the only writable cells: {position:?}"
            );
        }
        // No cell is read twice and the gate cells are read once,
        // however often the 200 attempts land on dead stone.
        let mut unique = world.reads.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), world.reads.len(), "duplicate cell reads");
        assert!(world.reads.len() <= LocalCells::CELLS);
        for gate_cell in [origin, packed] {
            assert_eq!(
                world.reads.iter().filter(|read| **read == gate_cell).count(),
                1,
                "gate cell {gate_cell:?} re-read"
            );
        }
        // A fresh same-seed run writes exactly the same cells.
        assert_eq!(run().writes, world.writes);
    }

    #[test]
    fn known_blue_and_written_cell_dead_bits_track_notes() {
        // Regression: neighbour scans used to build every
        // neighbour's delta and run `classify_at` (loading the
        // replaceable bit too) even for cells already in the
        // cache, and a cell this call had just written blue was
        // only marked dead after a repeat attempt classified it
        // again. Known neighbours now answer `known_blue` alone
        // and `place` marks a non-replaceable written cell dead
        // at the write; the bits below are the mechanism both
        // rely on, including the neighbour-write clear that
        // forces exactly one recheck of a written cell.
        let mut cells = LocalCells::new();
        let written = LocalCells::index([1, 0, 0]).unwrap();
        // Never probed: no cached answer, the scan must classify.
        assert_eq!(cells.known_blue(written), None);
        // Probed replaceable, not blue; then written blue and
        // non-replaceable, as `place` notes an accepted write.
        cells.note([1, 0, 0], true, false);
        assert_eq!(cells.known_blue(written), Some(false));
        cells.note([1, 0, 0], false, true);
        assert_eq!(cells.known_blue(written), Some(true));
        // The write marks its own cell dead, and clearing the
        // dead neighbours of that same write must not revive it.
        cells.mark_dead(written);
        cells.clear_dead_neighbours(written);
        assert!(cells.is_dead(written));
        assert_eq!(cells.known_blue(written), Some(true));
        // A later accepted write next door clears the bit, so
        // the written cell rechecks once (and re-marks itself
        // dead through the non-replaceable path in `place`).
        let neighbour = LocalCells::index([2, 0, 0]).unwrap();
        cells.clear_dead_neighbours(neighbour);
        assert!(!cells.is_dead(written));
        // Border cells answer their blue bit the same way, and
        // an unrelated cell stays unknown throughout.
        let border = LocalCells::index([3, 5, 3]).unwrap();
        assert_eq!(cells.known_blue(border), None);
        cells.note([3, 5, 3], false, true);
        assert_eq!(cells.known_blue(border), Some(true));
        assert_eq!(
            cells.known_blue(LocalCells::index([-3, -6, -3]).unwrap()),
            None
        );
    }
}
