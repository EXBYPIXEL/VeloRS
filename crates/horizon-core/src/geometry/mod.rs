//! Double-precision simulation geometry for the pinned Java Edition target.
//!
//! Operation order and Java floating-point edge cases are deliberate. These are
//! simulation coordinates; rendering may use a separate camera-relative format.
//!
//! Live in production: `Vec3`/`Aabb`/`Axis`/`Direction`/`VoxelShape` and the
//! movement/traversal/sweep helpers have real callers in `src/` and the
//! vendored crates, and `border::BorderGeometry` is the single world-border
//! state the `/worldborder` command and the server damage tick share (the
//! local duplicate border struct in `src/commands.rs` is deleted). Surfaces
//! with no production caller outside this crate are compile-demoted to
//! `pub(crate)`. Parked: local `[f64; 3]`/`DVec3` aliases in `src/` still
//! parallel `Vec3`, and border size interpolation (`lerp_size_*`) has no
//! Bedrock command caller yet (the command sets size instantly, as before).
//! Also parked/demoted: `resolve_step_movement` (only a doc mention in
//! `src/player.rs`; production movement goes through
//! `try_resolve_step_movement_into`) and `Aabb::clip_boxes` (no caller;
//! `VoxelShape::clip_boxes` is the live one) are `pub(crate)`.

pub mod border;
mod movement;
mod shape;
mod summed_volume;
mod sweep;
mod traversal;
pub mod trig;
use crate::position::BlockPos;
pub use movement::{
    block_floor_height, entity_collision_bounds, try_resolve_step_movement_into,
};
// Parked: no production caller yet (see module header); kept crate-visible
// for the integrator instead of widening the public surface.
#[allow(unused_imports)]
pub(crate) use movement::resolve_step_movement;
pub(crate) use movement::{
    candidate_step_heights, resolve_shape_movement, try_resolve_step_movement,
};
pub use shape::{ShapeError, ShapeOp, VoxelShape};
pub(crate) use shape::ShapeRotation;
pub use summed_volume::SummedVolume;
pub use sweep::sweep_intersected_blocks;
pub use traversal::{TraversalError, traverse_blocks, traverse_blocks_in_height};

pub const COLLISION_EPSILON: f64 = 1.0e-7;

/// One of the three Cartesian coordinate axes (`Direction.Axis`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Axis {
    /// The east-west axis (`+X` is east).
    X,
    /// The vertical axis (`+Y` is up).
    Y,
    /// The north-south axis (`+Z` is south).
    Z,
}

impl Axis {
    /// All three axes in `[X, Y, Z]` order.
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub const ALL: [Self; 6] = [
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
        Self::West,
        Self::East,
    ];
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }
    pub const fn normal(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }
    pub fn approximate_nearest(vector: Vec3) -> Self {
        let [x, y, z] = vector.components().map(|v| v as f32);
        // The dot with an axis normal is just its signed component, so
        // skip the 18 multiplies/adds (and normal conversions) per call.
        // A non-finite component made every original dot NaN (`inf * 0`
        // on the off axes), leaving the North fallback; keep that.
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Self::North;
        }
        let mut best = f32::from_bits(1);
        let mut result = Self::North;
        // Same order as `Self::ALL`, so strict `>` keeps the same
        // first-wins tie-breaking (and the tiny-positive threshold).
        for (dot, direction) in [
            (-y, Self::Down),
            (y, Self::Up),
            (-z, Self::North),
            (z, Self::South),
            (-x, Self::West),
            (x, Self::East),
        ] {
            if dot > best {
                best = dot;
                result = direction;
            }
        }
        result
    }
}

