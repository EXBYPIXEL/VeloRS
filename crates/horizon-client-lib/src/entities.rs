//! Non-player entity records gameplay names (adapted from upstream
//! `horizon-client/src/entities.rs` + `entities/fluids.rs`; see
//! PROVENANCE.md). Kept: the dropped item and painting records, the move
//! helpers, and the fluid immersion step. The entities' own ticks (item
//! physics, orbs, stands, frames) stay upstream; the Bedrock server owns
//! entity ticking in `src/`.
//!
//! Honest wiring (live tree, excl. docs/snapshots): [`ItemEntity`] is
//! named by horizon-gameplay (allays/foxes/mob_level and the other
//! mob levels) and by the root shadow bridge (`src/entities.rs`
//! `type HItem = hc::entities::ItemEntity`), but the root local
//! `src/entities.rs::ItemEntity` is still the production dropped-item
//! owner (server item list + `tick_item_physics`) -- that duplicate is
//! NOT deleted, so this record is not the single output owner yet.
//! [`Painting`] is named only by `horizon_gameplay::paintings`, which
//! has no root caller yet. `slime_step_on_scale` / `move_applies` /
//! `vertical_collision_velocity` / `update_entity_fluid_tick` are
//! called only from horizon-gameplay TNT's `#[cfg(test)]` tick, not
//! from any production tick. The remaining helpers below have no
//! caller outside this file and are demoted to `pub(crate)`/private
//! until an integrator wires a real production caller (shared caller
//! files are integrator-owned; this lane edits only this file).
use crate::items::ItemStack;
use crate::motion::{FluidResources, FluidTags, LAVA, WATER};
use crate::world::World;
use horizon_core::geometry::{Aabb, Direction, Vec3};
use horizon_core::position::{BlockPos, SectionPos};
use horizon_world::entity_fluid::{
    CurrentTarget, EntityFluidInteraction, FluidInteractionWorld, FluidMembership, FluidSections,
    FluidTagId,
};
use horizon_world::entity_fluid_tick::EntityFluidTickWorld;
use horizon_world::fluid::{FluidHeightWorld, FluidKind, FluidState};
use horizon_world::fluid_flow::FluidFlowWorld;
use horizon_world::native_load_context::LoopContext;
use horizon_world::registry::BlockStateId;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ITEM_SECTION_ORDER: AtomicU64 = AtomicU64::new(1);

/// `Entity.restituteMovementAfterCollisions` for the vertical axis of a
/// non-living entity: `current_y` is its velocity before the move, `moved_y`
/// how far the move got. Landing on slime (`below`) bounces by the block's
/// restitution `1.0f * 0.8f`, with the gravity and air drag the part of the tick
/// after the hit would have added back; any other collision zeroes Y.
pub fn vertical_collision_velocity(
    current_y: f64,
    moved_y: f64,
    gravity: f64,
    below: bool,
    slime: bool,
) -> f64 {
    let block = if slime { 1.0 } else { 0.0 };
    vertical_bounce_velocity(current_y, moved_y, gravity, below, block)
}

/// [`vertical_collision_velocity`] for any block: `block` is the restitution of the block
/// landed on (`getBlockBounciness`: slime's 1.0, a bed's), which a non-living entity gets 0.8
/// of. 0 (or a hit from below) zeroes Y.
fn vertical_bounce_velocity(
    current_y: f64,
    moved_y: f64,
    gravity: f64,
    below: bool,
    block: f32,
) -> f64 {
    // Single owner: horizon_world::movement_restitution (the copied
    // Entity.restituteMovementAfterCollisions ordering); this is only the
    // vertical, non-living projection of it.
    horizon_world::movement_restitution::bedrock_restitute_movement(
        horizon_world::movement_restitution::BedrockRestitution {
            velocity: Vec3::new(0.0, current_y, 0.0),
            resolved_movement: Vec3::new(0.0, moved_y, 0.0),
            collided_x: false,
            collided_z: false,
            vertical_collision: true,
            collision_below: below,
            living: false,
            suppressing_bounce: false,
            entity_bounciness: 0.0,
            block_bounce_restitution: block,
            block_suppresses_bounce: false,
            effective_gravity: gravity,
            air_drag: 0.98,
        },
    )
    .velocity
    .y
}

