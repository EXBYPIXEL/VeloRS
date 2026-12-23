//! Per-tick Entity piston movement accumulation and displacement limiting.
//!
//! Horizon copy (`Entity.limitPistonMovement`): the accumulator below is
//! verbatim Horizon logic. Bedrock harmonization is only the boundary:
//! the Bedrock server keeps one accumulator per entity runtime id and
//! passes its server tick as game time (see `plain_limit`), so every
//! piston pushing the same entity in one tick shares the 0.51 cap.
//! This module is the sole owner of that cap; callers must not clamp
//! piston displacement locally. `plain_limit` is the only public
//! entry: the raw accumulator and its fields stay private so no
//! caller can bypass its non-finite guard or seed `deltas` past
//! the cap (the raw Horizon core propagates NaN by design).
#[cfg(test)]
use horizon_core::geometry::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PistonMovement {
    game_time: i64,
    deltas: [f64; 3],
}
impl PistonMovement {
    /// Native queries game time only after the length threshold. A failed time
    /// query leaves this accumulator unchanged. Tiny motion passes
    /// through before either the query or per-tick reset.
    ///
    /// Test-only reference: `plain_limit` inlines this decision
    /// for the Bedrock boundary, so keeping the raw core in
    /// production would ship a second, dead copy of the cap
    /// logic (and a dead-code warning). The tests below pin the
    /// Horizon semantics here and the harmonized entry against
    /// the same edges.
    #[cfg(test)]
    fn limit<E>(
        &mut self,
        movement: Vec3,
        game_time: impl FnOnce() -> Result<i64, E>,
    ) -> Result<Vec3, E> {
        let length = movement.x * movement.x + movement.y * movement.y + movement.z * movement.z;
        if length <= 1.0e-7 {
            return Ok(movement);
        }
        let time = game_time()?;
        if self.game_time != time {
            self.deltas = [0.0; 3];
            self.game_time = time;
        }
        for (axis, value) in [movement.x, movement.y, movement.z].into_iter().enumerate() {
            if value != 0.0 {
                let sum = value + self.deltas[axis];
                // Math.min in native Mth.clamp preserves NaN.
                let next = if sum < -0.51 {
                    -0.51
                } else if sum.is_nan() {
                    sum
                } else {
                    sum.min(0.51)
                };
                let change = next - self.deltas[axis];
                self.deltas[axis] = next;
                // Horizon compares the result's lengthSqr (here the
                // single-axis change squared) against (double)1.0E-5F,
                // not the absolute change: residual motion up to
                // ~0.00316 is zeroed, but still consumes accumulator.
                if change * change <= f64::from(1.0e-5f32) {
                    return Ok(Vec3::new(0.0, 0.0, 0.0));
                }
                let mut result = [0.0; 3];
                result[axis] = change;
                return Ok(Vec3::new(result[0], result[1], result[2]));
            }
        }
        Ok(Vec3::new(0.0, 0.0, 0.0))
    }
}