/// Component equality follows Java Double.compare, including NaNs and -0.0.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl PartialEq for Vec3 {
    fn eq(&self, other: &Self) -> bool {
        self.components()
            .into_iter()
            .zip(other.components())
            .all(|(a, b)| canonical_bits(a) == canonical_bits(b))
    }
}
/// Array parity for callers migrating off a local `[f64; 3]` alias:
/// component access by index (panics out of bounds, like an array),
/// lossless conversion to/from `[f64; 3]`, and equality against an
/// array under the same Java Double.compare semantics as `Vec3 == Vec3`.
impl std::ops::Index<usize> for Vec3 {
    type Output = f64;
    #[inline]
    fn index(&self, index: usize) -> &f64 {
        match index {
            0 => &self.x,
            1 => &self.y,
            2 => &self.z,
            _ => panic!("index out of bounds: the len is 3 but the index is {index}"),
        }
    }
}
impl std::ops::IndexMut<usize> for Vec3 {
    #[inline]
    fn index_mut(&mut self, index: usize) -> &mut f64 {
        match index {
            0 => &mut self.x,
            1 => &mut self.y,
            2 => &mut self.z,
            _ => panic!("index out of bounds: the len is 3 but the index is {index}"),
        }
    }
}
impl From<[f64; 3]> for Vec3 {
    #[inline]
    fn from(components: [f64; 3]) -> Self {
        Self::new(components[0], components[1], components[2])
    }
}
impl From<Vec3> for [f64; 3] {
    #[inline]
    fn from(vector: Vec3) -> Self {
        vector.components()
    }
}
impl PartialEq<[f64; 3]> for Vec3 {
    #[inline]
    fn eq(&self, other: &[f64; 3]) -> bool {
        *self == Self::from(*other)
    }
}
impl PartialEq<Vec3> for [f64; 3] {
    #[inline]
    fn eq(&self, other: &Vec3) -> bool {
        Vec3::from(*self) == *other
    }
}
impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub fn step_order(self) -> [Axis; 3] {
        if self.x.abs() < self.z.abs() {
            [Axis::Y, Axis::Z, Axis::X]
        } else {
            [Axis::Y, Axis::X, Axis::Z]
        }
    }
    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub const fn components(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
    #[inline]
    pub fn component(self, axis: Axis) -> f64 {
        // Match instead of `self.components()[axis as usize]`: the
        // array form materializes `[x, y, z]` on the stack and loads
        // through a computed index on every call, and this sits under
        // `Aabb::min`/`max(axis)` in the movement/shape loops. The
        // match selects the field directly; bits are unchanged
        // (including `-0.0` and NaN payloads).
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }
    #[inline]
    pub fn from_block(pos: BlockPos) -> Self {
        Self::new(pos.x as f64, pos.y as f64, pos.z as f64)
    }
    #[inline]
    pub fn add_vector(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
    #[inline]
    pub fn subtract(self, other: Self) -> Self {
        self.add_vector(Self::new(-other.x, -other.y, -other.z))
    }
    #[inline]
    pub(crate) fn vector_to(self, other: Self) -> Self {
        Self::new(other.x - self.x, other.y - self.y, other.z - self.z)
    }
    #[inline]
    pub fn multiply(self, other: Self) -> Self {
        Self::new(self.x * other.x, self.y * other.y, self.z * other.z)
    }
    #[inline]
    pub fn scale(self, scale: f64) -> Self {
        self.multiply(Self::new(scale, scale, scale))
    }
    #[inline]
    pub fn reverse(self) -> Self {
        self.scale(-1.0)
    }
    #[inline]
    pub fn horizontal(self) -> Self {
        Self::new(self.x, 0.0, self.z)
    }
    #[inline]
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
    #[inline]
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }
    #[inline]
    pub fn length_squared(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }
    #[inline]
    pub fn length(self) -> f64 {
        self.length_squared().sqrt()
    }
    #[inline]
    pub fn horizontal_distance_squared(self) -> f64 {
        self.x * self.x + self.z * self.z
    }
    #[inline]
    pub fn horizontal_distance(self) -> f64 {
        self.horizontal_distance_squared().sqrt()
    }
    #[inline]
    pub fn distance_squared(self, other: Self) -> f64 {
        let x = self.x - other.x;
        let y = self.y - other.y;
        let z = self.z - other.z;
        x * x + y * y + z * z
    }
    #[inline]
    pub fn distance(self, other: Self) -> f64 {
        self.distance_squared(other).sqrt()
    }
    pub fn normalize(self) -> Self {
        let length = self.length();
        if length < 9.999999747378752e-6 {
            Self::ZERO
        } else {
            Self::new(self.x / length, self.y / length, self.z / length)
        }
    }
    pub fn lerp(self, other: Self, amount: f64) -> Self {
        Self::new(
            lerp(amount, self.x, other.x),
            lerp(amount, self.y, other.y),
            lerp(amount, self.z, other.z),
        )
    }
    pub(crate) fn projected_on(self, other: Self) -> Self {
        let length_squared = other.length_squared();
        if length_squared == 0.0 {
            other
        } else {
            // Vanilla scales once by `dot / lengthSqr`. Scaling by the
            // dot and then by the reciprocal rounds differently and
            // overflows to NaN (`inf * 0`) when `lengthSqr` is infinite
            // but the quotient itself is zero; this also drops the
            // second `length_squared` pass and one scale pass.
            other.scale(self.dot(other) / length_squared)
        }
    }
    #[inline]
    pub fn closer_than(self, other: Self, distance: f64) -> bool {
        self.distance_squared(other) < distance * distance
    }
    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    #[inline]
    pub fn with_component(self, axis: Axis, value: f64) -> Self {
        // Match instead of materializing `[x, y, z]` and writing
        // through a computed index (the same rationale as
        // `component` above, which this mirrors on the write side):
        // the named field takes `value` and the other two pass
        // through untouched, bit for bit (`-0.0`, NaN payloads).
        match axis {
            Axis::X => Self::new(value, self.y, self.z),
            Axis::Y => Self::new(self.x, value, self.z),
            Axis::Z => Self::new(self.x, self.y, value),
        }
    }
    pub fn align(self, axes: [bool; 3]) -> Self {
        let coordinates = std::array::from_fn::<_, 3, _>(|i| {
            if axes[i] {
                floor_i32(self.components()[i]) as f64
            } else {
                self.components()[i]
            }
        });
        Self::new(coordinates[0], coordinates[1], coordinates[2])
    }
    pub fn relative(self, direction: Direction, distance: f64) -> Self {
        let normal = direction.normal();
        Self::new(
            self.x + distance * normal[0] as f64,
            self.y + distance * normal[1] as f64,
            self.z + distance * normal[2] as f64,
        )
    }
    pub fn rotate_x(self, angle: f32) -> Self {
        let c = trig::cos(angle as f64) as f64;
        let s = trig::sin(angle as f64) as f64;
        Self::new(self.x, self.y * c + self.z * s, self.z * c - self.y * s)
    }
    pub fn rotate_y(self, angle: f32) -> Self {
        let c = trig::cos(angle as f64) as f64;
        let s = trig::sin(angle as f64) as f64;
        Self::new(self.x * c + self.z * s, self.y, self.z * c - self.x * s)
    }
    pub(crate) fn rotate_z(self, angle: f32) -> Self {
        let c = trig::cos(angle as f64) as f64;
        let s = trig::sin(angle as f64) as f64;
        Self::new(self.x * c + self.y * s, self.y * c - self.x * s, self.z)
    }
    pub(crate) fn rotate_clockwise_90(self) -> Self {
        Self::new(-self.z, self.y, self.x)
    }
    pub(crate) fn direction_from_rotation(pitch: f32, yaw: f32) -> Self {
        // Vanilla's direct form (the same kernel `view_direction`
        // copies): pitch/yaw are scaled once and fed to the table
        // as-is. The algebraically equivalent `-yaw * DEG - PI`
        // shift with a negated cosine is not equivalent here: the
        // truncating table index lands a step away for many angles
        // (pitch 30, yaw 45 was off by ~3e-5), and even the
        // cardinals picked up a ~1e-16 residue.
        let pitch_radians = pitch * trig::DEG_TO_RAD;
        let yaw_radians = -yaw * trig::DEG_TO_RAD;
        let cy = trig::cos(yaw_radians as f64);
        let sy = trig::sin(yaw_radians as f64);
        let cp = trig::cos(pitch_radians as f64);
        let sp = trig::sin(pitch_radians as f64);
        Self::new((sy * cp) as f64, (-sp) as f64, (cy * cp) as f64)
    }
    /// Return vanilla's (pitch, yaw) float pair in degrees.
    pub fn rotation(self) -> [f32; 2] {
        let yaw = (crate::jmath::atan2(-self.x, self.z) as f32) * trig::RAD_TO_DEG;
        let pitch = (crate::jmath::asin(-self.y / self.length()) as f32) * trig::RAD_TO_DEG;
        [pitch, yaw]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    min: Vec3,
    max: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    pub location: Vec3,
    pub direction: Direction,
    pub block: BlockPos,
    pub inside: bool,
}

impl Aabb {
    #[inline]
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self {
            min: Vec3::new(
                java_min(min.x, max.x),
                java_min(min.y, max.y),
                java_min(min.z, max.z),
            ),
            max: Vec3::new(
                java_max(min.x, max.x),
                java_max(min.y, max.y),
                java_max(min.z, max.z),
            ),
        }
    }
    /// Construct from corners that are usually already ordered,
    /// skipping `Self::new`'s six `java_min`/`java_max` re-sorts.
    /// That sorting is the identity exactly when each axis is
    /// already ordered: `lo < hi`, or `lo == hi` without the
    /// `(+0.0, -0.0)` pair `java_min`/`java_max` would swap to
    /// `(-0.0, +0.0)` (equal nonzero values share their bits, and
    /// `-0.0 <= +0.0` already matches the sorted signs, which the
    /// bit comparison distinguishes). NaN, a disjoint `intersect`,
    /// a face-crossing `contract`/`inflate`, and an inverted
    /// `next_deflated` box all fail the check and keep the sorting
    /// constructor, bit for bit.
    #[inline]
    fn from_corners(min: Vec3, max: Vec3) -> Self {
        let ordered = |lo: f64, hi: f64| lo < hi || (lo == hi && lo.to_bits() >= hi.to_bits());
        if ordered(min.x, max.x) && ordered(min.y, max.y) && ordered(min.z, max.z) {
            Self { min, max }
        } else {
            Self::new(min, max)
        }
    }
    #[inline]
    pub fn block(pos: BlockPos) -> Self {
        // `from_corners`, not the sorting `Self::new`: ordered in the
        // normal case, and the `i32::MAX` wrap (offset to `i32::MIN`)
        // fails its ordered check and still sorts, bit for bit.
        Self::from_corners(
            Vec3::from_block(pos),
            Vec3::from_block(pos.offset(1, 1, 1)),
        )
    }
    #[inline]
    pub fn unit_cube(lower: Vec3) -> Self {
        Self::from_corners(lower, lower.add_vector(Vec3::new(1.0, 1.0, 1.0)))
    }
    pub fn of_size(center: Vec3, size: Vec3) -> Self {
        Self::from_corners(
            Vec3::new(
                center.x - size.x / 2.0,
                center.y - size.y / 2.0,
                center.z - size.z / 2.0,
            ),
            Vec3::new(
                center.x + size.x / 2.0,
                center.y + size.y / 2.0,
                center.z + size.z / 2.0,
            ),
        )
    }
    pub(crate) fn encapsulating_blocks(a: BlockPos, b: BlockPos) -> Self {
        Self::from_corners(
            Vec3::from_block(BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))),
            Vec3::from_block(BlockPos::new(
                a.x.max(b.x).wrapping_add(1),
                a.y.max(b.y).wrapping_add(1),
                a.z.max(b.z).wrapping_add(1),
            )),
        )
    }
    #[inline]
    pub const fn min_position(self) -> Vec3 {
        self.min
    }
    #[inline]
    pub const fn max_position(self) -> Vec3 {
        self.max
    }
    #[inline]
    pub fn min(self, axis: Axis) -> f64 {
        self.min.component(axis)
    }
    #[inline]
    pub fn max(self, axis: Axis) -> f64 {
        self.max.component(axis)
    }
    #[inline]
    pub(crate) fn with_min(self, axis: Axis, value: f64) -> Self {
        Self::from_corners(self.min.with_component(axis, value), self.max)
    }
    #[inline]
    pub(crate) fn with_max(self, axis: Axis, value: f64) -> Self {
        Self::from_corners(self.min, self.max.with_component(axis, value))
    }
    #[inline]
    pub fn size(self) -> Vec3 {
        self.min.vector_to(self.max)
    }
    pub fn average_size(self) -> f64 {
        let v = self.size();
        (v.x + v.y + v.z) / 3.0
    }
    #[inline]
    pub fn center(self) -> Vec3 {
        // Vanilla `AABB.getCenter` is `(min + max) * 0.5` per axis,
        // not `min.lerp(max, 0.5)` (`min + 0.5 * (max - min)`). The
        // two agree bit for bit at ordinary magnitudes, but diverge
        // where the difference or the sum overflows: a box spanning
        // `-1e308..=1e308` has vanilla center `0.0`, while the lerp
        // form computes `0.5 * inf` and returns infinity (and a
        // degenerate box at `1e308` is the mirror image). The direct
        // form is also three fewer subtractions on this hot path
        // (`sweep`, `collided_along_vector`).
        Vec3::new(
            (self.min.x + self.max.x) * 0.5,
            (self.min.y + self.max.y) * 0.5,
            (self.min.z + self.max.z) * 0.5,
        )
    }
    #[inline]
    pub fn bottom_center(self) -> Vec3 {
        // Vanilla `AABB.getBottomCenter`: same x/z as `center`, with
        // `min.y` instead of the y center (so skip computing it).
        Vec3::new(
            (self.min.x + self.max.x) * 0.5,
            self.min.y,
            (self.min.z + self.max.z) * 0.5,
        )
    }
    #[inline]
    pub fn move_by(self, offset: Vec3) -> Self {
        Self::from_corners(self.min.add_vector(offset), self.max.add_vector(offset))
    }
    #[inline]
    pub fn inflate(self, amount: Vec3) -> Self {
        Self::from_corners(
            Vec3::new(
                self.min.x - amount.x,
                self.min.y - amount.y,
                self.min.z - amount.z,
            ),
            self.max.add_vector(amount),
        )
    }
    #[inline]
    pub fn deflate(self, amount: Vec3) -> Self {
        self.inflate(amount.reverse())
    }
    #[inline]
    pub fn expand_towards(self, amount: Vec3) -> Self {
        self.change_extent(amount, false)
    }
    #[inline]
    pub fn contract(self, amount: Vec3) -> Self {
        self.change_extent(amount, true)
    }
    #[inline]
    fn change_extent(self, amount: Vec3, contract: bool) -> Self {
        // Hot movement path (`expand_towards` per step query): adjust
        // the fields directly instead of materializing component
        // arrays and indexing them in a loop.
        let (mut min, mut max) = (self.min, self.max);
        let adjust = |lo: &mut f64, hi: &mut f64, v: f64| {
            if v < 0.0 {
                *lo = if contract { *lo - v } else { *lo + v };
            } else if v > 0.0 {
                *hi = if contract { *hi - v } else { *hi + v };
            }
        };
        adjust(&mut min.x, &mut max.x, amount.x);
        adjust(&mut min.y, &mut max.y, amount.y);
        adjust(&mut min.z, &mut max.z, amount.z);
        Self::from_corners(min, max)
    }
    #[inline]
    pub fn intersect(self, other: Self) -> Self {
        Self::from_corners(
            Vec3::new(
                java_max(self.min.x, other.min.x),
                java_max(self.min.y, other.min.y),
                java_max(self.min.z, other.min.z),
            ),
            Vec3::new(
                java_min(self.max.x, other.max.x),
                java_min(self.max.y, other.max.y),
                java_min(self.max.z, other.max.z),
            ),
        )
    }
    #[inline]
    pub fn union_bounds(self, other: Self) -> Self {
        Self::from_corners(
            Vec3::new(
                java_min(self.min.x, other.min.x),
                java_min(self.min.y, other.min.y),
                java_min(self.min.z, other.min.z),
            ),
            Vec3::new(
                java_max(self.max.x, other.max.x),
                java_max(self.max.y, other.max.y),
                java_max(self.max.z, other.max.z),
            ),
        )
    }
    /// `AABB.intersects(minX, minY, minZ, maxX, maxY, maxZ)`: `intersects`
    /// with a box given by its corners, `min` below `max` on every axis.
    #[inline]
    pub fn intersects_corners(self, min: Vec3, max: Vec3) -> bool {
        self.min.x < max.x
            && self.max.x > min.x
            && self.min.y < max.y
            && self.max.y > min.y
            && self.min.z < max.z
            && self.max.z > min.z
    }
    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
            && self.min.z < other.max.z
            && self.max.z > other.min.z
    }
    #[inline]
    pub fn contains(self, point: Vec3) -> bool {
        point.x >= self.min.x
            && point.x < self.max.x
            && point.y >= self.min.y
            && point.y < self.max.y
            && point.z >= self.min.z
            && point.z < self.max.z
    }
    #[inline]
    pub(crate) fn has_nan(self) -> bool {
        self.min
            .components()
            .into_iter()
            .chain(self.max.components())
            .any(f64::is_nan)
    }
    #[inline]
    pub(crate) fn distance_squared_to_point(self, point: Vec3) -> f64 {
        let distances = Axis::ALL.map(|a| {
            java_max(
                java_max(
                    self.min(a) - point.component(a),
                    point.component(a) - self.max(a),
                ),
                0.0,
            )
        });
        distances[0] * distances[0] + distances[1] * distances[1] + distances[2] * distances[2]
    }
    pub(crate) fn distance_squared_to_box(self, other: Self) -> f64 {
        let distances = Axis::ALL.map(|a| {
            java_max(
                java_max(self.min(a) - other.max(a), other.min(a) - self.max(a)),
                0.0,
            )
        });
        distances[0] * distances[0] + distances[1] * distances[1] + distances[2] * distances[2]
    }
    pub(crate) fn next_deflated(self) -> Self {
        let lo = self.min.components().map(next_up);
        let hi = self.max.components().map(next_down);
        // Bypass `Self::new`: it sorts each axis, so a box at most two
        // ulps wide would come back *inflated* (lo/hi swapped) instead
        // of deflated to empty (min past max on that axis).
        Self {
            min: Vec3::new(lo[0], lo[1], lo[2]),
            max: Vec3::new(hi[0], hi[1], hi[2]),
        }
    }
    fn clip_direction(self, start: Vec3, delta: Vec3, best: &mut f64) -> Option<Direction> {
        let mut result = None;
        // Hoisted out of the per-axis loop: this is the raycast hot path
        // (`VoxelShape::clip`/`sweep`), and the components never change.
        let ds = delta.components();
        let origins = start.components();
        let min = self.min.components();
        let max = self.max.components();
        for axis in Axis::ALL {
            let i = axis as usize;
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            let (plane, face) = if ds[i] > COLLISION_EPSILON {
                (min[i], [Direction::West, Direction::Down, Direction::North][i])
            } else if ds[i] < -COLLISION_EPSILON {
                (max[i], [Direction::East, Direction::Up, Direction::South][i])
            } else {
                continue;
            };
            let t = (plane - origins[i]) / ds[i];
            let u = origins[j] + t * ds[j];
            let v = origins[k] + t * ds[k];
            if 0.0 < t
                && t < *best
                && min[j] - COLLISION_EPSILON < u
                && u < max[j] + COLLISION_EPSILON
                && min[k] - COLLISION_EPSILON < v
                && v < max[k] + COLLISION_EPSILON
            {
                *best = t;
                result = Some(face);
            }
        }
        result
    }
    pub fn clip(self, start: Vec3, end: Vec3) -> Option<Vec3> {
        let delta = start.vector_to(end);
        let mut best = 1.0;
        self.clip_direction(start, delta, &mut best)
            .map(|_| start.add_vector(delta.scale(best)))
    }
    // Parked: no caller yet (`VoxelShape::clip_boxes` is live); see header.
    #[allow(dead_code)]
    pub(crate) fn clip_boxes(
        boxes: impl IntoIterator<Item = Self>,
        start: Vec3,
        end: Vec3,
        block: BlockPos,
    ) -> Option<BlockHit> {
        let delta = start.vector_to(end);
        let mut best = 1.0;
        let mut direction = None;
        for aabb in boxes {
            if let Some(face) = aabb
                .move_by(Vec3::from_block(block))
                .clip_direction(start, delta, &mut best)
            {
                direction = Some(face);
            }
        }
        direction.map(|face| BlockHit {
            location: start.add_vector(delta.scale(best)),
            direction: face,
            block,
            inside: false,
        })
    }
    pub fn collided_along_vector(self, movement: Vec3, boxes: &[Self]) -> bool {
        let start = self.center();
        let end = start.add_vector(movement);
        let amount = self.size().scale(0.5).subtract(Vec3::new(
            COLLISION_EPSILON,
            COLLISION_EPSILON,
            COLLISION_EPSILON,
        ));
        // Hoisted out of the per-box loop: `clip(start, end)` recomputed
        // this same delta for every box and then built the hit point
        // (`start + delta * best`) only for `is_some()` to discard it.
        // `clip_direction` with a fresh `best = 1.0` per box is exactly
        // the predicate `clip` wrapped, so the decision is unchanged
        // bit for bit (including the `end - start` rounding, which is
        // deliberately not replaced by `movement`).
        let delta = start.vector_to(end);
        boxes.iter().any(|b| {
            let b = b.inflate(amount);
            let mut best = 1.0;
            b.contains(end)
                || b.contains(start)
                || b.clip_direction(start, delta, &mut best).is_some()
        })
    }
}

