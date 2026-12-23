//! Packed carving masks and vanilla's ordered inclusive column segments.
//!
//! Production surface (external production callers in `src/` /
//! `crates/horizon-world`): the `ellipsoid` re-exports, `CarvingMask`
//! with `new`/`is_empty`/`columns`/`column_runs`, and
//! `CarvingMaskError` (the production error type in caller
//! signatures; its variants are named only by `horizon-core`
//! integration tests, but variant visibility cannot be split from
//! the enum). `cell_count` stays `pub` only because the external
//! `src/live48/cave.rs::carving_mask_cell_count` wrapper (re-exported
//! by `src/features.rs`) calls it; that wrapper chain itself has no
//! production caller, only tests, so demoting `cell_count` is blocked
//! on the integrator removing/gating that wrapper first.
//! `CarvingColumn` is never named externally, but it and its fields
//! are the return surface of the production
//! `columns`/`column_runs` traversals, so they stay `pub`; the
//! `Columns`/`ColumnRuns` iterator types are that same return
//! surface (fields private), named instead of `impl Trait` so
//! this file's tests can observe the lazy segment count and an
//! exhausted iterator's borrow ends at its last use.
//! `CarvingMask::min_y`/`max_y` have no external production caller
//! (only root-crate tests; the sole production reader is the
//! in-crate `CarverOutput` impl), so they are `pub(crate)` in
//! production and `pub` only under `test`/`test-support`.
//! Inherent `CarvingMask::carve` likewise has no external
//! production caller (production carving goes through
//! `CarverOutput`; the sole production reader is the in-crate
//! `CarverOutput` impl), so it is demoted the same way. The
//! external tests that call it (root crate, `horizon-world`,
//! `horizon-core` integration tests) all wire a `test-support`
//! dev-dependency on `horizon-core`, so they keep compiling.
//! `carve_ellipsoid` (the fixed-budget wrapper) has no caller at
//! all outside this file -- production carvers supply their own
//! shared budget via `carve_ellipsoid_with_budget` -- so it is
//! re-exported only under `cfg(test)` and pinned by the in-file
//! test below rather than kept as production surface.
//! This is the sole carving-mask type in `src/`/`crates/` (no
//! duplicate `CarvingMask`/`CarvingColumn`/`CarvingMaskError`
//! definition exists); Bedrock callers apply its columns, they do
//! not re-implement the packed mask.
mod ellipsoid;
pub use ellipsoid::{CarveError, CarverOutput, can_reach, carve_ellipsoid_with_budget};

/// Horizon's packed column index `((x << 4) | z)`: bitwise OR, not
/// addition. They agree in bounds (x/z in 0..16) but differ for
/// out-of-range aliases -- e.g. (1, z=16) aliases column 16, and
/// (1, z=-1) is negative rather than aliasing column 15. The single
/// owner of this encoding; writers and readers all go through it so
/// an aliasing pair always names the same column.
const fn packed_column(x: i32, z: i32) -> i32 {
    x.wrapping_shl(4) | z
}
/// Word bits at positions `bit..64` (`bit` in 0..64).
const fn bits_from(bit: usize) -> u64 {
    u64::MAX << bit
}
/// Word bits at positions `0..count` (`count` in 0..=64).
const fn bits_below(count: usize) -> u64 {
    if count >= 64 {
        u64::MAX
    } else {
        (1u64 << count) - 1
    }
}
#[cfg(test)]
pub use ellipsoid::carve_ellipsoid;

/// A contiguous carved interval in a local chunk column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarvingColumn {
    pub x: i32,
    pub z: i32,
    pub min_y: i32,
    pub max_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarvingMaskError {
    InvalidBounds,
    NegativeIndex,
    Capacity,
}
impl std::fmt::Display for CarvingMaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidBounds => "carving mask height must be between 1 and 4064",
            Self::NegativeIndex => "carving mask index is negative",
            Self::Capacity => "carving mask exceeds its bounded bit capacity",
        })
    }
}
impl std::error::Error for CarvingMaskError {}

