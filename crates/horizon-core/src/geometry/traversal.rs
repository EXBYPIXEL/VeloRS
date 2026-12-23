//! Ordered block visits for a finite ray, as in BlockGetter.traverseBlocks.
use super::{Vec3, floor_i32};
use crate::position::BlockPos;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraversalError {
    NonFinite,
    VisitLimit,
    /// Only the sibling sweep (`sweep_intersected_blocks`) returns this;
    /// block traversal itself never does. It shares this error type so
    /// callers handle one geometry failure enum.
    InvalidBounds,
}
impl fmt::Display for TraversalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "block traversal failed: {self:?}")
    }
}
impl std::error::Error for TraversalError {}

/// Visit blocks in vanilla ray order until the visitor returns Some, or the
/// segment is exhausted. `None` corresponds to vanilla's miss callback.
///
/// Non-finite geometry and exceeding the caller's visit budget return typed
/// errors. Previously invoked callbacks are not rolled back on a budget error.
pub fn traverse_blocks<T>(
    start: Vec3,
    end: Vec3,
    max_visits: usize,
    visitor: impl FnMut(BlockPos) -> Option<T>,
) -> Result<Option<T>, TraversalError> {
    traverse_blocks_in_height(start, end, max_visits, None, visitor)
}

/// As [`traverse_blocks`], but outside `height` visit only the first cell of
/// each horizontal column: exactly the plain traversal's sequence with the
/// later cells of each outside column dropped, tie order included. This
/// keeps unloaded-column checks in traversal order without stepping through
/// arbitrarily long vertical spans of air.
pub fn traverse_blocks_in_height<T>(
    start: Vec3,
    end: Vec3,
    max_visits: usize,
    height: Option<&std::ops::Range<i32>>,
    mut visitor: impl FnMut(BlockPos) -> Option<T>,
) -> Result<Option<T>, TraversalError> {
    if !start.is_finite() || !end.is_finite() {
        return Err(TraversalError::NonFinite);
    }
    if start == end {
        return Ok(None);
    }
    let finish = end.lerp(start, -1e-7);
    let origin = start.lerp(end, -1e-7);
    let delta = origin.vector_to(finish).components();
    if !origin.is_finite() || !finish.is_finite() || delta.iter().any(|v| !v.is_finite()) {
        return Err(TraversalError::NonFinite);
    }
    let mut position = origin.components().map(floor_i32);
    let sign = delta.map(|v| {
        if v == 0.0 {
            0i32
        } else if v > 0.0 {
            1
        } else {
            -1
        }
    });
    let step = std::array::from_fn::<_, 3, _>(|i| {
        if sign[i] == 0 {
            f64::MAX
        } else {
            sign[i] as f64 / delta[i]
        }
    });
    let mut boundary = std::array::from_fn::<_, 3, _>(|i| {
        let value = origin.components()[i];
        let fraction = value - crate::jmath::floor_i64(value) as f64;
        step[i]
            * if sign[i] > 0 {
                1.0 - fraction
            } else {
                fraction
            }
    });
    // The plain traversal's Y cell and next Y boundary, shadowed while the
    // slab shortcut skips Y steps. Recomputing the Y cell from the ray at an
    // X/Z boundary loses vanilla's tie order (integer endpoints are the
    // common case), so the shadow advances with the same accumulated
    // boundary values the plain DDA compares.
    let mut y_cell = position[1];
    let mut y_boundary = boundary[1];
    let mut last_visited = None;
    let mut visited = 0;
    loop {
        // A zero-delta axis on an integer plane makes vanilla step in place
        // once; inside the slab that duplicate visit is vanilla's, outside
        // it is not a new column and is dropped with the rest of the column.
        let duplicate_outside = height.is_some_and(|h| !h.contains(&position[1]))
            && last_visited == Some(position);
        if !duplicate_outside {
            if visited == max_visits {
                return Err(TraversalError::VisitLimit);
            }
            visited += 1;
            last_visited = Some(position);
            if let Some(result) = visitor(BlockPos::new(position[0], position[1], position[2])) {
                return Ok(Some(result));
            }
        }
        // Outside the slab the next relevant Y plane is its entry face,
        // not the next integer. X and Z still use the original DDA.
        let mut entry = None;
        let outside = height.filter(|h| !h.contains(&position[1]));
        if let Some(h) = outside {
            // An empty or reversed range contains no cell, so it has no
            // entry face: every column stays collapsed to its first cell
            // (and `h.end - 1` below cannot overflow on `MIN..MIN`).
            if h.start < h.end && position[1] < h.start && sign[1] > 0 {
                entry = Some(h.start);
                boundary[1] = (f64::from(h.start) - origin.y) / delta[1];
            } else if h.start < h.end && position[1] >= h.end && sign[1] < 0 {
                entry = Some(h.end - 1);
                boundary[1] = (f64::from(h.end) - origin.y) / delta[1];
            } else {
                boundary[1] = f64::MAX;
            }
            if let Some(face) = entry {
                // In a tie zone the divided entry time can order against
                // X/Z (or the segment end) differently from the plain
                // accumulated Y boundary at the same face; use the latter.
                let crossings = face.abs_diff(y_cell);
                if crossings > 0
                    && crossings <= 1_000_000
                    && (boundary[1] - boundary[0])
                        .abs()
                        .min((boundary[1] - boundary[2]).abs())
                        .min((boundary[1] - 1.0).abs())
                        <= step[1]
                {
                    let mut face_boundary = y_boundary;
                    for _ in 1..crossings {
                        face_boundary += step[1];
                    }
                    boundary[1] = face_boundary;
                }
            }
        }
        if !(boundary[0] <= 1.0 || boundary[1] <= 1.0 || boundary[2] <= 1.0) {
            return Ok(None);
        }
        // Strict comparisons give Z priority on a three-way corner tie.
        let axis = if boundary[0] < boundary[1] {
            if boundary[0] < boundary[2] { 0 } else { 2 }
        } else if boundary[1] < boundary[2] {
            1
        } else {
            2
        };
        if axis == 1
            && let Some(y) = entry
        {
            // Advance the shadow across the skipped span to the entry cell;
            // a span too long to step is jumped in one multiplication, as
            // before, since only the column check reads those cells.
            let crossings = y.abs_diff(y_cell);
            if crossings <= 1_000_000 {
                for _ in 0..crossings {
                    y_cell = y_cell.wrapping_add(sign[1]);
                    y_boundary += step[1];
                }
            } else {
                y_boundary += f64::from(crossings) * step[1];
                y_cell = y;
            }
            position[1] = y;
            // The loop tail adds step[1]; land on the shadow boundary so
            // in-slab Y steps keep plain accumulated values.
            boundary[1] = y_boundary - step[1];
        } else {
            if axis != 1 && outside.is_some() && sign[1] != 0 {
                // Plain order crosses Y before an X step at the same time,
                // but after a Z step; advance the shadow accordingly.
                let t = boundary[axis];
                let due = if axis == 0 {
                    y_boundary <= t
                } else {
                    y_boundary < t
                };
                if due && (t - y_boundary) / step[1] > 1_000_000.0 {
                    let crossings = if axis == 0 {
                        ((t - y_boundary) / step[1]).floor() + 1.0
                    } else {
                        ((t - y_boundary) / step[1]).ceil()
                    };
                    y_boundary += crossings * step[1];
                    // On an integer plane the cell is the one plain order
                    // is in after this step: Z crosses before Y, X after.
                    let y = origin.y + delta[1] * t;
                    y_cell = if (axis == 2 && sign[1] > 0) || (axis == 0 && sign[1] < 0) {
                        floor_i32(y.ceil() - 1.0)
                    } else {
                        floor_i32(y)
                    };
                } else {
                    // The estimate bounds this loop; the cap only guards a
                    // step too small to move the accumulated boundary.
                    let mut steps = 0;
                    while if axis == 0 {
                        y_boundary <= t
                    } else {
                        y_boundary < t
                    } {
                        y_cell = y_cell.wrapping_add(sign[1]);
                        y_boundary += step[1];
                        steps += 1;
                        if steps > 1_000_001 {
                            y_boundary = t + step[1];
                            break;
                        }
                    }
                }
                position[1] = y_cell;
            }
            position[axis] = position[axis].wrapping_add(sign[axis]);
            if axis == 1 {
                y_cell = position[1];
                y_boundary += step[1];
            }
        }
        boundary[axis] += step[axis];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ray visits no cell outside the floors of its two ends grown by one (what a blast's ray shortcut reads
    /// instead of casting): random segments, short and long, axis-aligned and diagonal, ends on cell borders.
    #[test]
    fn a_ray_stays_within_the_floors_of_its_ends_and_one_more() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for k in 0..20_000 {
            let mut a = [0.0; 3];
            let mut b = [0.0; 3];
            for i in 0..3 {
                a[i] = (next() - 0.5) * 40.0;
                b[i] = a[i] + (next() - 0.5) * if k % 3 == 0 { 2.0 } else { 30.0 };
                if k % 7 == 0 {
                    a[i] = a[i].round();
                }
                if k % 11 == 0 {
                    b[i] = a[i];
                }
                if k % 13 == 0 {
                    b[i] = b[i].floor() + 0.5;
                }
            }
            let lo: [i32; 3] = std::array::from_fn(|i| a[i].min(b[i]).floor() as i32 - 1);
            let hi: [i32; 3] = std::array::from_fn(|i| a[i].max(b[i]).floor() as i32 + 1);
            let start = Vec3::new(a[0], a[1], a[2]);
            let end = Vec3::new(b[0], b[1], b[2]);
            let outside = traverse_blocks(start, end, 4096, |p| {
                let c = [p.x, p.y, p.z];
                (0..3).any(|i| c[i] < lo[i] || c[i] > hi[i]).then_some(p)
            });
            assert_eq!(outside, Ok(None), "{a:?} -> {b:?}");
        }
    }
    /// The height shortcut is the plain sequence with later cells of each
    /// outside column dropped, including integer-endpoint ties and the
    /// in-place step of a zero-delta axis on an integer plane.
    #[test]
    fn height_shortcut_matches_plain_traversal_collapsed_by_column() {
        let collect = |start: Vec3, end: Vec3, height: Option<&std::ops::Range<i32>>| {
            let mut cells = Vec::new();
            traverse_blocks_in_height::<()>(start, end, 4096, height, |p| {
                cells.push(p);
                None
            })
            .unwrap();
            cells
        };
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for k in 0..20_000 {
            let mut a = [0.0; 3];
            let mut b = [0.0; 3];
            for i in 0..3 {
                a[i] = (next() - 0.5) * 10.0;
                b[i] = a[i] + (next() - 0.5) * 16.0;
                if k % 5 == 0 {
                    a[i] = (a[i] * 2.0).round() / 2.0;
                }
                if k % 7 == 0 {
                    b[i] = (b[i] * 2.0).round() / 2.0;
                }
            }
            if k % 11 == 0 {
                b[1] = a[1];
            }
            let lo = (next() * 6.0) as i32 - 3;
            let height = lo..lo + 1 + (next() * 4.0) as i32;
            let start = Vec3::new(a[0], a[1], a[2]);
            let end = Vec3::new(b[0], b[1], b[2]);
            let mut expected = Vec::new();
            let mut column = None;
            for p in collect(start, end, None) {
                if height.contains(&p.y) {
                    expected.push(p);
                    column = None;
                } else if column != Some((p.x, p.z)) {
                    expected.push(p);
                    column = Some((p.x, p.z));
                }
            }
            assert_eq!(
                collect(start, end, Some(&height)),
                expected,
                "{a:?} -> {b:?} height {height:?}"
            );
        }
    }
    #[test]
    fn empty_vertical_spans_keep_column_entries_and_resume_in_height() {
        let mut cells = Vec::new();
        traverse_blocks_in_height::<()>(
            Vec3::new(0.5, 1_000_000_000.5, 0.5),
            Vec3::new(2.5, -999_999_999.5, 0.5),
            8,
            Some(&(0..2)),
            |p| {
                cells.push([p.x, p.y, p.z]);
                None
            },
        )
        .unwrap();
        assert_eq!(
            cells,
            [
                [0, 1_000_000_200, 0],
                [1, 500_000_000, 0],
                [1, 1, 0],
                [1, 0, 0],
                [1, -1, 0],
                [2, -500_000_000, 0],
            ]
        );
    }

    #[test]
    fn empty_or_reversed_height_collapses_every_column_without_entry() {
        // No cell is inside an empty/reversed range, so each column
        // contributes only its first cell; there is no entry face to jump
        // to (previously `5..5` also visited y=5, and `MIN..MIN` on a
        // descending ray overflowed computing `h.end - 1`).
        let collect = |start: Vec3, end: Vec3, height: std::ops::Range<i32>| {
            let mut cells = Vec::new();
            traverse_blocks_in_height::<()>(start, end, 64, Some(&height), |p| {
                cells.push([p.x, p.y, p.z]);
                None
            })
            .unwrap();
            cells
        };
        assert_eq!(
            collect(Vec3::new(0.5, 0.5, 0.5), Vec3::new(0.5, 10.5, 0.5), 5..5),
            [[0, 0, 0]]
        );
        assert_eq!(
            collect(
                Vec3::new(0.5, 10.5, 0.5),
                Vec3::new(2.5, 0.4, 0.5),
                i32::MIN..i32::MIN
            ),
            [[0, 10, 0], [1, 7, 0], [2, 2, 0]]
        );
    }

    #[test]
    fn corner_order_and_early_exit() {
        let mut visited = Vec::new();
        assert_eq!(
            traverse_blocks::<()>(
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(1.5, 1.5, 1.5),
                10,
                |pos| {
                    visited.push(pos);
                    None
                }
            ),
            Ok(None)
        );
        assert_eq!(
            visited,
            vec![
                BlockPos::new(0, 0, 0),
                BlockPos::new(0, 0, 1),
                BlockPos::new(0, 1, 1),
                BlockPos::new(1, 1, 1)
            ]
        );
        let result = traverse_blocks(
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(1.5, 1.5, 1.5),
            10,
            |pos| (pos.z == 1).then_some(pos),
        );
        assert_eq!(result, Ok(Some(BlockPos::new(0, 0, 1))));
    }
    #[test]
    fn miss_zero_identity_and_budget_errors() {
        let mut count = 0;
        assert_eq!(
            traverse_blocks::<()>(Vec3::ZERO, Vec3::ZERO, 0, |_| panic!(
                "no visits for equal endpoints"
            )),
            Ok(None)
        );
        assert_eq!(
            traverse_blocks::<()>(Vec3::new(-0.0, 0.0, 0.0), Vec3::ZERO, 10, |_| {
                count += 1;
                None
            }),
            Ok(None)
        );
        assert_eq!(count, 4);
        assert_eq!(
            traverse_blocks::<()>(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 1, |_| None),
            Err(TraversalError::VisitLimit)
        );
        assert_eq!(
            traverse_blocks::<()>(Vec3::ZERO, Vec3::new(f64::NAN, 1.0, 1.0), 1, |_| None),
            Err(TraversalError::NonFinite)
        );
    }
}
