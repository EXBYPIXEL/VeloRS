//! Vegetation and cave-decoration features: vegetation patches (plain and
//! waterlogged), coral trees/claws, huge mushrooms and multiface growth.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    feature_graph::{FeatureExecutionError, PlacedFeatureDefinition},
    int_range, optional,
    placement::PlacementContext,
    required,
    state_provider::BlockStateProvider,
    tree::{TreeDecoder, TreeResult, kind, read, sample_state, unit_float, write},
    tree_blocks::{self as tb, PosSet, TreeBlocks},
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, random::RandomSource};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Places a nested placed feature with the caller's run budget.
pub(crate) type PlacedPlacer<'a, W, R> = dyn FnMut(
        &PlacedFeatureDefinition,
        &mut W,
        &mut R,
        [i32; 3],
    ) -> TreeResult<bool, <W as FeatureWorld>::Error>
    + 'a;
pub(crate) type PlacedDecoder<'a> =
    dyn Fn(&str, usize, &mut usize) -> Result<PlacedFeatureDefinition, DecodeError> + 'a;

fn query<E>(error: super::placement::PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}

#[derive(Clone, Debug)]
pub struct VegetationPatchFeature {
    replaceable: Arc<BTreeSet<BlockStateId>>,
    ground: BlockStateProvider,
    vegetation: Box<PlacedFeatureDefinition>,
    /// CaveSurface direction: DOWN for floor, UP for ceiling.
    inwards: Direction,
    depth: IntProvider,
    extra_bottom: f32,
    vertical_range: i32,
    vegetation_chance: f32,
    xz_radius: IntProvider,
    extra_edge: f32,
    waterlogged: bool,
    blocks: Arc<TreeBlocks>,
}
impl VegetationPatchFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
        nested: &PlacedDecoder<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let waterlogged = match kind(&object)?.as_str() {
            "minecraft:vegetation_patch" => false,
            "minecraft:waterlogged_vegetation_patch" => true,
            _ => return Err(DecodeError::Field("vegetation patch type")),
        };
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let surface: String = serde_json::from_str(required(&object, "surface")?.get())?;
        let inwards = match surface.as_str() {
            "floor" => Direction::Down,
            "ceiling" => Direction::Up,
            _ => return Err(DecodeError::Field("cave surface")),
        };
        let vegetation = nested(
            required(&object, "vegetation_feature")?.get(),
            depth + 1,
            decoder.remaining,
        )?;
        Ok(Self {
            replaceable: decoder.block_set(required(&object, "replaceable")?)?,
            ground: decoder.provider(required(&object, "ground_state")?)?,
            vegetation: Box::new(vegetation),
            inwards,
            depth: decoder.int_provider(required(&object, "depth")?, 1, 128)?,
            extra_bottom: unit_float(
                required(&object, "extra_bottom_block_chance")?,
                "extra_bottom_block_chance",
            )?,
            vertical_range: int_range(
                required(&object, "vertical_range")?,
                "vertical_range",
                1,
                256,
            )?,
            vegetation_chance: unit_float(
                required(&object, "vegetation_chance")?,
                "vegetation_chance",
            )?,
            xz_radius: IntProvider::decode(
                required(&object, "xz_radius")?,
                depth + 1,
                decoder.remaining,
            )?,
            extra_edge: unit_float(
                required(&object, "extra_edge_column_chance")?,
                "extra_edge_column_chance",
            )?,
            waterlogged,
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
        let x_radius = self.xz_radius.sample(random)?.wrapping_add(1);
        let z_radius = self.xz_radius.sample(random)?.wrapping_add(1);
        let mut surface = self.ground_patch(world, random, origin, x_radius, z_radius)?;
        if self.waterlogged {
            let water = self.water_cells(world, &surface)?;
            let water_state = self
                .blocks
                .default_state("minecraft:water")
                .ok_or(FeatureExecutionError::InvalidState)?;
            for p in water.iter() {
                write(world, p, water_state, 2)?;
            }
            surface = water;
        }
        for p in surface.iter() {
            // Vanilla draws even when the chance is 0; skipping the draw
            // would shift the random stream for every later feature.
            if random.next_float() < self.vegetation_chance {
                self.place_vegetation(world, random, p, nested)?;
            }
        }
        Ok(!surface.is_empty())
    }
    /// Surface cells enclosed on every horizontal side and below, which
    /// the waterlogged patch turns to water. Neighbouring surface cells
    /// share most of their horizontal neighbours, and nothing writes
    /// during the scan, so each neighbour cell is read once and its
    /// state reused for every surface cell it borders instead of being
    /// re-read up to four times.
    fn water_cells<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        surface: &PosSet,
    ) -> TreeResult<PosSet, W::Error> {
        let mut water = PosSet::default();
        let mut neighbour_states: BTreeMap<[i32; 3], BlockStateId> = BTreeMap::new();
        for p in surface.iter() {
            let mut exposed = false;
            for direction in [
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
                Direction::Down,
            ] {
                let q = tb::relative(p, direction, 1);
                let state = match neighbour_states.get(&q) {
                    Some(state) => *state,
                    None => {
                        let state = read(world, q)?;
                        neighbour_states.insert(q, state);
                        state
                    }
                };
                if !world
                    .state_face_sturdy(state, q, direction.opposite())
                    .map_err(query)?
                {
                    exposed = true;
                    break;
                }
            }
            if !exposed {
                water.insert(p);
            }
        }
        Ok(water)
    }
    fn place_vegetation<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        position: [i32; 3],
        nested: &mut PlacedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        let outwards = self.inwards.opposite();
        if !self.waterlogged {
            return nested(
                &self.vegetation,
                world,
                random,
                tb::relative(position, outwards, 1),
            );
        }
        // WaterloggedVegetationPatchFeature passes placementPos.below() to super.
        let below = tb::offset(position, 0, -1, 0);
        if nested(
            &self.vegetation,
            world,
            random,
            tb::relative(below, outwards, 1),
        )? {
            let placed = read(world, position)?;
            if self.blocks.has(placed, tb::WATERLOGGABLE)
                && self.blocks.properties.value(placed, "waterlogged") == Some("false")
            {
                write(world, position, self.blocks.waterlogged(placed, true), 2)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn ground_patch<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        x_radius: i32,
        z_radius: i32,
    ) -> TreeResult<PosSet, W::Error> {
        let inwards = self.inwards;
        let outwards = inwards.opposite();
        let mut surface = PosSet::default();
        let mut dx = x_radius.wrapping_neg();
        while dx <= x_radius {
            let x_edge = dx == x_radius.wrapping_neg() || dx == x_radius;
            let mut dz = z_radius.wrapping_neg();
            while dz <= z_radius {
                let z_edge = dz == z_radius.wrapping_neg() || dz == z_radius;
                let edge = x_edge || z_edge;
                let corner = x_edge && z_edge;
                let edge_not_corner = edge && !corner;
                if !corner
                    && (!edge_not_corner || random.next_float() <= self.extra_edge)
                {
                    let mut pos = tb::offset(origin, dx, 0, dz);
                    // Cache the probed state: nothing writes between the
                    // two searches and the final check, so re-reading the
                    // same cell at each stage only repeats the world lookup.
                    let mut pos_state = read(world, pos)?;
                    let mut pos_is_air = self.blocks.is_air(pos_state);
                    let mut offset = 0;
                    while pos_is_air && offset < self.vertical_range {
                        pos = tb::relative(pos, inwards, 1);
                        offset += 1;
                        pos_state = read(world, pos)?;
                        pos_is_air = self.blocks.is_air(pos_state);
                    }
                    let mut offset = 0;
                    // The last non-air cell stepped out of is exactly the
                    // cell inwards from the air cell the search stops on,
                    // so its probed state is the `below` state checked and
                    // converted next; only a search that never stepped
                    // (air all the way to `vertical_range`) leaves that
                    // cell unprobed.
                    let mut below_state = None;
                    while !pos_is_air && offset < self.vertical_range {
                        below_state = Some(pos_state);
                        pos = tb::relative(pos, outwards, 1);
                        offset += 1;
                        pos_state = read(world, pos)?;
                        pos_is_air = self.blocks.is_air(pos_state);
                    }
                    if pos_is_air {
                        let below = tb::relative(pos, inwards, 1);
                        let below_state = match below_state {
                            Some(state) => state,
                            None => read(world, below)?,
                        };
                        if world
                            .state_face_sturdy(below_state, below, outwards)
                            .map_err(query)?
                        {
                            let depth = self.depth.sample(random)?.wrapping_add(i32::from(
                                random.next_float() < self.extra_bottom,
                            ));
                            if self.place_ground(world, random, below, below_state, depth)? {
                                surface.insert(below);
                            }
                        }
                    }
                }
                dz += 1;
            }
            dx += 1;
        }
        Ok(surface)
    }
    fn place_ground<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        mut below: [i32; 3],
        first_existing: BlockStateId,
        depth: i32,
    ) -> TreeResult<bool, W::Error> {
        for i in 0..depth {
            let state = sample_state(&self.ground, world, random, below)?;
            // The caller just probed the first cell for the sturdy check
            // and sampling a provider state never writes, so its state is
            // still the existing one; deeper layers are read as reached.
            let existing = if i == 0 {
                first_existing
            } else {
                read(world, below)?
            };
            if !self.blocks.same_block(state, existing) {
                if !self.replaceable.contains(&existing) {
                    return Ok(i != 0);
                }
                write(world, below, state, 2)?;
            }
            // Vanilla steps inwards on every layer, even when this layer
            // already is the ground block. Staying put would re-read and
            // re-sample the same cell `depth` times and never convert the
            // replaceable layers underneath it.
            below = tb::relative(below, self.inwards, 1);
        }
        Ok(true)
    }
}

