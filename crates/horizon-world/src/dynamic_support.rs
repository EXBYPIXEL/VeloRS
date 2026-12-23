//! Uncached support-shape selection. Block entities are queried through snapshots;
//! their lifecycle and active moving-piston collision generation are separate.
//!
//! Copied from Horizon (`BambooStalkBlock`, `SpeleothemBlock`
//! (`PointedDripstoneBlock`, `SulfurSpikeBlock`), `ScaffoldingBlock`,
//! `PowderSnowBlock`, `ShulkerBoxBlock`, `MovingPistonBlock`
//! support/collision shapes), then harmonized to
//! Bedrock: `from_state` also accepts the Bedrock identifiers
//! (`moving_block`, `undyed_shulker_box`, legacy `silver_shulker_box`),
//! bare (namespace-less) names, and the Bedrock state properties
//! (`facing_direction` 0..=5 for shulker boxes, also spelled
//! `minecraft:facing_direction` in some Bedrock states, `hanging` (boolean
//! `0`/`1` included) + `dripstone_thickness` for pointed dripstone,
//! `stability` for scaffolding `distance`) beside the Java-shaped
//! ones the internal registry carries. Support shape
//! (`getBlockSupportShape`, defaulting to `getShape`) is kept apart
//! from the empty-context collision shape where Horizon separates
//! them: powder snow supports as a full cube while colliding empty,
//! unstable scaffolding supports through its bottom plate and
//! legs, not the stable top plate its empty-context collision uses,
//! and bamboo supports through its leaf column (the 3/16 stalk with
//! no leaves, 6/16 with small leaves, 10/16 with large leaves), not
//! always the 3/16 stalk it collides as.
use crate::{
    block_collision::bare_name, block_support::SupportType, chunk::BlockState,
    compression::invalid, registry::java_integer,
};
use horizon_core::{
    geometry::{Aabb, COLLISION_EPSILON, Direction, ShapeError, ShapeOp, Vec3, VoxelShape},
    position::BlockPos,
    random::position_seed,
};
use std::{io, sync::OnceLock};

