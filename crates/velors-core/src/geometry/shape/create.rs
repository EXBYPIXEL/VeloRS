use super::{ShapeError, ShapeOp, VoxelShape};
use crate::geometry::{Aabb, Axis, COLLISION_EPSILON};

impl VoxelShape {
    /// Shapes.create(AABB): thin-box rejection and up to 1/8 cube quantization.
    pub fn from_box(aabb: Aabb) -> Result<Self, ShapeError> {
        if aabb.has_nan() {
            return Err(ShapeError::InvalidCoordinates);
        }
        if Axis::ALL
            .into_iter()
            .any(|axis| aabb.max(axis) - aabb.min(axis) < COLLISION_EPSILON)
        {
            return Ok(Self::empty());
        }
        let bits = Axis::ALL.map(|axis| find_bits(aabb.min(axis), aabb.max(axis)));
        if bits.iter().any(Option::is_none) {
            if Axis::ALL
                .into_iter()
                .any(|axis| aabb.min(axis) >= aabb.max(axis))
            {
                return Err(ShapeError::InvalidCoordinates);
            }
            return Ok(Self::single_box_or_complex(
                aabb,
                [
                    [aabb.min(Axis::X), aabb.max(Axis::X)],
                    [aabb.min(Axis::Y), aabb.max(Axis::Y)],
                    [aabb.min(Axis::Z), aabb.max(Axis::Z)],
                ],
            ));
        }
        let bits = bits.map(Option::unwrap);
        if bits == [0, 0, 0] {
            return Ok(Self::block());
        }
        let sizes = bits.map(|bits| 1usize << bits);
        let lo = std::array::from_fn::<_, 3, _>(|i| {
            round_small(aabb.min(Axis::ALL[i]) * sizes[i] as f64) as usize
        });
        let hi = std::array::from_fn::<_, 3, _>(|i| {
            round_small(aabb.max(Axis::ALL[i]) * sizes[i] as f64) as usize
        });
        // At most 8 cells per axis, so occupancy always fits on the stack;
        // a heap Vec here allocated on every quantized shape creation.
        let mut occupied = [false; 512];
        let mut index = 0;
        for x in 0..sizes[0] {
            for y in 0..sizes[1] {
                for z in 0..sizes[2] {
                    occupied[index] = x >= lo[0]
                        && x < hi[0]
                        && y >= lo[1]
                        && y < hi[1]
                        && z >= lo[2]
                        && z < hi[2];
                    index += 1;
                }
            }
        }
        Self::from_cube(sizes, &occupied[..index])?
            .with_discrete_bounds(lo.map(|v| v as i32), hi.map(|v| v as i32))
    }
    /// VoxelShape.optimize, reconstructing greedy boxes in vanilla order.
    pub fn optimized(&self) -> Result<Self, ShapeError> {
        let mut result = Self::empty();
        for aabb in self.boxes() {
            let part = Self::from_box(*aabb)?;
            result = result.join_unoptimized(&part, ShapeOp::OR)?;
        }
        Ok(result)
    }
    pub fn join(&self, other: &Self, operation: ShapeOp) -> Result<Self, ShapeError> {
        self.join_unoptimized(other, operation)?.optimized()
    }
}
fn find_bits(min: f64, max: f64) -> Option<u32> {
    if min < -COLLISION_EPSILON || max > 1.0000001 {
        return None;
    }
    for bits in 0..=3 {
        let size = (1usize << bits) as f64;
        let lo = min * size;
        let hi = max * size;
        if (lo - round_small(lo) as f64).abs() < COLLISION_EPSILON * size
            && (hi - round_small(hi) as f64).abs() < COLLISION_EPSILON * size
        {
            return Some(bits);
        }
    }
    None
}
// Values reach this helper only in the small range admitted by find_bits.
// Avoid floor(value + 0.5): addition can round a value just below a tie upward.
fn round_small(value: f64) -> i64 {
    let lower = value.floor();
    (if value - lower >= 0.5 {
        lower + 1.0
    } else {
        lower
    }) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vec3;
    #[test]
    fn quantization_thin_boxes_and_shared_block_identity() {
        let full = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0))).unwrap();
        assert!(full.same_identity(&VoxelShape::block()));
        let slab = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap();
        assert!(slab.is_cube());
        assert_eq!(slab.sizes(), [1, 2, 1]);
        assert_eq!(slab.max(Axis::Y), 0.5);
        let thin = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1e-8, 1.0, 1.0))).unwrap();
        assert!(thin.same_identity(&VoxelShape::empty()));
        assert_eq!(round_small(f64::from_bits(0.5f64.to_bits() - 1)), 0);
    }
    #[test]
    fn optimization_restores_composite_shapes() {
        let a = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap();
        let b = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.5, 0.5, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
        ))
        .unwrap();
        let combined = a.join(&b, ShapeOp::OR).unwrap();
        assert_eq!(combined.boxes().len(), 2);
        assert_eq!(combined.max(Axis::Y), 1.0);
        assert!(
            !combined
                .join_is_not_empty(&a.join_unoptimized(&b, ShapeOp::OR).unwrap(), ShapeOp::XOR)
                .unwrap()
        );
    }
    #[test]
    fn quantized_empty_boxes_keep_independent_axis_extrema() {
        let shape = VoxelShape::from_box(Aabb::new(
            crate::geometry::Vec3::new(1e-8, 0.875, -1e-8),
            crate::geometry::Vec3::new(0.12500001, 1.0, 9e-8),
        ))
        .unwrap();
        assert!(shape.is_empty());
        assert_eq!(shape.min(Axis::Y), 0.875);
        assert_eq!(shape.max(Axis::Y), 1.0);
        assert_eq!(shape.max(Axis::Z), f64::NEG_INFINITY);
        assert_eq!(
            crate::geometry::block_floor_height(&VoxelShape::empty(), || &shape),
            0.0
        );
        assert!(
            shape
                .optimized()
                .unwrap()
                .same_identity(&VoxelShape::empty())
        );
    }
    #[test]
    fn from_box_world_and_infinite_edge_cases() {
        let world = VoxelShape::from_box(Aabb::new(
            Vec3::new(100.2, 64.0, -50.8),
            Vec3::new(100.8, 65.8, -50.2),
        ))
        .unwrap();
        assert!(!world.is_empty());
        assert!(!world.is_cube());
        assert_eq!(world.sizes(), [1, 1, 1]);
        assert_eq!(world.boxes().len(), 1);
        assert_eq!(world.coordinates(Axis::X), &[100.2, 100.8]);
        assert_eq!(world.coordinates(Axis::Y), &[64.0, 65.8]);
        assert_eq!(world.coordinates(Axis::Z), &[-50.8, -50.2]);

        let infinite = VoxelShape::from_box(Aabb::new(
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        ))
        .unwrap();
        assert_eq!(infinite.min(Axis::X), f64::NEG_INFINITY);
        assert_eq!(infinite.max(Axis::X), f64::INFINITY);

        assert_eq!(
            VoxelShape::from_box(Aabb::new(
                Vec3::new(f64::INFINITY, 0.0, 0.0),
                Vec3::new(f64::INFINITY, 1.0, 1.0),
            ))
            .unwrap_err(),
            ShapeError::InvalidCoordinates
        );
        assert_eq!(
            VoxelShape::from_box(Aabb::new(
                Vec3::new(f64::NEG_INFINITY, 0.0, 0.0),
                Vec3::new(f64::NEG_INFINITY, 1.0, 1.0),
            ))
            .unwrap_err(),
            ShapeError::InvalidCoordinates
        );
        assert_eq!(
            VoxelShape::from_box(Aabb::new(
                Vec3::new(f64::NAN, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 1.0),
            ))
            .unwrap_err(),
            ShapeError::InvalidCoordinates
        );
    }
    #[test]
    fn quantized_eighth_grid_occupancy_is_exact() {
        // Finest (1/8) grid on every axis: the full 8*8*8 occupancy slice.
        let shape = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.125, 0.375, 0.125),
            Vec3::new(0.875, 0.625, 0.375),
        ))
        .unwrap();
        assert!(shape.is_cube());
        assert_eq!(shape.sizes(), [8, 8, 8]);
        assert_eq!(shape.discrete_bounds(), ([1, 3, 1], [7, 5, 3]));
        assert_eq!(shape.boxes().len(), 1);
        assert_eq!(shape.min(Axis::X), 0.125);
        assert_eq!(shape.max(Axis::X), 0.875);
        assert_eq!(shape.min(Axis::Y), 0.375);
        assert_eq!(shape.max(Axis::Y), 0.625);
        assert_eq!(shape.min(Axis::Z), 0.125);
        assert_eq!(shape.max(Axis::Z), 0.375);
        // A single eighth cell in the corner of the same maximal grid.
        let cell = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(0.125, 0.125, 0.125)))
            .unwrap();
        assert_eq!(cell.sizes(), [8, 8, 8]);
        assert_eq!(cell.discrete_bounds(), ([0, 0, 0], [1, 1, 1]));
        assert_eq!(cell.max(Axis::X), 0.125);
        assert_eq!(cell.boxes().len(), 1);
    }
}
