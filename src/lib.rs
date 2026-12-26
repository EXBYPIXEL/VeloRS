//! velors 0.8.0 — Minecraft Bedrock 1.21.50
//! (protocol 766) server in Rust: vendored Velors gameplay/world
//! crates (under `crates/`, LGPL-3.0-or-later) adapted onto the
//! velors Bedrock core. This is a candidate tree, not a velors
//! release: it has not replaced velors 0.7.2, and nothing here is
//! phone-verified until EXBY's client test passes (see
//! PROVENANCE.md for the honest copy/shim/rewrite audit).
//!
//! Naming, exactly as it stands: the Cargo package is
//! `velors`, this library crate keeps its historical name
//! `pocketrust` (tests and the Android `libpocketrust.so` loader
//! depend on it — see Cargo.toml), and the user-visible name is
//! still `velors` (config::SOFTWARE_NAME, banner, JNI strings).
//! Do not describe this file as rebranded.
//!
//! Provenance of what this crate exposes:
//! - The `src/` modules below are velors core plus adapted/rewritten
//!   Bedrock logic. No `src/*.rs` gameplay file is a verbatim
//!   upstream Velors copy; `velors_adapter` is the hand-written
//!   bridge between the two worlds.
//! - `velors_command`, `velors_core`, `velors_gameplay`,
//!   `velors_items` and `velors_world` are vendored upstream
//!   crates re-exported so tests/adapters can name them through
//!   `pocketrust::…`. A re-export (or a root dependency) is a
//!   compile-graph fact only: it is not proof a system is called
//!   on the live tick/join path, behaves like vanilla, or works on
//!   a phone. Every root Velors dependency is named by live
//!   `src/` code (non-comment lines in `src/*.rs`, excluding
//!   lib.rs/main.rs — a naming fact, NOT a live-call or
//!   vanilla-behaviour count; exact line counts drift as lanes
//!   land and are pinned, where needed, in
//!   tests/velors_gameplay_items_wiring.rs, not here):
//!   velors_world and velors_core across many files,
//!   velors_items in several, mod_api in plugins.rs and
//!   crafting.rs (the `mod_api::Ingredient` boundary),
//!   velors_command in commands.rs only, velors_client_lib in
//!   a few (not re-exported, below).
//!   The bulk of the velors_gameplay references (entities.rs,
//!   villager.rs, plus the cat-spawner delegation in
//!   mob_passive.rs) sit in `#[cfg(velors_gameplay)]`
//!   sections (build.rs turns that cfg ON by default; opt-out
//!   `BH_NO_VELORS_GAMEPLAY=1`; see VELORS_GAMEPLAY_ENABLED),
//!   while gameplay.rs, player.rs (the `*_velors` vehicle
//!   methods), velors_adapter.rs and two villager.rs fallback
//!   calls (`village_siege::is_village`,
//!   `wandering_trader::find_first_poi`) name it ungated
//!   (mob_hostile.rs names it in comments only). So "mostly
//!   cfg-gated" is true, but direct ungated callers exist —
//!   which is why the re-export above is unconditional: gating
//!   it on the cfg would break those callers in an opt-out
//!   build. See PROVENANCE.md.
//! - The other workspace crates under `crates/` (assets,
//!   client-core, engine-slots, guest-stack, mod-api-macros,
//!   mod-package, mod-runtime, protocol, simd, threads) are
//!   transitive dependencies of the vendored crates, NOT root
//!   dependencies: `src/` cannot name them and this file cannot
//!   re-export them without a Cargo.toml dependency first
//!   (adding such a `pub use` alone is a compile error, not
//!   wiring). No `src/` file names them today.
//! - `mod_api` is NOT upstream: it is the hand-written Bedrock shim
//!   crate `velors-mod-vocab`, depended on under Velors's own
//!   alias so vendored callers read unchanged. It contains
//!   documented stubs and must never be counted as copied code.
//! - `velors_client_lib` is deliberately NOT re-exported here.
//!   It is a root dependency because vendored gameplay needs it
//!   and `src/` names it on 19 code lines (wave-2 audit,
//!   2026-12-16; non-comment lines excl. lib.rs/main.rs, counts
//!   drift as lanes land): 15 ungated in villager.rs (the
//!   `gossip` container and `mobs::villager` profession state
//!   behind its Bedrock boundary types), 2 cfg-gated in
//!   entities.rs, 1 `Species` use in inventory::gameplay
//!   (gameplay.rs), and 1 ungated `Species::Zombie` in player.rs
//!   (`can_ride_cart_velors`). It is a shim/mixed crate with
//!   stubs, not an upstream copy, and no external consumer needs
//!   it through `pocketrust::…`.
//!   Re-exporting it would present a stubbed shim as public
//!   upstream surface. This decision is pinned by
//!   tests/velors_gameplay_items_wiring.rs (re-export count == 0);
//!   flip it only together with that pin and PROVENANCE.md.
//!
//! Module map notes: 35 mounts below — 34 `src/*.rs` file modules
//! plus the `live48` directory module (`src/live48/mod.rs`,
//! mounted by the integrator; do not remove) — plus the inline
//! `console` module and the private `jni_text` helper further
//! down. Mounted is not live: `live48` declares 48 submodules
//! (`generator` mounted as tripwire, lane group C; `long_set`
//! mounted by lane group D after its visibility blocker was
//! cleared at the vendored owner — see `live48/mod.rs`), some
//! are compiled-not-live by its own header.
//! - `live48/generator.rs` is a mounted DO-NOT-WIRE tripwire
//!   (lane group C: declared in `live48/mod.rs`, verdict checked
//!   by `worldgen::generate_chunk_options`), not a
//!   wrapper: the vendored generator is Java 26.3 / protocol
//!   777 against this server's Bedrock 1.21.50 / protocol 766,
//!   no worldgen bundle ships in repo/APK for
//!   `GeneratorData::load`, and no Java `ProtoChunk` ->
//!   Bedrock `ChunkData` mapping exists. Adoption is wholesale
//!   only (bundle shipped + content pinned/mapped to
//!   1.21.50 + the live pipeline deleted, not run beside it +
//!   BDS 1.21.50 diff passed); until then the piecemeal
//!   Velors calls already in worldgen/density/features/
//!   structures/jigsaw/biome_params/dimensions are the route.
//! - `live48/long_set.rs` was blocked on visibility (the
//!   vendored `velors_world::worldgen::long_set` module is
//!   private); lane group D cleared it at the owner with the
//!   narrow re-export `long_set_iteration_order` in
//!   `crates/velors-world/src/worldgen.rs`, deleted the copied
//!   algorithm that had landed in `src/` in favour of delegation,
//!   mounted the module in `live48/mod.rs`, and wired its caller
//!   in source: `generator_structures::references` now reorders
//!   each structure's starts into vanilla `LongOpenHashSet`
//!   order (its B6 divergence retired). Still not live
//!   generation through `long_set`: only the pure cores of
//!   `generator_structures` (`group_by_step`,
//!   `box_references_chunk`, the writable-box and bundle-contract
//!   checks) have production callers, in `structures.rs`'
//!   `apply_structures` stamp path; `references` /
//!   `reorder_by_long_set` — the actual `long_set` consumer —
//!   has none (full StructureState adapter still blocked,
//!   B1/B2/B3), so `long_set` is mounted-but-unreachable from
//!   production today. PROVENANCE.md / the integrator queue
//!   still describe the pre-unblock state (superseded on this
//!   point by `docs/audit-freeze/live48-gd.md`).
//! Neither `generator` nor `long_set` may be `#[path]`-mounted
//! from this file as a
//! workaround: that bypasses the single-mount decision
//! (`src/live48/mod.rs` + the one `pub mod live48;` below),
//! creates a non-canonical second module identity (duplicate
//! types if `live48/mod.rs` later declares it canonically),
//! and would compile a decision record while wiring nothing.
//! The pin in `reexport_audit_tests` below asserts both mounts
//! exactly once and the generator verdict still blocked. For
//! the
//! rest of `live48`, a submodule counts as wired only when a
//! production
//! caller consumes it AND the local duplicate it replaces is
//! deleted (docs/LIVE48_INTEGRATOR_QUEUE.md). That dedupe is
//! still owed per-system in the caller files
//! (worldgen/features/dimensions/density/biome_params); this
//! mount alone deletes no duplicate and proves no vanilla
//! behaviour. `src/gameplay.rs` and
//! `src/items.rs` are
//! mounted once as `inventory::gameplay` / `inventory::items`
//! (from inventory.rs), and `src/persistence.rs` once as
//! `config::persistence` (from config.rs). They are intentionally
//! not top-level modules here — a second mount would create
//! distinct duplicate types. The console/logging implementation
//! and the Android JNI entry points live further down this file.
//!
//! Android cfg notes (compile-risk audit, no cargo run): the JNI
//! module is `cfg(target_os = "android")` with symbol-identical
//! non-Android stubs, so the exported surface does not change
//! shape between targets. Symbol-identical is not
//! behaviour-identical: the stubs are link/test placeholders
//! (no data-dir store, no stop/restart parity — see jni_stubs),
//! so a desktop stub call proves nothing about the APK. This file never names `rustyline`
//! (only a `Box<dyn Fn(String)>` printer closure), so the lib
//! itself is insulated from it — but Cargo.toml gates that
//! dependency on `cfg(unix)`, which INCLUDES Android, contrary
//! to its "excluded on Android" comment: the APK build graph
//! still compiles rustyline until the Cargo lane narrows it to
//! `all(unix, not(target_os = "android"))` (owed there, not
//! fixable from this file; the Android build only needs the
//! lib/cdylib, but Cargo still builds the package's normal
//! dependencies for it). Do not claim the APK graph is
//! rustyline-free until that flag lands and is verified in a
//! real Android build, which this lane did not run. Likewise the
//! release profile's `panic = "abort"` means the JNI
//! `catch_unwind` guards only help unwind builds; in the APK a
//! panic aborts the process either way, so JNI code below is
//! written to avoid panicking (poison-tolerant locks, checked
//! table/function pointers, modified-UTF-8 conversion) rather
//! than relying on catching.

