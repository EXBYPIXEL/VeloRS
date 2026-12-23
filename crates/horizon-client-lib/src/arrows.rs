//! Arrow records and scene queries gameplay names (adapted from upstream
//! `horizon-client/src/arrows.rs`; see PROVENANCE.md). The arrow tick
//! itself stays upstream; the Bedrock server owns projectile ticking in
//! `src/`.
use crate::blocks::BlockFacts;
use crate::collisions::SceneCollisions;
use crate::motion::FluidResources;
use crate::world::World;
use horizon_client_core::who::Who;
use horizon_core::geometry::{Aabb, Vec3, VoxelShape, sweep_intersected_blocks};
use horizon_core::position::BlockPos;
use horizon_world::block_collision::BlockCollisionRegistry;
use horizon_world::registry::BlockStateId;

/// `EntityType.ARROW` (and tipped/spectral arrows): 0.5 x 0.5, eyes at 0.13.
pub const WIDTH: f32 = 0.5;
pub const HEIGHT: f32 = 0.5;

/// The mod hooks a mob-owned arrow asks (upstream `mobs::MobHooks`); opaque
/// here, no mod host answers them.
pub trait MobHooks {}

/// `AbstractArrow.Pickup`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pickup {
    #[default]
    Disallowed,
    Allowed,
    CreativeOnly,
}
impl Pickup {
    /// The saved `pickup` byte (`LEGACY_CODEC`: the ordinal, out of range is
    /// DISALLOWED).
    pub fn from_byte(b: i64) -> Self {
        match b {
            1 => Self::Allowed,
            2 => Self::CreativeOnly,
            _ => Self::Disallowed,
        }
    }
    pub fn byte(self) -> i8 {
        self as i8
    }
}
/// The blocks, fluids and weather an arrow flies through.
pub struct ArrowScene<'a, 'r> {
    pub world: &'a World,
    pub registry: &'a horizon_world::registry::BlockRegistry,
    pub facts: &'a BlockFacts,
    pub collision: &'a BlockCollisionRegistry<'r>,
    pub fluids: &'a FluidResources,
    /// The loop context of the side that ticks the arrow, for the movement hooks.
    pub loop_context: &'a horizon_world::native_load_context::LoopContext,
    /// `Level.isRainingAt`.
    pub raining: &'a dyn Fn(BlockPos) -> bool,
    /// The `mob_griefing` and `tnt_explodes` game rules.
    pub mob_griefing: bool,
    pub tnt_explodes: bool,
    /// The mod hooks a mob-owned arrow asks (`MobWorld::mob_hooks`).
    pub mob_hooks: Option<&'a dyn MobHooks>,
    pub owners: &'a dyn OwnerLookup,
    /// `AbstractArrow.canHitEntity`'s `Player.canHarmPlayer` rule.
    pub can_harm_player: &'a dyn CanHarmPlayer,
    /// The world border's [minX, minZ, maxX, maxZ], which stops the arrow's
    /// ray (`clipIncludingBorder`); None: no border.
    pub border: Option<[f64; 4]>,
}
/// `EntityReference.getEntity` for an owner the arrow only knows by UUID.
pub trait OwnerLookup {
    /// A loaded entity other than a player has this UUID.
    fn non_player_entity(&self, uuid: [i32; 4]) -> bool;
}
impl OwnerLookup for () {
    fn non_player_entity(&self, _: [i32; 4]) -> bool {
        false
    }
}
/// `AbstractArrow.canHitEntity`'s `Player.canHarmPlayer`: whether an arrow
/// whose owner and target are both players may strike `who`. Every other
/// owner/target pair is allowed. `()` allows everyone, as a world with no
/// teams does.
pub trait CanHarmPlayer {
    fn can_harm_player(&self, owner: Option<Who>, who: Who) -> bool;
}
impl CanHarmPlayer for () {
    fn can_harm_player(&self, _: Option<Who>, _: Who) -> bool {
        true
    }
}
impl ArrowScene<'_, '_> {
    pub fn block(&self, p: BlockPos) -> BlockStateId {
        self.world.block(p.x, p.y, p.z)
    }
    fn is_air(&self, state: BlockStateId) -> bool {
        self.facts.is_air(state)
    }
    /// The check that opens `AbstractArrow.tick`: `at` lies inside one of the
    /// collision boxes of the block it is in.
    pub fn inside_collision(&self, at: Vec3) -> bool {
        let p = BlockPos::containing(at);
        let state = self.block(p);
        let origin = Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z));
        !self.is_air(state)
            && self
                .collision_shape(state, p)
                .is_some_and(|s| s.boxes().iter().any(|b| b.move_by(origin).contains(at)))
    }
    /// `BlockState.getCollisionShape(level, pos)` (an empty collision context).
    fn collision_shape(&self, state: BlockStateId, p: BlockPos) -> Option<VoxelShape> {
        let mut scene = SceneCollisions {
            world: self.world,
            binding: self.collision,
            subject: None,
            exclusions: &horizon_world::collision_exclusions::NONE,
        };
        self.collision
            .collision_shape(&mut scene, state, [p.x, p.y, p.z])
            .ok()
    }
    /// [`Self::collision_shape`]'s boxes, copied out.
    #[allow(dead_code)]
    fn collision_boxes(&self, state: BlockStateId, p: BlockPos) -> Vec<Aabb> {
        self.collision_shape(state, p)
            .map(|s| s.boxes().to_vec())
            .unwrap_or_default()
    }
    #[allow(dead_code)]
    fn property(&self, state: BlockStateId, name: &str) -> Option<&str> {
        self.registry
            .state(state)?
            .properties
            .get(name)
            .map(String::as_str)
    }
    /// `ClipContext.Block.COLLIDER` with `Fluid.NONE`: the first block hit.
    #[allow(dead_code)]
    fn clip(
        &self,
        from: Vec3,
        to: Vec3,
        ignored: Option<BlockPos>,
    ) -> Option<(Vec3, BlockPos, [i32; 3])> {
        let mut scene = SceneCollisions {
            world: self.world,
            binding: self.collision,
            subject: None,
            exclusions: &horizon_world::collision_exclusions::NONE,
        };
        // CollisionContext.of(arrow): scaffolding is open from below.
        let context = horizon_world::collision_context::CollisionContext::position(from.y);
        let hit = horizon_core::geometry::traverse_blocks(from, to, 1024, |p: BlockPos| {
            if Some(p) == ignored {
                return None;
            }
            let state = self.block(p);
            if self.is_air(state) {
                return None;
            }
            let shape = self
                .collision
                .collision_shape_with_context(&mut scene, state, p, &context)
                .ok()?;
            shape.clip(from, to, p)
        });
        let hit = hit.ok().flatten()?;
        Some((hit.location, hit.block, hit.direction.normal()))
    }
    /// The arrow's clip with the world border (`CollisionGetter.clipIncludingBorder`
    /// over [`Self::clip`]): the block hit, or the stop on the border, and
    /// whether it is the border's (`BlockHitResult.isWorldBorderHit`).
    #[allow(dead_code)]
    fn clip_including_border(
        &self,
        from: Vec3,
        to: Vec3,
        ignored: Option<BlockPos>,
    ) -> (Option<(Vec3, BlockPos, [i32; 3])>, bool) {
        let hit = self.clip(from, to, ignored);
        let end = hit.map_or(to, |h| h.0);
        match self
            .border
            .and_then(|bounds| crate::projectiles::border_stop(from, end, bounds))
        {
            Some(stop) => (Some((stop.at, stop.block, stop.face.normal())), true),
            None => (hit, false),
        }
    }
    /// `CollisionGetter.noCollision(null, box)` over blocks: no block within
    /// the box and the one-block ring around it (a fence or a wall reaches
    /// above its cell) has a collision box that meets `b`. The answer does not
    /// depend on the order the blocks are asked in, so the blocks the box
    /// itself reaches go first: a stuck arrow or trident asks this every tick
    /// (`shouldFall`), and the block it is stuck in, which answers it, is one
    /// of those few instead of the last of the 27.
    pub fn no_block_collision(&self, b: Aabb) -> bool {
        let (lo, hi) = (b.min_position(), b.max_position());
        let inner = [lo.x, lo.y, lo.z].map(|v| v.floor() as i32);
        let inner_hi = [hi.x, hi.y, hi.z].map(|v| v.floor() as i32);
        let meets = |x: i32, y: i32, z: i32| {
            let p = BlockPos::new(x, y, z);
            let state = self.block(p);
            if self.is_air(state) {
                return false;
            }
            let origin = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
            self.collision_shape(state, p)
                .is_some_and(|s| s.boxes().iter().any(|c| c.move_by(origin).intersects(b)))
        };
        let within = |v: i32, axis: usize| (inner[axis]..=inner_hi[axis]).contains(&v);
        for x in inner[0]..=inner_hi[0] {
            for y in inner[1]..=inner_hi[1] {
                for z in inner[2]..=inner_hi[2] {
                    if meets(x, y, z) {
                        return false;
                    }
                }
            }
        }
        let (ring, ring_hi) = ring_bounds(inner, inner_hi);
        for x in ring[0]..=ring_hi[0] {
            for y in ring[1]..=ring_hi[1] {
                for z in ring[2]..=ring_hi[2] {
                    if within(x, 0) && within(y, 1) && within(z, 2) {
                        continue;
                    }
                    if meets(x, y, z) {
                        return false;
                    }
                }
            }
        }
        true
    }
}
/// `AbstractArrow.onHitBlock`'s back-off: vanilla scales `(double) 0.05f` by
/// `Math.signum` per axis, whose value at zero is zero (not Rust's -1.0).
pub fn back_off(location: Vec3, movement: Vec3) -> Vec3 {
    fn signum(v: f64) -> f64 {
        if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            0.0
        }
    }
    let offset = f64::from(0.05f32);
    Vec3::new(
        location.x - signum(movement.x) * offset,
        location.y - signum(movement.y) * offset,
        location.z - signum(movement.z) * offset,
    )
}
fn bounds(at: Vec3) -> Aabb {
    // EntityDimensions.makeBoundingBox: half the float width.
    let w = f64::from(WIDTH / 2.0);
    Aabb::new(
        Vec3::new(at.x - w, at.y, at.z - w),
        Vec3::new(at.x + w, at.y + f64::from(HEIGHT), at.z + w),
    )
}
/// The bounding box of an arrow, or a thrown trident, at `at`.
pub fn arrow_bounds(at: Vec3) -> Aabb {
    bounds(at)
}
/// The blocks an arrow that moved from `from` to `to` was inside
/// (`Entity.checkInsideBlocks`: the sweep of its box, 16 steps at most), for
/// the blocks that react to it (`entityInside`).
pub fn blocks_inside(from: Vec3, to: Vec3) -> Vec<BlockPos> {
    let deflated = bounds(to).deflate(Vec3::new(
        f64::from(1.0e-5f32),
        f64::from(1.0e-5f32),
        f64::from(1.0e-5f32),
    ));
    let mut inside = Vec::new();
    let _ = sweep_intersected_blocks(from, to, deflated, 1_000_000, |p, iteration| {
        if iteration >= 16 {
            return false;
        }
        inside.push(p);
        true
    });
    inside
}
/// `Projectile.lerpRotation`: a fifth of the way from `old` toward `new`,
/// the short way round, keeping `old`'s whole-turn offset (the result is
/// not normalised into [-180, 180)). Vanilla walks `old` by 360 until the
/// difference lands in [-180, 180); that walk never ends when the
/// difference is huge or non-finite — past ~2^32 the f32 spacing exceeds
/// 360, so the step changes nothing, and an infinite difference stays
/// infinite — hanging the tick on a corrupt loaded rotation. Wrapping the
/// difference by whole turns in one step lands on the same
/// direction-equivalent angle the walk reaches, in O(1); a difference
/// already in range keeps the exact vanilla arithmetic.
pub fn lerp_rotation(old: f32, new: f32) -> f32 {
    let diff = new - old;
    if (-180.0..180.0).contains(&diff) {
        return old + 0.2 * diff;
    }
    let wrapped = (diff + 180.0).rem_euclid(360.0) - 180.0;
    // The whole-turn-shifted `old` the walk would end on, plus a fifth of
    // the wrapped difference. A non-finite difference wraps to NaN rather
    // than hanging; recovering from it stays the caller's policy.
    new - wrapped + 0.2 * wrapped
}
/// `(float)(Mth.atan2(y, x) * 180.0F / (float)Math.PI)`: compiled as one
/// multiplication by the folded float constant.
#[allow(dead_code)]
fn degrees(y: f64, x: f64) -> f32 {
    horizon_core::geometry::trig::atan2_degrees(y, x)
}
#[allow(dead_code)]
fn signum(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}
/// The one-block ring around `inner..=inner_hi` that
/// [`ArrowScene::no_block_collision`] also scans. Saturating: the inner
/// bounds come from a saturating `f64 as i32` cast, so a box past the
/// `i32` coordinate range lands exactly on `i32::MIN`/`i32::MAX`, where a
/// plain `- 1`/`+ 1` panics in debug builds and wraps in release builds
/// (skipping the ring scan entirely). No block exists past those bounds,
/// so clamping the ring to them loses nothing.
fn ring_bounds(inner: [i32; 3], inner_hi: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    (
        inner.map(|v| v.saturating_sub(1)),
        inner_hi.map(|v| v.saturating_add(1)),
    )
}

