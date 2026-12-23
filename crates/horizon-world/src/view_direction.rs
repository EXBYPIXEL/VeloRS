//! Native float-table view direction and horizontal blocking angle arithmetic.
//!
//! The three kernels below are the Horizon copy (`Entity`
//! view-vector arithmetic, `TridentItem.releaseUsing`, and the
//! horizontal `BlocksAttacks` angle), with Java `Math.acos`
//! delegated to the single `horizon_core::jmath` owner. The
//! `bedrock_*` entries are the Bedrock harmonization boundary:
//! Bedrock stores yaw/pitch as plain degrees (yaw 0 = +Z, pitch
//! positive looking down, the same convention Horizon uses), so
//! they only add the corrupt-input refusal, pitch clamp, and
//! huge-yaw wrap the live server state needs before running
//! the copied kernels.
use horizon_core::{
    geometry::{Vec3, trig},
    jmath,
};
pub fn view_vector(pitch: f32, yaw: f32) -> Vec3 {
    let pitch = pitch * trig::DEG_TO_RAD;
    let yaw = -yaw * trig::DEG_TO_RAD;
    let cy = trig::cos(f64::from(yaw));
    let sy = trig::sin(f64::from(yaw));
    let cp = trig::cos(f64::from(pitch));
    let sp = trig::sin(f64::from(pitch));
    Vec3::new(f64::from(sy * cp), f64::from(-sp), f64::from(cy * cp))
}
/// `TridentItem.releaseUsing`: unlike the view vector, cosine takes positive
/// yaw. Normalize and scale in floats before widening for `Entity.push`.
pub fn riptide_push(pitch: f32, yaw: f32, strength: f32) -> Vec3 {
    let pitch = f64::from(pitch * trig::DEG_TO_RAD);
    let yaw = f64::from(yaw * trig::DEG_TO_RAD);
    let cp = trig::cos(pitch);
    let x = -trig::sin(yaw) * cp;
    let y = -trig::sin(pitch);
    let z = trig::cos(yaw) * cp;
    let scale = strength / (x * x + y * y + z * z).sqrt();
    Vec3::new(
        f64::from(x * scale),
        f64::from(y * scale),
        f64::from(z * scale),
    )
}
pub fn blocking_angle(source: Vec3, position: Vec3, head_yaw: f32) -> f64 {
    // The sine table quantizes sin/cos independently (the
    // truncating table index picks neighbouring entries), so
    // the horizontal view is not unit length: its magnitude
    // can exceed 1 (yaw 2.2: |view|^2 = 1.000000059, where a
    // source aligned with the facing dotted past 1 and `acos`
    // returned NaN, which both shield paths read as "blocks
    // nothing" for a dead-frontal hit) or fall short of it
    // (yaw 45.1: |view| = 0.999952, where a dead-frontal
    // source read 0.56 degrees off facing and a dead-behind
    // source 179.44 instead of 180). The angle is between two
    // directions, so normalize the view like the source delta;
    // the clamp stays for rounding in the normalized dot.
    // Horizontal view directly instead of `view_vector(0.0,
    // head_yaw).normalize()`: at pitch 0 the table gives
    // cos = 1 and sin = 0 exactly, so the view is `(sy, 0,
    // cy)` and the 2D length/divisions below are bit-identical
    // to the 3D normalize (the dropped terms are `+0.0`), while
    // saving the two pitch table lookups and the y division on
    // every shield hit. The normalize length threshold is kept:
    // a NaN or +inf yaw makes both table reads entry 0, i.e. a
    // zero view that must stay zero (side-on), not divide by 0.
    let yaw = -head_yaw * trig::DEG_TO_RAD;
    let (sy, cy) = (
        f64::from(trig::sin(f64::from(yaw))),
        f64::from(trig::cos(f64::from(yaw))),
    );
    let view_length = (sy * sy + cy * cy).sqrt();
    let (view_x, view_z) = if view_length < 9.999999747378752e-6 {
        (0.0, 0.0)
    } else {
        (sy / view_length, cy / view_length)
    };
    // Scale the horizontal delta before normalizing, as the
    // Bedrock wrappers already do for their own inputs:
    // `normalize` collapses lengths under ~1e-5 to zero, so
    // a source microns in front (or behind) read side-on,
    // and a delta between finite extremes overflowed to
    // infinity and read NaN. Halving before subtracting
    // keeps the subtraction finite, and dividing by the
    // largest component puts the length in [1, sqrt(2)] at
    // any scale, direction unchanged. A zero delta stays
    // zero (side-on, as Horizon reads it) and a non-finite
    // delta stays NaN.
    let dx = source.x * 0.5 - position.x * 0.5;
    let dz = source.z * 0.5 - position.z * 0.5;
    let scale = dx.abs().max(dz.abs());
    let (horizontal_x, horizontal_z) = if scale == 0.0 {
        (0.0, 0.0)
    } else {
        // 2D form of `Vec3::new(dx / scale, 0.0, dz /
        // scale).normalize()`: the scaled length is in
        // `[1, sqrt(2)]` (or NaN for a non-finite delta, which
        // divides through to NaN exactly as `normalize` does),
        // so its tiny-length collapse can never fire here and
        // the length/divisions match the 3D form bit for bit.
        let (x, z) = (dx / scale, dz / scale);
        let length = (x * x + z * z).sqrt();
        (x / length, z / length)
    };
    jmath::acos((horizontal_x * view_x + horizontal_z * view_z).clamp(-1.0, 1.0))
}
/// Native no-source-position fallback widens the float PI constant to double.
pub const BLOCKING_FALLBACK_ANGLE: f64 = std::f32::consts::PI as f64;

