//! Base Entity fall-distance accumulation and landing callback ordering.
//!
//! Live wiring (grep-verified, not phone-proven): the mob tick in
//! `src/entities.rs` stores `bedrock_fall_distance_after_move`'s
//! result back into the mob's `fall_distance` every tick and feeds
//! the pre-move distance plus the same `dy` to
//! `living_landing::bedrock_landing`, which runs
//! `check_living_fall_damage` -> `check_fall_damage` here for the
//! landing `fall_on` distance that drives mob fall damage. The
//! player `FallTracker` adapter path (`src/horizon_adapter.rs`)
//! is tests-only today; the player peak-Y tracker is untouched.
use horizon_core::{geometry::Vec3, position::BlockPos};

pub trait FallDamageWorld {
    type Error;
    type State: Copy;
    fn is_in_water(&mut self) -> Result<bool, Self::Error>;
    fn fall_distance(&self) -> f64;
    fn set_fall_distance(&mut self, distance: f64);
    fn fall_on(
        &mut self,
        state: Self::State,
        position: BlockPos,
        distance: f64,
    ) -> Result<(), Self::Error>;
    fn position(&self) -> Vec3;
    fn supporting_block(&self) -> Option<BlockPos>;
    fn block_state(&mut self, position: BlockPos) -> Result<Self::State, Self::Error>;
    fn hit_ground(&mut self, position: Vec3, state: Self::State) -> Result<(), Self::Error>;
    fn reset_fall_distance(&mut self) -> Result<(), Self::Error>;
}
/// LivingEntity's fluid update, landing particles and other overrides wrap this
/// base method separately. Errors preserve prior field changes and callbacks;
/// once `fall_on` succeeds the landing is consumed, so the reset runs even
/// if the support lookup or `hit_ground` then fails, and a failing reset
/// still disarms the distance through the plain setter. A clean zero
/// distance on the ground runs no reset at all: Horizon resets only
/// inside its `fallDistance > 0` branch, so a fallible reset must not
/// abort -- or be paid on -- every grounded tick where nothing fell.
/// Corrupt stored state still resets, so its cleanup and any reset
/// error are not skipped.
pub fn check_fall_damage<W: FallDamageWorld>(
    world: &mut W,
    dy: f64,
    on_ground: bool,
    state: W::State,
    position: BlockPos,
) -> Result<(), W::Error> {
    // A non-finite `dy` is corrupt movement, not a huge finite
    // drop: accumulating it would saturate below into a fake
    // `f64::MAX` fall. Skip it and keep the prior distance, as
    // the Bedrock wrappers' finite-input guards do.
    // Non-finite stored state is corrupt and reads as no fall,
    // as `bedrock_fall_distance_after_move` already treats it:
    // clear it to 0 and skip this tick's accumulation (the
    // wrapper likewise returns 0 for that tick), so it cannot
    // resurrect into a landing now -- but also cannot poison
    // the whole fall, as leaving it did: NaN/`-inf` plus every
    // later real drop stayed non-finite, so a long airborne
    // fall after one corrupt tick landed with no `fall_on` at
    // all, where the wrapper recovers on the next tick.
    let stored = world.fall_distance();
    let corrupt = !stored.is_finite();
    // Sign-negative and not positive is exactly a finite
    // negative, `-0.0`, or `-inf` (already corrupt above).
    if corrupt || (stored.is_sign_negative() && stored <= 0.0) {
        // A finite negative distance is likewise corrupt (vanilla
        // only ever accumulates downward from the grounded reset
        // to 0) and reads as no fall, as
        // `bedrock_fall_distance_after_move` already normalizes
        // it to 0 on every tick. Clearing it here, not only
        // clamping it inside the downward-accumulation branch
        // below, stops it persisting indefinitely through upward
        // or in-water airborne ticks for any reader of the stored
        // value. `-0.0` is the same leak in miniature: it reads
        // as the clean zero below, so no branch ever rewrote it
        // and its sign survived every upward/grounded tick,
        // where the wrapper's `max(0.0)` returns `+0.0`. Unlike
        // the non-finite case this does not skip this tick's
        // accumulation: the drop below counts in full from 0,
        // exactly as the clamp already made it.
        world.set_fall_distance(0.0);
    }
    // Horizon short-circuits the water query behind the downward
    // check (`dy < 0.0 && !isInWater()`), so query only when the
    // answer can change accumulation. Asking unconditionally let
    // a failing water lookup abort ticks that never use it: a
    // grounded `dy == 0.0` landing skipped `fall_on` and the
    // reset, leaving the distance armed to inflate the next
    // airborne fall, and an upward tick errored for nothing.
    // A corrupt stored distance skips accumulation anyway, so
    // its clearing tick likewise needs no query. A downward tick
    // still propagates the query error before accumulating or
    // landing, preserving the armed distance for a retry.
    // A downward step below `f32` resolution likewise needs no
    // query: Horizon's `(float) dy` cast rounds it to `-0.0`, so
    // accumulation adds exactly nothing whether or not the entity
    // is in water, yet the query still ran and a failing lookup
    // aborted the tick -- a grounded landing with a real stored
    // fall skipped `fall_on`/reset and stayed armed, the same
    // re-arm the `dy == 0.0` gate above already prevents. The
    // cast is the exact test: the smallest cast-nonzero drop
    // still queries, and a huge finite drop casts to `-inf`
    // (nonzero), so its saturation below is unaffected.
    // Settled once: the query gate and the accumulation gate
    // are the same predicate, and grounded/upward ticks (the
    // common case) must not re-derive it after the query.
    let downward = !corrupt && dy < 0.0 && dy.is_finite() && (dy as f32) != 0.0;
    let in_water = if downward {
        world.is_in_water()?
    } else {
        false
    };
    if downward && !in_water {
        // A finite negative stored distance is corrupt state and
        // reads as no fall, as `bedrock_fall_distance_after_move`
        // already clamps it: left as-is it offset the real drop
        // below (stored -5 plus a 1-block landing step stayed
        // negative, so `fall_on` never ran, and airborne falls
        // were undercounted by the negative amount).
        let before = world.fall_distance().max(0.0);
        let accumulated = before - f64::from(dy as f32);
        // Horizon's `(float) dy` cast saturates to infinity past
        // `f32::MAX`, so a finite stored fall plus a huge finite
        // drop accumulated to infinity and `fall_on` received an
        // infinite distance. Both Bedrock wrappers
        // (`bedrock_fall_distance_after_move`, `living_landing`)
        // already saturate that overflow to `f64::MAX`; do it at
        // the source so every consumer (e.g. the adapter
        // `FallTracker`) sees the same finite landing distance.
        // `before` is finite here (non-finite state was cleared
        // above without accumulating), so an infinite total is
        // overflow, never corrupt state.
        world.set_fall_distance(if accumulated == f64::INFINITY {
            f64::MAX
        } else {
            accumulated
        });
    }
    if on_ground {
        let distance = world.fall_distance();
        // Corrupt non-finite state was cleared above, so the
        // distance here is already finite; keep the finite
        // check as a guard so a `+inf` can never reach
        // `fall_on` as an infinite landing instead of the
        // grounded reset below.
        if distance > 0.0 && distance.is_finite() {
            world.fall_on(state, position, distance)?;
            // Landing callbacks may move the entity or replace its support.
            // `fall_on` has consumed the landing (damage/reactions
            // applied), so a failing support lookup or `hit_ground`
            // must not leave the distance armed: the next grounded
            // tick would run `fall_on` again and double-apply it.
            // Reset first, then propagate the landing error (it wins
            // over a reset error, as it happened first).
            let hit_ground = (|| {
                let position = world.position();
                let state = if let Some(support) = world.supporting_block() {
                    world.block_state(support)?
                } else {
                    state
                };
                world.hit_ground(position, state)
            })();
            let reset = world.reset_fall_distance();
            if reset.is_err() {
                // The reset itself failed (atomically, in the
                // worst case): without this the consumed landing
                // stays armed and the next grounded tick runs
                // `fall_on` again, double-applying it -- the
                // same re-arm the support/`hit_ground` error
                // path above already guards against. Disarm
                // through the plain setter; any extra cleanup
                // the reset owed is still reported via its
                // error below.
                world.set_fall_distance(0.0);
            }
            hit_ground?;
            reset?;
        } else if distance == 0.0 && stored == 0.0 {
            // Nothing fell and the stored state was already a
            // clean zero (a downward step that accumulated
            // would have taken the landing branch above; one
            // blocked by water or below `f32` resolution added
            // nothing). Horizon resets only inside its
            // `fallDistance > 0` branch, so running the
            // fallible reset here let a failing reset abort
            // every grounded tick forever -- and charged every
            // grounded mob the callback every tick -- for a
            // distance that was already disarmed. Corrupt
            // stored state (`stored` non-finite or strictly
            // negative, cleared by the setter above) does not
            // take this exit: its reset cleanup and error still
            // run below. A stored `-0.0` does take it, its sign
            // already normalized by that setter: it was a clean
            // zero, so it owes no reset either.
        } else if let Err(error) = world.reset_fall_distance() {
            // No landing ran, but a failed reset would leave a
            // corrupt non-finite/negative distance stored to
            // poison later airborne accumulation; clear it the
            // same way and still report the reset error.
            world.set_fall_distance(0.0);
            return Err(error);
        }
    }
    Ok(())
}

