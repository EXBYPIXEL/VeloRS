//! Randomized two-layer piles, with native support checks and write flags.
//!
//! Horizon copy first: decode, radius draws, box visit order, distance
//! threshold, support/dirt-path rule and write flags below are the copied
//! `minecraft:block_pile` body. Bedrock harmonization is at the boundary:
//! the caller supplies Bedrock-named states through [`FeatureBlockBindings`]
//! and stamps the writes, the path support set also binds Bedrock's
//! `grass_path` spelling of Java `dirt_path`, and cells whose coordinates
//! overflow i32 are clipped instead of wrapping (the rest of the pile
//! still places, as in `block_blob`). The radius/floor/layer constants are
//! single-owned here so Bedrock callers sizing snapshots delegate instead
//! of transcribing them.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::PredicateBlockResolver,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::{BlockStateProvider, StateProviderError},
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::Direction,
    random::{InvalidBound, RandomSource},
};
use std::{collections::BTreeSet, sync::Arc};

/// Smallest pile radius on either horizontal axis
/// (`RADIUS_MIN + next_int_bound(RADIUS_MAX - RADIUS_MIN + 1)` per axis).
pub const RADIUS_MIN: i32 = 2;
/// Largest pile radius on either horizontal axis; a Bedrock caller
/// snapshotting terrain around a drawn origin must capture this far or a
/// spill cell's support/air reads as missing.
pub const RADIUS_MAX: i32 = 3;
/// Origins below `min_y + MIN_Y_OFFSET` are refused before any RNG draw.
pub const MIN_Y_OFFSET: i32 = 5;
/// Pile layers visited: the origin layer and the one above it.
pub const LAYERS: i32 = 2;
/// Write flags every pile cell is stamped with.
pub const WRITE_FLAGS: i32 = 260;
/// Spill chance for a cell that failed the distance threshold:
/// Horizon's `random.nextFloat() < 0.031F`. The comparison is f32,
/// as in Horizon: widening the draw to f64 first would accept a
/// draw of exactly `0.031f32` (whose exact value,
/// 0.03099999949336052, is below the f64 literal 0.031) that
/// Horizon rejects.
pub const SPILL_CHANCE: f32 = 0.031;

