//! `/weather`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R, int};
use horizon_client::{command::Context, text::Text};
use horizon_core::random::{LevelRandom, RandomSource};

/// What `/weather` needs from the game.
pub trait WeatherHost: CommandHost {
    /// The level's random, which `/weather` draws a default duration from.
    fn command_random(&mut self) -> &mut LevelRandom;
    /// `MinecraftServer.setWeatherParameters(clear, time, raining, thundering)` in the level in place.
    fn set_weather_parameters(&mut self, clear: i32, time: i32, raining: bool, thundering: bool);
}

/// `/weather clear|rain|thunder [duration]`.
pub fn weather(host: &mut dyn WeatherHost, ctx: &Context) -> R<i32> {
    let duration = int(ctx, "duration");
    let sample = |min: i32, max: i32, r: &mut horizon_core::random::LegacyRandom| {
        min + r.next_int_bound(max - min + 1).unwrap_or(0)
    };
    let (key, range, raining, thundering) = if ctx.has("clear") {
        ("commands.weather.set.clear", (12_000, 180_000), false, false)
    } else if ctx.has("rain") {
        ("commands.weather.set.rain", (12_000, 24_000), true, false)
    } else {
        ("commands.weather.set.thunder", (3_600, 15_600), true, true)
    };
    // Vanilla's `setClear`/`setRain`/`setThunder` each return the
    // duration they applied, sampled or given; that is the command's
    // result value (`execute store result` reads it), never a sentinel.
    let duration = duration.unwrap_or_else(|| sample(range.0, range.1, host.command_random()));
    let (clear, time) = if raining { (0, duration) } else { (duration, 0) };
    host.set_weather_parameters(clear, time, raining, thundering);
    host.feedback(Text::translate(key, &[]));
    Ok(duration)
}

#[cfg(test)]
mod tests {
    use super::{weather, WeatherHost};
    use crate::commands::host::CommandHost;
    use horizon_client::{
        command::{Arg, CommandError, Context, ParsedArg},
        text::Text,
    };
    use horizon_core::random::{LegacyRandom, LevelRandom};

    /// Records what `weather` applied and what it told the source.
    struct Host {
        random: LevelRandom,
        applied: Option<(i32, i32, bool, bool)>,
        feedback: usize,
    }
    impl Host {
        fn new() -> Self {
            Self {
                random: LevelRandom::for_level(LegacyRandom::new(42)),
                applied: None,
                feedback: 0,
            }
        }
    }
    impl CommandHost for Host {
        fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::tr(key, args)
        }
        fn feedback(&mut self, _message: Text) {
            self.feedback += 1;
        }
        fn feedback_unbroadcast(&mut self, _message: Text) {}
    }
    impl WeatherHost for Host {
        fn command_random(&mut self) -> &mut LevelRandom {
            &mut self.random
        }
        fn set_weather_parameters(
            &mut self,
            clear: i32,
            time: i32,
            raining: bool,
            thundering: bool,
        ) {
            self.applied = Some((clear, time, raining, thundering));
        }
    }

    fn context(kind: &str, duration: Option<i32>) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: duration
                .map(|duration| ParsedArg {
                    name: "duration".to_owned(),
                    value: Arg::Int(duration),
                    range: (0, 0),
                })
                .into_iter()
                .collect(),
            command: None,
            range: (0, 0),
            child: None,
            literals: vec![kind.to_owned()],
        }
    }

    /// With no duration argument the sampled duration is applied, and
    /// it — not a `-1` sentinel — is the command's result value.
    #[test]
    fn an_omitted_duration_returns_the_sampled_duration_it_applied() {
        for (kind, range, raining, thundering) in [
            ("clear", 12_000..=180_000, false, false),
            ("rain", 12_000..=24_000, true, false),
            ("thunder", 3_600..=15_600, true, true),
        ] {
            let mut host = Host::new();
            let result = weather(&mut host, &context(kind, None)).unwrap();
            let (clear, time, applied_raining, applied_thundering) = host.applied.unwrap();
            assert_eq!(result, if raining { time } else { clear }, "{kind}");
            assert!(range.contains(&result), "{kind}: {result} outside {range:?}");
            assert_eq!((applied_raining, applied_thundering), (raining, thundering));
            assert_eq!(host.feedback, 1);
        }
    }

    #[test]
    fn a_given_duration_is_applied_and_returned_as_itself() {
        let mut host = Host::new();
        assert_eq!(weather(&mut host, &context("rain", Some(600))), Ok(600));
        assert_eq!(host.applied, Some((0, 600, true, false)));
        assert_eq!(host.feedback, 1);
    }
}
