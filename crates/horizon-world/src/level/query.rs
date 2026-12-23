//! Block-state queries shared by the ported behaviour (`BlockStateBase`
//! accessors and `Block` static helpers).
//!
//! Copied from Horizon, then harmonized to Bedrock at the level boundary:
//! the internal registry is Java-shaped, so Bedrock names/states
//! (`moving_block`, typed properties) are translated by the bridge before
//! a state reaches these queries, and the dynamic-shape answers below read
//! the live block entities (shulker lid, moving piston) the Bedrock level
//! actually holds instead of assuming none exist.
use super::{
    Behaviours, LevelAccess, Signals, Sim,
    classes::{Class, Interface},
    data::{BlockSet, state_flags},
    states::{BlockId, PropKey},
    update::{above, below, rel},
};
use crate::block_support::SupportType;
use crate::{fluid::FluidKind, registry::BlockStateId};
use horizon_core::{
    geometry::{Direction, VoxelShape},
    position::BlockPos,
};

pub(crate) const fn clockwise(direction: Direction) -> Direction {
    match direction {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        Direction::West => Direction::North,
        other => other,
    }
}
pub(crate) const fn counter_clockwise(direction: Direction) -> Direction {
    match direction {
        Direction::North => Direction::West,
        Direction::West => Direction::South,
        Direction::South => Direction::East,
        Direction::East => Direction::North,
        other => other,
    }
}
pub(crate) const fn is_horizontal(direction: Direction) -> bool {
    !matches!(direction, Direction::Up | Direction::Down)
}
pub(crate) fn axis_of(direction: Direction) -> horizon_core::geometry::Axis {
    use horizon_core::geometry::Axis;
    match direction {
        Direction::West | Direction::East => Axis::X,
        Direction::Up | Direction::Down => Axis::Y,
        Direction::North | Direction::South => Axis::Z,
    }
}
/// `Direction.from2DDataValue` (S, W, N, E): vanilla indexes by
/// `Mth.abs(value % 4)`, not a positive modulo, so -1 is west and -3 east.
pub(crate) fn from_2d(value: i32) -> Direction {
    [
        Direction::South,
        Direction::West,
        Direction::North,
        Direction::East,
    ][(value % 4).unsigned_abs() as usize]
}
pub(crate) fn data_2d(direction: Direction) -> i32 {
    match direction {
        Direction::South => 0,
        Direction::West => 1,
        Direction::North => 2,
        Direction::East => 3,
        _ => -1,
    }
}

