//! Server-authoritative movement validation (anti-cheat hooks).
//!
//! Approach follows PocketMine's movement checks and the Bedrock
//! server-authoritative-movement model: the server integrates the player's
//! expected motion and compares the client's claimed position against a
//! tolerance envelope. A claim beyond tolerance is *corrected* (snapped back)
//! rather than trusted, and reach is validated against the attacker↔target
//! distance. Thresholds come from the `[anticheat]` config.

use velors_entity::Position;

/// The action to take on a movement claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementVerdict {
    /// The move is within tolerance; accept the client position.
    Accept,
    /// The move is too large; snap the player back to the last valid position.
    Correct,
}

/// Movement-validation thresholds (from `[anticheat]`).
#[derive(Debug, Clone, Copy)]
pub struct MovementLimits {
    /// Multiplier over the base per-tick move distance before correcting.
    pub speed_tolerance: f64,
    /// Base horizontal blocks/tick a player may move (sprint-jump headroom).
    pub base_speed: f64,
    /// Extra vertical headroom per tick (jumps, elytra bursts).
    pub vertical_tolerance: f64,
}

impl Default for MovementLimits {
    fn default() -> Self {
        Self {
            // A sprinting player moves ~0.28 blk/tick; base 0.5 with the
            // config's 1.2 tolerance leaves headroom for jumps/knockback.
            speed_tolerance: 1.2,
            base_speed: 0.5,
            vertical_tolerance: 1.0,
        }
    }
}

/// Validates a claimed move from `from` to `to` over one tick.
///
/// Horizontal distance is checked against `base_speed * speed_tolerance`;
/// vertical delta against a generous envelope (gravity/jumps make Y noisy).
/// Flying players get unbounded vertical movement when `allow_flight` is set.
pub fn validate_move(
    from: Position,
    to: Position,
    limits: &MovementLimits,
    allow_flight: bool,
) -> MovementVerdict {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    let horizontal_sq = dx * dx + dz * dz;
    let max_horizontal = limits.base_speed * limits.speed_tolerance;
    if horizontal_sq > max_horizontal * max_horizontal {
        return MovementVerdict::Correct;
    }
    if !allow_flight {
        let dy = to.y - from.y;
        // Upward moves are bounded (jump ≈ 0.42 + tolerance); downward is only
        // bounded loosely since free-fall accelerates.
        if dy > limits.vertical_tolerance || dy < -limits.vertical_tolerance * 4.0 {
            return MovementVerdict::Correct;
        }
    }
    MovementVerdict::Accept
}

/// Whether an attacker at `attacker` can legitimately hit a target box whose
/// nearest point is `target` distance-wise: the straight-line distance must be
/// within `reach` blocks (creative gets a larger reach passed by the caller).
pub fn within_reach(attacker: Position, target: Position, reach: f64) -> bool {
    attacker.distance_sq(&target) <= reach * reach
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: f64, y: f64, z: f64) -> Position {
        Position::new(x, y, z)
    }

    #[test]
    fn normal_walking_is_accepted() {
        let limits = MovementLimits::default();
        let verdict = validate_move(pos(0.0, 64.0, 0.0), pos(0.25, 64.0, 0.0), &limits, false);
        assert_eq!(verdict, MovementVerdict::Accept);
    }

    #[test]
    fn a_speed_hack_teleport_is_corrected() {
        let limits = MovementLimits::default();
        let verdict = validate_move(pos(0.0, 64.0, 0.0), pos(5.0, 64.0, 5.0), &limits, false);
        assert_eq!(verdict, MovementVerdict::Correct);
    }

    #[test]
    fn a_jump_is_within_vertical_tolerance() {
        let limits = MovementLimits::default();
        let verdict = validate_move(pos(0.0, 64.0, 0.0), pos(0.1, 64.42, 0.0), &limits, false);
        assert_eq!(verdict, MovementVerdict::Accept);
    }

    #[test]
    fn flying_players_bypass_the_vertical_check() {
        let limits = MovementLimits::default();
        // Big vertical rise, small horizontal — corrected on foot, fine flying.
        assert_eq!(
            validate_move(pos(0.0, 64.0, 0.0), pos(0.1, 70.0, 0.0), &limits, false),
            MovementVerdict::Correct
        );
        assert_eq!(
            validate_move(pos(0.0, 64.0, 0.0), pos(0.1, 70.0, 0.0), &limits, true),
            MovementVerdict::Accept
        );
    }

    #[test]
    fn reach_is_bounded() {
        assert!(within_reach(pos(0.0, 64.0, 0.0), pos(3.0, 64.0, 0.0), 3.1));
        assert!(!within_reach(pos(0.0, 64.0, 0.0), pos(4.0, 64.0, 0.0), 3.1));
    }
}