/// `Entity.move`: the position only changes when the collided step is longer
/// than `sqrt(1e-7)` or nothing was cut off; a tiny step against a wall or floor
/// is dropped (its collision effects still run).
pub fn move_applies(wanted: Vec3, moved: Vec3) -> bool {
    let moved_sq = moved.length_squared();
    moved_sq > 1.0e-7 || wanted.length_squared() - moved_sq < 1.0e-7
}

/// `SlimeBlock.stepOn`: a slow walk or slide on slime drags the horizontal
/// speed (`0.4 + |dy| * 0.2`); a fast vertical speed leaves it alone.
pub fn slime_step_on_scale(velocity_y: f64) -> Option<f64> {
    let abs_delta_y = velocity_y.abs();
    (abs_delta_y < 0.1).then_some(0.4 + abs_delta_y * 0.2)
}

#[derive(Clone, Debug)]
pub struct ItemEntity {
    /// Entity-owned registration metadata; content clones are detached.
    pub attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    /// `Entity.yRot` and `xRot` (`/tp`, `/data get ... Rotation`).
    pub rotation: [f32; 2],
    /// When it joined its list ([`crate::join_seq`]); set by the list, not by the spawn site.
    pub join: crate::join_seq::JoinSeq,
    /// Order of entry into the current entity section, as for an orb: a hopper or a
    /// hopper minecart takes the items it meets in sections' order, then this. Zero
    /// before joining the level.
    pub section_order: u64,
    pub health: i32,
    pub fire_ticks: i32,
    pub id: u32,
    pub stack: ItemStack,
    pub thrower: Option<[i32; 4]>,
    /// `ItemEntity.target`: the only player who may pick the item up.
    pub target: Option<[i32; 4]>,
    pub position: Vec3,
    pub previous: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    /// `Entity.fallDistance`: grown by each move down outside water, handed to the block's
    /// `fallOn` on landing ([`ItemStep::landed`]), then reset.
    pub fall_distance: f64,
    pub age: i32,
    /// Signed NBT counter; widened to retain the legacy internal u32::MAX sentinel.
    pub pickup_delay: i64,
    pub bob_offset: f32,
    /// `Entity.tickCount`: ticks since the item entered the level, which
    /// paces `ItemEntity.mergeWithNeighbours`.
    pub ticks: u32,
    /// `Entity.needsSync` / `syncPosition`: immediate `ServerEntity.sendChanges`
    /// after a bounce or velocity jump (`> 0.1` in `ItemEntity.tick`).
    pub needs_sync: bool,
    /// `Entity.stuckSpeedMultiplier`: set after a move by the cobweb or powder snow
    /// the item is in, scales (and stops) the next one.
    pub stuck: Vec3,
    /// `Entity.wasTouchingWater`: the last fluid push. Entering water after
    /// the first tick is what splashes.
    pub was_touching_water: bool,
    /// `Entity.noGravity` (`NoGravity` in its save): `applyGravity` does nothing.
    pub no_gravity: bool,
    /// `Entity.verticalCollision`: the last move was stopped vertically.
    /// `ServerEntity.isFullPrecisionEncodingRequired` reads it for items, whose
    /// resting position is exact while a 1/4096 delta is not.
    pub vertical_collision: bool,
    /// `Entity.horizontalCollision`: the last move was stopped on x or z.
    pub horizontal_collision: bool,
    /// `Entity.random`, after the constructor's draws: `moveTowardsClosestSpace`
    /// takes an item's escape speed from it.
    pub random: horizon_core::random::EntityRandom,
}
impl ItemEntity {
    /// `PersistentEntitySectionManager.Callback.onMove` appends the item to the section it
    /// moves into, as joining appends it to its first.
    pub(crate) fn enter_section(&mut self) {
        self.section_order = NEXT_ITEM_SECTION_ORDER.fetch_add(1, Ordering::Relaxed);
    }
    /// The item's own tick moved it here from `from`: into another section, it is filed
    /// there after the items already in it.
    #[allow(dead_code)] // no caller yet; see module header
    pub(crate) fn moved_from(&mut self, from: Vec3) {
        // Like `set_position`: the section manager's onMove only runs
        // for a joined item, so an unjoined one keeps the documented
        // zero `section_order` until `set_join_seq` files it.
        if self.join.is_joined()
            && SectionPos::containing(from) != SectionPos::containing(self.position)
        {
            self.enter_section();
        }
    }
    /// A move by something other than the item's own tick (a piston, a teleport): into
    /// another section, it is filed there after the items already in it.
    #[allow(dead_code)] // no caller yet; see module header
    pub(crate) fn set_position(&mut self, position: Vec3) {
        if self.join.is_joined()
            && SectionPos::containing(self.position) != SectionPos::containing(position)
        {
            self.enter_section();
        }
        self.position = position;
    }
    pub const WIDTH: f64 = 0.25;
    /// `EntityType.ITEM` declares `eyeHeight(0.2125F)`: an item is lit from the
    /// block its eye is in, most of a block above the one its base rests in.
    /// Vanilla's `eyeHeight` is a `float`, widened to `double` by
    /// `Entity.getEyeY`, so this is the widened `f32`, not the `f64` literal.
    pub const EYE_HEIGHT: f64 = 0.2125f32 as f64;
    /// `Entity.getLightProbePosition(partialTick)` for a dropped item: the eye
    /// position (`getEyePosition`) over the position drawn this frame
    /// (`getPosition(partialTick)`), not this tick's own.
    #[allow(dead_code)] // no caller yet; see module header
    pub(crate) fn light_probe(&self, partial: f64) -> [f64; 3] {
        [
            self.previous.x + (self.position.x - self.previous.x) * partial,
            self.previous.y + (self.position.y - self.previous.y) * partial + Self::EYE_HEIGHT,
            self.previous.z + (self.position.z - self.previous.z) * partial,
        ]
    }
    /// `EntityRenderer.getPackedLightCoords` for a dropped item: the level's
    /// sky light over the block light of the cell it is lit from, which
    /// `EntityRenderer.getBlockLightLevel` puts at 15 while the item
    /// `isOnFire`. `light` is the level's packed light (sky high, block low);
    /// `environment_tick` clears the fire ticks of a fire-immune stack, as
    /// `ItemEntity.fireImmune` makes it never on fire.
    #[allow(dead_code)] // no caller yet; see module header
    pub(crate) fn render_light(&self, light: u8) -> u32 {
        let block = if self.fire_ticks > 0 { 15 } else { light & 15 };
        (u32::from(light >> 4) * 16) | ((u32::from(block) * 16) << 8)
    }
    pub fn bounds(&self) -> Aabb {
        let h = Self::WIDTH / 2.0;
        Aabb::new(
            Vec3::new(self.position.x - h, self.position.y, self.position.z - h),
            Vec3::new(
                self.position.x + h,
                self.position.y + Self::WIDTH,
                self.position.z + h,
            ),
        )
    }
}

