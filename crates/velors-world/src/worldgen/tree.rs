//! Vanilla 26.3 `minecraft:tree` and `minecraft:fallen_tree` features: trunk,
//! foliage and root placers, decorators, minimum-size clipping and the native
//! leaf-distance pass. Native HashSet iteration order is reproduced wherever it
//! feeds random draws. Neighbor shape updates at the tree's outer faces are
//! delegated to `PlacementContext::update_shape_at_face`.
mod decorator;
mod fallen;
mod foliage;
mod trunk;
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    density::identifier,
    feature::{FeatureError, FeatureWorld},
    feature_graph::{FeatureDefinition, FeatureExecutionError},
    int_range, number_text, optional,
    placement::PlacementContext,
    required,
    state_provider::BlockStateProvider,
    tree_blocks::{self as tb, PosSet, TreeBlocks},
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use decorator::TreeDecorator;
pub(crate) use decorator::{GROUND_FEATURE_KEY, beehive_occupants};
pub use fallen::FallenTreeFeature;
use foliage::{FoliageAttachment, FoliagePlacer};
use velors_core::{geometry::Direction, random::RandomSource};
use serde_json::value::RawValue;
use std::{collections::BTreeSet, sync::Arc};
use trunk::TrunkPlacer;

pub(crate) type TreeResult<T, E> = Result<T, FeatureExecutionError<E>>;
/// Places a nested configured feature (the pale-moss ground patch).
pub(crate) type NestedPlacer<'a, W, R> = dyn FnMut(
        &FeatureDefinition,
        &mut W,
        &mut R,
        [i32; 3],
    ) -> TreeResult<bool, <W as FeatureWorld>::Error>
    + 'a;

pub(crate) fn world_error<E>(error: E) -> FeatureExecutionError<E> {
    FeatureExecutionError::Basic(FeatureError::World(error))
}
pub(crate) fn read<W: FeatureWorld>(
    world: &mut W,
    position: [i32; 3],
) -> TreeResult<BlockStateId, W::Error> {
    world.block(position).map_err(world_error)
}
/// `FeatureWorld::scan_column`.
pub(crate) fn scan_column<W: FeatureWorld>(
    world: &mut W,
    position: [i32; 3],
    step: i32,
    limit: i32,
    keep: impl FnMut(BlockStateId) -> bool,
) -> TreeResult<i32, W::Error> {
    world
        .scan_column(position, step, limit, keep)
        .map_err(world_error)
}
pub(crate) fn write<W: FeatureWorld>(
    world: &mut W,
    position: [i32; 3],
    state: BlockStateId,
    flags: i32,
) -> TreeResult<bool, W::Error> {
    world.set_block(position, state, flags).map_err(world_error)
}
pub(crate) fn sample_state<W: FeatureWorld + PlacementContext>(
    provider: &BlockStateProvider,
    world: &mut W,
    random: &mut impl RandomSource,
    position: [i32; 3],
) -> TreeResult<BlockStateId, W::Error> {
    provider
        .get_state(world, random, position)
        .map_err(FeatureExecutionError::Provider)
}
pub(crate) fn sample_optional<W: FeatureWorld + PlacementContext>(
    provider: &BlockStateProvider,
    world: &mut W,
    random: &mut impl RandomSource,
    position: [i32; 3],
) -> TreeResult<Option<BlockStateId>, W::Error> {
    provider
        .get_optional_state(world, random, position)
        .map_err(FeatureExecutionError::Provider)
}

/// Decoding context shared by every tree component.
pub(crate) struct TreeDecoder<'a, 'r> {
    pub bindings: &'a FeatureBlockBindings<'r>,
    pub depth: usize,
    pub remaining: &'a mut usize,
}
impl TreeDecoder<'_, '_> {
    pub fn provider(&mut self, raw: &RawValue) -> Result<BlockStateProvider, DecodeError> {
        let (providers, catalog, _) = self
            .bindings
            .simple_blocks
            .as_ref()
            .ok_or(DecodeError::Field("tree provider bindings"))?;
        catalog.provider_with_budget(raw.get(), providers, self.depth + 1, self.remaining)
    }
    pub fn int_provider(
        &mut self,
        raw: &RawValue,
        low: i32,
        high: i32,
    ) -> Result<IntProvider, DecodeError> {
        let value = IntProvider::decode(raw, self.depth + 1, self.remaining)?;
        let [min, max] = value.bounds();
        if min < low || max > high {
            return Err(DecodeError::Field("tree integer provider bounds"));
        }
        Ok(value)
    }
    pub fn block_set(&self, raw: &RawValue) -> Result<Arc<BTreeSet<BlockStateId>>, DecodeError> {
        super::block_predicate::PredicateBlockResolver::predicate_block_set(
            self.bindings,
            raw.get(),
        )
    }
}
pub(crate) fn unit_float(raw: &RawValue, name: &'static str) -> Result<f32, DecodeError> {
    let value: f32 = number_text(raw)?
        .parse()
        .map_err(|_| DecodeError::Field(name))?;
    if !(0.0..=1.0).contains(&value) {
        return Err(DecodeError::Field(name));
    }
    Ok(value)
}
pub(crate) fn kind(object: &Object) -> Result<String, DecodeError> {
    identifier(&serde_json::from_str::<String>(
        required(object, "type")?.get(),
    )?)
}
fn optional_int(
    object: &Object,
    name: &'static str,
    default: i32,
    low: i32,
    high: i32,
) -> Result<i32, DecodeError> {
    optional(object, name)
        .map(|raw| int_range(raw, name, low, high))
        .transpose()
        .map(|v| v.unwrap_or(default))
}

/// Whether the tree's vertical span fits the world, computed in i64 so a
/// trunk near `i32::MAX` cannot wrap `max_y` negative and pass the check.
fn vertical_span_fits(
    origin_y: i32,
    trunk_y: i32,
    tree_height: i32,
    world_min: i32,
    world_max: i32,
) -> bool {
    let min_y = i64::from(origin_y.min(trunk_y));
    let max_y = i64::from(origin_y.max(trunk_y)) + i64::from(tree_height) + 1;
    min_y >= i64::from(world_min) + 1 && max_y <= i64::from(world_max) + 1
}

#[derive(Clone, Debug)]
enum FeatureSize {
    TwoLayers {
        limit: i32,
        lower: i32,
        upper: i32,
    },
    ThreeLayers {
        limit: i32,
        upper_limit: i32,
        lower: i32,
        middle: i32,
        upper: i32,
    },
}
impl FeatureSize {
    fn decode(raw: &RawValue) -> Result<(Self, Option<i32>), DecodeError> {
        let object: Object = serde_json::from_str(raw.get())?;
        let clipped = optional(&object, "min_clipped_height")
            .map(|raw| int_range(raw, "min_clipped_height", 0, 80))
            .transpose()?;
        let size = match kind(&object)?.as_str() {
            "minecraft:two_layers_feature_size" => Self::TwoLayers {
                limit: optional_int(&object, "limit", 1, 0, 81)?,
                lower: optional_int(&object, "lower_size", 0, 0, 16)?,
                upper: optional_int(&object, "upper_size", 1, 0, 16)?,
            },
            "minecraft:three_layers_feature_size" => Self::ThreeLayers {
                limit: optional_int(&object, "limit", 1, 0, 80)?,
                upper_limit: optional_int(&object, "upper_limit", 1, 0, 80)?,
                lower: optional_int(&object, "lower_size", 0, 0, 16)?,
                middle: optional_int(&object, "middle_size", 1, 0, 16)?,
                upper: optional_int(&object, "upper_size", 1, 0, 16)?,
            },
            _ => return Err(DecodeError::Field("feature size type")),
        };
        Ok((size, clipped))
    }
    fn size_at_height(&self, tree_height: i32, yo: i32) -> i32 {
        match *self {
            Self::TwoLayers {
                limit,
                lower,
                upper,
            } => {
                if yo < limit {
                    lower
                } else {
                    upper
                }
            }
            Self::ThreeLayers {
                limit,
                upper_limit,
                lower,
                middle,
                upper,
            } => {
                if yo < limit {
                    lower
                } else if yo >= tree_height.wrapping_sub(upper_limit) {
                    upper
                } else {
                    middle
                }
            }
        }
    }
}

/// Which random draw `root_potential` needs next, in native order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootDraw {
    Skew,
    Side,
}

