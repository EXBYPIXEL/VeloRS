//! Consumable component timing and ordered particle/sound emission.
//!
//! Horizon `Consumable` copied first, then harmonized to Bedrock: the
//! component value (`seconds`/`animation`/`sound`/`particles`/`effects`)
//! is the production type behind `horizon_items::items::ItemConsumable`
//! (decoded by `parse_consumable`, carried by the server's
//! `consumable_plan`, whose finish tick comes from `seconds` via
//! `item_use_catalog::bedrock_use_duration`), and `should_emit`
//! gates the server tick loop's eat/drink `UseTick` cue and, beside
//! it, the crumb `ActorEvent` 57 when `particles` is on (the Bedrock
//! wire form of `emitParticlesAndSounds`: the client derives the
//! crumbs themselves from that event plus the using-item pose).
//! `emit`/`can_consume`/`start`/`on_consume`
//! keep the native ordering over the `StackRef` world services; the
//! Bedrock server stack is not a `StackRef`, so completion ordering
//! there still runs through `complete_eating`/`apply_consume_effects`
//! and is not claimed live through those kernels. Those kernels
//! and their `EmissionWorld`/`ConsumptionWorld`/`ConsumeResult`
//! services have zero caller outside this file (grep-verified
//! over the live tree), so they are `pub(crate)`; the public
//! surface is the component value plus `ticks`/`should_emit`
//! (the latter gates the server tick loop) and `consume_ticks`
//! (horizon adapter).
use horizon_core::{random::RandomSource, use_animation::UseAnimation};

#[derive(Clone, Debug)]
pub struct Consumable<S, E = ()> {
    pub seconds: f32,
    pub animation: UseAnimation,
    pub sound: S,
    pub particles: bool,
    pub effects: Vec<E>,
}
impl<S: PartialEq, E: PartialEq> PartialEq for Consumable<S, E> {
    fn eq(&self, other: &Self) -> bool {
        let bits = |v: f32| if v.is_nan() { 0x7fc00000 } else { v.to_bits() };
        // Cheap fields first: the `particles` bool and the
        // O(1) `effects` length decide before the potentially
        // expensive `sound`/`effects` comparisons, so a
        // particles-only or effects-length difference never
        // pays for comparing the sound value. (`Vec` equality
        // already requires equal lengths, so the length gate
        // cannot change the result.)
        bits(self.seconds) == bits(other.seconds)
            && self.animation == other.animation
            && self.particles == other.particles
            && self.effects.len() == other.effects.len()
            && self.sound == other.sound
            && self.effects == other.effects
    }
}

