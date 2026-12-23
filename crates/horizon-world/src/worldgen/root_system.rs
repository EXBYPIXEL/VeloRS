//! `minecraft:root_system`: a nested tree on a rooted-dirt column with
//! hanging roots below.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    feature_graph::{FeatureExecutionError, PlacedFeatureDefinition},
    int_range,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::BlockStateProvider,
    tree::{TreeDecoder, TreeResult, kind, read, sample_state, write},
    tree_blocks::{self as tb, TreeBlocks},
    vegetation::{PlacedDecoder, PlacedPlacer},
};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, random::RandomSource};
use std::{collections::BTreeSet, sync::Arc};

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}

fn surface_height<W: FeatureWorld + PlacementContext>(
    world: &mut W,
    origin: [i32; 3],
) -> TreeResult<i32, W::Error> {
    world
        .height(
            crate::heightmap::HeightmapType::WorldSurface,
            origin[0],
            origin[2],
        )
        .map_err(query)
}

/// Vanilla `spaceForTree`: a non-air block above the tree position is
/// allowed only while it is water no higher than
/// `allowed_vertical_water_for_tree` blocks up -- the boundary itself
/// counts (an allowance of 2 permits water 2 blocks deep).
fn vertical_space_allowed(is_air: bool, is_water: bool, height: i32, allowed_water: i32) -> bool {
    is_air || (height <= allowed_water && is_water)
}

/// Vanilla `placeRootedDirt`: the rooted-dirt column runs
/// `betweenClosed(origin, treePos.below())`, inclusive at both ends.
/// `below_tree_offset` is the loop index at which the tree was placed
/// (tree at `origin_y + below_tree_offset + 1`), so the last level is
/// the block directly below the tree. The previous exclusive loop
/// stopped one level short and never converted that block.
fn rooted_dirt_levels(origin_y: i32, below_tree_offset: i32) -> impl Iterator<Item = i32> {
    (0..=below_tree_offset).map(move |dy| origin_y.wrapping_add(dy))
}

/// Cache of the scanned columns' states for one `dirt_and_tree` scan:
/// the origin column plus the four level-test corner columns.
/// Successive candidate levels are one block apart, so each level's
/// `space_for_tree` column (up to 64 reads) overlaps the previous
/// level's almost entirely, and its base block was already read as
/// space two levels earlier; re-reading them from the world per level
/// makes the scan quadratic in the column height. The corner columns
/// repeat too -- a corner's below point `2 * max_level_deviation`
/// levels up is the same block as its above point now -- so on a long
/// failing scan (the common case when the level test keeps rejecting)
/// the uncached corner reads alone were two world reads per level for
/// blocks already seen. Nothing writes to these columns during the
/// scan except a nested tree attempt, so the caller clears the cache
/// after any such attempt; one shared epoch invalidates every column
/// at once. At most five columns are ever scanned, so they are kept
/// in a small vec searched linearly, origin first.
struct ColumnStates {
    base_y: i32,
    /// Epoch of the cached entries: an entry is only valid while its
    /// stamp equals this. Clearing bumps the epoch instead of
    /// rewriting every cached slot -- the previous `clear` walked the
    /// whole column (up to the scan height) after every nested tree
    /// attempt, making repeated failed attempts quadratic again in
    /// exactly the scan this cache exists to linearise.
    generation: u32,
    columns: Vec<ScannedColumn>,
}
struct ScannedColumn {
    x: i32,
    z: i32,
    states: Vec<(u32, Option<BlockStateId>)>,
}
impl ColumnStates {
    fn new(origin: [i32; 3]) -> Self {
        Self {
            base_y: origin[1],
            generation: 1,
            columns: vec![ScannedColumn {
                x: origin[0],
                z: origin[2],
                states: Vec::new(),
            }],
        }
    }
    fn read<W: FeatureWorld + PlacementContext>(
        &mut self,
        world: &mut W,
        pos: [i32; 3],
    ) -> TreeResult<BlockStateId, W::Error> {
        // Scan levels stay within root_column_max_height (<= 4096)
        // plus required_vertical_space (<= 64) above the origin, and
        // a corner's below point at most max_level_deviation (<= 64)
        // under the first level; anything farther is not worth
        // caching. The +64 index offset covers that below-origin
        // corner range.
        let dy = pos[1].wrapping_sub(self.base_y);
        if !(-64..=8192).contains(&dy) {
            return read(world, pos);
        }
        let column_index = match self
            .columns
            .iter()
            .position(|column| column.x == pos[0] && column.z == pos[2])
        {
            Some(index) => index,
            // Origin plus four corners is every column the scan
            // touches; a sixth would be some other caller, bypass it.
            None if self.columns.len() < 5 => {
                self.columns.push(ScannedColumn {
                    x: pos[0],
                    z: pos[2],
                    states: Vec::new(),
                });
                self.columns.len() - 1
            }
            None => return read(world, pos),
        };
        let column = &mut self.columns[column_index];
        let index = (dy + 64) as usize;
        if index >= column.states.len() {
            column.states.resize(index + 1, (0, None));
        }
        if let (stamp, Some(state)) = column.states[index] {
            if stamp == self.generation {
                return Ok(state);
            }
        }
        let state = read(world, pos)?;
        column.states[index] = (self.generation, Some(state));
        Ok(state)
    }
    fn clear(&mut self) {
        if self.generation == u32::MAX {
            // Epoch would wrap onto stamps still in the vecs; reset
            // them once (after ~4 billion attempts) and restart.
            for column in &mut self.columns {
                for entry in &mut column.states {
                    *entry = (0, None);
                }
            }
            self.generation = 1;
        } else {
            self.generation += 1;
        }
    }
}

