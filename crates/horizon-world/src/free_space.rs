//! `Entity.isFree(x, y, z)`: the entity's bounding box moved by the offset
//! is free when nothing collides with it and it holds no liquid.
//!
//! Horizon copy, harmonized to Bedrock the way `edge_backoff` is: the two
//! world queries vanilla makes — `CollisionGetter.noCollision(this, box)`
//! (entity-bearing, so the caller's captured collision context applies) and
//! `LevelReader.containsAnyLiquid(box)` (any non-empty fluid state in the
//! floored box) — are supplied by the caller through [`FreeSpaceWorld`],
//! because the live Bedrock worlds answer them from resident shapes and
//! Bedrock block names, not from Java registry section palettes. The probe
//! order and short-circuit are vanilla's: collision first, and the liquid
//! scan runs only when the moved box is collision-free.
//!
//! The sole production caller is `LivingEntity.jumpOutOfFluid` on the
//! Bedrock player path: `src/player.rs` physics supplies the
//! resident-world adapter and passes the post-move bounds, and the
//! boolean result gates the 0.3 climb velocity (`vy = jumped.y`), so
//! this probe -- not a collision-only local duplicate -- decides the
//! output. Honest adapter limit: its `no_collision` is the state-aware
//! block-shape AABB query only (square-footprint reconstruction from
//! the moved box); no entity or world-border shapes and no captured
//! collision context are selected on that path yet, unlike vanilla's
//! entity-bearing `noCollision(this, box)`. Its liquid side is the
//! fluid-state predicate over the floored box, waterlogged cells
//! included, failing closed (counts as liquid) on scan errors. A
//! non-finite moved box (NaN/infinite bounds or offset, or finite
//! inputs overflowing to infinity) is not free and reaches neither
//! probe: the trait contract does not oblige an adapter to fail
//! closed on such a box -- a scan over it can vacuously report no
//! collision and no liquid -- so this module fails closed itself,
//! matching the live adapter's outcome on garbage geometry. The same
//! holds for a moved box whose endpoints are finite but whose span
//! overflows to infinity (opposite-extreme bounds): its floored cell
//! range is not a scannable range, so it is not free either. No size
//! cap is invented -- a large but finite span still probes.
use horizon_core::geometry::{Aabb, Vec3};

/// The two resident-world queries `Entity.isFree` makes, in call order.
pub trait FreeSpaceWorld {
    type Error;
    /// `CollisionGetter.noCollision(this, bounds)`: vanilla asks for no
    /// block, entity or world-border collision shape intersecting
    /// `bounds` under this entity's collision context; an adapter that
    /// answers only part of that (the live player adapter is
    /// block-shapes only) must say so at its call site.
    fn no_collision(&mut self, bounds: Aabb) -> Result<bool, Self::Error>;
    /// `LevelReader.containsAnyLiquid(bounds)`: some block cell in the
    /// floored `bounds` carries a non-empty fluid state.
    fn contains_any_liquid(&mut self, bounds: Aabb) -> Result<bool, Self::Error>;
}

