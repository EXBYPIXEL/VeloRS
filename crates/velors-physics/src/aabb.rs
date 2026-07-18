//! Axis-aligned bounding boxes and swept collision against block boxes.
//!
//! Collision resolution follows the vanilla / PocketMine `AxisAlignedBB`
//! move-and-clip model: an entity's box is offset one axis at a time against
//! the union of nearby solid block boxes, each axis's motion clipped to the
//! first contact, so an entity slides along walls instead of stopping dead.

/// An axis-aligned bounding box in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    /// Minimum corner.
    pub min_x: f64,
    /// Minimum corner.
    pub min_y: f64,
    /// Minimum corner.
    pub min_z: f64,
    /// Maximum corner.
    pub max_x: f64,
    /// Maximum corner.
    pub max_y: f64,
    /// Maximum corner.
    pub max_z: f64,
}

impl Aabb {
    /// A box from explicit bounds.
    pub fn new(min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    /// An entity box of `width` × `height` centered horizontally on
    /// `(x, z)` with its base at `y` (Bedrock entity box convention).
    pub fn entity(x: f64, y: f64, z: f64, width: f64, height: f64) -> Self {
        let half = width / 2.0;
        Self {
            min_x: x - half,
            min_y: y,
            min_z: z - half,
            max_x: x + half,
            max_y: y + height,
            max_z: z + half,
        }
    }

    /// A full 1×1×1 block box at integer block coordinates.
    pub fn block(x: i32, y: i32, z: i32) -> Self {
        Self {
            min_x: f64::from(x),
            min_y: f64::from(y),
            min_z: f64::from(z),
            max_x: f64::from(x) + 1.0,
            max_y: f64::from(y) + 1.0,
            max_z: f64::from(z) + 1.0,
        }
    }

    /// Translates the box by an offset.
    #[must_use]
    pub fn offset(&self, dx: f64, dy: f64, dz: f64) -> Self {
        Self {
            min_x: self.min_x + dx,
            min_y: self.min_y + dy,
            min_z: self.min_z + dz,
            max_x: self.max_x + dx,
            max_y: self.max_y + dy,
            max_z: self.max_z + dz,
        }
    }

    /// Expands the box outward by `(dx, dy, dz)` on every face.
    #[must_use]
    pub fn expand(&self, dx: f64, dy: f64, dz: f64) -> Self {
        Self {
            min_x: self.min_x - dx,
            min_y: self.min_y - dy,
            min_z: self.min_z - dz,
            max_x: self.max_x + dx,
            max_y: self.max_y + dy,
            max_z: self.max_z + dz,
        }
    }

    /// True when the boxes overlap on all three axes (touching faces do not
    /// count as intersecting, matching the vanilla clip epsilon behavior).
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min_x < other.max_x
            && self.max_x > other.min_x
            && self.min_y < other.max_y
            && self.max_y > other.min_y
            && self.min_z < other.max_z
            && self.max_z > other.min_z
    }

    /// Clips X motion `dx` so `self` (moving) does not pass through `other`.
    /// Only clips when the boxes overlap on Y and Z.
    pub fn clip_x(&self, other: &Aabb, dx: f64) -> f64 {
        if self.max_y <= other.min_y
            || self.min_y >= other.max_y
            || self.max_z <= other.min_z
            || self.min_z >= other.max_z
        {
            return dx;
        }
        if dx > 0.0 && self.max_x <= other.min_x {
            (other.min_x - self.max_x).min(dx).max(0.0)
        } else if dx < 0.0 && self.min_x >= other.max_x {
            (other.max_x - self.min_x).max(dx).min(0.0)
        } else {
            dx
        }
    }

    /// Clips Y motion `dy` against `other`.
    pub fn clip_y(&self, other: &Aabb, dy: f64) -> f64 {
        if self.max_x <= other.min_x
            || self.min_x >= other.max_x
            || self.max_z <= other.min_z
            || self.min_z >= other.max_z
        {
            return dy;
        }
        if dy > 0.0 && self.max_y <= other.min_y {
            (other.min_y - self.max_y).min(dy).max(0.0)
        } else if dy < 0.0 && self.min_y >= other.max_y {
            (other.max_y - self.min_y).max(dy).min(0.0)
        } else {
            dy
        }
    }

