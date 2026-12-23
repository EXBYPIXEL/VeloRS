//! Entity.collide collection order and step resolution over a collision world.
//! Travel, velocity, grounded flags and inside-block effects remain caller work.
//!
//! Bedrock harmonization: the live Bedrock server stores blocks as
//! name/property cells, not registry state ids, and resolves each cell's
//! collision boxes through its Bedrock shape table before movement. The
//! `BedrockCollisionCell` adapter below feeds those already-resolved local
//! shapes through this same copied collection order (selected entity shapes,
//! then border, then the vanilla block scan) instead of letting the caller
//! bypass it with a direct step-resolve over a flat shape list. Contextual
//! shape selection has already happened in the caller's table, so the
//! adapter ignores the context when returning a cell's shape; suffocation
//! queries are not served here (movement scans never ask) and still belong
//! to the registry-bound world.
use crate::{
    block_collision_scan::{
        BlockCollisionScan, BlockCollisionWorld, CollisionBlock, CollisionScanError, scan_cells,
    },
    collision_context::CollisionContext,
    entity_obstruction::EntityIdentity,
    registry::BlockStateId,
};
use horizon_core::{
    geometry::{
        Aabb, Axis, ShapeError, ShapeOp, Vec3, VoxelShape, entity_collision_bounds,
        try_resolve_step_movement_into,
    },
    position::{BlockPos, ChunkPos},
};
use std::cell::RefCell;

thread_local! {
    static MOVE_SHAPES: RefCell<Vec<VoxelShape>> = const { RefCell::new(Vec::new()) };
}

/// How far below the feet `Entity.getAvailableSpaceBelow` looks for ground.
const GROUND_RANGE: f64 = 1.0;

pub trait EntityMovementWorld {
    type Error;
    /// Return native-selected entity shapes in query order. Selection occurs
    /// once, even for zero movement, and the list is reused during stepping.
    fn entity_collisions(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> Result<Vec<VoxelShape>, Self::Error>;
    /// Obtain the border, check isInsideCloseToBorder and fetch its shape only
    /// when applicable. Called before block iteration for each collision query.
    fn movement_border(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> Result<Option<VoxelShape>, Self::Error>;
}

pub struct MovementRequest<'a> {
    pub entity: EntityIdentity,
    /// Captured context for this entity. Experimental minecart exclusions need
    /// their separate context layer; ordinary captured contexts are supported.
    pub context: CollisionContext<'a>,
    pub bounds: Aabb,
    pub movement: Vec3,
    pub max_step: f32,
    pub on_ground: bool,
    /// Per block scan, including skipped cursor cells.
    pub candidate_budget: usize,
}

pub fn resolve_world_movement<W, E>(
    world: &mut W,
    request: MovementRequest<'_>,
) -> Result<Vec3, CollisionScanError<E>>
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    let entities = world
        .entity_collisions(
            request.entity,
            entity_collision_bounds(request.movement, request.bounds, request.max_step),
        )
        .map_err(CollisionScanError::World)?;
    if request.movement.length_squared() == 0.0 {
        return Ok(request.movement);
    }
    // Vanilla walks the whole box a movement expands to with no candidate
    // counter, so a movement big enough to pass the caller's budget is slow
    // there, never fatal (#6124: a legal movement_speed of 400 crossed more
    // than a million cells on a diagonal and aborted the game). The budget
    // only has to cover the cells both queries of a step can visit: the
    // sweep, and the step's own box raised by max_step. The step query
    // also drops 1e-5 below the feet when the body did not land, which
    // crosses into the cell below when the feet sit just above a cell
    // boundary; leaving it out of the sweep undercounts that scan by a
    // whole row and a tight budget fails the step with VisitBudget.
    let sweep = request
        .bounds
        .expand_towards(request.movement)
        .expand_towards(Vec3::new(0.0, f64::from(request.max_step.max(0.0)), 0.0))
        .expand_towards(Vec3::new(0.0, -f64::from(1.0e-5_f32), 0.0));
    let candidate_budget = scan_cells(sweep).map_or(request.candidate_budget, |cells| {
        cells.max(request.candidate_budget)
    });
    let mut shapes = MOVE_SHAPES.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
    let result = try_resolve_step_movement_into(
        request.movement,
        request.bounds,
        request.max_step,
        request.on_ground,
        &mut shapes,
        |bounds, shapes| {
            // A box's blocks are a few dozen shapes at most: reuse thread-local storage across ticks.
            let needed = entities.len() + 16;
            if shapes.capacity() < needed {
                shapes.reserve(needed - shapes.len());
            }
            shapes.extend_from_slice(&entities);
            if let Some(border) = world
                .movement_border(request.entity, bounds)
                .map_err(CollisionScanError::World)?
            {
                shapes.push(border);
            }
            for hit in
                BlockCollisionScan::new(world, request.context, bounds, false, candidate_budget)?
            {
                shapes.push(hit?.shape);
            }
            Ok(())
        },
    );
    shapes.clear();
    if shapes.capacity() <= 256 {
        MOVE_SHAPES.with(|cell| *cell.borrow_mut() = shapes);
    }
    result
}