#[derive(Clone, Debug)]
pub struct CoralFeature {
    claw: bool,
    feature: Box<PlacedFeatureDefinition>,
}
impl CoralFeature {
    pub(crate) fn decode(
        json: &str,
        depth: usize,
        remaining: &mut usize,
        nested: &PlacedDecoder<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let claw = match kind(&object)?.as_str() {
            "minecraft:coral_tree" => false,
            "minecraft:coral_claw" => true,
            _ => return Err(DecodeError::Field("coral feature type")),
        };
        Ok(Self {
            claw,
            feature: Box::new(nested(
                required(&object, "feature")?.get(),
                depth + 1,
                remaining,
            )?),
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        nested: &mut PlacedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        let feature = &*self.feature;
        if !self.claw {
            let mut pos = origin;
            let trunk = random.next_int_bound(3)? + 1;
            for _ in 0..trunk {
                if !nested(feature, world, random, pos)? {
                    return Ok(true);
                }
                pos = tb::offset(pos, 0, 1, 0);
            }
            let top = pos;
            let branches = random.next_int_bound(3)? + 2;
            let mut directions = tb::HORIZONTAL;
            tb::shuffle(&mut directions, random)?;
            for &direction in directions.iter().take(branches as usize) {
                let mut pos = tb::relative(top, direction, 1);
                let height = random.next_int_bound(5)? + 2;
                let mut segment = 0;
                let mut j = 0;
                while j < height && nested(feature, world, random, pos)? {
                    segment += 1;
                    pos = tb::offset(pos, 0, 1, 0);
                    if j == 0 || (segment >= 2 && random.next_float() < 0.25) {
                        pos = tb::relative(pos, direction, 1);
                        segment = 0;
                    }
                    j += 1;
                }
            }
            return Ok(true);
        }
        if !nested(feature, world, random, origin)? {
            return Ok(false);
        }
        let claw = tb::HORIZONTAL[random.next_int_bound(4)? as usize];
        let branches = random.next_int_bound(2)? + 2;
        let mut possible = [claw, tb::clockwise(claw), counter_clockwise(claw)];
        tb::shuffle(&mut possible, random)?;
        for &branch in possible.iter().take(branches as usize) {
            let mut pos = origin;
            let sideways = random.next_int_bound(2)? + 1;
            pos = tb::relative(pos, branch, 1);
            let (segment, inway) = if branch == claw {
                (claw, random.next_int_bound(3)? + 2)
            } else {
                pos = tb::offset(pos, 0, 1, 0);
                let options = [branch, Direction::Up];
                let segment = options[random.next_int_bound(2)? as usize];
                (segment, random.next_int_bound(3)? + 3)
            };
            let mut i = 0;
            while i < sideways && nested(feature, world, random, pos)? {
                pos = tb::relative(pos, segment, 1);
                i += 1;
            }
            pos = tb::relative(pos, segment.opposite(), 1);
            pos = tb::offset(pos, 0, 1, 0);
            for _ in 0..inway {
                pos = tb::relative(pos, claw, 1);
                if !nested(feature, world, random, pos)? {
                    break;
                }
                if random.next_float() < 0.25 {
                    pos = tb::offset(pos, 0, 1, 0);
                }
            }
        }
        Ok(true)
    }
}
pub(crate) fn counter_clockwise(direction: Direction) -> Direction {
    match direction {
        Direction::North => Direction::West,
        Direction::East => Direction::North,
        Direction::South => Direction::East,
        Direction::West => Direction::South,
        other => other,
    }
}

#[derive(Clone, Debug)]
pub struct HugeMushroomFeature {
    red: bool,
    cap: BlockStateProvider,
    stem: BlockStateProvider,
    foliage_radius: i32,
    can_place_on: BlockPredicate,
    blocks: Arc<TreeBlocks>,
}
impl HugeMushroomFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let red = match kind(&object)?.as_str() {
            "minecraft:huge_red_mushroom" => true,
            "minecraft:huge_brown_mushroom" => false,
            _ => return Err(DecodeError::Field("huge mushroom type")),
        };
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let cap = decoder.provider(required(&object, "cap_provider")?)?;
        let stem = decoder.provider(required(&object, "stem_provider")?)?;
        let foliage_radius = optional(&object, "foliage_radius")
            .map(super::integer)
            .transpose()?
            .unwrap_or(2);
        let can_place_on = BlockPredicate::decode_with_blocks(
            required(&object, "can_place_on")?.get(),
            depth + 1,
            decoder.remaining,
            Some(bindings),
        )?;
        Ok(Self {
            red,
            cap,
            stem,
            foliage_radius,
            can_place_on,
            blocks,
        })
    }
    fn radius_for_height(&self, tree_height: i32, leaf_radius: i32, yo: i32) -> i32 {
        if self.red {
            if yo < tree_height && yo >= tree_height - 3 {
                leaf_radius
            } else if yo == tree_height {
                // The cap's top layer is one block narrower (see `place`).
                leaf_radius.wrapping_sub(1)
            } else {
                0
            }
        } else if yo <= 3 {
            0
        } else {
            leaf_radius
        }
    }
    fn place_block<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        state: BlockStateId,
        cleared: Option<bool>,
    ) -> TreeResult<(), W::Error> {
        // `cleared` is the clearance pass's verdict for this exact cell:
        // cap and stem cells are a subset of the cleared footprint, each
        // is written at most once, and sampling a provider state never
        // writes, so re-reading the cell would repeat the same lookup.
        let placeable = match cleared {
            Some(placeable) => placeable,
            None => self
                .blocks
                .has(read(world, p)?, tb::AIR | tb::MUSHROOM_REPLACEABLE),
        };
        if placeable {
            write(world, p, state, 3)?;
        }
        Ok(())
    }
    fn faces(&self, state: BlockStateId, faces: &[(&str, bool)]) -> BlockStateId {
        if faces
            .iter()
            .all(|(name, _)| self.blocks.properties.value(state, name).is_some())
        {
            faces.iter().fold(state, |state, (name, value)| {
                self.blocks
                    .with(state, name, if *value { "true" } else { "false" })
                    .unwrap_or(state)
            })
        } else {
            state
        }
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let mut height = random.next_int_bound(3)? + 4;
        if random.next_int_bound(12)? == 0 {
            height *= 2;
        }
        let y = origin[1];
        let min = world.min_y().map_err(query)?;
        let max = world.max_y().map_err(query)?;
        if y < min.wrapping_add(1) || y.wrapping_add(height).wrapping_add(1) > max {
            return Ok(false);
        }
        if !self
            .can_place_on
            .test(world, tb::offset(origin, 0, -1, 0))
            .map_err(query)?
        {
            return Ok(false);
        }
        let r = self.foliage_radius;
        // A stack bitset over the radius-3 footprint (height is at most
        // 12, so dy 0..=12 by dx/dz -3..=3 fits in 637 bits) records
        // which cleared cells `place_block` may write, saving one world
        // read per cap and stem block. Radius 3 is the brown mushroom's
        // shipped cap size, so stopping at the red cap's radius 2 left
        // every brown cap and stem block re-reading its cleared cell.
        // Other radii keep the re-read path.
        let cache_cleared = (0..=3).contains(&r);
        let cleared_index =
            |dx: i32, dy: i32, dz: i32| ((dy * 7 + (dx + 3)) * 7 + (dz + 3)) as usize;
        let mut cleared = [0u64; 10];
        for dy in 0..=height {
            // Clearance is measured against the real height: passing a
            // placeholder would shrink a red cap's checked footprint to
            // the trunk column and let it grow into obstructions.
            let radius = self.radius_for_height(height, r, dy);
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let state = read(world, tb::offset(origin, dx, dy, dz))?;
                    if !self.blocks.has(state, tb::AIR | tb::LEAVES) {
                        return Ok(false);
                    }
                    if cache_cleared && self.blocks.has(state, tb::AIR | tb::MUSHROOM_REPLACEABLE) {
                        let index = cleared_index(dx, dy, dz);
                        cleared[index / 64] |= 1u64 << (index % 64);
                    }
                }
            }
        }
        let cleared_at = |dx: i32, dy: i32, dz: i32| {
            cache_cleared.then(|| {
                let index = cleared_index(dx, dy, dz);
                cleared[index / 64] >> (index % 64) & 1 != 0
            })
        };
        if self.red {
            for dy in height - 3..=height {
                let radius = if dy < height { r } else { r - 1 };
                let center = r - 2;
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        let x_edge = dx == -radius || dx == radius;
                        let z_edge = dz == -radius || dz == radius;
                        if dy >= height || x_edge != z_edge {
                            let p = tb::offset(origin, dx, dy, dz);
                            let state = sample_state(&self.cap, world, random, origin)?;
                            let state = self.faces(
                                state,
                                &[
                                    ("west", dx < -center),
                                    ("east", dx > center),
                                    ("north", dz < -center),
                                    ("south", dz > center),
                                    ("up", dy >= height - 1),
                                ],
                            );
                            self.place_block(world, p, state, cleared_at(dx, dy, dz))?;
                        }
                    }
                }
            }
        } else {
            for dx in -r..=r {
                for dz in -r..=r {
                    let (min_x, max_x, min_z, max_z) = (dx == -r, dx == r, dz == -r, dz == r);
                    let x_edge = min_x || max_x;
                    let z_edge = min_z || max_z;
                    if !x_edge || !z_edge {
                        let p = tb::offset(origin, dx, height, dz);
                        let west = min_x || (z_edge && dx == 1 - r);
                        let east = max_x || (z_edge && dx == r - 1);
                        let north = min_z || (x_edge && dz == 1 - r);
                        let south = max_z || (x_edge && dz == r - 1);
                        let state = sample_state(&self.cap, world, random, origin)?;
                        let state = self.faces(
                            state,
                            &[
                                ("west", west),
                                ("east", east),
                                ("north", north),
                                ("south", south),
                            ],
                        );
                        self.place_block(world, p, state, cleared_at(dx, height, dz))?;
                    }
                }
            }
        }
        for dy in 0..height {
            let state = sample_state(&self.stem, world, random, origin)?;
            self.place_block(
                world,
                tb::offset(origin, 0, dy, 0),
                state,
                cleared_at(0, dy, 0),
            )?;
        }
        Ok(true)
    }
}

