//! Small pointed formations, base patches and contained-water placement.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::PredicateBlockResolver,
    feature::FeatureWorld,
    number_text, optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::Direction,
    random::{InvalidBound, RandomSource},
};
use std::{collections::BTreeSet, sync::Arc};
#[derive(Clone, Debug)]
pub struct SpeleothemFeature {
    base: BlockStateId,
    base_states: Arc<BTreeSet<BlockStateId>>,
    replace: Arc<BTreeSet<BlockStateId>>,
    empty_or_water: BTreeSet<BlockStateId>,
    // Direction (up/down), thickness (tip/frustum), waterlogged. Unsupported
    // properties remain deferred placement failures, as in the native codec.
    pointed: [[Option<[Option<BlockStateId>; 2]>; 2]; 2],
    chances: [f32; 4],
}
#[derive(Debug)]
pub enum SpeleothemError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
    InvalidPointedState,
}
impl<E: std::fmt::Display> std::fmt::Display for SpeleothemError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
            Self::InvalidPointedState => f.write_str("pointed block lacks required properties"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SpeleothemError<E> {}
impl SpeleothemFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let registry = bindings.registry();
        let block = |field| -> Result<BlockStateId, DecodeError> {
            let state = bindings
                .codec
                .decode(required(&object, field)?.get(), false)
                .map_err(|e| DecodeError::Registry(e.to_string()))?;
            registry
                .default_state(&registry.state(state).unwrap().name)
                .ok_or(DecodeError::Field("speleothem block identity"))
        };
        let base = block("base_block")?;
        let point = registry.state(block("pointed_block")?).unwrap();
        let mut pointed = [[None; 2]; 2];
        for (direction, row) in ["up", "down"].into_iter().zip(&mut pointed) {
            for (thickness, entry) in ["tip", "frustum"].into_iter().zip(row) {
                let mut state = point.clone();
                state
                    .properties
                    .insert("vertical_direction".into(), direction.into());
                state
                    .properties
                    .insert("thickness".into(), thickness.into());
                if registry.id(&state).is_some() {
                    *entry = Some([false, true].map(|water| {
                        let mut wet = state.clone();
                        wet.properties
                            .insert("waterlogged".into(), water.to_string());
                        registry.id(&wet)
                    }));
                }
            }
        }
        let mut chances = [0.2, 0.7, 0.5, 0.5];
        for (name, chance) in [
            "chance_of_taller_generation",
            "chance_of_directional_spread",
            "chance_of_spread_radius2",
            "chance_of_spread_radius3",
        ]
        .into_iter()
        .zip(&mut chances)
        {
            if let Some(raw) = optional(&object, name) {
                *chance = number_text(raw)?
                    .parse::<f64>()
                    .map_err(|_| DecodeError::Field("speleothem chance"))?
                    as f32;
                if !(0.0..=1.0).contains(chance) || chance.is_sign_negative() {
                    return Err(DecodeError::Field("speleothem chance"));
                }
            }
        }
        let mut empty_or_water = BTreeSet::from(bindings.air);
        empty_or_water.extend(
            bindings
                .blocks
                .get("minecraft:water")
                .ok_or(DecodeError::Field("water bindings"))?
                .iter()
                .copied(),
        );
        Ok(Self {
            base,
            base_states: bindings.blocks[&registry.state(base).unwrap().name].clone(),
            replace: bindings
                .predicate_block_set(required(&object, "replaceable_blocks")?.get())?,
            empty_or_water,
            pointed,
            chances,
        })
    }
    fn is_base(&self, state: BlockStateId) -> bool {
        self.base_states.contains(&state) || self.replace.contains(&state)
    }
    fn base_at<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<(), SpeleothemError<W::Error>> {
        let state = world.block(p).map_err(SpeleothemError::World)?;
        self.base_at_known(world, p, state)
    }
    fn base_at_known<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), SpeleothemError<W::Error>> {
        if self.replace.contains(&state) {
            world
                .set_block(p, self.base, 2)
                .map_err(SpeleothemError::World)?;
        }
        Ok(())
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, SpeleothemError<W::Error>> {
        // Keep both neighbour states: the base cell is one of them,
        // so the column gate and `growBase` below reuse the state
        // already fetched instead of querying the world twice more
        // for the same cell (nothing between here and there writes
        // the base cell; the column writes `origin` onwards).
        let ceiling_state = world
            .block(offset(origin, [0, 1, 0]))
            .map_err(SpeleothemError::World)?;
        let floor_state = world
            .block(offset(origin, [0, -1, 0]))
            .map_err(SpeleothemError::World)?;
        let ceiling = self.is_base(ceiling_state);
        let floor = self.is_base(floor_state);
        let direction = match (ceiling, floor) {
            (true, true) => {
                if random.next_boolean() {
                    Direction::Down
                } else {
                    Direction::Up
                }
            }
            (true, false) => Direction::Down,
            (false, true) => Direction::Up,
            (false, false) => return Ok(false),
        };
        let step = direction.normal();
        let base = offset(origin, step.map(|v| -v));
        // Vanilla `SpeleothemFeature.place` grows the pointed column
        // (`growSpeleothem`) before spreading the base patch
        // (`growBase`): the taller-generation float is drawn first,
        // and the tall check reads the cell past the origin before a
        // spread walk can convert it to base. Drawing the spread
        // floats first shifted every later draw for the same seed.
        let tall = random.next_float() < self.chances[0]
            && self.empty_or_water.contains(
                &world
                    .block(offset(origin, step))
                    .map_err(SpeleothemError::World)?,
            );
        let base_state = if direction == Direction::Down {
            ceiling_state
        } else {
            floor_state
        };
        if self.is_base(base_state) {
            let row = &self.pointed[usize::from(direction == Direction::Down)];
            let mut p = origin;
            for thickness in if tall { &[1, 0][..] } else { &[0][..] } {
                let variants = row[*thickness].ok_or(SpeleothemError::InvalidPointedState)?;
                let water = world.water_at(p).map_err(SpeleothemError::Query)?;
                let state =
                    variants[usize::from(water)].ok_or(SpeleothemError::InvalidPointedState)?;
                world
                    .set_block(p, state, 2)
                    .map_err(SpeleothemError::World)?;
                p = offset(p, step);
            }
        }
        self.base_at_known(world, base, base_state)?;
        for d in [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]] {
            // Vanilla gates each spread step on
            // `!(nextFloat() > chance)`, i.e. a draw exactly at the
            // chance still spreads (unlike the taller gate's `<`).
            if random.next_float() > self.chances[1] {
                continue;
            }
            let mut p = offset(base, d);
            self.base_at(world, p)?;
            for chance in &self.chances[2..] {
                if random.next_float() > *chance {
                    break;
                }
                let d = Direction::ALL
                    [random.next_int_bound(6).map_err(SpeleothemError::Random)? as usize];
                p = offset(p, d.normal());
                self.base_at(world, p)?;
            }
        }
        Ok(true)
    }
}
fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| p[i].wrapping_add(d[i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::HeightmapType;
    use horizon_core::random::LegacyRandom;
    use std::collections::BTreeMap;

    const AIR: BlockStateId = BlockStateId(0);
    const BASE: BlockStateId = BlockStateId(1);
    const TIP_UP: BlockStateId = BlockStateId(2);
    const FRUSTUM_UP: BlockStateId = BlockStateId(3);

    #[derive(Default)]
    struct World {
        cells: BTreeMap<[i32; 3], BlockStateId>,
        writes: Vec<([i32; 3], BlockStateId)>,
        queries: usize,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.queries += 1;
            Ok(self.cells.get(&position).copied().unwrap_or(AIR))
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
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(64)
        }
    }

    #[test]
    fn taller_draw_precedes_base_spread_draws() {
        // Vanilla order: growSpeleothem (taller float) runs before
        // growBase (four directional-spread floats). LegacyRandom
        // seed 7919 draws 0.1456, 0.4813, 0.4195, 0.3395, 0.7307:
        // the first float is under the 0.2 taller chance, the fifth
        // (where the old spread-first order drew it) is not, so only
        // the vanilla order grows a two-block column here.
        let feature = SpeleothemFeature {
            base: BASE,
            base_states: Arc::new(BTreeSet::from([BASE])),
            replace: Arc::new(BTreeSet::new()),
            empty_or_water: BTreeSet::from([AIR]),
            // [up][tip, frustum] dry variants; down unused.
            pointed: [
                [Some([Some(TIP_UP), None]), Some([Some(FRUSTUM_UP), None])],
                [None, None],
            ],
            chances: [0.2, 0.0, 0.0, 0.0],
        };
        let mut world = World::default();
        world.cells.insert([0, 63, 0], BASE); // floor only: grows up
        let mut rng = LegacyRandom::new(7919);
        assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(
            world.writes,
            vec![([0, 64, 0], FRUSTUM_UP), ([0, 65, 0], TIP_UP)]
        );
    }

    /// Floats (and the one bounded int) scripted draw by draw; the
    /// rest delegates to `LegacyRandom`.
    struct ScriptedRandom {
        inner: LegacyRandom,
        floats: std::collections::VecDeque<f32>,
        int_bound: i32,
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
            Ok(self.int_bound)
        }
        fn next_long(&mut self) -> i64 {
            self.inner.next_long()
        }
        fn next_boolean(&mut self) -> bool {
            self.inner.next_boolean()
        }
        fn next_float(&mut self) -> f32 {
            self.floats.pop_front().expect("scripted float")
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
                floats: self.floats.clone(),
                int_bound: self.int_bound,
            }
        }
    }

    #[test]
    fn spread_draw_exactly_at_chance_still_spreads() {
        // Vanilla spread gates are `!(nextFloat() > chance)`: a draw
        // equal to the chance spreads. Script: taller 0.9 (no tall),
        // north spread 0.7 == chance, radius2 0.5 == chance with
        // random direction 5 (east), radius3 0.9 (stop), then the
        // other three directions draw 0.9 and do not spread.
        const STONE: BlockStateId = BlockStateId(4);
        let feature = SpeleothemFeature {
            base: BASE,
            base_states: Arc::new(BTreeSet::from([BASE])),
            replace: Arc::new(BTreeSet::from([STONE])),
            empty_or_water: BTreeSet::from([AIR]),
            pointed: [
                [Some([Some(TIP_UP), None]), Some([Some(FRUSTUM_UP), None])],
                [None, None],
            ],
            chances: [0.2, 0.7, 0.5, 0.5],
        };
        let mut world = World::default();
        world.cells.insert([0, 63, 0], BASE); // floor only: grows up
        world.cells.insert([0, 63, -1], STONE); // north of base
        world.cells.insert([1, 63, -1], STONE); // east of that
        let mut rng = ScriptedRandom {
            inner: LegacyRandom::new(1),
            floats: [0.9, 0.7, 0.5, 0.9, 0.9, 0.9, 0.9].into(),
            int_bound: 5,
        };
        assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(
            world.writes,
            vec![
                ([0, 64, 0], TIP_UP),
                ([0, 63, -1], BASE),
                ([1, 63, -1], BASE),
            ]
        );
        assert!(rng.floats.is_empty());
    }

    #[test]
    fn base_cell_is_queried_once_not_three_times() {
        // Regression: `place` fetched the ceiling/floor states to
        // pick a direction, then queried the base cell again for
        // the column gate and a third time in `base_at`. The base
        // cell is the ceiling (down) or floor (up) cell already
        // fetched, so reuse it. Floor-only tall column, spread
        // chance 0: the only block queries are ceiling, floor and
        // the taller check past the origin.
        let feature = SpeleothemFeature {
            base: BASE,
            base_states: Arc::new(BTreeSet::from([BASE])),
            replace: Arc::new(BTreeSet::new()),
            empty_or_water: BTreeSet::from([AIR]),
            pointed: [
                [Some([Some(TIP_UP), None]), Some([Some(FRUSTUM_UP), None])],
                [None, None],
            ],
            chances: [0.2, 0.0, 0.0, 0.0],
        };
        let mut world = World::default();
        world.cells.insert([0, 63, 0], BASE); // floor only: grows up
        let mut rng = LegacyRandom::new(7919);
        assert!(feature.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(
            world.writes,
            vec![([0, 64, 0], FRUSTUM_UP), ([0, 65, 0], TIP_UP)]
        );
        assert_eq!(world.queries, 3);
    }
}