/// Mangrove root candidates as a stack array plus count: `simulate` calls
/// this at every recursion node, so returning a `Vec` heap-allocated (and
/// freed) once per node for one or two positions. The `draw` callback is
/// invoked exactly where the native branches draw — never for
/// `width > max`, and `Side` only after a failed `Skew` inside the width —
/// so the random sequence is unchanged.
#[allow(clippy::if_same_then_else)] // Native branch order controls random draws.
fn root_potential(
    below: [i32; 3],
    next_to: [i32; 3],
    width: i32,
    max: i32,
    mut draw: impl FnMut(RootDraw) -> bool,
) -> ([[i32; 3]; 2], usize) {
    if width > max - 3 && width <= max {
        if draw(RootDraw::Skew) {
            ([below, tb::offset(next_to, 0, -1, 0)], 2)
        } else {
            ([below, below], 1)
        }
    } else if width > max {
        ([below, below], 1)
    } else if draw(RootDraw::Skew) {
        ([below, below], 1)
    } else if draw(RootDraw::Side) {
        ([next_to, next_to], 1)
    } else {
        ([below, below], 1)
    }
}

#[derive(Clone, Debug)]
struct MangroveRoots {
    can_grow_through: Arc<BTreeSet<BlockStateId>>,
    muddy_roots_in: Arc<BTreeSet<BlockStateId>>,
    muddy_roots_provider: BlockStateProvider,
    max_root_width: i32,
    max_root_length: i32,
    random_skew_chance: f32,
}
#[derive(Clone, Debug)]
struct RootPlacer {
    trunk_offset_y: IntProvider,
    root_provider: BlockStateProvider,
    above: Option<(BlockStateProvider, f32)>,
    mangrove: MangroveRoots,
}
impl RootPlacer {
    fn decode(raw: &RawValue, decoder: &mut TreeDecoder<'_, '_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(raw.get())?;
        if kind(&object)? != "minecraft:mangrove_root_placer" {
            return Err(DecodeError::Field("root placer type"));
        }
        let trunk_offset_y = IntProvider::decode(
            required(&object, "trunk_offset_y")?,
            decoder.depth + 1,
            decoder.remaining,
        )?;
        let root_provider = decoder.provider(required(&object, "root_provider")?)?;
        let above = optional(&object, "above_root_placement")
            .map(|raw| -> Result<_, DecodeError> {
                let above: Object = serde_json::from_str(raw.get())?;
                Ok((
                    decoder.provider(required(&above, "above_root_provider")?)?,
                    unit_float(
                        required(&above, "above_root_placement_chance")?,
                        "above_root_placement_chance",
                    )?,
                ))
            })
            .transpose()?;
        let placement: Object =
            serde_json::from_str(required(&object, "mangrove_root_placement")?.get())?;
        let mangrove = MangroveRoots {
            can_grow_through: decoder.block_set(required(&placement, "can_grow_through")?)?,
            muddy_roots_in: decoder.block_set(required(&placement, "muddy_roots_in")?)?,
            muddy_roots_provider: decoder
                .provider(required(&placement, "muddy_roots_provider")?)?,
            max_root_width: int_range(
                required(&placement, "max_root_width")?,
                "max_root_width",
                1,
                12,
            )?,
            max_root_length: int_range(
                required(&placement, "max_root_length")?,
                "max_root_length",
                1,
                64,
            )?,
            random_skew_chance: unit_float(
                required(&placement, "random_skew_chance")?,
                "random_skew_chance",
            )?,
        };
        Ok(Self {
            trunk_offset_y,
            root_provider,
            above,
            mangrove,
        })
    }
    fn can_place_root<W: FeatureWorld, R>(
        &self,
        run: &mut Run<'_, W, R>,
        tree: &TreeFeature,
        position: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let state = read(run.world, position)?;
        Ok(tree.blocks.valid_tree_pos(state) || self.mangrove.can_grow_through.contains(&state))
    }
    fn waterlogged<W: FeatureWorld>(
        tree: &TreeFeature,
        world: &mut W,
        position: [i32; 3],
        state: BlockStateId,
    ) -> TreeResult<BlockStateId, W::Error> {
        if tree.blocks.has(state, tb::WATERLOGGABLE) {
            let here = read(world, position)?;
            Ok(tree
                .blocks
                .waterlogged(state, tree.blocks.has(here, tb::WATER_FLUID)))
        } else {
            Ok(state)
        }
    }
    fn place_root<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        run: &mut Run<'_, W, R>,
        tree: &TreeFeature,
        position: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        let here = read(run.world, position)?;
        if self.mangrove.muddy_roots_in.contains(&here) {
            let state = sample_state(
                &self.mangrove.muddy_roots_provider,
                run.world,
                run.random,
                position,
            )?;
            let state = Self::waterlogged(tree, run.world, position, state)?;
            return run.set(Layer::Root, position, state);
        }
        // `here` was just read above and nothing mutated the world since,
        // so re-reading it through can_place_root would be a wasted lookup.
        if !(tree.blocks.valid_tree_pos(here) || self.mangrove.can_grow_through.contains(&here)) {
            return Ok(());
        }
        let state = sample_state(&self.root_provider, run.world, run.random, position)?;
        let state = Self::waterlogged(tree, run.world, position, state)?;
        run.set(Layer::Root, position, state)?;
        if let Some((provider, chance)) = &self.above {
            let above = tb::offset(position, 0, 1, 0);
            if run.random.next_float() < *chance && tree.blocks.is_air(read(run.world, above)?) {
                let state = sample_state(provider, run.world, run.random, above)?;
                let state = Self::waterlogged(tree, run.world, above, state)?;
                run.set(Layer::Root, above, state)?;
            }
        }
        Ok(())
    }
    fn place_roots<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        run: &mut Run<'_, W, R>,
        tree: &TreeFeature,
        origin: [i32; 3],
        trunk_origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let mut column = origin;
        while column[1] < trunk_origin[1] {
            if !self.can_place_root(run, tree, column)? {
                return Ok(false);
            }
            column[1] = column[1].wrapping_add(1);
        }
        let mut roots = vec![tb::offset(trunk_origin, 0, -1, 0)];
        for direction in tb::VELORSTAL {
            let start = tb::relative(trunk_origin, direction, 1);
            let mut positions = Vec::new();
            if !self.simulate(run, tree, start, direction, trunk_origin, &mut positions, 0)? {
                return Ok(false);
            }
            roots.extend(positions);
            roots.push(start);
        }
        for root in roots {
            self.place_root(run, tree, root)?;
        }
        Ok(true)
    }
    #[allow(clippy::too_many_arguments)]
    fn simulate<W: FeatureWorld, R: RandomSource>(
        &self,
        run: &mut Run<'_, W, R>,
        tree: &TreeFeature,
        position: [i32; 3],
        direction: Direction,
        origin: [i32; 3],
        positions: &mut Vec<[i32; 3]>,
        layer: i32,
    ) -> TreeResult<bool, W::Error> {
        let max = self.mangrove.max_root_length;
        if layer == max || positions.len() as i64 > i64::from(max) {
            return Ok(false);
        }
        let (next_positions, count) = self.potential(run.random, position, direction, origin)?;
        for &next in &next_positions[..count] {
            if self.can_place_root(run, tree, next)? {
                positions.push(next);
                if !self.simulate(run, tree, next, direction, origin, positions, layer + 1)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    fn potential<E>(
        &self,
        random: &mut impl RandomSource,
        position: [i32; 3],
        direction: Direction,
        origin: [i32; 3],
    ) -> TreeResult<([[i32; 3]; 2], usize), E> {
        let below = tb::offset(position, 0, -1, 0);
        let next_to = tb::relative(position, direction, 1);
        let width = tb::dist_manhattan(position, origin);
        let max = self.mangrove.max_root_width;
        let skew = self.mangrove.random_skew_chance;
        Ok(root_potential(below, next_to, width, max, |draw| match draw {
            RootDraw::Skew => random.next_float() < skew,
            RootDraw::Side => random.next_boolean(),
        }))
    }
}

#[derive(Clone, Debug)]
pub struct TreeFeature {
    trunk_provider: BlockStateProvider,
    trunk_placer: TrunkPlacer,
    foliage_provider: BlockStateProvider,
    foliage_placer: FoliagePlacer,
    root_placer: Option<RootPlacer>,
    minimum_size: FeatureSize,
    min_clipped_height: Option<i32>,
    decorators: Vec<TreeDecorator>,
    ignore_vines: bool,
    below_trunk_provider: BlockStateProvider,
    blocks: Arc<TreeBlocks>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layer {
    Root,
    Trunk,
    Foliage,
    Decoration,
}
#[derive(Default)]
pub(crate) struct Sets {
    roots: PosSet,
    trunks: PosSet,
    foliage: PosSet,
    decorations: PosSet,
    /// Bounding box of every tracked position, maintained on insert so
    /// `place_tree` need not re-scan all four sets (each a JavaHashMap
    /// bucket walk) after the decorators just to recover it.
    bounds: Option<([i32; 3], [i32; 3])>,
}
impl Sets {
    fn insert(&mut self, layer: Layer, position: [i32; 3]) {
        match layer {
            Layer::Root => self.roots.insert(position),
            Layer::Trunk => self.trunks.insert(position),
            Layer::Foliage => self.foliage.insert(position),
            Layer::Decoration => self.decorations.insert(position),
        };
        self.bounds = Some(match self.bounds {
            None => (position, position),
            Some((lo, hi)) => (
                std::array::from_fn(|i| lo[i].min(position[i])),
                std::array::from_fn(|i| hi[i].max(position[i])),
            ),
        });
    }
}
pub(crate) struct Run<'a, W, R> {
    pub world: &'a mut W,
    pub random: &'a mut R,
    sets: Sets,
    /// Fallen trees write decorations without recording them.
    track: bool,
}
impl<W: FeatureWorld, R> Run<'_, W, R> {
    pub(crate) fn set(
        &mut self,
        layer: Layer,
        position: [i32; 3],
        state: BlockStateId,
    ) -> TreeResult<(), W::Error> {
        if self.track {
            self.sets.insert(layer, position);
        }
        write(self.world, position, state, 19)?;
        Ok(())
    }
    pub(crate) fn foliage_contains(&self, position: [i32; 3]) -> bool {
        self.sets.foliage.contains(position)
    }
}

impl TreeFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
        nested: &decorator::NestedDecoder<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:tree" {
            return Err(DecodeError::Field("tree feature type"));
        }
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let trunk_provider = decoder.provider(required(&object, "trunk_provider")?)?;
        let trunk_placer = TrunkPlacer::decode(required(&object, "trunk_placer")?, &mut decoder)?;
        let foliage_provider = decoder.provider(required(&object, "foliage_provider")?)?;
        let foliage_placer =
            FoliagePlacer::decode(required(&object, "foliage_placer")?, &mut decoder)?;
        let root_placer = optional(&object, "root_placer")
            .map(|raw| RootPlacer::decode(raw, &mut decoder))
            .transpose()?;
        let (minimum_size, min_clipped_height) =
            FeatureSize::decode(required(&object, "minimum_size")?)?;
        let decorators = TreeDecorator::decode_list(
            required(&object, "decorators")?,
            &mut decoder,
            optional(&object, decorator::GROUND_FEATURE_KEY),
            nested,
        )?;
        let ignore_vines = optional(&object, "ignore_vines")
            .map(|raw| serde_json::from_str::<bool>(raw.get()))
            .transpose()?
            .unwrap_or(false);
        let below_trunk_provider = decoder.provider(required(&object, "below_trunk_provider")?)?;
        Ok(Self {
            trunk_provider,
            trunk_placer,
            foliage_provider,
            foliage_placer,
            root_placer,
            minimum_size,
            min_clipped_height,
            decorators,
            ignore_vines,
            below_trunk_provider,
            blocks,
        })
    }

    /// The tree, its Part lookups reading the tables published when it started.
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        nested: &mut NestedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        crate::native_worldgen_hooks::feature(|| self.place_tree(world, random, origin, nested))
    }

    fn place_tree<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        nested: &mut NestedPlacer<'_, W, R>,
    ) -> TreeResult<bool, W::Error> {
        let mut run = Run {
            world,
            random,
            sets: Sets::default(),
            track: true,
        };
        let result = self.do_place(&mut run, origin)?;
        if !result || (run.sets.trunks.is_empty() && run.sets.foliage.is_empty()) {
            return Ok(false);
        }
        if !self.decorators.is_empty() {
            let lists = decorator::Lists::new(
                run.sets.trunks.to_vec(),
                run.sets.foliage.to_vec(),
                run.sets.roots.to_vec(),
            );
            for decorator in &self.decorators {
                decorator.place(&mut run, &self.blocks, &lists, nested)?;
            }
        }
        // Bounds were maintained on every tracked write above (trunk,
        // foliage, roots and the decorators' writes alike), so they cover
        // exactly the union of the four sets.
        let Some((low, high)) = run.sets.bounds else {
            return Ok(false);
        };
        let shape = update_leaves(&mut run, &self.blocks, low, high)?;
        update_shape_at_edge(run.world, &shape, low, 3)?;
        Ok(true)
    }

    fn do_place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        run: &mut Run<'_, W, R>,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let tree_height = self.trunk_placer.tree_height(run.random)?;
        let foliage_height = self
            .foliage_placer
            .foliage_height(run.random, tree_height)?;
        let trunk_height = tree_height.wrapping_sub(foliage_height);
        let leaf_radius = self
            .foliage_placer
            .foliage_radius(run.random, trunk_height)?;
        let trunk_origin = match &self.root_placer {
            Some(root) => {
                // trunk_offset_y is decoded without provider bounds, so a
                // crafted offset must not wrap the trunk back into the world
                // (and past the height check below) via i32 overflow.
                let offset = root.trunk_offset_y.sample(run.random)?;
                let Some(trunk_y) = origin[1].checked_add(offset) else {
                    return Ok(false);
                };
                [origin[0], trunk_y, origin[2]]
            }
            None => origin,
        };
        let world_min = run.world.min_y().map_err(FeatureExecutionError::Query)?;
        let world_max = run.world.max_y().map_err(FeatureExecutionError::Query)?;
        if !vertical_span_fits(origin[1], trunk_origin[1], tree_height, world_min, world_max) {
            return Ok(false);
        }
        let clipped = self.max_free_tree_height(run, tree_height, trunk_origin)?;
        if clipped < tree_height && self.min_clipped_height.is_none_or(|min| clipped < min) {
            return Ok(false);
        }
        if let Some(root) = &self.root_placer
            && !root.place_roots(run, self, origin, trunk_origin)?
        {
            return Ok(false);
        }
        let attachments = self
            .trunk_placer
            .place_trunk(run, self, clipped, trunk_origin)?;
        for attachment in attachments {
            self.foliage_placer.create_foliage(
                run,
                self,
                clipped,
                attachment,
                foliage_height,
                leaf_radius,
            )?;
        }
        Ok(true)
    }

    fn max_free_tree_height<W: FeatureWorld, R>(
        &self,
        run: &mut Run<'_, W, R>,
        max_tree_height: i32,
        tree_pos: [i32; 3],
    ) -> TreeResult<i32, W::Error> {
        let mut y = 0;
        while y <= max_tree_height.wrapping_add(1) {
            let r = self.minimum_size.size_at_height(max_tree_height, y);
            for x in -r..=r {
                for z in -r..=r {
                    let p = tb::offset(tree_pos, x, y, z);
                    let state = read(run.world, p)?;
                    if !self.trunk_placer.is_free(&self.blocks, state)
                        || (!self.ignore_vines && self.blocks.has(state, tb::VINE))
                    {
                        return Ok(y - 2);
                    }
                }
            }
            y += 1;
        }
        Ok(max_tree_height)
    }

    /// FoliagePlacer.tryPlaceLeaf.
    pub(crate) fn try_place_leaf<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        run: &mut Run<'_, W, R>,
        position: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let here = read(run.world, position)?;
        if self.blocks.has(here, tb::PERSISTENT) || !self.blocks.valid_tree_pos(here) {
            return Ok(false);
        }
        let mut state = sample_state(&self.foliage_provider, run.world, run.random, position)?;
        if self.blocks.has(state, tb::WATERLOGGABLE) {
            let here = read(run.world, position)?;
            state = self
                .blocks
                .waterlogged(state, self.blocks.has(here, tb::WATER_SOURCE));
        }
        run.set(Layer::Foliage, position, state)?;
        Ok(true)
    }
}