/// Bedrock harmonization of the base accumulation above for the live
/// mob tick, which keeps `fall_distance` as a stored field instead of
/// a `LivingEntity`. The caller feeds the *actual* moved `dy` every
/// tick — including the landing tick, which Horizon's
/// `checkFallDamage` accumulates before `fallOn` — and this returns
/// the distance stored for the next tick; the landing wrap
/// (`living_landing`) separately re-derives this tick's `fall_on`
/// distance from the pre-move stored value plus the same `dy`, so
/// its particle gate reads the pre-accumulation distance as
/// Horizon's does. The old local `-vy` accumulation missed the landing
/// tick entirely and counted velocity the collision had truncated.
/// `reset_contact` is water (Horizon's `Entity.baseTick` resets fall
/// distance in water; the Bedrock mob tick has no such reset, so a
/// pre-water fall survived swimming and landed on the far shore) or
/// flight/no-gravity, the Bedrock tick's existing accumulation gate.
/// Non-finite or negative stored state is corrupt and reads as no
/// fall, matching the Bedrock damage formula's non-finite guard.
/// A non-finite `dy` is corrupt movement, not a landing: like the
/// base accumulation above, it preserves the stored distance
/// instead of erasing a real fall (a `+inf` upward step must not
/// pay the fall back either).
/// Finite inputs whose accumulation overflows (Horizon's
/// `(float) dy` cast saturates to infinity past `f32::MAX`)
/// saturate to `f64::MAX` instead: the largest falls must not
/// wrap back to the no-fall reading the corrupt-state guard
/// returns, and downstream damage arithmetic already saturates.
pub fn bedrock_fall_distance_after_move(
    fall_distance: f64,
    dy: f64,
    reset_contact: bool,
) -> f64 {
    // Grounded common case (the per-mob-per-tick caller's
    // steady state: nothing accumulated, no downward move):
    // every path below returns `+0.0` for it -- reset contact
    // zeroes, a finite non-negative `dy` preserves the clamped
    // `max(±0.0, 0.0)`, and a `+inf` `dy` preserves it too --
    // so answer it in two compares instead of paying both
    // `is_finite` guards and the clamp to learn nothing
    // changed. A downward or `NaN` `dy` does not take this
    // exit and still runs the full guards below.
    if fall_distance == 0.0 && dy >= 0.0 {
        return 0.0;
    }
    if reset_contact || !fall_distance.is_finite() {
        return 0.0;
    }
    // Non-negative first: it is the common grounded/upward
    // case and short-circuits the finite check; the predicate
    // is unchanged for `NaN`/infinite `dy`.
    if dy >= 0.0 || !dy.is_finite() {
        // Preserve the (clamped) stored fall, as
        // `check_fall_damage` does: zeroing it here let one
        // corrupt movement tick erase a real accumulated fall
        // before the landing tick could consume it. A finite
        // non-negative `dy` takes the same exit as a fast path:
        // accumulation is downward-only and this wrapper never
        // runs the grounded landing/reset, so accumulating
        // below would store back exactly this clamped value --
        // grounded/upward ticks are the common case for the
        // per-mob-per-tick caller and must not pay even the
        // accumulation arithmetic to learn nothing changed.
        return fall_distance.max(0.0);
    }
    // Downward finite `dy` with finite stored state is exactly
    // `check_fall_damage`'s accumulation branch (not in water --
    // reset contact returned above -- and airborne, so no
    // landing/reset): inline that arithmetic instead of
    // constructing a `Stored` world and running the whole
    // generic callback machine on every falling mob's every
    // tick, re-checking guards already settled above. The
    // equivalence table in the tests pins this against
    // `check_fall_damage` itself, cast and saturation included.
    // The clamped base is finite and non-negative and the cast
    // subtrahend is non-positive (or `-inf` past `f32::MAX`),
    // so the total is non-negative or `+inf` overflow, never
    // NaN or negative: saturate overflow to `f64::MAX`, as
    // `check_fall_damage` does, and return the rest as-is (a
    // drop too small for `f32` accumulates exactly 0).
    let accumulated = fall_distance.max(0.0) - f64::from(dy as f32);
    if accumulated == f64::INFINITY {
        f64::MAX
    } else {
        accumulated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records callback order; `fall_on` also moves the entity and swaps
    /// its support, as a landing block (slime, bed, …) may in Horizon.
    #[derive(Default)]
    struct World {
        in_water: bool,
        distance: f64,
        events: Vec<(&'static str, f64)>,
        support: Option<BlockPos>,
        pos: Vec3,
        last_hit: Option<(Vec3, i32)>,
        resets: usize,
        fail_is_in_water: bool,
        fail_fall_on: bool,
        fail_block_state: bool,
        fail_hit_ground: bool,
        fail_reset: bool,
        move_on_land: bool,
    }

    impl FallDamageWorld for World {
        type Error = ();
        type State = i32;
        fn is_in_water(&mut self) -> Result<bool, ()> {
            if self.fail_is_in_water {
                return Err(());
            }
            Ok(self.in_water)
        }
        fn fall_distance(&self) -> f64 {
            self.distance
        }
        fn set_fall_distance(&mut self, distance: f64) {
            self.distance = distance;
        }
        fn fall_on(
            &mut self,
            _state: i32,
            _position: BlockPos,
            distance: f64,
        ) -> Result<(), ()> {
            self.events.push(("fall_on", distance));
            if self.fail_fall_on {
                return Err(());
            }
            if self.move_on_land {
                self.pos = Vec3::new(9.0, 63.0, 9.0);
                self.support = Some(BlockPos::new(9, 62, 9));
            }
            Ok(())
        }
        fn position(&self) -> Vec3 {
            self.pos
        }
        fn supporting_block(&self) -> Option<BlockPos> {
            self.support
        }
        fn block_state(&mut self, position: BlockPos) -> Result<i32, ()> {
            if self.fail_block_state {
                return Err(());
            }
            Ok(position.y)
        }
        fn hit_ground(&mut self, position: Vec3, state: i32) -> Result<(), ()> {
            self.events.push(("hit_ground", f64::from(state)));
            self.last_hit = Some((position, state));
            if self.fail_hit_ground {
                return Err(());
            }
            Ok(())
        }
        fn reset_fall_distance(&mut self) -> Result<(), ()> {
            self.resets += 1;
            if self.fail_reset {
                // Atomic failure: the stored distance is left
                // exactly as it was.
                return Err(());
            }
            self.distance = 0.0;
            Ok(())
        }
    }

    #[test]
    fn accumulates_downward_then_lands_in_horizon_order() {
        let mut w = World {
            move_on_land: true,
            ..World::default()
        };
        let landing = BlockPos::new(0, 63, 0);
        check_fall_damage(&mut w, -1.25, false, 7, landing).unwrap();
        check_fall_damage(&mut w, 0.5, false, 7, landing).unwrap();
        assert_eq!(w.distance, 1.25);
        // The landing step itself still accumulates before `fall_on`.
        check_fall_damage(&mut w, -2.75, true, 7, landing).unwrap();
        assert_eq!(w.events, [("fall_on", 4.0), ("hit_ground", 62.0)]);
        // `hit_ground` sees the post-`fall_on` position and support state,
        // not the movement phase's originals.
        assert_eq!(w.last_hit, Some((Vec3::new(9.0, 63.0, 9.0), 62)));
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn water_and_zero_distance_skip_landing_and_reset() {
        let mut w = World {
            in_water: true,
            ..World::default()
        };
        check_fall_damage(&mut w, -5.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.distance, 0.0);
        assert!(w.events.is_empty());
        // Clean zero: no landing and no reset callback.
        assert_eq!(w.resets, 0);
    }

    #[test]
    fn no_support_keeps_original_state_for_hit_ground() {
        let mut w = World {
            distance: 3.0,
            ..World::default()
        };
        check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 3.0), ("hit_ground", 7.0)]);
        assert_eq!(w.resets, 1);
    }

    #[test]
    fn fall_on_error_preserves_distance_and_skips_reset() {
        let mut w = World {
            distance: 3.0,
            fail_fall_on: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!(w.distance, 4.0);
        assert_eq!(w.events, [("fall_on", 4.0)]);
        assert_eq!(w.resets, 0);
    }

    #[test]
    fn post_fall_on_error_still_consumes_landing() {
        // `fall_on` already applied the landing; a failing support
        // lookup or `hit_ground` afterwards must not leave the
        // distance armed for the next grounded tick to re-apply.
        for fail_block_state in [false, true] {
            let mut w = World {
                distance: 3.0,
                support: Some(BlockPos::new(0, 62, 0)),
                fail_block_state,
                fail_hit_ground: !fail_block_state,
                ..World::default()
            };
            assert_eq!(
                check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO),
                Err(())
            );
            let want: &[(&str, f64)] = if fail_block_state {
                &[("fall_on", 4.0)]
            } else {
                &[("fall_on", 4.0), ("hit_ground", 62.0)]
            };
            assert_eq!(w.events, want);
            assert_eq!((w.distance, w.resets), (0.0, 1));
            // Next grounded tick: no second `fall_on`, and the
            // clean zero runs no second reset either.
            check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO).unwrap();
            assert_eq!(w.events, want);
            assert_eq!((w.distance, w.resets), (0.0, 1));
        }
    }

    #[test]
    fn reset_error_still_disarms_consumed_landing() {
        // `fall_on`/`hit_ground` succeeded but the reset failed
        // atomically: the distance must not stay armed, or the
        // next grounded tick re-runs `fall_on` and double-applies
        // the landing. The reset error still propagates.
        let mut w = World {
            distance: 3.0,
            fail_reset: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!(w.events, [("fall_on", 4.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        w.fail_reset = false;
        check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 4.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // Same for the no-landing reset: a failed reset must not
        // leave corrupt non-finite state stored for later ticks.
        let mut w = World {
            distance: f64::INFINITY,
            fail_reset: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert!(w.events.is_empty());
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn huge_finite_drop_saturates_instead_of_landing_infinite() {
        // `(float) dy` overflow: fall_on must get f64::MAX, the
        // same saturation the Bedrock wrappers apply, not infinity.
        let mut w = World {
            distance: 3.0,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0e39, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", f64::MAX), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // Corrupt non-finite stored state is not resurrected into
        // a MAX fall: it stays non-finite and the grounded reset
        // clears it without a landing callback.
        let mut w = World {
            distance: f64::NAN,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0e39, true, 7, BlockPos::ZERO).unwrap();
        assert!(w.events.is_empty());
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn non_finite_state_or_drop_never_lands_infinite() {
        // Corrupt `+inf` stored distance: no landing callback,
        // the grounded reset clears it (NaN already behaved so).
        let mut w = World {
            distance: f64::INFINITY,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO).unwrap();
        assert!(w.events.is_empty());
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // Corrupt `-inf` movement must not inflate a real 3-block
        // fall into the saturated MAX landing; the prior distance
        // is preserved and lands as itself.
        let mut w = World {
            distance: 3.0,
            ..World::default()
        };
        check_fall_damage(&mut w, f64::NEG_INFINITY, false, 7, BlockPos::ZERO)
            .unwrap();
        assert_eq!(w.distance, 3.0);
        check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 3.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn negative_stored_distance_does_not_offset_real_fall() {
        // Corrupt negative stored state reads as no fall (the
        // Bedrock wrapper's clamp), so it must not cancel the
        // drop that follows it: stored -5 plus a 1-block landing
        // step lands as 1.0, not as a still-negative no-landing.
        let mut w = World {
            distance: -5.0,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 1.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // Airborne accumulation likewise starts from 0, not -5:
        // two 2-block drops accumulate the full 4.0.
        let mut w = World {
            distance: -5.0,
            ..World::default()
        };
        check_fall_damage(&mut w, -2.0, false, 7, BlockPos::ZERO).unwrap();
        check_fall_damage(&mut w, -2.0, false, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.distance, 4.0);
        assert!(w.events.is_empty());
        // Clearing is not limited to downward ticks: an upward or
        // in-water airborne tick must not leave the corrupt
        // negative stored (the Bedrock wrapper normalizes it to
        // 0 on every tick), and the fall that follows still
        // counts from its first drop.
        for in_water in [false, true] {
            let mut w = World {
                in_water,
                distance: -5.0,
                ..World::default()
            };
            check_fall_damage(&mut w, 1.0, false, 7, BlockPos::ZERO).unwrap();
            assert_eq!(w.distance, 0.0, "in_water={in_water}");
            w.in_water = false;
            check_fall_damage(&mut w, -3.0, true, 7, BlockPos::ZERO).unwrap();
            assert_eq!(
                w.events,
                [("fall_on", 3.0), ("hit_ground", 7.0)],
                "in_water={in_water}"
            );
            assert_eq!((w.distance, w.resets), (0.0, 1));
        }
    }

    #[test]
    fn non_finite_stored_distance_clears_without_poisoning_the_fall() {
        // Corrupt non-finite state reads as no fall for that
        // tick (no accumulation, no landing -- matching
        // `bedrock_fall_distance_after_move` returning 0), but
        // it must not poison the rest of the fall: leaving NaN
        // stored made every later real drop stay NaN, so the
        // landing never ran `fall_on`. After the clearing tick,
        // accumulation resumes in full.
        for corrupt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut w = World {
                distance: corrupt,
                ..World::default()
            };
            check_fall_damage(&mut w, -2.0, false, 7, BlockPos::ZERO).unwrap();
            assert_eq!(w.distance, 0.0, "corrupt={corrupt}");
            check_fall_damage(&mut w, -2.0, false, 7, BlockPos::ZERO).unwrap();
            assert_eq!(w.distance, 2.0, "corrupt={corrupt}");
            check_fall_damage(&mut w, -2.0, true, 7, BlockPos::ZERO).unwrap();
            assert_eq!(
                w.events,
                [("fall_on", 4.0), ("hit_ground", 7.0)],
                "corrupt={corrupt}"
            );
            assert_eq!((w.distance, w.resets), (0.0, 1));
        }
        // Clearing also happens on an upward tick, so the fall
        // that follows counts from its first drop.
        let mut w = World {
            distance: f64::NAN,
            ..World::default()
        };
        check_fall_damage(&mut w, 1.0, false, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.distance, 0.0);
        check_fall_damage(&mut w, -3.0, false, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.distance, 3.0);
    }

    #[test]
    fn water_query_only_runs_for_a_downward_accumulation() {
        // Horizon short-circuits `dy < 0.0 && !isInWater()`: a
        // failing water lookup must not abort ticks whose result
        // never reads it. A grounded zero-`dy` landing still runs
        // `fall_on` and resets instead of leaving the distance
        // armed to inflate the next airborne fall.
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            ..World::default()
        };
        check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 3.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // An upward airborne tick preserves the fall, no error.
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            ..World::default()
        };
        check_fall_damage(&mut w, 1.0, false, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.distance, 3.0);
        assert!(w.events.is_empty());
        assert_eq!(w.resets, 0);
        // A corrupt stored distance skips accumulation anyway, so
        // its clearing/grounded-reset tick needs no query either.
        let mut w = World {
            distance: f64::NAN,
            fail_is_in_water: true,
            ..World::default()
        };
        check_fall_damage(&mut w, -2.0, true, 7, BlockPos::ZERO).unwrap();
        assert!(w.events.is_empty());
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // A real downward accumulation still needs the answer:
        // the error propagates, nothing accumulates or lands, and
        // the armed distance is preserved for a retry. Corrupt
        // negative state is already cleared by then, as above.
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, -1.0, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!(w.distance, 3.0);
        assert!(w.events.is_empty());
        assert_eq!(w.resets, 0);
        let mut w = World {
            distance: -5.0,
            fail_is_in_water: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, -1.0, false, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!(w.distance, 0.0);
    }

    #[test]
    fn sub_f32_resolution_drop_never_runs_water_query() {
        // `(float) dy` rounds a drop this small to `-0.0`, so
        // accumulation adds exactly nothing in or out of water:
        // a failing water lookup must not abort the tick. Before
        // this gate it did, and a grounded landing with a real
        // stored fall skipped `fall_on`/reset and stayed armed
        // to inflate the next airborne fall.
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0e-50, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 3.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
        // Airborne, the stored fall is preserved untouched, and
        // a clean zero stays clean (no reset either).
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            fail_reset: true,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0e-50, false, 7, BlockPos::ZERO).unwrap();
        assert_eq!((w.distance, w.resets), (3.0, 0));
        assert!(w.events.is_empty());
        let mut w = World {
            fail_is_in_water: true,
            fail_reset: true,
            ..World::default()
        };
        check_fall_damage(&mut w, -1.0e-50, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!((w.distance, w.resets), (0.0, 0));
        assert!(w.events.is_empty());
        // Boundary: the smallest cast-nonzero drop can still
        // accumulate, so it still queries and a failing lookup
        // still propagates with the distance preserved.
        assert_ne!((-1.4e-45f64) as f32, 0.0);
        let mut w = World {
            distance: 3.0,
            fail_is_in_water: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, -1.4e-45, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!(w.distance, 3.0);
        assert!(w.events.is_empty());
        assert_eq!(w.resets, 0);
    }

    #[test]
    fn clean_zero_grounded_tick_never_runs_fallible_reset() {
        // Regression: the grounded reset ran even when nothing
        // had fallen, so a failing reset aborted every grounded
        // tick (and every grounded mob paid the callback every
        // tick). Horizon resets only inside `fallDistance > 0`.
        for (dy, in_water) in [(0.0, false), (-5.0, true), (-1.0e-50, false)] {
            let mut w = World {
                in_water,
                fail_reset: true,
                ..World::default()
            };
            check_fall_damage(&mut w, dy, true, 7, BlockPos::ZERO).unwrap();
            assert_eq!((w.distance, w.resets), (0.0, 0), "dy={dy}");
            assert!(w.events.is_empty(), "dy={dy}");
        }
        // Corrupt stored state is not a clean zero: its reset
        // cleanup still runs and its error still propagates.
        let mut w = World {
            distance: -5.0,
            fail_reset: true,
            ..World::default()
        };
        assert_eq!(
            check_fall_damage(&mut w, 0.0, true, 7, BlockPos::ZERO),
            Err(())
        );
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn negative_zero_stored_distance_normalizes_without_reset() {
        // `-0.0` reads as the clean zero, so no branch rewrote
        // it: its sign persisted through upward, corrupt-`dy`,
        // in-water and grounded ticks alike, where the wrapper's
        // `max(0.0)` returns `+0.0` (`assert_eq!` cannot tell
        // the two zeroes apart, so pin the sign bit itself).
        assert!(!bedrock_fall_distance_after_move(-0.0, 0.0, false).is_sign_negative());
        for (dy, on_ground, in_water) in [
            (1.0, false, false),
            (f64::NAN, false, false),
            (-5.0, true, true),
            (0.0, true, false),
        ] {
            let mut w = World {
                in_water,
                distance: -0.0,
                // A clean zero owes no reset, sign or not: a
                // failing reset must not abort the grounded
                // ticks here.
                fail_reset: true,
                ..World::default()
            };
            check_fall_damage(&mut w, dy, on_ground, 7, BlockPos::ZERO).unwrap();
            assert_eq!(w.distance, 0.0, "dy={dy} on_ground={on_ground}");
            assert!(
                !w.distance.is_sign_negative(),
                "dy={dy} on_ground={on_ground}"
            );
            assert_eq!(w.resets, 0, "dy={dy} on_ground={on_ground}");
            assert!(w.events.is_empty(), "dy={dy} on_ground={on_ground}");
        }
        // Normalizing does not eat the fall that follows it.
        let mut w = World {
            distance: -0.0,
            ..World::default()
        };
        check_fall_damage(&mut w, -3.0, true, 7, BlockPos::ZERO).unwrap();
        assert_eq!(w.events, [("fall_on", 3.0), ("hit_ground", 7.0)]);
        assert_eq!((w.distance, w.resets), (0.0, 1));
    }

    #[test]
    fn bedrock_move_counts_landing_tick_and_reset_contact() {
        // The landing tick's actual drop counts, as in Horizon: a
        // 3.25 fall plus a final 0.75 drop lands as 4.0, not 3.25.
        assert_eq!(bedrock_fall_distance_after_move(3.25, -0.75, false), 4.0);
        // Upward movement never pays the fall back.
        assert_eq!(bedrock_fall_distance_after_move(3.25, 0.5, false), 3.25);
        // Water/flight contact resets the stored fall instead of
        // letting a pre-water fall land on the far shore.
        assert_eq!(bedrock_fall_distance_after_move(9.0, -1.0, true), 0.0);
        // Corrupt stored state reads as no fall.
        assert_eq!(
            bedrock_fall_distance_after_move(f64::NAN, -1.0, false),
            0.0
        );
        // Corrupt movement preserves the stored fall, matching
        // `check_fall_damage`: it neither inflates it to the
        // saturated MAX nor erases it before landing.
        assert_eq!(
            bedrock_fall_distance_after_move(9.0, f64::NEG_INFINITY, false),
            9.0
        );
        assert_eq!(
            bedrock_fall_distance_after_move(9.0, f64::INFINITY, false),
            9.0
        );
        assert_eq!(
            bedrock_fall_distance_after_move(9.0, f64::NAN, false),
            9.0
        );
        // Reset contact still wins over a corrupt movement tick.
        assert_eq!(
            bedrock_fall_distance_after_move(9.0, f64::NAN, true),
            0.0
        );
        assert_eq!(bedrock_fall_distance_after_move(-5.0, -1.0, false), 1.0);
        // Finite overflow saturates instead of reading as no fall:
        // Horizon's `(float) dy` cast turns a drop past `f32::MAX`
        // into infinity, and the old guard zeroed the total.
        assert_eq!(
            bedrock_fall_distance_after_move(3.0, -1.0e39, false),
            f64::MAX
        );
        assert_eq!(
            bedrock_fall_distance_after_move(f64::MAX, -1.0e39, false),
            f64::MAX
        );
        // A huge upward move still never pays the fall back.
        assert_eq!(
            bedrock_fall_distance_after_move(3.0, 1.0e39, false),
            3.0
        );
        // Non-negative `dy` fast path must stay identical to the
        // full accumulation path it skips: a zero/upward tick
        // preserves a real fall exactly, and corrupt negative
        // stored state still normalizes to 0 instead of being
        // preserved by the early return.
        assert_eq!(bedrock_fall_distance_after_move(3.25, 0.0, false), 3.25);
        assert_eq!(bedrock_fall_distance_after_move(-5.0, 0.0, false), 0.0);
        assert_eq!(bedrock_fall_distance_after_move(-5.0, 0.5, false), 0.0);
        // `-0.0` is not downward movement: no accumulation, and
        // the stored fall is preserved, not zeroed.
        assert_eq!(bedrock_fall_distance_after_move(3.25, -0.0, false), 3.25);
        // Grounded zero fast path must stay identical to the
        // full guards it skips: `+0.0` out (sign included) for
        // zero/upward/`+inf` movement and reset contact, while
        // a downward or `NaN` tick still runs the full path --
        // the drop accumulates, the corrupt tick preserves 0.
        assert_eq!(bedrock_fall_distance_after_move(0.0, 0.0, false), 0.0);
        assert!(!bedrock_fall_distance_after_move(-0.0, 0.5, false).is_sign_negative());
        assert_eq!(
            bedrock_fall_distance_after_move(0.0, f64::INFINITY, false),
            0.0
        );
        assert_eq!(bedrock_fall_distance_after_move(0.0, 0.0, true), 0.0);
        assert_eq!(bedrock_fall_distance_after_move(0.0, -1.0, false), 1.0);
        assert_eq!(bedrock_fall_distance_after_move(0.0, f64::NAN, false), 0.0);
    }

    #[test]
    fn bedrock_move_matches_check_fall_damage_accumulation() {
        // The wrapper's downward path inlines
        // `check_fall_damage`'s accumulation instead of running
        // it over a `Stored` world; pin the two together over
        // the edge cases where a hand-rolled copy would drift:
        // corrupt stored/movement state, the `(float) dy` cast
        // (rounding, underflow to zero, overflow to infinity),
        // and saturation at `f64::MAX`. Airborne and not in
        // water, matching the wrapper's reset-contact contract.
        let cases = [
            (3.25, -0.75),
            (3.25, 0.0),
            (3.25, 0.5),
            (-5.0, -1.0),
            (-5.0, f64::NAN),
            (f64::NAN, -2.0),
            (f64::INFINITY, -2.0),
            (f64::NEG_INFINITY, -2.0),
            (3.0, f64::NEG_INFINITY),
            (3.0, f64::INFINITY),
            (3.0, f64::NAN),
            (0.0, -1.0e-50),
            (0.0, -1.4e-45),
            (2.5, -16_777_217.0),
            (3.0, -1.0e39),
            (1.0e308, -1.0e307),
            (f64::MAX, -1.0),
            (0.0, f64::from(f32::MIN)),
        ];
        for (stored, dy) in cases {
            let mut w = World {
                distance: stored,
                ..World::default()
            };
            check_fall_damage(&mut w, dy, false, 7, BlockPos::ZERO).unwrap();
            assert_eq!(
                bedrock_fall_distance_after_move(stored, dy, false),
                w.distance,
                "stored={stored} dy={dy}"
            );
        }
        // Known values, so the table cannot drift together with
        // a broken accumulation: a drop below `f32` resolution
        // accumulates exactly nothing, and the cast rounds
        // 2^24+1 down to 2^24 before it is added.
        assert_eq!(
            bedrock_fall_distance_after_move(0.0, -1.0e-50, false),
            0.0
        );
        assert_eq!(
            bedrock_fall_distance_after_move(2.5, -16_777_217.0, false),
            16_777_218.5
        );
    }
}
