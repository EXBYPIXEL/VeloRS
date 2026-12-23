//! Voxel-shape rotation: `Shapes.rotate` driven by an `OctahedralGroup`
//! symmetry, harmonized to this crate's `VoxelShape` representation.
//!
//! NOT live in production: nothing outside this file's unit tests calls
//! `ShapeRotation` or `VoxelShape::rotated`. The type is only re-exported
//! `pub(crate)` through `geometry/shape.rs` and `geometry/mod.rs`, so it
//! cannot even be named by other crates, and it has no output effect yet.
//! Wiring is integrator-owned (shared caller files): either add a caller
//! inside `horizon-core` geometry, or promote the re-exports and `rotated`
//! to `pub` there and call it from directional block-shape derivation.
//! No duplicate voxel-shape rotation exists elsewhere in the live tree
//! (the other `rotated` methods rotate directions/placements, not shapes).
//! The `dead_code` allowances below exist only until that wiring lands;
//! remove them in the same change that adds the production caller.

use super::{ShapeError, VoxelShape, volume};
use crate::geometry::Axis;

/// One of the 48 octahedral symmetries of a unit cube (`OctahedralGroup`),
/// described by which source axis each new axis `[X, Y, Z]` comes from and
/// whether that new axis is flipped about `0.5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
pub(crate) struct ShapeRotation {
    axes: [Axis; 3],
    flips: [bool; 3],
}

#[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
impl ShapeRotation {
    /// The identity symmetry (no permutation, no axis flip).
    pub(crate) const IDENTITY: Self = Self {
        axes: [Axis::X, Axis::Y, Axis::Z],
        flips: [false; 3],
    };

    /// Constructs a symmetry from the source axis for each new `[X, Y, Z]`
    /// axis and whether each new axis is reversed about `0.5`.
    /// Returns `None` if any source axis is repeated.
    pub(crate) const fn try_new(axes: [Axis; 3], flips: [bool; 3]) -> Option<Self> {
        let a = axes[0] as usize;
        let b = axes[1] as usize;
        let c = axes[2] as usize;
        if a == b || a == c || b == c {
            return None;
        }
        Some(Self { axes, flips })
    }

    /// The source axis mapped to each new `[X, Y, Z]` axis.
    #[inline]
    pub(crate) const fn axes(self) -> [Axis; 3] {
        self.axes
    }

    /// Whether each new `[X, Y, Z]` axis is flipped about `0.5`.
    #[inline]
    pub(crate) const fn flips(self) -> [bool; 3] {
        self.flips
    }

    /// Whether this symmetry leaves every axis unpermuted and unflipped.
    #[inline]
    pub(crate) const fn is_identity(self) -> bool {
        (self.axes[0] as usize) == 0
            && (self.axes[1] as usize) == 1
            && (self.axes[2] as usize) == 2
            && !self.flips[0]
            && !self.flips[1]
            && !self.flips[2]
    }

    /// `OctahedralGroup.compose`: the symmetry that applies `other`
    /// first and then `self`, so a shape rotated by `other` and then by
    /// `self` equals the shape rotated once by `self.compose(other)`.
    pub(crate) const fn compose(self, other: Self) -> Self {
        let mut axes = [Axis::X; 3];
        let mut flips = [false; 3];
        let mut i = 0;
        while i < 3 {
            let mid = self.axes[i] as usize;
            axes[i] = other.axes[mid];
            flips[i] = self.flips[i] != other.flips[mid];
            i += 1;
        }
        Self { axes, flips }
    }

    /// `OctahedralGroup.inverse`: the symmetry that undoes `self`, so
    /// `self.compose(self.inverse())` and `self.inverse().compose(self)`
    /// are both the identity.
    pub(crate) const fn inverse(self) -> Self {
        let mut axes = [Axis::X; 3];
        let mut flips = [false; 3];
        let mut i = 0;
        while i < 3 {
            let src = self.axes[i] as usize;
            axes[src] = [Axis::X, Axis::Y, Axis::Z][i];
            flips[src] = self.flips[i];
            i += 1;
        }
        Self { axes, flips }
    }
}

