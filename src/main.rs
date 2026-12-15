//! velors desktop binary: `velors [port]` (default 19132).
//!
//! Pumpkin-replica live console (docs/CONSOLE_SPEC.md): gold ASCII
//! banner, then plain log lines — dim `HH:MM:SS`, right-aligned
//! coloured level, message with NamedColor internals — and a `$ `
//! rustyline prompt with tab-completion (command names AND arguments),
//! hints and bold-cyan command highlighting when stdin is a TTY.
//! Async log lines print ABOVE the live prompt through rustyline's
//! ExternalPrinter, so they never garble the line being typed.
//! When stdin is a pipe (hosting panel / script) or console-tty=false
//! it falls back to plain line reading, like Pumpkin's non-TTY mode,
//! and commands still execute. Command replies (help/list/version/
//! stop) print without timestamp/level prefix, Pumpkin-style.
//! Console commands: help, plugins, list, say, version, reload, stop.
//! Any other line is first routed to `ServerHandle::console_command`
//! (plugin commands, sender CONSOLE/op, on the tick thread); only when
//! no plugin claims it does the console report it. Vanilla in-game
//! commands still have no console executor, so those are reported,
//! not silently faked.
//!
//! Shutdown: `stop`, Ctrl-C and SIGTERM all funnel into one graceful
//! path — `ServerHandle::shutdown()` flips the stopping flag, the tick
//! thread writes the shutdown snapshot (save-on-shutdown) and
//! disconnects players, and main waits for the snapshot manifest to
//! land before exiting. A second signal forces immediate exit.

use pocketrust::config::{
    Config, MINECRAFT_VERSION, PROTOCOL_VERSION, RAKNET_PROTOCOL, SOFTWARE_VERSION,
};
use pocketrust::console::{self, Level, NamedColor};
use pocketrust::ServerHandle;
use std::borrow::Cow;
use std::io::{BufRead, IsTerminal};
use std::sync::Arc;

fn paint(color: NamedColor, text: &str) -> String {
    console::paint(color, text)
}