pub trait DynamicSupportWorld {
    type Error;
    /// None represents a missing block entity or a different block-entity type.
    fn shulker_is_closed(&mut self, position: [i32; 3]) -> Result<Option<bool>, Self::Error>;
    /// Invoke the active moving-piston entity's collision calculation when it
    /// exists. None represents a missing entity or a different entity type.
    fn moving_piston_shape(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<VoxelShape>, Self::Error>;
}
#[derive(Debug)]
pub enum DynamicSupportError<E> {
    World(E),
    Shape(ShapeError),
}
impl<E: std::fmt::Display> std::fmt::Display for DynamicSupportError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Shape(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for DynamicSupportError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::World(error) => Some(error),
            Self::Shape(error) => Some(error),
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct DynamicSupport {
    kind: Kind,
}
#[derive(Clone, Debug)]
enum Kind {
    /// Leaf size index into the support columns: 0 = no leaves
    /// (3/16 stalk), 1 = small leaves (6/16), 2 = large leaves (10/16).
    Bamboo(u8),
    Speleothem(usize),
    /// Stable (`distance == 0`) scaffolding; unstable otherwise.
    Scaffolding(bool),
    PowderSnow,
    Shulker(Direction),
    MovingPiston,
}
/// Position-offset components by seed nibble. Horizon's `getOffset`
/// derives each component from one 4-bit nibble of the position seed
/// (`((nibble / 15.0F) - 0.5F) * 0.5F` in Java `float`, widened to
/// `double`, then clamped to the kind's maximum), so only sixteen
/// values per kind exist. Evaluating that formula at compile time
/// keeps every result bit-identical to computing it per query while
/// `offset` itself becomes two table lookups, with no `f32` division
/// or clamp on the shape/sturdy hot paths.
const fn offset_table(maximum: f64) -> [f64; 16] {
    let mut table = [0.0; 16];
    let mut nibble = 0usize;
    while nibble < 16 {
        let fraction = nibble as f32 / 15.0f32;
        // Subtract and multiply in `f32` as Java does, widening only
        // the finished result: widening `fraction` first rounds
        // nibbles 1..=3 differently (by up to ~7.5e-9), so the table
        // would not be bit-identical to the per-query formula.
        let value = ((fraction - 0.5f32) * 0.5f32) as f64;
        table[nibble] = if value < -maximum {
            -maximum
        } else if value > maximum {
            maximum
        } else {
            value
        };
        nibble += 1;
    }
    table
}
const BAMBOO_OFFSETS: [f64; 16] = offset_table(0.25);
const SPELEOTHEM_OFFSETS: [f64; 16] = offset_table(0.125);
impl DynamicSupport {
    /// Select behavior from a validated registry descriptor. None requests a
    /// different implementation (usually the immutable cached-support branch).
    pub(crate) fn from_state(state: &BlockState) -> io::Result<Option<Self>> {
        // Each property key is looked up at most once, and a Bedrock
        // fallback key only when the Java spelling is absent or
        // unreadable: the common readable-Java path pays one map
        // lookup per property instead of eagerly fetching both
        // spellings (and re-fetching them to tell missing from
        // invalid on the error path).
        let property = |name: &str| state.properties.get(name).map(String::as_str);
        // Java-shaped registry names carry `minecraft:`; Bedrock-shaped
        // states may arrive bare. A foreign namespace is a different block.
        let Some(name) = bare_name(&state.name) else {
            return Ok(None);
        };
        let kind = match name {
            "bamboo" => {
                // Java `leaves`, Bedrock `bamboo_leaf_size`. A bare
                // state carries neither and keeps the default
                // (no leaves); an unreadable spelling does not
                // mask a readable other, both unreadable errors.
                // `none` and `small` are distinct support columns in
                // Horizon, so they must not collapse into one kind.
                let parse_leaves = |value: &str| match value {
                    "large" | "large_leaves" => Some(2),
                    "small" | "small_leaves" => Some(1),
                    "none" | "no_leaves" => Some(0),
                    _ => None,
                };
                let java = property("leaves");
                match java.and_then(parse_leaves) {
                    Some(leaves) => Kind::Bamboo(leaves),
                    None => {
                        let bedrock = property("bamboo_leaf_size");
                        match bedrock.and_then(parse_leaves) {
                            Some(leaves) => Kind::Bamboo(leaves),
                            None if java.is_none() && bedrock.is_none() => Kind::Bamboo(0),
                            None => return Err(invalid("invalid bamboo leaves")),
                        }
                    }
                }
            }
            "pointed_dripstone" | "sulfur_spike" => {
                // Java `vertical_direction`, Bedrock `hanging`.
                // Either spelling may carry the value; an unreadable one
                // does not mask a readable other.
                let vertical = property("vertical_direction");
                let down = match vertical {
                    Some("down") => true,
                    Some("up") => false,
                    _ => match property("hanging") {
                        Some("true" | "1") => true,
                        Some("false" | "0") => false,
                        None if vertical.is_none() => {
                            return Err(invalid("missing dynamic support property"))
                        }
                        _ => return Err(invalid("invalid speleothem direction")),
                    },
                };
                // Java `thickness` (`tip_merge`), Bedrock
                // `dripstone_thickness` (`merge`).
                let readable_thickness = |value: &&str| {
                    matches!(
                        *value,
                        "tip_merge" | "merge" | "tip" | "frustum" | "middle" | "base"
                    )
                };
                let java_thickness = property("thickness");
                let thickness = match java_thickness.filter(readable_thickness) {
                    Some(thickness) => thickness,
                    None => {
                        let bedrock_thickness = property("dripstone_thickness");
                        match bedrock_thickness.filter(readable_thickness) {
                            Some(thickness) => thickness,
                            None => {
                                return Err(if java_thickness.is_none()
                                    && bedrock_thickness.is_none()
                                {
                                    invalid("missing dynamic support property")
                                } else {
                                    invalid("invalid speleothem thickness")
                                })
                            }
                        }
                    }
                };
                let shape = match thickness {
                    "tip_merge" | "merge" => 0,
                    "tip" => {
                        if down {
                            2
                        } else {
                            1
                        }
                    }
                    "frustum" => 3,
                    "middle" => 4,
                    "base" => 5,
                    _ => return Err(invalid("invalid speleothem thickness")),
                };
                Kind::Speleothem(shape)
            }
            "scaffolding" => {
                // Java `distance`, Bedrock `stability`: the same 0..=7
                // support distance; only 0 selects the stable shape. A
                // readable Java distance wins, and an out-of-range one
                // is invalid data, not an unreadable spelling the
                // Bedrock fallback may mask into (possibly stable)
                // scaffolding -- the same reading
                // `ScaffoldingCollision::from_state` gives the
                // descriptor, so support and collision cannot disagree
                // on it. Only an absent/unreadable Java spelling falls
                // back to `stability`.
                let distance = match property("distance")
                    .and_then(java_integer)
                    .or_else(|| property("stability").and_then(java_integer))
                {
                    Some(distance) if (0..=7).contains(&distance) => distance,
                    _ => return Err(invalid("invalid scaffolding distance")),
                };
                Kind::Scaffolding(distance == 0)
            }
            "powder_snow" => Kind::PowderSnow,
            // Bedrock calls the moving piston `moving_block`.
            "moving_piston" | "moving_block" => Kind::MovingPiston,
            name if shulker(name) => Kind::Shulker(shulker_facing(&property)?),
            _ => return Ok(None),
        };
        Ok(Some(Self { kind }))
    }
    fn offset(&self, position: [i32; 3]) -> Vec3 {
        let table = match self.kind {
            Kind::Bamboo(_) => &BAMBOO_OFFSETS,
            Kind::Speleothem(_) => &SPELEOTHEM_OFFSETS,
            _ => return Vec3::ZERO,
        };
        let seed = position_seed(BlockPos::new(position[0], 0, position[2]));
        Vec3::new(
            table[(seed & 15) as usize],
            0.0,
            table[((seed >> 8) & 15) as usize],
        )
    }
    /// Empty-context collision shape (`getCollisionShape` with
    /// `CollisionContext.empty()`), except shulker boxes, whose plate
    /// here is the `getBlockSupportShape` answer; their collision
    /// shape is the progress box in [`Self::collision_shape`]. This
    /// is not `getShape` for bamboo (leaf column), powder snow (full
    /// cube), or unstable scaffolding (bottom plate) -- those live in
    /// `support_shape` behind [`Self::is_face_sturdy`].
    pub(crate) fn shape<W: DynamicSupportWorld>(
        &self,
        world: &mut W,
        position: [i32; 3],
    ) -> Result<VoxelShape, DynamicSupportError<W::Error>> {
        Ok(match self.kind {
            // Collision is always the 3/16 stalk, whatever the leaves.
            Kind::Bamboo(_) => {
                static SHAPE: OnceLock<VoxelShape> = OnceLock::new();
                SHAPE
                    .get_or_init(|| column(3.0, 0.0, 16.0))
                    .moved(self.offset(position))
            }
            Kind::Speleothem(index) => {
                static SHAPES: OnceLock<[VoxelShape; 6]> = OnceLock::new();
                SHAPES.get_or_init(|| {
                    [
                        column(6.0, 0.0, 16.0),
                        column(6.0, 0.0, 11.0),
                        column(6.0, 5.0, 16.0),
                        column(8.0, 0.0, 16.0),
                        column(10.0, 0.0, 16.0),
                        column(12.0, 0.0, 16.0),
                    ]
                })[index]
                    .moved(self.offset(position))
            }
            Kind::Scaffolding(_) => scaffolding_stable_shape(),
            Kind::PowderSnow => VoxelShape::empty(),
            Kind::Shulker(facing) => {
                if world
                    .shulker_is_closed(position)
                    .map_err(DynamicSupportError::World)?
                    == Some(false)
                {
                    static SHAPES: OnceLock<[VoxelShape; 6]> = OnceLock::new();
                    SHAPES.get_or_init(|| {
                        Direction::ALL.map(|direction| {
                            let mut min = [0.0; 3];
                            let mut max = [1.0; 3];
                            for (i, n) in direction.normal().into_iter().enumerate() {
                                if n < 0 {
                                    max[i] = 0.0625;
                                } else if n > 0 {
                                    min[i] = 0.9375;
                                }
                            }
                            box_shape(min, max)
                        })
                    })[facing.opposite() as usize]
                        .clone()
                } else {
                    VoxelShape::block()
                }
            }
            Kind::MovingPiston => world
                .moving_piston_shape(position)
                .map_err(DynamicSupportError::World)?
                .unwrap_or_else(VoxelShape::empty),
        })
    }
    pub(crate) fn collision_shape<W: crate::block_collision::DynamicCollisionWorld>(
        &self,
        world: &mut W,
        position: [i32; 3],
    ) -> Result<VoxelShape, DynamicSupportError<W::Error>> {
        if let Kind::Shulker(direction) = self.kind {
            return match world
                .shulker_collision_state(position)
                .map_err(DynamicSupportError::World)?
            {
                Some(snapshot) => VoxelShape::from_box(snapshot.bounding_box(direction))
                    .map_err(DynamicSupportError::Shape),
                None => Ok(VoxelShape::block()),
            };
        }
        // Empty collision context uses the stable scaffolding shape, empty
        // powder snow, and the same bamboo/speleothem/piston geometry as support.
        self.shape(world, position)
    }
    /// Horizon's `getBlockSupportShape`: the block's own override where
    /// it has one (shulker plate, moving-piston entity shape), else
    /// `getShape`. That is not the empty-context collision shape for
    /// powder snow (full cube, not empty) or scaffolding (stable top
    /// plate only at distance 0; unstable is legs plus the bottom
    /// plate) or bamboo (the leaf column around the 3/16 collision
    /// stalk: 3/16 leafless, 6/16 small leaves, 10/16 large), so support
    /// queries must not reuse [`Self::shape`].
    fn support_shape<W: DynamicSupportWorld>(
        &self,
        world: &mut W,
        position: [i32; 3],
    ) -> Result<VoxelShape, DynamicSupportError<W::Error>> {
        Ok(match self.kind {
            Kind::Bamboo(leaves) => {
                static SHAPES: OnceLock<[VoxelShape; 3]> = OnceLock::new();
                SHAPES.get_or_init(|| {
                    [
                        column(3.0, 0.0, 16.0),
                        column(6.0, 0.0, 16.0),
                        column(10.0, 0.0, 16.0),
                    ]
                })[usize::from(leaves)]
                    .moved(self.offset(position))
            }
            Kind::PowderSnow => VoxelShape::block(),
            Kind::Scaffolding(true) => scaffolding_stable_shape(),
            Kind::Scaffolding(false) => scaffolding_unstable_shape(),
            _ => self.shape(world, position)?,
        })
    }
    pub(crate) fn is_face_sturdy<W: DynamicSupportWorld>(
        &self,
        world: &mut W,
        position: [i32; 3],
        direction: Direction,
        support: SupportType,
    ) -> Result<bool, DynamicSupportError<W::Error>> {
        // Every kind but the moving piston has a fixed support shape
        // (bamboo/speleothem only translate theirs by the position
        // offset), so its sturdy answers are decided here instead of
        // cloning/moving the shape and paying `face_shape` plus the
        // `join_is_not_empty` grid merge in `is_supporting` on every
        // query. The regression test below pins each analytic answer
        // against that shape path for every kind, direction, support
        // type, and offset nibble pair, so a shape change that breaks
        // the equivalence fails there rather than drifting silently.
        // The piston's shape comes from its block entity and stays on
        // the general path.
        Ok(match self.kind {
            // Full-cube support shape: every face is the block face.
            Kind::PowderSnow => true,
            // The plate side's face is the full plate; the other
            // horizontal face is only the four leg corners and a side
            // face only the plate strip plus two legs, neither of
            // which covers the full face, the center column, or the
            // rigid ring.
            Kind::Scaffolding(stable) => {
                direction == if stable { Direction::Up } else { Direction::Down }
            }
            // Closed (or missing-entity) is a cube; open, only the
            // plate face opposite the facing is full, the facing face
            // is empty, and a side face is the 1/16 plate strip. The
            // plate face is therefore full in both states, for every
            // support type, so it answers without querying the block
            // entity -- and without failing when that snapshot errors.
            Kind::Shulker(facing) => {
                direction == facing.opposite()
                    || world
                        .shulker_is_closed(position)
                        .map_err(DynamicSupportError::World)?
                        != Some(false)
            }
            Kind::Bamboo(_) | Kind::Speleothem(_) => {
                self.column_face_sturdy(position, direction, support)
            }
            Kind::MovingPiston => {
                return support
                    .is_supporting(&self.support_shape(world, position)?, direction)
                    .map_err(DynamicSupportError::Shape);
            }
        })
    }
    /// Analytic `is_face_sturdy` for the bamboo/speleothem support
    /// columns. No column is wider than 12/16, so no face covers the
    /// full unit face (`Full`) or the rigid ring, whose projection
    /// reaches both cell edges on each horizontal axis (`Rigid`).
    /// `Center` asks the face to cover the 2/16 center column
    /// (`x`/`z` in 7/16..=9/16, `y` in 0..=10/16): a horizontal face
    /// exists only where the column reaches that cell boundary (the
    /// `face_shape` probe just inside it) and then covers the center
    /// exactly when the offset keeps the column over it on both
    /// horizontal axes; a side face exists only where the offset
    /// pushes the column to that boundary, and then also needs the
    /// column over the center on the other horizontal axis and
    /// spanning the center column's height.
    fn column_face_sturdy(
        &self,
        position: [i32; 3],
        direction: Direction,
        support: SupportType,
    ) -> bool {
        if support != SupportType::Center {
            return false;
        }
        // Width and `y` extent in sixteenths, mirroring the support
        // columns in `support_shape` (bamboo) and `shape`
        // (speleothem, whose support shape is its shape).
        let (width, min_y, max_y) = match self.kind {
            Kind::Bamboo(leaves) => ([3.0, 6.0, 10.0][usize::from(leaves)], 0.0, 16.0),
            Kind::Speleothem(index) => [
                (6.0, 0.0, 16.0),
                (6.0, 0.0, 11.0),
                (6.0, 5.0, 16.0),
                (8.0, 0.0, 16.0),
                (10.0, 0.0, 16.0),
                (12.0, 0.0, 16.0),
            ][index],
            _ => return false,
        };
        let half = width / 32.0;
        let offset = self.offset(position);
        let covers_center = |component: f64| component.abs() <= half - 1.0 / 16.0;
        let spans_center_height = min_y == 0.0 && max_y >= 10.0;
        match direction {
            Direction::Up => max_y == 16.0 && covers_center(offset.x) && covers_center(offset.z),
            Direction::Down => min_y == 0.0 && covers_center(offset.x) && covers_center(offset.z),
            Direction::North => {
                let (min, max) = (0.5 - half + offset.z, 0.5 + half + offset.z);
                min <= COLLISION_EPSILON
                    && max > COLLISION_EPSILON
                    && covers_center(offset.x)
                    && spans_center_height
            }
            Direction::South => {
                let (min, max) = (0.5 - half + offset.z, 0.5 + half + offset.z);
                min <= 1.0 - COLLISION_EPSILON
                    && max > 1.0 - COLLISION_EPSILON
                    && covers_center(offset.x)
                    && spans_center_height
            }
            Direction::West => {
                let (min, max) = (0.5 - half + offset.x, 0.5 + half + offset.x);
                min <= COLLISION_EPSILON
                    && max > COLLISION_EPSILON
                    && covers_center(offset.z)
                    && spans_center_height
            }
            Direction::East => {
                let (min, max) = (0.5 - half + offset.x, 0.5 + half + offset.x);
                min <= 1.0 - COLLISION_EPSILON
                    && max > 1.0 - COLLISION_EPSILON
                    && covers_center(offset.z)
                    && spans_center_height
            }
        }
    }
}
/// Shared no-context support and context-selected stable scaffold geometry.
pub(crate) fn scaffolding_stable_shape() -> VoxelShape {
    scaffolding_stable_shape_ref().clone()
}
/// Borrowed form of [`scaffolding_stable_shape`] for hot paths that must not
/// touch the shape's reference counts.
pub(crate) fn scaffolding_stable_shape_ref() -> &'static VoxelShape {
    static SHAPE: OnceLock<VoxelShape> = OnceLock::new();
    SHAPE.get_or_init(|| {
        column(16.0, 14.0, 16.0)
            .join(scaffolding_legs_ref(), ShapeOp::OR)
            .expect("bounded scaffold support")
    })
}
/// `ScaffoldingBlock`'s unstable `getShape` (`distance > 0`): the
/// bottom plate over the same legs, with no top plate.
fn scaffolding_unstable_shape() -> VoxelShape {
    static SHAPE: OnceLock<VoxelShape> = OnceLock::new();
    SHAPE
        .get_or_init(|| {
            column(16.0, 0.0, 2.0)
                .join(scaffolding_legs_ref(), ShapeOp::OR)
                .expect("bounded scaffold support")
        })
        .clone()
}
/// The four corner legs shared by the stable and unstable shapes.
fn scaffolding_legs_ref() -> &'static VoxelShape {
    static LEGS: OnceLock<VoxelShape> = OnceLock::new();
    LEGS.get_or_init(|| {
        let mut legs = VoxelShape::empty();
        for [x, z] in [[0.0, 0.0], [0.875, 0.0], [0.875, 0.875], [0.0, 0.875]] {
            let leg = box_shape([x, 0.0, z], [x + 0.125, 1.0, z + 0.125]);
            legs = legs.join(&leg, ShapeOp::OR).expect("bounded scaffold legs");
        }
        legs
    })
}