impl PistonMovement {
    /// Bedrock boundary form: plain `(x, y, z)` displacement and the
    /// server tick as game time. Same accumulator, same cap; the
    /// tuple conversion lives here so Bedrock callers hold no second
    /// copy of the limiting decision.
    ///
    /// Bedrock harmonization guard: a non-finite amount on the first
    /// nonzero axis (NaN or infinite, from a corrupt entity box) is
    /// dropped before it reaches the accumulator. The verbatim
    /// Horizon core would return NaN there and poison `deltas` for
    /// the tick, and the Bedrock caller adds the result straight to
    /// the entity position, so one bad amount would corrupt that
    /// position permanently. Non-finite trailing axes are zeroed
    /// before anything else: the core only ever returns the first
    /// nonzero axis, so they must not veto an otherwise valid
    /// finite push — left in, their NaN/infinite length would
    /// bypass the tiny-motion path below and route a sub-`1e-5`
    /// first-axis push into the core's zero-displacement rule,
    /// moving nothing while still consuming tick budget.
    ///
    /// Bedrock harmonization guard: tiny motion is accumulated
    /// against the same per-tick cap instead of taking the core's
    /// pass-through. That pass-through neither checks nor updates
    /// `deltas`, so repeated tiny pushes in one tick (or one tiny
    /// push after the cap is exhausted) would move the entity past
    /// 0.51 without bound, breaking the shared-cap contract above.
    /// Each axis of a tiny push is clamped to the remaining budget
    /// on that axis, preserving multi-axis tiny motion whenever
    /// budget remains.
    pub fn plain_limit(
        &mut self,
        movement: (f64, f64, f64),
        game_time: i64,
    ) -> (f64, f64, f64) {
        // One pass over the three axes: find the first nonzero
        // axis, zero any non-finite trailing component so it
        // cannot inflate the length past the tiny threshold, and
        // accumulate the squared length. The scan stops as soon
        // as the length passes the tiny threshold: the non-tiny
        // decision below depends only on the first nonzero axis
        // (trailing axes are dropped, finite or not), so reading
        // them cannot change the result. Tiny motion still scans
        // every axis, since each one may move. This inlines the
        // core `limit` decision for the plain boundary (its tiny
        // pass-through is unreachable here: tiny motion is
        // accumulated below and zero motion returns before any
        // reset), avoiding repeated scans and the Vec3/closure
        // round-trip on this per-push path.
        let mut first_nonzero: Option<(usize, f64)> = None;
        let mut clean = [0.0; 3];
        let mut length = 0.0;
        for (axis, value) in [movement.0, movement.1, movement.2]
            .into_iter()
            .enumerate()
        {
            if first_nonzero.is_none() && value != 0.0 {
                if !value.is_finite() {
                    return (0.0, 0.0, 0.0);
                }
                first_nonzero = Some((axis, value));
            }
            let value = if value.is_finite() { value } else { 0.0 };
            clean[axis] = value;
            length += value * value;
            if length > 1.0e-7 {
                // Non-tiny: `first_nonzero` is set (a positive
                // length needs a finite nonzero axis, and a
                // non-finite first axis returned above), and the
                // remaining axes cannot affect the outcome.
                break;
            }
        }
        let Some((axis, value)) = first_nonzero else {
            return (clean[0], clean[1], clean[2]);
        };
        if self.game_time != game_time {
            self.deltas = [0.0; 3];
            self.game_time = game_time;
        }
        if length <= 1.0e-7 {
            let mut result = [0.0; 3];
            for (axis, value) in clean.into_iter().enumerate() {
                if value != 0.0 {
                    let next = (value + self.deltas[axis]).clamp(-0.51, 0.51);
                    result[axis] = next - self.deltas[axis];
                    self.deltas[axis] = next;
                }
            }
            return (result[0], result[1], result[2]);
        }
        // Non-tiny: only the first nonzero axis moves (trailing
        // axes dropped), clamped to the remaining tick budget; a
        // residual change whose square is <= (double)1.0E-5F is
        // zeroed but still consumes accumulator, as in `limit`.
        let next = (value + self.deltas[axis]).clamp(-0.51, 0.51);
        let change = next - self.deltas[axis];
        self.deltas[axis] = next;
        if change * change <= f64::from(1.0e-5f32) {
            return (0.0, 0.0, 0.0);
        }
        let mut result = [0.0; 3];
        result[axis] = change;
        (result[0], result[1], result[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(m: &mut PistonMovement, v: Vec3, t: i64) -> Vec3 {
        m.limit(v, || Ok::<i64, ()>(t)).unwrap()
    }

    #[test]
    fn tiny_motion_passes_without_time_query_or_reset() {
        let mut m = PistonMovement { game_time: 7, deltas: [0.4, 0.0, 0.0] };
        // length^2 = 1e-8 <= 1e-7: no query (it would fail), no reset.
        let out = m
            .limit(Vec3::new(0.0001, 0.0, 0.0), || Err::<i64, ()>(()))
            .unwrap();
        assert_eq!(out, Vec3::new(0.0001, 0.0, 0.0));
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        assert_eq!(m.game_time, 7);
    }

    #[test]
    fn cap_accumulates_across_pushes_in_one_tick() {
        let mut m = PistonMovement::default();
        assert_eq!(at(&mut m, Vec3::new(0.4, 0.0, 0.0), 100).x, 0.4);
        // Second piston same tick: only the remainder to 0.51.
        let second = at(&mut m, Vec3::new(0.4, 0.0, 0.0), 100).x;
        assert!((second - 0.11).abs() < 1e-12, "{second}");
        // Exhausted: change 0 <= 1e-5, zero displacement.
        assert_eq!(at(&mut m, Vec3::new(0.4, 0.0, 0.0), 100), Vec3::ZERO);
        // Next tick resets the accumulator.
        assert_eq!(at(&mut m, Vec3::new(0.4, 0.0, 0.0), 101).x, 0.4);
    }

    #[test]
    fn zero_displacement_threshold_is_squared_length() {
        // Horizon: lengthSqr <= (double)1.0E-5F zeroes the result.
        // A 0.003 change (9e-6 squared) is zeroed even though it is
        // far above 1e-5 in absolute terms, yet it still consumes
        // accumulator budget for the tick.
        let mut m = PistonMovement::default();
        assert_eq!(at(&mut m, Vec3::new(0.003, 0.0, 0.0), 100), Vec3::ZERO);
        assert_eq!(m.deltas, [0.003, 0.0, 0.0]);
        // The spent 0.003 counts against the next push this tick.
        assert_eq!(at(&mut m, Vec3::new(0.4, 0.0, 0.0), 100).x, 0.4);
        assert_eq!(m.deltas, [0.403, 0.0, 0.0]);
        // A 0.004 change (1.6e-5 squared) exceeds the threshold
        // and moves, through the public Bedrock entry too.
        let mut m = PistonMovement::default();
        assert_eq!(m.plain_limit((0.004, 0.0, 0.0), 100), (0.004, 0.0, 0.0));
        let mut m = PistonMovement::default();
        assert_eq!(m.plain_limit((0.001, 0.0, 0.0), 100), (0.0, 0.0, 0.0));
        assert_eq!(m.deltas, [0.001, 0.0, 0.0]);
    }

    #[test]
    fn negative_cap_and_first_nonzero_axis_only() {
        let mut m = PistonMovement::default();
        // Horizon returns on the first nonzero axis; y/z are dropped.
        assert_eq!(
            at(&mut m, Vec3::new(-0.8, 0.3, 0.3), 5),
            Vec3::new(-0.51, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [-0.51, 0.0, 0.0]);
        // A y-only push in the same tick uses its own axis budget.
        assert_eq!(at(&mut m, Vec3::new(0.0, 0.8, 0.0), 5).y, 0.51);
    }

    #[test]
    fn failed_time_query_leaves_accumulator_unchanged() {
        let mut m = PistonMovement { game_time: 7, deltas: [0.4, 0.0, 0.0] };
        assert!(m.limit(Vec3::new(0.4, 0.0, 0.0), || Err::<i64, ()>(())).is_err());
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        assert_eq!(m.game_time, 7);
    }

    #[test]
    fn plain_limit_is_the_bedrock_tuple_form() {
        let mut m = PistonMovement::default();
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 100), (0.4, 0.0, 0.0));
        let second = m.plain_limit((0.4, 0.0, 0.0), 100).0;
        assert!((second - 0.11).abs() < 1e-12, "{second}");
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 101), (0.4, 0.0, 0.0));
    }

