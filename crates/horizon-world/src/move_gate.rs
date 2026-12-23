//! The gate one physical entity move goes through (arismoko/horizon#2414): what the move's
//! cause is and what the `entity_move` decision turned out to be, so the game
//! layer decides once and the kind's physics runs with the answer.
//!
//! The gate is plain data: it takes no borrow, allocates nothing and scans no
//! mod, so a move with no listener costs one branch.
//!
//! Live state in this tree (not upstream's PR 1b design): there is no mod
//! listener, so nothing fires an `entity_move` hook and `decide`/`skip`/
//! `overridden`/`cause`/`requested`/`skipped` have no production caller yet
//! (unit tests only). What is live is `arm` + `delta`: `src/player.rs` arms
//! a gate directly for the Bedrock player move and resolves collision with
//! `delta()`, and the client's `move_gate::armed` does the same for the
//! firework free-flight path in horizon-gameplay (the TNT use is
//! `#[cfg(test)]`-only). `living_air`/`living_fluid` only pass the gate type
//! through to `move_self`. With no listener the decision is always the
//! requested movement unchanged — upstream's no-listener answer.
use crate::entity_move::MoverType;
use horizon_core::geometry::Vec3;

/// What a gate decided for one `Entity.move` invocation.
#[derive(Clone, Copy, Debug)]
enum MoveDecision {
    /// Not armed yet: no cause, no requested movement, no decision. The
    /// kind's physics must not run (a pending gate is not a zero move), and
    /// a stale `decide`/`skip` against it changes nothing — only `arm`
    /// starts an invocation.
    Pending,
    /// Run the kind's physics with this movement.
    Run(Vec3),
    /// Skip the invocation: no position, velocity, collision-flag or fall
    /// change, and no displacement notice.
    Skip,
}

/// One physical `Entity.move` invocation (arismoko/horizon#2414): the mover's cause, the
/// movement it asked for, and the decision taken. Created pending, armed at
/// the move moment by the client's `move_gate::arm`, and then handed to the
/// kind's physics, which resolves its collision through the same client
/// module.
#[derive(Clone, Copy, Debug)]
pub struct MoveGate {
    // `None` until armed: a pending gate has no cause, and must not
    // fabricate `SelfMovement` for one — that is indistinguishable from
    // a real armed SELF move, so a caller reading the cause before
    // `skipped()` would treat a never-armed gate as a self move that
    // was asked for. `requested` needs no `Option` of its own: the
    // `Pending` decision already says nothing was requested yet (and
    // `requested()` maps it back to `None`), so storing the plain
    // `Vec3` drops the tag-plus-padding an `Option<Vec3>` carried on
    // every per-move copy of the gate (72 -> 64 bytes). Its value
    // while pending is never read.
    cause: Option<MoverType>,
    requested: Vec3,
    decision: MoveDecision,
}

impl MoveGate {
    /// A pending gate: no cause, no decision. The mover that receives it arms
    /// it at its move moment.
    #[inline]
    pub const fn new() -> Self {
        Self {
            cause: None,
            requested: Vec3::ZERO,
            decision: MoveDecision::Pending,
        }
    }

    /// Arm the gate for one move invocation: this cause asked for this
    /// movement. Upstream's client `move_gate::arm` is the one door that
    /// calls this and fires the `entity_move` hook first; in this tree the
    /// Bedrock player path (`src/player.rs`) also arms directly, and no
    /// hook fires yet (see module header).
    pub fn arm(&mut self, cause: MoverType, movement: Vec3) {
        self.cause = Some(cause);
        self.requested = movement;
        // A non-finite requested movement must not run: `decide` already
        // refuses a non-finite listener replacement whole, but the armed
        // movement is what the live player/firework paths hand straight to
        // collision via `delta()`, so a NaN/±∞ axis here would poison the
        // entity's position and velocity permanently. Skip the invocation
        // whole (the request stays recorded, so `overridden` still owes a
        // correction); a finite movement is armed unchanged however large,
        // since the ±64 bound applies to listener replacements only.
        // Direct short-circuit checks: no array/iterator to build on the
        // per-move hot path, and a bad first axis skips the rest.
        let finite =
            movement.x.is_finite() && movement.y.is_finite() && movement.z.is_finite();
        self.decision = if finite {
            MoveDecision::Run(movement)
        } else {
            MoveDecision::Skip
        };
    }