/// One Bedrock block cell whose collision shapes the caller already resolved
/// from its name/property shape table. Shapes are local to the cell (the
/// scan moves them to `position`, as it does registry shapes); a cell with
/// several boxes carries one shape per box and they are unioned here, so
/// this module stays the single owner of collection order.
#[derive(Clone, Debug)]
pub struct BedrockCollisionCell {
    pub position: [i32; 3],
    pub shapes: Vec<VoxelShape>,
    /// A moving piston/block cell: the scan keeps it on the second outer
    /// layer, as vanilla does for `MovingPistonBlock`.
    pub moving_piston: bool,
}
impl BedrockCollisionCell {
    pub fn new(position: [i32; 3], shapes: Vec<VoxelShape>) -> Self {
        Self {
            position,
            shapes,
            moving_piston: false,
        }
    }
    /// Whether any shape reaches outside its own cell (a fence's 1.5-high
    /// post, a wall, an extended piston head): the scan only keeps such a
    /// cell on the query box's outer layer when this holds.
    fn large(&self) -> bool {
        self.shapes.iter().any(|shape| {
            shape.bounds().is_some_and(|bounds| {
                let lo = bounds.min_position();
                let hi = bounds.max_position();
                lo.x < 0.0 || lo.y < 0.0 || lo.z < 0.0 || hi.x > 1.0 || hi.y > 1.0 || hi.z > 1.0
            })
        })
    }
}