impl Behaviours {
    pub(crate) fn in_set(&self, state: BlockStateId, set: &BlockSet) -> bool {
        set.contains(self.table.block(state))
    }
    /// `BlockState.is(TagKey)` against the open world's block tags: the tags its data packs
    /// merged over vanilla's once a world installed them (`set_live_features`), else vanilla's.
    pub(crate) fn in_world_tag(&self, state: BlockStateId, tag: &str) -> bool {
        match self.live_features() {
            Some(features) => features.block_tag_contains(tag, self.table.name(state)),
            None => self.tag(tag).is_some_and(|set| self.in_set(state, set)),
        }
    }
    pub(crate) fn is_block(&self, state: BlockStateId, block: BlockId) -> bool {
        self.table.is(state, block)
    }
    pub(crate) fn instance_of(&self, state: BlockStateId, class: Class) -> bool {
        self.data(state).is(class)
    }
    pub(crate) fn implements(&self, state: BlockStateId, interface: Interface) -> bool {
        self.data(state).implements(interface)
    }
    pub(crate) fn fluid_in(&self, kind: FluidKind, mask: u8) -> bool {
        mask & kind.mask() != 0
    }
    pub(crate) fn is_water_fluid(&self, kind: FluidKind) -> bool {
        self.fluid_in(kind, self.fluid_tags.water)
    }
    pub(crate) fn is_lava_fluid(&self, kind: FluidKind) -> bool {
        self.fluid_in(kind, self.fluid_tags.lava)
    }
    pub(crate) fn liquid(&self, state: BlockStateId) -> bool {
        self.has_flag(state, state_flags::LIQUID)
    }
    pub(crate) fn solid_render(&self, state: BlockStateId) -> bool {
        self.has_flag(state, state_flags::SOLID_RENDER)
    }
    pub(crate) fn full_collision(&self, state: BlockStateId) -> bool {
        self.has_flag(state, state_flags::FULL_COLLISION)
    }
    /// `Block.isFaceFull(state.getCollisionShape(level, pos), direction)`.
    pub(crate) fn collision_face_full(&self, state: BlockStateId, direction: Direction) -> bool {
        self.shape_info(state).full_faces & (1 << direction as u8) != 0
    }
    /// `MultifaceBlock.canAttachTo(level, direction, neighbourPos, neighbourState)`.
    pub(crate) fn multiface_can_attach(
        &self,
        neighbour: BlockStateId,
        direction: Direction,
    ) -> bool {
        let face = direction.opposite();
        self.is_face_sturdy(neighbour, face) || self.collision_face_full(neighbour, face)
    }
    /// `Block.isExceptionForConnection`.
    pub(crate) fn is_exception_for_connection(&self, state: BlockStateId) -> bool {
        let n = &self.named;
        let block = self.table.block(state);
        self.instance_of(state, Class::Leaves)
            || block == n.barrier
            || block == n.carved_pumpkin
            || block == n.jack_o_lantern
            || block == n.melon
            || block == n.pumpkin
            || self.tags.shulker_boxes.contains(block)
    }
    pub(crate) fn is_waterlogged(&self, state: BlockStateId) -> bool {
        self.table.bool(state, self.props.waterlogged)
    }
    pub(crate) fn facing(&self, state: BlockStateId) -> Direction {
        self.table
            .dir(state, self.props.facing)
            .unwrap_or(Direction::North)
    }
    /// The boolean/enum property named after `direction` (`north`, `up`, ...).
    pub(crate) fn dir_prop(&self, direction: Direction) -> PropKey {
        let p = &self.props;
        match direction {
            Direction::Down => p.down,
            Direction::Up => p.up,
            Direction::North => p.north,
            Direction::South => p.south,
            Direction::West => p.west,
            Direction::East => p.east,
        }
    }
    pub(crate) fn default_of(&self, block: BlockId) -> BlockStateId {
        self.table.default_state(block)
    }
    pub(crate) fn air(&self) -> BlockStateId {
        self.table.default_state(self.named.air)
    }
}

/// Block-entity lookups for dynamic shapes, read from the level itself: a
/// shulker box's lid state decides whether its support shape is the open plate
/// or the closed full cube (`ShulkerBoxBlock.getBlockSupportShape`).
struct LevelBlockEntities<'a, L: super::signal_access::SignalAccess + ?Sized> {
    level: &'a L,
    /// `PistonMovingBlockEntity.getCollisionShape` at the queried cell,
    /// computed by [`Signals::moving_block_shape`] (the one owner of that
    /// selection); `None` where no moving piston lives.
    moving: Option<VoxelShape>,
}
impl<L: super::signal_access::SignalAccess + ?Sized> crate::dynamic_support::DynamicSupportWorld
    for LevelBlockEntities<'_, L>
{
    type Error = std::convert::Infallible;
    fn shulker_is_closed(&mut self, position: [i32; 3]) -> Result<Option<bool>, Self::Error> {
        Ok(self
            .level
            .shulker_is_closed(BlockPos::new(position[0], position[1], position[2])))
    }
    fn moving_piston_shape(
        &mut self,
        _position: [i32; 3],
    ) -> Result<Option<VoxelShape>, Self::Error> {
        Ok(self.moving.clone())
    }
}
impl<L: super::signal_access::SignalAccess + ?Sized> crate::block_collision::DynamicCollisionWorld
    for LevelBlockEntities<'_, L>
{
    fn shulker_collision_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<crate::block_collision::ShulkerCollisionState>, Self::Error> {
        // The level exposes the lid's current progress only, so previous and
        // current agree and the interpolation in `bounding_box` is identity.
        Ok(self
            .level
            .shulker_lid_progress(BlockPos::new(position[0], position[1], position[2]))
            .map(|progress| crate::block_collision::ShulkerCollisionState {
                previous_progress: progress,
                progress,
            }))
    }
}

