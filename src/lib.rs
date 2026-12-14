//! velors — fast multithreaded Minecraft Bedrock 1.21.50
//! (protocol 766) server in Rust.
//!
//! The library crate is still named `pocketrust` internally (see the
//! note in Cargo.toml); everything user-visible is `velors`.

pub mod codec;
pub mod commands;
pub mod config;
pub mod dimensions;
pub mod entities;
pub mod inventory;
pub mod packets;
pub mod player;
pub mod plugins;
pub mod raknet;
pub mod registry;
pub mod server;
pub mod structures;
pub mod worldgen;

pub use server::{run_server, start_server, ServerHandle};

// ---------------------------------------------------------------------------
// Console / logging (Pumpkin-style, original implementation)
//
// Pumpkin formats tracing events roughly as:
//   2026-04-03 17:18:15  INFO main ThreadId(01) pumpkin: Starting ...
// i.e. timestamp + coloured level + thread name + ThreadId + target/module.
// velors mirrors that shape without taking a tracing dependency:
//
//   2026-12-14 15:42:01  INFO velors-tick ThreadId(07) velors::server: ...
//
// Lines that enter through `crate::log_line` / `console::log` carry the
// *real* calling thread (name + id) and module. Lines produced inside
// `server.rs` still go through that module's own raw `log_line`
// (println + buffer); they are re-formatted with timestamp/level/module
// when drained for Android (`drain_log`), but their originating thread
// is not stored there, so they are labelled `velors-server` until
// `server.rs` routes through `console::log` (one-function change there).
// ---------------------------------------------------------------------------

