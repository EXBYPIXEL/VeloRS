//! velors — fast multithreaded Minecraft Bedrock 1.21.50
//! (protocol 766) server in Rust.
//!
//! The library crate is still named `pocketrust` internally (see the
//! note in Cargo.toml); everything user-visible is `velors`.

pub mod animations;
pub mod biome_params;
pub mod block_tick;
pub mod codec;
pub mod density;
pub mod commands;
pub mod config;
pub mod containers;
pub mod crafting;
pub mod dimensions;
pub mod entities;
pub mod features;
pub mod inventory;
pub mod jigsaw;
pub mod packets;
pub mod perf;
pub mod player;
pub mod plugins;
pub mod raknet;
pub mod redstone;
pub mod registry;
pub mod server;
pub mod structures;
pub mod terrain_splines;
pub mod vanilla_noise;
pub mod worldgen;

pub use server::{run_server, start_server, ServerHandle};

// ---------------------------------------------------------------------------
// Console / logging (Pumpkin replication, docs/CONSOLE_SPEC.md)
//
// Default line, byte-for-byte Pumpkin's tracing-subscriber shape:
//   \x1b[2m15:40:30\x1b[0m \x1b[32m INFO\x1b[0m message
// i.e. dim HH:MM:SS, right-aligned width-5 non-bold coloured level,
// then the message (message-internal colour via console::paint /
// NamedColor). Thread name / ThreadId / target are opt-in
// (log-threads / log-thread-ids / log-target), exactly like Pumpkin's
// [logging] defaults. Desktop output goes through rustyline's
// ExternalPrinter while the `$ ` prompt is live (logs above prompt);
// the Android in-app log mirrors the same format as plain text and
// logs/latest.log gets `[LEVEL] message` with ANSI stripped.
//
// ---------------------------------------------------------------------------

pub mod console {
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Level {
        Trace,
        Debug,
        Info,
        Warn,
        Error,
    }