/// Bedrock look direction for stored player/mob rotation.
///
/// A non-finite yaw/pitch (auth input and restore both write
/// these through `rem_euclid`/`clamp`, which pass NaN through)
/// is no direction, not a NaN one: callers scale this straight
/// into velocity and raycasts, so corrupt rotation fails
/// closed as `None`. Pitch is clamped to the vanilla +-90 the
/// write sites enforce, so a corrupt 180 cannot flip the look
/// (and the shield arc) to the opposite facing.
/// Yaw the copied kernels can read: in-range yaw passes
/// through bit-exact (the Horizon table arithmetic is the
/// verdict for every rotation the game itself stores), while
/// a huge finite yaw from a corrupt restore wraps into
/// `[0, 360)` instead of overflowing the degree-to-radian
/// product to infinity, where the sine table's saturating
/// index cast would invent an arbitrary facing.
pub(crate) fn bedrock_yaw(yaw: f32) -> f32 {
    if yaw.abs() <= 360.0 {
        yaw
    } else {
        yaw.rem_euclid(360.0)
    }
}

pub fn bedrock_view_vector(pitch: f32, yaw: f32) -> Option<Vec3> {
    if !pitch.is_finite() || !yaw.is_finite() {
        return None;
    }
    Some(view_vector(pitch.clamp(-90.0, 90.0), bedrock_yaw(yaw)))
}