/// Java `Math.min`/`Math.max` and `Mth.clamp`: [`crate::jmath`] is
/// the single owner (NaN propagation and signed-zero ordering live
/// there); geometry callers keep these names through the re-export.
pub(crate) use crate::jmath::{clamp, java_max, java_min};
/// `Mth.floor`, which is `(int) Math.floor(v)`: [`crate::jmath::floor_i32`], where `f64::floor` is
/// a libm call on baseline x86-64.
pub(crate) use crate::jmath::floor_i32;
fn lerp(amount: f64, start: f64, end: f64) -> f64 {
    start + amount * (end - start)
}
fn canonical_bits(value: f64) -> u64 {
    if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    }
}
fn next_up(value: f64) -> f64 {
    if value.is_nan() || value == f64::INFINITY {
        value
    } else if value == 0.0 {
        f64::from_bits(1)
    } else {
        f64::from_bits(if value > 0.0 {
            value.to_bits() + 1
        } else {
            value.to_bits() - 1
        })
    }
}
fn next_down(value: f64) -> f64 {
    -next_up(-value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_i32_is_mths_floor() {
        for v in [
            0.0,
            -0.0,
            0.5,
            -0.5,
            1.0,
            -1.0,
            2.999,
            -2.999,
            1e-300,
            -1e-300,
            16_777_215.5,
            -16_777_215.5,
            // Past the i32 range `(int) Math.floor` saturates (vanilla 26.3's
            // BlockCollisions and BlockPos.containing rely on it).
            2_147_483_647.5,
            2_147_483_648.0,
            -2_147_483_648.0,
            -2_147_483_648.5,
            -2_147_483_649.0,
            3e9,
            -3e9,
            f64::MAX,
            f64::MIN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(floor_i32(v), v.floor() as i32, "{v}");
        }
        assert_eq!(floor_i32(f64::NAN), 0);
        assert_eq!(floor_i32(-3e9), i32::MIN);
        assert_eq!(floor_i32(-2_147_483_648.5), i32::MIN);
    }
    #[test]
    fn ray_faces_and_half_open_bounds() {
        let b = Aabb::block(BlockPos::new(0, 0, 0));
        assert!(b.contains(Vec3::ZERO));
        assert!(!b.contains(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(
            b.clip(Vec3::new(-1.0, 0.5, 0.5), Vec3::new(2.0, 0.5, 0.5)),
            Some(Vec3::new(0.0, 0.5, 0.5))
        );
        assert!(
            b.clip(Vec3::new(0.5, 0.5, 0.5), Vec3::new(2.0, 0.5, 0.5))
                .is_none()
        );
        assert!(
            b.clip(Vec3::new(-1.0, 0.5, 0.5), Vec3::new(0.0, 0.5, 0.5))
                .is_none()
        );
    }
    #[test]
    fn approximate_nearest_ties_tiny_and_non_finite_keep_fallback() {
        let nearest = Direction::approximate_nearest;
        assert_eq!(nearest(Vec3::ZERO), Direction::North);
        // First in Down/Up/North/South/West/East order wins a tie.
        assert_eq!(nearest(Vec3::new(1.0, 1.0, 0.0)), Direction::Up);
        assert_eq!(nearest(Vec3::new(0.0, -2.0, -2.0)), Direction::Down);
        assert_eq!(nearest(Vec3::new(-3.0, 1.0, 2.0)), Direction::West);
        // A dot equal to the tiny initial best does not replace North;
        // the next float up does.
        assert_eq!(
            nearest(Vec3::new(f32::from_bits(1) as f64, 0.0, 0.0)),
            Direction::North
        );
        assert_eq!(
            nearest(Vec3::new(f32::from_bits(2) as f64, 0.0, 0.0)),
            Direction::East
        );
        // Non-finite components poisoned every dot (`inf * 0`), so even
        // a dominant finite axis must not win.
        assert_eq!(
            nearest(Vec3::new(f64::INFINITY, 100.0, 0.0)),
            Direction::North
        );
        assert_eq!(nearest(Vec3::new(100.0, f64::NAN, 0.0)), Direction::North);
        assert_eq!(nearest(Vec3::new(1e300, 100.0, 0.0)), Direction::North);
    }
    #[test]
    fn projected_on_scales_once_by_dot_over_length_squared() {
        // Ordinary projection, and the zero-target fallback.
        assert_eq!(
            Vec3::new(2.0, 3.0, -1.0).projected_on(Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(2.0, 0.0, 0.0)
        );
        assert_eq!(
            Vec3::new(2.0, 3.0, -1.0).projected_on(Vec3::ZERO),
            Vec3::ZERO
        );
        // Last-bit rounding of the single vanilla scale; scaling by
        // the dot and then by the reciprocal gave ...39 here.
        assert_eq!(
            Vec3::new(-4.42, 0.07, -4.63)
                .projected_on(Vec3::new(-0.66, -4.3, -4.09))
                .x,
            -0.39897441219284385
        );
        // `lengthSqr` overflows to infinity while `dot / lengthSqr`
        // is zero, so the projection is zero, not `inf * 0` NaN.
        let projected =
            Vec3::new(1.0, 0.0, 0.0).projected_on(Vec3::new(1e200, 0.0, 0.0));
        assert_eq!(projected, Vec3::ZERO);
        assert!(projected.is_finite());
    }
    #[test]
    fn direction_from_rotation_uses_vanillas_direct_table_angles() {
        let direction = Vec3::direction_from_rotation;
        // Cardinals are exact under the direct form; the shifted
        // form left a ~1e-16 residue on the zero component.
        assert_eq!(direction(0.0, 0.0), Vec3::new(0.0, -0.0, 1.0));
        assert_eq!(direction(0.0, 90.0), Vec3::new(-1.0, -0.0, 0.0));
        assert_eq!(direction(-90.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        // A non-cardinal angle where the shifted form's truncating
        // table index landed a step away (~3e-5 off in x/z): lock
        // the exact float-table result of the direct form.
        assert_eq!(
            direction(30.0, 45.0),
            Vec3::new(
                f64::from(f32::from_bits(0xbf1c_c52e)),
                f64::from(f32::from_bits(0xbeff_fc5f)),
                f64::from(f32::from_bits(0x3f1c_c155)),
            )
        );
    }
    #[test]
    fn ray_clip_diagonal_entry_and_epsilon_graze() {
        let b = Aabb::block(BlockPos::new(0, 0, 0));
        let hit = b
            .clip(Vec3::new(-1.0, -0.5, 0.5), Vec3::new(2.0, 2.0, 0.5))
            .expect("diagonal ray enters through the west face");
        assert!((hit.x - 0.0).abs() < 1e-12, "{hit:?}");
        assert!((hit.y - 1.0 / 3.0).abs() < 1e-12, "{hit:?}");
        assert_eq!(hit.z, 0.5);
        // Grazing within COLLISION_EPSILON of the top edge still hits;
        // twice the epsilon above it misses.
        let graze = 1.0 + COLLISION_EPSILON / 2.0;
        assert_eq!(
            b.clip(Vec3::new(-1.0, graze, 0.5), Vec3::new(2.0, graze, 0.5)),
            Some(Vec3::new(0.0, graze, 0.5))
        );
        let miss = 1.0 + 2.0 * COLLISION_EPSILON;
        assert!(
            b.clip(Vec3::new(-1.0, miss, 0.5), Vec3::new(2.0, miss, 0.5))
                .is_none()
        );
    }
    #[test]
    fn next_deflated_shrinks_and_empties_thin_boxes() {
        let unit = Aabb::block(BlockPos::new(0, 0, 0)).next_deflated();
        assert_eq!(unit.min(Axis::X).to_bits(), 1);
        assert_eq!(unit.max(Axis::X), next_down(1.0));
        assert!(unit.contains(Vec3::new(0.5, 0.5, 0.5)));
        // Zero-thickness: deflating must yield an empty box, not the
        // axis-sorted (inflated) box `Aabb::new` would produce.
        let point = Vec3::new(1.0, 2.0, 3.0);
        let empty = Aabb::new(point, point).next_deflated();
        for axis in Axis::ALL {
            assert!(empty.min(axis) > empty.max(axis), "{axis:?}");
        }
        assert!(!empty.contains(point));
        assert!(!empty.intersects(Aabb::block(BlockPos::new(0, 0, 0))));
    }
    #[test]
    fn component_selects_exact_axis_bits() {
        // Distinct values per axis, including the bit patterns a
        // swapped match arm or an arithmetic shortcut would lose:
        // `-0.0`, a NaN with a payload, and infinity.
        let nan_payload = f64::from_bits(0x7ff8_0000_0000_0001);
        let v = Vec3::new(-0.0, nan_payload, f64::INFINITY);
        assert_eq!(v.component(Axis::X).to_bits(), (-0.0f64).to_bits());
        assert_eq!(v.component(Axis::Y).to_bits(), nan_payload.to_bits());
        assert_eq!(v.component(Axis::Z), f64::INFINITY);
        // `Aabb::min`/`max(axis)` ride on `component`; they must agree
        // with the stored corners on every axis.
        let b = Aabb::new(Vec3::new(1.0, -2.0, 3.0), Vec3::new(4.0, 5.0, -6.0));
        for axis in Axis::ALL {
            assert_eq!(
                b.min(axis).to_bits(),
                b.min_position().components()[axis as usize].to_bits(),
                "{axis:?}"
            );
            assert_eq!(
                b.max(axis).to_bits(),
                b.max_position().components()[axis as usize].to_bits(),
                "{axis:?}"
            );
        }
    }
    #[test]
    fn with_component_replaces_only_the_named_axis_bit_for_bit() {
        // Oracle: the pre-optimization array form.
        fn oracle(v: Vec3, axis: Axis, value: f64) -> Vec3 {
            let mut coordinates = v.components();
            coordinates[axis as usize] = value;
            Vec3::new(coordinates[0], coordinates[1], coordinates[2])
        }
        let nan_payload = f64::from_bits(0x7ff8_0000_0000_0001);
        let bases = [
            Vec3::new(1.0, -2.0, 3.5),
            // Untouched axes must keep `-0.0`/NaN-payload/infinity
            // bits exactly; only the named axis changes.
            Vec3::new(-0.0, nan_payload, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, 0.0, -0.0),
        ];
        for base in bases {
            for axis in Axis::ALL {
                for value in [0.0, -0.0, -7.25, nan_payload, f64::INFINITY] {
                    let got = base.with_component(axis, value);
                    let want = oracle(base, axis, value);
                    for a in Axis::ALL {
                        assert_eq!(
                            got.component(a).to_bits(),
                            want.component(a).to_bits(),
                            "base={base:?} axis={axis:?} value={value:?} checked={a:?}"
                        );
                    }
                    assert_eq!(got.component(axis).to_bits(), value.to_bits());
                }
            }
        }
        // `with_min`/`with_max` ride on `with_component`: an ordinary
        // replacement lands on the named face only, and a replacement
        // crossing the opposite face still sorts through
        // `from_corners` instead of staying inverted.
        let unit = Aabb::block(BlockPos::new(0, 0, 0));
        let raised = unit.with_min(Axis::Y, 0.25);
        assert_eq!(raised.min_position(), Vec3::new(0.0, 0.25, 0.0));
        assert_eq!(raised.max_position(), Vec3::new(1.0, 1.0, 1.0));
        let crossed = unit.with_max(Axis::X, -2.0);
        assert_eq!(crossed.min_position(), Vec3::new(-2.0, 0.0, 0.0));
        assert_eq!(crossed.max_position(), Vec3::new(0.0, 1.0, 1.0));
    }
    #[test]
    fn change_extent_fast_path_matches_sorting_constructor_bit_for_bit() {
        // Oracle: the pre-optimization algorithm (component arrays,
        // then the axis-sorting `Aabb::new` unconditionally).
        fn oracle(b: Aabb, amount: Vec3, contract: bool) -> Aabb {
            let mut min = b.min.components();
            let mut max = b.max.components();
            for (i, v) in amount.components().into_iter().enumerate() {
                if v < 0.0 {
                    min[i] = if contract { min[i] - v } else { min[i] + v };
                } else if v > 0.0 {
                    max[i] = if contract { max[i] - v } else { max[i] + v };
                }
            }
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        }
        let boxes = [
            Aabb::block(BlockPos::new(0, 0, 0)),
            // Signed-zero faces: min (-1, -0, 2), max (-0, +0, 2).
            Aabb::new(Vec3::new(-1.0, -0.0, 2.0), Vec3::new(-0.0, 0.0, 2.0)),
            Aabb::new(
                Vec3::new(f64::NAN, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 1.0),
            ),
            // Inverted (min past max) box from `next_deflated`.
            Aabb::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0)).next_deflated(),
            Aabb::new(
                Vec3::new(-1e308, -1.0, 0.0),
                Vec3::new(1e308, 1.0, 1.0),
            ),
        ];
        let amounts = [
            Vec3::ZERO,
            Vec3::new(-1.0, 2.0, -0.0),
            // Contracts crossing the opposite face must still flip
            // through the sorting constructor, not stay inverted.
            Vec3::new(2.0, -2.0, 0.5),
            Vec3::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(1e308, -1e308, 3.0),
        ];
        for b in boxes {
            for amount in amounts {
                for contract in [false, true] {
                    let got = if contract {
                        b.contract(amount)
                    } else {
                        b.expand_towards(amount)
                    };
                    let want = oracle(b, amount, contract);
                    for axis in Axis::ALL {
                        assert_eq!(
                            got.min(axis).to_bits(),
                            want.min(axis).to_bits(),
                            "min {axis:?} box={b:?} amount={amount:?} contract={contract}"
                        );
                        assert_eq!(
                            got.max(axis).to_bits(),
                            want.max(axis).to_bits(),
                            "max {axis:?} box={b:?} amount={amount:?} contract={contract}"
                        );
                    }
                }
            }
        }
        // The `(+0.0, -0.0)` pair a contract can produce: sorting
        // swaps it to `(-0.0, +0.0)`; the fast path must not keep it.
        let zero = Aabb::new(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(-0.0, 1.0, 1.0))
            .contract(Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(zero.min(Axis::X).to_bits(), (-0.0f64).to_bits());
        assert_eq!(zero.max(Axis::X).to_bits(), 0.0f64.to_bits());
        // Ordinary expansion still moves only the named faces.
        let grown = Aabb::block(BlockPos::new(0, 0, 0))
            .expand_towards(Vec3::new(-0.5, 2.0, 0.0));
        assert_eq!(grown.min_position(), Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(grown.max_position(), Vec3::new(1.0, 3.0, 1.0));
    }
    #[test]
    fn from_corners_fast_path_matches_sorting_constructor_bit_for_bit() {
        // Oracle: the pre-optimization algorithms, which fed every
        // result through the axis-sorting `Aabb::new` unconditionally.
        fn assert_same(got: Aabb, want: Aabb, what: &str, b: Aabb, v: Vec3) {
            for axis in Axis::ALL {
                assert_eq!(
                    got.min(axis).to_bits(),
                    want.min(axis).to_bits(),
                    "{what} min {axis:?} box={b:?} v={v:?}"
                );
                assert_eq!(
                    got.max(axis).to_bits(),
                    want.max(axis).to_bits(),
                    "{what} max {axis:?} box={b:?} v={v:?}"
                );
            }
        }
        let boxes = [
            Aabb::block(BlockPos::new(0, 0, 0)),
            // Signed-zero faces: min (-1, -0, 2), max (-0, +0, 2).
            Aabb::new(Vec3::new(-1.0, -0.0, 2.0), Vec3::new(-0.0, 0.0, 2.0)),
            Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0)),
            // Inverted (min past max) box from `next_deflated`: moving
            // or inflating it must still flip through the sorter.
            Aabb::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0)).next_deflated(),
            Aabb::new(Vec3::new(-1e308, -1.0, 0.0), Vec3::new(1e308, 1.0, 1.0)),
            // Disjoint from the unit block: `intersect` corners cross
            // and must come back sorted, not inverted.
            Aabb::new(Vec3::new(5.0, 5.0, 5.0), Vec3::new(6.0, 6.0, 6.0)),
        ];
        let amounts = [
            Vec3::ZERO,
            Vec3::new(-0.0, 0.0, -1.0),
            // Negative inflate crossing the opposite face.
            Vec3::new(-2.0, -0.5, 3.0),
            Vec3::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY),
            Vec3::new(1e308, -1e308, 0.25),
        ];
        for b in boxes {
            for v in amounts {
                assert_same(
                    b.move_by(v),
                    Aabb::new(b.min.add_vector(v), b.max.add_vector(v)),
                    "move_by",
                    b,
                    v,
                );
                assert_same(
                    b.inflate(v),
                    Aabb::new(
                        Vec3::new(b.min.x - v.x, b.min.y - v.y, b.min.z - v.z),
                        b.max.add_vector(v),
                    ),
                    "inflate",
                    b,
                    v,
                );
                let r = v.reverse();
                assert_same(
                    b.deflate(v),
                    Aabb::new(
                        Vec3::new(b.min.x - r.x, b.min.y - r.y, b.min.z - r.z),
                        b.max.add_vector(r),
                    ),
                    "deflate",
                    b,
                    v,
                );
            }
            for other in boxes {
                assert_same(
                    b.intersect(other),
                    Aabb::new(
                        Vec3::new(
                            java_max(b.min.x, other.min.x),
                            java_max(b.min.y, other.min.y),
                            java_max(b.min.z, other.min.z),
                        ),
                        Vec3::new(
                            java_min(b.max.x, other.max.x),
                            java_min(b.max.y, other.max.y),
                            java_min(b.max.z, other.max.z),
                        ),
                    ),
                    "intersect",
                    b,
                    other.min,
                );
                assert_same(
                    b.union_bounds(other),
                    Aabb::new(
                        Vec3::new(
                            java_min(b.min.x, other.min.x),
                            java_min(b.min.y, other.min.y),
                            java_min(b.min.z, other.min.z),
                        ),
                        Vec3::new(
                            java_max(b.max.x, other.max.x),
                            java_max(b.max.y, other.max.y),
                            java_max(b.max.z, other.max.z),
                        ),
                    ),
                    "union_bounds",
                    b,
                    other.min,
                );
            }
        }
        // Ordinary results still land where geometry says.
        let moved = Aabb::block(BlockPos::new(0, 0, 0)).move_by(Vec3::new(1.0, -2.0, 0.5));
        assert_eq!(moved.min_position(), Vec3::new(1.0, -2.0, 0.5));
        assert_eq!(moved.max_position(), Vec3::new(2.0, -1.0, 1.5));
        let grown = Aabb::block(BlockPos::new(0, 0, 0)).inflate(Vec3::new(0.5, 0.0, 1.0));
        assert_eq!(grown.min_position(), Vec3::new(-0.5, 0.0, -1.0));
        assert_eq!(grown.max_position(), Vec3::new(1.5, 1.0, 2.0));
    }
    #[test]
    fn corner_constructors_match_sorting_constructor_bit_for_bit() {
        // Oracle: the pre-optimization formulas, which fed every
        // result through the axis-sorting `Aabb::new` unconditionally.
        // `block`/`unit_cube`/`of_size`/`encapsulating_blocks`/
        // `with_min`/`with_max` now go through `from_corners`, whose
        // ordered check must fall back to the sorter exactly where
        // sorting is not the identity: the `i32::MAX` offset wrap,
        // NaN, a negative size, a face-crossing replacement, and the
        // `(+0.0, -0.0)` pair the sorter swaps to `(-0.0, +0.0)`.
        fn assert_same(got: Aabb, want: Aabb, what: &str) {
            for axis in Axis::ALL {
                assert_eq!(
                    got.min(axis).to_bits(),
                    want.min(axis).to_bits(),
                    "{what} min {axis:?} got={got:?} want={want:?}"
                );
                assert_eq!(
                    got.max(axis).to_bits(),
                    want.max(axis).to_bits(),
                    "{what} max {axis:?} got={got:?} want={want:?}"
                );
            }
        }
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(-1, -2, -3),
            BlockPos::new(i32::MAX, 0, i32::MIN),
            BlockPos::new(i32::MIN, i32::MAX, -1),
        ] {
            assert_same(
                Aabb::block(pos),
                Aabb::new(Vec3::from_block(pos), Vec3::from_block(pos.offset(1, 1, 1))),
                "block",
            );
        }
        for lower in [
            Vec3::ZERO,
            Vec3::new(-0.0, 1.5, -2.5),
            Vec3::new(f64::NAN, 0.0, f64::INFINITY),
            // `lower + 1.0 == lower` at 2^53: equal corners.
            Vec3::new(9_007_199_254_740_992.0, -1e308, 0.0),
        ] {
            assert_same(
                Aabb::unit_cube(lower),
                Aabb::new(lower, lower.add_vector(Vec3::new(1.0, 1.0, 1.0))),
                "unit_cube",
            );
        }
        for (center, size) in [
            (Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 0.5)),
            // Negative size crosses every face.
            (Vec3::ZERO, Vec3::new(-2.0, 1.0, -0.5)),
            // `(-0.0) - (-0.0) = +0.0` against `(-0.0) + (-0.0) = -0.0`.
            (Vec3::new(-0.0, 0.0, 0.0), Vec3::new(-0.0, 0.0, 2.0)),
            (
                Vec3::new(f64::NAN, 0.0, 0.0),
                Vec3::new(1.0, f64::INFINITY, 1.0),
            ),
        ] {
            assert_same(
                Aabb::of_size(center, size),
                Aabb::new(
                    Vec3::new(
                        center.x - size.x / 2.0,
                        center.y - size.y / 2.0,
                        center.z - size.z / 2.0,
                    ),
                    Vec3::new(
                        center.x + size.x / 2.0,
                        center.y + size.y / 2.0,
                        center.z + size.z / 2.0,
                    ),
                ),
                "of_size",
            );
        }
        for (a, b) in [
            (BlockPos::new(0, 0, 0), BlockPos::new(2, 3, 4)),
            (BlockPos::new(2, 3, 4), BlockPos::new(0, 0, 0)),
            // `max + 1` wraps at `i32::MAX` on the x/z axes.
            (
                BlockPos::new(i32::MIN, 0, 5),
                BlockPos::new(i32::MAX, 1, i32::MAX),
            ),
        ] {
            assert_same(
                Aabb::encapsulating_blocks(a, b),
                Aabb::new(
                    Vec3::from_block(BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))),
                    Vec3::from_block(BlockPos::new(
                        a.x.max(b.x).wrapping_add(1),
                        a.y.max(b.y).wrapping_add(1),
                        a.z.max(b.z).wrapping_add(1),
                    )),
                ),
                "encapsulating_blocks",
            );
        }
        let boxes = [
            Aabb::block(BlockPos::new(0, 0, 0)),
            // Signed-zero max face for the `(+0.0, -0.0)` replacement.
            Aabb::new(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(-0.0, 1.0, 1.0)),
            Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0)),
        ];
        for b in boxes {
            for axis in Axis::ALL {
                for value in [0.5, 2.0, -2.0, 0.0, -0.0, f64::NAN, f64::INFINITY] {
                    let mut lo = b.min.components();
                    lo[axis as usize] = value;
                    assert_same(
                        b.with_min(axis, value),
                        Aabb::new(Vec3::new(lo[0], lo[1], lo[2]), b.max),
                        "with_min",
                    );
                    let mut hi = b.max.components();
                    hi[axis as usize] = value;
                    assert_same(
                        b.with_max(axis, value),
                        Aabb::new(b.min, Vec3::new(hi[0], hi[1], hi[2])),
                        "with_max",
                    );
                }
            }
        }
        // Ordinary results still land where geometry says.
        let block = Aabb::block(BlockPos::new(1, -2, 3));
        assert_eq!(block.min_position(), Vec3::new(1.0, -2.0, 3.0));
        assert_eq!(block.max_position(), Vec3::new(2.0, -1.0, 4.0));
    }
    #[test]
    fn collided_along_vector_matches_clip_composition() {
        // Oracle: the pre-optimization composition, which recomputed
        // the delta inside `clip` per box and discarded the hit point.
        fn oracle(this: Aabb, movement: Vec3, boxes: &[Aabb]) -> bool {
            let start = this.center();
            let end = start.add_vector(movement);
            let amount = this.size().scale(0.5).subtract(Vec3::new(
                COLLISION_EPSILON,
                COLLISION_EPSILON,
                COLLISION_EPSILON,
            ));
            boxes.iter().any(|b| {
                let b = b.inflate(amount);
                b.contains(end) || b.contains(start) || b.clip(start, end).is_some()
            })
        }
        let unit = Aabb::block(BlockPos::new(0, 0, 0));
        let movers = [
            unit,
            // Thinner than `2 * COLLISION_EPSILON`: the inflate amount
            // goes negative and the inflated box must still sort.
            Aabb::new(Vec3::new(0.5, 0.5, 0.5), Vec3::new(0.5, 1.5, 0.5)),
            Aabb::new(Vec3::new(-2.0, -1.0, 3.0), Vec3::new(-1.0, 2.0, 4.5)),
        ];
        let box_sets: [&[Aabb]; 5] = [
            &[],
            &[Aabb::block(BlockPos::new(2, 0, 0))],
            &[
                Aabb::block(BlockPos::new(5, 5, 5)),
                Aabb::block(BlockPos::new(-3, 0, 0)),
                Aabb::block(BlockPos::new(0, 0, 0)),
            ],
            // Inverted (min past max) and NaN boxes: inflate sorts the
            // first, the second must never report a hit.
            &[
                Aabb::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0))
                    .next_deflated(),
                Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0)),
            ],
            &[Aabb::new(Vec3::new(0.25, -1.0, 0.25), Vec3::new(0.75, 0.4, 0.75))],
        ];
        let movements = [
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(-3.0, 0.25, -0.5),
            Vec3::new(0.0, -2.0, 0.0),
            Vec3::new(1e-9, 0.0, 0.0),
            Vec3::new(f64::NAN, 0.0, 0.0),
            Vec3::new(f64::INFINITY, 1.0, 0.0),
        ];
        for this in movers {
            for boxes in box_sets {
                for movement in movements {
                    assert_eq!(
                        this.collided_along_vector(movement, boxes),
                        oracle(this, movement, boxes),
                        "this={this:?} movement={movement:?} boxes={boxes:?}"
                    );
                }
            }
        }
        // Geometry, not just oracle parity: sweeping east into the
        // block at x=2 hits, sweeping west or stopping short misses,
        // and starting inside the inflated box hits with no movement.
        let wall = [Aabb::block(BlockPos::new(2, 0, 0))];
        assert!(unit.collided_along_vector(Vec3::new(3.0, 0.0, 0.0), &wall));
        assert!(!unit.collided_along_vector(Vec3::new(-3.0, 0.0, 0.0), &wall));
        assert!(!unit.collided_along_vector(Vec3::new(0.5, 0.0, 0.0), &wall));
        assert!(unit.collided_along_vector(Vec3::ZERO, &[unit]));
        assert!(!unit.collided_along_vector(Vec3::ZERO, &wall));
    }
    #[test]
    fn center_and_bottom_center_use_vanillas_sum_form() {
        // Ordinary boxes: exact halves, bottom center keeps `min.y`.
        let unit = Aabb::block(BlockPos::new(0, 0, 0));
        assert_eq!(unit.center(), Vec3::new(0.5, 0.5, 0.5));
        assert_eq!(unit.bottom_center(), Vec3::new(0.5, 0.0, 0.5));
        // Vanilla `(min + max) * 0.5`, not `min.lerp(max, 0.5)`: a
        // box spanning `-1e308..=1e308` centers on `0.0`, where the
        // lerp form's `max - min` overflowed to infinity.
        let wide = Aabb::new(
            Vec3::new(-1e308, -2.0, -1e308),
            Vec3::new(1e308, 4.0, 1e308),
        );
        assert_eq!(wide.center(), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(wide.bottom_center(), Vec3::new(0.0, -2.0, 0.0));
        // The mirror overflow is vanilla's too: a degenerate box at
        // `1e308` sums to infinity before the halving (the lerp form
        // returned `1e308` here), so lock that in rather than "fix"
        // it away from vanilla. `bottom_center` still reports the
        // real `min.y`.
        let far = Vec3::new(1e308, 1e308, 1e308);
        let degenerate = Aabb::new(far, far);
        assert_eq!(
            degenerate.center(),
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY)
        );
        assert_eq!(
            degenerate.bottom_center(),
            Vec3::new(f64::INFINITY, 1e308, f64::INFINITY)
        );
        // NaN faces propagate through the sum on that axis only.
        let nan = Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 2.0, 4.0));
        assert!(nan.center().x.is_nan());
        assert_eq!(nan.center().y, 1.0);
        assert_eq!(nan.bottom_center().z, 2.0);
    }
    #[test]
    fn numerical_boundaries() {
        assert_eq!(java_min(0.0, -0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(java_max(0.0, -0.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(Vec3::new(-0.0, 0.0, 0.0).normalize(), Vec3::ZERO);
        assert_ne!(Vec3::new(-0.0, 0.0, 0.0), Vec3::ZERO);
        let b = Aabb::block(BlockPos::new(i32::MAX, 0, 0));
        assert_eq!(b.min(Axis::X), i32::MIN as f64);
        assert_eq!(b.max(Axis::X), i32::MAX as f64);
        assert!(Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0)).has_nan());
    }
}
