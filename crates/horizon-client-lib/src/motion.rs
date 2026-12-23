//! Fluid and block-factor queries gameplay names (adapted from upstream
//! `horizon-client/src/motion.rs` + `motion/fluids.rs`; see PROVENANCE.md).
//! The player's whole motion world stays upstream; here only
//! `FluidResources`, bubble columns and the block speed/jump factors are
//! kept, over the shim `World`. Mod block-factor edits are not applied
//! (no mod host): every block gives its own factor.
use crate::assets::Assets;
use crate::collisions::SceneCollisions;
use crate::world::World;
use horizon_core::geometry::{Direction, Vec3};
use horizon_core::position::BlockPos;
use horizon_world::entity_fluid::{FluidMembership, FluidTagId};
use horizon_world::fluid::{FluidKind, FluidState, FluidStateTable};
use horizon_world::fluid_shape::FluidShapeCache;
use std::sync::Mutex;
use horizon_world::movement_properties::{
    BoundMovementProperties, MovementBlockError, MovementBlockProvider, NoFactorEdits,
    RegistryMovementWorld,
};
use horizon_world::movement_support::{self, MovementLocation};
use horizon_world::native_load_context::LoopContext;
use horizon_world::registry::BlockStateId;
use std::collections::BTreeSet;

/// Per-state fluid facts immersion and fall-reset rays read.
pub struct FluidResources {
    states: FluidStateTable,
    /// `LavaCauldronBlock` is a block contact, not a fluid state.
    pub lava_cauldron: Option<BlockStateId>,
    /// `isFaceSturdy(FULL)` per `Direction` (bit = ordinal).
    sturdy: Vec<u8>,
    /// `#minecraft:blocks_fluid_flow` membership.
    blocks_flow: Vec<bool>,
    /// `IceBlock` and its subclasses.
    ice: Vec<bool>,
    /// A bubble column that drags down (`DRAG_DOWN`).
    bubble_drag: Vec<bool>,
    /// `FlowingFluid.shapes`: the shape of the first query of each fluid
    /// state, kept for the whole process like the registered fluid's map.
    pub shapes: Mutex<FluidShapeCache>,
}
impl FluidResources {
    pub fn new(assets: &Assets, facts: &crate::blocks::BlockFacts) -> crate::Result<Self> {
        // The shim Assets carries no fluid-flow tag set; membership is empty.
        Self::from_registry(assets.registry, facts, &BTreeSet::new())
    }
    /// Build fluid queries from the same registry, block facts and flow tag as the scene.
    pub fn from_registry(
        registry: &horizon_world::registry::BlockRegistry,
        facts: &crate::blocks::BlockFacts,
        blocks_fluid_flow: &BTreeSet<String>,
    ) -> crate::Result<Self> {
        Ok(Self {
            states: FluidStateTable::new(registry)?,
            lava_cauldron: registry.default_state("minecraft:lava_cauldron"),
            sturdy: facts.states.iter().map(|s| s.sturdy_full).collect(),
            blocks_flow: facts
                .states
                .iter()
                .map(|s| blocks_fluid_flow.contains(&*s.name))
                .collect(),
            ice: facts
                .states
                .iter()
                .map(|s| s.has_class("IceBlock"))
                .collect(),
            bubble_drag: (0..facts.states.len())
                .map(|i| column_drags(registry, BlockStateId(i as _)))
                .collect(),
            shapes: Mutex::new(FluidShapeCache::default()),
        })
    }
    pub fn fluid(&self, state: BlockStateId) -> FluidState {
        self.states.get(state).unwrap_or(FluidState::EMPTY)
    }
    /// `BlockState.isFaceSturdy(FULL)` on that face.
    pub fn sturdy(&self, state: BlockStateId, d: Direction) -> bool {
        self.sturdy
            .get(state.0 as usize)
            .is_some_and(|s| s & 1 << d as u8 != 0)
    }
    /// `#minecraft:blocks_fluid_flow` membership.
    pub fn blocks_flow(&self, state: BlockStateId) -> bool {
        self.blocks_flow
            .get(state.0 as usize)
            .copied()
            .unwrap_or(false)
    }
    /// `IceBlock` or one of its subclasses.
    pub fn ice(&self, state: BlockStateId) -> bool {
        self.ice.get(state.0 as usize).copied().unwrap_or(false)
    }
    /// A bubble column state's `DRAG_DOWN`.
    pub fn bubble_drag(&self, state: BlockStateId) -> bool {
        self.bubble_drag
            .get(state.0 as usize)
            .copied()
            .unwrap_or(false)
    }
}