/// Row-major cell index shared by `Shape` and `LeafProbes`: both grids are
/// built over the same bounding box, so `update_leaves` computes a cell's
/// index once and reuses it for the occupancy bit and both probe arrays
/// instead of re-deriving it (and re-checking bounds) per structure.
fn cell_index(size: [i32; 3], [x, y, z]: [i32; 3]) -> usize {
    ((x * size[1] + y) * size[2] + z) as usize
}

/// Per-axis index strides matching `cell_index`'s row-major layout
/// (`x * sy * sz + y * sz + z`), computed once per `update_leaves` pass.
fn cell_strides(size: [i32; 3]) -> [usize; 3] {
    [size[1] as usize * size[2] as usize, size[2] as usize, 1]
}

/// Index of the cell one step from `local` in `direction`, or `None` when
/// that step leaves the box. `local`/`index` must name a cell inside the
/// box. This replaces deriving the neighbour's world position, re-checking
/// it against all six box faces, converting back to local coordinates and
/// re-running `cell_index`'s multiplications for every one of the six
/// neighbours of every popped cell in `update_leaves`: one edge check and
/// one stride add/subtract give the same index, and the caller only needs
/// the neighbour's world position once the cell is known to be inside and
/// unfilled. Axis/sign per direction matches the face passes in
/// `update_shape_at_edge` (West/East = -/+x, Down/Up = -/+y,
/// North/South = -/+z).
fn neighbor_index(
    local: [i32; 3],
    index: usize,
    size: [i32; 3],
    strides: [usize; 3],
    direction: Direction,
) -> Option<usize> {
    let (axis, forward) = match direction {
        Direction::West => (0, false),
        Direction::East => (0, true),
        Direction::Down => (1, false),
        Direction::Up => (1, true),
        Direction::North => (2, false),
        Direction::South => (2, true),
    };
    if forward {
        (local[axis] + 1 < size[axis]).then(|| index + strides[axis])
    } else if local[axis] > 0 {
        match index.checked_sub(strides[axis]) {
            Some(v) => Some(v),
            None => {
                eprintln!("[tree] neighbor_index underflow local={local:?} index={index} size={size:?} strides={strides:?} direction={direction:?}");
                None
            }
        }
    } else {
        None
    }
}

