//! Crash-safe persistence primitives + on-disk record formats.
//!
//! Why this module exists (phase-2 audit findings):
//! - Every save path used bare `std::fs::write`, which truncates the
//!   target first: a crash/power loss mid-write destroys the only
//!   copy. [`atomic_write`] writes a temp file in the same directory,
//!   fsyncs it, keeps the previous version as `<name>.bak`, then
//!   renames over the target and fsyncs the directory.
//! - Player files were written on disconnect but never loaded, and
//!   carried no inventory/XP/spawnpoint. [`PlayerRecord`] is the
//!   complete, versioned format (legacy v1 files still decode).
//! - Only structure-tagged mobs were saved, with a handful of fields;
//!   tamed animals, villager trades/gossip and owner identity were
//!   lost. [`EntityRecord`] covers them. Owners are stored by
//!   uuid+name, never by runtime id (runtime ids are per-session).
//! - Block edits were counted in the snapshot but never written.
//!   [`BlockEdit`] / [`BiomeOverride`] are the missing formats.
//! - A snapshot was several independent files with no commit point,
//!   so a crash left a mixed-generation set. [`write_snapshot_set`]
//!   writes data files first and a checksummed manifest last; the
//!   manifest rename is the commit point, [`verify_snapshot`] /
//!   [`recover_snapshot`] detect and heal a torn set.
//!
//! Std-only on purpose: the module compiles and tests standalone
//! (`rustc --edition 2021 --test src/persistence.rs`) and adds no
//! dependency to desktop/Android/Windows builds. It is mounted as
//! `crate::config::persistence` from config.rs until lib.rs grows a
//! top-level `pub mod persistence;` (then delete the mount in
//! config.rs; do not keep both, the types would be distinct).

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FORMAT_VERSION: u32 = 2;

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{}-{}-{}", std::process::id(), nanos, n)
}

/// CRC-32 (IEEE) of `data`; detects torn/corrupted saves. This is an
/// integrity check against crashes and bit-rot, not a MAC.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// FNV-1a 64, for short stable file-name suffixes only.
pub fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Make `name` safe as a single path component on Linux, Windows and
/// Android: separators/control/Windows-illegal chars become `_`,
/// `.`/`..`/empty become `fallback`, trailing dots/spaces (stripped
/// by Windows, causing collisions) are trimmed, reserved Windows
/// device names (CON, PRN, AUX, NUL, COM1-9, LPT1-9) are prefixed,
/// and the result is capped at 64 chars. Unicode letters (e.g. a
/// Persian level name) are kept.
pub fn safe_component(name: &str, fallback: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    out = out.trim_matches(|c| c == ' ' || c == '.').to_string();
    if out.is_empty() {
        return fallback.to_string();
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        out = format!("_{}", out);
    }
    if out.chars().count() > 64 {
        out = out.chars().take(64).collect();
        out = out.trim_end_matches(|c| c == ' ' || c == '.').to_string();
        if out.is_empty() {
            return fallback.to_string();
        }
    }
    out
}

/// True when `name` is already a single safe component (used to
/// validate snapshot file names before joining them to a directory).
pub fn is_safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).components().count() == 1
}

// ---------------------------------------------------------------------------
// Atomic writes, backups, recovery reads
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct AtomicOptions {
    /// Keep the previous contents as `<path>.bak` before replacing.
    pub backup: bool,
}

impl Default for AtomicOptions {
    fn default() -> Self {
        AtomicOptions { backup: true }
    }
}

pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".bak");
    PathBuf::from(s)
}