/// Bits are contiguous in Y, then Z, then X. Coordinates retain Java's wrapping
/// index arithmetic and positive out-of-range aliases. Growth is capped at
/// 2^24 bits; valid chunk coordinates use at most 256 * 4064 bits. Bits at
/// packed columns >= 256 (e.g. `x = 16`) are not stored: no in-chunk
/// `get(x, y, z)` ever reads them, so [`Self::columns`], [`Self::is_empty`]
/// and [`Self::cell_count`] ignore them rather than wrapping them onto
/// column `column % 256`, and storing one would resize the dense words up
/// to its index (2^18 words / 2 MiB at the cap) for a bit no traversal can
/// observe. Their negative/capacity error checks still apply.
#[derive(Clone)]
pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: i32,
    /// Length is exactly the highest written word + 1 (writers only
    /// ever `resize` up to the word they set), so traversal is bounded
    /// by `words.len()`; no separate used-word count is kept.
    words: Vec<u64>,
    /// Inclusive packed-index span of the in-chunk (packed column
    /// < 256) bits set so far; `None` until the first visible bit.
    /// Bits are never cleared, so the span only widens and stays
    /// exact. It is the single owner of visible emptiness
    /// ([`Self::is_empty`] is O(1)) and bounds traversal: `columns`
    /// starts at the first visible bit and stops after the last,
    /// instead of rescanning the zero prefix before a sparse mask's
    /// first carved column — or the invisible tail past the chunk —
    /// on every apply/lookup. Invisible bits never widen it.
    visible_span: Option<(usize, usize)>,
    /// Number of set visible bits, maintained by the only two
    /// writers (`carve_cell` and the `carve_range` fast path,
    /// which its out-of-bounds column portions also take) so
    /// [`Self::cell_count`] and `Debug` are O(1) like
    /// [`Self::is_empty`], instead of popcounting every word in
    /// the visible span on each call. Invisible bits never
    /// increment it and re-carving a set bit does not either,
    /// so it always equals the visible span's popcount.
    visible_cells: usize,
    /// Number of visible [`CarvingColumn`] segments
    /// [`Self::columns`] yields, maintained by the same two
    /// writers as `visible_cells`: a newly set visible bit
    /// starts a segment, extends one, or bridges two within
    /// its column (a packed run crossing a column boundary is
    /// one segment per column, so neighbours in adjacent
    /// columns never merge segments), and a fast-path range
    /// merges every segment it touches into one. Invisible
    /// bits never count. It makes `columns` an exact-size
    /// iterator instead of a `from_fn` closure reporting
    /// `(0, None)`, so `collect` allocates once for the
    /// segment count the mask already knows.
    visible_segments: usize,
}
// Manual `Debug`: the derived form would dump every packed word
// (up to 2^18 `u64`s for an out-of-range mask) into any log line or
// assertion message that formats a mask. Bounds, visible count and
// retained word count are the useful summary; no caller formats the
// words themselves.
impl std::fmt::Debug for CarvingMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CarvingMask")
            .field("min_y", &self.min_y)
            .field("max_y", &self.max_y)
            .field("cell_count", &self.cell_count())
            .field("segments", &self.visible_segments)
            .field("words", &self.words.len())
            .finish()
    }
}
impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> Result<Self, CarvingMaskError> {
        let height = i64::from(max_y) - i64::from(min_y) + 1;
        if !(1..=4064).contains(&height) {
            return Err(CarvingMaskError::InvalidBounds);
        }
        Ok(Self {
            min_y,
            max_y,
            height: height as i32,
            // No allocation yet: `generate_carving_mask` builds a mask
            // for every chunk (and the Bedrock server caches masks per
            // chunk), so an uncarved mask must not retain the full
            // in-bounds capacity (~12 KiB at overworld height) just to
            // report `is_empty`. Visible writes grow that capacity
            // geometrically toward the full bound (see `ensure_word`),
            // so a sparse carved mask cached per chunk retains only
            // what its highest carved word needs, and traversal stays
            // bounded by the length, never capacity.
            words: Vec::new(),
            visible_span: None,
            visible_cells: 0,
            visible_segments: 0,
        })
    }
    // No external production caller (root tests only; production
    // reads go through the in-crate `CarverOutput` impl):
    // `pub(crate)` in production, `pub` only for tests.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn min_y(&self) -> i32 {
        self.min_y
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[must_use]
    pub(crate) fn min_y(&self) -> i32 {
        self.min_y
    }
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn max_y(&self) -> i32 {
        self.max_y
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[must_use]
    pub(crate) fn max_y(&self) -> i32 {
        self.max_y
    }
    /// True when no in-chunk cell is carved: bits at packed columns
    /// >= 256 are invisible to traversal and do not count.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.visible_span.is_none()
    }
    /// Number of visible carved cells, in O(1): the count the
    /// writers maintain in `visible_cells`, identical to the
    /// popcount of the packed words inside the visible span
    /// (invisible bits past the chunk and re-carved bits never
    /// increment it). This is the single owner of the count the
    /// Bedrock server's `carving_mask_cell_count` used to
    /// recompute by traversing [`Self::columns`] and summing run
    /// lengths before `carving_mask_cells` traversed them again
    /// to expand; the result is identical, bounded by
    /// `256 * height`, and needs no per-segment arithmetic that
    /// could overflow. Rescanning the span's words here (and in
    /// `Debug`, which reports this count) made every call cost
    /// up to the full in-bounds word count for a sparse mask
    /// whose first and last carved columns are far apart.
    #[must_use]
    pub fn cell_count(&self) -> usize {
        self.visible_cells
    }
    /// Widen the visible span to include packed indices
    /// `first..=last`, both known in-chunk by the caller.
    fn note_visible(&mut self, first: usize, last: usize) {
        self.visible_span = Some(match self.visible_span {
            Some((lo, hi)) => (lo.min(first), hi.max(last)),
            None => (first, last),
        });
    }
    // No external production caller (external tests only;
    // production carving goes through the in-crate
    // `CarverOutput` impl): `pub(crate)` in production, `pub`
    // only for tests, like `min_y`/`max_y` above.
    #[cfg(any(test, feature = "test-support"))]
    pub fn carve(&mut self, x: i32, y: i32, z: i32) -> Result<(), CarvingMaskError> {
        self.carve_cell(x, y, z)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn carve(&mut self, x: i32, y: i32, z: i32) -> Result<(), CarvingMaskError> {
        self.carve_cell(x, y, z)
    }
    fn carve_cell(&mut self, x: i32, y: i32, z: i32) -> Result<(), CarvingMaskError> {
        // Java's index is `packed_column(x, z) * height + (y - min_y)`.
        let packed = packed_column(x, z);
        let y_offset = y.wrapping_sub(self.min_y);
        let index = y_offset.wrapping_add(packed.wrapping_mul(self.height));
        if index < 0 {
            return Err(CarvingMaskError::NegativeIndex);
        }
        if index >= 1 << 24 {
            return Err(CarvingMaskError::Capacity);
        }
        let index = index as usize;
        // The 256 in-chunk columns occupy the first `256 * height`
        // packed bits; only a bit there is visible to traversal.
        // An invisible bit is dropped after the error checks
        // above: storing it would resize the dense words up to
        // `index / 64` (262,144 words / 2 MiB for an index just
        // under the 2^24 cap, retained by every clone) for a bit
        // `columns`/`is_empty`/`cell_count`/`column_runs` can
        // never observe, defeating the sparse-mask allocation
        // bound `ensure_word` maintains for visible writes.
        if index >= 256 * self.height as usize {
            return Ok(());
        }
        let word_index = index >> 6;
        self.ensure_word(word_index);
        let bit = 1u64 << (index & 63);
        let word = self.words[word_index];
        if word & bit != 0 {
            // Already carved (overlapping carvers re-carve the
            // same cells): the writers that set a visible bit
            // always widen `visible_span` over it and count it
            // once, so nothing remains to update. Returning
            // here skips the redundant word store and the
            // span min/max update below on every re-carve.
            return Ok(());
        }
        if word & bit == 0 {
            self.visible_cells += 1;
            // Segment delta within this column only: isolated
            // bit +1, extending one segment 0, bridging two
            // segments (both neighbours set, this bit clear
            // until now, so they are distinct) -1. The
            // in-column offset is `y_offset` itself whenever
            // the packed column is in-chunk and `y_offset`
            // lies in `0..height` (the index is then exactly
            // `packed * height + y_offset`, no wrapping), so
            // the common in-bounds/aliased carve needs no
            // modulo division by the runtime height; only a
            // spilled/wrapped index falls back to it.
            // Neighbours come from the word already loaded,
            // crossing to the adjacent word only at its edge
            // (the previous word exists when `offset > 0`
            // puts `index` past a word boundary; the next
            // word may not be written yet).
            let height = self.height as usize;
            let offset = if (0..256).contains(&packed) && (0..self.height).contains(&y_offset) {
                y_offset as usize
            } else {
                index % height
            };
            let prev = offset > 0
                && if index & 63 == 0 {
                    self.words[word_index - 1] >> 63 & 1 == 1
                } else {
                    word >> ((index & 63) - 1) & 1 == 1
                };
            let next = offset + 1 < height
                && if index & 63 == 63 {
                    self.words
                        .get(word_index + 1)
                        .is_some_and(|next_word| next_word & 1 == 1)
                } else {
                    word >> ((index & 63) + 1) & 1 == 1
                };
            match (prev, next) {
                (false, false) => self.visible_segments += 1,
                (true, true) => self.visible_segments -= 1,
                _ => {}
            }
        }
        self.words[word_index] |= bit;
        self.note_visible(index, index);
        Ok(())
    }
    /// Carve the contiguous column run `y_lo..=y_hi` at `(x, z)` by setting
    /// whole words where possible. An in-bounds run takes the fast path
    /// below; any other run (spilling past `min_y`/`max_y` into
    /// neighbouring columns, an aliasing `(x, z)` pair, or a packed
    /// column outside `0..256` whose indices spill or wrap into the
    /// chunk) sets its visible packed range by whole words too, split
    /// at column boundaries. Both preserve descending per-cell
    /// [`Self::carve`] semantics exactly, partial writes and first
    /// error included; an in-bounds run can never fail (its indices
    /// lie in `0..256 * height`, and `height <= 4064`, well under the
    /// `2^24` cap).
    pub(crate) fn carve_range(
        &mut self,
        x: i32,
        y_lo: i32,
        y_hi: i32,
        z: i32,
    ) -> Result<(), CarvingMaskError> {
        if y_lo > y_hi {
            return Ok(());
        }
        if !(0..16).contains(&x)
            || !(0..16).contains(&z)
            || y_lo < self.min_y
            || y_hi > self.max_y
        {
            // Descending `y` walks the packed index down by exactly
            // one per cell (wrapping `i32` arithmetic included), so
            // the run is one contiguous index range below the top
            // cell's index: a top index below 0 or at the `2^24` cap
            // fails on the first cell before any write, indices in
            // `256 * height..2^24` are invisible no-ops, the visible
            // indices are the contiguous intersection with
            // `0..256 * height`, and a bottom index below 0 fails
            // only after every visible cell is written -- the index
            // reaches -1 and stops there, never wrapping around to
            // re-enter the visible range. Setting that intersection
            // column portion by column portion through the in-bounds
            // fast path therefore reproduces the descending per-cell
            // result in O(words + columns) instead of O(cells): a
            // packed column outside `0..256` spilling into the chunk
            // (e.g. column 256 below `min_y`) used to re-carve its
            // whole visible part cell by cell, each cell paying
            // `carve_cell`'s modulo division for its in-column
            // offset, and a tall invisible prefix was iterated cell
            // by cell for a result known up front. `i64` indices
            // keep the range exact for a run spanning billions of
            // cells.
            let top = y_hi
                .wrapping_sub(self.min_y)
                .wrapping_add(packed_column(x, z).wrapping_mul(self.height));
            if top < 0 {
                return Err(CarvingMaskError::NegativeIndex);
            }
            if top >= 1 << 24 {
                return Err(CarvingMaskError::Capacity);
            }
            let height = i64::from(self.height);
            let bottom = i64::from(top) - (i64::from(y_hi) - i64::from(y_lo));
            let visible_hi = 256 * height - 1;
            if bottom <= visible_hi {
                let mut index = bottom.max(0);
                let last = i64::from(top).min(visible_hi);
                let mut column = index / height;
                while index <= last {
                    let portion_end = ((column + 1) * height - 1).min(last);
                    let base = column * height;
                    // Portion offsets lie in `0..height`, so
                    // these Y values lie in `min_y..=max_y`
                    // and each portion takes the fast path.
                    self.carve_range(
                        (column >> 4) as i32,
                        self.min_y + (index - base) as i32,
                        self.min_y + (portion_end - base) as i32,
                        (column & 15) as i32,
                    )?;
                    index = portion_end + 1;
                    column += 1;
                }
            }
            return if bottom < 0 {
                Err(CarvingMaskError::NegativeIndex)
            } else {
                Ok(())
            };
        }
        let column = packed_column(x, z) as usize;
        let start = column * self.height as usize + (y_lo - self.min_y) as usize;
        let end = start + (y_hi - y_lo) as usize;
        let first_word = start >> 6;
        let last_word = end >> 6;
        // Fast path is in-bounds, hence visible by construction.
        self.ensure_word(last_word);
        // Segments this run touches (inside it or adjacent
        // within the column) merge into the one segment the
        // run leaves behind. They are counted in the write
        // pass below from each word's pre-write bits, instead
        // of scanning the run's words once to count touching
        // segments and again to write them: every ellipsoid
        // column-run flush paid both scans. A set in-column
        // neighbour just below the run is one touching
        // segment (the run's first bit then starts none, its
        // predecessor being set); a set neighbour just above
        // is one more unless the run's last bit already
        // continues it. At the column edges there is no
        // neighbour: the packed bit past the edge belongs to
        // another column's segment and never merges.
        // Read the neighbours from the words `ensure_word`
        // just made writable instead of a generic bit lookup:
        // that paid a division by 64 and a bounds-checked
        // `get` for each of the up-to-three probes on every
        // ellipsoid column-run flush. The first/last words
        // always exist here; the neighbour below a word-
        // aligned start sits in the previous word (which
        // exists because `y_lo > min_y` puts `start` past
        // the column floor, so an aligned `start` is at
        // least 64), and only the neighbour above a run
        // ending at a word top can sit in a word not yet
        // written, so only that probe keeps the `get`.
        let prev_set = y_lo > self.min_y
            && if start & 63 == 0 {
                self.words[first_word - 1] >> 63 & 1 == 1
            } else {
                self.words[first_word] >> ((start & 63) - 1) & 1 == 1
            };
        let next_set = y_hi < self.max_y
            && if end & 63 == 63 {
                self.words
                    .get(last_word + 1)
                    .is_some_and(|word| word & 1 == 1)
            } else {
                self.words[last_word] >> ((end & 63) + 1) & 1 == 1
            };
        // `end` is read only when the neighbour above is set:
        // with it clear, the run cannot already continue into
        // that segment, whatever `end` holds.
        let mut touching = usize::from(prev_set)
            + usize::from(
                next_set && self.words[last_word] >> (end & 63) & 1 == 0,
            );
        // Count only bits this run newly sets, so an overlapping
        // run does not double-count in `visible_cells`.
        let mut added = 0usize;
        // Predecessor of the run's first bit in the current
        // word: the neighbour below the run for the first word
        // (`prev_set`, clear at the column floor), then each
        // word's top bit for the next. In the predecessor mask
        // below it lands at bit 0, where a mid-word run start
        // masks it out and the start bit instead reads the
        // neighbour below it from the unmasked word.
        let mut prev_last = prev_set;
        // Iterate the run's word slice directly instead of
        // indexing `words` per word (a bounds check on the
        // load and again on the store). A middle word lies
        // wholly inside the run, so its run bits are all 64:
        // an empty one adds 64 with no mask, predecessor or
        // popcount work (the fresh-mask full-height column
        // is mostly such words), a full one is the single
        // touching segment the general path below counts,
        // and a mixed one counts its segment starts and new
        // bits from `orig`/`!orig` directly. `prev_last`
        // still reads the pre-write top bit in every case:
        // after an empty middle word the next word's first
        // existing bit keeps its clear predecessor, so its
        // segment still counts as touching.
        let word_count = last_word - first_word + 1;
        for (offset, slot) in self.words[first_word..=last_word]
            .iter_mut()
            .enumerate()
        {
            let orig = *slot;
            if offset != 0 && offset + 1 != word_count {
                if orig == 0 {
                    added += 64;
                    *slot = u64::MAX;
                } else if orig == u64::MAX {
                    touching += usize::from(!prev_last);
                } else {
                    let pred = (orig << 1) | u64::from(prev_last);
                    touching += (orig & !pred).count_ones() as usize;
                    added += (!orig).count_ones() as usize;
                    *slot = u64::MAX;
                }
                prev_last = orig >> 63 & 1 == 1;
                continue;
            }
            let mut bits = u64::MAX;
            if offset == 0 {
                bits &= bits_from(start & 63);
            }
            if offset + 1 == word_count {
                bits &= bits_below((end & 63) + 1);
            }
            let existing = orig & bits;
            let new_bits = bits ^ existing;
            if new_bits == 0 {
                // The run's bits in this word are already all
                // set (overlapping ellipsoid runs re-carve the
                // same words): they form one contiguous block,
                // so they hold exactly one segment start when
                // the block's predecessor is clear and none
                // when it continues the segment below. No
                // popcount, and no store of the unchanged word.
                touching += usize::from(!prev_last);
            } else {
                if existing != 0 {
                    // A set bit starts a segment when its
                    // predecessor is clear; `(orig << 1) |
                    // prev_last` is that predecessor mask,
                    // reading the unmasked word so the run's
                    // first bit sees the neighbour below it.
                    // A run starting at the column floor has
                    // no such neighbour, so its first bit's
                    // predecessor is forced clear instead of
                    // reading the previous column's top bit
                    // out of the same word.
                    let mut pred = (orig << 1) | u64::from(prev_last);
                    if offset == 0 && y_lo == self.min_y {
                        pred &= !(1u64 << (start & 63));
                    }
                    touching += (existing & !pred).count_ones() as usize;
                }
                // With no existing run bits in the word there
                // is no segment start to count either.
                added += new_bits.count_ones() as usize;
                *slot = orig | bits;
            }
            prev_last = orig >> 63 & 1 == 1;
        }
        self.visible_cells += added;
        self.visible_segments = self.visible_segments + 1 - touching;
        // Fast path is in-bounds by construction, so the run always
        // sets at least one visible bit (y_lo <= y_hi here).
        self.note_visible(start, end);
        Ok(())
    }
    /// Grow `words` so `word` is writable, zero-filling the gap.
    /// Only visible (in-chunk) writes reach here — invisible bits
    /// are dropped in `carve_cell` — so `word` is always inside
    /// the in-bounds bound. A write past the current capacity
    /// grows it geometrically — at least doubling, capped at the
    /// full in-bounds word count — instead of reserving the full
    /// bound (~12 KiB at overworld height) for the first carved
    /// cell: the Bedrock server caches these masks per chunk (up
    /// to 512), so a sparse mask must not retain the whole bound
    /// for one cell, while doubling keeps total reallocation
    /// copying linear in the words actually written. A mask that
    /// is never visibly carved allocates nothing.
    fn ensure_word(&mut self, word: usize) {
        if word >= self.words.len() {
            if word >= self.words.capacity() {
                let full = (256 * self.height as usize).div_ceil(64);
                // `word < full` for a visible bit, so the target
                // exceeds `word`; the allocator may already have
                // granted capacity past the bound, in which case
                // there is nothing to reserve and `resize` alone
                // extends the length into that capacity.
                let target = full.min((word + 1).max(self.words.capacity() * 2));
                if target > self.words.capacity() {
                    self.words.reserve_exact(target - self.words.len());
                }
            }
            self.words.resize(word + 1, 0);
        }
    }
    /// Traverse ascending packed runs, splitting each run at column boundaries.
    /// No per-cell or per-column allocation is required. The
    /// iterator is exact-size (the maintained visible-segment
    /// count, decremented per segment yielded) and fused:
    /// once exhausted it stays exhausted.
    pub fn columns(&self) -> Columns<'_> {
        Columns {
            mask: self,
            cursor: Cursor::new(self),
            remaining_segments: self.visible_segments,
        }
    }
    /// Ordered inclusive runs of the single packed column `(x, z)`,
    /// exactly the [`Self::columns`] segments for that column, read
    /// directly from its packed bit range instead of traversing every
    /// carved column in the chunk to filter one out (the forest-rock
    /// ground lookup did that full scan per landed column). The
    /// column index uses Horizon's `((x << 4) | z)` arithmetic, so an
    /// aliasing pair whose packed column lies in `0..256` reads that
    /// column; a packed column outside `0..256` yields nothing
    /// (bits spilled past a column edge are read under the column
    /// they decode to, as in [`Self::columns`]). Cost is bounded by
    /// this column's words, never by the rest of the mask. The
    /// iterator is exact-size and fused, like [`Self::columns`],
    /// but the segment count is deferred until `len`/`size_hint`/
    /// `count` actually asks for it: the production caller
    /// (forest-rock ground lookup) only traverses, and counting
    /// at construction made it scan the column's words twice --
    /// once to count segment starts, once to yield them -- for
    /// a number it never reads. `collect` still gets the exact
    /// hint (it queries `size_hint` first, paying the one
    /// bounded count scan) and allocates once, instead of the
    /// old `(0, ceil(height / 2))` hint that forced it to grow
    /// its buffer segment by segment.
    pub fn column_runs(&self, x: i32, z: i32) -> ColumnRuns<'_> {
        let packed = packed_column(x, z);
        let height = self.height as usize;
        // (search, limit, packed column); `None` once exhausted.
        let state = (0..256).contains(&packed).then(|| {
            let column = packed as usize;
            (column * height, (column + 1) * height, column)
        });
        ColumnRuns {
            mask: self,
            state,
            yielded_segments: 0,
            total_segments: std::cell::Cell::new(None),
        }
    }
    /// Exact number of segments in packed `column` at or after
    /// `search` (the column floor for a fresh iterator, one past
    /// the last yielded segment's end otherwise): set bits in
    /// that range whose in-column predecessor is clear (the
    /// column floor has no predecessor, whatever the previous
    /// column's top bit holds). Scans only the words where the
    /// unyielded range meets the visible span, so an empty or
    /// disjoint column -- and a remainder query after the last
    /// segment was yielded, where `search` is past the span --
    /// costs O(1) instead of rescanning the yielded prefix.
    fn column_segment_count(&self, column: usize, search: usize) -> usize {
        let height = self.height as usize;
        let Some((first, last)) = self.visible_span else {
            return 0;
        };
        let from = (column * height).max(first).max(search);
        let to = ((column + 1) * height - 1).min(last);
        if from > to {
            return 0;
        }
        let mut count = 0usize;
        // Predecessor of the first scanned word's bit 0: clear in
        // every case that reaches here -- `from` is the column
        // floor (no in-column predecessor), the visible span's
        // first bit (its predecessor is clear by definition of
        // the span), or `search` one past a yielded segment
        // (then `search` is past the floor and the bit there is
        // clear, the run having ended at it, so the next set
        // bit's predecessor is read from the word or is this
        // clear bit 0).
        let mut prev_last = false;
        // Iterate the word slice directly: indexing `words` per
        // word paid a bounds check the visible-span invariant
        // already guarantees, and the edge tests re-divided
        // `from`/`to` by 64 on every word.
        let first_word = from >> 6;
        let last_offset = (to >> 6) - first_word;
        for (offset, &orig) in self.words[first_word..=first_word + last_offset]
            .iter()
            .enumerate()
        {
            let mut bits = orig;
            if offset == 0 {
                bits &= bits_from(from & 63);
            }
            if offset == last_offset {
                bits &= bits_below((to & 63) + 1);
            }
            // A set bit starts a segment when its predecessor is
            // clear, read from the unmasked word; at the column
            // floor the predecessor is forced clear so the
            // previous column's top bit cannot suppress the count.
            let mut pred = (orig << 1) | u64::from(prev_last);
            if offset == 0 && from == column * height {
                pred &= !(1u64 << (from & 63));
            }
            count += (bits & !pred).count_ones() as usize;
            prev_last = orig >> 63 & 1 == 1;
        }
        count
    }
    /// Like vanilla's callback traversal, changes made by the visitor affect the
    /// next run search, but do not change the already selected run's boundaries.
    /// An error stops traversal immediately and retains visitor mutations.
    /// Copied from Horizon; the Bedrock harmonization is the shared
    /// [`Cursor`], so packed columns >= 256 stay invisible here exactly as
    /// in [`Self::columns`] instead of wrapping onto an in-chunk column.
    ///
    /// Test-only in this tree: every production consumer (the Horizon
    /// generator's `apply_carving_mask_shared`, the Bedrock server's
    /// `live48::carving::apply_mask_bedrock`, forest-rock ground lookup)
    /// traverses via [`Self::columns`], so the callback form has no
    /// production caller and is demoted rather than kept as dead
    /// production surface. Its semantics stay pinned by the test below
    /// in case a future caller needs mutation during traversal.
    #[cfg(test)]
    fn try_visit_mut<E>(
        &mut self,
        mut visitor: impl FnMut(&mut Self, CarvingColumn) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut cursor = Cursor::new(self);
        while let Some(column) = cursor.next(self) {
            visitor(self, column)?;
        }
        Ok(())
    }
    /// The `CarvingColumn` for packed `column` spanning inclusive
    /// in-column Y offsets `lo..=hi`: the single owner of the
    /// packed-column decode and offset-to-Y conversion shared by
    /// [`Self::columns`] and [`Self::column_runs`].
    fn segment(&self, column: usize, lo: usize, hi: usize) -> CarvingColumn {
        CarvingColumn {
            x: (column >> 4) as i32,
            z: (column & 15) as i32,
            min_y: self.min_y.wrapping_add(lo as i32),
            max_y: self.min_y.wrapping_add(hi as i32),
        }
    }
    /// First packed run at or after `from`, as inclusive
    /// `(start, end)` with `end < limit`, scanning only the
    /// words `from..limit` spans; bits at or past `limit`
    /// never count, so a neighbouring column's carving
    /// cannot leak in or extend the scan. One pass finds
    /// both ends: the previous pair of helpers rescanned
    /// the start word to find the clear bit after the set
    /// bit they had just located, so a segment lying in
    /// one word -- the common ellipsoid column run -- paid
    /// two word scans per segment yielded, and a long run
    /// paid a second load of its first word.
    fn next_run(&self, from: usize, limit: usize) -> Option<(usize, usize)> {
        if from >= limit {
            return None;
        }
        let first_word = from >> 6;
        let last_word = (limit - 1) >> 6;
        // Words past the written length are clear: cap the
        // slice there instead of bounds-checking each word.
        let end_word = (last_word + 1).min(self.words.len());
        if first_word >= end_word {
            return None;
        }
        let words = &self.words[first_word..end_word];
        let last_offset = last_word - first_word;
        for (offset, &orig) in words.iter().enumerate() {
            // A zero word holds no run start under any edge
            // mask, so skip it before the offset/mask work:
            // a sparse mask's traversal crosses mostly zero
            // words between its first and last visible bits,
            // and each one paid both edge compares (plus the
            // masked-zero compare) to be passed over. A
            // nonzero word pays one extra compare instead;
            // the masked-zero check below still catches a
            // word whose set bits all lie outside
            // `from..limit`.
            if orig == 0 {
                continue;
            }
            let mut bits = orig;
            if offset == 0 {
                bits &= bits_from(from & 63);
            }
            if offset == last_offset && limit & 63 != 0 {
                bits &= bits_below(limit & 63);
            }
            if bits == 0 {
                continue;
            }
            let start_bit = bits.trailing_zeros() as usize;
            let start = (first_word + offset) * 64 + start_bit;
            // Contiguous set bits from `start` within this
            // word; bits below `start` shift away, and a
            // run reaching `limit` caps there even if the
            // word's bits past it (the next column) are set.
            let run_len = (orig >> start_bit).trailing_ones() as usize;
            if start_bit + run_len < 64 || start + run_len >= limit {
                return Some((start, (start + run_len - 1).min(limit - 1)));
            }
            // The run fills the rest of the word: extend
            // over whole words until a word that is not
            // all ones (its trailing ones end the run,
            // capped at `limit`) or the slice ends, where
            // the run ends at the scan boundary -- `limit`
            // itself, or the first unwritten word.
            for (ext_offset, &word) in words[offset + 1..].iter().enumerate() {
                if word != u64::MAX {
                    let word_start = (first_word + offset + 1 + ext_offset) * 64;
                    let end = word_start + word.trailing_ones() as usize - 1;
                    return Some((start, end.min(limit - 1)));
                }
            }
            return Some((start, (end_word * 64).min(limit) - 1));
        }
        None
    }
}