/// A painting (`Painting`, a `HangingEntity`): the block it hangs in, the
/// 2D data value of the direction it faces, and its variant.
#[derive(Clone, Debug)]
pub struct Painting {
    /// Entity-owned registration metadata; content clones are detached.
    pub attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    pub join: crate::join_seq::JoinSeq,
    pub id: u32,
    pub pos: [i32; 3],
    /// Direction.get2DDataValue: south 0, west 1, north 2, east 3.
    pub facing: u8,
    pub variant: std::sync::Arc<str>,
    pub width: i32,
    pub height: i32,
    /// BlockAttachedEntity.checkInterval.
    pub check_interval: u32,
}
impl Painting {
    pub fn step(&self) -> [i32; 3] {
        [[0, 0, 1], [-1, 0, 0], [0, 0, -1], [1, 0, 0]][usize::from(self.facing & 3)]
    }
    /// Direction.getCounterClockWise (the painting's left as it faces out).
    pub fn left(&self) -> [i32; 3] {
        [[1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 0, -1]][usize::from(self.facing & 3)]
    }
    /// Painting.calculateBoundingBox: (min, max).
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let s = self.step().map(f64::from);
        let l = self.left().map(f64::from);
        let off = |n: i32| if n % 2 == 0 { 0.5 } else { 0.0 };
        let (h, v) = (off(self.width), off(self.height));
        let c = [
            f64::from(self.pos[0]) + 0.5 - s[0] * 0.46875 + l[0] * h,
            f64::from(self.pos[1]) + 0.5 + v,
            f64::from(self.pos[2]) + 0.5 - s[2] * 0.46875 + l[2] * h,
        ];
        let along_x = s[0] != 0.0;
        let size = [
            if along_x {
                0.0625
            } else {
                f64::from(self.width)
            },
            f64::from(self.height),
            if along_x {
                f64::from(self.width)
            } else {
                0.0625
            },
        ];
        (
            std::array::from_fn(|i| c[i] - size[i] / 2.0),
            std::array::from_fn(|i| c[i] + size[i] / 2.0),
        )
    }
}
impl crate::join_seq::Joined for ItemEntity {
    fn join_seq(&self) -> crate::join_seq::JoinSeq {
        self.join
    }