/// Sparse Bedrock cells plus already-selected entity shapes and an optional
/// border shape, presented as the collision world the copied
/// `Entity.collide` collection expects. Cells absent from the list are
/// empty; the caller collects every cell the movement can reach.
///
/// Cells are indexed once by position: the scan asks about every cursor
/// cell (most of them absent), so a linear search per query made each
/// movement quadratic in the collected cells, and the multi-box union and
/// large/empty flags were recomputed on every query. Duplicate cells at
/// one position are merged into one entry instead of the later cell being
/// silently shadowed by the first: their shapes union, and the
/// large/moving-piston flags combine.
///
/// The live caller collects cells in ascending x/y/z scan order, which is
/// already sorted by position, so re-sorting on every movement paid an
/// O(n log n) sort (plus the index allocation) for an order that was
/// already there. `sorted_cell_order` checks sortedness in one linear
/// pass and leaves the order empty for the identity case; only genuinely
/// unsorted input is sorted.
struct BedrockMovementWorld<'a> {
    cells: &'a [BedrockCollisionCell],
    entities: &'a [VoxelShape],
    border: Option<VoxelShape>,
    /// Cell indices sorted by position, grouped by `entries`. Empty when
    /// the cells arrived sorted, meaning the identity order.
    order: Vec<usize>,
    entries: Vec<PreparedBedrockCell>,
    /// Joined shape per entry, computed on first use: the scan only asks
    /// for cells whose shape intersects the query box, so unioning every
    /// collected cell up front would do work the scan never needs.
    joined: Vec<Option<Result<VoxelShape, ShapeError>>>,
    /// Sections (block y >> 4) holding any cell, and those holding a cell
    /// that may reach out of its own cell; sorted and deduplicated.
    sections: Vec<i32>,
    reaching_sections: Vec<i32>,
}
struct PreparedBedrockCell {
    position: [i32; 3],
    /// Range of sorted positions of the cells merged at this position
    /// (resolve each through `cell_index`).
    cells: std::ops::Range<usize>,
    large: bool,
    moving_piston: bool,
    empty: bool,
}
/// The permutation that sorts `cells` by position (stable for duplicates
/// at one position), or an empty vec when they already arrive sorted and
/// the identity order applies.
fn sorted_cell_order(cells: &[BedrockCollisionCell]) -> Vec<usize> {
    if cells
        .windows(2)
        .all(|pair| pair[0].position <= pair[1].position)
    {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by_key(|&index| (cells[index].position, index));
    order
}

/// The cell index at sorted position `index` under `order` (empty means
/// identity, see `sorted_cell_order`).
fn cell_index(order: &[usize], index: usize) -> usize {
    order.get(index).copied().unwrap_or(index)
}

/// Record `section` in a sorted, deduplicated section list. Entries arrive
/// sorted by `[x, y, z]`, so one section repeats for whole columns of
/// cells: pushing every entry's section and sorting the result paid an
/// O(n log n) sort over all collected cells per movement, while the
/// distinct sections a movement spans are only a handful. `last` caches
/// the most recently recorded section (already in the list, so a repeat
/// needs no search at all); a genuinely new section is inserted at its
/// sorted position. The resulting list is exactly the sorted, deduplicated
/// set the push-then-sort version produced.
fn note_section(sections: &mut Vec<i32>, last: &mut Option<i32>, section: i32) {
    if *last == Some(section) {
        return;
    }
    *last = Some(section);
    if let Err(position) = sections.binary_search(&section) {
        sections.insert(position, section);
    }
}

impl<'a> BedrockMovementWorld<'a> {
    fn new(
        cells: &'a [BedrockCollisionCell],
        entities: &'a [VoxelShape],
        border: Option<VoxelShape>,
    ) -> Self {
        let order = sorted_cell_order(cells);
        let mut entries: Vec<PreparedBedrockCell> = Vec::new();
        let mut sections = Vec::new();
        let mut reaching_sections = Vec::new();
        let mut last_section = None;
        let mut last_reaching_section = None;
        let mut start = 0;
        while start < cells.len() {
            let position = cells[cell_index(&order, start)].position;
            let mut end = start + 1;
            while end < cells.len() && cells[cell_index(&order, end)].position == position {
                end += 1;
            }
            let large = (start..end).any(|index| cells[cell_index(&order, index)].large());
            let moving_piston =
                (start..end).any(|index| cells[cell_index(&order, index)].moving_piston);
            let empty = (start..end).all(|index| {
                cells[cell_index(&order, index)]
                    .shapes
                    .iter()
                    .all(VoxelShape::is_empty)
            });
            note_section(&mut sections, &mut last_section, position[1] >> 4);
            if large || moving_piston {
                note_section(
                    &mut reaching_sections,
                    &mut last_reaching_section,
                    position[1] >> 4,
                );
            }
            entries.push(PreparedBedrockCell {
                position,
                cells: start..end,
                large,
                moving_piston,
                empty,
            });
            start = end;
        }
        let joined = vec![None; entries.len()];
        Self {
            cells,
            entities,
            border,
            order,
            entries,
            joined,
            sections,
            reaching_sections,
        }
    }
    fn entry(&self, position: BlockPos) -> Option<(usize, &PreparedBedrockCell)> {
        let key = [position.x, position.y, position.z];
        let index = self.entries.partition_point(|entry| entry.position < key);
        self.entries
            .get(index)
            .filter(|entry| entry.position == key)
            .map(|entry| (index, entry))
    }
}
impl BlockCollisionWorld for BedrockMovementWorld<'_> {
    type Error = ShapeError;
    type Chunk = ();
    fn collision_chunk(&mut self, _position: ChunkPos) -> Result<Option<Self::Chunk>, Self::Error> {
        // Sparse cells: every chunk answers, absent cells are empty.
        Ok(Some(()))
    }
    fn collision_block(
        &mut self,
        _chunk: Self::Chunk,
        position: BlockPos,
    ) -> Result<CollisionBlock, Self::Error> {
        Ok(match self.entry(position) {
            Some((index, entry)) => CollisionBlock {
                // The scan only carries the id back to `context_shape`;
                // index + 1 keeps 0 for "no cell".
                state: BlockStateId(index as u32 + 1),
                large_collision_shape: entry.large,
                moving_piston: entry.moving_piston,
                empty_shape: entry.empty,
            },
            None => CollisionBlock {
                state: BlockStateId(0),
                large_collision_shape: false,
                moving_piston: false,
                empty_shape: true,
            },
        })
    }
    fn is_suffocating(
        &mut self,
        _chunk: Self::Chunk,
        _block: CollisionBlock,
        _position: BlockPos,
    ) -> Result<bool, Self::Error> {
        // Movement and no-collision scans pass `only_suffocating: false`
        // and never ask; suffocation stays with the registry-bound world.
        Ok(false)
    }
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        _position: BlockPos,
        _context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, Self::Error> {
        // Bedrock shapes were resolved against the caller's state/props
        // table before collection, so no context dispatch remains here.
        let Some(index) = block.state.0.checked_sub(1).map(|index| index as usize) else {
            return Ok(VoxelShape::empty());
        };
        if index >= self.entries.len() {
            // A state id this world never issued (a block carried over
            // from another world instance): no cell, no shape, no panic.
            return Ok(VoxelShape::empty());
        }
        if self.joined[index].is_none() {
            let mut joined = VoxelShape::empty();
            let mut result = Ok(());
            for sorted in self.entries[index].cells.clone() {
                let cell = cell_index(&self.order, sorted);
                for shape in &self.cells[cell].shapes {
                    match joined.join_unoptimized(shape, ShapeOp::OR) {
                        Ok(next) => joined = next,
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                }
                if result.is_err() {
                    break;
                }
            }
            self.joined[index] = Some(result.map(|()| joined));
        }
        self.joined[index].clone().expect("just computed")
    }
    fn may_reach_out(&mut self, _chunk: Self::Chunk, section_y: i32) -> Result<bool, Self::Error> {
        Ok(self.reaching_sections.binary_search(&section_y).is_ok())
    }
    fn section_is_empty(
        &mut self,
        _chunk: Self::Chunk,
        section_y: i32,
    ) -> Result<bool, Self::Error> {
        Ok(self.sections.binary_search(&section_y).is_err())
    }
    fn missing_chunks_stay_missing(&self) -> bool {
        true
    }
}
impl EntityMovementWorld for BedrockMovementWorld<'_> {
    type Error = ShapeError;
    fn entity_collisions(
        &mut self,
        _entity: EntityIdentity,
        _bounds: Aabb,
    ) -> Result<Vec<VoxelShape>, Self::Error> {
        // Already selected upstream (source, spectators and the
        // canCollideWith policy applied by the caller), in query order.
        Ok(self.entities.to_vec())
    }
    fn movement_border(
        &mut self,
        _entity: EntityIdentity,
        _bounds: Aabb,
    ) -> Result<Option<VoxelShape>, Self::Error> {
        Ok(self.border.clone())
    }
}

