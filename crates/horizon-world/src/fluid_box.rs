//! Entity fluid scan bounds and the boat passenger waterline restriction.
//!
//! Live wiring (verified in the live tree, not snapshots):
//! `passenger_interaction_box` is the single owner of the 0.001
//! deflate + floating-boat trim. Production callers:
//! `src/server.rs` refreshes `Player::riding_boat` each survival
//! tick via `BoatVehicle::from_hull`, and `src/player.rs`
//! `tick_survival` passes `Some(boat)` so fluid under the hull is
//! not body water/lava; `entity_fluid::BedrockFluidWorld` and
//! horizon-client-lib `EntityFluidWorld` pass `None` (not boat
//! passengers) and get the plain deflated box for their fluid
//! scans. The generic `FluidBoxWorld`/`BoatFluidBoxWorld` traits
//! and their free functions are crate-internal scaffolding for
//! that one entry point -- no caller outside this module -- so
//! they are `pub(crate)`, not public API.
use horizon_core::geometry::{Aabb, Vec3};
pub(crate) trait FluidBoxWorld {
    type Error;
    type Vehicle: Copy;
    fn bounding_box(&self) -> Aabb;
    fn vehicle(&mut self) -> Result<Option<Self::Vehicle>, Self::Error>;
    fn modify_passenger_box(
        &mut self,
        vehicle: Self::Vehicle,
        bounds: Aabb,
    ) -> Result<Option<Aabb>, Self::Error>;
}
pub(crate) fn interaction_box<W: FluidBoxWorld>(world: &mut W) -> Result<Option<Aabb>, W::Error> {
    let bounds = world.bounding_box().deflate(Vec3::new(0.001, 0.001, 0.001));
    match world.vehicle()? {
        None => Ok(Some(bounds)),
        Some(vehicle) => world.modify_passenger_box(vehicle, bounds),
    }
}
pub(crate) trait BoatFluidBoxWorld {
    type Error;
    fn is_under_water(&mut self) -> Result<bool, Self::Error>;
    fn boat_bounds(&self) -> Aabb;
}
/// Submerged boats preserve the passenger bounds. Otherwise only the part
/// strictly above the boat's top can interact with fluid; it may be absent.
/// A non-finite boat top is corrupt and yields no box on either sign.
pub(crate) fn boat_passenger_box<W: BoatFluidBoxWorld>(
    world: &mut W,
    bounds: Aabb,
) -> Result<Option<Aabb>, W::Error> {
    if world.is_under_water()? {
        return Ok(Some(bounds));
    }
    let boat_top = world.boat_bounds().max_position().y;
    let mut min = bounds.min_position();
    let max = bounds.max_position();
    // `!(boat_top < max.y)`, not `boat_top >= max.y`: a NaN boat
    // top (or NaN passenger top) must not leak a NaN-min box to
    // callers -- the live player scan already treats that box as
    // empty, so absent is the same output, stated explicitly.
    // The finite check covers the other sign: a -inf boat top
    // passes `boat_top < max.y` and would silently disable the
    // trim, leaking the full passenger box so fluid under the
    // hull counts as body fluid again. Corrupt on either sign,
    // absent like NaN/+inf.
    if !boat_top.is_finite() || !(boat_top < max.y) {
        return Ok(None);
    }
    min.y = java_max(min.y, boat_top);
    Ok(Some(Aabb::new(min, max)))
}
/// A boat vehicle as the Bedrock server knows it: its live bounds and
/// whether it is submerged (`AbstractBoat.isUnderWater`). Non-boat
/// vehicles do not restrict the passenger box, so callers pass `None`
/// for them, exactly as Horizon's dispatch only overrides for boats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoatVehicle {
    pub under_water: bool,
    pub bounds: Aabb,
}
impl BoatVehicle {
    /// Build the vehicle from the boat's live hull: bottom-centre
    /// `position` and its Bedrock width/height. This owns the bounds
    /// construction so callers do not open-code the half-width box;
    /// `under_water` is the caller's submerged verdict
    /// (`AbstractBoat.isUnderWater`, owned by
    /// `horizon_gameplay::boats::Submersion::hull_under_water` --
    /// the hull top below the scanned water surface, not merely
    /// water occupying the hull top's cell).
    pub fn from_hull(position: Vec3, width: f64, height: f64, under_water: bool) -> Self {
        let half = width / 2.0;
        Self {
            under_water,
            bounds: Aabb::new(
                Vec3::new(position.x - half, position.y, position.z - half),
                Vec3::new(position.x + half, position.y + height, position.z + half),
            ),
        }
    }
}
struct PassengerWorld {
    bounds: Aabb,
    vehicle: Option<BoatVehicle>,
}
impl FluidBoxWorld for PassengerWorld {
    type Error = std::convert::Infallible;
    type Vehicle = BoatVehicle;
    fn bounding_box(&self) -> Aabb {
        self.bounds
    }
    fn vehicle(&mut self) -> Result<Option<BoatVehicle>, Self::Error> {
        Ok(self.vehicle)
    }
    fn modify_passenger_box(
        &mut self,
        vehicle: BoatVehicle,
        bounds: Aabb,
    ) -> Result<Option<Aabb>, Self::Error> {
        boat_passenger_box(&mut BoatAdapter(vehicle), bounds)
    }
}
struct BoatAdapter(BoatVehicle);
impl BoatFluidBoxWorld for BoatAdapter {
    type Error = std::convert::Infallible;
    fn is_under_water(&mut self) -> Result<bool, Self::Error> {
        Ok(self.0.under_water)
    }
    fn boat_bounds(&self) -> Aabb {
        self.0.bounds
    }
}
/// The one fluid-interaction box for an entity: its bounds deflated by
/// 0.001, trimmed to above the boat's top when riding a floating boat,
/// absent when the boat top reaches the passenger's top. This is the
/// single owner; callers must not open-code the deflate or the trim.
/// Non-finite passenger bounds are absent too, on every path: the
/// floating-boat trim already refuses a NaN top rather than leak a
/// NaN box the live scans treat as empty, and the
/// no-vehicle/submerged paths must not leak one either. Infinity is
/// worse than NaN there: the live scans iterate
/// `lo.floor() as i32 ..= hi.ceil() as i32 - 1`, so an infinite
/// bound saturates to `i32::MAX` and the scan effectively never
/// ends. A real entity box is always finite, so absent is the only
/// safe output for a non-finite one. The same applies to a
/// finite box spanning more than 64 blocks on an axis: no
/// vanilla entity is that large (the widest, the ender dragon,
/// is 16; an area-effect cloud's diameter caps at 64), yet the
/// live scans iterate every cell the box overlaps, so a corrupt
/// or runaway-scaled span of e.g. +/-1e6 would hang the tick
/// exactly as an infinite bound did. Absent, on every path.
/// One more absence, boat passengers only: a returned box whose
/// max on some axis is at or below `i32::MIN`. The boat-passenger
/// scan (`player::tick_survival`, the only `Some(vehicle)` caller)
/// iterates `lo.floor() as i32 ..= hi.ceil() as i32 - 1` with a
/// plain subtraction, so a max at or below `i32::MIN` saturates
/// the cast to `i32::MIN` and the `- 1` overflows -- a panic in
/// debug, a wrap to `i32::MAX` and a world-wide scan in release.
/// The non-boat scans saturate instead (`entity_fluid`'s
/// `saturating_sub`, the fox item scan's float-domain `- 1.0`)
/// and deliberately still read the saturated cell, so the
/// `None`-vehicle box is returned unchanged there.
pub fn passenger_interaction_box(bounds: Aabb, vehicle: Option<BoatVehicle>) -> Option<Aabb> {
    let (min, max) = (bounds.min_position(), bounds.max_position());
    // One span check per axis subsumes the finite check: `Aabb`
    // sorts each axis (or both ends are NaN), so a non-finite bound
    // makes its span NaN (same-sign infinities, any NaN) or +inf
    // (one infinite end, or finite ends so far apart the span
    // overflows), and `!(span <= 64.0)` rejects NaN, +inf, and
    // over-wide alike. That drops six `is_finite` checks from this
    // per-entity tick path with identical output.
    if !(max.x - min.x <= 64.0) || !(max.y - min.y <= 64.0) || !(max.z - min.z <= 64.0) {
        return None;
    }
    let boat_passenger = vehicle.is_some();
    let box_ = match interaction_box(&mut PassengerWorld { bounds, vehicle }) {
        Ok(box_) => box_,
        Err(never) => match never {},
    };
    if boat_passenger {
        if let Some(b) = box_ {
            let hi = b.max_position();
            let floor = f64::from(i32::MIN);
            if hi.x <= floor || hi.y <= floor || hi.z <= floor {
                return None;
            }
        }
    }
    box_
}
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if b.is_nan() {
        b
    } else if a == 0.0 && b == 0.0 {
        f64::from_bits(a.to_bits() & b.to_bits())
    } else {
        a.max(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Boat {
        under_water: bool,
        bounds: Aabb,
    }
    impl BoatFluidBoxWorld for Boat {
        type Error = std::convert::Infallible;
        fn is_under_water(&mut self) -> Result<bool, Self::Error> {
            Ok(self.under_water)
        }
        fn boat_bounds(&self) -> Aabb {
            self.bounds
        }
    }

    fn boxed(min_y: f64, max_y: f64) -> Aabb {
        Aabb::new(Vec3::new(-0.3, min_y, -0.3), Vec3::new(0.3, max_y, 0.3))
    }

    /// A submerged boat leaves the passenger's box alone.
    #[test]
    fn a_submerged_boat_keeps_the_passenger_box() {
        let passenger = boxed(0.0, 1.8);
        let mut boat = Boat {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        assert_eq!(
            boat_passenger_box(&mut boat, passenger),
            Ok(Some(passenger))
        );
    }

    /// A boat reaching the passenger's top leaves no fluid interaction at all.
    #[test]
    fn a_boat_reaching_the_passenger_top_removes_the_box() {
        let passenger = boxed(0.0, 1.8);
        for top in [1.8, 2.0] {
            let mut boat = Boat {
                under_water: false,
                bounds: boxed(0.0, top),
            };
            assert_eq!(boat_passenger_box(&mut boat, passenger), Ok(None));
        }
    }

    /// Otherwise only the part above the boat's top interacts with fluid.
    #[test]
    fn a_floating_boat_trims_the_passenger_box_to_its_top() {
        let mut boat = Boat {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        assert_eq!(
            boat_passenger_box(&mut boat, boxed(0.0, 1.8)),
            Ok(Some(boxed(0.6, 1.8)))
        );
        // A boat entirely below the passenger raises nothing.
        let mut low = Boat {
            under_water: false,
            bounds: boxed(-2.0, -1.0),
        };
        assert_eq!(
            boat_passenger_box(&mut low, boxed(0.0, 1.8)),
            Ok(Some(boxed(0.0, 1.8)))
        );
    }

    /// The concrete entry point: no vehicle deflates by 0.001, a
    /// floating boat trims to its top, a submerged boat does not, and
    /// a boat reaching the passenger's top removes the box.
    #[test]
    fn passenger_interaction_box_dispatches_on_the_vehicle() {
        let passenger = boxed(0.0, 1.8);
        let deflated = passenger.deflate(Vec3::new(0.001, 0.001, 0.001));
        assert_eq!(passenger_interaction_box(passenger, None), Some(deflated));
        let floating = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        let mut trimmed_min = deflated.min_position();
        trimmed_min.y = 0.6;
        assert_eq!(
            passenger_interaction_box(passenger, Some(floating)),
            Some(Aabb::new(trimmed_min, deflated.max_position()))
        );
        let submerged = BoatVehicle {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        assert_eq!(
            passenger_interaction_box(passenger, Some(submerged)),
            Some(deflated)
        );
        let tall = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 1.8),
        };
        assert_eq!(passenger_interaction_box(passenger, Some(tall)), None);
        // A NaN boat top yields no box, never a NaN-min box.
        let nan_top = BoatVehicle {
            under_water: false,
            bounds: Aabb::new(
                Vec3::new(-0.3, 0.0, -0.3),
                Vec3::new(0.3, f64::NAN, 0.3),
            ),
        };
        assert_eq!(passenger_interaction_box(passenger, Some(nan_top)), None);
        // NaN passenger bounds are absent on every path, never a
        // leaked NaN box: no vehicle, submerged, and floating alike.
        for nan_passenger in [
            Aabb::new(
                Vec3::new(f64::NAN, 0.0, -0.3),
                Vec3::new(0.3, 1.8, 0.3),
            ),
            boxed(f64::NAN, 1.8),
            Aabb::new(
                Vec3::new(-0.3, 0.0, -0.3),
                Vec3::new(0.3, 1.8, f64::NAN),
            ),
        ] {
            assert_eq!(passenger_interaction_box(nan_passenger, None), None);
            assert_eq!(
                passenger_interaction_box(nan_passenger, Some(submerged)),
                None
            );
            assert_eq!(
                passenger_interaction_box(nan_passenger, Some(floating)),
                None
            );
        }
    }

    /// Infinite passenger bounds are absent on every path, never a
    /// leaked infinite box: the live scans iterate the box's cell
    /// range, and an infinite bound saturates that range to
    /// `i32::MAX`, hanging the tick.
    #[test]
    fn infinite_passenger_bounds_yield_no_box() {
        let submerged = BoatVehicle {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        let floating = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        for infinite_passenger in [
            boxed(0.0, f64::INFINITY),
            boxed(f64::NEG_INFINITY, 1.8),
            Aabb::new(
                Vec3::new(f64::NEG_INFINITY, 0.0, -0.3),
                Vec3::new(0.3, 1.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(-0.3, 0.0, -0.3),
                Vec3::new(0.3, 1.8, f64::INFINITY),
            ),
        ] {
            assert_eq!(passenger_interaction_box(infinite_passenger, None), None);
            assert_eq!(
                passenger_interaction_box(infinite_passenger, Some(submerged)),
                None
            );
            assert_eq!(
                passenger_interaction_box(infinite_passenger, Some(floating)),
                None
            );
        }
    }

    /// Same-sign infinite bounds on an axis are absent too: their
    /// span is NaN (`inf - inf`), not over-wide, so a span check
    /// written as `span > 64.0` alone would leak them and the live
    /// scans would saturate that axis to `i32::MAX`. Finite ends
    /// far enough apart for the span itself to overflow to +inf
    /// are absent on the same check.
    #[test]
    fn same_sign_infinite_passenger_bounds_yield_no_box() {
        let submerged = BoatVehicle {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        let floating = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        for corrupt in [
            boxed(f64::INFINITY, f64::INFINITY),
            boxed(f64::NEG_INFINITY, f64::NEG_INFINITY),
            Aabb::new(
                Vec3::new(f64::INFINITY, 0.0, -0.3),
                Vec3::new(f64::INFINITY, 1.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(-0.3, 0.0, f64::NEG_INFINITY),
                Vec3::new(0.3, 1.8, f64::NEG_INFINITY),
            ),
            Aabb::new(
                Vec3::new(-1.0e308, 0.0, -0.3),
                Vec3::new(1.0e308, 1.8, 0.3),
            ),
        ] {
            assert_eq!(passenger_interaction_box(corrupt, None), None);
            assert_eq!(passenger_interaction_box(corrupt, Some(submerged)), None);
            assert_eq!(passenger_interaction_box(corrupt, Some(floating)), None);
        }
    }

    /// A floating boat with a non-finite top is corrupt on either
    /// sign: NaN and +inf already yield no box, and -inf must not
    /// silently disable the trim and leak the full passenger box,
    /// counting fluid under the hull as body fluid again. A
    /// submerged boat never reads its top, so it keeps the box.
    #[test]
    fn non_finite_boat_top_yields_no_box_on_either_sign() {
        let passenger = boxed(0.0, 1.8);
        for top in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            let floating = BoatVehicle {
                under_water: false,
                bounds: Aabb::new(
                    Vec3::new(-0.3, top, -0.3),
                    Vec3::new(0.3, top, 0.3),
                ),
            };
            assert_eq!(passenger_interaction_box(passenger, Some(floating)), None);
        }
        // Same through the hull constructor: a corrupt -inf hull.
        let corrupt = BoatVehicle::from_hull(
            Vec3::new(0.0, f64::NEG_INFINITY, 0.0),
            1.375,
            0.5625,
            false,
        );
        assert_eq!(passenger_interaction_box(passenger, Some(corrupt)), None);
        let submerged = BoatVehicle {
            under_water: true,
            bounds: Aabb::new(
                Vec3::new(-0.3, f64::NEG_INFINITY, -0.3),
                Vec3::new(0.3, f64::NEG_INFINITY, 0.3),
            ),
        };
        assert_eq!(
            passenger_interaction_box(passenger, Some(submerged)),
            Some(passenger.deflate(Vec3::new(0.001, 0.001, 0.001)))
        );
    }

    /// Finite bounds spanning more than 64 blocks on an axis are
    /// absent on every path: the live scans iterate every cell
    /// the box overlaps, so a corrupt +/-1e6 span hangs the tick
    /// just as an infinite bound did. A span of exactly 64 (an
    /// area-effect cloud's maximum diameter) still interacts.
    #[test]
    fn huge_finite_passenger_bounds_yield_no_box() {
        let submerged = BoatVehicle {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        let floating = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        for huge in [
            Aabb::new(
                Vec3::new(-1.0e6, 0.0, -0.3),
                Vec3::new(1.0e6, 1.8, 0.3),
            ),
            boxed(0.0, 64.5),
            Aabb::new(
                Vec3::new(-0.3, 0.0, -32.5),
                Vec3::new(0.3, 1.8, 32.5),
            ),
        ] {
            assert_eq!(passenger_interaction_box(huge, None), None);
            assert_eq!(passenger_interaction_box(huge, Some(submerged)), None);
            assert_eq!(passenger_interaction_box(huge, Some(floating)), None);
        }
        let widest_vanilla = Aabb::new(
            Vec3::new(-32.0, 0.0, -32.0),
            Vec3::new(32.0, 64.0, 32.0),
        );
        assert_eq!(
            passenger_interaction_box(widest_vanilla, None),
            Some(widest_vanilla.deflate(Vec3::new(0.001, 0.001, 0.001)))
        );
    }

    /// The hull constructor centres the width on the position and
    /// stacks the height on it, so the trim reads the real hull top.
    #[test]
    fn boat_vehicle_from_hull_builds_the_live_bounds() {
        let boat = BoatVehicle::from_hull(Vec3::new(10.0, 64.0, -3.0), 1.375, 0.5625, false);
        assert!(!boat.under_water);
        assert_eq!(
            boat.bounds,
            Aabb::new(
                Vec3::new(10.0 - 0.6875, 64.0, -3.0 - 0.6875),
                Vec3::new(10.0 + 0.6875, 64.5625, -3.0 + 0.6875),
            )
        );
        // A passenger seated in the hull trims to the hull top.
        let passenger = Aabb::new(
            Vec3::new(9.7, 64.1875, -3.3),
            Vec3::new(10.3, 65.9875, -2.7),
        );
        let trimmed = passenger_interaction_box(passenger, Some(boat)).unwrap();
        assert_eq!(trimmed.min_position().y, 64.5625);
        assert_eq!(trimmed.max_position().y, 65.9875 - 0.001);
    }

    /// A boat passenger whose returned box max sits at or below
    /// `i32::MIN` on an axis is absent: the boat-passenger scan
    /// computes `hi.ceil() as i32 - 1` with a plain subtraction,
    /// which overflows on the saturated `i32::MIN` cast (panic in
    /// debug, wrap to a world-wide range in release). The same
    /// box without a vehicle still returns, because the non-boat
    /// scans saturate and read the saturated cell on purpose.
    #[test]
    fn boat_passenger_box_at_or_below_i32_min_yield_no_box() {
        let floor = f64::from(i32::MIN);
        let floating = BoatVehicle {
            under_water: false,
            bounds: boxed(0.0, 0.6),
        };
        let submerged = BoatVehicle {
            under_water: true,
            bounds: boxed(0.0, 0.6),
        };
        for below in [
            // Entirely below i32::MIN on x, then on z.
            Aabb::new(
                Vec3::new(floor - 10.0, 0.0, -0.3),
                Vec3::new(floor - 9.0, 1.8, 0.3),
            ),
            Aabb::new(
                Vec3::new(-0.3, 0.0, floor - 10.0),
                Vec3::new(0.3, 1.8, floor - 9.0),
            ),
            // Straddling in the raw bounds, but the 0.001 deflate
            // pulls the returned max below i32::MIN.
            Aabb::new(
                Vec3::new(floor - 0.5, 0.0, -0.3),
                Vec3::new(floor + 0.0005, 1.8, 0.3),
            ),
        ] {
            assert_eq!(passenger_interaction_box(below, Some(floating)), None);
            assert_eq!(passenger_interaction_box(below, Some(submerged)), None);
            assert_eq!(
                passenger_interaction_box(below, None),
                Some(below.deflate(Vec3::new(0.001, 0.001, 0.001)))
            );
        }
        // Below i32::MIN on y: a floating boat's top already
        // removes the box, so the submerged path is the one the
        // guard has to catch.
        let below_y = Aabb::new(
            Vec3::new(-0.3, floor - 10.0, -0.3),
            Vec3::new(0.3, floor - 8.2, 0.3),
        );
        assert_eq!(passenger_interaction_box(below_y, Some(submerged)), None);
        assert_eq!(
            passenger_interaction_box(below_y, None),
            Some(below_y.deflate(Vec3::new(0.001, 0.001, 0.001)))
        );
        // Just clear of the floor after deflate: the scan's
        // `ceil - 1` lands on i32::MIN itself, no overflow, so
        // the boat passenger keeps the trimmed box.
        let clear = Aabb::new(
            Vec3::new(floor - 0.5, 0.0, -0.3),
            Vec3::new(floor + 0.002, 1.8, 0.3),
        );
        let kept = passenger_interaction_box(clear, Some(floating)).unwrap();
        assert!(kept.max_position().x > floor);
        assert_eq!(kept.min_position().y, 0.6);
    }
}