/// `isFaceSturdy(level, pos, direction, support)` for a state whose support
/// shape is dynamic: `None` when the state has no dynamic entry, so the
/// caller falls back to the cached per-state bits.
fn dynamic_face_sturdy<L: super::signal_access::SignalAccess + ?Sized>(
    dynamic: Option<&crate::dynamic_support::DynamicSupport>,
    level: &L,
    pos: BlockPos,
    direction: Direction,
    support: SupportType,
) -> Option<bool> {
    let mut world = LevelBlockEntities {
        level,
        moving: None,
    };
    dynamic?
        .is_face_sturdy(&mut world, [pos.x, pos.y, pos.z], direction, support)
        .ok()
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// Shape queries over `getCollisionShape(level, pos)`, including the
    /// position-dependent shapes (bamboo, speleothems, shulker boxes).
    pub(crate) fn shape_info_at(
        &self,
        state: BlockStateId,
        pos: BlockPos,
    ) -> super::data::ShapeInfo {
        if self.b.facts(state).shape >= 0 {
            return self.b.shape_info(state);
        }
        self.signals()
            .collision_shape_at(state, pos)
            .and_then(|shape| super::data::analyse_shape(&shape).ok())
            .unwrap_or_default()
    }
    /// `Block.canSupportRigidBlock(level, below)`.
    pub fn can_support_rigid_block(&self, pos: BlockPos) -> bool {
        self.signals().can_support_rigid_block(pos)
    }
    /// Rigid support from the neighbour state supplied by a shape update,
    /// using the live block entity at `pos` through the shared signal queries.
    pub(super) fn can_support_rigid_block_on(&self, pos: BlockPos, state: BlockStateId) -> bool {
        self.signals().can_support_rigid_block_on(pos, state)
    }
    /// `Block.canSupportCenter(level, pos, direction)`.
    pub fn can_support_center(&self, pos: BlockPos, direction: Direction) -> bool {
        self.signals().can_support_center(pos, direction)
    }
    pub fn is_empty_block(&self, pos: BlockPos) -> bool {
        self.signals().is_empty_block(pos)
    }
    /// `LevelReader.isWaterAt`: the fluid at `pos` is in the water tag.
    pub fn is_water_at(&self, pos: BlockPos) -> bool {
        self.signals().is_water_at(pos)
    }
}

/// `Sim` reads these through its [`Signals`], so there is one implementation of each.
impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    pub fn sturdy(&self, pos: BlockPos, direction: Direction) -> bool {
        self.signals().sturdy(pos, direction)
    }
    pub fn is_redstone_conductor(&self, state: BlockStateId, _pos: BlockPos) -> bool {
        self.signals().is_redstone_conductor(state, _pos)
    }
    pub(crate) fn above_state(&self, pos: BlockPos) -> BlockStateId {
        self.signals().above_state(pos)
    }
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// `Level.getRawBrightness(pos, darken)`.
    pub fn raw_brightness(&self, pos: BlockPos, darken: i32) -> i32 {
        self.signals().raw_brightness(pos, darken)
    }
    /// `LevelReader.getMaxLocalRawBrightness(pos)`.
    pub fn max_local_raw_brightness(&self, pos: BlockPos) -> i32 {
        self.signals().max_local_raw_brightness(pos)
    }
    pub(crate) fn below_state(&self, pos: BlockPos) -> BlockStateId {
        self.state(below(pos))
    }
    pub(crate) fn rel_state(&self, pos: BlockPos, direction: Direction) -> BlockStateId {
        self.state(rel(pos, direction))
    }
    pub(crate) fn is_inside_build_height(&self, y: i32) -> bool {
        y >= self.level.min_y() && y < self.level.max_y()
    }
}

