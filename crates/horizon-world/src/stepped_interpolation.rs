//! How a client moves a living entity along the
//! positions its server sends (vanilla `SteppedInterpolationHandler`, which
//! `LivingEntity.createInterpolationHandler` gives every living entity on a
//! client): each position is a step the entity walks to in the type's update
//! interval (3 ticks for most mobs), one after the other, sped up while
//! steps pile up. A punched mob's first move, sent at once (`needsSync`),
//! thus takes three ticks to show, and the rest follow it.
//!
//! Bedrock harmonization: this handler is client-derived, not a server
//! system. Protocol 766 `MoveActorAbsolute` carries the authoritative
//! target position/rotation and the Bedrock client interpolates the
//! displayed actor itself, so the server must not pre-walk mob positions
//! through this queue before sending them (that would double-interpolate
//! and lag every actor behind its authoritative position), and must never
//! use it for authoritative entity state. There is no Java-client or
//! remote-entity tracker in this tree to feed it either
//! (`crates/horizon-client` is excluded from the workspace and holds only
//! assets; the graphical QA client is Go and does not consume this
//! module), and no local duplicate of this queue exists in `src/` or
//! `crates/` — the mob-move throttle in `src/server.rs` is packet cadence,
//! not interpolation. If a client/remote tracker lands, it constructs one
//! handler per living entity with the type's update interval, feeds each
//! move packet to `interpolate_to`, and applies `interpolate` once per
//! client tick; until then this module is an exact Horizon copy held for
//! that consumer, not live Bedrock output.

use std::collections::VecDeque;

/// A position and rotation (`PositionAndRotation`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PosRot {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl PosRot {
    /// `PositionAndRotation.is`: the same rotation and `Vec3.equals`
    /// position (`Double.compare`, so -0.0 is not 0.0).
    fn is(&self, position: [f64; 3], yaw: f32, pitch: f32) -> bool {
        self.yaw == yaw && self.pitch == pitch && same_position(self.position, position)
    }
}

/// `Vec3.equals`.
fn same_position(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| a[i].to_bits() == b[i].to_bits())
}

/// `PositionPath`: where a move packet puts an entity, either straight
/// there or through the positions the server stepped it through, each
/// with the ticks it took.
#[derive(Clone, Debug, PartialEq)]
pub enum Path {
    Linear([f64; 3]),
    Stepped(Vec<([f64; 3], i32)>),
}

impl Path {
    /// The final position. An empty stepped path has none and reads as
    /// the origin here; `interpolate_to` treats it as rotation-only and
    /// never queues that fallback.
    pub fn end(&self) -> [f64; 3] {
        match self {
            Path::Linear(p) => *p,
            Path::Stepped(steps) => steps.last().map_or([0.0; 3], |s| s.0),
        }
    }
}

/// What the client does with the entity when a packet arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// Moves on to it over the coming ticks.
    Interpolating,
    /// Already headed there, or the packet was corrupt (a non-finite
    /// position or rotation): nothing changes.
    Unchanged,
    /// Is put there at once (`snapTo`): types with no update interval.
    Snap(PosRot),
}

/// `SteppedInterpolationHandler` and its `InterpolationData`.
#[derive(Clone, Debug)]
pub struct SteppedInterpolation {
    /// `AbstractInterpolationHandler.interpolationSteps`: the type's
    /// `updateInterval`.
    steps: i32,
    /// The data's own position and rotation: where the last packet said.
    target: PosRot,
    /// `lastStepPosRot`: where the step being walked started.
    last: PosRot,
    remaining: VecDeque<(PosRot, i32)>,
    current_step_ticks: f32,
    remaining_ticks: f32,
    speed: f32,
}

/// `Mth.wrapDegrees(float)`.
fn wrap_degrees(degrees: f32) -> f32 {
    let mut wrapped = degrees % 360.0;
    if wrapped >= 180.0 {
        wrapped -= 360.0;
    }
    if wrapped < -180.0 {
        wrapped += 360.0;
    }
    wrapped
}

/// `Mth.lerp(float, float, float)`. Opposite extreme finite ends
/// (a corrupt pitch of 3e38 against -3e38) overflow `to - from` to
/// infinity even though every point between them is finite, so the
/// walk handed back infinity/NaN despite the finite-packet guard;
/// the weighted form stays finite for the `a` in [0, 1] every caller
/// passes, and the ordinary path is bit-identical to vanilla.
fn lerp(a: f32, from: f32, to: f32) -> f32 {
    let diff = to - from;
    if diff.is_finite() {
        from + a * diff
    } else {
        from * (1.0 - a) + to * a
    }
}