/// Bedrock entry to the copied `Entity.collide`: resolve `movement` for
/// `bounds` against sparse resolved cells, selected entity shapes and an
/// optional border shape, in vanilla collection order with step-up.
#[allow(clippy::too_many_arguments)]
pub fn resolve_bedrock_movement(
    cells: &[BedrockCollisionCell],
    entities: &[VoxelShape],
    border: Option<VoxelShape>,
    context: CollisionContext<'_>,
    bounds: Aabb,
    movement: Vec3,
    max_step: f32,
    on_ground: bool,
) -> Result<Vec3, CollisionScanError<ShapeError>> {
    resolve_world_movement(
        &mut BedrockMovementWorld::new(cells, entities, border),
        MovementRequest {
            entity: context.entity().unwrap_or(EntityIdentity(0)),
            context,
            bounds,
            movement,
            max_step,
            on_ground,
            candidate_budget: 1_000_000,
        },
    )
}

/// Entity-bearing CollisionGetter.noCollision, with block/context selection
/// supplied by the caller (including an always-fluid context when requested).
/// Native short-circuits blocks, then entity selection, then border geometry.
pub struct CollisionCheckRequest<'a> {
    pub entity: EntityIdentity,
    pub context: CollisionContext<'a>,
    pub bounds: Aabb,
    pub candidate_budget: usize,
}
pub fn no_world_collision<W, E>(
    world: &mut W,
    request: CollisionCheckRequest<'_>,
) -> Result<bool, CollisionScanError<E>>
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    // Vanilla `noCollision` walks the whole box with no candidate counter,
    // so size the budget from the box itself, as `resolve_world_movement`
    // and `in_range_of_ground` do: a wide box (a large entity, a spawn
    // check) visiting more cells than the caller's budget used to fail
    // with VisitBudget — read as obstructed by callers that map the error
    // to false — even in open air.
    let candidate_budget = scan_cells(request.bounds)
        .map_or(request.candidate_budget, |cells| {
            cells.max(request.candidate_budget)
        });
    if BlockCollisionScan::any_collision(
        world,
        request.context,
        request.bounds,
        false,
        candidate_budget,
    )? {
        return Ok(false);
    }
    // An empty selected shape collides with nothing; only a shape with
    // volume makes the box obstructed (vanilla's selection never returns
    // empty shapes, but a pre-selected Bedrock list may carry one).
    if world
        .entity_collisions(request.entity, request.bounds)
        .map_err(CollisionScanError::World)?
        .iter()
        .any(|shape| !shape.is_empty())
    {
        return Ok(false);
    }
    if let Some(border) = world
        .movement_border(request.entity, request.bounds)
        .map_err(CollisionScanError::World)?
    {
        let entity = VoxelShape::from_box(request.bounds).map_err(CollisionScanError::Shape)?;
        return border
            .join_is_not_empty(&entity, ShapeOp::AND)
            .map(|overlap| !overlap)
            .map_err(CollisionScanError::Shape);
    }
    Ok(true)
}

