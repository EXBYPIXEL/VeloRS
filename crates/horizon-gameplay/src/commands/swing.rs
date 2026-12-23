//! `/swing`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::entity::{EntityHost, EntityRef, holder, num};
use super::host::R;
use horizon_client::{command::Context, scoreboard_cmd::Tracker, text::Text};

/// What `/swing` needs from the game.
pub trait SwingHost: EntityHost {
    /// The entity the command source implies when no target is named.
    fn implied_entity(&self) -> R<EntityRef>;
    /// Makes a living entity swing its main arm; false for an entity that cannot swing.
    fn swing_entity(&mut self, entity: EntityRef) -> bool;
}

/// `/swing [<targets>] [mainhand]`.
pub fn swing(host: &mut dyn SwingHost, ctx: &Context) -> R<i32> {
    // The tree also parses the Java `offhand [<animation> [<duration>]]`
    // tail (and an animation/duration after `mainhand`), but Bedrock has
    // one arm-swing channel (player Animate 1 / mob ActorEvent 4) with no
    // hand, animation kind or duration in it, and `swing_entity` carries
    // none of them either. Refuse that tail before selecting or swinging
    // anyone, as the live `cmd_swing` handler does, instead of silently
    // doing a mainhand swing and reporting success for the requested form.
    // Supporting it needs the tail on `SwingHost` first (integrator seam).
    if ctx.has("offhand") || ctx.get("animation").is_some() || ctx.get("duration").is_some() {
        return Err(host.error("command.failed", &[]));
    }
    let targets = if ctx.get("targets").is_some() {
        host.select_entities(ctx, "targets", false)?
    } else {
        vec![host.implied_entity()?]
    };
    let mut tracker = Tracker::default();
    for t in targets {
        if !host.swing_entity(t) {
            continue;
        }
        let h = holder(host.entity_name(t));
        tracker.mark(&h);
    }
    let (message, total) = tracker.message(
        false,
        Some(host.error("commands.swing.failed.notliving", &[])),
        |h, _| {
            Text::translate(
                "commands.swing.success.single",
                std::slice::from_ref(&h.text),
            )
        },
        |c, _| Text::translate("commands.swing.success.multiple", &[num(c)]),
    )?;
    host.feedback(message);
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::super::entity::{EntityHost, EntityRef};
    use super::super::host::{CommandHost, R};
    use super::{SwingHost, swing};
    use horizon_client::{
        command::{Arg, CommandError, Context, ParsedArg, args::Selector},
        text::Text,
    };

    /// A host with one selectable, swingable target, recording every
    /// selection and swing it is asked for.
    #[derive(Default)]
    struct Host {
        selected: usize,
        swung: Vec<EntityRef>,
        told: Vec<Text>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, _args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::new(Text::translate(key, &[]))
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
        ) -> R<Vec<EntityRef>> {
            self.selected += 1;
            Ok(vec![EntityRef { kind: 0, id: 1 }])
        }
        fn entity_name(&self, _entity: EntityRef) -> Text {
            Text::literal("Alice")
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

    impl SwingHost for Host {
        fn implied_entity(&self) -> R<EntityRef> {
            Ok(EntityRef { kind: 0, id: 1 })
        }
        fn swing_entity(&mut self, entity: EntityRef) -> bool {
            self.swung.push(entity);
            true
        }
    }

    fn ctx(literals: &[&str], tail: Vec<(&str, Arg)>) -> Context {
        let mut args = vec![ParsedArg {
            name: "targets".to_owned(),
            value: Arg::Entity(Selector::default()),
            range: (0, 0),
        }];
        args.extend(tail.into_iter().map(|(name, value)| ParsedArg {
            name: name.to_owned(),
            value,
            range: (0, 0),
        }));
        Context {
            root: 0,
            nodes: Vec::new(),
            args,
            command: Some("swing"),
            range: (0, 0),
            child: None,
            literals: literals.iter().map(|l| (*l).to_owned()).collect(),
        }
    }

    /// The Java offhand/animation/duration tail has no Bedrock swing
    /// channel: it fails before any target is selected or swung, instead
    /// of silently swinging the main hand and reporting success. A bare
    /// `mainhand` is the one form the channel can show, and still swings.
    #[test]
    fn the_offhand_animation_duration_tail_fails_without_swinging() {
        let mut host = Host::default();
        for tail_ctx in [
            ctx(&["swing", "offhand"], Vec::new()),
            ctx(
                &["swing", "offhand"],
                vec![("animation", Arg::Str("stab".to_owned()))],
            ),
            ctx(
                &["swing", "mainhand"],
                vec![
                    ("animation", Arg::Str("whack".to_owned())),
                    ("duration", Arg::Int(10)),
                ],
            ),
        ] {
            let err = swing(&mut host, &tail_ctx).unwrap_err();
            assert_eq!(err.message.translation_key(), Some("command.failed"));
        }
        assert_eq!(host.selected, 0);
        assert!(host.swung.is_empty());
        assert!(host.told.is_empty());

        assert_eq!(swing(&mut host, &ctx(&["swing", "mainhand"], Vec::new())), Ok(1));
        assert_eq!(host.swung, vec![EntityRef { kind: 0, id: 1 }]);
        assert_eq!(host.told.len(), 1);
    }
}
