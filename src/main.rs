//! velors desktop binary:
//! `velors [port] [--port <n>] [--data-dir <path>]`
//! (default port 19132; `--help` / `--version` print and exit
//! before any config/world is touched, `--nogui` is accepted as a
//! no-op for hosting panels that always pass it). Unknown flags
//! are an error (exit 2), never silently ignored into a server
//! start the operator did not ask for.
//!
//! Naming: the binary/package is velors (0.8.0);
//! the library crate keeps its historical name `pocketrust` and a
//! few on-disk names owned by other modules (`velors.lock`,
//! `snapshot-manifest.txt`) stay as-is for compatibility — this
//! file only harmonizes what the operator sees at startup and on
//! the console, it does not rename files other modules create.
//!
//! Pumpkin-replica live console (docs/CONSOLE_SPEC.md): gold ASCII
//! banner, then plain log lines — dim `HH:MM:SS`, right-aligned
//! coloured level, message with NamedColor internals — and a `$ `
//! rustyline prompt with tab-completion (command names AND arguments),
//! hints and bold-cyan command highlighting when stdin is a TTY.
//! Async log lines print ABOVE the live prompt through rustyline's
//! ExternalPrinter, so they never garble the line being typed.
//! When stdin is a pipe (hosting panel / script), stdout is not a
//! TTY (redirected log), TERM is dumb/unset (rustyline always emits
//! ANSI), or console-tty=false, it falls back to plain line
//! reading, like Pumpkin's non-TTY mode, and commands still
//! execute. The plain console shows a `$ ` prompt only when stdin
//! is a real terminal (Windows / dumb TERM / console-tty=false),
//! never into a pipe, so panel logs stay clean. The same binary
//! therefore behaves the same over SSH with a TTY (`ssh -t`,
//! rustyline), SSH without one (plain lines), a panel pipe, and
//! systemd (plain lines, SIGTERM stop). Command replies (help/list/version/
//! stop) print without timestamp/level prefix, Pumpkin-style.
//! Console commands: help, plugins, list, say, version, reload, noai, stop.
//! Any other line is first routed to `ServerHandle::console_command`
//! (plugin commands, sender CONSOLE/op, on the tick thread); only when
//! no plugin claims it does the console report it. Vanilla in-game
//! commands still have no console executor, so those are reported,
//! not silently faked.
//!
//! Startup catalogs: after config is loaded/consumed and before
//! `start_server`, main warms the named `OnceLock` catalogs
//! (registry, creative catalog + index, recipes + Velors
//! recipes + index, the Velors item catalog via
//! `inventory::items::item_catalog()` + its audit per
//! docs/ITEM_CATALOG_LOAD_SPEC.md §4, the registry's
//! biome-definition / actor-identifier NBT blobs the pre-spawn
//! join burst sends, and the packets.rs
//! CreativeContent/CraftingData packet caches + recipe-network
//! index the heavy-packet join sequence sends) so the desktop
//! first join does not pay *those* one-time builds; measured
//! counts/timing are logged, and `--help`/`--version` exit
//! before any of it (no config, no warm). Scope honesty: other
//! lazy caches (biome params, structure templates, villager
//! trades, worldgen/dimension caches, …) are NOT warmed here
//! and still build on first use. The Android JNI entry has its
//! own twin warm in `src/lib.rs` (same catalogs, minus the
//! packet caches/NBT blobs above — adding those there is that lane's
//! owed item); the duplication itself is owed a dedup into one
//! shared library warm both entries call, and embedders that
//! call `start_server` directly still get no warm at all. No
//! phone claim follows from the desktop warm here.
//!
//! Shutdown: `stop`, Ctrl-C and SIGTERM all funnel into one graceful
//! path — `ServerHandle::shutdown()` flips the stopping flag, the tick
//! thread writes the shutdown snapshot (save-on-shutdown) and
//! disconnects players, and main waits for the snapshot manifest to
//! land before exiting. A second signal forces immediate exit.
//!
//! Android: this binary is NOT the APK entry point and is not built
//! into it (`scripts/build-apk.sh` builds `--lib --crate-type cdylib`).
//! The Android entry/log wiring lives in `src/lib.rs`
//! (`nativeStart`/`nativeStop`/`nativeLog` JNI, in-app log drained
//! from the shared buffer). What the two entries share is the
//! `pocketrust::console` sink: every `console::log` line goes to the
//! desktop console (above the prompt when rustyline is active), to
//! `logs/latest.log`, and as a plain mirror into that Android buffer;
//! `console::reply` lines (banner, command replies) skip the file
//! log by design. Fixes to Android startup logging belong in lib.rs,
//! not here — this file only keeps the desktop half honest.

use pocketrust::config::{
    self, Config, MINECRAFT_VERSION, PROTOCOL_VERSION, RAKNET_PROTOCOL,
    SOFTWARE_VERSION,
};
use pocketrust::console::{self, Level, NamedColor};
use pocketrust::ServerHandle;
use std::borrow::Cow;
use std::io::{BufRead, IsTerminal};
use std::sync::Arc;

/// Operator-visible software name for this binary. Deliberately
/// not `config::SOFTWARE_NAME` (still "velors", the velors core
/// this tree is built on): Cargo.toml's package description is
/// "velors — …", and startup/`version` must match the
/// binary the operator actually launched.
const SOFTWARE_DISPLAY_NAME: &str = "velors";

fn usage() -> String {
    format!(
        "{name} {ver} — Minecraft Bedrock {mc} (Protocol {proto}, RakNet {rak})\n\
         Usage: velors [port] [--port <n>] [--data-dir <path>] [--nogui]\n\
         \x20      velors --help | --version\n\
         Default port 19132. Configuration lives in server.properties\
         \x20in the data directory (see the startup log for where that is).\
         \x20Console commands once running: help, plugins, list, say,\
         \x20version, reload, noai, stop.",
        name = SOFTWARE_DISPLAY_NAME,
        ver = SOFTWARE_VERSION,
        mc = MINECRAFT_VERSION,
        proto = PROTOCOL_VERSION,
        rak = RAKNET_PROTOCOL,
    )
}

/// What argv asks main to do before any config/world loading.
#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run,
    Help,
    Version,
    Invalid(String),
}

fn valid_port(value: &str) -> bool {
    // Port 0 would bind an ephemeral port nobody can connect to
    // (and parse_cli accepts it); vanilla/BDS ports are 1..=65535.
    value.parse::<u16>().map(|p| p != 0).unwrap_or(false)
}

/// Validate argv (without argv[0]) against the flags
/// `Config::load`/`config::parse_cli` actually understand, plus
/// the meta flags handled here. `parse_cli` silently ignores
/// unknown arguments, so without this `--help` (or a typo'd
/// `--prot 19133`) would start a server instead of answering.
fn cli_action(args: &[String]) -> CliAction {
    let mut i = 0;
    let mut port_seen = false;
    let mut data_dir_seen = false;
    // First meta flag wins, but only after the whole argv
    // validates: `--help --prot 1` used to print help and exit 0,
    // masking the typo; a meta flag must not launder bad argv.
    // Either way Help/Version return from main before Config
    // load and before any catalog warm.
    let mut meta: Option<CliAction> = None;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--help" | "-h" => {
                if meta.is_none() {
                    meta = Some(CliAction::Help);
                }
            }
            "--version" | "-V" => {
                if meta.is_none() {
                    meta = Some(CliAction::Version);
                }
            }
            // Panels in the Bukkit tradition pass this always;
            // this binary has no GUI to disable.
            "--nogui" => {}
            "--data-dir" | "--port" => {
                let Some(value) = args.get(i + 1) else {
                    return CliAction::Invalid(format!("{} needs a value", arg));
                };
                if arg == "--port" {
                    // `--port --help` / `--port banana` used to slip
                    // through to parse_cli, which only logged an
                    // error and started on the default port.
                    if !valid_port(value) {
                        return CliAction::Invalid(format!(
                            "--port: '{}' is not a valid port (1-65535)",
                            value
                        ));
                    }
                    if port_seen {
                        return CliAction::Invalid("port given more than once".into());
                    }
                    port_seen = true;
                } else {
                    // `--data-dir --nogui` / `--data-dir -h` is a
                    // missing value, not a directory literally named
                    // after a flag (that stays available as
                    // `--data-dir=--nogui`); whitespace-only is an
                    // unset template variable, not a directory.
                    if value.trim().is_empty() || value.starts_with('-') {
                        return CliAction::Invalid("--data-dir needs a value".into());
                    }
                    // Leading/trailing whitespace is a template
                    // artifact (`--data-dir " /srv/bh "`), not part
                    // of the path: parse_cli keeps it verbatim, so
                    // the world would be created in a space-padded
                    // directory split from the install the operator
                    // is looking at (the env form of this bug is
                    // trimmed in config.rs). Main cannot trim it
                    // away — Config::load re-reads argv itself —
                    // so reject it here with the fix named.
                    // Interior spaces (`/srv/my dir`) stay valid.
                    if value.trim() != value.as_str() {
                        return CliAction::Invalid(
                            "--data-dir value has leading/trailing whitespace; \
                             remove it (it would create a space-padded directory)"
                                .into(),
                        );
                    }
                    // parse_cli keeps the last --data-dir silently;
                    // two data dirs are as ambiguous as two ports
                    // (the world would load from the second while
                    // the operator reads the first in their unit).
                    if data_dir_seen {
                        return CliAction::Invalid(
                            "--data-dir given more than once".into(),
                        );
                    }
                    data_dir_seen = true;
                }
                i += 1; // consume the value
            }
            _ if arg.starts_with("--data-dir=") => {
                let value = &arg["--data-dir=".len()..];
                if value.trim().is_empty() {
                    return CliAction::Invalid("--data-dir= needs a value".into());
                }
                // Same space-padded-directory guard as the
                // spaced form above (`--data-dir= /srv/bh`).
                if value.trim() != value {
                    return CliAction::Invalid(
                        "--data-dir value has leading/trailing whitespace; \
                         remove it (it would create a space-padded directory)"
                            .into(),
                    );
                }
                if data_dir_seen {
                    return CliAction::Invalid("--data-dir given more than once".into());
                }
                data_dir_seen = true;
            }
            _ if arg.starts_with("--port=") => {
                let value = &arg["--port=".len()..];
                if !valid_port(value) {
                    return CliAction::Invalid(format!(
                        "--port: '{}' is not a valid port (1-65535)",
                        value
                    ));
                }
                if port_seen {
                    return CliAction::Invalid("port given more than once".into());
                }
                port_seen = true;
            }
            // Legacy bare numeric port (`velors 19133`).
            // A second one was silently ignored by parse_cli
            // (`19132 19133` bound 19132); reject the ambiguity.
            _ if arg.parse::<u16>().is_ok() => {
                if !valid_port(arg) {
                    return CliAction::Invalid(format!(
                        "'{}' is not a valid port (1-65535)",
                        arg
                    ));
                }
                if port_seen {
                    return CliAction::Invalid("port given more than once".into());
                }
                port_seen = true;
            }
            _ => return CliAction::Invalid(format!("unknown argument '{}'", arg)),
        }
        i += 1;
    }
    meta.unwrap_or(CliAction::Run)
}