/// A bubble column block as `BubbleColumnBlock.entityInside` sees it: whether
/// it drags down (`DRAG_DOWN`), and whether it is the surface (nothing above it
/// to collide with and no fluid there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BubbleColumn {
    pub drag: bool,
    pub surface: bool,
}
impl BubbleColumn {
    /// `Entity.handleOnAboveBubbleColumn` at the surface (it throws harder),
    /// else `handleOnInsideBubbleColumn`. Returns whether it was inside below
    /// the surface, which resets the fall distance.
    pub fn push(self, velocity: &mut Vec3) -> bool {
        velocity.y = match (self.surface, self.drag) {
            (true, true) => (-0.9_f64).max(velocity.y - 0.03),
            (true, false) => 1.8_f64.min(velocity.y + 0.1),
            (false, true) => (-0.3_f64).max(velocity.y - 0.03),
            (false, false) => 0.7_f64.min(velocity.y + 0.06),
        };
        !self.surface
    }
}
/// The bubble column at `pos`, if there is one.
pub fn bubble_column_at(
    world: &World,
    registry: &horizon_world::registry::BlockRegistry,
    facts: &crate::blocks::BlockFacts,
    collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
    pos: BlockPos,
) -> Option<BubbleColumn> {
    column_at(
        world,
        &|state| column_drags(registry, state),
        facts,
        collision,
        pos,
    )
}
/// [`bubble_column_at`] with the column's drag read from `fluids`.
pub fn bubble_column_at_fluids(
    world: &World,
    fluids: &FluidResources,
    facts: &crate::blocks::BlockFacts,
    collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
    pos: BlockPos,
) -> Option<BubbleColumn> {
    column_at(
        world,
        &|state| fluids.bubble_drag(state),
        facts,
        collision,
        pos,
    )
}
/// A bubble column state's `drag` property.
fn column_drags(registry: &horizon_world::registry::BlockRegistry, state: BlockStateId) -> bool {
    registry
        .state(state)
        .and_then(|s| s.properties.get("drag"))
        .is_some_and(|d| d == "true")
}
/// The cell above a bubble column, whose collision shape and fluid decide
/// whether the column is the surface. `None` at the top of the coordinate
/// space, where nothing above can collide or hold fluid.
fn above_column(pos: BlockPos) -> Option<BlockPos> {
    pos.y.checked_add(1).map(|y| BlockPos::new(pos.x, y, pos.z))
}
fn column_at(
    world: &World,
    drag: &dyn Fn(BlockStateId) -> bool,
    facts: &crate::blocks::BlockFacts,
    collision: &horizon_world::block_collision::BlockCollisionRegistry<'_>,
    pos: BlockPos,
) -> Option<BubbleColumn> {
    let state = world.block(pos.x, pos.y, pos.z);
    if &*facts.get(state).name != "minecraft:bubble_column" {
        return None;
    }
    let drag = drag(state);
    // The surface test reads the block above at its own position:
    // position-sensitive shapes (scaffolding, liquids, powder snow,
    // dynamic blocks) answer for the cell they are asked about, so
    // querying the block above at `pos` would test the column cell
    // instead. A fluid above (e.g. the next stacked column) already
    // refuses the surface, so its shape is not queried at all.
    let surface = match above_column(pos) {
        None => true,
        Some(above_pos) => {
            let above = world.block(above_pos.x, above_pos.y, above_pos.z);
            facts.get(above).fluid == crate::blocks::Fluid::None && {
                let mut scene = SceneCollisions {
                    world,
                    binding: collision,
                    subject: None,
                    exclusions: &horizon_world::collision_exclusions::NONE,
                };
                let context = horizon_world::collision_context::CollisionContext::empty(false);
                collision
                    .collision_shape_with_context(&mut scene, above, above_pos, &context)
                    .is_ok_and(|shape| shape.is_empty())
            }
        }
    };
    Some(BubbleColumn { drag, surface })
}

struct WorldBlocks<'a>(&'a World);
impl MovementBlockProvider for WorldBlocks<'_> {
    type Error = ();
    fn movement_block_state(
        &mut self,
        p: BlockPos,
    ) -> std::result::Result<BlockStateId, ()> {
        Ok(self.0.block(p.x, p.y, p.z))
    }
}