/// Vendored upstream Velors Brigadier command crate.
pub use velors_command;
/// Vendored upstream Velors core crate.
pub use velors_core;
/// Vendored upstream Velors gameplay crate; most of its
/// direct references in `src/` are cfg-gated (cfg ON by
/// default via build.rs), some are ungated — re-export ≠ live
/// behaviour (see crate docs).
pub use velors_gameplay;
/// Vendored upstream Velors items/enchant/mining/cooldown crate.
pub use velors_items;
/// Vendored upstream Velors world/generation crate.
pub use velors_world;
/// Velors's mod-API vocabulary — hand-written Bedrock shim crate
/// `velors-mod-vocab` (stubs included), under Velors's own alias
/// `mod_api`. Not an upstream copy.
pub use mod_api;
// NOTE: `velors_client_lib` intentionally has no re-export here;
// see the crate-level docs for the decision and its test pin.

/// Whether the Velors gameplay cfg was compiled in.
///
/// Default ON: `build.rs` (wired via `build = "build.rs"` in
/// Cargo.toml) emits `--cfg velors_gameplay` for every
/// build of this package — lib, bin, tests, Android cdylib — so
/// the cfg-gated `velors_gameplay` sections in entities.rs /
/// villager.rs are in the default build with no RUSTFLAGS.
/// The only opt-out is `BH_NO_VELORS_GAMEPLAY=1` at build time
/// (bisect/fallback comparison; then this is `false` and the
/// Bedrock fallback adapters run instead).
///
/// Compile-time fact only: `true` proves the gated code was
/// compiled in, not that any given system is reached on the
/// live tick/join path, behaves like vanilla, or works on a
/// phone (see crate docs / PROVENANCE.md).
pub const VELORS_GAMEPLAY_ENABLED: bool = cfg!(velors_gameplay);