struct Cursor {
    search: usize,
    /// Reference column for decoding the next run's start
    /// without dividing by `height`: `search_bound` is
    /// `(search_column + 1) * height` and
    /// `search_column * height <= search`, so a start at or
    /// after `search` below `search_bound` lies in
    /// `search_column` and one below `search_bound + height`
    /// in the next column; only a gap of two or more columns
    /// falls back to division. The initial reference is
    /// column 0, which the first visible bit may be past;
    /// after a run it is the exact column holding `search`,
    /// or 256 at the chunk top, where the visible-span check
    /// ends traversal before any decode.
    search_column: usize,
    search_bound: usize,
    /// Selected packed run not yet fully split:
    /// `(start, end, column, end_column)`, with `end_column`
    /// decoded once when the run was found instead of
    /// dividing `end` by `height` for every column segment
    /// the run splits into.
    run: Option<(usize, usize, usize, usize)>,
    done: bool,
}
impl Cursor {
    /// Start at the first visible bit; a mask with none (uncarved, or
    /// only invisible bits past the chunk) is exhausted immediately,
    /// without scanning its words.
    fn new(mask: &CarvingMask) -> Self {
        let height = mask.height as usize;
        match mask.visible_span {
            Some((first, _)) => Self {
                search: first,
                search_column: 0,
                search_bound: height,
                run: None,
                done: false,
            },
            None => Self {
                search: 0,
                search_column: 0,
                search_bound: height,
                run: None,
                done: true,
            },
        }
    }
    fn next(&mut self, mask: &CarvingMask) -> Option<CarvingColumn> {
        if self.done {
            return None;
        }
        let height = mask.height as usize;
        let (start, end, column, end_column) = match self.run {
            Some(run) => run,
            None => {
                // Stop after the last visible bit instead of scanning
                // the invisible tail. The span is read fresh, so a
                // `try_visit_mut` visitor carving ahead widens it and
                // the new bit is still visited; that bit is itself
                // set, so the search then finds a bit at or before it.
                let Some((_, last)) = mask.visible_span else {
                    self.done = true;
                    return None;
                };
                if self.search > last {
                    self.done = true;
                    return None;
                }
                // Bound the scan by the last visible bit: it
                // is itself set, so the first run at or after
                // `search` starts at or before it, and no set
                // bit past it is stored (invisible bits are
                // dropped at write time), so the run also
                // ends at or before it. That is the same run
                // the old unbounded search plus chunk-capped
                // clear scan found, in one pass.
                let Some((start, end)) = mask.next_run(self.search, last + 1) else {
                    self.done = true;
                    return None;
                };
                // Decode the run's columns from the search
                // reference instead of dividing both ends by
                // `height` for every segment: the common
                // segment lies in the reference column or the
                // next (likewise its end), and only a wider
                // gap or a run spanning three or more columns
                // divides, once.
                let column = if start < self.search_bound {
                    self.search_column
                } else if start < self.search_bound + height {
                    self.search_column + 1
                } else {
                    start / height
                };
                let column_bound = (column + 1) * height;
                let end_column = if end < column_bound {
                    column
                } else if end < column_bound + height {
                    column + 1
                } else {
                    end / height
                };
                self.search = end + 1;
                // Reference for the next search: the exact
                // column holding `search`, so a
                // `try_visit_mut` visitor carving at or ahead
                // of `search` still decodes from a reference
                // at or before the bit it set.
                let end_bound = (end_column + 1) * height;
                if self.search == end_bound {
                    self.search_column = end_column + 1;
                    self.search_bound = end_bound + height;
                } else {
                    self.search_column = end_column;
                    self.search_bound = end_bound;
                }
                (start, end, column, end_column)
            }
        };
        self.run =
            (column < end_column).then_some((start, end, column + 1, end_column));
        let base = column * height;
        Some(mask.segment(
            column,
            start.saturating_sub(base),
            (end - base).min(height - 1),
        ))
    }
}

/// [`CarvingMask::columns`] iterator: exact-size from the
/// mask's maintained segment count, fused via `Cursor`'s
/// latched `done`. Named (not `impl Trait`) like
/// [`CarvingColumn`], as the return surface of a production
/// traversal; its fields stay private. The opaque form also
/// broke this file's own tests: it hid `ColumnRuns`'
/// `total_segments` from the lazy-count test and kept a
/// `columns` iterator's borrow live until scope end (its
/// destructor might use it), so carving after polling an
/// exhausted iterator did not compile.
pub struct Columns<'a> {
    mask: &'a CarvingMask,
    cursor: Cursor,
    remaining_segments: usize,
}
impl Iterator for Columns<'_> {
    type Item = CarvingColumn;
    fn next(&mut self) -> Option<CarvingColumn> {
        let column = self.cursor.next(self.mask)?;
        self.remaining_segments -= 1;
        Some(column)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining_segments, Some(self.remaining_segments))
    }
    fn count(self) -> usize {
        // Exact-size: the maintained count, no traversal.
        self.remaining_segments
    }
}
impl ExactSizeIterator for Columns<'_> {
    fn len(&self) -> usize {
        self.remaining_segments
    }
}
impl std::iter::FusedIterator for Columns<'_> {}