fn block_factor_at(
    world: &World,
    properties: &BoundMovementProperties,
    position: Vec3,
    supporting_block: Option<BlockPos>,
    read: impl FnOnce(
        &mut RegistryMovementWorld<'_, WorldBlocks<'_>>,
        MovementLocation,
    ) -> std::result::Result<f32, MovementBlockError<()>>,
) -> f32 {
    let location = MovementLocation {
        position,
        block_position: BlockPos::new(
            position.x.floor() as i32,
            position.y.floor() as i32,
            position.z.floor() as i32,
        ),
        supporting_block,
    };
    let mut view = WorldBlocks(world);
    read(
        &mut RegistryMovementWorld {
            properties,
            world: &mut view,
            edits: &NoFactorEdits,
        },
        location,
    )
    .unwrap_or(1.0)
}

/// `Entity.getBlockSpeedFactor` for a kind that keeps no motion world of its own.
pub fn block_speed_factor_at(
    world: &World,
    properties: &BoundMovementProperties,
    _context: &LoopContext,
    position: Vec3,
    supporting_block: Option<BlockPos>,
) -> f32 {
    block_factor_at(world, properties, position, supporting_block, |blocks, location| {
        movement_support::block_speed_factor(blocks, location)
    })
}

/// `Entity.getBlockJumpFactor` for a kind that keeps no motion world of its own.
pub fn block_jump_factor_at(
    world: &World,
    properties: &BoundMovementProperties,
    _context: &LoopContext,
    position: Vec3,
    supporting_block: Option<BlockPos>,
) -> f32 {
    block_factor_at(world, properties, position, supporting_block, |blocks, location| {
        movement_support::block_jump_factor(blocks, location)
    })
}

/// `FluidTags.WATER` and `FluidTags.LAVA`, the fluids with a current.
pub const WATER: FluidTagId = FluidTagId(0);
pub const LAVA: FluidTagId = FluidTagId(1);

/// Which fluids `FluidTags.WATER` and `FluidTags.LAVA` hold.
pub struct FluidTags;
impl FluidMembership for FluidTags {
    fn fluid_in_tag(&self, kind: FluidKind, tag: FluidTagId) -> bool {
        if tag == WATER {
            matches!(kind, FluidKind::Water | FluidKind::FlowingWater)
        } else if tag == LAVA {
            matches!(kind, FluidKind::Lava | FluidKind::FlowingLava)
        } else {
            // An unknown tag holds nothing; it is not the lava tag.
            false
        }
    }
}

/// `FluidState.getFlow` at `pos` as it pushes an entity there. Upstream
/// then asks the `fluid_flow` mod hook; no mod host here, so vanilla's
/// vector stands.
pub fn pushing_flow<W: horizon_world::fluid_flow::FluidFlowWorld>(
    _context: &LoopContext,
    world: &mut W,
    state: FluidState,
    pos: BlockPos,
) -> std::result::Result<Vec3, W::Error> {
    horizon_world::fluid_flow::flow_at(world, state, pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fluid_tag_holds_nothing() {
        let unknown = FluidTagId(99);
        for kind in [
            FluidKind::Water,
            FluidKind::FlowingWater,
            FluidKind::Lava,
            FluidKind::FlowingLava,
            FluidKind::Empty,
        ] {
            assert!(!FluidTags.fluid_in_tag(kind, unknown), "{kind:?}");
        }
        // The two known tags still hold exactly their own fluids.
        assert!(FluidTags.fluid_in_tag(FluidKind::Water, WATER));
        assert!(FluidTags.fluid_in_tag(FluidKind::FlowingWater, WATER));
        assert!(!FluidTags.fluid_in_tag(FluidKind::Lava, WATER));
        assert!(FluidTags.fluid_in_tag(FluidKind::Lava, LAVA));
        assert!(FluidTags.fluid_in_tag(FluidKind::FlowingLava, LAVA));
        assert!(!FluidTags.fluid_in_tag(FluidKind::Water, LAVA));
    }

    #[test]
    fn bubble_surface_reads_the_cell_above_the_column() {
        // Regression: the surface test queried the block above at the
        // column's own `pos`, so position-sensitive shapes answered for
        // the wrong cell. The one position it may use is one above.
        let pos = BlockPos::new(3, 64, -5);
        assert_eq!(above_column(pos), Some(BlockPos::new(3, 65, -5)));
        assert_ne!(above_column(pos), Some(pos));
        // No overflow panic/wrap at the top of the coordinate space.
        assert_eq!(
            above_column(BlockPos::new(3, i32::MAX - 1, -5)),
            Some(BlockPos::new(3, i32::MAX, -5))
        );
        assert_eq!(above_column(BlockPos::new(3, i32::MAX, -5)), None);
    }
}