    /// Clips Z motion `dz` against `other`.
    pub fn clip_z(&self, other: &Aabb, dz: f64) -> f64 {
        if self.max_x <= other.min_x
            || self.min_x >= other.max_x
            || self.max_y <= other.min_y
            || self.min_y >= other.max_y
        {
            return dz;
        }
        if dz > 0.0 && self.max_z <= other.min_z {
            (other.min_z - self.max_z).min(dz).max(0.0)
        } else if dz < 0.0 && self.min_z >= other.max_z {
            (other.max_z - self.min_z).max(dz).min(0.0)
        } else {
            dz
        }
    }
}

/// The result of moving an entity box through a set of solid block boxes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveResult {
    /// The actual applied motion after clipping.
    pub dx: f64,
    /// The actual applied motion after clipping.
    pub dy: f64,
    /// The actual applied motion after clipping.
    pub dz: f64,
    /// True if downward motion was stopped (entity is on the ground).
    pub on_ground: bool,
    /// True if any axis was clipped (a collision occurred).
    pub collided: bool,
}

/// Moves `box_` by `(dx, dy, dz)` against `solids`, clipping each axis in the
/// vanilla order (Y, then X, then Z) so the entity slides along surfaces.
pub fn move_box(box_: &Aabb, dx: f64, dy: f64, dz: f64, solids: &[Aabb]) -> MoveResult {
    let original = (dx, dy, dz);
    let mut cy = dy;
    for solid in solids {
        cy = box_.clip_y(solid, cy);
    }
    let stepped = box_.offset(0.0, cy, 0.0);

    let mut cx = dx;
    for solid in solids {
        cx = stepped.clip_x(solid, cx);
    }
    let stepped = stepped.offset(cx, 0.0, 0.0);

    let mut cz = dz;
    for solid in solids {
        cz = stepped.clip_z(solid, cz);
    }

    let on_ground = dy < 0.0 && (cy - dy).abs() > f64::EPSILON;
    let collided = (cx - original.0).abs() > f64::EPSILON
        || (cy - original.1).abs() > f64::EPSILON
        || (cz - original.2).abs() > f64::EPSILON;
    MoveResult {
        dx: cx,
        dy: cy,
        dz: cz,
        on_ground,
        collided,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersection_is_strict() {
        let a = Aabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        assert!(a.intersects(&Aabb::new(0.5, 0.5, 0.5, 1.5, 1.5, 1.5)));
        // Touching faces do not intersect.
        assert!(!a.intersects(&Aabb::new(1.0, 0.0, 0.0, 2.0, 1.0, 1.0)));
        assert!(!a.intersects(&Aabb::new(2.0, 2.0, 2.0, 3.0, 3.0, 3.0)));
    }

    #[test]
    fn falling_onto_a_floor_stops_at_the_surface() {
        // Entity box just above a floor block at y=63 (top face y=64).
        let entity = Aabb::entity(0.5, 64.001, 0.5, 0.6, 1.8);
        let floor = Aabb::block(0, 63, 0);
        let result = move_box(&entity, 0.0, -0.5, 0.0, std::slice::from_ref(&floor));
        assert!(result.on_ground, "landed");
        // Clipped to the tiny gap, not the full -0.5.
        assert!(
            (result.dy + 0.001).abs() < 1e-9,
            "clipped to floor: {}",
            result.dy
        );
    }

    #[test]
    fn walking_into_a_wall_is_blocked_but_slides() {
        // Entity next to a wall at x>=1, moving +x and +z.
        let entity = Aabb::entity(0.5, 64.0, 0.5, 0.6, 1.8);
        let wall = Aabb::block(1, 64, 0);
        let result = move_box(&entity, 0.5, 0.0, 0.5, std::slice::from_ref(&wall));
        assert!(result.collided);
        // X is blocked (wall at x=1, box max_x 0.8 -> can move 0.2), Z is free.
        assert!(result.dx < 0.5, "x clipped: {}", result.dx);
        assert!(
            (result.dz - 0.5).abs() < 1e-9,
            "z slides freely: {}",
            result.dz
        );
    }

    #[test]
    fn free_motion_is_unclipped() {
        let entity = Aabb::entity(0.5, 80.0, 0.5, 0.6, 1.8);
        let result = move_box(&entity, 0.3, -0.2, 0.1, &[]);
        assert!(!result.collided);
        assert!((result.dx - 0.3).abs() < 1e-9);
        assert!((result.dy + 0.2).abs() < 1e-9);
        assert!(!result.on_ground);
    }
}
