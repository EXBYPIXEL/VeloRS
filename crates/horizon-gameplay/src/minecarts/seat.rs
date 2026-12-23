//! `AbstractMinecart`'s rider seat and the side it sets a rider down on:
//! `getPassengerAttachmentPoint` and `getDismountLocationForPassenger`.
#[cfg(test)]
use horizon_client::mobs::Species;

/// AbstractMinecart passenger attachment Y (EntityAttachments).
/// Demoted with `SEAT`: the Bedrock seat offset is local (0.35).
#[cfg(test)]
pub const PASSENGER_Y: f64 = 0.1875;

/// `AbstractMinecart.getPassengerAttachmentPoint`: a villager and a wandering
/// trader get `LOWERED_PASSENGER_ATTACHMENT`, the cart's own y.
#[cfg(test)]
pub(crate) fn cart_attachment(s: Species) -> f64 {
    match s {
        Species::Villager | Species::WanderingTrader => 0.0,
        _ => PASSENGER_Y,
    }
}

/// `Entity.positionRider`'s offset on an `AbstractMinecart`: the cart's
/// passenger attachment less the rider's own `vehicle_attachment` (the cart's
/// box is 0.98 wide).
#[cfg(test)]
pub fn cart_seat_offset(s: Species, vehicle_attachment: f64) -> f64 {
    cart_attachment(s) - vehicle_attachment
}

/// `AbstractMinecart.getMotionDirection` as a `from2DDataValue` value (south,
/// west, north, east): `OldMinecartBehavior` turns the cart's facing clockwise,
/// and the opposite facing's clockwise when the cart is flipped; the
/// experiment keeps the facing itself (`MinecartBehavior`).
#[cfg(test)]
pub fn cart_motion_face(yaw: f32, flipped: bool, improvements: bool) -> i32 {
    // `from2DDataValue` only accepts 0..=3, so wrap both the yaw-derived
    // facing (e.g. -90 degrees is east, 360 degrees is south) and the
    // clockwise turn (east turned clockwise is south again).
    let facing = ((f64::from(yaw) / 90.0 + 0.5).floor() as i32) & 3;
    if improvements {
        facing
    } else {
        (facing + if flipped { 3 } else { 1 }) & 3
    }
}

/// `DismountHelper.offsetsForDirection` for a `from2DDataValue` face: right,
/// left, back right, back left, forward right, forward left, back, forward.
#[cfg(test)]
pub fn dismount_offsets(face: i32) -> [(i32, i32); 8] {
    let (fx, fz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][(face & 3) as usize];
    // `right` is `Direction.getClockWise`.
    let (rx, rz) = (-fz, fx);
    [
        (rx, rz),
        (-rx, -rz),
        (rx - fx, rz - fz),
        (-rx - fx, -rz - fz),
        (fx + rx, fz + rz),
        (fx - rx, fz - rz),
        (-fx, -fz),
        (fx, fz),
    ]
}

#[cfg(test)]
mod tests {
    use super::cart_motion_face;

    #[test]
    fn motion_face_wraps_into_from2d_data_value_range() {
        // East (270 degrees) turned clockwise is south, not data value 4.
        assert_eq!(cart_motion_face(270.0, false, false), 0);
        // Negative and full-turn yaws name the same facings as their
        // positive equivalents: -90 degrees is east, -180 north, 360 south.
        assert_eq!(cart_motion_face(-90.0, false, true), 3);
        assert_eq!(cart_motion_face(-180.0, false, true), 2);
        assert_eq!(cart_motion_face(360.0, false, true), 0);
        // Flipped north: the opposite facing (south) turned clockwise is west.
        assert_eq!(cart_motion_face(-180.0, true, false), 1);
        // In-range behaviour is unchanged: south turned clockwise is west.
        assert_eq!(cart_motion_face(0.0, false, false), 1);
    }
}
