//! Collision exclusions (arismoko/horizon#3717): boxes of an entity's own level in which that level's blocks do
//! not stop it, for a mod's portal in a wall. The part of a block's collision shape inside a box
//! is cut away, `Shapes.join(shape, box, ONLY_FIRST)`, as Immersive Portals'
//! `PortalCollisionHandler.processThisSideCollisionShape` does for the portals an entity collides
//! with. Entity colliders and the world border stay as they are.
//!
//! The set is the engine's, kept on the player and never saved; a client and a server each hold
//! their own, and nothing sends one to the other.
//!
//! Wiring, honestly: the only production callers are
//! `horizon-client-lib`'s collision queries, which route their entity
//! resolve / no-collision / in-range-of-ground through the three wrappers below with
//! [`NONE`] — no producer in this tree ever sets boxes (Bedrock has no
//! vanilla one; only a mod's portal would), so the live path is always the
//! empty fast path delegating to `world_movement`. The producer surface
//! (`set`/`clear`/`spares`, [`cut`], [`Excluding`]) is therefore
//! crate-private until an integrator wires a real producer; the non-empty
//! behavior is covered by this file's tests only, not by a live caller.
use crate::{
    block_collision_scan::{BlockCollisionWorld, CollisionBlock, CollisionScanError},
    collision_context::CollisionContext,
    entity_obstruction::EntityIdentity,
    world_movement::{self, CollisionCheckRequest, EntityMovementWorld, MovementRequest},
};
use horizon_core::{
    geometry::{Aabb, Axis, COLLISION_EPSILON, ShapeOp, Vec3, VoxelShape},
    position::{BlockPos, ChunkPos},
};

/// The most boxes a set holds.
#[allow(dead_code)] // producer surface; no live producer yet (see module doc)
pub(crate) const MAX_BOXES: usize = 64;

/// Why a set of boxes was refused. The set held before stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // producer surface; no live producer yet (see module doc)
pub(crate) enum Refused {
    /// More than [`MAX_BOXES`] boxes.
    TooMany,
    /// A coordinate that is NaN or infinite.
    NotFinite,
    /// A box whose minimum is above its maximum on an axis.
    Inverted,
}

/// An entity's collision exclusions: world boxes, none until a mod sets them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollisionExclusions(Vec<Aabb>);

/// The empty set every entity starts with (Bedrock has no vanilla producer:
/// only a mod's portal sets boxes, as upstream), for callers that hold no
/// per-entity set yet. Routing a move through it costs one empty check.
pub static NONE: CollisionExclusions = CollisionExclusions(Vec::new());

impl CollisionExclusions {
    /// Replaces the set with `boxes` (`[min_x, min_y, min_z, max_x, max_y, max_z]` each); an
    /// empty slice clears it. Refused, leaving the set as it was: more than [`MAX_BOXES`] boxes,
    /// then a value that isn't finite, then a minimum above its maximum. Boxes no wider than
    /// [`COLLISION_EPSILON`] on some axis (a flat plane, a line, a point, an epsilon-thin
    /// sliver) are dropped rather than stored: [`cut`] skips them and [`spares`] never fires
    /// for them, so keeping one would only defeat the wrappers' empty fast path and spend a
    /// [`MAX_BOXES`] slot on a box that can do nothing.
    #[allow(dead_code)] // producer surface; no live producer yet (see module doc)
    pub(crate) fn set(&mut self, boxes: &[[f64; 6]]) -> Result<(), Refused> {
        if boxes.len() > MAX_BOXES {
            return Err(Refused::TooMany);
        }
        if boxes.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Refused::NotFinite);
        }
        if boxes.iter().any(|b| (0..3).any(|i| b[i] > b[i + 3])) {
            return Err(Refused::Inverted);
        }
        self.0.clear();
        self.0.extend(
            boxes
                .iter()
                // Inverted boxes were refused above; a width of at most
                // COLLISION_EPSILON on any axis is inert (see above), and
                // a huge box's width overflowing to infinity keeps it.
                .filter(|b| (0..3).all(|i| b[i + 3] - b[i] > COLLISION_EPSILON))
                .map(|b| Aabb::new(Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5]))),
        );
        Ok(())
    }
    /// No boxes any more (a change of level, a respawn).
    #[allow(dead_code)] // producer surface; no live producer yet (see module doc)
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(crate) fn boxes(&self) -> &[Aabb] {
        &self.0
    }
    /// Whether a box shares volume with the block at `p`: that block is no wall to suffocate in
    /// (`Entity.isInWall`, `LocalPlayer.suffocatesAt`).
    #[allow(dead_code)] // producer surface; no live producer yet (see module doc)
    pub(crate) fn spares(&self, p: BlockPos) -> bool {
        spares(&self.0, p)
    }
}