/// Split one console line into (lowercased command, args).
/// Command names are case-insensitive (vanilla/Pumpkin: `STOP`,
/// `/Stop` and `stop` are the same command); args keep their
/// original case (`say Hello`, plugin arguments). `None` for an
/// empty/whitespace/slash-only line, ignored silently.
fn parse_console_line(line: &str) -> Option<(String, &str)> {
    // A UTF-8 BOM (Windows panels/editors) must not turn the first
    // command into an unknown one. Trim first, then strip the BOM,
    // then trim again (same order as generator_key_name): stripping
    // the BOM first left `" \u{feff}stop"` with the BOM glued to the
    // command word, since BOM is not whitespace and the later trim
    // could no longer reach it.
    let line = line.trim().trim_start_matches('\u{feff}').trim();
    if line.is_empty() {
        return None;
    }
    let (cmd, args) = match line.split_once(char::is_whitespace) {
        Some((c, a)) => (c, a.trim()),
        None => (line, ""),
    };
    // Exactly one leading slash is the command prefix (vanilla):
    // `//stop` is not `stop`, and `/ stop` has no command word.
    let cmd = cmd.strip_prefix('/').unwrap_or(cmd);
    if cmd.is_empty() {
        return None;
    }
    Some((cmd.to_ascii_lowercase(), args))
}

/// Usage line for a no-argument console command given arguments
/// (vanilla dispatcher: `list foo` / `stop now` are errors, and
/// `stop now` in particular must not silently stop the server).
fn no_arg_usage(cmd: &str, args: &str) -> Option<&'static str> {
    if args.is_empty() {
        return None;
    }
    match cmd {
        "list" => Some("Usage: /list"),
        "stop" => Some("Usage: /stop"),
        // Same rule for the other no-argument commands: `reload foo`
        // used to reload anyway, `version foo` printed the version —
        // a typo'd argument must not trigger the action silently.
        "version" | "ver" | "about" => Some("Usage: /version"),
        "reload" => Some("Usage: /reload"),
        "tps" => Some("Usage: /tps"),
        _ => None,
    }
}

/// Normalize a `help` topic: first word only, optional slash, and
/// the aliases the console itself accepts (`help ?`, `help pl`),
/// which have no help entry of their own.
fn help_topic(args: &str) -> Option<String> {
    let topic = args.split_whitespace().next()?;
    let topic = topic.trim_start_matches('\u{feff}');
    let topic = topic.strip_prefix('/').unwrap_or(topic).to_ascii_lowercase();
    if topic.is_empty() {
        // `help /` names no topic (parse_console_line likewise
        // returns None for a slash-only line): general help,
        // not an unknown-topic error for the empty string.
        return None;
    }
    Some(match topic.as_str() {
        "?" => "help".to_string(),
        "pl" => "plugins".to_string(),
        "ver" | "about" => "version".to_string(),
        _ => topic,
    })
}

fn paint(color: NamedColor, text: &str) -> String {
    console::paint(color, text)
}

/// Reply to a tick-thread command (reload/plugins/access/plugin
/// route): success text plain, but the timeout/stopping strings
/// those calls return on failure are painted red and explained,
/// so a frozen tick thread never looks like a silent success or
/// an unknown command (issue #5: an unknown word typed during
/// startup chunk generation blocked the console 15s and then
/// printed a bare `console command timed out`).
fn reply_tick_command(out: String) {
    if out.ends_with("timed out") {
        console::reply(paint(
            NamedColor::Red,
            &format!(
                "{}: the server tick thread did not answer in time                  (busy or wedged); the command may still run.                  Type 'tps' to check tick health.",
                out
            ),
        ));
    } else if out.contains("failed: server is stopping") {
        console::reply(paint(NamedColor::Red, &out));
    } else if out.trim().is_empty() {
        console::reply(paint(NamedColor::Gray, "(command executed, no output)"));
    } else {
        console::reply(out);
    }
}