pub(crate) trait EmissionWorld {
    type Error;
    type Stack: Clone;
    type Sound: Clone;
    type Random: Copy;
    type Source: RandomSource;
    /// This is the supplied random source, which may differ from the actor's
    /// direct field used inside spawn_item_particles.
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Source;
    fn spawn_item_particles(&mut self, stack: Self::Stack, count: i32) -> Result<(), Self::Error>;
    /// Native class/interface membership, not a virtual actor call.
    fn overrides_consume_sound(&self) -> bool;
    fn consume_sound(&mut self, stack: Self::Stack) -> Result<Self::Sound, Self::Error>;
    fn play_sound(
        &mut self,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error>;
}
/// `Consumable.consumeTicks`: multiply in float precision before truncating.
/// Bedrock harmonization: a corrupt duration (non-finite, negative,
/// or so large its float tick product reaches 2^31) is no duration —
/// Horizon's raw cast gave `i32::MAX` ticks for `+inf` and, by Rust/Java
/// float-to-int saturation, the same `i32::MAX` for a finite-but-huge
/// duration (or one whose product overflows to `+inf`), and negative
/// ticks for a negative duration, which the Bedrock tick loop would read
/// as a finish tick in the past/far future. Every duration whose tick
/// product fits in `i32` is unchanged, truncation included.
pub fn consume_ticks(seconds: f32) -> i32 {
    duration_ticks(seconds).unwrap_or(0)
}
/// The single float tick product behind `consume_ticks` and
/// `corrupt_duration`: `Some(ticks)` for a legitimate duration
/// (a sub-tick one, `0.0..0.05` with `-0.0` included, is
/// `Some(0)`), `None` for a corrupt one (non-finite, negative,
/// or so large its float tick product reaches 2^31). The two
/// must not be conflated: `consume_ticks` maps both to 0, but
/// only the sub-tick duration is an instant consume (see
/// `start`), which now decides from this one product instead
/// of recomputing it in `can_consume`, again as its own
/// corrupt check, and a third time in `ticks()`.
fn duration_ticks(seconds: f32) -> Option<i32> {
    let ticks = seconds * 20.0;
    if ticks >= 0.0 && ticks < 2_147_483_648.0 {
        Some(ticks as i32)
    } else {
        None
    }
}
/// Whether `seconds` is a corrupt duration, as opposed to a
/// legitimately sub-tick one whose `consume_ticks` is also 0.
fn corrupt_duration(seconds: f32) -> bool {
    duration_ticks(seconds).is_none()
}
/// `Consumable.shouldEmitParticlesAndSounds` over raw tick counts:
/// emission starts only once elapsed ticks pass 21.875% of the total
/// (float multiply, truncated) and repeats every 4 remaining ticks.
/// The finish tick itself (`remaining == 0`) satisfies the modulo but
/// is the caller's completion branch, never an emission tick.
/// Bedrock harmonization: past the end (`remaining < 0`), before the
/// start (`remaining > total`), or a corrupt total (`total <= 0`)
/// never emits — Horizon's raw formula fired again at remaining
/// -4, -8, ... and at every negative multiple of 4 for a zero total.
fn should_emit_ticks(total: i32, remaining: i32) -> bool {
    // Cheap cadence gate first: three of every four ticks in
    // the server loop are off the 4-tick grid, and they must
    // not pay the float threshold conversion below. For
    // `remaining >= 0`, `remaining & 3 != 0` is exactly
    // `remaining % 4 != 0`; the negative check comes first
    // because negative multiples of 4 also clear the mask.
    if remaining < 0 || remaining & 3 != 0 {
        return false;
    }
    if total <= 0 || remaining > total {
        return false;
    }
    let elapsed = total - remaining;
    // `0.21875` is exactly `7/32`. While `7 * total < 2^24`
    // (`total <= 2_396_745`, far above any real consume
    // duration) both `total` and `7 * total` are exact in
    // f32 and dividing by 32 only shifts the exponent, so
    // the float product is exact and its truncation is the
    // integer `(7 * total) >> 5` — the per-tick server loop
    // skips the int->float, float-multiply, and float->int
    // conversions. Above that bound the float product can
    // round across an integer (first at total 2_396_777),
    // so the original float formula decides there.
    let threshold = if total <= 2_396_745 {
        (total * 7) >> 5
    } else {
        (total as f32 * 0.21875) as i32
    };
    elapsed > threshold
}
impl<S, E> Consumable<S, E> {
    pub fn ticks(&self) -> i32 {
        consume_ticks(self.seconds)
    }
    pub fn should_emit(&self, remaining: i32) -> bool {
        // Same cadence gate as `should_emit_ticks`, hoisted
        // ahead of `ticks()`: off-grid (or past-the-end)
        // ticks never emit, so the per-tick server loop skips
        // the float duration conversion on three of four
        // calls. On-grid values take the unchanged path.
        if remaining < 0 || remaining & 3 != 0 {
            return false;
        }
        should_emit_ticks(self.ticks(), remaining)
    }
}
impl<S: Clone, E> Consumable<S, E> {
    pub(crate) fn emit<W: EmissionWorld<Sound = S>>(
        &self,
        world: &mut W,
        random: W::Random,
        stack: W::Stack,
        count: i32,
    ) -> Result<(), W::Error> {
        // Horizon ordering: particles spawn first, then the sound
        // is selected, then the branch-local volume/pitch draws
        // run as the playSound arguments. Drawing them before the
        // spawn consumed the actor's random stream ahead of the
        // particle draws, desyncing volume/pitch from Horizon
        // whenever particles are on.
        // Horizon's spawn loop runs `count` times, so a
        // non-positive count spawns nothing (and draws no
        // particle random) while the sound still plays;
        // forwarding it let an adapter that casts the count
        // to an unsigned length spawn unboundedly instead.
        if self.particles && count > 0 {
            world.spawn_item_particles(stack.clone(), count)?;
        }
        let sound = if world.overrides_consume_sound() {
            world.consume_sound(stack)?
        } else {
            self.sound.clone()
        };
        let source = world.random_source(random);
        // Only the taken branch draws:
        // computing both pitches (and
        // the eat volume) up front consumed three extra draws on
        // every drink and one on every eat, desyncing the actor's
        // random stream from Horizon's branch-local volume/pitch.
        let (volume, pitch) = if self.animation == UseAnimation::Drink {
            // Horizon's literal `0.9F + nextFloat() * 0.1F`:
            // `(1.0 - 0.9)` is a different f32 multiplier
            // (0.100000024 vs 0.1) and shifts the pitch by
            // 1 ulp for common draws (e.g. seed 42).
            (0.5, 0.9f32 + source.next_float() * 0.1f32)
        } else {
            // Horizon's eat volume is `0.5 + 0.5 * nextInt(2)`
            // (the same draw `pandas.rs` copies for its bite):
            // a boolean draw is not interchangeable — on
            // LegacyRandom it inverts the volume (top bit set
            // gave 0.5, `nextInt(2) == 1` gives 1.0), and on
            // the level's Xoroshiro source `nextBoolean` reads
            // the low bit where `nextInt(2)` reads the high
            // bit of the low word, desyncing value and stream.
            let volume =
                0.5 + 0.5 * source.next_int_bound(2).unwrap_or(0) as f32;
            (volume, source.triangle_float(1.0, 0.2))
        };
        world.play_sound(sound, volume, pitch)
    }
}

use crate::{food_properties::FoodProperties, item_stack_refs::StackRef};

/// Actor and component services used around the concrete emission and stack
/// kernels. Listener enumeration must retain the component map's native order.
pub(crate) trait ConsumptionWorld<I, K, V, E>: EmissionWorld<Stack = StackRef<I, K, V>> {
    type Level: Copy;
    type Hand;
    fn food(&self, stack: &StackRef<I, K, V>) -> Option<FoodProperties>;
    fn is_player(&self) -> bool;
    fn can_eat(&mut self, always: bool) -> Result<bool, Self::Error>;
    fn start_using(&mut self, hand: Self::Hand) -> Result<(), Self::Error>;
    fn level(&mut self) -> Result<Self::Level, Self::Error>;
    fn get_random(&mut self) -> Result<Self::Random, Self::Error>;
    fn is_server_player(&self) -> bool;
    fn award_item_used(&mut self, item: I) -> Result<(), Self::Error>;
    fn consume_criterion(&mut self, stack: StackRef<I, K, V>) -> Result<(), Self::Error>;
    fn consume_listeners(
        &mut self,
        level: Self::Level,
        stack: StackRef<I, K, V>,
        component: &Consumable<Self::Sound, E>,
    ) -> Result<(), Self::Error>;
    fn is_client(&mut self, level: Self::Level) -> Result<bool, Self::Error>;
    fn apply_effect(
        &mut self,
        effect: &E,
        level: Self::Level,
        stack: StackRef<I, K, V>,
    ) -> Result<bool, Self::Error>;
    fn consume_event(&mut self, drink: bool) -> Result<(), Self::Error>;
    fn infinite_materials(&mut self) -> Result<bool, Self::Error>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConsumeResult<T> {
    Fail,
    /// Native CONSUME uses no swing; timed use has no transformed stack.
    Consume {
        transformed: Option<T>,
    },
}
impl<S: Clone, E> Consumable<S, E> {
    pub(crate) fn can_consume<
        I: Copy + Eq,
        K: Clone + Eq,
        V: Clone + PartialEq,
        W: ConsumptionWorld<I, K, V, E, Sound = S>,
    >(
        &self,
        world: &mut W,
        stack: &StackRef<I, K, V>,
    ) -> Result<bool, W::Error> {
        // Same empty-stack gate as `start`/`on_consume`: an
        // empty stack carries no consumable component in
        // Horizon, so the predicate must not report it
        // consumable (or run the hunger query on its stored
        // item) only for `start` to fail it.
        if stack.read().is_empty() {
            return Ok(false);
        }
        // Same corrupt-duration refusal as `start`/`on_consume`:
        // the predicate must not report a NaN/negative/huge
        // duration consumable (its 0 ticks are not the legit
        // sub-tick instant consume) only for `start` to fail
        // it, and the hunger query is not run for a duration
        // that can never legitimately start.
        if corrupt_duration(self.seconds) {
            return Ok(false);
        }
        self.can_consume_checked(world, stack)
    }
    /// The food/hunger gate alone, for callers that have
    /// already applied the empty-stack and corrupt-duration
    /// gates (`start` applies both itself and decides
    /// corrupt/timed/instant from its one `duration_ticks`
    /// product, so routing it through
    /// `can_consume` would repeat the stack read and the
    /// float product, and its own corrupt check after that
    /// call could never fire).
    fn can_consume_checked<
        I: Copy + Eq,
        K: Clone + Eq,
        V: Clone + PartialEq,
        W: ConsumptionWorld<I, K, V, E, Sound = S>,
    >(
        &self,
        world: &mut W,
        stack: &StackRef<I, K, V>,
    ) -> Result<bool, W::Error> {
        let food = world.food(stack);
        if let Some(food) = food
            && world.is_player()
        {
            return world.can_eat(food.can_always_eat);
        }
        Ok(true)
    }
    pub(crate) fn start<
        I: Copy + Eq,
        K: Clone + Eq,
        V: Clone + PartialEq,
        W: ConsumptionWorld<I, K, V, E, Sound = S>,
    >(
        &self,
        world: &mut W,
        stack: StackRef<I, K, V>,
        hand: W::Hand,
    ) -> Result<ConsumeResult<StackRef<I, K, V>>, W::Error> {
        // An empty stack (air, or count <= 0) carries no
        // consumable component in Horizon, so `startConsuming`
        // is unreachable for it; here the component value is
        // separate from the stack, and without this gate an
        // empty stack started timed use or, sub-tick, fell into
        // `on_consume` and granted its effects and shrink.
        if stack.read().is_empty() {
            return Ok(ConsumeResult::Fail);
        }
        // A corrupt duration also reads as 0 ticks, but it is not
        // the legit sub-tick instant consume below: without this
        // gate a NaN/negative/huge duration (Horizon's raw cast
        // saturated the huge case to `i32::MAX` ticks, never an
        // instant finish) fell into `on_consume` and granted its
        // effects and shrink immediately. No duration refuses,
        // before the hunger query, exactly as `can_consume`
        // refuses it; the same product then decides timed vs
        // instant below, with no recomputation.
        let Some(ticks) = duration_ticks(self.seconds) else {
            return Ok(ConsumeResult::Fail);
        };
        if !self.can_consume_checked(world, &stack)? {
            return Ok(ConsumeResult::Fail);
        }
        if ticks > 0 {
            world.start_using(hand)?;
            Ok(ConsumeResult::Consume { transformed: None })
        } else {
            let level = world.level()?;
            let stack = self.on_consume(world, level, stack)?;
            Ok(ConsumeResult::Consume {
                transformed: Some(stack),
            })
        }
    }
    pub(crate) fn on_consume<
        I: Copy + Eq,
        K: Clone + Eq,
        V: Clone + PartialEq,
        W: ConsumptionWorld<I, K, V, E, Sound = S>,
    >(
        &self,
        world: &mut W,
        level: W::Level,
        stack: StackRef<I, K, V>,
    ) -> Result<StackRef<I, K, V>, W::Error> {
        // Same empty-stack gate as `start`: a stack emptied
        // during timed use (or handed here directly) completes
        // nothing — no emission, effects, event, or shrink of
        // an already-empty count.
        if stack.read().is_empty() {
            return Ok(stack);
        }
        // Same corrupt-duration gate as `start`: `start`
        // refuses every corrupt duration as no duration, so
        // completion handed here directly (or a duration
        // mutated corrupt mid-use) must not bypass that
        // refusal and grant its emission, effects, event, and
        // shrink for a duration that could never legitimately
        // start. A legit sub-tick duration still completes
        // (see `start`'s instant branch).
        if corrupt_duration(self.seconds) {
            return Ok(stack);
        }
        let random = world.get_random()?;
        self.emit(world, random, stack.clone(), 16)?;
        if world.is_server_player() {
            let item = stack.read().item();
            world.award_item_used(item)?;
            world.consume_criterion(stack.clone())?;
        }
        world.consume_listeners(level, stack.clone(), self)?;
        if !world.is_client(level)? {
            for effect in &self.effects {
                let _ = world.apply_effect(effect, level, stack.clone())?;
            }
        }
        world.consume_event(self.animation == UseAnimation::Drink)?;
        // Horizon's shrink gate is `!(entity instanceof Player)
        // || !player.hasInfiniteMaterials()`: a non-player always
        // consumes one, even if the adapter's infinite-materials
        // fact (a creative-player flag) reads true for it, and
        // the flag is never even queried for a non-player.
        if !world.is_player() || !world.infinite_materials()? {
            stack.write().shrink(1);
        }
        Ok(stack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::{LegacyRandom, RandomSource};

    fn consumable(seconds: f32) -> Consumable<String> {
        Consumable {
            seconds,
            animation: UseAnimation::Eat,
            sound: "minecraft:entity.generic.eat".to_owned(),
            particles: true,
            effects: Vec::new(),
        }
    }

    fn emission_remaining(seconds: f32) -> Vec<i32> {
        let c = consumable(seconds);
        (1..=c.ticks())
            .rev()
            .filter(|&remaining| c.should_emit(remaining))
            .collect()
    }

    #[test]
    fn consume_ticks_truncates_float_product() {
        assert_eq!(consume_ticks(1.6), 32);
        assert_eq!(consume_ticks(0.8), 16);
        assert_eq!(consume_ticks(2.0), 40);
        assert_eq!(consumable(1.6).ticks(), 32);
    }

    #[test]
    fn equality_checks_particles_before_sound() {
        // Regression for the cheap-fields-first ordering in
        // `PartialEq`: a particles-only difference must
        // short-circuit before the sound comparison runs,
        // while equal particles still compare the sound.
        use std::cell::Cell;
        struct CountingSound {
            calls: Cell<usize>,
            value: bool,
        }
        impl PartialEq for CountingSound {
            fn eq(&self, other: &Self) -> bool {
                self.calls.set(self.calls.get() + 1);
                self.value == other.value
            }
        }
        let make =
            |particles: bool, value: bool| -> Consumable<CountingSound, ()> {
                Consumable {
                    seconds: 1.6,
                    animation: UseAnimation::Eat,
                    sound: CountingSound {
                        calls: Cell::new(0),
                        value,
                    },
                    particles,
                    effects: Vec::new(),
                }
            };
        let a = make(true, true);
        assert!(a != make(false, true));
        assert_eq!(a.sound.calls.get(), 0);
        let a = make(true, true);
        assert!(a != make(true, false));
        assert_eq!(a.sound.calls.get(), 1);
        let a = make(true, true);
        assert!(a == make(true, true));
        assert_eq!(a.sound.calls.get(), 1);
        // An effects-length difference is also decided
        // before the sound comparison...
        let make_effects =
            |effects: Vec<u8>| -> Consumable<CountingSound, u8> {
                Consumable {
                    seconds: 1.6,
                    animation: UseAnimation::Eat,
                    sound: CountingSound {
                        calls: Cell::new(0),
                        value: true,
                    },
                    particles: true,
                    effects,
                }
            };
        let a = make_effects(vec![1]);
        assert!(a != make_effects(vec![1, 2]));
        assert_eq!(a.sound.calls.get(), 0);
        // ...while equal lengths still compare sound, then
        // the effects themselves.
        let a = make_effects(vec![1]);
        assert!(a != make_effects(vec![2]));
        assert_eq!(a.sound.calls.get(), 1);
        let a = make_effects(vec![1, 2]);
        assert!(a == make_effects(vec![1, 2]));
        assert_eq!(a.sound.calls.get(), 1);
    }

    #[test]
    fn duration_ticks_distinguishes_sub_tick_from_corrupt() {
        // Regression for the single-product refactor behind
        // `consume_ticks`/`corrupt_duration`/`start`: a legit
        // sub-tick duration is `Some(0)` (instant consume),
        // a corrupt one is `None`, and the two public
        // readings stay exactly the projections of that.
        for (seconds, expected) in [
            (0.0, Some(0)),
            (-0.0, Some(0)),
            (0.049, Some(0)),
            (0.05, Some(1)),
            (1.6, Some(32)),
            // Largest float tick product below 2^31.
            (107_374_176.0, Some(2_147_483_520)),
            (f32::NAN, None),
            (f32::INFINITY, None),
            (f32::NEG_INFINITY, None),
            (-1.6, None),
            (107_374_182.0, None),
            (1e30, None),
            (f32::MAX, None),
        ] {
            assert_eq!(duration_ticks(seconds), expected, "{seconds}");
            assert_eq!(
                consume_ticks(seconds),
                expected.unwrap_or(0),
                "{seconds}"
            );
            assert_eq!(
                corrupt_duration(seconds),
                expected.is_none(),
                "{seconds}"
            );
        }
    }

    #[test]
    fn emission_cadence_matches_native_threshold() {
        // 32t food: threshold (32 * 0.21875) = 7, so the first
        // emission is at elapsed 8 (remaining 24), then every 4.
        assert_eq!(emission_remaining(1.6), [24, 20, 16, 12, 8, 4]);
        // 16t dried kelp: threshold truncates 3.5 to 3.
        assert_eq!(emission_remaining(0.8), [12, 8, 4]);
        // 40t honey drink: threshold truncates 8.75 to 8, so
        // elapsed 8 (remaining 32) is not yet past it.
        assert_eq!(
            emission_remaining(2.0),
            [28, 24, 20, 16, 12, 8, 4]
        );
        // Kernel and method agree; no emission before the
        // threshold or off the 4-tick remaining grid.
        assert!(!should_emit_ticks(32, 28));
        assert!(!should_emit_ticks(32, 23));
        assert!(should_emit_ticks(32, 24));
    }

    struct EmitWorld {
        rng: LegacyRandom,
        particles: Vec<i32>,
        played: Vec<(String, f32, f32)>,
        override_sound: bool,
    }
    impl EmissionWorld for EmitWorld {
        type Error = std::convert::Infallible;
        type Stack = ();
        type Sound = String;
        type Random = ();
        type Source = LegacyRandom;
        fn random_source(&mut self, _random: ()) -> &mut LegacyRandom {
            &mut self.rng
        }
        fn spawn_item_particles(
            &mut self,
            _stack: (),
            count: i32,
        ) -> Result<(), Self::Error> {
            // Particle spawn consumes the actor's random stream
            // before the sound volume/pitch draws.
            let _ = self.rng.next_int();
            self.particles.push(count);
            Ok(())
        }
        fn overrides_consume_sound(&self) -> bool {
            self.override_sound
        }
        fn consume_sound(&mut self, _stack: ()) -> Result<String, Self::Error> {
            Ok("override".to_owned())
        }
        fn play_sound(
            &mut self,
            sound: String,
            volume: f32,
            pitch: f32,
        ) -> Result<(), Self::Error> {
            self.played.push((sound, volume, pitch));
            Ok(())
        }
    }
    fn emit_world(override_sound: bool) -> EmitWorld {
        EmitWorld {
            rng: LegacyRandom::new(42),
            particles: Vec::new(),
            played: Vec::new(),
            override_sound,
        }
    }

    #[test]
    fn emit_draws_only_the_taken_branch() {
        // Eat: `0.5 + 0.5 * nextInt(2)` volume + triangle
        // pitch (two floats), particles spawned first (one
        // draw), the component's own sound.
        let mut world = emit_world(false);
        consumable(1.6).emit(&mut world, (), (), 16).unwrap();
        let mut reference = LegacyRandom::new(42);
        // First draw belongs to the particle spawn; the sound
        // volume/pitch draws follow it, in Horizon order.
        let _ = reference.next_int();
        let volume =
            0.5 + 0.5 * reference.next_int_bound(2).unwrap() as f32;
        let pitch = reference.triangle_float(1.0, 0.2);
        assert_eq!(world.particles, [16]);
        assert_eq!(
            world.played,
            [("minecraft:entity.generic.eat".to_owned(), volume, pitch)]
        );
        // No extra draw: the stream stays in sync with Horizon.
        assert_eq!(world.rng.next_int(), reference.next_int());

        // Drink: one float, fixed volume, override sound wins,
        // and no particles when the component flag is off.
        let mut drink = consumable(2.0);
        drink.animation = UseAnimation::Drink;
        drink.particles = false;
        let mut world = emit_world(true);
        drink.emit(&mut world, (), (), 16).unwrap();
        let mut reference = LegacyRandom::new(42);
        let pitch = 0.9f32 + reference.next_float() * 0.1f32;
        assert!(world.particles.is_empty());
        assert_eq!(world.played, [("override".to_owned(), 0.5, pitch)]);
        assert_eq!(world.rng.next_int(), reference.next_int());
    }

    #[test]
    fn corrupt_duration_never_ticks_or_emits() {
        assert_eq!(consume_ticks(0.05), 1);
        assert_eq!(consume_ticks(0.049), 0);
        // Finite-but-huge durations saturated to i32::MAX ticks
        // under the raw cast (1e30, and f32::MAX whose product
        // overflows to +inf); the largest float tick product
        // below 2^31 still converts exactly.
        assert_eq!(consume_ticks(107_374_176.0), 2_147_483_520);
        for seconds in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -1.6,
            107_374_182.0,
            1e30,
            f32::MAX,
        ] {
            assert_eq!(consume_ticks(seconds), 0, "{seconds}");
            assert_eq!(consumable(seconds).ticks(), 0, "{seconds}");
            for remaining in [28, 24, 4, 0, -4] {
                assert!(
                    !consumable(seconds).should_emit(remaining),
                    "{seconds} {remaining}"
                );
            }
        }
        // Past the end / before the start / corrupt total.
        assert!(!should_emit_ticks(32, -4));
        assert!(!should_emit_ticks(32, i32::MIN));
        assert!(!should_emit_ticks(32, 36));
        assert!(!should_emit_ticks(32, i32::MAX));
        assert!(!should_emit_ticks(0, -4));
        assert!(!should_emit_ticks(-32, -4));
        // Finish tick still satisfies Horizon's modulo; the
        // server completion branch owns it, not emission.
        assert!(should_emit_ticks(32, 0));
    }

    struct ConsumeWorld {
        rng: LegacyRandom,
        player: bool,
        infinite: bool,
        infinite_calls: usize,
        start_using_calls: usize,
        consume_events: usize,
    }
    impl EmissionWorld for ConsumeWorld {
        type Error = std::convert::Infallible;
        type Stack = crate::item_stack_refs::StackRef<u32, u8, i64>;
        type Sound = String;
        type Random = ();
        type Source = LegacyRandom;
        fn random_source(&mut self, _random: ()) -> &mut LegacyRandom {
            &mut self.rng
        }
        fn spawn_item_particles(
            &mut self,
            _stack: Self::Stack,
            _count: i32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn overrides_consume_sound(&self) -> bool {
            false
        }
        fn consume_sound(
            &mut self,
            _stack: Self::Stack,
        ) -> Result<String, Self::Error> {
            Ok("override".to_owned())
        }
        fn play_sound(
            &mut self,
            _sound: String,
            _volume: f32,
            _pitch: f32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
    }
    impl ConsumptionWorld<u32, u8, i64, ()> for ConsumeWorld {
        type Level = ();
        type Hand = ();
        fn food(
            &self,
            _stack: &Self::Stack,
        ) -> Option<crate::food_properties::FoodProperties> {
            None
        }
        fn is_player(&self) -> bool {
            self.player
        }
        fn can_eat(&mut self, _always: bool) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn start_using(&mut self, _hand: ()) -> Result<(), Self::Error> {
            self.start_using_calls += 1;
            Ok(())
        }
        fn level(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn get_random(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn is_server_player(&self) -> bool {
            false
        }
        fn award_item_used(&mut self, _item: u32) -> Result<(), Self::Error> {
            Ok(())
        }
        fn consume_criterion(
            &mut self,
            _stack: Self::Stack,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn consume_listeners(
            &mut self,
            _level: (),
            _stack: Self::Stack,
            _component: &Consumable<String, ()>,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn is_client(&mut self, _level: ()) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn apply_effect(
            &mut self,
            _effect: &(),
            _level: (),
            _stack: Self::Stack,
        ) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn consume_event(&mut self, _drink: bool) -> Result<(), Self::Error> {
            self.consume_events += 1;
            Ok(())
        }
        fn infinite_materials(&mut self) -> Result<bool, Self::Error> {
            self.infinite_calls += 1;
            Ok(self.infinite)
        }
    }

    #[test]
    fn on_consume_shrink_gate_is_player_only() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        // (player, infinite, count after, infinite queried?)
        for (player, infinite, after, queried) in [
            // Non-player: always shrinks, flag never queried,
            // even when it reads true.
            (false, true, 2, 0),
            (false, false, 2, 0),
            // Creative player keeps the stack; survival shrinks.
            (true, true, 3, 1),
            (true, false, 2, 1),
        ] {
            let stack = stacks.create(7, 3, Prototype::new([]));
            let mut world = ConsumeWorld {
                rng: LegacyRandom::new(42),
                player,
                infinite,
                infinite_calls: 0,
                start_using_calls: 0,
                consume_events: 0,
            };
            consumable(1.6)
                .on_consume(&mut world, (), stack.clone())
                .unwrap();
            assert_eq!(stack.read().count(), after, "{player} {infinite}");
            assert_eq!(world.infinite_calls, queried, "{player} {infinite}");
        }
    }

    #[test]
    fn start_refuses_corrupt_duration_but_not_sub_tick() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let world = || ConsumeWorld {
            rng: LegacyRandom::new(42),
            player: true,
            infinite: false,
            infinite_calls: 0,
            start_using_calls: 0,
            consume_events: 0,
        };
        // Corrupt durations read as 0 ticks but must not fall
        // into the instant-consume branch: no effects/shrink,
        // no timed use either.
        for seconds in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.6,
            107_374_182.0,
            1e30,
            f32::MAX,
        ] {
            let stack = stacks.create(7, 3, Prototype::new([]));
            let mut world = world();
            assert_eq!(
                consumable(seconds)
                    .start(&mut world, stack.clone(), ())
                    .unwrap(),
                ConsumeResult::Fail,
                "{seconds}"
            );
            assert_eq!(stack.read().count(), 3, "{seconds}");
            assert_eq!(world.start_using_calls, 0, "{seconds}");
        }
        // A legit sub-tick duration is still an instant consume.
        for seconds in [0.0, -0.0, 0.049] {
            let stack = stacks.create(7, 3, Prototype::new([]));
            let mut world = world();
            assert!(matches!(
                consumable(seconds)
                    .start(&mut world, stack.clone(), ())
                    .unwrap(),
                ConsumeResult::Consume {
                    transformed: Some(_)
                }
            ));
            assert_eq!(stack.read().count(), 2, "{seconds}");
            assert_eq!(world.start_using_calls, 0, "{seconds}");
        }
        // A normal duration starts timed use, stack untouched.
        let stack = stacks.create(7, 3, Prototype::new([]));
        let mut world = world();
        assert_eq!(
            consumable(1.6)
                .start(&mut world, stack.clone(), ())
                .unwrap(),
            ConsumeResult::Consume { transformed: None }
        );
        assert_eq!(stack.read().count(), 3);
        assert_eq!(world.start_using_calls, 1);
    }

    #[test]
    fn on_consume_refuses_corrupt_duration_but_not_sub_tick() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let world = || ConsumeWorld {
            rng: LegacyRandom::new(42),
            player: true,
            infinite: false,
            infinite_calls: 0,
            start_using_calls: 0,
            consume_events: 0,
        };
        // Direct completion must not bypass `start`'s corrupt
        // refusal: no event, no shrink.
        for seconds in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.6,
            107_374_182.0,
            1e30,
            f32::MAX,
        ] {
            let stack = stacks.create(7, 3, Prototype::new([]));
            let mut world = world();
            consumable(seconds)
                .on_consume(&mut world, (), stack.clone())
                .unwrap();
            assert_eq!(stack.read().count(), 3, "{seconds}");
            assert_eq!(world.consume_events, 0, "{seconds}");
        }
        // A legit sub-tick (and a normal) duration still
        // completes: event fired, one shrunk.
        for seconds in [0.0, -0.0, 0.049, 1.6] {
            let stack = stacks.create(7, 3, Prototype::new([]));
            let mut world = world();
            consumable(seconds)
                .on_consume(&mut world, (), stack.clone())
                .unwrap();
            assert_eq!(stack.read().count(), 2, "{seconds}");
            assert_eq!(world.consume_events, 1, "{seconds}");
        }
    }

    #[test]
    fn empty_stack_never_starts_or_completes() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let world = || ConsumeWorld {
            rng: LegacyRandom::new(42),
            player: true,
            infinite: false,
            infinite_calls: 0,
            start_using_calls: 0,
            consume_events: 0,
        };
        // Count-0 / negative-count stored item and air with a
        // positive count are all empty: no timed start, no
        // instant consume, no completion event or shrink.
        for (item, count) in [(7, 0), (7, -2), (0, 3)] {
            for seconds in [1.6, 0.0] {
                let stack = stacks.create(item, count, Prototype::new([]));
                let mut world = world();
                assert_eq!(
                    consumable(seconds)
                        .start(&mut world, stack.clone(), ())
                        .unwrap(),
                    ConsumeResult::Fail,
                    "{item} {count} {seconds}"
                );
                assert_eq!(world.start_using_calls, 0);
                assert_eq!(world.consume_events, 0);
                // The predicate agrees: empty is not consumable.
                assert!(
                    !consumable(seconds)
                        .can_consume(&mut world, &stack)
                        .unwrap(),
                    "{item} {count} {seconds}"
                );
            }
            let stack = stacks.create(item, count, Prototype::new([]));
            let mut world = world();
            consumable(1.6)
                .on_consume(&mut world, (), stack.clone())
                .unwrap();
            assert_eq!(world.consume_events, 0, "{item} {count}");
            assert_eq!(stack.read().count(), 0, "{item} {count}");
        }
        // A non-empty stack still completes (counter is live).
        let stack = stacks.create(7, 3, Prototype::new([]));
        let mut world = world();
        consumable(1.6)
            .on_consume(&mut world, (), stack.clone())
            .unwrap();
        assert_eq!(world.consume_events, 1);
        assert_eq!(stack.read().count(), 2);
        // ...and the predicate still accepts a non-empty stack.
        assert!(consumable(1.6)
            .can_consume(&mut world, &stack)
            .unwrap());
    }

    #[test]
    fn emit_non_positive_count_spawns_nothing_but_still_sounds() {
        // Vanilla's particle spawn loop is empty for count <= 0:
        // no spawn, no particle random draw, sound still plays
        // with the volume/pitch draws first in the stream.
        for count in [0, -1, i32::MIN] {
            let mut world = emit_world(false);
            consumable(1.6)
                .emit(&mut world, (), (), count)
                .unwrap();
            let mut reference = LegacyRandom::new(42);
            let volume =
                0.5 + 0.5 * reference.next_int_bound(2).unwrap() as f32;
            let pitch = reference.triangle_float(1.0, 0.2);
            assert!(world.particles.is_empty(), "{count}");
            assert_eq!(
                world.played,
                [("minecraft:entity.generic.eat".to_owned(), volume, pitch)],
                "{count}"
            );
            assert_eq!(world.rng.next_int(), reference.next_int(), "{count}");
        }
    }

    #[test]
    fn can_consume_agrees_with_start_on_corrupt_duration() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let stack = stacks.create(7, 3, Prototype::new([]));
        let mut world = ConsumeWorld {
            rng: LegacyRandom::new(42),
            player: true,
            infinite: false,
            infinite_calls: 0,
            start_using_calls: 0,
            consume_events: 0,
        };
        // No food component: only the duration decides. Corrupt
        // durations are not consumable; legit sub-tick and
        // normal durations still are.
        for seconds in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.6,
            107_374_182.0,
            1e30,
            f32::MAX,
        ] {
            assert!(
                !consumable(seconds)
                    .can_consume(&mut world, &stack)
                    .unwrap(),
                "{seconds}"
            );
        }
        for seconds in [0.0, -0.0, 0.049, 1.6] {
            assert!(
                consumable(seconds)
                    .can_consume(&mut world, &stack)
                    .unwrap(),
                "{seconds}"
            );
        }
    }

