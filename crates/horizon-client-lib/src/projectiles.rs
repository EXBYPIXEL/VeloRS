//! Projectile helpers gameplay names (adapted from upstream
//! `horizon-client/src/projectiles.rs`; see PROVENANCE.md). The projectile
//! tick itself stays upstream; the Bedrock server owns projectile ticking
//! in `src/`.
use horizon_client_core::who::Who;
use horizon_core::geometry::{Aabb, Direction, Vec3};
use horizon_core::position::BlockPos;
use horizon_core::random::RandomSource;

/// A projectile's `Entity.random`. Two projectiles are equal whatever their
/// randoms, as with `ArrowState`: the state is not part of what they are.
#[derive(Clone, Debug)]
pub struct OwnRandom(pub horizon_core::random::EntityRandom);

impl PartialEq for OwnRandom {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// `RandomSource.create()` for a new entity's random: `seedUniquifier ^
/// nanoTime`, shared with the other entity constructors. Draws nothing from
/// any level random.
pub fn unique_random(_position: Vec3) -> horizon_core::random::EntityRandom {
    horizon_core::random::EntityRandom::own(crate::random_source::entity())
}

/// `ProjectileDeflection`: how a projectile's movement turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// `REVERSE`: one float from the projectile's random, then backwards at `-power / 2`.
    Reverse,
    /// `AIM_DEFLECT` along the deflecting entity's look, or `MOMENTUM_DEFLECT`
    /// along its normalized known speed. None (no deflecting entity) changes
    /// nothing.
    Direction(Option<Vec3>),
}

impl Turn {
    /// The new movement, and the degrees `REVERSE` adds to the yaw. None when
    /// the turn changes nothing. Only `REVERSE` draws from `random`.
    pub fn apply(
        self,
        velocity: Vec3,
        power: [f64; 3],
        random: &mut impl RandomSource,
    ) -> Option<(Vec3, f32)> {
        match self {
            Turn::Reverse => {
                let rotation = 170.0 + random.next_float() * 20.0;
                let v = velocity;
                Some((
                    Vec3::new(
                        v.x * (-power[0] * 0.5),
                        v.y * (-power[1] * 0.5),
                        v.z * (-power[2] * 0.5),
                    ),
                    rotation,
                ))
            }
            Turn::Direction(dir) => dir.map(|d| {
                (
                    Vec3::new(d.x * power[0], d.y * power[1], d.z * power[2]),
                    0.0,
                )
            }),
        }
    }
}

/// A new owner as a projectile stores it: who, UUID and the guest's connection.
pub type OwnerFields = (Option<Who>, Option<[i32; 4]>, Option<u32>);

/// `AbstractArrow.startFalling`'s per-axis random velocity damping.
pub fn start_falling_velocity(
    velocity: Vec3,
    random: &mut horizon_core::random::EntityRandom,
) -> Vec3 {
    let x = f64::from(random.next_float() * 0.2);
    let y = f64::from(random.next_float() * 0.2);
    let z = f64::from(random.next_float() * 0.2);
    Vec3::new(velocity.x * x, velocity.y * y, velocity.z * z)
}

/// The blocks `Entity.checkInsideBlocks` visits for a move from `from` to `to`
/// (`BlockGetter.forEachBlockIntersectedBetween`): the cells the deflated
/// final box `deflated` swept through, each once, in the sweep's order. A
/// sweep that used all 16 steps checks the end position once more.
pub fn swept_cells(from: Vec3, to: Vec3, deflated: Aabb) -> Vec<BlockPos> {
    let mut cells: Vec<BlockPos> = Vec::new();
    let mut used = 0;
    let _ = horizon_core::geometry::sweep_intersected_blocks(
        from,
        to,
        deflated,
        1_000_000,
        |p, step| {
            if step >= 16 {
                return false;
            }
            used = step;
            // No duplicate check: the sweep itself visits each cell once
            // (its visited set on a real move, the box iterator's own
            // uniqueness on a tiny one), so a `contains` scan here would
            // only make collecting the cells quadratic.
            cells.push(p);
            true
        },
    );
    if used + 1 >= 16 {
        // The end re-check can repeat cells the sweep already reached, so
        // it alone still checks — against the sweep's cells only, since
        // its own box iterator never repeats a cell either.
        let swept = cells.len();
        let _ = horizon_core::geometry::sweep_intersected_blocks(
            to,
            to,
            deflated,
            1_000_000,
            |p, step| {
                if step >= 1 {
                    return false;
                }
                if !cells[..swept].contains(&p) {
                    cells.push(p);
                }
                true
            },
        );
    }
    cells
}