fn sync_dir(dir: &Path) {
    // Directory fsync makes the rename itself durable on Unix.
    // Windows has no equivalent std call; rename replacement there
    // is still atomic w.r.t. readers, just not power-loss durable.
    #[cfg(unix)]
    {
        if let Ok(f) = std::fs::File::open(dir) {
            let _ = f.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn write_temp_then_rename(
    dir: &Path,
    target: &Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "velors".to_string());
    let tmp = dir.join(format!(".{}.tmp-{}", file_name, unique_suffix()));
    let result = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)?;
        sync_dir(dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Replace `path` with `bytes` crash-safely: temp file in the same
/// directory + fsync + atomic rename + directory fsync. With
/// `options.backup`, the previous contents are first preserved as
/// `<path>.bak` (also atomically); if the backup fails, the target
/// is left untouched and the error is returned. Parent directories
/// are created as needed (a missing `players/` used to silently
/// swallow player saves).
pub fn atomic_write(
    path: &Path,
    bytes: &[u8],
    options: AtomicOptions,
) -> std::io::Result<()> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&dir)?;
    if options.backup {
        match std::fs::read(path) {
            Ok(previous) => {
                write_temp_then_rename(&dir, &backup_path(path), &previous)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    write_temp_then_rename(&dir, path, bytes)
}

pub fn atomic_write_str(
    path: &Path,
    text: &str,
    options: AtomicOptions,
) -> std::io::Result<()> {
    atomic_write(path, text.as_bytes(), options)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverySource {
    Main,
    Backup,
}

#[derive(Clone, Debug)]
pub struct Recovered {
    pub bytes: Vec<u8>,
    pub source: RecoverySource,
    /// Why the main file was rejected, when the backup was used.
    pub main_error: Option<String>,
}

/// Read `path`, validating the contents; on any failure (missing,
/// unreadable, invalid) fall back to `<path>.bak`. Returns `None`
/// only when neither copy validates; the caller decides whether
/// that means "fresh" (no files at all) or "corrupt" (see
/// [`any_copy_exists`]).
pub fn read_validated<F>(
    path: &Path,
    validate: F,
) -> Option<Recovered>
where
    F: Fn(&[u8]) -> Result<(), String>,
{
    let main_error = match std::fs::read(path) {
        Ok(bytes) => match validate(&bytes) {
            Ok(()) => {
                return Some(Recovered {
                    bytes,
                    source: RecoverySource::Main,
                    main_error: None,
                })
            }
            Err(e) => e,
        },
        Err(e) => e.to_string(),
    };
    let bak = backup_path(path);
    if let Ok(bytes) = std::fs::read(&bak) {
        if validate(&bytes).is_ok() {
            return Some(Recovered {
                bytes,
                source: RecoverySource::Backup,
                main_error: Some(main_error),
            });
        }
    }
    None
}

pub fn any_copy_exists(path: &Path) -> bool {
    path.exists() || backup_path(path).exists()
}

/// Move a corrupt file aside as `<path>.corrupt-<unix>` instead of
/// overwriting it, so the operator can inspect/repair it. Returns
/// the quarantine path.
pub fn quarantine(path: &Path) -> std::io::Result<PathBuf> {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".corrupt-{}", now_unix()));
    let dst = PathBuf::from(s);
    std::fs::rename(path, &dst)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(dst)
}

/// Remove leftover `.<name>.tmp-*` files from crashed atomic writes
/// in `dir` older than `max_age_seconds`. Call once at startup;
/// returns how many were removed. Never touches other files.
pub fn cleanup_stale_tmp(dir: &Path, max_age_seconds: u64) -> usize {
    let mut removed = 0;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with('.') && name.contains(".tmp-")) {
            continue;
        }
        let old_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| {
                t.elapsed().map(|d| d.as_secs() >= max_age_seconds)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if old_enough && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

// ---------------------------------------------------------------------------
// Single-instance lock (two servers on one world corrupt each other)
// ---------------------------------------------------------------------------

/// Held while the server runs; removes the lock file on drop, but
/// only if it still carries our token (never deletes a successor's
/// lock after a force-takeover).
pub struct InstanceLock {
    path: PathBuf,
    token: String,
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if let Ok(text) = std::fs::read_to_string(&self.path) {
            if text.contains(&self.token) {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

/// Acquire `<dir>/velors.lock` (create-new, so the check is atomic).
/// On contention the error names the recorded pid/start time; the
/// operator deletes the file manually if that process is gone —
/// std cannot portably test pid liveness, and auto-stealing a lock
/// from a live server is how worlds get corrupted.
pub fn acquire_instance_lock(dir: &Path) -> std::io::Result<InstanceLock> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("velors.lock");
    let token = unique_suffix();
    let body = format!(
        "pid={}\nstarted-unix={}\ntoken={}\n",
        std::process::id(),
        now_unix(),
        token
    );
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            f.write_all(body.as_bytes())?;
            f.sync_all()?;
            sync_dir(dir);
            Ok(InstanceLock { path, token })
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let holder = std::fs::read_to_string(&path)
                .unwrap_or_else(|_| "<unreadable>".to_string());
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "another velors instance holds {} ({}); if it is \
                     not running, delete the lock file",
                    path.display(),
                    holder.replace('\n', " ")
                ),
            ))
        }
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------
// Checksummed text envelope
// ---------------------------------------------------------------------------

/// Wrap a text payload with kind/version/length/CRC32 header lines.
pub fn wrap_envelope(kind: &str, payload: &str) -> String {
    format!(
        "# velors-persistence v{}\nkind={}\nbytes={}\ncrc32={:08x}\n---\n{}",
        FORMAT_VERSION,
        kind,
        payload.len(),
        crc32(payload.as_bytes()),
        payload
    )
}

/// Verify and unwrap. A payload without our header is returned as
/// legacy (`legacy = true`) so pre-envelope files keep loading;
/// a header with a bad length/checksum is an error (torn write),
/// which is what makes [`read_validated`] fall back to `.bak`.
pub fn unwrap_envelope(text: &str) -> Result<(String, bool), String> {
    let Some(rest) = text.strip_prefix("# velors-persistence v") else {
        return Ok((text.to_string(), true));
    };
    let Some((header, payload)) = rest.split_once("\n---\n") else {
        return Err("envelope header truncated".to_string());
    };
    let mut bytes: Option<usize> = None;
    let mut crc: Option<u32> = None;
    for line in header.lines().skip(1) {
        if let Some(v) = line.strip_prefix("bytes=") {
            bytes = v.trim().parse().ok();
        } else if let Some(v) = line.strip_prefix("crc32=") {
            crc = u32::from_str_radix(v.trim(), 16).ok();
        }
    }
    let (Some(bytes), Some(crc)) = (bytes, crc) else {
        return Err("envelope header missing bytes/crc32".to_string());
    };
    if payload.len() != bytes {
        return Err(format!(
            "envelope length mismatch: header {} actual {}",
            bytes,
            payload.len()
        ));
    }
    let actual = crc32(payload.as_bytes());
    if actual != crc {
        return Err(format!(
            "envelope crc32 mismatch: header {:08x} actual {:08x}",
            crc, actual
        ));
    }
    Ok((payload.to_string(), false))
}

// ---------------------------------------------------------------------------
// key=value codec (shared by all records)
// ---------------------------------------------------------------------------

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            '\t' => out.push_str("%09"),
            ',' => out.push_str("%2C"),
            '|' => out.push_str("%7C"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(n) =
                u8::from_str_radix(&value[i + 1..i + 3], 16)
            {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

type Kv = BTreeMap<String, String>;

fn parse_kv(text: &str) -> Kv {
    let mut map = Kv::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), unescape(v.trim()));
        }
    }
    map
}

fn render_kv(pairs: &[(String, String)]) -> String {
    let mut out = String::new();
    for (k, v) in pairs {
        out.push_str(k);
        out.push('=');
        out.push_str(&escape(v));
        out.push('\n');
    }
    out
}

fn get_f64(map: &Kv, key: &str) -> Option<f64> {
    map.get(key)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}
fn get_i64(map: &Kv, key: &str) -> Option<i64> {
    map.get(key).and_then(|v| v.parse().ok())
}
fn get_bool(map: &Kv, key: &str) -> Option<bool> {
    map.get(key).map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}
fn get_pos(map: &Kv, key: &str) -> Option<[f64; 3]> {
    let v = map.get(key)?;
    let mut it = v.split(',');
    let pos = [
        it.next()?.parse::<f64>().ok()?,
        it.next()?.parse::<f64>().ok()?,
        it.next()?.parse::<f64>().ok()?,
    ];
    pos.iter().all(|n| n.is_finite()).then_some(pos)
}
fn fmt_pos(p: [f64; 3]) -> String {
    format!("{},{},{}", p[0], p[1], p[2])
}
fn fmt_block_pos(p: [i32; 3]) -> String {
    format!("{},{},{}", p[0], p[1], p[2])
}
fn parse_block_pos(v: &str) -> Option<[i32; 3]> {
    let mut it = v.split(',');
    Some([
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ])
}

/// Lists need their items' commas to survive both render_kv's and
/// parse_kv's escape layers, so each item is escaped twice here
/// (three layers total on disk) and unescaped twice in take_list.
fn push_list(pairs: &mut Vec<(String, String)>, key: &str, items: &[String]) {
    let joined = items
        .iter()
        .map(|s| escape(&escape(s)))
        .collect::<Vec<_>>()
        .join(",");
    pairs.push((key.to_string(), joined));
}
fn take_list(map: &Kv, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(v) if !v.is_empty() => {
            v.split(',').map(|s| unescape(&unescape(s))).collect()
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Items (shared by player inventory and entity equipment)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemRecord {
    pub name: String,
    pub count: i32,
    pub meta: u32,
    /// Side-table damage (Inventory.damage), 0 = undamaged.
    pub damage: i64,
    /// (enchant name, level) from Inventory.enchantments.
    pub enchants: Vec<(String, i32)>,
    /// Anvil custom name (server item_names side table).
    pub custom_name: Option<String>,
}

impl ItemRecord {
    fn encode(&self) -> String {
        let ench = self
            .enchants
            .iter()
            .map(|(n, l)| format!("{}:{}", escape(n), l))
            .collect::<Vec<_>>()
            .join(",");
        // Fields are escaped individually; render_kv escapes the
        // whole value again, parse_kv undoes one layer.
        format!(
            "{}|{}|{}|{}|{}|{}",
            escape(&self.name),
            self.count,
            self.meta,
            self.damage,
            ench,
            escape(self.custom_name.as_deref().unwrap_or(""))
        )
    }
    fn decode(value: &str) -> Option<ItemRecord> {
        // Legacy tolerance: a bare item name means count 1.
        let mut f = value.split('|');
        let name = unescape(f.next()?);
        if name.is_empty() {
            return None;
        }
        let count: i32 = f.next().and_then(|v| v.parse().ok()).unwrap_or(1);
        if count <= 0 {
            return None;
        }
        let meta: u32 = f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let damage: i64 =
            f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let enchants = f
            .next()
            .map(|v| {
                v.split(',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| {
                        let (n, l) = s.rsplit_once(':')?;
                        Some((unescape(n), l.parse().ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let custom = f.next().map(unescape).filter(|s| !s.is_empty());
        Some(ItemRecord {
            name,
            count,
            meta,
            damage,
            enchants,
            custom_name: custom,
        })
    }
}

fn push_slots(
    pairs: &mut Vec<(String, String)>,
    prefix: &str,
    slots: &[Option<ItemRecord>],
) {
    for (i, slot) in slots.iter().enumerate() {
        if let Some(item) = slot {
            pairs.push((format!("{}.{}", prefix, i), item.encode()));
        }
    }
}

fn take_slots(map: &Kv, prefix: &str, count: usize) -> Vec<Option<ItemRecord>> {
    let mut out = vec![None; count];
    for (i, slot) in out.iter_mut().enumerate() {
        if let Some(v) = map.get(&format!("{}.{}", prefix, i)) {
            *slot = ItemRecord::decode(v);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Player record
// ---------------------------------------------------------------------------

/// Complete player state. Mirrors `Player` + `PlayerState` +
/// `Inventory` side tables; session-only state (windows, chunk
/// queues, riding, blocking) is deliberately absent.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerRecord {
    pub username: String,
    /// 32 lowercase hex chars; empty/all-zero for offline legacy.
    pub uuid_hex: String,
    pub gamemode: i32,
    pub dimension: i32,
    pub position: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub flying: bool,
    pub health: f64,
    pub hunger: f64,
    pub saturation: f64,
    pub exhaustion: f64,
    pub absorption: f64,
    pub xp_total: i64,
    pub air_ticks: i32,
    pub fire_ticks: i64,
    pub selected_slot: usize,
    pub spawnpoint: Option<([f64; 3], i32)>,
    pub dimension_positions: Vec<(i32, [f64; 3])>,
    /// (effect name, amplifier, ticks left)
    pub effects: Vec<(String, i32, i64)>,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub advancements: Vec<String>,
    pub recipes: Vec<String>,
    pub enchant_seed: i64,
    pub time_since_rest_ticks: u64,
    pub inventory: Vec<Option<ItemRecord>>, // 36
    pub armor: Vec<Option<ItemRecord>>,     // 4
    pub offhand: Vec<Option<ItemRecord>>,   // 1
    pub cursor: Option<ItemRecord>,
    pub crafting: Vec<Option<ItemRecord>>, // 4
    pub bundle: Vec<ItemRecord>,
    pub saved_unix: u64,
    /// Unknown keys from a newer format, preserved on re-save.
    pub extra: Vec<(String, String)>,
}

impl Default for PlayerRecord {
    fn default() -> Self {
        PlayerRecord {
            username: String::new(),
            uuid_hex: String::new(),
            gamemode: 0,
            dimension: 0,
            position: [0.5, 64.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            flying: false,
            health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            absorption: 0.0,
            xp_total: 0,
            air_ticks: 300,
            fire_ticks: 0,
            selected_slot: 0,
            spawnpoint: None,
            dimension_positions: Vec::new(),
            effects: Vec::new(),
            tags: Vec::new(),
            team: None,
            advancements: Vec::new(),
            recipes: Vec::new(),
            enchant_seed: 0,
            time_since_rest_ticks: 0,
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            bundle: Vec::new(),
            saved_unix: 0,
            extra: Vec::new(),
        }
    }
}

const PLAYER_KNOWN_PREFIXES: &[&str] = &[
    "version", "username", "uuid", "gamemode", "dimension", "position",
    "yaw", "pitch", "head-yaw", "flying", "health", "hunger",
    "saturation", "exhaustion", "absorption", "xp-total", "air-ticks",
    "fire-ticks", "selected-slot", "spawnpoint", "spawnpoint-dimension",
    "dimension-position.", "effect.", "tags", "team", "advancements",
    "recipes", "enchant-seed", "time-since-rest", "inventory.",
    "armor.", "offhand.", "cursor", "crafting.", "bundle.",
    "saved-unix",
];

impl PlayerRecord {
    pub fn encode(&self) -> String {
        let mut p: Vec<(String, String)> = Vec::new();
        let mut kv = |k: &str, v: String| p.push((k.to_string(), v));
        kv("version", FORMAT_VERSION.to_string());
        kv("username", self.username.clone());
        kv("uuid", self.uuid_hex.clone());
        kv("gamemode", self.gamemode.to_string());
        kv("dimension", self.dimension.to_string());
        kv("position", fmt_pos(self.position));
        kv("yaw", self.yaw.to_string());
        kv("pitch", self.pitch.to_string());
        kv("head-yaw", self.head_yaw.to_string());
        kv("flying", (self.flying as u8).to_string());
        kv("health", self.health.to_string());
        kv("hunger", self.hunger.to_string());
        kv("saturation", self.saturation.to_string());
        kv("exhaustion", self.exhaustion.to_string());
        kv("absorption", self.absorption.to_string());
        kv("xp-total", self.xp_total.to_string());
        kv("air-ticks", self.air_ticks.to_string());
        kv("fire-ticks", self.fire_ticks.to_string());
        kv("selected-slot", self.selected_slot.to_string());
        if let Some((pos, dim)) = self.spawnpoint {
            kv("spawnpoint", fmt_pos(pos));
            kv("spawnpoint-dimension", dim.to_string());
        }
        for (dim, pos) in &self.dimension_positions {
            kv(&format!("dimension-position.{}", dim), fmt_pos(*pos));
        }
        for (i, (name, amp, ticks)) in self.effects.iter().enumerate() {
            kv(
                &format!("effect.{}", i),
                format!("{}|{}|{}", escape(name), amp, ticks),
            );
        }
        kv("enchant-seed", self.enchant_seed.to_string());
        kv("time-since-rest", self.time_since_rest_ticks.to_string());
        kv("saved-unix", self.saved_unix.to_string());
        if let Some(team) = &self.team {
            kv("team", team.clone());
        }
        push_list(&mut p, "tags", &self.tags);
        push_list(&mut p, "advancements", &self.advancements);
        push_list(&mut p, "recipes", &self.recipes);
        push_slots(&mut p, "inventory", &self.inventory);
        push_slots(&mut p, "armor", &self.armor);
        push_slots(&mut p, "offhand", &self.offhand);
        push_slots(&mut p, "crafting", &self.crafting);
        if let Some(cursor) = &self.cursor {
            p.push(("cursor".to_string(), cursor.encode()));
        }
        for (i, item) in self.bundle.iter().enumerate() {
            p.push((format!("bundle.{}", i), item.encode()));
        }
        for (k, v) in &self.extra {
            p.push((k.clone(), v.clone()));
        }
        wrap_envelope("player", &render_kv(&p))
    }

    /// Decode v2 (enveloped) and legacy v1 (plain key=value with
    /// username/uuid/gamemode/health/hunger/dimension/position).
    /// Invalid numbers fall back to defaults field-by-field; a
    /// missing username or a non-finite position is an error.
    pub fn decode(text: &str) -> Result<PlayerRecord, String> {
        let (payload, _legacy) = unwrap_envelope(text)?;
        let map = parse_kv(&payload);
        let username = map
            .get("username")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "player record missing username".to_string())?;
        let mut rec = PlayerRecord {
            username,
            uuid_hex: map.get("uuid").cloned().unwrap_or_default(),
            ..PlayerRecord::default()
        };
        rec.gamemode = get_i64(&map, "gamemode").unwrap_or(0).clamp(0, 3) as i32;
        rec.dimension =
            get_i64(&map, "dimension").unwrap_or(0).clamp(0, 2) as i32;
        if let Some(pos) = get_pos(&map, "position") {
            rec.position = pos;
        } else if map.contains_key("position") {
            return Err("player record position is not finite".to_string());
        }
        rec.yaw = get_f64(&map, "yaw").unwrap_or(0.0);
        rec.pitch = get_f64(&map, "pitch").unwrap_or(0.0).clamp(-90.0, 90.0);
        rec.head_yaw = get_f64(&map, "head-yaw").unwrap_or(rec.yaw);
        rec.flying = get_bool(&map, "flying").unwrap_or(false);
        rec.health = get_f64(&map, "health").unwrap_or(20.0).clamp(0.0, 1024.0);
        rec.hunger = get_f64(&map, "hunger").unwrap_or(20.0).clamp(0.0, 20.0);
        rec.saturation =
            get_f64(&map, "saturation").unwrap_or(5.0).clamp(0.0, 20.0);
        rec.exhaustion =
            get_f64(&map, "exhaustion").unwrap_or(0.0).clamp(0.0, 40.0);
        rec.absorption =
            get_f64(&map, "absorption").unwrap_or(0.0).clamp(0.0, 1024.0);
        rec.xp_total = get_i64(&map, "xp-total").unwrap_or(0).max(0);
        rec.air_ticks =
            get_i64(&map, "air-ticks").unwrap_or(300).clamp(-20, 300) as i32;
        rec.fire_ticks = get_i64(&map, "fire-ticks").unwrap_or(0).max(0);
        rec.selected_slot = (get_i64(&map, "selected-slot").unwrap_or(0)
            .clamp(0, 8)) as usize;
        if let Some(pos) = get_pos(&map, "spawnpoint") {
            let dim = get_i64(&map, "spawnpoint-dimension")
                .unwrap_or(0)
                .clamp(0, 2) as i32;
            rec.spawnpoint = Some((pos, dim));
        }
        for dim in 0..3 {
            if let Some(pos) =
                get_pos(&map, &format!("dimension-position.{}", dim))
            {
                rec.dimension_positions.push((dim, pos));
            }
        }
        for i in 0..256 {
            let Some(v) = map.get(&format!("effect.{}", i)) else {
                break;
            };
            let mut f = v.split('|');
            if let (Some(name), Some(amp), Some(ticks)) = (
                f.next().map(unescape),
                f.next().and_then(|s| s.parse::<i32>().ok()),
                f.next().and_then(|s| s.parse::<i64>().ok()),
            ) {
                if ticks > 0 {
                    rec.effects.push((name, amp.clamp(0, 255), ticks));
                }
            }
        }
        rec.tags = take_list(&map, "tags");
        rec.advancements = take_list(&map, "advancements");
        rec.recipes = take_list(&map, "recipes");
        rec.team = map.get("team").cloned().filter(|s| !s.is_empty());
        rec.enchant_seed = get_i64(&map, "enchant-seed").unwrap_or(0);
        rec.time_since_rest_ticks =
            get_i64(&map, "time-since-rest").unwrap_or(0).max(0) as u64;
        rec.saved_unix = get_i64(&map, "saved-unix").unwrap_or(0).max(0) as u64;
        rec.inventory = take_slots(&map, "inventory", 36);
        rec.armor = take_slots(&map, "armor", 4);
        rec.offhand = take_slots(&map, "offhand", 1);
        rec.crafting = take_slots(&map, "crafting", 4);
        rec.cursor = map.get("cursor").and_then(|v| ItemRecord::decode(v));
        for i in 0..1024 {
            let Some(v) = map.get(&format!("bundle.{}", i)) else {
                break;
            };
            if let Some(item) = ItemRecord::decode(v) {
                rec.bundle.push(item);
            }
        }
        rec.extra = map
            .iter()
            .filter(|(k, _)| {
                !PLAYER_KNOWN_PREFIXES
                    .iter()
                    .any(|pre| k.as_str() == *pre || k.starts_with(pre))
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(rec)
    }
}

/// Collision-free player file name: sanitised username + 8 hex of
/// the uuid (or of a username hash for offline/legacy players).
/// The old `<sanitised>.txt` scheme collided for names differing
/// only in punctuation or case (the latter on Windows/macOS).
pub fn player_file_name(username: &str, uuid_hex: &str) -> String {
    let uuid_clean: String = uuid_hex
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_lowercase();
    let suffix = if uuid_clean.len() >= 8
        && uuid_clean.chars().any(|c| c != '0')
    {
        uuid_clean[..8].to_string()
    } else {
        format!(
            "{:08x}",
            (fnv1a64(username.to_ascii_lowercase().as_bytes()) >> 32) as u32
        )
    };
    format!("{}-{}.txt", safe_component(username, "player"), suffix)
}

/// Pre-v2 file name, for migration reads.
pub fn legacy_player_file_name(username: &str) -> String {
    let safe: String = username
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    format!("{}.txt", safe)
}

pub fn save_player(
    players_dir: &Path,
    record: &PlayerRecord,
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = players_dir
        .join(player_file_name(&record.username, &record.uuid_hex));
    atomic_write_str(&path, &record.encode(), options)?;
    Ok(path)
}

/// Load a player, healing from `.bak` when the main file is torn,
/// and falling back to the legacy file name. `Ok(None)` = no save
/// exists (new player); `Err` = a save exists but neither copy
/// decodes (caller should quarantine, not silently reset).
pub fn load_player(
    players_dir: &Path,
    username: &str,
    uuid_hex: &str,
) -> Result<Option<(PlayerRecord, RecoverySource)>, String> {
    let path = players_dir.join(player_file_name(username, uuid_hex));
    let validate = |bytes: &[u8]| -> Result<(), String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "not utf-8".to_string())?;
        PlayerRecord::decode(text).map(|_| ())
    };
    if let Some(found) = read_validated(&path, validate) {
        let text = String::from_utf8_lossy(&found.bytes).into_owned();
        let record = PlayerRecord::decode(&text)?;
        if found.source == RecoverySource::Backup {
            // Heal the main file so the next crash still has a bak.
            let _ = atomic_write(&path, &found.bytes, AtomicOptions {
                backup: false,
            });
        }
        return Ok(Some((record, found.source)));
    }
    if any_copy_exists(&path) {
        return Err(format!(
            "player save {} exists but neither it nor its .bak decodes",
            path.display()
        ));
    }
    let legacy = players_dir.join(legacy_player_file_name(username));
    if legacy != path {
        if let Ok(text) = std::fs::read_to_string(&legacy) {
            let record = PlayerRecord::decode(&text)?;
            return Ok(Some((record, RecoverySource::Main)));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Entity / villager / tamed records
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TradeOfferRecord {
    pub level: u8,
    pub buy: String,
    pub buy_count: i32,
    pub buy_b: Option<String>,
    pub buy_b_count: i32,
    pub sell: String,
    pub sell_count: i32,
    pub enchant: Option<(String, i32)>,
    pub uses: i32,
    pub max_uses: i32,
    pub demand: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VillagerRecord {
    pub profession: String,
    pub level: u8,
    pub xp: i32,
    pub locked: bool,
    pub bed: Option<[i32; 3]>,
    pub workstation: Option<[i32; 3]>,
    pub bell: Option<[i32; 3]>,
    pub seeds: i32,
    pub trade_seed: u64,
    /// 072-villager-skins (legacy files: plains / seed roll).
    pub biome: String,
    pub skin_id: i32,
    pub food_level: i32,
    pub restocks_today: u8,
    pub last_restock_day: i64,
    pub offers: Vec<TradeOfferRecord>,
    /// (player uuid hex, gossip values by GossipType index)
    pub gossips: Vec<(String, [i32; 5])>,
}

impl Default for VillagerRecord {
    fn default() -> Self {
        VillagerRecord {
            profession: "none".to_string(),
            level: 1,
            xp: 0,
            locked: false,
            bed: None,
            workstation: None,
            bell: None,
            seeds: 0,
            trade_seed: 0,
            biome: "plains".to_string(),
            skin_id: 0,
            food_level: 0,
            restocks_today: 0,
            last_restock_day: -1,
            offers: Vec::new(),
            gossips: Vec::new(),
        }
    }
}

/// One persisted mob. Transient AI (path, target, goal, brain
/// memories, cooldowns) is intentionally not stored; everything a
/// player can observe or own is.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityRecord {
    /// Stable across restarts (caller-minted, e.g. uuid hex).
    /// Runtime ids must never be persisted.
    pub stable_id: String,
    pub kind: String,
    pub dimension: i32,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub health: f64,
    pub max_health: f64,
    pub baby: bool,
    pub growth: u64,
    pub persistent: bool,
    pub natural: bool,
    pub custom_name: Option<String>,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub color: i32,
    pub variant: i32,
    pub size: i32,
    pub scale: f64,
    pub sheared: bool,
    pub angry: bool,
    pub sitting: bool,
    pub saddled: bool,
    pub chested: bool,
    pub armored: bool,
    pub charged: bool,
    pub temper: i32,
    pub move_speed_mult: f64,
    pub jump_strength: f64,
    pub held_item: Option<ItemRecord>,
    pub armor: Vec<Option<ItemRecord>>, // 4
    pub held_block: Option<String>,
    pub xp_value: i32,
    pub home: [f64; 3],
    /// Tamed/broken owner by uuid+name (never runtime id).
    pub owner_uuid: Option<String>,
    pub owner_name: Option<String>,
    pub leashed_by_uuid: Option<String>,
    pub leashed_by_name: Option<String>,
    /// `velors:struct=<key>` materialisation key, when any.
    pub structure_key: Option<String>,
    pub villager: Option<VillagerRecord>,
    pub extra: Vec<(String, String)>,
}

impl Default for EntityRecord {
    fn default() -> Self {
        EntityRecord {
            stable_id: String::new(),
            kind: String::new(),
            dimension: 0,
            position: [0.0; 3],
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            health: 20.0,
            max_health: 20.0,
            baby: false,
            growth: 0,
            persistent: false,
            natural: false,
            custom_name: None,
            tags: Vec::new(),
            team: None,
            color: 0,
            variant: 0,
            size: 2,
            scale: 1.0,
            sheared: false,
            angry: false,
            sitting: false,
            saddled: false,
            chested: false,
            armored: false,
            charged: false,
            temper: 0,
            move_speed_mult: 1.0,
            jump_strength: 0.7,
            held_item: None,
            armor: vec![None; 4],
            held_block: None,
            xp_value: 0,
            home: [0.0; 3],
            owner_uuid: None,
            owner_name: None,
            leashed_by_uuid: None,
            leashed_by_name: None,
            structure_key: None,
            villager: None,
            extra: Vec::new(),
        }
    }
}

impl EntityRecord {
    pub fn is_tamed(&self) -> bool {
        self.owner_uuid.is_some()
            || self.owner_name.is_some()
            || self.tags.iter().any(|t| t == "velors:tamed")
    }

    /// Vanilla-ish persistence gate: named, tamed, leashed, saddled,
    /// villager, structure and explicitly persistent mobs survive;
    /// plain natural spawns despawn instead of bloating the save.
    pub fn persist_worthy(&self) -> bool {
        self.persistent
            || self.is_tamed()
            || self.custom_name.is_some()
            || self.leashed_by_uuid.is_some()
            || self.leashed_by_name.is_some()
            || self.saddled
            || self.chested
            || self.villager.is_some()
            || self.structure_key.is_some()
    }

    fn encode_pairs(&self) -> Vec<(String, String)> {
        let mut p: Vec<(String, String)> = Vec::new();
        macro_rules! kv { ($k:expr, $v:expr $(,)?) => { p.push(($k.to_string(), $v)) } }
        kv!("stable-id", self.stable_id.clone());
        kv!("kind", self.kind.clone());
        kv!("dimension", self.dimension.to_string());
        kv!("position", fmt_pos(self.position));
        kv!("velocity", fmt_pos(self.velocity));
        kv!("yaw", self.yaw.to_string());
        kv!("pitch", self.pitch.to_string());
        kv!("head-yaw", self.head_yaw.to_string());
        kv!("health", self.health.to_string());
        kv!("max-health", self.max_health.to_string());
        kv!("baby", (self.baby as u8).to_string());
        kv!("growth", self.growth.to_string());
        kv!("persistent", (self.persistent as u8).to_string());
        kv!("natural", (self.natural as u8).to_string());
        if let Some(n) = &self.custom_name {
            kv!("custom-name", n.clone());
        }
        if let Some(t) = &self.team {
            kv!("team", t.clone());
        }
        kv!("color", self.color.to_string());
        kv!("variant", self.variant.to_string());
        kv!("size", self.size.to_string());
        kv!("scale", self.scale.to_string());
        kv!("sheared", (self.sheared as u8).to_string());
        kv!("angry", (self.angry as u8).to_string());
        kv!("sitting", (self.sitting as u8).to_string());
        kv!("saddled", (self.saddled as u8).to_string());
        kv!("chested", (self.chested as u8).to_string());
        kv!("armored", (self.armored as u8).to_string());
        kv!("charged", (self.charged as u8).to_string());
        kv!("temper", self.temper.to_string());
        kv!("move-speed-mult", self.move_speed_mult.to_string());
        kv!("jump-strength", self.jump_strength.to_string());
        if let Some(item) = &self.held_item {
            p.push(("held-item".to_string(), item.encode()));
        }
        push_slots(&mut p, "armor", &self.armor);
        if let Some(b) = &self.held_block {
            kv!("held-block", b.clone());
        }
        kv!("xp-value", self.xp_value.to_string());
        kv!("home", fmt_pos(self.home));
        if let Some(v) = &self.owner_uuid {
            kv!("owner-uuid", v.clone());
        }
        if let Some(v) = &self.owner_name {
            kv!("owner-name", v.clone());
        }
        if let Some(v) = &self.leashed_by_uuid {
            kv!("leashed-by-uuid", v.clone());
        }
        if let Some(v) = &self.leashed_by_name {
            kv!("leashed-by-name", v.clone());
        }
        if let Some(v) = &self.structure_key {
            kv!("structure-key", v.clone());
        }
        push_list(&mut p, "tags", &self.tags);
        if let Some(v) = &self.villager {
            kv!("villager.profession", v.profession.clone());
            kv!("villager.level", v.level.to_string());
            kv!("villager.xp", v.xp.to_string());
            kv!("villager.locked", (v.locked as u8).to_string());
            if let Some(b) = v.bed {
                kv!("villager.bed", fmt_block_pos(b));
            }
            if let Some(b) = v.workstation {
                kv!("villager.workstation", fmt_block_pos(b));
            }
            if let Some(b) = v.bell {
                kv!("villager.bell", fmt_block_pos(b));
            }
            kv!("villager.seeds", v.seeds.to_string());
            kv!("villager.trade-seed", v.trade_seed.to_string());
            kv!("villager.biome", v.biome.clone());
            kv!("villager.skin-id", v.skin_id.to_string());
            kv!("villager.food-level", v.food_level.to_string());
            kv!("villager.restocks-today", v.restocks_today.to_string());
            kv!("villager.last-restock-day", v.last_restock_day.to_string());
            for (i, o) in v.offers.iter().enumerate() {
                let ench = o
                    .enchant
                    .as_ref()
                    .map(|(n, l)| format!("{}:{}", escape(n), l))
                    .unwrap_or_default();
                p.push((
                    format!("villager.offer.{}", i),
                    format!(
                        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                        o.level,
                        escape(&o.buy),
                        o.buy_count,
                        escape(o.buy_b.as_deref().unwrap_or("")),
                        o.buy_b_count,
                        escape(&o.sell),
                        o.sell_count,
                        ench,
                        o.uses,
                        o.max_uses,
                        o.demand
                    ),
                ));
            }
            for (uuid, values) in &v.gossips {
                kv!(
                    &format!("villager.gossip.{}", uuid),
                    values
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }
        }
        for (k, v) in &self.extra {
            p.push((k.clone(), v.clone()));
        }
        p
    }

    fn decode_map(map: &Kv) -> Result<EntityRecord, String> {
        let kind = map
            .get("kind")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "entity record missing kind".to_string())?;
        let position = get_pos(map, "position")
            .ok_or_else(|| "entity record position invalid".to_string())?;
        let mut rec = EntityRecord {
            kind,
            position,
            home: position,
            ..EntityRecord::default()
        };
        rec.stable_id = map.get("stable-id").cloned().unwrap_or_default();
        rec.dimension =
            get_i64(map, "dimension").unwrap_or(0).clamp(0, 2) as i32;
        rec.velocity = get_pos(map, "velocity").unwrap_or([0.0; 3]);
        rec.yaw = get_f64(map, "yaw").unwrap_or(0.0);
        rec.pitch = get_f64(map, "pitch").unwrap_or(0.0);
        rec.head_yaw = get_f64(map, "head-yaw").unwrap_or(rec.yaw);
        rec.max_health =
            get_f64(map, "max-health").unwrap_or(20.0).clamp(1.0, 100_000.0);
        rec.health =
            get_f64(map, "health").unwrap_or(rec.max_health)
                .clamp(0.0, rec.max_health);
        rec.baby = get_bool(map, "baby").unwrap_or(false);
        rec.growth = get_i64(map, "growth").unwrap_or(0).max(0) as u64;
        rec.persistent = get_bool(map, "persistent").unwrap_or(false);
        rec.natural = get_bool(map, "natural").unwrap_or(false);
        rec.custom_name =
            map.get("custom-name").cloned().filter(|s| !s.is_empty());
        rec.team = map.get("team").cloned().filter(|s| !s.is_empty());
        rec.color = get_i64(map, "color").unwrap_or(0) as i32;
        rec.variant = get_i64(map, "variant").unwrap_or(0) as i32;
        rec.size = get_i64(map, "size").unwrap_or(2).clamp(1, 64) as i32;
        rec.scale = get_f64(map, "scale").unwrap_or(1.0).clamp(0.01, 100.0);
        rec.sheared = get_bool(map, "sheared").unwrap_or(false);
        rec.angry = get_bool(map, "angry").unwrap_or(false);
        rec.sitting = get_bool(map, "sitting").unwrap_or(false);
        rec.saddled = get_bool(map, "saddled").unwrap_or(false);
        rec.chested = get_bool(map, "chested").unwrap_or(false);
        rec.armored = get_bool(map, "armored").unwrap_or(false);
        rec.charged = get_bool(map, "charged").unwrap_or(false);
        rec.temper = get_i64(map, "temper").unwrap_or(0).clamp(0, 100) as i32;
        rec.move_speed_mult =
            get_f64(map, "move-speed-mult").unwrap_or(1.0).clamp(0.01, 10.0);
        rec.jump_strength =
            get_f64(map, "jump-strength").unwrap_or(0.7).clamp(0.0, 10.0);
        rec.held_item =
            map.get("held-item").and_then(|v| ItemRecord::decode(v));
        rec.armor = take_slots(map, "armor", 4);
        rec.held_block =
            map.get("held-block").cloned().filter(|s| !s.is_empty());
        rec.xp_value = get_i64(map, "xp-value").unwrap_or(0) as i32;
        rec.home = get_pos(map, "home").unwrap_or(position);
        rec.owner_uuid =
            map.get("owner-uuid").cloned().filter(|s| !s.is_empty());
        rec.owner_name =
            map.get("owner-name").cloned().filter(|s| !s.is_empty());
        rec.leashed_by_uuid =
            map.get("leashed-by-uuid").cloned().filter(|s| !s.is_empty());
        rec.leashed_by_name =
            map.get("leashed-by-name").cloned().filter(|s| !s.is_empty());
        rec.structure_key =
            map.get("structure-key").cloned().filter(|s| !s.is_empty());
        rec.tags = take_list(map, "tags");
        if map.contains_key("villager.profession") {
            let mut v = VillagerRecord {
                profession: map
                    .get("villager.profession")
                    .cloned()
                    .unwrap_or_else(|| "none".to_string()),
                ..VillagerRecord::default()
            };
            v.level = get_i64(map, "villager.level")
                .unwrap_or(1)
                .clamp(1, 5) as u8;
            v.xp = get_i64(map, "villager.xp").unwrap_or(0) as i32;
            v.locked = get_bool(map, "villager.locked").unwrap_or(false);
            v.bed = map.get("villager.bed").and_then(|s| parse_block_pos(s));
            v.workstation = map
                .get("villager.workstation")
                .and_then(|s| parse_block_pos(s));
            v.bell =
                map.get("villager.bell").and_then(|s| parse_block_pos(s));
            v.seeds = get_i64(map, "villager.seeds").unwrap_or(0) as i32;
            v.trade_seed = map
                .get("villager.trade-seed")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            v.biome = map.get("villager.biome").cloned()
                .unwrap_or_else(|| "plains".to_string());
            v.skin_id = get_i64(map, "villager.skin-id")
                .unwrap_or(0) as i32;
            v.food_level =
                get_i64(map, "villager.food-level").unwrap_or(0) as i32;
            v.restocks_today = get_i64(map, "villager.restocks-today")
                .unwrap_or(0)
                .clamp(0, 255) as u8;
            v.last_restock_day =
                get_i64(map, "villager.last-restock-day").unwrap_or(-1);
            for i in 0..1024 {
                let Some(raw) = map.get(&format!("villager.offer.{}", i))
                else {
                    break;
                };
                let f: Vec<&str> = raw.split('|').collect();
                if f.len() < 11 {
                    continue;
                }
                let enchant = f[7].rsplit_once(':').and_then(|(n, l)| {
                    l.parse::<i32>().ok().map(|l| (unescape(n), l))
                });
                v.offers.push(TradeOfferRecord {
                    level: f[0].parse().unwrap_or(1),
                    buy: unescape(f[1]),
                    buy_count: f[2].parse().unwrap_or(1),
                    buy_b: Some(unescape(f[3])).filter(|s| !s.is_empty()),
                    buy_b_count: f[4].parse().unwrap_or(0),
                    sell: unescape(f[5]),
                    sell_count: f[6].parse().unwrap_or(1),
                    enchant,
                    uses: f[8].parse().unwrap_or(0),
                    max_uses: f[9].parse().unwrap_or(0),
                    demand: f[10].parse().unwrap_or(0),
                });
            }
            for (k, raw) in map.iter() {
                if let Some(uuid) = k.strip_prefix("villager.gossip.") {
                    let values: Vec<i32> = raw
                        .split(',')
                        .map(|s| s.parse().unwrap_or(0))
                        .collect();
                    if values.len() == 5 {
                        v.gossips.push((
                            uuid.to_string(),
                            [values[0], values[1], values[2], values[3],
                             values[4]],
                        ));
                    }
                }
            }
            v.gossips.sort();
            rec.villager = Some(v);
        }
        const KNOWN: &[&str] = &[
            "stable-id", "kind", "dimension", "position", "velocity",
            "yaw", "pitch", "head-yaw", "health", "max-health", "baby",
            "growth", "persistent", "natural", "custom-name", "team",
            "color", "variant", "size", "scale", "sheared", "angry",
            "sitting", "saddled", "chested", "armored", "charged",
            "temper", "move-speed-mult", "jump-strength", "held-item",
            "armor.", "held-block", "xp-value", "home", "owner-uuid",
            "owner-name", "leashed-by-uuid", "leashed-by-name",
            "structure-key", "tags", "villager.",
        ];
        rec.extra = map
            .iter()
            .filter(|(k, _)| {
                !KNOWN.iter().any(|pre| {
                    k.as_str() == *pre || k.starts_with(pre)
                })
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(rec)
    }
}

pub fn encode_entities(records: &[EntityRecord]) -> String {
    let mut payload = format!("version={}\ncount={}\n", FORMAT_VERSION, records.len());
    for rec in records {
        payload.push_str("[entity]\n");
        payload.push_str(&render_kv(&rec.encode_pairs()));
    }
    wrap_envelope("entities", &payload)
}

/// Decode an entities file. Bad records are skipped and reported,
/// never fatal to the rest; a torn envelope is fatal (so the
/// caller falls back to `.bak` instead of loading half a world).
pub fn decode_entities(
    text: &str,
) -> Result<(Vec<EntityRecord>, Vec<String>), String> {
    let (payload, legacy) = unwrap_envelope(text)?;
    if legacy {
        // Pre-v2 structure-mobs.txt TSV.
        return Ok((decode_legacy_structure_mobs(&payload), Vec::new()));
    }
    let mut records = Vec::new();
    let mut errors = Vec::new();
    let mut section = String::new();
    let mut sections: Vec<String> = Vec::new();
    for line in payload.lines() {
        if line.trim() == "[entity]" {
            if !section.is_empty() {
                sections.push(std::mem::take(&mut section));
            }
        } else if !sections.is_empty() || !section.is_empty()
            || line.contains('=')
        {
            // Header lines (version/count) land in the first
            // section buffer and are ignored by decode_map unless
            // they precede the first [entity]; guard below.
            section.push_str(line);
            section.push('\n');
        }
    }
    if !section.is_empty() {
        sections.push(section);
    }
    // First buffer may be just the file header.
    if let Some(first) = sections.first() {
        if !first.contains("kind=") {
            sections.remove(0);
        }
    }
    for (i, sec) in sections.iter().enumerate() {
        match EntityRecord::decode_map(&parse_kv(sec)) {
            Ok(rec) => records.push(rec),
            Err(e) => errors.push(format!("entity {}: {}", i, e)),
        }
    }
    Ok((records, errors))
}

/// Migrate the old TSV `structure-mobs.txt`
/// (key, kind, dim, x, y, z, baby, persistent, profession, home,
/// work, bell) into records.
pub fn decode_legacy_structure_mobs(text: &str) -> Vec<EntityRecord> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        let (Ok(dim), Ok(x), Ok(y), Ok(z)) = (
            f[2].parse::<i32>(),
            f[3].parse::<f64>(),
            f[4].parse::<f64>(),
            f[5].parse::<f64>(),
        ) else {
            continue;
        };
        if ![x, y, z].iter().all(|n| n.is_finite()) {
            continue;
        }
        let mut rec = EntityRecord {
            kind: f[1].to_string(),
            dimension: dim.clamp(0, 2),
            position: [x, y, z],
            home: [x, y, z],
            baby: f[6] == "1",
            persistent: f[7] == "1",
            structure_key: Some(f[0].to_string()),
            tags: vec![format!("velors:struct={}", f[0])],
            ..EntityRecord::default()
        };
        let profession = f.get(8).copied().unwrap_or("");
        if !profession.is_empty() || f.len() > 9 {
            rec.villager = Some(VillagerRecord {
                profession: if profession.is_empty() {
                    "none".to_string()
                } else {
                    profession.to_string()
                },
                bed: f.get(9).and_then(|s| parse_block_pos(s)),
                workstation: f.get(10).and_then(|s| parse_block_pos(s)),
                bell: f.get(11).and_then(|s| parse_block_pos(s)),
                ..VillagerRecord::default()
            });
        }
        out.push(rec);
    }
    out
}

// ---------------------------------------------------------------------------
// Block edits + biome overrides (previously never persisted)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockEdit {
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub runtime_id: i32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BiomeOverride {
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub biome: i32,
}

pub fn encode_block_edits(
    edits: &[BlockEdit],
    biomes: &[BiomeOverride],
) -> String {
    let mut sorted: Vec<&BlockEdit> = edits.iter().collect();
    sorted.sort();
    let mut payload = format!("version={}\n", FORMAT_VERSION);
    for e in sorted {
        payload.push_str(&format!(
            "edit={},{},{},{},{},{}\n",
            e.dimension,
            e.x,
            e.y,
            e.z,
            e.runtime_id,
            escape(&e.name)
        ));
    }
    let mut sorted_b: Vec<&BiomeOverride> = biomes.iter().collect();
    sorted_b.sort();
    for b in sorted_b {
        payload.push_str(&format!(
            "biome={},{},{},{},{}\n",
            b.dimension, b.x, b.y, b.z, b.biome
        ));
    }
    wrap_envelope("block-edits", &payload)
}

pub fn decode_block_edits(
    text: &str,
) -> Result<(Vec<BlockEdit>, Vec<BiomeOverride>, Vec<String>), String> {
    let (payload, _legacy) = unwrap_envelope(text)?;
    let mut edits = Vec::new();
    let mut biomes = Vec::new();
    let mut errors = Vec::new();
    for (i, line) in payload.lines().enumerate() {
        if let Some(v) = line.strip_prefix("edit=") {
            let f: Vec<&str> = v.splitn(6, ',').collect();
            let parsed = (|| -> Option<BlockEdit> {
                Some(BlockEdit {
                    dimension: f.first()?.parse().ok()?,
                    x: f.get(1)?.parse().ok()?,
                    y: f.get(2)?.parse().ok()?,
                    z: f.get(3)?.parse().ok()?,
                    runtime_id: f.get(4)?.parse().ok()?,
                    name: unescape(f.get(5)?),
                })
            })();
            match parsed {
                Some(mut e) => {
                    e.dimension = e.dimension.clamp(0, 2);
                    edits.push(e);
                }
                None => errors.push(format!("line {}: bad edit", i + 1)),
            }
        } else if let Some(v) = line.strip_prefix("biome=") {
            let f: Vec<&str> = v.split(',').collect();
            let parsed = (|| -> Option<BiomeOverride> {
                Some(BiomeOverride {
                    dimension: f.first()?.parse().ok()?,
                    x: f.get(1)?.parse().ok()?,
                    y: f.get(2)?.parse().ok()?,
                    z: f.get(3)?.parse().ok()?,
                    biome: f.get(4)?.parse().ok()?,
                })
            })();
            match parsed {
                Some(mut b) => {
                    b.dimension = b.dimension.clamp(0, 2);
                    biomes.push(b);
                }
                None => errors.push(format!("line {}: bad biome", i + 1)),
            }
        }
    }
    Ok((edits, biomes, errors))
}

// ---------------------------------------------------------------------------
// World snapshot set (manifest = commit point)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotManifest {
    pub generation: u64,
    pub created_unix: u64,
    pub reason: String,
    pub level_name: String,
    pub seed: i64,
    /// (file name, crc32, byte length), sorted by name.
    pub files: Vec<(String, u32, u64)>,
}

impl SnapshotManifest {
    pub fn encode(&self) -> String {
        let mut payload = format!(
            "version={}\ngeneration={}\ncreated-unix={}\nreason={}\nlevel-name={}\nseed={}\n",
            FORMAT_VERSION,
            self.generation,
            self.created_unix,
            escape(&self.reason),
            escape(&self.level_name),
            self.seed
        );
        for (name, crc, len) in &self.files {
            payload.push_str(&format!(
                "file.{}={:08x},{}\n",
                name, crc, len
            ));
        }
        wrap_envelope("snapshot-manifest", &payload)
    }

    pub fn decode(text: &str) -> Result<SnapshotManifest, String> {
        let (payload, legacy) = unwrap_envelope(text)?;
        if legacy {
            return Err("snapshot manifest has no envelope".to_string());
        }
        let mut manifest = SnapshotManifest::default();
        for line in payload.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k {
                    "generation" => {
                        manifest.generation =
                            v.parse().map_err(|_| "bad generation")?
                    }
                    "created-unix" => {
                        manifest.created_unix = v.parse().unwrap_or(0)
                    }
                    "reason" => manifest.reason = unescape(v),
                    "level-name" => manifest.level_name = unescape(v),
                    "seed" => manifest.seed = v.parse().unwrap_or(0),
                    _ => {
                        if let Some(name) = k.strip_prefix("file.") {
                            if !is_safe_component(name) {
                                return Err(format!(
                                    "unsafe snapshot file name {}",
                                    name
                                ));
                            }
                            let (crc, len) = v
                                .split_once(',')
                                .ok_or("bad file entry")?;
                            manifest.files.push((
                                name.to_string(),
                                u32::from_str_radix(crc, 16)
                                    .map_err(|_| "bad file crc")?,
                                len.parse().map_err(|_| "bad file len")?,
                            ));
                        }
                    }
                }
            }
        }
        manifest.files.sort();
        Ok(manifest)
    }
}

pub const MANIFEST_NAME: &str = "snapshot-manifest.txt";

/// Write a consistent snapshot set into `dir`: every data file
/// atomically (with `.bak`), then the manifest atomically last.
/// A crash before the manifest rename leaves the previous
/// generation's manifest pointing at files whose `.bak` copies
/// still match it — [`recover_snapshot`] restores that state.
/// File names must be single safe components.
pub fn write_snapshot_set(
    dir: &Path,
    reason: &str,
    level_name: &str,
    seed: i64,
    files: &[(&str, &str)],
    options: AtomicOptions,
) -> std::io::Result<SnapshotManifest> {
    std::fs::create_dir_all(dir)?;
    for (name, _) in files {
        if !is_safe_component(name) || *name == MANIFEST_NAME {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsafe snapshot file name {}", name),
            ));
        }
    }
    let previous_generation =
        std::fs::read_to_string(dir.join(MANIFEST_NAME))
            .ok()
            .and_then(|t| SnapshotManifest::decode(&t).ok())
            .map(|m| m.generation)
            .unwrap_or(0);
    let mut entries: Vec<(String, u32, u64)> = Vec::new();
    for (name, contents) in files {
        atomic_write_str(&dir.join(name), contents, options)?;
        entries.push((
            name.to_string(),
            crc32(contents.as_bytes()),
            contents.len() as u64,
        ));
    }
    entries.sort();
    let manifest = SnapshotManifest {
        generation: previous_generation + 1,
        created_unix: now_unix(),
        reason: reason.to_string(),
        level_name: level_name.to_string(),
        seed,
        files: entries,
    };
    atomic_write_str(
        &dir.join(MANIFEST_NAME),
        &manifest.encode(),
        options,
    )?;
    Ok(manifest)
}

/// Problems with the snapshot set in `dir` (empty = consistent).
/// A missing manifest is reported, not treated as fresh, so the
/// caller can distinguish a new world from a torn one.
pub fn verify_snapshot(dir: &Path) -> Vec<String> {
    let manifest_path = dir.join(MANIFEST_NAME);
    let text = match std::fs::read_to_string(&manifest_path) {
        Ok(t) => t,
        Err(e) => return vec![format!("manifest unreadable: {}", e)],
    };
    let manifest = match SnapshotManifest::decode(&text) {
        Ok(m) => m,
        Err(e) => return vec![format!("manifest invalid: {}", e)],
    };
    let mut problems = Vec::new();
    for (name, crc, len) in &manifest.files {
        match std::fs::read(dir.join(name)) {
            Ok(bytes) => {
                if bytes.len() as u64 != *len || crc32(&bytes) != *crc {
                    problems.push(format!(
                        "{} does not match manifest generation {}",
                        name, manifest.generation
                    ));
                }
            }
            Err(e) => problems.push(format!("{} unreadable: {}", name, e)),
        }
    }
    problems
}

/// Heal a torn snapshot set: for each file that does not match the
/// manifest, restore its `.bak` if that matches. Returns
/// (restored names, remaining problems). If the manifest itself is
/// torn, its `.bak` is restored first.
pub fn recover_snapshot(dir: &Path) -> (Vec<String>, Vec<String>) {
    let mut restored = Vec::new();
    let manifest_path = dir.join(MANIFEST_NAME);
    let manifest = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|t| SnapshotManifest::decode(&t).ok())
        .or_else(|| {
            let bak = backup_path(&manifest_path);
            let text = std::fs::read_to_string(&bak).ok()?;
            let manifest = SnapshotManifest::decode(&text).ok()?;
            atomic_write_str(
                &manifest_path,
                &text,
                AtomicOptions { backup: false },
            )
            .ok()?;
            restored.push(MANIFEST_NAME.to_string());
            Some(manifest)
        });
    let Some(manifest) = manifest else {
        return (restored, vec!["no readable manifest or manifest.bak".into()]);
    };
    for (name, crc, len) in &manifest.files {
        let path = dir.join(name);
        let ok = std::fs::read(&path)
            .map(|b| b.len() as u64 == *len && crc32(&b) == *crc)
            .unwrap_or(false);
        if ok {
            continue;
        }
        let bak = backup_path(&path);
        if let Ok(bytes) = std::fs::read(&bak) {
            if bytes.len() as u64 == *len && crc32(&bytes) == *crc {
                if atomic_write(&path, &bytes, AtomicOptions {
                    backup: false,
                })
                .is_ok()
                {
                    restored.push(name.clone());
                }
            }
        }
    }
    let remaining = verify_snapshot(dir);
    (restored, remaining)
}

// ---------------------------------------------------------------------------
// Per-OS data directories
// ---------------------------------------------------------------------------

/// Platform data directory for a fresh install, or `None` when the
/// platform needs a caller-supplied path (Android: the JNI
/// `getFilesDir()` hint; guessing a package path would be wrong).
/// Pure over `env` so every OS branch is unit-testable anywhere.
pub fn platform_data_dir<F>(os: &str, env: F) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    let non_empty = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
    match os {
        "windows" => non_empty(env("APPDATA"))
            .or_else(|| non_empty(env("LOCALAPPDATA")))
            .map(|d| PathBuf::from(d).join("velors")),
        "macos" => non_empty(env("HOME")).map(|d| {
            PathBuf::from(d)
                .join("Library")
                .join("Application Support")
                .join("velors")
        }),
        "android" | "ios" => None,
        // Linux and other Unix: XDG Base Directory spec.
        _ => {
            if let Some(xdg) = non_empty(env("XDG_DATA_HOME")) {
                Some(PathBuf::from(xdg).join("velors"))
            } else {
                non_empty(env("HOME")).map(|d| {
                    PathBuf::from(d).join(".local").join("share").join("velors")
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataDirSource {
    Cli,
    Env,
    /// Android JNI app-storage hint.
    PlatformHint,
    /// Existing install in the working directory (back-compat).
    ExistingWorkingDir,
    /// Fresh install: per-OS data directory.
    PlatformDefault,
    /// Nothing else available: working directory.
    WorkingDirFallback,
}

impl DataDirSource {
    pub fn describe(&self) -> &'static str {
        match self {
            DataDirSource::Cli => "--data-dir",
            DataDirSource::Env => "VELORS_DATA_DIR",
            DataDirSource::PlatformHint => "app storage (JNI)",
            DataDirSource::ExistingWorkingDir => {
                "existing install in working directory"
            }
            DataDirSource::PlatformDefault => "per-OS data directory",
            DataDirSource::WorkingDirFallback => {
                "working directory (no platform data dir)"
            }
        }
    }
}

/// Precedence: CLI > env > platform hint (Android) > existing
/// working-directory install > per-OS default > working directory.
/// An existing install is never silently abandoned for the per-OS
/// directory; a fresh desktop install no longer depends on the
/// launch directory being writable (Program Files, systemd units,
/// double-clicked exe).
pub fn resolve_data_dir(
    cli: Option<PathBuf>,
    env: Option<PathBuf>,
    platform_hint: Option<PathBuf>,
    working_dir_has_install: bool,
    platform_default: Option<PathBuf>,
) -> (PathBuf, DataDirSource) {
    if let Some(d) = cli {
        (d, DataDirSource::Cli)
    } else if let Some(d) = env {
        (d, DataDirSource::Env)
    } else if let Some(d) = platform_hint {
        (d, DataDirSource::PlatformHint)
    } else if working_dir_has_install {
        (PathBuf::from("."), DataDirSource::ExistingWorkingDir)
    } else if let Some(d) = platform_default {
        (d, DataDirSource::PlatformDefault)
    } else {
        (PathBuf::from("."), DataDirSource::WorkingDirFallback)
    }
}

/// Does `dir` look like an existing velors install?
pub fn looks_like_install(dir: &Path) -> bool {
    dir.join("server.properties").is_file()
        || dir.join("worlds").is_dir()
        || dir.join("players").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-persistence-{}-{}",
            tag,
            unique_suffix()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn safe_component_cases() {
        assert_eq!(safe_component("world", "world"), "world");
        assert_eq!(safe_component("..", "world"), "world");
        assert_eq!(safe_component(".", "world"), "world");
        assert_eq!(safe_component("", "world"), "world");
        assert_eq!(safe_component("../etc", "world"), "_etc");
        assert_eq!(safe_component("a/b\\c:d", "world"), "a_b_c_d");
        assert_eq!(safe_component("CON", "world"), "_CON");
        assert_eq!(safe_component("con.txt", "world"), "_con.txt");
        assert_eq!(safe_component("COM1", "world"), "_COM1");
        assert_eq!(safe_component("name... ", "world"), "name");
        assert_eq!(safe_component("دنیای من", "world"), "دنیای من");
        assert!(safe_component(&"x".repeat(200), "world").len() <= 64);
    }

    #[test]
    fn atomic_write_backup_and_recovery() {
        let dir = temp_dir("atomic");
        let path = dir.join("nested").join("save.txt");
        atomic_write_str(&path, "one", AtomicOptions::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one");
        atomic_write_str(&path, "two", AtomicOptions::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(
            std::fs::read_to_string(backup_path(&path)).unwrap(),
            "one"
        );
        // Torn main file: validation rejects, backup wins.
        std::fs::write(&path, "torn").unwrap();
        let found = read_validated(&path, |b| {
            if b == b"one" || b == b"two" {
                Ok(())
            } else {
                Err("bad".into())
            }
        })
        .unwrap();
        assert_eq!(found.source, RecoverySource::Backup);
        assert_eq!(found.bytes, b"one");
        assert!(found.main_error.is_some());
        // No temp litter.
        let litter: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(litter.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn envelope_detects_torn_write_and_accepts_legacy() {
        let wrapped = wrap_envelope("player", "username=Zuri\n");
        let (payload, legacy) = unwrap_envelope(&wrapped).unwrap();
        assert_eq!(payload, "username=Zuri\n");
        assert!(!legacy);
        let torn = &wrapped[..wrapped.len() - 3];
        assert!(unwrap_envelope(torn).is_err());
        let flipped = wrapped.replace("Zuri", "Zxri");
        assert!(unwrap_envelope(&flipped).is_err());
        let (payload, legacy) =
            unwrap_envelope("username=Zuri\n").unwrap();
        assert!(legacy);
        assert_eq!(payload, "username=Zuri\n");
    }

    #[test]
    fn player_roundtrip_full() {
        let mut rec = PlayerRecord {
            username: "Zuri,|%\n".to_string(),
            uuid_hex: "0123456789abcdef0123456789abcdef".to_string(),
            gamemode: 1,
            dimension: 1,
            position: [10.5, 70.0, -3.25],
            yaw: 90.0,
            health: 17.5,
            hunger: 18.0,
            xp_total: 1234,
            selected_slot: 4,
            spawnpoint: Some(([1.5, 64.0, 2.5], 0)),
            dimension_positions: vec![(0, [1.0, 2.0, 3.0])],
            effects: vec![("speed".into(), 1, 600)],
            tags: vec!["a,b".into(), "c|d".into()],
            team: Some("red".into()),
            advancements: vec!["minecraft:story/root".into()],
            saved_unix: 42,
            extra: vec![("future-key".into(), "future,value".into())],
            ..PlayerRecord::default()
        };
        rec.inventory[0] = Some(ItemRecord {
            name: "minecraft:diamond_sword".into(),
            count: 1,
            meta: 0,
            damage: 12,
            enchants: vec![("sharpness".into(), 5)],
            custom_name: Some("Excalibur, the | best".into()),
        });
        rec.armor[0] = Some(ItemRecord {
            name: "minecraft:iron_helmet".into(),
            count: 1,
            ..ItemRecord::default()
        });
        rec.bundle.push(ItemRecord {
            name: "minecraft:dirt".into(),
            count: 64,
            ..ItemRecord::default()
        });
        let back = PlayerRecord::decode(&rec.encode()).unwrap();
        assert_eq!(back, rec);
    }

    #[test]
    fn player_legacy_v1_decodes() {
        let legacy = "username=Zuri\nuuid=abcd\ngamemode=0\nhealth=20\n\
                      hunger=19\ndimension=0\nposition=0.50,88.00,-23.50\n";
        let rec = PlayerRecord::decode(legacy).unwrap();
        assert_eq!(rec.username, "Zuri");
        assert_eq!(rec.position, [0.5, 88.0, -23.5]);
        assert_eq!(rec.hunger, 19.0);
        assert!(PlayerRecord::decode("position=NaN,0,0\nusername=X\n")
            .is_err());
    }

    #[test]
    fn player_file_names_do_not_collide() {
        let a = player_file_name("Zuri", "aaaa1111bbbb2222cccc3333dddd4444");
        let b = player_file_name("zuri", "eeee5555ffff66660000111122223333");
        assert_ne!(a.to_ascii_lowercase(), b.to_ascii_lowercase());
        let c = player_file_name("Zuri!", "");
        let d = player_file_name("Zuri?", "");
        assert_ne!(c, d);
        assert_eq!(legacy_player_file_name("Zuri!"), "Zuri_.txt");
    }

    #[test]
    fn save_load_player_heals_from_backup() {
        let dir = temp_dir("player");
        let players = dir.join("players");
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            uuid_hex: "0123456789abcdef0123456789abcdef".into(),
            health: 20.0,
            ..PlayerRecord::default()
        };
        save_player(&players, &rec, AtomicOptions::default()).unwrap();
        rec.health = 5.0;
        let path =
            save_player(&players, &rec, AtomicOptions::default()).unwrap();
        std::fs::write(&path, "garbage torn write").unwrap();
        let (loaded, source) =
            load_player(&players, "Zuri", &rec.uuid_hex)
                .unwrap()
                .unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(loaded.health, 20.0);
        // Healed: next load comes from main.
        let (_, source2) =
            load_player(&players, "Zuri", &rec.uuid_hex)
                .unwrap()
                .unwrap();
        assert_eq!(source2, RecoverySource::Main);
        // Unknown player is None, not an error.
        assert!(load_player(&players, "Nobody", "").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn entity_roundtrip_villager_and_tamed() {
        let villager = EntityRecord {
            stable_id: "v1".into(),
            kind: "minecraft:villager".into(),
            position: [100.5, 64.0, 200.5],
            home: [100.5, 64.0, 200.5],
            persistent: true,
            structure_key: Some("village:1,2".into()),
            villager: Some(VillagerRecord {
                profession: "farmer".into(),
                level: 3,
                xp: 42,
                locked: true,
                bed: Some([101, 64, 200]),
                workstation: Some([102, 64, 200]),
                bell: Some([100, 65, 200]),
                seeds: 7,
                trade_seed: u64::MAX - 1,
                offers: vec![TradeOfferRecord {
                    level: 1,
                    buy: "minecraft:wheat".into(),
                    buy_count: 20,
                    sell: "minecraft:emerald".into(),
                    sell_count: 1,
                    uses: 3,
                    max_uses: 16,
                    demand: 2,
                    ..TradeOfferRecord::default()
                }],
                gossips: vec![(
                    "0123456789abcdef0123456789abcdef".into(),
                    [1, 2, 3, 4, 5],
                )],
                ..VillagerRecord::default()
            }),
            ..EntityRecord::default()
        };
        let wolf = EntityRecord {
            stable_id: "w1".into(),
            kind: "minecraft:wolf".into(),
            position: [1.0, 64.0, 1.0],
            home: [1.0, 64.0, 1.0],
            health: 30.0,
            max_health: 40.0,
            sitting: true,
            custom_name: Some("Rex,|".into()),
            tags: vec!["velors:tamed".into()],
            owner_uuid: Some("0123456789abcdef0123456789abcdef".into()),
            owner_name: Some("Zuri".into()),
            ..EntityRecord::default()
        };
        assert!(villager.persist_worthy());
        assert!(wolf.persist_worthy());
        assert!(wolf.is_tamed());
        let text = encode_entities(&[villager.clone(), wolf.clone()]);
        let (back, errors) = decode_entities(&text).unwrap();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(back, vec![villager, wolf]);
        // Torn envelope is fatal, not a partial load.
        assert!(decode_entities(&text[..text.len() - 5]).is_err());
    }

    #[test]
    fn legacy_structure_mobs_migrate() {
        let tsv = "# key\tkind\tdim\tx\ty\tz\tbaby\tpersistent\tprofession\thome\twork\tbell\n\
                   village:0\tminecraft:villager\t0\t10.50\t64.00\t-3.50\t0\t1\tfarmer\t11,64,-3\t12,64,-3\t10,65,-3\n\
                   bad line\n";
        let (records, _) = decode_entities(tsv).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].structure_key.as_deref(), Some("village:0"));
        let v = records[0].villager.as_ref().unwrap();
        assert_eq!(v.profession, "farmer");
        assert_eq!(v.bed, Some([11, 64, -3]));
    }

    #[test]
    fn block_edits_roundtrip() {
        let edits = vec![
            BlockEdit {
                dimension: 0,
                x: 1,
                y: 64,
                z: -2,
                runtime_id: 123,
                name: "minecraft:stone".into(),
            },
            BlockEdit {
                dimension: 1,
                x: 0,
                y: 32,
                z: 0,
                runtime_id: 0,
                name: "minecraft:air".into(),
            },
        ];
        let biomes = vec![BiomeOverride {
            dimension: 0,
            x: 1,
            y: 64,
            z: -2,
            biome: 7,
        }];
        let (back_e, back_b, errors) =
            decode_block_edits(&encode_block_edits(&edits, &biomes))
                .unwrap();
        assert!(errors.is_empty());
        assert_eq!(back_e.len(), 2);
        assert!(back_e.contains(&edits[0]));
        assert_eq!(back_b, biomes);
    }

    #[test]
    fn snapshot_set_commit_verify_recover() {
        let dir = temp_dir("snapshot");
        let m1 = write_snapshot_set(
            &dir,
            "autosave",
            "world",
            42,
            &[("containers.txt", "gen1"), ("entities.txt", "e1")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(m1.generation, 1);
        assert!(verify_snapshot(&dir).is_empty());
        let m2 = write_snapshot_set(
            &dir,
            "autosave",
            "world",
            42,
            &[("containers.txt", "gen2"), ("entities.txt", "e2")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(m2.generation, 2);
        assert!(verify_snapshot(&dir).is_empty());
        // Simulate a crash mid-next-save: one file from gen3, the
        // manifest still gen2. Verify flags it, recover restores
        // the gen2 copy from .bak.
        atomic_write_str(
            &dir.join("containers.txt"),
            "gen3",
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(verify_snapshot(&dir).len(), 1);
        let (restored, remaining) = recover_snapshot(&dir);
        assert_eq!(restored, vec!["containers.txt".to_string()]);
        assert!(remaining.is_empty(), "{:?}", remaining);
        assert_eq!(
            std::fs::read_to_string(dir.join("containers.txt")).unwrap(),
            "gen2"
        );
        // Path traversal in a file name is refused.
        assert!(write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("../evil.txt", "x")],
            AtomicOptions::default()
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instance_lock_excludes_second_holder() {
        let dir = temp_dir("lock");
        let first = acquire_instance_lock(&dir).unwrap();
        assert!(acquire_instance_lock(&dir).is_err());
        drop(first);
        let second = acquire_instance_lock(&dir).unwrap();
        drop(second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_data_dirs() {
        let env = |pairs: &[(&str, &str)]| {
            let owned: Vec<(String, String)> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            move |key: &str| {
                owned
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            }
        };
        assert_eq!(
            platform_data_dir(
                "windows",
                env(&[("APPDATA", "C:\\Users\\x\\AppData\\Roaming")])
            ),
            Some(
                PathBuf::from("C:\\Users\\x\\AppData\\Roaming").join("velors")
            )
        );
        assert_eq!(
            platform_data_dir("macos", env(&[("HOME", "/Users/x")])),
            Some(PathBuf::from(
                "/Users/x/Library/Application Support/velors"
            ))
        );
        assert_eq!(
            platform_data_dir("linux", env(&[("HOME", "/home/x")])),
            Some(PathBuf::from("/home/x/.local/share/velors"))
        );
        assert_eq!(
            platform_data_dir(
                "linux",
                env(&[("HOME", "/home/x"), ("XDG_DATA_HOME", "/data")])
            ),
            Some(PathBuf::from("/data/velors"))
        );
        assert_eq!(
            platform_data_dir("android", env(&[("HOME", "/data")])),
            None
        );
        assert_eq!(platform_data_dir("linux", env(&[])), None);
    }

    #[test]
    fn data_dir_precedence() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(
            resolve_data_dir(p("/cli"), p("/env"), p("/hint"), true, p("/os"))
                .1,
            DataDirSource::Cli
        );
        assert_eq!(
            resolve_data_dir(None, p("/env"), p("/hint"), true, p("/os")).1,
            DataDirSource::Env
        );
        assert_eq!(
            resolve_data_dir(None, None, p("/hint"), true, p("/os")).1,
            DataDirSource::PlatformHint
        );
        assert_eq!(
            resolve_data_dir(None, None, None, true, p("/os")),
            (PathBuf::from("."), DataDirSource::ExistingWorkingDir)
        );
        assert_eq!(
            resolve_data_dir(None, None, None, false, p("/os")).1,
            DataDirSource::PlatformDefault
        );
        assert_eq!(
            resolve_data_dir(None, None, None, false, None).1,
            DataDirSource::WorkingDirFallback
        );
    }

    #[test]
    fn stale_tmp_cleanup_only_our_files() {
        let dir = temp_dir("tmp");
        std::fs::write(dir.join(".save.txt.tmp-1-2-3"), "x").unwrap();
        std::fs::write(dir.join("keep.txt"), "x").unwrap();
        assert_eq!(cleanup_stale_tmp(&dir, 0), 1);
        assert!(dir.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
