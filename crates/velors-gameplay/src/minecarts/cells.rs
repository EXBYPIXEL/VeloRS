//! Conservative coverage of the minecart collision grid.

/// Round a padded box out to inclusive coarse-cell bounds. A box that cannot
/// be indexed safely must fall back to the full cart walk, never an empty hit.
pub fn bounds(
    lo: [f64; 3],
    hi: [f64; 3],
    side: f64,
    max_span: i64,
) -> Option<([i32; 3], [i32; 3])> {
    // A non-positive/non-finite `side` or an inverted box cannot be
    // indexed: a negative side (or `lo > hi`) used to return inverted
    // bounds whose `covered` walk is empty, and a NaN/infinite side
    // collapsed every coordinate into one bogus cell. Both must fall
    // back to the full cart walk instead.
    if !side.is_finite()
        || side <= 0.0
        || !lo.iter().chain(&hi).all(|v| v.is_finite())
        || (0..3).any(|k| lo[k] > hi[k])
    {
        return None;
    }
    let cell = |v: f64| (v / side).floor().clamp(-1.0e9, 1.0e9) as i32;
    let (a, b) = (lo.map(cell), hi.map(cell));
    let wide = (0..3).any(|k| i64::from(b[k]) - i64::from(a[k]) >= max_span);
    (!wide).then_some((a, b))
}

/// Insertion and lookup visit the same cells, including the upper boundary.
pub fn covered(lo: [i32; 3], hi: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (lo[0]..=hi[0]).flat_map(move |x| {
        (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z]))
    })
}

#[cfg(test)]
mod tests {
    use super::{bounds, covered};

    #[test]
    fn unindexable_boxes_fall_back_instead_of_empty_bounds() {
        // Zero/negative/NaN/infinite cell sides are not indexable.
        for side in [0.0, -2.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                bounds([0.0; 3], [3.0, 0.0, 0.0], side, 8),
                None,
                "side {side}"
            );
        }
        // An inverted box must not yield inverted (empty-walk) bounds.
        assert_eq!(bounds([3.0, 0.0, 0.0], [0.0; 3], 2.0, 8), None);
        // A valid box still indexes exactly as before.
        let (lo, hi) = bounds([0.0; 3], [3.0, 0.0, 0.0], 2.0, 8).unwrap();
        assert_eq!((lo, hi), ([0, 0, 0], [1, 0, 0]));
        assert_eq!(covered(lo, hi).count(), 2);
    }
}