/// `Entity.isFree(offset)`: move `bounds` by `offset` once, then require
/// no collision and no liquid in the moved box. A collision answers
/// `false` without scanning for liquid, exactly as vanilla's `&&` does;
/// either query's error propagates and stops the probe. A moved box
/// with any non-finite component, or with a span that overflows to
/// infinity between finite endpoints, answers `false` without
/// probing: no adapter answer about such a box can make it free.
pub fn offset_is_free<W: FreeSpaceWorld>(
    world: &mut W,
    bounds: Aabb,
    offset: Vec3,
) -> Result<bool, W::Error> {
    let moved = bounds.move_by(offset);
    let (min, max) = (moved.min_position(), moved.max_position());
    // The three span checks alone are the whole guard: a difference
    // with any non-finite endpoint is NaN or infinite, so a finite
    // span on every axis already proves all six endpoints finite --
    // and finite endpoints whose span overflows still fail here.
    // Checking the endpoints separately would only repeat that.
    // `< INFINITY` is that finite test, not a looser one: `Aabb`
    // normalizes every box to `min <= max` per axis (or a NaN
    // endpoint), so a span is never negative, let alone `-INFINITY`
    // -- it is finite, `+INFINITY` on overflow, or NaN, and the
    // comparison rejects exactly the last two. It also stays in the
    // float domain where `is_finite` crosses to integer bit tests
    // per axis on this per-jump probe. The three comparisons are
    // combined with bitwise `&`, not `&&`: the spans are pure
    // arithmetic with no side effects to skip, so the truth table
    // is identical, but the guard compiles branchless -- all three
    // subtractions issue in parallel and no conditional jump sits
    // between this check and the collision probe on the hot path.
    // (The garbage path pays two extra subtractions it would have
    // skipped; that path returns `false` without probing either
    // way, so nothing observable changes.)
    let scannable = ((max.x - min.x) < f64::INFINITY)
        & ((max.y - min.y) < f64::INFINITY)
        & ((max.z - min.z) < f64::INFINITY);
    if !scannable {
        return Ok(false);
    }
    if !world.no_collision(moved)? {
        return Ok(false);
    }
    Ok(!world.contains_any_liquid(moved)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records every probe box in order; answers are scripted per query.
    struct Probe {
        collision_free: Result<bool, &'static str>,
        liquid: Result<bool, &'static str>,
        seen: Vec<(&'static str, Aabb)>,
    }
    impl FreeSpaceWorld for Probe {
        type Error = &'static str;
        fn no_collision(&mut self, bounds: Aabb) -> Result<bool, Self::Error> {
            self.seen.push(("collision", bounds));
            self.collision_free
        }
        fn contains_any_liquid(&mut self, bounds: Aabb) -> Result<bool, Self::Error> {
            self.seen.push(("liquid", bounds));
            self.liquid
        }
    }
    fn body() -> Aabb {
        Aabb::new(Vec3::new(0.2, 64.0, -0.3), Vec3::new(0.8, 65.8, 0.3))
    }
    fn probe(
        collision_free: Result<bool, &'static str>,
        liquid: Result<bool, &'static str>,
    ) -> Probe {
        Probe {
            collision_free,
            liquid,
            seen: Vec::new(),
        }
    }

    #[test]
    fn clear_and_dry_offset_box_is_free_and_both_probes_see_the_moved_box() {
        let mut world = probe(Ok(true), Ok(false));
        let offset = Vec3::new(0.1, 0.6, -0.2);
        assert_eq!(offset_is_free(&mut world, body(), offset), Ok(true));
        let moved = body().move_by(offset);
        assert_eq!(world.seen, vec![("collision", moved), ("liquid", moved)]);
    }

    #[test]
    fn collision_short_circuits_before_the_liquid_scan() {
        let mut world = probe(Ok(false), Ok(false));
        assert_eq!(
            offset_is_free(&mut world, body(), Vec3::new(0.0, 0.6, 0.0)),
            Ok(false)
        );
        assert_eq!(world.seen.len(), 1);
        assert_eq!(world.seen[0].0, "collision");
    }

    #[test]
    fn liquid_in_a_collision_free_box_is_not_free() {
        let mut world = probe(Ok(true), Ok(true));
        assert_eq!(
            offset_is_free(&mut world, body(), Vec3::new(0.0, 0.6, 0.0)),
            Ok(false)
        );
        assert_eq!(world.seen.len(), 2);
    }

    #[test]
    fn zero_and_negative_offsets_probe_the_exactly_moved_box() {
        // jumpOutOfFluid's probe is a small signed offset; the box must
        // move by exactly it (no inflation/deflation of our own -- the
        // live adapter's 0.001 deflate is its query's, not this one's).
        let mut world = probe(Ok(true), Ok(false));
        assert_eq!(offset_is_free(&mut world, body(), Vec3::ZERO), Ok(true));
        assert_eq!(
            world.seen,
            vec![("collision", body()), ("liquid", body())]
        );
        let offset = Vec3::new(-0.25, -0.01, 0.05);
        let mut world = probe(Ok(true), Ok(false));
        assert_eq!(offset_is_free(&mut world, body(), offset), Ok(true));
        let moved = body().move_by(offset);
        assert_eq!(world.seen, vec![("collision", moved), ("liquid", moved)]);
        let min = moved.min_position();
        assert!((min.x - -0.05).abs() < 1e-12);
        assert!((min.y - 63.99).abs() < 1e-12);
        assert!((min.z - -0.25).abs() < 1e-12);
    }

    #[test]
    fn infallible_adapter_like_the_live_player_path() {
        // The production adapter's Error is Infallible and its liquid
        // side fails closed on scan errors; pin that shape compiles and
        // that a fail-closed liquid answer blocks the climb.
        struct LiveShaped;
        impl FreeSpaceWorld for LiveShaped {
            type Error = std::convert::Infallible;
            fn no_collision(&mut self, _bounds: Aabb) -> Result<bool, Self::Error> {
                Ok(true)
            }
            fn contains_any_liquid(
                &mut self,
                _bounds: Aabb,
            ) -> Result<bool, Self::Error> {
                Ok(true) // scan error mapped to "holds liquid"
            }
        }
        assert_eq!(
            offset_is_free(&mut LiveShaped, body(), Vec3::new(0.0, 0.6, 0.0)),
            Ok(false)
        );
    }

    #[test]
    fn non_finite_moved_box_is_not_free_and_reaches_no_probe() {
        // Regression: the trait does not oblige an adapter to fail
        // closed on a non-finite box, and a scan over one can
        // vacuously answer collision-free and dry -- which used to
        // make isFree true and grant the climb on garbage geometry.
        // Every route to a non-finite moved box (NaN/infinite offset,
        // NaN bounds, finite inputs overflowing to infinity) must
        // answer false without probing, even with a free/dry adapter.
        let cases = [
            (body(), Vec3::new(f64::NAN, 0.6, 0.0)),
            (body(), Vec3::new(0.0, f64::INFINITY, 0.0)),
            (body(), Vec3::new(0.0, 0.6, f64::NEG_INFINITY)),
            (
                Aabb::new(
                    Vec3::new(f64::NAN, 64.0, -0.3),
                    Vec3::new(0.8, 65.8, 0.3),
                ),
                Vec3::ZERO,
            ),
            (
                Aabb::new(
                    Vec3::new(f64::MAX, 64.0, -0.3),
                    Vec3::new(f64::MAX, 65.8, 0.3),
                ),
                Vec3::new(f64::MAX, 0.0, 0.0),
            ),
        ];
        for (bounds, offset) in cases {
            let mut world = probe(Ok(true), Ok(false));
            assert_eq!(offset_is_free(&mut world, bounds, offset), Ok(false));
            assert!(world.seen.is_empty());
        }
    }

    #[test]
    fn infinite_span_moved_box_is_not_free_and_reaches_no_probe() {
        // Regression: finite endpoints at opposite extremes pass the
        // component check, but the span overflows to infinity, so the
        // floored cell range an adapter would scan saturates instead
        // of naming real cells -- a vacuous free/dry answer there
        // used to grant the climb on garbage geometry, exactly like
        // the non-finite box above. Every axis must fail closed
        // without probing, even with a free/dry adapter.
        let cases = [
            Aabb::new(
                Vec3::new(-f64::MAX, 64.0, -0.3),
                Vec3::new(f64::MAX, 65.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, -f64::MAX, -0.3),
                Vec3::new(0.8, f64::MAX, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, 64.0, -f64::MAX),
                Vec3::new(0.8, 65.8, f64::MAX),
            ),
        ];
        for bounds in cases {
            let mut world = probe(Ok(true), Ok(false));
            assert_eq!(offset_is_free(&mut world, bounds, Vec3::ZERO), Ok(false));
            assert!(world.seen.is_empty());
        }
        // No invented size cap: a large but finite span still probes
        // both queries and can be free.
        let wide = Aabb::new(
            Vec3::new(-5.0e307, 64.0, -0.3),
            Vec3::new(5.0e307, 65.8, 0.3),
        );
        let mut world = probe(Ok(true), Ok(false));
        assert_eq!(offset_is_free(&mut world, wide, Vec3::ZERO), Ok(true));
        assert_eq!(world.seen.len(), 2);
    }

    #[test]
    fn max_finite_span_still_probes_on_every_axis() {
        // Boundary pin for the `< INFINITY` span guard: the largest
        // finite span is still finite, so it must probe both queries
        // exactly like the wide box above -- only a span that reaches
        // infinity (or NaN) fails closed. Each axis gets the MAX span
        // in turn, from both a zero origin and symmetric extremes.
        let cases = [
            Aabb::new(
                Vec3::new(0.0, 64.0, -0.3),
                Vec3::new(f64::MAX, 65.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, -f64::MAX / 2.0, -0.3),
                Vec3::new(0.8, f64::MAX / 2.0, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, 64.0, 0.0),
                Vec3::new(0.8, 65.8, f64::MAX),
            ),
        ];
        for bounds in cases {
            let mut world = probe(Ok(true), Ok(false));
            assert_eq!(offset_is_free(&mut world, bounds, Vec3::ZERO), Ok(true));
            assert_eq!(world.seen.len(), 2);
        }
    }

    #[test]
    fn same_infinity_endpoints_are_not_free_and_reach_no_probe() {
        // Regression pin for the span-only guard: endpoints at the
        // same infinity (or a NaN endpoint) make the span NaN, not
        // infinite, so a guard that only rejected infinite spans --
        // or trusted finite-looking endpoints -- would probe and
        // could answer free on garbage geometry. Every axis, both
        // infinities, and a NaN max must fail closed unprobed.
        let cases = [
            Aabb::new(
                Vec3::new(f64::INFINITY, 64.0, -0.3),
                Vec3::new(f64::INFINITY, 65.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, f64::NEG_INFINITY, -0.3),
                Vec3::new(0.8, f64::NEG_INFINITY, 0.3),
            ),
            Aabb::new(
                Vec3::new(0.2, 64.0, f64::INFINITY),
                Vec3::new(0.8, 65.8, f64::INFINITY),
            ),
            Aabb::new(
                Vec3::new(0.2, 64.0, -0.3),
                Vec3::new(f64::NAN, 65.8, 0.3),
            ),
        ];
        for bounds in cases {
            let mut world = probe(Ok(true), Ok(false));
            assert_eq!(offset_is_free(&mut world, bounds, Vec3::ZERO), Ok(false));
            assert!(world.seen.is_empty());
        }
    }

    #[test]
    fn branchless_guard_neither_masks_a_bad_axis_nor_caps_finite_spans() {
        // Regression pin for combining the three span comparisons
        // with bitwise `&`: every axis must still be judged on its
        // own. A bad axis beside largest-finite spans on the other
        // two -- or two bad axes at once -- is not free and reaches
        // no probe (a `max`-style fold would mask the NaN span, a
        // sum-style fold would overflow on the finite ones), while
        // MAX spans on all three axes at once are still finite, so
        // the box probes both queries and can be free: no combined
        // size cap sneaks in through the guard's arithmetic.
        let bad = [
            Aabb::new(
                Vec3::new(-f64::MAX, 0.0, 0.0),
                Vec3::new(f64::MAX, f64::MAX, f64::MAX),
            ),
            Aabb::new(
                Vec3::new(0.0, f64::INFINITY, 0.0),
                Vec3::new(f64::MAX, f64::INFINITY, f64::MAX),
            ),
            Aabb::new(
                Vec3::new(f64::NAN, -f64::MAX, 0.0),
                Vec3::new(0.8, f64::MAX, f64::MAX),
            ),
        ];
        for bounds in bad {
            let mut world = probe(Ok(true), Ok(false));
            assert_eq!(offset_is_free(&mut world, bounds, Vec3::ZERO), Ok(false));
            assert!(world.seen.is_empty());
        }
        let widest = Aabb::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(f64::MAX, f64::MAX, f64::MAX),
        );
        let mut world = probe(Ok(true), Ok(false));
        assert_eq!(offset_is_free(&mut world, widest, Vec3::ZERO), Ok(true));
        assert_eq!(world.seen.len(), 2);
    }

    #[test]
    fn query_errors_propagate_in_probe_order() {
        let mut world = probe(Err("collision"), Ok(false));
        assert_eq!(
            offset_is_free(&mut world, body(), Vec3::ZERO),
            Err("collision")
        );
        assert_eq!(world.seen.len(), 1);
        let mut world = probe(Ok(true), Err("liquid"));
        assert_eq!(offset_is_free(&mut world, body(), Vec3::ZERO), Err("liquid"));
        assert_eq!(world.seen.len(), 2);
    }
}
