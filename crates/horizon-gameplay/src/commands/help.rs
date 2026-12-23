//! `/help`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::{
    command::{Arg, Context, Dispatcher, Registries},
    text::Text,
};
use std::sync::Arc;

/// What `/help` reads from the game.
pub trait HelpHost: CommandHost {
    /// The session's command tree.
    fn dispatcher(&self) -> Arc<Dispatcher>;
    /// The registries the command tree parses against.
    fn registries(&self) -> &Registries;
    /// The permission level of the source.
    fn permission_level(&self) -> u8;
}

/// `/help`, with or without a command to show the usage of.
pub fn help(host: &mut dyn HelpHost, ctx: &Context) -> R<i32> {
    let d = host.dispatcher();
    let level = host.permission_level();
    match ctx.get("command") {
        None => {
            let usage = d.smart_usage(0, level);
            let n = usage.len() as i32;
            for (_, line) in usage {
                host.feedback_unbroadcast(Text::literal(format!("/{line}")));
            }
            Ok(n)
        }
        Some(Arg::Str(command)) => {
            // The parse must gate on the same level as the usage below:
            // `registries` may be shared or carry another source's level in
            // its `permission`, and parsing at that level would either deny
            // a command this source may use or silently confirm one it may
            // not (empty usage, `Ok(0)`, instead of `commands.help.failed`).
            let registries = host.registries();
            let scoped;
            let registries = if registries.permission == level {
                registries
            } else {
                scoped = Registries {
                    permission: level,
                    ..registries.clone()
                };
                &scoped
            };
            let parse = d.parse(command, registries);
            if parse.context.nodes.is_empty() {
                return Err(host.error("commands.help.failed", &[]));
            }
            let last = parse.context.nodes.last().map(|n| n.0).unwrap_or(0);
            let usage = d.smart_usage(last, level);
            // HelpCommand: the prefix is the whole greedy string, and an
            // empty usage sends nothing and returns 0.
            for (_, line) in &usage {
                host.feedback_unbroadcast(Text::literal(format!("/{command} {line}")));
            }
            Ok(usage.len() as i32)
        }
        _ => Ok(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::command::{CommandError, ParsedArg};

    struct Host {
        dispatcher: Arc<Dispatcher>,
        registries: Registries,
        level: u8,
        told: Vec<String>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::tr(key, args)
        }
        fn feedback(&mut self, message: Text) {
            self.told.push(message.plain());
        }
        fn feedback_unbroadcast(&mut self, message: Text) {
            self.told.push(message.plain());
        }
    }

    impl HelpHost for Host {
        fn dispatcher(&self) -> Arc<Dispatcher> {
            Arc::clone(&self.dispatcher)
        }
        fn registries(&self) -> &Registries {
            &self.registries
        }
        fn permission_level(&self) -> u8 {
            self.level
        }
    }

    fn host(level: u8, registries_permission: u8) -> Host {
        let mut d = Dispatcher::new();
        let gamemode = d.literal(0, "gamemode");
        d.requires(gamemode, 2);
        let creative = d.literal(gamemode, "creative");
        d.executes(creative, "gamemode");
        Host {
            dispatcher: Arc::new(d),
            registries: Registries {
                permission: registries_permission,
                ..Registries::default()
            },
            level,
            told: Vec::new(),
        }
    }

    fn ctx(command: &str) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: vec![ParsedArg {
                name: "command".to_owned(),
                value: Arg::Str(command.to_owned()),
                range: (0, 0),
            }],
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        }
    }

    #[test]
    fn targeted_help_parses_at_the_sources_own_level() {
        // Registries carrying a lower level must not deny a command the
        // source itself may use.
        let mut allowed = host(2, 0);
        assert_eq!(help(&mut allowed, &ctx("gamemode")), Ok(1));
        assert_eq!(allowed.told, ["/gamemode creative"]);

        // Registries carrying a higher level must not confirm a command
        // the source may not use: vanilla fails the help, it does not
        // silently return 0 with no lines.
        let mut denied = host(0, 4);
        let err = help(&mut denied, &ctx("gamemode")).unwrap_err();
        assert_eq!(err.key, "commands.help.failed");
        assert!(denied.told.is_empty());
    }
}