/// Voxel occupancy over the tree's bounding box, one bit per cell: at the
/// `MAX_TREE_SPAN` cap a byte-per-cell grid would allocate and zero up to
/// 512^3 bytes for a single tree.
pub(crate) struct Shape {
    size: [i32; 3],
    bits: Vec<u64>,
    /// Distinct filled cells, maintained by `fill_at` so `filled_count`
    /// need not popcount-scan every word of the box: on a sparse box
    /// stretched to the `MAX_TREE_SPAN` cap that scan walks 512^3 / 64
    /// words for a handful of filled cells, and `update_shape_at_edge`
    /// pays it on every tree just to pick its sparse/dense path.
    filled: usize,
    /// Indices of the filled cells, tracked only while the box is large
    /// and the filled count stays small: `filled_cells` then sorts these
    /// instead of scanning (and page-faulting in) every word of a sparse
    /// box stretched toward the `MAX_TREE_SPAN` cap — 512^3 / 64 words
    /// for a handful of cells. Tracking is dropped once the count passes
    /// the cap, where the word scan is the cheaper recovery anyway, so
    /// the extra memory stays bounded by the cap, not by the box.
    filled_indices: Option<Vec<usize>>,
}
impl Shape {
    /// Track filled indices only above this many words (512K cells);
    /// ordinary tree boxes never pay the push or the allocation.
    const TRACK_MIN_WORDS: usize = 8192;
    /// Stop tracking past this many filled cells and fall back to the
    /// word scan in `filled_cells`.
    const TRACK_MAX_FILLED: usize = 8192;
    fn new(size: [i32; 3]) -> Self {
        let len = size.iter().map(|v| *v as usize).product::<usize>();
        let bits = vec![0; len.div_ceil(64)];
        Self {
            size,
            filled_indices: (bits.len() > Self::TRACK_MIN_WORDS).then(Vec::new),
            bits,
            filled: 0,
        }
    }
    fn index(&self, p: [i32; 3]) -> usize {
        cell_index(self.size, p)
    }
    fn fill(&mut self, p: [i32; 3]) {
        self.fill_at(self.index(p));
    }
    fn fill_at(&mut self, i: usize) {
        let word = &mut self.bits[i / 64];
        let mask = 1u64 << (i % 64);
        if *word & mask == 0 {
            *word |= mask;
            self.filled += 1;
            let tracking_full = matches!(
                &self.filled_indices,
                Some(indices) if indices.len() >= Self::TRACK_MAX_FILLED
            );
            if tracking_full {
                self.filled_indices = None;
            } else if let Some(indices) = &mut self.filled_indices {
                indices.push(i);
            }
        }
    }
    fn full(&self, p: [i32; 3]) -> bool {
        if !p.iter().zip(self.size).all(|(v, size)| (0..size).contains(v)) {
            return false;
        }
        self.full_at(self.index(p))
    }
    /// `full` for a cell the caller already bounds-checked.
    fn full_at(&self, i: usize) -> bool {
        self.bits[i / 64] >> (i % 64) & 1 == 1
    }
    fn filled_count(&self) -> usize {
        self.filled
    }
    /// The filled cells in ascending bit-index (lexicographic) order.
    /// When `fill_at` tracked the indices, sorting that handful replaces
    /// scanning every word of the box; otherwise the set bits are scanned
    /// at one step per 64 cells, however sparse the tree inside is.
    fn filled_cells(&self, count: usize) -> Vec<[i32; 3]> {
        let (sy, sz) = (self.size[1] as usize, self.size[2] as usize);
        let plane = sy * sz;
        // Two divmods decode a cell; the old form divided three times
        // (and recomputed `sy * sz`) for every filled cell.
        let decode =
            |i: usize| [(i / plane) as i32, ((i % plane) / sz) as i32, (i % sz) as i32];
        if let Some(indices) = &self.filled_indices {
            let mut sorted = indices.clone();
            sorted.sort_unstable();
            return sorted.into_iter().map(decode).collect();
        }
        let mut cells = Vec::with_capacity(count);
        for (word_index, word) in self.bits.iter().enumerate() {
            let mut word = *word;
            while word != 0 {
                let i = word_index * 64 + word.trailing_zeros() as usize;
                word &= word - 1;
                cells.push(decode(i));
            }
        }
        cells
    }
}

/// Leaf-distance property text by bucket; indexing this avoids a heap
/// allocation (`usize::to_string`) for every leaf written by the pass.
const DISTANCE_TEXT: [&str; 7] = ["0", "1", "2", "3", "4", "5", "6"];

/// Dense cache of neighbour probes for `update_leaves`, one byte per cell
/// of the bounding box. Without it every popped cell re-reads all six
/// neighbours from the world — boundary air and not-yet-popped leaves are
/// probed once per adjacent popped cell — and re-inserts leaves that are
/// already queued. A cached distance cannot go stale: the only writes in
/// the pass are to popped cells, and those are skipped via the shape
/// before probing. Above the volume cap (a sparse box stretched by a
/// distant root/decoration) the cache disables itself rather than
/// allocating and zeroing a grid dwarfing the tree, and probing falls
/// back to the uncached behaviour.
struct LeafProbes {
    size: [i32; 3],
    /// -1 unknown, 0..=7 leaf distance, 8 not a leaf.
    distance: Option<Vec<i8>>,
    /// Best (smallest) bucket each cell is already queued in; 7 = unqueued.
    queued: Option<Vec<u8>>,
}
impl LeafProbes {
    const MAX_CACHED_VOLUME: i64 = 16_384;
    fn new(size: [i32; 3]) -> Self {
        let volume: i64 = size.iter().map(|v| i64::from(*v)).product();
        let cells = (volume <= Self::MAX_CACHED_VOLUME).then_some(volume as usize);
        Self {
            size,
            distance: cells.map(|n| vec![-1; n]),
            queued: cells.map(|n| vec![7; n]),
        }
    }
    fn index(&self, p: [i32; 3]) -> usize {
        cell_index(self.size, p)
    }
    /// Outer `None`: unknown or cache disabled. Inner: the leaf distance.
    fn distance_at(&self, i: usize) -> Option<Option<i32>> {
        match self.distance.as_ref()?.get(i)? {
            -1 => None,
            8 => Some(None),
            d => Some(Some(i32::from(*d))),
        }
    }
    fn record_at(&mut self, i: usize, distance: Option<i32>) {
        if let Some(cells) = &mut self.distance {
            cells[i] = match distance {
                None => 8,
                Some(d @ 0..=7) => d as i8,
                // Out-of-contract distance: leave uncached, never corrupt.
                Some(_) => -1,
            };
        }
    }
    /// Whether queueing cell `i` in bucket `next` is worth an insert: a
    /// cell already queued at an equal or smaller bucket will be popped
    /// (and written) from there, so the duplicate insert and its later
    /// visited-skip pop are pure waste. A strictly smaller bucket still
    /// queues, preserving the shorter-path overwrite protection.
    fn claim_queue_at(&mut self, i: usize, next: usize) -> bool {
        match &mut self.queued {
            None => true,
            Some(cells) => {
                if next >= usize::from(cells[i]) {
                    false
                } else {
                    cells[i] = next as u8;
                    true
                }
            }
        }
    }
    fn mark_queued_at(&mut self, i: usize, bucket: usize) {
        if let Some(cells) = &mut self.queued {
            cells[i] = cells[i].min(bucket as u8);
        }
    }
    /// Whether a pop from `bucket` is a stale duplicate: the cell was also
    /// queued in a strictly smaller bucket, and that entry pops first
    /// (buckets drain smallest-first, and discovering a smaller bucket
    /// rewinds `smallest`), so only the pop at the best queued bucket may
    /// write the distance. `None` when the cache is disabled, where the
    /// caller falls back to its visited set.
    fn stale_pop_at(&self, i: usize, bucket: usize) -> Option<bool> {
        let cells = self.queued.as_ref()?;
        Some(bucket > usize::from(cells[i]))
    }
}

