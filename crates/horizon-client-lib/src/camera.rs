//! Bedrock shim for `horizon_client::camera`: only the pure helper
//! vendored gameplay names. No camera/renderer in a Bedrock server.

/// Wrap an angle delta to (-180, 180] degrees.
/// (Copied from Horizon `horizon-client-render/src/tfr/core.rs`.)
///
/// A non-finite delta has no angle to wrap: `NaN % 360.0` and
/// `f32::INFINITY % 360.0` are both NaN, so the copied body returned
/// NaN — outside the documented range — and any yaw it was added to
/// stayed NaN for good (every later comparison against it is false).
/// Report the neutral delta instead; every finite input, including
/// the exact-antipode tie-break to +180, is unchanged.
pub fn wrap_degrees(delta: f32) -> f32 {
    // Fast path: an already-wrapped delta (the common per-frame case)
    // is returned as-is, skipping the `fmod` behind `%`. Bit-identical
    // to the slow path below, `-0.0` included; NaN and the infinities
    // fail both comparisons and fall through to the guard.
    if delta > -180.0 && delta <= 180.0 {
        return delta;
    }
    if !delta.is_finite() {
        return 0.0;
    }
    let mut d = delta % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d <= -180.0 {
        d += 360.0;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::wrap_degrees;

    #[test]
    fn non_finite_delta_wraps_to_the_neutral_delta_not_nan() {
        for delta in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let wrapped = wrap_degrees(delta);
            assert_eq!(wrapped, 0.0, "delta {delta} must not poison the yaw");
            assert!(wrapped > -180.0 && wrapped <= 180.0);
        }
    }

    #[test]
    fn finite_deltas_keep_the_copied_wrap_and_antipode_tie_break() {
        assert_eq!(wrap_degrees(0.0), 0.0);
        assert_eq!(wrap_degrees(90.0), 90.0);
        assert_eq!(wrap_degrees(270.0), -90.0);
        assert_eq!(wrap_degrees(-270.0), 90.0);
        assert_eq!(wrap_degrees(180.0), 180.0);
        assert_eq!(wrap_degrees(-180.0), 180.0);
        assert_eq!(wrap_degrees(540.0), 180.0);
        assert_eq!(wrap_degrees(-540.0), 180.0);
    }

    #[test]
    fn fast_path_is_bit_identical_to_the_modulo_wrap() {
        // The pre-fast-path body, as the reference oracle.
        fn reference(delta: f32) -> f32 {
            if !delta.is_finite() {
                return 0.0;
            }
            let mut d = delta % 360.0;
            if d > 180.0 {
                d -= 360.0;
            } else if d <= -180.0 {
                d += 360.0;
            }
            d
        }

        // Boundary neighbours one ULP either side of -180 / 180 / 360,
        // signed zero, the smallest subnormal, and huge finite deltas.
        let mut cases = vec![
            0.0,
            -0.0,
            f32::from_bits(1),
            -f32::from_bits(1),
            180.0,
            -180.0,
            360.0,
            -360.0,
            1.0e30,
            -1.0e30,
            f32::MAX,
            f32::MIN,
        ];
        for boundary in [180.0f32, -180.0, 360.0, -360.0] {
            cases.push(f32::from_bits(boundary.to_bits() - 1));
            cases.push(f32::from_bits(boundary.to_bits() + 1));
        }
        // Dense sweep across several turns, fractional steps included.
        let mut degrees = -2_000.0f32;
        while degrees <= 2_000.0 {
            cases.push(degrees);
            degrees += 0.25;
        }

        for delta in cases {
            assert_eq!(
                wrap_degrees(delta).to_bits(),
                reference(delta).to_bits(),
                "delta {delta} changed bits under the fast path"
            );
        }
    }
}
