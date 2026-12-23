//! `/playsound` and `/stopsound`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::entity::{EntityHost, EntityRef, holder, num};
use super::host::R;
use horizon_client::{
    command::{Arg, Context},
    scoreboard_cmd::{Tracker, format_list},
    settings::SOUND_SOURCES,
    text::Text,
};

/// What `/playsound` and `/stopsound` need from the game.
pub trait SoundHost: EntityHost {
    /// `PlaySoundCommand.getCallingPlayerAsCollection(source.getPlayer())`: the source's
    /// player, or none for the console, a command block or another entity.
    fn source_player(&self) -> Option<EntityRef>;
    /// Whether the entity is a player who hears sounds in the source's level.
    fn hears_sounds(&self, entity: EntityRef) -> bool;
    /// One draw from the level random, the seed of a sound packet.
    fn sound_seed(&mut self) -> i64;
    /// `ClientboundSoundPacket` to one player.
    fn play_sound_to(
        &mut self,
        entity: EntityRef,
        sound: &str,
        at: [f64; 3],
        volume: f32,
        pitch: f32,
        source: usize,
        seed: i64,
    );
    /// `StopSoundCommand`: each target's connection gets the packet.
    fn stop_sound_for(&mut self, targets: &[EntityRef], sound: Option<&str>, source: Option<usize>);
}

/// `/playsound <sound> [<source>] [<targets>] [<pos>] [<volume>] [<pitch>] [<minVolume>]`.
pub fn playsound(host: &mut dyn SoundHost, ctx: &Context) -> R<i32> {
    let Some(Arg::Resource(sound)) = ctx.get("sound").cloned() else {
        return Ok(0);
    };
    let source = ctx
        .literals
        .iter()
        .find_map(|l| SOUND_SOURCES.iter().position(|s| s == l))
        .unwrap_or(0);
    let targets = if ctx.get("targets").is_some() {
        host.select_entities(ctx, "targets", true)?
    } else {
        host.source_player().into_iter().collect()
    };
    let pos = host
        .position_arg(ctx, "pos")
        .unwrap_or_else(|| host.source_position());
    let float = |name: &str, default: f32| match ctx.get(name) {
        Some(Arg::Float(v)) => *v,
        _ => default,
    };
    let (volume, pitch, min_volume) = (
        float("volume", 1.0),
        float("pitch", 1.0),
        float("minVolume", 0.0),
    );
    let range = if volume > 1.0 { 16.0 * volume } else { 16.0 };
    // PlaySoundCommand: one seed for every player.
    let seed = host.sound_seed();
    let mut tracker = Tracker::default();
    for t in targets {
        // Only players in the source's level hear it.
        if !host.hears_sounds(t) {
            continue;
        }
        let Some(p) = host.entity_position(t) else {
            continue;
        };
        let Some((at, v)) = playsound_placement(pos, p, range, volume, min_volume) else {
            continue;
        };
        host.play_sound_to(t, &sound, at, v, pitch, source, seed);
        tracker.mark(&holder(host.entity_name(t)));
    }
    let name = Text::literal(sound.clone());
    let (message, total) = tracker.message(
        true,
        Some(host.error("commands.playsound.failed", &[])),
        |h, _| {
            Text::translate(
                "commands.playsound.success.single",
                &[name.clone(), h.text.clone()],
            )
        },
        |c, _| {
            Text::translate(
                "commands.playsound.success.multiple",
                &[name.clone(), num(c)],
            )
        },
    )?;
    host.feedback(message);
    Ok(total)
}

/// `/stopsound <targets> [<source>] [<sound>]`.
pub fn stopsound(host: &mut dyn SoundHost, ctx: &Context) -> R<i32> {
    let targets = host.select_entities(ctx, "targets", true)?;
    let source = ctx
        .literals
        .iter()
        .find_map(|l| SOUND_SOURCES.iter().position(|s| s == l));
    let sound = match ctx.get("sound") {
        Some(Arg::Resource(s)) => Some(s.clone()),
        _ => None,
    };
    host.stop_sound_for(&targets, sound.as_deref(), source);
    let key = match (source, &sound) {
        (Some(_), Some(_)) => "commands.stopsound.success.source.sound",
        (Some(_), None) => "commands.stopsound.success.source.any",
        (None, Some(_)) => "commands.stopsound.success.sourceless.sound",
        (None, None) => "commands.stopsound.success.sourceless.any",
    };
    let mut args = Vec::new();
    if let Some(s) = &sound {
        args.push(Text::literal(s.clone()));
    }
    if let Some(i) = source {
        args.push(Text::literal(SOUND_SOURCES[i]));
    }
    // Every `commands.stopsound.success.*` message ends with the targets
    // (`ComponentUtils.formatList(targets, Entity::getDisplayName)`), after
    // the sound and source arguments above.
    args.push(format_list(
        targets.iter().map(|t| host.entity_name(*t)).collect(),
    ));
    host.feedback(Text::translate(key, &args));
    Ok(targets.len() as i32)
}

