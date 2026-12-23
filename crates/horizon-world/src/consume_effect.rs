//! Concrete non-teleport consume effects. Actor status storage and sound
//! delivery are supplied by the world; effect instance copies are native copies.
//!
//! Production surface: the live server (`src/server.rs`
//! `apply_consume_effects`/`run_consume_effect`) constructs
//! [`BedrockConsumeEffect`] and maps [`bedrock_sound_name`]; execution
//! runs through `stored_consume::apply_bedrock_stored_consume` in this
//! crate. `EffectWorld`, `ConsumeEffect::apply` and `FloatDraw` have
//! no caller outside this crate, so they are `pub(crate)`, not API.
use crate::status_effect::EffectInstance;
use horizon_core::{position::BlockPos, random::RandomSource};

#[derive(Clone, Debug)]
pub enum ConsumeEffect<H, S, Set = Vec<H>> {
    ApplyStatus {
        effects: Vec<EffectInstance<H>>,
        probability: f32,
    },
    RemoveStatus(Set),
    ClearStatus,
    PlaySound(S),
}
impl<H: PartialEq, S: PartialEq, Set: PartialEq> PartialEq for ConsumeEffect<H, S, Set> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ApplyStatus {
                    effects: a,
                    probability: p,
                },
                Self::ApplyStatus {
                    effects: b,
                    probability: q,
                },
            ) => {
                let bits = |v: f32| if v.is_nan() { 0x7fc00000 } else { v.to_bits() };
                a == b && bits(*p) == bits(*q)
            }
            (Self::RemoveStatus(a), Self::RemoveStatus(b)) => a == b,
            (Self::ClearStatus, Self::ClearStatus) => true,
            (Self::PlaySound(a), Self::PlaySound(b)) => a == b,
            _ => false,
        }
    }
}
pub(crate) trait EffectWorld<H, S, Set> {
    type Error;
    type Level: Copy;
    type Random: Copy;
    type Source: RandomSource;
    type SoundCategory;
    fn get_random(&mut self) -> Result<Self::Random, Self::Error>;
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Source;
    fn add_effect(&mut self, effect: EffectInstance<H>) -> Result<bool, Self::Error>;
    /// Resolve direct or named holder sets when execution begins. Native tag
    /// rebinding replaces the list; the current iteration retains its list.
    fn effect_set(&self, set: &Set) -> Vec<H>;
    fn remove_effect(&mut self, effect: H) -> Result<bool, Self::Error>;
    fn remove_all_effects(&mut self) -> Result<bool, Self::Error>;
    fn block_position(&mut self) -> Result<BlockPos, Self::Error>;
    fn sound_category(&mut self) -> Result<Self::SoundCategory, Self::Error>;
    /// Excluded entity is null; volume and pitch are both one.
    fn play_sound(
        &mut self,
        level: Self::Level,
        position: BlockPos,
        sound: S,
        category: Self::SoundCategory,
    ) -> Result<(), Self::Error>;
}
impl<H: Clone, S: Clone, Set> ConsumeEffect<H, S, Set> {
    pub(crate) fn apply<W: EffectWorld<H, S, Set>>(
        &self,
        world: &mut W,
        level: W::Level,
    ) -> Result<bool, W::Error> {
        match self {
            Self::ApplyStatus {
                effects,
                probability,
            } => {
                let random = world.get_random()?;
                // Horizon's gate is `next_float() >= probability`
                // refuses; spelled as a negated `<` it is identical
                // for every valid draw/probability, and a NaN on
                // either side (corrupt data, never a Java
                // `nextFloat`) refuses instead of always applying.
                if !(world.random_source(random).next_float() < *probability) {
                    return Ok(false);
                }
                let mut changed = false;
                for effect in effects {
                    if world.add_effect(effect.copy_instance())? {
                        changed = true;
                    }
                }
                Ok(changed)
            }
            Self::RemoveStatus(effects) => {
                let effects = world.effect_set(effects);
                let mut changed = false;
                for effect in effects {
                    if world.remove_effect(effect)? {
                        changed = true;
                    }
                }
                Ok(changed)
            }
            Self::ClearStatus => world.remove_all_effects(),
            Self::PlaySound(sound) => {
                let position = world.block_position()?;
                let sound = sound.clone();
                let category = world.sound_category()?;
                world.play_sound(level, position, sound, category)?;
                Ok(true)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the concrete `String`-keyed effect the live
// server executes. Horizon semantics above stay the single owner of
// ordering and of the probability gate (one `next_float` draw per
// ApplyStatus entry, drawn even at probability 1.0, `>=` refuses);
// the host only supplies Bedrock storage, packets and sound output.
// ---------------------------------------------------------------------------

use crate::status_effect::Details;
use horizon_core::random::{InvalidBound, PositionalRandom};

/// A consume effect with Bedrock effect/sound names (`speed`,
/// `minecraft:entity.player.burp`) and a direct holder list.
pub type BedrockConsumeEffect = ConsumeEffect<String, String, Vec<String>>;

impl ConsumeEffect<String, String, Vec<String>> {
    /// `ApplyStatusEffectsConsumeEffect` from decoded spec rows
    /// `(effect name, duration, amplifier, ambient, visible, icon)`.
    pub fn apply_status(
        specs: impl IntoIterator<Item = (String, i32, i32, bool, bool, bool)>,
        probability: f32,
    ) -> Self {
        Self::ApplyStatus {
            effects: specs
                .into_iter()
                .map(|(effect, duration, amplifier, ambient, visible, show_icon)| {
                    EffectInstance::new(
                        effect,
                        Details {
                            duration,
                            amplifier,
                            ambient,
                            visible,
                            show_icon,
                        },
                        None,
                    )
                })
                .collect(),
            probability,
        }
    }

    /// `RemoveStatusEffectsConsumeEffect` over a direct holder list.
    pub fn remove_status(names: Vec<String>) -> Self {
        Self::RemoveStatus(names)
    }
}

/// Java sound id -> Bedrock `PlaySound` wire name for the sounds a
/// consume effect can carry. `None` outside the table: the caller
/// logs it, never guesses a name.
pub fn bedrock_sound_name(java_id: &str) -> Option<&'static str> {
    // A bare Java id is in the `minecraft` namespace. Any other
    // namespace is a different sound event even when its path
    // happens to spell a vanilla one, so it must not be projected
    // onto the vanilla Bedrock sound.
    // `Identifier.bySeparator`: a bare path and an empty
    // namespace (`:entity.player.burp`) are both `minecraft:`.
    let path = if let Some(path) = java_id.strip_prefix("minecraft:") {
        path
    } else if let Some(path) = java_id.strip_prefix(':') {
        path
    } else if java_id.contains(':') {
        return None;
    } else {
        java_id
    };
    // Dispatch on length first: the table's path lengths are
    // unique except `entity.generic.eat`/`entity.player.burp`
    // (both 18), so the table lookup itself runs at most two
    // string comparisons instead of walking every row in order,
    // and a path of any other length is rejected outright.
    match path.len() {
        14 if path == "item.totem.use" => Some("random.totem"),
        18 => match path {
            "entity.generic.eat" => Some("random.eat"),
            "entity.player.burp" => Some("random.burp"),
            _ => None,
        },
        20 if path == "entity.generic.drink" => Some("random.drink"),
        21 if path == "entity.player.levelup" => Some("random.levelup"),
        23 if path == "item.honey_bottle.drink" => Some("random.drink_honey"),
        // The ominous bottle's vanilla `on_consume_effects`
        // `play_sound` (the only vanilla consume `play_sound`):
        // Bedrock names the bottle-break cue `end_use`, not
        // Java's `dispose`, so without this row the caller
        // logged it unprojected and the drink finished silent.
        27 if path == "item.ominous_bottle.dispose" => {
            Some("ominous_bottle.end_use")
        }
        28 if path == "entity.experience_orb.pickup" => Some("random.orb"),
        _ => None,
    }
}

/// The single probability draw, exposed as a Horizon
/// `RandomSource` so the kernel above consumes it unchanged.
/// Only `next_float` is reachable from `ConsumeEffect::apply`
/// (via `stored_consume`); the rest of the trait is filler
/// derived from the same draw instead of panicking, and is not
/// a usable random stream -- hence `pub(crate)`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FloatDraw(pub(crate) f32);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FloatDrawPositional(pub(crate) f32);

impl FloatDraw {
    /// Java `nextFloat` range is `[0, 1)`. The host draw is an
    /// `f64` narrowed to `f32`, which can round up to exactly
    /// `1.0`; unclamped, that draw would refuse even probability
    /// `1.0`. Finite out-of-range draws clamp into range;
    /// non-finite draws (NaN or either infinity, all corrupt
    /// here) become NaN so the gate above refuses them instead
    /// of clamping `-inf` to an always-applying `0.0`.
    fn normalized(self) -> f32 {
        const LARGEST_BELOW_ONE: f32 = f32::from_bits(0x3f7f_ffff);
        if self.0.is_finite() {
            self.0.clamp(0.0, LARGEST_BELOW_ONE)
        } else {
            f32::NAN
        }
    }
}

impl PositionalRandom for FloatDrawPositional {
    type Source = FloatDraw;
    fn at(&self, _position: BlockPos) -> FloatDraw {
        FloatDraw(self.0)
    }
    fn from_seed(&self, _seed: i64) -> FloatDraw {
        FloatDraw(self.0)
    }
    fn from_hash_of(&self, _name: &str) -> FloatDraw {
        FloatDraw(self.0)
    }
    fn from_hash_of_utf16(&self, _name: &[u16]) -> FloatDraw {
        FloatDraw(self.0)
    }
}

impl RandomSource for FloatDraw {
    type Positional = FloatDrawPositional;
    fn set_seed(&mut self, seed: i64) {
        // SplitMix64 finalizer over the seed, top 24 bits scaled
        // into `[0, 1)`. (The old `(seed as f32).fract()` mapped
        // every integer seed to `0.0`.)
        let mut z = (seed as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        self.0 = (z >> 40) as f32 / (1u32 << 24) as f32;
    }
    fn next_int(&mut self) -> i32 {
        // Java `nextInt()` spans the full signed range; scaling
        // by `i32::MAX` alone never produced a negative value.
        // Map `[0, 1)` onto `[i32::MIN, i32::MAX]` in `f64`
        // (the `f32` draw is exact there); a corrupt NaN draw
        // stays 0 instead of saturating to an endpoint.
        let draw = self.normalized();
        if draw.is_nan() {
            0
        } else {
            ((f64::from(draw) * 4_294_967_296.0) as i64 - 2_147_483_648) as i32
        }
    }
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            return Err(InvalidBound);
        }
        // Exact `floor(draw * bound)` in integer arithmetic:
        // a float product is not exact here -- in `f32` a bound
        // above 2^24 is not even representable (draw 0.5 with
        // bound 1_000_000_007 gave 500_000_000, not 500_000_003),
        // and in `f64` the 55-bit product of a 24-bit draw
        // mantissa and a 31-bit bound still rounds, up across an
        // integer when the exact product sits just below one.
        // Decompose the normalized draw (in `[0, 1)`, or NaN)
        // into `mantissa * 2^-shift`; the product fits `u64`
        // (24 + 31 bits) and the shift floors it. A corrupt NaN
        // draw stays 0, as in `next_int`.
        let draw = self.normalized();
        if draw.is_nan() || draw == 0.0 {
            return Ok(0);
        }
        let bits = draw.to_bits();
        let exponent = (bits >> 23) & 0xff;
        let fraction = u64::from(bits & 0x007f_ffff);
        let (mantissa, shift) = if exponent == 0 {
            (fraction, 149)
        } else {
            (fraction | (1 << 23), 150 - exponent)
        };
        let product = mantissa * bound as u64;
        Ok(if shift >= 64 {
            0
        } else {
            (product >> shift) as i32
        })
    }
    fn next_long(&mut self) -> i64 {
        // Same full-signed-range mapping as `next_int`: the old
        // scaling by `i64::MAX` never produced a negative value.
        let draw = self.normalized();
        if draw.is_nan() {
            0
        } else {
            ((f64::from(draw) * 2.0 - 1.0) * 9_223_372_036_854_775_808.0) as i64
        }
    }
    fn next_boolean(&mut self) -> bool {
        self.normalized() < 0.5
    }
    fn next_float(&mut self) -> f32 {
        self.normalized()
    }
    fn next_double(&mut self) -> f64 {
        f64::from(self.normalized())
    }
    fn next_gaussian(&mut self) -> f64 {
        // The trait promises a standard-normal draw; the old
        // constant `0.0` had variance zero. A single draw cannot
        // run Marsaglia's polar method (it needs a stream and a
        // cached second value), but the inverse CDF of a uniform
        // draw is exactly standard normal, so map the draw
        // through it. A corrupt non-finite draw stays 0, as in
        // `next_int`.
        let draw = self.normalized();
        if draw.is_nan() {
            return 0.0;
        }
        // One Java `nextFloat` step (2^-24) from either
        // endpoint, so the inverse CDF stays finite at draw
        // `0.0` and at the clamped just-below-one draw.
        let p = f64::from(draw)
            .clamp(1.0 / 16_777_216.0, 1.0 - 1.0 / 16_777_216.0);
        let (tail, sign) = if p < 0.5 {
            (p, -1.0)
        } else {
            (1.0 - p, 1.0)
        };
        // Abramowitz & Stegun 26.2.23 inverse-normal
        // approximation, absolute error below 4.5e-4.
        let t = (-2.0 * tail.ln()).sqrt();
        let numerator = 2.515_517 + t * (0.802_853 + t * 0.010_328);
        let denominator =
            1.0 + t * (1.432_788 + t * (0.189_269 + t * 0.001_308));
        sign * (t - numerator / denominator)
    }
    fn fork_positional(&mut self) -> FloatDrawPositional {
        FloatDrawPositional(self.0)
    }
    fn fork(&mut self) -> Self {
        *self
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    /// Direct `EffectWorld` double: production runs this kernel
    /// through `stored_consume::apply_bedrock_stored_consume`, so
    /// there is deliberately no second Bedrock host/world here.
    #[derive(Default)]
    struct Host {
        draws: Vec<f32>,
        events: Vec<String>,
        draw: FloatDraw,
    }
    impl EffectWorld<String, String, Vec<String>> for Host {
        type Error = std::convert::Infallible;
        type Level = ();
        type Random = f32;
        type Source = FloatDraw;
        type SoundCategory = ();
        fn get_random(&mut self) -> Result<f32, Self::Error> {
            let draw = self.draws.remove(0);
            self.events.push(format!("draw {draw}"));
            Ok(draw)
        }
        fn random_source(&mut self, random: f32) -> &mut FloatDraw {
            self.draw = FloatDraw(random);
            &mut self.draw
        }
        fn add_effect(
            &mut self,
            effect: EffectInstance<String>,
        ) -> Result<bool, Self::Error> {
            let data = effect.read();
            self.events.push(format!(
                "add {} {} {} {} {} {}",
                data.effect,
                data.details.duration,
                data.details.amplifier,
                data.details.ambient,
                data.details.visible,
                data.details.show_icon
            ));
            Ok(true)
        }
        fn effect_set(&self, set: &Vec<String>) -> Vec<String> {
            set.clone()
        }
        fn remove_effect(
            &mut self,
            name: String,
        ) -> Result<bool, Self::Error> {
            self.events.push(format!("remove {name}"));
            Ok(name != "absent")
        }
        fn remove_all_effects(&mut self) -> Result<bool, Self::Error> {
            self.events.push("clear".into());
            Ok(true)
        }
        fn block_position(&mut self) -> Result<BlockPos, Self::Error> {
            Ok(BlockPos::new(1, 64, -2))
        }
        fn sound_category(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn play_sound(
            &mut self,
            _level: (),
            position: BlockPos,
            java_id: String,
            _category: (),
        ) -> Result<(), Self::Error> {
            self.events.push(format!(
                "sound {} {} {} {}",
                position.x, position.y, position.z, java_id
            ));
            Ok(())
        }
    }

    fn run(host: &mut Host, effect: &BedrockConsumeEffect) -> bool {
        effect.apply(host, ()).unwrap_or_else(|never| match never {})
    }

    fn specs() -> Vec<(String, i32, i32, bool, bool, bool)> {
        vec![
            ("speed".into(), 200, 1, false, true, true),
            ("poison".into(), 100, 0, true, false, false),
        ]
    }

    #[test]
    fn probability_gate_draws_once_and_refuses_at_or_above() {
        let mut host = Host {
            draws: vec![0.5],
            ..Default::default()
        };
        let effect = BedrockConsumeEffect::apply_status(specs(), 0.5);
        assert!(!run(&mut host, &effect));
        assert_eq!(host.events, ["draw 0.5"]);
    }

    #[test]
    fn probability_one_still_draws_then_adds_in_order() {
        let mut host = Host {
            draws: vec![0.99],
            ..Default::default()
        };
        let effect = BedrockConsumeEffect::apply_status(specs(), 1.0);
        assert!(run(&mut host, &effect));
        assert_eq!(
            host.events,
            [
                "draw 0.99",
                "add speed 200 1 false true true",
                "add poison 100 0 true false false",
            ]
        );
    }

    #[test]
    fn remove_clear_and_sound_reach_the_host() {
        let mut host = Host::default();
        assert!(run(
            &mut host,
            &BedrockConsumeEffect::remove_status(vec![
                "poison".into(),
                "absent".into(),
            ]),
        ));
        assert!(run(&mut host, &BedrockConsumeEffect::ClearStatus));
        assert!(run(
            &mut host,
            &BedrockConsumeEffect::PlaySound(
                "minecraft:entity.player.burp".into(),
            ),
        ));
        assert_eq!(
            host.events,
            [
                "remove poison",
                "remove absent",
                "clear",
                "sound 1 64 -2 minecraft:entity.player.burp",
            ]
        );
    }

    #[test]
    fn bedrock_sound_names_cover_consume_sounds_only() {
        assert_eq!(
            bedrock_sound_name("minecraft:entity.player.burp"),
            Some("random.burp")
        );
        assert_eq!(
            bedrock_sound_name("minecraft:entity.generic.eat"),
            Some("random.eat")
        );
        // Totem death-protection carries the item id, not entity.*.
        assert_eq!(
            bedrock_sound_name("minecraft:item.totem.use"),
            Some("random.totem")
        );
        // Honey has its own Bedrock drink sound, distinct from the
        // generic drink sound; a bare Java id is still minecraft:*.
        assert_eq!(
            bedrock_sound_name("minecraft:item.honey_bottle.drink"),
            Some("random.drink_honey")
        );
        assert_eq!(
            bedrock_sound_name("entity.player.burp"),
            Some("random.burp")
        );
        // Vanilla ominous bottle: its consumable's only
        // `on_consume_effects` entry is this `play_sound`, and
        // Bedrock calls the cue `ominous_bottle.end_use`.
        assert_eq!(
            bedrock_sound_name("minecraft:item.ominous_bottle.dispose"),
            Some("ominous_bottle.end_use")
        );
        // A foreign namespace with a vanilla-looking path is a
        // different sound event and must not play the vanilla one.
        assert_eq!(bedrock_sound_name("example:entity.player.burp"), None);
        assert_eq!(
            bedrock_sound_name("minecraft:example:entity.player.burp"),
            None
        );
        assert_eq!(bedrock_sound_name("minecraft:entity.creeper.primed"), None);
        // Empty namespace is `minecraft:` (`Identifier.bySeparator`),
        // matching the decode boundary in `horizon-items`.
        assert_eq!(
            bedrock_sound_name(":entity.player.burp"),
            Some("random.burp")
        );
        assert_eq!(bedrock_sound_name("minecraft:"), None);
        assert_eq!(bedrock_sound_name(":"), None);
        assert_eq!(bedrock_sound_name(""), None);
        // Every table row in each namespace spelling that means
        // `minecraft:` (plus a foreign namespace), including the
        // rows the spot checks above do not name: generic drink,
        // levelup and experience-orb pickup.
        for (path, bedrock) in [
            ("entity.generic.eat", "random.eat"),
            ("entity.generic.drink", "random.drink"),
            ("item.honey_bottle.drink", "random.drink_honey"),
            ("entity.player.burp", "random.burp"),
            ("entity.player.levelup", "random.levelup"),
            ("item.totem.use", "random.totem"),
            ("entity.experience_orb.pickup", "random.orb"),
            ("item.ominous_bottle.dispose", "ominous_bottle.end_use"),
        ] {
            assert_eq!(
                bedrock_sound_name(&format!("minecraft:{path}")),
                Some(bedrock),
                "{path}"
            );
            assert_eq!(bedrock_sound_name(path), Some(bedrock), "{path}");
            assert_eq!(
                bedrock_sound_name(&format!(":{path}")),
                Some(bedrock),
                "{path}"
            );
            assert_eq!(
                bedrock_sound_name(&format!("example:{path}")),
                None,
                "{path}"
            );
        }
        // Same-length near misses (one per table length, both
        // length-18 rows included) must not match: the lookup
        // dispatches on length, so length alone is never enough.
        for near in [
            "entity.generic.eax",
            "entity.player.burq",
            "item.totem.usf",
            "entity.generic.drinl",
            "entity.player.leveluq",
            "item.honey_bottle.drinl",
            "item.ominous_bottle.disposf",
            "entity.experience_orb.pickuq",
            "minecraft:entity.player.burp2",
            "minecraft:xentity.player.burp",
        ] {
            assert_eq!(bedrock_sound_name(near), None, "{near}");
        }
    }

    #[test]
    fn probability_zero_and_nan_refuse_without_adding() {
        // Probability 0 refuses even a 0.0 draw; a NaN draw or a
        // NaN probability refuses instead of always applying.
        // Infinite draws are likewise corrupt: `-inf` must not
        // clamp to 0.0 and apply, nor `+inf` to just below 1.0.
        for (draw, probability) in [
            (0.0, 0.0),
            (f32::NAN, 1.0),
            (0.5, f32::NAN),
            (f32::INFINITY, 1.0),
            (f32::NEG_INFINITY, 1.0),
        ] {
            let mut host = Host {
                draws: vec![draw],
                ..Default::default()
            };
            let effect = BedrockConsumeEffect::apply_status(specs(), probability);
            assert!(!run(&mut host, &effect), "draw {draw} prob {probability}");
            assert_eq!(host.events.len(), 1, "only the draw: {:?}", host.events);
        }
    }

    #[test]
    fn draw_rounded_up_to_one_still_applies_at_probability_one() {
        // The host narrows an `f64` draw to `f32`, which can round
        // up to 1.0; Java `nextFloat` never returns 1.0, so
        // probability 1.0 must still apply.
        let mut host = Host {
            draws: vec![1.0],
            ..Default::default()
        };
        let effect = BedrockConsumeEffect::apply_status(specs(), 1.0);
        assert!(run(&mut host, &effect));
        assert_eq!(host.events.len(), 3);
    }

    #[test]
    fn empty_apply_and_remove_report_unchanged() {
        let mut host = Host {
            draws: vec![0.0],
            ..Default::default()
        };
        // The gate still draws once for an empty ApplyStatus.
        assert!(!run(
            &mut host,
            &BedrockConsumeEffect::apply_status(Vec::new(), 1.0),
        ));
        assert!(!run(
            &mut host,
            &BedrockConsumeEffect::remove_status(Vec::new()),
        ));
        assert_eq!(host.events, ["draw 0"]);
    }

    #[test]
    fn equality_matches_java_float_semantics() {
        // Record-component `Float.equals`: NaN equals NaN,
        // -0.0 does not equal 0.0.
        let nan = BedrockConsumeEffect::apply_status(Vec::new(), f32::NAN);
        assert_eq!(nan, BedrockConsumeEffect::apply_status(Vec::new(), f32::NAN));
        assert_ne!(
            BedrockConsumeEffect::apply_status(Vec::new(), -0.0),
            BedrockConsumeEffect::apply_status(Vec::new(), 0.0)
        );
        assert_ne!(BedrockConsumeEffect::ClearStatus, nan);
    }

    #[test]
    fn float_draw_stays_in_java_ranges() {
        let mut draw = FloatDraw(1.0);
        assert!(draw.next_float() < 1.0);
        assert_eq!(draw.next_int_bound(10), Ok(9));
        assert_eq!(draw.next_int_bound(0), Err(InvalidBound));
        assert_eq!(draw.next_int_bound(-3), Err(InvalidBound));
        let mut low = FloatDraw(-2.0);
        assert_eq!(low.next_float(), 0.0);
        assert_eq!(low.next_int_bound(10), Ok(0));
        // Unbounded integer draws span the full signed Java
        // range, not just the non-negative half.
        assert_eq!(FloatDraw(0.0).next_int(), i32::MIN);
        assert_eq!(FloatDraw(0.5).next_int(), 0);
        assert!(FloatDraw(0.99).next_int() > 0);
        assert_eq!(FloatDraw(0.0).next_long(), i64::MIN);
        assert_eq!(FloatDraw(0.5).next_long(), 0);
        assert!(FloatDraw(0.99).next_long() > 0);
        // A corrupt non-finite draw stays 0, not an endpoint.
        assert_eq!(FloatDraw(f32::NAN).next_int(), 0);
        assert_eq!(FloatDraw(f32::INFINITY).next_long(), 0);
        // Distinct integer seeds must not all collapse to 0.0.
        let mut seeded = FloatDraw::default();
        seeded.set_seed(1);
        let first = seeded.next_float();
        seeded.set_seed(2);
        assert_ne!(first, seeded.next_float());
        assert!((0.0..1.0).contains(&first));
    }

    #[test]
    fn next_int_bound_is_exact_for_large_bounds() {
        // Bounds above 2^24 are not representable in `f32`; the
        // old `f32` product rounded the bound itself, shifting
        // the result by whole units. Expected values are
        // `floor(draw * bound)` computed exactly.
        assert_eq!(
            FloatDraw(0.5).next_int_bound(1_000_000_007),
            Ok(500_000_003)
        );
        assert_eq!(
            FloatDraw(0.9).next_int_bound(1_000_000_007),
            Ok(899_999_982)
        );
        // Largest draw (1.0 clamped to just below 1) at the
        // largest bound stays below the bound, not clamped to
        // `bound - 1` by a saturating `f32` product.
        assert_eq!(
            FloatDraw(1.0).next_int_bound(i32::MAX),
            Ok(2_147_483_519)
        );
        // A corrupt non-finite draw stays 0, as in `next_int`.
        assert_eq!(FloatDraw(f32::NAN).next_int_bound(10), Ok(0));
        // The exact product can sit a hair below an integer:
        // 12_024_905/2^24 * 1_000_000_007 is 716_740_196 - 2^-24,
        // so the floor is 716_740_195. An `f64` product rounds
        // that up to 716_740_196.0 and returns one too many.
        assert_eq!(
            FloatDraw(12_024_905.0 / 16_777_216.0)
                .next_int_bound(1_000_000_007),
            Ok(716_740_195)
        );
        assert_eq!(
            FloatDraw(6_727_773.0 / 16_777_216.0)
                .next_int_bound(2_000_000_011),
            Ok(802_013_043)
        );
    }

    #[test]
    fn next_gaussian_is_standard_normal_not_constant() {
        // Regression: `next_gaussian` returned a constant `0.0`
        // (variance zero) instead of a standard-normal draw.
        // Known normal quantiles, within the approximation's
        // 4.5e-4 error bound plus the `f32` draw's own rounding.
        assert!(FloatDraw(0.5).next_gaussian().abs() < 1e-3);
        assert!((FloatDraw(0.975).next_gaussian() - 1.959_964).abs() < 2e-3);
        assert!((FloatDraw(0.025).next_gaussian() + 1.959_964).abs() < 2e-3);
        assert!((FloatDraw(0.001).next_gaussian() + 3.090_232).abs() < 2e-3);
        // Symmetric and monotone in the draw.
        let symmetry =
            FloatDraw(0.975).next_gaussian() + FloatDraw(0.025).next_gaussian();
        assert!(symmetry.abs() < 1e-5, "symmetry {symmetry}");
        assert!(FloatDraw(0.1).next_gaussian() < FloatDraw(0.5).next_gaussian());
        assert!(FloatDraw(0.5).next_gaussian() < FloatDraw(0.9).next_gaussian());
        // Endpoints stay finite: draw `0.0` and the clamped
        // just-below-one draw land near -/+5.29, not infinity.
        let low = FloatDraw(0.0).next_gaussian();
        let high = FloatDraw(1.0).next_gaussian();
        assert!(low.is_finite() && low < -5.0, "low {low}");
        assert!(high.is_finite() && high > 5.0, "high {high}");
        // A corrupt non-finite draw stays 0, as in `next_int`.
        assert_eq!(FloatDraw(f32::NAN).next_gaussian(), 0.0);
        assert_eq!(FloatDraw(f32::INFINITY).next_gaussian(), 0.0);
        // Over a deterministic quantile grid the mean is ~0 and
        // the variance ~1 (measured 0.9988), not the old 0.
        let n = 1024;
        let values: Vec<f64> = (0..n)
            .map(|i| FloatDraw((i as f32 + 0.5) / n as f32).next_gaussian())
            .collect();
        let mean = values.iter().sum::<f64>() / n as f64;
        let variance =
            values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!((0.95..1.05).contains(&variance), "variance {variance}");
    }
}