/// Bedrock shield angle in degrees for a known source.
///
/// `None` is the corrupt-input refusal (non-finite source,
/// position, or yaw); it is deliberately distinct from the
/// unknown-source case, which callers treat as frontal. A
/// source horizontally coincident with the blocker is frontal
/// (angle 0), matching the live Bedrock shield path, where
/// Horizon would normalize the zero delta and read side-on.
pub fn bedrock_blocking_angle_degrees(
    source: [f64; 3],
    position: [f64; 3],
    head_yaw: f32,
) -> Option<f64> {
    if !head_yaw.is_finite()
        || !source.iter().all(|v| v.is_finite())
        || !position.iter().all(|v| v.is_finite())
    {
        return None;
    }
    // Halve before subtracting, as the item-blocking
    // dispatch does: finite extremes (source and blocker
    // near opposite f64 ends) otherwise overflow the delta
    // to infinity and the copied kernel normalizes inf/inf
    // to a NaN angle, so this verdict disagreed with the
    // server shield path for the same hit. The coincident
    // threshold is the same 1e-6 blocks, halved with the
    // delta. No largest-component pre-division here: the
    // kernel halves the delta again and divides by its
    // largest component itself, so pre-dividing only
    // repeated that scaling (two extra f64 divisions on
    // every shield hit) for the same normalized delta;
    // the halved delta handed over is at most `f64::MAX`
    // in magnitude, so the kernel's own halving and
    // scaling stay finite, and the coincident return
    // below guarantees its scale is nonzero.
    let dx = source[0] * 0.5 - position[0] * 0.5;
    let dz = source[2] * 0.5 - position[2] * 0.5;
    // `hypot` is a libm call, yet it only decides the
    // coincident threshold here: when either component
    // already exceeds it, the hypotenuse (never smaller
    // than a component) exceeds it too, so the common
    // known-source path skips the call. Both components
    // within the threshold still take the exact `hypot`
    // verdict, so the diagonal boundary is unchanged.
    if dx.abs() <= 5e-7 && dz.abs() <= 5e-7 && dx.hypot(dz) <= 5e-7 {
        return Some(0.0);
    }
    Some(
        blocking_angle(Vec3::new(dx, 0.0, dz), Vec3::ZERO, bedrock_yaw(head_yaw))
            .to_degrees(),
    )
}