    /// Decide the invocation runs with this movement instead of the armed
    /// one: a listener's replacement (PR 1b). The request it overrides stays
    /// what [`Self::overridden`] measures against.
    pub fn decide(&mut self, movement: Vec3) {
        // Only an armed, not-yet-cancelled invocation can be replaced: a
        // decision against a pending gate is stale (nothing was asked
        // for), and a cancel is terminal for the invocation — a later
        // replacement must not resurrect a move the listener cancelled.
        // Re-arming is the one way to start the next invocation.
        if !matches!(self.decision, MoveDecision::Run(_)) {
            return;
        }
        // Horizon's listener-result validation (documented at the client's
        // `arm` door): a replacement outside ±64 blocks per axis, or not
        // finite, is refused whole — the standing decision is left
        // untouched, which on a first decide is the requested movement and
        // after a valid replacement is that replacement, not a reset to
        // the request.
        // `abs() <= 64.0` alone already refuses NaN (comparison is false)
        // and ±∞ (abs is ∞), so a separate `is_finite` per axis would be
        // redundant work; direct `&&` also short-circuits on the first
        // bad axis instead of walking an array iterator.
        let valid = movement.x.abs() <= 64.0
            && movement.y.abs() <= 64.0
            && movement.z.abs() <= 64.0;
        if valid {
            self.decision = MoveDecision::Run(movement);
        }
    }

    /// The movement the gate was armed with, before any listener
    /// decision: `None` while pending, when nothing was requested yet
    /// (an armed zero move is `Some(Vec3::ZERO)`, not `None`).
    #[inline]
    pub fn requested(&self) -> Option<Vec3> {
        match self.decision {
            MoveDecision::Pending => None,
            MoveDecision::Run(_) | MoveDecision::Skip => Some(self.requested),
        }
    }

    /// Whether a listener's decision is not what the move asked for: a
    /// cancel, or a replacement with a different movement. The game layer
    /// reads this flag instead of comparing deltas — the ruling's «a cancel
    /// or a replacement sends a correction» (arismoko/horizon#2414) holds however small the
    /// move, so the sites that send corrections key on it, not on distance.
    #[inline]
    pub fn overridden(&self) -> bool {
        match self.decision {
            // Nothing was requested, so nothing was overridden and no
            // correction is owed.
            MoveDecision::Pending => false,
            // Numeric per-axis compare, not `Vec3` equality: `Vec3`'s
            // `PartialEq` is bit-canonical, so it calls `-0.0` different
            // from `0.0`, but a listener flipping only a zero's sign has
            // not changed the movement and owes no correction. (A `Run`
            // decision is only armed/decided finite, so no NaN axis can
            // hide behind `!=` here.)
            MoveDecision::Run(delta) => {
                delta.x != self.requested.x
                    || delta.y != self.requested.y
                    || delta.z != self.requested.z
            }
            MoveDecision::Skip => true,
        }
    }

    /// The cause the gate was armed with: `None` while pending, when no
    /// mover has asked for anything yet.
    #[inline]
    pub fn cause(&self) -> Option<MoverType> {
        self.cause
    }

    /// The movement the decision runs with: the armed movement, or what a
    /// listener replaced it with (PR 1b).
    #[inline]
    pub fn delta(&self) -> Vec3 {
        match self.decision {
            MoveDecision::Pending | MoveDecision::Skip => Vec3::ZERO,
            MoveDecision::Run(delta) => delta,
        }
    }

    /// Whether the invocation must not run: cancelled, or never armed.
    /// The kind's physics checks this before touching position, velocity,
    /// collision flags or fall distance.
    #[inline]
    pub fn skipped(&self) -> bool {
        matches!(self.decision, MoveDecision::Pending | MoveDecision::Skip)
    }

    /// Skip the invocation (PR 1b: a listener's cancel, or a stale decision).
    /// A pending gate has no invocation to cancel, so it stays pending and
    /// owes no correction.
    pub fn skip(&mut self) {
        if matches!(self.decision, MoveDecision::Run(_)) {
            self.decision = MoveDecision::Skip;
        }
    }
}