/// Whether any of `boxes` shares volume with the block at `p`: the one
/// sparing rule, shared by [`CollisionExclusions::spares`] and the
/// suffocation answer in [`Excluding`]. The overlap must clear
/// [`COLLISION_EPSILON`] on every axis: a thinner sliver cuts nothing
/// (`VoxelShape::from_box` is empty below it, and the shape join's
/// coordinate merger collapses an overlap of at most it), so it must not
/// spare the whole block from suffocating either.
fn spares(boxes: &[Aabb], p: BlockPos) -> bool {
    let block = Aabb::block(p);
    boxes.iter().any(|b| {
        Axis::ALL.into_iter().all(|a| {
            b.max(a).min(block.max(a)) - b.min(a).max(block.min(a)) > COLLISION_EPSILON
        })
    })
}

/// `inner` contains all of `shape`, faces included (Immersive Portals' `Helper.boxContains`).
fn contains(inner: Aabb, shape: Aabb) -> bool {
    Axis::ALL
        .into_iter()
        .all(|a| inner.min(a) <= shape.min(a) && inner.max(a) >= shape.max(a))
}

/// The collision shape `shape` of the block at `p` (in the block's own coordinates) without its
/// parts inside `boxes`: a box holding the whole shape leaves nothing, one that shares no volume
/// with it leaves it as it is.
pub(crate) fn cut(mut shape: VoxelShape, p: BlockPos, boxes: &[Aabb]) -> VoxelShape {
    if boxes.is_empty() {
        return shape;
    }
    // Cached across boxes and refreshed only when a cut actually changes
    // the shape below: a box that misses, is inert, or whose join fails
    // leaves the shape (and so its bounds) exactly as it was.
    let Some(mut bounds) = shape.bounds() else {
        return shape;
    };
    let corner = Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z)).reverse();
    for b in boxes {
        let local = b.move_by(corner);
        // Reject a miss before measuring widths: both are pure skip
        // conditions, so their order cannot change which boxes reach the
        // join, and a box that misses the shape (a portal opening against
        // every other block scanned) costs the intersection test alone
        // instead of three width subtractions first. Boxes from `set` are
        // never epsilon-thin, so the width check only guards direct
        // callers here.
        if !local.intersects(bounds) {
            continue;
        }
        // No wider than the epsilon on some axis: inert, as in `set` and
        // `spares`. Skipping before `contains` matters for a shape thinner
        // than the epsilon itself, which such a box would otherwise empty
        // whole even though the join could never cut it.
        if Axis::ALL
            .into_iter()
            .any(|a| local.max(a) - local.min(a) <= COLLISION_EPSILON)
        {
            continue;
        }
        if contains(local, bounds) {
            return VoxelShape::empty();
        }
        // Cut by the box's overlap with the shape's bounds, not the box
        // itself: the shape lies inside its bounds, so the difference is
        // the same, but a box reaching far past the block (a portal plane
        // extended to the world edge, coordinates near f64::MAX) no longer
        // hands `from_box`/`join` extents whose widths overflow to
        // infinity and fail, which kept the whole block solid.
        let overlap = Aabb::new(
            Vec3::new(
                local.min(Axis::X).max(bounds.min(Axis::X)),
                local.min(Axis::Y).max(bounds.min(Axis::Y)),
                local.min(Axis::Z).max(bounds.min(Axis::Z)),
            ),
            Vec3::new(
                local.max(Axis::X).min(bounds.max(Axis::X)),
                local.max(Axis::Y).min(bounds.max(Axis::Y)),
                local.max(Axis::Z).min(bounds.max(Axis::Z)),
            ),
        );
        // The join removes something only if the overlap meets one of the
        // shape's greedy boxes by more than the epsilon on every axis, as
        // in `spares`: a thinner meeting (an overlap itself no wider than
        // the epsilon, a touching face, or a wide overlap that reaches a
        // part only in an epsilon sliver past its face) is collapsed by
        // the join's coordinate merger, so joining would only rebuild this
        // same shape through `join`'s optimize pass, under a fresh
        // identity that misses the downstream moved-shape cache. Keep the
        // shape as it is.
        if !shape.boxes().iter().any(|part| {
            part.intersects(overlap)
                && Axis::ALL.into_iter().all(|a| {
                    part.max(a).min(overlap.max(a)) - part.min(a).max(overlap.min(a))
                        > COLLISION_EPSILON
                })
        }) {
            continue;
        }
        // Finite boxes always make a shape; a failed join keeps the block solid.
        if let Ok(rest) =
            VoxelShape::from_box(overlap).and_then(|part| shape.join(&part, ShapeOp::ONLY_FIRST))
        {
            shape = rest;
            let Some(next) = shape.bounds() else {
                return shape;
            };
            bounds = next;
        }
    }
    shape
}

