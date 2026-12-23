use crate::geometry::Axis;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DensityError {
    NonpositiveDimensions,
    NonpositiveSteps,
    VolumeTooLarge,
    BufferTooShort,
}
impl std::fmt::Display for DensityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NonpositiveDimensions => "density dimensions must be positive",
            Self::NonpositiveSteps => "density coordinate steps must be positive",
            Self::VolumeTooLarge => "density volume exceeds the Java array index domain",
            Self::BufferTooShort => "density buffer is smaller than its volume",
        })
    }
}
impl std::error::Error for DensityError {}

/// A bounded strided density volume. The flat layout is Z, X, Y (Y innermost).
/// Block coordinate multiplication and addition retain Java's i32 wrapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DensityVolume {
    sizes: [usize; 3],
    minimum: [i32; 3],
    steps: [i32; 3],
    size: usize,
}
impl DensityVolume {
    pub fn new(sizes: [i32; 3], minimum: [i32; 3], steps: [i32; 3]) -> Result<Self, DensityError> {
        if sizes.iter().any(|v| *v <= 0) {
            return Err(DensityError::NonpositiveDimensions);
        }
        if steps.iter().any(|v| *v <= 0) {
            return Err(DensityError::NonpositiveSteps);
        }
        let sizes = sizes.map(|v| v as usize);
        let size = sizes
            .into_iter()
            .try_fold(1_usize, |n, v| n.checked_mul(v))
            .filter(|n| *n <= i32::MAX as usize)
            .ok_or(DensityError::VolumeTooLarge)?;
        Ok(Self {
            sizes,
            minimum,
            steps,
            size,
        })
    }
    pub fn sizes(self) -> [usize; 3] {
        self.sizes
    }
    pub fn minimum(self) -> [i32; 3] {
        self.minimum
    }
    pub fn steps(self) -> [i32; 3] {
        self.steps
    }
    pub fn size(self) -> usize {
        self.size
    }
    pub fn maximum(self) -> [i32; 3] {
        std::array::from_fn(|axis| self.coordinate(axis, self.sizes[axis]).wrapping_sub(1))
    }
    pub fn index(self, position: [usize; 3]) -> Option<usize> {
        if (0..3).any(|i| position[i] >= self.sizes[i]) {
            return None;
        }
        Some(position[1] + (position[0] + position[2] * self.sizes[0]) * self.sizes[1])
    }
    pub fn block(self, axis: Axis, index: usize) -> Option<i32> {
        let axis = axis as usize;
        (index < self.sizes[axis]).then(|| self.coordinate(axis, index))
    }
    /// Find an exact lattice sample, retaining Java's wrapped subtraction.
    /// Coordinates between samples are cache misses. The extent is compared
    /// in u64 and the relative offset is unsigned: an accepted volume may
    /// span more than i32::MAX blocks on an axis (e.g. 2^30 samples at
    /// step 4), so samples at offsets >= 2^31 wrap to negative i32
    /// coordinates (exactly what `block` reports) and a signed relative
    /// offset would reject that whole second half of the lattice, while
    /// wrapping the extent product in i32 would make even the minimum
    /// sample a miss.
    pub fn index_of_block(self, position: [i32; 3]) -> Option<usize> {
        let relative: [u32; 3] =
            std::array::from_fn(|i| position[i].wrapping_sub(self.minimum[i]) as u32);
        for (axis, value) in relative.iter().enumerate() {
            let extent = self.sizes[axis] as u64 * self.steps[axis] as u64;
            if u64::from(*value) >= extent || *value % self.steps[axis] as u32 != 0 {
                return None;
            }
        }
        self.index(std::array::from_fn(|i| {
            (relative[i] / self.steps[i] as u32) as usize
        }))
    }
    #[inline]
    pub(crate) fn coordinate(self, axis: usize, index: usize) -> i32 {
        self.minimum[axis].wrapping_add((index as i32).wrapping_mul(self.steps[axis]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_of_block_extent_beyond_i32_is_not_empty() {
        // 2^30 samples at step 4 span 2^32 blocks: the i32 extent product
        // wraps to 0, which previously rejected every sample, including
        // the minimum that `block` itself reports.
        let volume = DensityVolume::new([1 << 30, 1, 1], [0, 0, 0], [4, 1, 1]).unwrap();
        assert_eq!(volume.block(Axis::X, 0), Some(0));
        assert_eq!(volume.index_of_block([0, 0, 0]), Some(0));
        assert_eq!(volume.index_of_block([1 << 30, 0, 0]), Some(1 << 28));
        // Between lattice samples is still a miss.
        assert_eq!(volume.index_of_block([2, 0, 0]), None);
        // Samples at offsets >= 2^31 wrap to negative coordinates, which
        // `block` reports; the lookup must find them instead of rejecting
        // the signed relative offset. Index 2^29 is at offset 2^31, i.e.
        // coordinate i32::MIN, and the last sample is at coordinate -4.
        assert_eq!(volume.block(Axis::X, 1 << 29), Some(i32::MIN));
        assert_eq!(volume.index_of_block([i32::MIN, 0, 0]), Some(1 << 29));
        assert_eq!(volume.block(Axis::X, (1 << 30) - 1), Some(-4));
        assert_eq!(volume.index_of_block([-4, 0, 0]), Some((1 << 30) - 1));
        // Between wrapped lattice samples is still a miss.
        assert_eq!(volume.index_of_block([i32::MIN + 2, 0, 0]), None);
        // The same wrap in a small volume: samples at 0, 2^30 and 2^31
        // (reported as i32::MIN), and nothing beyond the extent.
        let small = DensityVolume::new([3, 1, 1], [0, 0, 0], [1 << 30, 1, 1]).unwrap();
        assert_eq!(small.block(Axis::X, 2), Some(i32::MIN));
        assert_eq!(small.index_of_block([i32::MIN, 0, 0]), Some(2));
        assert_eq!(small.index_of_block([-1 << 30, 0, 0]), None);
    }
}