/// Execute one console line. Returns false when the console should exit
/// (stop requested).
fn execute(line: &str, handle: &ServerHandle, config: &Config) -> bool {
    let line = line.trim().trim_start_matches('/');
    if line.is_empty() {
        return true; // empty line ignored silently (vanilla/Pumpkin)
    }
    let (cmd, args) = match line.split_once(char::is_whitespace) {
        Some((c, a)) => (c, a.trim()),
        None => (line, ""),
    };
    match cmd {
        "help" | "?" => {
            console::reply(console::render_help(
                if args.is_empty() { None } else { Some(args) },
                console::color_stdout(),
            ));
            true
        }
        "list" => {
            // Plain reply, no log prefix (Pumpkin).
            console::reply(format!(
                "There are {} of a max of {} players online: ",
                handle.online(),
                config.max_players
            ));
            true
        }
        "say" => {
            if args.is_empty() {
                console::reply(paint(NamedColor::Red, "Usage: /say <message>"));
            } else {
                console::log(Level::Info, format!("[Server] {}", args));
                // Honest limit: no broadcast API from the console yet.
                console::log(
                    Level::Warn,
                    "say: logged only — broadcast to players is not wired yet (no console broadcast API in server.rs)",
                );
            }
            true
        }
        "version" => {
            let color = console::color_stdout();
            console::reply(format!(
                "{}\n{}\n{}\n{}  {}  {}",
                console::paint_c(
                    NamedColor::Green,
                    &format!(
                        "velors {} (Minecraft Bedrock {}, Protocol {})",
                        SOFTWARE_VERSION, MINECRAFT_VERSION, PROTOCOL_VERSION
                    ),
                    color,
                ),
                console::paint_c(
                    NamedColor::White,
                    "Fast multithreaded Minecraft Bedrock server in Rust.",
                    color,
                ),
                console::paint_c(
                    NamedColor::Gold,
                    &format!("(RakNet {}, offline mode)", RAKNET_PROTOCOL),
                    color,
                ),
                console::link_c(
                    "https://github.com/EXBYPIXEL/VeloRS",
                    "[GitHub Repository]",
                    NamedColor::Blue,
                    color,
                ),
                console::link_c(
                    "https://velors.ir",
                    "[Website]",
                    NamedColor::Blue,
                    color,
                ),
                console::link_c(
                    "https://github.com/EXBYPIXEL/VeloRS/graphs/contributors",
                    "[Contributors]",
                    NamedColor::Yellow,
                    color,
                ),
            ));
            true
        }
        "reload" => {
            console::log(Level::Info, "Reloading server.properties...");
            let summary = handle.reload_config();
            console::reply(summary);
            true
        }
        "plugins" | "pl" => {
            let argv: Vec<String> = args.split_whitespace().map(str::to_string).collect();
            console::reply(handle.plugins_command(argv));
            true
        }
        "stop" => {
            console::reply(paint(NamedColor::Red, "Stopping the server"));
            handle.shutdown();
            false
        }
        other => {
            // Not a console-owned command: a plugin may own it. Route
            // the whole line through the tick thread (sender CONSOLE,
            // op) before declaring it unknown. `None` = no plugin
            // command matched; fall through to the error below.
            if let Some(out) = handle.console_command(line) {
                if !out.trim().is_empty() {
                    console::reply(out);
                }
                return true;
            }
            // Pumpkin dispatcher error shape, then the honest velors note.
            let color = console::color_stdout();
            let pointer = if color {
                "\x1b[4;3m<--[HERE]\x1b[0m".to_string()
            } else {
                "<--[HERE]".to_string()
            };
            let mut out = format!(
                "{}\n{}{}",
                paint(
                    NamedColor::Red,
                    "Unknown or incomplete command. See below for error"
                ),
                other,
                pointer
            );
            let known_in_game = pocketrust::commands::COMMAND_DEFS
                .iter()
                .any(|d| d.0 == other || d.3.contains(&other));
            let suggestion = if known_in_game {
                None
            } else {
                console::command_names()
                    .into_iter()
                    .find(|n| n.len() > 2 && (n.starts_with(other) || other.starts_with(n.as_str())))
            };
            match suggestion {
                Some(s) if s != other => out.push_str(&format!(
                    "\n{}",
                    paint(
                        NamedColor::Gray,
                        &format!("Did you mean '{}'? Type 'help'.", s)
                    )
                )),
                _ if known_in_game => out.push_str(&format!(
                    "\n{}",
                    paint(
                        NamedColor::Gray,
                        &format!(
                            "'{}' is an in-game command: vanilla commands have no console \
                             executor yet (plugin commands do run from here). \
                             Type 'help' for console commands.",
                            other
                        )
                    )
                )),
                _ => out.push_str(&format!(
                    "\n{}",
                    paint(NamedColor::Gray, "Type 'help' for console commands.")
                )),
            }
            console::reply(out);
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
    plugin_ids: Vec<String>,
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
        // Command names AND arguments (help/plugins/enum args), with or
        // without a leading slash; empty line + Tab lists all commands.
        let (start, candidates) = console::complete_candidates(line, pos, &self.plugin_ids);
        Ok((
            start,
            candidates
                .into_iter()
                .map(|n| rustyline::completion::Pair {
                    display: n.clone(),
                    replacement: n,
                })
                .collect(),
        ))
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
        if !console::color_stdout() {
            return Cow::Borrowed(line);
        }
        // Command word in bold cyan, arguments plain (Pumpkin-style).
        match line.find(char::is_whitespace) {
            Some(i) => Cow::Owned(format!("\x1b[1;36m{}\x1b[0m{}", &line[..i], &line[i..])),
            None if !line.is_empty() => Cow::Owned(format!("\x1b[1;36m{}\x1b[0m", line)),
            None => Cow::Borrowed(line),
        }
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        if !console::color_stdout() {
            return Cow::Borrowed(hint);
        }
        Cow::Owned(format!("\x1b[90m{}\x1b[0m", hint))
    }
}

#[cfg(unix)]
impl rustyline::validate::Validator for VelorsCompleter {}
#[cfg(unix)]
impl rustyline::Helper for VelorsCompleter {}

fn park_forever() -> ! {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

// ---------------------------------------------------------------------------
// Graceful shutdown plumbing
//
// The console runs on its own thread (it blocks on stdin); the main
// thread waits on `shutdown_rx`. `stop` / Ctrl-C in the console and
// SIGINT/SIGTERM from the OS all send one reason string there, then
// main triggers `ServerHandle::shutdown()` — the tick thread observes
// the stopping flag, writes the shutdown snapshot when
// save-on-shutdown is on, disconnects players and returns — and main
// waits for that snapshot to land before the process exits.
// ---------------------------------------------------------------------------

type ShutdownTx = std::sync::mpsc::Sender<&'static str>;

/// Watch OS signals on a dedicated thread (tokio `signal` feature,
/// already a dependency): Ctrl-C everywhere, SIGTERM on Unix (panel /
/// systemd / docker stop). First signal requests graceful shutdown;
/// a second one while saving forces immediate exit.
fn spawn_signal_watcher(tx: ShutdownTx) {
    std::thread::Builder::new()
        .name("velors-signals".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    console::log(
                        Level::Warn,
                        format!("signal watcher unavailable ({}); use 'stop' to shut down", e),
                    );
                    return;
                }
            };
            runtime.block_on(async move {
                let mut first = true;
                loop {
                    let reason = wait_for_signal().await;
                    if first {
                        first = false;
                        let _ = tx.send(reason);
                    } else {
                        console::log(
                            Level::Warn,
                            format!("{} again; forcing immediate exit", reason),
                        );
                        std::process::exit(130);
                    }
                }
            });
        })
        .ok();
}

