//! `Entity.baseTick`'s fluid step (Horizon copy, Bedrock-harmonized
//! through the provider trait): immersion update, water-entry splash
//! and fall reset, `wasTouchingWater` bookkeeping, then the water
//! and lava current pushes for an entity `isPushedByFluid`.
//!
//! Live production caller: the Bedrock mob tick, through
//! `entity_fluid::bedrock_immersion` (driven per tick from
//! `src/entities.rs::mob_immersion` with the mob's real velocity, so
//! the immersion verdict and current push land in production output).
//! That adapter is stateless, so its fall-reset/splash/`wasTouchingWater`
//! effects land in locals and are not production output. The stateful
//! `horizon_client::entities::update_entity_fluid_tick` path is not
//! production-wired: its only caller is the `#[cfg(test)]`
//! `PrimedTnt::tick` body, and the water-only wrapper reading
//! [`WATER_CURRENT_SCALE`] is likewise caller-less; the constant stays
//! `pub` only so that cross-crate wrapper still compiles. This module
//! is the single owner of the step's ordering and current scales:
//! `bedrock_immersion` delegates here instead of re-applying them.
use crate::entity_fluid::{
    CurrentTarget, EntityFluidInteraction, FluidInteractionError, FluidInteractionWorld, FluidTagId,
};
/// `Entity.baseTick` water current scale (`applyCurrentTo(WATER, …)`).
pub const WATER_CURRENT_SCALE: f64 = 0.014;
/// `Entity.baseTick` lava current scale in a fast-lava dimension.
const FAST_LAVA_CURRENT_SCALE: f64 = 0.007;
/// `Entity.baseTick` lava current scale outside a fast-lava dimension.
const SLOW_LAVA_CURRENT_SCALE: f64 = 0.0023333333333333335;
type WorldError<W> = <W as FluidInteractionWorld>::Error;
pub trait EntityFluidTickWorld:
    FluidInteractionWorld + CurrentTarget<Error = WorldError<Self>>
{
    fn is_pushed_by_fluid(&mut self) -> Result<bool, WorldError<Self>>;
    fn reset_fall_distance(&mut self) -> Result<(), WorldError<Self>>;
    fn was_touching_water(&self) -> bool;
    fn first_tick(&self) -> bool;
    fn water_splash(&mut self) -> Result<(), WorldError<Self>>;
    fn set_was_touching_water(&mut self, value: bool);
    fn fast_lava(&mut self) -> Result<bool, WorldError<Self>>;
}
/// The push predicate is queried twice: before resetting immersion state and
/// after water-entry effects. Water membership is captured before effects.
/// Provider failures do not skip the remaining independent steps
/// (vanilla runs them all): the first error is collected and reported
/// only after the current step has run. That includes the first push
/// query, which only gates current accumulation, never the scan or
/// the water-entry effects.
pub fn update<W: EntityFluidTickWorld>(
    interaction: &mut EntityFluidInteraction,
    world: &mut W,
    water: FluidTagId,
    lava: FluidTagId,
    budget: usize,
) -> Result<bool, FluidInteractionError<WorldError<W>>> {
    // A failed first push query must not skip the scan or the
    // water-entry effects: in vanilla the predicate only gates
    // current accumulation (`ignoreCurrent`), while immersion,
    // fall reset, splash and `wasTouchingWater` run regardless.
    // Treat the unknown answer as not pushed (accumulate nothing,
    // so no push can land on a guess), collect the error, and
    // report it after the independent steps below; aborting here
    // left `wasTouchingWater` stale, lost the fall reset, and
    // re-fired the splash on the next tick.
    let mut first_error = None;
    let ignore = match world.is_pushed_by_fluid() {
        Ok(pushed) => !pushed,
        Err(error) => {
            first_error = Some(error);
            true
        }
    };
    let changed = match interaction.update(world, ignore, budget) {
        Ok(changed) => changed,
        Err(scan_error) => {
            // A failed scan still aborts the remaining steps (its
            // immersion verdict is unreliable, and leaving
            // `wasTouchingWater` untouched lets the entry splash on
            // the retry tick instead of being recorded from a partial
            // scan), but it must not mask an earlier failure: every
            // other path in this step reports the first error, so a
            // first push-query failure collected above wins over the
            // scan error instead of being silently discarded by `?`.
            return Err(match first_error {
                Some(error) => FluidInteractionError::World(error),
                None => scan_error,
            });
        }
    };
    // A scan that found no fluid (`changed == false`: no box, the
    // fluid gate closed, or every cell empty/below the box) reset
    // every tracker height to zero and raised none, so
    // `is_in_fluid(water)` is necessarily false. Skip the tracker
    // scan (and its per-tracker tag queries) on dry ticks, the
    // common case; `wasTouchingWater` is still cleared below.
    let in_water = changed && interaction.is_in_fluid(world, water);
    // Record `wasTouchingWater` even when a water-entry effect fails:
    // propagating first left it stale, so the next tick re-fired the
    // splash for the same entry. The error still propagates, after
    // the bookkeeping and the independent current step below.
    let mut entry_error = None;
    if in_water {
        // `baseTick` splashes before it resets the fall distance, so
        // the splash provider still observes the entry fall state.
        // Both effects are attempted either way: a failing splash
        // must not skip the fall reset (nor a failing reset lose the
        // splash, which `wasTouchingWater` recorded below would
        // never re-fire), and the first failure in that order wins.
        if !world.was_touching_water() && !world.first_tick() {
            if let Err(error) = world.water_splash() {
                entry_error = Some(error);
            }
        }
        if let Err(error) = world.reset_fall_distance() {
            if entry_error.is_none() {
                entry_error = Some(error);
            }
        }
    }
    world.set_was_touching_water(in_water);
    // A failed entry effect must not also lose this tick's current
    // push: the push is independent of the fall reset/splash, and in
    // vanilla every step runs. Collect the first error and report it
    // only after the current step. (A scan error above still aborts:
    // without a completed scan the immersion verdict is unreliable.)
    if first_error.is_none() {
        first_error = entry_error;
    }
    match world.is_pushed_by_fluid() {
        Ok(true) => {
            // Horizon applies both currents unconditionally here (the
            // accumulator itself decides whether anything pushes) and
            // reads the dimension's fast-lava rule even when the entity
            // is dry or only in water; gating on `in_water`/`in_lava`
            // skipped those provider reads and any zero-height samples.
            if let Err(error) = interaction.apply_current(world, water, WATER_CURRENT_SCALE) {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
            match world.fast_lava() {
                Ok(fast) => {
                    let speed = if fast {
                        FAST_LAVA_CURRENT_SCALE
                    } else {
                        SLOW_LAVA_CURRENT_SCALE
                    };
                    // The two tags are distinct in every real caller; if a
                    // caller passes the same tag twice, its one accumulator
                    // must not be applied twice (the fast-lava read above
                    // still happens, in Horizon's order).
                    if lava != water {
                        if let Err(error) = interaction.apply_current(world, lava, speed) {
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        Ok(false) => {}
        Err(error) => {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(FluidInteractionError::World(error));
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_fluid::{FluidMembership, FluidSections};
    use crate::fluid::{FluidKind, FluidState};
    use horizon_core::geometry::{Aabb, Vec3};
    use horizon_core::position::BlockPos;
    use std::cell::Cell;

    #[derive(Debug)]
    struct ProviderError;

    const WATER: FluidTagId = FluidTagId(0);
    const LAVA: FluidTagId = FluidTagId(1);

    /// One cell of one fluid around a body at (0.2..0.8)³, flow +x.
    struct Body {
        kind: FluidKind,
        pushed: bool,
        second_pushed: Option<bool>,
        fast_lava: bool,
        was_touching: bool,
        first_tick: bool,
        fall_resets: u32,
        splashes: u32,
        entry_events: Vec<&'static str>,
        velocity: Vec3,
        push_queries: u32,
        fast_lava_queries: u32,
        fail_splash: bool,
        fail_reset: bool,
        fail_first_push: bool,
        tag_queries: Cell<u32>,
    }
    impl Body {
        fn new(kind: FluidKind) -> Self {
            Self {
                kind,
                pushed: true,
                second_pushed: None,
                fast_lava: false,
                was_touching: false,
                first_tick: false,
                fall_resets: 0,
                splashes: 0,
                entry_events: Vec::new(),
                velocity: Vec3::ZERO,
                push_queries: 0,
                fast_lava_queries: 0,
                fail_splash: false,
                fail_reset: false,
                fail_first_push: false,
                tag_queries: Cell::new(0),
            }
        }
    }
    impl FluidMembership for Body {
        fn fluid_in_tag(&self, kind: FluidKind, tag: FluidTagId) -> bool {
            self.tag_queries.set(self.tag_queries.get() + 1);
            if tag == WATER {
                matches!(kind, FluidKind::Water | FluidKind::FlowingWater)
            } else if tag == LAVA {
                matches!(kind, FluidKind::Lava | FluidKind::FlowingLava)
            } else {
                false
            }
        }
    }
    impl CurrentTarget for Body {
        type Error = ProviderError;
        fn is_player_class(&self) -> bool {
            false
        }
        fn velocity(&mut self) -> Result<Vec3, ProviderError> {
            Ok(self.velocity)
        }
        fn add_delta_movement(&mut self, delta: Vec3) -> Result<(), ProviderError> {
            self.velocity = self.velocity.add_vector(delta);
            Ok(())
        }
    }
    impl FluidInteractionWorld for Body {
        type Error = ProviderError;
        type Chunk = ();
        fn interaction_box(&mut self) -> Result<Option<Aabb>, ProviderError> {
            Ok(Some(Aabb::new(
                Vec3::new(0.2, 0.2, 0.2),
                Vec3::new(0.8, 0.8, 0.8),
            )))
        }
        fn loaded_chunk(&mut self, _: i32, _: i32) -> Result<Option<()>, ProviderError> {
            Ok(Some(()))
        }
        fn chunk_sections(&mut self, _: ()) -> Result<FluidSections<'_>, ProviderError> {
            Ok(FluidSections {
                minimum_section_y: 0,
                has_fluid: &[true],
            })
        }
        fn bounding_box_min_y(&self) -> f64 {
            0.2
        }
        fn block_x(&self) -> i32 {
            0
        }
        fn eye_y(&mut self) -> Result<f64, ProviderError> {
            Ok(0.65)
        }
        fn block_z(&self) -> i32 {
            0
        }
        fn fluid_state(&mut self, _: BlockPos) -> Result<FluidState, ProviderError> {
            Ok(FluidState::new(self.kind, 8, false))
        }
        fn fluid_height(&mut self, _: FluidState, _: BlockPos) -> Result<f32, ProviderError> {
            Ok(0.875)
        }
        fn camera_height(&mut self, _: FluidState, _: BlockPos) -> Result<f32, ProviderError> {
            Ok(0.875)
        }
        fn flow(&mut self, _: FluidState, _: BlockPos) -> Result<Vec3, ProviderError> {
            Ok(Vec3::new(1.0, 0.0, 0.0))
        }
    }
    impl EntityFluidTickWorld for Body {
        fn is_pushed_by_fluid(&mut self) -> Result<bool, ProviderError> {
            self.push_queries += 1;
            if self.push_queries == 1 && self.fail_first_push {
                return Err(ProviderError);
            }
            Ok(if self.push_queries == 2 {
                self.second_pushed.unwrap_or(self.pushed)
            } else {
                self.pushed
            })
        }
        fn reset_fall_distance(&mut self) -> Result<(), ProviderError> {
            self.fall_resets += 1;
            self.entry_events.push("reset_fall");
            if self.fail_reset {
                Err(ProviderError)
            } else {
                Ok(())
            }
        }
        fn was_touching_water(&self) -> bool {
            self.was_touching
        }
        fn first_tick(&self) -> bool {
            self.first_tick
        }
        fn water_splash(&mut self) -> Result<(), ProviderError> {
            self.splashes += 1;
            self.entry_events.push("splash");
            if self.fail_splash {
                Err(ProviderError)
            } else {
                Ok(())
            }
        }
        fn set_was_touching_water(&mut self, value: bool) {
            self.was_touching = value;
        }
        fn fast_lava(&mut self) -> Result<bool, ProviderError> {
            self.fast_lava_queries += 1;
            Ok(self.fast_lava)
        }
    }

    fn run(body: &mut Body) -> bool {
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        update(&mut interaction, body, WATER, LAVA, 4096).unwrap()
    }

    /// Entering water after the first tick: fall forgotten, one splash,
    /// `wasTouchingWater` set, and the +x current pushes at 0.014.
    #[test]
    fn entering_water_splashes_resets_fall_and_pushes_at_water_scale() {
        let mut body = Body::new(FluidKind::Water);
        assert!(run(&mut body));
        assert_eq!(body.fall_resets, 1);
        assert_eq!(body.splashes, 1);
        assert!(body.was_touching);
        assert_eq!(body.push_queries, 2, "push predicate asked twice");
        assert!((body.velocity.x - 0.014).abs() < 1e-12, "{}", body.velocity.x);
    }

    /// `baseTick` order on water entry: the splash fires before the
    /// fall distance is reset, so the splash provider observes the
    /// entry fall state. A failure in either effect still attempts
    /// the other, in that same order.
    #[test]
    fn water_entry_splashes_before_resetting_fall() {
        let mut body = Body::new(FluidKind::Water);
        run(&mut body);
        assert_eq!(body.entry_events, ["splash", "reset_fall"]);

        let mut splash_fails = Body::new(FluidKind::Water);
        splash_fails.fail_splash = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(update(&mut interaction, &mut splash_fails, WATER, LAVA, 4096).is_err());
        assert_eq!(splash_fails.entry_events, ["splash", "reset_fall"]);
        assert_eq!(splash_fails.fall_resets, 1, "reset not skipped");

        let mut reset_fails = Body::new(FluidKind::Water);
        reset_fails.fail_reset = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(update(&mut interaction, &mut reset_fails, WATER, LAVA, 4096).is_err());
        assert_eq!(reset_fails.entry_events, ["splash", "reset_fall"]);
        assert_eq!(reset_fails.splashes, 1, "splash not lost");
    }

    /// Already touching, or the first tick: no splash. Not pushed by
    /// fluid: immersion still tracked, but no current is applied.
    #[test]
    fn no_splash_when_touching_or_first_tick_and_no_push_when_unpushed() {
        let mut touching = Body::new(FluidKind::Water);
        touching.was_touching = true;
        run(&mut touching);
        assert_eq!(touching.splashes, 0);
        assert_eq!(touching.fall_resets, 1);

        let mut first = Body::new(FluidKind::Water);
        first.first_tick = true;
        run(&mut first);
        assert_eq!(first.splashes, 0);
        assert!(first.was_touching);

        let mut unpushed = Body::new(FluidKind::Water);
        unpushed.pushed = false;
        run(&mut unpushed);
        assert_eq!(unpushed.velocity, Vec3::ZERO);
        assert!(unpushed.was_touching, "immersion state still updates");
    }

    /// Lava: no fall reset or splash, `wasTouchingWater` cleared, and
    /// the current scale follows the fast-lava rule (0.007 / 0.002333…).
    /// A still body in slow lava is lifted to the accumulator's 0.0045
    /// minimum; a body already moving horizontally takes the raw
    /// 0.002333… scale.
    #[test]
    fn lava_pushes_at_the_fast_lava_scale_without_water_effects() {
        let mut slow = Body::new(FluidKind::Lava);
        slow.was_touching = true;
        run(&mut slow);
        assert_eq!(slow.fall_resets, 0);
        assert_eq!(slow.splashes, 0);
        assert!(!slow.was_touching);
        assert!(
            (slow.velocity.x - 0.0045).abs() < 1e-12,
            "still body lifted to the minimum: {}",
            slow.velocity.x
        );

        let mut moving = Body::new(FluidKind::Lava);
        moving.velocity = Vec3::new(0.01, 0.0, 0.0);
        run(&mut moving);
        assert!(
            (moving.velocity.x - 0.01 - SLOW_LAVA_CURRENT_SCALE).abs() < 1e-15,
            "{}",
            moving.velocity.x
        );

        let mut fast = Body::new(FluidKind::Lava);
        fast.fast_lava = true;
        run(&mut fast);
        assert!(
            (fast.velocity.x - FAST_LAVA_CURRENT_SCALE).abs() < 1e-12,
            "{}",
            fast.velocity.x
        );
    }

    /// Both currents are applied unconditionally for a pushed entity:
    /// the fast-lava rule is read even in plain water (and dry), as
    /// Horizon's `baseTick` evaluates it before `applyCurrentTo(LAVA)`.
    #[test]
    fn fast_lava_rule_is_read_even_outside_lava() {
        let mut wet = Body::new(FluidKind::Water);
        run(&mut wet);
        assert_eq!(wet.fast_lava_queries, 1);
        assert!((wet.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12);

        let mut unpushed = Body::new(FluidKind::Water);
        unpushed.pushed = false;
        run(&mut unpushed);
        assert_eq!(unpushed.fast_lava_queries, 0, "not pushed: no current step");
    }

    /// Dry tick: no fall reset or splash, stale `wasTouchingWater`
    /// cleared, no push, but a pushed entity still reads the
    /// fast-lava rule (both currents are evaluated unconditionally).
    #[test]
    fn dry_tick_clears_touching_without_effects() {
        let mut body = Body::new(FluidKind::Empty);
        body.was_touching = true;
        assert!(!run(&mut body));
        assert_eq!(body.fall_resets, 0);
        assert_eq!(body.splashes, 0);
        assert!(!body.was_touching);
        assert_eq!(body.velocity, Vec3::ZERO);
        assert_eq!(body.fast_lava_queries, 1);

        // Wet tick, then dry tick on the same interaction: the scan
        // reports no fluid and has reset every tracker height, so
        // the water-membership scan is skipped entirely (no tag
        // queries against the retained trackers), while
        // `wasTouchingWater` still clears and the current step
        // still reads the fast-lava rule without pushing.
        let mut body = Body::new(FluidKind::Water);
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap());
        assert!(body.was_touching);
        assert!(body.tag_queries.get() > 0, "wet tick queries tags");
        let wet_velocity = body.velocity;
        body.kind = FluidKind::Empty;
        body.tag_queries.set(0);
        assert!(!update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap());
        assert_eq!(body.tag_queries.get(), 0, "dry tick skips the tracker scan");
        assert!(!body.was_touching, "touching still cleared on the dry tick");
        assert_eq!(body.splashes, 1, "no splash leaving the water");
        assert_eq!(body.velocity, wet_velocity, "no push on the dry tick");
        assert_eq!(body.fast_lava_queries, 2, "current step still entered");
    }

    /// The push predicate is genuinely asked twice, with different
    /// jobs: the first answer decides whether currents accumulate
    /// during the scan, the second whether they are applied. A flip
    /// either way therefore pushes nothing, while water-entry
    /// effects still happen.
    #[test]
    fn push_predicate_flip_between_queries_pushes_nothing() {
        let mut late = Body::new(FluidKind::Water);
        late.pushed = false;
        late.second_pushed = Some(true);
        run(&mut late);
        assert_eq!(late.velocity, Vec3::ZERO, "nothing accumulated");
        assert_eq!(late.fast_lava_queries, 1, "apply step still entered");
        assert_eq!(late.splashes, 1);

        let mut early = Body::new(FluidKind::Water);
        early.second_pushed = Some(false);
        run(&mut early);
        assert_eq!(early.velocity, Vec3::ZERO, "accumulated, never applied");
        assert_eq!(early.fast_lava_queries, 0);
        assert_eq!(early.splashes, 1);
    }

    /// Passing the same tag for water and lava applies its single
    /// accumulator once, not twice.
    #[test]
    fn identical_water_and_lava_tags_apply_current_once() {
        let mut body = Body::new(FluidKind::Water);
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        update(&mut interaction, &mut body, WATER, WATER, 4096).unwrap();
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "{}",
            body.velocity.x
        );
        assert_eq!(body.fast_lava_queries, 1);
    }

    /// A failing splash provider still records `wasTouchingWater`:
    /// the error propagates, but the next tick must not splash again
    /// for the same water entry.
    #[test]
    fn splash_failure_still_records_touching_water() {
        let mut body = Body::new(FluidKind::Water);
        body.fail_splash = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut body, WATER, LAVA, 4096),
            Err(FluidInteractionError::World(ProviderError))
        ));
        assert_eq!(body.splashes, 1);
        assert!(body.was_touching, "entry recorded despite the failure");
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "current push not lost to the splash failure: {}",
            body.velocity.x
        );

        body.fail_splash = false;
        update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap();
        assert_eq!(body.splashes, 1, "no duplicate splash on the retry tick");
    }

    /// A failing fall-reset provider must not suppress the water-entry
    /// splash: `wasTouchingWater` is recorded despite the error, so
    /// skipping the splash here would lose it for this entry entirely.
    /// The reset error still propagates, after the current push lands.
    #[test]
    fn fall_reset_failure_still_splashes_once() {
        let mut body = Body::new(FluidKind::Water);
        body.fail_reset = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut body, WATER, LAVA, 4096),
            Err(FluidInteractionError::World(ProviderError))
        ));
        assert_eq!(body.fall_resets, 1);
        assert_eq!(body.splashes, 1, "splash not suppressed by reset failure");
        assert!(body.was_touching);
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "current push not lost to the reset failure: {}",
            body.velocity.x
        );

        body.fail_reset = false;
        update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap();
        assert_eq!(body.splashes, 1, "no duplicate splash on the retry tick");
    }

    /// Both entry effects failing still records the entry and lands
    /// the current push; only the first error is reported.
    #[test]
    fn both_entry_effects_failing_still_pushes_current() {
        let mut body = Body::new(FluidKind::Water);
        body.fail_reset = true;
        body.fail_splash = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut body, WATER, LAVA, 4096),
            Err(FluidInteractionError::World(ProviderError))
        ));
        assert_eq!(body.fall_resets, 1);
        assert_eq!(body.splashes, 1);
        assert!(body.was_touching);
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "current push survives both entry failures: {}",
            body.velocity.x
        );
        assert_eq!(body.fast_lava_queries, 1, "current step ran to the end");
    }

    /// A failing first push query must not skip the scan or the
    /// water-entry effects: the predicate only gates current
    /// accumulation, so immersion, fall reset, splash and
    /// `wasTouchingWater` still land, nothing pushes on a guessed
    /// answer, and the error is reported after those steps. The
    /// next tick must not splash again for the same entry.
    #[test]
    fn first_push_query_failure_still_records_water_entry() {
        let mut body = Body::new(FluidKind::Water);
        body.fail_first_push = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut body, WATER, LAVA, 4096),
            Err(FluidInteractionError::World(ProviderError))
        ));
        assert_eq!(body.fall_resets, 1, "fall reset not lost");
        assert_eq!(body.splashes, 1, "splash not lost");
        assert!(body.was_touching, "entry recorded despite the failure");
        assert_eq!(body.velocity, Vec3::ZERO, "nothing accumulated, no push");
        assert_eq!(body.push_queries, 2, "second query still asked");
        assert_eq!(body.fast_lava_queries, 1, "current step still entered");

        body.fail_first_push = false;
        update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap();
        assert_eq!(body.splashes, 1, "no duplicate splash on the retry tick");
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "push resumes once the predicate answers: {}",
            body.velocity.x
        );
    }

    /// A scan failure after a failed first push query reports the
    /// first error, not the scan's: every other path in this step
    /// reports the earliest failure, and `?` on the scan silently
    /// discarded the collected push-query error. The aborted scan
    /// still records nothing (its verdict is unreliable), so the
    /// entry splashes exactly once on the retry tick; a scan
    /// failure with no earlier error still reports its own error.
    #[test]
    fn scan_failure_does_not_mask_first_push_query_failure() {
        let mut body = Body::new(FluidKind::Water);
        body.fail_first_push = true;
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut body, WATER, LAVA, 0),
            Err(FluidInteractionError::World(ProviderError))
        ));
        assert_eq!(body.fall_resets, 0, "no entry effects from a failed scan");
        assert_eq!(body.splashes, 0);
        assert!(!body.was_touching, "entry not recorded from a partial scan");
        assert_eq!(body.velocity, Vec3::ZERO, "no push from a failed scan");
        assert_eq!(body.push_queries, 1, "second query not asked after abort");
        assert_eq!(body.fast_lava_queries, 0, "current step not entered");

        body.fail_first_push = false;
        update(&mut interaction, &mut body, WATER, LAVA, 4096).unwrap();
        assert_eq!(body.splashes, 1, "entry splashes once on the retry tick");
        assert!(body.was_touching);
        assert!(
            (body.velocity.x - WATER_CURRENT_SCALE).abs() < 1e-12,
            "push lands once the scan succeeds: {}",
            body.velocity.x
        );

        let mut scan_only = Body::new(FluidKind::Water);
        let mut interaction = EntityFluidInteraction::new([WATER, LAVA]);
        assert!(matches!(
            update(&mut interaction, &mut scan_only, WATER, LAVA, 0),
            Err(FluidInteractionError::BudgetExceeded)
        ));
    }
}
