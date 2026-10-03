//! The [`Command`] trait, the parameter/tree model for client autocomplete,
//! and the [`Dispatcher`] that parses input, checks permission, and runs the
//! matching command.
//!
//! The parameter model ([`CommandData`]/[`CommandParameter`]/[`ArgType`]) is
//! the version-agnostic description the `AvailableCommandsPacket` encoder
//! consumes to drive client-side autocomplete (arg types + enums per pmmp
//! `AvailableCommandsPacket`). Commands themselves parse from an
//! [`ArgReader`], so the runtime parse and the advertised tree share one
//! source of truth.

use std::collections::BTreeMap;

use crate::error::CommandError;
use crate::parser::ArgReader;
use crate::sender::{CommandSender, PermissionLevel};

/// The argument type advertised for autocomplete (subset of Bedrock arg types).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgType {
    /// Integer.
    Int,
    /// Floating-point value.
    Float,
    /// A quoted or bare string.
    String,
    /// The rest of the line as a message.
    Message,
    /// A target selector.
    Target,
    /// A block/entity position (three coordinates).
    Position,
    /// One of a fixed set of values (soft enum).
    Enum(Vec<String>),
}

/// One parameter in a command's signature (for autocomplete).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandParameter {
    /// Parameter name shown in the client hint.
    pub name: String,
    /// Argument type.
    pub arg_type: ArgType,
    /// Whether the parameter is optional.
    pub optional: bool,
}

impl CommandParameter {
    /// A required parameter.
    pub fn required(name: &str, arg_type: ArgType) -> Self {
        Self {
            name: name.into(),
            arg_type,
            optional: false,
        }
    }

    /// An optional parameter.
    pub fn optional(name: &str, arg_type: ArgType) -> Self {
        Self {
            name: name.into(),
            arg_type,
            optional: true,
        }
    }
}

/// One overload (parameter list) of a command.
pub type Overload = Vec<CommandParameter>;

/// The advertised description of a command (feeds `AvailableCommandsPacket`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandData {
    /// Command name (no slash).
    pub name: String,
    /// One-line description.
    pub description: String,
    /// Aliases.
    pub aliases: Vec<String>,
    /// Parameter overloads (each a valid argument shape).
    pub overloads: Vec<Overload>,
    /// Minimum permission level the client should show this at.
    pub permission: PermissionLevel,
}

/// The world/server handles a command mutates, supplied by the dispatcher.
///
/// This is the seam between the command layer and the engine: implemented by
/// the server so commands can affect players, the world, time, etc. without
/// `velors-command` depending on those crates. The methods return `Result` so
/// a command can surface a runtime failure as a [`CommandError`].
pub trait CommandContext {
    /// Sets a player's game mode (0 survival, 1 creative, 2 adventure, 6 spectator).
    fn set_gamemode(&mut self, target: &str, mode: i32) -> Result<usize, CommandError>;
    /// Teleports a player to a position.
    fn teleport(&mut self, target: &str, x: f64, y: f64, z: f64) -> Result<usize, CommandError>;
    /// Gives items to a player.
    fn give(&mut self, target: &str, item: &str, count: u16) -> Result<(), CommandError>;
    /// Kicks a player with a reason.
    fn kick(&mut self, target: &str, reason: &str) -> Result<(), CommandError>;
    /// Sets the world time (ticks).
    fn set_time(&mut self, ticks: i64) -> Result<(), CommandError>;
    /// Sets the weather (`clear`/`rain`/`thunder`).
    fn set_weather(&mut self, weather: &str) -> Result<(), CommandError>;
    /// Sets the world difficulty (0 peaceful … 3 hard).
    fn set_difficulty(&mut self, difficulty: i32) -> Result<(), CommandError>;
    /// Sets a gamerule.
    fn set_gamerule(&mut self, rule: &str, value: &str) -> Result<(), CommandError>;
    /// Lists online player names.
    fn list_players(&self) -> Vec<String>;
    /// Saves the world.
    fn save(&mut self) -> Result<(), CommandError>;
    /// Requests server shutdown.
    fn stop(&mut self) -> Result<(), CommandError>;
    /// Places a block at a position.
    fn set_block(&mut self, x: i32, y: i32, z: i32, block: &str) -> Result<(), CommandError>;
}

/// A runnable command.
pub trait Command: Send + Sync {
    /// The command's autocomplete description.
    fn data(&self) -> CommandData;
    /// Runs the command with its arguments already split into `args`.
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError>;
}

/// Registers commands and dispatches input to them.
///
/// Thread affinity: built once at startup, then read-only; dispatch borrows the
/// sender and context mutably. Names and aliases route to the same command.
pub struct Dispatcher {
    commands: BTreeMap<String, std::sync::Arc<dyn Command>>,
}

impl Dispatcher {
    /// An empty dispatcher.
    pub fn new() -> Self {
        Self {
            commands: BTreeMap::new(),
        }
    }

    /// Registers a command under its name and all its aliases.
    pub fn register(&mut self, command: std::sync::Arc<dyn Command>) {
        let data = command.data();
        for alias in data.aliases {
            self.commands.insert(alias, command.clone());
        }
        self.commands.insert(data.name, command);
    }