/// A collision world whose block shapes lose their parts inside `boxes`; entity colliders and the
/// border are `world`'s.
pub(crate) struct Excluding<'a, W> {
    pub(crate) world: &'a mut W,
    pub(crate) boxes: &'a [Aabb],
}

impl<W: BlockCollisionWorld> BlockCollisionWorld for Excluding<'_, W> {
    type Error = W::Error;
    type Chunk = W::Chunk;
    fn collision_chunk(&mut self, p: ChunkPos) -> Result<Option<Self::Chunk>, Self::Error> {
        self.world.collision_chunk(p)
    }
    fn collision_block(
        &mut self,
        chunk: Self::Chunk,
        p: BlockPos,
    ) -> Result<CollisionBlock, Self::Error> {
        self.world.collision_block(chunk, p)
    }
    fn is_suffocating(
        &mut self,
        chunk: Self::Chunk,
        block: CollisionBlock,
        p: BlockPos,
    ) -> Result<bool, Self::Error> {
        // A spared block is no wall to suffocate in, even where the box only
        // cuts part of its shape away ([`CollisionExclusions::spares`]).
        if spares(self.boxes, p) {
            return Ok(false);
        }
        self.world.is_suffocating(chunk, block, p)
    }
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        p: BlockPos,
        context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, Self::Error> {
        let shape = self.world.context_shape(block, p, context)?;
        Ok(cut(shape, p, self.boxes))
    }
    fn may_reach_out(&mut self, chunk: Self::Chunk, section_y: i32) -> Result<bool, Self::Error> {
        self.world.may_reach_out(chunk, section_y)
    }
    fn section_is_empty(
        &mut self,
        chunk: Self::Chunk,
        section_y: i32,
    ) -> Result<bool, Self::Error> {
        self.world.section_is_empty(chunk, section_y)
    }
    fn missing_chunks_stay_missing(&self) -> bool {
        self.world.missing_chunks_stay_missing()
    }
}

impl<W: EntityMovementWorld> EntityMovementWorld for Excluding<'_, W> {
    type Error = W::Error;
    fn entity_collisions(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> Result<Vec<VoxelShape>, Self::Error> {
        self.world.entity_collisions(entity, bounds)
    }
    fn movement_border(
        &mut self,
        entity: EntityIdentity,
        bounds: Aabb,
    ) -> Result<Option<VoxelShape>, Self::Error> {
        self.world.movement_border(entity, bounds)
    }
}