pub mod console {
    use std::sync::atomic::{
        AtomicBool, AtomicI64, AtomicU8, Ordering,
    };
    use std::sync::OnceLock;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        fn ansi(self) -> &'static str {
            match self {
                Level::Trace => "\x1b[1;35m", // bold magenta
                Level::Debug => "\x1b[1;34m", // bold blue
                Level::Info => "\x1b[1;32m",  // bold green
                Level::Warn => "\x1b[1;33m",  // bold yellow
                Level::Error => "\x1b[1;31m", // bold red
            }
        }
    }

    /// Console commands executed locally by the desktop console.
    pub const CONSOLE_COMMANDS: &[(&str, &str)] = &[
        ("help", "Show console help (also: ?)"),
        ("plugins", "List/manage plugins (plugins [list|info|enable|disable|reload] [id])"),
        ("list", "List online players (count)"),
        ("say", "Broadcast a message as [Server] (say <message>)"),
        ("version", "Show velors / Minecraft / protocol version"),
        ("reload", "Re-read server.properties and apply live"),
        ("stop", "Stop the server gracefully"),
    ];

    /// All names offered by tab-completion / hints: console commands plus
    /// every in-game command name and alias from the command registry.
    /// Only CONSOLE_COMMANDS execute locally; the rest are pass-through
    /// (see main.rs) until the server exposes a console command queue.
    pub fn command_names() -> Vec<String> {
        let mut names: Vec<String> = CONSOLE_COMMANDS.iter().map(|(n, _)| n.to_string()).collect();
        names.push("?".to_string());
        for def in crate::commands::command_defs() {
            names.push(def.name);
            names.extend(def.aliases);
        }
        names.sort();
        names.dedup();
        names
    }

    pub fn banner() -> String {
        format!(
            "\n           _                \n __   _____| | ___  _ __ ___ \n \\ \\ / / _ \\ |/ _ \\| '__/ __|\n  \\ V /  __/ | (_) | |  \\__ \\\n   \\_/ \\___|_|\\___/|_|  |___/\n  velors {} — Minecraft Bedrock {} (protocol {}, RakNet {})\n",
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
        // Header counts: isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt
        let counts = |base: usize| -> Option<[usize; 6]> {
            let mut c = [0usize; 6];
            for (i, slot) in c.iter_mut().enumerate() {
                *slot = be_u32(d, base + 20 + i * 4)? as usize;
            }
            Some(c)
        };
        let block_len = |c: &[usize; 6], time_size: usize| -> usize {
            c[3] * time_size // transition times
                + c[3] // transition type indices
                + c[4] * 6 // ttinfo records
                + c[5] // abbreviation chars
                + c[2] * (time_size + 4) // leap seconds
                + c[1] // std/wall indicators
                + c[0] // UT indicators
        };
        let (mut base, mut time_size) = (44usize, 4usize);
        let mut c = counts(0)?;
        if version >= b'2' {
            // Skip the v1 block; the real data is the 64-bit second block.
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
        // Last transition at or before `now` wins.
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
        // Before the first transition: first non-DST type, else type 0.
        for i in 0..typecnt {
            let is_dst = *d.get(ttinfo_base + i * 6 + 4)?;
            if is_dst == 0 {
                return offset_of(i);
            }
        }
        offset_of(0)
    }

    /// `YYYY-MM-DD HH:MM:SS` in local time.
    pub fn now_string() -> String {
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        format_epoch_local(epoch)
    }

    fn format_epoch_local(epoch_utc: i64) -> String {
        let local = epoch_utc + local_offset_secs(epoch_utc);
        let days = local.div_euclid(86_400);
        let secs = local.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            y,
            m,
            d,
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60
        )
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
        // ThreadId's Debug form is `ThreadId(7)`; normalise to two digits
        // like Pumpkin's tracing output (`ThreadId(07)`).
        let dbg = format!("{:?}", std::thread::current().id());
        let num: String = dbg.chars().filter(|c| c.is_ascii_digit()).collect();
        match num.parse::<u64>() {
            Ok(n) => format!("ThreadId({:02})", n),
            Err(_) => dbg,
        }
    }

    pub fn format_event(
        level: Level,
        thread_name: &str,
        thread_id: &str,
        module: &str,
        msg: &str,
        color: bool,
    ) -> String {
        let ts = now_string();
        if color {
            format!(
                "\x1b[2m{}\x1b[0m {}{:>5}\x1b[0m \x1b[2m{} {}\x1b[0m \x1b[36m{}\x1b[0m: {}",
                ts,
                level.ansi(),
                level.as_str(),
                thread_name,
                thread_id,
                module,
                msg
            )
        } else {
            format!(
                "{} {:>5} {} {} {}: {}",
                ts,
                level.as_str(),
                thread_name,
                thread_id,
                module,
                msg
            )
        }
    }

    /// True when stdout is a TTY and colour was not disabled
    /// (`NO_COLOR` / `VELORS_NO_COLOR`).
    pub fn color_stdout() -> bool {
        use std::io::IsTerminal;
        std::io::stdout().is_terminal()
            && std::env::var_os("NO_COLOR").is_none()
            && std::env::var_os("VELORS_NO_COLOR").is_none()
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
        b.len() > 20
            && b.get(4) == Some(&b'-')
            && b.get(7) == Some(&b'-')
            && b.get(13) == Some(&b':')
            && b.get(16) == Some(&b':')
    }

    /// Re-format one raw buffered line (Android drain path). The true
    /// originating thread is not stored in the server buffer, so these
    /// are labelled `velors-server ThreadId(--)` — see module docs.
    pub fn format_buffered_line(raw: &str) -> String {
        if already_formatted(raw) || raw.trim().is_empty() {
            return raw.to_string();
        }
        let (level, module) = classify(raw);
        format_event(level, "velors-server", "ThreadId(--)", module, raw, false)
    }

    /// Log through the shared buffer (stdout + Android UI) with the real
    /// calling thread and module attached. Plain text (no ANSI) so the
    /// Android TextView stays clean; desktop colour is applied by the
    /// console printer in main.rs for its own lines.
    static MIN_LEVEL: AtomicU8 = AtomicU8::new(2); // info

    /// log-level property: trace|debug|info|warn|error.
    pub fn set_log_level(name: &str) {
        let v = match name.to_ascii_lowercase().as_str() {
            "trace" => 0,
            "debug" => 1,
            "warn" | "warning" => 3,
            "error" => 4,
            _ => 2,
        };
        MIN_LEVEL.store(v, Ordering::Relaxed);
    }

    #[track_caller]
    pub fn log(level: Level, msg: impl Into<String>) {
        if (level as u8) < MIN_LEVEL.load(Ordering::Relaxed) {
            return;
        }
        let msg = msg.into();
        if already_formatted(&msg) {
            crate::server::log_line_raw(msg);
            return;
        }
        let (thread_name, thread_id) = current_thread_label();
        let module = module_from_file(std::panic::Location::caller().file());
        crate::server::log_line_raw(format_event(
            level, &thread_name, &thread_id, &module, &msg, false,
        ));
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
        fn buffered_line_gets_timestamp_and_thread() {
            let out = format_buffered_line("[+] Steve spawned");
            assert!(out.contains("INFO velors-server ThreadId(--) velors::player: [+] Steve spawned"));
            // Idempotent: formatting twice must not stack prefixes.
            assert_eq!(format_buffered_line(&out), out);
        }

        #[test]
        fn command_names_include_console_and_game() {
            let names = command_names();
            assert!(names.iter().any(|n| n == "stop"));
            assert!(names.iter().any(|n| n == "gamemode"));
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
                        "velors {} listening on UDP {} (Minecraft {}, protocol {})",
                        crate::config::SOFTWARE_VERSION,
                        addr,
                        crate::config::MINECRAFT_VERSION,
                        crate::config::PROTOCOL_VERSION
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
                Some(h) => { h.shutdown(); crate::log_line("velors stopped — سرور متوقف شد"); "⏹ سرور velors متوقف شد".to_string() }
                None => "سرور velors در حال اجرا نیست".to_string(),
            }
        });
        let msg = result.unwrap_or_else(|_| "❌ خطای داخلی هنگام توقف velors".to_string());
        unsafe { new_string_utf(env, &msg) }
    }

    /// Drain the global log buffer for the Android UI. Lines carry
    /// timestamp, level, thread label and module (see `drain_log`).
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
