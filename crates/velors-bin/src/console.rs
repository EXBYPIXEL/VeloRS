//! Server console: reads commands from stdin and runs them through the vanilla
//! command engine, modeled on PocketMine's `CommandReader` and BDS's console.
//!
//! stdin is blocking, so a dedicated OS thread reads lines and forwards them to
//! an async task that dispatches each line against the shared world. The console
//! sender is always operator-level. World-scoped commands (`save`, `stop`,
//! `setblock`, `list`) act now; player-scoped ones report a clear reason until
//! the live player registry is wired.

use std::sync::Arc;

use tokio::sync::Notify;
use velors_command::{CommandContext, CommandError, ConsoleSender, Dispatcher, register_vanilla};
use velors_registry::BlockTable;
use velors_world::World;

use crate::network::SharedWorld;

/// Effects a console command asks the host to perform after dispatch returns
/// (dispatch is synchronous, so awaited actions like shutdown are deferred).
#[derive(Default)]
struct ConsoleEffects {
    stop: bool,
}

/// A [`CommandContext`] backed by the shared world.
struct ConsoleContext<'a> {
    world: &'a mut World,
    effects: &'a mut ConsoleEffects,
}

impl CommandContext for ConsoleContext<'_> {
    fn set_gamemode(&mut self, _target: &str, _mode: i32) -> Result<usize, CommandError> {
        Err(no_players())
    }

    fn teleport(
        &mut self,
        _target: &str,
        _x: f64,
        _y: f64,
        _z: f64,
    ) -> Result<usize, CommandError> {
        Err(no_players())
    }

    fn give(&mut self, _target: &str, _item: &str, _count: u16) -> Result<(), CommandError> {
        Err(no_players())
    }

    fn kick(&mut self, _target: &str, _reason: &str) -> Result<(), CommandError> {
        Err(no_players())
    }

    fn set_time(&mut self, _ticks: i64) -> Result<(), CommandError> {
        Err(CommandError::Failed(
            "world time is not yet driven by a tick loop".into(),
        ))
    }

    fn set_weather(&mut self, _weather: &str) -> Result<(), CommandError> {
        Err(CommandError::Failed("weather is not yet simulated".into()))
    }

    fn set_difficulty(&mut self, _difficulty: i32) -> Result<(), CommandError> {
        Err(CommandError::Failed(
            "difficulty is applied at join; live change is pending".into(),
        ))
    }

    fn set_gamerule(&mut self, _rule: &str, _value: &str) -> Result<(), CommandError> {
        Err(CommandError::Failed(
            "gamerules apply at world load; live change is pending".into(),
        ))
    }

    fn list_players(&self) -> Vec<String> {
        // No central player registry yet; the console reports zero online.
        Vec::new()
    }

    fn save(&mut self) -> Result<(), CommandError> {
        self.world
            .save()
            .map(|_| ())
            .map_err(|e| CommandError::Failed(e.to_string()))
    }

    fn stop(&mut self) -> Result<(), CommandError> {
        self.effects.stop = true;
        Ok(())
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, block: &str) -> Result<(), CommandError> {
        let id = BlockTable::global()
            .first_state_id(block)
            .ok_or_else(|| CommandError::Failed(format!("unknown block: {block}")))?;
        self.world
            .set_block(x, y, z, id)
            .map(|_| ())
            .map_err(|e| CommandError::Failed(e.to_string()))
    }
}

fn no_players() -> CommandError {
    CommandError::Failed("no players are online".into())
}

/// Spawns the console reader and dispatcher. Reading runs on a blocking OS
/// thread; dispatch runs on the async runtime so it can lock the world. A
/// `stop` command triggers `shutdown`.
pub fn spawn(world: SharedWorld, shutdown: Arc<Notify>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    std::thread::Builder::new()
        .name("console".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.read_line(&mut line) {
                    // EOF (stdin closed / not a tty) or a read error: stop reading.
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.trim_end().to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .ok();

    tokio::spawn(async move {
        let mut dispatcher = Dispatcher::new();
        register_vanilla(&mut dispatcher);

        while let Some(line) = rx.recv().await {
            if line.is_empty() {
                continue;
            }
            let mut sender = ConsoleSender::default();
            let mut effects = ConsoleEffects::default();
            {
                let mut world = world.lock().await;
                let mut ctx = ConsoleContext {
                    world: &mut world,
                    effects: &mut effects,
                };
                if let Err(e) = dispatcher.dispatch(&line, &mut sender, &mut ctx) {
                    tracing::warn!("command: {e}");
                }
            }
            for message in &sender.output {
                tracing::info!("{message}");
            }
            if effects.stop {
                tracing::info!("stop requested from console");
                shutdown.notify_one();
                break;
            }
        }
    });
}
