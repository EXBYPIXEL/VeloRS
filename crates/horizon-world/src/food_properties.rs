//! Food component listener: consumption sounds, stored hunger and burp ordering.
use crate::food::FoodData;
use horizon_core::{geometry::Vec3, random::RandomSource};
#[derive(Clone, Copy, Debug)]
pub struct FoodProperties {
    pub nutrition: i32,
    pub saturation: f32,
    pub can_always_eat: bool,
}
impl PartialEq for FoodProperties {
    fn eq(&self, other: &Self) -> bool {
        let bits = |f: f32| if f.is_nan() { 0x7fc00000 } else { f.to_bits() };
        self.nutrition == other.nutrition
            && bits(self.saturation) == bits(other.saturation)
            && self.can_always_eat == other.can_always_eat
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCategory {
    Neutral,
    Players,
}
pub struct ConsumptionSound<L, S> {
    pub level: L,
    pub position: Vec3,
    pub sound: S,
    pub category: SoundCategory,
    pub volume: f32,
    pub pitch: f32,
}
pub(crate) trait FoodConsumptionWorld {
    type Error;
    type Level: Copy;
    type Sound: Clone;
    type Random: Copy;
    type Source: RandomSource;
    fn get_random(&mut self) -> Result<Self::Random, Self::Error>;
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Source;
    /// Entity coordinate getters read its position field directly.
    fn position(&self) -> Vec3;
    fn is_player(&self) -> bool;
    /// The virtual player getter may change which stored FoodData is returned.
    fn food_data(&mut self) -> Result<&mut FoodData, Self::Error>;
    /// Native level sound call excludes no source entity (source argument null).
    fn play_sound(
        &mut self,
        sound: ConsumptionSound<Self::Level, Self::Sound>,
    ) -> Result<(), Self::Error>;
}
impl FoodProperties {
    pub(crate) fn on_consume<W: FoodConsumptionWorld>(
        &self,
        world: &mut W,
        level: W::Level,
        consume_sound: W::Sound,
        burp_sound: W::Sound,
    ) -> Result<(), W::Error> {
        let random = world.get_random()?;
        let position = world.position();
        let pitch = world.random_source(random).triangle_float(1.0, 0.4);
        world.play_sound(ConsumptionSound {
            level,
            position,
            sound: consume_sound,
            category: SoundCategory::Neutral,
            volume: 1.0,
            pitch,
        })?;
        if world.is_player() {
            world
                .food_data()?
                .eat_properties(self.nutrition, self.saturation);
            let position = world.position();
            let pitch = 0.9f32 + world.random_source(random).next_float() * (1.0f32 - 0.9f32);
            world.play_sound(ConsumptionSound {
                level,
                position,
                sound: burp_sound,
                category: SoundCategory::Players,
                volume: 0.5,
                pitch,
            })?;
        }
        Ok(())
    }
}

/// Bedrock harmonization: ordinary stored player state (the live server
/// keeps hunger/saturation as f32 fields, not a `FoodData` object).
/// Sounds are collected in Horizon order with Horizon's volume/pitch/
/// category, but they have no wire effect today: the sole live caller
/// of `on_consume_stored` (server eat completion) discards the returned
/// list and emits its eat/burp cues separately. The list is kept so
/// that caller can adopt it without re-deriving Horizon's ordering;
/// until then it must not be counted as emitted sound.
struct StoredFoodConsumption<'a, R> {
    food: &'a mut FoodData,
    position: Vec3,
    is_player: bool,
    random: &'a mut R,
    sounds: Vec<ConsumptionSound<(), &'static str>>,
}
impl<R: RandomSource> FoodConsumptionWorld for StoredFoodConsumption<'_, R> {
    type Error = std::convert::Infallible;
    type Level = ();
    type Sound = &'static str;
    type Random = ();
    type Source = R;
    fn get_random(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn random_source(&mut self, _random: ()) -> &mut R {
        self.random
    }
    fn position(&self) -> Vec3 {
        self.position
    }
    fn is_player(&self) -> bool {
        self.is_player
    }
    fn food_data(&mut self) -> Result<&mut FoodData, Self::Error> {
        Ok(self.food)
    }
    fn play_sound(
        &mut self,
        sound: ConsumptionSound<(), &'static str>,
    ) -> Result<(), Self::Error> {
        self.sounds.push(sound);
        Ok(())
    }
}
impl FoodProperties {
    /// Live Bedrock entry: run Horizon's `on_consume` over stored
    /// hunger/saturation (integer hunger points, clamped 0..=20 in and
    /// out exactly as the former `eat_food` funnel clamped them;
    /// non-finite saturation reads 0, non-finite hunger reads full
    /// as in `player_food`'s projection and the drain invariant)
    /// and return the new (hunger, saturation) plus the ordered
    /// consumption sounds. Caller owns the dead/unspawned gate,
    /// as before.
    pub fn on_consume_stored<R: RandomSource>(
        &self,
        hunger: f32,
        saturation: f32,
        position: Vec3,
        random: &mut R,
        consume_sound: &'static str,
        burp_sound: &'static str,
    ) -> (f32, f32, Vec<ConsumptionSound<(), &'static str>>) {
        // Non-finite hunger reads full (20), matching
        // `player_food::bedrock_food` and the drain invariant that
        // writes hunger back: the bare cast read NaN and -inf as
        // 0, so a corrupt restore that the can-eat guard treated
        // as full (only always-edible food passes) came out of
        // eat completion near-starving, with its stored
        // saturation wiped by the 0 clamp bound below.
        // Saturation's invariant bound is the stored hunger
        // level itself, not its truncated integer points: a
        // fractional restore (food_storage preserves e.g.
        // hunger 10.5 / saturation 10.5, and `eat_properties`
        // caps stored saturation at 20 precisely to keep that
        // fraction intact) lost the fraction here even when
        // this food raised hunger well above it, where the
        // former `eat_food` funnel kept it. One finiteness
        // branch derives both forms; the values are unchanged.
        let (hunger_points, hunger_level) = if hunger.is_finite() {
            ((hunger as i32).clamp(0, 20), hunger.clamp(0.0, 20.0))
        } else {
            (20, 20.0)
        };
        let mut food = FoodData {
            food: hunger_points,
            // Sanitize before `eat_properties`, not only on the way
            // out: a stored NaN otherwise poisons the gain to 0 and
            // a stored +inf saturates to the hunger cap, neither of
            // which is "non-finite saturation reads 0". Finite but
            // out-of-invariant stored saturation clamps to the
            // vanilla 0..=hunger range for the same reason: raw, a
            // corrupt negative value would eat this food's gain and
            // a corrupt huge value would absorb a negative gain.
            saturation: if saturation.is_finite() {
                saturation.clamp(0.0, hunger_level)
            } else {
                0.0
            },
            ..Default::default()
        };
        let sounds = {
            let mut world = StoredFoodConsumption {
                food: &mut food,
                position,
                is_player: true,
                random,
                // Exactly two sounds are pushed here (player,
                // infallible: consume then burp); exact capacity
                // avoids the default growth allocation of four
                // 56-byte slots for a list the caller discards.
                sounds: Vec::with_capacity(2),
            };
            let _ = self.on_consume(&mut world, (), consume_sound, burp_sound);
            world.sounds
        };
        // `eat_properties` owns the output invariant (the stored
        // world above always runs it: player, infallible): it
        // leaves `food.food` in 0..=20 and `food.saturation`
        // finite in 0..=food.food -- a NaN gain is no gain,
        // infinite gains clamp to the bound, and its clamp
        // folds -0.0 to +0.0. Re-clamping and re-checking
        // finiteness here was therefore dead work on every eat;
        // returning the fields directly is bit-identical.
        (food.food as f32, food.saturation, sounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    #[test]
    fn stored_consume_eats_then_burps_in_horizon_order() {
        let bread = FoodProperties {
            nutrition: 5,
            saturation: 6.0,
            can_always_eat: false,
        };
        let mut rng = LegacyRandom::new(42);
        let (hunger, saturation, sounds) = bread.on_consume_stored(
            18.0,
            2.0,
            Vec3 { x: 1.0, y: 64.0, z: -2.0 },
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (20.0, 8.0));
        assert_eq!(sounds.len(), 2);
        // Exact-capacity regression: default Vec growth
        // allocated four slots for these two sounds.
        assert_eq!(sounds.capacity(), 2);
        assert_eq!(sounds[0].sound, "random.eat");
        assert_eq!(sounds[0].category, SoundCategory::Neutral);
        assert_eq!(sounds[0].volume, 1.0);
        assert!((0.6..=1.4).contains(&sounds[0].pitch));
        assert_eq!(sounds[1].sound, "random.burp");
        assert_eq!(sounds[1].category, SoundCategory::Players);
        assert_eq!(sounds[1].volume, 0.5);
        assert!((0.9..=1.0).contains(&sounds[1].pitch));
        assert_eq!(sounds[1].position, Vec3 { x: 1.0, y: 64.0, z: -2.0 });
    }

    #[test]
    fn stored_consume_keeps_former_eat_food_clamps() {
        let bad = FoodProperties {
            nutrition: -4,
            saturation: -6.0,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = bad.on_consume_stored(
            10.0,
            f32::NAN,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (6.0, 0.0));
    }

    #[test]
    fn stored_consume_reads_non_finite_saturation_as_zero_before_gain() {
        let bread = FoodProperties {
            nutrition: 5,
            saturation: 6.0,
            can_always_eat: false,
        };
        for stored in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut rng = LegacyRandom::new(7);
            let (hunger, saturation, _) = bread.on_consume_stored(
                10.0,
                stored,
                Vec3::default(),
                &mut rng,
                "random.eat",
                "random.burp",
            );
            assert_eq!((hunger, saturation), (15.0, 6.0), "stored {stored}");
        }
    }

    #[test]
    fn stored_consume_reads_non_finite_hunger_as_full() {
        // Same invariant as `player_food::bedrock_food`: NaN and
        // -inf must not come out of eat completion as starving
        // (bare cast read both as 0 and wiped stored saturation
        // through the 0 clamp bound); +inf already read full.
        let bread = FoodProperties {
            nutrition: 5,
            saturation: 6.0,
            can_always_eat: true,
        };
        for stored in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut rng = LegacyRandom::new(7);
            let (hunger, saturation, _) = bread.on_consume_stored(
                stored,
                2.0,
                Vec3::default(),
                &mut rng,
                "random.eat",
                "random.burp",
            );
            assert_eq!((hunger, saturation), (20.0, 8.0), "stored {stored}");
        }
    }

    #[test]
    fn stored_consume_clamps_out_of_invariant_saturation_before_gain() {
        let bread = FoodProperties {
            nutrition: 5,
            saturation: 6.0,
            can_always_eat: false,
        };
        let mut rng = LegacyRandom::new(7);
        // Corrupt negative stored saturation reads as the floor;
        // it must not eat the bread's 6.0 gain.
        let (hunger, saturation, _) = bread.on_consume_stored(
            10.0,
            -10.0,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (15.0, 6.0));
        // Stored saturation above the hunger level caps at that
        // level before a negative gain is applied.
        let drain = FoodProperties {
            nutrition: 0,
            saturation: -6.0,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = drain.on_consume_stored(
            10.0,
            100.0,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (10.0, 4.0));
    }

    #[test]
    fn stored_consume_keeps_fractional_saturation_up_to_fractional_hunger() {
        // Fractional restore (hunger 10.5 / saturation 10.5 is
        // in-invariant: saturation <= hunger level): the
        // pre-gain clamp bound is the hunger level, not its
        // truncated points, so eating food that raises hunger
        // above the fraction keeps it, as the former
        // `eat_food` funnel and `eat_properties` did.
        let plain = FoodProperties {
            nutrition: 5,
            saturation: 0.0,
            can_always_eat: false,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = plain.on_consume_stored(
            10.5,
            10.5,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (15.0, 10.5));
        // A negative gain likewise applies to the full
        // fractional stored value, not the truncated bound.
        let drain = FoodProperties {
            nutrition: 1,
            saturation: -0.5,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = drain.on_consume_stored(
            10.5,
            10.5,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (11.0, 10.0));
    }

    #[test]
    fn stored_consume_extreme_nutrition_caps_instead_of_wrapping() {
        let huge = FoodProperties {
            nutrition: i32::MAX,
            saturation: f32::NAN,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        // NaN saturation gain is no gain; hunger caps at 20.
        let (hunger, saturation, _) = huge.on_consume_stored(
            10.0,
            2.0,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (20.0, 2.0));
        let starve = FoodProperties {
            nutrition: i32::MIN,
            saturation: f32::INFINITY,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = starve.on_consume_stored(
            10.0,
            2.0,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (0.0, 0.0));
    }

    #[test]
    fn stored_consume_output_is_canonical_and_bounded_at_extremes() {
        // Pins the `eat_properties` output invariant that
        // `on_consume_stored` now returns directly: hunger in
        // 0..=20, saturation finite in 0..=hunger, and any zero
        // is +0.0 -- never -0.0 or NaN, whatever was stored or
        // gained.
        let cases = [
            // (nutrition, saturation gain, stored hunger, stored saturation)
            (0, -0.0, 10.0, -0.0),
            (5, f32::INFINITY, 10.0, 2.0),
            (5, f32::NEG_INFINITY, 10.0, 2.0),
            (i32::MAX, f32::INFINITY, f32::NAN, f32::INFINITY),
            (i32::MIN, f32::NEG_INFINITY, f32::INFINITY, 20.0),
            (-1, -0.0, 0.0, -0.0),
            (1, f32::NAN, -0.0, -0.0),
        ];
        for (nutrition, gain, stored_hunger, stored_saturation) in cases {
            let food = FoodProperties {
                nutrition,
                saturation: gain,
                can_always_eat: true,
            };
            let mut rng = LegacyRandom::new(7);
            let (hunger, saturation, _) = food.on_consume_stored(
                stored_hunger,
                stored_saturation,
                Vec3::default(),
                &mut rng,
                "random.eat",
                "random.burp",
            );
            assert!(
                hunger.is_finite() && (0.0..=20.0).contains(&hunger),
                "hunger {hunger} for case {nutrition}/{gain}/{stored_hunger}"
            );
            assert!(
                saturation.is_finite() && (0.0..=hunger).contains(&saturation),
                "saturation {saturation} vs hunger {hunger} \
                 for case {nutrition}/{gain}/{stored_hunger}/{stored_saturation}"
            );
            if hunger == 0.0 {
                assert_eq!(hunger.to_bits(), 0.0f32.to_bits());
            }
            if saturation == 0.0 {
                assert_eq!(saturation.to_bits(), 0.0f32.to_bits());
            }
        }
        // Exact endpoints for the infinite gains.
        let feast = FoodProperties {
            nutrition: 5,
            saturation: f32::INFINITY,
            can_always_eat: true,
        };
        let mut rng = LegacyRandom::new(7);
        let (hunger, saturation, _) = feast.on_consume_stored(
            10.0,
            2.0,
            Vec3::default(),
            &mut rng,
            "random.eat",
            "random.burp",
        );
        assert_eq!((hunger, saturation), (15.0, 15.0));
    }

    #[test]
    fn equality_matches_java_float_to_int_bits() {
        // Wired via horizon-items ingredient equality on
        // `minecraft:food`: all NaN payloads agree, signed zeros differ.
        let nan_a = FoodProperties {
            nutrition: 1,
            saturation: f32::from_bits(0x7fc0_0001),
            can_always_eat: false,
        };
        let nan_b = FoodProperties {
            saturation: f32::NAN,
            ..nan_a
        };
        assert_eq!(nan_a, nan_b);
        let pos_zero = FoodProperties {
            saturation: 0.0,
            ..nan_a
        };
        let neg_zero = FoodProperties {
            saturation: -0.0,
            ..nan_a
        };
        assert_ne!(pos_zero, neg_zero);
    }

    #[test]
    fn non_player_consume_plays_only_consume_sound_and_does_not_eat() {
        let bread = FoodProperties {
            nutrition: 5,
            saturation: 6.0,
            can_always_eat: false,
        };
        let mut food = FoodData {
            food: 10,
            saturation: 2.0,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(42);
        let sounds = {
            let mut world = StoredFoodConsumption {
                food: &mut food,
                position: Vec3::default(),
                is_player: false,
                random: &mut rng,
                sounds: Vec::new(),
            };
            bread
                .on_consume(&mut world, (), "random.eat", "random.burp")
                .unwrap();
            world.sounds
        };
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].sound, "random.eat");
        assert_eq!(sounds[0].category, SoundCategory::Neutral);
        assert_eq!((food.food, food.saturation), (10, 2.0));
    }
}
