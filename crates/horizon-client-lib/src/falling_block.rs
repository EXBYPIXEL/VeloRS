//! Adapted from upstream `horizon-client/src/falling_block.rs`; see
//! PROVENANCE.md. Kept: impact damage, anvil wear and the inside-blocks
//! effects. Omitted: `hurt_mobs` (needs the mob/health engine).
use crate::motion::BubbleColumn;
use crate::save::{float, number};
use horizon_core::{
    fast_hash::FxHashSet,
    geometry::{Aabb, Axis, Direction, Vec3, VoxelShape, sweep_intersected_blocks},
    position::BlockPos,
};
use {horizon_core::nbt::Tag, horizon_world::chunk::BlockState};

/// `getBooleanOr`: a number is true when its byte value is not 0.
fn flag_or(tag: &Tag, key: &str, default: bool) -> bool {
    number(tag.get(key)).map_or(default, |v| v as i8 != 0)
}
fn flag(tag: &Tag, key: &str) -> bool {
    flag_or(tag, key, false)
}
/// Upstream `entities::touches_lava_cauldron`, copied.
pub fn touches_lava_cauldron(at: BlockPos, bounds: Aabb, delta: Vec3) -> bool {
    use horizon_core::geometry::ShapeOp;
    static SHAPE: std::sync::LazyLock<VoxelShape> = std::sync::LazyLock::new(|| {
        let cuboid = |x0, y0, z0, x1, y1, z1| {
            VoxelShape::from_box(Aabb::new(
                Vec3::new(x0 / 16.0, y0 / 16.0, z0 / 16.0),
                Vec3::new(x1 / 16.0, y1 / 16.0, z1 / 16.0),
            ))
            .expect("valid cauldron box")
        };
        let mut solid = VoxelShape::block();
        // AbstractCauldronBlock.SHAPE: the openings under its feet
        // and its hollow centre are cut out of the unit block.
        for hole in [
            cuboid(0.0, 0.0, 4.0, 16.0, 3.0, 12.0),
            cuboid(4.0, 0.0, 0.0, 12.0, 3.0, 16.0),
            cuboid(2.0, 0.0, 2.0, 14.0, 3.0, 14.0),
            cuboid(2.0, 4.0, 2.0, 14.0, 16.0, 14.0),
        ] {
            solid = solid
                .join(&hole, ShapeOp::ONLY_FIRST)
                .expect("valid cauldron cutout");
        }
        solid
            .join(&cuboid(2.0, 4.0, 2.0, 14.0, 15.0, 14.0), ShapeOp::OR)
            .expect("valid filled cauldron")
    });
    let local = bounds.move_by(Vec3::new(
        -f64::from(at.x),
        -f64::from(at.y),
        -f64::from(at.z),
    ));
    local.collided_along_vector(delta, SHAPE.boxes())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damage {
    pub hurt_entities: bool,
    pub cancel_drop: bool,
    pub per_distance: f32,
    pub max: i32,
}
impl Default for Damage {
    fn default() -> Self {
        Self {
            hurt_entities: false,
            cancel_drop: false,
            per_distance: 0.0,
            max: 40,
        }
    }
}
impl Damage {
    pub fn anvil() -> Self {
        Self {
            hurt_entities: true,
            per_distance: 2.0,
            ..Self::default()
        }
    }
    /// A block that starts to fall: anvils hurt, and a brushable block
    /// breaks where it lands (BrushableBlock.tick: disableDrop).
    pub fn falling(block: &str) -> Self {
        if block.ends_with("anvil") {
            Self::anvil()
        } else {
            Self {
                cancel_drop: block.starts_with("minecraft:suspicious_"),
                ..Self::default()
            }
        }
    }
    pub fn from_nbt(tag: &Tag, anvil: bool) -> Self {
        Self {
            // getBooleanOr: a number is true when its byte value is not 0.
            hurt_entities: flag_or(tag, "HurtEntities", anvil),
            cancel_drop: flag(tag, "CancelDrop"),
            per_distance: float(tag.get("FallHurtAmount")).unwrap_or(0.0) as f32,
            max: number(tag.get("FallHurtMax")).unwrap_or(40) as i32,
        }
    }
    pub fn save(self, tag: &mut Tag) {
        for (key, value) in [
            ("HurtEntities", Tag::Byte(i8::from(self.hurt_entities))),
            ("CancelDrop", Tag::Byte(i8::from(self.cancel_drop))),
            ("FallHurtAmount", Tag::Float(self.per_distance.to_bits())),
            ("FallHurtMax", Tag::Int(self.max)),
        ] {
            if let Tag::Compound(map) = tag {
                map.insert(key.into(), value);
            }
        }
    }
    pub fn impact(self, fall_distance: f64) -> Option<Impact> {
        if !self.hurt_entities {
            return None;
        }
        let steps = (fall_distance - 1.0).ceil() as i32;
        if steps < 0 {
            return None;
        }
        let amount = ((steps as f32 * self.per_distance).floor() as i32).min(self.max) as f32;
        Some(Impact {
            amount,
            // Vanilla rolls anvil wear whenever `steps >= 0`, even when
            // the damage floors to 0 (e.g. a fall of one block or less:
            // steps 0, amount 0, wear chance still 0.05).
            wear_chance: 0.05 + steps as f32 * 0.05,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub amount: f32,
    pub wear_chance: f32,
}

/// AnvilBlock.damage: advance wear without changing facing; false means broken.
pub fn wear_anvil(state: &mut BlockState) -> bool {
    state.name = match state.name.as_str() {
        "minecraft:anvil" => "minecraft:chipped_anvil",
        "minecraft:chipped_anvil" => "minecraft:damaged_anvil",
        _ => return false,
    }
    .into();
    true
}

pub fn bounds(position: Vec3) -> Aabb {
    let size = f64::from(0.98_f32);
    Aabb::new(
        Vec3::new(position.x - size / 2.0, position.y, position.z - size / 2.0),
        Vec3::new(
            position.x + size / 2.0,
            position.y + size,
            position.z + size / 2.0,
        ),
    )
}
/// `WebBlock.entityInside`'s `makeStuckInBlock` multiplier: the next move
/// goes at a quarter of the speed across, a twentieth down.
pub fn web_multiplier() -> Vec3 {
    Vec3::new(0.25, f64::from(0.05_f32), 0.25)
}
/// `PowderSnowBlock.entityInside`'s `makeStuckInBlock` multiplier for an
/// entity that is not living: the next move goes at 0.9F across, 1.5 down.
pub fn powder_snow_multiplier() -> Vec3 {
    Vec3::new(f64::from(0.9_f32), 1.5, f64::from(0.9_f32))
}
/// What a block a falling block moves through does to it in `entityInside`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inside {
    /// `WebBlock`: `Entity.makeStuckInBlock`.
    Cobweb,
    /// `PowderSnowBlock`, for an entity that is not living:
    /// `Entity.makeStuckInBlock`.
    PowderSnow,
    /// `BubbleColumnBlock`: lifts or drags it.
    BubbleColumn(BubbleColumn),
    LavaCauldron,
    Nothing,
}

/// Effects held until `Entity.checkInsideBlocks` finishes the move.
#[derive(Default)]
pub struct BlockEffects {
    pub stuck: Option<Vec3>,
    pub lava_cauldrons: usize,
}
/// `Entity.applyEffectsFromBlocks` after a falling block's move this tick
/// (`from` to `to`; `original` the move it asked for, when the move was
/// recorded; `velocity` already zeroed on the axes `Entity.move` collided on):
/// the blocks it went through (`block` says what each is) push it and reset
/// its fall. Returns the last stuck multiplier and the number of lava
/// cauldrons touched, and adds to `surfaces` the column blocks it is
/// at the top of (`Entity.sendBubbleColumnParticles`).
pub fn apply_effects_from_blocks(
    from: Vec3,
    to: Vec3,
    original: Option<Vec3>,
    velocity: &mut Vec3,
    fall_distance: &mut f64,
    surfaces: &mut Vec<BlockPos>,
    block: impl FnMut(BlockPos) -> Inside,
) -> BlockEffects {
    let effects = Effects {
        bounds,
        from,
        to,
        original,
    };
    apply_effects_from_blocks_of(effects, velocity, fall_distance, surfaces, block)
}
/// A move [`apply_effects_from_blocks_of`] reads the blocks of: an entity of
/// `bounds` (its box at a position) from `from` to `to`, `original` as there.
pub struct Effects<B> {
    pub bounds: B,
    pub from: Vec3,
    pub to: Vec3,
    pub original: Option<Vec3>,
}
/// [`apply_effects_from_blocks`] for an entity of any size.
pub fn apply_effects_from_blocks_of(
    move_: Effects<impl Fn(Vec3) -> Aabb + Copy>,
    velocity: &mut Vec3,
    fall_distance: &mut f64,
    surfaces: &mut Vec<BlockPos>,
    mut block: impl FnMut(BlockPos) -> Inside,
) -> BlockEffects {
    let Effects {
        bounds,
        from,
        to,
        original,
    } = move_;
    let mut effects = BlockEffects::default();
    inside_blocks(
        bounds,
        from,
        to,
        original,
        |p, intersects, step_from, step_to| match block(p) {
            Inside::Cobweb => {
                // makeStuckInBlock forgets the fall.
                *fall_distance = 0.0;
                effects.stuck = Some(web_multiplier());
                true
            }
            Inside::PowderSnow => {
                // getEntityInsideCollisionShape: after a fall over 2.5 it is the
                // 0.9-high top, which only counts once the step reaches it.
                let corner = Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z));
                let top = Aabb::new(
                    corner,
                    corner.add_vector(Vec3::new(1.0, f64::from(0.9_f32), 1.0)),
                );
                let entered = *fall_distance <= 2.5
                    || bounds(step_from).collided_along_vector(step_to.subtract(step_from), &[top]);
                if entered {
                    *fall_distance = 0.0;
                    effects.stuck = Some(powder_snow_multiplier());
                }
                entered
            }
            // BubbleColumnBlock.entityInside acts only when intersecting.
            Inside::BubbleColumn(column) if intersects => {
                if column.push(velocity) {
                    *fall_distance = 0.0;
                }
                if column.surface {
                    surfaces.push(p);
                }
                true
            }
            Inside::LavaCauldron => {
                let inside = touches_lava_cauldron(
                    p,
                    bounds(step_from),
                    step_to.subtract(step_from),
                );
                effects.lava_cauldrons += usize::from(inside);
                inside
            }
            Inside::BubbleColumn(_) | Inside::Nothing => true,
        },
    );
    effects
}
/// Each block `checkInsideBlocks` reaches, in order, with whether its
/// `entityInside` counts the block as intersected (every block of a movement a
/// block or longer, else only those the box ends in) and the step reaching it.
/// Each movement sweeps its axes in `Direction.axisStepOrder` within 16
/// iterations, then the end alone. `visit` says whether the box was inside the
/// block's `getEntityInsideCollisionShape`; only a block it was inside is not
/// visited again.
pub(crate) fn inside_blocks(
    bounds: impl Fn(Vec3) -> Aabb,
    from: Vec3,
    to: Vec3,
    original: Option<Vec3>,
    mut visit: impl FnMut(BlockPos, bool, Vec3, Vec3) -> bool,
) {
    // FxHash, not std SipHash: this set is built on every entity move
    // (per tick), its keys are trusted block coordinates, and std's
    // RandomState seeding plus SipHash rounds cost more than the few
    // lookups here. Same single fast-hash owner as the rest of the tree.
    let mut seen = FxHashSet::default();
    // checkInsideBlocks(from, to, ..): the iterations used plus one.
    let mut check = |from: Vec3, to: Vec3, max: i32| {
        let d = f64::from(1.0e-5_f32);
        let target = bounds(to).deflate(Vec3::new(d, d, d));
        // The move spans a block or more: Mth.square(1.0 - 1.0E-5F).
        let long = from.distance_squared(to) > (1.0 - d) * (1.0 - d);
        let mut iterations = 0;
        let _ = sweep_intersected_blocks(from, to, target, 1_000_000, |p, iteration| {
            if iteration >= max {
                return false;
            }
            iterations = iteration;
            // Most moves note nothing: an empty set is not hashed into.
            if seen.is_empty() || !seen.contains(&p) {
                let corner = Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z));
                let inside =
                    target.intersects_corners(corner, corner.add_vector(Vec3::new(1.0, 1.0, 1.0)));
                if visit(p, long || inside, from, to) {
                    seen.insert(p);
                }
            }
            true
        });
        iterations + 1
    };
    let delta = to.subtract(from);
    let mut budget = 16;
    match original {
        Some(original) if delta.length_squared() > 0.0 => {
            let mut at = from;
            for axis in original.step_order() {
                let step = delta.component(axis);
                if step != 0.0 {
                    let positive = match axis {
                        Axis::X => Direction::East,
                        Axis::Y => Direction::Up,
                        Axis::Z => Direction::South,
                    };
                    let next = at.relative(positive, step);
                    budget -= check(at, next, budget);
                    at = next;
                }
            }
        }
        _ => budget -= check(from, to, 16),
    }
    if budget <= 0 {
        check(to, to, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anvil_wear_rolls_even_when_damage_floors_to_zero() {
        // Fall of exactly one block: steps = ceil(1.0 - 1.0) = 0, so the
        // damage amount is 0, but vanilla still rolls the 0.05 wear chance.
        let impact = Damage::anvil().impact(1.0).expect("steps >= 0");
        assert_eq!(impact.amount, 0.0);
        assert_eq!(impact.wear_chance, 0.05);
        // Two blocks: steps 1, amount 2, wear chance 0.05 + 0.05.
        let impact = Damage::anvil().impact(2.0).expect("steps >= 0");
        assert_eq!(impact.amount, 2.0);
        assert!((impact.wear_chance - 0.1).abs() < 1e-6);
        // No fall at all: steps = ceil(-1.0) = -1, no impact.
        assert!(Damage::anvil().impact(0.0).is_none());
    }

    #[test]
    fn inside_blocks_visits_each_block_once_across_axis_steps() {
        // A short diagonal move is swept once per axis (Y, then X, then
        // Z), and every sweep reaches the blocks the box sits in. A
        // block the box was inside (visit returns true) must be noted
        // in `seen` and never visited again by a later axis step; a
        // block it was not inside must stay revisitable. This pins the
        // `seen` semantics across the FxHashSet swap.
        let from = Vec3::new(0.5, 0.5, 0.5);
        let to = Vec3::new(0.6, 0.6, 0.6);
        let original = Some(to.subtract(from));

        let mut visited = Vec::new();
        inside_blocks(bounds, from, to, original, |p, _, _, _| {
            visited.push(p);
            true
        });
        assert!(visited.contains(&BlockPos::new(0, 0, 0)));
        assert!(visited.contains(&BlockPos::new(0, 1, 0)));
        let mut tuples: Vec<_> = visited.iter().map(|p| (p.x, p.y, p.z)).collect();
        tuples.sort_unstable();
        let total = tuples.len();
        tuples.dedup();
        assert_eq!(tuples.len(), total, "no block visited twice: {visited:?}");

        // Not inside: the same block is reached again by later steps.
        let mut revisits = 0;
        inside_blocks(bounds, from, to, original, |p, _, _, _| {
            if p == BlockPos::new(0, 0, 0) {
                revisits += 1;
            }
            false
        });
        assert!(revisits > 1, "not-inside block revisitable, got {revisits}");
    }
}