const MAX_TREE_SPAN: i64 = 512;
fn inside(low: [i32; 3], high: [i32; 3], p: [i32; 3]) -> bool {
    (0..3).all(|i| p[i] >= low[i] && p[i] <= high[i])
}

/// TreeFeature.updateLeaves: native bucketed breadth-first distance pass.
fn update_leaves<W: FeatureWorld, R>(
    run: &mut Run<'_, W, R>,
    blocks: &TreeBlocks,
    low: [i32; 3],
    high: [i32; 3],
) -> TreeResult<Shape, W::Error> {
    let span: [i64; 3] = std::array::from_fn(|i| i64::from(high[i]) - i64::from(low[i]) + 1);
    if span.iter().any(|s| *s > MAX_TREE_SPAN) {
        return Err(FeatureExecutionError::WorkLimit);
    }
    let mut shape = Shape::new(span.map(|v| v as i32));
    let local = |p: [i32; 3]| -> [i32; 3] { std::array::from_fn(|i| p[i].wrapping_sub(low[i])) };
    for p in run.sets.decorations.iter().chain(run.sets.roots.iter()) {
        if inside(low, high, p) {
            shape.fill(local(p));
        }
    }
    let mut probes = LeafProbes::new(shape.size);
    let strides = cell_strides(shape.size);
    let mut to_check: [PosSet; 7] = Default::default();
    for p in run.sets.trunks.iter() {
        to_check[0].insert(p);
        if inside(low, high, p) {
            probes.mark_queued_at(probes.index(local(p)), 0);
        }
    }
    let mut smallest = 0usize;
    let mut visited = PosSet::default();
    loop {
        while smallest >= 7 || !to_check[smallest].is_empty() {
            if smallest >= 7 {
                return Ok(shape);
            }
            let pos = to_check[smallest]
                .pop_first()
                .ok_or(FeatureExecutionError::InvalidState)?;
            if !inside(low, high, pos) {
                continue;
            }
            // A leaf can sit in several buckets when a shorter path is found
            // after a longer one; only its first (shortest) pop may write the
            // distance, later pops would overwrite it with a larger value.
            // With the probe cache on, its best-queued-bucket array already
            // identifies those stale pops, so the visited hash set (an insert
            // per leaf) is only needed when the cache is disabled.
            let local_pos = local(pos);
            // probes was built with shape.size and both index through
            // cell_index, so this one index serves shape and probes alike.
            let local_index = shape.index(local_pos);
            if smallest != 0
                && probes
                    .stale_pop_at(local_index, smallest)
                    .unwrap_or_else(|| !visited.insert(pos))
            {
                continue;
            }
            if smallest != 0 {
                let state = read(run.world, pos)?;
                let updated = blocks
                    .with(state, "distance", DISTANCE_TEXT[smallest])
                    .ok_or(FeatureExecutionError::InvalidState)?;
                write(run.world, pos, updated, 19)?;
            }
            shape.fill_at(local_index);
            for direction in Direction::ALL {
                // One edge check plus a stride step replaces the world
                // position, six-face inside check, local conversion and
                // cell_index multiplications per neighbour; the world
                // position is only derived for a neighbour that is inside
                // and unfilled, i.e. one that will actually be probed.
                // The shared index is reused for the occupancy bit, probe
                // lookup, record and queue claim.
                let Some(neighbor_index) =
                    neighbor_index(local_pos, local_index, shape.size, strides, direction)
                else {
                    continue;
                };
                if shape.full_at(neighbor_index) {
                    continue;
                }
                let neighbor = tb::relative(pos, direction, 1);
                let distance = match probes.distance_at(neighbor_index) {
                    Some(distance) => distance,
                    None => {
                        let distance = blocks.leaf_distance(read(run.world, neighbor)?);
                        probes.record_at(neighbor_index, distance);
                        distance
                    }
                };
                if let Some(distance) = distance {
                    let next = distance.min(smallest as i32 + 1);
                    if next < 7 {
                        if probes.claim_queue_at(neighbor_index, next as usize) {
                            to_check[next as usize].insert(neighbor);
                        }
                        smallest = smallest.min(next as usize);
                    }
                }
            }
        }
        smallest += 1;
    }
}