/// `PlaySoundCommand.playSound`: the point and the volume one target hears the
/// sound at. A target past `range` hears nothing unless `minVolume` is above
/// zero, and then the point moves two blocks from the target towards the sound
/// and the volume is `minVolume`; a target exactly at `range` still hears it
/// (the command's test is `>`, unlike `PlayerList.broadcast`'s `<`).
#[doc(hidden)]
pub fn playsound_placement(
    pos: [f64; 3],
    target: [f64; 3],
    range: f32,
    volume: f32,
    min_volume: f32,
) -> Option<([f64; 3], f32)> {
    let d = [pos[0] - target[0], pos[1] - target[1], pos[2] - target[2]];
    let dist2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    // PlaySoundCommand compares against Mth.square(float range): the square
    // rounds in float and only then widens, so a point between that square and
    // the double square is out of range in vanilla.
    if dist2 <= f64::from(range * range) {
        return Some((pos, volume));
    }
    if min_volume <= 0.0 {
        return None;
    }
    let dist = dist2.sqrt();
    Some((
        [
            target[0] + d[0] / dist * 2.0,
            target[1] + d[1] / dist * 2.0,
            target[2] + d[2] / dist * 2.0,
        ],
        min_volume,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::host::CommandHost;
    use super::{stopsound, EntityHost, EntityRef, SoundHost};
    use horizon_client::{
        command::{Arg, CommandError, Context, ParsedArg},
        text::Text,
    };

    #[derive(Default)]
    struct Host {
        told: Vec<Text>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::tr(key, args)
        }
        fn feedback(&mut self, message: Text) {
            self.told.push(message);
        }
        fn feedback_unbroadcast(&mut self, message: Text) {
            self.told.push(message);
        }
    }

    impl EntityHost for Host {
        fn select_entities(
            &mut self,
            _ctx: &Context,
            _name: &str,
            _players: bool,
        ) -> super::R<Vec<EntityRef>> {
            Ok(vec![
                EntityRef { kind: 0, id: 1 },
                EntityRef { kind: 0, id: 2 },
            ])
        }
        fn entity_name(&self, entity: EntityRef) -> Text {
            Text::literal(if entity.id == 1 { "Alice" } else { "Bob" })
        }
        fn entity_position(&self, _entity: EntityRef) -> Option<[f64; 3]> {
            None
        }
        fn position_arg(&self, _ctx: &Context, _name: &str) -> Option<[f64; 3]> {
            None
        }
        fn source_position(&self) -> [f64; 3] {
            [0.0; 3]
        }
    }

    impl SoundHost for Host {
        fn source_player(&self) -> Option<EntityRef> {
            None
        }
        fn hears_sounds(&self, _entity: EntityRef) -> bool {
            false
        }
        fn sound_seed(&mut self) -> i64 {
            0
        }
        fn play_sound_to(
            &mut self,
            _entity: EntityRef,
            _sound: &str,
            _at: [f64; 3],
            _volume: f32,
            _pitch: f32,
            _source: usize,
            _seed: i64,
        ) {
        }
        fn stop_sound_for(
            &mut self,
            _targets: &[EntityRef],
            _sound: Option<&str>,
            _source: Option<usize>,
        ) {
        }
    }

    /// Vanilla `StopSoundCommand.stopSound` ends every success message with
    /// `ComponentUtils.formatList(targets, Entity::getDisplayName)`:
    /// `commands.stopsound.success.source.sound` is "Stopped sound %s from
    /// source %s for %s", so the targets are its third argument, not dropped.
    #[test]
    fn stopsound_feedback_names_the_targets_after_sound_and_source() {
        let ctx = Context {
            root: 0,
            nodes: Vec::new(),
            args: vec![ParsedArg {
                name: "sound".to_owned(),
                value: Arg::Resource("minecraft:music.game".to_owned()),
                range: (0, 0),
            }],
            command: Some("stopsound"),
            range: (0, 0),
            child: None,
            literals: vec!["stopsound".to_owned(), "music".to_owned()],
        };
        let mut host = Host::default();
        assert_eq!(stopsound(&mut host, &ctx), Ok(2));
        assert_eq!(host.told.len(), 1);
        assert_eq!(
            host.told[0].translation_key(),
            Some("commands.stopsound.success.source.sound")
        );
        let with = host.told[0].component()["with"].clone();
        let args = with.as_array().expect("translation arguments");
        assert_eq!(args.len(), 3, "{with}");
        assert_eq!(args[0], serde_json::json!({"text": "minecraft:music.game"}));
        assert_eq!(args[1], serde_json::json!({"text": "music"}));
        let targets = args[2].to_string();
        assert!(targets.contains("Alice"), "{targets}");
        assert!(targets.contains("Bob"), "{targets}");
    }
}
