//! Pinned `WorldBorder`: extent geometry, tick-driven size interpolation and
//! the damage/warning settings the `/worldborder` command writes and the
//! player outside-border damage tick reads.
//!
//! Live in production: `src/commands.rs` owns this as its `WorldBorder`
//! alias (`size`/`center`/`set_size`/`set_center`, the damage/warning
//! setters, `MAX_SIZE`/`MAX_CENTER`), and `src/server.rs` seeds/reloads the
//! size, feeds `bounds(0.0)` to teleport clamping and calls
//! `outside_damage` from its per-player border tick, so a `/worldborder`
//! change really moves the damage boundary. `collision_shape` and
//! `is_inside_close_to_border` are called from
//! `horizon-client-lib`'s collision scene, but no `src/` caller was found
//! feeding the server border into that scene, so border-wall collision is
//! not proven live in the server yet.
//!
//! Parked (no production caller; compile-demoted below): size
//! interpolation (`lerp_*`/`tick`/`status` — the Bedrock command still sets
//! size instantly and nothing ticks a moving extent), the `min_*`/`max_*`
//! accessors, the damage/warning getters (warning values are stored only;
//! no warning rendering or Bedrock synchronization reads them), and the
//! `is_within_bounds_*`/`clamp_*` helpers. Saved-data codecs and listeners
//! are separate layers. Remaining duplicates outside this file, for the
//! integrator to delete or rewire: the `MAX_SIZE`/`MAX_CENTER` shim in
//! `horizon-client-lib/src/worldborder.rs` and `BorderBounds` in
//! `horizon-world/src/level/portal_travel.rs`, which re-implements
//! contains/clamp over a bounds snapshot instead of this state.
use super::{Aabb, Axis, ShapeError, ShapeOp, Vec3, VoxelShape, clamp, java_max, java_min};
use crate::position::BlockPos;

/// `WorldBorder.MAX_SIZE` (the float 5.999997E7 as a double): the largest
/// diameter `setSize`/`lerpSizeBetween` accept and the fresh-border size.
pub const MAX_SIZE: f64 = 59_999_968.0;
/// The furthest a border centre may sit from the origin (`MAX_SIZE / 2`).
pub const MAX_CENTER: f64 = 29_999_984.0;
/// Vanilla `absoluteMaxSize` default: bounds clamp to `+-` this.
pub(crate) const DEFAULT_ABSOLUTE_MAX: i32 = 29_999_984;

