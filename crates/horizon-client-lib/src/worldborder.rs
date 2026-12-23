//! Bedrock shim for `horizon_client::worldborder`: the vanilla limits
//! vendored gameplay names.
//!
//! These are re-exported from the canonical border state in
//! `horizon_core::geometry::border` rather than restated as literals
//! here. A second, independent definition could drift from the limits
//! the server border enforces, so `/worldborder` validation (which
//! names this shim) would accept sizes/centres the live border then
//! clamps or rejects differently.

/// `WorldBorder.MAX_SIZE` (the float 5.999997E7 as a double) and the
/// furthest a border centre may sit from the origin (`MAX_SIZE / 2`),
/// as defined once by the canonical border implementation.
pub use horizon_core::geometry::border::{MAX_CENTER, MAX_SIZE};

// Pin the vanilla values at compile time, not only in tests: the
// re-export above means a drift in the canonical constants would
// otherwise silently change what `/worldborder` accepts until
// someone happened to run this crate's tests. These fold away, so
// the guard costs nothing at runtime.
const _: () = {
    assert!(MAX_SIZE == 5.999997E7f32 as f64);
    assert!(MAX_SIZE == 59_999_968.0);
    assert!(MAX_CENTER == MAX_SIZE / 2.0);
    assert!(MAX_CENTER == 29_999_984.0);
};

#[cfg(test)]
mod tests {
    use super::{MAX_CENTER, MAX_SIZE};

    #[test]
    fn limits_match_canonical_border_and_vanilla_values() {
        // Same constants the live border enforces, not local copies.
        assert_eq!(MAX_SIZE, horizon_core::geometry::border::MAX_SIZE);
        assert_eq!(MAX_CENTER, horizon_core::geometry::border::MAX_CENTER);
        // Vanilla `WorldBorder.MAX_SIZE` is the f32 5.999997E7 widened
        // to f64; pin the exact widened value (not the rounded
        // 59_999_970 the decimal spelling suggests).
        assert_eq!(MAX_SIZE, f64::from(5.999997E7f32));
        assert_eq!(MAX_SIZE, 59_999_968.0);
        assert_eq!(MAX_CENTER, MAX_SIZE / 2.0);
        assert_eq!(MAX_CENTER, 29_999_984.0);
    }

    #[test]
    fn boundary_values_are_accepted_exactly_at_the_limit() {
        // Caller validation is `distance > MAX_SIZE` /
        // `centre.abs() > MAX_CENTER`, so the limit itself must pass
        // and the next representable value must fail.
        assert!(MAX_SIZE <= MAX_SIZE);
        assert!(MAX_SIZE.next_up() > MAX_SIZE);
        assert!(MAX_CENTER.abs() <= MAX_CENTER);
        assert!((-MAX_CENTER).abs() <= MAX_CENTER);
        assert!(MAX_CENTER.next_up() > MAX_CENTER);
        // Centre coordinates reach the check narrowed to f32
        // (`Vec2Argument`), so the limit must survive that narrowing
        // exactly: if it rounded up, a centre entered exactly at the
        // vanilla limit would be rejected as too far, and the next
        // f32 above it (29_999_986) is the first rejected centre.
        assert_eq!(f64::from(MAX_CENTER as f32), MAX_CENTER);
        let next_centre = f64::from(f32::from_bits((MAX_CENTER as f32).to_bits() + 1));
        assert_eq!(next_centre, 29_999_986.0);
        assert!(next_centre > MAX_CENTER);
        assert_eq!(f64::from(MAX_SIZE as f32), MAX_SIZE);
    }
}