pub mod animations;
pub mod biome_params;
pub mod block_tick;
/// Fetch-at-install vanilla data bundle: downloads the pinned
/// bundle once from Mojang's official source, verifies and
/// converts it locally under the data dir, and never ships
/// Mojang files in the repo/binary. `server` calls
/// `bundle_fetch::ensure_bundle` at start; an incomplete
/// bundle under `worldgenerator=java` is a startup error,
/// never a silent local-generation fallback.
pub mod bundle_fetch;
pub mod codec;
pub mod commands;
pub mod config;
pub mod containers;
pub mod crafting;
pub mod density;
pub mod dimensions;
pub mod entities;
pub mod features;
/// Std-only IPC client for the Bedrock worldgen sidecar process
/// (`tools/bedrock-sidecar/`, a separate Go binary built at install
/// time; no Bedrock code is vendored into this crate). Wired into
/// chunk generation by `server` for `worldgenerator=bedrock`
/// (Bedrock only): a missing, crashed or timed-out sidecar is
/// a clear error, never a silent java/local substitution.
pub mod bedrock_sidecar;
/// IPC client for the Bedrock entity sidecar (mob AI), selected by
/// `mobai=bedrock` (default); see module docs for phase-1 scope.
pub mod bedrock_entity;
/// Bedrock world import: level.dat/db + .mcworld/.zip
/// conversion into a native lazy chunk store, wired
/// into `server` (World chunk seam + main-world boot)
/// and `multiworld` (registry/discovery/import).
pub mod bedrock_import;
pub mod velors_adapter;
pub mod inventory;
pub mod jigsaw;
pub mod languages;
pub mod live48;
pub mod mob_ai;
pub mod mob_hostile;
pub mod mob_passive;
pub mod multiworld;
pub mod multiprotocol;
pub mod packets;
pub mod perf;
pub mod player;
pub mod plugins;
pub mod raknet;
pub mod redstone;
pub mod registry;
mod resource_pack;
pub mod server;
pub mod structures;
pub mod terrain_splines;
pub mod vanilla_noise;
pub mod villager;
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
        ("tps", "Show tick rate (TPS), ticks this run, uptime", "/tps"),
        ("say", "Broadcast a message as [Server]", "/say <message>"),
        ("version", "Show velors / Minecraft / protocol version", "/version"),
        ("reload", "Re-read server.properties and apply live", "/reload"),
        ("op", "Grant operator status (persisted to ops.txt)", "/op <player>"),
        ("deop", "Revoke operator status (persisted to ops.txt)", "/deop <player>"),
        ("whitelist", "Manage the whitelist (persisted)", "/whitelist <on|off|add|remove|list> [player]"),
        ("ban", "Ban a player (persisted to banned-players.txt)", "/ban <player> [reason]"),
        ("pardon", "Unban a player", "/pardon <player>"),
        ("ban-ip", "Ban an IP address (persisted to banned-ips.txt)", "/ban-ip <address> [reason]"),
        ("pardon-ip", "Unban an IP address", "/pardon-ip <address>"),
        ("noai", "Show/set the Velors No AI switch", "/noai [on|off|status]"),
        ("stop", "Stop the server gracefully", "/stop"),
    ];

    /// All names offered by tab-completion / hints: console commands plus
    /// every in-game command name and alias from the command registry.
    pub fn command_names() -> Vec<String> {
        let mut names: Vec<String> = CONSOLE_COMMANDS
            .iter()
            .chain(crate::velors_gameplay::dedicated::CONSOLE_ENTRIES.iter())
            .map(|(n, _, _)| n.to_string())
            .collect();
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
            .chain(crate::velors_gameplay::dedicated::CONSOLE_ENTRIES.iter())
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
            if let Some(page) = velors_command::args::bedrock_usize(a) {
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
        // `pos` is a byte offset from the line editor; clamp it to a
        // char boundary so a stale/mid-char offset cannot panic the
        // console thread (Persian/emoji input makes this reachable).
        let mut end = pos.min(line.len());
        while end > 0 && !line.is_char_boundary(end) {
            end -= 1;
        }
        let upto = &line[..end];
        let word_start = upto.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
        let prefix = &upto[word_start..];
        if word_start == 0 {
            let p = prefix.trim_start_matches('/');
            let slash = prefix.len() - p.len();
            // Upstream SharedSuggestionProvider matching via
            // velors_command::args (local starts_with filter deleted).
            let cands =
                velors_command::args::bedrock_suggest_words(&command_names(), p);
            return (slash, cands);
        }
        let mut parts = upto[..word_start].split_whitespace();
        let cmd = parts.next().unwrap_or("").trim_start_matches('/');
        let arg_idx = parts.count(); // 0 = first argument
        let mut pool: Vec<String> = Vec::new();
        // Enum candidates arrive already prefix-matched from
        // upstream ArgType::Enum::suggest; `pool` holds the
        // runtime word lists matched below the same way.
        let mut matched: Vec<String> = Vec::new();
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
                                    matched.extend(
                                        velors_command::args::bedrock_suggest_enum(
                                            values, prefix,
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        matched.extend(velors_command::args::bedrock_suggest_words(
            &pool, prefix,
        ));
        matched.sort();
        matched.dedup();
        (word_start, matched)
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
        // Periodic diagnostics (server.rs tick loop: [mspt]
        // every 100 ticks, [net] queue health every 200) are
        // Debug, not Info: at Info they flooded the live
        // console every ~5s, burying chat/joins/command
        // replies and redrawing above the prompt constantly
        // (issue #5). `log-level=debug` brings them back on
        // desktop, file log and the Android mirror alike.
        // [packet-timings] only fires on a slow tick / packet
        // burst, so it stays visible as Warn.
        if raw.starts_with("[mspt]") || raw.starts_with("[net]") {
            return (Level::Debug, "velors::server");
        }
        if raw.starts_with("[packet-timings]") {
            return (Level::Warn, "velors::server");
        }
        let lower = raw.to_ascii_lowercase();
        // `[worldgen] [!] ...` / `[mobai] [!] ...`: the error
        // marker after a leading [tag] is still an error, not
        // Info (startup failures printed INFO then ERROR for
        // the same line). Only the first tag is stripped, so
        // a chat line containing [!] later stays Info.
        let after_tag = match raw.strip_prefix('[').and_then(|r| r.split_once("] ")) {
            Some((_, rest)) => rest,
            None => raw,
        };
        if raw.starts_with("[!]") || after_tag.starts_with("[!]")
            || lower.contains("panic")
            || lower.contains("failed")
        {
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
        // `get(9..)` keeps this total even if the byte checks above
        // are ever reordered/relaxed for multibyte raw lines.
        let time_prefixed = b.len() > 14
            && b.get(2) == Some(&b':')
            && b.get(5) == Some(&b':')
            && b.get(8) == Some(&b' ')
            && line.get(9..).is_some_and(|rest| {
                [" INFO", " WARN", "ERROR", "DEBUG", "TRACE"]
                    .iter()
                    .any(|l| rest.starts_with(l))
            });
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
        // Velors no_follow: the archive name was just found
        // free, so create_new + no-follow refuses a link (or
        // file) planted there meanwhile instead of truncating
        // through it; clearing latest.log replaces a link at
        // its name rather than emptying what it points at.
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        let out = velors_core::no_follow::open(&options, &archive).ok()?;
        let mut enc = flate2::write::GzEncoder::new(out, flate2::Compression::best());
        use std::io::Write;
        enc.write_all(&data).ok()?;
        enc.finish().ok()?;
        velors_core::no_follow::write(path, b"", false).ok()?;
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

    #[cfg(all(test, feature = "core-tests"))]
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
            // Periodic diagnostics must not flood the Info
            // console (issue #5); slow-tick timings stay visible.
            assert_eq!(classify("[mspt] MSPT avg 1.0ms").0, Level::Debug);
            assert_eq!(classify("[net] tick 200 outbound queues []").0, Level::Debug);
            assert_eq!(classify("[packet-timings] tick 9 totals []").0, Level::Warn);
            assert_eq!(classify("[worldgen] [!] cannot start").0, Level::Error);
            assert_eq!(classify("[chat] <a> [!] hi").0, Level::Info);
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
        fn multibyte_lines_do_not_panic_formatting_or_completion() {
            // Multibyte raw line that merely resembles a timestamp.
            let raw = "é:é: éé INFO not-a-timestamp";
            let out = format_buffered_line(raw);
            assert!(out.contains(raw), "{}", out);
            // Mid-char completion offset clamps instead of panicking
            // (byte 2 is inside 'é'; clamped prefix is "h").
            let (start, cands) = complete_candidates("héllo", 2, &[]);
            assert_eq!(start, 0);
            assert!(cands.iter().any(|c| c == "help"));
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

/// Counts observed while warming the startup catalogs, for the
/// one measured startup log line (numbers come from the
/// catalogs themselves, never hand-typed).
#[derive(Debug, PartialEq, Eq)]
struct WarmedCatalogs {
    blocks: usize,
    block_states: usize,
    items: usize,
    creative_entries: usize,
    recipes: usize,
    velors_recipes: usize,
    item_catalog_entries: usize,
}

/// Warm every `OnceLock` catalog the first join / first tick
/// would otherwise build lazily, so that cost lands at startup
/// instead of on the join path — the heavy-packet sequence
/// (CreativeContent, CraftingData) must not also pay catalog
/// construction. This is the Android/start-path twin of the
/// desktop binary's `warm_startup_catalogs` in `src/main.rs`
/// (Telegram 2007: desktop warmed `item_catalog`, the Android
/// JNI entry in this file reached `start_server` with no warm
/// step, so the APK built these catalogs lazily on first
/// join). Same catalogs, same order as desktop: registry,
/// creative catalog + its first-index, Velors item catalog +
/// its audit, recipes + Velors recipes + their id index.
/// Read-only and idempotent: each getter is `get_or_init` on
/// a shared `OnceLock`, so a second call (restart in the same
/// process, or a future warm inside `start_server` itself)
/// returns the same allocations and counts and pays ~nothing.
/// DEDUPE OWED (not done here): `src/main.rs` carries a twin
/// copy of this struct/function/test for the desktop binary,
/// and its header still claims the Android entry has no warm
/// step — stale since this copy landed. The clean end state is
/// one warm (inside `start_server`, or a public lib function
/// main.rs calls) with both twins and the stale claim deleted;
/// that touches main.rs/server.rs, outside this file's lane,
/// so until the integrator lands it the two copies must be
/// kept catalog-for-catalog in sync by hand.
/// Callers must invoke this AFTER `console::configure` and
/// log-file setup (so the measured line is visible in the
/// in-app log and `logs/latest.log`) and BEFORE
/// `start_server` spawns the tick/join paths.
fn warm_startup_catalogs() -> WarmedCatalogs {
    let started = std::time::Instant::now();
    let reg = crate::registry::registry();
    let creative = crate::inventory::creative_catalog();
    // Velors item catalog + its audit share one OnceLock build;
    // calling both warms it and yields the measured entry count.
    let item_catalog = crate::inventory::items::item_catalog();
    let item_catalog_audit =
        crate::inventory::items::item_catalog_audit();
    debug_assert_eq!(
        item_catalog_audit.entries,
        item_catalog.items.len()
    );
    // Build the first-index OnceLock too: a lookup for a name
    // that is never in the menu still runs its `get_or_init`,
    // and gameplay's creative-rank lookup hits it on join.
    let _ = crate::inventory::creative_catalog_index("");
    let recipes = crate::crafting::recipes();
    let velors_recipes = crate::crafting::velors_recipes();
    // Same for the Velors-recipe id index OnceLock.
    let _ = crate::crafting::velors_recipe_by_id("");
    let warmed = WarmedCatalogs {
        blocks: reg.blocks.len(),
        block_states: reg.state_count,
        items: reg.items.len(),
        creative_entries: creative.len(),
        recipes: recipes.len(),
        velors_recipes: velors_recipes.len(),
        item_catalog_entries: item_catalog_audit.entries,
    };
    // Measured line via the existing log path (console::log
    // through log_line: desktop sink, Android plain mirror and
    // file log all see it; classify() keeps it at INFO).
    log_line(format!(
        "Catalogs warmed in {}ms: {} blocks, {} block states, {} items, {} creative entries, {} recipes ({} Velors), {} item-catalog entries; first join pays no catalog build",
        started.elapsed().as_millis(),
        warmed.blocks,
        warmed.block_states,
        warmed.items,
        warmed.creative_entries,
        warmed.recipes,
        warmed.velors_recipes,
        warmed.item_catalog_entries,
    ));
    warmed
}

#[cfg(all(test, feature = "core-tests"))]
mod warm_startup_catalogs_tests {
    use super::*;

    #[test]
    fn warm_startup_catalogs_is_idempotent_and_nonempty() {
        // Warming is get_or_init on shared OnceLocks: a second
        // call returns the same counts and the same catalog
        // allocations (restart-in-process pays no rebuild).
        let first = warm_startup_catalogs();
        let second = warm_startup_catalogs();
        assert_eq!(first, second);
        assert!(first.blocks > 0);
        assert!(first.block_states > 0);
        assert!(first.items > 0);
        assert!(first.creative_entries > 0);
        assert!(first.recipes > 0);
        assert!(first.velors_recipes > 0);
        assert!(first.item_catalog_entries > 0);
        assert_eq!(
            first.item_catalog_entries,
            crate::inventory::items::item_catalog_audit().entries
        );
        assert_eq!(
            first.item_catalog_entries,
            crate::inventory::items::item_catalog().items.len()
        );
        assert!(std::ptr::eq(
            crate::inventory::items::item_catalog(),
            crate::inventory::items::item_catalog()
        ));
        assert!(std::ptr::eq(
            crate::registry::registry(),
            crate::registry::registry()
        ));
        assert!(std::ptr::eq(
            crate::inventory::creative_catalog(),
            crate::inventory::creative_catalog()
        ));
    }
}

// ---------------------------------------------------------------------------
// JNI modified UTF-8 (private; compiled on every target so desktop
// tests cover the Android conversion). NewStringUTF /
// GetStringUTFChars do NOT speak standard UTF-8: U+0000 is encoded
// as C0 80 and supplementary characters (emoji in log lines /
// player names) as UTF-16 surrogate pairs, each surrogate in
// 3-byte form (CESU-8). Feeding plain UTF-8 to NewStringUTF
// garbles or rejects such strings on the JVM side, and reading a
// CESU-8 path back with from_utf8_lossy mangles it.
// ---------------------------------------------------------------------------
mod jni_text {
    /// Encode as JNI modified UTF-8. The output never contains a
    /// 0x00 byte, so it is always a valid C string body.
    #[allow(dead_code)]
    pub fn encode_modified_utf8(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len());
        let mut buf = [0u16; 2];
        for ch in s.chars() {
            if ch == '\0' {
                out.extend_from_slice(&[0xC0, 0x80]);
            } else if (ch as u32) < 0x80 {
                out.push(ch as u8);
            } else if (ch as u32) < 0x800 {
                let u = ch as u32;
                out.push(0xC0 | (u >> 6) as u8);
                out.push(0x80 | (u & 0x3F) as u8);
            } else {
                // BMP chars encode as themselves; supplementary
                // chars as their two surrogates (each 3 bytes).
                for unit in ch.encode_utf16(&mut buf) {
                    let u = u32::from(*unit);
                    out.push(0xE0 | (u >> 12) as u8);
                    out.push(0x80 | ((u >> 6) & 0x3F) as u8);
                    out.push(0x80 | (u & 0x3F) as u8);
                }
            }
        }
        out
    }

    /// Decode JNI modified UTF-8; `None` on malformed input (the
    /// caller falls back to lossy standard UTF-8). Surrogate
    /// pairs recombine; a lone surrogate decodes to U+FFFD.
    #[allow(dead_code)]
    pub fn decode_modified_utf8(bytes: &[u8]) -> Option<String> {
        let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b < 0x80 {
                units.push(u16::from(b));
                i += 1;
            } else if b & 0xE0 == 0xC0 {
                let b2 = *bytes.get(i + 1)?;
                if b2 & 0xC0 != 0x80 {
                    return None;
                }
                units.push((u16::from(b & 0x1F) << 6) | u16::from(b2 & 0x3F));
                i += 2;
            } else if b & 0xF0 == 0xE0 {
                let (b2, b3) = (*bytes.get(i + 1)?, *bytes.get(i + 2)?);
                if b2 & 0xC0 != 0x80 || b3 & 0xC0 != 0x80 {
                    return None;
                }
                units.push(
                    (u16::from(b & 0x0F) << 12)
                        | (u16::from(b2 & 0x3F) << 6)
                        | u16::from(b3 & 0x3F),
                );
                i += 3;
            } else {
                // 4-byte sequences never occur in modified UTF-8.
                return None;
            }
        }
        Some(String::from_utf16_lossy(&units))
    }

    #[cfg(all(test, feature = "core-tests"))]
    mod tests {
        use super::*;

        #[test]
        fn modified_utf8_round_trip() {
            for s in ["", "plain", "سرور velors ✅", "emoji 😀 end", "a\0b"] {
                let enc = encode_modified_utf8(s);
                assert!(!enc.contains(&0), "{s:?}");
                assert_eq!(decode_modified_utf8(&enc).as_deref(), Some(s));
            }
            // U+1F600 = surrogates D83D DE00, each 3-byte CESU-8;
            // plain UTF-8 (F0 9F 98 80) is what NewStringUTF rejects.
            assert_eq!(
                encode_modified_utf8("😀"),
                vec![0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]
            );
            assert_eq!(encode_modified_utf8("\0"), vec![0xC0, 0x80]);
            // BMP (incl. Persian) is byte-identical to UTF-8.
            assert_eq!(encode_modified_utf8("سرور"), "سرور".as_bytes());
            assert_eq!(decode_modified_utf8(&[0xF0, 0x9F]), None);
            assert_eq!(decode_modified_utf8(&[0xC0]), None);
        }
    }
}

// ---------------------------------------------------------------------------
// JNI entry points (Android): raw JNI types, no jni crate.
// Java side: com.pocketrust.server.MainActivity
//   native String nativeStart(int port);
//   native String nativeStop();
//   native String nativeLog();
//   native void   nativeSetUtcOffset(int minutes);
//   native void   nativeSetDataDir(String path);
// (All five verified against MainActivity.java declarations;
// the non-Android stubs below export the same five symbols.)
// The package id com.pocketrust.server is kept stable across the velors
// rebrand so the APK installs as an update over the previous version;
// only the visible label/texts changed to velors.
// ---------------------------------------------------------------------------

#[cfg(target_os = "android")]
mod jni_android {
    use std::ffi::{c_char, c_void, CString};
    use std::sync::{Mutex, MutexGuard, OnceLock};
    static HANDLE: OnceLock<Mutex<Option<crate::ServerHandle>>> = OnceLock::new();
    fn handle() -> &'static Mutex<Option<crate::ServerHandle>> { HANDLE.get_or_init(|| Mutex::new(None)) }

    /// Poison-tolerant lock: with `panic = "abort"` in the release
    /// profile a poisoned `unwrap()` would kill the app on the
    /// next JNI call; the guarded state (an Option) stays usable.
    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// JNI function-table entry, or null if env/table/entry is
    /// null (a broken env must yield a null return, not UB).
    unsafe fn table_fn(env: *mut JNIEnv, idx: usize) -> *const c_void {
        if env.is_null() {
            return std::ptr::null();
        }
        let table = *(env as *const *const *const c_void);
        if table.is_null() {
            return std::ptr::null();
        }
        *table.add(idx)
    }

    pub type JNIEnv = c_void;
    pub type JObject = *mut c_void;
    pub type JString = *mut c_void;
    pub type JInt = i32;

    // JNI function table index: NewStringUTF = 167 (jni.h).
    const IDX_NEW_STRING_UTF: usize = 167;

    unsafe fn new_string_utf(env: *mut JNIEnv, s: &str) -> JString {
        let f = table_fn(env, IDX_NEW_STRING_UTF);
        if f.is_null() {
            return std::ptr::null_mut();
        }
        let new_string: unsafe extern "C" fn(*mut JNIEnv, *const c_char) -> JString =
            std::mem::transmute(f);
        // Modified UTF-8, not plain UTF-8 (see jni_text): log
        // lines carry emoji/player names the JVM would garble.
        // The encoding contains no 0x00, so CString cannot fail;
        // the fallback keeps this panic-free regardless.
        let c = CString::new(crate::jni_text::encode_modified_utf8(s))
            .unwrap_or_else(|_| CString::new("").unwrap());
        new_string(env, c.as_ptr())
    }

    /// Java passes its local UTC offset so log timestamps are local time.
    #[no_mangle]
    pub extern "C" fn Java_com_pocketrust_server_MainActivity_nativeSetUtcOffset(
        _env: *mut JNIEnv,
        _this: JObject,
        minutes: JInt,
    ) {
        // Atomic stores only (cannot panic in practice); guarded
        // anyway so every JNI entry has the same no-unwind rule.
        let _ = std::panic::catch_unwind(|| {
            crate::console::set_utc_offset_minutes(minutes);
        });
    }

    static DATA_DIR: OnceLock<Mutex<Option<std::path::PathBuf>>> =
        OnceLock::new();
    fn data_dir() -> &'static Mutex<Option<std::path::PathBuf>> {
        DATA_DIR.get_or_init(|| Mutex::new(None))
    }

    // JNI table indices: GetStringUTFChars = 169, Release = 170.
    unsafe fn read_jstring(env: *mut JNIEnv, s: JString) -> Option<String> {
        if s.is_null() {
            return None;
        }
        let (get_fn, release_fn) = (table_fn(env, 169), table_fn(env, 170));
        if get_fn.is_null() || release_fn.is_null() {
            return None;
        }
        let get: unsafe extern "C" fn(
            *mut JNIEnv, JString, *mut u8) -> *const c_char =
            std::mem::transmute(get_fn);
        let release: unsafe extern "C" fn(
            *mut JNIEnv, JString, *const c_char) =
            std::mem::transmute(release_fn);
        let ptr = get(env, s, std::ptr::null_mut());
        if ptr.is_null() {
            // GetStringUTFChars may leave a pending JVM exception
            // (e.g. OOM); it is deliberately not cleared here, so
            // it propagates to the Java caller on return instead
            // of being silently swallowed.
            return None;
        }
        // Modified UTF-8 in, real String out (see jni_text);
        // lossy standard UTF-8 only as a malformed-input fallback.
        let bytes = std::ffi::CStr::from_ptr(ptr).to_bytes();
        let text = crate::jni_text::decode_modified_utf8(bytes)
            .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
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
        // No panic may cross the FFI boundary (unwind builds;
        // release is panic=abort, hence the panic-free code).
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(text) = unsafe { read_jstring(env, path) } {
                if !text.trim().is_empty() {
                    *lock(data_dir()) =
                        Some(std::path::PathBuf::from(text));
                }
            }
        }));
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
            let mut guard = lock(handle());
            if guard.is_some() {
                return "سرور velors از قبل در حال اجراست".to_string();
            }
            let hint = lock(data_dir()).clone();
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
            // Warm the OnceLock catalogs (registry, creative,
            // recipes, Velors item catalog) now that console +
            // file log are configured (so the measured warm
            // line lands in both) and before start_server
            // spawns the tick/join paths: the Android first
            // player join must not pay catalog construction
            // inside the heavy-packet sequence, matching the
            // desktop binary (src/main.rs). Idempotent on
            // restart in the same process (shared OnceLocks).
            // Still inside the HANDLE guard, so a concurrent
            // nativeStart cannot race a second start past the
            // already-running check above. Trade-off, known:
            // nativeStop blocks on the same guard for the whole
            // warm+start, so Stop during startup waits rather
            // than cancelling it.
            let _ = crate::warm_startup_catalogs();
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
            let mut guard = lock(handle());
            match guard.take() {
                Some(h) => {
                    h.shutdown();
                    // Mirror desktop shutdown (src/main.rs): give
                    // in-flight Velors cache-snapshot writes
                    // (velors_core::background_writes) a bounded
                    // chance to land before reporting stopped, so
                    // the next start finds them instead of
                    // re-parsing; a stuck write cannot hang Stop.
                    if let Some(left) =
                        crate::velors_core::background_writes::wait_idle_or_report(
                            std::time::Duration::from_secs(10),
                        )
                    {
                        crate::log_line(format!(
                            "Stopped with {left} background cache write(s) still in flight; the next start may re-parse those tables"
                        ));
                    }
                    crate::log_line("The server has stopped. — سرور متوقف شد");
                    "⏹ سرور velors متوقف شد".to_string()
                }
                None => {
                    // No handle does not mean no writes: a failed
                    // start, or an earlier Stop that gave up at its
                    // limit, can leave counted cache writes
                    // (velors_core::background_writes) in flight,
                    // and this process stays alive for the next
                    // start. Drain them (bounded) before reporting
                    // not running, mirroring the Some branch.
                    if let Some(left) =
                        crate::velors_core::background_writes::wait_idle_or_report(
                            std::time::Duration::from_secs(10),
                        )
                    {
                        crate::log_line(format!(
                            "Stopped with {left} background cache write(s) still in flight; the next start may re-parse those tables"
                        ));
                    }
                    "سرور velors در حال اجرا نیست".to_string()
                }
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
        let log = std::panic::catch_unwind(crate::drain_log)
            .unwrap_or_default();
        unsafe { new_string_utf(env, &log) }
    }
}

#[cfg(target_os = "android")]
pub use jni_android::*;

/// Non-Android stubs so the symbols exist for linking/tests.
/// NOT behaviour parity with Android: nativeSetDataDir stores
/// nothing, nativeStop stops nothing, nativeLog returns null
/// without draining, and nativeStart spawns at most once per
/// process (no restart). Desktop tests must not read stub
/// behaviour as APK behaviour.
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
        // One spawn per process: a second stub start would race
        // two servers onto the same port/world. (Android tracks
        // a real handle and supports stop/restart; this stub
        // deliberately does not pretend to.)
        static SPAWNED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        if SPAWNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return std::ptr::null_mut();
        }
        std::thread::Builder::new()
            .name("velors-server".into())
            .spawn(move || {
                let mut config = crate::config::Config::default();
                config.port = port;
                // Same start-path warm as the Android JNI entry
                // (inside the spawned thread, so the stub caller
                // is not blocked on catalog construction).
                let _ = crate::warm_startup_catalogs();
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
        // No drain: discarding the buffer here would silently
        // eat log lines a desktop caller could still read via
        // crate::drain_log(). Android drains for real.
        std::ptr::null_mut()
    }
}