impl<L: super::signal_access::SignalAccess + ?Sized> Signals<'_, L> {
    /// The state whose cached support facts stand in for the block at `pos`.
    /// Vanilla reads a retracting piston's `moving_piston` block through its
    /// block entity, whose collision shape contains the extended base; the
    /// exported facts see no block entity and call every face unsupported,
    /// which made a lever on the piston's back pop off when it retracted.
    pub(super) fn support_state(&self, pos: BlockPos) -> BlockStateId {
        self.support_state_for(pos, self.state(pos))
    }
    /// [`Self::support_state`] for `state`, which a shape update hands over as
    /// the neighbour's state, read with the block entity at `pos`.
    fn support_state_for(&self, pos: BlockPos, state: BlockStateId) -> BlockStateId {
        if self.b.is_block(state, self.b.named.moving_piston)
            && let Some(piston) = self.moving_piston(pos)
        {
            // A finished source supports like the block it is about to place,
            // as the non-source case below: at progress 1.0 the extended
            // progress is 0, so an extending head sits in its cell (its front
            // plate face is full) and a retracting base is home as its
            // retracted full cube.
            if piston.source
                && piston.progress >= 1.0
                && ((!piston.extending
                    && (self.b.is_block(piston.moved_state, self.b.named.piston)
                        || self
                            .b
                            .is_block(piston.moved_state, self.b.named.sticky_piston)))
                    || (piston.extending
                        && self
                            .b
                            .is_block(piston.moved_state, self.b.named.piston_head)))
            {
                return piston.moved_state;
            }
            // `PistonMovingBlockEntity.getCollisionShape`: only a piston base.
            if piston.source
                && !piston.extending
                && (self.b.is_block(piston.moved_state, self.b.named.piston)
                    || self
                        .b
                        .is_block(piston.moved_state, self.b.named.sticky_piston))
            {
                return self
                    .b
                    .table
                    .set_bool(piston.moved_state, self.b.props.extended, true);
            }
            // The same method for any other moving block: its collision shape
            // is `movedState.getCollisionShape(..).move(dir * extendedProgress)`,
            // and `getExtendedProgress` is 0 once progress reaches 1.0, so a
            // finished-but-not-yet-placed block supports like itself (a wall
            // coral fan keeps its slime block while the column lands). At 0 or
            // 0.5 progress the shape is shifted off the cell, a face never full.
            if !piston.source && piston.progress >= 1.0 {
                return piston.moved_state;
            }
        }
        state
    }
    /// `state.getCollisionShape(level, pos)` with no entity context: the
    /// cached shape where one exists, else the dynamic shape read from the
    /// live block entity at `pos` (shulker lid, moving piston). This is the
    /// one resolution path; a dynamic moved block (shulker box, bamboo,
    /// scaffolding, dripstone, powder snow) has no cached shape, so asking
    /// only the cache read it as no shape at all and every support/shape
    /// query over its cell answered empty.
    fn collision_shape_at(&self, state: BlockStateId, pos: BlockPos) -> Option<VoxelShape> {
        if let Some(shape) = self.b.collision_shape(state) {
            return Some(shape.clone());
        }
        self.b
            .dynamic
            .get(&state)?
            .collision_shape(
                &mut LevelBlockEntities {
                    level: self.level,
                    moving: self.moving_block_shape(pos, state),
                },
                [pos.x, pos.y, pos.z],
            )
            .ok()
    }
    /// `PistonMovingBlockEntity.getCollisionShape` for a block a piston moves (not the
    /// piston's own base or head): the moved block's collision shape, offset by
    /// `getExtendedProgress(progress)` along the movement (`progress - 1` while
    /// extending, `1 - progress` while retracting). `MOVING_PISTON` has a dynamic shape,
    /// so `isFaceSturdy` asks this shape every time. When `PistonBaseBlock.moveBlocks`
    /// updates the neighbours, progress is 0 and the shape sits a whole block back,
    /// outside the cell: a rail on a pushed block loses its support and pops. At
    /// progress 1, before the block entity finishes, it sits in the cell: a rail
    /// carried by slime finishes on top of a slime block still moving below it
    /// (#8111). None for other cells. The moved block's own shape resolves
    /// through [`Self::collision_shape_at`], so a dynamic moved block keeps
    /// its live shape instead of reading as shapeless.
    fn moving_block_shape(&self, pos: BlockPos, state: BlockStateId) -> Option<VoxelShape> {
        if !self.b.is_block(state, self.b.named.moving_piston) {
            return None;
        }
        let piston = self.moving_piston(pos)?;
        // `piston_shape` owns the selection: a source reads its head state
        // (normal type, short by progress) and, while retracting, the
        // stationary extended base; any other moved block reads itself.
        let (base, moving) = if piston.source {
            let head = self
                .b
                .table
                .set_bool(
                    self.b.table.set_text(
                        self.b.table.set_dir(
                            self.b.default_of(self.b.named.piston_head),
                            self.b.props.facing,
                            piston.direction,
                        ),
                        self.b.props.kind,
                        "normal",
                    ),
                    self.b.props.short,
                    crate::piston_shape::source_head_short(piston.extending, piston.progress),
                );
            let base = if !piston.extending
                && (self.b.is_block(piston.moved_state, self.b.named.piston)
                    || self.b.is_block(piston.moved_state, self.b.named.sticky_piston))
            {
                Some(self.collision_shape_at(
                    self.b
                        .table
                        .set_bool(piston.moved_state, self.b.props.extended, true),
                    pos,
                )?)
            } else {
                None
            };
            (base, self.collision_shape_at(head, pos)?)
        } else {
            (None, self.collision_shape_at(piston.moved_state, pos)?)
        };
        crate::piston_shape::plain_collision_shape(base, moving, piston.shape_state(), None).ok()
    }
    /// `isFaceSturdy(level, pos, direction, support)` of a moved block's cell, from its
    /// shape ([`Self::moving_block_shape`]); None for every other cell.
    fn moving_block_supports(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        direction: Direction,
        support: SupportType,
    ) -> Option<bool> {
        let shape = self.moving_block_shape(pos, state)?;
        Some(support.is_supporting(&shape, direction).unwrap_or(false))
    }
    /// `getBlockSupportShape(level, pos)` for every dynamic shape at `pos`,
    /// not only shulker boxes: vanilla's `isFaceSturdy` reads that shape, so
    /// an open shulker box supports only through its one-pixel plate opposite
    /// `facing`, bamboo and pointed dripstone are offset by the position
    /// seed (their centre support cannot be a per-state cached bit), powder
    /// snow supports as a full cube while colliding empty, and unstable
    /// scaffolding supports through its bottom plate. Routing only shulker
    /// boxes here left the rest answering from the exported per-state bits.
    /// None for states with no dynamic entry, and for `moving_piston`, whose
    /// shape [`Self::moving_block_supports`] already owns (its fallback is
    /// [`Self::support_state_for`], not the empty no-entity shape).
    fn dynamic_support(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        direction: Direction,
        support: SupportType,
    ) -> Option<bool> {
        if self.b.is_block(state, self.b.named.moving_piston) {
            return None;
        }
        dynamic_face_sturdy(
            self.b.dynamic.get(&state),
            self.level,
            pos,
            direction,
            support,
        )
    }
    pub fn sturdy(&self, pos: BlockPos, direction: Direction) -> bool {
        let state = self.state(pos);
        if let Some(sturdy) = self.moving_block_supports(pos, state, direction, SupportType::Full) {
            return sturdy;
        }
        if let Some(sturdy) = self.dynamic_support(pos, state, direction, SupportType::Full) {
            return sturdy;
        }
        self.b.is_face_sturdy(self.support_state(pos), direction)
    }
    /// `Block.canSupportRigidBlock(level, below)`.
    pub fn can_support_rigid_block(&self, pos: BlockPos) -> bool {
        self.can_support_rigid_block_on(pos, self.state(pos))
    }
    /// `state.isFaceSturdy(level, pos, UP, RIGID)`: `state` with the live block
    /// entity at `pos`, as `DiodeBlock.canSurviveOn` asks of a shape update's
    /// neighbour. A retracting piston's base is a `moving_piston` here.
    pub(super) fn can_support_rigid_block_on(&self, pos: BlockPos, state: BlockStateId) -> bool {
        if let Some(rigid) =
            self.moving_block_supports(pos, state, Direction::Up, SupportType::Rigid)
        {
            return rigid;
        }
        if let Some(rigid) = self.dynamic_support(pos, state, Direction::Up, SupportType::Rigid) {
            return rigid;
        }
        self.b
            .is_face_sturdy_rigid(self.support_state_for(pos, state), Direction::Up)
    }
    /// `Block.canSupportCenter(level, pos, direction)`.
    pub fn can_support_center(&self, pos: BlockPos, direction: Direction) -> bool {
        // Vanilla reads the tag off the state actually at `pos`, before the
        // face query: a finished moving block is still `moving_piston`
        // there, not the dripstone it is about to place.
        let raw = self.state(pos);
        if direction == Direction::Down && self.b.in_set(raw, &self.b.tags.unstable_bottom_center)
        {
            return false;
        }
        let state = self.support_state(pos);
        if let Some(center) = self.moving_block_supports(pos, raw, direction, SupportType::Center) {
            return center;
        }
        if let Some(center) = self.dynamic_support(pos, raw, direction, SupportType::Center) {
            return center;
        }
        self.b.is_face_sturdy_center(state, direction)
    }
    pub fn is_empty_block(&self, pos: BlockPos) -> bool {
        self.b.is_air(self.state(pos))
    }
    /// `LevelReader.isWaterAt`: the fluid at `pos` is in the water tag.
    pub fn is_water_at(&self, pos: BlockPos) -> bool {
        self.b.is_water_fluid(self.b.fluid(self.state(pos)).kind())
    }
    pub fn is_redstone_conductor(&self, state: BlockStateId, pos: BlockPos) -> bool {
        // The opening event changes the status before the collision shape grows.
        let block = self.b.block(state);
        if self.b.tags.shulker_boxes.contains(block)
            && self
                .level
                .shulker_lid_progress(pos)
                .is_some_and(|progress| progress > 0.0)
        {
            return false;
        }
        self.b.has_flag(state, state_flags::CONDUCTOR)
    }
    pub(crate) fn above_state(&self, pos: BlockPos) -> BlockStateId {
        self.state(above(pos))
    }
}