/// StructureTemplate.updateShapeAtEdge face traversal (DiscreteVoxelShape.forAllFaces).
pub(crate) fn update_shape_at_edge<W: FeatureWorld + PlacementContext>(
    world: &mut W,
    shape: &Shape,
    start: [i32; 3],
    flags: i32,
) -> TreeResult<(), W::Error> {
    let [sx, sy, sz] = shape.size;
    // (negative face, positive face, a size, b size, c size,
    //  mapping (a, b, c) -> (x, y, z), axes of (a, b, c) within (x, y, z))
    type Map = fn(i32, i32, i32) -> [i32; 3];
    let passes: [(Direction, Direction, i32, i32, i32, Map, [usize; 3]); 3] = [
        (
            Direction::North,
            Direction::South,
            sx,
            sy,
            sz,
            |a, b, c| [a, b, c],
            [0, 1, 2],
        ),
        (
            Direction::Down,
            Direction::Up,
            sz,
            sx,
            sy,
            |a, b, c| [b, c, a],
            [2, 0, 1],
        ),
        (
            Direction::West,
            Direction::East,
            sy,
            sz,
            sx,
            |a, b, c| [c, a, b],
            [1, 2, 0],
        ),
    ];
    // A bounding box stretched far past the tree itself (a distant root or
    // decoration) makes the dense scan below probe every cell three times,
    // up to 3 * 512^3 probes at the span cap for a handful of filled cells.
    // When the box is mostly empty, walk only the filled cells instead:
    // sorting them by (a, b, c) per pass and emitting each run's two faces
    // visits the faces in exactly the dense scan's order.
    let volume = i128::from(sx) * i128::from(sy) * i128::from(sz);
    let filled = shape.filled_count();
    if volume > filled as i128 * 32 {
        let cells = shape.filled_cells(filled);
        // filled_cells recovers cells in ascending bit-index order, which is
        // lexicographic (x, y, z): the first pass needs neither a keyed copy
        // nor a sort, and the other two passes reuse one buffer.
        let mut keyed: Vec<[i32; 3]> = Vec::new();
        for (negative, positive, _, _, _, map, axes) in passes {
            let sorted: &[[i32; 3]] = if axes == [0, 1, 2] {
                &cells
            } else {
                keyed.clear();
                keyed.extend(cells.iter().map(|p| [p[axes[0]], p[axes[1]], p[axes[2]]]));
                keyed.sort_unstable();
                &keyed
            };
            let mut i = 0;
            while i < sorted.len() {
                let [a, b, run_start] = sorted[i];
                let mut run_end = run_start;
                i += 1;
                while i < sorted.len()
                    && sorted[i][0] == a
                    && sorted[i][1] == b
                    && sorted[i][2] == run_end + 1
                {
                    run_end = sorted[i][2];
                    i += 1;
                }
                for (direction, c) in [(negative, run_start), (positive, run_end)] {
                    let local = map(a, b, c);
                    let p = std::array::from_fn(|i| start[i].wrapping_add(local[i]));
                    world
                        .update_shape_at_face(p, direction, flags)
                        .map_err(FeatureExecutionError::Query)?;
                }
            }
        }
        return Ok(());
    }
    // Dense scan: each (a, b) line is a fixed cell-index base plus the
    // c-axis stride, so probing a cell is one bit test and one add.
    // Deriving it through `shape.full(map(a, b, c))` instead rebuilt the
    // local coordinate, re-checked all three bounds and re-ran
    // `cell_index`'s multiplications for every cell of all three passes;
    // `map` is now only evaluated when a face is actually emitted, and
    // the face order is unchanged.
    let strides = cell_strides(shape.size);
    for (negative, positive, a_size, b_size, c_size, map, axes) in passes {
        let step = strides[axes[2]];
        for a in 0..a_size {
            for b in 0..b_size {
                let mut index = a as usize * strides[axes[0]] + b as usize * strides[axes[1]];
                let mut last = false;
                for c in 0..=c_size {
                    let full = c != c_size && shape.full_at(index);
                    let face = if !last && full {
                        Some((negative, map(a, b, c)))
                    } else if last && !full {
                        Some((positive, map(a, b, c - 1)))
                    } else {
                        None
                    };
                    if let Some((direction, local)) = face {
                        let p = std::array::from_fn(|i| start[i].wrapping_add(local[i]));
                        world
                            .update_shape_at_face(p, direction, flags)
                            .map_err(FeatureExecutionError::Query)?;
                    }
                    last = full;
                    index += step;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        BlockStateId, DISTANCE_TEXT, Direction, FeatureWorld, Layer, LeafProbes,
        PlacementContext, RootDraw, Run, Sets, Shape, cell_index, cell_strides,
        neighbor_index, root_potential, update_shape_at_edge, vertical_span_fits,
    };
    use crate::{
        heightmap::HeightmapType,
        worldgen::{anchor::WorldGenerationContext, placement::PlacementQueryError},
    };

    #[derive(Default)]
    struct FaceRecorder {
        faces: Vec<([i32; 3], Direction, i32)>,
    }
    impl FeatureWorld for FaceRecorder {
        type Error = std::convert::Infallible;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            Ok(BlockStateId(0))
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
    impl PlacementContext for FaceRecorder {
        fn update_shape_at_face(
            &mut self,
            position: [i32; 3],
            direction: Direction,
            flags: i32,
        ) -> Result<(), PlacementQueryError> {
            self.faces.push((position, direction, flags));
            Ok(())
        }
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(0)
        }
    }

    #[test]
    fn tracked_bounds_cover_every_layer_and_ignore_untracked() {
        // place_tree reads Sets::bounds instead of re-scanning the four
        // sets, so the maintained box must equal the union over every
        // layer (decorator writes included), duplicates must not shrink
        // it, and untracked fallen-tree writes must not enter it at all.
        let mut world = FaceRecorder::default();
        let mut run = Run {
            world: &mut world,
            random: &mut (),
            sets: Sets::default(),
            track: true,
        };
        assert_eq!(run.sets.bounds, None);
        for (layer, position) in [
            (Layer::Root, [-2, 60, 5]),
            (Layer::Trunk, [0, 61, 0]),
            (Layer::Foliage, [3, 70, -4]),
            (Layer::Decoration, [3, 70, -4]),
            (Layer::Trunk, [0, 65, 0]),
        ] {
            run.set(layer, position, BlockStateId(0)).expect("write");
        }
        assert_eq!(run.sets.bounds, Some(([-2, 60, -4], [3, 70, 5])));
        // The sets themselves still hold exactly the tracked positions.
        assert!(run.sets.roots.contains([-2, 60, 5]));
        assert!(run.sets.trunks.contains([0, 65, 0]));
        assert!(run.sets.foliage.contains([3, 70, -4]));
        assert!(run.sets.decorations.contains([3, 70, -4]));

        let mut world = FaceRecorder::default();
        let mut fallen = Run {
            world: &mut world,
            random: &mut (),
            sets: Sets::default(),
            track: false,
        };
        fallen
            .set(Layer::Trunk, [100, 100, 100], BlockStateId(0))
            .expect("write");
        assert_eq!(fallen.sets.bounds, None);
        assert!(fallen.sets.trunks.is_empty());
    }

    #[test]
    fn root_potential_positions_and_draw_order() {
        // Regression for the stack-array rewrite: every native branch must
        // yield the same positions and consume the same draws, in order.
        let below = [10, 63, 10];
        let next_to = [11, 64, 10];
        let case = |width: i32, script: &[bool]| {
            let mut draws = Vec::new();
            let mut script = script.iter().copied();
            let result = root_potential(below, next_to, width, 8, |draw| {
                draws.push(draw);
                script.next().expect("unexpected draw")
            });
            assert!(script.next().is_none(), "scripted draw left unused");
            (result, draws)
        };
        // Near the width cap (max - 3 < width <= max): skew adds the
        // diagonal-below candidate; no Side draw either way.
        assert_eq!(
            case(8, &[true]),
            (([below, [11, 63, 10]], 2), vec![RootDraw::Skew])
        );
        assert_eq!(case(6, &[false]), (([below, below], 1), vec![RootDraw::Skew]));
        // Past the cap: straight down, and no random draw at all.
        assert_eq!(case(9, &[]), (([below, below], 1), vec![]));
        // Inside the width: skew goes down without a Side draw; otherwise
        // the Side draw picks sideways or down.
        assert_eq!(case(5, &[true]), (([below, below], 1), vec![RootDraw::Skew]));
        assert_eq!(
            case(5, &[false, true]),
            (
                ([next_to, next_to], 1),
                vec![RootDraw::Skew, RootDraw::Side]
            )
        );
        assert_eq!(
            case(0, &[false, false]),
            (([below, below], 1), vec![RootDraw::Skew, RootDraw::Side])
        );
    }

    #[test]
    fn vertical_span_fits_boundaries() {
        // min_y == world_min + 1 and max_y == world_max + 1 both fit.
        assert!(vertical_span_fits(-63, -63, 383, -64, 320));
        assert!(!vertical_span_fits(-64, -63, 10, -64, 320));
        assert!(!vertical_span_fits(310, 310, 11, -64, 320));
        // Trunk above origin (mangrove root offset) counts toward max_y.
        assert!(vertical_span_fits(60, 62, 10, -64, 320));
        assert!(!vertical_span_fits(60, 315, 10, -64, 320));
    }

    #[test]
    fn shape_bitset_fill_full_and_bounds() {
        // 5*4*4 = 80 cells, so indices cross the 64-bit word boundary.
        let mut shape = Shape::new([5, 4, 4]);
        assert_eq!(shape.bits.len(), 2);
        for p in [[0, 0, 0], [3, 3, 3], [4, 0, 0], [4, 3, 3]] {
            assert!(!shape.full(p));
            shape.fill(p);
            assert!(shape.full(p));
        }
        // Neighbours of filled cells stay empty, including across words.
        for p in [[0, 0, 1], [3, 3, 2], [4, 0, 1], [4, 3, 2]] {
            assert!(!shape.full(p));
        }
        // Out-of-bounds probes are empty, never an index panic.
        for p in [[-1, 0, 0], [5, 0, 0], [0, -1, 0], [0, 4, 0], [0, 0, 4]] {
            assert!(!shape.full(p));
        }
        // Refilling is idempotent and does not disturb other cells.
        shape.fill([4, 3, 3]);
        assert!(shape.full([4, 3, 3]) && shape.full([0, 0, 0]));
    }

    #[test]
    fn shape_filled_count_tracks_distinct_cells_only() {
        // filled_count is maintained by fill_at instead of popcount-
        // scanning the box, so it must count each distinct cell once:
        // refills (a decoration/root cell later popped as a trunk or
        // leaf in update_leaves) must not inflate it, or
        // update_shape_at_edge could take the dense path over a sparse
        // box and filled_cells would over-reserve. 5*4*4 = 80 cells, so
        // [3, 3, 3] and [4, 0, 0] sit either side of the word boundary.
        let mut shape = Shape::new([5, 4, 4]);
        assert_eq!(shape.filled_count(), 0);
        for p in [[0, 0, 0], [3, 3, 3], [4, 0, 0], [4, 3, 3]] {
            shape.fill(p);
            shape.fill(p);
        }
        assert_eq!(shape.filled_count(), 4);
        // fill_at on an already-filled index is likewise a no-op count.
        let index = shape.index([3, 3, 3]);
        shape.fill_at(index);
        assert_eq!(shape.filled_count(), 4);
        shape.fill_at(shape.index([1, 2, 3]));
        assert_eq!(shape.filled_count(), 5);
        // The maintained count agrees with the cells recovered from bits.
        assert_eq!(
            shape.filled_cells(shape.filled_count()).len(),
            shape.filled_count()
        );
    }

    #[test]
    fn filled_cells_come_out_lexicographically_sorted() {
        // update_shape_at_edge's sparse path skips the first pass's sort
        // because filled_cells yields ascending bit indices; pin that
        // invariant with fills scattered across word boundaries.
        let mut shape = Shape::new([9, 7, 11]);
        let fills = [
            [8, 6, 10],
            [0, 0, 0],
            [3, 6, 0],
            [3, 0, 10],
            [0, 6, 10],
            [8, 0, 0],
            [3, 6, 1],
            [0, 0, 10],
        ];
        for p in fills {
            shape.fill(p);
        }
        let cells = shape.filled_cells(shape.filled_count());
        let mut expected = fills.to_vec();
        expected.sort_unstable();
        assert_eq!(cells, expected);
        assert!(cells.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn filled_cells_use_tracked_indices_on_large_sparse_box() {
        // Regression for tracked filled indices: on a box past
        // TRACK_MIN_WORDS, filled_cells must recover exactly the distinct
        // filled cells in lexicographic order from the tracked indices —
        // duplicates must not reappear, and corners/word boundaries must
        // decode to the same cells the bit scan would yield. Ordinary
        // boxes stay untracked, and tracking is dropped past
        // TRACK_MAX_FILLED so the word-scan fallback takes over intact.
        let mut small = Shape::new([9, 7, 11]);
        small.fill([8, 6, 10]);
        assert!(small.filled_indices.is_none());
        assert_eq!(small.filled_cells(1), vec![[8, 6, 10]]);

        // 128^3 cells = 32768 words, past the tracking threshold.
        let mut shape = Shape::new([128, 128, 128]);
        assert!(shape.bits.len() > Shape::TRACK_MIN_WORDS);
        let fills = [
            [127, 127, 127],
            [0, 0, 0],
            [64, 0, 0],
            [0, 0, 63],
            [0, 0, 64],
            [3, 6, 1],
            [3, 6, 0],
            [127, 0, 0],
        ];
        for p in fills {
            shape.fill(p);
            shape.fill(p);
        }
        assert_eq!(shape.filled_count(), fills.len());
        assert_eq!(
            shape.filled_indices.as_ref().map(Vec::len),
            Some(fills.len())
        );
        let mut expected = fills.to_vec();
        expected.sort_unstable();
        assert_eq!(shape.filled_cells(shape.filled_count()), expected);

        // Past the cap, tracking drops and the scan still recovers all.
        let mut dense = Shape::new([128, 128, 128]);
        for i in 0..=Shape::TRACK_MAX_FILLED {
            dense.fill_at(i);
        }
        assert!(dense.filled_indices.is_none());
        let cells = dense.filled_cells(dense.filled_count());
        assert_eq!(cells.len(), Shape::TRACK_MAX_FILLED + 1);
        assert_eq!(cells.first(), Some(&[0, 0, 0]));
        // Index 8192 in a 128-wide box: x = 8192 / 16384 = 0,
        // y = (8192 % 16384) / 128 = 64, z = 0.
        assert_eq!(cells.last(), Some(&[0, 64, 0]));
        assert!(cells.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn sparse_shape_faces_match_dense_scan_order() {
        // Mostly-empty box, so update_shape_at_edge takes the filled-cells
        // path; its faces must still match the dense scan cell for cell,
        // in order, including runs, gaps on one line and box corners.
        let mut shape = Shape::new([40, 36, 44]);
        for p in [
            [0, 0, 0],
            [0, 0, 1],
            [0, 0, 3],
            [5, 7, 9],
            [5, 8, 9],
            [5, 9, 9],
            [6, 7, 9],
            [20, 20, 20],
            [39, 35, 43],
            [39, 35, 42],
            [12, 0, 43],
            [12, 35, 0],
        ] {
            shape.fill(p);
        }
        let volume = 40_i128 * 36 * 44;
        assert!(volume > shape.filled_count() as i128 * 32);
        let start = [10, 60, -20];

        // Reference: the dense three-pass scan over every cell.
        let [sx, sy, sz] = shape.size;
        type Map = fn(i32, i32, i32) -> [i32; 3];
        let passes: [(Direction, Direction, i32, i32, i32, Map); 3] = [
            (Direction::North, Direction::South, sx, sy, sz, |a, b, c| {
                [a, b, c]
            }),
            (Direction::Down, Direction::Up, sz, sx, sy, |a, b, c| {
                [b, c, a]
            }),
            (Direction::West, Direction::East, sy, sz, sx, |a, b, c| {
                [c, a, b]
            }),
        ];
        let mut expected = Vec::new();
        for (negative, positive, a_size, b_size, c_size, map) in passes {
            for a in 0..a_size {
                for b in 0..b_size {
                    let mut last = false;
                    for c in 0..=c_size {
                        let full = c != c_size && shape.full(map(a, b, c));
                        let face = if !last && full {
                            Some((negative, map(a, b, c)))
                        } else if last && !full {
                            Some((positive, map(a, b, c - 1)))
                        } else {
                            None
                        };
                        if let Some((direction, local)) = face {
                            let p = std::array::from_fn(|i| start[i] + local[i]);
                            expected.push((p, direction, 3));
                        }
                        last = full;
                    }
                }
            }
        }
        assert!(!expected.is_empty());

        let mut recorder = FaceRecorder::default();
        update_shape_at_edge(&mut recorder, &shape, start, 3).expect("face traversal");
        assert_eq!(recorder.faces, expected);
    }

    #[test]
    fn dense_shape_faces_match_map_scan_order() {
        // Regression for the stride-step dense scan: a non-cubic box (so
        // axis-stride swaps cannot hide) dense enough to stay on the
        // dense path, with runs and gaps along every axis and cells on
        // opposing corners. Its faces must match the old
        // `shape.full(map(a, b, c))` scan cell for cell, in order.
        let mut shape = Shape::new([6, 5, 7]);
        for p in [
            [0, 0, 0],
            [0, 0, 1],
            [0, 0, 3],
            [5, 4, 6],
            [5, 4, 5],
            [2, 0, 3],
            [2, 1, 3],
            [2, 2, 3],
            [2, 4, 3],
            [0, 3, 3],
            [1, 3, 3],
            [3, 3, 3],
            [4, 3, 3],
            [5, 3, 3],
            [3, 4, 0],
            [3, 0, 6],
            [5, 0, 0],
            [0, 4, 6],
        ] {
            shape.fill(p);
        }
        let volume = 6_i128 * 5 * 7;
        assert!(volume <= shape.filled_count() as i128 * 32);
        let start = [-4, 62, 9];

        // Reference: the pre-stride dense scan through map + bounds check.
        let [sx, sy, sz] = shape.size;
        type Map = fn(i32, i32, i32) -> [i32; 3];
        let passes: [(Direction, Direction, i32, i32, i32, Map); 3] = [
            (Direction::North, Direction::South, sx, sy, sz, |a, b, c| {
                [a, b, c]
            }),
            (Direction::Down, Direction::Up, sz, sx, sy, |a, b, c| {
                [b, c, a]
            }),
            (Direction::West, Direction::East, sy, sz, sx, |a, b, c| {
                [c, a, b]
            }),
        ];
        let mut expected = Vec::new();
        for (negative, positive, a_size, b_size, c_size, map) in passes {
            for a in 0..a_size {
                for b in 0..b_size {
                    let mut last = false;
                    for c in 0..=c_size {
                        let full = c != c_size && shape.full(map(a, b, c));
                        let face = if !last && full {
                            Some((negative, map(a, b, c)))
                        } else if last && !full {
                            Some((positive, map(a, b, c - 1)))
                        } else {
                            None
                        };
                        if let Some((direction, local)) = face {
                            let p = std::array::from_fn(|i| start[i] + local[i]);
                            expected.push((p, direction, 3));
                        }
                        last = full;
                    }
                }
            }
        }
        assert!(!expected.is_empty());

        let mut recorder = FaceRecorder::default();
        update_shape_at_edge(&mut recorder, &shape, start, 3).expect("face traversal");
        assert_eq!(recorder.faces, expected);
    }

    #[test]
    fn leaf_probes_cache_distances_and_queue_claims() {
        let mut probes = LeafProbes::new([9, 15, 9]);
        // Unknown until recorded; None (not a leaf) and Some(0)
        // (prevents-decay) must stay distinct once cached.
        assert_eq!(probes.distance_at(probes.index([1, 2, 3])), None);
        probes.record_at(probes.index([1, 2, 3]), None);
        probes.record_at(probes.index([4, 5, 6]), Some(0));
        probes.record_at(probes.index([8, 14, 8]), Some(7));
        assert_eq!(probes.distance_at(probes.index([1, 2, 3])), Some(None));
        assert_eq!(probes.distance_at(probes.index([4, 5, 6])), Some(Some(0)));
        assert_eq!(probes.distance_at(probes.index([8, 14, 8])), Some(Some(7)));
        // Neighbouring cells are not disturbed by the indexing.
        assert_eq!(probes.distance_at(probes.index([1, 2, 4])), None);
        // Out-of-contract distances are left uncached, not truncated.
        probes.record_at(probes.index([0, 0, 0]), Some(9));
        assert_eq!(probes.distance_at(probes.index([0, 0, 0])), None);

        // First queueing wins; equal/larger buckets are duplicates, but a
        // strictly shorter path found later must still queue.
        assert!(probes.claim_queue_at(probes.index([4, 5, 6]), 5));
        assert!(!probes.claim_queue_at(probes.index([4, 5, 6]), 5));
        assert!(!probes.claim_queue_at(probes.index([4, 5, 6]), 6));
        assert!(probes.claim_queue_at(probes.index([4, 5, 6]), 3));
        assert!(!probes.claim_queue_at(probes.index([4, 5, 6]), 4));
        // Trunk seeding blocks re-queueing at any bucket.
        probes.mark_queued_at(probes.index([2, 2, 2]), 0);
        assert!(!probes.claim_queue_at(probes.index([2, 2, 2]), 0));
        assert!(!probes.claim_queue_at(probes.index([2, 2, 2]), 1));
    }

    #[test]
    fn leaf_probes_disable_above_volume_cap() {
        // A sparse 512^3 box must not allocate a per-cell grid; probing
        // falls back to always-read / always-queue.
        let mut probes = LeafProbes::new([512, 512, 512]);
        assert!(probes.distance.is_none() && probes.queued.is_none());
        probes.record_at(probes.index([511, 511, 511]), Some(3));
        assert_eq!(probes.distance_at(probes.index([511, 511, 511])), None);
        assert!(probes.claim_queue_at(probes.index([511, 511, 511]), 3));
        assert!(probes.claim_queue_at(probes.index([511, 511, 511]), 3));
        // Exactly at the cap the cache still engages.
        let at_cap = LeafProbes::new([32, 32, 16]);
        assert!(at_cap.distance.is_some() && at_cap.queued.is_some());
    }

    #[test]
    fn leaf_probes_stale_pop_only_above_best_queued_bucket() {
        // update_leaves relies on this instead of a visited hash set when
        // the cache is on: a leaf queued at 5, then re-queued at 3 by a
        // shorter path, must write only on its bucket-3 pop; the bucket-5
        // duplicate is stale and must not overwrite the distance with 5.
        let mut probes = LeafProbes::new([9, 15, 9]);
        assert!(probes.claim_queue_at(probes.index([4, 5, 6]), 5));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 6]), 5), Some(false));
        assert!(probes.claim_queue_at(probes.index([4, 5, 6]), 3));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 6]), 3), Some(false));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 6]), 4), Some(true));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 6]), 5), Some(true));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 6]), 6), Some(true));
        // A neighbouring cell's queue state does not leak across indices.
        assert!(probes.claim_queue_at(probes.index([4, 5, 7]), 6));
        assert_eq!(probes.stale_pop_at(probes.index([4, 5, 7]), 6), Some(false));
        // Trunk-seeded cells: any leaf-bucket pop would be stale.
        probes.mark_queued_at(probes.index([2, 2, 2]), 0);
        assert_eq!(probes.stale_pop_at(probes.index([2, 2, 2]), 0), Some(false));
        assert_eq!(probes.stale_pop_at(probes.index([2, 2, 2]), 1), Some(true));
        // Cache disabled: no verdict, caller uses its visited set.
        let disabled = LeafProbes::new([512, 512, 512]);
        assert_eq!(disabled.stale_pop_at(disabled.index([511, 511, 511]), 3), None);
    }

    #[test]
    fn shared_cell_index_serves_shape_and_leaf_probes() {
        // update_leaves computes one index per cell and uses it for the
        // shape bit and both probe arrays; that is only sound if shape,
        // probes and cell_index agree on every cell, including across the
        // 64-bit word boundary (indices 63 and 64 in this box).
        let size = [9, 15, 9];
        let mut shape = Shape::new(size);
        let mut probes = LeafProbes::new(size);
        let mut seen = vec![false; 9 * 15 * 9];
        for x in 0..size[0] {
            for y in 0..size[1] {
                for z in 0..size[2] {
                    let i = cell_index(size, [x, y, z]);
                    assert_eq!(i, shape.index([x, y, z]));
                    assert_eq!(i, probes.index([x, y, z]));
                    assert!(!seen[i], "duplicate index {i}");
                    seen[i] = true;
                }
            }
        }
        assert!(seen.iter().all(|hit| *hit));
        for p in [[0, 0, 0], [0, 7, 0], [0, 7, 1], [4, 5, 6], [8, 14, 8]] {
            let i = cell_index(size, p);
            assert!(!shape.full_at(i));
            shape.fill(p);
            assert!(shape.full_at(i) && shape.full(p));
            probes.record_at(i, Some(2));
            assert_eq!(probes.distance_at(i), Some(Some(2)));
            assert!(probes.claim_queue_at(i, 3));
            assert_eq!(probes.stale_pop_at(i, 3), Some(false));
            assert_eq!(probes.stale_pop_at(i, 4), Some(true));
        }
        // A neighbouring cell stays untouched in both structures.
        let neighbor = cell_index(size, [4, 5, 7]);
        assert!(!shape.full_at(neighbor));
        assert_eq!(probes.distance_at(neighbor), None);
    }

    #[test]
    fn neighbor_index_matches_old_inside_and_cell_index() {
        // Regression for the stride-step neighbour lookup in update_leaves:
        // for every cell of a non-cubic box (so axis-stride swaps cannot
        // hide) and every direction, it must return exactly what the old
        // path returned — None when the stepped local coordinate leaves
        // the box (the old six-face inside check), otherwise
        // cell_index of that coordinate.
        let size = [4, 3, 5];
        let strides = cell_strides(size);
        assert_eq!(strides, [15, 5, 1]);
        let directions = || {
            [
                (Direction::West, [-1, 0, 0]),
                (Direction::East, [1, 0, 0]),
                (Direction::Down, [0, -1, 0]),
                (Direction::Up, [0, 1, 0]),
                (Direction::North, [0, 0, -1]),
                (Direction::South, [0, 0, 1]),
            ]
        };
        for x in 0..size[0] {
            for y in 0..size[1] {
                for z in 0..size[2] {
                    let local = [x, y, z];
                    let index = cell_index(size, local);
                    for (direction, delta) in directions() {
                        let stepped = [
                            local[0] + delta[0],
                            local[1] + delta[1],
                            local[2] + delta[2],
                        ];
                        let expected = (0..3)
                            .all(|axis| (0..size[axis]).contains(&stepped[axis]))
                            .then(|| cell_index(size, stepped));
                        assert_eq!(
                            neighbor_index(local, index, size, strides, direction),
                            expected,
                            "local {local:?} delta {delta:?}"
                        );
                    }
                }
            }
        }
        // Degenerate 1-wide axes: every step along them leaves the box,
        // steps along the long axis still land on the adjacent index.
        let size = [1, 1, 3];
        let strides = cell_strides(size);
        assert_eq!(
            neighbor_index([0, 0, 1], 1, size, strides, Direction::West),
            None
        );
        assert_eq!(
            neighbor_index([0, 0, 1], 1, size, strides, Direction::Up),
            None
        );
        assert_eq!(
            neighbor_index([0, 0, 1], 1, size, strides, Direction::North),
            Some(0)
        );
        assert_eq!(
            neighbor_index([0, 0, 1], 1, size, strides, Direction::South),
            Some(2)
        );
    }

    #[test]
    fn distance_text_matches_bucket_numbers() {
        for (bucket, text) in DISTANCE_TEXT.iter().enumerate() {
            assert_eq!(*text, bucket.to_string());
        }
    }

    #[test]
    fn vertical_span_fits_rejects_i32_overflow() {
        // Previously max_y wrapped negative and this passed the height check,
        // sending place_roots into a column loop toward i32::MAX.
        assert!(!vertical_span_fits(0, i32::MAX, 5, -64, 320));
        assert!(!vertical_span_fits(i32::MIN, 0, 5, -64, 320));
        assert!(!vertical_span_fits(1, 1, i32::MAX, -64, i32::MAX));
    }
}