impl VoxelShape {
    /// `Shapes.rotate` about the block's centre `(0.5, 0.5, 0.5)`.
    ///
    /// Cells move by the axis permutation and its flips; a flipped axis's
    /// coordinates are `1.0 - v` read from the top down, exactly as
    /// `Shapes.invert` computes them (`-(v - 0.5) + 0.5` rounds differently
    /// for small coordinates). Cube shapes
    /// stay cube shapes and array shapes keep their coordinate ranges.
    /// Identity, and any empty shape (canonical or not), return the same
    /// shape with the same identity, as `Shapes.rotate` returns its input
    /// untouched in both cases.
    #[cfg_attr(not(test), allow(dead_code))] // no production caller yet; see header
    pub(crate) fn rotated(&self, rotation: ShapeRotation) -> Result<Self, ShapeError> {
        if rotation.is_identity() || self.is_empty() {
            return Ok(self.clone());
        }
        let old_sizes = self.sizes();
        let axes = rotation.axes();
        let flips = rotation.flips();
        let new_sizes = std::array::from_fn(|i| old_sizes[axes[i] as usize]);
        let count = volume(new_sizes)?;
        let mut occupied = Vec::with_capacity(count);
        for x in 0..new_sizes[0] {
            for y in 0..new_sizes[1] {
                for z in 0..new_sizes[2] {
                    let new_pos = [x, y, z];
                    let mut src_pos = [0i32; 3];
                    for new_axis in 0..3 {
                        let src_axis = axes[new_axis] as usize;
                        let coord = if flips[new_axis] {
                            new_sizes[new_axis] - 1 - new_pos[new_axis]
                        } else {
                            new_pos[new_axis]
                        };
                        src_pos[src_axis] = coord as i32;
                    }
                    occupied.push(self.is_full(src_pos[0], src_pos[1], src_pos[2]));
                }
            }
        }
        if self.is_cube() {
            return Self::from_cube(new_sizes, &occupied);
        }
        let old_coordinate_cubes = self.cube_coordinate_axes();
        let new_coordinate_cubes = std::array::from_fn(|i| old_coordinate_cubes[axes[i] as usize]);
        let new_coords = std::array::from_fn(|i| {
            let src = self.coordinates(axes[i]);
            if new_coordinate_cubes[i] {
                src.to_vec()
            } else if flips[i] {
                src.iter().rev().map(|&v| 1.0 - v).collect()
            } else {
                src.to_vec()
            }
        });
        Self::build(new_coords, &occupied, false, new_coordinate_cubes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Aabb, ShapeOp, Vec3};

    #[test]
    fn repeated_axis_is_refused() {
        assert!(ShapeRotation::try_new([Axis::X, Axis::X, Axis::Z], [false; 3]).is_none());
        assert!(ShapeRotation::try_new([Axis::X, Axis::Y, Axis::X], [false; 3]).is_none());
        assert!(ShapeRotation::try_new([Axis::Y, Axis::Z, Axis::Z], [false; 3]).is_none());
        assert!(ShapeRotation::IDENTITY.is_identity());
    }

    #[test]
    fn quarter_turn_cube_cell_and_four_turns_return_to_start() {
        // 90 degrees about Y: (x, y, z) -> (1 - z, y, x).
        let rot_y =
            ShapeRotation::try_new([Axis::Z, Axis::Y, Axis::X], [true, false, false]).unwrap();
        let start = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, 0.25),
        ))
        .unwrap();
        assert!(start.is_cube());

        let once = start.rotated(rot_y).unwrap();
        assert!(once.is_cube());
        assert_eq!(
            once.boxes(),
            &[Aabb::new(
                Vec3::new(0.75, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 0.5)
            )]
        );

        let full_circle = once
            .rotated(rot_y)
            .unwrap()
            .rotated(rot_y)
            .unwrap()
            .rotated(rot_y)
            .unwrap();
        assert!(full_circle.is_cube());
        assert_eq!(full_circle.boxes(), start.boxes());
    }

    #[test]
    fn flipped_axis_reverses_array_coordinates_about_half() {
        let flip_x =
            ShapeRotation::try_new([Axis::X, Axis::Y, Axis::Z], [true, false, false]).unwrap();
        // Coordinates outside 1/8 grid so it stays an array shape.
        let shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::new(0.3, 1.0, 1.0),
        ))
        .unwrap();
        assert!(!shape.is_cube());

        let flipped = shape.rotated(flip_x).unwrap();
        assert!(!flipped.is_cube());
        assert_eq!(
            flipped.coordinates(Axis::X),
            &[1.0 - 0.3, 1.0 - 0.1]
        );
    }

    #[test]
    fn flipped_small_coordinate_matches_vanilla_invert_bit_for_bit() {
        let flip_x =
            ShapeRotation::try_new([Axis::X, Axis::Y, Axis::Z], [true, false, false]).unwrap();
        // ~0.002535: `-(v - 0.5) + 0.5` lands one ulp above `1.0 - v`,
        // the value vanilla `Shapes.invert` produces.
        let v = f64::from_bits(0x3f64_c50c_beea_ac97);
        assert_ne!((-(v - 0.5) + 0.5).to_bits(), (1.0 - v).to_bits());
        let shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(v, 0.0, 0.0),
            Vec3::new(0.3, 1.0, 1.0),
        ))
        .unwrap();
        assert!(!shape.is_cube());

        let flipped = shape.rotated(flip_x).unwrap();
        assert_eq!(flipped.coordinates(Axis::X), &[1.0 - 0.3, 1.0 - v]);
    }

    #[test]
    fn identity_and_empty_preserve_identities() {
        let rot =
            ShapeRotation::try_new([Axis::Z, Axis::Y, Axis::X], [true, false, false]).unwrap();
        let empty = VoxelShape::empty();
        assert!(empty.rotated(rot).unwrap().same_identity(&empty));

        let box_shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.1, 0.2, 0.3),
            Vec3::new(0.4, 0.5, 0.6),
        ))
        .unwrap();
        assert!(
            box_shape
                .rotated(ShapeRotation::IDENTITY)
                .unwrap()
                .same_identity(&box_shape)
        );
    }

    #[test]
    fn non_canonical_empty_shape_keeps_its_own_identity() {
        let rot =
            ShapeRotation::try_new([Axis::Z, Axis::Y, Axis::X], [true, false, false]).unwrap();
        // An empty grid that is not the shared `Shapes.empty()` singleton:
        // `Shapes.rotate` returns its input, not the canonical empty.
        let empty = VoxelShape::from_grid(
            [vec![0.25, 0.75], vec![0.0, 1.0], vec![0.0, 1.0]],
            &[false],
        )
        .unwrap();
        assert!(empty.is_empty());
        assert!(!empty.same_identity(&VoxelShape::empty()));
        assert!(empty.rotated(rot).unwrap().same_identity(&empty));
    }

    #[test]
    fn all_48_symmetries_compose_and_invert_as_a_group() {
        // Dyadic sixteenths: flips about 0.5 are exact, so a symmetry
        // followed by its inverse restores the boxes bit for bit, while
        // the off-eighth bounds keep this an array shape.
        let shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.0625, 0.1875, 0.3125),
            Vec3::new(0.4375, 0.9375, 0.6875),
        ))
        .unwrap();
        let perms = [
            [Axis::X, Axis::Y, Axis::Z],
            [Axis::X, Axis::Z, Axis::Y],
            [Axis::Y, Axis::X, Axis::Z],
            [Axis::Y, Axis::Z, Axis::X],
            [Axis::Z, Axis::X, Axis::Y],
            [Axis::Z, Axis::Y, Axis::X],
        ];
        let mut count = 0;
        for axes in perms {
            for bits in 0..8u8 {
                let flips = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0];
                let rot = ShapeRotation::try_new(axes, flips).unwrap();
                count += 1;
                assert!(rot.compose(rot.inverse()).is_identity());
                assert!(rot.inverse().compose(rot).is_identity());
                assert!(ShapeRotation::IDENTITY.compose(rot) == rot);
                assert!(rot.compose(ShapeRotation::IDENTITY) == rot);
                // Rotating by a symmetry and then its inverse restores the
                // original boxes, and one composed rotation matches the
                // two-step rotation box for box.
                let restored = shape
                    .rotated(rot)
                    .unwrap()
                    .rotated(rot.inverse())
                    .unwrap();
                assert_eq!(restored.boxes(), shape.boxes());
                let quarter =
                    ShapeRotation::try_new([Axis::Z, Axis::Y, Axis::X], [true, false, false])
                        .unwrap();
                let two_step = shape.rotated(rot).unwrap().rotated(quarter).unwrap();
                let one_step = shape.rotated(quarter.compose(rot)).unwrap();
                assert_eq!(one_step.boxes(), two_step.boxes());
            }
        }
        assert_eq!(count, 48);
    }

    #[test]
    fn large_negative_bounds_flip_to_tied_coordinates_and_optimize_cleanly() {
        let flip_x =
            ShapeRotation::try_new([Axis::X, Axis::Y, Axis::Z], [true, false, false]).unwrap();
        let shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(-9007199254740992.0, 0.0, 0.0),
            Vec3::new(-9007199254740991.0, 1.0, 1.0),
        ))
        .unwrap();
        let flipped = shape.rotated(flip_x).unwrap();
        assert_eq!(
            flipped.coordinates(Axis::X),
            &[9007199254740992.0, 9007199254740992.0]
        );
        let opt = flipped.optimized().unwrap();
        assert!(opt.same_identity(&VoxelShape::empty()));
        let joined = flipped.join(&VoxelShape::block(), ShapeOp::OR).unwrap();
        assert_eq!(joined.boxes(), VoxelShape::block().boxes());
    }
}