/// `ServerPlayerGameMode.isInRangeOfGround`: nothing collides with the body and
/// `Entity.getAvailableSpaceBelow(1.0)` is less than a block, so a player who
/// keeps flying through a game mode change lands when standing on the ground.
///
/// shortcut: entity colliders stay out, as in the rest of this collision world,
/// so standing on a boat counts as air; upgrade when that must count as ground.
pub fn in_range_of_ground<W, E>(world: &mut W, bounds: Aabb) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    // getAvailableSpaceBelow collects the colliders of the box one block under
    // the feet up to them; the body's own colliders come with that box.
    let below = bounds.move_by(Vec3::new(0.0, -GROUND_RANGE, 0.0));
    let reach = Aabb::new(below.min_position(), bounds.max_position());
    // Size the budget from the reach box itself, as
    // `resolve_world_movement` does for its sweep: a fixed cap made a
    // body whose reach visits more cells than the cap read as mid-air
    // (VisitBudget -> false) even standing on the floor.
    let candidate_budget = scan_cells(reach).map_or(1_000_000, |cells| cells.max(1_000_000));
    let Ok(scan) = BlockCollisionScan::new(
        world,
        // collectAllColliders without the body's own context, as
        // no_collision_empty: it changes only powder snow and a strider's
        // fluids, neither of which holds a flying player up.
        CollisionContext::empty(false),
        reach,
        false,
        candidate_budget,
    ) else {
        return false;
    };
    let mut colliders = Vec::new();
    for hit in scan {
        let Ok(hit) = hit else {
            return false;
        };
        colliders.push(hit.shape);
    }
    in_range_of_ground_among(bounds, &colliders)
}

/// The collider half: `collectAllColliders(body).isEmpty()` and `Shapes.collide`
/// one block down from the body.
fn in_range_of_ground_among(bounds: Aabb, colliders: &[VoxelShape]) -> bool {
    let Ok(body) = VoxelShape::from_box(bounds) else {
        return false;
    };
    if colliders
        .iter()
        .any(|shape| shape.join_is_not_empty(&body, ShapeOp::AND).unwrap_or(true))
    {
        return false;
    }
    -VoxelShape::collide_all(Axis::Y, bounds, colliders, -GROUND_RANGE) < GROUND_RANGE
}

#[cfg(test)]
mod ground_range_tests {
    use super::*;

    /// A full block's collision shape, in world coordinates.
    fn block(x: f64, y: f64, z: f64) -> VoxelShape {
        let corner = |dx, dy, dz| Vec3::new(x + dx, y + dy, z + dz);
        VoxelShape::from_box(Aabb::new(corner(0.0, 0.0, 0.0), corner(1.0, 1.0, 1.0)))
            .expect("a unit cube")
    }

    /// A player's box, feet at `y`.
    fn body(y: f64) -> Aabb {
        Aabb::new(Vec3::new(0.0, y, 0.0), Vec3::new(0.6, y + 1.8, 0.6))
    }

    /// The floor is within the block below the feet: in range, so a flying
    /// player lands.
    #[test]
    fn a_body_on_or_near_the_floor_is_in_range_of_ground() {
        assert!(in_range_of_ground_among(body(1.0), &[block(0.0, 0.0, 0.0)]));
        // Hovering half a block up: the ground is still within its reach.
        assert!(in_range_of_ground_among(body(1.5), &[block(0.0, 0.0, 0.0)]));
    }

    /// Nothing within a block below the feet: mid-air, so the player keeps
    /// flying.
    #[test]
    fn a_body_high_in_the_air_is_not_in_range_of_ground() {
        assert!(!in_range_of_ground_among(
            body(10.0),
            &[block(0.0, 0.0, 0.0)]
        ));
        assert!(!in_range_of_ground_among(body(10.0), &[]));
    }

    /// A body inside a block is not standing on ground.
    #[test]
    fn a_body_inside_a_block_is_not_in_range_of_ground() {
        assert!(!in_range_of_ground_among(
            body(0.5),
            &[block(0.0, 0.0, 0.0)]
        ));
    }
}