pub trait ProjectileWorld {
    fn clip(&self, from: Vec3, to: Vec3) -> Option<(Vec3, [i32; 3], [i32; 3])>;
    /// [`Self::clip`], and whether its hit is the world border's
    /// (`BlockHitResult.isWorldBorderHit`); a world with no border never says so.
    fn clip_with_border_flag(
        &self,
        from: Vec3,
        to: Vec3,
    ) -> (Option<(Vec3, [i32; 3], [i32; 3])>, bool) {
        (self.clip(from, to), false)
    }
    /// `Entity.isInWater` as `updateFluidInteraction` sets it: some water
    /// block's surface reaches the bottom of the box (deflated by 0.001).
    fn in_water(&self, bounds: Aabb) -> bool;
    /// `Entity.isInLava` as `updateFluidInteraction` sets it, for the box:
    /// `Entity.baseTick` holds its on-fire damage in lava, and lava ignites
    /// (and hurts) what `applyEffectsFromBlocks` reaches.
    fn in_lava(&self, _bounds: Aabb) -> bool {
        false
    }
    /// `velocity` after the currents of the water and the lava the box
    /// touches (`EntityFluidInteraction.applyCurrentTo`): a projectile is
    /// pushed by fluids like any entity (`Entity.isPushedByFluid`).
    fn pushed_by_currents(&self, _bounds: Aabb, velocity: Vec3) -> Vec3 {
        velocity
    }
    fn targets(&self) -> &[(Who, Aabb)];
    /// `Level.getMinY() - 64` (`Entity.checkBelowWorld`); the Overworld's
    /// unless the world says otherwise.
    fn below_world_y(&self) -> f64 {
        -128.0
    }
    /// `Level.isEmptyBlock`.
    fn empty(&self, _p: [i32; 3]) -> bool {
        true
    }
    /// The check that opens `AbstractArrow.tick`: `at` lies inside one of the
    /// collision boxes of the block it is in.
    fn inside_collision(&self, _at: Vec3) -> bool {
        false
    }
    /// `Level.loadedAndEntityCanStandOn(p, projectile)` with the projectile's
    /// feet at `entity_y`: the top face of the block's collision shape is
    /// full (`Block.isFaceFull`), as on a top slab, not only a full cube.
    fn can_stand_on(&self, _p: [i32; 3], _entity_y: f64) -> bool {
        false
    }
    /// The block at `p` is a `BaseFireBlock` (fire, soul fire) whose
    /// `entityInside` ignites an entity in it for 160 ticks
    /// (`BaseFireBlock.fireIgnite`).
    fn ignites(&self, _p: [i32; 3]) -> bool {
        false
    }
    /// `BubbleColumnBlock.entityInside`'s view of the block at `p`: a bubble
    /// column's `drag`, and whether nothing is above it (its surface, where
    /// it throws harder); None for any other block.
    fn bubble_column(&self, _p: [i32; 3]) -> Option<(bool, bool)> {
        None
    }
    /// `entityInside`'s `makeStuckInBlock` for the block at `p`: a cobweb's
    /// or powder snow's speed multiplier, None for any other block.
    fn stuck_speed(&self, _p: [i32; 3]) -> Option<Vec3> {
        None
    }
    /// The block at `p` is a honey block (`HoneyBlock.entityInside`).
    fn honey(&self, _p: [i32; 3]) -> bool {
        false
    }
    /// `Level.hasChunkAt` at a block position: the hurting-projectile
    /// discard's chunk condition (`AbstractHurtingProjectile.tick`).
    fn has_chunk_at(&self, _p: [i32; 3]) -> bool {
        true
    }
}
/// `HoneyBlock.isSlidingDown` then `doSlideMovement` for the honey block at
/// `pos` and an entity `width` wide (a float in vanilla) moving at `velocity`:
/// off the ground, below the block's top, falling faster than -0.08 by
/// `getOldDeltaY` (the motion as before an `Entity` gravity step, whatever the
/// entity's own gravity) and outside its inset shape, it slides at
/// `getNewDeltaY(-0.05)`, its horizontal scaled by `-0.05 / getOldDeltaY`
/// below -0.13. The new motion, or None; the caller resets the fall. The
/// slide's sound and entity event 53 are not a projectile's
/// (`doesEntityDoHoneyBlockSlideEffects`).
pub fn honey_slide(
    velocity: Vec3,
    position: Vec3,
    on_ground: bool,
    width: f64,
    pos: [i32; 3],
) -> Option<Vec3> {
    let old_delta_y = |dy: f64| dy / f64::from(0.98_f32) + 0.08;
    let new_delta_y = |dy: f64| (dy - 0.08) * f64::from(0.98_f32);
    let [x, y, z] = pos.map(f64::from);
    if on_ground || position.y > y + 0.9375 - 1.0e-7 || old_delta_y(velocity.y) >= -0.08 {
        return None;
    }
    let dx = (x + 0.5 - position.x).abs();
    let dz = (z + 0.5 - position.z).abs();
    let overlap = 0.4375 + f64::from(width as f32 / 2.0);
    if dx + 1.0e-7 <= overlap && dz + 1.0e-7 <= overlap {
        return None;
    }
    let old = old_delta_y(velocity.y);
    Some(if old < -0.13 {
        let factor = -0.05 / old;
        Vec3::new(velocity.x * factor, new_delta_y(-0.05), velocity.z * factor)
    } else {
        Vec3::new(velocity.x, new_delta_y(-0.05), velocity.z)
    })
}
/// `CollisionGetter.clipIncludingBorder` over a block clip's result: a ray
/// from inside the world border whose hit (or end, on a miss) lies outside it
/// stops on the border instead, at `WorldBorder.clampVec3ToBound` of that
/// point, facing `Direction.getApproximateNearest` of the travel. `bounds` is
/// the border's [minX, minZ, maxX, maxZ].
pub fn clip_including_border(
    hit: Option<(Vec3, [i32; 3], [i32; 3])>,
    from: Vec3,
    to: Vec3,
    bounds: [f64; 4],
) -> Option<(Vec3, [i32; 3], [i32; 3])> {
    let end = hit.map_or(to, |h| h.0);
    match border_stop(from, end, bounds) {
        Some(stop) => Some(stop.hit()),
        None => hit,
    }
}
/// Where `CollisionGetter.clipIncludingBorder` stops a ray on the world
/// border: a hit whose `BlockHitResult.isWorldBorderHit` is true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderStop {
    /// `WorldBorder.clampVec3ToBound` of the clip's end.
    pub at: Vec3,
    /// `BlockPos.containing(at)`.
    pub block: BlockPos,
    /// `Direction.getApproximateNearest` of the travel.
    pub face: Direction,
}
impl BorderStop {
    /// The stop as a block clip's (location, block, face normal).
    pub fn hit(self) -> (Vec3, [i32; 3], [i32; 3]) {
        (
            self.at,
            [self.block.x, self.block.y, self.block.z],
            self.face.normal(),
        )
    }
}
/// `CollisionGetter.clipIncludingBorder`'s border test on a block clip that
/// ran from `from` to `end` (its hit location, or its end on a miss): a ray
/// from inside the border whose end lies outside stops on the border. None
/// when the border does not stop it. `bounds` is [minX, minZ, maxX, maxZ].
pub fn border_stop(from: Vec3, end: Vec3, bounds: [f64; 4]) -> Option<BorderStop> {
    let [min_x, min_z, max_x, max_z] = bounds;
    // WorldBorder.isWithinBounds(x, z): the far edges are outside.
    let within = |p: Vec3| p.x >= min_x && p.x < max_x && p.z >= min_z && p.z < max_z;
    if !within(from) || within(end) {
        return None;
    }
    // Mth.clamp, up to 1.0E-5F inside the far edges: `value < min ? min :
    // Math.min(value, max)`. Math.min propagates NaN where Rust's f64::min
    // returns the other argument, so a NaN end (a NaN velocity's clip miss)
    // must stay NaN instead of fabricating a stop on the far edge.
    let clamp = |v: f64, low: f64, high: f64| {
        if v < low {
            low
        } else if v.is_nan() || high.is_nan() {
            f64::NAN
        } else if v == 0.0 && high == 0.0 {
            // Math.min orders -0.0 below +0.0.
            f64::from_bits(v.to_bits() | high.to_bits())
        } else if v <= high {
            v
        } else {
            high
        }
    };
    let inset = f64::from(1.0e-5_f32);
    let at = Vec3::new(
        clamp(end.x, min_x, max_x - inset),
        end.y,
        clamp(end.z, min_z, max_z - inset),
    );
    let face =
        Direction::approximate_nearest(Vec3::new(end.x - from.x, end.y - from.y, end.z - from.z));
    Some(BorderStop {
        at,
        block: BlockPos::containing(at),
        face,
    })
}
/// The world border's branch of `Projectile.hitTargetOrDeflectSelf`, for a
/// projectile whose `shouldBounceOnWorldBorder` is true (`AbstractArrow`,
/// `FishingHook`): `deflect(REVERSE, null, owner, false, 0.2)`. The yaw turns `170 +
/// nextFloat * 20` (one draw from the projectile's random) and the movement
/// goes back at a tenth (`-0.2 * 0.5` per axis). `onHit` never runs: no hit
/// sound, no sticking. Returns the new movement and the degrees of the turn.
pub fn border_bounce(velocity: Vec3, random: &mut impl RandomSource) -> (Vec3, f32) {
    match Turn::Reverse.apply(velocity, [0.2; 3], random) {
        Some(turned) => turned,
        None => (velocity, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WorldBorder.clampVec3ToBound` is `Mth.clamp`, whose `Math.min`
    /// propagates NaN: a clip ending at a NaN x (a NaN velocity's miss)
    /// stops with a NaN location, not at the far edge Rust's `f64::min`
    /// would substitute. The finite axis still clamps, `BlockPos.containing`
    /// floors the NaN to 0 (`Mth.floor`), and the NaN x travel wins no
    /// direction, so the finite -z travel picks the North face.
    #[test]
    fn border_stop_keeps_a_nan_end_nan() {
        let bounds = [-10.0, -10.0, 10.0, 10.0];
        let stop = border_stop(
            Vec3::new(0.0, 64.0, 0.0),
            Vec3::new(f64::NAN, 64.0, -20.0),
            bounds,
        )
        .expect("a NaN end is outside the border");
        assert!(stop.at.x.is_nan());
        assert_eq!(stop.at.y, 64.0);
        assert_eq!(stop.at.z, -10.0);
        assert_eq!(stop.block, BlockPos::new(0, 64, -10));
        assert_eq!(stop.face, Direction::North);
    }

    /// The finite path is unchanged: an end past both far/near edges clamps
    /// to `max - 1.0E-5F` / `min`, and an end inside (or a start outside)
    /// is not stopped at all.
    #[test]
    fn border_stop_clamps_a_finite_end_to_the_edges() {
        let bounds = [-10.0, -10.0, 10.0, 10.0];
        let from = Vec3::new(0.0, 64.0, 0.0);
        let stop = border_stop(from, Vec3::new(20.0, 64.0, -20.0), bounds)
            .expect("an end outside the border stops on it");
        assert_eq!(stop.at.x, 10.0 - f64::from(1.0e-5_f32));
        assert_eq!(stop.at.z, -10.0);
        assert_eq!(border_stop(from, Vec3::new(5.0, 64.0, 5.0), bounds), None);
        assert_eq!(
            border_stop(
                Vec3::new(20.0, 64.0, 0.0),
                Vec3::new(30.0, 64.0, 0.0),
                bounds
            ),
            None
        );
    }

    /// Collecting the swept cells relies on the sweep visiting each cell
    /// once (no duplicate check of its own on the first sweep), and the
    /// end re-check after the 16-step cap must add the end cell without
    /// repeating any cell the sweep reached: a straight 20-block move
    /// yields the start cell first, the capped sweep's cells, then the
    /// end cell last, with the skipped middle cells absent and no cell
    /// twice.
    #[test]
    fn swept_cells_are_unique_and_the_end_recheck_adds_only_the_end() {
        let from = Vec3::new(0.5, 0.5, 0.5);
        let to = Vec3::new(20.5, 0.5, 0.5);
        let deflated = Aabb::new(Vec3::new(20.25, 0.25, 0.25), Vec3::new(20.75, 0.75, 0.75));
        let cells = swept_cells(from, to, deflated);
        assert_eq!(cells.first(), Some(&BlockPos::new(0, 0, 0)));
        assert_eq!(cells.last(), Some(&BlockPos::new(20, 0, 0)));
        for (i, cell) in cells.iter().enumerate() {
            assert!(
                !cells[..i].contains(cell),
                "cell {cell:?} visited twice in {cells:?}"
            );
        }
        // The cap stopped the sweep well before the end: the cells just
        // short of it were never reached, only the end re-check's cell.
        assert!(!cells.contains(&BlockPos::new(19, 0, 0)));
        assert!(cells.len() < 21, "the 16-step cap must skip cells: {cells:?}");
    }
}