#[derive(Clone, Debug)]
pub struct BlockPileFeature {
    provider: BlockStateProvider,
    air: [BlockStateId; 3],
    /// Dirt/grass-path support states, sorted and deduplicated. A
    /// contiguous slice replaces the bound `BTreeSet`: membership is
    /// tested for every candidate cell, and binary search over the
    /// (one-or-two-state) slice avoids chasing B-tree nodes.
    paths: Arc<[BlockStateId]>,
}
#[derive(Debug)]
pub enum BlockPileError<E> {
    Random(InvalidBound),
    Provider(StateProviderError<E>),
    Query(PlacementQueryError),
    World(E),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for BlockPileError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(e) => e.fmt(f),
            Self::Provider(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("block pile work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlockPileError<E> {}
impl BlockPileFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        Self::decode(json, bindings, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        if depth > 128 || *remaining == 0 {
            return Err(DecodeError::Field("block pile depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let (providers, catalog, _) = bindings
            .simple_blocks
            .as_ref()
            .ok_or(DecodeError::Field("block pile provider bindings"))?;
        // Bedrock harmonization: Java `dirt_path` is `grass_path` in a
        // Bedrock-named registry. Bind whichever spelling(s) the caller's
        // registry carries (both, when a palette carries both) so the
        // coin-flip support rule fires on either; a registry with neither
        // still fails decode on the Horizon name.
        let dirt = bindings.predicate_block_set(r#""minecraft:dirt_path""#);
        let grass = bindings.predicate_block_set(r#""minecraft:grass_path""#);
        let paths = match (dirt, grass) {
            (Ok(dirt), Ok(grass)) => merge_path_sets(&dirt, &grass),
            (Ok(paths), Err(_)) | (Err(_), Ok(paths)) => {
                Arc::from(paths.iter().copied().collect::<Vec<_>>())
            }
            (Err(e), Err(_)) => return Err(e),
        };
        Ok(Self {
            provider: catalog.provider_with_budget(
                required(&object, "state_provider")?.get(),
                providers,
                depth + 1,
                remaining,
            )?,
            air: bindings.air,
            paths,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BlockPileError<W::Error>> {
        // Bounds: a pile whose box would overflow i32 coordinates is outside
        // any real world; bail instead of wrapping into garbage coordinates.
        let Some(floor) = world
            .min_y()
            .map_err(BlockPileError::Query)?
            .checked_add(MIN_Y_OFFSET)
        else {
            return Ok(false);
        };
        if origin[1] < floor {
            return Ok(false);
        }
        let span = RADIUS_MAX - RADIUS_MIN + 1;
        let rx = RADIUS_MIN + random.next_int_bound(span).map_err(BlockPileError::Random)?;
        let rz = RADIUS_MIN + random.next_int_bound(span).map_err(BlockPileError::Random)?;
        // Box visit order is Horizon's betweenClosed order (x fastest,
        // then y, then z), expressed directly as offsets: at most
        // 7 * 2 * 7 = 98 cells. A cell outside the i32 coordinate range
        // is clipped, not wrapped to the opposite side of the world and
        // not a reason to refuse the whole pile (the previous checked
        // box did that after consuming the radius draws, so an origin
        // near an edge placed nothing at all). The threshold draws are
        // still consumed for a clipped cell, so the RNG stream matches
        // the full box exactly as Horizon's walk draws it.
        for dz in -rz..=rz {
            // Final state of each lower-layer candidate in this row,
            // indexed by `dx + rx` (width at most 2 * RADIUS_MAX + 1).
            // An upper candidate's support is exactly that cell, so a
            // known entry saves re-querying the world for a state this
            // row just read or stamped; `None` (lower cell was not a
            // candidate, or its write was refused) still queries.
            let mut lower: [Option<BlockStateId>; 7] = [None; 7];
            for dy in 0..LAYERS {
                // Hoisted row term of the 3D distSqr below; the dx term is
                // the only per-cell part. RNG draw order is unchanged.
                let row = pile_distance_sq(0, dy, dz);
                for dx in -rx..=rx {
                    let distance = (row + dx * dx) as f32;
                    let threshold = random.next_float() * 10.0 - random.next_float() * 6.0;
                    if distance <= threshold || random.next_float() < SPILL_CHANCE {
                        if let Some(p) = pile_cell(origin, dx, dy, dz) {
                            let slot = (dx + rx) as usize;
                            let known_support = if dy == 1 { lower[slot] } else { None };
                            let final_state =
                                self.try_place(world, random, p, known_support)?;
                            if dy == 0 {
                                lower[slot] = final_state;
                            }
                        }
                    }
                }
            }
        }
        Ok(true)
    }
    fn is_path(&self, support: BlockStateId) -> bool {
        self.paths.binary_search(&support).is_ok()
    }
    /// Returns the cell's final state when it is known without a
    /// re-query (unchanged cell, or a write the world accepted), for
    /// the upper layer's support lookup; `None` when unknown.
    fn try_place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        p: [i32; 3],
        known_support: Option<BlockStateId>,
    ) -> Result<Option<BlockStateId>, BlockPileError<W::Error>> {
        let cell = world.block(p).map_err(BlockPileError::World)?;
        if !self.air.contains(&cell) {
            return Ok(Some(cell));
        }
        let Some(below_y) = p[1].checked_sub(1) else {
            return Ok(Some(cell));
        };
        let below = [p[0], below_y, p[2]];
        let support = match known_support {
            Some(support) => support,
            None => world.block(below).map_err(BlockPileError::World)?,
        };
        // An air support can hold nothing: it is never face-sturdy and
        // (path overlap guarded) never a dirt path, so Horizon's rule
        // below is certainly false and consumes no RNG. Skipping the
        // sturdy query saves a support/shape lookup for every cell over
        // air (most of the upper layer) and keeps an unavailable support
        // table from aborting the whole pile over a cell that could not
        // have placed anyway.
        if self.air.contains(&support) && !self.is_path(support) {
            return Ok(Some(cell));
        }
        // Horizon BlockPileFeature.placeBlock order:
        // isFaceSturdy(below, UP) || (is(DIRT_PATH) && random.nextBoolean()).
        // Short-circuiting preserves RNG: nextBoolean is consumed only for a
        // non-sturdy dirt path, never for a sturdy support (incl. sturdy path).
        let allowed = world
            .state_face_sturdy(support, below, Direction::Up)
            .map_err(BlockPileError::Query)?
            || (self.is_path(support) && random.next_boolean());
        if allowed {
            let state = self
                .provider
                .get_state(world, random, p)
                .map_err(BlockPileError::Provider)?;
            // A refused write leaves the final state unknown, so the
            // upper layer must re-query instead of trusting `state`.
            if world
                .set_block(p, state, WRITE_FLAGS)
                .map_err(BlockPileError::World)?
            {
                return Ok(Some(state));
            }
            return Ok(None);
        }
        Ok(Some(cell))
    }
}

/// Squared 3D distance from the origin, Horizon's `distSqr(origin)`:
/// the upper layer (`dy == 1`) is one farther than the cell below it, so
/// it must clear a threshold one higher. (Dropping `dy * dy` made the
/// top layer as dense as the ground layer.)
fn pile_distance_sq(dx: i32, dy: i32, dz: i32) -> i32 {
    dx * dx + dy * dy + dz * dz
}

/// The union of the two bound path sets as one sorted, deduplicated
/// slice. Both inputs iterate in sorted order, so a linear merge
/// replaces collecting into a fresh `BTreeSet` (a node allocation and
/// a log factor per state) when a registry carries both spellings.
fn merge_path_sets(
    a: &BTreeSet<BlockStateId>,
    b: &BTreeSet<BlockStateId>,
) -> Arc<[BlockStateId]> {
    let mut merged = Vec::with_capacity(a.len() + b.len());
    let mut a = a.iter().copied().peekable();
    let mut b = b.iter().copied().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (Some(x), Some(y)) if x < y => merged.push(a.next().unwrap()),
            (Some(x), Some(y)) if x > y => merged.push(b.next().unwrap()),
            (Some(_), Some(_)) => {
                merged.push(a.next().unwrap());
                b.next();
            }
            (Some(_), None) => merged.extend(a.by_ref()),
            (None, Some(_)) => merged.extend(b.by_ref()),
            (None, None) => break,
        }
    }
    Arc::from(merged)
}

/// The pile cell at `origin + (dx, dy, dz)`, or `None` when that cell is
/// outside the i32 coordinate range and must be clipped.
fn pile_cell(origin: [i32; 3], dx: i32, dy: i32, dz: i32) -> Option<[i32; 3]> {
    Some([
        origin[0].checked_add(dx)?,
        origin[1].checked_add(dy)?,
        origin[2].checked_add(dz)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockRegistry;
    use crate::worldgen::{
        anchor::WorldGenerationContext, state_provider::StateProviderBindings,
    };
    use horizon_core::random::LegacyRandom;
    use std::collections::BTreeMap;

    #[test]
    fn pile_distance_sq_is_three_dimensional() {
        assert_eq!(pile_distance_sq(0, 0, 0), 0);
        // Upper layer directly above the origin is distance 1, not 0:
        // it needs threshold >= 1 (or the 0.031 spill draw) to place.
        assert_eq!(pile_distance_sq(0, 1, 0), 1);
        assert_eq!(pile_distance_sq(2, 0, 2), 8);
        assert_eq!(pile_distance_sq(2, 1, 2), 9);
        assert_eq!(pile_distance_sq(-3, 1, -3), 19);
        assert_eq!(pile_distance_sq(3, 1, 3), pile_distance_sq(-3, 1, -3));
    }

    #[test]
    fn pile_cells_clip_at_coordinate_edges_instead_of_refusing() {
        // Interior and edge-exact cells resolve; only the overflowing
        // axis of an edge origin clips, the rest of the pile survives.
        assert_eq!(pile_cell([10, 64, -10], -3, 1, 3), Some([7, 65, -7]));
        assert_eq!(
            pile_cell([i32::MAX, 64, 0], 0, 0, 0),
            Some([i32::MAX, 64, 0])
        );
        assert_eq!(pile_cell([i32::MAX, 64, 0], 1, 0, 0), None);
        assert_eq!(
            pile_cell([i32::MAX, 64, 0], -3, 1, 3),
            Some([i32::MAX - 3, 65, 3])
        );
        assert_eq!(pile_cell([0, i32::MAX, 0], 0, 1, 0), None);
        assert_eq!(pile_cell([0, 64, i32::MIN], 0, 0, -1), None);
        assert_eq!(
            pile_cell([0, 64, i32::MIN], 0, 0, 3),
            Some([0, 64, i32::MIN + 3])
        );
    }

    /// All-air world whose support table is unavailable: any sturdy
    /// query both counts and errors, as a world without exported
    /// support tables does.
    #[derive(Default)]
    struct AirWorld {
        air: Option<BlockStateId>,
        sturdy_queries: usize,
        writes: usize,
    }
    impl FeatureWorld for AirWorld {
        type Error = String;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, String> {
            Ok(self.air.unwrap())
        }
        fn set_block(
            &mut self,
            _position: [i32; 3],
            _state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            self.writes += 1;
            Ok(true)
        }
    }
    impl PlacementContext for AirWorld {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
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
        fn state_face_sturdy(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
            _direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            self.sturdy_queries += 1;
            Err(PlacementQueryError::Unavailable)
        }
    }

    /// A dirt-providing pile over a five-block registry, with the
    /// air, dirt and dirt-path state ids it was bound from.
    fn test_feature() -> (BlockPileFeature, BlockStateId, BlockStateId, BlockStateId) {
        static REGISTRY: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();
        let registry = REGISTRY.get_or_init(|| {
            let names = [
                "minecraft:air",
                "minecraft:cave_air",
                "minecraft:void_air",
                "minecraft:dirt",
                "minecraft:dirt_path",
            ];
            let rows: Vec<_> = names
                .iter()
                .map(|name| {
                    serde_json::json!([name, name.ends_with("air"), false, "", {"id": name, "properties": {}}])
                })
                .collect();
            let defaults: BTreeMap<_, _> =
                names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
            let facts = serde_json::json!({"states": rows, "defaults": defaults});
            BlockRegistry::from_facts_json(facts.to_string().as_bytes()).unwrap()
        });
        let id = |name: &str| registry.default_state(name).unwrap();
        let bindings =
            StateProviderBindings::new(registry, BTreeSet::new(), &BTreeMap::new()).unwrap();
        let feature = BlockPileFeature {
            provider: BlockStateProvider::from_json(r#"{"id":"minecraft:dirt"}"#, &bindings)
                .unwrap(),
            air: [
                id("minecraft:air"),
                id("minecraft:cave_air"),
                id("minecraft:void_air"),
            ],
            paths: Arc::from(vec![id("minecraft:dirt_path")]),
        };
        (
            feature,
            id("minecraft:air"),
            id("minecraft:dirt"),
            id("minecraft:dirt_path"),
        )
    }

    #[test]
    fn merged_path_sets_are_sorted_and_deduplicated() {
        let a = BTreeSet::from([BlockStateId(3), BlockStateId(1)]);
        let b = BTreeSet::from([BlockStateId(3), BlockStateId(2)]);
        assert_eq!(
            &*merge_path_sets(&a, &b),
            &[BlockStateId(1), BlockStateId(2), BlockStateId(3)][..]
        );
        assert_eq!(
            &*merge_path_sets(&BTreeSet::new(), &b),
            &[BlockStateId(2), BlockStateId(3)][..]
        );
        assert!(merge_path_sets(&BTreeSet::new(), &BTreeSet::new()).is_empty());
    }

    #[test]
    fn air_support_never_queries_sturdiness_or_aborts_the_pile() {
        let (feature, air, _, _) = test_feature();
        let mut world = AirWorld {
            air: Some(air),
            ..Default::default()
        };
        // Seed 42 passes the distance threshold for many cells; every
        // one sits over air, so none may query sturdiness, error out,
        // or write. Before the fix the first such cell aborted the
        // whole pile with the sturdy query's Unavailable error.
        let placed = feature
            .place(&mut world, &mut LegacyRandom::new(42), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.sturdy_queries, 0);
        assert_eq!(world.writes, 0);
    }

    /// Radius draws pinned to 2, floats cycling through
    /// `float_cycle` (all 0.99 by default: threshold
    /// 0.99*10 - 0.99*6 = 3.96, spill draw refused), coin fixed.
    struct ScriptedRandom {
        inner: LegacyRandom,
        coin: bool,
        coins: usize,
        float_cycle: [f32; 3],
        float_pos: usize,
    }
    impl ScriptedRandom {
        fn new(coin: bool) -> Self {
            Self {
                inner: LegacyRandom::new(1),
                coin,
                coins: 0,
                float_cycle: [0.99; 3],
                float_pos: 0,
            }
        }
    }
    impl RandomSource for ScriptedRandom {
        type Positional = <LegacyRandom as RandomSource>::Positional;
        fn set_seed(&mut self, seed: i64) {
            self.inner.set_seed(seed);
        }
        fn next_int(&mut self) -> i32 {
            self.inner.next_int()
        }
        fn next_int_bound(&mut self, _bound: i32) -> Result<i32, InvalidBound> {
            Ok(0)
        }
        fn next_long(&mut self) -> i64 {
            self.inner.next_long()
        }
        fn next_boolean(&mut self) -> bool {
            self.coins += 1;
            self.coin
        }
        fn next_float(&mut self) -> f32 {
            let value = self.float_cycle[self.float_pos % self.float_cycle.len()];
            self.float_pos += 1;
            value
        }
        fn next_double(&mut self) -> f64 {
            self.inner.next_double()
        }
        fn next_gaussian(&mut self) -> f64 {
            self.inner.next_gaussian()
        }
        fn fork_positional(&mut self) -> Self::Positional {
            self.inner.fork_positional()
        }
        fn fork(&mut self) -> Self {
            Self {
                inner: self.inner.fork(),
                coin: self.coin,
                coins: self.coins,
                float_cycle: self.float_cycle,
                float_pos: self.float_pos,
            }
        }
    }

    /// Dirt-path floor at y=63, air above, nothing face-sturdy;
    /// writes are recorded and read back.
    struct PathWorld {
        air: BlockStateId,
        path: BlockStateId,
        cells: BTreeMap<[i32; 3], BlockStateId>,
        writes: Vec<([i32; 3], BlockStateId, i32)>,
        sturdy_queries: usize,
        block_queries: usize,
    }
    impl FeatureWorld for PathWorld {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.block_queries += 1;
            Ok(self.cells.get(&position).copied().unwrap_or(if position[1] == 63 {
                self.path
            } else {
                self.air
            }))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            flags: i32,
        ) -> Result<bool, String> {
            self.cells.insert(position, state);
            self.writes.push((position, state, flags));
            Ok(true)
        }
    }
    impl PlacementContext for PathWorld {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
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
        fn state_face_sturdy(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
            _direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            self.sturdy_queries += 1;
            Ok(false)
        }
    }

    #[test]
    fn dirt_path_support_places_only_on_a_won_coin() {
        // Threshold 3.96 over radii 2/2: the nine cells with
        // dx*dx + dz*dz <= 2 are candidates in both layers. The
        // lower nine sit on dirt path (never sturdy here), so each
        // consumes exactly one coin; the upper nine sit on whatever
        // the lower layer left behind.
        let (feature, air, dirt, path) = test_feature();
        let mut world = PathWorld {
            air,
            path,
            cells: BTreeMap::new(),
            writes: Vec::new(),
            sturdy_queries: 0,
            block_queries: 0,
        };
        let mut rng = ScriptedRandom::new(true);
        assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(world.writes.len(), 9);
        assert!(world
            .writes
            .iter()
            .all(|(p, state, flags)| p[1] == 64 && *state == dirt && *flags == WRITE_FLAGS));
        assert_eq!(rng.coins, 9);
        // Lower candidates query the path's sturdiness; upper ones
        // query the dirt just placed under them (not a path, so no
        // second coin and no upper write).
        assert_eq!(world.sturdy_queries, 18);

        let (feature, air, _, path) = test_feature();
        let mut world = PathWorld {
            air,
            path,
            cells: BTreeMap::new(),
            writes: Vec::new(),
            sturdy_queries: 0,
            block_queries: 0,
        };
        let mut rng = ScriptedRandom::new(false);
        assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert!(world.writes.is_empty());
        assert_eq!(rng.coins, 9);
        // Upper candidates now sit over air and take the air-support
        // shortcut: no sturdy query, no coin.
        assert_eq!(world.sturdy_queries, 9);
        // Block queries: 9 lower candidates read cell + support
        // (18) and 9 upper candidates read only their own cell (9);
        // their support is the lower cell's known final state (air,
        // after the lost coin), not a fresh world query. Re-querying
        // it, as before, made this 36 with identical writes/coins.
        assert_eq!(world.block_queries, 27);
    }

    #[test]
    fn spill_draw_of_exactly_0_031f32_is_rejected_like_horizon() {
        // Float cycle per cell: threshold draws 0.0 and 0.99 give
        // threshold -5.94, which no distance clears, so every cell
        // reaches the spill draw with the cycle still aligned.
        // Horizon compares that draw in f32 (`< 0.031F`), so a draw
        // of exactly 0.031f32 is refused; the previous code widened
        // it to f64 first, where 0.031f32's exact value
        // (0.03099999949336052) is below 0.031 and was accepted.
        assert!(f64::from(0.031f32) < 0.031);
        let run = |spill: f32| {
            let (feature, air, _, path) = test_feature();
            let mut world = PathWorld {
                air,
                path,
                cells: BTreeMap::new(),
                writes: Vec::new(),
                sturdy_queries: 0,
                block_queries: 0,
            };
            let mut rng = ScriptedRandom::new(true);
            rng.float_cycle = [0.0, 0.99, spill];
            assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
            (world.writes.len(), rng.coins)
        };
        // Boundary draw refused everywhere: no candidate cell, so
        // no write and no dirt-path coin is ever consumed.
        assert_eq!(run(0.031f32), (0, 0));
        // One f32 step below the boundary the spill accepts every
        // cell: all 25 lower cells (radii 2/2) win their path coin
        // and write; the upper cells then sit on placed dirt
        // (not sturdy, not a path) and neither write nor coin.
        let just_below = f32::from_bits(0.031f32.to_bits() - 1);
        assert_eq!(run(just_below), (25, 25));
    }
}