#[cfg(test)]
mod collision_check_tests {
    use super::*;
    use std::convert::Infallible;

    /// Air everywhere, with caller-selected entity shapes and an optional
    /// floor block at the origin cell.
    struct Air {
        entities: Vec<VoxelShape>,
        floor: bool,
    }
    impl BlockCollisionWorld for Air {
        type Error = Infallible;
        type Chunk = ();
        fn collision_chunk(&mut self, _: ChunkPos) -> Result<Option<()>, Infallible> {
            Ok(Some(()))
        }
        fn collision_block(
            &mut self,
            _: (),
            position: BlockPos,
        ) -> Result<CollisionBlock, Infallible> {
            let floor = self.floor && position == BlockPos::new(0, 0, 0);
            Ok(CollisionBlock {
                state: BlockStateId(u32::from(floor)),
                large_collision_shape: false,
                moving_piston: false,
                empty_shape: !floor,
            })
        }
        fn is_suffocating(
            &mut self,
            _: (),
            _: CollisionBlock,
            _: BlockPos,
        ) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn context_shape(
            &mut self,
            _: CollisionBlock,
            _: BlockPos,
            _: &CollisionContext<'_>,
        ) -> Result<VoxelShape, Infallible> {
            Ok(VoxelShape::block())
        }
    }
    impl EntityMovementWorld for Air {
        type Error = Infallible;
        fn entity_collisions(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Vec<VoxelShape>, Infallible> {
            Ok(self.entities.clone())
        }
        fn movement_border(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Option<VoxelShape>, Infallible> {
            Ok(None)
        }
    }

    fn check(world: &mut Air) -> bool {
        no_world_collision(
            world,
            CollisionCheckRequest {
                entity: EntityIdentity(0),
                context: CollisionContext::position(0.0),
                bounds: Aabb::new(Vec3::ZERO, Vec3::new(0.6, 1.8, 0.6)),
                candidate_budget: 1_000_000,
            },
        )
        .expect("air resolves")
    }

    #[test]
    fn an_empty_entity_shape_does_not_obstruct() {
        let mut world = Air {
            entities: vec![VoxelShape::empty()],
            floor: false,
        };
        assert!(check(&mut world));
        world.entities = vec![VoxelShape::block()];
        assert!(!check(&mut world));
    }

    #[test]
    fn a_wide_body_on_the_floor_is_in_range_of_ground() {
        // The reach box of a 500-wide body visits more than the old fixed
        // million-cell budget; that used to read as mid-air.
        let mut world = Air {
            entities: Vec::new(),
            floor: true,
        };
        let bounds = Aabb::new(
            Vec3::new(-250.0, 1.0, -250.0),
            Vec3::new(250.0, 2.8, 250.0),
        );
        assert!(in_range_of_ground(&mut world, bounds));
    }

    #[test]
    fn a_wide_box_in_air_is_unobstructed() {
        // The box visits 504 * 5 * 504 = 1,270,080 cells, more than the
        // caller's million-cell budget; that used to fail with
        // VisitBudget instead of answering, even with nothing in the way.
        let mut world = Air {
            entities: Vec::new(),
            floor: false,
        };
        let bounds = Aabb::new(
            Vec3::new(-250.0, 0.0, -250.0),
            Vec3::new(250.0, 1.8, 250.0),
        );
        let check = |world: &mut Air| {
            no_world_collision(
                world,
                CollisionCheckRequest {
                    entity: EntityIdentity(0),
                    context: CollisionContext::position(0.0),
                    bounds,
                    candidate_budget: 1_000_000,
                },
            )
            .expect("a wide box resolves instead of exhausting the budget")
        };
        assert!(check(&mut world));
        // The same wide box over the floor block is obstructed.
        world.floor = true;
        assert!(!check(&mut world));
    }
}

#[cfg(test)]
mod bedrock_movement_tests {
    use super::*;

    fn body(y: f64) -> Aabb {
        Aabb::new(Vec3::new(0.2, y, 0.2), Vec3::new(0.8, y + 1.8, 0.8))
    }
    fn shape(min: Vec3, max: Vec3) -> VoxelShape {
        VoxelShape::from_box(Aabb::new(min, max)).expect("a valid box")
    }
    fn resolve(
        cells: &[BedrockCollisionCell],
        entities: &[VoxelShape],
        bounds: Aabb,
        movement: Vec3,
    ) -> Vec3 {
        resolve_bedrock_movement(
            cells,
            entities,
            None,
            CollisionContext::position(bounds.min_position().y),
            bounds,
            movement,
            0.6,
            false,
        )
        .expect("sparse cells resolve")
    }

