//! velors desktop binary: `velors [port]` (default 19132).
//!
//! Pumpkin-style live console: ASCII banner, timestamped/coloured log
//! lines with thread name/id + module, and a rustyline command prompt
//! with tab-completion, hints and command highlighting when stdin is a
//! TTY. When stdin is a pipe (hosting panel / script) it falls back to
//! plain line reading, like Pumpkin's non-TTY mode, and commands still
//! execute. Console commands: help, list, say, version, stop.
//! Other (in-game) command names complete in the prompt but are
//! pass-through only for now: the server core does not expose a console
//! command queue yet, so they are reported, not silently faked.

use pocketrust::config::{Config, MINECRAFT_VERSION, PROTOCOL_VERSION, SOFTWARE_VERSION};
use pocketrust::console::{self, Level};
use pocketrust::ServerHandle;
use std::borrow::Cow;
use std::io::{BufRead, IsTerminal};
use std::sync::Arc;

fn print_colored(level: Level, module: &str, msg: &str) {
    let (thread_name, thread_id) = console::current_thread_label();
    println!(
        "{}",
        console::format_event(
            level,
            &thread_name,
            &thread_id,
            module,
            msg,
            console::color_stdout()
        )
    );
}

/// Execute one console line. Returns false when the console should exit
/// (stop requested).
fn execute(line: &str, handle: &ServerHandle, config: &Config) -> bool {
    let line = line.trim().trim_start_matches('/');
    if line.is_empty() {
        return true;
    }
    let (cmd, args) = match line.split_once(char::is_whitespace) {
        Some((c, a)) => (c, a.trim()),
        None => (line, ""),
    };
    match cmd {
        "help" | "?" => {
            println!("velors console commands:");
            for (name, desc) in console::CONSOLE_COMMANDS {
                println!("  {:<10} {}", name, desc);
            }
            println!(
                "Tab completes {} command names (console + in-game). In-game commands\n\
                 typed here are pass-through only until the server core exposes a\n\
                 console command queue; run them from in-game chat for now.",
                console::command_names().len()
            );
            true
        }
        "list" => {
            console::log(
                Level::Info,
                format!(
                    "There are {} of a max of {} players online",
                    handle.online(),
                    config.max_players
                ),
            );
            true
        }
        "say" => {
            if args.is_empty() {
                print_colored(Level::Warn, "velors::console", "Usage: say <message>");
            } else {
                console::log(Level::Info, format!("[Server] {}", args));
                // Honest limit: no broadcast API from the console yet.
                print_colored(
                    Level::Warn,
                    "velors::console",
                    "say: logged only — broadcast to players is not wired yet (needs a console queue in server.rs)",
                );
            }
            true
        }
        "version" => {
            print_colored(
                Level::Info,
                "velors::console",
                &format!(
                    "velors {} (Minecraft Bedrock {}, protocol {})",
                    SOFTWARE_VERSION, MINECRAFT_VERSION, PROTOCOL_VERSION
                ),
            );
            true
        }
        "reload" => {
            console::log(Level::Info, "Reloading server.properties...");
            let summary = handle.reload_config();
            console::log(Level::Info, summary);
            true
        }
        "plugins" | "pl" => {
            let argv: Vec<String> =
                args.split_whitespace().map(str::to_string).collect();
            let out = handle.plugins_command(argv);
            for line in out.lines() {
                console::log(Level::Info, line.to_string());
            }
            true
        }
        "stop" => {
            console::log(Level::Info, "Stopping velors server...");
            handle.shutdown();
            false
        }
        other => {
            let suggestion = console::command_names()
                .into_iter()
                .find(|n| n.starts_with(other) || other.starts_with(n.as_str()));
            match suggestion {
                Some(s) if s != other => print_colored(
                    Level::Warn,
                    "velors::console",
                    &format!("Unknown console command '{}'. Did you mean '{}'? Type 'help'.", other, s),
                ),
                _ => print_colored(
                    Level::Warn,
                    "velors::console",
                    &format!(
                        "'{}' is an in-game command: pass-through from the console is not wired yet \
                         (needs a console command queue in server.rs). Type 'help' for console commands.",
                        other
                    ),
                ),
            }
            true
        }
    }
}

// ---------------------------------------------------------------------------
// rustyline helper: completion + hint + highlighting (Pumpkin-style)
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct VelorsCompleter {
    names: Vec<String>,
}

#[cfg(unix)]
impl rustyline::completion::Completer for VelorsCompleter {
    type Candidate = rustyline::completion::Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &rustyline::Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Self::Candidate>)> {
        let upto = &line[..pos];
        // Complete only the first word (the command name), with or
        // without a leading slash.
        let word_start = upto.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
        if word_start > 0 {
            return Ok((pos, Vec::new()));
        }
        let prefix = upto.trim_start_matches('/');
        let slash = upto.len() - prefix.len();
        let candidates = self
            .names
            .iter()
            .filter(|n| n.starts_with(prefix))
            .map(|n| rustyline::completion::Pair {
                display: n.clone(),
                replacement: n.clone(),
            })
            .collect();
        Ok((slash, candidates))
    }
}