/// [`CarvingMask::column_runs`] iterator: exact-size from the
/// segment count taken lazily on first `len`/`size_hint`/
/// `count` (cached in `total_segments`; plain traversal never
/// pays for it), fused via the latched `state`. Named for
/// the same reason as [`Columns`]; fields stay private.
pub struct ColumnRuns<'a> {
    mask: &'a CarvingMask,
    // (search, limit, packed column); `None` once exhausted.
    state: Option<(usize, usize, usize)>,
    yielded_segments: usize,
    total_segments: std::cell::Cell<Option<usize>>,
}
impl ColumnRuns<'_> {
    /// Segments not yet yielded. The first query scans only the
    /// unyielded words once (from `search`, bounded by the
    /// visible span) and caches the total as yielded + remainder,
    /// so asking after partial -- or complete -- traversal never
    /// rescans the yielded prefix; an exhausted iterator
    /// (`state` latched `None`, whether by yielding the last
    /// segment, an empty/disjoint column, or an out-of-range
    /// packed column) has none left by construction and never
    /// scans.
    fn remaining(&self) -> usize {
        if let Some(total) = self.total_segments.get() {
            return total - self.yielded_segments;
        }
        match self.state {
            Some((search, _, column)) => {
                let remaining = self.mask.column_segment_count(column, search);
                self.total_segments
                    .set(Some(self.yielded_segments + remaining));
                remaining
            }
            None => 0,
        }
    }
    /// Latch exhausted, recording the yielded count as the
    /// total so a later `len` stays O(1) instead of rescanning
    /// a column traversal already proved empty/drained.
    fn exhaust(&mut self) -> Option<CarvingColumn> {
        self.state = None;
        if self.total_segments.get().is_none() {
            self.total_segments.set(Some(self.yielded_segments));
        }
        None
    }
}
impl Iterator for ColumnRuns<'_> {
    type Item = CarvingColumn;
    fn next(&mut self) -> Option<CarvingColumn> {
        let mask = self.mask;
        let height = mask.height as usize;
        let Some((search, limit, column)) = self.state else {
            return self.exhaust();
        };
        // The visible span bounds the search: a column wholly
        // before/after every visible bit is empty without
        // touching its words. An empty mask latches exhausted
        // like every other `None` path here, so repeated polls
        // stay `None` without rechecking the span.
        let Some((first, last)) = mask.visible_span else {
            return self.exhaust();
        };
        if last < search || first >= limit {
            return self.exhaust();
        }
        // Cap the scan at the last visible bit as well as
        // the column limit: no set bit past it is stored,
        // so the run ends there either way, and a column
        // whose carving ends early in the mask does not
        // scan its remaining words for a clear bit.
        let Some((start, end)) = mask.next_run(search.max(first), limit.min(last + 1))
        else {
            return self.exhaust();
        };
        self.state = (end + 1 < limit).then_some((end + 1, limit, column));
        self.yielded_segments += 1;
        let base = column * height;
        Some(mask.segment(column, start - base, end - base))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.remaining();
        (remaining, Some(remaining))
    }
    fn count(self) -> usize {
        // Exact-size: the (lazily counted) remainder, no traversal.
        self.remaining()
    }
}
impl ExactSizeIterator for ColumnRuns<'_> {
    fn len(&self) -> usize {
        self.remaining()
    }
}
impl std::iter::FusedIterator for ColumnRuns<'_> {}

#[cfg(test)]
mod tests {
    use super::{CarvingColumn, CarvingMask, CarvingMaskError};

    fn columns(mask: &CarvingMask) -> Vec<CarvingColumn> {
        mask.columns().collect()
    }

    /// Descending per-cell oracle: the exact semantics `carve_range`
    /// must reproduce, including partial writes before an error.
    fn per_cell(
        min_y: i32,
        max_y: i32,
        x: i32,
        z: i32,
        y_lo: i32,
        y_hi: i32,
    ) -> (Result<(), CarvingMaskError>, Vec<CarvingColumn>) {
        let mut mask = CarvingMask::new(min_y, max_y).unwrap();
        let mut result = Ok(());
        let mut y = y_hi;
        while y >= y_lo {
            result = mask.carve(x, y, z);
            if result.is_err() || y == y_lo {
                break;
            }
            y -= 1;
        }
        (result, columns(&mask))
    }

    fn assert_range_matches_per_cell(
        min_y: i32,
        max_y: i32,
        x: i32,
        z: i32,
        y_lo: i32,
        y_hi: i32,
    ) {
        let mut mask = CarvingMask::new(min_y, max_y).unwrap();
        let result = mask.carve_range(x, y_lo, y_hi, z);
        let (want_result, want_columns) = per_cell(min_y, max_y, x, z, y_lo, y_hi);
        assert_eq!(
            (result, columns(&mask)),
            (want_result, want_columns.clone()),
            "carve_range({x}, {y_lo}..={y_hi}, {z}) on {min_y}..={max_y}"
        );
        assert_eq!(mask.is_empty(), want_columns.is_empty());
        // The maintained counts must match the oracle traversal
        // too, not just the segments it yields: a whole-word
        // portion that miscounted a merge would still traverse
        // correctly while `columns().len()`/`cell_count()` lied.
        use std::iter::ExactSizeIterator as _;
        assert_eq!(mask.columns().len(), want_columns.len());
        assert_eq!(
            mask.cell_count(),
            want_columns
                .iter()
                .map(|c| (c.max_y - c.min_y + 1) as usize)
                .sum::<usize>()
        );
    }

    #[test]
    fn packed_column_and_word_masks_pin_their_boundaries() {
        use super::{bits_below, bits_from, packed_column};
        assert_eq!(packed_column(1, 16), 16);
        assert_eq!(packed_column(1, -1), -1);
        assert_eq!(packed_column(15, 15), 255);
        assert_eq!(bits_from(0), u64::MAX);
        assert_eq!(bits_from(63), 1u64 << 63);
        assert_eq!(bits_below(0), 0);
        assert_eq!(bits_below(1), 1);
        assert_eq!(bits_below(64), u64::MAX);
    }

    #[test]
    fn carve_range_in_bounds_matches_per_cell_carving() {
        // (min_y, max_y, x, z, y_lo, y_hi): full first/last columns,
        // single cell, exact-word and word-crossing runs, partial
        // multi-word runs, a height that is not a multiple of 64
        // ending at a column boundary, and a height-1 mask.
        for case in [
            (-64, 319, 0, 0, -64, 319),
            (-64, 319, 15, 15, -64, 319),
            (-64, 319, 1, 2, 10, 10),
            (-64, 319, 3, 5, -1, 0),
            (0, 127, 0, 0, 0, 63),
            (0, 127, 0, 0, 64, 127),
            (0, 127, 0, 0, 63, 64),
            (0, 127, 0, 0, 1, 126),
            (0, 127, 0, 0, 0, 127),
            (0, 64, 0, 1, 60, 64),
            (0, 63, 0, 0, 0, 63),
            (0, 0, 15, 15, 0, 0),
        ] {
            let (min_y, max_y, x, z, y_lo, y_hi) = case;
            assert_range_matches_per_cell(min_y, max_y, x, z, y_lo, y_hi);
        }
    }

