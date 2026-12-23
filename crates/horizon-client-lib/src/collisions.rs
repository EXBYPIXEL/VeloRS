//! Collision queries against the resident chunks (adapted from upstream
//! `horizon-client-render/src/collisions.rs`; see PROVENANCE.md). Kept: the
//! subject record, `SceneCollisions`/`EntityCollisions` and their
//! `horizon_world` trait impls, `resolve`/`unobstructed` and the
//! `no_collision_*` helpers. Omitted: shulker/piston block-entity data (the
//! shim `World` holds none, so those queries answer None as upstream does
//! when no such block entity is present) and the palette fast paths.
use crate::{Result, world::World};
use horizon_core::{
    geometry::{Aabb, Vec3, VoxelShape, border::BorderGeometry},
    position::{BlockPos, ChunkPos},
};
use horizon_world::{
    block_collision::{
        BlockCollisionRegistry, CollisionQueryError, DynamicCollisionWorld,
        ShulkerCollisionState,
    },
    block_collision_scan::{BlockCollisionWorld, CollisionBlock},
    collision_context::{CollisionContext, CollisionEntity, CollisionItem},
    collision_exclusions::{self, CollisionExclusions},
    dynamic_support::DynamicSupportWorld,
    entity_collision::preselected_entity_collision_shapes,
    entity_obstruction::EntityIdentity,
    fluid::{FluidKind, FluidState},
    liquid_collision::LiquidCollisionWorld,
    piston_shape::PistonCollisionWorld,
    powder_snow_collision::{PowderSnowEntity, PowderSnowWorld},
    registry::BlockStateId,
    registry_collision_scan::{CollisionChunks, RegistryCollisionWorld},
    world_movement::{CollisionCheckRequest, EntityMovementWorld, MovementRequest, no_world_collision},
};
use std::io;

/// What powder snow's and liquids' contextual collisions ask of the colliding
/// entity (`PowderSnowBlock` and `LiquidBlock.getCollisionShape`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PowderSnowSubject<'a> {
    pub main_hand: Option<CollisionItem<'a>>,
    pub fall_distance: f64,
    /// `FallingBlockEntity`.
    pub falling_block: bool,
    /// A living entity with leather boots on its feet.
    pub leather_boots: bool,
    /// `EntityTypeTags.POWDER_SNOW_WALKABLE_MOBS`.
    pub walkable_type: bool,
    /// A strider: lava sources hold it up (`canStandOnFluid`), on its
    /// `getLiquidCollisionShape`.
    pub lava_walker: bool,
    /// Collide with the position context's entity class (none), so content shapes declared
    /// for the living class do not apply: an armor stand without leather boots.
    pub position_class: bool,
}
/// `Strider.getLiquidCollisionShape`: `Block.column(16.0, 0.0, 8.0)`.
/// Built once and cloned: `from_cube` allocates the axis coordinates and a
/// fresh shape identity on every liquid query, while cloning the cached
/// complex shape is one `Arc` bump.
fn strider_liquid_shape() -> VoxelShape {
    static SHAPE: std::sync::OnceLock<VoxelShape> = std::sync::OnceLock::new();
    SHAPE
        .get_or_init(|| {
            VoxelShape::from_cube([1, 2, 1], &[true, false])
                .expect("a valid half-block column")
        })
        .clone()
}