    #[test]
    fn a_bedrock_floor_cell_stops_the_fall() {
        let cells = [BedrockCollisionCell::new(
            [0, 0, 0],
            vec![VoxelShape::block()],
        )];
        let resolved = resolve(&cells, &[], body(1.2), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.2).abs() < 1.0e-9, "{resolved:?}");
    }

    #[test]
    fn multi_box_cells_and_entity_shapes_both_stop_movement() {
        // Two boxes in one cell union into the wall the body runs into.
        let cells = [BedrockCollisionCell::new(
            [0, 1, 0],
            vec![
                shape(Vec3::new(0.9, 0.0, 0.0), Vec3::new(1.0, 0.5, 1.0)),
                shape(Vec3::new(0.9, 0.5, 0.0), Vec3::new(1.0, 1.0, 1.0)),
            ],
        )];
        let resolved = resolve(&cells, &[], body(1.0), Vec3::new(0.5, 0.0, 0.0));
        assert!((resolved.x - 0.1).abs() < 1.0e-9, "{resolved:?}");
        // A selected entity shape stops the same move with no cells at all.
        let entity = shape(Vec3::new(0.9, 1.0, 0.0), Vec3::new(1.0, 2.0, 1.0));
        let resolved = resolve(&[], &[entity], body(1.0), Vec3::new(0.5, 0.0, 0.0));
        assert!((resolved.x - 0.1).abs() < 1.0e-9, "{resolved:?}");
    }

    #[test]
    fn a_large_fence_shape_is_kept_on_the_outer_layer() {
        // The 1.5-high post lives in the cell below the feet; the scan must
        // keep that outer cell because the shape reaches out of it.
        let cells = [BedrockCollisionCell::new(
            [0, 0, 0],
            vec![shape(Vec3::ZERO, Vec3::new(1.0, 1.5, 1.0))],
        )];
        let resolved = resolve(&cells, &[], body(1.6), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.1).abs() < 1.0e-9, "{resolved:?}");
    }