/// Bedrock riptide launch push for an enchantment level.
///
/// Strength is Horizon's `trident_spin_attack_strength`:
/// 1.5 + 0.75 per level above the first. The push is added to
/// the player's current velocity by the caller, as
/// `Entity.push` does; corrupt rotation or a non-positive
/// level launches nothing. A level past vanilla Riptide III
/// (only reachable through corrupt/edited item data) clamps
/// to III instead of scaling the launch without bound: an
/// `i32::MAX` level otherwise produced a ~1.6e9-strength
/// push, teleporting the player out of the world on the
/// next velocity integration.
pub fn bedrock_riptide_push(pitch: f32, yaw: f32, level: i32) -> Option<Vec3> {
    if level <= 0 || !pitch.is_finite() || !yaw.is_finite() {
        return None;
    }
    let strength = 1.5 + 0.75 * (level.min(3) as f32 - 1.0);
    Some(riptide_push(
        pitch.clamp(-90.0, 90.0),
        bedrock_yaw(yaw),
        strength,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(actual: Vec3, expected: [f64; 3]) {
        assert!(
            (actual.x - expected[0]).abs() < 1e-6
                && (actual.y - expected[1]).abs() < 1e-6
                && (actual.z - expected[2]).abs() < 1e-6,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn bedrock_view_vector_cardinals_clamp_and_refusal() {
        // Yaw 0 = +Z, yaw 90 = -X, pitch 90 = straight down.
        near(bedrock_view_vector(0.0, 0.0).unwrap(), [0.0, 0.0, 1.0]);
        near(bedrock_view_vector(0.0, 90.0).unwrap(), [-1.0, 0.0, 0.0]);
        near(bedrock_view_vector(90.0, 0.0).unwrap(), [0.0, -1.0, 0.0]);
        // Corrupt pitch past the pole clamps instead of flipping.
        near(bedrock_view_vector(180.0, 0.0).unwrap(), [0.0, -1.0, 0.0]);
        assert!(bedrock_view_vector(f32::NAN, 0.0).is_none());
        assert!(bedrock_view_vector(0.0, f32::INFINITY).is_none());
    }

    #[test]
    fn bedrock_blocking_angle_is_horizontal() {
        let pos = [0.5, 64.0, 0.5];
        // Facing +Z: front 0, side 90 (boundary), behind 180,
        // regardless of the source height.
        for (source, want) in [
            ([0.5, 70.0, 2.5], 0.0),
            ([2.5, 64.0, 0.5], 90.0),
            ([0.5, 60.0, -2.5], 180.0),
            ([0.5, 64.0, 0.5], 0.0),
        ] {
            let angle = bedrock_blocking_angle_degrees(source, pos, 0.0).unwrap();
            assert!((angle - want).abs() < 1e-4, "{angle} != {want}");
        }
        assert!(bedrock_blocking_angle_degrees([f64::NAN, 64.0, 2.5], pos, 0.0).is_none());
        assert!(bedrock_blocking_angle_degrees([0.5, 64.0, 2.5], pos, f32::NAN).is_none());
        // Finite extremes: the delta must not overflow to a
        // NaN angle. Diagonal across the f64 range is 45
        // degrees off facing +Z; side-on across it is 90.
        let angle = bedrock_blocking_angle_degrees(
            [1e308, 0.0, 1e308],
            [-1e308, 0.0, -1e308],
            0.0,
        )
        .unwrap();
        assert!((angle - 45.0).abs() < 1e-4, "{angle} != 45");
        let angle = bedrock_blocking_angle_degrees(
            [f64::MAX, 0.0, 0.0],
            [-f64::MAX, 0.0, 0.0],
            0.0,
        )
        .unwrap();
        assert!((angle - 90.0).abs() < 1e-4, "{angle} != 90");
        // A huge finite head yaw wraps to its facing instead
        // of saturating the sine table.
        let angle =
            bedrock_blocking_angle_degrees([0.5, 64.0, 2.5], pos, 36090.0).unwrap();
        assert!((angle - 90.0).abs() < 1e-4, "{angle} != 90");
    }

    #[test]
    fn bedrock_blocking_coincident_threshold_boundary_is_exact() {
        // The component guard that skips `hypot` on the common
        // path must not move the coincident boundary (1e-6
        // blocks, halved with the delta): on the boundary the
        // source still reads frontal, just past it the real
        // angle is computed. Facing +Z from the origin.
        // Diagonal just inside the boundary: frontal, not the
        // ~37 degrees the raw direction would give.
        assert_eq!(
            bedrock_blocking_angle_degrees([6e-7, 0.0, 7.9e-7], [0.0; 3], 0.0),
            Some(0.0)
        );
        // Side-on exactly on the boundary: frontal, not 90.
        assert_eq!(
            bedrock_blocking_angle_degrees([1e-6, 0.0, 0.0], [0.0; 3], 0.0),
            Some(0.0)
        );
        // Just past it on each axis/diagonal, the guard lets
        // the real angle through.
        let side =
            bedrock_blocking_angle_degrees([1.2e-6, 0.0, 0.0], [0.0; 3], 0.0).unwrap();
        assert!((side - 90.0).abs() < 1e-4, "{side} != 90");
        let diagonal =
            bedrock_blocking_angle_degrees([8e-7, 0.0, 8e-7], [0.0; 3], 0.0).unwrap();
        assert!((diagonal - 45.0).abs() < 1e-4, "{diagonal} != 45");
    }

    #[test]
    fn bedrock_blocking_angle_is_scale_invariant_without_prescaling() {
        // The wrapper hands the halved delta to the kernel
        // without pre-dividing by its largest component, so
        // the kernel's own scaling must carry every
        // magnitude: a 2:1 horizontal delta reads
        // atan(2) off facing +Z (and 180 - atan(2) behind)
        // from just past the coincident threshold to the
        // f64 extremes, where the unhalved delta would
        // overflow to infinity.
        let want = 63.43494882292201_f64;
        for scale in [1e-6, 1e-3, 1.0, 1e6, 1e150, 1e308, f64::MAX] {
            let front = bedrock_blocking_angle_degrees(
                [scale, 0.0, scale * 0.5],
                [-scale, 0.0, -scale * 0.5],
                0.0,
            )
            .unwrap();
            assert!((front - want).abs() < 1e-4, "scale {scale}: {front} != {want}");
            let behind = bedrock_blocking_angle_degrees(
                [-scale, 0.0, -scale * 0.5],
                [scale, 0.0, scale * 0.5],
                0.0,
            )
            .unwrap();
            assert!(
                (behind - (180.0 - want)).abs() < 1e-4,
                "scale {scale}: {behind} != {}",
                180.0 - want
            );
        }
    }

    #[test]
    fn blocking_angle_aligned_source_is_not_nan() {
        // Yaw 2.2 is a table entry whose horizontal view
        // magnitude exceeds 1, so a source exactly along the
        // facing dotted past 1 and the angle was NaN (shield
        // blocks nothing head-on); behind was NaN too.
        let view = view_vector(0.0, 2.2);
        let front = blocking_angle(view, Vec3::ZERO, 2.2);
        assert!(front.is_finite() && front < 1e-4, "{front}");
        let behind = blocking_angle(Vec3::new(-view.x, 0.0, -view.z), Vec3::ZERO, 2.2);
        assert!(
            (behind - std::f64::consts::PI).abs() < 1e-4,
            "{behind}"
        );
        let degrees =
            bedrock_blocking_angle_degrees([view.x, 0.0, view.z], [0.0; 3], 2.2)
                .unwrap();
        assert!(degrees.is_finite() && degrees < 1e-2, "{degrees}");
        // Yaw 45.1 is the undershoot counterpart: the table
        // view magnitude is 0.999952, so without normalizing
        // the view a dead-frontal source read 0.56 degrees
        // off facing (outside a narrow parry arc) and a
        // dead-behind source 179.44 degrees instead of 180.
        let view = view_vector(0.0, 45.1);
        assert!(view.length() < 0.99996, "{view:?}");
        let front = blocking_angle(view, Vec3::ZERO, 45.1);
        assert!(front.is_finite() && front < 1e-4, "{front}");
        let behind = blocking_angle(Vec3::new(-view.x, 0.0, -view.z), Vec3::ZERO, 45.1);
        assert!(
            (behind - std::f64::consts::PI).abs() < 1e-4,
            "{behind}"
        );
        let degrees =
            bedrock_blocking_angle_degrees([view.x, 0.0, view.z], [0.0; 3], 45.1)
                .unwrap();
        assert!(degrees.is_finite() && degrees < 1e-3, "{degrees}");
    }

    #[test]
    fn blocking_angle_is_scale_invariant() {
        // A source microns away is still in front/behind:
        // unscaled, `normalize` collapsed the delta to zero
        // and both read side-on (pi/2).
        let front = blocking_angle(Vec3::new(0.0, 0.0, 1e-6), Vec3::ZERO, 0.0);
        assert!(front.is_finite() && front < 1e-4, "{front}");
        let behind = blocking_angle(Vec3::new(0.0, 0.0, -1e-6), Vec3::ZERO, 0.0);
        assert!(
            (behind - std::f64::consts::PI).abs() < 1e-4,
            "{behind}"
        );
        // Finite extremes: the delta must not overflow to a
        // NaN angle. Diagonal across the f64 range is pi/4
        // off facing +Z; side-on across it is pi/2.
        let diagonal = blocking_angle(
            Vec3::new(1e308, 0.0, 1e308),
            Vec3::new(-1e308, 0.0, -1e308),
            0.0,
        );
        assert!(
            (diagonal - std::f64::consts::PI / 4.0).abs() < 1e-4,
            "{diagonal}"
        );
        let side = blocking_angle(
            Vec3::new(f64::MAX, 0.0, 0.0),
            Vec3::new(-f64::MAX, 0.0, 0.0),
            0.0,
        );
        assert!(
            (side - std::f64::consts::FRAC_PI_2).abs() < 1e-4,
            "{side}"
        );
        // A zero delta stays side-on, as Horizon reads it.
        let coincident = blocking_angle(Vec3::ZERO, Vec3::ZERO, 0.0);
        assert!(
            (coincident - std::f64::consts::FRAC_PI_2).abs() < 1e-4,
            "{coincident}"
        );
    }

    #[test]
    fn blocking_angle_matches_the_3d_normalize_form_bit_for_bit() {
        // The 2D horizontal form must not drift from the
        // original `view_vector(0.0, yaw).normalize()` +
        // scaled-delta `normalize` + `dot` arithmetic, for
        // ordinary, table-quantized, huge, and non-finite yaws
        // (a NaN/+inf yaw reads table entry 0 for both sin and
        // cos, so the zero view stays side-on; -inf saturates
        // to the last entry for both).
        let old_form = |source: Vec3, position: Vec3, head_yaw: f32| {
            let view = view_vector(0.0, head_yaw).normalize();
            let dx = source.x * 0.5 - position.x * 0.5;
            let dz = source.z * 0.5 - position.z * 0.5;
            let scale = dx.abs().max(dz.abs());
            let horizontal = if scale == 0.0 {
                Vec3::ZERO
            } else {
                Vec3::new(dx / scale, 0.0, dz / scale).normalize()
            };
            jmath::acos(horizontal.dot(view).clamp(-1.0, 1.0))
        };
        let pairs = [
            (Vec3::new(0.0, 70.0, 2.5), Vec3::new(0.5, 64.0, 0.5)),
            (Vec3::new(-3.0, 0.0, 0.25), Vec3::ZERO),
            (Vec3::ZERO, Vec3::ZERO),
            (Vec3::new(0.0, 0.0, -1e-6), Vec3::ZERO),
            (
                Vec3::new(1e308, 0.0, 1e308),
                Vec3::new(-1e308, 0.0, -1e308),
            ),
        ];
        let mut yaws: Vec<f32> = (-1440..=1440).map(|i| i as f32 * 0.37).collect();
        yaws.extend([
            2.2,
            45.1,
            360.0,
            -360.0,
            36090.0,
            f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ]);
        for yaw in yaws {
            for (source, position) in pairs {
                assert_eq!(
                    blocking_angle(source, position, yaw).to_bits(),
                    old_form(source, position, yaw).to_bits(),
                    "yaw {yaw} source {source:?}"
                );
            }
        }
        // A non-finite delta stays NaN, as before.
        assert!(blocking_angle(Vec3::new(f64::NAN, 0.0, 1.0), Vec3::ZERO, 0.0).is_nan());
        assert!(
            blocking_angle(Vec3::new(f64::INFINITY, 0.0, 1.0), Vec3::ZERO, 0.0).is_nan()
        );
    }

    #[test]
    fn bedrock_huge_finite_yaw_wraps_to_its_facing() {
        // 36090 degrees is yaw 90 (-X); -36090 is yaw 270 (+X).
        // Unwrapped, the radian product overflows the table
        // index arithmetic and the facing is arbitrary.
        near(bedrock_view_vector(0.0, 36090.0).unwrap(), [-1.0, 0.0, 0.0]);
        near(bedrock_view_vector(0.0, -36090.0).unwrap(), [1.0, 0.0, 0.0]);
        near(
            bedrock_riptide_push(0.0, 36090.0, 1).unwrap(),
            [-1.5, 0.0, 0.0],
        );
    }

    #[test]
    fn bedrock_riptide_push_scales_by_level() {
        // Level strengths 1.5 / 2.25 / 3.0 along the look.
        for (level, want) in [(1, 1.5), (2, 2.25), (3, 3.0)] {
            near(
                bedrock_riptide_push(0.0, 0.0, level).unwrap(),
                [0.0, 0.0, want],
            );
        }
        near(bedrock_riptide_push(-90.0, 0.0, 1).unwrap(), [0.0, 1.5, 0.0]);
        assert!(bedrock_riptide_push(0.0, 0.0, 0).is_none());
        assert!(bedrock_riptide_push(f32::NAN, 0.0, 1).is_none());
        // A corrupt level past Riptide III clamps to the III
        // strength (3.0) instead of scaling without bound.
        for level in [4, 100, i32::MAX] {
            near(
                bedrock_riptide_push(0.0, 0.0, level).unwrap(),
                [0.0, 0.0, 3.0],
            );
        }
    }
}