#[cfg(test)]
mod tests {
    use super::{lerp_rotation, ring_bounds};

    #[test]
    fn lerp_rotation_keeps_vanilla_short_way_and_whole_turns() {
        // In range: a fifth of the way, exactly as vanilla.
        assert_eq!(lerp_rotation(0.0, 90.0), 18.0);
        // Across the seam the short way, keeping the whole-turn offset:
        // vanilla walks 170 down to -190, then a fifth of the 20 left.
        assert_eq!(lerp_rotation(170.0, -170.0), -186.0);
        // The [-180, 180) boundary asymmetry vanilla has.
        assert_eq!(lerp_rotation(0.0, -180.0), -36.0);
        assert_eq!(lerp_rotation(0.0, 180.0), 324.0);
        // Accumulated whole turns keep the vanilla result: 3960 is
        // direction 0, and a target 1000 turns out stays 1000 turns out.
        assert_eq!(lerp_rotation(3960.0, 90.0), 18.0);
        assert_eq!(lerp_rotation(0.0, 360_090.0), 360_018.0);
    }

    #[test]
    fn lerp_rotation_huge_or_non_finite_difference_terminates() {
        // A corrupt huge rotation used to hang the tick: vanilla's
        // 360-at-a-time walk changes nothing once the f32 spacing
        // exceeds 360. It now wraps by whole turns and lands finite,
        // near the target's direction.
        let landed = lerp_rotation(1.0e30, 90.0);
        assert!(landed.is_finite() && landed.abs() <= 360.0, "{landed}");
        assert_eq!(lerp_rotation(0.0, 1.0e30), 1.0e30);
        // A non-finite difference also walked forever; it now ends as
        // NaN for the caller to recover from.
        assert!(lerp_rotation(f32::INFINITY, 90.0).is_nan());
        assert!(lerp_rotation(0.0, f32::INFINITY).is_nan());
    }

    #[test]
    fn ring_bounds_expand_by_one_block() {
        assert_eq!(ring_bounds([2, -3, 0], [4, -1, 0]), ([1, -4, -1], [5, 0, 1]));
    }

    #[test]
    fn ring_bounds_saturate_at_coordinate_extremes() {
        // A box beyond the i32 coordinate range saturates its inner bounds
        // to MIN/MAX; the ring must clamp there instead of overflowing.
        assert_eq!(
            ring_bounds([i32::MIN, 0, i32::MIN], [i32::MIN, 0, i32::MAX]),
            ([i32::MIN, -1, i32::MIN], [i32::MIN + 1, 1, i32::MAX])
        );
    }
}