fn box_shape(min: [f64; 3], max: [f64; 3]) -> VoxelShape {
    VoxelShape::from_box(Aabb::new(
        Vec3::new(min[0], min[1], min[2]),
        Vec3::new(max[0], max[1], max[2]),
    ))
    .expect("bounded support shape")
}
fn column(width: f64, min_y: f64, max_y: f64) -> VoxelShape {
    let min = (8.0 - width / 2.0) / 16.0;
    let max = (8.0 + width / 2.0) / 16.0;
    box_shape([min, min_y / 16.0, min], [max, max_y / 16.0, max])
}
/// Java `facing`, or Bedrock `facing_direction` (also spelled
/// `minecraft:facing_direction`; 0=down, 1=up, 2=north, 3=south,
/// 4=west, 5=east; the direction name is also accepted).
fn shulker_facing<'a>(property: &dyn Fn(&str) -> Option<&'a str>) -> io::Result<Direction> {
    let parse = |value: &str| match value {
        "down" | "0" => Some(Direction::Down),
        "up" | "1" => Some(Direction::Up),
        "north" | "2" => Some(Direction::North),
        "south" | "3" => Some(Direction::South),
        "west" | "4" => Some(Direction::West),
        "east" | "5" => Some(Direction::East),
        _ => None,
    };
    // Spellings are tried in precedence order and each key is looked
    // up only when every earlier spelling was absent or unreadable.
    // An unreadable Java spelling does not mask a readable Bedrock
    // one. Bedrock also spells this state
    // `minecraft:facing_direction` (the namespaced trait-state
    // spelling some 1.21.50 states carry), so a shulker descriptor
    // with only that key is the same facing, not a missing property;
    // an unreadable bare key does not mask a readable namespaced one
    // either. No spelling present at all keeps the missing-property
    // error; a present but unreadable one is invalid.
    let facing = property("facing");
    if let Some(direction) = facing.and_then(parse) {
        return Ok(direction);
    }
    let bedrock = property("facing_direction");
    if let Some(direction) = bedrock.and_then(parse) {
        return Ok(direction);
    }
    let namespaced = property("minecraft:facing_direction");
    if let Some(direction) = namespaced.and_then(parse) {
        return Ok(direction);
    }
    if facing.is_some() || bedrock.is_some() || namespaced.is_some() {
        Err(invalid("invalid shulker facing"))
    } else {
        Err(invalid("missing dynamic support property"))
    }
}
fn shulker(name: &str) -> bool {
    matches!(
        name,
        // `undyed_shulker_box` is Bedrock's undyed box and
        // `silver_shulker_box` its legacy light-gray name.
        "shulker_box"
            | "undyed_shulker_box"
            | "white_shulker_box"
            | "orange_shulker_box"
            | "magenta_shulker_box"
            | "light_blue_shulker_box"
            | "yellow_shulker_box"
            | "lime_shulker_box"
            | "pink_shulker_box"
            | "gray_shulker_box"
            | "light_gray_shulker_box"
            | "silver_shulker_box"
            | "cyan_shulker_box"
            | "purple_shulker_box"
            | "blue_shulker_box"
            | "brown_shulker_box"
            | "green_shulker_box"
            | "red_shulker_box"
            | "black_shulker_box"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_state_properties::BlockProperties;
    use horizon_core::geometry::Axis;

    struct World {
        closed: Option<bool>,
        piston: Option<VoxelShape>,
    }
    impl DynamicSupportWorld for World {
        type Error = std::convert::Infallible;
        fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
            Ok(self.closed)
        }
        fn moving_piston_shape(
            &mut self,
            _: [i32; 3],
        ) -> Result<Option<VoxelShape>, Self::Error> {
            Ok(self.piston.clone())
        }
    }
    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        let mut map = BlockProperties::new();
        for (key, value) in properties {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
        BlockState {
            name: name.to_owned(),
            properties: map,
        }
    }
    fn support(name: &str, properties: &[(&str, &str)]) -> DynamicSupport {
        DynamicSupport::from_state(&state(name, properties))
            .unwrap()
            .unwrap()
    }
    fn shape(support: &DynamicSupport, closed: Option<bool>) -> VoxelShape {
        support
            .shape(
                &mut World {
                    closed,
                    piston: None,
                },
                [3, 64, -5],
            )
            .unwrap()
    }

    #[test]
    fn bedrock_names_and_properties_select_the_same_kinds() {
        // Bedrock `moving_block`, bare names, legacy shulker names.
        assert!(matches!(
            support("minecraft:moving_block", &[]).kind,
            Kind::MovingPiston
        ));
        assert!(matches!(support("bamboo", &[]).kind, Kind::Bamboo(0)));
        // Bedrock `bamboo_leaf_size` selects large leaves too.
        assert!(matches!(
            support("bamboo", &[("bamboo_leaf_size", "large_leaves")]).kind,
            Kind::Bamboo(2)
        ));
        assert!(matches!(
            support("minecraft:undyed_shulker_box", &[("facing_direction", "1")]).kind,
            Kind::Shulker(Direction::Up)
        ));
        assert!(matches!(
            support("silver_shulker_box", &[("facing_direction", "5")]).kind,
            Kind::Shulker(Direction::East)
        ));
        // Bedrock's namespaced trait-state spelling of the same key:
        // only that key present still selects the facing (it was a
        // missing-property error before), an unreadable bare key does
        // not mask a readable namespaced one, and both unreadable
        // still errors instead of guessing.
        assert!(matches!(
            support(
                "minecraft:shulker_box",
                &[("minecraft:facing_direction", "5")]
            )
            .kind,
            Kind::Shulker(Direction::East)
        ));
        assert!(matches!(
            support(
                "shulker_box",
                &[
                    ("facing_direction", "sideways"),
                    ("minecraft:facing_direction", "2"),
                ]
            )
            .kind,
            Kind::Shulker(Direction::North)
        ));
        assert!(DynamicSupport::from_state(&state(
            "shulker_box",
            &[
                ("facing_direction", "sideways"),
                ("minecraft:facing_direction", "9"),
            ]
        ))
        .is_err());
        // Bedrock dripstone: `hanging` + `dripstone_thickness=merge`.
        assert!(matches!(
            support(
                "minecraft:pointed_dripstone",
                &[("hanging", "true"), ("dripstone_thickness", "merge")]
            )
            .kind,
            Kind::Speleothem(0)
        ));
        // A foreign namespace is not the vanilla block.
        assert!(
            DynamicSupport::from_state(&state("mod:bamboo", &[]))
                .unwrap()
                .is_none()
        );
        // Missing/invalid properties still error instead of guessing.
        assert!(DynamicSupport::from_state(&state("minecraft:shulker_box", &[])).is_err());
        assert!(DynamicSupport::from_state(&state(
            "minecraft:pointed_dripstone",
            &[("hanging", "sideways"), ("dripstone_thickness", "tip")]
        ))
        .is_err());
    }

    #[test]
    fn shapes_match_the_vanilla_support_geometry() {
        // Powder snow supports nothing; scaffolding's stable shape has a
        // full top plate; a closed (or missing-entity) shulker is a cube,
        // an open upward one only its bottom 1/16 plate.
        assert!(shape(&support("minecraft:powder_snow", &[]), None).is_empty());
        let scaffold = shape(&support("minecraft:scaffolding", &[("distance", "0")]), None);
        assert_eq!(scaffold.bounds().unwrap().max(Axis::Y), 1.0);
        let shulker = support("minecraft:shulker_box", &[("facing", "up")]);
        assert!(shape(&shulker, Some(true)).is_block());
        assert!(shape(&shulker, None).is_block());
        let open = shape(&shulker, Some(false)).bounds().unwrap();
        assert_eq!((open.min(Axis::Y), open.max(Axis::Y)), (0.0, 0.0625));
        // Dripstone tip: 11/16 tall pointing up, hanging from 5/16 down.
        let tip_up = shape(
            &support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "tip")],
            ),
            None,
        )
        .bounds()
        .unwrap();
        assert_eq!((tip_up.min(Axis::Y), tip_up.max(Axis::Y)), (0.0, 11.0 / 16.0));
        let tip_down = shape(
            &support(
                "minecraft:pointed_dripstone",
                &[("hanging", "true"), ("dripstone_thickness", "tip")],
            ),
            None,
        )
        .bounds()
        .unwrap();
        assert_eq!(
            (tip_down.min(Axis::Y), tip_down.max(Axis::Y)),
            (5.0 / 16.0, 1.0)
        );
        // Bamboo: 3/16 column, position offset clamped to 0.25 and stable.
        let bamboo = support("minecraft:bamboo", &[]);
        let bounds = shape(&bamboo, None).bounds().unwrap();
        assert!((bounds.max(Axis::X) - bounds.min(Axis::X) - 3.0 / 16.0).abs() < 1e-9);
        let offset = bamboo.offset([3, 64, -5]);
        assert!(offset.x.abs() <= 0.25 && offset.z.abs() <= 0.25 && offset.y == 0.0);
        assert_eq!(offset, bamboo.offset([3, 0, -5]));
        // Support (`getShape`) is the leaf column around that stalk:
        // 3/16 with no leaves (the stalk itself), 6/16 with small
        // leaves, 10/16 with large leaves, same offset; collision
        // stays 3/16 in every case.
        let support_width = |support: &DynamicSupport| {
            let bounds = support
                .support_shape(
                    &mut World {
                        closed: None,
                        piston: None,
                    },
                    [3, 64, -5],
                )
                .unwrap()
                .bounds()
                .unwrap();
            bounds.max(Axis::X) - bounds.min(Axis::X)
        };
        assert!((support_width(&bamboo) - 3.0 / 16.0).abs() < 1e-9);
        let small = support("minecraft:bamboo", &[("leaves", "small")]);
        assert!((support_width(&small) - 6.0 / 16.0).abs() < 1e-9);
        // Bedrock spellings keep the same three-way distinction.
        assert!(matches!(
            support("bamboo", &[("bamboo_leaf_size", "no_leaves")]).kind,
            Kind::Bamboo(0)
        ));
        assert!(matches!(
            support("bamboo", &[("bamboo_leaf_size", "small_leaves")]).kind,
            Kind::Bamboo(1)
        ));
        let large = support("minecraft:bamboo", &[("leaves", "large")]);
        assert!((support_width(&large) - 10.0 / 16.0).abs() < 1e-9);
        let large_bounds = shape(&large, None).bounds().unwrap();
        assert!((large_bounds.max(Axis::X) - large_bounds.min(Axis::X) - 3.0 / 16.0).abs() < 1e-9);
        assert!(DynamicSupport::from_state(&state(
            "minecraft:bamboo",
            &[("leaves", "huge")]
        ))
        .is_err());
        // Support shape is not the empty-context collision shape:
        // powder snow supports on every face as a full cube while its
        // collision shape above is empty; stable scaffolding supports
        // from its top plate only, unstable (Bedrock `stability > 0`)
        // from its bottom plate only, though both collide as stable.
        let sturdy = |support: &DynamicSupport, direction: Direction| {
            support
                .is_face_sturdy(
                    &mut World {
                        closed: None,
                        piston: None,
                    },
                    [3, 64, -5],
                    direction,
                    SupportType::Full,
                )
                .unwrap()
        };
        let powder = support("minecraft:powder_snow", &[]);
        for direction in Direction::ALL {
            assert!(sturdy(&powder, direction), "powder snow {direction:?}");
        }
        let stable = support("minecraft:scaffolding", &[("distance", "0")]);
        assert!(sturdy(&stable, Direction::Up) && !sturdy(&stable, Direction::Down));
        let unstable = support("scaffolding", &[("stability", "3")]);
        assert!(!sturdy(&unstable, Direction::Up) && sturdy(&unstable, Direction::Down));
        assert_eq!(
            shape(&unstable, None).bounds().unwrap().max(Axis::Y),
            1.0,
            "unstable scaffolding still collides as the stable shape"
        );
        assert!(DynamicSupport::from_state(&state(
            "minecraft:scaffolding",
            &[("distance", "8")]
        ))
        .is_err());
        // Bedrock boolean `hanging` arrives as `0`/`1`.
        assert!(matches!(
            support(
                "pointed_dripstone",
                &[("hanging", "1"), ("dripstone_thickness", "tip")]
            )
            .kind,
            Kind::Speleothem(2)
        ));
        assert!(matches!(
            support(
                "pointed_dripstone",
                &[("hanging", "0"), ("dripstone_thickness", "tip")]
            )
            .kind,
            Kind::Speleothem(1)
        ));
        // Moving piston passes the block entity's shape through, empty
        // without one.
        let piston = support("minecraft:moving_block", &[]);
        assert!(shape(&piston, None).is_empty());
        let moved = piston
            .shape(
                &mut World {
                    closed: None,
                    piston: Some(VoxelShape::block()),
                },
                [0, 0, 0],
            )
            .unwrap();
        assert!(moved.is_block());
    }

    #[test]
    fn unreadable_java_spelling_falls_back_to_bedrock_property() {
        assert!(matches!(
            support(
                "pointed_dripstone",
                &[
                    ("vertical_direction", "sideways"),
                    ("hanging", "1"),
                    ("thickness", "bogus"),
                    ("dripstone_thickness", "tip"),
                ]
            )
            .kind,
            Kind::Speleothem(2)
        ));
        assert!(matches!(
            support(
                "scaffolding",
                &[("distance", "bogus"), ("stability", "0")]
            )
            .kind,
            Kind::Scaffolding(true)
        ));
        assert!(matches!(
            support(
                "shulker_box",
                &[("facing", "sideways"), ("facing_direction", "5")]
            )
            .kind,
            Kind::Shulker(Direction::East)
        ));
        // Both spellings unreadable still errors, never guesses.
        assert!(DynamicSupport::from_state(&state(
            "scaffolding",
            &[("distance", "8"), ("stability", "9")]
        ))
        .is_err());
        // A readable but out-of-range Java distance is invalid data:
        // the Bedrock fallback must not mask it into stable
        // scaffolding (mirrors `ScaffoldingCollision::from_state`).
        assert!(DynamicSupport::from_state(&state(
            "scaffolding",
            &[("distance", "8"), ("stability", "0")]
        ))
        .is_err());
        // A readable Java distance wins over a bogus Bedrock key.
        assert!(matches!(
            support("scaffolding", &[("distance", "0"), ("stability", "8")]).kind,
            Kind::Scaffolding(true)
        ));
    }

    #[test]
    fn lazy_fallback_keeps_spelling_precedence_and_errors() {
        // `from_state` looks a Bedrock fallback key up only when the
        // Java spelling is absent or unreadable; that must not change
        // which spelling wins, when the bare default applies, or
        // which descriptors error instead of guessing.
        // A readable Java spelling wins over a readable Bedrock one.
        assert!(matches!(
            support(
                "bamboo",
                &[("leaves", "small"), ("bamboo_leaf_size", "large_leaves")]
            )
            .kind,
            Kind::Bamboo(1)
        ));
        assert!(matches!(
            support(
                "pointed_dripstone",
                &[
                    ("vertical_direction", "up"),
                    ("thickness", "tip"),
                    ("dripstone_thickness", "base"),
                ]
            )
            .kind,
            Kind::Speleothem(1)
        ));
        assert!(matches!(
            support(
                "shulker_box",
                &[("facing", "east"), ("facing_direction", "0")]
            )
            .kind,
            Kind::Shulker(Direction::East)
        ));
        assert!(matches!(
            support(
                "shulker_box",
                &[
                    ("facing_direction", "5"),
                    ("minecraft:facing_direction", "0"),
                ]
            )
            .kind,
            Kind::Shulker(Direction::East)
        ));
        // An unreadable Java spelling still falls back, and only a
        // descriptor with neither spelling takes the bare default.
        assert!(matches!(
            support(
                "bamboo",
                &[("leaves", "huge"), ("bamboo_leaf_size", "small_leaves")]
            )
            .kind,
            Kind::Bamboo(1)
        ));
        assert!(matches!(
            support(
                "pointed_dripstone",
                &[
                    ("vertical_direction", "up"),
                    ("thickness", "bogus"),
                    ("dripstone_thickness", "base"),
                ]
            )
            .kind,
            Kind::Speleothem(5)
        ));
        // Present-but-unreadable and wholly missing properties both
        // error, for every fallback chain.
        for (name, properties) in [
            ("bamboo", &[("leaves", "huge")][..]),
            ("bamboo", &[("bamboo_leaf_size", "huge")][..]),
            (
                "bamboo",
                &[("leaves", "huge"), ("bamboo_leaf_size", "huge")][..],
            ),
            ("pointed_dripstone", &[("thickness", "tip")][..]),
            (
                "pointed_dripstone",
                &[("vertical_direction", "sideways"), ("thickness", "tip")][..],
            ),
            ("pointed_dripstone", &[("vertical_direction", "up")][..]),
            (
                "pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "bogus")][..],
            ),
            ("shulker_box", &[("facing", "sideways")][..]),
            ("shulker_box", &[][..]),
        ] {
            assert!(
                DynamicSupport::from_state(&state(name, properties)).is_err(),
                "{name} {properties:?}"
            );
        }
    }

    #[test]
    fn offset_matches_vanilla_seed_nibbles_and_error_keeps_source() {
        // `Mth.getSeed(1, 0, 0)` golden (horizon-core): nibbles 11 and
        // 7. Horizon's `getOffset` computes in Java `float`
        // (`((nibble / 15.0F) - 0.5F) * 0.5F`, widened into the `Vec3`
        // double), so the golden is that widened float result, not
        // the ideal rational ((11/15)-0.5)*0.5 -- they differ by
        // ~8e-9, far outside a 1e-12 tolerance.
        let bamboo = support("minecraft:bamboo", &[]);
        let offset = bamboo.offset([1, 64, 0]);
        assert_eq!(offset.x, 0.116_666_674_613_952_64);
        assert_eq!(offset.z, -0.016_666_665_673_255_92);
        // The compile-time tables must stay bit-identical to the
        // per-query formula they replaced, at every nibble and for
        // both clamps (including the speleothem extremes the clamp
        // actually bites on).
        for nibble in 0..16i64 {
            for (table, maximum) in [(&BAMBOO_OFFSETS, 0.25f32), (&SPELEOTHEM_OFFSETS, 0.125)] {
                let fraction = nibble as f32 / 15.0f32;
                // The oracle is the Java `float` formula itself:
                // subtract/multiply in `f32`, widen only the result.
                // (Widening `fraction` first -- the old oracle --
                // agreed with the old table but not with Java at
                // nibbles 1..=3.)
                let expected = f64::from((fraction - 0.5f32) * 0.5f32)
                    .clamp(-f64::from(maximum), f64::from(maximum));
                assert_eq!(
                    table[nibble as usize].to_bits(),
                    expected.to_bits(),
                    "nibble {nibble} maximum {maximum}"
                );
            }
        }
        // Explicit golden for a nibble where widening early differed:
        // Java `((1.0F / 15.0F) - 0.5F) * 0.5F` widened to double.
        assert_eq!(BAMBOO_OFFSETS[1], -0.216_666_668_653_488_16);
        let error = DynamicSupportError::World(io::Error::other("boom"));
        assert_eq!(error.to_string(), "boom");
        assert_eq!(
            std::error::Error::source(&error).unwrap().to_string(),
            "boom"
        );
    }

    #[test]
    fn analytic_face_sturdy_matches_the_support_shape_path() {
        // `is_face_sturdy` answers every fixed-shape kind analytically;
        // pin it against `is_supporting(support_shape)` for every
        // direction and support type. The columns also run over one
        // position per offset nibble pair (the offset is all the
        // position decides), so the center-cover and side-reach
        // boundaries are exercised at every attainable offset,
        // including the clamped speleothem extremes and the large-leaf
        // bamboo offsets that push the column past a cell face.
        let check = |support: &DynamicSupport, closed: Option<bool>, position: [i32; 3]| {
            for direction in Direction::ALL {
                for support_type in [SupportType::Full, SupportType::Center, SupportType::Rigid] {
                    let expected = support_type
                        .is_supporting(
                            &support
                                .support_shape(
                                    &mut World {
                                        closed,
                                        piston: None,
                                    },
                                    position,
                                )
                                .unwrap(),
                            direction,
                        )
                        .unwrap();
                    let actual = support
                        .is_face_sturdy(
                            &mut World {
                                closed,
                                piston: None,
                            },
                            position,
                            direction,
                            support_type,
                        )
                        .unwrap();
                    assert_eq!(
                        actual, expected,
                        "{support:?} closed={closed:?} {position:?} {direction:?} {support_type:?}"
                    );
                }
            }
        };
        let bamboo = support("minecraft:bamboo", &[]);
        let mut seen = std::collections::HashSet::new();
        let mut positions = Vec::new();
        'search: for x in -128..128 {
            for z in -128..128 {
                let offset = bamboo.offset([x, 0, z]);
                if seen.insert((offset.x.to_bits(), offset.z.to_bits())) {
                    positions.push([x, 64, z]);
                    if positions.len() == 256 {
                        break 'search;
                    }
                }
            }
        }
        assert_eq!(positions.len(), 256, "every offset nibble pair");
        let columns = [
            support("minecraft:bamboo", &[("leaves", "none")]),
            support("minecraft:bamboo", &[("leaves", "small")]),
            support("minecraft:bamboo", &[("leaves", "large")]),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "tip_merge")],
            ),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "tip")],
            ),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "down"), ("thickness", "tip")],
            ),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "frustum")],
            ),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "middle")],
            ),
            support(
                "minecraft:pointed_dripstone",
                &[("vertical_direction", "up"), ("thickness", "base")],
            ),
        ];
        for column in &columns {
            for position in &positions {
                check(column, None, *position);
            }
        }
        // Position-independent kinds, plus every shulker facing in
        // each block-entity state.
        for fixed in [
            support("minecraft:powder_snow", &[]),
            support("minecraft:scaffolding", &[("distance", "0")]),
            support("minecraft:scaffolding", &[("distance", "3")]),
        ] {
            check(&fixed, None, [3, 64, -5]);
        }
        for facing in ["down", "up", "north", "south", "west", "east"] {
            let shulker = support("minecraft:shulker_box", &[("facing", facing)]);
            for closed in [Some(true), Some(false), None] {
                check(&shulker, closed, [3, 64, -5]);
            }
        }
    }

    #[test]
    fn shulker_plate_face_sturdy_does_not_query_the_world() {
        // The plate face opposite the facing is full whether the box
        // is closed (cube face) or open (the plate itself), for every
        // support type, so `is_face_sturdy` must answer it without a
        // block-entity query -- a failing snapshot must not turn that
        // invariant answer into an error. Every other face still
        // queries and still propagates the failure.
        struct FailingWorld {
            queries: usize,
        }
        impl DynamicSupportWorld for FailingWorld {
            type Error = io::Error;
            fn shulker_is_closed(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<bool>, Self::Error> {
                self.queries += 1;
                Err(io::Error::other("snapshot unavailable"))
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        let shulker = support("minecraft:shulker_box", &[("facing", "up")]);
        let mut world = FailingWorld { queries: 0 };
        for support_type in [SupportType::Full, SupportType::Center, SupportType::Rigid] {
            assert!(
                shulker
                    .is_face_sturdy(&mut world, [3, 64, -5], Direction::Down, support_type)
                    .unwrap(),
                "{support_type:?}"
            );
        }
        assert_eq!(world.queries, 0);
        assert!(shulker
            .is_face_sturdy(&mut world, [3, 64, -5], Direction::Up, SupportType::Full)
            .is_err());
        assert_eq!(world.queries, 1);
    }
}
