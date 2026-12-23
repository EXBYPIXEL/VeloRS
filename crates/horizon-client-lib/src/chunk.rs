//! Shim for the Bedrock server: see PROVENANCE.md. //! Minimal resident chunk: sparse block-state storage with the upstream
//! `horizon-client-render/src/chunk.rs` surface gameplay reads (`empty`,
//! `block`, `get`, `set`, `blocks_where`). No sections/palettes/light: the
//! Bedrock server owns real chunk storage in `src/`; this only backs the
//! vendored gameplay logic and its tests.
use horizon_core::position::BlockPos;
use horizon_world::registry::BlockStateId;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct Chunk {
    pub x: i32,
    pub z: i32,
    /// Non-air cells keyed by local (x, y, z); absent reads as state 0.
    blocks: BTreeMap<BlockPos, u32>,
}
impl Chunk {
    /// An all-air chunk (upstream: in the vanilla column layout).
    pub fn empty(x: i32, z: i32) -> Self {
        Self { x, z, blocks: BTreeMap::new() }
    }
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.get(&BlockPos::new(x & 15, y, z & 15)).copied().unwrap_or(0)
    }
    pub fn block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        BlockStateId(self.get(x, y, z))
    }
    /// Store `v`, returning the previous state.
    pub fn set(&mut self, x: i32, y: i32, z: i32, v: u32) -> u32 {
        let key = BlockPos::new(x & 15, y, z & 15);
        if v == 0 {
            self.blocks.remove(&key).unwrap_or(0)
        } else {
            self.blocks.insert(key, v).unwrap_or(0)
        }
    }
    /// The blocks that `matches`, in y, z, x order (upstream scans sections
    /// bottom-up; only stored non-air cells can match here, so a predicate
    /// matching air returns nothing — documented shim limit).
    pub fn blocks_where(&self, matches: impl Fn(BlockStateId) -> bool) -> Vec<BlockPos> {
        let mut cells: Vec<(BlockPos, u32)> =
            self.blocks.iter().map(|(k, v)| (*k, *v)).collect();
        cells.sort_by_key(|(p, _)| (p.y, p.z, p.x));
        cells
            .into_iter()
            .filter(|(_, v)| matches(BlockStateId(*v)))
            .map(|(p, _)| BlockPos::new(self.x * 16 + p.x, p.y, self.z * 16 + p.z))
            .collect()
    }
}

/// A chunk column's vertical extent (upstream `chunk::ColumnLayout`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnLayout {
    min_y: i32,
    sections: usize,
}
impl ColumnLayout {
    pub const VANILLA: Self = Self {
        min_y: -64,
        sections: 24,
    };
    /// The column of a level from `min_y`, `height` high (`LevelShape::column`).
    /// Expanded to at least the vanilla extent, then aligned outward to
    /// whole sections and clamped to the range [`Self::new`] accepts, so
    /// an unaligned level is fully covered instead of truncated at the top
    /// (and extreme inputs cannot overflow `min_y + height`).
    pub fn of_level(min_y: i32, height: i32) -> Self {
        let req_low = i64::from(min_y).min(-64);
        let req_high = (i64::from(min_y) + i64::from(height)).max(-64 + 384);
        let low = (req_low.div_euclid(16) * 16).max(-2032);
        let high = (-(-req_high).div_euclid(16) * 16).min(2032);
        Self {
            min_y: low as i32,
            sections: ((high - low) / 16) as usize,
        }
    }
    pub fn new(min_y: i32, height: i32) -> Result<Self, String> {
        if min_y % 16 != 0 || height % 16 != 0 {
            return Err(format!(
                "min_y {min_y} and height {height} must be multiples of 16"
            ));
        }
        if height < 16 {
            return Err(format!("height {height} is below 16"));
        }
        if min_y < -2032 || i64::from(min_y) + i64::from(height) > 2032 {
            return Err(format!(
                "min_y {min_y} with height {height} leaves -2032..=2031"
            ));
        }
        Ok(Self {
            min_y,
            sections: (height / 16) as usize,
        })
    }
    #[inline(always)]
    pub fn min_y(self) -> i32 {
        self.min_y
    }
    #[inline(always)]
    pub fn max_y(self) -> i32 {
        self.min_y + self.height()
    }
    #[inline(always)]
    pub fn height(self) -> i32 {
        self.sections as i32 * 16
    }
    #[inline(always)]
    pub fn sections(self) -> usize {
        self.sections
    }
    #[inline(always)]
    pub fn section_index(self, y: i32) -> Option<usize> {
        let s = (y.wrapping_sub(self.min_y) as u32 >> 4) as usize;
        (s < self.sections).then_some(s)
    }
    #[inline(always)]
    pub fn section_y(self, index: usize) -> i32 {
        self.min_y + index as i32 * 16
    }
}
impl Default for ColumnLayout {
    fn default() -> Self {
        Self::VANILLA
    }
}
/// `true` for each section of `layout`: what callers that keep no
/// per-section record (of fluids, say) pass as "every section may have it".
pub fn every_section(layout: ColumnLayout) -> &'static [bool] {
    static ALL: [bool; 512] = [true; 512];
    &ALL[..layout.sections().min(512)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_level_aligns_outward_and_covers_unaligned_level() {
        // Previously: min_y -100 (unaligned), 26 sections, max_y 316,
        // silently dropping y 316..400 of the requested level.
        let layout = ColumnLayout::of_level(-100, 500);
        assert_eq!(layout.min_y(), -112);
        assert_eq!(layout.min_y() % 16, 0);
        assert_eq!(layout.max_y(), 400);
        assert_eq!(layout.sections(), 32);
        assert_eq!(layout.section_index(-100), Some(0));
        assert_eq!(layout.section_index(399), Some(31));
        assert_eq!(layout.section_index(400), None);
        assert_eq!(every_section(layout).len(), layout.sections());
        // Vanilla-shaped levels are unchanged, and extreme inputs neither
        // overflow nor leave the range `new` accepts.
        assert_eq!(ColumnLayout::of_level(-64, 384), ColumnLayout::VANILLA);
        assert_eq!(ColumnLayout::of_level(0, 256), ColumnLayout::VANILLA);
        let extreme = ColumnLayout::of_level(i32::MIN, i32::MAX);
        assert_eq!(extreme.min_y(), -2032);
        assert_eq!(extreme.max_y(), 320);
        assert_eq!(every_section(extreme).len(), extreme.sections());
        assert_eq!(ColumnLayout::of_level(2000, i32::MAX).max_y(), 2032);
    }
}