    /// Number of registered names (including aliases).
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// True when no commands are registered.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// The autocomplete descriptions for every distinct command the sender may
    /// use (deduped by name, filtered by permission) — the input to
    /// `AvailableCommandsPacket`.
    pub fn available_for(&self, permission: PermissionLevel) -> Vec<CommandData> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for command in self.commands.values() {
            let data = command.data();
            if permission.allows(data.permission) && seen.insert(data.name.clone()) {
                out.push(data);
            }
        }
        out
    }

    /// Parses and runs a command line (with or without a leading `/`).
    ///
    /// Resolves the command by name, checks the sender's permission, then hands
    /// the remaining arguments to the command. Unknown commands and permission
    /// failures are returned as errors for the caller to report.
    pub fn dispatch(
        &self,
        line: &str,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
    ) -> Result<(), CommandError> {
        let line = line.strip_prefix('/').unwrap_or(line).trim();
        let (name, rest) = match line.split_once(char::is_whitespace) {
            Some((name, rest)) => (name, rest),
            None => (line, ""),
        };
        if name.is_empty() {
            return Err(CommandError::UnknownCommand(String::new()));
        }
        let command = self
            .commands
            .get(name)
            .ok_or_else(|| CommandError::UnknownCommand(name.to_string()))?;
        if !sender.permission().allows(command.data().permission) {
            return Err(CommandError::PermissionDenied);
        }
        let mut args = ArgReader::new(rest);
        command.run(sender, ctx, &mut args)
    }
}

impl Default for Dispatcher {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sender::ConsoleSender;

    struct NoopCtx;
    impl CommandContext for NoopCtx {
        fn set_gamemode(&mut self, _: &str, _: i32) -> Result<usize, CommandError> {
            Ok(1)
        }
        fn teleport(&mut self, _: &str, _: f64, _: f64, _: f64) -> Result<usize, CommandError> {
            Ok(1)
        }
        fn give(&mut self, _: &str, _: &str, _: u16) -> Result<(), CommandError> {
            Ok(())
        }
        fn kick(&mut self, _: &str, _: &str) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_time(&mut self, _: i64) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_weather(&mut self, _: &str) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_difficulty(&mut self, _: i32) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_gamerule(&mut self, _: &str, _: &str) -> Result<(), CommandError> {
            Ok(())
        }
        fn list_players(&self) -> Vec<String> {
            vec!["Steve".into()]
        }
        fn save(&mut self) -> Result<(), CommandError> {
            Ok(())
        }
        fn stop(&mut self) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_block(&mut self, _: i32, _: i32, _: i32, _: &str) -> Result<(), CommandError> {
            Ok(())
        }
    }

    struct Ping;
    impl Command for Ping {
        fn data(&self) -> CommandData {
            CommandData {
                name: "ping".into(),
                description: "pong".into(),
                aliases: vec!["p".into()],
                overloads: vec![vec![]],
                permission: PermissionLevel::Operator,
            }
        }
        fn run(
            &self,
            sender: &mut dyn CommandSender,
            _ctx: &mut dyn CommandContext,
            _args: &mut ArgReader,
        ) -> Result<(), CommandError> {
            sender.send_message("pong");
            Ok(())
        }
    }

    #[test]
    fn dispatch_runs_a_registered_command_and_its_alias() {
        let mut d = Dispatcher::new();
        d.register(std::sync::Arc::new(Ping));
        let mut console = ConsoleSender::default();
        let mut ctx = NoopCtx;
        d.dispatch("/ping", &mut console, &mut ctx).unwrap();
        d.dispatch("p", &mut console, &mut ctx).unwrap();
        assert_eq!(console.output, vec!["pong".to_string(), "pong".to_string()]);
    }

    #[test]
    fn unknown_command_errors() {
        let d = Dispatcher::new();
        let mut console = ConsoleSender::default();
        let mut ctx = NoopCtx;
        assert!(matches!(
            d.dispatch("/nope", &mut console, &mut ctx),
            Err(CommandError::UnknownCommand(_))
        ));
    }

    #[test]
    fn permission_is_enforced() {
        struct Peon;
        impl CommandSender for Peon {
            fn name(&self) -> &str {
                "Peon"
            }
            fn permission(&self) -> PermissionLevel {
                PermissionLevel::Normal
            }
            fn position(&self) -> Option<(f64, f64, f64)> {
                Some((0.0, 0.0, 0.0))
            }
            fn send_message(&mut self, _: &str) {}
        }
        let mut d = Dispatcher::new();
        d.register(std::sync::Arc::new(Ping));
        let mut ctx = NoopCtx;
        assert_eq!(
            d.dispatch("ping", &mut Peon, &mut ctx),
            Err(CommandError::PermissionDenied)
        );
    }

    #[test]
    fn available_filters_by_permission_and_dedupes_aliases() {
        let mut d = Dispatcher::new();
        d.register(std::sync::Arc::new(Ping));
        // Ping needs Operator; a Normal player sees nothing.
        assert!(d.available_for(PermissionLevel::Normal).is_empty());
        let ops = d.available_for(PermissionLevel::Operator);
        assert_eq!(ops.len(), 1, "deduped across name+alias");
        assert_eq!(ops[0].name, "ping");
    }
}