#[cfg(not(target_os = "android"))]
pub use jni_stubs::*;

// ---------------------------------------------------------------------------
// Re-export / module-map audit pins (2026-12-15).
//
// These pin only what lib.rs itself claims: exactly six crate
// re-exports (five vendored upstream + the mod_api shim), no
// velors_client_lib re-export, and the 35 mounts (34 file
// modules + the live48 directory module)
// with gameplay/items/persistence intentionally NOT top-level.
// They do not prove any system is live or vanilla; direct-ref
// counts in other src/ files are documented in the crate docs
// and pinned (where still current) by
// tests/velors_gameplay_items_wiring.rs. Needles are built with
// format! so this test's own source cannot inflate the counts.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod reexport_audit_tests {
    // Compile-level proof the six re-exports resolve through crate::.
    #[allow(unused_imports)]
    use crate::{
        velors_command, velors_core, velors_gameplay, velors_items, velors_world, mod_api,
    };

    const LIB: &str = include_str!("lib.rs");

    fn count_code(needle: &str) -> usize {
        LIB.lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter(|line| line.contains(needle))
            .count()
    }

    #[test]
    fn exactly_six_crate_reexports_and_no_client_lib() {
        for name in [
            "velors_command",
            "velors_core",
            "velors_gameplay",
            "velors_items",
            "velors_world",
            "mod_api",
        ] {
            assert_eq!(
                count_code(&format!("pub use {};", name)),
                1,
                "src/lib.rs: expected exactly one re-export of {name}"
            );
        }
        assert_eq!(
            count_code(&format!("pub use {};", "velors_client_lib")),
            0,
            "src/lib.rs must not re-export the velors_client_lib shim; \
             flip only with the wiring pin and PROVENANCE.md"
        );
    }

    #[test]
    fn module_map_mounts() {
        let mounts = [
            "animations", "biome_params", "block_tick", "bundle_fetch", "codec", "commands",
            "config",
            "containers", "crafting", "density", "dimensions", "entities", "features",
            "bedrock_sidecar", "bedrock_entity", "bedrock_import", "velors_adapter", "inventory", "jigsaw", "live48", "mob_ai",
            "mob_hostile", "mob_passive", "multiprotocol",
            "packets", "perf", "player", "plugins", "raknet", "redstone", "registry", "server",
            "structures", "terrain_splines", "vanilla_noise", "villager", "worldgen",
        ];
        assert_eq!(mounts.len(), 37);
        for name in mounts {
            assert_eq!(
                count_code(&format!("pub mod {};", name)),
                1,
                "src/lib.rs: expected exactly one mount of {name}"
            );
        }
        // Mounted once elsewhere (inventory:: / config::), never here:
        // a second top-level mount would duplicate their types.
        for name in ["gameplay", "items", "persistence"] {
            assert_eq!(
                count_code(&format!("pub mod {};", name)),
                0,
                "src/lib.rs: {name} must stay mounted only via inventory/config"
            );
        }
    }

    #[test]
    fn nested_mounts_exist_exactly_once() {
        // The three non-top-level file modules are mounted once,
        // in their parent file — no dead (unmounted) module and
        // no duplicate mount. Needles via format! so this test's
        // own source cannot inflate the lib.rs counts above.
        let inventory = include_str!("inventory.rs");
        let config = include_str!("config.rs");
        let count_in = |text: &str, needle: &str| {
            text.lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .filter(|line| line.contains(needle))
                .count()
        };
        for name in ["gameplay", "items"] {
            assert_eq!(
                count_in(inventory, &format!("pub mod {};", name)),
                1,
                "src/inventory.rs: expected exactly one mount of {name}"
            );
            assert_eq!(count_in(config, &format!("pub mod {};", name)), 0);
        }
        assert_eq!(
            count_in(config, &format!("pub mod {};", "persistence")),
            1,
            "src/config.rs: expected exactly one mount of persistence"
        );
        assert_eq!(
            count_in(inventory, &format!("pub mod {};", "persistence")),
            0
        );
    }

    #[test]
    fn generator_tripwire_and_long_set_delegation_mounted_once() {
        // generator (mounted tripwire, lane group C) and
        // long_set (mounted after owner-side unblock, lane
        // group D): each declared exactly once in
        // live48/mod.rs, never mounted/path-mounted here, and
        // the generator verdict must stay blocked until
        // wholesale adoption deletes the live pipeline.
        // Needles via format! so this test's own source cannot
        // inflate the counts.
        let live48_mod = include_str!("live48/mod.rs");
        assert_eq!(
            crate::live48::generator::verdict(
                crate::live48::generator::CURRENT_FACTS),
            crate::live48::generator::Verdict::BlockedDeleteDuplicate,
            "generator adoption facts must stay blocked until              wholesale replacement"
        );
        for name in ["generator", "long_set"] {
            assert_eq!(
                count_code(&format!("pub mod {};", name)),
                0,
                "src/lib.rs: live48 record {name} must not be mounted here"
            );
            assert_eq!(
                count_code(&format!("#[path = \"live48/{}.rs\"]", name)),
                0,
                "src/lib.rs: live48 record {name} must not be path-mounted here"
            );
            assert_eq!(
                live48_mod
                    .lines()
                    .filter(|line| line.trim_start()
                        .starts_with(&format!("pub mod {};", name)))
                    .count(),
                1,
                "src/live48/mod.rs: {name} mounted exactly once"
            );
        }
    }

    #[test]
    fn velors_gameplay_flag_const_matches_cfg() {
        // Pins the public const to the cfg build.rs controls
        // (default ON; BH_NO_VELORS_GAMEPLAY=1 opts out). This
        // deliberately does not assert `true`: an intentional
        // opt-out build must still pass its own tests. The
        // default-on behaviour itself is pinned against build.rs
        // by tests/velors_gameplay_items_wiring.rs.
        assert_eq!(
            crate::VELORS_GAMEPLAY_ENABLED,
            cfg!(velors_gameplay)
        );
    }
}