/// `Entity.collide` ([`world_movement::resolve_world_movement`]) through `exclusions`. With none,
/// the move costs one empty-slice check more than without them.
pub fn resolve_world_movement<W, E>(
    world: &mut W,
    exclusions: &CollisionExclusions,
    request: MovementRequest<'_>,
) -> Result<Vec3, CollisionScanError<E>>
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    if exclusions.is_empty() {
        return world_movement::resolve_world_movement(world, request);
    }
    let boxes = exclusions.boxes();
    world_movement::resolve_world_movement(&mut Excluding { world, boxes }, request)
}

/// `CollisionGetter.noCollision` ([`world_movement::no_world_collision`]) through `exclusions`,
/// at the same cost.
pub fn no_world_collision<W, E>(
    world: &mut W,
    exclusions: &CollisionExclusions,
    request: CollisionCheckRequest<'_>,
) -> Result<bool, CollisionScanError<E>>
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    if exclusions.is_empty() {
        return world_movement::no_world_collision(world, request);
    }
    let boxes = exclusions.boxes();
    world_movement::no_world_collision(&mut Excluding { world, boxes }, request)
}

/// `ServerPlayerGameMode.isInRangeOfGround`
/// ([`world_movement::in_range_of_ground`]) through `exclusions`: ground a
/// box cuts away does not hold the player up, at the same cost.
pub fn in_range_of_ground<W, E>(world: &mut W, exclusions: &CollisionExclusions, bounds: Aabb) -> bool
where
    W: BlockCollisionWorld<Error = E> + EntityMovementWorld<Error = E>,
{
    if exclusions.is_empty() {
        return world_movement::in_range_of_ground(world, bounds);
    }
    let boxes = exclusions.boxes();
    world_movement::in_range_of_ground(&mut Excluding { world, boxes }, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{block_collision_scan::BlockCollisionScan, registry::BlockStateId};
    use std::convert::Infallible;

    /// Air, but a wall of stone one block thick at x = 2 from y = 64 up.
    struct Wall;
    impl BlockCollisionWorld for Wall {
        type Error = Infallible;
        type Chunk = ();
        fn collision_chunk(&mut self, _: ChunkPos) -> Result<Option<()>, Infallible> {
            Ok(Some(()))
        }
        fn collision_block(&mut self, _: (), p: BlockPos) -> Result<CollisionBlock, Infallible> {
            Ok(CollisionBlock {
                state: BlockStateId(1),
                large_collision_shape: false,
                moving_piston: false,
                empty_shape: p.x != 2 || p.y < 64,
            })
        }
        fn is_suffocating(
            &mut self,
            _: (),
            _: CollisionBlock,
            _: BlockPos,
        ) -> Result<bool, Infallible> {
            Ok(true)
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
    impl EntityMovementWorld for Wall {
        type Error = Infallible;
        fn entity_collisions(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Vec<VoxelShape>, Infallible> {
            Ok(Vec::new())
        }
        fn movement_border(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Option<VoxelShape>, Infallible> {
            Ok(None)
        }
    }

    fn set(boxes: &[[f64; 6]]) -> CollisionExclusions {
        let mut set = CollisionExclusions::default();
        set.set(boxes).unwrap();
        set
    }

    /// How far a player's box (0.6 wide, 1.8 tall, its east face at x = 1) gets when it walks
    /// 2 blocks east at the wall.
    fn walk_east(exclusions: &CollisionExclusions) -> f64 {
        let bounds = Aabb::new(Vec3::new(0.4, 64.0, 0.2), Vec3::new(1.0, 65.8, 0.8));
        resolve_world_movement(
            &mut Wall,
            exclusions,
            MovementRequest {
                entity: EntityIdentity(0),
                context: CollisionContext::position(64.0),
                bounds,
                movement: Vec3::new(2.0, 0.0, 0.0),
                max_step: 0.6,
                on_ground: true,
                candidate_budget: 1_000_000,
            },
        )
        .unwrap()
        .x
    }

    #[test]
    fn an_excluded_box_lets_the_entity_through_the_wall() {
        // A portal's opening, 1 wide and 2 tall, through the wall.
        assert_eq!(walk_east(&set(&[[2.0, 64.0, 0.0, 3.0, 66.0, 1.0]])), 2.0);
        // Half the wall's depth: the block's back half still stops it.
        assert_eq!(walk_east(&set(&[[2.0, 64.0, 0.0, 2.5, 66.0, 1.0]])), 1.5);
        // The same front half cut by a box reaching to the finite edge on
        // every other side: only its overlap with the block may reach the
        // shape join, whose widths would otherwise overflow.
        assert_eq!(
            walk_east(&set(&[[-1.0e308, -1.0e308, -1.0e308, 2.5, 1.0e308, 1.0e308]])),
            1.5
        );
    }

    #[test]
    fn the_wired_empty_set_is_none_and_delegates_unchanged() {
        // The only set production ever passes today: empty, so every
        // wrapper takes the fast path into `world_movement` untouched.
        assert!(NONE.is_empty());
        assert_eq!(NONE, CollisionExclusions::default());
        assert_eq!(walk_east(&NONE), 1.0);
        let inside = Aabb::new(Vec3::new(2.2, 64.0, 0.2), Vec3::new(2.8, 65.8, 0.8));
        assert!(!no_world_collision(
            &mut Wall,
            &NONE,
            CollisionCheckRequest {
                entity: EntityIdentity(0),
                context: CollisionContext::position(64.0),
                bounds: inside,
                candidate_budget: 1_000_000,
            },
        )
        .unwrap());
        let body = Aabb::new(Vec3::new(0.4, 64.0, 0.2), Vec3::new(1.0, 65.8, 0.8));
        assert!(in_range_of_ground(&mut Floor, &NONE, body));
        assert!(!NONE.spares(BlockPos::new(2, 64, 0)));
    }

    #[test]
    fn a_zero_volume_box_spares_and_cuts_nothing() {
        // A flat plane, a line and a point strictly inside the wall block:
        // they intersect it but share no volume with it.
        for flat in [
            [2.0, 64.5, 0.0, 3.0, 64.5, 1.0],
            [2.5, 64.5, 0.0, 2.5, 64.5, 1.0],
            [2.5, 64.5, 0.5, 2.5, 64.5, 0.5],
        ] {
            let exclusions = set(&[flat]);
            assert!(!exclusions.spares(BlockPos::new(2, 64, 0)));
            assert_eq!(walk_east(&exclusions), 1.0);
        }
    }

    #[test]
    fn inert_boxes_are_dropped_so_the_set_stays_empty() {
        // A flat plane, a line, a point and an epsilon-thin sliver cut and
        // spare nothing, so storing them must not defeat the wrappers'
        // empty fast path.
        let flat_only = set(&[
            [2.0, 64.5, 0.0, 3.0, 64.5, 1.0],
            [2.5, 64.5, 0.0, 2.5, 64.5, 1.0],
            [2.5, 64.5, 0.5, 2.5, 64.5, 0.5],
            [2.5, 64.0, 0.0, 2.50000005, 66.0, 1.0],
        ]);
        assert!(flat_only.is_empty());
        assert_eq!(flat_only.boxes().len(), 0);
        assert_eq!(flat_only, CollisionExclusions::default());
        assert_eq!(walk_east(&flat_only), 1.0);
        // Beside a real opening, only the opening is kept, and it still works.
        let mixed = set(&[
            [2.0, 64.5, 0.0, 3.0, 64.5, 1.0],
            [2.0, 64.0, 0.0, 3.0, 66.0, 1.0],
        ]);
        assert_eq!(mixed.boxes().len(), 1);
        assert_eq!(walk_east(&mixed), 2.0);
    }

    #[test]
    fn a_sliver_thinner_than_the_collision_epsilon_spares_and_cuts_nothing() {
        // Overlaps the wall block by 5e-8 in x, below COLLISION_EPSILON
        // (1e-7): the shape join cuts nothing for it, so it must not spare
        // the block from suffocating either.
        let sliver = set(&[[1.0, 64.0, 0.0, 2.00000005, 66.0, 1.0]]);
        // The box itself is ~1 wide (it covers the block at x = 1 whole);
        // only its overlap with the wall block is the sliver, so `set`
        // keeps it and it still spares the block it really covers.
        assert!(!sliver.is_empty());
        assert!(sliver.spares(BlockPos::new(1, 64, 0)));
        assert!(!sliver.spares(BlockPos::new(2, 64, 0)));
        assert_eq!(walk_east(&sliver), 1.0);
        // The same thin box wholly inside the block spares nothing either.
        let thin = set(&[[2.5, 64.0, 0.0, 2.50000005, 66.0, 1.0]]);
        assert!(thin.is_empty());
        assert!(!thin.spares(BlockPos::new(2, 64, 0)));
        assert_eq!(walk_east(&thin), 1.0);
        // Just past the epsilon the overlap is a real cut, and spares.
        let past = set(&[[1.0, 64.0, 0.0, 2.0000002, 66.0, 1.0]]);
        assert!(!past.is_empty());
        assert!(past.spares(BlockPos::new(2, 64, 0)));
    }

    #[test]
    fn an_epsilon_thin_box_does_not_empty_a_thinner_shape() {
        // A shape thinner than COLLISION_EPSILON, wholly inside a box that
        // is itself no wider than the epsilon: the box is inert (it spares
        // nothing), so `cut` must not take the contains shortcut and empty
        // the shape the join could never cut.
        let shape = VoxelShape::from_grid(
            [vec![0.5, 0.50000005], vec![0.0, 1.0], vec![0.0, 1.0]],
            &[true],
        )
        .unwrap();
        let bounds = shape.bounds();
        let thin = Aabb::new(
            Vec3::new(2.5, 64.0, 0.0),
            Vec3::new(2.50000006, 66.0, 1.0),
        );
        assert_eq!(cut(shape, BlockPos::new(2, 64, 0), &[thin]).bounds(), bounds);
    }

    #[test]
    fn cut_skips_misses_and_thin_boxes_and_applies_the_rest_in_order() {
        let p = BlockPos::new(2, 64, 0);
        // Misses the block whole, and a thin box that misses it too: both
        // are skipped, in whichever order the checks run.
        let far = Aabb::new(Vec3::new(10.0, 64.0, 0.0), Vec3::new(11.0, 66.0, 1.0));
        let far_thin = Aabb::new(
            Vec3::new(10.5, 64.0, 0.0),
            Vec3::new(10.50000005, 66.0, 1.0),
        );
        // Epsilon-thin but inside the block: inert, as in `set`.
        let thin = Aabb::new(
            Vec3::new(2.5, 64.0, 0.0),
            Vec3::new(2.50000005, 66.0, 1.0),
        );
        // The block's east half, then the z half of what remains: the
        // second cut must see the bounds the first one left behind.
        let east_half = Aabb::new(Vec3::new(2.5, 64.0, 0.0), Vec3::new(3.0, 66.0, 1.0));
        let z_half = Aabb::new(Vec3::new(2.0, 64.0, 0.5), Vec3::new(2.5, 66.0, 1.0));
        let rest = cut(
            VoxelShape::block(),
            p,
            &[far, far_thin, thin, east_half, z_half],
        );
        assert_eq!(
            rest.bounds(),
            Some(Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.5, 1.0, 0.5)))
        );
        // A box covering only what the first cut left empties the shape,
        // and later boxes are never reached.
        let west_half = Aabb::new(Vec3::new(2.0, 64.0, 0.0), Vec3::new(2.5, 66.0, 1.0));
        assert_eq!(
            cut(VoxelShape::block(), p, &[east_half, west_half, far]).bounds(),
            None
        );
        // No boxes, and an already-empty shape, pass through untouched.
        assert_eq!(
            cut(VoxelShape::block(), p, &[]).bounds(),
            VoxelShape::block().bounds()
        );
        assert_eq!(cut(VoxelShape::empty(), p, &[east_half]).bounds(), None);
    }

    #[test]
    fn a_cut_that_removes_nothing_keeps_the_shape_itself() {
        // A stair: a bottom slab and the west half above it, so its bounds
        // are the whole block but the east-top corner is empty.
        let stair = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0)))
            .unwrap()
            .join(
                &VoxelShape::from_box(Aabb::new(
                    Vec3::new(0.0, 0.5, 0.0),
                    Vec3::new(0.5, 1.0, 1.0),
                ))
                .unwrap(),
                ShapeOp::OR,
            )
            .unwrap();
        let p = BlockPos::new(2, 64, 0);
        // A box filling only the empty corner, touching both slabs' faces:
        // it meets the bounds but no part of the shape, so the shape must
        // come back itself, not an optimized rebuild under a new identity.
        let corner = Aabb::new(Vec3::new(2.5, 64.5, 0.0), Vec3::new(3.0, 65.0, 1.0));
        assert!(cut(stair.clone(), p, &[corner]).same_identity(&stair));
        // A box overlapping the bottom slab by a 5e-8 sliver, below
        // COLLISION_EPSILON: `from_box` makes that part empty, so this too
        // removes nothing and keeps the shape itself.
        let sliver = Aabb::new(Vec3::new(2.99999995, 64.0, 0.0), Vec3::new(4.0, 64.5, 1.0));
        assert!(cut(stair.clone(), p, &[sliver]).same_identity(&stair));
        // A wide box over the empty corner that reaches the bottom slab
        // only in a 5e-8 sliver past its top face (and merely touches the
        // west-top half's face): the overlap itself is wide, but its
        // meeting with every part is at most the epsilon on some axis, so
        // this too removes nothing and keeps the shape itself.
        let grazing = Aabb::new(
            Vec3::new(2.5, 64.49999995, 0.0),
            Vec3::new(3.0, 65.0, 1.0),
        );
        assert!(cut(stair.clone(), p, &[grazing]).same_identity(&stair));
        // The mirror box over the west-top half really cuts: only the
        // bottom slab remains.
        let west_top = Aabb::new(Vec3::new(2.0, 64.5, 0.0), Vec3::new(2.5, 65.0, 1.0));
        assert_eq!(
            cut(stair, p, &[west_top]).bounds(),
            Some(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0)))
        );
    }

    #[test]
    fn outside_its_boxes_the_entity_collides() {
        assert_eq!(walk_east(&CollisionExclusions::default()), 1.0);
        // An opening beside the body's column, and one only as high as its legs.
        assert_eq!(walk_east(&set(&[[2.0, 64.0, 3.0, 3.0, 66.0, 4.0]])), 1.0);
        assert_eq!(walk_east(&set(&[[2.0, 64.0, 0.0, 3.0, 65.0, 1.0]])), 1.0);
    }

    #[test]
    fn a_refused_set_keeps_the_one_before() {
        let opening = [[2.0, 64.0, 0.0, 3.0, 66.0, 1.0]];
        let mut exclusions = set(&opening);
        let too_many = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]; 65];
        for (boxes, why) in [
            (&too_many[..], Refused::TooMany),
            (
                &[[0.0, 0.0, 0.0, f64::NAN, 1.0, 1.0]][..],
                Refused::NotFinite,
            ),
            (
                &[[0.0, f64::INFINITY, 0.0, 1.0, 1.0, 1.0]][..],
                Refused::NotFinite,
            ),
            (&[[0.0, 2.0, 0.0, 1.0, 1.0, 1.0]][..], Refused::Inverted),
        ] {
            assert_eq!(exclusions.set(boxes), Err(why));
            assert_eq!(exclusions, set(&opening));
        }
        assert_eq!(exclusions.set(&too_many[..64]), Ok(()));
        assert_eq!(exclusions.boxes().len(), 64);
        assert_eq!(exclusions.set(&[]), Ok(()));
        assert_eq!(walk_east(&exclusions), 1.0);
    }

    #[test]
    fn no_collision_reads_the_exclusions_too() {
        let inside = Aabb::new(Vec3::new(2.2, 64.0, 0.2), Vec3::new(2.8, 65.8, 0.8));
        let check = |exclusions: &CollisionExclusions| {
            no_world_collision(
                &mut Wall,
                exclusions,
                CollisionCheckRequest {
                    entity: EntityIdentity(0),
                    context: CollisionContext::position(64.0),
                    bounds: inside,
                    candidate_budget: 1_000_000,
                },
            )
            .unwrap()
        };
        assert!(!check(&CollisionExclusions::default()));
        assert!(check(&set(&[[2.0, 64.0, 0.0, 3.0, 66.0, 1.0]])));
        let opening = set(&[[2.0, 64.0, 0.0, 3.0, 66.0, 1.0]]);
        assert!(opening.spares(BlockPos::new(2, 65, 0)));
        assert!(!opening.spares(BlockPos::new(2, 66, 0)));
    }

    #[test]
    fn a_partly_cut_block_does_not_suffocate_through_excluding() {
        // The body sits in the wall's uncut back half; the box still spares
        // the whole block, so a suffocating-only scan finds nothing.
        let body = Aabb::new(Vec3::new(2.6, 64.0, 0.2), Vec3::new(2.9, 65.8, 0.8));
        let suffocating = |exclusions: &CollisionExclusions| {
            BlockCollisionScan::any_collision(
                &mut Excluding {
                    world: &mut Wall,
                    boxes: exclusions.boxes(),
                },
                CollisionContext::position(64.0),
                body,
                true,
                1_000_000,
            )
            .unwrap()
        };
        assert!(suffocating(&CollisionExclusions::default()));
        assert!(!suffocating(&set(&[[2.0, 64.0, 0.0, 2.5, 66.0, 1.0]])));
        // A box that only touches the block's face spares nothing.
        assert!(suffocating(&set(&[[1.0, 64.0, 0.0, 2.0, 66.0, 1.0]])));
    }

    /// Stone below y = 64, air above.
    struct Floor;
    impl BlockCollisionWorld for Floor {
        type Error = Infallible;
        type Chunk = ();
        fn collision_chunk(&mut self, _: ChunkPos) -> Result<Option<()>, Infallible> {
            Ok(Some(()))
        }
        fn collision_block(&mut self, _: (), p: BlockPos) -> Result<CollisionBlock, Infallible> {
            Ok(CollisionBlock {
                state: BlockStateId(1),
                large_collision_shape: false,
                moving_piston: false,
                empty_shape: p.y >= 64,
            })
        }
        fn is_suffocating(
            &mut self,
            _: (),
            _: CollisionBlock,
            _: BlockPos,
        ) -> Result<bool, Infallible> {
            Ok(true)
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
    impl EntityMovementWorld for Floor {
        type Error = Infallible;
        fn entity_collisions(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Vec<VoxelShape>, Infallible> {
            Ok(Vec::new())
        }
        fn movement_border(
            &mut self,
            _: EntityIdentity,
            _: Aabb,
        ) -> Result<Option<VoxelShape>, Infallible> {
            Ok(None)
        }
    }

    #[test]
    fn cut_away_ground_is_not_in_range_and_clear_restores_it() {
        let body = Aabb::new(Vec3::new(0.4, 64.0, 0.2), Vec3::new(1.0, 65.8, 0.8));
        assert!(in_range_of_ground(
            &mut Floor,
            &CollisionExclusions::default(),
            body
        ));
        let mut exclusions = set(&[[0.0, 63.0, 0.0, 1.0, 64.0, 1.0]]);
        assert!(!in_range_of_ground(&mut Floor, &exclusions, body));
        exclusions.clear();
        assert!(exclusions.is_empty());
        assert!(in_range_of_ground(&mut Floor, &exclusions, body));
        // A degenerate (zero-volume) box cuts nothing.
        let flat = set(&[[0.0, 63.5, 0.0, 1.0, 63.5, 1.0]]);
        assert!(in_range_of_ground(&mut Floor, &flat, body));
        assert!(!flat.spares(BlockPos::new(0, 63, 0)));
    }
}
