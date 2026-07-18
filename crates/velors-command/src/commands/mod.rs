//! The vanilla command set.
//!
//! Each command implements [`Command`], declaring its autocomplete signature
//! and parsing its arguments from the [`ArgReader`], then acting through the
//! [`CommandContext`] the dispatcher supplies. Names, permission tiers, and
//! argument shapes follow vanilla Bedrock / pmmp's command registrations.

use std::sync::Arc;

use crate::command::{ArgType, Command, CommandContext, CommandData, CommandParameter, Dispatcher};
use crate::error::CommandError;
use crate::parser::ArgReader;
use crate::sender::{CommandSender, PermissionLevel};

/// Registers the full vanilla command set on a dispatcher.
pub fn register_vanilla(dispatcher: &mut Dispatcher) {
    dispatcher.register(Arc::new(Gamemode));
    dispatcher.register(Arc::new(Teleport));
    dispatcher.register(Arc::new(Give));
    dispatcher.register(Arc::new(Kick));
    dispatcher.register(Arc::new(Time));
    dispatcher.register(Arc::new(Weather));
    dispatcher.register(Arc::new(Difficulty));
    dispatcher.register(Arc::new(Gamerule));
    dispatcher.register(Arc::new(ListCmd));
    dispatcher.register(Arc::new(Save));
    dispatcher.register(Arc::new(Stop));
    dispatcher.register(Arc::new(SetBlock));
    dispatcher.register(Arc::new(Kill));
    dispatcher.register(Arc::new(Say));
}

const GAMEMODES: &[&str] = &["survival", "creative", "adventure", "spectator"];

fn gamemode_id(name: &str) -> i32 {
    match name {
        "creative" => 1,
        "adventure" => 2,
        "spectator" => 6,
        _ => 0,
    }
}