async fn wait_for_signal() -> &'static str {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => "SIGINT (Ctrl-C)",
                    _ = term.recv() => "SIGTERM",
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                "SIGINT (Ctrl-C)"
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        "SIGINT (Ctrl-C)"
    }
}

/// Snapshot manifest = commit point of an atomic snapshot set
/// (persistence::MANIFEST_NAME under worlds/<level-name>/). Its mtime
/// changing is how main knows the shutdown snapshot finished, since
/// ServerHandle exposes no join/wait API.
fn snapshot_manifest_path(config: &Config) -> std::path::PathBuf {
    config.world_dir().join("snapshot-manifest.txt")
}

fn manifest_stamp(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Wait (bounded) for the shutdown snapshot manifest to be rewritten.
/// Returns true when the rewrite was observed. Polling a file stamp
/// is deliberate: no wait API on ServerHandle, and a fixed sleep
/// either truncates a big snapshot or stalls every `stop`.
fn wait_for_shutdown_snapshot(
    manifest: &std::path::Path,
    before: Option<std::time::SystemTime>,
    timeout: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(now) = manifest_stamp(manifest) {
            if before.map(|b| now > b).unwrap_or(true) {
                return true;
            }
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Remove `<data_dir>/velors.lock` when it is ours. The lock's Drop
/// impl never runs on process exit (background threads still hold
/// the shared state when main returns), so without this every
/// graceful stop would brick the next start with a stale lock.
/// The pid check keeps us from deleting another instance's lock.
fn remove_own_instance_lock(data_dir: &std::path::Path) -> bool {
    let path = data_dir.join("velors.lock");
    let ours = std::fs::read_to_string(&path)
        .map(|text| {
            text.lines().any(|line| {
                line.strip_prefix("pid=")
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    == Some(std::process::id())
            })
        })
        .unwrap_or(false);
    ours && std::fs::remove_file(&path).is_ok()
}

fn run_console(handle: Arc<ServerHandle>, config: &Config, shutdown_tx: ShutdownTx) {
    if !config.console_enabled {
        console::log(
            Level::Warn,
            "console-enabled=false; console input disabled (stop the server with SIGINT/SIGTERM)",
        );
        park_forever();
    }
    #[cfg(unix)]
    if config.console_tty && std::io::stdin().is_terminal() {
        run_rustyline_console(handle, config);
        let _ = shutdown_tx.send("console stop");
        return;
    }
    {
        // Non-TTY fallback (panel/pipe, or console-tty=false): plain
        // lines, no prompt/highlight; commands still execute.
        console::log(
            Level::Warn,
            "stdin is not a TTY; using simple console (commands still work: help/list/say/stop)",
        );
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) => {
                    if !execute(&line, &handle, config) {
                        let _ = shutdown_tx.send("console stop");
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        // EOF on a pipe: keep the server running (panel closed stdin);
        // SIGINT/SIGTERM still shut it down gracefully via main.
        console::log(
            Level::Warn,
            "console input closed; server keeps running (stop it with SIGINT/SIGTERM)",
        );
        park_forever();
    }
}

#[cfg(unix)]
fn run_rustyline_console(handle: Arc<ServerHandle>, config: &Config) {
    let rl_config = rustyline::Config::builder()
        .completion_type(rustyline::CompletionType::List)
        .edit_mode(rustyline::EditMode::Emacs)
        .auto_add_history(true)
        .build();
    let mut rl = match rustyline::Editor::<VelorsCompleter, rustyline::history::DefaultHistory>::with_config(rl_config) {
        Ok(rl) => rl,
        Err(e) => {
            console::log(Level::Error, format!("rustyline init failed: {}", e));
            return;
        }
    };
    // Plugin ids for `plugins info <Tab>` completion, parsed from the
    // same list output the console command prints.
    let plugin_ids = handle
        .plugins_command(vec!["list".to_string()])
        .lines()
        .filter_map(|l| l.trim().strip_prefix('§'))
        .filter_map(|l| l.split_whitespace().nth(1).map(str::to_string))
        .collect();
    rl.set_helper(Some(VelorsCompleter {
        names: console::command_names(),
        plugin_ids,
    }));
    // Logs print above the live `$ ` prompt (Pumpkin ConsoleWriter).
    if let Ok(printer) = rl.create_external_printer() {
        let printer = std::sync::Mutex::new(printer);
        console::set_external_printer(Some(Box::new(move |line: String| {
            if let Ok(mut p) = printer.lock() {
                let _ = rustyline::ExternalPrinter::print(&mut *p, format!("{}\n", line));
            }
        })));
    }
    let history_path = ".velors_history";
    let _ = rl.load_history(history_path);
    loop {
        match rl.readline("$ ") {
            Ok(line) => {
                if !execute(&line, &handle, config) {
                    break;
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted) => {
                // Ctrl-C: log + graceful stop (Pumpkin). A second
                // Ctrl-C now hits the terminal default and forces exit.
                console::log(Level::Info, "CTRL-C");
                execute("stop", &handle, config);
                break;
            }
            Err(rustyline::error::ReadlineError::Eof) => {
                console::log(Level::Info, "CTRL-D");
                execute("stop", &handle, config);
                break;
            }
            Err(e) => {
                console::log(Level::Error, format!("console error: {}", e));
                break;
            }
        }
    }
    console::set_external_printer(None);
    let _ = rl.save_history(history_path);
}

fn main() {
    let started = std::time::Instant::now();
    let (config, config_errors) = Config::load(None);
    console::configure(&config);
    // Open logs/latest.log before the first log line so the file log
    // contains the whole startup (Pumpkin); start_server re-points it
    // at the same path later (rotation happens once per process).
    if config.log_to_file {
        let logs = config.data_dir.join("logs");
        let _ = std::fs::create_dir_all(&logs);
        pocketrust::server::set_log_file(Some(logs.join("latest.log")));
    }
    // velors branding above the first log line, gold like the startup
    // palette (Pumpkin itself has no banner).
    println!("{}", paint(NamedColor::Gold, console::banner().trim_end()));
    for e in &config_errors {
        console::log(Level::Warn, e.clone());
    }
    console::log(
        Level::Info,
        format!(
            "Starting {} {} Minecraft Bedrock {} (Protocol {}, RakNet {})",
            paint(NamedColor::Gold, "velors"),
            paint(NamedColor::Green, SOFTWARE_VERSION),
            paint(NamedColor::Gold, MINECRAFT_VERSION),
            paint(NamedColor::DarkBlue, &PROTOCOL_VERSION.to_string()),
            paint(NamedColor::DarkBlue, &RAKNET_PROTOCOL.to_string()),
        ),
    );
    if cfg!(debug_assertions) {
        console::log(
            Level::Warn,
            "velors is running an unoptimized debug build. Do not use this build for performance testing; run `cargo run --release` or use a release binary.",
        );
    }
    console::log(
        Level::Warn,
        paint(
            NamedColor::DarkRed,
            "velors is currently under heavy development!",
        ),
    );
    console::log(
        Level::Info,
        format!(
            "Report issues on {}",
            paint(
                NamedColor::DarkAqua,
                "https://github.com/EXBYPIXEL/VeloRS/issues"
            )
        ),
    );
    console::log(
        Level::Info,
        format!("Website: {}", paint(NamedColor::Aqua, "https://velors.ir")),
    );
    // Where server.properties / worlds/ / plugins/ / logs/ live, and
    // how that directory was chosen (CLI/env/platform default) — the
    // first thing to check when a panel "lost" the world.
    let data_dir_display = std::fs::canonicalize(&config.data_dir)
        .unwrap_or_else(|_| config.data_dir.clone());
    console::log(
        Level::Info,
        format!(
            "Data directory: {} ({})",
            paint(NamedColor::Aqua, &data_dir_display.display().to_string()),
            config.data_dir_source
        ),
    );
    let handle = match pocketrust::start_server(config.clone()) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            console::log(Level::Error, format!("velors failed to start: {}", e));
            std::process::exit(1);
        }
    };
    let reg = pocketrust::registry::registry();
    console::log(
        Level::Info,
        format!(
            "Registry: {} blocks, {} block states, {} items",
            paint(NamedColor::DarkBlue, &reg.blocks.len().to_string()),
            paint(NamedColor::DarkBlue, &reg.state_count.to_string()),
            paint(NamedColor::DarkBlue, &reg.items.len().to_string()),
        ),
    );
    console::log(
        Level::Info,
        format!(
            "World seed {}, MOTD \"{}\" — offline mode. Add this server in Minecraft Bedrock: Play -> Servers -> Add Server. Type 'help' for console commands.",
            config.world_seed, config.motd
        ),
    );
    console::log(
        Level::Info,
        format!(
            "Started server; took {}",
            paint(
                NamedColor::Gold,
                &format!("{}ms", started.elapsed().as_millis())
            )
        ),
    );
    // Readiness string for panels: "Server is now running".
    console::log(
        Level::Info,
        format!(
            "Server is now running. Connect using port: {} {}",
            paint(NamedColor::Gold, "Bedrock Edition:"),
            paint(NamedColor::DarkBlue, &handle.local_addr.to_string()),
        ),
    );
    // Console on its own thread (blocks on stdin); main waits for a
    // shutdown request from `stop`, console Ctrl-C, SIGINT or SIGTERM.
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<&'static str>();
    spawn_signal_watcher(shutdown_tx.clone());
    {
        let console_handle = handle.clone();
        let console_config = config.clone();
        std::thread::Builder::new()
            .name("velors-console".to_string())
            .spawn(move || run_console(console_handle, &console_config, shutdown_tx))
            .ok();
    }
    let reason = shutdown_rx.recv().unwrap_or("console closed");
    console::log(
        Level::Info,
        format!("Shutdown requested ({}); stopping gracefully...", reason),
    );
    // Live config (a /reload may have moved level-name/data dir or
    // toggled save-on-shutdown since startup).
    let live = handle.config();
    let manifest = snapshot_manifest_path(&live);
    let manifest_before = manifest_stamp(&manifest);
    // Trigger: tick thread sees the stopping flag, writes the
    // shutdown snapshot (save-on-shutdown) and disconnects players.
    handle.shutdown();
    if live.save_on_shutdown {
        console::log(Level::Info, "Saving world snapshot before exit...");
        let saved = wait_for_shutdown_snapshot(
            &manifest,
            manifest_before,
            std::time::Duration::from_secs(10),
        );
        if saved {
            // Snapshot committed; give player disconnects a beat.
            std::thread::sleep(std::time::Duration::from_millis(200));
        } else {
            console::log(
                Level::Warn,
                "Shutdown snapshot not observed within 10s (snapshot may have failed — see log above); exiting anyway",
            );
        }
    } else {
        console::log(
            Level::Warn,
            "save-on-shutdown=false; exiting without a shutdown snapshot",
        );
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    remove_own_instance_lock(&live.data_dir);
    console::log(Level::Info, paint(NamedColor::Red, "The server has stopped."));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_manifest(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-main-test-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("snapshot-manifest.txt")
    }

    #[test]
    fn manifest_path_is_world_dir_manifest() {
        let mut config = Config::default();
        config.data_dir = std::path::PathBuf::from("/tmp/velors-data");
        config.level_name = "world".to_string();
        assert_eq!(
            snapshot_manifest_path(&config),
            std::path::PathBuf::from("/tmp/velors-data/worlds/world/snapshot-manifest.txt")
        );
    }

    #[test]
    fn wait_observes_new_manifest() {
        let manifest = temp_manifest("new");
        let _ = std::fs::remove_file(&manifest);
        let writer = manifest.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            std::fs::write(&writer, "generation=1\n").unwrap();
        });
        assert!(wait_for_shutdown_snapshot(
            &manifest,
            None,
            std::time::Duration::from_secs(5)
        ));
        let _ = std::fs::remove_file(&manifest);
    }

    #[test]
    fn instance_lock_removed_only_when_ours() {
        let dir = std::env::temp_dir().join(format!(
            "velors-main-test-{}-lock",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let lock = dir.join("velors.lock");
        std::fs::write(&lock, "pid=999999\nstarted-unix=1\n").unwrap();
        assert!(!remove_own_instance_lock(&dir));
        assert!(lock.exists());
        std::fs::write(
            &lock,
            format!("pid={}\nstarted-unix=1\n", std::process::id()),
        )
        .unwrap();
        assert!(remove_own_instance_lock(&dir));
        assert!(!lock.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wait_times_out_on_unchanged_manifest() {
        let manifest = temp_manifest("stale");
        std::fs::write(&manifest, "generation=1\n").unwrap();
        let before = manifest_stamp(&manifest);
        assert!(before.is_some());
        let started = std::time::Instant::now();
        assert!(!wait_for_shutdown_snapshot(
            &manifest,
            before,
            std::time::Duration::from_millis(300)
        ));
        assert!(started.elapsed() >= std::time::Duration::from_millis(300));
        let _ = std::fs::remove_file(&manifest);
    }
}
