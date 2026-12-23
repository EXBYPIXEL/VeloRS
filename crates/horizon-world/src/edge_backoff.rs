//! Player crouching edge backoff and its lazy collision-free probes.
//!
//! Live: `src/player.rs` physics implements `EdgeBackoffWorld`
//! over its collected collision shapes and calls
//! `back_off_from_edge` for the sneaking player each step.
use horizon_core::geometry::{Aabb, Vec3};

pub trait EdgeBackoffWorld {
    type Error;
    fn max_up_step(&mut self) -> Result<f32, Self::Error>;
    fn staying_on_ground_surface(&mut self) -> Result<bool, Self::Error>;
    fn on_ground(&mut self) -> Result<bool, Self::Error>;
    fn no_collision(&mut self, bounds: Aabb) -> Result<bool, Self::Error>;
}
#[derive(Clone, Copy, Debug)]
pub struct EdgeBackoffInput {
    pub movement: Vec3,
    pub bounds: Aabb,
    pub flying: bool,
    /// True only for native SELF and PLAYER mover types.
    pub self_or_player: bool,
    pub fall_distance: f64,
    pub query_budget: usize,
}
#[derive(Debug)]
pub enum EdgeBackoffError<E> {
    World(E),
    QueryBudget,
}
impl<E: std::fmt::Display> std::fmt::Display for EdgeBackoffError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::QueryBudget => f.write_str("edge backoff collision query budget exhausted"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for EdgeBackoffError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::World(e) => Some(e),
            Self::QueryBudget => None,
        }
    }
}
fn signum(v: f64) -> f64 {
    if v == 0.0 || v.is_nan() {
        v
    } else {
        v.signum()
    }
}
fn decrease(v: f64, step: f64) -> f64 {
    if v.abs() <= 0.05 { 0.0 } else { v - step }
}
/// The budget bounds pathological/nonconverging motion. Exhaustion is an error,
/// never a successful clamped displacement; earlier provider effects remain.
pub fn back_off_from_edge<W: EdgeBackoffWorld>(
    world: &mut W,
    input: EdgeBackoffInput,
) -> Result<Vec3, EdgeBackoffError<W::Error>> {
    // No horizontal movement cannot be backed off: both axis loops
    // and the diagonal loop are no-ops, and every gate outcome
    // below returns this same movement. Return it before any
    // provider is consulted, skipping the staying/step/ground
    // reads and, when airborne, the full-bounds gate probe (a scan
    // of every collected collision shape in the live caller) along
    // with their error/budget surface. `-0.0` components are
    // returned bit-for-bit via `input.movement`; NaN components
    // fail the equality and keep the existing probe/budget path.
    if input.movement.x == 0.0 && input.movement.z == 0.0 {
        return Ok(input.movement);
    }
    if input.flying
        // Vanilla gate is `movement.y <= 0.0`; negating it (rather
        // than `> 0.0`) keeps NaN vertical movement out of backoff.
        || !(input.movement.y <= 0.0)
        || !input.self_or_player
        || !world
            .staying_on_ground_surface()
            .map_err(EdgeBackoffError::World)?
    {
        return Ok(input.movement);
    }
    let step_f32 = world.max_up_step().map_err(EdgeBackoffError::World)?;
    let step = f64::from(step_f32);
    let grounded = world.on_ground().map_err(EdgeBackoffError::World)?;
    let mut queries = 0usize;
    let mut query =
        |world: &mut W, bounds: Aabb| -> Result<bool, EdgeBackoffError<W::Error>> {
            if queries >= input.query_budget {
                return Err(EdgeBackoffError::QueryBudget);
            }
            queries += 1;
            world.no_collision(bounds).map_err(EdgeBackoffError::World)
        };
    // Horizon airborne gate is NOT `canFallAtLeast(0, 0, step - fall)`:
    // it probes the full bounding box moved down by
    // `fallDistance - maxUpStep`, and arms the backoff only when
    // that shifted box is collision-free: a sneaking player who
    // just left the ground over a drop is pulled back, while one
    // with a surface within a step below (even beside the torso,
    // not just under the feet) is left to land/step down.
    // Horizon/vanilla `fallDistance` is a double and only
    // `maxUpStep` is float, widened to double for the gate:
    // `fallDistance < (double) maxUpStep`, and the probe shift
    // `fallDistance - (double) maxUpStep` is double arithmetic.
    // Narrowing the fall to f32 first would skip the probe for a
    // fall just below the widened step (0.6 < 0.6000000238...) and
    // shift the probe by up to an f32 ulp, missing a collision
    // grazing the shifted bounds.
    let should_back_off = grounded
        || (input.fall_distance < step
            && query(
                world,
                input
                    .bounds
                    .move_by(Vec3::new(0.0, input.fall_distance - step, 0.0)),
            )?);
    if !should_back_off {
        return Ok(input.movement);
    }
    // Horizon `canFallAtLeast`: only the slab below the feet, shrunk
    // horizontally by 1e-7, at the candidate horizontal offset. The
    // shrunk slab is loop-invariant, so sort its corners once here
    // and offset the sorted slab per probe instead of re-deriving
    // and re-sorting corners from `input.bounds` on every 0.05-step
    // probe: each probe is a full collision scan in the live
    // caller, and the opaque provider call between probes keeps
    // the compiler from hoisting the corner arithmetic itself.
    // `move_by` only re-checks that the offset corners stay ordered
    // instead of paying `Aabb::new`'s six `java_min`/`java_max`
    // re-sorts per probe. Sorting before the offset instead of
    // after yields the same probe bounds bit for bit (addition of
    // one offset is monotone, so the sorted pair stays the sorted
    // pair, inverted degenerate corners included), except that a
    // `-0.0` corner on a zero-offset axis becomes `+0.0` through
    // the `+ 0.0`; collision comparisons cannot distinguish the
    // two zeros.
    let bounds_min = input.bounds.min_position();
    let bounds_max = input.bounds.max_position();
    let slab = Aabb::new(
        Vec3::new(
            bounds_min.x + 1.0e-7,
            bounds_min.y - step - 1.0e-7,
            bounds_min.z + 1.0e-7,
        ),
        Vec3::new(bounds_max.x - 1.0e-7, bounds_min.y, bounds_max.z - 1.0e-7),
    );
    let fall_probe = |dx: f64, dz: f64| slab.move_by(Vec3::new(dx, 0.0, dz));
    let mut x = input.movement.x;
    let mut z = input.movement.z;
    let dx = signum(x) * 0.05;
    let dz = signum(z) * 0.05;
    while x != 0.0 && query(world, fall_probe(x, 0.0))? {
        if x.abs() <= 0.05 {
            x = 0.0;
            break;
        }
        x -= dx;
    }
    while z != 0.0 && query(world, fall_probe(0.0, z))? {
        if z.abs() <= 0.05 {
            z = 0.0;
            break;
        }
        z -= dz;
    }
    while x != 0.0 && z != 0.0 && query(world, fall_probe(x, z))? {
        x = decrease(x, dx);
        z = decrease(z, dz);
    }
    Ok(Vec3::new(x, input.movement.y, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct World {
        calls: usize,
        probes: Vec<Aabb>,
        grounded: bool,
        floor: Option<Aabb>,
        extra_floor: Option<Aabb>,
        staying: bool,
        staying_fails: bool,
        step_fails: bool,
        collision_fails: bool,
    }
    impl Default for World {
        fn default() -> Self {
            Self {
                calls: 0,
                probes: Vec::new(),
                grounded: true,
                floor: None,
                extra_floor: None,
                staying: true,
                staying_fails: false,
                step_fails: false,
                collision_fails: false,
            }
        }
    }
    impl EdgeBackoffWorld for World {
        type Error = &'static str;
        fn max_up_step(&mut self) -> Result<f32, Self::Error> {
            if self.step_fails { Err("step") } else { Ok(0.6) }
        }
        fn staying_on_ground_surface(&mut self) -> Result<bool, Self::Error> {
            if self.staying_fails {
                Err("staying")
            } else {
                Ok(self.staying)
            }
        }
        fn on_ground(&mut self) -> Result<bool, Self::Error> {
            Ok(self.grounded)
        }
        fn no_collision(&mut self, bounds: Aabb) -> Result<bool, Self::Error> {
            self.calls += 1;
            self.probes.push(bounds);
            if self.collision_fails {
                return Err("collision");
            }
            Ok([self.floor, self.extra_floor]
                .into_iter()
                .flatten()
                .all(|f| !f.intersects(bounds)))
        }
    }
    fn input() -> EdgeBackoffInput {
        EdgeBackoffInput {
            movement: Vec3::new(0.2, 0.0, 0.0),
            bounds: Aabb::new(Vec3::new(-0.3, 1.0, -0.3), Vec3::new(0.3, 2.5, 0.3)),
            flying: false,
            self_or_player: true,
            fall_distance: 0.0,
            query_budget: 1_000_000,
        }
    }
    #[test]
    fn sneaking_player_is_backed_off_at_an_edge() {
        // Footprint fully past the floor edge (floor ends at
        // x=-0.35, behind the trailing face): the probe below
        // finds no collision and movement backs off to zero.
        let mut world = World {
            calls: 0,
            grounded: true,
            floor: Some(Aabb::new(
                Vec3::new(-10.0, 0.0, -10.0),
                Vec3::new(-0.35, 1.0, 10.0),
            )),
            step_fails: false,
            ..Default::default()
        };
        let out = back_off_from_edge(&mut world, input()).unwrap();
        assert!(out.x <= 0.05, "backed off, got {}", out.x);
        assert_eq!(out.y, 0.0);
    }
    #[test]
    fn sneaking_player_over_floor_keeps_movement() {
        let mut world = World {
            calls: 0,
            grounded: true,
            floor: Some(Aabb::new(
                Vec3::new(-10.0, 0.0, -10.0),
                Vec3::new(10.0, 1.0, 10.0),
            )),
            step_fails: false,
            ..Default::default()
        };
        assert_eq!(
            back_off_from_edge(&mut world, input()).unwrap(),
            Vec3::new(0.2, 0.0, 0.0)
        );
    }
    #[test]
    fn airborne_gate_probes_full_shifted_bounds_not_just_feet() {
        // Airborne, fall 0.3 < step 0.6. The gate arms only when
        // vanilla's full bounds shifted down 0.3 (y 0.7..2.2) are
        // collision-free. The only collision here is beside the
        // torso (y 1.5..2.0, above the foot slab ending at
        // min.y=1.0): the shifted bounds hit it, so a surface is
        // within a step and movement is kept after the single gate
        // probe. A foot-only gate probe would find the slab below
        // the feet free, arm the backoff, and step movement down
        // to zero. With no collision at all the gate does arm and
        // the free foot probes back movement off to zero.
        let mut world = World {
            calls: 0,
            grounded: false,
            floor: Some(Aabb::new(
                Vec3::new(-0.3, 1.5, -0.3),
                Vec3::new(0.3, 2.0, 0.3),
            )),
            step_fails: false,
            ..Default::default()
        };
        let mut request = input();
        request.fall_distance = 0.3;
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out.x, 0.2);
        assert_eq!(world.calls, 1);
        let mut world = World {
            grounded: false,
            ..Default::default()
        };
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out.x, 0.0);
    }
    #[test]
    fn airborne_gate_shift_is_double_subtraction_of_widened_step() {
        // Fall 0.1 (double), step 0.6f widened to 0.6000000238...:
        // vanilla shifts the bounds by 0.1 - 0.6000000238... =
        // -0.5000000238..., topping the probe at y=1.9999999761...,
        // below the slab starting at y=1.99999999: the shifted
        // bounds are collision-free, the gate arms, and the free
        // foot probes (the slab is above them) step movement down
        // to zero. Float subtraction widened afterwards would shift
        // by exactly -0.5, reach the slab, and keep movement. A
        // slab starting at y=1.99999997 is grazed by the
        // double-shifted probe, so a surface is within a step and
        // movement is kept.
        for (slab_y, expected_x) in [(1.99999999, 0.0), (1.99999997, 0.2)] {
            let mut world = World {
                grounded: false,
                floor: Some(Aabb::new(
                    Vec3::new(-0.3, slab_y, -0.3),
                    Vec3::new(0.3, 2.1, 0.3),
                )),
                ..Default::default()
            };
            let mut request = input();
            request.fall_distance = 0.1;
            assert_eq!(
                back_off_from_edge(&mut world, request).unwrap().x,
                expected_x,
                "slab_y={slab_y}"
            );
        }
    }
    #[test]
    fn gate_returns_before_max_up_step_is_queried() {
        // Vanilla reads maxUpStep only inside the flying/mover/sneak
        // gate; a flying player must not surface its error.
        let mut world = World {
            calls: 0,
            grounded: true,
            floor: None,
            step_fails: true,
            ..Default::default()
        };
        let mut request = input();
        request.flying = true;
        assert_eq!(
            back_off_from_edge(&mut world, request).unwrap(),
            Vec3::new(0.2, 0.0, 0.0)
        );
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn nonconverging_motion_exhausts_budget() {
        let mut world = World {
            calls: 0,
            grounded: true,
            floor: None,
            step_fails: false,
            ..Default::default()
        };
        let mut request = input();
        request.movement = Vec3::new(f64::INFINITY, 0.0, 0.0);
        request.query_budget = 3;
        assert!(matches!(
            back_off_from_edge(&mut world, request),
            Err(EdgeBackoffError::QueryBudget)
        ));
        assert_eq!(world.calls, 3);
    }
    #[test]
    fn closed_gates_keep_movement_without_collision_queries() {
        // Not staying on the ground surface, moving up, and a
        // non-SELF/PLAYER mover each return movement untouched and
        // never reach a collision probe (or the failing step read).
        for mutate in [
            (|w: &mut World, _: &mut EdgeBackoffInput| w.staying = false)
                as fn(&mut World, &mut EdgeBackoffInput),
            |_, r| r.movement.y = 0.1,
            |_, r| r.self_or_player = false,
        ] {
            let mut world = World {
                step_fails: true,
                ..Default::default()
            };
            let mut request = input();
            mutate(&mut world, &mut request);
            assert_eq!(
                back_off_from_edge(&mut world, request).unwrap(),
                request.movement
            );
            assert_eq!(world.calls, 0);
        }
    }
    #[test]
    fn airborne_fall_at_least_step_skips_gate_probe() {
        let mut world = World {
            grounded: false,
            ..Default::default()
        };
        let mut request = input();
        request.fall_distance = f64::from(0.6f32);
        assert_eq!(
            back_off_from_edge(&mut world, request).unwrap(),
            Vec3::new(0.2, 0.0, 0.0)
        );
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn fall_below_widened_step_in_double_domain_runs_gate_probe() {
        // `fallDistance` is a double, `maxUpStep` a float widened
        // for the comparison: a fall of exactly 0.6, and one 1e-9
        // below the widened step, are both below it and must run
        // the gate probe (it hits the floor below, so movement is
        // kept after that single probe). Only a fall at the
        // widened step itself skips the probe.
        for fall in [0.6, f64::from(0.6f32) - 1.0e-9] {
            let mut world = World {
                grounded: false,
                floor: Some(Aabb::new(
                    Vec3::new(-10.0, 0.0, -10.0),
                    Vec3::new(10.0, 1.0, 10.0),
                )),
                ..Default::default()
            };
            let mut request = input();
            request.fall_distance = fall;
            assert_eq!(
                back_off_from_edge(&mut world, request).unwrap(),
                Vec3::new(0.2, 0.0, 0.0)
            );
            assert_eq!(world.calls, 1, "fall={fall}");
        }
        let mut world = World {
            grounded: false,
            collision_fails: true,
            ..Default::default()
        };
        let mut request = input();
        request.fall_distance = f64::from(0.6f32);
        assert_eq!(
            back_off_from_edge(&mut world, request).unwrap(),
            Vec3::new(0.2, 0.0, 0.0)
        );
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn negative_direction_backs_off_to_zero() {
        let mut world = World {
            floor: Some(Aabb::new(
                Vec3::new(0.35, 0.0, -10.0),
                Vec3::new(10.0, 1.0, 10.0),
            )),
            ..Default::default()
        };
        let mut request = input();
        request.movement = Vec3::new(-0.2, 0.0, 0.0);
        assert_eq!(back_off_from_edge(&mut world, request).unwrap().x, 0.0);
    }
    #[test]
    fn diagonal_loop_backs_off_both_axes_together() {
        // Two slabs: one only under the x-only probe, one only under
        // the z-only probe. Neither single-axis loop fires, but the
        // diagonal probe is free, so both axes step down together
        // until the diagonal probe reaches a slab at 0.05.
        let mut world = World {
            floor: Some(Aabb::new(
                Vec3::new(-10.0, 0.0, -10.0),
                Vec3::new(10.0, 1.0, -0.2),
            )),
            extra_floor: Some(Aabb::new(
                Vec3::new(-10.0, 0.0, -10.0),
                Vec3::new(-0.2, 1.0, 10.0),
            )),
            ..Default::default()
        };
        let mut request = input();
        request.movement = Vec3::new(0.2, 0.0, 0.2);
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert!((out.x - 0.05).abs() < 1.0e-9, "x={}", out.x);
        assert!((out.z - 0.05).abs() < 1.0e-9, "z={}", out.z);
    }
    #[test]
    fn collision_error_propagates_as_world_error() {
        let mut world = World {
            collision_fails: true,
            ..Default::default()
        };
        assert!(matches!(
            back_off_from_edge(&mut world, input()),
            Err(EdgeBackoffError::World("collision"))
        ));
    }
    #[test]
    fn zero_budget_errors_only_when_a_probe_is_needed() {
        // Airborne gate needs a probe: zero budget is an error and
        // the provider is never queried.
        let mut world = World {
            grounded: false,
            ..Default::default()
        };
        let mut request = input();
        request.query_budget = 0;
        assert!(matches!(
            back_off_from_edge(&mut world, request),
            Err(EdgeBackoffError::QueryBudget)
        ));
        assert_eq!(world.calls, 0);
        // Grounded with no horizontal movement needs no probe.
        let mut world = World::default();
        request.movement = Vec3::ZERO;
        assert_eq!(
            back_off_from_edge(&mut world, request).unwrap(),
            Vec3::ZERO
        );
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn nan_vertical_movement_keeps_movement_without_step_query() {
        // Vanilla requires `movement.y <= 0.0`, which NaN fails, so
        // the gate stays closed: horizontal movement is preserved
        // and neither maxUpStep nor a collision probe is reached.
        let mut world = World {
            step_fails: true,
            ..Default::default()
        };
        let mut request = input();
        request.movement = Vec3::new(0.2, f64::NAN, -0.1);
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out.x, 0.2);
        assert!(out.y.is_nan());
        assert_eq!(out.z, -0.1);
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn zero_horizontal_movement_skips_all_providers() {
        // Airborne with fall below the step would normally run the
        // full-bounds gate probe, but there is no horizontal
        // movement to back off: the movement (including the -0.0
        // component) is returned untouched even with a zero query
        // budget and failing staying/step/collision providers, and
        // no collision query is spent. Every gate outcome returns
        // this same movement, so no provider may be consulted (or
        // surface an error) for it at all.
        let mut world = World {
            grounded: false,
            staying_fails: true,
            step_fails: true,
            collision_fails: true,
            ..Default::default()
        };
        let mut request = input();
        request.movement = Vec3::new(-0.0, -0.1, 0.0);
        request.fall_distance = 0.3;
        request.query_budget = 0;
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out, request.movement);
        assert_eq!(out.x.to_bits(), (-0.0f64).to_bits());
        assert_eq!(world.calls, 0);
    }
    #[test]
    fn fall_probes_use_shrunk_slab_corners_even_for_degenerate_bounds() {
        // Bounds narrower than the 2e-7 shrink invert the probe's
        // horizontal corners, and the feet sit at -0.0: every step
        // probe must still be exactly the shrunk slab below the
        // feet, offset by the candidate movement only. The slab is
        // sorted once and then offset, so the inverted corners
        // land sorted and the -0.0 slab top becomes +0.0 through
        // the zero y offset. Pins the hoisted-slab probe
        // construction bit for bit.
        let mut world = World::default();
        let mut request = input();
        request.bounds = Aabb::new(Vec3::new(0.0, -0.0, 0.0), Vec3::new(1.0e-8, 1.8, 1.0e-8));
        request.movement = Vec3::new(0.12, 0.0, 0.0);
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out.x, 0.0);
        // No floor: x steps 0.12 -> 0.07 -> 0.02 -> 0.0, probing
        // at each nonzero step.
        assert_eq!(world.probes.len(), 3);
        for (probe, dx) in world
            .probes
            .iter()
            .zip([0.12, 0.12 - 0.05, 0.12 - 0.05 - 0.05])
        {
            let expected = Aabb::new(
                Vec3::new(
                    1.0e-8 - 1.0e-7 + dx,
                    -0.0 - f64::from(0.6f32) - 1.0e-7,
                    1.0e-8 - 1.0e-7,
                ),
                Vec3::new(1.0e-7 + dx, 0.0, 1.0e-7),
            );
            for (got, want) in [
                (probe.min_position(), expected.min_position()),
                (probe.max_position(), expected.max_position()),
            ] {
                assert_eq!(got.x.to_bits(), want.x.to_bits(), "dx={dx}");
                assert_eq!(got.y.to_bits(), want.y.to_bits(), "dx={dx}");
                assert_eq!(got.z.to_bits(), want.z.to_bits(), "dx={dx}");
            }
        }
    }
    #[test]
    fn slab_offset_probes_match_add_then_sort_construction() {
        // The slab is sorted once and offset per probe; away from
        // signed-zero corners that must yield exactly the bounds
        // the old add-then-sort construction produced, including
        // x corners inverted by the 1e-7 shrink (width 1e-8) at a
        // nonzero location. No floor: x steps down to zero, then
        // z, probing at each nonzero step on each axis.
        let mut world = World::default();
        let mut request = input();
        request.bounds = Aabb::new(Vec3::new(10.0, 1.0, 10.0), Vec3::new(10.0 + 1.0e-8, 2.5, 10.6));
        request.movement = Vec3::new(0.12, 0.0, 0.12);
        let out = back_off_from_edge(&mut world, request).unwrap();
        assert_eq!(out, Vec3::new(0.0, 0.0, 0.0));
        let probe_min = Vec3::new(10.0 + 1.0e-7, 1.0 - f64::from(0.6f32) - 1.0e-7, 10.0 + 1.0e-7);
        let probe_max = Vec3::new(10.0 + 1.0e-8 - 1.0e-7, 1.0, 10.6 - 1.0e-7);
        let offsets = [
            (0.12, 0.0),
            (0.12 - 0.05, 0.0),
            (0.12 - 0.05 - 0.05, 0.0),
            (0.0, 0.12),
            (0.0, 0.12 - 0.05),
            (0.0, 0.12 - 0.05 - 0.05),
        ];
        assert_eq!(world.probes.len(), offsets.len());
        for (probe, (dx, dz)) in world.probes.iter().zip(offsets) {
            let expected = Aabb::new(
                Vec3::new(probe_min.x + dx, probe_min.y, probe_min.z + dz),
                Vec3::new(probe_max.x + dx, probe_max.y, probe_max.z + dz),
            );
            for (got, want) in [
                (probe.min_position(), expected.min_position()),
                (probe.max_position(), expected.max_position()),
            ] {
                assert_eq!(got.x.to_bits(), want.x.to_bits(), "dx={dx} dz={dz}");
                assert_eq!(got.y.to_bits(), want.y.to_bits(), "dx={dx} dz={dz}");
                assert_eq!(got.z.to_bits(), want.z.to_bits(), "dx={dx} dz={dz}");
            }
        }
    }
}