/// Execute one console line. Returns false when the console should exit
/// (stop requested).
fn execute(line: &str, handle: &ServerHandle, config: &Config) -> bool {
    let Some((cmd, args)) = parse_console_line(line) else {
        return true; // empty line ignored silently (vanilla/Pumpkin)
    };
    // Dedicated profiler words (velors-report/velors-trace) are
    // console-owned: dedicated::execute_console_command returns
    // None for every other word, which falls through untouched.
    if let Some(reply) =
        pocketrust::velors_gameplay::dedicated::execute_console_command(&cmd, args)
    {
        console::reply(reply);
        return true;
    }
    match cmd.as_str() {
        "help" | "?" => {
            // render_help's name lookup is exact; command names
            // are case-insensitive here, so `help STOP` works too.
            let topic = help_topic(args);
            console::reply(console::render_help(
                topic.as_deref(),
                console::color_stdout(),
            ));
            true
        }
        "list" if no_arg_usage(&cmd, args).is_some() => {
            console::reply(paint(NamedColor::Red, no_arg_usage(&cmd, args).unwrap()));
            true
        }
        "list" => {
            // Plain reply, no log prefix (Pumpkin). Live config,
            // not the startup snapshot: a /reload may have changed
            // max-players since boot. Player names have no
            // ServerHandle API yet, so count-only stays honest.
            console::reply(format!(
                "There are {} of a max of {} players online: ",
                handle.online(),
                handle.config().max_players
            ));
            true
        }
        "tps" if no_arg_usage(&cmd, args).is_some() => {
            console::reply(paint(NamedColor::Red, no_arg_usage(&cmd, args).unwrap()));
            true
        }
        "tps" => {
            // Rate since the previous `tps` (since start on
            // the first), against the configured tick-rate:
            // the operator's first question on a slow server,
            // previously answered only by an in-game-command
            // error from the console.
            let (rate, ticks, uptime) = handle.tps();
            console::reply(format!(
                "TPS: {:.1} / {} ({} ticks this run, uptime {:.0}s, {} players online)",
                rate,
                handle.config().tick_rate,
                ticks,
                uptime,
                handle.online()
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
        "version" | "ver" | "about" if no_arg_usage(&cmd, args).is_some() => {
            console::reply(paint(NamedColor::Red, no_arg_usage(&cmd, args).unwrap()));
            true
        }
        "version" | "ver" | "about" => {
            let color = console::color_stdout();
            console::reply(format!(
                "{}\n{}\n{}\n{}  {}  {}",
                console::paint_c(
                    NamedColor::Green,
                    &format!(
                        "{} {} (Minecraft Bedrock {}, Protocol {})",
                        SOFTWARE_DISPLAY_NAME,
                        SOFTWARE_VERSION,
                        MINECRAFT_VERSION,
                        PROTOCOL_VERSION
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
        "reload" if no_arg_usage(&cmd, args).is_some() => {
            console::reply(paint(NamedColor::Red, no_arg_usage(&cmd, args).unwrap()));
            true
        }
        "reload" => {
            console::log(Level::Info, "Reloading server.properties...");
            reply_tick_command(handle.reload_config());
            true
        }
        // Velors No AI switch (velors-core no_ai): bare/status reports it,
        // on/off persist velors-extras.txt in the data directory. There is
        // no AI surface in velors yet for it to gate (Velors's gate/check
        // bodies are cfg(test) parity in velors-core); any future AI
        // surface must re-expose a fail-closed entry check over the switch.
        "noai" => {
            console::reply(velors_core::no_ai::command(&config.data_dir, args));
            true
        }
        // Trusted-console access commands: how the owner
        // grants the first operator (nobody is op by
        // default) and manages whitelist/bans. In-game
        // equivalents stay operator-only.
        "op" | "deop" | "whitelist" | "allowlist" | "ban"
        | "pardon" | "ban-ip" | "pardon-ip" => {
            let line = if args.is_empty() {
                cmd.clone()
            } else {
                format!("{} {}", cmd, args)
            };
            reply_tick_command(handle.access_command(&line));
            true
        }
        "plugins" | "pl" => {
            let argv: Vec<String> = args.split_whitespace().map(str::to_string).collect();
            reply_tick_command(handle.plugins_command(argv));
            true
        }
        "stop" if no_arg_usage(&cmd, args).is_some() => {
            console::reply(paint(NamedColor::Red, no_arg_usage(&cmd, args).unwrap()));
            true
        }
        "stop" => {
            // Mark shutdown requested at the earliest point, not
            // only in request_shutdown after the console thread
            // unwinds (history save, printer teardown): a Ctrl-C /
            // SIGTERM landing in that window is the operator's
            // second interrupt and must force exit, not be queued
            // as the watcher's first (graceful) signal.
            SHUTDOWN_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
            console::reply(paint(NamedColor::Red, "Stopping the server"));
            // Deliberately no handle.shutdown() here: main records
            // the snapshot-manifest stamp first, then triggers the
            // shutdown. Triggering it here let the tick thread
            // finish the snapshot before main took the "before"
            // stamp, so main waited the full timeout and warned
            // about a snapshot that had actually landed.
            false
        }
        other => {
            // Not a console-owned command: a plugin may own it. Route
            // the line through the tick thread (sender CONSOLE, op)
            // before declaring it unknown, with the command word
            // normalized (lowercase, no slash) so `/MyCmd` matches a
            // plugin's `mycmd`; args keep their case. `None` = no
            // plugin command matched; fall through to the error.
            let routed = if args.is_empty() {
                other.to_string()
            } else {
                format!("{} {}", other, args)
            };
            if let Some(out) = handle.console_command(&routed) {
                reply_tick_command(out);
                return true;
            }
            // Pumpkin dispatcher error shape, then the honest note.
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
        // Command names are case-insensitive (`STOP`, `HELP ga`), but
        // complete_candidates matches exactly, so lowercase only the
        // command word first. ASCII lowercasing preserves byte length,
        // so `pos` and the returned start stay valid, and argument
        // candidates (plugin ids) keep their case.
        // `execute` trims leading whitespace, so completion must too:
        // "  STOP" is the stop command, not an argument position
        // (complete_candidates would read it as one). Complete on the
        // trimmed line and shift pos/start back by the offset.
        let offset = line.len() - line.trim_start().len();
        if pos < offset {
            return Ok((pos, Vec::new())); // cursor in the leading blanks
        }
        let trimmed = &line[offset..];
        let word_end = trimmed
            .find(char::is_whitespace)
            .unwrap_or(trimmed.len());
        let mut lowered = trimmed.to_string();
        lowered[..word_end].make_ascii_lowercase();
        let (start, candidates) =
            console::complete_candidates(&lowered, pos - offset, &self.plugin_ids);
        Ok((
            start + offset,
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
        let trimmed = line.trim_start();
        if trimmed.is_empty() || pos < line.len() || trimmed.contains(char::is_whitespace) {
            return None;
        }
        let prefix = trimmed
            .strip_prefix('/')
            .unwrap_or(trimmed)
            .to_ascii_lowercase();
        self.names
            .iter()
            .find(|n| n.len() > prefix.len() && n.starts_with(&prefix))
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

/// Set once any path (console `stop`/Ctrl-C, SIGINT, SIGTERM) has
/// requested shutdown. The signal watcher consults it so a second
/// signal forces exit even when the first request came from the
/// console — previously that second Ctrl-C was swallowed as the
/// watcher's "first" signal and sent to a channel nobody read.
static SHUTDOWN_REQUESTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn request_shutdown(tx: &ShutdownTx, reason: &'static str) {
    SHUTDOWN_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = tx.send(reason);
}

/// Watch OS signals on a dedicated thread (tokio `signal` feature,
/// already a dependency): Ctrl-C everywhere, SIGTERM on Unix (panel /
/// systemd / docker stop). First signal requests graceful shutdown;
/// a second one while saving forces immediate exit.
fn spawn_signal_watcher(tx: ShutdownTx) {
    let spawned = std::thread::Builder::new()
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
                // Register the SIGTERM listener once, before the
                // loop: recreating it per iteration dropped the
                // old registration between signals, so a second
                // SIGTERM landing in that gap could be swallowed
                // instead of forcing exit.
                #[cfg(unix)]
                let mut term = tokio::signal::unix::signal(
                    tokio::signal::unix::SignalKind::terminate(),
                )
                .ok();
                #[cfg(not(unix))]
                let mut term = ();
                loop {
                    let reason = wait_for_signal(&mut term).await;
                    if !SHUTDOWN_REQUESTED
                        .swap(true, std::sync::atomic::Ordering::SeqCst)
                    {
                        let _ = tx.send(reason);
                    } else {
                        console::log(
                            Level::Warn,
                            format!("{} again; forcing immediate exit", reason),
                        );
                        // 128+signal, so panels/systemd see which
                        // signal forced the exit (SIGINT 130,
                        // SIGTERM 143), not always Ctrl-C's code.
                        std::process::exit(if reason.starts_with("SIGTERM") {
                            143
                        } else {
                            130
                        });
                    }
                }
            });
        });
    if let Err(e) = spawned {
        console::log(
            Level::Warn,
            format!(
                "signal watcher thread failed to start ({}); use 'stop' to shut down",
                e
            ),
        );
    }
}

#[cfg(unix)]
type TermSignal = Option<tokio::signal::unix::Signal>;
#[cfg(not(unix))]
type TermSignal = ();

async fn wait_for_signal(term: &mut TermSignal) -> &'static str {
    #[cfg(unix)]
    {
        match term {
            Some(term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => "SIGINT (Ctrl-C)",
                    _ = term.recv() => "SIGTERM",
                }
            }
            None => {
                let _ = tokio::signal::ctrl_c().await;
                "SIGINT (Ctrl-C)"
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = term;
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

/// (mtime, contents) of the manifest. Contents matter: every
/// snapshot bumps the manifest generation, so a rewrite is
/// observable even on filesystems with coarse (1-2s) mtime
/// granularity, where mtime alone looked unchanged for the whole
/// wait and shutdown stalled until the timeout.
type ManifestStamp = (Option<std::time::SystemTime>, Vec<u8>);

fn manifest_stamp(path: &std::path::Path) -> Option<ManifestStamp> {
    let contents = std::fs::read(path).ok()?;
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    Some((mtime, contents))
}

/// Wait (bounded) for the shutdown snapshot manifest to be rewritten.
/// Returns true when the rewrite was observed. Polling a file stamp
/// is deliberate: no wait API on ServerHandle, and a fixed sleep
/// either truncates a big snapshot or stalls every `stop`.
/// Honest limit: a periodic autosave landing inside the wait also
/// rewrites the manifest and is indistinguishable from the shutdown
/// snapshot here (generation bump either way), so main can exit
/// while the tick thread is still finishing shutdown work. Closing
/// that needs a ServerHandle join/wait API in server.rs; until then
/// the 200ms settle sleep after `true` is mitigation, not proof.
fn wait_for_shutdown_snapshot(
    manifest: &std::path::Path,
    before: Option<ManifestStamp>,
    timeout: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(now) = manifest_stamp(manifest) {
            let changed = match &before {
                None => true,
                Some((before_mtime, before_contents)) => {
                    now.1 != *before_contents
                        || matches!((now.0, *before_mtime), (Some(n), Some(b)) if n > b)
                }
            };
            if changed {
                return true;
            }
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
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
    {
        // rustyline needs BOTH ends on a real terminal: stdin
        // TTY + stdout redirected (`velors > server.log` in an
        // SSH session) used to draw the prompt and ANSI editing
        // sequences into the log file, and TERM=dumb/unset
        // terminals (some panels/SSH clients) got ANSI escapes
        // they cannot render, since rustyline ignores TERM.
        // Those, a pipe, and console-tty=false all take the
        // plain console; name the actual reason so operators do
        // not hunt a panel problem they configured themselves.
        let term = std::env::var("TERM").unwrap_or_default();
        let dumb_term = term.trim().is_empty() || term.trim() == "dumb";
        let stdin_tty = std::io::stdin().is_terminal();
        let stdout_tty = std::io::stdout().is_terminal();
        if config.console_tty && stdin_tty && stdout_tty && !dumb_term {
            if run_rustyline_console(&handle, config) {
                request_shutdown(&shutdown_tx, "console stop");
                return;
            }
            // rustyline could not start / died: that is a console
            // problem, not a stop request. Fall through to the
            // simple console instead of shutting the server down.
            console::log(
                Level::Warn,
                "falling back to simple console (commands still work: help/list/say/stop)",
            );
        } else {
            console::log(
                Level::Warn,
                format!(
                    "{}; using simple console (commands still work: help/list/say/stop)",
                    if !config.console_tty {
                        "console-tty=false"
                    } else if !stdin_tty {
                        "stdin is not a TTY"
                    } else if !stdout_tty {
                        "stdout is not a TTY"
                    } else {
                        "TERM is dumb or unset"
                    }
                ),
            );
        }
    }
    #[cfg(not(unix))]
    console::log(
        Level::Warn,
        "using simple console (commands still work: help/list/say/stop)",
    );
    if run_simple_console(&handle, config) {
        request_shutdown(&shutdown_tx, "console stop");
        return;
    }
    // EOF on a pipe: keep the server running (panel closed stdin);
    // SIGINT/SIGTERM still shut it down gracefully via main.
    console::log(
        Level::Warn,
        "console input closed; server keeps running (stop it with SIGINT/SIGTERM)",
    );
    park_forever();
}

/// Longest line the simple console will execute, newline
/// included. Console commands are short (`say` text, plugin
/// arguments); 64 KiB is far beyond any of them, and the cap is
/// what keeps a malfunctioning panel spewing bytes without a
/// newline from growing the line buffer until the process OOMs.
const MAX_SIMPLE_CONSOLE_LINE: usize = 64 * 1024;

/// Plain line console. Returns true when `stop` was requested,
/// false on EOF/read error (caller keeps the server running).
fn run_simple_console(handle: &ServerHandle, config: &Config) -> bool {
    let stdin = std::io::stdin();
    // Prompt only for a human at a terminal (Windows console,
    // TERM=dumb, console-tty=false): a pipe/panel must never
    // get `$ ` bytes in its log stream. Async log lines can
    // still print over this prompt (no line editor here); the
    // next prompt redraws after the command, and input itself
    // is never lost because the terminal echoes it.
    // Both ends: stdin TTY + stdout redirected to a log file
    // must not write `$ ` prompt bytes into that file (the
    // rustyline gate above already requires both; the plain
    // prompt leaked where the line editor did not).
    let prompt = stdin.is_terminal() && std::io::stdout().is_terminal();
    let mut reader = stdin.lock();
    run_simple_console_lines(
        &mut reader,
        || {
            if prompt {
                use std::io::Write as _;
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(b"$ ");
                let _ = out.flush();
            }
        },
        |line| execute(line, handle, config),
        || {
            console::log(
                Level::Warn,
                format!(
                    "console line longer than {} bytes discarded (not executed)",
                    MAX_SIMPLE_CONSOLE_LINE
                ),
            )
        },
    )
}

/// Line loop behind `run_simple_console`, split out so tests can
/// drive it over an in-memory reader. `execute_line` returns
/// false when the console should exit (`stop`); this returns
/// true then, false on EOF/read error. A line over
/// `MAX_SIMPLE_CONSOLE_LINE` is never executed — not even
/// truncated, since a truncated plugin command is a different
/// command — the rest of it is discarded up to its newline,
/// `on_oversized` fires once, and the next line runs normally.
fn run_simple_console_lines<R: BufRead>(
    reader: &mut R,
    mut on_prompt: impl FnMut(),
    mut execute_line: impl FnMut(&str) -> bool,
    mut on_oversized: impl FnMut(),
) -> bool {
    use std::io::Read as _;
    // Reused across lines: one allocation, bounded by the cap,
    // instead of a fresh Vec per command.
    let mut buf = Vec::new();
    let mut scratch = Vec::new();
    loop {
        on_prompt();
        buf.clear();
        // One byte past the cap, so an over-cap line is
        // distinguishable from one that ends exactly at it.
        match reader
            .by_ref()
            .take(MAX_SIMPLE_CONSOLE_LINE as u64 + 1)
            .read_until(b'\n', &mut buf)
        {
            Ok(0) => break, // EOF
            Ok(_) if buf.len() > MAX_SIMPLE_CONSOLE_LINE => {
                on_oversized();
                if buf.last() != Some(&b'\n') {
                    // Discard the remainder of the oversized
                    // line in bounded chunks; EOF or a read
                    // error inside it ends the console the
                    // same way as at a line boundary.
                    loop {
                        scratch.clear();
                        match reader
                            .by_ref()
                            .take(8192)
                            .read_until(b'\n', &mut scratch)
                        {
                            Ok(0) | Err(_) => return false,
                            Ok(_) if scratch.last() == Some(&b'\n') => break,
                            Ok(_) => {}
                        }
                    }
                }
            }
            Ok(_) => {
                // Lossy decode: one invalid UTF-8 byte from a panel
                // must not kill the console for the rest of the run
                // (BufRead::lines errors out and ends the loop).
                // A final line without a trailing newline still
                // executes before the EOF on the next read.
                let line = String::from_utf8_lossy(&buf);
                if !execute_line(&line) {
                    return true;
                }
            }
            Err(_) => break,
        }
    }
    false
}

/// Plugin ids from `plugins list` output, for `plugins info <Tab>`
/// completion. Line shape (plugins.rs): `  §a● <id> v<ver> [<kind>]
/// enabled` (§c failed, §7 other states) — stripping the `§` leaves
/// `a●` as the first token, so the id is the second. The "No plugins
/// loaded…" reply has no `§` lines and yields none. Parsed from the
/// same output the console command prints because ServerHandle has
/// no plugin-id API; if that format changes, completion silently
/// empties (the command itself keeps working) — the unit test pins
/// the shape this expects.
#[cfg(unix)]
fn plugin_ids_from_list(list_output: &str) -> Vec<String> {
    list_output
        .lines()
        .filter_map(|l| l.trim().strip_prefix('§'))
        .filter_map(|l| l.split_whitespace().nth(1).map(str::to_string))
        .collect()
}

/// Returns true when the console ended by a stop request
/// (`stop`, Ctrl-C, Ctrl-D); false when rustyline itself failed,
/// so the caller can fall back to the simple console.
#[cfg(unix)]
fn run_rustyline_console(handle: &ServerHandle, config: &Config) -> bool {
    let rl_config = rustyline::Config::builder()
        .completion_type(rustyline::CompletionType::List)
        .edit_mode(rustyline::EditMode::Emacs)
        .auto_add_history(true)
        .build();
    let mut rl = match rustyline::Editor::<VelorsCompleter, rustyline::history::DefaultHistory>::with_config(rl_config) {
        Ok(rl) => rl,
        Err(e) => {
            console::log(Level::Error, format!("rustyline init failed: {}", e));
            return false;
        }
    };
    // Plugin ids for `plugins info <Tab>` completion. Note this
    // blocks on the tick thread (15s timeout in server.rs) before
    // the first prompt if the tick is wedged; signals still work.
    let plugin_ids =
        plugin_ids_from_list(&handle.plugins_command(vec!["list".to_string()]));
    rl.set_helper(Some(VelorsCompleter {
        names: console::command_names(),
        plugin_ids,
    }));
    // Logs print above the live `$ ` prompt (Pumpkin ConsoleWriter).
    match rl.create_external_printer() {
        Ok(printer) => {
            let printer = std::sync::Mutex::new(printer);
            console::set_external_printer(Some(Box::new(move |line: String| {
                if let Ok(mut p) = printer.lock() {
                    let _ = rustyline::ExternalPrinter::print(&mut *p, format!("{}\n", line));
                }
            })));
        }
        Err(_) => {
            // Not fatal, but say so: without the printer, async log
            // lines print through the line being typed.
            console::log(
                Level::Warn,
                "console external printer unavailable; log lines may garble the prompt",
            );
        }
    }
    // History lives in the data directory, not the process cwd:
    // panels/systemd start the binary from arbitrary directories,
    // and `.velors_history` in cwd was both lost and polluting.
    let _ = std::fs::create_dir_all(&config.data_dir);
    let history_path = config.data_dir.join(".velors_history");
    let _ = rl.load_history(&history_path);
    let mut stopped = false;
    loop {
        match rl.readline("$ ") {
            Ok(line) => {
                if !execute(&line, handle, config) {
                    stopped = true;
                    break;
                }
                // Save per command, not only on console exit: a
                // SIGINT/SIGTERM shutdown exits from main while this
                // thread is blocked in readline, so the final save
                // below never runs on that path.
                let _ = rl.save_history(&history_path);
            }
            Err(rustyline::error::ReadlineError::Interrupted) => {
                // Ctrl-C: log + graceful stop (Pumpkin). A second
                // Ctrl-C now hits the terminal default and forces exit.
                console::log(Level::Info, "CTRL-C");
                execute("stop", handle, config);
                stopped = true;
                break;
            }
            Err(rustyline::error::ReadlineError::Eof) => {
                console::log(Level::Info, "CTRL-D");
                execute("stop", handle, config);
                stopped = true;
                break;
            }
            Err(e) => {
                console::log(Level::Error, format!("console error: {}", e));
                break;
            }
        }
    }
    console::set_external_printer(None);
    let _ = rl.save_history(&history_path);
    stopped
}

/// Counts observed while warming the startup catalogs, for the
/// one startup log line (numbers come from the catalogs
/// themselves, never hand-typed).
#[derive(Debug, PartialEq, Eq)]
struct WarmedCatalogs {
    blocks: usize,
    block_states: usize,
    items: usize,
    creative_entries: usize,
    recipes: usize,
    velors_recipes: usize,
    /// Measured `item_catalog_audit().entries` for the warmed
    /// Velors item catalog (never a hand-typed count).
    item_catalog_entries: usize,
    /// packets.rs caches the heavy-packet join sends, measured
    /// from the warmed caches themselves.
    creative_packet_bytes: usize,
    crafting_encoded: usize,
    crafting_skipped: usize,
    /// Decoded registry NBT blobs sent in the pre-spawn join
    /// burst (BiomeDefinitionList / AvailableActorIdentifiers),
    /// measured from the warmed `OnceLock` slices.
    biome_definition_bytes: usize,
    actor_identifier_bytes: usize,
}

/// Warm the named `OnceLock` catalogs below so their one-time
/// build lands at startup (inside the "Started server; took …"
/// window) instead of on the desktop join path — the
/// heavy-packet sequence (CreativeContent, CraftingData) must
/// not also pay catalog/packet construction. Read-only and
/// idempotent: each getter is `get_or_init`, so a second call
/// returns the same allocations and counts. Warmed: registry,
/// creative catalog + its first-index, recipes + Velors
/// recipes + their id index, the Velors item catalog
/// (`inventory::items::item_catalog()` + audit;
/// docs/ITEM_CATALOG_LOAD_SPEC.md §4), the packets.rs
/// creative-items / CreativeContent / CraftingData caches +
/// recipe-network index, and the registry biome-definition /
/// actor-identifier NBT blobs (base64 `OnceLock` decodes sent
/// pre-spawn on every join; the actor blob was already decoded
/// inside registry load, the biome blob was not — first join
/// paid it). AvailableCommands is NOT warmed: it has no cache
/// and its definition is player/plugin-dependent, rebuilt per
/// join in server.rs. NOT warmed (still lazy on first use):
/// biome params (worldgen, distinct from the biome-definition
/// NBT above), structure templates, villager trades,
/// worldgen/dimension/density caches and every other
/// `OnceLock` outside this list — the log line therefore names
/// only what was warmed. Owed elsewhere: the Android twin in
/// `src/lib.rs` lacks the packet-cache/NBT-blob warm, the two copies
/// are owed a dedup into one shared library function, and
/// direct `start_server` embedders get no warm.
fn warm_startup_catalogs() -> WarmedCatalogs {
    let reg = pocketrust::registry::registry();
    let creative = pocketrust::inventory::creative_catalog();
    // Velors item catalog + its audit share one OnceLock build;
    // calling both warms it and yields the measured entry count.
    let item_catalog = pocketrust::inventory::items::item_catalog();
    let item_catalog_audit =
        pocketrust::inventory::items::item_catalog_audit();
    debug_assert_eq!(
        item_catalog_audit.entries,
        item_catalog.items.len()
    );
    // Build the first-index OnceLock too: a lookup for a name
    // that is never in the menu still runs its `get_or_init`,
    // and gameplay's creative-rank lookup hits it on join.
    let _ = pocketrust::inventory::creative_catalog_index("");
    let recipes = pocketrust::crafting::recipes();
    let velors_recipes = pocketrust::crafting::velors_recipes();
    // Same for the Velors-recipe id index OnceLock.
    let _ = pocketrust::crafting::velors_recipe_by_id("");
    // Packet caches the heavy-packet join sequence sends
    // (server.rs: CreativeContent, then CraftingData): without
    // these the first join still built both packets (and the
    // creative stack templates) lazily, whatever the catalog
    // warm above had done. `crafting_data_stats` builds the
    // cached packet without cloning it; the creative packet
    // getter clones, so measure and drop the clone.
    let _ = pocketrust::packets::creative_items();
    let creative_packet_bytes =
        pocketrust::packets::creative_content_packet().len();
    let (crafting_encoded, crafting_skipped) =
        pocketrust::packets::crafting_data_stats();
    // Recipe-network index (craft_recipe id resolution).
    let _ = pocketrust::packets::recipe_by_network_id(1);
    // Pre-spawn join-burst NBT blobs: packets.rs copies these
    // decoded slices into BiomeDefinitionList /
    // AvailableActorIdentifiers on every join. Warming the
    // getters moves the one-time base64 decode to startup.
    let biome_definition_bytes =
        pocketrust::registry::biome_definitions_nbt().len();
    let actor_identifier_bytes =
        pocketrust::registry::actor_identifiers_nbt().len();
    WarmedCatalogs {
        blocks: reg.blocks.len(),
        block_states: reg.state_count,
        items: reg.items.len(),
        creative_entries: creative.len(),
        recipes: recipes.len(),
        velors_recipes: velors_recipes.len(),
        item_catalog_entries: item_catalog_audit.entries,
        creative_packet_bytes,
        crafting_encoded,
        crafting_skipped,
        biome_definition_bytes,
        actor_identifier_bytes,
    }
}

// First-run worldgenerator prompt (EXBY 2026-12-18): on a
// fresh `server.properties` (or one with no generator key
// yet) and an interactive stdin, the console asks exactly
// `config::WORLDGENERATOR_PROMPT` and nothing else before
// the banner/logs. `bedrock` = Bedrock Go world generation
// (the default), `java` = the Velors Rust generation
// (faster). The same line is the settings comment config.rs
// renders for the `worldgenerator` key, and the one saved
// with the choice when this prompt appends the key itself.
// Single source: the canonical line lives in config.rs as
// `config::WORLDGENERATOR_PROMPT`; the saved settings
// comment is this same line prefixed with `# ` at the
// write site, never a second copy.

/// Empty answer = the default (`bedrock`); anything that is
/// not one of the two names re-asks the same line (no extra
/// text), so a typo never silently picks an engine.
fn parse_worldgenerator_answer(answer: &str) -> Option<&'static str> {
    match answer.trim().to_ascii_lowercase().as_str() {
        "" | "bedrock" => Some("bedrock"),
        "java" => Some("java"),
        _ => None,
    }
}

/// Normalized generator key named by a properties line, if
/// any: the `worldgenerator` key itself plus every alias
/// config.rs folds onto it (`world-generator`,
/// `generation-engine`, `generation.engine`, and the
/// underscore spellings config's canonical_key rewrites).
/// Comment/blank lines name no key.
fn generator_key_name(line: &str) -> Option<String> {
    let line = line.trim().trim_start_matches('\u{feff}').trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
        return None;
    }
    let key = line
        .split(['=', ':', ' ', '\t'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-");
    matches!(
        key.as_str(),
        "worldgenerator"
            | "world-generator"
            | "generation-engine"
            | "generation.engine"
    )
    .then_some(key)
}

/// True when the properties text already carries a generator
/// choice: a generator key (any alias) set with `=` to a
/// value config.rs actually accepts. An existing install
/// that already chose an engine must not be re-asked into a
/// switch — but an empty/invalid value, or a malformed
/// `worldgenerator: java` line config.rs rejects, is no
/// choice at all, so the prompt still asks instead of
/// silently defaulting.
fn properties_has_generator_choice(text: &str) -> bool {
    text.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        // The key before `=` must be exactly a generator key
        // (config.rs canonical_key spelling: trim, BOM,
        // case, `_` -> `-`). Junk after the key
        // (`worldgenerator java=java`, `worldgenerator:=java`)
        // is an unknown property in config.rs and applies
        // nothing, so it is no choice: the looser
        // generator_key_name check used to count it, the
        // prompt never asked, and the run silently took the
        // bedrock default. generator_key_name stays loose
        // for save_worldgenerator_choice, which replaces
        // such a malformed line with the canonical key.
        let key = key
            .trim()
            .trim_start_matches('\u{feff}')
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-");
        matches!(
            key.as_str(),
            "worldgenerator"
                | "world-generator"
                | "generation-engine"
                | "generation.engine"
        ) && pocketrust::config::GenerationEngine::parse(value).is_some()
    })
}

/// True when the environment already carries a generator
/// choice config.rs will actually apply, mirroring its env
/// order: the legacy `GENERATION_ENGINE` group first, then
/// the canonical `WORLDGENERATOR` group; inside a group a
/// non-empty `VELORS_` value shadows the `POCKETRUST_` one
/// even when invalid (config never reads the shadowed
/// spelling), and an invalid value applies nothing and
/// leaves any earlier valid choice standing. So a lone
/// `VELORS_WORLDGENERATOR=banana` is no choice at all --
/// config only errors and defaults -- and the first-run
/// prompt must still ask instead of silently defaulting.
fn env_has_generator_choice<F>(lookup: F) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    let mut chosen = false;
    for names in [
        ["VELORS_GENERATION_ENGINE", "POCKETRUST_GENERATION_ENGINE"],
        ["VELORS_WORLDGENERATOR", "POCKETRUST_WORLDGENERATOR"],
    ] {
        if let Some(value) = names.iter().find_map(|name| {
            lookup(name).filter(|v| !v.trim().is_empty())
        }) {
            if pocketrust::config::GenerationEngine::parse(&value)
                .is_some()
            {
                chosen = true;
            }
        }
    }
    chosen
}

/// Whether the first-run question may be asked at all: an
/// interactive stdin the operator has not opted out of.
/// `console-enabled=false` / `console-tty=false` in a
/// pre-provisioned server.properties is exactly that opt-out
/// (panel templates ship it before first start, with no
/// generator key yet): asking anyway blocked startup on a
/// prompt the operator had disabled, until the panel killed
/// the process. A fresh install keeps the defaults (console
/// and tty on) and is still asked, as ordered.
fn worldgenerator_prompt_wanted(config: &Config, stdin_is_terminal: bool) -> bool {
    stdin_is_terminal && config.console_enabled && config.console_tty
}

/// Ask the first-run question when (and only when) stdin is a
/// terminal and no generator choice is saved yet. Returns the
/// chosen value; `None` = do not ask (non-interactive runs
/// take the `bedrock` default in server.rs without asking,
/// and a valid env override is already a choice).
fn prompt_worldgenerator_first_run(config: &Config) -> Option<&'static str> {
    use std::io::Write;
    if !worldgenerator_prompt_wanted(config, std::io::stdin().is_terminal()) {
        return None;
    }
    if env_has_generator_choice(|name| std::env::var(name).ok()) {
        return None;
    }
    match std::fs::read_to_string(config.properties_path()) {
        Ok(text) if properties_has_generator_choice(&text) => return None,
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // Unreadable file: Config::load already reports it;
        // do not prompt over a file we cannot save into.
        Err(_) => return None,
    }
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        print!("{} ", config::WORLDGENERATOR_PROMPT);
        let _ = std::io::stdout().flush();
        line.clear();
        match stdin.lock().read_line(&mut line) {
            // EOF (Ctrl-D): the default, like an empty answer.
            Ok(0) => return Some("bedrock"),
            Ok(_) => {
                if let Some(choice) = parse_worldgenerator_answer(&line) {
                    return Some(choice);
                }
                // Invalid answer: re-ask the exact same line,
                // no extra text.
            }
            Err(_) => return Some("bedrock"),
        }
    }
}

/// Persist the first-run choice in `server.properties`. A
/// missing file is created from the full rendered defaults
/// (so first run still gets the complete commented file,
/// exactly as `ensure_layout` would write it) with the
/// choice applied; an existing file only gains the key and
/// its explanation comment, nothing else is touched.
fn save_worldgenerator_choice(
    config: &Config,
    choice: &str,
) -> std::io::Result<()> {
    let path = config.properties_path();
    match std::fs::read_to_string(&path) {
        Ok(mut text) => {
            if text.lines().any(|l| generator_key_name(l).is_some()) {
                // A generator line already exists but held no
                // valid choice (that is why we asked): replace
                // it in place and drop any duplicates, instead
                // of appending a second key config.rs would
                // flag as a duplicate property.
                let mut out = String::new();
                let mut wrote_key = false;
                for line in text.lines() {
                    if generator_key_name(line).is_some() {
                        if !wrote_key {
                            out.push_str(&format!(
                                "worldgenerator={}\n",
                                choice
                            ));
                            wrote_key = true;
                        }
                    } else {
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                return std::fs::write(&path, out);
            }
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!(
                "\n# {}\nworldgenerator={}\n",
                config::WORLDGENERATOR_PROMPT, choice
            ));
            std::fs::write(&path, text)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(&config.data_dir)?;
            let rendered = config.render_properties();
            let mut out = String::new();
            let mut wrote_key = false;
            for line in rendered.lines() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("worldgenerator=") {
                    out.push_str(&format!("worldgenerator={}\n", choice));
                    wrote_key = true;
                } else if trimmed.starts_with("generation-engine=") {
                    // Keep the legacy key in agreement so the
                    // two spellings can never disagree.
                    let legacy = if choice == "bedrock" {
                        "bedrock-go"
                    } else {
                        "velors-rust"
                    };
                    out.push_str(&format!("generation-engine={}\n", legacy));
                } else {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            if !wrote_key {
                out.push_str(&format!(
                    "\n# {}\nworldgenerator={}\n",
                    config::WORLDGENERATOR_PROMPT, choice
                ));
            }
            std::fs::write(&path, out)
        }
        Err(e) => Err(e),
    }
}


/// Bounded drain of counted background cache writes. The
/// internal 10s limit of `wait_idle_or_report` only bounds its
/// condvar wait, not acquiring the state lock: called directly
/// on the failed-start path it was observed to hang the
/// process for minutes after `failed to start` (SIGTERM queued
/// by the watcher, console never started, panel/SSH operator
/// forced to SIGKILL). Run it on its own thread with a hard
/// recv bound, like the graceful-shutdown drain. Returns
/// `Some(left)` when writes were still in flight, `None` when
/// idle or when the drain itself did not answer (logged here).
fn bounded_background_drain() -> Option<usize> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("velors-background-drain".to_string())
        .spawn(move || {
            let left = velors_core::background_writes::wait_idle_or_report(
                std::time::Duration::from_secs(10),
            );
            let _ = tx.send(left);
        })
        .is_ok();
    if !spawned {
        console::log(
            Level::Warn,
            "background cache-write drain thread failed to start; exiting anyway",
        );
        return None;
    }
    match rx.recv_timeout(std::time::Duration::from_secs(12)) {
        Ok(left) => left,
        Err(_) => {
            console::log(
                Level::Warn,
                "Background cache-write drain did not answer within 12s; exiting anyway",
            );
            None
        }
    }
}

fn main() {
    // Meta flags / argv validation first: --help and --version
    // must not create a data directory, server.properties or a
    // world as a side effect, and unknown flags must not start
    // a server (config::parse_cli ignores them silently).
    // args_os, not args: std::env::args() panics on a non-UTF-8
    // argument (e.g. a data-dir path in a legacy encoding), and
    // Config::load re-reads argv the same way — reject cleanly
    // here, before either can panic.
    let argv: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(argv) => argv,
        Err(_) => {
            eprintln!(
                "velors: arguments must be valid UTF-8\n\n{}",
                usage()
            );
            std::process::exit(2);
        }
    };
    match cli_action(&argv) {
        CliAction::Run => {}
        CliAction::Help => {
            println!("{}", usage());
            return;
        }
        CliAction::Version => {
            println!(
                "{} {} (Minecraft Bedrock {}, Protocol {}, RakNet {})",
                SOFTWARE_DISPLAY_NAME,
                pocketrust::config::software_version_label(),
                MINECRAFT_VERSION,
                PROTOCOL_VERSION,
                RAKNET_PROTOCOL
            );
            return;
        }
        CliAction::Invalid(why) => {
            eprintln!("velors: {}\n\n{}", why, usage());
            std::process::exit(2);
        }
    }
    let started = std::time::Instant::now();
    let (mut config, mut config_errors) = Config::load(None);
    // First run (fresh server.properties / no generator key
    // yet, interactive stdin): ask the worldgenerator
    // question before the banner and every log line, so the
    // console shows exactly that one line and nothing else.
    // The choice is saved to server.properties and config is
    // reloaded so this very run uses it. Non-interactive
    // runs never ask; server.rs defaults them to bedrock.
    if let Some(choice) = prompt_worldgenerator_first_run(&config) {
        match save_worldgenerator_choice(&config, choice) {
            Ok(()) => {
                let (reloaded, errors) = Config::load(None);
                config = reloaded;
                config_errors = errors;
            }
            Err(e) => config_errors.push(format!(
                "cannot save worldgenerator={} to {}: {} \
                 (this run uses the bedrock default)",
                choice,
                config.properties_path().display(),
                e
            )),
        }
    }
    console::configure(&config);
    // Open logs/latest.log before the first log line so the file log
    // contains the startup log lines (Pumpkin); start_server
    // re-points it at the same path later (rotation happens once
    // per process). Banner/replies are not file-log events (see
    // header), so the file starts at the first console::log line.
    if config.log_to_file {
        let logs = config.data_dir.join("logs");
        match std::fs::create_dir_all(&logs) {
            Ok(()) => {
                pocketrust::server::set_log_file(Some(logs.join("latest.log")));
            }
            Err(e) => {
                // set_log_file itself is silent on open failure
                // (returns ()), so at least surface the directory
                // failure instead of losing the file log quietly.
                console::log(
                    Level::Warn,
                    format!(
                        "cannot create log directory {} ({}); file log disabled for this run",
                        logs.display(),
                        e
                    ),
                );
            }
        }
    }
    // Signal watcher before start_server, not after: a SIGINT/
    // SIGTERM during startup used to hit the default disposition
    // (immediate death, stale lock, no snapshot) because the
    // watcher was only spawned once the server was already up.
    // Now the first signal queues on the channel and main shuts
    // the just-started server down gracefully below; a second
    // signal still forces immediate exit.
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<&'static str>();
    spawn_signal_watcher(shutdown_tx.clone());
    // Branding above the first log line, gold like the startup
    // palette (Pumpkin itself has no banner). The banner art is
    // console::banner()'s (lib.rs); the lines below name this
    // binary, velors. Through console::reply, not println,
    // so it takes the same sink as every other console line
    // (desktop + plain buffer mirror; still not the file log).
    console::reply(paint(NamedColor::Gold, console::banner().trim_end()));
    for e in &config_errors {
        console::log(Level::Warn, e.clone());
    }
    console::log(
        Level::Info,
        format!(
            "Starting {} {} Minecraft Bedrock {} (Protocol {}, RakNet {})",
            paint(NamedColor::Gold, SOFTWARE_DISPLAY_NAME),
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
    // (No bare `WARN velors <version>` line: it duplicated the
    // Starting line above and read like a warning with no cause.)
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
    // Canonicalize needs the directory to exist; on a first run
    // with log-to-file=false nothing has created it yet at this
    // point, and a bare relative path in this line sends the
    // operator hunting from the wrong cwd — fall back to the
    // absolute (unresolved) path, never the relative one.
    let data_dir_display = std::fs::canonicalize(&config.data_dir)
        .or_else(|_| std::path::absolute(&config.data_dir))
        .unwrap_or_else(|_| config.data_dir.clone());
    console::log(
        Level::Info,
        format!(
            "Data directory: {} ({})",
            paint(NamedColor::Aqua, &data_dir_display.display().to_string()),
            config.data_dir_source
        ),
    );
    // Warm the named OnceLock catalogs + packet caches now
    // that config is loaded and consumed (console + file log
    // configured above, so this line lands in both) and before
    // start_server spawns the tick/join paths:
    // --help/--version returned earlier and never pay for
    // catalog construction. No config toggle gates this: the
    // catalogs are unconditional server data, and warming only
    // moves when their one-time build happens. (Android has
    // its own twin warm in lib.rs; see warm_startup_catalogs
    // for what is still owed there and for direct embedders.)
    let warm_started = std::time::Instant::now();
    let warmed = warm_startup_catalogs();
    // Debug, not Info: exact catalog counts are developer
    // detail; the operator-facing startup lines are Starting /
    // Registry / Started / Server is now running (issue #5
    // cleaner output). log-level=debug restores it everywhere.
    console::log(
        Level::Debug,
        format!(
            "Catalogs warmed in {}: {} creative entries, {} recipes ({} java, {} encodable / {} skipped in CraftingData), {} item-catalog entries, CreativeContent packet {} bytes, biome definitions {} bytes, actor identifiers {} bytes; desktop first join pays none of these builds (other lazy caches still build on first use)",
            paint(
                NamedColor::Gold,
                &format!("{}ms", warm_started.elapsed().as_millis())
            ),
            paint(NamedColor::DarkBlue, &warmed.creative_entries.to_string()),
            paint(NamedColor::DarkBlue, &warmed.recipes.to_string()),
            paint(NamedColor::DarkBlue, &warmed.velors_recipes.to_string()),
            paint(
                NamedColor::DarkBlue,
                &warmed.crafting_encoded.to_string()
            ),
            paint(
                NamedColor::DarkBlue,
                &warmed.crafting_skipped.to_string()
            ),
            paint(
                NamedColor::DarkBlue,
                &warmed.item_catalog_entries.to_string()
            ),
            paint(
                NamedColor::DarkBlue,
                &warmed.creative_packet_bytes.to_string()
            ),
            paint(
                NamedColor::DarkBlue,
                &warmed.biome_definition_bytes.to_string()
            ),
            paint(
                NamedColor::DarkBlue,
                &warmed.actor_identifier_bytes.to_string()
            ),
        ),
    );
    let handle = match pocketrust::start_server(config.clone()) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            console::log(
                Level::Error,
                format!("{} failed to start: {}", SOFTWARE_DISPLAY_NAME, e),
            );
            // A half-started server may already hold our instance
            // lock; it is released when this process exits, and the
            // leftover lock file is reused by the next start.
            // A half-started server may also have spawned counted
            // background cache writes (velors_core::
            // background_writes, e.g. via the Velors attach on the
            // tick thread); exiting now would abandon them
            // mid-write. Give them the same bounded chance to land
            // as the graceful shutdown path below.
            if let Some(left) = bounded_background_drain() {
                console::log(
                    Level::Warn,
                    format!(
                        "Exiting with {left} background cache write(s) still in flight; the next start may re-parse those tables"
                    ),
                );
            }
            std::process::exit(1);
        }
    };
    // Counts from the pre-start warm above (same OnceLock
    // registry the tick thread is now using), not a re-read.
    console::log(
        Level::Info,
        format!(
            "Registry: {} blocks, {} block states, {} items",
            paint(NamedColor::DarkBlue, &warmed.blocks.to_string()),
            paint(NamedColor::DarkBlue, &warmed.block_states.to_string()),
            paint(NamedColor::DarkBlue, &warmed.items.to_string()),
        ),
    );
    // Live config, not the startup snapshot: start_server took
    // ownership of its clone and resolve_world_seed may have
    // replaced the provisional random seed with the world's
    // persisted one, so `config.world_seed` here can name a seed
    // the world is not actually running (empty level-seed +
    // existing world). Same reason `list` reads max-players live.
    let live = handle.config();
    console::log(
        Level::Info,
        format!(
            "World seed {}, MOTD \"{}\" — offline mode. Add this server in Minecraft Bedrock: Play -> Servers -> Add Server. Type 'help' for console commands.",
            live.world_seed, live.motd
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
    // Name the bound IPv6 socket too when it came up (BDS
    // server-portv6): local_addr alone left operators guessing
    // whether the v6 bind succeeded or on which port.
    let v6 = match &handle.local_addr_v6 {
        Some(addr) => format!(
            ", {} {}",
            paint(NamedColor::Gold, "IPv6:"),
            paint(NamedColor::DarkBlue, &addr.to_string())
        ),
        None => String::new(),
    };
    console::log(
        Level::Info,
        format!(
            "Server is now running. Connect using port: {} {}{}",
            paint(NamedColor::Gold, "Bedrock Edition:"),
            paint(NamedColor::DarkBlue, &handle.local_addr.to_string()),
            v6,
        ),
    );
    // Console on its own thread (blocks on stdin); main waits for a
    // shutdown request from `stop`, console Ctrl-C, SIGINT or
    // SIGTERM (the watcher was spawned before start_server, so a
    // signal during startup is already queued here).
    {
        let console_handle = handle.clone();
        let console_config = config.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("velors-console".to_string())
            .spawn(move || run_console(console_handle, &console_config, shutdown_tx))
        {
            console::log(
                Level::Error,
                format!(
                    "console thread failed to start ({}); server keeps running, stop it with SIGINT/SIGTERM",
                    e
                ),
            );
        }
    }
    let reason = shutdown_rx.recv().unwrap_or("console closed");
    SHUTDOWN_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
    // Shutdown watchdog: the graceful path below is bounded
    // on paper (60s snapshot wait + 10s background-write
    // drain), yet a real `stop` was observed to leave the
    // process alive indefinitely after the shutdown snapshot
    // landed, forcing the operator to SIGTERM again. Whatever
    // lock that was, exit must not depend on it: if the
    // graceful path has not exited within its own bounds plus
    // slack, say so and exit anyway. The snapshot wait gets
    // its full 60s first, so this never truncates a save that
    // is still legitimately landing.
    std::thread::Builder::new()
        .name("velors-shutdown-watchdog".to_string())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(80));
            console::log(
                Level::Warn,
                "Shutdown did not finish within 80s; exiting anyway",
            );
            std::process::exit(0);
        })
        .ok();
    console::log(
        Level::Info,
        format!("Shutdown requested ({}); stopping gracefully...", reason),
    );
    // Live config: a /reload may have toggled save-on-shutdown
    // since startup. (data_dir is preserved across reload and
    // level-name is restart-only in config.rs, so the manifest
    // path cannot move under us today; reading it from the live
    // config keeps that true if those rules ever change.)
    let live = handle.config();
    let manifest = snapshot_manifest_path(&live);
    let manifest_before = manifest_stamp(&manifest);
    // Trigger: tick thread sees the stopping flag, writes the
    // shutdown snapshot (save-on-shutdown) and disconnects players.
    handle.shutdown();
    if live.save_on_shutdown {
        console::log(Level::Info, "Saving world snapshot before exit...");
        // 60s, not 10: a large world's snapshot can legitimately
        // take longer, and exiting mid-write discards it. A second
        // Ctrl-C/SIGTERM still forces immediate exit.
        let saved = wait_for_shutdown_snapshot(
            &manifest,
            manifest_before,
            std::time::Duration::from_secs(60),
        );
        console::log(
            Level::Info,
            format!(
                "Shutdown snapshot {} ({}); finishing exit",
                if saved { "observed" } else { "not observed" },
                manifest.display()
            ),
        );
        if saved {
            // Snapshot committed; give player disconnects a beat.
            std::thread::sleep(std::time::Duration::from_millis(200));
        } else {
            console::log(
                Level::Warn,
                "Shutdown snapshot not observed within 60s (snapshot may have failed — see log above); exiting anyway",
            );
        }
    } else {
        console::log(
            Level::Warn,
            "save-on-shutdown=false; exiting without a shutdown snapshot",
        );
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // Background cache-snapshot writes: bounded drain (see
    // bounded_background_drain; exit must not depend on that
    // lock, a `stop` was observed to hang here past every bound).
    if let Some(left) = bounded_background_drain() {
        console::log(
            Level::Warn,
            format!(
                "Exiting with {left} background cache write(s) still in flight; the next start may re-parse those tables"
            ),
        );
    }
    console::log(Level::Info, paint(NamedColor::Red, "The server has stopped."));
    // Exit explicitly instead of returning from main: the tick,
    // network, console and sidecar-reader threads are still
    // parked on channels/pipes, and a plain return was observed
    // to leave the process alive long after the shutdown
    // snapshot landed (operator had to SIGTERM again). The
    // snapshot and background writes above are already drained
    // or given up on, so nothing is truncated by exiting here.
    std::process::exit(0);
    // The instance lock file is deliberately not removed: unlinking
    // it while this process still holds the OS lock would let a new
    // instance create and lock a fresh file and take the data dir
    // while this process is still exiting. Process exit releases
    // the OS lock; the next start reuses the leftover file.
}

#[cfg(all(test, feature = "core-tests"))]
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
    fn worldgenerator_prompt_exact_line_and_answers() {
        // EXBY's exact first-run line, single-sourced from
        // config.rs (printed with one separator space so the
        // answer is typed after it); no space before the
        // colon, no extra text. The saved comment is the
        // same line behind `# `.
        let exact =
            "Select worldgenerator 'bedrock' or 'java'(faster): (default bedrock)";
        assert_eq!(config::WORLDGENERATOR_PROMPT, exact);
        assert_eq!(
            format!("# {}", config::WORLDGENERATOR_PROMPT),
            format!("# {}", exact)
        );
        assert_eq!(parse_worldgenerator_answer(""), Some("bedrock"));
        assert_eq!(parse_worldgenerator_answer("  \n"), Some("bedrock"));
        assert_eq!(parse_worldgenerator_answer("bedrock"), Some("bedrock"));
        assert_eq!(parse_worldgenerator_answer(" Java "), Some("java"));
        assert_eq!(parse_worldgenerator_answer("velors"), None);
        // Already-chosen installs are never re-asked; a
        // commented-out key is not a choice.
        assert!(properties_has_generator_choice("worldgenerator=java\n"));
        assert!(properties_has_generator_choice(
            "generation-engine=velors-rust\n"
        ));
        assert!(!properties_has_generator_choice(
            "#worldgenerator=java\nserver-port=19132\n"
        ));
        assert!(!properties_has_generator_choice("server-port=19132\n"));
        // Every alias config.rs folds onto the key counts as
        // a choice (re-asking would append a second key and
        // could flip a saved `java` back to the default).
        assert!(properties_has_generator_choice(
            "world-generator=java\n"
        ));
        assert!(properties_has_generator_choice(
            "world_generator=java\n"
        ));
        assert!(properties_has_generator_choice(
            "generation_engine=velors-rust\n"
        ));
        assert!(properties_has_generator_choice(
            "worldgenerator=bedrock-go\n"
        ));
        // Empty/invalid/malformed is no choice: still ask.
        assert!(!properties_has_generator_choice("worldgenerator=\n"));
        assert!(!properties_has_generator_choice(
            "worldgenerator=banana\n"
        ));
        assert!(!properties_has_generator_choice(
            "worldgenerator: java\n"
        ));
        assert!(!properties_has_generator_choice("worldgenerator\n"));
        // Junk after the key is an unknown property in
        // config.rs (applies nothing), so it must not
        // suppress the prompt into a silent default;
        // save_worldgenerator_choice replaces such a line.
        assert!(!properties_has_generator_choice(
            "worldgenerator java=java\n"
        ));
        assert!(!properties_has_generator_choice(
            "worldgenerator:=java\n"
        ));
        assert!(!properties_has_generator_choice(
            "worldgenerator\tjava=java\n"
        ));
        // Exact key with spacing/BOM is a real choice.
        assert!(properties_has_generator_choice(
            " worldgenerator = java \n"
        ));
        assert!(properties_has_generator_choice(
            "\u{feff}worldgenerator=java\n"
        ));
        // Env choice mirrors config.rs env order/shadowing:
        // an invalid value is no choice (prompt still asks),
        // a non-empty VELORS_ shadows POCKETRUST_ in its
        // group, empty means unset, and an earlier valid
        // legacy choice survives a later invalid canonical.
        let env = |pairs: &[(&str, &str)]| {
            env_has_generator_choice(|name| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            })
        };
        assert!(!env(&[]));
        assert!(!env(&[("VELORS_WORLDGENERATOR", "banana")]));
        assert!(env(&[("POCKETRUST_WORLDGENERATOR", "java")]));
        assert!(!env(&[
            ("VELORS_WORLDGENERATOR", "banana"),
            ("POCKETRUST_WORLDGENERATOR", "java"),
        ]));
        assert!(env(&[
            ("VELORS_WORLDGENERATOR", " "),
            ("POCKETRUST_WORLDGENERATOR", "java"),
        ]));
        assert!(env(&[
            ("VELORS_GENERATION_ENGINE", "velors-rust"),
            ("VELORS_WORLDGENERATOR", "banana"),
        ]));
    }

    #[test]
    fn worldgenerator_prompt_respects_console_opt_out() {
        // Fresh install (console + tty on, interactive stdin)
        // is asked; any opt-out means do not ask and take the
        // bedrock default instead of blocking startup.
        let mut config = Config::default();
        config.console_enabled = true;
        config.console_tty = true;
        assert!(worldgenerator_prompt_wanted(&config, true));
        assert!(!worldgenerator_prompt_wanted(&config, false));
        config.console_tty = false;
        assert!(!worldgenerator_prompt_wanted(&config, true));
        config.console_tty = true;
        config.console_enabled = false;
        assert!(!worldgenerator_prompt_wanted(&config, true));
    }

    #[test]
    fn cli_meta_flags_and_validation() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(cli_action(&v(&[])), CliAction::Run);
        assert_eq!(cli_action(&v(&["19133"])), CliAction::Run);
        assert_eq!(cli_action(&v(&["--port", "19133", "--nogui"])), CliAction::Run);
        assert_eq!(
            cli_action(&v(&["--data-dir=/srv/bh", "--port=19134"])),
            CliAction::Run
        );
        assert_eq!(cli_action(&v(&["--help"])), CliAction::Help);
        assert_eq!(cli_action(&v(&["-h"])), CliAction::Help);
        assert_eq!(cli_action(&v(&["--version"])), CliAction::Version);
        assert_eq!(cli_action(&v(&["-V"])), CliAction::Version);
        // A typo'd flag must error, not start a server.
        assert!(matches!(
            cli_action(&v(&["--prot", "19133"])),
            CliAction::Invalid(_)
        ));
        assert!(matches!(cli_action(&v(&["--port"])), CliAction::Invalid(_)));
        // Invalid ports must error here, not start on the default
        // port after a config warning (parse_cli only logs them).
        for bad in [
            vec!["--port", "banana"],
            vec!["--port", "--help"],
            vec!["--port=0"],
            vec!["--port=99999"],
            vec!["0"],
            vec!["19132", "19133"],
            vec!["19132", "--port", "19133"],
            vec!["--port", "19132", "--port=19133"],
            vec!["--data-dir="],
            vec!["--data-dir", "--nogui"],
            vec!["--data-dir", "-h"],
            vec!["--data-dir", "  "],
            vec!["--data-dir= "],
            // Space-padded paths: parse_cli would create the
            // space-padded directory verbatim, splitting the
            // world from the install (template-variable artifact).
            vec!["--data-dir", " /srv/bh"],
            vec!["--data-dir", "/srv/bh "],
            vec!["--data-dir= /srv/bh"],
            vec!["--data-dir=/srv/bh "],
            // Two data dirs: parse_cli would keep the last one
            // silently, loading the world from a directory the
            // operator may not be looking at.
            vec!["--data-dir", "/srv/a", "--data-dir", "/srv/b"],
            vec!["--data-dir=/srv/a", "--data-dir=/srv/b"],
            vec!["--data-dir", "/srv/a", "--data-dir=/srv/b"],
        ] {
            assert!(
                matches!(cli_action(&v(&bad)), CliAction::Invalid(_)),
                "{:?} must be invalid",
                bad
            );
        }
        // Meta flags after valid flags still answer (and main
        // returns on them before Config load / catalog warm);
        // first meta flag wins.
        assert_eq!(
            cli_action(&v(&["--port", "19133", "--help"])),
            CliAction::Help
        );
        assert_eq!(
            cli_action(&v(&["--nogui", "--version"])),
            CliAction::Version
        );
        assert_eq!(
            cli_action(&v(&["--version", "--help"])),
            CliAction::Version
        );
        // …but a meta flag does not launder invalid argv.
        for bad in [
            vec!["--help", "--prot", "19133"],
            vec!["--help", "--port"],
            vec!["--version", "banana"],
            vec!["--port", "banana", "--help"],
        ] {
            assert!(
                matches!(cli_action(&v(&bad)), CliAction::Invalid(_)),
                "{:?} must be invalid despite the meta flag",
                bad
            );
        }
        // `--data-dir=--nogui` stays a (weird) literal path.
        assert_eq!(cli_action(&v(&["--data-dir=--nogui"])), CliAction::Run);
        // Interior spaces are a real path, not padding.
        assert_eq!(
            cli_action(&v(&["--data-dir", "/srv/my dir"])),
            CliAction::Run
        );
        assert_eq!(
            cli_action(&v(&["--data-dir=/srv/my dir"])),
            CliAction::Run
        );
        assert!(usage().contains("velors"));
        assert!(usage().contains(SOFTWARE_DISPLAY_NAME));
    }

    #[test]
    fn console_line_parsing_is_case_insensitive() {
        assert_eq!(parse_console_line(""), None);
        assert_eq!(parse_console_line("  /  "), None);
        assert_eq!(
            parse_console_line("STOP"),
            Some(("stop".to_string(), ""))
        );
        assert_eq!(
            parse_console_line("/Say Hello World"),
            Some(("say".to_string(), "Hello World"))
        );
        assert_eq!(
            parse_console_line("  list  "),
            Some(("list".to_string(), ""))
        );
        // One slash is the prefix; two are not `stop`.
        assert_eq!(
            parse_console_line("//stop"),
            Some(("/stop".to_string(), ""))
        );
        assert_eq!(parse_console_line("/ stop"), None);
        // BOM from a Windows panel must not eat the first command.
        assert_eq!(
            parse_console_line("\u{feff}stop"),
            Some(("stop".to_string(), ""))
        );
        // …including when blanks precede the BOM: trim must run
        // before the BOM strip, or the BOM stays glued to the
        // command word and `stop` reads as unknown.
        assert_eq!(
            parse_console_line("  \u{feff}stop"),
            Some(("stop".to_string(), ""))
        );
        assert_eq!(
            parse_console_line("\u{feff} /Say Hi"),
            Some(("say".to_string(), "Hi"))
        );
    }

    #[test]
    fn help_topics_and_no_arg_commands() {
        assert_eq!(help_topic(""), None);
        assert_eq!(help_topic("STOP"), Some("stop".to_string()));
        assert_eq!(help_topic("/stop"), Some("stop".to_string()));
        assert_eq!(help_topic("?"), Some("help".to_string()));
        assert_eq!(help_topic("pl"), Some("plugins".to_string()));
        assert_eq!(help_topic("ver"), Some("version".to_string()));
        assert_eq!(help_topic("2"), Some("2".to_string()));
        // `help /` is no topic (general help), not the empty
        // string as an unknown topic; a BOM must not eat it.
        assert_eq!(help_topic("/"), None);
        assert_eq!(
            help_topic("\u{feff}stop"),
            Some("stop".to_string())
        );
        assert_eq!(no_arg_usage("list", ""), None);
        assert_eq!(no_arg_usage("list", "foo"), Some("Usage: /list"));
        assert_eq!(no_arg_usage("stop", "now"), Some("Usage: /stop"));
        assert_eq!(no_arg_usage("version", ""), None);
        assert_eq!(no_arg_usage("ver", "foo"), Some("Usage: /version"));
        assert_eq!(no_arg_usage("reload", "now"), Some("Usage: /reload"));
        assert_eq!(no_arg_usage("say", "hello"), None);
        assert_eq!(no_arg_usage("plugins", "list"), None);
    }

    #[test]
    fn simple_console_discards_oversized_lines_and_keeps_running() {
        // A panel spewing one endless line must not grow the
        // buffer without bound or kill the console: the line is
        // discarded whole (never executed truncated), the
        // warning fires once, and the next line still runs.
        let mut input = vec![b'a'; MAX_SIMPLE_CONSOLE_LINE + 100];
        input.extend_from_slice(b"\nlist\nstop\nlist\n");
        let mut reader = std::io::Cursor::new(input);
        let mut executed: Vec<String> = Vec::new();
        let mut oversized = 0;
        let stopped = run_simple_console_lines(
            &mut reader,
            || {},
            |line| {
                executed.push(line.trim().to_string());
                line.trim() != "stop"
            },
            || oversized += 1,
        );
        assert!(stopped, "stop after the oversized line still exits");
        assert_eq!(executed, vec!["list", "stop"]);
        assert_eq!(oversized, 1);

        // Oversized line running into EOF (no newline at all):
        // discarded once, console ends as EOF, nothing executes.
        let mut reader =
            std::io::Cursor::new(vec![b'b'; MAX_SIMPLE_CONSOLE_LINE + 1]);
        let mut executed = 0;
        let mut oversized = 0;
        let stopped = run_simple_console_lines(
            &mut reader,
            || {},
            |_| {
                executed += 1;
                true
            },
            || oversized += 1,
        );
        assert!(!stopped);
        assert_eq!(executed, 0);
        assert_eq!(oversized, 1);

        // Boundary and legacy behavior stay: a line exactly at
        // the cap executes, a final line without a trailing
        // newline executes, and invalid UTF-8 is lossy-decoded
        // instead of ending the console.
        let mut input = vec![b'c'; MAX_SIMPLE_CONSOLE_LINE - 1];
        input.push(b'\n');
        input.extend_from_slice(b"say \xffhi");
        let mut reader = std::io::Cursor::new(input);
        let mut lengths: Vec<usize> = Vec::new();
        let mut oversized = 0;
        let stopped = run_simple_console_lines(
            &mut reader,
            || {},
            |line| {
                lengths.push(line.trim().len());
                true
            },
            || oversized += 1,
        );
        assert!(!stopped);
        assert_eq!(lengths.len(), 2);
        assert_eq!(lengths[0], MAX_SIMPLE_CONSOLE_LINE - 1);
        assert_eq!(oversized, 0);
    }

    #[cfg(unix)]
    #[test]
    fn plugin_ids_parse_list_output() {
        // Exact line shape from plugins.rs plugins_command("list").
        let out = "Plugins (3):\n  §a● alpha v1.0.0 [native] enabled\n  \
                   §c● beta v0.2 [wasm] failed\n  §7● gamma v2 [native] disabled";
        assert_eq!(plugin_ids_from_list(out), vec!["alpha", "beta", "gamma"]);
        assert!(plugin_ids_from_list(
            "No plugins loaded (plugins/ is empty or plugins-enabled=false). See docs/PLUGINS.md."
        )
        .is_empty());
        assert!(plugin_ids_from_list("").is_empty());
    }

    #[test]
    fn wait_observes_manifest_content_change() {
        // Generation bump with (potentially) unchanged mtime on a
        // coarse-granularity filesystem must still count as saved.
        let manifest = temp_manifest("content");
        std::fs::write(&manifest, "generation=1\n").unwrap();
        let before = manifest_stamp(&manifest);
        std::fs::write(&manifest, "generation=2\n").unwrap();
        assert!(wait_for_shutdown_snapshot(
            &manifest,
            before,
            std::time::Duration::from_secs(5)
        ));
        let _ = std::fs::remove_file(&manifest);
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

    #[test]
    fn warm_startup_catalogs_is_idempotent_and_nonempty() {
        // Warming is get_or_init on shared OnceLocks: a second
        // call must observe the same catalogs (same counts, same
        // allocations), never a rebuild with different contents.
        let first = warm_startup_catalogs();
        let second = warm_startup_catalogs();
        assert_eq!(first, second);
        assert!(first.blocks > 0 && first.block_states > 0 && first.items > 0);
        assert!(first.creative_entries > 0);
        assert!(first.recipes > 0 && first.velors_recipes > 0);
        // Velors item catalog: measured audit count, matching
        // the warmed catalog's own entry map (no typed count).
        assert!(first.item_catalog_entries > 0);
        assert_eq!(
            first.item_catalog_entries,
            pocketrust::inventory::items::item_catalog_audit().entries
        );
        assert_eq!(
            first.item_catalog_entries,
            pocketrust::inventory::items::item_catalog().items.len()
        );
        // Packet caches warmed too, with measured counts:
        // every recipe is either encoded or counted skipped.
        assert!(first.creative_packet_bytes > 0);
        assert_eq!(
            first.crafting_encoded + first.crafting_skipped,
            first.recipes
        );
        assert_eq!(
            (first.crafting_encoded, first.crafting_skipped),
            pocketrust::packets::crafting_data_stats()
        );
        // Velors recipes are parallel to Bedrock recipes
        // (crafting.rs: same index = same recipe).
        assert_eq!(first.recipes, first.velors_recipes);
        assert!(std::ptr::eq(
            pocketrust::registry::registry(),
            pocketrust::registry::registry()
        ));
        assert!(std::ptr::eq(
            pocketrust::inventory::creative_catalog(),
            pocketrust::inventory::creative_catalog()
        ));
        assert!(std::ptr::eq(
            pocketrust::inventory::items::item_catalog(),
            pocketrust::inventory::items::item_catalog()
        ));
        assert!(std::ptr::eq(
            pocketrust::inventory::items::item_catalog_audit(),
            pocketrust::inventory::items::item_catalog_audit()
        ));
        // Pre-spawn NBT blobs: measured, nonempty, and the same
        // decoded allocation on every call (warmed OnceLocks).
        assert!(first.biome_definition_bytes > 0);
        assert!(first.actor_identifier_bytes > 0);
        assert_eq!(
            first.biome_definition_bytes,
            pocketrust::registry::biome_definitions_nbt().len()
        );
        assert_eq!(
            first.actor_identifier_bytes,
            pocketrust::registry::actor_identifiers_nbt().len()
        );
        assert_eq!(
            pocketrust::registry::biome_definitions_nbt().as_ptr(),
            pocketrust::registry::biome_definitions_nbt().as_ptr()
        );
        assert_eq!(
            pocketrust::registry::actor_identifiers_nbt().as_ptr(),
            pocketrust::registry::actor_identifiers_nbt().as_ptr()
        );
    }

    #[test]
    fn help_version_and_invalid_exit_before_config_and_warm() {
        // Structural no-warm guard: --help/--version (and invalid
        // argv) must return/exit in main before Config::load and
        // before warm_startup_catalogs, and the warm must run
        // before start_server. cli_action tests alone cannot pin
        // that ordering, so assert it on this file's own main().
        let src = include_str!("main.rs");
        let main_start = src.find("fn main() {").expect("main fn");
        let tests_start = src[main_start..]
            .find("#[cfg(test)]")
            .map(|i| main_start + i)
            .expect("tests after main");
        let main_src = &src[main_start..tests_start];
        let pos = |needle: &str| {
            main_src
                .find(needle)
                .unwrap_or_else(|| panic!("{needle} not in main()"))
        };
        let config = pos("Config::load(None)");
        let warm = pos("let warmed = warm_startup_catalogs();");
        let start = pos("pocketrust::start_server(config.clone())");
        for arm in [
            "CliAction::Help =>",
            "CliAction::Version =>",
            "CliAction::Invalid(why) =>",
        ] {
            assert!(
                pos(arm) < config && pos(arm) < warm,
                "{arm} must exit before config load and catalog warm"
            );
        }
        assert!(config < warm, "warm runs after config is loaded");
        assert!(warm < start, "warm runs before start_server");
        // Exactly one warm call site in main: a second, earlier
        // one (e.g. above the meta-flag match) would break the
        // no-warm guarantee without tripping the checks above.
        assert_eq!(main_src.matches("warm_startup_catalogs()").count(), 1);
        // The seed/MOTD startup line reads the live config:
        // start_server's clone is where resolve_world_seed lands,
        // so the startup snapshot can name the wrong seed.
        assert!(
            !main_src.contains("config.world_seed, config.motd"),
            "seed/MOTD log must not use the pre-start config snapshot"
        );
        assert!(main_src.contains("live.world_seed, live.motd"));
    }
}