    impl Level {
        pub fn as_str(self) -> &'static str {
            match self {
                Level::Trace => "TRACE",
                Level::Debug => "DEBUG",
                Level::Info => "INFO",
                Level::Warn => "WARN",
                Level::Error => "ERROR",
            }
        }
        /// Pumpkin/tracing-subscriber FmtLevel colours: plain, NOT bold.
        fn ansi(self) -> &'static str {
            match self {
                Level::Trace => "\x1b[35m",
                Level::Debug => "\x1b[34m",
                Level::Info => "\x1b[32m",
                Level::Warn => "\x1b[33m",
                Level::Error => "\x1b[31m",
            }
        }
        fn rank(self) -> u8 {
            self as u8
        }
    }

    /// Minecraft NamedColor -> ANSI, exactly Pumpkin's
    /// `to_pretty_console()` table (pumpkin-util text/color.rs).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum NamedColor {
        Black,
        DarkBlue,
        DarkGreen,
        DarkAqua,
        DarkRed,
        DarkPurple,
        Gold,
        Gray,
        DarkGray,
        Blue,
        Green,
        Aqua,
        Red,
        LightPurple,
        Yellow,
        White,
    }

    impl NamedColor {
        pub fn ansi(self) -> &'static str {
            match self {
                NamedColor::Black => "\x1b[30m",
                NamedColor::DarkBlue => "\x1b[34m",
                NamedColor::DarkGreen => "\x1b[32m",
                NamedColor::DarkAqua => "\x1b[36m",
                NamedColor::DarkRed => "\x1b[31m",
                NamedColor::DarkPurple => "\x1b[35m",
                NamedColor::Gold => "\x1b[33m",
                NamedColor::Gray | NamedColor::DarkGray => "\x1b[90m",
                NamedColor::Blue => "\x1b[94m",
                NamedColor::Green => "\x1b[92m",
                NamedColor::Aqua => "\x1b[96m",
                NamedColor::Red => "\x1b[91m",
                NamedColor::LightPurple => "\x1b[95m",
                NamedColor::Yellow => "\x1b[93m",
                NamedColor::White => "\x1b[37m",
            }
        }
    }

    /// Colourise `text` for the desktop console; no-op when colour is
    /// off (pipe / NO_COLOR / log-color=false). The plain Android/file
    /// copies strip ANSI again, so painted text is safe to log.
    pub fn paint(color: NamedColor, text: &str) -> String {
        paint_c(color, text, color_stdout())
    }

    pub fn paint_c(color: NamedColor, text: &str, on: bool) -> String {
        if on {
            format!("{}{}\x1b[0m", color.ansi(), text)
        } else {
            text.to_string()
        }
    }

    pub fn paint_bold_c(color: NamedColor, text: &str, on: bool) -> String {
        if on {
            // NamedColor ansi is "\x1b[<n>m"; bold variant "\x1b[1;<n>m".
            let code = &color.ansi()[2..color.ansi().len() - 1];
            format!("\x1b[1;{}m{}\x1b[0m", code, text)
        } else {
            text.to_string()
        }
    }

    /// OSC 8 hyperlink (Pumpkin `version` links), TTY+colour only.
    pub fn link_c(url: &str, text: &str, color: NamedColor, on: bool) -> String {
        if on {
            format!(
                "\x1b]8;;{}\x1b\\\x1b[1;4;{}m{}\x1b[0m\x1b]8;;\x1b\\",
                url,
                &color.ansi()[2..color.ansi().len() - 1],
                text
            )
        } else {
            text.to_string()
        }
    }

    /// Strip ANSI CSI + OSC sequences (file log / Android plain text).
    pub fn strip_ansi(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\x1b' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // OSC ... terminated by BEL or ST (ESC \).
                    let mut prev = '\0';
                    for c in chars.by_ref() {
                        if c == '\x07' || (prev == '\x1b' && c == '\\') {
                            break;
                        }
                        prev = c;
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// File-log sanitisation: a message cannot forge a new log record.
    fn sanitize_file(s: &str) -> String {
        strip_ansi(s)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    }

    // -- settings (server.properties log-* / console-*, live via /reload)
    static MIN_LEVEL: AtomicU8 = AtomicU8::new(2); // info; 5 = off
    static CFG_COLOR: AtomicBool = AtomicBool::new(true);
    static CFG_TIMESTAMP: AtomicBool = AtomicBool::new(true);
    static CFG_TS_FORMAT: AtomicU8 = AtomicU8::new(0); // 0 time, 1 datetime, 2 none
    static CFG_THREADS: AtomicBool = AtomicBool::new(false);
    static CFG_THREAD_IDS: AtomicBool = AtomicBool::new(false);
    static CFG_TARGET: AtomicBool = AtomicBool::new(false);
    static WIDEST_THREAD: AtomicUsize = AtomicUsize::new(0);

    fn level_rank_of(name: &str) -> Option<u8> {
        // Accept a bare level or EnvFilter-ish "debug,velors=trace" /
        // "velors=debug": first recognisable level token wins.
        for part in name.split(',') {
            let tok = part.trim().rsplit('=').next().unwrap_or("").trim();
            let r = match tok.to_ascii_lowercase().as_str() {
                "trace" => Some(0),
                "debug" => Some(1),
                "info" => Some(2),
                "warn" | "warning" => Some(3),
                "error" => Some(4),
                "off" => Some(5),
                _ => None,
            };
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// log-level property: trace|debug|info|warn|error|off.
    /// `VELORS_LOG` / `RUST_LOG` env overrides it (Pumpkin parity).
    pub fn set_log_level(name: &str) {
        let env = std::env::var("VELORS_LOG")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("RUST_LOG").ok().filter(|v| !v.trim().is_empty()));
        let rank = env
            .as_deref()
            .and_then(level_rank_of)
            .or_else(|| level_rank_of(name))
            .unwrap_or(2);
        MIN_LEVEL.store(rank, Ordering::Relaxed);
    }

    pub fn level_enabled(level: Level) -> bool {
        level.rank() >= MIN_LEVEL.load(Ordering::Relaxed)
    }

    /// Apply the log-*/console-* config keys (startup + /reload).
    pub fn configure(config: &crate::config::Config) {
        set_log_level(&config.log_level);
        CFG_COLOR.store(config.log_color, Ordering::Relaxed);
        CFG_TIMESTAMP.store(config.log_timestamp, Ordering::Relaxed);
        CFG_TS_FORMAT.store(
            match config.log_timestamp_format.to_ascii_lowercase().as_str() {
                "datetime" | "full" | "date" => 1,
                "none" | "off" => 2,
                _ => 0,
            },
            Ordering::Relaxed,
        );
        CFG_THREADS.store(config.log_threads, Ordering::Relaxed);
        CFG_THREAD_IDS.store(config.log_thread_ids, Ordering::Relaxed);
        CFG_TARGET.store(config.log_target, Ordering::Relaxed);
    }

    /// True when stdout is a TTY and colour was not disabled
    /// (`NO_COLOR` / `VELORS_NO_COLOR` / log-color=false).
    pub fn color_stdout() -> bool {
        use std::io::IsTerminal;
        CFG_COLOR.load(Ordering::Relaxed)
            && std::io::stdout().is_terminal()
            && std::env::var_os("NO_COLOR").is_none()
            && std::env::var_os("VELORS_NO_COLOR").is_none()
    }

    // -- external printer (rustyline): logs print ABOVE the live prompt --
    type Printer = Box<dyn Fn(String) + Send + Sync>;
    static PRINTER: OnceLock<Mutex<Option<Printer>>> = OnceLock::new();

    fn printer_cell() -> &'static Mutex<Option<Printer>> {
        PRINTER.get_or_init(|| Mutex::new(None))
    }

    /// Register rustyline's ExternalPrinter (desktop console, main.rs).
    /// The closure receives one full line WITHOUT trailing newline.
    pub fn set_external_printer(printer: Option<Printer>) {
        if let Ok(mut guard) = printer_cell().lock() {
            *guard = printer;
        }
    }

    /// Print one (possibly multi-line) desktop line, above the prompt
    /// when the rustyline console is active, else plain println.
    pub fn print_desktop(line: &str) {
        if let Ok(guard) = printer_cell().lock() {
            if let Some(p) = guard.as_ref() {
                p(line.to_string());
                return;
            }
        }
        println!("{}", line);
    }

    // -- commands ---------------------------------------------------------

    /// Console commands executed locally: (name, description, usage).
    pub const CONSOLE_COMMANDS: &[(&str, &str, &str)] = &[
        ("help", "Show console help (also: ?)", "/help [page|command]"),
        ("plugins", "List/manage plugins", "/plugins [list|info|enable|disable|reload] [id]"),
        ("list", "List online players (count)", "/list"),
        ("say", "Broadcast a message as [Server]", "/say <message>"),
        ("version", "Show velors / Minecraft / protocol version", "/version"),
        ("reload", "Re-read server.properties and apply live", "/reload"),
        ("stop", "Stop the server gracefully", "/stop"),
    ];

    /// All names offered by tab-completion / hints: console commands plus
    /// every in-game command name and alias from the command registry.
    pub fn command_names() -> Vec<String> {
        let mut names: Vec<String> =
            CONSOLE_COMMANDS.iter().map(|(n, _, _)| n.to_string()).collect();
        names.push("?".to_string());
        for def in crate::commands::COMMAND_DEFS {
            names.push(def.0.to_string());
            names.extend(def.3.iter().map(|a| a.to_string()));
        }
        names.sort();
        names.dedup();
        names
    }

    fn usage_of(def: &crate::commands::StaticCommandDef) -> String {
        // First overload, Pumpkin usage shape: /gamemode <gameMode> [player]
        let mut s = format!("/{}", def.0);
        if let Some(ov) = def.4.first() {
            for (pname, _, optional) in ov.iter() {
                if *optional {
                    s.push_str(&format!(" [{}]", pname));
                } else {
                    s.push_str(&format!(" <{}>", pname));
                }
            }
        }
        s
    }

    /// (name, description, usage) for `help`: console commands first,
    /// then in-game commands (console wins on name clashes).
    pub fn help_entries() -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = CONSOLE_COMMANDS
            .iter()
            .map(|(n, d, u)| (n.to_string(), d.to_string(), u.to_string()))
            .collect();
        for def in crate::commands::COMMAND_DEFS {
            if out.iter().any(|(n, _, _)| n == def.0) {
                continue;
            }
            out.push((def.0.to_string(), def.1.to_string(), usage_of(def)));
        }
        out
    }

    pub const HELP_PER_PAGE: usize = 7;

    /// Pumpkin `help` rendering: 7/page, 52-wide rules, gold/yellow/white.
    /// `arg`: None = page 1, Some("2") = page, Some("gamemode") = command.
    pub fn render_help(arg: Option<&str>, color: bool) -> String {
        let entries = help_entries();
        if let Some(a) = arg.map(str::trim).filter(|a| !a.is_empty()) {
            if let Ok(page) = a.parse::<usize>() {
                return render_help_page(&entries, page.max(1), color);
            }
            let name = a.trim_start_matches('/');
            if let Some((n, d, u)) = entries.iter().find(|(n, _, _)| n == name) {
                let header_text = format!(" Help - /{} ", n);
                let dashes = 52usize.saturating_sub(header_text.len()) / 2;
                let mut out = format!(
                    "{} {}{} {}\n",
                    paint_c(NamedColor::Yellow, &"-".repeat(dashes), color),
                    header_text,
                    "",
                    paint_c(NamedColor::Yellow, &"-".repeat(dashes), color),
                );
                out.push_str(&format!(
                    "{}{}\n",
                    paint_c(NamedColor::Aqua, "Command: ", color),
                    paint_bold_c(NamedColor::Gold, &format!("/{}", n), color)
                ));
                out.push_str(&format!(
                    "{}{}\n",
                    paint_c(NamedColor::Aqua, "Description: ", color),
                    paint_c(NamedColor::White, d, color)
                ));
                out.push_str(&format!(
                    "{}{}\n",
                    paint_c(NamedColor::Aqua, "Usage: ", color),
                    paint_c(NamedColor::White, u, color)
                ));
                out.push_str(&paint_c(NamedColor::Yellow, &"-".repeat(52), color));
                return out;
            }
            return paint_c(
                NamedColor::Red,
                &format!("No help for '{}'. Type 'help' for the command list.", name),
                color,
            );
        }
        render_help_page(&entries, 1, color)
    }

    fn render_help_page(entries: &[(String, String, String)], page: usize, color: bool) -> String {
        let total_pages = entries.len().div_ceil(HELP_PER_PAGE).max(1);
        let page = page.min(total_pages);
        let header_text = format!(" Help - Page {}/{} ", page, total_pages);
        // Pumpkin: dashes = (52 - (header_len + 3)) / 2  (3 = one arrow)
        let dashes = 52usize.saturating_sub(header_text.len() + 3) / 2;
        let rule = |text: &str| -> String {
            let la = if page > 1 {
                paint_c(NamedColor::Aqua, "<<<", color)
            } else {
                paint_c(NamedColor::Gray, "<<<", color)
            };
            let ra = if page < total_pages {
                paint_c(NamedColor::Aqua, ">>>", color)
            } else {
                paint_c(NamedColor::Gray, ">>>", color)
            };
            format!(
                "{} {}{}{} {}",
                paint_c(NamedColor::Yellow, &"-".repeat(dashes), color),
                la,
                text,
                ra,
                paint_c(NamedColor::Yellow, &"-".repeat(dashes), color),
            )
        };
        let mut out = rule(&header_text);
        out.push('\n');
        let start = (page - 1) * HELP_PER_PAGE;
        for (name, desc, usage) in &entries[start..(start + HELP_PER_PAGE).min(entries.len())] {
            out.push_str(&format!(
                "{}{}{}\n{}{}\n",
                paint_c(NamedColor::Gold, &format!("/{}", name), color),
                paint_c(NamedColor::Yellow, " - ", color),
                paint_c(NamedColor::White, desc, color),
                paint_c(NamedColor::Yellow, "    Usage: ", color),
                paint_c(NamedColor::White, usage, color),
            ));
        }
        out.push_str(&rule(&format!(" Page {}/{} ", page, total_pages)));
        out
    }

    /// Tab-completion candidates for the word at `pos` in `line`.
    /// Returns (word_start, candidates). Completes the command name
    /// (optional leading `/`), then arguments: `help` pages/commands,
    /// `plugins` subcommands (+ ids via `plugin_ids`), and in-game
    /// command enum arguments from COMMAND_DEFS/COMMAND_ENUMS.
    pub fn complete_candidates(line: &str, pos: usize, plugin_ids: &[String]) -> (usize, Vec<String>) {
        let upto = &line[..pos.min(line.len())];
        let word_start = upto.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
        let prefix = &upto[word_start..];
        if word_start == 0 {
            let p = prefix.trim_start_matches('/');
            let slash = prefix.len() - p.len();
            let cands = command_names()
                .into_iter()
                .filter(|n| n.starts_with(p))
                .collect();
            return (slash, cands);
        }
        let mut parts = upto[..word_start].split_whitespace();
        let cmd = parts.next().unwrap_or("").trim_start_matches('/');
        let arg_idx = parts.count(); // 0 = first argument
        let mut pool: Vec<String> = Vec::new();
        match cmd {
            "help" | "?" if arg_idx == 0 => {
                let pages = help_entries().len().div_ceil(HELP_PER_PAGE);
                pool.extend((1..=pages).map(|p| p.to_string()));
                pool.extend(command_names());
            }
            "plugins" | "pl" if arg_idx == 0 => {
                pool.extend(
                    ["list", "info", "enable", "disable", "reload"]
                        .iter()
                        .map(|s| s.to_string()),
                );
            }
            "plugins" | "pl" if arg_idx == 1 => {
                pool.extend(plugin_ids.iter().cloned());
            }
            _ => {
                // In-game command: enum values for this argument position
                // across all overloads (Pumpkin dispatcher parity).
                if let Some(def) = crate::commands::COMMAND_DEFS
                    .iter()
                    .find(|d| d.0 == cmd || d.3.contains(&cmd))
                {
                    for ov in def.4 {
                        if let Some((_, kind, _)) = ov.get(arg_idx) {
                            if let crate::commands::ParamKind::Enum(e) = kind {
                                if let Some((_, values)) = crate::commands::COMMAND_ENUMS
                                    .iter()
                                    .find(|(n, _)| n == e)
                                {
                                    pool.extend(values.iter().map(|v| v.to_string()));
                                }
                            }
                        }
                    }
                }
            }
        }
        pool.sort();
        pool.dedup();
        (
            word_start,
            pool.into_iter().filter(|n| n.starts_with(prefix)).collect(),
        )
    }

    pub fn banner() -> String {
        format!(
            "\n           _                \n __   _____| | ___  _ __ ___ \n \\ \\ / / _ \\ |/ _ \\| '__/ __|\n  \\ V /  __/ | (_) | |  \\__ \\\n   \\_/ \\___|_|\\___/|_|  |___/\n  velors {} — Minecraft Bedrock {} (protocol {}, RakNet {})\n  https://velors.ir\n",
            crate::config::SOFTWARE_VERSION,
            crate::config::MINECRAFT_VERSION,
            crate::config::PROTOCOL_VERSION,
            crate::config::RAKNET_PROTOCOL,
        )
    }

    // -- local time ------------------------------------------------------
    // No chrono/time dependency: UTC epoch + local offset. Offset sources,
    // in order: explicit offset pushed from Android (Java TimeZone via
    // JNI), then the system TZif file ($TZ / /etc/localtime) on desktop,
    // then UTC.

    static EXPLICIT_OFFSET_SECS: AtomicI64 = AtomicI64::new(0);
    static EXPLICIT_OFFSET_SET: AtomicBool = AtomicBool::new(false);

    /// Called from Android with `TimeZone.getDefault().getOffset(now)`
    /// converted to minutes, so in-app log timestamps are local time.
    pub fn set_utc_offset_minutes(minutes: i32) {
        EXPLICIT_OFFSET_SECS.store(i64::from(minutes) * 60, Ordering::SeqCst);
        EXPLICIT_OFFSET_SET.store(true, Ordering::SeqCst);
    }

    fn local_offset_secs(now_epoch: i64) -> i64 {
        if EXPLICIT_OFFSET_SET.load(Ordering::SeqCst) {
            return EXPLICIT_OFFSET_SECS.load(Ordering::SeqCst);
        }
        static CACHED: OnceLock<Option<i64>> = OnceLock::new();
        // Offset is resolved once per process; a DST transition mid-run
        // would need a restart to be reflected (documented limitation).
        (*CACHED.get_or_init(|| tzif_offset(now_epoch))).unwrap_or(0)
    }

    fn tzif_offset(now_epoch: i64) -> Option<i64> {
        let path = match std::env::var("TZ") {
            Ok(tz) if !tz.trim().is_empty() => {
                let tz = tz.trim().trim_start_matches(':');
                if tz.starts_with('/') {
                    tz.to_string()
                } else {
                    format!("/usr/share/zoneinfo/{}", tz)
                }
            }
            _ => "/etc/localtime".to_string(),
        };
        let data = std::fs::read(path).ok()?;
        parse_tzif(&data, now_epoch)
    }

    fn be_u32(d: &[u8], off: usize) -> Option<u32> {
        Some(u32::from_be_bytes(d.get(off..off + 4)?.try_into().ok()?))
    }
    fn be_i64(d: &[u8], off: usize) -> Option<i64> {
        Some(i64::from_be_bytes(d.get(off..off + 8)?.try_into().ok()?))
    }
    fn be_i32(d: &[u8], off: usize) -> Option<i32> {
        Some(i32::from_be_bytes(d.get(off..off + 4)?.try_into().ok()?))
    }

    /// Minimal TZif (v1/v2/v3) reader: UTC offset in effect at `now`.
    fn parse_tzif(d: &[u8], now: i64) -> Option<i64> {
        if d.get(0..4)? != b"TZif" {
            return None;
        }
        let version = *d.get(4)?;
        let counts = |base: usize| -> Option<[usize; 6]> {
            let mut c = [0usize; 6];
            for (i, slot) in c.iter_mut().enumerate() {
                *slot = be_u32(d, base + 20 + i * 4)? as usize;
            }
            Some(c)
        };
        let block_len = |c: &[usize; 6], time_size: usize| -> usize {
            c[3] * time_size
                + c[3]
                + c[4] * 6
                + c[5]
                + c[2] * (time_size + 4)
                + c[1]
                + c[0]
        };
        let (mut base, mut time_size) = (44usize, 4usize);
        let mut c = counts(0)?;
        if version >= b'2' {
            base = 44 + block_len(&c, 4) + 44;
            c = counts(base - 44)?;
            time_size = 8;
        }
        let (timecnt, typecnt) = (c[3], c[4]);
        if typecnt == 0 {
            return None;
        }
        let idx_base = base + timecnt * time_size;
        let ttinfo_base = idx_base + timecnt;
        let offset_of = |type_idx: usize| -> Option<i64> {
            let rec = ttinfo_base + type_idx.min(typecnt - 1) * 6;
            Some(i64::from(be_i32(d, rec)?))
        };
        let mut chosen: Option<usize> = None;
        for i in 0..timecnt {
            let t = if time_size == 8 {
                be_i64(d, base + i * 8)?
            } else {
                i64::from(be_i32(d, base + i * 4)?)
            };
            if t <= now {
                chosen = Some(*d.get(idx_base + i)? as usize);
            } else {
                break;
            }
        }
        if let Some(idx) = chosen {
            return offset_of(idx);
        }
        for i in 0..typecnt {
            let is_dst = *d.get(ttinfo_base + i * 6 + 4)?;
            if is_dst == 0 {
                return offset_of(i);
            }
        }
        offset_of(0)
    }

    fn epoch_now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    /// (YYYY-MM-DD, HH:MM:SS) local for an epoch second.
    fn local_parts(epoch_utc: i64) -> (String, String) {
        let local = epoch_utc + local_offset_secs(epoch_utc);
        let days = local.div_euclid(86_400);
        let secs = local.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        (
            format!("{:04}-{:02}-{:02}", y, m, d),
            format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60),
        )
    }

    /// `YYYY-MM-DD HH:MM:SS` in local time.
    pub fn now_string() -> String {
        let (date, time) = local_parts(epoch_now());
        format!("{} {}", date, time)
    }

    /// `HH:MM:SS` in local time (Pumpkin default timestamp).
    pub fn now_time_string() -> String {
        local_parts(epoch_now()).1
    }

    pub fn today_string() -> String {
        local_parts(epoch_now()).0
    }

    fn yesterday_string() -> String {
        local_parts(epoch_now() - 86_400).0
    }

    /// Howard Hinnant's civil-from-days algorithm.
    fn civil_from_days(z: i64) -> (i64, u32, u32) {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    // -- formatting ------------------------------------------------------

    /// (thread name, `ThreadId(xx)`) for the calling thread.
    pub fn current_thread_label() -> (String, String) {
        let cur = std::thread::current();
        let name = cur.name().unwrap_or("unnamed").to_string();
        (name, thread_id_label())
    }

    fn thread_id_label() -> String {
        let dbg = format!("{:?}", std::thread::current().id());
        let num: String = dbg.chars().filter(|c| c.is_ascii_digit()).collect();
        match num.parse::<u64>() {
            Ok(n) => format!("ThreadId({:02})", n),
            Err(_) => dbg,
        }
    }

    /// Pure formatter (golden-testable). Pumpkin default shape:
    /// `\x1b[2mHH:MM:SS\x1b[0m \x1b[32m INFO\x1b[0m message`
    /// Optional segments (threads/thread_ids/target) sit between the
    /// level and the message, in that order; thread names right-align
    /// to `widest_thread`, target is dim with a dim colon.
    #[allow(clippy::too_many_arguments)]
    pub fn format_with(
        level: Level,
        timestamp: Option<&str>,
        thread_name: &str,
        thread_id: &str,
        module: &str,
        msg: &str,
        color: bool,
        show_threads: bool,
        show_thread_ids: bool,
        show_target: bool,
        widest_thread: usize,
    ) -> String {
        let mut out = String::new();
        if let Some(ts) = timestamp {
            if color {
                out.push_str(&format!("\x1b[2m{}\x1b[0m ", ts));
            } else {
                out.push_str(ts);
                out.push(' ');
            }
        }
        if color {
            out.push_str(&format!("{}{:>5}\x1b[0m", level.ansi(), level.as_str()));
        } else {
            out.push_str(&format!("{:>5}", level.as_str()));
        }
        if show_threads {
            out.push_str(&format!(" {:>width$}", thread_name, width = widest_thread.max(thread_name.len())));
        }
        if show_thread_ids {
            out.push(' ');
            out.push_str(thread_id);
        }
        if show_target {
            if color {
                out.push_str(&format!(" \x1b[2m{}\x1b[0m\x1b[2m:\x1b[0m", module));
            } else {
                out.push_str(&format!(" {}:", module));
            }
        }
        out.push(' ');
        out.push_str(msg);
        out
    }

    fn timestamp_for_now() -> Option<String> {
        if !CFG_TIMESTAMP.load(Ordering::Relaxed) || CFG_TS_FORMAT.load(Ordering::Relaxed) == 2 {
            return None;
        }
        Some(if CFG_TS_FORMAT.load(Ordering::Relaxed) == 1 {
            now_string()
        } else {
            now_time_string()
        })
    }

    pub fn format_event(
        level: Level,
        thread_name: &str,
        thread_id: &str,
        module: &str,
        msg: &str,
        color: bool,
    ) -> String {
        let widest = WIDEST_THREAD.fetch_max(thread_name.len(), Ordering::Relaxed)
            .max(thread_name.len());
        format_with(
            level,
            timestamp_for_now().as_deref(),
            thread_name,
            thread_id,
            module,
            msg,
            color,
            CFG_THREADS.load(Ordering::Relaxed),
            CFG_THREAD_IDS.load(Ordering::Relaxed),
            CFG_TARGET.load(Ordering::Relaxed),
            widest,
        )
    }

    /// Infer (level, module) from a raw server log line such as
    /// `[chat] <Steve> hi`, `[!] bad packet`, `[+] Steve spawned`.
    pub fn classify(raw: &str) -> (Level, &'static str) {
        let lower = raw.to_ascii_lowercase();
        if raw.starts_with("[!]") || lower.contains("panic") || lower.contains("failed") {
            return (Level::Error, "velors::server");
        }
        if lower.contains("warn") || lower.contains("bad ") || lower.contains("unparsed") {
            return (Level::Warn, "velors::server");
        }
        if raw.starts_with("[chat]") {
            return (Level::Info, "velors::chat");
        }
        if raw.starts_with("[+]") || raw.starts_with("[-]") {
            return (Level::Info, "velors::player");
        }
        if raw.starts_with("[save]") {
            return (Level::Info, "velors::world");
        }
        (Level::Info, "velors::server")
    }

    fn already_formatted(line: &str) -> bool {
        let b = line.as_bytes();
        // New: "HH:MM:SS  INFO ..." / "HH:MM:SS ERROR ..."
        let time_prefixed = b.len() > 14
            && b.get(2) == Some(&b':')
            && b.get(5) == Some(&b':')
            && b.get(8) == Some(&b' ')
            && [" INFO", " WARN", "ERROR", "DEBUG", "TRACE"]
                .iter()
                .any(|l| line[9..].starts_with(l));
        // Legacy full-date prefix.
        let date_prefixed = b.len() > 20
            && b.get(4) == Some(&b'-')
            && b.get(7) == Some(&b'-')
            && b.get(13) == Some(&b':')
            && b.get(16) == Some(&b':');
        time_prefixed || date_prefixed
    }

    /// Re-format one raw buffered line (Android drain path). Android
    /// mirrors the desktop format as plain text: `HH:MM:SS  INFO msg`
    /// (no ANSI; thread/target only if enabled in config).
    pub fn format_buffered_line(raw: &str) -> String {
        if already_formatted(raw) || raw.trim().is_empty() {
            return strip_ansi(raw);
        }
        let (level, module) = classify(raw);
        format_event(level, "velors-server", "ThreadId(--)", module, raw, false)
    }

    // -- file log rotation (Pumpkin: gzip latest.log on startup) ---------
    static LOG_ROTATED: AtomicBool = AtomicBool::new(false);
    static LOG_DAY: OnceLock<Mutex<String>> = OnceLock::new();
    static LOG_PATH: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();

    /// Rotate an existing non-empty latest.log to
    /// `logs/YYYY-MM-DD-N.log.gz` (yesterday, first free N, max 1000),
    /// gzip best compression. Returns the archive path if rotated.
    pub fn rotate_latest_log(path: &std::path::Path) -> Option<std::path::PathBuf> {
        rotate_latest_log_dated(path, &yesterday_string())
    }

    pub fn rotate_latest_log_dated(
        path: &std::path::Path,
        date: &str,
    ) -> Option<std::path::PathBuf> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        let dir = path.parent()?;
        let mut n = 1usize;
        let archive = loop {
            if n > 1000 {
                return None;
            }
            let cand = dir.join(format!("{}-{}.log.gz", date, n));
            if !cand.exists() {
                break cand;
            }
            n += 1;
        };
        let data = std::fs::read(path).ok()?;
        let out = std::fs::File::create(&archive).ok()?;
        let mut enc = flate2::write::GzEncoder::new(out, flate2::Compression::best());
        use std::io::Write;
        enc.write_all(&data).ok()?;
        enc.finish().ok()?;
        std::fs::write(path, b"").ok()?;
        Some(archive)
    }

    /// Called by server::set_log_file (minimal hook): remember the path
    /// and rotate the previous run's latest.log once per process.
    pub fn prepare_log_file(path: &std::path::Path) {
        if let Ok(mut guard) = LOG_PATH.get_or_init(|| Mutex::new(None)).lock() {
            *guard = Some(path.to_path_buf());
        }
        if let Ok(mut guard) = LOG_DAY.get_or_init(|| Mutex::new(today_string())).lock() {
            *guard = today_string();
        }
        if !LOG_ROTATED.swap(true, Ordering::SeqCst) {
            let _ = rotate_latest_log(path);
        }
    }

    fn maybe_rotate_day_change() {
        let today = today_string();
        let day_cell = LOG_DAY.get_or_init(|| Mutex::new(today.clone()));
        let changed = match day_cell.lock() {
            Ok(mut guard) if *guard != today => {
                *guard = today;
                true
            }
            _ => false,
        };
        if changed {
            if let Ok(guard) = LOG_PATH.get_or_init(|| Mutex::new(None)).lock() {
                if let Some(path) = guard.clone() {
                    drop(guard);
                    LOG_ROTATED.store(false, Ordering::SeqCst);
                    crate::server::set_log_file(Some(path));
                }
            }
        }
    }

    /// Log one event: coloured desktop line (above the prompt when the
    /// rustyline console is active), plain mirror for the Android
    /// in-app log, `[LEVEL] msg` for logs/latest.log.
    #[track_caller]
    pub fn log(level: Level, msg: impl Into<String>) {
        if !level_enabled(level) {
            return;
        }
        maybe_rotate_day_change();
        let msg = msg.into();
        if already_formatted(&msg) {
            let plain = strip_ansi(&msg);
            crate::server::log_sink(msg, plain.clone(), plain);
            return;
        }
        let (thread_name, thread_id) = current_thread_label();
        let module = module_from_file(std::panic::Location::caller().file());
        let desktop = format_event(
            level,
            &thread_name,
            &thread_id,
            &module,
            &msg,
            color_stdout(),
        );
        let plain_msg = strip_ansi(&msg);
        let plain = format_event(
            level,
            &thread_name,
            &thread_id,
            &module,
            &plain_msg,
            false,
        );
        let file = format!("[{}] {}", level.as_str(), sanitize_file(&msg));
        crate::server::log_sink(desktop, plain, file);
    }

    /// Command reply: NO timestamp/level prefix (Pumpkin rule). Desktop
    /// (above prompt) + plain Android mirror; not a file-log event.
    pub fn reply(text: impl Into<String>) {
        let text = text.into();
        let plain = strip_ansi(&text);
        crate::server::log_sink(text, plain, String::new());
    }

    fn module_from_file(file: &str) -> String {
        let stem = file
            .trim_start_matches("src/")
            .trim_end_matches(".rs")
            .replace('/', "::");
        match stem.as_str() {
            "lib" => "velors".to_string(),
            other => format!("velors::{}", other),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn civil_dates() {
            assert_eq!(civil_from_days(0), (1970, 1, 1));
            assert_eq!(civil_from_days(20_000), (2024, 10, 4));
        }

        #[test]
        fn classify_levels() {
            assert_eq!(classify("[!] boom").0, Level::Error);
            assert_eq!(classify("[chat] <a> hi").1, "velors::chat");
            assert_eq!(classify("Listening on UDP 0.0.0.0:19132").0, Level::Info);
        }

        #[test]
        fn pumpkin_golden_line() {
            // Byte-for-byte Pumpkin shape (CONSOLE_SPEC §1.1).
            let out = format_with(
                Level::Info, Some("15:40:30"), "main", "ThreadId(01)",
                "velors::server", "Starting velors", true, false, false, false, 4,
            );
            assert_eq!(out, "\x1b[2m15:40:30\x1b[0m \x1b[32m INFO\x1b[0m Starting velors");
            let warn = format_with(
                Level::Warn, Some("15:40:30"), "main", "ThreadId(01)",
                "velors::server", "careful", true, false, false, false, 4,
            );
            assert_eq!(warn, "\x1b[2m15:40:30\x1b[0m \x1b[33m WARN\x1b[0m careful");
            let plain = format_with(
                Level::Error, Some("15:40:30"), "main", "ThreadId(01)",
                "velors::server", "boom", false, false, false, false, 4,
            );
            assert_eq!(plain, "15:40:30 ERROR boom");
        }

        #[test]
        fn optional_segments_order_and_alignment() {
            let out = format_with(
                Level::Debug, Some("15:42:11"), "main", "ThreadId(01)",
                "velors::server", "hi", true, true, true, true, 15,
            );
            assert_eq!(
                out,
                "\x1b[2m15:42:11\x1b[0m \x1b[34mDEBUG\x1b[0m            main ThreadId(01) \x1b[2mvelors::server\x1b[0m\x1b[2m:\x1b[0m hi"
            );
        }

        #[test]
        fn paint_and_strip() {
            assert_eq!(paint_c(NamedColor::Gold, "velors", true), "\x1b[33mvelors\x1b[0m");
            assert_eq!(paint_c(NamedColor::Green, "0.5.1", true), "\x1b[92m0.5.1\x1b[0m");
            assert_eq!(paint_c(NamedColor::Gold, "velors", false), "velors");
            let linked = link_c("https://velors.ir", "[Website]", NamedColor::Blue, true);
            assert!(linked.contains("\x1b]8;;https://velors.ir\x1b\\"));
            assert_eq!(strip_ansi(&linked), "[Website]");
            assert_eq!(strip_ansi("\x1b[2m15:40:30\x1b[0m \x1b[32m INFO\x1b[0m hi"), "15:40:30  INFO hi");
        }

        #[test]
        fn level_filter_ranking() {
            assert_eq!(level_rank_of("debug"), Some(1));
            assert_eq!(level_rank_of("off"), Some(5));
            assert_eq!(level_rank_of("velors=trace"), Some(0));
            assert_eq!(level_rank_of("nonsense"), None);
        }

        #[test]
        fn buffered_line_mirrors_desktop_plain() {
            let out = format_buffered_line("[+] Steve spawned");
            assert!(out.contains(" INFO [+] Steve spawned"), "{}", out);
            assert!(!out.contains('\x1b'));
            assert_eq!(format_buffered_line(&out), out);
        }

        #[test]
        fn help_paging_and_arrows() {
            let p1 = render_help(None, false);
            assert!(p1.contains("Help - Page 1/"), "{}", p1);
            assert!(p1.contains("/help - Show console help"));
            assert!(p1.contains("    Usage: /help [page|command]"));
            // 7 commands on page 1.
            assert_eq!(p1.matches("    Usage:").count(), HELP_PER_PAGE);
            let total = help_entries().len().div_ceil(HELP_PER_PAGE);
            let last = render_help(Some(&total.to_string()), false);
            assert!(last.contains(&format!("Page {}/{}", total, total)));
            // Colour: page-1 left arrow grey(90), right arrow aqua(96).
            let c1 = render_help(None, true);
            assert!(c1.contains("\x1b[90m<<<\x1b[0m"), "{:?}", &c1[..120]);
            assert!(c1.contains("\x1b[96m>>>\x1b[0m"));
            assert!(c1.contains("\x1b[93m"));
            assert!(c1.contains("\x1b[33m/help\x1b[0m"));
            // Single command block.
            let one = render_help(Some("gamemode"), false);
            assert!(one.contains("Command: /gamemode"), "{}", one);
            assert!(one.contains("Usage: /gamemode <gameMode> [player]"), "{}", one);
        }

        #[test]
        fn completion_names_and_args() {
            let (start, cands) = complete_candidates("he", 2, &[]);
            assert_eq!(start, 0);
            assert!(cands.iter().any(|c| c == "help"));
            let (start, cands) = complete_candidates("/he", 3, &[]);
            assert_eq!(start, 1);
            assert!(cands.iter().any(|c| c == "help"));
            // Empty line + Tab lists commands.
            let (_, cands) = complete_candidates("", 0, &[]);
            assert!(cands.len() > 80);
            // Argument completion: gamemode enum, plugins subcommand, help.
            let (_, cands) = complete_candidates("gamemode cr", 11, &[]);
            assert_eq!(cands, vec!["creative".to_string()]);
            let (_, cands) = complete_candidates("plugins re", 10, &[]);
            assert_eq!(cands, vec!["reload".to_string()]);
            let ids = vec!["my-plugin".to_string()];
            let (_, cands) = complete_candidates("plugins info my", 15, &ids);
            assert_eq!(cands, ids);
            let (_, cands) = complete_candidates("help ga", 7, &[]);
            assert!(cands.iter().any(|c| c == "gamemode"));
        }

        #[test]
        fn command_names_include_console_and_game() {
            let names = command_names();
            assert!(names.iter().any(|n| n == "stop"));
            assert!(names.iter().any(|n| n == "gamemode"));
        }

        #[test]
        fn file_rotation_gzips_and_truncates() {
            let dir = std::env::temp_dir().join(format!("velors-logrot-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let latest = dir.join("latest.log");
            std::fs::write(&latest, "[INFO] hello\n").unwrap();
            let archive = rotate_latest_log_dated(&latest, "2026-12-13").unwrap();
            assert_eq!(archive.file_name().unwrap(), "2026-12-13-1.log.gz");
            assert_eq!(std::fs::metadata(&latest).unwrap().len(), 0);
            let gz = std::fs::read(&archive).unwrap();
            let mut dec = flate2::read::GzDecoder::new(&gz[..]);
            let mut text = String::new();
            use std::io::Read;
            dec.read_to_string(&mut text).unwrap();
            assert_eq!(text, "[INFO] hello\n");
            // Empty latest.log does not rotate again.
            assert!(rotate_latest_log_dated(&latest, "2026-12-13").is_none());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Formatted log line (timestamp, level, calling thread, module) into
/// the shared stdout/Android buffer. Drop-in replacement for the old
/// raw re-export; level is inferred from the message prefix.
#[track_caller]
pub fn log_line(msg: impl Into<String>) {
    let msg = msg.into();
    let (level, _) = console::classify(&msg);
    console::log(level, msg);
}

/// Drain the log buffer, re-formatting raw server lines with
/// timestamp/level/module/thread label for the Android in-app log.
pub fn drain_log() -> String {
    let raw = server::drain_log();
    if raw.is_empty() {
        return raw;
    }
    raw.lines()
        .map(console::format_buffered_line)
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// JNI entry points (Android): raw JNI types, no jni crate.
// Java side: com.pocketrust.server.MainActivity
//   native String nativeStart(int port);
//   native String nativeStop();
//   native String nativeLog();
//   native void   nativeSetUtcOffset(int minutes);
// The package id com.pocketrust.server is kept stable across the velors
// rebrand so the APK installs as an update over the previous version;
// only the visible label/texts changed to velors.
// ---------------------------------------------------------------------------

#[cfg(target_os = "android")]
mod jni_android {
    use std::ffi::{c_char, c_void, CString};
    use std::sync::{Mutex, OnceLock};
    static HANDLE: OnceLock<Mutex<Option<crate::ServerHandle>>> = OnceLock::new();
    fn handle() -> &'static Mutex<Option<crate::ServerHandle>> { HANDLE.get_or_init(|| Mutex::new(None)) }

    pub type JNIEnv = c_void;
    pub type JObject = *mut c_void;
    pub type JString = *mut c_void;
    pub type JInt = i32;

    // JNI function table index: NewStringUTF = 167 (jni.h).
    const IDX_NEW_STRING_UTF: usize = 167;

    unsafe fn new_string_utf(env: *mut JNIEnv, s: &str) -> JString {
        if env.is_null() {
            return std::ptr::null_mut();
        }
        let table = *(env as *const *const *const c_void);
        let f = *table.add(IDX_NEW_STRING_UTF);
        let new_string: unsafe extern "C" fn(*mut JNIEnv, *const c_char) -> JString =
            std::mem::transmute(f);
        let c = CString::new(s).unwrap_or_else(|_| CString::new("").unwrap());
        new_string(env, c.as_ptr())
    }

    /// Java passes its local UTC offset so log timestamps are local time.
    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeSetUtcOffset(
        _env: *mut JNIEnv,
        _this: JObject,
        minutes: JInt,
    ) {
        crate::console::set_utc_offset_minutes(minutes);
    }

    static DATA_DIR: OnceLock<Mutex<Option<std::path::PathBuf>>> =
        OnceLock::new();
    fn data_dir() -> &'static Mutex<Option<std::path::PathBuf>> {
        DATA_DIR.get_or_init(|| Mutex::new(None))
    }

    // JNI table indices: GetStringUTFChars = 169, Release = 170.
    unsafe fn read_jstring(env: *mut JNIEnv, s: JString) -> Option<String> {
        if env.is_null() || s.is_null() {
            return None;
        }
        let table = *(env as *const *const *const c_void);
        let get: unsafe extern "C" fn(
            *mut JNIEnv, JString, *mut u8) -> *const c_char =
            std::mem::transmute(*table.add(169));
        let release: unsafe extern "C" fn(
            *mut JNIEnv, JString, *const c_char) =
            std::mem::transmute(*table.add(170));
        let ptr = get(env, s, std::ptr::null_mut());
        if ptr.is_null() {
            return None;
        }
        let text = std::ffi::CStr::from_ptr(ptr)
            .to_string_lossy().into_owned();
        release(env, s, ptr);
        Some(text)
    }

    /// Java passes getFilesDir() so server.properties, worlds/,
    /// plugins/ etc. live in app-private storage.
    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeSetDataDir(
        env: *mut JNIEnv,
        _this: JObject,
        path: JString,
    ) {
        if let Some(text) = unsafe { read_jstring(env, path) } {
            if !text.trim().is_empty() {
                *data_dir().lock().unwrap() =
                    Some(std::path::PathBuf::from(text));
            }
        }
    }

    /// Start the server; returns a status line. Panics are caught.
    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeStart(
        env: *mut JNIEnv,
        _this: JObject,
        port: JInt,
    ) -> JString {
        let port = if (1..=65535).contains(&port) { port as u16 } else { 19132 };
        let result = std::panic::catch_unwind(move || {
            let mut guard = handle().lock().unwrap();
            if guard.is_some() {
                return "سرور velors از قبل در حال اجراست".to_string();
            }
            let hint = data_dir().lock().unwrap().clone();
            let (mut config, errors) =
                crate::config::Config::load(hint);
            for e in &errors {
                crate::log_line(format!("[config] {}", e));
            }
            config.port = port;
            crate::console::configure(&config);
            if config.log_to_file {
                let logs = config.data_dir.join("logs");
                let _ = std::fs::create_dir_all(&logs);
                crate::server::set_log_file(Some(logs.join("latest.log")));
            }
            match crate::start_server(config) {
                Ok(h) => {
                    let addr = h.local_addr;
                    *guard = Some(h);
                    for line in crate::console::banner().lines() {
                        if !line.trim().is_empty() {
                            crate::log_line(line.to_string());
                        }
                    }
                    crate::log_line(format!(
                        "Starting velors {} Minecraft Bedrock {} (Protocol {}, RakNet {})",
                        crate::config::SOFTWARE_VERSION,
                        crate::config::MINECRAFT_VERSION,
                        crate::config::PROTOCOL_VERSION,
                        crate::config::RAKNET_PROTOCOL
                    ));
                    crate::log_line("Website: https://velors.ir");
                    crate::log_line(format!(
                        "Server is now running. Connect using port: Bedrock Edition: {}",
                        addr
                    ));
                    format!("✅ سرور velors شروع شد — پورت {}", port)
                }
                Err(e) => format!("❌ خطای شروع سرور velors: {}", e),
            }
        });
        let msg = result.unwrap_or_else(|_| "❌ خطای داخلی هنگام شروع سرور velors (panic)".to_string());
        unsafe { new_string_utf(env, &msg) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeStop(
        env: *mut JNIEnv,
        _this: JObject,
    ) -> JString {
        let result = std::panic::catch_unwind(|| {
            let mut guard = handle().lock().unwrap();
            match guard.take() {
                Some(h) => { h.shutdown(); crate::log_line("The server has stopped. — سرور متوقف شد"); "⏹ سرور velors متوقف شد".to_string() }
                None => "سرور velors در حال اجرا نیست".to_string(),
            }
        });
        let msg = result.unwrap_or_else(|_| "❌ خطای داخلی هنگام توقف velors".to_string());
        unsafe { new_string_utf(env, &msg) }
    }

    /// Drain the global log buffer for the Android UI. Lines mirror
    /// the desktop console format as plain text (see `drain_log`).
    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeLog(
        env: *mut JNIEnv,
        _this: JObject,
    ) -> JString {
        let log = crate::drain_log();
        unsafe { new_string_utf(env, &log) }
    }
}

#[cfg(target_os = "android")]
pub use jni_android::*;

/// Non-Android stubs so the symbols exist for linking/tests.
#[cfg(not(target_os = "android"))]
mod jni_stubs {
    use std::ffi::c_void;
    pub type JNIEnv = c_void;
    pub type JObject = *mut c_void;
    pub type JString = *mut c_void;
    pub type JInt = i32;

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeSetUtcOffset(
        _env: *mut JNIEnv,
        _this: JObject,
        minutes: JInt,
    ) {
        crate::console::set_utc_offset_minutes(minutes);
    }

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeSetDataDir(
        _env: *mut JNIEnv,
        _this: JObject,
        _path: JString,
    ) {
    }

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeStart(
        _env: *mut JNIEnv,
        _this: JObject,
        port: JInt,
    ) -> JString {
        let port = if (1..=65535).contains(&port) {
            port as u16
        } else {
            19132
        };
        std::thread::Builder::new()
            .name("velors-server".into())
            .spawn(move || {
                let mut config = crate::config::Config::default();
                config.port = port;
                if let Err(e) = crate::run_server(config) {
                    crate::log_line(format!("[!] velors server failed: {}", e));
                }
            })
            .ok();
        std::ptr::null_mut()
    }

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeStop(
        _env: *mut JNIEnv,
        _this: JObject,
    ) -> JString { std::ptr::null_mut() }

    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeLog(
        _env: *mut JNIEnv,
        _this: JObject,
    ) -> JString {
        let _ = crate::drain_log();
        std::ptr::null_mut()
    }
}

#[cfg(not(target_os = "android"))]
pub use jni_stubs::*;