pub struct SceneCollisions<'w, 'r> {
    pub world: &'w World,
    pub binding: &'w BlockCollisionRegistry<'r>,
    /// The entity colliding, for powder snow; None: no fall, no boots.
    pub subject: Option<PowderSnowSubject<'w>>,
    /// The colliding entity's collision exclusions (a mod portal's boxes;
    /// `collision_exclusions::NONE` until a mod sets them): block shapes
    /// lose their parts inside them on every resolve/no-collision query.
    pub exclusions: &'w CollisionExclusions,
}
/// Already selected entity boxes alongside the resident block collision world.
pub struct EntityCollisions<'a, W> {
    pub blocks: W,
    pub entities: &'a [Aabb],
    /// The world border and the moving entity's x and z
    /// (`CollisionGetter.borderCollision`); None: the blocks' answer.
    pub border: Option<(&'a BorderGeometry, [f64; 2])>,
    /// The moving entity's collision exclusions, as on `SceneCollisions`.
    pub exclusions: &'a CollisionExclusions,
}
impl<W: BlockCollisionWorld> BlockCollisionWorld for EntityCollisions<'_, W> {
    type Error = W::Error;
    type Chunk = W::Chunk;
    fn collision_chunk(
        &mut self,
        p: ChunkPos,
    ) -> std::result::Result<Option<Self::Chunk>, Self::Error> {
        self.blocks.collision_chunk(p)
    }
    fn collision_block(
        &mut self,
        chunk: Self::Chunk,
        p: BlockPos,
    ) -> std::result::Result<CollisionBlock, Self::Error> {
        self.blocks.collision_block(chunk, p)
    }
    fn is_suffocating(
        &mut self,
        chunk: Self::Chunk,
        block: CollisionBlock,
        p: BlockPos,
    ) -> std::result::Result<bool, Self::Error> {
        self.blocks.is_suffocating(chunk, block, p)
    }
    fn may_reach_out(
        &mut self,
        chunk: Self::Chunk,
        section_y: i32,
    ) -> std::result::Result<bool, Self::Error> {
        self.blocks.may_reach_out(chunk, section_y)
    }
    fn section_is_empty(
        &mut self,
        chunk: Self::Chunk,
        section_y: i32,
    ) -> std::result::Result<bool, Self::Error> {
        self.blocks.section_is_empty(chunk, section_y)
    }
    fn missing_chunks_stay_missing(&self) -> bool {
        self.blocks.missing_chunks_stay_missing()
    }
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        p: BlockPos,
        context: &CollisionContext<'_>,
    ) -> std::result::Result<VoxelShape, Self::Error> {
        self.blocks.context_shape(block, p, context)
    }
}
impl<W: EntityMovementWorld<Error = io::Error>> EntityMovementWorld for EntityCollisions<'_, W> {
    type Error = io::Error;
    fn entity_collisions(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> io::Result<Vec<VoxelShape>> {
        let mut shapes = self.blocks.entity_collisions(entity, bounds)?;
        // The boxes are already selected (source, spectators and the
        // canCollideWith policy applied upstream); horizon-world's
        // EntityGetter.getEntityCollisions copy re-applies its query
        // geometry: tiny-box early-out, 1e-7 inflated intersection, order.
        shapes.extend(
            preselected_entity_collision_shapes(self.entities, bounds)
                .map_err(io::Error::other)?,
        );
        Ok(shapes)
    }
    /// `WorldBorder.isInsideCloseToBorder`: an entity inside the border and
    /// near it collides with its walls.
    fn movement_border(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> io::Result<Option<VoxelShape>> {
        let Some((border, [x, z])) = self.border else {
            return self.blocks.movement_border(entity, bounds);
        };
        if !border.is_inside_close_to_border(x, z, bounds) {
            return Ok(None);
        }
        border.collision_shape().map(Some).map_err(io::Error::other)
    }
}
impl<'a, W> EntityCollisions<'a, W>
where
    W: BlockCollisionWorld<Error = io::Error> + EntityMovementWorld<Error = io::Error>,
{
    /// `EntityCollisions` for a body the world border also stops: the border
    /// and the body's own x and z (`WorldBorder.isInsideCloseToBorder`).
    pub fn with_border(blocks: W, border: &'a BorderGeometry, at: [f64; 2]) -> Self {
        Self {
            blocks,
            entities: &[],
            border: Some((border, at)),
            exclusions: &collision_exclusions::NONE,
        }
    }
    /// Resolve movement with the entity's captured collision context. Most
    /// callers only need the position context; entities such as falling blocks
    /// also affect contextual block shapes (for example powder snow).
    pub fn resolve(
        &mut self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
    ) -> Result<Vec3> {
        let context = CollisionContext::position(bounds.min_position().y);
        self.resolve_with_context(bounds, movement, max_step, on_ground, context)
    }
    pub fn resolve_with_context(
        &mut self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        context: CollisionContext<'_>,
    ) -> Result<Vec3> {
        let exclusions = self.exclusions;
        Ok(collision_exclusions::resolve_world_movement(
            self,
            exclusions,
            MovementRequest {
                entity: context.entity().unwrap_or(EntityIdentity(0)),
                context,
                bounds,
                movement,
                max_step,
                on_ground,
                candidate_budget: 1_000_000,
            },
        )?)
    }
}
impl<'w> SceneCollisions<'w, '_> {
    pub fn resolve(
        &mut self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
    ) -> Result<Vec3> {
        self.resolve_with_context(bounds, movement, max_step, on_ground, self.context(bounds))
    }
    pub fn resolve_with_context(
        &mut self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        context: CollisionContext<'_>,
    ) -> Result<Vec3> {
        let exclusions = self.exclusions;
        Ok(collision_exclusions::resolve_world_movement(
            self,
            exclusions,
            MovementRequest {
                entity: context.entity().unwrap_or(EntityIdentity(0)),
                context,
                bounds,
                movement,
                max_step,
                on_ground,
                candidate_budget: 1_000_000,
            },
        )?)
    }
    /// `SceneCollisions::resolve` that also stops at the entity boxes and,
    /// with a border, at the world border's walls.
    /// `WorldBorder.getCollisionShape` for any entity inside and close to it.
    pub fn resolve_in_border(
        self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        border: Option<(&BorderGeometry, [f64; 2])>,
    ) -> Result<Vec3> {
        self.resolve_in_border_with(bounds, movement, max_step, on_ground, border, &[])
    }
    /// [`Self::resolve_in_border`], also stopped by `entities`: the boxes
    /// `EntityGetter.getEntityCollisions` gave the moving entity.
    pub fn resolve_in_border_with(
        self,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        border: Option<(&BorderGeometry, [f64; 2])>,
        entities: &[Aabb],
    ) -> Result<Vec3> {
        let context = self.context(bounds);
        let exclusions = self.exclusions;
        EntityCollisions {
            blocks: self,
            entities,
            border,
            exclusions,
        }
        .resolve_with_context(bounds, movement, max_step, on_ground, context)
    }
    fn context(&self, bounds: Aabb) -> CollisionContext<'w> {
        Self::subject_context(self.subject, bounds.min_position().y)
    }
    /// The context a move with `subject` at feet height `y` collides in: a position context
    /// without a subject, otherwise the subject's entity context.
    pub fn subject_context(subject: Option<PowderSnowSubject<'w>>, y: f64) -> CollisionContext<'w> {
        let Some(subject) = subject else {
            return CollisionContext::position(y);
        };
        CollisionContext::for_entity(
            CollisionEntity {
                identity: EntityIdentity(0),
                kind: if subject.position_class {
                    horizon_world::collision_context::EntityContextKind::None
                } else {
                    horizon_world::collision_context::EntityContextKind::Living
                },
                y,
                descending: false,
                // A position-class subject (an armor stand) is not living:
                // `for_entity` falls back to "a hand was captured" for kind
                // `None`, so passing a hand (even EMPTY) would make it
                // collide as a living entity. Its held item is unreadable
                // anyway (`is_holding_item` is player-only).
                main_hand: if subject.position_class {
                    None
                } else {
                    subject.main_hand
                },
            },
            false,
        )
    }
    pub fn unobstructed(&mut self, bounds: Aabb) -> Result<bool> {
        let exclusions = self.exclusions;
        Ok(collision_exclusions::no_world_collision(
            self,
            exclusions,
            CollisionCheckRequest {
                entity: EntityIdentity(0),
                context: CollisionContext::position(bounds.min_position().y),
                bounds,
                candidate_budget: 1_000_000,
            },
        )?)
    }
}
impl SceneCollisions<'_, '_> {
    /// `ServerPlayerGameMode.isInRangeOfGround` through the entity's
    /// collision exclusions: ground a portal box cuts away holds nobody up.
    pub fn in_range_of_ground(&mut self, bounds: Aabb) -> bool {
        let exclusions = self.exclusions;
        collision_exclusions::in_range_of_ground(self, exclusions, bounds)
    }
}
/// `noCollision(null, box)`: block collisions under the empty collision
/// context, as entity-less queries such as spawn checks use.
pub fn no_collision_empty<W, E>(world: &mut W, bounds: Aabb) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    no_collision_in(world, bounds, false)
}
/// `noCollision(null, box, true)`: the same with liquids colliding as
/// blocks (`CollisionContext.emptyWithFluidCollisions`).
pub fn no_collision_or_liquid<W, E>(world: &mut W, bounds: Aabb) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    no_collision_in(world, bounds, true)
}
/// `CollisionGetter.noCollision(entity, bounds)`: retain the real entity snapshot.
pub fn no_collision_with_context<W, E>(
    world: &mut W,
    bounds: Aabb,
    context: CollisionContext<'_>,
) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    no_world_collision(
        world,
        CollisionCheckRequest {
            entity: context.entity().unwrap_or(EntityIdentity(0)),
            context,
            bounds,
            candidate_budget: 1_000_000,
        },
    )
    .unwrap_or(false)
}
fn no_collision_in<W, E>(world: &mut W, bounds: Aabb, fluids: bool) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    no_world_collision(
        world,
        CollisionCheckRequest {
            entity: EntityIdentity(0),
            context: CollisionContext::empty(fluids),
            bounds,
            candidate_budget: 1_000_000,
        },
    )
    .unwrap_or(false)
}
/// A resident cell's state for the collision scan. The sparse chunk
/// stores an absent cell as state 0, but the world's air id need not
/// be 0: an empty cell must read as that air (as `World::block`
/// answers), not as whatever block state 0 happens to be -- otherwise
/// empty space collides as a solid block whenever air is non-zero.
fn resident_block_state(
    air: BlockStateId,
    chunk: &crate::chunk::Chunk,
    p: BlockPos,
) -> BlockStateId {
    let state = chunk.block(p.x, p.y, p.z);
    if state.0 == 0 { air } else { state }
}
/// The resident chunk provider behind horizon-world's registry binding:
/// chunk lookup and state reads only; the binding itself (collision block
/// metadata, contextual shapes, suffocation answer, missing-chunk
/// stability) is owned by `RegistryCollisionWorld::bedrock`.
impl<'w> CollisionChunks for SceneCollisions<'w, '_> {
    /// The resident column, looked up once per chunk the scan enters.
    type Chunk = &'w crate::chunk::Chunk;
    type ChunkWorld = Self;
    fn collision_chunk(&mut self, p: ChunkPos) -> io::Result<Option<Self::Chunk>> {
        Ok(self.world.chunks.get(&(p.x, p.z)).map(|chunk| &**chunk))
    }
    fn block_state(&mut self, chunk: Self::Chunk, p: BlockPos) -> io::Result<BlockStateId> {
        Ok(resident_block_state(self.world.air, chunk, p))
    }
    fn chunk_world(&mut self, _: Self::Chunk) -> &mut Self {
        self
    }
}
fn registry_error(error: CollisionQueryError<io::Error>) -> io::Error {
    match error {
        CollisionQueryError::Data(error) | CollisionQueryError::Context(error) => error,
        CollisionQueryError::Dynamic(error) => io::Error::other(error.to_string()),
        CollisionQueryError::Unsupported(state) => {
            io::Error::other(format!("unsupported block collision state {}", state.0))
        }
    }
}
impl<'w> BlockCollisionWorld for SceneCollisions<'w, '_> {
    type Error = io::Error;
    type Chunk = &'w crate::chunk::Chunk;
    fn collision_chunk(&mut self, p: ChunkPos) -> io::Result<Option<Self::Chunk>> {
        let binding = self.binding;
        RegistryCollisionWorld::bedrock(binding, self)
            .collision_chunk(p)
            .map_err(registry_error)
    }
    fn collision_block(&mut self, chunk: Self::Chunk, p: BlockPos) -> io::Result<CollisionBlock> {
        let binding = self.binding;
        RegistryCollisionWorld::bedrock(binding, self)
            .collision_block(chunk, p)
            .map_err(registry_error)
    }
    fn missing_chunks_stay_missing(&self) -> bool {
        true
    }
    fn is_suffocating(
        &mut self,
        chunk: Self::Chunk,
        block: CollisionBlock,
        p: BlockPos,
    ) -> io::Result<bool> {
        let binding = self.binding;
        RegistryCollisionWorld::bedrock(binding, self)
            .is_suffocating(chunk, block, p)
            .map_err(registry_error)
    }
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        p: BlockPos,
        context: &CollisionContext<'_>,
    ) -> io::Result<VoxelShape> {
        let binding = self.binding;
        RegistryCollisionWorld::bedrock(binding, self)
            .context_shape(block, p, context)
            .map_err(registry_error)
    }
}
impl EntityMovementWorld for SceneCollisions<'_, '_> {
    type Error = io::Error;
    fn entity_collisions(&mut self, _: EntityIdentity, _: Aabb) -> io::Result<Vec<VoxelShape>> {
        Ok(Vec::new())
    }
    fn movement_border(&mut self, _: EntityIdentity, _: Aabb) -> io::Result<Option<VoxelShape>> {
        Ok(None)
    }
}
impl DynamicSupportWorld for SceneCollisions<'_, '_> {
    type Error = io::Error;
    /// No shulker block-entity data in the shim world: None, as upstream
    /// answers when no such box is present.
    fn shulker_is_closed(&mut self, _: [i32; 3]) -> io::Result<Option<bool>> {
        Ok(None)
    }
    /// No moving-piston block-entity data in the shim world.
    fn moving_piston_shape(&mut self, _: [i32; 3]) -> io::Result<Option<VoxelShape>> {
        Ok(None)
    }
}
impl PistonCollisionWorld for SceneCollisions<'_, '_> {
    type Error = io::Error;
    /// `BlockState.getCollisionShape(level, pos)` of the moved state.
    fn collision_shape(&mut self, state: BlockStateId, p: [i32; 3]) -> io::Result<VoxelShape> {
        let binding = self.binding;
        binding
            .collision_shape(self, state, p)
            .map_err(io::Error::other)
    }
}
impl DynamicCollisionWorld for SceneCollisions<'_, '_> {
    fn shulker_collision_state(
        &mut self,
        _: [i32; 3],
    ) -> io::Result<Option<ShulkerCollisionState>> {
        Ok(None)
    }
}
impl LiquidCollisionWorld for SceneCollisions<'_, '_> {
    type Error = io::Error;
    /// Only striders stand on fluids.
    fn entity_liquid_shape(&mut self, _: EntityIdentity) -> io::Result<VoxelShape> {
        Ok(if self.subject.is_some_and(|s| s.lava_walker) {
            strider_liquid_shape()
        } else {
            VoxelShape::empty()
        })
    }
    fn fluid(&mut self, p: BlockPos) -> io::Result<FluidState> {
        FluidState::from_block(
            self.binding
                .registry()
                .state(self.world.block(p.x, p.y, p.z))
                .ok_or_else(|| io::Error::other("scene fluid state outside registry"))?,
        )
    }
    /// `Strider.canStandOnFluid`: lava.
    fn entity_can_stand(&mut self, _: EntityIdentity, fluid: FluidState) -> io::Result<bool> {
        Ok(self.subject.is_some_and(|s| s.lava_walker)
            && matches!(fluid.kind(), FluidKind::Lava | FluidKind::FlowingLava))
    }
}
impl PowderSnowWorld for SceneCollisions<'_, '_> {
    type Error = io::Error;
    fn powder_snow_entity(&mut self, _: EntityIdentity) -> io::Result<PowderSnowEntity> {
        let subject = self.subject.unwrap_or_default();
        Ok(PowderSnowEntity {
            fall_distance: subject.fall_distance,
            falling_block: subject.falling_block,
        })
    }
    fn powder_snow_walkable_tag(&mut self, _: EntityIdentity) -> io::Result<bool> {
        Ok(self.subject.is_some_and(|s| s.walkable_type))
    }
    fn feet_are_leather_boots(&mut self, _: EntityIdentity) -> io::Result<bool> {
        Ok(self.subject.is_some_and(|s| s.leather_boots))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_world::collision_context::EntityContextKind;

    #[test]
    fn position_class_subject_does_not_collide_as_living() {
        // An armor stand: position class, even with a captured hand, must
        // not become a living entity in its collision context.
        let subject = PowderSnowSubject {
            main_hand: Some(CollisionItem::EMPTY),
            position_class: true,
            ..Default::default()
        };
        let context = SceneCollisions::subject_context(Some(subject), 64.0);
        assert_eq!(context.entity_kind(), EntityContextKind::None);
        assert_eq!(context.living_entity(), None);
        // An ordinary subject stays living, hand captured or not.
        let living = SceneCollisions::subject_context(
            Some(PowderSnowSubject::default()),
            64.0,
        );
        assert_eq!(living.entity_kind(), EntityContextKind::Living);
        assert_eq!(living.living_entity(), Some(EntityIdentity(0)));
    }

    #[test]
    fn resident_empty_cell_reads_as_non_zero_air() {
        // Air need not be state 0 in the registry. With air = 5 the
        // collision scan's resident read must answer 5 for an absent
        // cell -- previously it answered the sparse chunk's raw 0,
        // some other (solid) block, so empty space collided.
        let air = BlockStateId(5);
        let mut chunk = crate::chunk::Chunk::empty(0, 0);
        let p = BlockPos::new(1, 64, 2);
        assert_eq!(resident_block_state(air, &chunk, p), air);
        // A stored non-air state passes through untouched, and
        // clearing it back to absent reads as air again.
        chunk.set(1, 64, 2, 7);
        assert_eq!(resident_block_state(air, &chunk, p), BlockStateId(7));
        chunk.set(1, 64, 2, 0);
        assert_eq!(resident_block_state(air, &chunk, p), air);
        // A world whose air really is 0 is unchanged.
        assert_eq!(
            resident_block_state(BlockStateId(0), &chunk, p),
            BlockStateId(0)
        );
        // World coordinates in a negative chunk mask to the same cell.
        let mut chunk = crate::chunk::Chunk::empty(-1, -1);
        let p = BlockPos::new(-15, 64, -14);
        assert_eq!(resident_block_state(air, &chunk, p), air);
        chunk.set(-15, 64, -14, 7);
        assert_eq!(resident_block_state(air, &chunk, p), BlockStateId(7));
    }

    #[test]
    fn strider_liquid_shape_stays_a_half_block_column() {
        // The cached shape must keep answering the exact column on every
        // call: full width, lower half only (`Block.column(16, 0, 8)`).
        for _ in 0..2 {
            let shape = strider_liquid_shape();
            let boxes = shape.boxes();
            assert_eq!(boxes.len(), 1);
            let min = boxes[0].min_position();
            let max = boxes[0].max_position();
            assert_eq!((min.x, min.y, min.z), (0.0, 0.0, 0.0));
            assert_eq!((max.x, max.y, max.z), (1.0, 0.5, 1.0));
        }
    }
}
