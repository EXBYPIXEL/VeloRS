//! Hunger, saturation, exhaustion and server-side natural regeneration.
//!
//! Wired production surface (grep-verified in the live tree):
//! `eat_properties` (food_properties `on_consume_stored` from the
//! server eat completion; gameplay `food_after_eat` from player
//! `eat_food` and the peaceful refill), `add_exhaustion`
//! (player_food `bedrock_exhaustion_after` via gameplay
//! `exhaustion_after`; server_player_damage), `needs_food` /
//! `has_enough_food` (player_food `bedrock_*` guards via
//! gameplay/items), and `tick` in drain-only form (gameplay
//! `exhaustion_drain_plan`, natural regeneration off, timer
//! primed 0, from player `tick_survival`) plus its starvation
//! branch (gameplay `starvation_damage`, timer primed 79, via
//! `vitals_timer_plan`).
//! NOT wired: `eat` (the modifier form; the adapter's
//! zero-caller `eat_with_modifier` recomputes the gain itself
//! instead of calling it) and `tick`'s two natural-regeneration
//! heal branches (live regen is `vitals_timer_plan`'s 80-tick
//! heal; there is no live saturation fast-regen). Those are
//! copied Horizon surface only -- do not claim them as live
//! output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}
#[derive(Clone, Copy, Debug)]
pub struct FoodData {
    pub food: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub timer: i32,
}
impl Default for FoodData {
    fn default() -> Self {
        Self {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
        }
    }
}
#[inline]
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    // Speed: the builtin clamp compiles to branch-free
    // min/max instructions, where the former hand-rolled
    // Java-Math.min/max helpers paid two NaN checks and a
    // signed-zero check per call on this per-tick path.
    // Bit-identical at every call site here: bounds are
    // always finite with lo <= hi (0..=20, 0..=40, or
    // 0..=food with food already clamped 0..=20), so the
    // builtin's lo > hi / NaN-bound panic is unreachable,
    // and a NaN value still propagates as NaN. The two
    // other former helper sites are likewise NaN-free by
    // sanitize (drain `max(saturation - 1, 0)` and fast
    // regeneration `min(saturation_level, 6)`), so they use
    // the builtin min/max directly.
    // Bedrock harmonization: a clamped zero is +0.0, never
    // -0.0. Raw, a stored -0.0 saturation/exhaustion (or a
    // -0.0 gain/charge) survived every owner clamp here --
    // `-0.0 < 0.0` is false and `min(-0.0, hi)` is -0.0 -- so
    // `eat_properties`, `add_exhaustion` and `tick` handed
    // sign-flipped zero back to player state, the one
    // boundary that did not canonicalize it (the
    // `bedrock_exhaustion_after` projection and food storage
    // both fold -0.0 to +0.0). Speed: `+ 0.0` does that
    // fold branch-free -- IEEE round-to-nearest makes
    // `-0.0 + 0.0` exactly `+0.0`, while every nonzero
    // finite value (subnormals included), both infinities
    // and NaN pass through bit-identical -- where the
    // former `if r == 0.0` paid a compare and a select on
    // every call of this per-tick path.
    v.clamp(lo, hi) + 0.0
}
impl FoodData {
    /// Modifier form of `eat_properties`. No production caller
    /// (see module docs); kept as copied Horizon surface.
    pub fn eat(&mut self, nutrition: i32, saturation_modifier: f32) {
        self.eat_properties(nutrition, nutrition as f32 * saturation_modifier * 2.0);
    }
    #[inline]
    pub fn eat_properties(&mut self, nutrition: i32, saturation: f32) {
        // Bedrock harmonization of Horizon's eat: stored hunger is
        // clamped to the vanilla 0..=20 invariant and the addition
        // saturates, so a corrupt huge nutrition (or corrupt stored
        // hunger) caps at 20 instead of wrapping past it and
        // clamping to 0 -- eating must never starve the player.
        // A NaN saturation gain is no gain and a NaN stored
        // saturation reads as 0, so neither poisons the bar for
        // good; infinite gain still caps at the new hunger level,
        // exactly as Horizon. Stored saturation is invariant-
        // clamped to 0..=20 before the gain lands (the same
        // pre-clamp `tick` applies): raw, a corrupt negative
        // stored value ate this food's gain, a corrupt huge one
        // absorbed a negative gain, and opposite infinities
        // summed to NaN and poisoned the bar despite the NaN
        // guards. The 20 cap (not the integer hunger) keeps a
        // fractional-hunger restore's saturation intact.
        // Identical for every valid state.
        self.food = self
            .food
            .clamp(0, 20)
            .saturating_add(nutrition)
            .clamp(0, 20);
        // Speed: `max(0.0).min(20.0)` folds NaN to +0.0
        // itself (as in `sanitize`), so the former `is_nan`
        // branch and clamp's `+ 0.0` fold are gone here too.
        // Bit-identical for NaN, -0.0, both infinities,
        // subnormals and every in-range value.
        let stored = self.saturation.max(0.0).min(20.0);
        let gain = if saturation.is_nan() {
            0.0
        } else {
            saturation
        };
        self.saturation = clamp(gain + stored, 0.0, self.food as f32);
    }
    #[inline]
    pub fn add_exhaustion(&mut self, value: f32) {
        // Horizon's `min(exhaustion + value, 40)` with the Bedrock
        // 0..=40 invariant kept at the owner: a NaN charge is a
        // no-op and a NaN stored value reads as 0, instead of the
        // sum poisoning exhaustion to NaN permanently (it would
        // never reach the drain gate again). The stored value is
        // invariant-clamped before the charge lands (as
        // `bedrock_exhaustion_after` and `tick` already do): raw,
        // opposite infinities summed to NaN past the NaN guards,
        // and a corrupt stored 99 absorbed a -10 charge that
        // should have brought the capped 40 down to 30.
        // Identical for every valid state.
        // Speed: same branch-free NaN/-0.0 fold as
        // `eat_properties` and `sanitize` -- `max(0.0)`
        // returns +0.0 for NaN and -0.0 alike, so the
        // former `is_nan` branch is gone. Bit-identical
        // for every stored value.
        let current = self.exhaustion.max(0.0).min(40.0);
        // `current` is already invariant-clamped (and +0.0-
        // canonical) above, so a NaN charge assigns it
        // directly instead of paying a second identical
        // clamp; bit-identical either way.
        self.exhaustion = if value.is_nan() {
            current
        } else {
            clamp(current + value, 0.0, 40.0)
        };
    }
    #[inline]
    pub fn has_enough_food(&self) -> bool {
        // Integer compare: identical to `food as f32 > 6.0`
        // for every i32 (the cast is monotonic and 6/7 are
        // exact), without the int-to-float conversion on
        // this per-tick guard path.
        self.food > 6
    }
    #[inline]
    pub fn needs_food(&self) -> bool {
        self.food < 20
    }
    /// Owner invariant for every field, applied on entry to
    /// the drain/regen logic and again on every exit from
    /// `tick` (see there).
    fn sanitize(&mut self) {
        // Corrupt NaN state reads as empty rather than disabling
        // the drain (NaN exhaustion) or draining hunger past a
        // NaN saturation that should have absorbed the point.
        // Corrupt out-of-range state must not lock the drain:
        // infinite exhaustion stayed infinite after `-= 4.0`
        // and infinite saturation absorbed a point per tick
        // forever, so hunger never drained again; negative
        // exhaustion/saturation and hunger outside 0..=20 are
        // likewise outside every caller's invariant (the live
        // drain caller clamps hunger 0..=20, saturation
        // 0..=hunger, exhaustion 0..=40 before each call, and
        // the starvation caller primes food 0 / saturation 0 /
        // exhaustion 0), so clamping here is identical for
        // every wired state. Saturation caps at 20, not at the
        // integer hunger: a fractional-hunger restore can
        // legitimately carry saturation up to that fraction
        // above the truncated hunger points.
        self.food = self.food.clamp(0, 20);
        // Speed: `max(0.0).min(hi)` folds NaN to +0.0 itself
        // (Rust `max` returns the non-NaN operand, and +0.0
        // for a -0.0 input), so the former two `is_nan`
        // branches and clamp's `+ 0.0` fold are gone from
        // this twice-per-tick path (entry and exit sanitize).
        // Bit-identical for NaN, -0.0, both infinities,
        // subnormals and every in-range value.
        self.saturation = self.saturation.max(0.0).min(20.0);
        self.exhaustion = self.exhaustion.max(0.0).min(40.0);
        // A corrupt negative timer (read_nbt takes foodTickTimer
        // unclamped, and storage round-trips it) is outside
        // Horizon's invariant -- the timer only counts up from
        // 0 and resets to 0 -- and stalled regen/starvation by
        // its magnitude before the first increment could fire.
        // Floor it at 0; wired callers prime 0/79, so identical
        // for every wired state.
        self.timer = self.timer.max(0);
    }
    pub fn tick<W: FoodWorld>(&mut self, world: &mut W) -> Result<(), W::Error> {
        let result = self.tick_inner(world);
        // The trait contract lets callbacks mutate food state,
        // and the entry sanitize inside `tick_inner` runs
        // before the natural-regeneration / is-hurt / heal /
        // health / starvation callbacks: a mutating callback
        // (or one that mutates and then errors) handed NaN /
        // infinite / out-of-range state straight back to the
        // caller, which assigns and persists it between ticks,
        // defeating the owner invariant every other entry
        // point keeps. Re-sanitize on every exit, Ok or Err;
        // valid callback mutations survive, and the wired
        // adapters never mutate, so this is identical for
        // every wired state.
        self.sanitize();
        result
    }
    fn tick_inner<W: FoodWorld>(&mut self, world: &mut W) -> Result<(), W::Error> {
        // Entry snapshot before the first query callbacks:
        // `level` / `difficulty` ran before the entry
        // sanitize and the drain, so a mutating query decided
        // this tick's drain and branch outright -- zeroing
        // food, priming exhaustion and the timer inside
        // `level` turned a fed tick into a drain plus a
        // same-tick starvation hit, the one decision path the
        // branch/timer snapshots below (taken after the
        // drain) could not cover. Every field is a drain or
        // branch decision input, so the whole sanitized entry
        // state is restored once both queries finish, error
        // exits included (mirroring the timer restore below);
        // the queries' return values still decide exactly as
        // before. Identical for the wired pure adapter.
        self.sanitize();
        let entry = *self;
        let level = match world.level(self) {
            Ok(level) => level,
            Err(error) => {
                *self = entry;
                return Err(error);
            }
        };
        let difficulty = match world.difficulty(level, self) {
            Ok(difficulty) => difficulty,
            Err(error) => {
                *self = entry;
                return Err(error);
            }
        };
        *self = entry;
        // Bedrock harmonization: Bedrock drains at exhaustion
        // >= 4.0 where Java/Horizon use > 4.0, so exactly 4.0
        // accumulated exhaustion spends a saturation/hunger
        // point this tick. The live drain caller previously
        // honoured this with a 1-ulp bump of exactly-4.0 state;
        // that duplicate workaround is deleted and the gate
        // lives here, at the owner.
        if self.exhaustion >= 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if difficulty != Difficulty::Peaceful {
                self.food = self.food.saturating_sub(1).max(0);
            }
        }
        // Branch-selection snapshot, taken after the drain and
        // before any further query callback: the trait contract
        // lets callbacks mutate food state, and the branch
        // conditions below read `self.food` after the
        // natural-regeneration and is-hurt queries, so a
        // mutating query flipped the whole tick's branch -- a
        // full-food regeneration tick whose is-hurt callback
        // zeroed food fell through both regeneration branches
        // into starvation (and hit the same tick with the
        // timer primed), and a starving tick whose
        // natural-regeneration callback raised food to 20
        // regenerated instead of starving. Difficulty is
        // already snapshotted the same way above. Valid
        // callback mutations still land in state (exit
        // sanitize clamps them); they just cannot re-decide a
        // branch this tick already entered. Identical for the
        // wired pure adapter.
        // The timer is snapshotted with them: it was the one
        // decision input still read after the query
        // callbacks, so a natural-regeneration callback
        // priming it to 79 fired starvation (or slow
        // regeneration) the same tick from a timer of 0, an
        // is-hurt callback priming it to 9 fired fast
        // regeneration instantly, and zeroing it stalled a
        // primed heal/starvation hit. It is restored once
        // the queries finish (and on their error exits,
        // where exit sanitize alone left a mutated
        // `i32::MAX` timer primed to fire next tick);
        // effect callbacks still see and are overwritten by
        // the branch's own timer writes exactly as before.
        let food_level = self.food;
        let saturation_level = self.saturation;
        let saturation_positive = saturation_level > 0.0;
        let timer_snapshot = self.timer;
        let regenerate = match world.natural_regeneration(level, self) {
            Ok(regenerate) => regenerate,
            Err(error) => {
                self.timer = timer_snapshot;
                return Err(error);
            }
        };
        // Timer increments saturate, never wrap: a corrupt
        // `i32::MAX` timer (read_nbt takes it unclamped) wrapped
        // negative and stalled regen/starvation for ~2^31 ticks
        // instead of firing and resetting. Wired callers prime
        // 0 (drain) / 79 (starvation), so this is identical
        // for every wired state.
        // One is-hurt snapshot for both regeneration branches:
        // the fast branch queried it whenever saturation was
        // positive, then the slow branch queried it again
        // whenever the fast branch fell through (food 18..=19,
        // or not hurt at full food), so a callback returning a
        // changed value -- or erroring -- on the second read
        // suppressed/aborted slow regeneration the first read
        // had already justified, the same double-read defect
        // the starvation health snapshot below fixes. The
        // query still fires exactly where the first branch
        // fired it (regeneration on, saturation positive, even
        // below food 18) and, with no saturation, only where
        // the slow branch fired it (food >= 18); the saturation
        // predicate is the branch-selection snapshot above.
        // Identical for the wired pure adapter.
        let mut hurt = None;
        if regenerate && saturation_positive {
            hurt = Some(match world.is_hurt(self) {
                Ok(hurt) => hurt,
                Err(error) => {
                    self.timer = timer_snapshot;
                    return Err(error);
                }
            });
        }
        // Resolve the slow branch's query here too: `hurt`
        // is still `None` only when saturation was not
        // positive, which already falsifies the fast branch,
        // so this fires exactly where the slow branch's own
        // query fired -- and lets the timer restore below
        // cover it as well.
        if regenerate && food_level >= 18 && hurt.is_none() {
            hurt = Some(match world.is_hurt(self) {
                Ok(hurt) => hurt,
                Err(error) => {
                    self.timer = timer_snapshot;
                    return Err(error);
                }
            });
        }
        self.timer = timer_snapshot;
        if regenerate && saturation_positive && hurt == Some(true) && food_level >= 20 {
            self.timer = self.timer.saturating_add(1);
            if self.timer >= 10 {
                // The amount is the branch-selection
                // saturation snapshot, not a re-read after
                // the query callbacks, which the trait
                // contract lets mutate state past the entry
                // sanitize: a negative/NaN saturation there
                // zeroed a heal the entry state justified,
                // and an inflated one (99 from an entry 5)
                // raised the heal and its exhaustion charge
                // to the 6 cap the entry state never had.
                // The snapshot is entry-sanitized to
                // 0..=20, so the vanilla cap is the only
                // clamp left; identical for the wired pure
                // adapter. The mutation itself still lands
                // in state, exit-sanitized.
                let amount = saturation_level.min(6.0);
                world.heal(self, amount / 6.0)?;
                self.add_exhaustion(amount);
                self.timer = 0;
            }
        } else if regenerate && food_level >= 18 && hurt == Some(true) {
            self.timer = self.timer.saturating_add(1);
            if self.timer >= 80 {
                world.heal(self, 1.0)?;
                self.add_exhaustion(6.0);
                self.timer = 0;
            }
        } else if food_level <= 0 && difficulty != Difficulty::Peaceful {
            // Bedrock harmonization: Peaceful never starves.
            // Horizon's tick alone hurt a Peaceful player above
            // 10 hp whose food somehow reached 0 (command /
            // corrupt restore, before the peaceful refill), so
            // the live starvation caller had to guard Peaceful
            // before priming this branch; the boundary belongs
            // here, at the owner, like the Peaceful hunger-drain
            // guard above. Identical for every wired state (that
            // caller already excludes Peaceful); the timer now
            // resets via the else below instead of counting up
            // to a starvation hit on Peaceful.
            self.timer = self.timer.saturating_add(1);
            if self.timer >= 80 {
                // One health snapshot for the whole decision:
                // Horizon's pure `getHealth()` could be read
                // twice, but this trait's callback can mutate
                // state, return a changed value, or error, so
                // the second read could flip (or abort) a hit
                // the first read already justified on Normal,
                // and needlessly re-query on Easy. Identical
                // for the wired pure adapter.
                let health = world.health(self)?;
                if health > 10.0
                    || difficulty == Difficulty::Hard
                    || (health > 1.0 && difficulty == Difficulty::Normal)
                {
                    world.hurt_starvation(level, self, 1.0)?;
                }
                self.timer = 0;
            }
        } else {
            self.timer = 0;
        }
        Ok(())
    }
}
/// World hooks preserve short-circuit query order. Callbacks can mutate food
/// state; errors retain earlier writes and effects. The level is captured once.
pub trait FoodWorld {
    type Error;
    type Level: Copy;
    fn level(&mut self, food: &mut FoodData) -> Result<Self::Level, Self::Error>;
    fn difficulty(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
    ) -> Result<Difficulty, Self::Error>;
    fn natural_regeneration(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
    ) -> Result<bool, Self::Error>;
    fn is_hurt(&mut self, food: &mut FoodData) -> Result<bool, Self::Error>;
    fn heal(&mut self, food: &mut FoodData, amount: f32) -> Result<(), Self::Error>;
    fn health(&mut self, food: &mut FoodData) -> Result<f32, Self::Error>;
    /// Resolve the player's starvation damage source and dispatch hurtServer on
    /// the captured level; the native boolean hurt result is ignored.
    fn hurt_starvation(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
        amount: f32,
    ) -> Result<(), Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubWorld {
        difficulty: Difficulty,
        health: f32,
        events: Vec<f32>,
    }
    impl FoodWorld for StubWorld {
        type Error = std::convert::Infallible;
        type Level = ();
        fn level(&mut self, _food: &mut FoodData) -> Result<(), Self::Error> {
            Ok(())
        }
        fn difficulty(
            &mut self,
            _level: (),
            _food: &mut FoodData,
        ) -> Result<Difficulty, Self::Error> {
            Ok(self.difficulty)
        }
        fn natural_regeneration(
            &mut self,
            _level: (),
            _food: &mut FoodData,
        ) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn is_hurt(&mut self, _food: &mut FoodData) -> Result<bool, Self::Error> {
            Ok(self.health < 20.0)
        }
        fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), Self::Error> {
            self.events.push(amount);
            Ok(())
        }
        fn health(&mut self, _food: &mut FoodData) -> Result<f32, Self::Error> {
            Ok(self.health)
        }
        fn hurt_starvation(
            &mut self,
            _level: (),
            _food: &mut FoodData,
            amount: f32,
        ) -> Result<(), Self::Error> {
            self.events.push(-amount);
            Ok(())
        }
    }
    fn world(difficulty: Difficulty) -> StubWorld {
        StubWorld {
            difficulty,
            health: 20.0,
            events: Vec::new(),
        }
    }

    #[test]
    fn exactly_four_exhaustion_drains_saturation_first() {
        // Bedrock >= 4.0 gate (Horizon/Java > 4.0 left exactly
        // 4.0 unspent until the caller bumped it by 1 ulp).
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 4.0,
            timer: 0,
        };
        let mut w = world(Difficulty::Normal);
        food.tick(&mut w).unwrap();
        assert!(w.events.is_empty());
        assert_eq!((food.food, food.saturation, food.exhaustion), (20, 4.0, 0.0));
        // No saturation left: the point comes off hunger, except
        // on Peaceful where hunger never drains.
        let mut food = FoodData {
            food: 10,
            saturation: 0.0,
            exhaustion: 4.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!((food.food, food.exhaustion), (9, 0.0));
        let mut food = FoodData {
            food: 10,
            saturation: 0.0,
            exhaustion: 4.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Peaceful)).unwrap();
        assert_eq!((food.food, food.exhaustion), (10, 0.0));
        // Just below the gate nothing drains; NaN state heals.
        let mut food = FoodData {
            food: 10,
            saturation: f32::NAN,
            exhaustion: 3.9,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!((food.food, food.saturation), (10, 0.0));
    }

    #[test]
    fn eat_never_wraps_or_poisons() {
        let mut food = FoodData {
            food: 10,
            saturation: 0.0,
            ..Default::default()
        };
        food.eat_properties(i32::MAX, 5.0);
        assert_eq!((food.food, food.saturation), (20, 5.0));
        food.eat(i32::MAX, 0.8);
        assert_eq!((food.food, food.saturation), (20, 20.0));
        food.eat_properties(i32::MIN, 5.0);
        assert_eq!((food.food, food.saturation), (0, 0.0));
        // NaN gain is no gain; NaN stored saturation heals and
        // the real gain still lands.
        let mut food = FoodData {
            food: 10,
            saturation: f32::NAN,
            ..Default::default()
        };
        food.eat_properties(8, 12.8);
        assert_eq!((food.food, food.saturation), (18, 12.8));
        food.eat_properties(1, f32::NAN);
        assert_eq!((food.food, food.saturation), (19, 12.8));
        // Corrupt stored hunger clamps into the vanilla range.
        let mut food = FoodData {
            food: -100,
            saturation: 0.0,
            ..Default::default()
        };
        food.eat_properties(8, 12.8);
        assert_eq!((food.food, food.saturation), (8, 8.0));
        // Corrupt stored saturation is invariant-clamped before
        // the gain: negative stored no longer eats the gain, a
        // huge stored value no longer absorbs a negative gain,
        // and opposite infinities no longer sum to NaN.
        let mut food = FoodData {
            food: 10,
            saturation: -5.0,
            ..Default::default()
        };
        food.eat_properties(8, 12.8);
        assert_eq!((food.food, food.saturation), (18, 12.8));
        let mut food = FoodData {
            food: 10,
            saturation: 99.0,
            ..Default::default()
        };
        food.eat_properties(0, -15.0);
        assert_eq!((food.food, food.saturation), (10, 5.0));
        let mut food = FoodData {
            food: 10,
            saturation: f32::INFINITY,
            ..Default::default()
        };
        food.eat_properties(0, f32::NEG_INFINITY);
        assert_eq!((food.food, food.saturation), (10, 0.0));
        let mut food = FoodData {
            food: 10,
            saturation: f32::NEG_INFINITY,
            ..Default::default()
        };
        food.eat_properties(0, f32::INFINITY);
        assert_eq!((food.food, food.saturation), (10, 10.0));
    }

    #[test]
    fn tick_corrupt_state_cannot_lock_the_drain() {
        // Wired shapes: drain-only tick (regen off) and the
        // starvation branch. Infinite exhaustion/saturation
        // used to survive `-= 4.0` / `-= 1.0` forever.
        let mut food = FoodData {
            food: 99,
            saturation: f32::INFINITY,
            exhaustion: f32::INFINITY,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(
            (food.food, food.saturation, food.exhaustion),
            (20, 19.0, 36.0)
        );
        // Fractional saturation above truncated hunger points
        // (fractional-hunger restore) is preserved, not shaved.
        let mut food = FoodData {
            food: 19,
            saturation: 19.9,
            exhaustion: 4.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!((food.food, food.saturation), (19, 18.9));
        // Negative state clamps to the invariant floor; the
        // starvation timer then counts from a sane base.
        let mut food = FoodData {
            food: -5,
            saturation: -2.0,
            exhaustion: -1.0,
            timer: 0,
        };
        let mut w = world(Difficulty::Normal);
        food.tick(&mut w).unwrap();
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (0, 0.0, 0.0, 1)
        );
        assert!(w.events.is_empty());
        // A corrupt MAX timer fires starvation and resets
        // instead of wrapping negative and stalling.
        let mut food = FoodData {
            food: 0,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: i32::MAX,
        };
        let mut w = world(Difficulty::Normal);
        food.tick(&mut w).unwrap();
        assert_eq!(w.events, vec![-1.0]);
        assert_eq!(food.timer, 0);
        // A corrupt negative timer floors at 0 instead of
        // stalling starvation by its magnitude.
        let mut food = FoodData {
            food: 0,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: -1000,
        };
        let mut w = world(Difficulty::Normal);
        food.tick(&mut w).unwrap();
        assert_eq!(food.timer, 1);
        assert!(w.events.is_empty());
        // Peaceful never starves, even at food 0 with the
        // timer primed to fire and health above the Easy
        // floor: no hit, and the timer resets instead of
        // counting toward one.
        let mut food = FoodData {
            food: 0,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = world(Difficulty::Peaceful);
        food.tick(&mut w).unwrap();
        assert!(w.events.is_empty());
        assert_eq!(food.timer, 0);
    }

    #[test]
    fn food_guards_boundaries() {
        // Wired via player_food bedrock_* guards.
        let mut food = FoodData::default();
        food.food = 6;
        assert!(!food.has_enough_food());
        food.food = 7;
        assert!(food.has_enough_food());
        food.food = 19;
        assert!(food.needs_food());
        food.food = 20;
        assert!(!food.needs_food());
    }

    #[test]
    fn builtin_clamp_and_integer_guard_keep_extreme_semantics() {
        // Speed regression: `clamp` switched from hand-rolled
        // Java-Math.min/max helpers (NaN checks + signed-zero
        // check per call) to the builtin clamp, and
        // `has_enough_food` from `food as f32 > 6.0` to the
        // integer compare. Both must stay bit-identical at
        // the extremes the helpers were written for.
        assert!(clamp(f32::NAN, 0.0, 20.0).is_nan());
        assert_eq!(clamp(-0.0, 0.0, 20.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(clamp(f32::NEG_INFINITY, 0.0, 20.0).to_bits(), 0);
        assert_eq!(clamp(f32::INFINITY, 0.0, 20.0), 20.0);
        assert_eq!(clamp(99.0, 0.0, 40.0), 40.0);
        assert_eq!(clamp(19.9, 0.0, 20.0), 19.9);
        // The branch-free `+ 0.0` signed-zero fold is the
        // identity on every nonzero value, smallest normal
        // and subnormal included, and still folds a
        // below-range value to +0.0.
        assert_eq!(
            clamp(f32::MIN_POSITIVE, 0.0, 20.0).to_bits(),
            f32::MIN_POSITIVE.to_bits()
        );
        assert_eq!(clamp(f32::from_bits(1), 0.0, 20.0).to_bits(), 1);
        assert_eq!(clamp(f32::from_bits(0x8000_0001), 0.0, 20.0).to_bits(), 0);
        assert_eq!(clamp(5.0, 0.0, 0.0).to_bits(), 0);
        assert_eq!(clamp(-5.0, 0.0, 10.0).to_bits(), 0);
        // The drain's builtin max: fractional saturation
        // below 1 drains to +0.0 and hunger does not pay.
        let mut food = FoodData {
            food: 10,
            saturation: 0.5,
            exhaustion: 4.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(food.food, 10);
        assert_eq!(food.saturation.to_bits(), 0.0f32.to_bits());
        // Guard extremes: the integer compare agrees with
        // the former float cast at both i32 ends.
        let mut food = FoodData::default();
        food.food = i32::MAX;
        assert!(food.has_enough_food());
        assert!(!food.needs_food());
        food.food = i32::MIN;
        assert!(!food.has_enough_food());
        assert!(food.needs_food());
    }

    #[test]
    fn add_exhaustion_caps_floors_and_never_poisons() {
        let mut food = FoodData::default();
        food.add_exhaustion(39.0);
        food.add_exhaustion(5.0);
        assert_eq!(food.exhaustion, 40.0);
        food.add_exhaustion(f32::NAN);
        assert_eq!(food.exhaustion, 40.0);
        food.exhaustion = f32::NAN;
        food.add_exhaustion(2.5);
        assert_eq!(food.exhaustion, 2.5);
        // NaN stored plus a NaN charge reads as empty +0.0
        // (the NaN-charge path now assigns the already-
        // clamped current value directly).
        food.exhaustion = f32::NAN;
        food.add_exhaustion(f32::NAN);
        assert_eq!(food.exhaustion.to_bits(), 0);
        food.add_exhaustion(-10.0);
        assert_eq!(food.exhaustion, 0.0);
        food.add_exhaustion(f32::INFINITY);
        assert_eq!(food.exhaustion, 40.0);
        // Stored exhaustion invariant-clamps before the charge:
        // opposite infinities no longer sum to NaN, and a
        // corrupt stored 99 no longer absorbs a -10 charge.
        food.exhaustion = f32::INFINITY;
        food.add_exhaustion(f32::NEG_INFINITY);
        assert_eq!(food.exhaustion, 0.0);
        food.exhaustion = f32::NEG_INFINITY;
        food.add_exhaustion(f32::INFINITY);
        assert_eq!(food.exhaustion, 40.0);
        food.exhaustion = 99.0;
        food.add_exhaustion(-10.0);
        assert_eq!(food.exhaustion, 30.0);
    }

    #[test]
    fn signed_zero_state_canonicalizes_to_positive_zero() {
        // A stored -0.0 saturation/exhaustion used to survive
        // every owner clamp (`-0.0 < 0.0` is false,
        // `min(-0.0, hi)` is -0.0) and be handed back to
        // player state sign-flipped, unlike the
        // `bedrock_exhaustion_after` projection and food
        // storage, which fold -0.0 to +0.0.
        let mut food = FoodData {
            food: 10,
            saturation: -0.0,
            exhaustion: -0.0,
            timer: 0,
        };
        food.eat_properties(0, -0.0);
        assert_eq!(food.saturation.to_bits(), 0.0f32.to_bits());
        food.add_exhaustion(f32::NAN);
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        food.exhaustion = -0.0;
        food.add_exhaustion(-0.0);
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        // Tick likewise: -0.0 saturation does not absorb the
        // drain point (hunger pays it) and neither field
        // comes back sign-flipped.
        let mut food = FoodData {
            food: 10,
            saturation: -0.0,
            exhaustion: 4.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(food.food, 9);
        assert_eq!(food.saturation.to_bits(), 0.0f32.to_bits());
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        let mut food = FoodData {
            food: 10,
            saturation: -0.0,
            exhaustion: -0.0,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(food.saturation.to_bits(), 0.0f32.to_bits());
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        // Sanitize's branch-free `max(0.0).min(hi)` fold:
        // NaN in both fields reads as empty +0.0 (no drain
        // lock, no hunger point taken), and a smallest-
        // subnormal value in both fields survives bit-exact
        // instead of being flushed or folded to zero.
        let mut food = FoodData {
            food: 10,
            saturation: f32::NAN,
            exhaustion: f32::NAN,
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(food.food, 10);
        assert_eq!(food.saturation.to_bits(), 0);
        assert_eq!(food.exhaustion.to_bits(), 0);
        let mut food = FoodData {
            food: 10,
            saturation: f32::from_bits(1),
            exhaustion: f32::from_bits(1),
            timer: 0,
        };
        food.tick(&mut world(Difficulty::Normal)).unwrap();
        assert_eq!(food.food, 10);
        assert_eq!(food.saturation.to_bits(), 1);
        assert_eq!(food.exhaustion.to_bits(), 1);
    }

    #[test]
    fn stored_fold_in_eat_and_exhaustion_is_bit_exact() {
        // Speed regression: the stored-value normalization in
        // `eat_properties` / `add_exhaustion` switched from an
        // `is_nan` branch plus `clamp` to the branch-free
        // `max(0.0).min(hi)` fold `sanitize` already used. It
        // must stay bit-identical at the extremes: NaN and
        // negative stored values read as +0.0, and a smallest
        // subnormal survives instead of being flushed.
        let mut food = FoodData {
            food: 10,
            saturation: f32::from_bits(1),
            exhaustion: f32::from_bits(1),
            timer: 0,
        };
        food.eat_properties(0, 0.0);
        assert_eq!(food.saturation.to_bits(), 1);
        food.add_exhaustion(0.0);
        assert_eq!(food.exhaustion.to_bits(), 1);
        // NaN stored plus a negative gain/charge still lands
        // on +0.0, never NaN or -0.0.
        food.saturation = f32::NAN;
        food.eat_properties(0, -5.0);
        assert_eq!(food.saturation.to_bits(), 0);
        food.exhaustion = f32::NAN;
        food.add_exhaustion(-5.0);
        assert_eq!(food.exhaustion.to_bits(), 0);
        // Negative subnormal stored folds to +0.0; -0.0 stored
        // plus a subnormal gain/charge keeps the subnormal.
        food.saturation = f32::from_bits(0x8000_0001);
        food.eat_properties(0, 0.0);
        assert_eq!(food.saturation.to_bits(), 0);
        food.exhaustion = f32::from_bits(0x8000_0001);
        food.add_exhaustion(0.0);
        assert_eq!(food.exhaustion.to_bits(), 0);
        food.saturation = -0.0;
        food.eat_properties(0, f32::from_bits(1));
        assert_eq!(food.saturation.to_bits(), 1);
        food.exhaustion = -0.0;
        food.add_exhaustion(f32::from_bits(1));
        assert_eq!(food.exhaustion.to_bits(), 1);
    }

    #[test]
    fn tick_exit_sanitizes_callback_mutation() {
        // The FoodWorld contract lets callbacks mutate food
        // state, but the entry sanitize ran before the
        // natural-regeneration / is-hurt callbacks, so a
        // mutating callback handed corrupt state back to the
        // caller to assign/persist between ticks.
        struct CorruptingWorld {
            fail_is_hurt: bool,
        }
        impl FoodWorld for CorruptingWorld {
            type Error = ();
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), ()> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, ()> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                food: &mut FoodData,
            ) -> Result<bool, ()> {
                if self.fail_is_hurt {
                    Ok(true)
                } else {
                    food.food = 99;
                    food.saturation = f32::NAN;
                    food.exhaustion = f32::INFINITY;
                    food.timer = -5;
                    Ok(false)
                }
            }
            fn is_hurt(&mut self, food: &mut FoodData) -> Result<bool, ()> {
                food.food = -3;
                food.saturation = -2.0;
                food.exhaustion = f32::NAN;
                food.timer = -7;
                Err(())
            }
            fn heal(&mut self, _food: &mut FoodData, _amount: f32) -> Result<(), ()> {
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, ()> {
                Ok(20.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), ()> {
                Ok(())
            }
        }
        // Ok exit: corruption from natural_regeneration is
        // invariant-clamped, not handed back raw.
        let mut food = FoodData {
            food: 10,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
        };
        food.tick(&mut CorruptingWorld {
            fail_is_hurt: false,
        })
        .unwrap();
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (20, 0.0, 40.0, 0)
        );
        // Err exit: a callback that mutates and then errors
        // likewise leaves only invariant state behind.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
        };
        assert_eq!(
            food.tick(&mut CorruptingWorld { fail_is_hurt: true }),
            Err(())
        );
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (0, 0.0, 0.0, 0)
        );
    }

    #[test]
    fn regeneration_decision_uses_one_is_hurt_snapshot() {
        // Both regeneration branches queried is_hurt: at food
        // 19 with saturation the fast branch read it, fell
        // through on food < 20, and the slow branch read it
        // again, so a second read erroring (or flipping)
        // aborted slow regeneration the first read justified.
        // One snapshot, one query, either fallthrough.
        struct ShiftingHurtWorld {
            first_hurt: bool,
            hurt_calls: usize,
            heals: Vec<f32>,
        }
        impl FoodWorld for ShiftingHurtWorld {
            type Error = ();
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), ()> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, ()> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<bool, ()> {
                Ok(true)
            }
            fn is_hurt(&mut self, _food: &mut FoodData) -> Result<bool, ()> {
                self.hurt_calls += 1;
                if self.hurt_calls == 1 {
                    Ok(self.first_hurt)
                } else {
                    Err(())
                }
            }
            fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), ()> {
                self.heals.push(amount);
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, ()> {
                Ok(19.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), ()> {
                Ok(())
            }
        }
        // Hurt at food 19: slow regeneration fires on the one
        // snapshot instead of dying on a second query.
        let mut food = FoodData {
            food: 19,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = ShiftingHurtWorld {
            first_hurt: true,
            hurt_calls: 0,
            heals: Vec::new(),
        };
        food.tick(&mut w).unwrap();
        assert_eq!(w.hurt_calls, 1);
        assert_eq!(w.heals, vec![1.0]);
        assert_eq!((food.exhaustion, food.timer), (6.0, 0));
        // Not hurt at full food: the slow branch must not
        // re-query and heal on a flipped second answer.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = ShiftingHurtWorld {
            first_hurt: false,
            hurt_calls: 0,
            heals: Vec::new(),
        };
        food.tick(&mut w).unwrap();
        assert_eq!(w.hurt_calls, 1);
        assert!(w.heals.is_empty());
        assert_eq!(food.timer, 0);
    }

    #[test]
    fn starvation_decision_uses_one_health_snapshot() {
        // The starvation branch read health twice: on Normal
        // at 5 hp the first read passed the >10 check's
        // fallthrough, then a second read returning 0.5 (or
        // erroring) suppressed/aborted the hit that single
        // state justified. One snapshot, one query.
        struct ShiftingHealthWorld {
            health_calls: usize,
            hurt_calls: usize,
        }
        impl FoodWorld for ShiftingHealthWorld {
            type Error = ();
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), ()> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, ()> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<bool, ()> {
                Ok(false)
            }
            fn is_hurt(&mut self, _food: &mut FoodData) -> Result<bool, ()> {
                Ok(true)
            }
            fn heal(&mut self, _food: &mut FoodData, _amount: f32) -> Result<(), ()> {
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, ()> {
                self.health_calls += 1;
                if self.health_calls == 1 {
                    Ok(5.0)
                } else {
                    Err(())
                }
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), ()> {
                self.hurt_calls += 1;
                Ok(())
            }
        }
        let mut food = FoodData {
            food: 0,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = ShiftingHealthWorld {
            health_calls: 0,
            hurt_calls: 0,
        };
        food.tick(&mut w).unwrap();
        assert_eq!((w.health_calls, w.hurt_calls, food.timer), (1, 1, 0));
    }

    #[test]
    fn fast_regeneration_amount_survives_callback_mutation() {
        // The fast-regeneration amount re-read saturation
        // after the is-hurt callback, which may mutate state
        // past the entry sanitize: negative/NaN saturation
        // zeroed a heal the entry state justified, and an
        // inflated 99 raised the heal and its exhaustion
        // charge to the 6 cap from an entry saturation of
        // 5. The amount now comes from the branch-selection
        // saturation snapshot; the mutation still lands in
        // state, exit-sanitized.
        struct MutatingHurtWorld {
            saturation: f32,
            heals: Vec<f32>,
        }
        impl FoodWorld for MutatingHurtWorld {
            type Error = std::convert::Infallible;
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), Self::Error> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, Self::Error> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<bool, Self::Error> {
                Ok(true)
            }
            fn is_hurt(&mut self, food: &mut FoodData) -> Result<bool, Self::Error> {
                food.saturation = self.saturation;
                Ok(true)
            }
            fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), Self::Error> {
                self.heals.push(amount);
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, Self::Error> {
                Ok(19.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), Self::Error> {
                Ok(())
            }
        }
        for (saturation, landed) in
            [(-5.0, 0.0), (f32::NAN, 0.0), (99.0, 20.0)]
        {
            let mut food = FoodData {
                food: 20,
                saturation: 5.0,
                exhaustion: 2.0,
                timer: 9,
            };
            let mut w = MutatingHurtWorld {
                saturation,
                heals: Vec::new(),
            };
            food.tick(&mut w).unwrap();
            // Heal and charge follow the entry saturation
            // (5), never the mutated one.
            assert_eq!(w.heals, vec![5.0 / 6.0]);
            assert_eq!(
                (food.saturation, food.exhaustion, food.timer),
                (landed, 7.0, 0)
            );
        }
        // Unmutated saturation still heals min(saturation, 6)/6
        // and charges that amount, exactly as Horizon.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 9,
        };
        let mut w = MutatingHurtWorld {
            saturation: 5.0,
            heals: Vec::new(),
        };
        food.tick(&mut w).unwrap();
        assert_eq!(w.heals, vec![5.0 / 6.0]);
        assert_eq!((food.exhaustion, food.timer), (5.0, 0));
    }

    #[test]
    fn branch_selection_survives_query_callback_mutation() {
        // Branch conditions read `self.food` after the
        // natural-regeneration / is-hurt query callbacks,
        // which the trait contract lets mutate state: a
        // full-food regeneration tick whose is-hurt callback
        // zeroed food fell through into starvation and hit
        // the same tick (timer primed), and a starving tick
        // whose natural-regeneration callback raised food
        // regenerated instead. Branch selection now snapshots
        // food (and the saturation predicate) after the drain,
        // before those queries; the mutation itself still
        // lands, exit-sanitized.
        struct MutatingQueryWorld {
            regen_food: Option<i32>,
            hurt_food: Option<i32>,
            heals: Vec<f32>,
            starvation_hits: usize,
        }
        impl FoodWorld for MutatingQueryWorld {
            type Error = std::convert::Infallible;
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), Self::Error> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, Self::Error> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                food: &mut FoodData,
            ) -> Result<bool, Self::Error> {
                if let Some(level) = self.regen_food {
                    food.food = level;
                }
                Ok(true)
            }
            fn is_hurt(&mut self, food: &mut FoodData) -> Result<bool, Self::Error> {
                if let Some(level) = self.hurt_food {
                    food.food = level;
                }
                Ok(true)
            }
            fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), Self::Error> {
                self.heals.push(amount);
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, Self::Error> {
                Ok(19.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), Self::Error> {
                self.starvation_hits += 1;
                Ok(())
            }
        }
        // Full food, hurt, saturation: fast regeneration
        // fires even though is_hurt zeroed food mid-query --
        // no starvation hit on the primed timer.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = MutatingQueryWorld {
            regen_food: None,
            hurt_food: Some(0),
            heals: Vec::new(),
            starvation_hits: 0,
        };
        food.tick(&mut w).unwrap();
        assert_eq!(w.heals, vec![5.0 / 6.0]);
        assert_eq!(w.starvation_hits, 0);
        assert_eq!((food.food, food.exhaustion, food.timer), (0, 5.0, 0));
        // Starving: the natural-regeneration query raising
        // food (and saturation already present) cannot turn
        // the tick into regeneration; starvation still hits.
        let mut food = FoodData {
            food: 0,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 79,
        };
        let mut w = MutatingQueryWorld {
            regen_food: Some(20),
            hurt_food: None,
            heals: Vec::new(),
            starvation_hits: 0,
        };
        food.tick(&mut w).unwrap();
        assert!(w.heals.is_empty());
        assert_eq!(w.starvation_hits, 1);
        assert_eq!((food.food, food.timer), (20, 0));
    }

    #[test]
    fn tick_timer_survives_query_callback_mutation() {
        // The timer was the one decision input still read
        // after the query callbacks: priming it inside
        // natural_regeneration / is_hurt fired starvation or
        // regeneration the same tick from a timer of 0, and
        // zeroing it stalled a primed hit. It is now
        // snapshotted with the branch selection and restored
        // after the queries, error exits included.
        struct TimerMutatingWorld {
            regen: bool,
            regen_timer: Option<i32>,
            hurt_timer: Option<i32>,
            hurt_error: bool,
            heals: Vec<f32>,
            starvation_hits: usize,
        }
        impl FoodWorld for TimerMutatingWorld {
            type Error = ();
            type Level = ();
            fn level(&mut self, _food: &mut FoodData) -> Result<(), ()> {
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<Difficulty, ()> {
                Ok(Difficulty::Normal)
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                food: &mut FoodData,
            ) -> Result<bool, ()> {
                if let Some(timer) = self.regen_timer {
                    food.timer = timer;
                }
                Ok(self.regen)
            }
            fn is_hurt(&mut self, food: &mut FoodData) -> Result<bool, ()> {
                if let Some(timer) = self.hurt_timer {
                    food.timer = timer;
                }
                if self.hurt_error {
                    Err(())
                } else {
                    Ok(true)
                }
            }
            fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), ()> {
                self.heals.push(amount);
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, ()> {
                Ok(19.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), ()> {
                self.starvation_hits += 1;
                Ok(())
            }
        }
        fn world(
            regen: bool,
            regen_timer: Option<i32>,
            hurt_timer: Option<i32>,
        ) -> TimerMutatingWorld {
            TimerMutatingWorld {
                regen,
                regen_timer,
                hurt_timer,
                hurt_error: false,
                heals: Vec::new(),
                starvation_hits: 0,
            }
        }
        // Starving from timer 0: priming to 79 inside the
        // natural-regeneration query no longer hits now.
        let mut food = FoodData {
            food: 0,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: 0,
        };
        let mut w = world(false, Some(79), None);
        food.tick(&mut w).unwrap();
        assert_eq!(w.starvation_hits, 0);
        assert_eq!(food.timer, 1);
        // Full food: priming to 9 inside is_hurt no longer
        // fires fast regeneration from a timer of 0...
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
        };
        let mut w = world(true, None, Some(9));
        food.tick(&mut w).unwrap();
        assert!(w.heals.is_empty());
        assert_eq!(food.timer, 1);
        // ...and zeroing a primed timer no longer stalls it.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 9,
        };
        let mut w = world(true, None, Some(0));
        food.tick(&mut w).unwrap();
        assert_eq!(w.heals, vec![5.0 / 6.0]);
        assert_eq!(food.timer, 0);
        // Slow branch (no saturation, its own is_hurt query):
        // priming to 79 there no longer heals from timer 0.
        let mut food = FoodData {
            food: 19,
            saturation: 0.0,
            exhaustion: 0.0,
            timer: 0,
        };
        let mut w = world(true, None, Some(79));
        food.tick(&mut w).unwrap();
        assert!(w.heals.is_empty());
        assert_eq!(food.timer, 1);
        // Error exit: a query that mutates the timer to MAX
        // and then errors leaves the original timer, not a
        // primed one for next tick.
        let mut food = FoodData {
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 3,
        };
        let mut w = world(true, None, Some(i32::MAX));
        w.hurt_error = true;
        assert_eq!(food.tick(&mut w), Err(()));
        assert_eq!(food.timer, 3);
    }

    #[test]
    fn tick_entry_state_survives_level_and_difficulty_mutation() {
        // `level` / `difficulty` ran before the entry
        // sanitize and drain, so a mutating first query
        // decided the drain and branch: zeroing food and
        // priming exhaustion/timer inside `level` turned a
        // fed tick into a same-tick starvation hit. The
        // sanitized entry state is now restored after both
        // queries, error exits included.
        struct MutatingEntryWorld {
            mutate_in_level: bool,
            fail_difficulty: bool,
            starvation_hits: usize,
        }
        impl FoodWorld for MutatingEntryWorld {
            type Error = ();
            type Level = ();
            fn level(&mut self, food: &mut FoodData) -> Result<(), ()> {
                if self.mutate_in_level {
                    food.food = 0;
                    food.saturation = 0.0;
                    food.exhaustion = 40.0;
                    food.timer = 79;
                }
                Ok(())
            }
            fn difficulty(
                &mut self,
                _level: (),
                food: &mut FoodData,
            ) -> Result<Difficulty, ()> {
                if !self.mutate_in_level {
                    food.food = 0;
                    food.saturation = f32::NAN;
                    food.exhaustion = f32::INFINITY;
                    food.timer = i32::MAX;
                }
                if self.fail_difficulty {
                    Err(())
                } else {
                    Ok(Difficulty::Normal)
                }
            }
            fn natural_regeneration(
                &mut self,
                _level: (),
                _food: &mut FoodData,
            ) -> Result<bool, ()> {
                Ok(false)
            }
            fn is_hurt(&mut self, _food: &mut FoodData) -> Result<bool, ()> {
                Ok(true)
            }
            fn heal(&mut self, _food: &mut FoodData, _amount: f32) -> Result<(), ()> {
                Ok(())
            }
            fn health(&mut self, _food: &mut FoodData) -> Result<f32, ()> {
                Ok(19.0)
            }
            fn hurt_starvation(
                &mut self,
                _level: (),
                _food: &mut FoodData,
                _amount: f32,
            ) -> Result<(), ()> {
                self.starvation_hits += 1;
                Ok(())
            }
        }
        // Mutation in either first query: no drain, no
        // starvation, entry state intact.
        for mutate_in_level in [true, false] {
            let mut food = FoodData {
                food: 10,
                saturation: 5.0,
                exhaustion: 0.0,
                timer: 0,
            };
            let mut w = MutatingEntryWorld {
                mutate_in_level,
                fail_difficulty: false,
                starvation_hits: 0,
            };
            food.tick(&mut w).unwrap();
            assert_eq!(w.starvation_hits, 0);
            assert_eq!(
                (food.food, food.saturation, food.exhaustion, food.timer),
                (10, 5.0, 0.0, 0)
            );
        }
        // A difficulty query that mutates and then errors
        // likewise leaves the entry state, not a primed one.
        let mut food = FoodData {
            food: 10,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 3,
        };
        let mut w = MutatingEntryWorld {
            mutate_in_level: false,
            fail_difficulty: true,
            starvation_hits: 0,
        };
        assert_eq!(food.tick(&mut w), Err(()));
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (10, 5.0, 0.0, 3)
        );
        // The entry drain itself still fires on real state:
        // exhaustion 4.0 spends saturation exactly as before.
        let mut food = FoodData {
            food: 10,
            saturation: 5.0,
            exhaustion: 4.0,
            timer: 0,
        };
        let mut w = MutatingEntryWorld {
            mutate_in_level: true,
            fail_difficulty: false,
            starvation_hits: 0,
        };
        food.tick(&mut w).unwrap();
        assert_eq!((food.food, food.saturation, food.exhaustion), (10, 4.0, 0.0));
    }
}