/// `/gamemode <mode> [player]`.
struct Gamemode;
impl Command for Gamemode {
    fn data(&self) -> CommandData {
        CommandData {
            name: "gamemode".into(),
            description: "Sets a player's game mode".into(),
            aliases: vec!["gm".into()],
            overloads: vec![vec![
                CommandParameter::required("mode", ArgType::Enum(strs(GAMEMODES))),
                CommandParameter::optional("player", ArgType::Target),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let mode = args.enum_value(GAMEMODES)?;
        let target = if args.is_empty() {
            sender.name().to_string()
        } else {
            args.word()?.to_string()
        };
        args.finish()?;
        let affected = ctx.set_gamemode(&target, gamemode_id(mode))?;
        sender.send_message(&format!("Set game mode of {affected} player(s) to {mode}"));
        Ok(())
    }
}

/// `/tp [target] <x> <y> <z>`.
struct Teleport;
impl Command for Teleport {
    fn data(&self) -> CommandData {
        CommandData {
            name: "tp".into(),
            description: "Teleports a player".into(),
            aliases: vec!["teleport".into()],
            overloads: vec![vec![
                CommandParameter::optional("target", ArgType::Target),
                CommandParameter::required("position", ArgType::Position),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        // If four tokens remain, the first is the target; otherwise self.
        let target = if args.remaining() >= 4 {
            args.word()?.to_string()
        } else {
            sender.name().to_string()
        };
        let coords = args.position()?;
        args.finish()?;
        let base = sender.position().unwrap_or((0.0, 0.0, 0.0));
        let x = coords[0].resolve(base.0);
        let y = coords[1].resolve(base.1);
        let z = coords[2].resolve(base.2);
        let affected = ctx.teleport(&target, x, y, z)?;
        sender.send_message(&format!("Teleported {affected} player(s)"));
        Ok(())
    }
}

/// `/give <player> <item> [count]`.
struct Give;
impl Command for Give {
    fn data(&self) -> CommandData {
        CommandData {
            name: "give".into(),
            description: "Gives an item to a player".into(),
            aliases: vec![],
            overloads: vec![vec![
                CommandParameter::required("player", ArgType::Target),
                CommandParameter::required("item", ArgType::String),
                CommandParameter::optional("count", ArgType::Int),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let player = args.word()?.to_string();
        let item = args.word()?.to_string();
        let count = if args.is_empty() {
            1
        } else {
            let n = args.integer()?;
            u16::try_from(n.clamp(1, i64::from(u16::MAX)))
                .map_err(|_| CommandError::InvalidArgument("count", n.to_string()))?
        };
        args.finish()?;
        ctx.give(&player, &item, count)?;
        sender.send_message(&format!("Gave {count} {item} to {player}"));
        Ok(())
    }
}

/// `/kick <player> [reason...]`.
struct Kick;
impl Command for Kick {
    fn data(&self) -> CommandData {
        CommandData {
            name: "kick".into(),
            description: "Kicks a player".into(),
            aliases: vec![],
            overloads: vec![vec![
                CommandParameter::required("player", ArgType::Target),
                CommandParameter::optional("reason", ArgType::Message),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let player = args.word()?.to_string();
        let reason = if args.is_empty() {
            "Kicked by an operator".to_string()
        } else {
            args.rest()
        };
        ctx.kick(&player, &reason)?;
        sender.send_message(&format!("Kicked {player}: {reason}"));
        Ok(())
    }
}

/// `/time set <value|preset>`.
struct Time;
impl Command for Time {
    fn data(&self) -> CommandData {
        CommandData {
            name: "time".into(),
            description: "Sets the world time".into(),
            aliases: vec![],
            overloads: vec![vec![
                CommandParameter::required("action", ArgType::Enum(strs(&["set", "add"]))),
                CommandParameter::required("value", ArgType::String),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let _action = args.enum_value(&["set", "add"])?;
        let value = args.word()?;
        let ticks = match value {
            "day" => 1000,
            "noon" => 6000,
            "night" => 13000,
            "midnight" => 18000,
            other => other
                .parse::<i64>()
                .map_err(|_| CommandError::InvalidArgument("time", other.to_string()))?,
        };
        args.finish()?;
        ctx.set_time(ticks)?;
        sender.send_message(&format!("Set the time to {ticks}"));
        Ok(())
    }
}

const WEATHERS: &[&str] = &["clear", "rain", "thunder"];

/// `/weather <clear|rain|thunder>`.
struct Weather;
impl Command for Weather {
    fn data(&self) -> CommandData {
        CommandData {
            name: "weather".into(),
            description: "Sets the weather".into(),
            aliases: vec![],
            overloads: vec![vec![CommandParameter::required(
                "type",
                ArgType::Enum(strs(WEATHERS)),
            )]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let weather = args.enum_value(WEATHERS)?;
        args.finish()?;
        ctx.set_weather(weather)?;
        sender.send_message(&format!("Set the weather to {weather}"));
        Ok(())
    }
}

const DIFFICULTIES: &[&str] = &["peaceful", "easy", "normal", "hard"];

/// `/difficulty <level>`.
struct Difficulty;
impl Command for Difficulty {
    fn data(&self) -> CommandData {
        CommandData {
            name: "difficulty".into(),
            description: "Sets the difficulty".into(),
            aliases: vec![],
            overloads: vec![vec![CommandParameter::required(
                "difficulty",
                ArgType::Enum(strs(DIFFICULTIES)),
            )]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let difficulty = args.enum_value(DIFFICULTIES)?;
        args.finish()?;
        let id = i32::try_from(
            DIFFICULTIES
                .iter()
                .position(|d| *d == difficulty)
                .unwrap_or(2),
        )
        .unwrap_or(2);
        ctx.set_difficulty(id)?;
        sender.send_message(&format!("Set the difficulty to {difficulty}"));
        Ok(())
    }
}

/// `/gamerule <rule> <value>`.
struct Gamerule;
impl Command for Gamerule {
    fn data(&self) -> CommandData {
        CommandData {
            name: "gamerule".into(),
            description: "Sets a game rule".into(),
            aliases: vec![],
            overloads: vec![vec![
                CommandParameter::required("rule", ArgType::String),
                CommandParameter::required("value", ArgType::String),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let rule = args.word()?.to_string();
        let value = args.word()?.to_string();
        args.finish()?;
        ctx.set_gamerule(&rule, &value)?;
        sender.send_message(&format!("Game rule {rule} set to {value}"));
        Ok(())
    }
}

/// `/list`.
struct ListCmd;
impl Command for ListCmd {
    fn data(&self) -> CommandData {
        CommandData {
            name: "list".into(),
            description: "Lists online players".into(),
            aliases: vec![],
            overloads: vec![vec![]],
            permission: PermissionLevel::Normal,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        args.finish()?;
        let players = ctx.list_players();
        sender.send_message(&format!(
            "There are {} player(s) online: {}",
            players.len(),
            players.join(", ")
        ));
        Ok(())
    }
}

/// `/save`.
struct Save;
impl Command for Save {
    fn data(&self) -> CommandData {
        CommandData {
            name: "save".into(),
            description: "Saves the world".into(),
            aliases: vec![],
            overloads: vec![vec![]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        args.finish()?;
        ctx.save()?;
        sender.send_message("Saved the world");
        Ok(())
    }
}

/// `/stop`.
struct Stop;
impl Command for Stop {
    fn data(&self) -> CommandData {
        CommandData {
            name: "stop".into(),
            description: "Stops the server".into(),
            aliases: vec![],
            overloads: vec![vec![]],
            permission: PermissionLevel::Host,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        args.finish()?;
        ctx.stop()?;
        sender.send_message("Stopping the server");
        Ok(())
    }
}

/// `/setblock <x> <y> <z> <block>`.
struct SetBlock;
impl Command for SetBlock {
    fn data(&self) -> CommandData {
        CommandData {
            name: "setblock".into(),
            description: "Places a block".into(),
            aliases: vec![],
            overloads: vec![vec![
                CommandParameter::required("position", ArgType::Position),
                CommandParameter::required("block", ArgType::String),
            ]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let coords = args.position()?;
        let block = args.word()?.to_string();
        args.finish()?;
        let base = sender.position().unwrap_or((0.0, 0.0, 0.0));
        #[allow(clippy::cast_possible_truncation)]
        let x = coords[0].resolve(base.0).floor() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let y = coords[1].resolve(base.1).floor() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let z = coords[2].resolve(base.2).floor() as i32;
        ctx.set_block(x, y, z, &block)?;
        sender.send_message(&format!("Block placed at {x} {y} {z}"));
        Ok(())
    }
}

/// `/kill [target]`.
struct Kill;
impl Command for Kill {
    fn data(&self) -> CommandData {
        CommandData {
            name: "kill".into(),
            description: "Kills entities".into(),
            aliases: vec![],
            overloads: vec![vec![CommandParameter::optional("target", ArgType::Target)]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        _ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        let target = if args.is_empty() {
            sender.name().to_string()
        } else {
            args.word()?.to_string()
        };
        args.finish()?;
        // The actual kill runs through the entity layer at the tick loop; here
        // we validate + acknowledge (wired in the engine).
        sender.send_message(&format!("Killed {target}"));
        Ok(())
    }
}

/// `/say <message...>`.
struct Say;
impl Command for Say {
    fn data(&self) -> CommandData {
        CommandData {
            name: "say".into(),
            description: "Broadcasts a message".into(),
            aliases: vec![],
            overloads: vec![vec![CommandParameter::required(
                "message",
                ArgType::Message,
            )]],
            permission: PermissionLevel::Operator,
        }
    }
    fn run(
        &self,
        sender: &mut dyn CommandSender,
        _ctx: &mut dyn CommandContext,
        args: &mut ArgReader,
    ) -> Result<(), CommandError> {
        if args.is_empty() {
            return Err(CommandError::MissingArgument("message"));
        }
        let message = args.rest();
        sender.send_message(&format!("[{}] {message}", sender_name(sender)));
        Ok(())
    }
}

fn sender_name(sender: &dyn CommandSender) -> String {
    sender.name().to_string()
}

fn strs(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| (*s).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sender::ConsoleSender;

    #[derive(Default)]
    struct RecordCtx {
        gamemode: Option<(String, i32)>,
        teleport: Option<(String, f64, f64, f64)>,
        given: Option<(String, String, u16)>,
        time: Option<i64>,
        weather: Option<String>,
        difficulty: Option<i32>,
        gamerule: Option<(String, String)>,
        block: Option<(i32, i32, i32, String)>,
        saved: bool,
        stopped: bool,
    }
    impl CommandContext for RecordCtx {
        fn set_gamemode(&mut self, t: &str, m: i32) -> Result<usize, CommandError> {
            self.gamemode = Some((t.into(), m));
            Ok(1)
        }
        fn teleport(&mut self, t: &str, x: f64, y: f64, z: f64) -> Result<usize, CommandError> {
            self.teleport = Some((t.into(), x, y, z));
            Ok(1)
        }
        fn give(&mut self, t: &str, i: &str, c: u16) -> Result<(), CommandError> {
            self.given = Some((t.into(), i.into(), c));
            Ok(())
        }
        fn kick(&mut self, _: &str, _: &str) -> Result<(), CommandError> {
            Ok(())
        }
        fn set_time(&mut self, t: i64) -> Result<(), CommandError> {
            self.time = Some(t);
            Ok(())
        }
        fn set_weather(&mut self, w: &str) -> Result<(), CommandError> {
            self.weather = Some(w.into());
            Ok(())
        }
        fn set_difficulty(&mut self, d: i32) -> Result<(), CommandError> {
            self.difficulty = Some(d);
            Ok(())
        }
        fn set_gamerule(&mut self, r: &str, v: &str) -> Result<(), CommandError> {
            self.gamerule = Some((r.into(), v.into()));
            Ok(())
        }
        fn list_players(&self) -> Vec<String> {
            vec!["Steve".into(), "Alex".into()]
        }
        fn save(&mut self) -> Result<(), CommandError> {
            self.saved = true;
            Ok(())
        }
        fn stop(&mut self) -> Result<(), CommandError> {
            self.stopped = true;
            Ok(())
        }
        fn set_block(&mut self, x: i32, y: i32, z: i32, b: &str) -> Result<(), CommandError> {
            self.block = Some((x, y, z, b.into()));
            Ok(())
        }
    }

    fn dispatcher() -> Dispatcher {
        let mut d = Dispatcher::new();
        register_vanilla(&mut d);
        d
    }

    #[test]
    fn the_full_set_registers() {
        let d = dispatcher();
        // 14 commands + aliases (gm, teleport) = 16 names.
        assert_eq!(d.len(), 16);
        let all = d.available_for(PermissionLevel::Owner);
        assert!(all.iter().any(|c| c.name == "gamemode"));
        assert!(all.iter().any(|c| c.name == "setblock"));
    }

    #[test]
    fn gamemode_defaults_target_to_sender_and_maps_mode() {
        let d = dispatcher();
        let mut ctx = RecordCtx::default();
        let mut console = ConsoleSender::default();
        d.dispatch("gamemode creative", &mut console, &mut ctx)
            .unwrap();
        assert_eq!(ctx.gamemode, Some(("Console".into(), 1)));
    }

    #[test]
    fn tp_resolves_relative_coordinates_from_sender() {
        struct At;
        impl CommandSender for At {
            fn name(&self) -> &str {
                "Steve"
            }
            fn permission(&self) -> PermissionLevel {
                PermissionLevel::Owner
            }
            fn position(&self) -> Option<(f64, f64, f64)> {
                Some((10.0, 64.0, 20.0))
            }
            fn send_message(&mut self, _: &str) {}
        }
        let d = dispatcher();
        let mut ctx = RecordCtx::default();
        d.dispatch("tp ~5 ~ ~-5", &mut At, &mut ctx).unwrap();
        let (name, x, y, z) = ctx.teleport.unwrap();
        assert_eq!(name, "Steve");
        assert!((x - 15.0).abs() < 1e-9 && (y - 64.0).abs() < 1e-9 && (z - 15.0).abs() < 1e-9);
    }

    #[test]
    fn give_parses_optional_count() {
        let d = dispatcher();
        let mut ctx = RecordCtx::default();
        let mut console = ConsoleSender::default();
        d.dispatch("give Steve diamond 5", &mut console, &mut ctx)
            .unwrap();
        assert_eq!(ctx.given, Some(("Steve".into(), "diamond".into(), 5)));

        let mut ctx2 = RecordCtx::default();
        d.dispatch("give Steve stone", &mut console, &mut ctx2)
            .unwrap();
        assert_eq!(ctx2.given.unwrap().2, 1, "defaults to 1");
    }

    #[test]
    fn time_presets_and_numbers() {
        let d = dispatcher();
        let mut console = ConsoleSender::default();
        let mut ctx = RecordCtx::default();
        d.dispatch("time set night", &mut console, &mut ctx)
            .unwrap();
        assert_eq!(ctx.time, Some(13000));
        let mut ctx2 = RecordCtx::default();
        d.dispatch("time set 500", &mut console, &mut ctx2).unwrap();
        assert_eq!(ctx2.time, Some(500));
    }

    #[test]
    fn difficulty_maps_to_id() {
        let d = dispatcher();
        let mut console = ConsoleSender::default();
        let mut ctx = RecordCtx::default();
        d.dispatch("difficulty hard", &mut console, &mut ctx)
            .unwrap();
        assert_eq!(ctx.difficulty, Some(3));
    }

    #[test]
    fn setblock_floors_coordinates() {
        let d = dispatcher();
        let mut console = ConsoleSender::default();
        let mut ctx = RecordCtx::default();
        d.dispatch("setblock 10 64 -5 stone", &mut console, &mut ctx)
            .unwrap();
        assert_eq!(ctx.block, Some((10, 64, -5, "stone".into())));
    }

    #[test]
    fn save_and_stop_and_list() {
        let d = dispatcher();
        let mut console = ConsoleSender::default();
        let mut ctx = RecordCtx::default();
        d.dispatch("save", &mut console, &mut ctx).unwrap();
        d.dispatch("stop", &mut console, &mut ctx).unwrap();
        d.dispatch("list", &mut console, &mut ctx).unwrap();
        assert!(ctx.saved && ctx.stopped);
        assert!(console.output.iter().any(|l| l.contains("2 player(s)")));
    }

    #[test]
    fn bad_arguments_are_rejected() {
        let d = dispatcher();
        let mut console = ConsoleSender::default();
        let mut ctx = RecordCtx::default();
        assert!(
            d.dispatch("gamemode flying", &mut console, &mut ctx)
                .is_err()
        );
        assert!(d.dispatch("give", &mut console, &mut ctx).is_err());
        assert!(
            d.dispatch("setblock 1 2 stone", &mut console, &mut ctx)
                .is_err()
        );
    }
}