    fn set_join_seq(&mut self, join: crate::join_seq::JoinSeq) {
        self.join = join;
        self.enter_section();
    }
    /// Dropped items are found by box through their list's cell grid (`join_seq/grid.rs`): a blast's drops can
    /// number in the tens of thousands.
    fn grid_point(&self) -> Option<[f64; 3]> {
        Some([self.position.x, self.position.y, self.position.z])
    }
}
type Error = std::convert::Infallible;
struct EntityFluidWorld<'a> {
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &'a mut Vec3,
    world: &'a World,
    fluids: &'a FluidResources,
    context: &'a LoopContext,
    /// `Entity.wasTouchingWater` / `fallDistance` / `firstTick` and the
    /// water-entry splash verdict, owned by the ticking entity (locals
    /// for the stateless wrappers, which have no such state to keep).
    was_touching_water: &'a mut bool,
    fall_distance: &'a mut f64,
    first_tick: bool,
    splashed: &'a mut bool,
}
/// `Entity.move`'s fall-reset ray along a move from `from`, up to 8 blocks:
/// `ClipContext.Fluid.WATER` (the water's shape) and
/// `ClipContext.Block.FALLDAMAGE_RESETTING` (a block `tagged` says is a reset
/// block clips as a full block). Both shapes are queried for every visited
/// block, the water's first (its first query fixes the shared cached shape);
/// either one hitting ends the ray.
#[allow(dead_code)] // no caller yet; see module header
pub(crate) fn fall_reset_hit(
    context: &LoopContext,
    world: &World,
    fluids: &FluidResources,
    tagged: impl Fn(BlockPos) -> bool,
    from: Vec3,
    moved: Vec3,
) -> bool {
    let to = from.add_vector(moved.normalize().scale(moved.length().min(8.0)));
    let hit = horizon_core::geometry::traverse_blocks(from, to, 1_000_000, |p| {
        let water = water_clip(context, world, fluids, from, to, p);
        let reset = tagged(p)
            && horizon_core::geometry::VoxelShape::block()
                .clip(from, to, p)
                .is_some();
        (water || reset).then_some(())
    });
    matches!(hit, Ok(Some(())))
}
/// `ClipContext.Fluid.WATER` in a fall-reset ray through `p`: the water's
/// shape from the shared `FlowingFluid.shapes` cache (the first query of a
/// fluid state fixes its height), as the player's own ray reads it.
fn water_clip(
    context: &LoopContext,
    world: &World,
    fluids: &FluidResources,
    from: Vec3,
    to: Vec3,
    p: BlockPos,
) -> bool {
    let state = fluids.fluid(world.block(p.x, p.y, p.z));
    if !matches!(state.kind(), FluidKind::Water | FluidKind::FlowingWater) {
        return false;
    }
    let mut velocity = Vec3::ZERO;
    let (mut touching, mut fall, mut splashed) = (true, 0.0, false);
    let mut scene = EntityFluidWorld {
        bounds: Aabb::new(from, from),
        position: from,
        eye_y: from.y,
        velocity: &mut velocity,
        world,
        fluids,
        context,
        was_touching_water: &mut touching,
        fall_distance: &mut fall,
        first_tick: true,
        splashed: &mut splashed,
    };
    let Ok(mut shapes) = fluids.shapes.lock() else {
        return false;
    };
    shapes
        .shape(&mut scene, state, p)
        .is_ok_and(|shape| shape.clip(from, to, p).is_some())
}
/// `Entity.baseTick`'s fluid step for an entity that is pushed by fluid: its
/// immersion heights, then the current of each fluid it sits in, added to
/// `velocity` with vanilla's scales (water 0.014, lava 0.007 fast or
/// 0.0023333 slow). Items, experience orbs and armour stands call it for themselves; a boat
/// calls it from its own tick, before `floatBoat` scales the velocity.
#[allow(dead_code)] // no caller yet; see module header
pub(crate) fn update_entity_fluids(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
) -> (f64, f64, bool) {
    update_entity_fluids_with_budget(
        bounds, position, eye_y, velocity, world, fluids, context, 4096,
    )
}
/// [`update_entity_fluids`] with a caller-sized scan budget: an entity whose
/// box spans more cells than the default budget (an area effect cloud at the
/// maximum radius 32 spans 65x65 cells in one layer, more when its 0.5-high
/// box straddles a Y boundary) needs room for every cell visit plus the
/// chunk and section checks, or the scan gives up and reports no fluid.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_entity_fluids_with_budget(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
    budget: usize,
) -> (f64, f64, bool) {
    // Stateless wrapper: no entity state to keep, so the splash/fall
    // verdicts land in locals (touching=true suppresses the splash a
    // stateless caller could not emit anyway). The step itself --
    // ordering and the 0.014 / fast-lava current scales -- is owned
    // by `horizon_world::entity_fluid_tick::update`.
    let (mut touching, mut fall, mut splashed) = (true, 0.0, false);
    fluid_tick(
        bounds,
        position,
        eye_y,
        velocity,
        &mut touching,
        &mut fall,
        true,
        world,
        fluids,
        context,
        budget,
    )
    .map_or((0.0, 0.0, false), |(water, lava, eye, _)| (water, lava, eye))
}
/// [`update_entity_fluids`] with the entity's real fluid state:
/// `Entity.baseTick`'s whole fluid step via
/// `horizon_world::entity_fluid_tick::update` -- immersion, water-entry
/// fall reset (`fall_distance` forgotten in water) and splash (the
/// returned fourth value, for the caller's Bedrock particle/sound
/// sink), `was_touching_water` updated in place, then both currents
/// pushed into `velocity`. Returns (water height, lava height, eye in
/// water, splashed); a failed scan reports dry and pushes nothing.
#[allow(clippy::too_many_arguments)]
pub fn update_entity_fluid_tick(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    was_touching_water: &mut bool,
    fall_distance: &mut f64,
    first_tick: bool,
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
) -> (f64, f64, bool, bool) {
    fluid_tick(
        bounds,
        position,
        eye_y,
        velocity,
        was_touching_water,
        fall_distance,
        first_tick,
        world,
        fluids,
        context,
        4096,
    )
    .unwrap_or((0.0, 0.0, false, false))
}
#[allow(clippy::too_many_arguments)]
fn fluid_tick(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    was_touching_water: &mut bool,
    fall_distance: &mut f64,
    first_tick: bool,
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
    budget: usize,
) -> Option<(f64, f64, bool, bool)> {
    let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
    let mut splashed = false;
    let mut scene = EntityFluidWorld {
        bounds,
        position,
        eye_y,
        velocity,
        world,
        fluids,
        context,
        was_touching_water,
        fall_distance,
        first_tick,
        splashed: &mut splashed,
    };
    horizon_world::entity_fluid_tick::update(&mut interaction, &mut scene, WATER, LAVA, budget)
        .ok()?;
    let water_height = interaction.fluid_height(&scene, WATER);
    let lava_height = interaction.fluid_height(&scene, LAVA);
    // `updateFluidOnEyes`'s answer, kept by the interaction's trackers:
    // whether the entity's eye is inside the water it scanned.
    let eye_in_water = interaction.is_eye_in_fluid(&FluidTags, WATER);
    Some((water_height, lava_height, eye_in_water, splashed))
}
/// [`update_entity_fluids`] for water alone (`updateInWaterStateAndDoWaterCurrentPushing`):
/// the water height, and the water's current added to `velocity`. The shared scan still
/// reads every fluid's state and height, but only water's current is asked for (and so only
/// water reaches the `fluid_flow` hook) or pushes.
#[allow(dead_code)] // no caller yet; see module header
pub(crate) fn update_entity_water(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
) -> f64 {
    let mut interaction = EntityFluidInteraction::new([WATER]);
    let (mut touching, mut fall, mut splashed) = (true, 0.0, false);
    let mut scene = EntityFluidWorld {
        bounds,
        position,
        eye_y,
        velocity,
        world,
        fluids,
        context,
        was_touching_water: &mut touching,
        fall_distance: &mut fall,
        first_tick: true,
        splashed: &mut splashed,
    };
    if interaction.update(&mut scene, false, 4096).is_err() {
        return 0.0;
    }
    let water_height = interaction.fluid_height(&scene, WATER);
    let _ = interaction.apply_current(
        &mut scene,
        WATER,
        horizon_world::entity_fluid_tick::WATER_CURRENT_SCALE,
    );
    water_height
}
impl EntityFluidTickWorld for EntityFluidWorld<'_> {
    /// This scene is only built for entities pushed by fluid (see
    /// [`update_entity_fluids`]); kinds that are not never call it.
    fn is_pushed_by_fluid(&mut self) -> Result<bool, Error> {
        Ok(true)
    }
    fn reset_fall_distance(&mut self) -> Result<(), Error> {
        *self.fall_distance = 0.0;
        Ok(())
    }
    fn was_touching_water(&self) -> bool {
        *self.was_touching_water
    }
    fn first_tick(&self) -> bool {
        self.first_tick
    }
    fn water_splash(&mut self) -> Result<(), Error> {
        *self.splashed = true;
        Ok(())
    }
    fn set_was_touching_water(&mut self, value: bool) {
        *self.was_touching_water = value;
    }
    fn fast_lava(&mut self) -> Result<bool, Error> {
        Ok(self.world.fast_lava)
    }
}
impl FluidMembership for EntityFluidWorld<'_> {
    fn fluid_in_tag(&self, kind: FluidKind, tag: FluidTagId) -> bool {
        FluidTags.fluid_in_tag(kind, tag)
    }
}
impl CurrentTarget for EntityFluidWorld<'_> {
    type Error = Error;
    fn is_player_class(&self) -> bool {
        false
    }
    fn velocity(&mut self) -> Result<Vec3, Error> {
        Ok(*self.velocity)
    }
    fn add_delta_movement(&mut self, delta: Vec3) -> Result<(), Error> {
        let v = *self.velocity;
        let sum = Vec3::new(v.x + delta.x, v.y + delta.y, v.z + delta.z);
        if delta.is_finite() && sum.is_finite() {
            *self.velocity = sum;
        }
        Ok(())
    }
}
impl FluidInteractionWorld for EntityFluidWorld<'_> {
    type Error = Error;
    type Chunk = ();
    fn interaction_box(&mut self) -> Result<Option<Aabb>, Error> {
        // Horizon fluid_box single owner (0.001 deflate + boat trim);
        // these entities are not boat passengers, so no vehicle.
        Ok(horizon_world::fluid_box::passenger_interaction_box(
            self.bounds,
            None,
        ))
    }
    fn loaded_chunk(&mut self, x: i32, z: i32) -> Result<Option<()>, Error> {
        Ok(self.world.chunks.contains_key(&(x, z)).then_some(()))
    }
    fn chunk_sections(&mut self, _: ()) -> Result<FluidSections<'_>, Error> {
        let layout = self.world.layout();
        Ok(FluidSections {
            minimum_section_y: layout.min_y() >> 4,
            has_fluid: crate::chunk::every_section(layout),
        })
    }
    fn bounding_box_min_y(&self) -> f64 {
        self.position.y
    }
    fn block_x(&self) -> i32 {
        self.position.x.floor() as i32
    }
    fn eye_y(&mut self) -> Result<f64, Error> {
        Ok(self.eye_y)
    }
    fn block_z(&self) -> i32 {
        self.position.z.floor() as i32
    }
    fn fluid_state(&mut self, p: BlockPos) -> Result<FluidState, Error> {
        Ok(self.fluids.fluid(self.world.block(p.x, p.y, p.z)))
    }
    fn fluid_height(&mut self, f: FluidState, p: BlockPos) -> Result<f32, Error> {
        f.height_at(self, [p.x, p.y, p.z])
    }
    fn camera_height(&mut self, f: FluidState, p: BlockPos) -> Result<f32, Error> {
        f.camera_height_at(self, [p.x, p.y, p.z])
    }
    fn flow(&mut self, f: FluidState, p: BlockPos) -> Result<Vec3, Error> {
        crate::motion::pushing_flow(
            self.context,
            &mut FlowLevel {
                world: self.world,
                fluids: self.fluids,
            },
            f,
            p,
        )
    }
}
impl FluidHeightWorld for EntityFluidWorld<'_> {
    type Error = Error;
    fn fluid(&mut self, p: [i32; 3]) -> Result<FluidState, Error> {
        Ok(self.fluids.fluid(self.world.block(p[0], p[1], p[2])))
    }
    fn sturdy_down(&mut self, p: [i32; 3]) -> Result<bool, Error> {
        let state = self.world.block(p[0], p[1], p[2]);
        Ok(self.fluids.sturdy(state, Direction::Down))
    }
}
/// `FluidState.getFlow` at `pos` as it pushes an entity there: vanilla's vector, then the
/// `fluid_flow` hook. Zero where no fluid flows.
#[allow(dead_code)] // no caller yet; see module header
pub(crate) fn fluid_flow(
    world: &World,
    fluids: &FluidResources,
    context: &LoopContext,
    pos: BlockPos,
) -> Vec3 {
    let state = fluids.fluid(world.block(pos.x, pos.y, pos.z));
    let Ok(flow) =
        crate::motion::pushing_flow(context, &mut FlowLevel { world, fluids }, state, pos);
    flow
}
/// The blocks a current reads, from a loaded world.
struct FlowLevel<'a> {
    world: &'a World,
    fluids: &'a FluidResources,
}
impl FluidFlowWorld for FlowLevel<'_> {
    type Error = Error;
    type Block = BlockStateId;
    fn fluid(&mut self, p: BlockPos) -> Result<FluidState, Error> {
        Ok(self.fluids.fluid(self.world.block(p.x, p.y, p.z)))
    }
    fn block(&mut self, p: BlockPos) -> Result<BlockStateId, Error> {
        Ok(self.world.block(p.x, p.y, p.z))
    }
    fn blocks_fluid_flow(&self, s: BlockStateId) -> bool {
        self.fluids.blocks_flow(s)
    }
    fn is_ice_class(&self, s: BlockStateId) -> bool {
        self.fluids.ice(s)
    }
    fn is_face_sturdy(
        &mut self,
        s: BlockStateId,
        _: BlockPos,
        d: Direction,
    ) -> Result<bool, Error> {
        Ok(self.fluids.sturdy(s, d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::join_seq::Joined;

    fn item_at(x: f64) -> ItemEntity {
        let p = Vec3::new(x, 64.0, 0.5);
        ItemEntity {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id: 1,
            stack: crate::items::ItemStack::new("minecraft:cod", 1),
            thrower: None,
            target: None,
            position: p,
            previous: p,
            velocity: Vec3::ZERO,
            on_ground: false,
            fall_distance: 0.0,
            age: 0,
            pickup_delay: 0,
            bob_offset: 0.0,
            ticks: 0,
            needs_sync: false,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            no_gravity: false,
            vertical_collision: false,
            horizontal_collision: false,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(0),
            ),
        }
    }

    /// Regression: `moved_from` filed an unjoined item into a section
    /// (nonzero `section_order`) when its tick crossed a section
    /// boundary, contradicting the field's "zero before joining"
    /// contract that `set_position` already honoured. Once joined,
    /// crossing a section must still re-file it after existing items.
    #[test]
    fn moved_from_keeps_zero_section_order_until_joined() {
        let mut item = item_at(32.5);
        item.moved_from(Vec3::new(0.5, 64.0, 0.5));
        assert_eq!(item.section_order, 0, "unjoined item must not be filed");

        item.set_join_seq(crate::join_seq::JoinSeq::next());
        let joined_order = item.section_order;
        assert_ne!(joined_order, 0, "joining files the item");

        item.position = Vec3::new(64.5, 64.0, 0.5);
        item.moved_from(Vec3::new(32.5, 64.0, 0.5));
        assert!(
            item.section_order > joined_order,
            "joined item crossing a section is re-filed last"
        );

        let filed = item.section_order;
        item.position = Vec3::new(65.5, 64.0, 0.5);
        item.moved_from(Vec3::new(64.5, 64.0, 0.5));
        assert_eq!(item.section_order, filed, "same-section move keeps order");
    }
}