impl Default for MoveGate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armed_gate_runs_requested_movement() {
        let mut gate = MoveGate::new();
        let movement = Vec3::new(0.25, -0.5, 1.0);
        gate.arm(MoverType::SelfMovement, movement);
        assert_eq!(gate.cause(), Some(MoverType::SelfMovement));
        assert_eq!(gate.requested(), Some(movement));
        assert_eq!(gate.delta(), movement);
        assert!(!gate.overridden());
        assert!(!gate.skipped());
    }

    #[test]
    fn valid_replacement_overrides_and_skip_zeroes_delta() {
        let mut gate = MoveGate::new();
        gate.arm(MoverType::Piston, Vec3::new(1.0, 0.0, 0.0));
        gate.decide(Vec3::new(64.0, -64.0, 0.5));
        assert_eq!(gate.delta(), Vec3::new(64.0, -64.0, 0.5));
        assert!(gate.overridden());
        gate.skip();
        assert!(gate.skipped());
        assert!(gate.overridden());
        assert_eq!(gate.delta(), Vec3::ZERO);
    }

    #[test]
    fn pending_gate_is_not_a_zero_move() {
        let mut gate = MoveGate::new();
        // Never armed: physics must not run, and no correction is owed.
        // It also has no cause and no requested movement: reporting a
        // fabricated SELF cause / ZERO request would be
        // indistinguishable from a real armed SELF zero move.
        assert!(gate.skipped());
        assert!(!gate.overridden());
        assert_eq!(gate.delta(), Vec3::ZERO);
        assert_eq!(gate.cause(), None);
        assert_eq!(gate.requested(), None);
        // Stale decisions against a pending gate fabricate no invocation,
        // and no cause/request either.
        gate.decide(Vec3::new(1.0, 0.0, 0.0));
        gate.skip();
        assert!(gate.skipped());
        assert!(!gate.overridden());
        assert_eq!(gate.delta(), Vec3::ZERO);
        assert_eq!(gate.cause(), None);
        assert_eq!(gate.requested(), None);
        // Arming afterwards starts the invocation normally.
        gate.arm(MoverType::Player, Vec3::new(0.0, -0.5, 0.0));
        assert!(!gate.skipped());
        assert_eq!(gate.delta(), Vec3::new(0.0, -0.5, 0.0));
        assert_eq!(gate.cause(), Some(MoverType::Player));
        assert_eq!(gate.requested(), Some(Vec3::new(0.0, -0.5, 0.0)));
        // An armed SELF zero move is a real request, distinct from the
        // pending gate above even though both deltas are ZERO.
        let mut zero = MoveGate::new();
        zero.arm(MoverType::SelfMovement, Vec3::ZERO);
        assert!(!zero.skipped());
        assert_eq!(zero.cause(), Some(MoverType::SelfMovement));
        assert_eq!(zero.requested(), Some(Vec3::ZERO));
    }

    #[test]
    fn cancel_is_terminal_until_rearmed() {
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, Vec3::new(1.0, 0.0, 0.0));
        gate.skip();
        // A replacement after the cancel must not resurrect the move.
        gate.decide(Vec3::new(2.0, 0.0, 0.0));
        assert!(gate.skipped());
        assert!(gate.overridden());
        assert_eq!(gate.delta(), Vec3::ZERO);
        // Re-arming is the next invocation and clears the cancel.
        gate.arm(MoverType::SelfMovement, Vec3::new(0.5, 0.0, 0.0));
        assert!(!gate.skipped());
        assert!(!gate.overridden());
        assert_eq!(gate.delta(), Vec3::new(0.5, 0.0, 0.0));
    }

    #[test]
    fn invalid_replacement_is_refused_whole() {
        let requested = Vec3::new(0.1, -0.2, 0.3);
        for bad in [
            Vec3::new(64.000_001, 0.0, 0.0),
            Vec3::new(0.0, f64::NAN, 0.0),
            Vec3::new(0.0, 0.0, f64::INFINITY),
        ] {
            let mut gate = MoveGate::new();
            gate.arm(MoverType::SelfMovement, requested);
            gate.decide(bad);
            assert_eq!(gate.delta(), requested);
            assert!(!gate.overridden());
        }
    }

    #[test]
    fn non_finite_armed_movement_is_skipped_not_run() {
        for bad in [
            Vec3::new(f64::NAN, 0.0, 0.0),
            Vec3::new(0.0, f64::INFINITY, 0.0),
            Vec3::new(0.0, 0.0, f64::NEG_INFINITY),
        ] {
            let mut gate = MoveGate::new();
            gate.arm(MoverType::SelfMovement, bad);
            // Physics must not run with a non-finite delta, the request
            // stays recorded, and a correction is owed.
            assert!(gate.skipped());
            assert_eq!(gate.delta(), Vec3::ZERO);
            assert!(gate.overridden());
            // A listener replacement cannot resurrect the skipped move;
            // re-arming with a finite movement is the next invocation.
            gate.decide(Vec3::new(1.0, 0.0, 0.0));
            assert!(gate.skipped());
            gate.arm(MoverType::SelfMovement, Vec3::new(0.5, 0.0, 0.0));
            assert!(!gate.skipped());
            assert!(!gate.overridden());
            assert_eq!(gate.delta(), Vec3::new(0.5, 0.0, 0.0));
        }
        // A finite movement past the listener ±64 bound still arms
        // unchanged: that bound is for replacements, not requests.
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, Vec3::new(100.0, 0.0, 0.0));
        assert!(!gate.skipped());
        assert_eq!(gate.delta(), Vec3::new(100.0, 0.0, 0.0));
    }

    #[test]
    fn invalid_replacement_after_valid_one_keeps_valid_decision() {
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, Vec3::new(0.1, 0.0, 0.0));
        gate.decide(Vec3::new(2.0, 0.0, 0.0));
        // Refused whole: must not erase the valid replacement by resetting
        // to the requested movement.
        gate.decide(Vec3::new(f64::NAN, 0.0, 0.0));
        assert_eq!(gate.delta(), Vec3::new(2.0, 0.0, 0.0));
        assert!(gate.overridden());
        assert!(!gate.skipped());
    }

    #[test]
    fn replacement_bound_is_symmetric_and_refuses_negative_infinity() {
        // The ±64 check is `abs() <= 64.0` with no separate finite test,
        // so the negative boundary must behave exactly like the positive
        // one and -∞/NaN must still be refused whole.
        let requested = Vec3::new(0.1, -0.2, 0.3);
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, requested);
        gate.decide(Vec3::new(-64.0, 64.0, -64.0));
        assert_eq!(gate.delta(), Vec3::new(-64.0, 64.0, -64.0));
        for bad in [
            Vec3::new(-64.000_001, 0.0, 0.0),
            Vec3::new(0.0, f64::NEG_INFINITY, 0.0),
            Vec3::new(0.0, 0.0, f64::NAN),
        ] {
            gate.decide(bad);
            assert_eq!(gate.delta(), Vec3::new(-64.0, 64.0, -64.0));
            assert!(!gate.skipped());
        }
    }

    #[test]
    fn sign_flipped_zero_replacement_is_not_an_override() {
        // `Vec3` equality is bit-canonical (`-0.0` differs from `0.0`
        // there), but the movement is numerically identical, so a
        // listener flipping only zero signs owes no correction.
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, Vec3::new(0.0, -0.0, 1.0));
        gate.decide(Vec3::new(-0.0, 0.0, 1.0));
        assert!(!gate.overridden());
        assert!(!gate.skipped());
        // A real change on any axis still counts as an override.
        gate.decide(Vec3::new(-0.0, 0.0, 1.5));
        assert!(gate.overridden());
    }

    #[test]
    fn gate_stays_compact_and_requested_survives_skip() {
        // `requested` is a plain `Vec3` (the `Pending` decision carries
        // the not-yet-requested distinction), so the gate copied on
        // every move stays at 64 bytes instead of the 72 an
        // `Option<Vec3>` tag plus padding cost.
        assert!(std::mem::size_of::<MoveGate>() <= 64);
        // The distinction the `Option` used to carry still holds:
        // `None` while pending, and the armed request stays readable
        // after a cancel (the correction path reads it then).
        let mut gate = MoveGate::new();
        assert_eq!(gate.requested(), None);
        gate.arm(MoverType::SelfMovement, Vec3::new(1.0, 0.0, 0.0));
        gate.skip();
        assert_eq!(gate.requested(), Some(Vec3::new(1.0, 0.0, 0.0)));
    }
}