    #[test]
    fn should_emit_cadence_gate_matches_reference_formula() {
        // Regression for the cadence-gate early-out in
        // `should_emit`/`should_emit_ticks`: skipping the
        // float conversions off the 4-tick grid must not
        // change any result versus the reference formula
        // (bounds first, then threshold and `remaining % 4`).
        fn reference(total: i32, remaining: i32) -> bool {
            if total <= 0 || remaining < 0 || remaining > total {
                return false;
            }
            let elapsed = total - remaining;
            let threshold = (total as f32 * 0.21875) as i32;
            elapsed > threshold && remaining % 4 == 0
        }
        let totals = [
            i32::MIN,
            -32,
            -1,
            0,
            1,
            2,
            3,
            4,
            5,
            9,
            16,
            32,
            40,
            130,
            255,
            256,
            1_000,
            // Around the exact-integer threshold bound:
            // 2_396_745 is the last total whose `7 * total`
            // fits f32's mantissa; 2_396_777 is the first
            // total where the float product rounds across
            // an integer and the integer formula would
            // diverge, so it must take the float path.
            2_396_744,
            2_396_745,
            2_396_746,
            2_396_777,
            16_777_215,
            16_777_216,
            2_147_483_520,
            i32::MAX,
        ];
        for total in totals {
            let mut remainings: Vec<i32> =
                (-9..=141).chain([i32::MIN, -8, -4]).collect();
            // On-grid and off-grid values around the total
            // itself, where the bounds check decides.
            for delta in [-9, -5, -4, -1, 0, 1, 4, 5, 9] {
                if let Some(remaining) = total.checked_add(delta) {
                    remainings.push(remaining);
                }
            }
            // On-grid and off-grid values around the
            // threshold crossing itself (`remaining` where
            // elapsed passes the threshold), which the
            // ranges above never reach for large totals.
            if total > 0 {
                let crossing =
                    total - (total as f32 * 0.21875) as i32;
                for delta in [-9, -5, -4, -1, 0, 1, 4, 5, 9] {
                    if let Some(remaining) =
                        crossing.checked_add(delta)
                    {
                        remainings.push(remaining);
                    }
                }
            }
            remainings.push(i32::MAX);
            for remaining in remainings {
                assert_eq!(
                    should_emit_ticks(total, remaining),
                    reference(total, remaining),
                    "total {total} remaining {remaining}"
                );
            }
        }
        // The method's hoisted gate agrees with the kernel
        // for legit, sub-tick, and corrupt durations alike.
        for seconds in [0.0, -0.0, 0.049, 0.8, 1.6, 2.0, f32::NAN, -1.6, 1e30]
        {
            let c = consumable(seconds);
            for remaining in -9..=45 {
                assert_eq!(
                    c.should_emit(remaining),
                    reference(c.ticks(), remaining),
                    "{seconds} {remaining}"
                );
            }
        }
    }
}