/// The f64 position lerp, with the same overflow guard as `lerp`:
/// -1e308 to 1e308 is a finite walk whose difference is not.
fn lerp_position(a: f64, from: f64, to: f64) -> f64 {
    let diff = to - from;
    if diff.is_finite() {
        from + diff * a
    } else {
        from * (1.0 - a) + to * a
    }
}

/// `Mth.rotLerp`. Each end is wrapped before subtracting: the raw
/// difference of opposite extreme finite yaws overflows to infinity,
/// and `wrap_degrees(inf)` is NaN, poisoning the walk the finite
/// guard let through. Wrapping first keeps the same short-way turn.
fn rot_lerp(a: f32, from: f32, to: f32) -> f32 {
    from + a * wrap_degrees(wrap_degrees(to) - wrap_degrees(from))
}

impl SteppedInterpolation {
    /// The handler of an entity type whose update interval is `steps` ticks.
    pub fn new(steps: i32) -> Self {
        Self {
            steps,
            target: PosRot::default(),
            last: PosRot::default(),
            remaining: VecDeque::new(),
            current_step_ticks: 0.0,
            remaining_ticks: 0.0,
            speed: 1.0,
        }
    }
    /// `hasActiveInterpolation`.
    pub fn active(&self) -> bool {
        !self.remaining.is_empty()
    }
    /// Where the entity is headed: the last packet's position and rotation
    /// while interpolating (`AbstractInterpolationHandler.interpolateTo`'s
    /// `current`), else where it is.
    pub fn heading(&self, entity: PosRot) -> PosRot {
        if self.active() { self.target } else { entity }
    }
    /// `AbstractInterpolationHandler.interpolateTo(path, yRot, xRot,
    /// hasRotation)` for an entity at `entity`: a packet without a position
    /// (`path` None) keeps the one it is headed for, one without a rotation
    /// the rotation.
    pub fn interpolate_to(
        &mut self,
        entity: PosRot,
        path: Option<Path>,
        rotation: Option<(f32, f32)>,
    ) -> Start {
        let current = self.heading(entity);
        let path = match path {
            // An empty stepped path carries no position: it is a
            // rotation-only packet, not a move to the origin
            // (`Path::end`'s empty fallback). Feeding it through as-is
            // overwrote `target` with [0, 0, 0], so the walk ended in a
            // teleport to the origin once the queue drained.
            Some(Path::Stepped(steps)) if steps.is_empty() => {
                Path::Linear(current.position)
            }
            Some(path) => path,
            None => Path::Linear(current.position),
        };
        let (yaw, pitch) = rotation.unwrap_or((current.yaw, current.pitch));
        let end = path.end();
        // A corrupt non-finite packet must not enter the queue: a NaN
        // step makes `interpolate` hand back NaN (which a caller
        // applying it writes into the entity, poisoning every later
        // lerp from it), an infinite one lerps to infinity and then
        // NaN on the way back, and a NaN rotation never satisfies the
        // repeat-packet check below (`NaN != NaN`), so repeats pile
        // up instead of reading as unchanged. Reject the whole packet
        // -- intermediates included, not just the end -- and keep
        // walking to the last good target; this also keeps a
        // no-interval handler from snapping to NaN.
        let path_finite = match &path {
            Path::Linear(p) => p.iter().all(|v| v.is_finite()),
            Path::Stepped(steps) => steps
                .iter()
                .all(|(p, _)| p.iter().all(|v| v.is_finite())),
        };
        if !path_finite || !yaw.is_finite() || !pitch.is_finite() {
            return Start::Unchanged;
        }
        // A corrupt negative update interval snaps like 0; queueing it
        // would put negative ticks in `remaining_ticks` and corrupt
        // `advance`'s speed.
        if self.steps <= 0 {
            self.cancel();
            return Start::Snap(PosRot {
                position: end,
                yaw,
                pitch,
            });
        }
        if self.active() && self.target.is(end, yaw, pitch) {
            return Start::Unchanged;
        }
        // SteppedInterpolationHandler.startInterpolating.
        if !self.active() {
            self.last = entity;
            // Vanilla's InterpolationData starts (and resets) with
            // targetPosRot at the entity, but this constructor takes no
            // entity, so `target` still holds the default origin / zero
            // rotation on the first packet and a stale destination after
            // a cancel or external move. `heading` already treats the
            // entity as the target while inactive; sync `target` to it
            // here too, or the same-position check below collapses a
            // first stepped path that merely ends at the origin into one
            // step, and `add_steps` shares the turn out from yaw/pitch 0
            // instead of the entity's rotation.
            self.target = entity;
            self.current_step_ticks = 1.0;
        }
        if same_position(end, self.target.position) {
            self.add_step(
                PosRot {
                    position: end,
                    yaw,
                    pitch,
                },
                self.steps,
            );
        } else {
            self.add_steps(&path, yaw, pitch);
        }
        self.target = PosRot {
            position: end,
            yaw,
            pitch,
        };
        Start::Interpolating
    }
    /// `cancel` (`InterpolationData.reset`).
    pub fn cancel(&mut self) {
        self.remaining.clear();
        self.remaining_ticks = 0.0;
        self.speed = 1.0;
    }
    /// `SteppedInterpolationHandler.InterpolationData.addDelta` and `addRotation`:
    /// keep the entire path relative to the motion of the client-driven entity.
    pub fn shift(&mut self, delta: PosRot) {
        // A corrupt non-finite delta must not enter the queue either:
        // adding it unchecked poisoned target, last and every queued
        // step at once, bypassing `interpolate_to`'s finite-packet
        // guard, so `interpolate` handed back NaN/infinity for the
        // caller to write into the entity. Ignore the shift whole and
        // keep walking the last good path.
        if !delta.position.iter().all(|v| v.is_finite())
            || !delta.yaw.is_finite()
            || !delta.pitch.is_finite()
        {
            return;
        }
        // A finite delta can still overflow a finite queue: shifting a
        // 1e308 position (or 3e38 yaw) by the same again sums to
        // infinity, and the walk then hands back inf/NaN just like a
        // non-finite delta did. Check every sum first and ignore an
        // overflowing shift whole, so no part of the path moves.
        let overflows = |at: &PosRot| {
            at.position
                .iter()
                .zip(delta.position)
                .any(|(p, d)| !(p + d).is_finite())
                || !(at.yaw + delta.yaw).is_finite()
                || !(at.pitch + delta.pitch).is_finite()
        };
        if overflows(&self.target)
            || overflows(&self.last)
            || self.remaining.iter().any(|(at, _)| overflows(at))
        {
            return;
        }
        let shift = |at: &mut PosRot| {
            for (p, d) in at.position.iter_mut().zip(delta.position) {
                *p += d;
            }
            at.yaw += delta.yaw;
            at.pitch += delta.pitch;
        };
        shift(&mut self.target);
        shift(&mut self.last);
        for (at, _) in &mut self.remaining {
            shift(at);
        }
    }
    /// `AbstractInterpolationHandler.interpolate`, once a client tick: where
    /// the entity is put, or None when there is nothing to walk.
    pub fn interpolate(&mut self) -> Option<PosRot> {
        if !self.active() {
            self.cancel();
            return None;
        }
        // doInterpolate: getNewPositionAndRotation, then advance by the
        // level's relative tick speed (1 at the normal tick rate).
        let at = self.new_position();
        self.advance(1.0);
        Some(at)
    }
    /// `InterpolationData.addStep`.
    fn add_step(&mut self, step: PosRot, ticks: i32) {
        // Zero ticks is a real instant waypoint on the wire; a negative
        // count is corrupt and would drive `remaining_ticks` below zero.
        let ticks = ticks.max(0);
        self.remaining.push_back((step, ticks));
        self.remaining_ticks += ticks as f32;
    }
    /// `InterpolationData.addSteps`: a stepped path's steps take their own
    /// ticks, turning by the share of the path each one ends.
    fn add_steps(&mut self, path: &Path, yaw: f32, pitch: f32) {
        match path {
            Path::Linear(p) => self.add_step(
                PosRot {
                    position: *p,
                    yaw,
                    pitch,
                },
                self.steps,
            ),
            Path::Stepped(steps) => {
                if yaw == self.target.yaw && pitch == self.target.pitch {
                    for (p, ticks) in steps {
                        self.add_step(
                            PosRot {
                                position: *p,
                                yaw,
                                pitch,
                            },
                            *ticks,
                        );
                    }
                    return;
                }
                // Clamped like `add_step`, in i64 so a corrupt tick count
                // cannot overflow the sum. An all-zero-tick path is walked
                // instantly, so its steps carry the full turn: dividing
                // by the zero total made yaw/pitch NaN.
                let total: i64 = steps.iter().map(|s| i64::from(s.1.max(0))).sum();
                let mut offset: i64 = 0;
                let (from_yaw, from_pitch) = (self.target.yaw, self.target.pitch);
                for (p, ticks) in steps {
                    offset += i64::from((*ticks).max(0));
                    let a = if total == 0 {
                        1.0
                    } else {
                        offset as f32 / total as f32
                    };
                    let step = PosRot {
                        position: *p,
                        yaw: rot_lerp(a, from_yaw, yaw),
                        pitch: lerp(a, from_pitch, pitch),
                    };
                    self.add_step(step, *ticks);
                }
            }
        }
    }
    /// `InterpolationData.getNewPositionAndRotation`.
    fn new_position(&mut self) -> PosRot {
        while let Some(&(step, ticks)) = self.remaining.front() {
            if self.current_step_ticks < ticks as f32 {
                let a = self.current_step_ticks / ticks as f32;
                // Divide in f64 for the f64 position lerp: widening the
                // f32 alpha quantizes it first, so a third of a 3-block
                // step landed at 1.00000003 instead of exactly 1.0.
                // Rotation keeps the f32 alpha (`Mth.rotLerp`/`lerp`).
                let t = f64::from(self.current_step_ticks) / f64::from(ticks);
                let (from, to) = (self.last.position, step.position);
                return PosRot {
                    position: [0, 1, 2].map(|i| lerp_position(t, from[i], to[i])),
                    yaw: rot_lerp(a, self.last.yaw, step.yaw),
                    pitch: lerp(a, self.last.pitch, step.pitch),
                };
            }
            self.current_step_ticks -= ticks as f32;
            self.last = step;
            self.remaining.pop_front();
        }
        self.target
    }
    /// `InterpolationData.advance`: faster while more than one update's
    /// worth of steps waits.
    fn advance(&mut self, ticks: f32) {
        let steps = self.steps as f32;
        let target_speed = (self.remaining_ticks / steps).max(1.0);
        self.speed = lerp(1.0 / steps, self.speed, target_speed);
        let moved = if ticks * self.speed < self.remaining_ticks {
            ticks * self.speed
        } else {
            self.speed = 1.0;
            self.remaining_ticks
        };
        self.current_step_ticks += moved;
        self.remaining_ticks -= moved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64) -> PosRot {
        PosRot {
            position: [x, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    #[test]
    fn a_position_takes_the_update_interval_to_reach() {
        let mut h = SteppedInterpolation::new(3);
        let mut entity = at(0.0);
        h.interpolate_to(entity, Some(Path::Linear([0.3, 0.0, 0.0])), None);
        let mut seen = Vec::new();
        while let Some(p) = h.interpolate() {
            entity = p;
            seen.push((p.position[0] * 1000.0).round() / 1000.0);
        }
        assert_eq!(seen, [0.1, 0.2, 0.3]);
        assert!(!h.active());
        assert_eq!(entity.position[0], 0.3);
    }

    #[test]
    fn position_thirds_land_exactly() {
        // Regression: the position alpha was divided in f32 and then
        // widened, so thirds of a 3-block step came out as 1.00000003
        // and 2.00000006 instead of exactly 1 and 2.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        assert_eq!(h.interpolate().expect("walking").position[0], 1.0);
        assert_eq!(h.interpolate().expect("walking").position[0], 2.0);
        assert_eq!(h.interpolate().expect("walking").position[0], 3.0);
    }

    #[test]
    fn steps_that_pile_up_are_walked_faster() {
        let mut h = SteppedInterpolation::new(3);
        let mut entity = at(0.0);
        let mut ticks = 0;
        for k in 1..=4 {
            h.interpolate_to(entity, Some(Path::Linear([f64::from(k), 0.0, 0.0])), None);
            if let Some(p) = h.interpolate() {
                entity = p;
            }
            ticks += 1;
        }
        while let Some(p) = h.interpolate() {
            entity = p;
            ticks += 1;
        }
        // Four packets a tick apart: 12 ticks of steps, walked in fewer.
        assert!(ticks < 12, "{ticks}");
        assert_eq!(entity.position[0], 4.0);
    }

    #[test]
    fn no_update_interval_snaps() {
        let mut h = SteppedInterpolation::new(0);
        let start = h.interpolate_to(
            at(0.0),
            Some(Path::Linear([2.0, 0.0, 0.0])),
            Some((90.0, 0.0)),
        );
        assert_eq!(
            start,
            Start::Snap(PosRot {
                position: [2.0, 0.0, 0.0],
                yaw: 90.0,
                pitch: 0.0
            })
        );
    }

    #[test]
    fn rotation_turns_the_short_way_round() {
        let mut h = SteppedInterpolation::new(3);
        let entity = PosRot {
            position: [0.0; 3],
            yaw: 170.0,
            pitch: 0.0,
        };
        h.interpolate_to(entity, None, Some((-170.0, 10.0)));
        let p = h.interpolate().expect("walking");
        // 170 -> -170 is +20 degrees through 180, a third of it per tick.
        assert!((p.yaw - (170.0 + 20.0 / 3.0)).abs() < 1e-4, "{}", p.yaw);
        assert!((p.pitch - 10.0 / 3.0).abs() < 1e-4, "{}", p.pitch);
    }

    #[test]
    fn a_repeat_packet_does_not_queue_twice() {
        let mut h = SteppedInterpolation::new(3);
        let entity = at(0.0);
        assert_eq!(
            h.interpolate_to(entity, Some(Path::Linear([1.0, 0.0, 0.0])), None),
            Start::Interpolating
        );
        assert_eq!(
            h.interpolate_to(entity, Some(Path::Linear([1.0, 0.0, 0.0])), None),
            Start::Unchanged
        );
        let mut ticks = 0;
        while h.interpolate().is_some() {
            ticks += 1;
        }
        assert_eq!(ticks, 3);
    }

    #[test]
    fn shift_moves_the_whole_queue() {
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        assert_eq!(h.interpolate().expect("walking").position[0], 1.0);
        h.shift(PosRot {
            position: [10.0, 0.0, 0.0],
            yaw: 30.0,
            pitch: 0.0,
        });
        assert_eq!(h.heading(at(1.0)).position[0], 13.0);
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 12.0);
        assert_eq!(p.yaw, 30.0);
    }

    #[test]
    fn a_non_finite_shift_does_not_poison_the_walk() {
        // Regression: `interpolate_to` rejects a non-finite packet, but
        // `shift` added its delta unchecked, so one NaN/infinite delta
        // poisoned target, last and every queued step at once and
        // `interpolate` handed back NaN for the caller to write into
        // the entity. A corrupt shift is ignored whole; a later finite
        // shift still moves the queue.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        assert_eq!(h.interpolate().expect("walking").position[0], 1.0);
        h.shift(PosRot {
            position: [f64::NAN, 0.0, 0.0],
            yaw: f32::INFINITY,
            pitch: 0.0,
        });
        h.shift(PosRot {
            position: [0.0, f64::INFINITY, 0.0],
            yaw: 0.0,
            pitch: f32::NAN,
        });
        assert_eq!(h.heading(at(1.0)), at(3.0));
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position, [2.0, 0.0, 0.0]);
        assert_eq!((p.yaw, p.pitch), (0.0, 0.0));
        h.shift(PosRot {
            position: [10.0, 0.0, 0.0],
            yaw: 30.0,
            pitch: 0.0,
        });
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 13.0);
        assert_eq!(p.yaw, 30.0);
        assert_eq!(h.interpolate(), None);
    }