    #[test]
    fn carve_range_preserves_neighbouring_bits_and_unions() {
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 0, 0).unwrap();
        mask.carve(0, 65, 0).unwrap();
        mask.carve_range(0, 2, 62, 0).unwrap();
        // Gaps at y=1 and y=63..=64 stay clear; nothing outside the
        // run is set or cleared by the whole-word writes.
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 0 },
                CarvingColumn { x: 0, z: 0, min_y: 2, max_y: 62 },
                CarvingColumn { x: 0, z: 0, min_y: 65, max_y: 65 },
            ]
        );
        // Repeating a run is idempotent, and a bridging run unions.
        mask.carve_range(0, 2, 62, 0).unwrap();
        mask.carve_range(0, 1, 64, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 65 }]
        );
    }

    #[test]
    fn carve_range_merges_only_in_column_neighbours() {
        use std::iter::ExactSizeIterator as _;
        // Adjacent segment below, then a range bridging to the
        // segment above: one segment throughout, counted in
        // the write pass.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 10, 0).unwrap();
        mask.carve_range(0, 11, 20, 0).unwrap();
        assert_eq!(mask.columns().len(), 1);
        mask.carve(0, 30, 0).unwrap();
        assert_eq!(mask.columns().len(), 2);
        mask.carve_range(0, 21, 29, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 10, max_y: 30 }]
        );
        // Run starting on a word boundary (y=64) with the
        // neighbour below set in the previous word, and a run
        // ending just below a word-boundary neighbour above.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 63, 0).unwrap();
        mask.carve_range(0, 64, 70, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 63, max_y: 70 }]
        );
        mask.carve(1, 64, 1).unwrap();
        mask.carve_range(1, 60, 63, 1).unwrap();
        assert_eq!(mask.columns().len(), 2);
        assert_eq!(mask.column_runs(1, 1).count(), 1);
        // Column edges never merge: a full column plus the
        // next column's bottom bit are two segments even
        // though the packed bits are contiguous.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve_range(0, 0, 15, 0).unwrap();
        mask.carve_range(0, 0, 0, 1).unwrap();
        assert_eq!(mask.columns().len(), 2);
        // Re-carving from the column floor while the previous
        // column's top bit is set in the same word still
        // counts the existing segment once, not zero times.
        mask.carve_range(0, 0, 15, 1).unwrap();
        assert_eq!(mask.columns().len(), 2);
        assert_eq!(columns(&mask).len(), 2);
    }

    #[test]
    fn carve_range_fallback_matches_descending_per_cell_carving() {
        // Out-of-bounds runs must match descending per-cell
        // carving: Java bitwise-OR aliasing, runs spilling past
        // min_y/max_y into neighbouring columns, packed columns
        // outside 0..256 spilling into the chunk, and errors after
        // partial descending writes.
        for case in [
            (-64, 319, 1, 16, 9, 11),
            (-64, 319, 1, -1, 9, 11),
            (-64, 319, 0, 0, -66, -62),
            (-64, 319, 0, 0, 318, 321),
            (-64, 319, 16, 0, 0, 2),
            (-64, 319, 0, 1, -65, -63),
            // Whole-word column portions: a full-height run
            // spilling past both mask edges into the neighbouring
            // columns, a full-height aliasing column, a run
            // crossing the whole chunk height and failing below
            // index 0 after its visible writes, and a run whose
            // top is invisible past the last column.
            (-64, 319, 8, 8, -70, 325),
            (-64, 319, 1, 16, -64, 319),
            (0, 127, 0, 0, -200, 200),
            (0, 15, 15, 15, 0, 100),
            (0, 15, 15, 15, -100, 15),
            (0, 15, 15, 15, 16, 100),
            // Packed column 256 (x=16) below min_y: the invisible
            // top cells drop, then the visible indices spill into
            // the last in-chunk columns by whole words, not per
            // cell; a taller spill carves the whole chunk before
            // the negative index below it fails. A negative packed
            // column (x=-1) likewise enters the visible range from
            // above as y descends, then errors below index 0.
            (0, 15, 16, 0, -20, 5),
            (0, 15, 16, 0, -5000, 5),
            (0, 15, -1, 0, 250, 300),
        ] {
            let (min_y, max_y, x, z, y_lo, y_hi) = case;
            assert_range_matches_per_cell(min_y, max_y, x, z, y_lo, y_hi);
        }
        // Descending order is observable at the capacity cap: the
        // top cell fails first, so the valid cell below it (index
        // 2^24 - 1) is never carved and existing cells are untouched.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        mask.carve(2, 0, 2).unwrap();
        let before = columns(&mask);
        assert_eq!(
            mask.carve_range(0, (1 << 24) - 65, (1 << 24) - 64, 0),
            Err(CarvingMaskError::Capacity)
        );
        assert_eq!(columns(&mask), before);
        // Symmetrically, a run below min_y in column 0 carves its
        // in-bounds top cells before the negative index errors.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        assert_eq!(
            mask.carve_range(0, -66, -62, 0),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: -64, max_y: -62 }]
        );
    }

    #[test]
    fn carve_range_empty_run_is_a_no_op() {
        for (x, y_lo, y_hi, z) in [
            (0, 10, 9, 0),
            (100, 5, 4, -100),
            (0, i32::MAX, i32::MIN, 0),
        ] {
            let mut mask = CarvingMask::new(-64, 319).unwrap();
            assert_eq!(mask.carve_range(x, y_lo, y_hi, z), Ok(()));
            assert!(mask.is_empty());
        }
    }

    #[test]
    fn carve_range_skips_leading_invisible_prefix_without_changing_semantics() {
        // Height 16: visible indices are 0..4096. A run starting
        // at the largest accepted index (2^24 - 1) begins with
        // ~16.7M invisible cells; iterating them per cell was
        // pure no-op work, since `carve` drops every one. The
        // skip must land exactly on the first visible cell:
        // here that cell is also `y_lo`, the top of column
        // (15, 15), and nothing below it is carved.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        assert_eq!(mask.carve_range(0, 4095, (1 << 24) - 1, 0), Ok(()));
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 15, z: 15, min_y: 15, max_y: 15 }]
        );
        assert_eq!(mask.cell_count(), 1);
        // A run ending inside the invisible block (packed
        // column 256 at x=16, every cell invisible) is a no-op
        // that allocates nothing, however tall it is.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        assert_eq!(mask.carve_range(16, 0, 16_000_000, 0), Ok(()));
        assert!(mask.is_empty());
        assert_eq!(mask.cell_count(), 0);
        assert_eq!(mask.words.len(), 0);
        assert_eq!(mask.words.capacity(), 0);
        // Crossing the whole invisible block into the visible
        // indices keeps the descending partial writes and the
        // first error below them: every in-chunk cell is
        // carved, then index -1 fails.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        assert_eq!(
            mask.carve_range(0, -1, (1 << 24) - 1, 0),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert_eq!(mask.cell_count(), 256 * 16);
        assert_eq!(columns(&mask).len(), 256);
        assert_eq!(
            columns(&mask)[255],
            CarvingColumn { x: 15, z: 15, min_y: 0, max_y: 15 }
        );
        // Starting above the invisible block still fails on the
        // first (top) cell, before any visible cell below it.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        assert_eq!(
            mask.carve_range(0, 0, 1 << 24, 0),
            Err(CarvingMaskError::Capacity)
        );
        assert!(mask.is_empty());
    }

    #[test]
    fn out_of_range_coordinates_alias_by_bitwise_or_like_java() {
        // (x=1, z=16): (1 << 4) | 16 == 16, the same column as (1, 0);
        // addition would have produced column 32, i.e. (2, 0).
        let mut aliased = CarvingMask::new(-64, 319).unwrap();
        aliased.carve(1, 10, 16).unwrap();
        assert_eq!(
            aliased.columns().collect::<Vec<_>>(),
            [CarvingColumn {
                x: 1,
                z: 0,
                min_y: 10,
                max_y: 10,
            }]
        );
        // (x=1, z=-1): (1 << 4) | -1 == -1, so the index is negative;
        // addition would have accepted it as column 15.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        assert_eq!(
            mask.carve(1, 10, -1),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert!(mask.is_empty());
    }

    #[test]
    fn columns_past_the_chunk_are_invisible_not_wrapped() {
        // x=16 packs to column 256, which no in-chunk lookup reads:
        // it must not wrap onto (0, 0) as a duplicate column, and a
        // mask holding only such bits is empty for traversal.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        mask.carve(16, 10, 0).unwrap();
        assert!(mask.is_empty());
        assert_eq!(columns(&mask), []);
        // Polling past the end stays exhausted instead of rescanning
        // the invisible tail.
        let mut iter = mask.columns();
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None);
        mask.carve(0, 10, 0).unwrap();
        assert!(!mask.is_empty());
        assert_eq!(
            columns(&mask),
            [CarvingColumn {
                x: 0,
                z: 0,
                min_y: 10,
                max_y: 10,
            }]
        );
        // A packed run crossing from column 255 into 256 yields only
        // its in-chunk segment.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        mask.carve(15, 319, 15).unwrap();
        mask.carve(16, -64, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn {
                x: 15,
                z: 15,
                min_y: 319,
                max_y: 319,
            }]
        );
    }

    #[test]
    fn columns_split_a_run_spanning_several_columns() {
        // One packed run: top of column (0, 0), all of (0, 1), and
        // the bottom of (0, 2). Traversal must emit one segment per
        // column, clamped to that column's Y bounds.
        let mut mask = CarvingMask::new(0, 9).unwrap();
        mask.carve_range(0, 8, 9, 0).unwrap();
        mask.carve_range(0, 0, 9, 1).unwrap();
        mask.carve_range(0, 0, 1, 2).unwrap();
        let expected = [
            CarvingColumn { x: 0, z: 0, min_y: 8, max_y: 9 },
            CarvingColumn { x: 0, z: 1, min_y: 0, max_y: 9 },
            CarvingColumn { x: 0, z: 2, min_y: 0, max_y: 1 },
        ];
        assert_eq!(columns(&mask), expected);
        // A clone owns its words: carving it leaves the original
        // mask's traversal unchanged.
        let mut cloned = mask.clone();
        cloned.carve(15, 9, 15).unwrap();
        assert_eq!(columns(&mask), expected);
        assert_eq!(columns(&cloned).len(), expected.len() + 1);
    }

    #[test]
    fn is_empty_span_tracks_only_visible_successful_carves() {
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        assert!(mask.is_empty());
        // Failed carves set no bit and must not widen the span.
        assert_eq!(
            mask.carve(1, 10, -1),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert!(mask.is_empty());
        // An invisible bit past the chunk (packed column 256) does
        // not count, exactly as traversal ignores it.
        mask.carve(16, 10, 0).unwrap();
        assert!(mask.is_empty());
        // An out-of-bounds range that errors after partial descending
        // writes has carved visible cells, so it is not empty.
        assert_eq!(
            mask.carve_range(0, -66, -62, 0),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert!(!mask.is_empty());
        // The span survives cloning and further invisible carves.
        let mut cloned = mask.clone();
        cloned.carve(20, 0, 0).unwrap();
        assert!(!cloned.is_empty());
        // The fast-path range flips a fresh mask on its own.
        let mut ranged = CarvingMask::new(0, 15).unwrap();
        assert!(ranged.is_empty());
        ranged.carve_range(15, 0, 15, 15).unwrap();
        assert!(!ranged.is_empty());
    }

    #[test]
    fn visible_span_widens_both_ways_and_bounds_traversal() {
        // Sparse mask carved only in the last column, plus an
        // invisible tail bit: traversal starts at the visible span
        // and stops after it, yielding exactly the one segment.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        mask.carve(15, 319, 15).unwrap();
        mask.carve(16, -64, 0).unwrap(); // packed column 256
        assert_eq!(mask.visible_span, Some((255 * 384 + 383, 255 * 384 + 383)));
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 15, z: 15, min_y: 319, max_y: 319 }]
        );
        // Carving a lower index afterwards widens the span downward;
        // the earlier segment is still yielded after the new one.
        mask.carve(0, -64, 0).unwrap();
        assert_eq!(mask.visible_span, Some((0, 255 * 384 + 383)));
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: -64, max_y: -64 },
                CarvingColumn { x: 15, z: 15, min_y: 319, max_y: 319 },
            ]
        );
        // A clone's span widens independently of the original.
        let mut cloned = mask.clone();
        cloned.carve_range(0, -63, -60, 1).unwrap();
        assert_eq!(mask.visible_span, Some((0, 255 * 384 + 383)));
        assert_eq!(columns(&cloned).len(), 3);
        // Invisible-only mask: no span, traversal exhausted at once.
        let mut invisible = CarvingMask::new(-64, 319).unwrap();
        invisible.carve(16, 10, 0).unwrap();
        assert_eq!(invisible.visible_span, None);
        assert_eq!(columns(&invisible), []);
    }

    #[test]
    fn empty_mask_allocates_nothing_sparse_mask_retains_no_full_bound() {
        // Overworld-height mask: a fresh (or cloned) uncarved mask
        // holds no allocation, so per-chunk generation and the
        // Bedrock mask cache retain nothing for cave-free chunks.
        let mut mask = CarvingMask::new(-63, 312).unwrap();
        assert_eq!(mask.words.capacity(), 0);
        assert_eq!(mask.clone().words.capacity(), 0);
        assert!(mask.is_empty());
        // One carved cell must not retain the full in-bounds bound
        // (256 columns * 376 height bits = 1504 words) in the
        // per-chunk cache: capacity grows geometrically from the
        // highest word actually written, never past that bound.
        mask.carve(0, -63, 0).unwrap();
        let full = (256 * 376usize).div_ceil(64);
        assert!(mask.words.capacity() < full / 8, "{}", mask.words.capacity());
        // Growing to the last column still lands exactly on the
        // bound, and the carved output is unchanged by the growth
        // path (per-cell, then whole-range over the same column).
        mask.carve(15, 312, 15).unwrap();
        assert!(mask.words.capacity() >= full);
        mask.carve_range(15, -63, 312, 15).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: -63, max_y: -63 },
                CarvingColumn { x: 15, z: 15, min_y: -63, max_y: 312 },
            ]
        );
        // Same through the range fast path as the first write: a
        // short early-column run retains a fraction of the bound,
        // and a later last-column carve still reaches it.
        let mut ranged = CarvingMask::new(-63, 312).unwrap();
        ranged.carve_range(3, 0, 10, 4).unwrap();
        assert!(ranged.words.capacity() < full / 2, "{}", ranged.words.capacity());
        ranged.carve(15, 312, 15).unwrap();
        assert!(ranged.words.capacity() >= full);
        assert_eq!(ranged.cell_count(), 11 + 1);
    }

    #[test]
    fn invisible_carves_allocate_nothing_and_keep_error_semantics() {
        // A bit past the chunk (packed column >= 256) is invisible
        // to every reader, so storing it only resized the dense
        // words up to its index: one carve just under the 2^24 cap
        // retained 262,144 words (2 MiB), cloned with the mask,
        // for a bit traversal could never observe. It is now
        // dropped after the error checks, allocating nothing.
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        // Index 2^24 - 1: the largest accepted invisible index.
        mask.carve(0, (1 << 24) - 65, 0).unwrap();
        mask.carve(16, 10, 0).unwrap(); // packed column 256
        assert_eq!(mask.words.len(), 0);
        assert_eq!(mask.words.capacity(), 0);
        assert!(mask.is_empty());
        assert_eq!(mask.cell_count(), 0);
        assert_eq!(columns(&mask), []);
        // Error semantics are unchanged by the drop: at the cap
        // still Capacity, negative still NegativeIndex, and
        // neither allocates.
        assert_eq!(
            mask.carve(0, (1 << 24) - 64, 0),
            Err(CarvingMaskError::Capacity)
        );
        assert_eq!(
            mask.carve(1, 10, -1),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert_eq!(mask.words.capacity(), 0);
        // A visible carve afterwards works and stays sparse, and
        // a further invisible carve does not grow the words past
        // what the visible bit needs.
        mask.carve(0, -64, 0).unwrap();
        let (len, capacity) = (mask.words.len(), mask.words.capacity());
        mask.carve(16, 319, 0).unwrap();
        assert_eq!((mask.words.len(), mask.words.capacity()), (len, capacity));
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: -64, max_y: -64 }]
        );
        assert_eq!(mask.cell_count(), 1);
        // Aliased/spilled bits that land inside the chunk are
        // still stored exactly as before.
        mask.carve(1, 10, 16).unwrap(); // aliases column (1, 0)
        mask.carve(0, 320, 0).unwrap(); // spills into column (0, 1)
        assert_eq!(mask.cell_count(), 3);
        assert_eq!(columns(&mask).len(), 3);
    }

    #[test]
    fn column_runs_match_filtered_columns_without_scanning_others() {
        // Height 65: a column spans two words and its top bit shares
        // a word with the next column's bottom bits, so edge masking
        // is exercised on both sides.
        let mut mask = CarvingMask::new(-10, 54).unwrap();
        mask.carve_range(0, -10, 54, 0).unwrap(); // full column (0,0)
        mask.carve_range(0, -10, -1, 1).unwrap();
        mask.carve(0, 54, 1).unwrap(); // split runs in (0,1)
        mask.carve(3, 0, 5).unwrap();
        mask.carve(1, 10, 16).unwrap(); // aliases packed column (1,0)
        mask.carve(16, 10, 0).unwrap(); // packed column 256: invisible
        for x in -1..17 {
            for z in -1..17 {
                let packed = (x << 4) | z;
                let expected: Vec<_> = if (0..256).contains(&packed) {
                    columns(&mask)
                        .into_iter()
                        .filter(|c| c.x == packed >> 4 && c.z == packed & 15)
                        .collect()
                } else {
                    Vec::new()
                };
                assert_eq!(
                    mask.column_runs(x, z).collect::<Vec<_>>(),
                    expected,
                    "column_runs({x}, {z})"
                );
            }
        }
        // Exhaustion is stable, and an uncarved / invisible-only mask
        // yields nothing for every column.
        let mut runs = mask.column_runs(3, 5);
        assert_eq!(
            runs.next(),
            Some(CarvingColumn { x: 3, z: 5, min_y: 0, max_y: 0 })
        );
        assert_eq!(runs.next(), None);
        assert_eq!(runs.next(), None);
        let mut invisible = CarvingMask::new(-64, 319).unwrap();
        invisible.carve(16, 10, 0).unwrap();
        assert_eq!(invisible.column_runs(0, 0).count(), 0);
        assert_eq!(invisible.column_runs(16, 0).count(), 0);
        // Empty-mask exhaustion is latched across polls.
        let mut empty_runs = invisible.column_runs(0, 0);
        assert_eq!(empty_runs.next(), None);
        assert_eq!(empty_runs.next(), None);
    }

    #[test]
    fn cell_count_matches_column_run_lengths_and_ignores_invisible() {
        // Oracle: the run-length sum `carving_mask_cell_count`
        // computed before delegating to the popcount.
        fn oracle(mask: &CarvingMask) -> usize {
            mask.columns()
                .map(|c| (c.max_y - c.min_y + 1) as usize)
                .sum()
        }
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        assert_eq!(mask.cell_count(), 0);
        // Invisible bits past the chunk never count, exactly as
        // traversal and `is_empty` ignore them.
        mask.carve(16, 10, 0).unwrap();
        assert_eq!(mask.cell_count(), 0);
        assert_eq!(mask.cell_count(), oracle(&mask));
        // Aliased, spilled and ranged bits count once each, as the
        // visible cells traversal yields.
        mask.carve(1, 10, 16).unwrap(); // aliases column (1, 0)
        mask.carve(0, 320, 0).unwrap(); // spills into column (0, 1)
        mask.carve_range(3, -64, 319, 5).unwrap();
        mask.carve_range(3, 0, 100, 5).unwrap(); // union: no double count
        mask.carve(15, 319, 15).unwrap();
        assert_eq!(mask.cell_count(), 1 + 1 + 384 + 1);
        assert_eq!(mask.cell_count(), oracle(&mask));
        // A full mask counts every in-chunk cell.
        let mut full = CarvingMask::new(0, 64).unwrap();
        for x in 0..16 {
            for z in 0..16 {
                full.carve_range(x, 0, 64, z).unwrap();
            }
        }
        assert_eq!(full.cell_count(), 256 * 65);
        assert_eq!(full.cell_count(), oracle(&full));
        // Cloning preserves the count; carving the clone does not
        // move the original's.
        let mut cloned = mask.clone();
        cloned.carve(2, 2, 2).unwrap();
        assert_eq!(cloned.cell_count(), mask.cell_count() + 1);
    }

    #[test]
    fn cell_count_tracks_only_newly_set_visible_bits() {
        // The maintained count must not move for re-carved bits,
        // fully or partially overlapping fast-path ranges (edge
        // and whole middle words), or invisible bits; an
        // out-of-bounds range counts exactly its partial visible
        // writes.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve(0, 0, 0).unwrap();
        mask.carve(0, 0, 0).unwrap();
        assert_eq!(mask.cell_count(), 1);
        mask.carve_range(0, 0, 255, 0).unwrap();
        assert_eq!(mask.cell_count(), 256);
        mask.carve_range(0, 32, 224, 0).unwrap();
        assert_eq!(mask.cell_count(), 256);
        mask.carve_range(0, 128, 255, 1).unwrap();
        assert_eq!(mask.cell_count(), 384);
        mask.carve_range(0, 0, 255, 1).unwrap();
        assert_eq!(mask.cell_count(), 512);
        mask.carve(16, 0, 0).unwrap();
        mask.carve(16, 0, 0).unwrap();
        assert_eq!(mask.cell_count(), 512);
        let mut partial = CarvingMask::new(-64, 319).unwrap();
        assert_eq!(
            partial.carve_range(0, -66, -62, 0),
            Err(CarvingMaskError::NegativeIndex)
        );
        assert_eq!(partial.cell_count(), 3);
        // A clone carries the count; carving it (new or already
        // set bits) moves only the clone's.
        let mut cloned = partial.clone();
        cloned.carve(0, -64, 0).unwrap();
        assert_eq!(cloned.cell_count(), 3);
        cloned.carve(0, -61, 0).unwrap();
        assert_eq!(cloned.cell_count(), 4);
        assert_eq!(partial.cell_count(), 3);
    }

    #[test]
    fn fixed_budget_ellipsoid_wrapper_matches_explicit_budget() {
        // `carve_ellipsoid` has no production or external test
        // caller (production paths pass a shared budget); pin the
        // cfg(test) wrapper against the explicit-budget entry so
        // the demoted surface cannot silently drift from it.
        use super::{carve_ellipsoid, carve_ellipsoid_with_budget};
        use crate::position::ChunkPos;
        let mut wrapped = CarvingMask::new(0, 63).unwrap();
        carve_ellipsoid(
            ChunkPos::new(0, 0),
            [8.0, 32.0, 8.0],
            4.0,
            4.0,
            &mut wrapped,
            |_, _| false,
        )
        .unwrap();
        let mut explicit = CarvingMask::new(0, 63).unwrap();
        carve_ellipsoid_with_budget(
            ChunkPos::new(0, 0),
            [8.0, 32.0, 8.0],
            4.0,
            4.0,
            &mut explicit,
            |_, _| false,
            &mut (1 << 24),
        )
        .unwrap();
        assert!(!wrapped.is_empty());
        assert_eq!(columns(&wrapped), columns(&explicit));
        assert_eq!(wrapped.cell_count(), explicit.cell_count());
    }

    #[test]
    fn debug_summarizes_the_mask_without_dumping_packed_words() {
        let mut mask = CarvingMask::new(-64, 319).unwrap();
        mask.carve(15, 319, 15).unwrap();
        mask.carve(16, 319, 0).unwrap(); // invisible: dropped, not stored
        let text = format!("{mask:?}");
        assert!(text.contains("min_y: -64"), "{text}");
        assert!(text.contains("max_y: 319"), "{text}");
        assert!(text.contains("cell_count: 1"), "{text}");
        assert!(text.contains("segments: 1"), "{text}");
        // Summary only: no per-word dump however many words the
        // mask retains.
        assert!(text.len() < 120, "{text}");
    }

    #[test]
    fn bedrock_dimension_bounds_carve_edge_to_edge() {
        // Bedrock 1.21.50 dimension heights the production callers
        // build masks for: overworld -64..=319, nether 0..=127,
        // end 0..=255. A full-height column at a corner must
        // traverse as one segment spanning exactly those bounds,
        // with no spill into the neighbouring column.
        for (min_y, max_y) in [(-64, 319), (0, 127), (0, 255)] {
            let mut mask = CarvingMask::new(min_y, max_y).unwrap();
            mask.carve_range(15, min_y, max_y, 15).unwrap();
            assert_eq!(
                columns(&mask),
                [CarvingColumn { x: 15, z: 15, min_y, max_y }],
                "{min_y}..={max_y}"
            );
            assert_eq!(mask.cell_count(), (max_y - min_y + 1) as usize);
            assert_eq!(
                mask.column_runs(15, 15).collect::<Vec<_>>(),
                columns(&mask)
            );
            assert_eq!(mask.column_runs(15, 14).count(), 0);
        }
        // Reversed bounds and heights past the 4064 cap are
        // rejected; the cap itself is accepted.
        assert_eq!(
            CarvingMask::new(0, -1).unwrap_err(),
            CarvingMaskError::InvalidBounds
        );
        assert_eq!(
            CarvingMask::new(0, 4064).unwrap_err(),
            CarvingMaskError::InvalidBounds
        );
        assert!(CarvingMask::new(0, 4063).unwrap().is_empty());
    }

    #[test]
    fn columns_is_exact_size_and_fused_through_merges_and_aliases() {
        use std::iter::ExactSizeIterator as _;
        // Merge arithmetic: isolated, extending, bridging, and
        // a packed run crossing a column boundary (two
        // segments, never one), plus an invisible bit.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        assert_eq!(mask.columns().len(), 0);
        mask.carve(0, 2, 0).unwrap();
        mask.carve(0, 4, 0).unwrap();
        assert_eq!(mask.columns().len(), 2);
        mask.carve(0, 3, 0).unwrap(); // bridges the two
        assert_eq!(mask.columns().len(), 1);
        mask.carve_range(0, 5, 15, 0).unwrap(); // extends it
        mask.carve_range(0, 0, 15, 1).unwrap(); // adjacent column: new segment
        mask.carve(16, 0, 0).unwrap(); // invisible: no segment
        assert_eq!(mask.columns().len(), 2);
        assert_eq!(mask.columns().size_hint(), (2, Some(2)));
        let mut iter = mask.columns();
        assert!(iter.next().is_some());
        assert_eq!(iter.len(), 1);
        assert_eq!(iter.size_hint(), (1, Some(1)));
        assert!(iter.next().is_some());
        assert_eq!(iter.len(), 0);
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next(), None); // fused
        // A range bridging two segments and a range inside an
        // existing segment, through the fast path.
        let mut ranged = CarvingMask::new(0, 63).unwrap();
        ranged.carve_range(1, 0, 10, 1).unwrap();
        ranged.carve_range(1, 20, 30, 1).unwrap();
        assert_eq!(ranged.columns().len(), 2);
        ranged.carve_range(1, 5, 25, 1).unwrap(); // bridges both
        assert_eq!(ranged.columns().len(), 1);
        ranged.carve_range(1, 12, 18, 1).unwrap(); // inside it
        assert_eq!(ranged.columns().len(), 1);
        // Deterministic pseudo-random carves/ranges (aliasing,
        // spill and invisible coordinates included): the
        // maintained count must always equal the traversed
        // segment count, and column_runs' hint must bound its
        // count and latch exhausted.
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for height in [1i32, 2, 16, 65] {
            let mut mask = CarvingMask::new(-8, -8 + height - 1).unwrap();
            for _ in 0..400 {
                let x = (next() % 20) as i32 - 2;
                let z = (next() % 20) as i32 - 2;
                let y = -11 + (next() % (height as u64 + 6)) as i32;
                if next() % 3 == 0 {
                    let _ = mask.carve_range(x, y, y + (next() % 12) as i32, z);
                } else {
                    let _ = mask.carve(x, y, z);
                }
                assert_eq!(mask.columns().len(), columns(&mask).len());
                assert_eq!(mask.columns().size_hint().0, columns(&mask).len());
            }
            for x in -1..17 {
                for z in -1..17 {
                    // Exact-size: len/hint/count all equal the
                    // traversed segment count, for aliasing and
                    // out-of-range columns too.
                    let runs = mask.column_runs(x, z);
                    let count = mask.column_runs(x, z).count();
                    assert_eq!(runs.len(), count, "column_runs({x}, {z}) len");
                    assert_eq!(runs.size_hint(), (count, Some(count)));
                    assert_eq!(runs.count(), count);
                }
            }
            let mut runs = mask.column_runs(0, 0);
            while runs.next().is_some() {}
            assert_eq!(runs.len(), 0);
            assert_eq!(runs.size_hint(), (0, Some(0)));
            assert_eq!(runs.next(), None);
            assert_eq!(runs.next(), None); // fused
        }
    }

    #[test]
    fn column_runs_is_exact_size_through_merges_aliases_and_partial_use() {
        use std::iter::ExactSizeIterator as _;
        // Height 65: segments cross a word boundary and the column
        // floor shares a word with the previous column's top bit,
        // which must not suppress the floor segment's count.
        let mut mask = CarvingMask::new(-10, 54).unwrap();
        mask.carve_range(0, -10, 54, 0).unwrap(); // full previous column
        mask.carve_range(0, -10, -1, 1).unwrap();
        mask.carve(0, 54, 1).unwrap();
        mask.carve(1, 10, 16).unwrap(); // aliases packed column (1, 0)
        mask.carve(16, 10, 0).unwrap(); // invisible: counts nowhere
        assert_eq!(mask.column_runs(0, 0).len(), 1);
        assert_eq!(mask.column_runs(0, 1).len(), 2);
        assert_eq!(mask.column_runs(0, 1).size_hint(), (2, Some(2)));
        assert_eq!(mask.column_runs(1, 16).len(), 1);
        assert_eq!(mask.column_runs(16, 0).len(), 0);
        assert_eq!(mask.column_runs(3, 3).len(), 0);
        // Partial consumption decrements the exact remainder;
        // count() on the remainder needs no traversal.
        let mut runs = mask.column_runs(0, 1);
        assert!(runs.next().is_some());
        assert_eq!(runs.len(), 1);
        assert_eq!(runs.count(), 1);
        // Bridging the two segments drops the count to one, and a
        // clone counts independently.
        mask.carve_range(0, 0, 53, 1).unwrap();
        assert_eq!(mask.column_runs(0, 1).len(), 1);
        let mut cloned = mask.clone();
        cloned.carve(0, 0, 2).unwrap();
        assert_eq!(cloned.column_runs(0, 2).len(), 1);
        assert_eq!(mask.column_runs(0, 2).len(), 0);
        // columns().count() is the maintained exact count too.
        assert_eq!(mask.columns().count(), mask.columns().len());
    }

    #[test]
    fn column_runs_counts_segments_lazily_only_when_asked() {
        use std::iter::ExactSizeIterator as _;
        // The production caller only traverses (`for col in
        // mask.column_runs(..)` in the forest-rock lookup), so
        // construction and `next` must not pay the segment-count
        // word scan; only `len`/`size_hint`/`count` (hence
        // `collect`) trigger it, once, and the answer stays
        // exact before, during, and after traversal.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve_range(2, 0, 10, 3).unwrap();
        mask.carve(2, 20, 3).unwrap();
        mask.carve_range(2, 30, 40, 3).unwrap();
        let mut runs = mask.column_runs(2, 3);
        assert_eq!(runs.total_segments.get(), None);
        assert_eq!(
            runs.next(),
            Some(CarvingColumn { x: 2, z: 3, min_y: 0, max_y: 10 })
        );
        assert_eq!(runs.total_segments.get(), None);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs.total_segments.get(), Some(3));
        assert_eq!(runs.size_hint(), (2, Some(2)));
        assert_eq!(runs.by_ref().count(), 2);
        assert_eq!(runs.len(), 0);
        assert_eq!(runs.next(), None);
        assert_eq!(runs.next(), None); // fused
        // A fully traversed iterator that was never asked its
        // length latches the yielded total on exhaustion, so a
        // late `len` is exact without rescanning the column.
        let mut drained = mask.column_runs(2, 3);
        // Manual polls (not `collect`, which polls past the end
        // and would latch exhaustion itself).
        assert_eq!(drained.next().map(|c| c.max_y), Some(10));
        assert_eq!(drained.next().map(|c| c.max_y), Some(20));
        assert_eq!(drained.next().map(|c| c.max_y), Some(40));
        assert_eq!(drained.total_segments.get(), None);
        assert_eq!(drained.next(), None);
        assert_eq!(drained.total_segments.get(), Some(3));
        assert_eq!(drained.len(), 0);
        // Empty and out-of-range columns: exact zero, latched.
        let mut empty = mask.column_runs(0, 0);
        assert_eq!(empty.len(), 0);
        assert_eq!(empty.next(), None);
        assert_eq!(empty.len(), 0);
        let mut outside = mask.column_runs(16, 0);
        assert_eq!(outside.len(), 0);
        assert_eq!(outside.next(), None);
        assert_eq!(outside.count(), 0);
        // `collect` still sees the exact hint up front.
        assert_eq!(mask.column_runs(2, 3).collect::<Vec<_>>().len(), 3);
        // Asking after the last segment was yielded but before
        // polling `None` is exact too, and the cached total is
        // the yielded count: the remainder scan starts past the
        // visible span, so it recounts nothing.
        let mut tail = mask.column_runs(2, 3);
        assert_eq!(tail.next().map(|c| c.max_y), Some(10));
        assert_eq!(tail.next().map(|c| c.max_y), Some(20));
        assert_eq!(tail.next().map(|c| c.max_y), Some(40));
        assert_eq!(tail.len(), 0);
        assert_eq!(tail.total_segments.get(), Some(3));
        assert_eq!(tail.next(), None);
        assert_eq!(tail.len(), 0);
        // A search landing on a word boundary (segment ending
        // at bit 63) counts only the segment above it.
        let mut boundary = CarvingMask::new(0, 127).unwrap();
        boundary.carve_range(0, 0, 63, 0).unwrap();
        boundary.carve(0, 65, 0).unwrap();
        let mut runs = boundary.column_runs(0, 0);
        assert_eq!(runs.next().map(|c| c.max_y), Some(63));
        assert_eq!(runs.len(), 1);
        assert_eq!(runs.total_segments.get(), Some(2));
        assert_eq!(runs.next().map(|c| c.max_y), Some(65));
        assert_eq!(runs.len(), 0);
    }

    #[test]
    fn carve_range_recarving_fully_set_words_preserves_counts() {
        use std::iter::ExactSizeIterator as _;
        // Overlapping ellipsoid runs re-carve words that are
        // already fully set; those words skip the popcounts
        // and the store, so pin the segment/cell counts they
        // must still produce: exact re-carve (predecessor
        // clear), re-carve inside a segment (predecessor
        // set), and extensions past both ends.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve_range(0, 10, 200, 0).unwrap();
        mask.carve_range(0, 10, 200, 0).unwrap();
        mask.carve_range(0, 64, 127, 0).unwrap();
        assert_eq!(mask.columns().len(), 1);
        assert_eq!(mask.cell_count(), 191);
        mask.carve_range(0, 0, 9, 0).unwrap();
        mask.carve_range(0, 201, 255, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 255 }]
        );
        assert_eq!(mask.cell_count(), 256);
        // Mixed words in one bridging run: the first word's
        // run bits are fully set, the middle and last words
        // only partly, and the segment above the run already
        // continues its last bit.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve_range(0, 0, 70, 0).unwrap();
        mask.carve_range(0, 130, 200, 0).unwrap();
        assert_eq!(mask.columns().len(), 2);
        mask.carve_range(0, 60, 140, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 200 }]
        );
        assert_eq!(mask.cell_count(), 201);
        // A fully set run at a column floor sharing a word
        // with the previous column's top bit still counts
        // its own segment, not the previous column's.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve_range(0, 0, 15, 0).unwrap();
        mask.carve_range(0, 0, 15, 1).unwrap();
        mask.carve_range(0, 0, 15, 1).unwrap();
        assert_eq!(mask.columns().len(), 2);
        assert_eq!(mask.cell_count(), 32);
    }

    #[test]
    fn carve_range_middle_words_empty_full_and_mixed_preserve_counts() {
        use std::iter::ExactSizeIterator as _;
        // A run spanning five words: the three middle words
        // take the wholly-inside-the-run path, one in each
        // state -- empty (64 new bits, no segment start),
        // full (one touching segment), and mixed (its three
        // segment starts counted from the pre-write bits).
        // Neighbours just below and above the run merge too,
        // so six seeded segments become one.
        let mut mask = CarvingMask::new(0, 319).unwrap();
        mask.carve(0, 59, 0).unwrap(); // neighbour below
        mask.carve_range(0, 128, 191, 0).unwrap(); // full middle word
        mask.carve(0, 200, 0).unwrap(); // mixed middle word:
        mask.carve_range(0, 210, 220, 0).unwrap();
        mask.carve(0, 255, 0).unwrap();
        mask.carve(0, 261, 0).unwrap(); // neighbour above
        assert_eq!(mask.columns().len(), 6);
        mask.carve_range(0, 60, 260, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 59, max_y: 261 }]
        );
        assert_eq!(mask.cell_count(), 203);
        assert_eq!(mask.columns().len(), 1);
        assert_eq!(mask.column_runs(0, 0).len(), 1);
        // An empty middle word leaves the next word's first
        // existing bit with its clear pre-write predecessor:
        // that segment still counts as touching, so the
        // segment total drops by the merge, not by one less.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve(0, 10, 0).unwrap();
        mask.carve_range(0, 128, 140, 0).unwrap();
        mask.carve_range(0, 60, 190, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 10, max_y: 10 },
                CarvingColumn { x: 0, z: 0, min_y: 60, max_y: 190 },
            ]
        );
        assert_eq!(mask.cell_count(), 132);
        assert_eq!(mask.columns().len(), 2);
        // The mirror transition: a full middle word's set
        // top bit is the next word's predecessor, so a
        // segment continuing across that boundary is one
        // touching segment, never two.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve_range(0, 64, 140, 0).unwrap();
        mask.carve_range(0, 60, 190, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 60, max_y: 190 }]
        );
        assert_eq!(mask.cell_count(), 131);
        assert_eq!(mask.columns().len(), 1);
    }

    #[test]
    fn columns_decodes_same_next_far_and_spanning_columns() {
        // Cursor column decoding tracks a reference column
        // instead of dividing by height per segment; pin
        // every decode path: same column, next column, a
        // gap of two or more columns, a packed run spanning
        // three columns, a segment ending at a column
        // ceiling, and the last column.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve(0, 2, 0).unwrap();
        mask.carve(0, 5, 0).unwrap(); // same column
        mask.carve_range(0, 14, 15, 1).unwrap(); // next column, to its ceiling
        mask.carve_range(0, 0, 15, 2).unwrap(); // run continues...
        mask.carve_range(0, 0, 1, 3).unwrap(); // ...into a third column
        mask.carve(10, 3, 10).unwrap(); // far column
        mask.carve(15, 15, 15).unwrap(); // last column ceiling
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 2, max_y: 2 },
                CarvingColumn { x: 0, z: 0, min_y: 5, max_y: 5 },
                CarvingColumn { x: 0, z: 1, min_y: 14, max_y: 15 },
                CarvingColumn { x: 0, z: 2, min_y: 0, max_y: 15 },
                CarvingColumn { x: 0, z: 3, min_y: 0, max_y: 1 },
                CarvingColumn { x: 10, z: 10, min_y: 3, max_y: 3 },
                CarvingColumn { x: 15, z: 15, min_y: 15, max_y: 15 },
            ]
        );
        // Segment ending at a ceiling, then a segment in
        // the next column after a gap at its floor.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve_range(0, 14, 15, 0).unwrap();
        mask.carve(0, 2, 1).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 14, max_y: 15 },
                CarvingColumn { x: 0, z: 1, min_y: 2, max_y: 2 },
            ]
        );
        // Height 1: every packed bit is its own column, so
        // a contiguous run splits per bit and a far bit
        // decodes after a wide gap.
        let mut mask = CarvingMask::new(7, 7).unwrap();
        mask.carve(0, 7, 0).unwrap();
        mask.carve(0, 7, 1).unwrap();
        mask.carve(0, 7, 2).unwrap();
        mask.carve(15, 7, 15).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 7, max_y: 7 },
                CarvingColumn { x: 0, z: 1, min_y: 7, max_y: 7 },
                CarvingColumn { x: 0, z: 2, min_y: 7, max_y: 7 },
                CarvingColumn { x: 15, z: 15, min_y: 7, max_y: 7 },
            ]
        );
        // A visitor carving far ahead of the cursor: the
        // extension at the search position is visited next,
        // then the far column.
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve(0, 2, 0).unwrap();
        let mut seen = Vec::new();
        mask.try_visit_mut(|mask, column| {
            seen.push(column);
            if seen.len() == 1 {
                mask.carve(0, 3, 0).unwrap();
                mask.carve(15, 15, 15).unwrap();
            }
            Ok::<(), ()>(())
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                CarvingColumn { x: 0, z: 0, min_y: 2, max_y: 2 },
                CarvingColumn { x: 0, z: 0, min_y: 3, max_y: 3 },
                CarvingColumn { x: 15, z: 15, min_y: 15, max_y: 15 },
            ]
        );
    }

    #[test]
    fn carve_cell_segment_delta_at_word_and_column_boundaries() {
        use std::iter::ExactSizeIterator as _;
        // Bridging across a word boundary inside one column:
        // the new bit at y=63 reads its predecessor from its
        // own word and its successor from the next word's
        // bit 0, merging the two segments into one.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 62, 0).unwrap();
        mask.carve(0, 64, 0).unwrap();
        assert_eq!(mask.columns().len(), 2);
        mask.carve(0, 63, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 62, max_y: 64 }]
        );
        assert_eq!(mask.cell_count(), 3);
        // The mirror edge: a new bit at a word boundary
        // (y=64) reads its predecessor from the previous
        // word's top bit and bridges the same way.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 63, 0).unwrap();
        mask.carve(0, 65, 0).unwrap();
        mask.carve(0, 64, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 63, max_y: 65 }]
        );
        // Column ceiling and the next column's floor are
        // packed-adjacent but never one segment, whether the
        // floor bit arrives in bounds or spilled past max_y
        // (the wrapped-index offset fallback).
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(0, 127, 0).unwrap();
        mask.carve(0, 128, 0).unwrap(); // spills to column (0, 1) floor
        assert_eq!(mask.columns().len(), 2);
        mask.carve(0, 1, 1).unwrap(); // extends the floor segment
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 127, max_y: 127 },
                CarvingColumn { x: 0, z: 1, min_y: 0, max_y: 1 },
            ]
        );
        // An aliased in-chunk column (x=1, z=16 packs to
        // column (1, 0)) bridges its in-bounds neighbours.
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(1, 9, 0).unwrap();
        mask.carve(1, 11, 0).unwrap();
        mask.carve(1, 10, 16).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 1, z: 0, min_y: 9, max_y: 11 }]
        );
        assert_eq!(mask.cell_count(), 3);
    }

    #[test]
    fn try_visit_mut_mutations_affect_next_search_not_selected_run() {
        // Horizon/vanilla callback semantics: a bit carved by the
        // visitor ahead of the cursor is visited later in the same
        // traversal, a bit carved behind the cursor is not revisited,
        // and extending the selected run does not widen its already
        // selected segment (the extension is found by the next run
        // search as its own segment).
        let mut mask = CarvingMask::new(0, 15).unwrap();
        mask.carve(0, 2, 0).unwrap();
        mask.carve(16, 2, 0).unwrap(); // packed column 256: invisible
        let mut seen = Vec::new();
        let result = mask.try_visit_mut(|mask, column| {
            seen.push(column);
            if seen.len() == 1 {
                mask.carve(0, 3, 0).unwrap(); // extends selected run
                mask.carve(0, 0, 0).unwrap(); // behind the cursor
                mask.carve(1, 5, 0).unwrap(); // ahead: visited next
            }
            Ok::<(), ()>(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(
            seen,
            [
                CarvingColumn { x: 0, z: 0, min_y: 2, max_y: 2 },
                CarvingColumn { x: 0, z: 0, min_y: 3, max_y: 3 },
                CarvingColumn { x: 1, z: 0, min_y: 5, max_y: 5 },
            ]
        );
        // Visitor mutations are retained after traversal:
        // y=0 behind the cursor and the y=3 extension are
        // both carved, still split by the clear y=1.
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 0 },
                CarvingColumn { x: 0, z: 0, min_y: 2, max_y: 3 },
                CarvingColumn { x: 1, z: 0, min_y: 5, max_y: 5 },
            ]
        );
        // An error stops traversal immediately, retaining mutations
        // made before it; later columns are never visited.
        let mut visited = 0;
        let result = mask.try_visit_mut(|mask, _column| {
            visited += 1;
            mask.carve(2, 7, 0).unwrap();
            Err::<(), _>("stop")
        });
        assert_eq!(result, Err("stop"));
        assert_eq!(visited, 1);
        assert!(columns(&mask).contains(&CarvingColumn {
            x: 2,
            z: 0,
            min_y: 7,
            max_y: 7,
        }));
    }

    #[test]
    fn next_run_scan_caps_at_column_and_word_boundaries() {
        // The fused set/clear scan must cap a run at the
        // column limit even when the next column's bits are
        // set in the same word past it, extend over whole
        // all-ones words, and stop after a sparse gap at
        // the last visible bit.
        let mut mask = CarvingMask::new(0, 9).unwrap();
        mask.carve_range(0, 8, 9, 0).unwrap();
        mask.carve_range(0, 0, 9, 1).unwrap(); // same word, past the limit
        assert_eq!(
            mask.column_runs(0, 0).collect::<Vec<_>>(),
            [CarvingColumn { x: 0, z: 0, min_y: 8, max_y: 9 }]
        );
        assert_eq!(columns(&mask).len(), 2);
        // Limit exactly on a word boundary: a full column
        // plus the next column's floor bit stay separate.
        let mut mask = CarvingMask::new(0, 63).unwrap();
        mask.carve_range(0, 0, 63, 0).unwrap();
        mask.carve(0, 0, 1).unwrap();
        assert_eq!(
            mask.column_runs(0, 0).collect::<Vec<_>>(),
            [CarvingColumn { x: 0, z: 0, min_y: 0, max_y: 63 }]
        );
        // Whole-word extension across three words, then a
        // sparse gap to the mask's last visible bit.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve_range(0, 60, 200, 0).unwrap();
        mask.carve(15, 255, 15).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 60, max_y: 200 },
                CarvingColumn { x: 15, z: 15, min_y: 255, max_y: 255 },
            ]
        );
        assert_eq!(
            mask.column_runs(15, 15).collect::<Vec<_>>(),
            [CarvingColumn { x: 15, z: 15, min_y: 255, max_y: 255 }]
        );
        assert_eq!(mask.column_runs(0, 1).count(), 0);
    }

    #[test]
    fn recarving_a_set_visible_bit_is_a_no_op() {
        // Overlapping carvers re-carve set cells; `carve_cell`
        // now returns early for them instead of re-storing the
        // word and re-widening the span. Pin that the early
        // return changes nothing observable -- span, counts,
        // segments, retained words -- however the same packed
        // index is reached: directly, through the bitwise-OR
        // alias (1, z=16) for column (1, 0), spilled past
        // `max_y` into the next column's floor, or set by the
        // `carve_range` fast path first.
        use std::iter::ExactSizeIterator as _;
        let mut mask = CarvingMask::new(0, 127).unwrap();
        mask.carve(1, 10, 0).unwrap();
        mask.carve(0, 128, 0).unwrap(); // spills to column (0, 1) floor
        mask.carve_range(2, 60, 70, 3).unwrap();
        let snapshot = (
            mask.visible_span,
            mask.cell_count(),
            mask.columns().len(),
            mask.words.len(),
            mask.words.capacity(),
            columns(&mask),
        );
        mask.carve(1, 10, 0).unwrap();
        mask.carve(1, 10, 16).unwrap(); // alias of the same bit
        mask.carve(0, 128, 0).unwrap();
        mask.carve(0, 0, 1).unwrap(); // the spilled bit, in bounds
        mask.carve(2, 65, 3).unwrap(); // inside the fast-path run
        assert_eq!(
            (
                mask.visible_span,
                mask.cell_count(),
                mask.columns().len(),
                mask.words.len(),
                mask.words.capacity(),
                columns(&mask),
            ),
            snapshot
        );
        // A neighbouring clear bit still carves normally after
        // the early returns (bridging nothing, extending the
        // aliased column's segment by one).
        mask.carve(1, 11, 16).unwrap();
        assert_eq!(mask.cell_count(), snapshot.1 + 1);
        assert!(columns(&mask).contains(&CarvingColumn {
            x: 1,
            z: 0,
            min_y: 10,
            max_y: 11,
        }));
    }

    #[test]
    fn carve_range_neighbours_across_word_and_column_edges_merge_exactly() {
        // The fast path reads the run's in-column neighbours
        // directly from its first/last words (previous word
        // for a word-aligned start, `get` only above a
        // word-top end); pin every probe position so the
        // direct reads cannot drift from the segment count.
        use std::iter::ExactSizeIterator as _;
        // Neighbour below a word-aligned start (y=63, run
        // from y=64) merges; neighbour above a word-top end
        // (run to y=127, existing y=128) merges too.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve(0, 63, 0).unwrap();
        mask.carve_range(0, 64, 70, 0).unwrap();
        mask.carve(0, 128, 0).unwrap();
        mask.carve_range(0, 120, 127, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 63, max_y: 70 },
                CarvingColumn { x: 0, z: 0, min_y: 120, max_y: 128 },
            ]
        );
        assert_eq!(mask.cell_count(), 8 + 9);
        // Neighbour above already continued by the run's
        // last bit (existing y=127..=128, run to y=127) is
        // the same segment, not a second touching one.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve_range(0, 127, 128, 0).unwrap();
        mask.carve_range(0, 120, 127, 0).unwrap();
        assert_eq!(
            columns(&mask),
            [CarvingColumn { x: 0, z: 0, min_y: 120, max_y: 128 }]
        );
        assert_eq!(mask.columns().len(), 1);
        assert_eq!(mask.cell_count(), 9);
        // Packed-adjacent bits across a column edge are not
        // neighbours: a run at the next column's floor
        // (word-aligned start, previous column's ceiling
        // set) and a run to a column ceiling (next column's
        // floor set) both stay separate segments.
        let mut mask = CarvingMask::new(0, 63).unwrap();
        mask.carve(0, 63, 0).unwrap();
        mask.carve_range(0, 0, 5, 1).unwrap();
        mask.carve_range(0, 58, 63, 2).unwrap();
        mask.carve(0, 0, 3).unwrap();
        assert_eq!(mask.columns().len(), 4);
        assert_eq!(
            columns(&mask),
            [
                CarvingColumn { x: 0, z: 0, min_y: 63, max_y: 63 },
                CarvingColumn { x: 0, z: 1, min_y: 0, max_y: 5 },
                CarvingColumn { x: 0, z: 2, min_y: 58, max_y: 63 },
                CarvingColumn { x: 0, z: 3, min_y: 0, max_y: 0 },
            ]
        );
    }

    #[test]
    fn next_run_skips_zero_words_across_sparse_gaps() {
        // The scan skips a zero word before the edge-mask
        // work; pin that a segment after a multi-word zero
        // gap is still found exactly -- at a word boundary
        // (y=192, after the zero words for y=64..=191) and
        // at the column ceiling -- through both traversals,
        // with the exact-size counts intact.
        use std::iter::ExactSizeIterator as _;
        let mut mask = CarvingMask::new(0, 511).unwrap();
        mask.carve(0, 63, 0).unwrap(); // top of word 0
        mask.carve(0, 192, 0).unwrap(); // bit 0 of word 3
        mask.carve(0, 511, 0).unwrap(); // column ceiling
        let expected = [
            CarvingColumn { x: 0, z: 0, min_y: 63, max_y: 63 },
            CarvingColumn { x: 0, z: 0, min_y: 192, max_y: 192 },
            CarvingColumn { x: 0, z: 0, min_y: 511, max_y: 511 },
        ];
        assert_eq!(columns(&mask), expected);
        assert_eq!(mask.columns().len(), expected.len());
        assert_eq!(mask.column_runs(0, 0).collect::<Vec<_>>(), expected);
        assert_eq!(mask.column_runs(0, 0).len(), expected.len());
        assert_eq!(mask.column_runs(0, 0).count(), expected.len());
        assert_eq!(mask.cell_count(), 3);
        // A nonzero word whose set bits all lie below the
        // search position is not a zero word: the masked-
        // zero check must still pass over it (and the zero
        // words after it) to the next segment.
        let mut mask = CarvingMask::new(0, 255).unwrap();
        mask.carve(0, 10, 0).unwrap();
        mask.carve(0, 200, 0).unwrap();
        let mut runs = mask.column_runs(0, 0);
        assert_eq!(
            runs.next(),
            Some(CarvingColumn { x: 0, z: 0, min_y: 10, max_y: 10 })
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs.next(),
            Some(CarvingColumn { x: 0, z: 0, min_y: 200, max_y: 200 })
        );
        assert_eq!(runs.next(), None);
        assert_eq!(runs.len(), 0);
        // Likewise a word whose set bits lie past the
        // column limit (the next column's floor sharing
        // the ceiling's word) yields nothing for this
        // column beyond its own ceiling segment.
        let mut mask = CarvingMask::new(0, 99).unwrap();
        mask.carve(0, 99, 0).unwrap();
        mask.carve(0, 0, 1).unwrap(); // packed bit 100, same word
        assert_eq!(
            mask.column_runs(0, 0).collect::<Vec<_>>(),
            [CarvingColumn { x: 0, z: 0, min_y: 99, max_y: 99 }]
        );
        assert_eq!(mask.column_runs(0, 0).len(), 1);
        assert_eq!(mask.columns().len(), 2);
    }
}