    #[test]
    fn plain_limit_drops_non_finite_without_poisoning() {
        let mut m = PistonMovement::default();
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 100), (0.4, 0.0, 0.0));
        // NaN/infinite amounts move nothing and leave the tick's
        // accumulator exactly as the finite pushes left it.
        assert_eq!(
            m.plain_limit((f64::NAN, 0.0, 0.0), 100),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(
            m.plain_limit((0.0, f64::INFINITY, 0.0), 100),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        // The cap still applies to the next finite push this tick.
        let next = m.plain_limit((0.4, 0.0, 0.0), 100).0;
        assert!((next - 0.11).abs() < 1e-12, "{next}");
    }

    #[test]
    fn plain_limit_ignores_non_finite_trailing_axes() {
        let mut m = PistonMovement::default();
        // The core returns only the first nonzero axis, so corrupt
        // trailing components must not veto the valid finite push,
        // nor leak into the result or the accumulator.
        assert_eq!(
            m.plain_limit((0.4, f64::NAN, f64::INFINITY), 100),
            (0.4, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        // A non-finite first nonzero axis is still dropped whole,
        // leaving the tick's accumulator untouched.
        assert_eq!(
            m.plain_limit((f64::NAN, 0.4, 0.0), 100),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        let next = m.plain_limit((0.4, 0.0, 0.0), 100).0;
        assert!((next - 0.11).abs() < 1e-12, "{next}");
    }

    #[test]
    fn plain_limit_non_finite_trailing_does_not_veto_tiny_push() {
        let mut m = PistonMovement::default();
        // A sub-1e-5 finite push is tiny motion and must move,
        // even with corrupt trailing axes: left in, their length
        // bypasses the tiny path and the core zeroes the push
        // while still consuming tick budget.
        assert_eq!(
            m.plain_limit((5.0e-6, f64::NAN, f64::INFINITY), 100),
            (5.0e-6, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [5.0e-6, 0.0, 0.0]);
        let second = m.plain_limit((5.0e-6, f64::INFINITY, 0.0), 100).0;
        assert!((second - 5.0e-6).abs() < 1e-12, "{second}");
        // The tiny amounts spent count against the same tick cap.
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 100), (0.4, 0.0, 0.0));
        let next = m.plain_limit((0.4, 0.0, 0.0), 100).0;
        assert!((next - 0.10999).abs() < 1e-12, "{next}");
        // Once the cap is exhausted, the same tiny push with a
        // corrupt trailing axis moves nothing.
        assert_eq!(
            m.plain_limit((5.0e-6, f64::NAN, 0.0), 100),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn plain_limit_tiny_pushes_share_the_tick_cap() {
        // Repeated tiny pushes in one tick must not bypass the cap:
        // 2000 * 0.0003 would be 0.6 through the core pass-through.
        let mut m = PistonMovement::default();
        let mut total = 0.0;
        for _ in 0..2000 {
            total += m.plain_limit((0.0003, 0.0, 0.0), 100).0;
        }
        assert!((total - 0.51).abs() < 1e-9, "{total}");
        // A tiny push after the cap is exhausted moves nothing,
        // but the same push next tick uses the fresh budget.
        assert_eq!(m.plain_limit((0.0003, 0.0, 0.0), 100), (0.0, 0.0, 0.0));
        assert_eq!(m.plain_limit((0.0003, 0.0, 0.0), 101), (0.0003, 0.0, 0.0));
        assert_eq!(m.deltas, [0.0003, 0.0, 0.0]);
        // Tiny motion already spent counts against a later large
        // push in the same tick.
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 101), (0.4, 0.0, 0.0));
        let next = m.plain_limit((0.4, 0.0, 0.0), 101).0;
        assert!((next - 0.1097).abs() < 1e-12, "{next}");
        // Multi-axis tiny motion is preserved while budget remains.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.0002, 0.0002, 0.0), 5),
            (0.0002, 0.0002, 0.0)
        );
        assert_eq!(m.deltas, [0.0002, 0.0002, 0.0]);
    }

    #[test]
    fn plain_limit_inlined_core_edges() {
        // Regression for the single-pass plain boundary: it must
        // keep the core decision exactly at the edges the scan
        // refactor could break.
        let mut m = PistonMovement::default();
        // Huge finite first axis clamps to the cap; the trailing
        // axis is dropped, not accumulated.
        assert_eq!(
            m.plain_limit((f64::MAX, 0.4, 0.0), 100),
            (0.51, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.51, 0.0, 0.0]);
        // Zero and non-finite-first pushes in a later tick move
        // nothing and do not reset the accumulator or its tick.
        assert_eq!(m.plain_limit((0.0, 0.0, 0.0), 101), (0.0, 0.0, 0.0));
        assert_eq!(
            m.plain_limit((f64::NAN, 0.4, 0.0), 101),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(m.game_time, 100);
        assert_eq!(m.deltas, [0.51, 0.0, 0.0]);
        // The next real push in that tick resets, then clamps.
        assert_eq!(
            m.plain_limit((-f64::MAX, 0.0, 0.0), 101),
            (-0.51, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [-0.51, 0.0, 0.0]);
        // Non-tiny small first axis: zeroed by the squared-length
        // rule and consumes budget; large trailing axis dropped.
        let mut m = PistonMovement::default();
        assert_eq!(m.plain_limit((0.001, 0.4, 0.0), 100), (0.0, 0.0, 0.0));
        assert_eq!(m.deltas, [0.001, 0.0, 0.0]);
    }

    #[test]
    fn plain_limit_early_length_exit_keeps_decision() {
        // The scan stops once the squared length passes the tiny
        // threshold; these pin the decision at each stop point.
        // Crosses on the first axis: trailing axes, however
        // corrupt or huge, are neither read into the result nor
        // accumulated.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.4, f64::MAX, f64::NAN), 100),
            (0.4, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.4, 0.0, 0.0]);
        // Crosses on the second axis (first axis zero): only that
        // axis moves, the unscanned third axis is dropped.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.0, -0.4, f64::INFINITY), 100),
            (0.0, -0.4, 0.0)
        );
        assert_eq!(m.deltas, [0.0, -0.4, 0.0]);
        // Crosses only by accumulation (9e-8 + 9e-8 > 1e-7, each
        // axis alone under the threshold): the push is non-tiny,
        // so the first axis alone is subject to the squared-length
        // zeroing rule and consumes budget, while the axis that
        // crossed the threshold does not move.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.0003, 0.0003, f64::NAN), 100),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(m.deltas, [0.0003, 0.0, 0.0]);
        // Just under the threshold in total (4e-8 + 4e-8 <= 1e-7)
        // the scan must not stop early: both tiny axes move.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.0002, 0.0, 0.0002), 100),
            (0.0002, 0.0, 0.0002)
        );
        assert_eq!(m.deltas, [0.0002, 0.0, 0.0002]);
    }

    #[test]
    fn plain_limit_tiny_axes_around_non_finite_middle_share_cap() {
        // Regression for the production entry standing alone
        // (the raw Horizon core is test-only): a corrupt middle
        // axis must neither veto nor join a tiny multi-axis
        // push, and the tiny amounts spent still count against
        // the same tick cap for later large pushes.
        let mut m = PistonMovement::default();
        assert_eq!(
            m.plain_limit((0.0002, f64::NAN, 0.0002), 100),
            (0.0002, 0.0, 0.0002)
        );
        assert_eq!(m.deltas, [0.0002, 0.0, 0.0002]);
        assert_eq!(m.plain_limit((0.4, 0.0, 0.0), 100), (0.4, 0.0, 0.0));
        let next = m.plain_limit((0.4, 0.0, 0.0), 100).0;
        assert!((next - 0.1098).abs() < 1e-12, "{next}");
    }
}