/// Vanilla validates the block's class and takes its spreader from the same class.
fn multiface_class(
    classes: Option<&super::block_feature::MultifaceClasses>,
    name: &str,
) -> Result<bool, DecodeError> {
    match classes {
        Some(classes) => classes
            .sculk(name)
            .ok_or(DecodeError::Field("multiface spreadeable block")),
        // A bundle without `block-behaviours.json` exports no class chain, so
        // only vanilla's two blocks can be told apart: a mod's copy of one of
        // their templates is indistinguishable by name.
        None => match name {
            "minecraft:glow_lichen" => Ok(false),
            "minecraft:sculk_vein" => Ok(true),
            _ => Err(DecodeError::Field("multiface spreadeable block")),
        },
    }
}
#[derive(Clone, Debug)]
pub struct MultifaceGrowthFeature {
    block: BlockStateId,
    sculk: bool,
    search_range: i32,
    directions: Vec<Direction>,
    chance_of_spreading: f32,
    can_be_placed_on: Arc<BTreeSet<BlockStateId>>,
    blocks: Arc<TreeBlocks>,
}
#[derive(Clone, Copy)]
enum Spread {
    SamePosition,
    SamePlane,
    WrapAround,
}
impl MultifaceGrowthFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:multiface_growth" {
            return Err(DecodeError::Field("multiface growth type"));
        }
        let blocks = bindings.tree_blocks()?;
        let name = super::density::identifier(&serde_json::from_str::<String>(
            required(&object, "block")?.get(),
        )?)?;
        // Native resolves the name against every registered block
        // (BuiltInRegistries.BLOCK) and only then checks its class, so a mod's
        // block gets here too.
        let block = bindings
            .registry()
            .default_state(&name)
            .ok_or(DecodeError::Field("multiface block"))?;
        let sculk = multiface_class(bindings.multiface_classes.as_ref(), &name)?;
        let flag = |key: &str| -> Result<bool, DecodeError> {
            Ok(optional(&object, key)
                .map(|raw| serde_json::from_str::<bool>(raw.get()))
                .transpose()?
                .unwrap_or(false))
        };
        let mut directions = Vec::new();
        if flag("can_place_on_ceiling")? {
            directions.push(Direction::Up);
        }
        if flag("can_place_on_floor")? {
            directions.push(Direction::Down);
        }
        if flag("can_place_on_wall")? {
            directions.extend(tb::HORIZONTAL);
        }
        Ok(Self {
            block,
            sculk,
            search_range: optional(&object, "search_range")
                .map(|raw| int_range(raw, "search_range", 1, 64))
                .transpose()?
                .unwrap_or(10),
            directions,
            chance_of_spreading: optional(&object, "chance_of_spreading")
                .map(|raw| unit_float(raw, "chance_of_spreading"))
                .transpose()?
                .unwrap_or(0.5),
            can_be_placed_on: super::block_predicate::PredicateBlockResolver::predicate_block_set(
                bindings,
                required(&object, "can_be_placed_on")?.get(),
            )?,
            blocks,
        })
    }
    fn air_or_water(&self, state: BlockStateId) -> bool {
        self.blocks.has(state, tb::AIR | tb::WATER_BLOCK)
    }
    fn is_block(&self, state: BlockStateId) -> bool {
        self.blocks.same_block(state, self.block)
    }
    fn has_face(&self, state: BlockStateId, face: Direction) -> bool {
        self.blocks
            .properties
            .value(state, tb::direction_name(face))
            == Some("true")
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let here = read(world, origin)?;
        if !self.air_or_water(here) {
            return Ok(false);
        }
        debug_assert!(self.directions.len() <= Direction::ALL.len());
        let direction_count = self.directions.len();
        let mut directions = [Direction::Up; Direction::ALL.len()];
        directions[..direction_count].copy_from_slice(&self.directions);
        tb::shuffle(&mut directions[..direction_count], random)?;
        // The shuffle draws only from `random`, so `here` is still the
        // origin's state; reading it again would repeat the same lookup.
        if self.place_growth(world, random, origin, here, &directions[..direction_count])? {
            return Ok(true);
        }
        for &search in &directions[..direction_count] {
            let mut placement = [Direction::Up; Direction::ALL.len()];
            let mut placement_count = 0;
            for &direction in &self.directions {
                if direction != search.opposite() {
                    placement[placement_count] = direction;
                    placement_count += 1;
                }
            }
            tb::shuffle(&mut placement[..placement_count], random)?;
            for _ in 0..self.search_range {
                // Native setWithOffset(origin, ...) revisits the first neighbor.
                let pos = tb::relative(origin, search, 1);
                let state = read(world, pos)?;
                if !self.air_or_water(state) && !self.is_block(state) {
                    break;
                }
                if self.place_growth(world, random, pos, state, &placement[..placement_count])? {
                    return Ok(true);
                }
                // A failed attempt writes nothing and draws no random (the
                // spreading draw happens only after a write), and every
                // retry revisits this same cell with the same placement
                // order, so it would re-read the same states and fail the
                // same way. Stop after the first attempt instead of
                // repeating it `search_range` times.
                break;
            }
        }
        Ok(false)
    }
    fn place_growth<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        pos: [i32; 3],
        old: BlockStateId,
        directions: &[Direction],
    ) -> TreeResult<bool, W::Error> {
        for &direction in directions {
            let neighbor = read(world, tb::relative(pos, direction, 1))?;
            if self.can_be_placed_on.contains(&neighbor) {
                // Vanilla only places when `getStateForPlacement` yields a
                // state and otherwise keeps trying the remaining directions:
                // growth that already has this face (or cannot attach here)
                // can still gain another face in the same attempt.
                let Some(state) = self.state_for_placement(world, old, pos, direction)? else {
                    continue;
                };
                write(world, pos, state, 3)?;
                world.mark_postprocessing(pos).map_err(query)?;
                if random.next_float() < self.chance_of_spreading {
                    let mut all = Direction::ALL;
                    tb::shuffle(&mut all, random)?;
                    for spread in all {
                        if self.spread(world, state, pos, direction, spread)? {
                            break;
                        }
                    }
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn valid_for_placement<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        old: BlockStateId,
        pos: [i32; 3],
        direction: Direction,
    ) -> TreeResult<bool, W::Error> {
        if self.is_block(old) && self.has_face(old, direction) {
            return Ok(false);
        }
        world.attachment_at(pos, direction).map_err(query)
    }
    fn state_for_placement<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        old: BlockStateId,
        pos: [i32; 3],
        direction: Direction,
    ) -> TreeResult<Option<BlockStateId>, W::Error> {
        if !self.valid_for_placement(world, old, pos, direction)? {
            return Ok(None);
        }
        Ok(Some(self.state_after_validation(old, direction)?))
    }
    /// The placement state for a cell `valid_for_placement` already
    /// approved: no write happens between that check and this call, so
    /// re-validating would only repeat the attachment query.
    fn state_after_validation<E>(
        &self,
        old: BlockStateId,
        direction: Direction,
    ) -> TreeResult<BlockStateId, E> {
        let state = if self.is_block(old) {
            old
        } else if self.blocks.has(old, tb::WATER_SOURCE) {
            self.blocks.waterlogged(self.block, true)
        } else {
            self.block
        };
        self.blocks
            .with(state, tb::direction_name(direction), "true")
            .ok_or(FeatureExecutionError::InvalidState)
    }
    fn spread_types(&self) -> [Spread; 3] {
        [Spread::SamePosition, Spread::SamePlane, Spread::WrapAround]
    }
    /// spreadFromFaceTowardDirection with postProcess = true.
    fn spread<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        state: BlockStateId,
        pos: [i32; 3],
        from: Direction,
        direction: Direction,
    ) -> TreeResult<bool, W::Error> {
        if tb::Axis::of(direction) == tb::Axis::of(from) {
            return Ok(false);
        }
        let other_source = self.sculk && !self.blocks.has(state, tb::SCULK_VEIN);
        if !(other_source || (self.has_face(state, from) && !self.has_face(state, direction))) {
            return Ok(false);
        }
        for kind in self.spread_types() {
            let (target, face) = match kind {
                Spread::SamePosition => (pos, direction),
                Spread::SamePlane => (tb::relative(pos, direction, 1), from),
                Spread::WrapAround => (
                    tb::relative(tb::relative(pos, direction, 1), from, 1),
                    direction.opposite(),
                ),
            };
            // `can_spread_into` already read and validated the target
            // cell and nothing writes before the placement below, so its
            // probe is handed over instead of re-reading the cell and
            // repeating the attachment query.
            if let Some(old) = self.can_spread_into(world, pos, target, face)? {
                let new = self.state_after_validation(old, face)?;
                world.mark_postprocessing(target).map_err(query)?;
                return write(world, target, new, 2);
            }
        }
        Ok(false)
    }
    /// The target's existing state when it can be spread into, so the
    /// caller places from this probe instead of reading the cell again.
    fn can_spread_into<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        source: [i32; 3],
        target: [i32; 3],
        face: Direction,
    ) -> TreeResult<Option<BlockStateId>, W::Error> {
        let existing = read(world, target)?;
        let replaceable = if self.sculk {
            let against = read(world, tb::relative(target, face, 1))?;
            if self.blocks.has(against, tb::SCULK_BLOCKER) {
                false
            } else {
                let mut blocked = false;
                if tb::dist_manhattan(source, target) == 2 {
                    let neighbor = tb::relative(source, face.opposite(), 1);
                    let state = read(world, neighbor)?;
                    blocked = world
                        .state_face_sturdy(state, neighbor, face)
                        .map_err(query)?;
                }
                if blocked
                    || (self.blocks.has(existing, tb::ANY_FLUID)
                        && !self.blocks.has(existing, tb::WATER_SOURCE))
                    || self.blocks.has(existing, tb::FIRE)
                {
                    false
                } else {
                    self.blocks.has(existing, tb::REPLACEABLE) || self.default_replaceable(existing)
                }
            }
        } else {
            self.default_replaceable(existing)
        };
        Ok((replaceable && self.valid_for_placement(world, existing, target, face)?)
            .then_some(existing))
    }
    fn default_replaceable(&self, existing: BlockStateId) -> bool {
        self.blocks.is_air(existing)
            || self.is_block(existing)
            || (self.blocks.has(existing, tb::WATER_BLOCK)
                && self.blocks.has(existing, tb::WATER_SOURCE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        block_placement::BlockPlacementBindings,
        block_properties::BlockPropertiesRegistry,
        collision::CachedCollisionRegistry,
        registry::BlockRegistry,
        worldgen::{
            block_feature::MultifaceClasses,
            state_provider::{StateProviderBindings, StateProviderCatalog},
        },
    };
    use horizon_core::nbt::Tag;
    use std::collections::{BTreeMap, BTreeSet};

    /// Vanilla accepts a block by class (`MultifaceSpreadeableBlock`) and takes
    /// its spreader from the class too (`SculkVeinBlock`'s is the sculk one), so
    /// a mod's own block gets the answer of the vanilla block it copies.
    #[test]
    fn multiface_growth_reads_the_blocks_class() {
        let classes = MultifaceClasses::from_names(
            &[
                "minecraft:glow_lichen",
                "minecraft:sculk_vein",
                "example:glow_template",
                "example:sculk_template",
            ],
            &[
                "minecraft:sculk_vein",
                "example:sculk_template",
                "example:sculk_only",
            ],
        );
        assert!(matches!(
            multiface_class(Some(&classes), "example:glow_template"),
            Ok(false)
        ));
        assert!(matches!(
            multiface_class(Some(&classes), "example:sculk_template"),
            Ok(true)
        ));
        assert!(multiface_class(Some(&classes), "minecraft:stone").is_err());
        // A sculk class alone is no `MultifaceSpreadeableBlock`.
        assert!(multiface_class(Some(&classes), "example:sculk_only").is_err());
        // A bundle without a class chain answers for vanilla's own blocks only.
        assert!(matches!(
            multiface_class(None, "minecraft:glow_lichen"),
            Ok(false)
        ));
        assert!(matches!(
            multiface_class(None, "minecraft:sculk_vein"),
            Ok(true)
        ));
        assert!(multiface_class(None, "example:glow_template").is_err());
    }

    /// Bindings over a registry that also registers a mod's multiface block.
    #[cfg(test)]
    fn modded_multiface_bindings() -> FeatureBlockBindings<'static> {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
            "example:glow_template",
        ];
        let mut states: Vec<Tag> = names[..4]
            .iter()
            .map(|name| Tag::String((*name).into()))
            .collect();
        // The mod multiface block carries all 2^6 face combinations in
        // Cartesian order (bit per face), all-false first, so its default
        // state stays index 4 and face transitions resolve like vanilla's.
        for code in 0..64 {
            let mut props = BTreeMap::new();
            for (bit, face) in ["down", "east", "north", "south", "up", "west"]
                .iter()
                .enumerate()
            {
                props.insert(
                    (*face).into(),
                    Tag::String(
                        if code >> bit & 1 == 1 {
                            "true"
                        } else {
                            "false"
                        }
                        .into(),
                    ),
                );
            }
            states.push(Tag::compound([
                ("id", Tag::String("example:glow_template".into())),
                ("properties", Tag::Compound(props)),
            ]));
        }
        let pale_moss_default = states.len() as i32;
        // Placement binds all 2 * 3^4 moss-carpet transitions even when no moss
        // carpet is placed. These are synthetic states, not prepared game data.
        for bottom in ["false", "true"] {
            for code in 0..81 {
                let mut n = code;
                let mut props = BTreeMap::from([("bottom".into(), Tag::String(bottom.into()))]);
                for side in ["north", "east", "south", "west"] {
                    props.insert(
                        side.into(),
                        Tag::String(["none", "low", "tall"][n % 3].into()),
                    );
                    n /= 3;
                }
                states.push(Tag::compound([
                    ("id", Tag::String("minecraft:pale_moss_carpet".into())),
                    ("properties", Tag::Compound(props)),
                ]));
            }
        }
        let mut defaults: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(index, name)| ((*name).into(), Tag::Int(index as i32)))
            .collect();
        defaults.insert(
            "minecraft:pale_moss_carpet".into(),
            Tag::Int(pale_moss_default),
        );
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap();
        // The bindings borrow the registry for as long as a test holds them.
        let registry: &'static BlockRegistry = Box::leak(Box::new(registry));
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(vec![])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let collision_tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&collision_tag, registry).unwrap();
        let blocks = names
            .iter()
            .copied()
            .chain(["minecraft:pale_moss_carpet"])
            .map(|name| (name.into(), Tag::Byte(0)))
            .collect();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("blocks", Tag::Compound(blocks)),
                ("occlusion", collision_tag),
            ]),
            &collisions,
        )
        .unwrap();
        let providers =
            StateProviderBindings::new(registry, BTreeSet::new(), &BTreeMap::new()).unwrap();
        let catalog = StateProviderCatalog::from_resources(&BTreeMap::new()).unwrap();
        let placement =
            BlockPlacementBindings::new(registry, &properties, &BTreeSet::new(), &BTreeSet::new())
                .unwrap();
        FeatureBlockBindings::new(registry, BTreeSet::new())
            .unwrap()
            .with_block_properties(&properties)
            .unwrap()
            .with_state_providers(providers, catalog, placement)
            .unwrap()
            .with_multiface_classes(MultifaceClasses::from_names(
                &["minecraft:glow_lichen", "example:glow_template"],
                &[],
            ))
    }

    /// The decoder takes a registered mod multiface block end to end.
    #[test]
    fn multiface_growth_decodes_a_mod_block() {
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:multiface_growth","block":"example:glow_template","can_place_on_floor":true,"can_be_placed_on":"minecraft:stone"}"#;
        let feature = MultifaceGrowthFeature::decode(json, &bindings).unwrap();
        // `example:glow_template` is the fifth fixture name, so state 4.
        assert_eq!(feature.block, BlockStateId(4));
    }

    /// A name the block registry lacks fails before the class is read.
    #[test]
    fn multiface_growth_resolves_the_name_before_the_class() {
        let bindings = modded_multiface_bindings();
        // `minecraft:glow_lichen` carries the class, so only its name can fail.
        let json = r#"{"type":"minecraft:multiface_growth","block":"minecraft:glow_lichen","can_place_on_floor":true,"can_be_placed_on":"minecraft:stone"}"#;
        assert!(matches!(
            MultifaceGrowthFeature::decode(json, &bindings),
            Err(DecodeError::Field("multiface block"))
        ));
    }

    /// An all-air world that counts block reads and writes. State 0 is
    /// `minecraft:air`, the fixture registry's first name.
    struct CountingAirWorld {
        reads: usize,
        writes: usize,
    }
    impl FeatureWorld for CountingAirWorld {
        type Error = std::convert::Infallible;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            self.reads += 1;
            Ok(BlockStateId(0))
        }
        fn set_block(
            &mut self,
            _position: [i32; 3],
            _state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.writes += 1;
            Ok(true)
        }
    }
    impl PlacementContext for CountingAirWorld {
        fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
            crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
            Ok(-64)
        }
        fn max_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
            Ok(319)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
            Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
        }
        fn state_face_sturdy(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
            _direction: Direction,
        ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
            Ok(false)
        }
    }

    /// The native search revisits the same neighbour cell `search_range`
    /// times, but a failed attempt writes nothing and draws no random, so
    /// the retries can only re-read the same states and fail again. One
    /// attempt per direction must give the same result, the same random
    /// stream and far fewer reads: origin, its floor neighbour, the
    /// searched cell and that cell's floor neighbour.
    #[test]
    fn multiface_growth_does_not_retry_a_failed_search_cell() {
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:multiface_growth","block":"example:glow_template","search_range":64,"can_place_on_floor":true,"can_be_placed_on":"minecraft:stone"}"#;
        let feature = MultifaceGrowthFeature::decode(json, &bindings).unwrap();
        let mut world = CountingAirWorld {
            reads: 0,
            writes: 0,
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed = feature.place(&mut world, &mut random, [0, 64, 0]);
        assert!(matches!(placed, Ok(false)));
        assert_eq!(world.reads, 4);
        assert_eq!(world.writes, 0);
        // No draw was consumed, so the stream is where a fresh one starts.
        assert_eq!(
            random.next_int(),
            horizon_core::random::LegacyRandom::new(42).next_int()
        );
    }

    /// `place_growth` must keep trying directions when the first
    /// `can_be_placed_on` neighbour's face is already present: vanilla
    /// places only when `getStateForPlacement` yields a state and otherwise
    /// continues the loop, so growth on the floor can still gain the
    /// ceiling face in the same attempt. State 3 is `minecraft:stone`
    /// above and below; the existing growth is state 5, the fixture's
    /// `example:glow_template` with only `down=true` (default 4 plus bit
    /// 0), so adding `up` (bit 4) writes state 21. Spreading chance 0
    /// still draws once, as vanilla does.
    #[test]
    fn multiface_growth_tries_next_direction_when_first_face_present() {
        struct StoneAboveBelowWorld {
            writes: Vec<([i32; 3], BlockStateId)>,
        }
        impl FeatureWorld for StoneAboveBelowWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                Ok(BlockStateId(if position[1] == 63 || position[1] == 65 {
                    3
                } else {
                    0
                }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                Ok(true)
            }
        }
        impl PlacementContext for StoneAboveBelowWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(false)
            }
            fn attachment_at(
                &mut self,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(true)
            }
            fn mark_postprocessing(
                &mut self,
                _position: [i32; 3],
            ) -> Result<(), crate::worldgen::placement::PlacementQueryError> {
                Ok(())
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:multiface_growth","block":"example:glow_template","chance_of_spreading":0,"can_place_on_floor":true,"can_place_on_ceiling":true,"can_be_placed_on":"minecraft:stone"}"#;
        let feature = MultifaceGrowthFeature::decode(json, &bindings).unwrap();
        let mut world = StoneAboveBelowWorld { writes: Vec::new() };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed = feature.place_growth(
            &mut world,
            &mut random,
            [0, 64, 0],
            BlockStateId(5),
            &[Direction::Down, Direction::Up],
        );
        assert!(matches!(placed, Ok(true)));
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(21))]);
        let mut expected = horizon_core::random::LegacyRandom::new(42);
        expected.next_float();
        assert_eq!(random.next_int(), expected.next_int());
    }

    /// The ground search must not re-read the cell it just probed: with a
    /// radius of 1 and no edge chance only the centre column runs, probing
    /// the origin and the five cells below it (`vertical_range`), then the
    /// cell under the stopping point for the sturdy check. The second
    /// search and the final air check reuse the cached probe, so seven
    /// reads in total and no writes. The four edge-not-corner columns
    /// still draw for `extra_edge_column_chance` even at chance 0, as
    /// vanilla does, and are then skipped.
    #[test]
    fn vegetation_patch_ground_search_does_not_reread_probed_cell() {
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:vegetation_patch","surface":"floor","depth":1,"extra_bottom_block_chance":0,"vertical_range":5,"vegetation_chance":0,"xz_radius":0,"extra_edge_column_chance":0,"replaceable":"minecraft:stone","ground_state":{"id":"minecraft:stone"},"vegetation_feature":{}}"#;
        let nested = |_: &str, _: usize, _: &mut usize| {
            PlacedFeatureDefinition::from_json(
                r#"{"feature":{"type":"minecraft:no_op"},"placement":[]}"#,
            )
        };
        let feature =
            VegetationPatchFeature::decode(json, &bindings, 0, &mut 65536, &nested).unwrap();
        let mut world = CountingAirWorld {
            reads: 0,
            writes: 0,
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let surface = feature
            .ground_patch(&mut world, &mut random, [0, 64, 0], 1, 1)
            .unwrap();
        assert!(surface.is_empty());
        assert_eq!(world.reads, 7);
        assert_eq!(world.writes, 0);
        let mut expected = horizon_core::random::LegacyRandom::new(42);
        for _ in 0..4 {
            expected.next_float();
        }
        assert_eq!(random.next_int(), expected.next_int());
    }

    /// Vanilla draws for `extra_edge_column_chance`,
    /// `extra_bottom_block_chance` and `vegetation_chance` even when
    /// they are 0, so a zero-chance patch must leave the random stream
    /// exactly where vanilla leaves it: four edge-column draws, one
    /// extra-bottom draw for the centre column and one vegetation draw
    /// for its surface position, with no vegetation placed. State 3 is
    /// `minecraft:stone` and state 0 is air in the fixture registry.
    /// The centre column probes the origin, the stone under it and the
    /// origin again stepping back out; the sturdy check and the first
    /// ground layer reuse that stone probe instead of re-reading the
    /// cell twice more, so three reads in total.
    #[test]
    fn vegetation_patch_zero_chances_still_draw_like_vanilla() {
        struct StoneBelowWorld {
            reads: usize,
            writes: usize,
        }
        impl FeatureWorld for StoneBelowWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                Ok(BlockStateId(if position[1] < 64 { 3 } else { 0 }))
            }
            fn set_block(
                &mut self,
                _position: [i32; 3],
                _state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes += 1;
                Ok(true)
            }
        }
        impl PlacementContext for StoneBelowWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(true)
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:vegetation_patch","surface":"floor","depth":1,"extra_bottom_block_chance":0,"vertical_range":5,"vegetation_chance":0,"xz_radius":0,"extra_edge_column_chance":0,"replaceable":"minecraft:stone","ground_state":{"id":"minecraft:stone"},"vegetation_feature":{}}"#;
        let nested = |_: &str, _: usize, _: &mut usize| {
            PlacedFeatureDefinition::from_json(
                r#"{"feature":{"type":"minecraft:no_op"},"placement":[]}"#,
            )
        };
        let feature =
            VegetationPatchFeature::decode(json, &bindings, 0, &mut 65536, &nested).unwrap();
        let mut world = StoneBelowWorld {
            reads: 0,
            writes: 0,
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let mut nested_calls = 0;
        let mut placer = |_: &PlacedFeatureDefinition,
                          _: &mut StoneBelowWorld,
                          _: &mut horizon_core::random::LegacyRandom,
                          _: [i32; 3]|
         -> TreeResult<bool, std::convert::Infallible> {
            nested_calls += 1;
            Ok(true)
        };
        let placed = feature.place(&mut world, &mut random, [0, 64, 0], &mut placer);
        assert!(matches!(placed, Ok(true)));
        assert_eq!(nested_calls, 0);
        assert_eq!(world.reads, 3);
        // Ground state already matches the stone below, so no writes.
        assert_eq!(world.writes, 0);
        let mut expected = horizon_core::random::LegacyRandom::new(42);
        for _ in 0..6 {
            expected.next_float();
        }
        assert_eq!(random.next_int(), expected.next_int());
    }

    /// A stone column inside the cap's footprint must stop a huge red
    /// mushroom before it writes anything: clearance covers the cap
    /// layers at the full foliage radius, one narrower on top, not just
    /// the trunk column. State 3 is `minecraft:stone` in the fixture
    /// registry, state 0 is air.
    #[test]
    fn huge_red_mushroom_clearance_covers_the_cap_footprint() {
        struct ObstructedColumnWorld {
            writes: usize,
        }
        impl FeatureWorld for ObstructedColumnWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                Ok(BlockStateId(
                    if position[0] == 2 && position[2] == 0 {
                        3
                    } else {
                        0
                    },
                ))
            }
            fn set_block(
                &mut self,
                _position: [i32; 3],
                _state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes += 1;
                Ok(true)
            }
        }
        impl PlacementContext for ObstructedColumnWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn max_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(319)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(false)
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:huge_red_mushroom","cap_provider":{"id":"minecraft:stone"},"stem_provider":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:true"}}"#;
        let feature = HugeMushroomFeature::decode(json, &bindings, 0, &mut 65536).unwrap();
        assert_eq!(feature.radius_for_height(6, 2, 2), 0);
        assert_eq!(feature.radius_for_height(6, 2, 3), 2);
        assert_eq!(feature.radius_for_height(6, 2, 5), 2);
        assert_eq!(feature.radius_for_height(6, 2, 6), 1);
        let mut world = ObstructedColumnWorld { writes: 0 };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed = feature.place(&mut world, &mut random, [0, 64, 0]);
        assert!(matches!(placed, Ok(false)));
        assert_eq!(world.writes, 0);
    }

    /// Placing a huge red mushroom in open air must read each cell once:
    /// the clearance pass already visited every cap and stem cell, so
    /// `place_block` reuses its verdict instead of re-reading the cell it
    /// is about to write. Clearance reads the trunk column below the cap
    /// (`height - 3` cells), three 5x5 cap layers and the 3x3 top
    /// (`height + 81` in total); writes are the 36 ring cells of those
    /// layers, the 9 top cells and the `height` stem cells. The simple
    /// providers draw no random, so the stream ends where the two height
    /// draws leave it.
    #[test]
    fn huge_red_mushroom_does_not_reread_cleared_cells() {
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:huge_red_mushroom","cap_provider":{"id":"minecraft:stone"},"stem_provider":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:true"}}"#;
        let feature = HugeMushroomFeature::decode(json, &bindings, 0, &mut 65536).unwrap();
        let mut expected = horizon_core::random::LegacyRandom::new(42);
        let mut height = expected.next_int_bound(3).unwrap() + 4;
        if expected.next_int_bound(12).unwrap() == 0 {
            height *= 2;
        }
        let mut world = CountingAirWorld {
            reads: 0,
            writes: 0,
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed = feature.place(&mut world, &mut random, [0, 64, 0]);
        assert!(matches!(placed, Ok(true)));
        assert_eq!(world.reads, (height + 81) as usize);
        assert_eq!(world.writes, (height + 45) as usize);
        assert_eq!(random.next_int(), expected.next_int());
    }

    /// The brown mushroom's shipped cap radius is 3 (a 7x7 canopy), so
    /// the cleared-cell cache must cover radius 3 too: placing one in
    /// open air reads each cell once, in the clearance pass only.
    /// Clearance reads the trunk column up to dy 3, then a 7x7 layer
    /// for every dy from 4 to `height` (`4 + (height - 3) * 49` in
    /// total); writes are the 45 non-corner cap cells and the `height`
    /// stem cells. Before the cache covered radius 3, `place_block`
    /// re-read all `height + 45` written cells. The simple providers
    /// draw no random, so the stream ends where the two height draws
    /// leave it.
    #[test]
    fn huge_brown_mushroom_does_not_reread_cleared_cells() {
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:huge_brown_mushroom","cap_provider":{"id":"minecraft:stone"},"stem_provider":{"id":"minecraft:stone"},"foliage_radius":3,"can_place_on":{"type":"minecraft:true"}}"#;
        let feature = HugeMushroomFeature::decode(json, &bindings, 0, &mut 65536).unwrap();
        let mut expected = horizon_core::random::LegacyRandom::new(42);
        let mut height = expected.next_int_bound(3).unwrap() + 4;
        if expected.next_int_bound(12).unwrap() == 0 {
            height *= 2;
        }
        let mut world = CountingAirWorld {
            reads: 0,
            writes: 0,
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed = feature.place(&mut world, &mut random, [0, 64, 0]);
        assert!(matches!(placed, Ok(true)));
        assert_eq!(world.reads, (4 + (height - 3) * 49) as usize);
        assert_eq!(world.writes, (height + 45) as usize);
        assert_eq!(random.next_int(), expected.next_int());
    }

    /// `place_ground` must step inwards on every layer, including a
    /// surface layer that already is the ground block: otherwise it
    /// re-reads that one cell `depth` times and the replaceable layers
    /// underneath are never converted. State 3 is `minecraft:stone`
    /// (the ground) at y=63; state 4, the fixture's mod block, is the
    /// replaceable block below it, so depth 3 writes at y=62 and y=61.
    /// The caller hands over its probe of the surface cell, so only the
    /// two deeper layers are read. The simple ground provider draws no
    /// random.
    #[test]
    fn vegetation_patch_place_ground_steps_past_same_block_surface() {
        struct SameSurfaceWorld {
            reads: usize,
            writes: Vec<[i32; 3]>,
        }
        impl FeatureWorld for SameSurfaceWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                Ok(BlockStateId(if position[1] == 63 { 3 } else { 4 }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                _state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push(position);
                Ok(true)
            }
        }
        impl PlacementContext for SameSurfaceWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(true)
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:vegetation_patch","surface":"floor","depth":3,"extra_bottom_block_chance":0,"vertical_range":5,"vegetation_chance":0,"xz_radius":0,"extra_edge_column_chance":0,"replaceable":"example:glow_template","ground_state":{"id":"minecraft:stone"},"vegetation_feature":{}}"#;
        let nested = |_: &str, _: usize, _: &mut usize| {
            PlacedFeatureDefinition::from_json(
                r#"{"feature":{"type":"minecraft:no_op"},"placement":[]}"#,
            )
        };
        let feature =
            VegetationPatchFeature::decode(json, &bindings, 0, &mut 65536, &nested).unwrap();
        let mut world = SameSurfaceWorld {
            reads: 0,
            writes: Vec::new(),
        };
        let mut random = horizon_core::random::LegacyRandom::new(42);
        let placed =
            feature.place_ground(&mut world, &mut random, [0, 63, 0], BlockStateId(3), 3);
        assert!(matches!(placed, Ok(true)));
        assert_eq!(world.reads, 2);
        assert_eq!(world.writes, [[0, 62, 0], [0, 61, 0]]);
        assert_eq!(
            random.next_int(),
            horizon_core::random::LegacyRandom::new(42).next_int()
        );
    }

    /// Spreading onto the same cell must probe it once: the
    /// spreadability check already read the target and validated its
    /// attachment, so placement reuses that verdict instead of
    /// re-reading the cell and repeating the attachment query. State 5
    /// is the fixture's `example:glow_template` with only `down=true`
    /// (default 4 plus bit 0); spreading east adds bit 1, writing
    /// state 7 at the same position.
    #[test]
    fn multiface_spread_does_not_reprobe_the_target_cell() {
        struct CountingGrowthWorld {
            reads: usize,
            attachment_queries: usize,
            writes: Vec<([i32; 3], BlockStateId)>,
        }
        impl FeatureWorld for CountingGrowthWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                Ok(BlockStateId(if position == [0, 64, 0] { 5 } else { 0 }))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                self.writes.push((position, state));
                Ok(true)
            }
        }
        impl PlacementContext for CountingGrowthWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(false)
            }
            fn attachment_at(
                &mut self,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                self.attachment_queries += 1;
                Ok(true)
            }
            fn mark_postprocessing(
                &mut self,
                _position: [i32; 3],
            ) -> Result<(), crate::worldgen::placement::PlacementQueryError> {
                Ok(())
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:multiface_growth","block":"example:glow_template","can_place_on_floor":true,"can_be_placed_on":"minecraft:stone"}"#;
        let feature = MultifaceGrowthFeature::decode(json, &bindings).unwrap();
        let mut world = CountingGrowthWorld {
            reads: 0,
            attachment_queries: 0,
            writes: Vec::new(),
        };
        let spread = feature.spread(
            &mut world,
            BlockStateId(5),
            [0, 64, 0],
            Direction::Down,
            Direction::East,
        );
        assert!(matches!(spread, Ok(true)));
        assert_eq!(world.reads, 1);
        assert_eq!(world.attachment_queries, 1);
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(7))]);
    }

    /// The waterlogged enclosure scan must read each neighbour cell
    /// once: adjacent surface cells border the same horizontal
    /// neighbours, and nothing writes during the scan. A 5x5 surface
    /// without its corners (21 cells, as `ground_patch` yields for
    /// radius 2) has 37 distinct horizontal neighbours and 21 cells
    /// below, so 58 reads with every face sturdy; re-reading per
    /// surface cell would take 21 * 5 = 105.
    #[test]
    fn waterlogged_patch_reads_each_neighbour_cell_once() {
        struct SturdyWorld {
            reads: usize,
        }
        impl FeatureWorld for SturdyWorld {
            type Error = std::convert::Infallible;
            fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
                self.reads += 1;
                Ok(BlockStateId(3))
            }
            fn set_block(
                &mut self,
                _position: [i32; 3],
                _state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, Self::Error> {
                Ok(true)
            }
        }
        impl PlacementContext for SturdyWorld {
            fn generation(&self) -> crate::worldgen::anchor::WorldGenerationContext {
                crate::worldgen::anchor::WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _kind: crate::heightmap::HeightmapType,
                _x: i32,
                _z: i32,
            ) -> Result<i32, crate::worldgen::placement::PlacementQueryError> {
                Err(crate::worldgen::placement::PlacementQueryError::Unavailable)
            }
            fn state_face_sturdy(
                &mut self,
                _state: BlockStateId,
                _position: [i32; 3],
                _direction: Direction,
            ) -> Result<bool, crate::worldgen::placement::PlacementQueryError> {
                Ok(true)
            }
        }
        let bindings = modded_multiface_bindings();
        let json = r#"{"type":"minecraft:waterlogged_vegetation_patch","surface":"floor","depth":1,"extra_bottom_block_chance":0,"vertical_range":5,"vegetation_chance":0,"xz_radius":1,"extra_edge_column_chance":0,"replaceable":"minecraft:stone","ground_state":{"id":"minecraft:stone"},"vegetation_feature":{}}"#;
        let nested = |_: &str, _: usize, _: &mut usize| {
            PlacedFeatureDefinition::from_json(
                r#"{"feature":{"type":"minecraft:no_op"},"placement":[]}"#,
            )
        };
        let feature =
            VegetationPatchFeature::decode(json, &bindings, 0, &mut 65536, &nested).unwrap();
        let mut surface = PosSet::default();
        for dx in -2..=2 {
            for dz in -2..=2 {
                if !(dx.abs() == 2 && dz.abs() == 2) {
                    surface.insert([dx, 63, dz]);
                }
            }
        }
        let mut world = SturdyWorld { reads: 0 };
        let water = feature.water_cells(&mut world, &surface).unwrap();
        assert_eq!(water.iter().count(), 21);
        assert!(water.contains([0, 63, 0]));
        assert_eq!(world.reads, 58);
    }
}