#[derive(Debug)]
pub enum BorderError {
    InvalidParameters,
    Shape(ShapeError),
}
impl std::fmt::Display for BorderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidParameters => f.write_str(
                concat!(
                    "border requires finite nonnegative sizes, finite centers ",
                    "and nonnegative limits/duration"
                ),
            ),
            Self::Shape(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for BorderError {}
impl From<ShapeError> for BorderError {
    fn from(e: ShapeError) -> Self {
        Self::Shape(e)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
pub(crate) enum BorderStatus {
    Stationary,
    Growing,
    Shrinking,
}
#[derive(Clone, Debug)]
enum Extent {
    Static {
        size: f64,
        bounds: [f64; 4],
        shape: VoxelShape,
    },
    Moving {
        from: f64,
        to: f64,
        duration: i64,
        remaining: i64,
        size: f64,
        previous: f64,
    },
}
#[derive(Clone, Debug)]
pub struct BorderGeometry {
    center: [f64; 2],
    absolute_max: i32,
    extent: Extent,
    /// `damagePerBlock` (`/worldborder damage amount`).
    damage_per_block: f64,
    /// `damageSafeZone` (`/worldborder damage buffer`).
    damage_safe_zone: f64,
    /// `warningBlocks` (`/worldborder warning distance`).
    warning_blocks: i32,
    /// `warningTime` in ticks (`/worldborder warning time`, seconds * 20).
    warning_time: i32,
}
impl PartialEq for BorderGeometry {
    /// Semantic equality over the shared border state (the extent's
    /// collision shape is derived from centre/size/absolute-max, so it
    /// is not compared separately).
    fn eq(&self, other: &Self) -> bool {
        // The full extent must match, not just current size/target/remaining:
        // a moving extent's `previous` size drives `bounds(0.0)`, so two
        // borders can share size/target/remaining yet have different bounds.
        let extent_eq = match (&self.extent, &other.extent) {
            (
                Extent::Static {
                    size: a,
                    bounds: a_bounds,
                    ..
                },
                Extent::Static {
                    size: b,
                    bounds: b_bounds,
                    ..
                },
            ) => a == b && a_bounds == b_bounds,
            (
                Extent::Moving {
                    from: a_from,
                    to: a_to,
                    duration: a_duration,
                    remaining: a_remaining,
                    size: a_size,
                    previous: a_previous,
                },
                Extent::Moving {
                    from: b_from,
                    to: b_to,
                    duration: b_duration,
                    remaining: b_remaining,
                    size: b_size,
                    previous: b_previous,
                },
            ) => {
                a_from == b_from
                    && a_to == b_to
                    && a_duration == b_duration
                    && a_remaining == b_remaining
                    && a_size == b_size
                    && a_previous == b_previous
            }
            _ => false,
        };
        self.center == other.center
            && self.absolute_max == other.absolute_max
            && extent_eq
            && self.damage_per_block == other.damage_per_block
            && self.damage_safe_zone == other.damage_safe_zone
            && self.warning_blocks == other.warning_blocks
            && self.warning_time == other.warning_time
    }
}
impl Default for BorderGeometry {
    /// A fresh vanilla border: centred on the origin at `MAX_SIZE`, damage
    /// 0.2 per block past a 5-block safe zone, warning 5 blocks / 15 s.
    fn default() -> Self {
        Self::new([0.0, 0.0], MAX_SIZE, DEFAULT_ABSOLUTE_MAX)
            .expect("the vanilla default border is valid")
    }
}
impl BorderGeometry {
    pub fn new(center: [f64; 2], size: f64, absolute_max: i32) -> Result<Self, BorderError> {
        if !center.into_iter().all(f64::is_finite)
            || !size.is_finite()
            || size < 0.0
            || absolute_max < 0
        {
            return Err(BorderError::InvalidParameters);
        }
        Ok(Self {
            center,
            absolute_max,
            extent: Self::stationary(center, size, absolute_max)?,
            damage_per_block: 0.2,
            damage_safe_zone: 5.0,
            warning_blocks: 5,
            warning_time: 15,
        })
    }
    fn stationary(center: [f64; 2], size: f64, absolute_max: i32) -> Result<Extent, BorderError> {
        let bounds = Self::extent_bounds(center, size, absolute_max);
        Ok(Extent::Static {
            size,
            bounds,
            shape: Self::shape_for(bounds)?,
        })
    }
    fn extent_bounds(center: [f64; 2], size: f64, absolute_max: i32) -> [f64; 4] {
        let limit = f64::from(absolute_max);
        let lower = f64::from(-absolute_max);
        [
            clamp(center[0] - size / 2.0, lower, limit),
            clamp(center[1] - size / 2.0, lower, limit),
            clamp(center[0] + size / 2.0, lower, limit),
            clamp(center[1] + size / 2.0, lower, limit),
        ]
    }
    fn shape_for([min_x, min_z, max_x, max_z]: [f64; 4]) -> Result<VoxelShape, ShapeError> {
        let infinity = VoxelShape::from_box(Aabb::new(
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        ))?;
        let inside = VoxelShape::from_box(Aabb::new(
            Vec3::new(min_x.floor(), f64::NEG_INFINITY, min_z.floor()),
            Vec3::new(max_x.ceil(), f64::INFINITY, max_z.ceil()),
        ))?;
        infinity.join(&inside, ShapeOp::ONLY_FIRST)
    }
    pub fn center(&self) -> [f64; 2] {
        self.center
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn absolute_max(&self) -> i32 {
        self.absolute_max
    }
    pub fn set_center(&mut self, center: [f64; 2]) -> Result<(), BorderError> {
        if !center.into_iter().all(f64::is_finite) {
            return Err(BorderError::InvalidParameters);
        }
        if let Extent::Static { size, .. } = self.extent {
            self.extent = Self::stationary(center, size, self.absolute_max)?;
        }
        self.center = center;
        Ok(())
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn set_absolute_max(&mut self, limit: i32) -> Result<(), BorderError> {
        if limit < 0 {
            return Err(BorderError::InvalidParameters);
        }
        if let Extent::Static { size, .. } = self.extent {
            self.extent = Self::stationary(self.center, size, limit)?;
        }
        self.absolute_max = limit;
        Ok(())
    }
    pub fn set_size(&mut self, size: f64) -> Result<(), BorderError> {
        if !size.is_finite() || size < 0.0 {
            return Err(BorderError::InvalidParameters);
        }
        self.extent = Self::stationary(self.center, size, self.absolute_max)?;
        Ok(())
    }
    /// Native start/end tick timestamps cancel in the exposed speed calculation;
    /// progress itself advances by one per tick, independently of wall time.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn lerp_size_between(
        &mut self,
        from: f64,
        to: f64,
        duration: i64,
    ) -> Result<(), BorderError> {
        if !from.is_finite() || !to.is_finite() || from < 0.0 || to < 0.0 || duration < 0 {
            return Err(BorderError::InvalidParameters);
        }
        if from == to || duration == 0 {
            return self.set_size(to);
        }
        let size = Self::moving_size(from, to, duration, duration);
        self.extent = Extent::Moving {
            from,
            to,
            duration,
            remaining: duration,
            size,
            previous: size,
        };
        Ok(())
    }
    fn moving_size(from: f64, to: f64, duration: i64, remaining: i64) -> f64 {
        let fraction = (duration as f64 - remaining as f64) / duration as f64;
        if fraction < 1.0 {
            from + fraction * (to - from)
        } else {
            to
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn tick(&mut self) -> Result<(), BorderError> {
        if let Extent::Moving {
            from,
            to,
            duration,
            remaining,
            size,
            previous,
        } = &mut self.extent
        {
            *remaining = remaining.wrapping_sub(1);
            *previous = *size;
            *size = Self::moving_size(*from, *to, *duration, *remaining);
            if *remaining <= 0 {
                self.extent = Self::stationary(self.center, *to, self.absolute_max)?;
            }
        }
        Ok(())
    }
    pub fn size(&self) -> f64 {
        match self.extent {
            Extent::Static { size, .. } | Extent::Moving { size, .. } => size,
        }
    }
    pub(crate) fn lerp_target(&self) -> f64 {
        match self.extent {
            Extent::Static { size, .. } => size,
            Extent::Moving { to, .. } => to,
        }
    }
    pub(crate) fn lerp_time(&self) -> i64 {
        match self.extent {
            Extent::Static { .. } => 0,
            Extent::Moving { remaining, .. } => remaining,
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn lerp_speed(&self) -> f64 {
        match self.extent {
            Extent::Static { .. } => 0.0,
            Extent::Moving {
                from, to, duration, ..
            } => (from - to).abs() / duration as f64,
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn status(&self) -> BorderStatus {
        match self.extent {
            Extent::Static { .. } => BorderStatus::Stationary,
            Extent::Moving { from, to, .. } => {
                if to < from {
                    BorderStatus::Shrinking
                } else {
                    BorderStatus::Growing
                }
            }
        }
    }
    /// [minX, minZ, maxX, maxZ]. Ordinary collision bounds use partial_tick=0,
    /// hence the previous size while moving. Static extents ignore partial_tick.
    pub fn bounds(&self, partial_tick: f32) -> [f64; 4] {
        match self.extent {
            Extent::Static { bounds, .. } => bounds,
            Extent::Moving { size, previous, .. } => Self::extent_bounds(
                self.center,
                previous + f64::from(partial_tick) * (size - previous),
                self.absolute_max,
            ),
        }
    }
    pub fn collision_shape(&self) -> Result<VoxelShape, ShapeError> {
        match &self.extent {
            Extent::Static { shape, .. } => Ok(shape.clone()),
            Extent::Moving { .. } => Self::shape_for(self.bounds(0.0)),
        }
    }
    pub(crate) fn distance_to_border(&self, x: f64, z: f64) -> f64 {
        let [min_x, min_z, max_x, max_z] = self.bounds(0.0);
        java_min(
            java_min(java_min(x - min_x, max_x - x), z - min_z),
            max_z - z,
        )
    }
    pub fn is_within_bounds(&self, x: f64, z: f64, margin: f64) -> bool {
        let [min_x, min_z, max_x, max_z] = self.bounds(0.0);
        x >= min_x - margin && x < max_x + margin && z >= min_z - margin && z < max_z + margin
    }
    /// `getMinX`/`getMinZ`/`getMaxX`/`getMaxZ` at `partial_tick`.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn min_x(&self, partial_tick: f32) -> f64 {
        self.bounds(partial_tick)[0]
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn min_z(&self, partial_tick: f32) -> f64 {
        self.bounds(partial_tick)[1]
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn max_x(&self, partial_tick: f32) -> f64 {
        self.bounds(partial_tick)[2]
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn max_z(&self, partial_tick: f32) -> f64 {
        self.bounds(partial_tick)[3]
    }
    /// `WorldBorder.isWithinBounds(BlockPos)`: the half-open x/z box.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn is_within_bounds_block(&self, pos: BlockPos) -> bool {
        self.is_within_bounds(f64::from(pos.x), f64::from(pos.z), 0.0)
    }
    /// `WorldBorder.isWithinBounds(AABB)`: both corners, the far one pulled
    /// in by 1.0E-5F.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn is_within_bounds_box(&self, bounds: Aabb) -> bool {
        let margin = f64::from(1.0e-5_f32);
        self.is_within_bounds(bounds.min(Axis::X), bounds.min(Axis::Z), 0.0)
            && self.is_within_bounds(
                bounds.max(Axis::X) - margin,
                bounds.max(Axis::Z) - margin,
                0.0,
            )
    }
    /// `WorldBorder.clampToBounds(x, y, z)`.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn clamp_to_bounds(&self, x: f64, y: f64, z: f64) -> BlockPos {
        let [min_x, min_z, max_x, max_z] = self.bounds(0.0);
        let margin = f64::from(1.0e-5_f32);
        BlockPos::new(
            clamp(x, min_x, max_x - margin).floor() as i32,
            y.floor() as i32,
            clamp(z, min_z, max_z - margin).floor() as i32,
        )
    }
    /// `WorldBorder.clampVec3ToBound`: pull a position 1.0E-5F inside the
    /// far edges (teleport/portal destinations).
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn clamp_vec3_to_bound(&self, pos: Vec3) -> Vec3 {
        let [min_x, min_z, max_x, max_z] = self.bounds(0.0);
        let margin = f64::from(1.0e-5_f32);
        Vec3::new(
            clamp(pos.x, min_x, max_x - margin),
            pos.y,
            clamp(pos.z, min_z, max_z - margin),
        )
    }
    /// `/worldborder set|add <size> <time>`: `lerpSizeBetween(getSize(), to,
    /// ticks)` from the size in flight right now.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn lerp_size_to(&mut self, to: f64, duration: i64) -> Result<(), BorderError> {
        self.lerp_size_between(self.size(), to, duration)
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn damage_per_block(&self) -> f64 {
        self.damage_per_block
    }
    /// `setDamagePerBlock`; the command layer bounds the value, as vanilla.
    pub fn set_damage_per_block(&mut self, amount: f64) {
        self.damage_per_block = amount;
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn damage_safe_zone(&self) -> f64 {
        self.damage_safe_zone
    }
    pub fn set_damage_safe_zone(&mut self, buffer: f64) {
        self.damage_safe_zone = buffer;
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn warning_blocks(&self) -> i32 {
        self.warning_blocks
    }
    pub fn set_warning_blocks(&mut self, blocks: i32) {
        self.warning_blocks = blocks;
    }
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn warning_time(&self) -> i32 {
        self.warning_time
    }
    pub fn set_warning_time(&mut self, ticks: i32) {
        self.warning_time = ticks;
    }
    /// The vanilla outside-border hurt amount for a player at (`x`, `z`):
    /// `max(1, floor(-distance - safeZone) * damagePerBlock)` once the
    /// distance to the border is past the safe zone, else no hurt. The
    /// caller's hurt/invulnerability cadence decides how often it lands.
    pub fn outside_damage(&self, x: f64, z: f64) -> Option<f64> {
        let distance = self.distance_to_border(x, z);
        if distance < -self.damage_safe_zone {
            Some(java_max(
                1.0,
                (-distance - self.damage_safe_zone).floor() * self.damage_per_block,
            ))
        } else {
            None
        }
    }
    pub fn is_inside_close_to_border(&self, entity_x: f64, entity_z: f64, bounds: Aabb) -> bool {
        let size = bounds.size();
        let margin = java_max(java_max(size.x.abs(), size.z.abs()), 1.0);
        self.distance_to_border(entity_x, entity_z) < margin * 2.0
            && self.is_within_bounds(entity_x, entity_z, margin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_parameters_leave_existing_extent_unchanged() {
        let mut border = BorderGeometry::new([1.0, 2.0], 10.0, 100).unwrap();
        let bounds = border.bounds(0.0);
        assert!(border.set_center([f64::NAN, 0.0]).is_err());
        assert!(border.set_size(-1.0).is_err());
        assert!(border.set_size(f64::INFINITY).is_err());
        assert!(border.set_absolute_max(-1).is_err());
        assert!(border.lerp_size_between(10.0, 20.0, -1).is_err());
        assert!(border.lerp_size_between(10.0, f64::NAN, 1).is_err());
        assert_eq!(border.bounds(0.0), bounds);
        assert_eq!(border.center(), [1.0, 2.0]);
        assert_eq!(border.size(), 10.0);
        assert_eq!(border.status(), BorderStatus::Stationary);
    }
    #[test]
    fn default_is_the_fresh_vanilla_border() {
        let border = BorderGeometry::default();
        assert_eq!(border.center(), [0.0, 0.0]);
        assert_eq!(border.size(), MAX_SIZE);
        assert_eq!(border.absolute_max(), DEFAULT_ABSOLUTE_MAX);
        assert_eq!(border.bounds(0.0), [-MAX_CENTER, -MAX_CENTER, MAX_CENTER, MAX_CENTER]);
        assert_eq!(border.damage_per_block(), 0.2);
        assert_eq!(border.damage_safe_zone(), 5.0);
        assert_eq!(border.warning_blocks(), 5);
        assert_eq!(border.warning_time(), 15);
        assert_eq!(border.outside_damage(0.0, 0.0), None);
    }
    #[test]
    fn lerp_ticks_from_current_size_and_zero_duration_is_immediate() {
        let mut border = BorderGeometry::new([0.0, 0.0], 100.0, 1000).unwrap();
        border.lerp_size_to(20.0, 4).unwrap();
        assert_eq!(border.status(), BorderStatus::Shrinking);
        assert_eq!(border.lerp_target(), 20.0);
        assert_eq!(border.lerp_time(), 4);
        assert_eq!(border.lerp_speed(), 20.0);
        // Bounds at partial_tick 0 use the previous size while moving.
        assert_eq!(border.bounds(0.0), [-50.0, -50.0, 50.0, 50.0]);
        border.tick().unwrap();
        assert_eq!(border.size(), 80.0);
        assert_eq!(border.bounds(0.0), [-50.0, -50.0, 50.0, 50.0]);
        assert_eq!(border.bounds(1.0), [-40.0, -40.0, 40.0, 40.0]);
        for _ in 0..3 {
            border.tick().unwrap();
        }
        assert_eq!(border.status(), BorderStatus::Stationary);
        assert_eq!(border.size(), 20.0);
        assert_eq!(border.bounds(0.0), [-10.0, -10.0, 10.0, 10.0]);
        border.lerp_size_to(60.0, 0).unwrap();
        assert_eq!(border.status(), BorderStatus::Stationary);
        assert_eq!(border.size(), 60.0);
    }
    #[test]
    fn contains_clamp_and_outside_damage_match_vanilla() {
        let mut border = BorderGeometry::new([10.0, -10.0], 20.0, 1000).unwrap();
        // Half-open: min edge inside, max edge outside.
        assert!(border.is_within_bounds_block(BlockPos::new(0, 64, -20)));
        assert!(!border.is_within_bounds_block(BlockPos::new(20, 64, -10)));
        assert!(border.is_within_bounds_box(Aabb::new(
            Vec3::new(0.0, 0.0, -20.0),
            Vec3::new(20.0, 2.0, 0.0)
        )));
        assert!(!border.is_within_bounds_box(Aabb::new(
            Vec3::new(-0.5, 0.0, -20.0),
            Vec3::new(20.0, 2.0, 0.0)
        )));
        assert_eq!(border.clamp_to_bounds(99.0, 64.7, -99.0), BlockPos::new(19, 64, -20));
        let clamped = border.clamp_vec3_to_bound(Vec3::new(99.0, 64.0, 99.0));
        assert!(clamped.x < 20.0 && clamped.x > 19.9999 && clamped.z < 0.0);
        assert_eq!(border.distance_to_border(10.0, -10.0), 10.0);
        // 4 blocks past the edge is inside the 5-block safe zone; 8 past
        // hurts floor(8 - 5) * 0.2, floored up to the vanilla minimum 1.
        assert_eq!(border.outside_damage(24.0, -10.0), None);
        assert_eq!(border.outside_damage(28.0, -10.0), Some(1.0));
        border.set_damage_per_block(2.0);
        border.set_damage_safe_zone(1.0);
        border.set_warning_blocks(9);
        border.set_warning_time(40);
        assert_eq!(border.outside_damage(28.0, -10.0), Some(14.0));
        assert_eq!(border.warning_blocks(), 9);
        assert_eq!(border.warning_time(), 40);
    }
    #[test]
    fn equality_distinguishes_moving_extents_with_different_previous_size() {
        // Same current size, target and remaining time, but the first border
        // ticked down from 100 (previous size 100) while the second started
        // at 90 (previous size 90), so their bounds(0.0) differ and they
        // must not compare equal.
        let mut ticked = BorderGeometry::new([0.0, 0.0], 100.0, 1000).unwrap();
        ticked.lerp_size_between(100.0, 0.0, 10).unwrap();
        ticked.tick().unwrap();
        let mut fresh = BorderGeometry::new([0.0, 0.0], 90.0, 1000).unwrap();
        fresh.lerp_size_between(90.0, 0.0, 9).unwrap();
        assert_eq!(ticked.size(), fresh.size());
        assert_eq!(ticked.lerp_target(), fresh.lerp_target());
        assert_eq!(ticked.lerp_time(), fresh.lerp_time());
        assert_ne!(ticked.bounds(0.0), fresh.bounds(0.0));
        assert_ne!(ticked, fresh);
        assert_eq!(ticked, ticked.clone());
    }
}