#[cfg(unix)]
impl rustyline::hint::Hinter for VelorsCompleter {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, _ctx: &rustyline::Context<'_>) -> Option<String> {
        if line.is_empty() || pos < line.len() || line.contains(char::is_whitespace) {
            return None;
        }
        let prefix = line.trim_start_matches('/');
        self.names
            .iter()
            .find(|n| n.len() > prefix.len() && n.starts_with(prefix))
            .map(|n| n[prefix.len()..].to_string())
    }
}

#[cfg(unix)]
impl rustyline::highlight::Highlighter for VelorsCompleter {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        // Command word in bold cyan, arguments plain (Pumpkin-style).
        match line.find(char::is_whitespace) {
            Some(i) => Cow::Owned(format!("\x1b[1;36m{}\x1b[0m{}", &line[..i], &line[i..])),
            None if !line.is_empty() => Cow::Owned(format!("\x1b[1;36m{}\x1b[0m", line)),
            None => Cow::Borrowed(line),
        }
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        Cow::Owned(format!("\x1b[90m{}\x1b[0m", hint))
    }
}

#[cfg(unix)]
impl rustyline::validate::Validator for VelorsCompleter {}
#[cfg(unix)]
impl rustyline::Helper for VelorsCompleter {}

fn run_console(handle: Arc<ServerHandle>, config: &Config) {
    #[cfg(unix)]
    if std::io::stdin().is_terminal() {
        run_rustyline_console(handle, config);
        return;
    }
    {
        // Non-TTY fallback (panel/pipe): plain lines, no prompt.
        print_colored(
            Level::Warn,
            "velors::console",
            "stdin is not a TTY; using simple console (commands still work: help/list/say/stop)",
        );
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) => {
                    if !execute(&line, &handle, config) {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        // EOF on a pipe: keep the server running (panel closed stdin).
        print_colored(
            Level::Warn,
            "velors::console",
            "console input closed; server keeps running (stop it with SIGINT/SIGTERM)",
        );
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
}

#[cfg(unix)]
fn run_rustyline_console(handle: Arc<ServerHandle>, config: &Config) {
    let rl_config = rustyline::Config::builder()
        .completion_type(rustyline::CompletionType::List)
        .build();
    let mut rl = match rustyline::Editor::<VelorsCompleter, rustyline::history::DefaultHistory>::with_config(rl_config) {
        Ok(rl) => rl,
        Err(e) => {
            print_colored(Level::Error, "velors::console", &format!("rustyline init failed: {}", e));
            return;
        }
    };
    rl.set_helper(Some(VelorsCompleter {
        names: console::command_names(),
    }));
    let history_path = ".velors_history";
    let _ = rl.load_history(history_path);
    loop {
        match rl.readline("velors> ") {
            Ok(line) => {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    let _ = rl.add_history_entry(trimmed);
                }
                if !execute(&line, &handle, config) {
                    break;
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted) => {
                // Ctrl-C: graceful stop, like Paper/Pumpkin.
                execute("stop", &handle, config);
                break;
            }
            Err(rustyline::error::ReadlineError::Eof) => {
                execute("stop", &handle, config);
                break;
            }
            Err(e) => {
                print_colored(Level::Error, "velors::console", &format!("console error: {}", e));
                break;
            }
        }
    }
    let _ = rl.save_history(history_path);
}

fn main() {
    let (config, config_errors) = Config::load(None);
    for e in &config_errors {
        print_colored(Level::Warn, "velors::config", e);
    }
    if console::color_stdout() {
        println!("\x1b[1;36m{}\x1b[0m", console::banner());
    } else {
        println!("{}", console::banner());
    }
    let handle = match pocketrust::start_server(config.clone()) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            print_colored(Level::Error, "velors::main", &format!("velors failed to start: {}", e));
            std::process::exit(1);
        }
    };
    let reg = pocketrust::registry::registry();
    console::log(
        Level::Info,
        format!(
            "Registry: {} blocks, {} block states, {} items",
            reg.blocks.len(),
            reg.state_count,
            reg.items.len()
        ),
    );
    console::log(
        Level::Info,
        format!(
            "velors {} listening on UDP {} — offline mode, seed {}, MOTD \"{}\"",
            SOFTWARE_VERSION, handle.local_addr, config.world_seed, config.motd
        ),
    );
    console::log(
        Level::Info,
        "Add this server in Minecraft Bedrock: Play -> Servers -> Add Server. Type 'help' for console commands.",
    );
    run_console(handle.clone(), &config);
    // Give background threads a moment to observe the shutdown flag.
    std::thread::sleep(std::time::Duration::from_millis(300));
    print_colored(Level::Info, "velors::main", "velors stopped. Bye!");
}