    #[test]
    fn duplicate_cells_at_one_position_merge_instead_of_shadowing() {
        // The first cell at the floor position is empty; the second carries
        // the floor. Dropping the second (first-match lookup) let the body
        // fall straight through.
        let cells = [
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::empty()]),
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::block()]),
        ];
        let resolved = resolve(&cells, &[], body(1.2), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.2).abs() < 1.0e-9, "{resolved:?}");
    }

    #[test]
    fn sorted_cells_skip_the_sort_and_still_merge_duplicates() {
        // The live caller collects in ascending x/y/z order, so the
        // identity fast path must answer exactly like the sorted order:
        // no permutation allocated, and duplicate cells at the floor
        // position still merge instead of the empty first cell shadowing
        // the floor.
        let cells = [
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::empty()]),
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new([1, 0, 0], vec![VoxelShape::block()]),
        ];
        assert!(sorted_cell_order(&cells).is_empty());
        let resolved = resolve(&cells, &[], body(1.2), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.2).abs() < 1.0e-9, "{resolved:?}");
        // Unsorted input still gets a real permutation, stable for the
        // two cells sharing a position.
        let unsorted = [
            BedrockCollisionCell::new([1, 0, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::empty()]),
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::block()]),
        ];
        assert_eq!(sorted_cell_order(&unsorted), vec![1, 2, 0]);
        let resolved = resolve(&unsorted, &[], body(1.2), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.2).abs() < 1.0e-9, "{resolved:?}");
    }

    #[test]
    fn sections_are_sorted_and_deduplicated_without_sorting_every_cell() {
        // Cells arrive unsorted and repeat sections across x columns
        // (y = -1 in two columns, y = 16..=17 in three); the section
        // lists must still be exactly the sorted, deduplicated sets,
        // including negative sections (y >> 4 floors: -1 and -16 share
        // section -1, -17 is section -2). Only the large shape at
        // y = -17 and the moving piston at y = 16 reach out.
        let mut piston = BedrockCollisionCell::new([4, 16, 0], vec![VoxelShape::block()]);
        piston.moving_piston = true;
        let cells = [
            BedrockCollisionCell::new([2, 17, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new([0, -1, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new(
                [1, -17, 0],
                vec![shape(Vec3::ZERO, Vec3::new(1.0, 1.5, 1.0))],
            ),
            BedrockCollisionCell::new([0, 0, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new([3, -1, 5], vec![VoxelShape::block()]),
            piston,
            BedrockCollisionCell::new([5, 17, 0], vec![VoxelShape::block()]),
            BedrockCollisionCell::new([6, -16, 0], vec![VoxelShape::block()]),
        ];
        let mut world = BedrockMovementWorld::new(&cells, &[], None);
        assert_eq!(world.sections, vec![-2, -1, 0, 1]);
        assert_eq!(world.reaching_sections, vec![-2, 1]);
        // The scan-facing answers follow the same lists.
        assert!(!world.section_is_empty((), -1).expect("sections answer"));
        assert!(world.section_is_empty((), 2).expect("sections answer"));
        assert!(world.may_reach_out((), -2).expect("sections answer"));
        assert!(!world.may_reach_out((), 0).expect("sections answer"));
    }

    #[test]
    fn the_floor_is_found_among_many_collected_cells() {
        let mut cells: Vec<BedrockCollisionCell> = (-8..8)
            .flat_map(|x| (-8..8).map(move |z| [x, -4, z]))
            .map(|position| BedrockCollisionCell::new(position, vec![VoxelShape::block()]))
            .collect();
        cells.push(BedrockCollisionCell::new(
            [0, 0, 0],
            vec![VoxelShape::block()],
        ));
        let resolved = resolve(&cells, &[], body(1.2), Vec3::new(0.0, -0.5, 0.0));
        assert!((resolved.y + 0.2).abs() < 1.0e-9, "{resolved:?}");
    }

    /// A single full wall block at (1, 1, 0), nothing else anywhere.
    struct Wall;
    impl BlockCollisionWorld for Wall {
        type Error = std::convert::Infallible;
        type Chunk = ();
        fn collision_chunk(
            &mut self,
            _: ChunkPos,
        ) -> Result<Option<()>, std::convert::Infallible> {
            Ok(Some(()))
        }
        fn collision_block(
            &mut self,
            _: (),
            position: BlockPos,
        ) -> Result<CollisionBlock, std::convert::Infallible> {
            let wall = position == BlockPos::new(1, 1, 0);
            Ok(CollisionBlock {
                state: BlockStateId(u32::from(wall)),
                large_collision_shape: false,
                moving_piston: false,
                empty_shape: !wall,
            })
        }
        fn is_suffocating(
            &mut self,
            _: (),
            _: CollisionBlock,
            _: BlockPos,
        ) -> Result<bool, std::convert::Infallible> {
            Ok(false)
        }
        fn context_shape(
            &mut self,
            _: CollisionBlock,
            _: BlockPos,
            _: &CollisionContext<'_>,
        ) -> Result<VoxelShape, std::convert::Infallible> {
            Ok(VoxelShape::block())
        }
    }
    impl EntityMovementWorld for Wall {
        type Error = std::convert::Infallible;
        fn entity_collisions(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Vec<VoxelShape>, std::convert::Infallible> {
            Ok(Vec::new())
        }
        fn movement_border(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Option<VoxelShape>, std::convert::Infallible> {
            Ok(None)
        }
    }

    #[test]
    fn the_step_query_epsilon_row_fits_the_candidate_budget() {
        // Feet just above y = 1: the step query's 1e-5 drop below the
        // feet crosses into the cell row below, so that scan visits
        // 4 * 6 * 3 = 72 cells while the movement sweep without the
        // epsilon counts only 4 * 5 * 3 = 60. A budget of exactly the
        // sweep size must still resolve (the wall is too tall to step
        // onto, so the body stops against it) instead of VisitBudget.
        let bounds = Aabb::new(
            Vec3::new(0.2, 1.000005, 0.2),
            Vec3::new(0.8, 2.800005, 0.8),
        );
        let resolved = resolve_world_movement(
            &mut Wall,
            MovementRequest {
                entity: EntityIdentity(0),
                context: CollisionContext::position(1.000005),
                bounds,
                movement: Vec3::new(0.5, 0.0, 0.0),
                max_step: 0.6,
                on_ground: true,
                candidate_budget: 60,
            },
        )
        .expect("the epsilon row is inside the raised budget");
        assert!((resolved.x - 0.2).abs() < 1.0e-9, "{resolved:?}");
        assert_eq!((resolved.y, resolved.z), (0.0, 0.0));
    }

    #[test]
    fn zero_movement_resolves_to_zero() {
        let cells = [BedrockCollisionCell::new(
            [0, 0, 0],
            vec![VoxelShape::block()],
        )];
        assert_eq!(
            resolve(&cells, &[], body(0.5), Vec3::ZERO),
            Vec3::ZERO
        );
    }
}