    #[test]
    fn a_finite_shift_that_overflows_does_not_poison_the_walk() {
        // Regression: `shift` rejected a non-finite delta, but a finite
        // delta added to a finite queue can still overflow -- 1e308
        // shifted by 1e308 (and 3e38 yaw by 3e38) summed to infinity,
        // so `heading` read inf and `interpolate` handed back inf/NaN.
        // An overflowing shift is ignored whole; a later shift that
        // stays finite still moves the queue.
        let mut h = SteppedInterpolation::new(3);
        let entity = PosRot {
            position: [1e308, 0.0, 0.0],
            yaw: 3e38,
            pitch: 0.0,
        };
        h.interpolate_to(
            entity,
            Some(Path::Linear([1e308, 0.0, 0.0])),
            Some((3e38, 0.0)),
        );
        h.shift(PosRot {
            position: [1e308, 0.0, 0.0],
            yaw: 3e38,
            pitch: 0.0,
        });
        assert_eq!(h.heading(entity), entity);
        let p = h.interpolate().expect("walking");
        assert_eq!(p, entity);
        h.shift(PosRot {
            position: [-1e308, 0.0, 0.0],
            yaw: -3e38,
            pitch: 0.0,
        });
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 0.0);
        assert_eq!(p.yaw, 0.0);
    }

    #[test]
    fn a_stepped_path_shares_the_turn_by_ticks() {
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(
            at(0.0),
            Some(Path::Stepped(vec![([1.0, 0.0, 0.0], 1), ([2.0, 0.0, 0.0], 3)])),
            Some((90.0, 40.0)),
        );
        // The 1-tick step ends a quarter through the path, so it carries a
        // quarter of the turn; the queue then walks the 3-tick step.
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 1.0);
        assert_eq!(p.yaw, 22.5);
        assert_eq!(p.pitch, 10.0);
        let p = h.interpolate().expect("walking");
        assert!((p.position[0] - 1.370_37).abs() < 1e-4, "{}", p.position[0]);
        assert!((p.yaw - 47.5).abs() < 1e-3, "{}", p.yaw);
        assert!((p.pitch - 21.111_1).abs() < 1e-3, "{}", p.pitch);
    }

    #[test]
    fn an_empty_stepped_path_is_rotation_only_not_the_origin() {
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        h.interpolate_to(at(0.0), Some(Path::Stepped(Vec::new())), Some((90.0, 0.0)));
        assert_eq!(h.heading(at(0.0)).position[0], 3.0);
        let mut last = at(0.0);
        while let Some(p) = h.interpolate() {
            last = p;
        }
        assert_eq!(last.position[0], 3.0);
        assert_eq!(last.yaw, 90.0);
    }

    #[test]
    fn zero_and_negative_step_ticks_do_not_poison_the_turn() {
        // All-zero ticks: instant waypoints carrying the full turn, no NaN.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(
            at(0.0),
            Some(Path::Stepped(vec![([1.0, 0.0, 0.0], 0), ([2.0, 0.0, 0.0], 0)])),
            Some((90.0, 40.0)),
        );
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 2.0);
        assert_eq!((p.yaw, p.pitch), (90.0, 40.0));
        // A negative count clamps to an instant waypoint.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(
            at(0.0),
            Some(Path::Stepped(vec![([1.0, 0.0, 0.0], -5), ([2.0, 0.0, 0.0], 3)])),
            Some((90.0, 0.0)),
        );
        let p = h.interpolate().expect("walking");
        assert!(p.position[0].is_finite() && p.yaw.is_finite(), "{p:?}");
        assert!((p.position[0] - 4.0 / 3.0).abs() < 1e-6, "{}", p.position[0]);
        assert!((p.yaw - 30.0).abs() < 1e-4, "{}", p.yaw);
    }

    #[test]
    fn a_negative_update_interval_snaps() {
        let mut h = SteppedInterpolation::new(-2);
        let start = h.interpolate_to(at(0.0), Some(Path::Linear([2.0, 0.0, 0.0])), None);
        assert_eq!(start, Start::Snap(at(2.0)));
        assert!(!h.active());
    }

    #[test]
    fn a_stepped_path_turns_from_the_entity_not_the_default_target() {
        // First packet: the entity stands at x=5 facing yaw 170, and the
        // stepped path ends at the origin. The stale default target
        // (origin, yaw 0) made the end look like the current target, so
        // the whole path collapsed into one 3-tick step; walked properly,
        // the 1-tick step lands at x=4 carrying a quarter of the
        // 170 -> -170 turn (through 180) and of the pitch.
        let mut h = SteppedInterpolation::new(3);
        let entity = PosRot {
            position: [5.0, 0.0, 0.0],
            yaw: 170.0,
            pitch: 0.0,
        };
        h.interpolate_to(
            entity,
            Some(Path::Stepped(vec![([4.0, 0.0, 0.0], 1), ([0.0, 0.0, 0.0], 3)])),
            Some((-170.0, 40.0)),
        );
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 4.0);
        assert_eq!(p.yaw, 175.0);
        assert_eq!(p.pitch, 10.0);
        // After a cancel and an external move, the turn likewise shares
        // out from the entity's rotation, not the cancelled target's.
        h.cancel();
        h.interpolate_to(
            at(20.0),
            Some(Path::Stepped(vec![([21.0, 0.0, 0.0], 1), ([22.0, 0.0, 0.0], 3)])),
            Some((90.0, 0.0)),
        );
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 21.0);
        assert_eq!(p.yaw, 22.5);
    }

    #[test]
    fn a_non_finite_packet_does_not_poison_the_walk() {
        // Regression: a NaN/infinite packet queued like a real one, so
        // `interpolate` handed back NaN for the caller to write into
        // the entity, and NaN repeats never read as unchanged.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        assert_eq!(h.interpolate().expect("walking").position[0], 1.0);
        assert_eq!(
            h.interpolate_to(
                at(1.0),
                Some(Path::Linear([f64::NAN, 0.0, 0.0])),
                Some((f32::INFINITY, 0.0)),
            ),
            Start::Unchanged
        );
        // A finite end does not rescue a non-finite intermediate step.
        assert_eq!(
            h.interpolate_to(
                at(1.0),
                Some(Path::Stepped(vec![
                    ([f64::INFINITY, 0.0, 0.0], 1),
                    ([9.0, 0.0, 0.0], 1),
                ])),
                None,
            ),
            Start::Unchanged
        );
        assert_eq!(h.heading(at(1.0)).position[0], 3.0);
        // The original walk finishes untouched, in its remaining ticks.
        assert_eq!(h.interpolate().expect("walking").position[0], 2.0);
        assert_eq!(h.interpolate().expect("walking").position[0], 3.0);
        assert_eq!(h.interpolate(), None);
        // A no-interval handler likewise refuses to snap to NaN, and a
        // later finite packet still snaps.
        let mut h = SteppedInterpolation::new(0);
        assert_eq!(
            h.interpolate_to(at(0.0), Some(Path::Linear([f64::NAN, 0.0, 0.0])), None),
            Start::Unchanged
        );
        assert_eq!(
            h.interpolate_to(at(0.0), Some(Path::Linear([2.0, 0.0, 0.0])), None),
            Start::Snap(at(2.0))
        );
    }

    #[test]
    fn extreme_finite_endpoints_do_not_overflow_to_non_finite() {
        // Regression: the finite-packet guard passes +-1e308 positions
        // and +-3e38 rotations, but `to - from` overflowed to infinity
        // in the position/pitch lerps and `wrap_degrees(inf)` made the
        // yaw NaN, so the first ticks handed back inf/NaN/inf for the
        // caller to write into the entity.
        let mut h = SteppedInterpolation::new(3);
        let entity = PosRot {
            position: [-1e308, 0.0, 0.0],
            yaw: -3e38,
            pitch: -3e38,
        };
        assert_eq!(
            h.interpolate_to(
                entity,
                Some(Path::Linear([1e308, 0.0, 0.0])),
                Some((3e38, 3e38)),
            ),
            Start::Interpolating
        );
        let mut last = h.interpolate().expect("walking");
        assert!(
            last.position[0].is_finite() && last.yaw.is_finite() && last.pitch.is_finite(),
            "{last:?}"
        );
        // A third of the way from -1e308 to 1e308, and likewise pitch.
        assert!((last.position[0] / -1e308 - 1.0 / 3.0).abs() < 1e-12, "{last:?}");
        assert!((last.pitch / -3e38 - 1.0 / 3.0).abs() < 1e-6, "{last:?}");
        while let Some(p) = h.interpolate() {
            assert!(
                p.position[0].is_finite() && p.yaw.is_finite() && p.pitch.is_finite(),
                "{p:?}"
            );
            last = p;
        }
        assert_eq!(last.position[0], 1e308);
        assert_eq!((last.yaw, last.pitch), (3e38, 3e38));
        // The stepped path shares the turn through the same helpers:
        // its first step's rotation must stay finite too.
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(
            entity,
            Some(Path::Stepped(vec![([1.0, 0.0, 0.0], 1), ([2.0, 0.0, 0.0], 3)])),
            Some((3e38, 3e38)),
        );
        let p = h.interpolate().expect("walking");
        assert_eq!(p.position[0], 1.0);
        assert!(p.yaw.is_finite() && p.pitch.is_finite(), "{p:?}");
    }

    #[test]
    fn cancel_stops_the_walk() {
        let mut h = SteppedInterpolation::new(3);
        h.interpolate_to(at(0.0), Some(Path::Linear([3.0, 0.0, 0.0])), None);
        assert!(h.interpolate().is_some());
        h.cancel();
        assert!(!h.active());
        assert_eq!(h.interpolate(), None);
        assert_eq!(h.heading(at(1.0)), at(1.0));
    }
}