#[derive(Clone, Debug)]
pub struct RootSystemFeature {
    tree: Box<PlacedFeatureDefinition>,
    required_vertical_space: i32,
    level_test_distance: i32,
    max_level_deviation: i32,
    root_radius: i32,
    root_replaceable: Arc<BTreeSet<BlockStateId>>,
    root_provider: BlockStateProvider,
    root_attempts: i32,
    root_column_max_height: i32,
    hanging_radius: i32,
    hanging_span: i32,
    hanging_provider: BlockStateProvider,
    hanging_attempts: i32,
    allowed_water: i32,
    allowed_tree_position: BlockPredicate,
    blocks: Arc<TreeBlocks>,
}
impl RootSystemFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
        nested: &PlacedDecoder<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:root_system" {
            return Err(DecodeError::Field("root system type"));
        }
        let blocks = bindings.tree_blocks()?;
        let tree = nested(required(&object, "feature")?.get(), depth + 1, remaining)?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let int = |name: &'static str, low: i32, high: i32| {
            int_range(required(&object, name)?, name, low, high)
        };
        Ok(Self {
            tree: Box::new(tree),
            required_vertical_space: int("required_vertical_space_for_tree", 1, 64)?,
            level_test_distance: int("level_test_distance", 0, 16)?,
            max_level_deviation: int("max_level_deviation", 0, 64)?,
            root_radius: int("root_radius", 1, 64)?,
            root_replaceable: decoder.block_set(required(&object, "root_replaceable")?)?,
            root_provider: decoder.provider(required(&object, "root_state_provider")?)?,
            root_attempts: int("root_placement_attempts", 1, 256)?,
            root_column_max_height: int("root_column_max_height", 1, 4096)?,
            hanging_radius: int("hanging_root_radius", 1, 64)?,
            hanging_span: int("hanging_roots_vertical_span", 1, 16)?,
            hanging_provider: decoder
                .provider(required(&object, "hanging_root_state_provider")?)?,
            hanging_attempts: int("hanging_root_placement_attempts", 1, 256)?,
            allowed_water: int("allowed_vertical_water_for_tree", 1, 64)?,
            allowed_tree_position: BlockPredicate::decode_with_blocks(
                required(&object, "allowed_tree_position")?.get(),
                depth + 1,
                decoder.remaining,
                Some(bindings),
            )?,
            blocks,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        nested: &mut PlacedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        if !self.blocks.is_air(read(world, origin)?) {
            return Ok(false);
        }
        // Vanilla RootSystemFeature.place: hanging roots and a true
        // result only follow a placed dirt column + tree; a failed
        // dirt_and_tree is a failed placement, not a silent success.
        if !self.dirt_and_tree(world, random, origin, nested)? {
            return Ok(false);
        }
        self.hanging_roots(world, random, origin)?;
        Ok(true)
    }
    fn space_for_tree<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        pos: [i32; 3],
        column: &mut ColumnStates,
    ) -> TreeResult<bool, W::Error> {
        let mut above = pos;
        for i in 1..=self.required_vertical_space {
            above = tb::offset(above, 0, 1, 0);
            let state = column.read(world, above)?;
            let allowed = vertical_space_allowed(
                self.blocks.is_air(state),
                // Vanilla tests `state.is(Blocks.WATER)`: the water
                // block itself, not any waterlogged state (which
                // WATER_FLUID would also accept).
                self.blocks.has(state, tb::WATER_BLOCK),
                i,
                self.allowed_water,
            );
            if !allowed {
                return Ok(false);
            }
        }
        if self.level_test_distance > 0 {
            // Direction.from2DDataValue: SOUTH, WEST, NORTH, EAST.
            for direction in [
                Direction::South,
                Direction::West,
                Direction::North,
                Direction::East,
            ] {
                let corner = tb::relative(pos, direction, self.level_test_distance);
                // Vanilla's `isEmptyBlock(below) || !isEmptyBlock(above)`
                // short-circuits: an air below point already rejects
                // the level, so the above point is not read at all.
                // Reading both unconditionally (and bypassing the
                // column cache) cost two world reads per corner per
                // level even when the first one had decided it.
                let corner_below =
                    column.read(world, tb::offset(corner, 0, -self.max_level_deviation, 0))?;
                if self.blocks.is_air(corner_below) {
                    return Ok(false);
                }
                let corner_above =
                    column.read(world, tb::offset(corner, 0, self.max_level_deviation, 0))?;
                if !self.blocks.is_air(corner_above) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    fn dirt_and_tree<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        nested: &mut PlacedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        // The scan stays in the origin column, so the surface height
        // cannot change between levels on its own: query it once, not
        // per level (the column may be up to 4096 levels tall). A
        // nested tree attempt is the exception -- it may write into
        // the column even when it fails -- so the height is refreshed
        // after any such attempt below, as vanilla's per-level query
        // would observe.
        let mut surface = surface_height(world, origin)?;
        let mut working = origin;
        let mut column = ColumnStates::new(origin);
        for y in 0..self.root_column_max_height {
            working = tb::offset(working, 0, 1, 0);
            if surface < working[1] {
                return Ok(false);
            }
            if self
                .allowed_tree_position
                .test(world, working)
                .map_err(query)?
                && self.space_for_tree(world, working, &mut column)?
            {
                let below_state = column.read(world, tb::offset(working, 0, -1, 0))?;
                // Vanilla: a lava or non-solid base makes only this
                // position invalid -- the scan continues upward. The
                // previous `return Ok(false)` aborted the whole
                // feature, and since the first candidate sits directly
                // above the (air) origin, it fired whenever the first
                // level otherwise qualified.
                let base_valid = !self.blocks.has(below_state, tb::LAVA_FLUID)
                    && self.blocks.has(below_state, tb::SOLID);
                // A nested tree attempt may write into the column even
                // when it ultimately fails, so cached states are only
                // valid up to that attempt.
                let tree_placed = base_valid && nested(&self.tree, world, random, working)?;
                if base_valid && !tree_placed {
                    column.clear();
                    // The failed attempt may have written blocks that
                    // raised or lowered WORLD_SURFACE; keeping the
                    // pre-attempt height would abort the scan early
                    // or let it climb past the surface vanilla sees.
                    surface = surface_height(world, origin)?;
                }
                if tree_placed {
                    for level in rooted_dirt_levels(origin[1], y) {
                        self.rooted_dirt(world, random, [origin[0], level, origin[2]])?;
                    }
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    fn rooted_dirt<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        column: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        let r = self.root_radius;
        // Attempts land on a (2r - 1)^2 plane with a triangular
        // distribution, so at vanilla size (radius 3, 20 attempts,
        // 25 cells) several attempts per level repeat a cell an
        // earlier attempt already read -- or wrote. Nothing else
        // writes to the plane during this loop, so the last known
        // state of each cell is exact and a repeat need not re-read
        // the world; the RNG draws, provider sampling and writes
        // still run per attempt exactly as vanilla, only the
        // redundant read is dropped. Tracking is a stack array
        // gated to planes small enough that repeats are expected
        // (cells <= 64 and at most twice the attempt count); larger
        // planes keep the plain per-attempt read.
        let side = 2 * r - 1;
        let tracked = side > 0 && side * side <= 64 && side * side <= 2 * self.root_attempts;
        let mut known = [None; 64];
        for _ in 0..self.root_attempts {
            let dx = random.next_int_bound(r)? - random.next_int_bound(r)?;
            let dz = random.next_int_bound(r)? - random.next_int_bound(r)?;
            // An empty replaceable set can never match, so the read
            // is dead work (up to 4096 levels x 256 attempts); the
            // draws above still run, keeping the RNG stream vanilla.
            if self.root_replaceable.is_empty() {
                continue;
            }
            let p = tb::offset(column, dx, 0, dz);
            let slot = if tracked && (1 - r..r).contains(&dx) && (1 - r..r).contains(&dz) {
                Some(((dx + r - 1) * side + (dz + r - 1)) as usize)
            } else {
                None
            };
            let current = match slot.and_then(|slot| known[slot]) {
                Some(state) => state,
                None => {
                    let state = read(world, p)?;
                    if let Some(slot) = slot {
                        known[slot] = Some(state);
                    }
                    state
                }
            };
            if self.root_replaceable.contains(&current) {
                let state = sample_state(&self.root_provider, world, random, p)?;
                let placed = write(world, p, state, 2)?;
                if let Some(slot) = slot {
                    // A refused write leaves the cell's state to the
                    // adapter; forget it rather than guess.
                    known[slot] = placed.then_some(state);
                }
            }
        }
        Ok(())
    }
    fn hanging_roots<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        let (r, span) = (self.hanging_radius, self.hanging_span);
        for _ in 0..self.hanging_attempts {
            let dx = random.next_int_bound(r)? - random.next_int_bound(r)?;
            let dy = random.next_int_bound(span)? - random.next_int_bound(span)?;
            let dz = random.next_int_bound(r)? - random.next_int_bound(r)?;
            let p = tb::offset(origin, dx, dy, dz);
            if !self.blocks.is_air(read(world, p)?) {
                continue;
            }
            let state = sample_state(&self.hanging_provider, world, random, p)?;
            if world.block_survives(state, p).map_err(query)? {
                let above_pos = tb::offset(p, 0, 1, 0);
                let above = read(world, above_pos)?;
                // Vanilla: `stateAbove.isFaceSturdy(level, posAbove, DOWN)`
                // -- the position belongs to the state being tested.
                // Passing `p` instead shifted every position-sensitive
                // (dynamic) support query one block down, so it judged
                // the sturdy face against the wrong neighbourhood.
                if world
                    .state_face_sturdy(above, above_pos, Direction::Down)
                    .map_err(query)?
                {
                    write(world, p, state, 2)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockRegistry;
    use crate::worldgen::{
        anchor::WorldGenerationContext, feature::BasicFeature,
        feature_graph::FeatureDefinition, state_provider::StateProviderBindings,
    };
    use horizon_core::random::LegacyRandom;
    use std::collections::{BTreeMap, HashMap};

    fn registry() -> &'static BlockRegistry {
        static REGISTRY: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();
        REGISTRY.get_or_init(|| {
            let names = ["minecraft:air", "minecraft:dirt"];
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
        })
    }
    fn air() -> BlockStateId {
        registry().default_state("minecraft:air").unwrap()
    }

    #[derive(Default)]
    struct World {
        cells: HashMap<[i32; 3], BlockStateId>,
        writes: Vec<([i32; 3], BlockStateId)>,
        surface: i32,
        reads: usize,
        height_calls: usize,
        sturdy_calls: Vec<([i32; 3], Direction)>,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.reads += 1;
            Ok(self.cells.get(&position).copied().unwrap_or_else(air))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            self.cells.insert(position, state);
            self.writes.push((position, state));
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: crate::heightmap::HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, PlacementQueryError> {
            self.height_calls += 1;
            Ok(self.surface)
        }
        fn block_survives(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(true)
        }
        fn state_face_sturdy(
            &mut self,
            _state: BlockStateId,
            position: [i32; 3],
            direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            self.sturdy_calls.push((position, direction));
            Ok(true)
        }
    }

    fn feature() -> RootSystemFeature {
        let bindings =
            StateProviderBindings::new(registry(), BTreeSet::new(), &BTreeMap::new()).unwrap();
        let provider =
            BlockStateProvider::from_json(r#"{"id":"minecraft:dirt"}"#, &bindings).unwrap();
        RootSystemFeature {
            tree: Box::new(PlacedFeatureDefinition {
                feature: Box::new(FeatureDefinition::Basic(BasicFeature::VoidStartPlatform)),
                placement: Vec::new(),
            }),
            required_vertical_space: 1,
            level_test_distance: 0,
            max_level_deviation: 0,
            root_radius: 1,
            root_replaceable: Arc::new(BTreeSet::new()),
            root_provider: provider.clone(),
            root_attempts: 1,
            root_column_max_height: 4,
            hanging_radius: 1,
            hanging_span: 1,
            hanging_provider: provider,
            hanging_attempts: 1,
            allowed_water: 1,
            allowed_tree_position: BlockPredicate::True,
            blocks: Arc::new(TreeBlocks::air_only(
                registry(),
                bindings.properties().unwrap(),
            )),
        }
    }

    #[test]
    fn failed_dirt_and_tree_reports_failure_and_skips_hanging_roots() {
        // Surface below the first working level: dirt_and_tree refuses
        // before any tree attempt, so place must report false (vanilla)
        // and write nothing -- previously it returned true regardless.
        let mut world = World {
            surface: 0,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        let mut nested_calls = 0;
        let mut nested = |_: &PlacedFeatureDefinition,
                          _: &mut World,
                          _: &mut LegacyRandom,
                          _: [i32; 3]| {
            nested_calls += 1;
            Ok(true)
        };
        let placed = feature()
            .place(&mut world, &mut rng, [0, 64, 0], &mut nested)
            .unwrap();
        assert!(!placed);
        assert_eq!(nested_calls, 0);
        assert!(world.writes.is_empty());
    }

    #[test]
    fn non_solid_base_skips_level_instead_of_aborting_scan() {
        // Regression: a lava/non-solid block below a candidate level
        // returned false for the whole feature. The first candidate
        // sits directly above the air origin, so any placement whose
        // first level otherwise qualified aborted before scanning
        // higher levels where a solid base may exist. In this all-air
        // world every one of the 4 levels has a non-solid base, so the
        // scan must visit all of them and still report failure, while
        // querying the fixed column's surface height only once. World
        // reads: origin (1) + space column 66..=69 and bases 64, 65
        // (6); bases 66 and 67 come from the column cache.
        let mut world = World {
            surface: 1000,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        let mut nested_calls = 0;
        let mut nested = |_: &PlacedFeatureDefinition,
                          _: &mut World,
                          _: &mut LegacyRandom,
                          _: [i32; 3]| {
            nested_calls += 1;
            Ok(true)
        };
        let placed = feature()
            .place(&mut world, &mut rng, [0, 64, 0], &mut nested)
            .unwrap();
        assert!(!placed);
        assert_eq!(nested_calls, 0);
        assert!(world.writes.is_empty());
        assert_eq!(world.reads, 7);
        assert_eq!(world.height_calls, 1);
    }

    #[test]
    fn scan_reuses_cached_column_states_across_levels() {
        // Regression (speed): each candidate level re-read its whole
        // required-vertical-space column from the world even though
        // successive levels overlap almost completely. With 4 levels
        // and required space 4 in an all-air world (every base
        // non-solid, so the scan visits all levels), uncached reads
        // would be origin + 4 * (4 space + 1 base) = 21. Cached, the
        // distinct column states are space 66..=72 plus bases 64, 65
        // (bases 66, 67 were already read as space), so 1 + 9 = 10.
        let mut feature = feature();
        feature.required_vertical_space = 4;
        let mut world = World {
            surface: 1000,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        let mut nested = |_: &PlacedFeatureDefinition,
                          _: &mut World,
                          _: &mut LegacyRandom,
                          _: [i32; 3]| Ok(true);
        let placed = feature
            .place(&mut world, &mut rng, [0, 64, 0], &mut nested)
            .unwrap();
        assert!(!placed);
        assert!(world.writes.is_empty());
        assert_eq!(world.reads, 10);
        assert_eq!(world.height_calls, 1);
    }

    #[test]
    fn allowed_water_boundary_is_inclusive() {
        // Regression: `i < allowed_water` rejected water exactly at the
        // allowance, so allowance 1 permitted no water at all and the
        // vanilla allowance 2 permitted only 1 block deep, not 2.
        assert!(vertical_space_allowed(false, true, 1, 1));
        assert!(vertical_space_allowed(false, true, 2, 2));
        assert!(!vertical_space_allowed(false, true, 3, 2));
        assert!(!vertical_space_allowed(false, false, 1, 2));
        assert!(vertical_space_allowed(true, false, 3, 2));
    }

    #[test]
    fn rooted_dirt_column_includes_block_below_tree() {
        // Regression: the exclusive `level < origin_y + y` loop omitted
        // the topmost column level, so the block directly below the
        // placed tree was never converted to rooted dirt.
        // Tree one above the origin: the column is just the origin.
        assert_eq!(rooted_dirt_levels(64, 0).collect::<Vec<_>>(), vec![64]);
        // Tree at 67: column is 64..=66, ending directly below it.
        assert_eq!(
            rooted_dirt_levels(64, 2).collect::<Vec<_>>(),
            vec![64, 65, 66]
        );
    }

    #[test]
    fn hanging_root_sturdy_query_uses_above_position() {
        // Regression: the sturdy-face query received the hanging
        // root's own position `p` together with the state of the
        // block above it. Vanilla tests
        // `stateAbove.isFaceSturdy(level, posAbove, DOWN)`, and the
        // generator's dynamic-support path resolves the query
        // relative to that position, so `p` judged the face against
        // the neighbourhood one block too low. Radius/span 1 make
        // the single attempt land exactly on the origin.
        let mut world = World::default();
        let mut rng = LegacyRandom::new(1);
        feature()
            .hanging_roots(&mut world, &mut rng, [0, 64, 0])
            .unwrap();
        assert_eq!(world.sturdy_calls, vec![([0, 65, 0], Direction::Down)]);
        assert_eq!(world.writes.len(), 1);
        assert_eq!(world.writes[0].0, [0, 64, 0]);
    }

    #[test]
    fn column_cache_clear_invalidates_cached_states() {
        // Regression guard for the epoch-based clear: bumping the
        // generation must invalidate exactly like rewriting every
        // slot did, so a state written by a failed nested tree
        // attempt is re-read from the world, never served stale --
        // including after repeated clears with no read between them.
        let mut world = World::default();
        let mut column = ColumnStates::new([0, 64, 0]);
        assert!(column.read(&mut world, [0, 65, 0]).unwrap() == air());
        assert!(column.read(&mut world, [0, 65, 0]).unwrap() == air());
        assert_eq!(world.reads, 1);
        let dirt = registry().default_state("minecraft:dirt").unwrap();
        world.cells.insert([0, 65, 0], dirt);
        column.clear();
        assert!(column.read(&mut world, [0, 65, 0]).unwrap() == dirt);
        assert_eq!(world.reads, 2);
        column.clear();
        column.clear();
        assert!(column.read(&mut world, [0, 65, 0]).unwrap() == dirt);
        assert_eq!(world.reads, 3);
    }

    #[test]
    fn level_test_air_below_skips_above_read() {
        // Regression (speed): the level test read both corner points
        // from the world at every level even when the below point was
        // air and had already rejected the level -- vanilla's `||`
        // never reads the above point then. All-air world, deviation
        // 2: each of the 4 levels fails on the first (south) corner's
        // below point. Reads: origin (1) + distinct space states
        // 66..=69 (4) + south below points 63..=66 (4) = 9; the old
        // code also read the 4 above points, for 13.
        let mut feature = feature();
        feature.level_test_distance = 2;
        feature.max_level_deviation = 2;
        let mut world = World {
            surface: 1000,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        let mut nested = |_: &PlacedFeatureDefinition,
                          _: &mut World,
                          _: &mut LegacyRandom,
                          _: [i32; 3]| Ok(true);
        let placed = feature
            .place(&mut world, &mut rng, [0, 64, 0], &mut nested)
            .unwrap();
        assert!(!placed);
        assert!(world.writes.is_empty());
        assert_eq!(world.reads, 9);
        assert_eq!(world.height_calls, 1);
    }

    #[test]
    fn level_test_corner_states_are_cached_across_levels() {
        // Regression (speed): corner points bypassed the column cache,
        // so a long scan whose level test keeps failing re-read the
        // same corner blocks from the world at every level -- a
        // corner's below point 2 * deviation levels up is its above
        // point now. South corner column (0, y, 2) is solid dirt, so
        // with deviation 1 every level passes the below point and
        // fails on the above point: below 64..=67, above 66..=69,
        // only 6 distinct blocks for 8 point checks. Reads: origin
        // (1) + distinct space states 66..=69 (4) + distinct south
        // corner states 64..=69 (6) = 11; uncached corners read 13.
        let mut feature = feature();
        feature.level_test_distance = 2;
        feature.max_level_deviation = 1;
        let dirt = registry().default_state("minecraft:dirt").unwrap();
        let mut world = World {
            surface: 1000,
            ..Default::default()
        };
        for y in 60..=75 {
            world.cells.insert([0, y, 2], dirt);
        }
        let mut rng = LegacyRandom::new(1);
        let mut nested_calls = 0;
        let mut nested = |_: &PlacedFeatureDefinition,
                          _: &mut World,
                          _: &mut LegacyRandom,
                          _: [i32; 3]| {
            nested_calls += 1;
            Ok(true)
        };
        let placed = feature
            .place(&mut world, &mut rng, [0, 64, 0], &mut nested)
            .unwrap();
        assert!(!placed);
        assert_eq!(nested_calls, 0);
        assert!(world.writes.is_empty());
        assert_eq!(world.reads, 11);
        assert_eq!(world.height_calls, 1);
    }

    #[test]
    fn rooted_dirt_repeat_attempts_reuse_known_cell_state() {
        // Regression (speed): every attempt re-read its cell from the
        // world even when an earlier attempt in the same level had
        // already read (or written) that exact cell. Radius 1 makes
        // all 4 attempts land on the column cell; the provider state
        // (dirt) is itself replaceable, so vanilla samples and writes
        // on every attempt -- that must be preserved, only the
        // redundant reads drop: 4 reads before, 1 now.
        let dirt = registry().default_state("minecraft:dirt").unwrap();
        let mut feature = feature();
        feature.root_attempts = 4;
        feature.root_replaceable = Arc::new(BTreeSet::from([dirt]));
        let mut world = World::default();
        world.cells.insert([0, 64, 0], dirt);
        let mut rng = LegacyRandom::new(1);
        feature
            .rooted_dirt(&mut world, &mut rng, [0, 64, 0])
            .unwrap();
        assert_eq!(world.reads, 1);
        assert_eq!(world.writes.len(), 4);
        assert!(world.writes.iter().all(|(pos, _)| *pos == [0, 64, 0]));

        // An empty replaceable set never matches, so no attempt may
        // read the world at all (the RNG draws still run).
        feature.root_replaceable = Arc::new(BTreeSet::new());
        let mut world = World::default();
        world.cells.insert([0, 64, 0], dirt);
        feature
            .rooted_dirt(&mut world, &mut rng, [0, 64, 0])
            .unwrap();
        assert_eq!(world.reads, 0);
        assert!(world.writes.is_empty());
    }
}