impl<L: LevelAccess + ?Sized> Signals<'_, L> {
    /// `Level.getRawBrightness(pos, darken)`.
    pub fn raw_brightness(&self, pos: BlockPos, darken: i32) -> i32 {
        super::raw_brightness(self.level, pos, darken)
    }
    /// `LevelReader.getMaxLocalRawBrightness(pos)`: full daylight outside the
    /// +-30,000,000 gate, where there is no chunk to ask.
    pub fn max_local_raw_brightness(&self, pos: BlockPos) -> i32 {
        if !(-30_000_000..30_000_000).contains(&pos.x)
            || !(-30_000_000..30_000_000).contains(&pos.z)
        {
            return 15;
        }
        self.raw_brightness(pos, self.level.sky_darken())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_collision::DynamicCollisionWorld;
    use crate::dynamic_support::DynamicSupportWorld;
    use super::super::signal_access::SignalAccess;

    struct FakeLevel;
    impl SignalAccess for FakeLevel {
        fn block_state(&self, _pos: BlockPos) -> BlockStateId {
            BlockStateId(0)
        }
        fn shulker_is_closed(&self, _pos: BlockPos) -> Option<bool> {
            Some(false)
        }
        fn shulker_lid_progress(&self, _pos: BlockPos) -> Option<f32> {
            Some(0.5)
        }
        fn adjust_signal_source(&self, _state: BlockStateId, vanilla: bool) -> bool {
            vanilla
        }
        fn has_weak_power_hook(&self) -> bool {
            false
        }
        fn adjust_should_check_weak_power(
            &self,
            _pos: BlockPos,
            _state: BlockStateId,
            _direction: Direction,
            vanilla: bool,
        ) -> bool {
            vanilla
        }
        fn has_redstone_wire_connection_hook(&self) -> bool {
            false
        }
        fn adjust_should_redstone_wire_connect_to(
            &self,
            _pos: BlockPos,
            _state: BlockStateId,
            _direction: Option<Direction>,
            vanilla: bool,
        ) -> bool {
            vanilla
        }
        fn adjust_signal(
            &self,
            _pos: BlockPos,
            _state: BlockStateId,
            _direction: Direction,
            _direct: bool,
            vanilla: i32,
        ) -> i32 {
            vanilla
        }
        fn block_entity_signal(
            &self,
            _pos: BlockPos,
            _state: BlockStateId,
            _direction: Direction,
        ) -> i32 {
            0
        }
    }

    #[test]
    fn from_2d_wraps_by_absolute_value_like_vanilla() {
        assert_eq!(from_2d(0), Direction::South);
        assert_eq!(from_2d(1), Direction::West);
        assert_eq!(from_2d(-1), Direction::West);
        assert_eq!(from_2d(-2), Direction::North);
        assert_eq!(from_2d(-3), Direction::East);
        assert_eq!(from_2d(-4), Direction::South);
        assert_eq!(from_2d(i32::MIN), Direction::South);
    }

    #[test]
    fn level_block_entities_answer_from_the_live_level() {
        let level = FakeLevel;
        let mut world = LevelBlockEntities {
            level: &level,
            moving: Some(VoxelShape::block()),
        };
        assert_eq!(world.shulker_is_closed([0, 0, 0]).unwrap(), Some(false));
        assert!(world.moving_piston_shape([0, 0, 0]).unwrap().is_some());
        let lid = world.shulker_collision_state([0, 0, 0]).unwrap().unwrap();
        assert_eq!(lid.previous_progress, 0.5);
        assert_eq!(lid.progress, 0.5);
        // No moving piston at the cell: the dynamic shape reads empty, as
        // vanilla's missing block entity does.
        let mut world = LevelBlockEntities {
            level: &level,
            moving: None,
        };
        assert!(world.moving_piston_shape([0, 0, 0]).unwrap().is_none());
    }

    #[test]
    fn dynamic_face_sturdy_answers_for_non_shulker_dynamic_shapes() {
        // The support queries route every dynamic shape through here, not
        // only shulker boxes: powder snow supports as a full cube (its
        // collision shape is empty), and unstable scaffolding supports
        // through its bottom plate, not the stable top plate.
        let level = FakeLevel;
        let pos = BlockPos::new(3, 64, -5);
        let dynamic = |name: &str, properties: &[(&str, &str)]| {
            let mut map = crate::block_state_properties::BlockProperties::new();
            for (key, value) in properties {
                map.insert((*key).to_owned(), (*value).to_owned());
            }
            crate::dynamic_support::DynamicSupport::from_state(&crate::chunk::BlockState {
                name: name.to_owned(),
                properties: map,
            })
            .unwrap()
            .unwrap()
        };
        let powder = dynamic("minecraft:powder_snow", &[]);
        assert_eq!(
            dynamic_face_sturdy(
                Some(&powder),
                &level,
                pos,
                Direction::Up,
                SupportType::Full
            ),
            Some(true)
        );
        let unstable = dynamic("minecraft:scaffolding", &[("distance", "3")]);
        assert_eq!(
            dynamic_face_sturdy(
                Some(&unstable),
                &level,
                pos,
                Direction::Down,
                SupportType::Full
            ),
            Some(true)
        );
        assert_eq!(
            dynamic_face_sturdy(
                Some(&unstable),
                &level,
                pos,
                Direction::Up,
                SupportType::Full
            ),
            Some(false)
        );
        // No dynamic entry: the caller falls back to the cached bits.
        assert_eq!(
            dynamic_face_sturdy(None, &level, pos, Direction::Up, SupportType::Full),
            None
        );
    }
}
