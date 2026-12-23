//! Shim: the one menu constant gameplay names (upstream
//! `horizon-client/src/lan/menu.rs`). See PROVENANCE.md.

/// The y of a vehicle menu's backing key, far below the world.
///
/// Gameplay keys a vehicle container by splitting the vehicle's
/// runtime id across x/z at this y (`minecarts::cart_container_key`),
/// and recognises such a key by y alone (`cart_id_from_key`, the
/// container store's alias exemption). The value is therefore
/// load-bearing twice over: it must stay below every real block
/// cell, or a real container at that y would be misread as a
/// vehicle key (and a vehicle's contents would alias that cell);
/// and it must not change at all, because container keys are
/// persisted with their y, so a new value would orphan every
/// saved vehicle container under the old one.
pub const VEHICLE_KEY_Y: i32 = -100_000;

// The lowest y any level in this crate can name is -2032
// (`chunk::ColumnLayout::new` rejects a lower `min_y`, and
// `of_level` clamps to it; vanilla bottoms at -64). Pin the
// sentinel strictly below that floor at compile time so an edit
// cannot drift it into buildable space and silently alias a real
// block cell.
const _: () = assert!(VEHICLE_KEY_Y < -2032);

#[cfg(test)]
mod tests {
    use super::VEHICLE_KEY_Y;
    use crate::chunk::ColumnLayout;

    #[test]
    fn vehicle_key_y_is_below_every_legal_level_and_never_drifts() {
        // Below the deepest column this crate can construct, even
        // for an extreme requested level, and below vanilla.
        let deepest = ColumnLayout::of_level(i32::MIN, 16);
        assert_eq!(deepest.min_y(), -2032);
        assert!(VEHICLE_KEY_Y < deepest.min_y());
        assert!(VEHICLE_KEY_Y < ColumnLayout::VANILLA.min_y());
        // Exact value pinned: persisted vehicle-container keys
        // carry this y, so changing it orphans saved contents.
        assert_eq!(VEHICLE_KEY_Y, -100_000);
    }
}
