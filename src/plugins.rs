//! velors Plugin API (Phase B, v0.5.0) — see docs/PLUGINS.md.
//!
//! One typed-by-convention API, two transports sharing identical JSON
//! payloads (docs/PLUGIN_API_DESIGN.md §5, with the WASM transport
//! replaced by the native one for this release — wasmtime is a lower
//! support tier on Android and would bloat the APK; the design doc's
//! §10 spike has not been run on a phone):
//!
//! * **subprocess JSON-RPC over stdio** — Python / PHP / Go (real
//!   interpreters/binaries, crash-isolated by the OS). Desktop only:
//!   the Android APK has no Python/PHP interpreter to spawn and
//!   Android restricts exec; such plugins are reported as failed to
//!   load there, the server keeps running.
//! * **native cdylib, versioned C ABI** (`libloading`) — the Rust
//!   (recommended) path, also usable from C. TRUSTED ONLY: a native
//!   plugin shares the server address space, a segfault/panic in it
//!   kills velors (`panic = "abort"`), and it cannot be unloaded —
//!   disable marks it inactive, reload needs a server restart.
//!
//! Core model (Bukkit/Paper/PocketMine/Endstone shape): manifest
//! `velors-plugin.toml`, load → enable → disable lifecycle with
//! dependency ordering, before (cancellable, mutable, priority
//! ordered, `ignore_cancelled`) / after (observe-only) events,
//! plugin commands in AvailableCommands, per-plugin tick/async
//! scheduler, permission nodes, services registry, per-plugin
//! config.toml + data/ folder + persisted KV store, tagged logger.
//!
//! Threading: everything here runs on the tick thread. Host calls
//! that mutate the world are *queued* as actions and applied by
//! `server.rs` after dispatch (the design's re-entrancy rule), so a
//! handler can never mutate the world mid-event. Reads
//! (`players.list`, `player.has_permission`, `config.get`, `kv.get`,
//! `server.info`, `world.get_block`, `player.health`, `player.xp`,
//! `world.get_time`, `world.get_weather`, `entity.get`, …) answer
//! from host callbacks registered by `server.rs`
//! ([`PluginManager::set_host_callbacks`]) when present, else from
//! the snapshot data the server refreshes before dispatch
//! ([`PluginManager::set_snapshot`] /
//! [`PluginManager::set_world_snapshot`]). A read with neither
//! source fails with a stable `not_available:` error — it never
//! invents an air block / full health / clear weather.
//!
//! Deadlines: every handler (subprocess *and* native) is timed
//! against the manifest deadline (default 250 ms, hard server cap
//! [`MAX_DEADLINE_MS`]); a whole before-event dispatch is capped at
//! [`EVENT_BUDGET_MS`] across all listeners. Subprocess handlers are
//! cut off at the deadline; native handlers cannot be killed safely
//! (trusted in-process code), so a watchdog thread logs the stuck
//! plugin/event while it runs and the overrun is struck (mutation
//! discarded) when it returns. 3 strikes auto-disable.
//!
//! Android/WASM: subprocess plugins cannot run on Android (no
//! interpreter, exec restricted) and native `.so` loading from app
//! storage is restricted, so both are guarded off there with a
//! clear log line (see [`platform_plugin_support`]). The `wasm`
//! runtime kind is recognised in manifests but has no transport
//! yet — it fails to load honestly instead of pretending. WASM is
//! the intended Android path (fuel/epoch deadlines, memory caps,
//! same host-call surface); feasibility notes are in
//! docs/PLUGINS.md.

use crate::packets::{
    CommandDef, CommandParam, CommandParamKind, ARG_FLOAT, ARG_INT,
    ARG_INT_POSITION, ARG_MESSAGE, ARG_POSITION, ARG_STRING, ARG_TARGET,
};
use crate::server::log_line;
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PLUGIN_API_VERSION: &str = "0.1";
pub const NATIVE_ABI_VERSION: u32 = 1;
const DEFAULT_DEADLINE_MS: u64 = 250;
/// Hard server-side cap: a manifest may ask for less, never more.
/// (Was 5000 ms — one plugin could stall a tick for 5 s legally.)
pub const MAX_DEADLINE_MS: u64 = 1000;
/// Total wall-clock budget for one before-event dispatch across
/// *all* listeners, so N slow plugins cannot stack N deadlines.
pub const EVENT_BUDGET_MS: u64 = 250;
const MAX_STRIKES: u32 = 3;

/// Capability names a manifest may declare in `[capabilities]`.
/// When the section is present, sensitive host calls not declared
/// are denied (`permission_denied:`); when absent the plugin is
/// legacy/unrestricted (pre-capability plugins keep working, and
/// the load log says so). This gates the *host API*; it is not an
/// OS sandbox — subprocess/native code is still trusted.
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "world.read", "world.write", "entity.read", "entity.write",
    "player.read", "player.write", "chat.send", "ui.forms",
    "ui.scoreboard", "ui.bossbar", "command.dispatch",
    "permissions.admin", "services", "scheduler", "kv", "config",
    "network", "filesystem.data", "filesystem.full",
];

fn normalize_capability(raw: &str) -> Option<String> {
    let c = raw.trim().to_lowercase().replace('_', ".");
    let c = match c.as_str() {
        "world" => "world.read".to_string(),
        "forms" | "ui.form" => "ui.forms".to_string(),
        "scoreboard" => "ui.scoreboard".to_string(),
        "bossbar" | "boss.bar" => "ui.bossbar".to_string(),
        "permissions" => "permissions.admin".to_string(),
        "filesystem" => "filesystem.data".to_string(),
        "*" => return Some("*".into()),
        _ => c,
    };
    if KNOWN_CAPABILITIES.contains(&c.as_str()) {
        Some(c)
    } else {
        None
    }
}

/// Does a manifest `api` spec accept this host? Accepts an exact
/// version (`"0.1"`), a caret/tilde range (`"^0.1"`, `"~0.1"`), a
/// wildcard (`"0.1.x"`, `"*"`), or comma comparators
/// (`">=0.1, <0.3"`). Replaces exact-match-or-skip so an API bump
/// does not break every plugin at once.
pub fn api_compatible(spec: &str) -> bool {
    fn parse(v: &str) -> Option<(u64, u64, u64)> {
        let mut it = v.trim().trim_start_matches('v').split('.');
        let major: u64 = it.next()?.parse().ok()?;
        let minor: u64 = it.next().unwrap_or("0").parse().ok()?;
        let patch: u64 = it.next().unwrap_or("0").parse().ok()?;
        Some((major, minor, patch))
    }
    let host = parse(PLUGIN_API_VERSION).unwrap_or((0, 1, 0));
    let spec = spec.trim();
    if spec.is_empty() || spec == "*" {
        return true;
    }
    if let Some(rest) = spec.strip_suffix(".x").or_else(|| spec.strip_suffix(".*")) {
        return match parse(rest) {
            Some((maj, min, _)) if rest.matches('.').count() >= 1 => {
                host.0 == maj && host.1 == min
            }
            Some((maj, _, _)) => host.0 == maj,
            None => false,
        };
    }
    if let Some(rest) = spec.strip_prefix('^') {
        // Caret: same major (same minor while major is 0).
        return match parse(rest) {
            Some(v) => host >= v
                && if v.0 == 0 { host.0 == 0 && host.1 == v.1 }
                   else { host.0 == v.0 },
            None => false,
        };
    }
    if let Some(rest) = spec.strip_prefix('~') {
        return match parse(rest) {
            Some(v) => host >= v && host.0 == v.0 && host.1 == v.1,
            None => false,
        };
    }
    // Comma comparators, or one exact version.
    spec.split(',').all(|part| {
        let part = part.trim();
        let (op, ver) = ["<=", ">=", "!=", "==", "<", ">", "="]
            .iter()
            .find_map(|op| part.strip_prefix(op).map(|v| (*op, v)))
            .unwrap_or(("==", part));
        match parse(ver) {
            Some(v) => match op {
                "<" => host < v,
                "<=" => host <= v,
                ">" => host > v,
                ">=" => host >= v,
                "!=" => host != v,
                _ => host == v,
            },
            None => false,
        }
    })
}

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PluginCommand {
    pub name: String,
    pub description: String,
    pub usage: String,
    pub aliases: Vec<String>,
    pub permission: Option<String>,
    /// (name, type, optional) — type: string|int|float|bool|player|
    /// position|blockpos|message|block|item|entity|enum(a|b|c).
    /// Args are parsed/validated against these types by the server
    /// before the handler runs (see `parse_typed_args`).
    pub params: Vec<(String, String, bool)>,
    /// May the server console run this command? (default true;
    /// set `console = false` in the manifest for player-only)
    pub console: bool,
}

/// Parse one `"name:type[:optional]"` param spec. The type may
/// itself contain `:`-free payloads like `enum(survival|creative)`.
pub fn parse_param_spec(spec: &str) -> (String, String, bool) {
    let (name, rest) = match spec.split_once(':') {
        Some((n, r)) => (n.to_string(), r),
        None => (spec.to_string(), "string"),
    };
    let (ty, optional) = match rest.strip_suffix(":optional") {
        Some(t) => (t, true),
        None => (rest, false),
    };
    (
        if name.is_empty() { "arg".into() } else { name },
        if ty.is_empty() { "string".into() } else { ty.to_string() },
        optional,
    )
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: String,
    pub authors: Vec<String>,
    pub description: String,
    pub load: String, // startup | postworld
    pub runtime_kind: String, // subprocess | native
    pub entry: String,
    pub command: Option<Vec<String>>,
    pub deadline_ms: u64,
    pub dependencies: Vec<(String, bool)>, // (id, required)
    pub provides: Vec<String>,
    pub commands: Vec<PluginCommand>,
    /// node -> (default: everyone|op|nobody, children)
    pub permissions: Vec<(String, String, Vec<String>)>,
    /// Declared `[capabilities]`; `None` = section absent (legacy
    /// unrestricted), `Some(set)` = only these sensitive host
    /// calls are allowed. See [`KNOWN_CAPABILITIES`].
    pub capabilities: Option<Vec<String>>,
}

impl Manifest {
    pub fn has_capability(&self, cap: &str) -> bool {
        match &self.capabilities {
            None => true,
            Some(caps) => caps.iter().any(|c| c == "*" || c == cap),
        }
    }
}

fn s(v: &Json, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}
fn str_list(v: Option<&Json>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

pub fn parse_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("velors-plugin.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let toml_v: toml::Value = text
        .parse()
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let v: Json = serde_json::to_value(toml_v)
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let folder = dir.file_name().map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let id = {
        let id = s(&v, "id");
        if id.is_empty() { folder.clone() } else { id }
    };
    if id.is_empty()
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return Err(format!("{}: bad plugin id {:?}", path.display(), id));
    }
    let runtime = v.get("runtime").cloned().unwrap_or_else(|| json!({}));
    let kind_raw = s(&runtime, "kind");
    let entry = s(&runtime, "entry");
    let kind = match kind_raw.as_str() {
        "" => {
            if entry.ends_with(".so") || entry.ends_with(".dll")
                || entry.ends_with(".dylib")
            {
                "native".into()
            } else if entry.ends_with(".wasm") {
                "wasm".into()
            } else {
                "subprocess".into()
            }
        }
        "rust" | "native" | "cdylib" => "native".into(),
        "subprocess" | "python" | "php" | "go" => "subprocess".into(),
        // Recognised so the failure is honest ("no WASM transport
        // yet") instead of "unknown runtime.kind".
        "wasm" | "wasi" => "wasm".into(),
        other => return Err(format!("plugin {}: unknown runtime.kind {:?}", id, other)),
    };
    if entry.is_empty() && runtime.get("command").is_none() {
        return Err(format!("plugin {}: runtime.entry is required", id));
    }
    let mut dependencies = Vec::new();
    if let Some(deps) = v.get("dependencies").and_then(|d| d.as_object()) {
        for (dep_id, spec) in deps {
            let required = spec.get("required")
                .and_then(|r| r.as_bool()).unwrap_or(true);
            dependencies.push((dep_id.clone(), required));
        }
    }
    let mut commands = Vec::new();
    if let Some(cmds) = v.get("commands").and_then(|c| c.as_array()) {
        for c in cmds {
            let name = s(c, "name").to_lowercase();
            if name.is_empty() {
                continue;
            }
            let params = str_list(c.get("params")).iter()
                .map(|p| parse_param_spec(p)).collect();
            commands.push(PluginCommand {
                name,
                description: s(c, "description"),
                usage: s(c, "usage"),
                aliases: str_list(c.get("aliases")),
                permission: c.get("permission")
                    .and_then(|p| p.as_str()).map(str::to_string),
                params,
                console: c.get("console").and_then(|x| x.as_bool())
                    .unwrap_or(true),
            });
        }
    }
    // [capabilities] world_read = true …  — or
    // capabilities = ["world.read", "ui.forms"]. Absent = legacy
    // unrestricted. Unknown names are a manifest error (typo =
    // silently denied call later is worse).
    let capabilities: Option<Vec<String>> = match v.get("capabilities") {
        None => None,
        Some(Json::Array(list)) => {
            let mut caps = Vec::new();
            for raw in str_list(Some(&Json::Array(list.clone()))) {
                match normalize_capability(&raw) {
                    Some(c) => {
                        if !caps.contains(&c) {
                            caps.push(c);
                        }
                    }
                    None => return Err(format!(
                        "plugin {}: unknown capability {:?} (known: {})",
                        id, raw, KNOWN_CAPABILITIES.join(", "))),
                }
            }
            Some(caps)
        }
        Some(Json::Object(map)) => {
            // Flatten nested tables (ui.forms = true parses as
            // {ui: {forms: true}}) into dotted names.
            fn flatten(
                prefix: &str,
                map: &serde_json::Map<String, Json>,
                out: &mut Vec<(String, Json)>,
            ) {
                for (k, v) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{}.{}", prefix, k)
                    };
                    match v {
                        Json::Object(inner) => flatten(&key, inner, out),
                        _ => out.push((key, v.clone())),
                    }
                }
            }
            let mut flat = Vec::new();
            flatten("", map, &mut flat);
            let mut caps = Vec::new();
            for (raw, val) in &flat {
                let raw = raw.as_str();
                // filesystem = "data" | "full" | "none"
                if raw == "filesystem" {
                    match val.as_str().unwrap_or("data") {
                        "none" => {}
                        "data" => caps.push("filesystem.data".into()),
                        "full" => caps.push("filesystem.full".into()),
                        other => return Err(format!(
                            "plugin {}: capabilities.filesystem {:?} \
                             (want none|data|full)", id, other)),
                    }
                    continue;
                }
                match normalize_capability(raw) {
                    Some(c) => {
                        if val.as_bool().unwrap_or(true)
                            && !caps.contains(&c)
                        {
                            caps.push(c);
                        }
                    }
                    None => return Err(format!(
                        "plugin {}: unknown capability {:?} (known: {})",
                        id, raw, KNOWN_CAPABILITIES.join(", "))),
                }
            }
            Some(caps)
        }
        Some(_) => return Err(format!(
            "plugin {}: [capabilities] must be a table or a list", id)),
    };
    let mut permissions = Vec::new();
    if let Some(perms) = v.get("permissions").and_then(|p| p.as_object()) {
        for (node, spec) in perms {
            let default = spec.get("default")
                .and_then(|d| d.as_str()).unwrap_or("op").to_string();
            permissions.push((
                node.clone(),
                default,
                str_list(spec.get("children")),
            ));
        }
    }
    Ok(Manifest {
        name: {
            let n = s(&v, "name");
            if n.is_empty() { id.clone() } else { n }
        },
        version: {
            let ver = s(&v, "version");
            if ver.is_empty() { "0.1.0".into() } else { ver }
        },
        api: {
            let api = s(&v, "api");
            if api.is_empty() { PLUGIN_API_VERSION.into() } else { api }
        },
        authors: str_list(v.get("authors")),
        description: s(&v, "description"),
        load: {
            // Ordering hint only today (all plugins load after the
            // world exists); validated so authors don't depend on
            // a typo silently meaning something else.
            match s(&v, "load").as_str() {
                "" | "postworld" => "postworld".into(),
                "startup" => "startup".into(),
                other => return Err(format!(
                    "plugin {}: load {:?} (want startup|postworld)",
                    id, other)),
            }
        },
        runtime_kind: kind,
        entry,
        command: runtime.get("command").map(|c| str_list(Some(c)))
            .filter(|c| !c.is_empty()),
        deadline_ms: runtime.get("event_deadline_ms")
            .and_then(|d| d.as_u64()).unwrap_or(DEFAULT_DEADLINE_MS)
            .clamp(10, MAX_DEADLINE_MS),
        dependencies,
        provides: str_list(v.get("provides")),
        commands,
        permissions,
        capabilities,
        id,
    })
}

// ---------------------------------------------------------------------------
// Event bus types
// ---------------------------------------------------------------------------

/// Bukkit/Paper priority order: lowest runs first, highest last
/// (wins), monitor observes the final result and cannot mutate.
/// Numeric strings "0".."5" and earliest/latest are accepted so
/// every SDK surface means the same thing.
pub fn priority_rank(p: &str) -> u8 {
    match p.trim().to_lowercase().as_str() {
        "lowest" | "earliest" | "0" => 0,
        "low" | "1" => 1,
        "normal" | "medium" | "2" => 2,
        "high" | "3" => 3,
        "highest" | "latest" | "4" => 4,
        "monitor" | "5" => 5,
        _ => 2,
    }
}

pub fn priority_name(rank: u8) -> &'static str {
    match rank {
        0 => "lowest", 1 => "low", 3 => "high",
        4 => "highest", 5 => "monitor", _ => "normal",
    }
}

/// One builtin event in the canonical catalog. `wired` = server.rs
/// already fires it today; `wiring` is the exact integrator hook
/// for the rest (also in docs/PLUGINS.md + PARALLEL_NOTES 072).
/// Payloads always carry `_event`, `_phase`, `cancelled` plus the
/// fields named in `payload`; only `mutable` fields (+ `cancelled`
/// when `cancellable`) may be changed by before-handlers — every
/// other field is restored after each handler, so a plugin cannot
/// rewrite the player/entity record the server passed in.
#[derive(Clone, Copy, Debug)]
pub struct EventDef {
    pub name: &'static str,
    pub category: &'static str,
    /// "before" | "after" | "before|after"
    pub phases: &'static str,
    pub cancellable: bool,
    pub mutable: &'static [&'static str],
    pub payload: &'static str,
    /// Paper/Bukkit + PocketMine-MP equivalents.
    pub equivalent: &'static str,
    pub wired: bool,
    pub wiring: &'static str,
}

const fn ev(
    name: &'static str, category: &'static str, phases: &'static str,
    cancellable: bool, mutable: &'static [&'static str],
    payload: &'static str, equivalent: &'static str, wired: bool,
    wiring: &'static str,
) -> EventDef {
    EventDef { name, category, phases, cancellable, mutable, payload,
               equivalent, wired, wiring }
}

/// Canonical event catalog (Paper + PocketMine + Pumpkin audit,
/// 072). Names are `category.action`; Paper class names and
/// PocketMine names resolve through [`normalize_event_name`].
/// Registering a name outside the catalog is a custom event: it
/// only fires via `events.fire_custom` (which refuses builtin
/// names, so plugins cannot spoof e.g. `player.join`).
pub const EVENT_CATALOG: &[EventDef] = &[
    // -- player -------------------------------------------------
    ev("player.pre_login","player","before",true,&["kick_message"],
       "player{name,uuid,address}, kick_message",
       "AsyncPlayerPreLoginEvent / PlayerPreLoginEvent",true,
       "WIRED server.rs handle_login before accept; cancelled=kick"),
    ev("player.login","player","before|after",true,&["kick_message"],
       "player, kick_message","PlayerLoginEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs handle_login after pre_login passes, before spawn packets; cancelled=kick with kick_message"),
    ev("player.join","player","before|after",true,&["join_message"],
       "player, join_message","PlayerJoinEvent",true,
       "WIRED server.rs spawn path; before cancelled=kick, after observe"),
    ev("player.quit","player","after",false,&["quit_message"],
       "player, reason, quit_message","PlayerQuitEvent",true,
       "WIRED server.rs disconnect; after only (quit_message advisory until broadcast hook reads it)"),
    ev("player.kick","player","before|after",true,&["reason","kick_message"],
       "player, reason, kick_message, source","PlayerKickEvent",true,
       "server.rs disconnect()/kick paths + apply_plugin_action player.kick: fire before, cancelled=do not disconnect (except shutdown), after on disconnect"),
    ev("player.chat","player","before|after",true,&["message","format","recipients"],
       "player, message, format, recipients","AsyncChatEvent/AsyncPlayerChatEvent / PlayerChatEvent",true,
       "WIRED server.rs handle_chat; message rewrite + cancelled honoured"),
    ev("player.command","player","before|after",true,&["command"],
       "player, command","PlayerCommandPreprocessEvent / PlayerCommandPreprocessEvent",true,
       "WIRED(before) server.rs handle_command_request; ADD after with success+result once command returns"),
    ev("player.move","player","before|after",true,&["to_position"],
       "player, from_position, to_position, on_ground","PlayerMoveEvent / PlayerMoveEvent",true,
       "server.rs handle_move/handle_auth_input: gate has_listeners (hot path), fire before only when block coords change or handler exists, cancelled=snap back to from (teleport packet), to_position rewrite=redirect; after observe"),
    ev("player.teleport","player","before|after",true,&["to_position","cause"],
       "player, from_position, to_position, cause","PlayerTeleportEvent / EntityTeleportEvent",true,
       "server.rs teleport() + portal travel + apply_plugin_action player.teleport: before cancelled=stay, to_position rewrite=retarget; after on arrival"),
    ev("player.dimension_change","player","before|after",true,&["to_dimension","to_position"],
       "player, from_dimension, to_dimension, to_position","PlayerChangedWorldEvent / PlayerDimensionChangeEvent",true,
       "server.rs change_dimension/travel_*_portal before dimension packets; cancelled=abort travel (stagger heavy packets, black-screen rule)"),
    ev("player.gamemode_change","player","before|after",true,&["gamemode"],
       "player, from_gamemode, gamemode, cause","PlayerGameModeChangeEvent / PlayerGameModeChangeEvent",true,
       "server.rs set_gamemode + apply_plugin_action player.set_gamemode; cancelled=keep old mode, gamemode rewrite"),
    ev("player.death","player","before|after",true,
       &["death_message","keep_inventory","keep_level","drops","xp_drop"],
       "player, cause, killer, death_message, keep_inventory, drops",
       "PlayerDeathEvent / PlayerDeathEvent",true,
       "WIRED(after) server.rs kill_player; ADD before at kill_player entry: cancelled=survive at 1hp, honour keep_*/drops/death_message"),
    ev("player.respawn","player","before|after",true,&["position","dimension"],
       "player, position, dimension, bed_spawn","PlayerRespawnEvent / PlayerRespawnEvent",true,
       "WIRED(after) server.rs handle_respawn; ADD before: position/dimension rewrite = respawn point, cancelled=delay respawn"),
    ev("player.interact","player","before|after",true,&["item"],
       "player, action, block, position, face, item, hand",
       "PlayerInteractEvent / PlayerInteractEvent",true,
       "server.rs interact_block/try_hand_block/handle_block_action (use + attack air/block): before cancelled=no interaction; gate has_listeners"),
    ev("player.interact_entity","player","before|after",true,&[],
       "player, entity, position, hand","PlayerInteractEntityEvent / PlayerInteractEntityEvent",true,
       "server.rs interact_mob (trade/mount/feed/shear/leash entry); cancelled=no interact"),
    ev("player.item_use","player","before|after",true,&["item"],
       "player, item, hand","PlayerItemConsumeEvent(pre)/PlayerUseItemEvent",true,
       "server.rs use_item_air/handle_use_item_data start; cancelled=do not start use"),
    ev("player.item_consume","player","before|after",true,&["item"],
       "player, item","PlayerItemConsumeEvent / PlayerItemConsumeEvent",true,
       "server.rs complete_eating + potion drink finish; cancelled=no effect, item kept"),
    ev("player.item_drop","player","before|after",true,&["item","count"],
       "player, item, count","PlayerDropItemEvent / PlayerDropItemEvent",true,
       "server.rs drop_item (Q + inventory drop); cancelled=item stays"),
    ev("player.item_pickup","player","before|after",true,&["count"],
       "player, item, count, entity_id","EntityPickupItemEvent / EntityItemPickupEvent",true,
       "server.rs try_pickup_item before merge into inventory; cancelled=leave on ground, count rewrite=partial pickup"),
    ev("player.held_item_change","player","before|after",true,&["slot"],
       "player, from_slot, slot","PlayerItemHeldEvent / PlayerItemHeldEvent",true,
       "server.rs set_selected_slot (MobEquipment packet); cancelled=resync old slot"),
    ev("player.bed_enter","player","before|after",true,&[],
       "player, position","PlayerBedEnterEvent",false,
       "server.rs bed interact in interact_block; cancelled=do not sleep"),
    ev("player.bed_leave","player","after",false,&[],
       "player, position","PlayerBedLeaveEvent",false,
       "server.rs try_skip_night/wake path after leaving bed"),
    ev("player.sneak_toggle","player","before|after",true,&["sneaking"],
       "player, sneaking","PlayerToggleSneakEvent / PlayerToggleSneakEvent",false,
       "server.rs handle_auth_input sneak flag edge; cancelled=ignore toggle + resync metadata"),
    ev("player.sprint_toggle","player","before|after",true,&["sprinting"],
       "player, sprinting","PlayerToggleSprintEvent / PlayerToggleSprintEvent",false,
       "server.rs handle_auth_input sprint flag edge; cancelled=ignore toggle"),
    ev("player.flight_toggle","player","before|after",true,&["flying"],
       "player, flying","PlayerToggleFlightEvent / PlayerToggleFlightEvent",false,
       "server.rs set_flying/handle_request_ability; cancelled=keep state + resend abilities"),
    ev("player.exp_change","player","before|after",true,&["amount"],
       "player, amount","PlayerExpChangeEvent / PlayerExperienceChangeEvent",false,
       "server.rs xp orb pickup + add_xp paths; amount rewrite, cancelled=no gain"),
    ev("player.level_change","player","after",false,&[],
       "player, old_level, new_level","PlayerLevelChangeEvent",false,
       "server.rs wherever xp_level changes (orb/command/plugin) after apply"),
    ev("player.food_change","player","before|after",true,&["food","saturation"],
       "player, food, saturation, cause","FoodLevelChangeEvent / PlayerExhaustionEvent",false,
       "server.rs tick_player_survival + complete_eating + set_food action; cancelled/rewrite honoured"),
    ev("player.fish","player","before|after",true,&["catch","xp"],
       "player, state, catch, xp, hook_position","PlayerFishEvent",false,
       "server.rs reel_fishing; cancelled=no catch, catch rewrite=loot"),
    ev("player.enchant","player","before|after",true,&["enchants","cost"],
       "player, item, enchants, cost, position","EnchantItemEvent",false,
       "server.rs station enchant apply (handle_station_request); cancelled=no enchant, cost rewrite"),
    ev("player.trade","player","before|after",true,&["result","cost"],
       "player, villager, result, cost","VillagerTradeEvent/PlayerTradeEvent",false,
       "server.rs execute_trade_for before consuming inputs; cancelled=refuse trade"),
    ev("player.sign_edit","player","before|after",true,&["lines"],
       "player, position, lines, side","SignChangeEvent / SignChangeEvent",false,
       "server.rs sign block-actor update packet handler; lines rewrite (filter), cancelled=keep old text"),
    ev("player.book_edit","player","before|after",true,&["title","pages"],
       "player, item, title, pages, signing","PlayerEditBookEvent",false,
       "server.rs book edit packet handler; cancelled=discard edit"),
    ev("player.bucket_fill","player","before|after",true,&["item"],
       "player, block, position, item","PlayerBucketFillEvent",false,
       "server.rs try_cauldron/bucket use in try_item_on_block; cancelled=no fill"),
    ev("player.bucket_empty","player","before|after",true,&["block"],
       "player, block, position, item","PlayerBucketEmptyEvent",false,
       "server.rs bucket place in try_item_on_block; cancelled=no place"),
    ev("player.portal","player","before|after",true,&["to_position","to_dimension"],
       "player, from_position, to_position, to_dimension, portal_type","PlayerPortalEvent",false,
       "server.rs tick_portals/travel_* before dimension change; cancelled=stay (see dimension_change)"),
    ev("player.animation","player","before|after",true,&["animation"],
       "player, animation","PlayerAnimationEvent / PlayerAnimationEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs swing_arm + animate packet; cancelled=do not broadcast"),
    ev("player.velocity","player","before|after",true,&["velocity"],
       "player, velocity, cause","PlayerVelocityEvent",false,
       "server.rs knockback_player + set_velocity action before Motion packet; velocity rewrite, cancelled=no knockback"),
    ev("player.resource_pack_status","player","after",false,&[],
       "player, status, pack_id","PlayerResourcePackStatusEvent / PlayerResourcePackResponseEvent",false,
       "server.rs resource-pack response packet handler"),
    ev("player.input","player","after",false,&[],
       "player, input_flags","PlayerInputEvent (PocketMine)",false,
       "server.rs handle_auth_input after apply; after-only, gate has_listeners (per-tick hot path)"),
    // -- block --------------------------------------------------
    ev("block.break","block","before|after",true,&["drop_items","xp_drop"],
       "player, block, position, dimension, drop_items, tool",
       "BlockBreakEvent / BlockBreakEvent",true,
       "WIRED server.rs break_block; cancelled + drop_items honoured"),
    ev("block.place","block","before|after",true,&["block"],
       "player, block, position, dimension, against, face, item",
       "BlockPlaceEvent / BlockPlaceEvent",true,
       "WIRED server.rs place path; cancelled honoured, block rewrite TODO in integrator"),
    ev("block.damage","block","before|after",true,&["progress"],
       "player, block, position, progress","BlockDamageEvent / BlockDamageEvent",false,
       "server.rs attack_block/tick_block_breaking start; cancelled=no crack progress"),
    ev("block.interact","block","before|after",true,&[],
       "player, block, position, face, item","PlayerInteractEvent(block) / PlayerInteractEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs interact_block entry (doors/buttons/containers); cancelled=no use. Fires alongside player.interact"),
    ev("block.form","block","before|after",true,&["block"],
       "block, position, dimension, cause","BlockFormEvent",false,
       "server.rs tick_weather_cycle snow/ice + concrete powder water; cancelled=no form"),
    ev("block.fade","block","before|after",true,&[],
       "block, position, dimension","BlockFadeEvent",false,
       "server.rs ice/snow melt in tick_block_engines; cancelled=keep block"),
    ev("block.grow","block","before|after",true,&["block"],
       "block, position, dimension, cause","BlockGrowEvent / BlockGrowEvent",false,
       "server.rs crop/sapling growth + grow_tree_at; cancelled=no growth"),
    ev("block.spread","block","before|after",true,&["block"],
       "block, source, position, dimension","BlockSpreadEvent / BlockSpreadEvent",false,
       "server.rs grass/mycelium/fire spread in block tick; cancelled=no spread"),
    ev("block.burn","block","before|after",true,&[],
       "block, position, dimension","BlockBurnEvent",false,
       "server.rs fire tick destroying block; cancelled=block survives"),
    ev("block.ignite","block","before|after",true,&["cause"],
       "block, position, dimension, cause, player","BlockIgniteEvent",false,
       "server.rs try_ignite_portal/fire aspect/lava ignite; cancelled=no fire"),
    ev("block.explode","block","before|after",true,&["blocks","yield"],
       "block, position, dimension, blocks, yield","BlockExplodeEvent / BlockExplodeEvent",false,
       "server.rs explode() for bed/anchor/respawn explosion; blocks rewrite=protected set, cancelled=no block damage"),
    ev("block.piston_extend","block","before|after",true,&["blocks"],
       "position, direction, blocks, dimension","BlockPistonExtendEvent",false,
       "redstone.rs piston push via server.rs tick_block_engines; cancelled=piston stalls"),
    ev("block.piston_retract","block","before|after",true,&["blocks"],
       "position, direction, blocks, dimension","BlockPistonRetractEvent",false,
       "redstone.rs piston pull (sticky) via server.rs; cancelled=stall"),
    ev("block.dispense","block","before|after",true,&["item"],
       "block, position, item, velocity","BlockDispenseEvent",false,
       "server.rs dispense_from; cancelled=keep item, item rewrite"),
    ev("block.redstone_change","block","before|after",true,&["new_current"],
       "block, position, old_current, new_current","BlockRedstoneEvent",false,
       "redstone.rs power change notify via server.rs; new_current rewrite; gate has_listeners (hot)"),
    ev("block.leaves_decay","block","before|after",true,&[],
       "block, position, dimension","LeavesDecayEvent",false,
       "server.rs leaf decay in block tick; cancelled=keep leaves"),
    ev("block.fertilize","block","before|after",true,&[],
       "player, block, position, item","BlockFertilizeEvent",false,
       "server.rs bonemeal use; cancelled=no growth, item kept"),
    ev("block.fluid_flow","block","before|after",true,&["block"],
       "block, from_position, to_position, dimension","BlockFromToEvent / LiquidFlowEvent",false,
       "server.rs fluid tick; cancelled=no flow; gate has_listeners (very hot)"),
    ev("block.physics","block","before|after",true,&[],
       "block, position, dimension","BlockPhysicsEvent",false,
       "server.rs notify_block_changed gravity/support checks; cancelled=skip physics; gate has_listeners (very hot)"),
    ev("block.drop_item","block","before|after",true,&["drops"],
       "block, position, dimension, drops, player","BlockDropItemEvent",false,
       "server.rs block_drops/drop_at_block; drops rewrite, cancelled=no drops"),
    ev("block.container_open","block","before|after",true,&[],
       "player, block, position, container_type","InventoryOpenEvent(container)",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs open_container; cancelled=do not open (also inventory.open)"),
    // -- entity -------------------------------------------------
    ev("entity.spawn","entity","before|after",true,&["position","entity_type"],
       "entity, entity_type, position, dimension, reason",
       "EntitySpawnEvent/CreatureSpawnEvent / EntitySpawnEvent",true,
       "WIRED server.rs spawn_mob; cancelled honoured"),
    ev("entity.despawn","entity","before|after",true,&["reason"],
       "entity, reason","EntityRemoveEvent / EntityDespawnEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs remove_mob/despawn tick; cancelled=keep entity (not on death)"),
    ev("entity.death","entity","before|after",true,&["drops","xp_drop"],
       "entity, cause, killer, drops, xp_drop","EntityDeathEvent / EntityDeathEvent",true,
       "WIRED(after) server.rs mob death; ADD before: cancelled=survive, drops/xp rewrite"),
    ev("entity.damage","entity","before|after",true,&["amount","cause"],
       "entity, player, amount, cause, damager, projectile",
       "EntityDamageByEntityEvent/EntityDamageEvent / EntityDamageEvent",true,
       "WIRED server.rs player_attack_mob + damage_player; TODO mob-on-mob inside entities tick (needs event queue out of mob tick)"),
    ev("entity.regain_health","entity","before|after",true,&["amount"],
       "entity, amount, cause","EntityRegainHealthEvent / EntityRegainHealthEvent",false,
       "server.rs heal paths + entity.heal action + regen tick; amount rewrite"),
    ev("entity.target","entity","before|after",true,&["target"],
       "entity, target, cause","EntityTargetEvent / EntityTargetEvent",false,
       "entities.rs AI target acquire -> server.rs event queue; cancelled=no aggro, target rewrite"),
    ev("entity.teleport","entity","before|after",true,&["to_position"],
       "entity, from_position, to_position, cause","EntityTeleportEvent / EntityTeleportEvent",false,
       "server.rs mob teleport (enderman/chorus/portal) + entity.teleport action; cancelled=stay"),
    ev("entity.portal","entity","before|after",true,&["to_position","to_dimension"],
       "entity, from_position, to_position, to_dimension","EntityPortalEvent",false,
       "server.rs tick_portals for mobs/items; cancelled=stay"),
    ev("entity.explode","entity","before|after",true,&["blocks","yield","radius"],
       "entity, position, dimension, blocks, radius, yield",
       "EntityExplodeEvent / EntityExplodeEvent",false,
       "server.rs explode()/prime_tnt detonation; blocks rewrite, cancelled=no block damage"),
    ev("entity.projectile_launch","entity","before|after",true,&["velocity","projectile_type"],
       "entity, shooter, projectile_type, velocity","ProjectileLaunchEvent / ProjectileLaunchEvent",false,
       "server.rs throw_projectile/release_item bow; cancelled=no launch"),
    ev("entity.projectile_hit","entity","before|after",true,&[],
       "entity, shooter, hit_entity, hit_block, position","ProjectileHitEvent / ProjectileHitEvent",false,
       "server.rs projectile collision in tick_entities; cancelled=no hit effect"),
    ev("entity.shoot_bow","entity","before|after",true,&["force","arrow"],
       "entity, bow, arrow, force","EntityShootBowEvent",false,
       "server.rs release_item bow path; force rewrite, cancelled=no shot"),
    ev("entity.tame","entity","before|after",true,&["owner"],
       "entity, owner, player","EntityTameEvent",false,
       "server.rs interact_mob tame success; cancelled=stay wild"),
    ev("entity.breed","entity","before|after",true,&["baby"],
       "entity, mother, father, breeder, baby, xp","EntityBreedEvent",false,
       "entities.rs breeding -> server.rs spawn baby; cancelled=no baby"),
    ev("entity.transform","entity","before|after",true,&[],
       "entity, from_type, to_type, cause","EntityTransformEvent",false,
       "server.rs convert_mob (zombify/cure/lightning); cancelled=no convert"),
    ev("entity.potion_effect","entity","before|after",true,&["effect","duration","amplifier"],
       "entity, effect, duration, amplifier, cause, action",
       "EntityPotionEffectEvent / EntityEffectEvent",false,
       "server.rs apply_potion_effect/apply_effect_player + add_effect actions; action=add|remove|clear, cancelled=no change"),
    ev("entity.combust","entity","before|after",true,&["duration"],
       "entity, duration, cause","EntityCombustEvent",false,
       "server.rs ignite_player/mob fire set; cancelled=do not ignite"),
    ev("entity.mount","entity","before|after",true,&[],
       "entity, vehicle, player","EntityMountEvent / EntityMountEvent",true,
       "server.rs mount_vehicle; cancelled=no mount"),
    ev("entity.dismount","entity","before|after",true,&[],
       "entity, vehicle, player","EntityDismountEvent",true,
       "server.rs dismount_vehicle; cancelled=stay mounted (not on death/quit)"),
    ev("entity.leash","entity","before|after",true,&[],
       "entity, holder, player","PlayerLeashEntityEvent",false,
       "server.rs interact_mob leash; cancelled=no leash"),
    ev("entity.unleash","entity","before|after",true,&["reason"],
       "entity, holder, reason","EntityUnleashEvent",false,
       "server.rs leash break/detach paths; cancelled=keep leash where possible"),
    ev("entity.pickup_item","entity","before|after",true,&["count"],
       "entity, item, count","EntityPickupItemEvent",false,
       "server.rs mob pickup (zombie/villager) in tick_entities; cancelled=leave item"),
    ev("entity.drop_item","entity","before|after",true,&["item","count"],
       "entity, item, count, cause","EntityDropItemEvent",false,
       "server.rs mob death/held drop paths; cancelled=no drop"),
    ev("entity.interact","entity","before|after",true,&[],
       "entity, player, item","PlayerInteractEntityEvent / EntityInteractEvent",false,
       "server.rs interact_mob entry; mirror of player.interact_entity from entity side"),
    ev("entity.villager_trade","entity","before|after",true,&["result"],
       "entity, player, result, cost","VillagerAcquireTradeEvent/TradeSelectEvent",false,
       "server.rs execute_trade_for (entity side of player.trade); cancelled=refuse"),
    ev("entity.villager_profession","entity","before|after",true,&["profession"],
       "entity, profession, position","VillagerCareerChangeEvent",false,
       "entities.rs profession claim/loss -> server.rs queue; cancelled=keep profession"),
    ev("entity.raid","entity","before|after",true,&["wave"],
       "position, dimension, wave, state","RaidTriggerEvent/RaidSpawnWaveEvent",false,
       "server.rs tick_raids start/wave; cancelled=skip wave/raid"),
    ev("entity.lightning","entity","before|after",true,&["position"],
       "position, dimension, cause","LightningStrikeEvent",false,
       "server.rs lightning spawn (weather/channeling); cancelled=no strike"),
    // -- inventory ----------------------------------------------
    ev("inventory.click","inventory","before|after",true,&["result_item"],
       "player, slot, item, cursor, action, container_type, raw",
       "InventoryClickEvent / InventoryTransactionEvent",true,
       "WIRED(before) server.rs handle_inventory_transaction/item_stack_request; cancelled=resync; ADD after + decode slot/item/cursor into payload"),
    ev("inventory.drag","inventory","before|after",true,&[],
       "player, slots, item, container_type","InventoryDragEvent",false,
       "server.rs stack-request drag handling; cancelled=resync inventory"),
    ev("inventory.open","inventory","before|after",true,&[],
       "player, container_type, position, title","InventoryOpenEvent / InventoryOpenEvent",true,
       "server.rs open_container/open_main_inventory/open_trade; cancelled=do not open"),
    ev("inventory.close","inventory","after",false,&[],
       "player, container_type, position","InventoryCloseEvent / InventoryCloseEvent",true,
       "server.rs handle_container_close/close_current_window after close"),
    ev("inventory.craft","inventory","before|after",true,&["result","count"],
       "player, result, count, recipe, grid","CraftItemEvent / CraftItemEvent",false,
       "server.rs craft_output/take_result_output; cancelled=no craft, result rewrite"),
    ev("inventory.prepare_craft","inventory","after",false,&["result"],
       "player, result, grid","PrepareItemCraftEvent",false,
       "server.rs craft_grid recompute after grid change; result advisory"),
    ev("inventory.smelt","inventory","before|after",true,&["result","xp"],
       "position, input, result, xp, dimension","FurnaceSmeltEvent",false,
       "server.rs tick_containers furnace finish; cancelled=stall, result rewrite"),
    ev("inventory.brew","inventory","before|after",true,&["results"],
       "position, ingredient, results, dimension","BrewEvent",false,
       "server.rs tick_containers brewing finish; cancelled=no brew"),
    ev("inventory.anvil","inventory","before|after",true,&["result","cost","rename"],
       "player, result, cost, rename, position","PrepareAnvilEvent",false,
       "server.rs anvil_rename_and_book_combine; cancelled=no output, cost rewrite"),
    ev("inventory.grindstone","inventory","before|after",true,&["result","xp"],
       "player, result, xp, position","GrindstoneEvent",false,
       "server.rs grindstone output take; cancelled=no take"),
    ev("inventory.smithing","inventory","before|after",true,&["result"],
       "player, result, position","SmithItemEvent",false,
       "server.rs smithing_output take; cancelled=no take"),
    ev("inventory.move_item","inventory","before|after",true,&["count","item"],
       "from_position, to_position, item, count, cause","InventoryMoveItemEvent / InventoryMoveItemEvent",false,
       "server.rs hopper/dropper transfer in tick_containers; cancelled=no transfer; gate has_listeners"),
    ev("inventory.item_break","inventory","after",false,&[],
       "player, item, slot","PlayerItemBreakEvent",false,
       "server.rs damage_held when durability hits 0"),
    ev("inventory.item_damage","inventory","before|after",true,&["damage"],
       "player, item, slot, damage","PlayerItemDamageEvent",false,
       "server.rs damage_held; damage rewrite (0=unbreakable), cancelled=no wear"),
    ev("inventory.armor_change","inventory","before|after",true,&["new_item"],
       "player, slot, old_item, new_item","PlayerArmorChangeEvent",false,
       "server.rs armor slot equip paths (click/right-click equip); cancelled=revert equip"),
    // -- world --------------------------------------------------
    ev("world.load","world","after",false,&[],
       "world, dimension, seed","WorldLoadEvent / WorldLoadEvent",false,
       "server.rs Game::new world init + dimension first load"),
    ev("world.unload","world","before|after",true,&[],
       "world, dimension","WorldUnloadEvent / WorldUnloadEvent",false,
       "server.rs shutdown/dimension unload; cancelled=keep loaded (not on shutdown)"),
    ev("world.save","world","before|after",true,&[],
       "world, dimension, cause","WorldSaveEvent / WorldSaveEvent",false,
       "server.rs tick_autosave/save_all_players; cancelled=skip this save (not shutdown save)"),
    ev("world.chunk_load","world","after",false,&[],
       "chunk, dimension, new_chunk","ChunkLoadEvent / ChunkLoadEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs materialise_chunk/chunk first generated; after only, gate has_listeners"),
    ev("world.chunk_unload","world","before|after",true,&[],
       "chunk, dimension","ChunkUnloadEvent / ChunkUnloadEvent",false,
       "server.rs chunk eviction; cancelled=keep loaded"),
    ev("world.weather_change","world","before|after",true,&["weather"],
       "weather, previous_weather, dimension","WeatherChangeEvent / WeatherChangeEvent",true,
       "server.rs tick_weather_cycle + world.set_weather action; cancelled=keep weather"),
    ev("world.thunder_change","world","before|after",true,&["thundering"],
       "thundering, dimension","ThunderChangeEvent",false,
       "server.rs tick_weather_cycle thunder edge; cancelled=keep state"),
    ev("world.time_skip","world","before|after",true,&["skip_amount","reason"],
       "skip_amount, reason, time_of_day","TimeSkipEvent",false,
       "server.rs try_skip_night + world.set_time action; skip_amount rewrite"),
    ev("world.portal_create","world","before|after",true,&[],
       "position, dimension, portal_type, player","PortalCreateEvent",true,
       "WIRED 072-wave2 integrator (after; animation=before) server.rs try_ignite_portal success; cancelled=no portal frame activation"),
    ev("world.structure_grow","world","before|after",true,&[],
       "position, dimension, species, player","StructureGrowEvent",false,
       "server.rs grow_tree_at (sapling/bonemeal); cancelled=no tree"),
    ev("world.explosion","world","before|after",true,&["blocks","radius"],
       "position, dimension, blocks, radius, cause","ExplosionPrimeEvent/EntityExplodeEvent",true,
       "server.rs explode() entry (any cause); cancelled=no explosion at all"),
    // -- server / plugin / ui -----------------------------------
    ev("server.load","server","after",false,&[],
       "version, motd","ServerLoadEvent",false,
       "server.rs run() after plugins load_all + world ready, before accepting joins"),
    ev("server.shutdown","server","before|after",false,&["reason"],
       "reason","ServerShutdownEvent (PocketMine)",false,
       "server.rs shutdown() entry: before = last chance (not cancellable), after = plugins disabling"),
    ev("server.tick","server","after",false,&[],
       "tick, tps, mspt","ServerTickEvent (Endstone/PocketMine-ish)",true,
       "server.rs tick_world end; after only, gate has_listeners (every tick)"),
    ev("server.command","server","before|after",true,&["command"],
       "sender, command, source","ServerCommandEvent / ServerCommandEvent",false,
       "server.rs console_command entry; cancelled=do not run, command rewrite"),
    ev("server.ping","server","before|after",true,&["motd","max_players","online_players"],
       "address, motd, online_players, max_players, version",
       "ServerListPingEvent / QueryRegenerateEvent",false,
       "raknet.rs unconnected ping reply builder via server.rs callback; motd/count rewrite"),
    ev("server.broadcast","server","before|after",true,&["message","recipients"],
       "message, recipients, source","BroadcastMessageEvent",false,
       "server.rs broadcast() + broadcast action; message rewrite, cancelled=suppress"),
    ev("plugin.load","plugin","after",false,&[],
       "plugin","PluginLoadEvent (PocketMine-ish)",true,
       "WIRED plugins.rs load_one success fire_after"),
    ev("plugin.enable","plugin","after",false,&[],
       "plugin","PluginEnableEvent / PluginEnableEvent",true,
       "WIRED plugins.rs enable()"),
    ev("plugin.disable","plugin","after",false,&[],
       "plugin","PluginDisableEvent / PluginDisableEvent",true,
       "WIRED plugins.rs disable()"),
    ev("plugin.reload","plugin","after",false,&[],
       "plugin, rolled_back","(velors) plugin reload",true,
       "WIRED plugins.rs reload()"),
    ev("form.response","form","after",false,&[],
       "player, form_id, response, closed","(Bedrock) ModalFormResponse",true,
       "WIRED plugins.rs handle_form_response, owning plugin only"),
    ev("permission.grant","permission","after",false,&[],
       "player, node, source","(velors) permission grant",true,
       "WIRED plugins.rs permissions.grant host call after save_grants"),
    ev("permission.revoke","permission","after",false,&[],
       "player, node, source","(velors) permission revoke",true,
       "WIRED plugins.rs permissions.revoke host call after save_grants"),
    ev("service.register","service","after",false,&[],
       "service, plugin, version, priority","ServiceRegisterEvent",true,
       "WIRED plugins.rs services.register success"),
    ev("service.unregister","service","after",false,&[],
       "service, plugin","ServiceUnregisterEvent",true,
       "WIRED plugins.rs cleanup_registrations service drop"),
];

pub fn event_def(name: &str) -> Option<&'static EventDef> {
    let canonical = normalize_event_name(name);
    EVENT_CATALOG.iter().find(|e| e.name == canonical)
}

pub fn is_builtin_event(name: &str) -> bool {
    event_def(name).is_some()
}

/// Paper/PocketMine class-name aliases -> canonical velors name.
/// Lowercased keys, `event` suffix already stripped by caller
/// variants below; both forms are listed where ambiguous.
const EVENT_ALIASES: &[(&str, &str)] = &[
    ("asyncplayerchat", "player.chat"), ("asyncchat", "player.chat"),
    ("playerchat", "player.chat"), ("chat", "player.chat"),
    ("asyncplayerprelogin", "player.pre_login"),
    ("playerprelogin", "player.pre_login"),
    ("playerlogin", "player.login"), ("playerjoin", "player.join"),
    ("playerquit", "player.quit"), ("playerkick", "player.kick"),
    ("playercommandpreprocess", "player.command"),
    ("playercommand", "player.command"),
    ("servercommand", "server.command"),
    ("playermove", "player.move"),
    ("playerteleport", "player.teleport"),
    ("entityteleport", "entity.teleport"),
    ("playerchangedworld", "player.dimension_change"),
    ("playerdimensionchange", "player.dimension_change"),
    ("playergamemodechange", "player.gamemode_change"),
    ("playerdeath", "player.death"),
    ("playerrespawn", "player.respawn"),
    ("playerinteract", "player.interact"),
    ("playerinteractentity", "player.interact_entity"),
    ("playeritemconsume", "player.item_consume"),
    ("playeruseitem", "player.item_use"),
    ("playerdropitem", "player.item_drop"),
    ("entitypickupitem", "player.item_pickup"),
    ("playerpickupitem", "player.item_pickup"),
    ("playeritemheld", "player.held_item_change"),
    ("playerbedenter", "player.bed_enter"),
    ("playerbedleave", "player.bed_leave"),
    ("playertogglesneak", "player.sneak_toggle"),
    ("playertogglesprint", "player.sprint_toggle"),
    ("playertoggleflight", "player.flight_toggle"),
    ("playerexpchange", "player.exp_change"),
    ("playerexperiencechange", "player.exp_change"),
    ("playerlevelchange", "player.level_change"),
    ("foodlevelchange", "player.food_change"),
    ("playerfish", "player.fish"),
    ("enchantitem", "player.enchant"),
    ("signchange", "player.sign_edit"),
    ("playereditbook", "player.book_edit"),
    ("playerbucketfill", "player.bucket_fill"),
    ("playerbucketempty", "player.bucket_empty"),
    ("playerportal", "player.portal"),
    ("playeranimation", "player.animation"),
    ("playervelocity", "player.velocity"),
    ("playerresourcepackstatus", "player.resource_pack_status"),
    ("blockbreak", "block.break"), ("blockplace", "block.place"),
    ("blockdamage", "block.damage"), ("blockform", "block.form"),
    ("blockfade", "block.fade"), ("blockgrow", "block.grow"),
    ("blockspread", "block.spread"), ("blockburn", "block.burn"),
    ("blockignite", "block.ignite"),
    ("blockexplode", "block.explode"),
    ("blockpistonextend", "block.piston_extend"),
    ("blockpistonretract", "block.piston_retract"),
    ("blockdispense", "block.dispense"),
    ("blockredstone", "block.redstone_change"),
    ("leavesdecay", "block.leaves_decay"),
    ("blockfertilize", "block.fertilize"),
    ("blockfromto", "block.fluid_flow"),
    ("liquidflow", "block.fluid_flow"),
    ("blockphysics", "block.physics"),
    ("blockdropitem", "block.drop_item"),
    ("entityspawn", "entity.spawn"),
    ("creaturespawn", "entity.spawn"),
    ("entitydespawn", "entity.despawn"),
    ("entityremove", "entity.despawn"),
    ("entitydeath", "entity.death"),
    ("entitydamage", "entity.damage"),
    ("entitydamagebyentity", "entity.damage"),
    ("entitydamagebyblock", "entity.damage"),
    ("entityregainhealth", "entity.regain_health"),
    ("entitytarget", "entity.target"),
    ("entitytargetlivingentity", "entity.target"),
    ("entityportal", "entity.portal"),
    ("entityexplode", "entity.explode"),
    ("explosionprime", "world.explosion"),
    ("projectilelaunch", "entity.projectile_launch"),
    ("projectilehit", "entity.projectile_hit"),
    ("entityshootbow", "entity.shoot_bow"),
    ("entitytame", "entity.tame"), ("entitybreed", "entity.breed"),
    ("entitytransform", "entity.transform"),
    ("entitypotioneffect", "entity.potion_effect"),
    ("entityeffect", "entity.potion_effect"),
    ("entitycombust", "entity.combust"),
    ("entitymount", "entity.mount"),
    ("entitydismount", "entity.dismount"),
    ("playerleashentity", "entity.leash"),
    ("entityunleash", "entity.unleash"),
    ("entitydropitem", "entity.drop_item"),
    ("entityinteract", "entity.interact"),
    ("villageracquiretrade", "entity.villager_trade"),
    ("villagercareerchange", "entity.villager_profession"),
    ("raidtrigger", "entity.raid"), ("raidspawnwave", "entity.raid"),
    ("lightningstrike", "entity.lightning"),
    ("inventoryclick", "inventory.click"),
    ("inventorytransaction", "inventory.click"),
    ("inventorydrag", "inventory.drag"),
    ("inventoryopen", "inventory.open"),
    ("inventoryclose", "inventory.close"),
    ("craftitem", "inventory.craft"),
    ("prepareitemcraft", "inventory.prepare_craft"),
    ("furnacesmelt", "inventory.smelt"),
    ("brew", "inventory.brew"),
    ("prepareanvil", "inventory.anvil"),
    ("inventorymoveitem", "inventory.move_item"),
    ("playeritembreak", "inventory.item_break"),
    ("playeritemdamage", "inventory.item_damage"),
    ("playerarmorchange", "inventory.armor_change"),
    ("worldload", "world.load"), ("worldunload", "world.unload"),
    ("worldsave", "world.save"), ("chunkload", "world.chunk_load"),
    ("chunkunload", "world.chunk_unload"),
    ("weatherchange", "world.weather_change"),
    ("thunderchange", "world.thunder_change"),
    ("timeskip", "world.time_skip"),
    ("portalcreate", "world.portal_create"),
    ("structuregrow", "world.structure_grow"),
    ("serverload", "server.load"),
    ("servershutdown", "server.shutdown"),
    ("servertick", "server.tick"),
    ("serverlistping", "server.ping"),
    ("queryregenerate", "server.ping"),
    ("broadcastmessage", "server.broadcast"),
    ("pluginenable", "plugin.enable"),
    ("plugindisable", "plugin.disable"),
    ("serviceregister", "service.register"),
    ("serviceunregister", "service.unregister"),
];

/// Canonicalise an event name from any SDK surface: trims,
/// lowercases, maps Paper/PocketMine class names
/// (`PlayerMoveEvent`, `AsyncPlayerChatEvent`), `player_move` /
/// `player-move` forms and bare aliases to the catalog name.
/// Wildcards (`player.*`, `*`) and custom names pass through
/// lowercased. This is what makes the Rust/Python/Go/PHP
/// surfaces consistent: the same string means the same event.
pub fn normalize_event_name(raw: &str) -> String {
    let name = raw.trim().to_lowercase();
    if name == "*" || name.ends_with(".*") {
        return name;
    }
    if EVENT_CATALOG.iter().any(|e| e.name == name) {
        return name;
    }
    // player_move / player-move -> player.move when in catalog.
    for cand in [name.replace('_', "."), name.replace('-', ".")] {
        if EVENT_CATALOG.iter().any(|e| e.name == cand) {
            return cand;
        }
    }
    // Class-name form: strip namespace, separators, Event suffix.
    let bare = name.rsplit(['\\', '/', '.']).next().unwrap_or(&name);
    let squashed: String = bare.chars()
        .filter(|c| c.is_ascii_alphanumeric()).collect();
    let key = squashed.strip_suffix("event").unwrap_or(&squashed);
    if let Some((_, canonical)) =
        EVENT_ALIASES.iter().find(|(a, _)| *a == key)
    {
        return canonical.to_string();
    }
    name
}

/// Does a registered listener pattern match a fired event?
/// Exact canonical name, `category.*`, or `*`.
pub fn event_matches(pattern: &str, event: &str) -> bool {
    pattern == "*"
        || pattern == event
        || pattern.strip_suffix(".*")
            .map(|cat| event.starts_with(cat)
                && event[cat.len()..].starts_with('.'))
            .unwrap_or(false)
}

pub fn event_def_json(e: &EventDef) -> Json {
    json!({
        "name": e.name, "category": e.category,
        "phases": e.phases.split('|').collect::<Vec<_>>(),
        "cancellable": e.cancellable, "mutable": e.mutable,
        "payload": e.payload, "equivalent": e.equivalent,
        "wired": e.wired, "wiring": e.wiring,
    })
}

pub fn event_catalog_json(category: Option<&str>) -> Json {
    Json::Array(EVENT_CATALOG.iter()
        .filter(|e| category.map(|c| e.category == c).unwrap_or(true))
        .map(event_def_json).collect())
}

// ---------------------------------------------------------------------------
// 072-wave2-C: wire-ready next events (beyond the wired set).
// The catalog above already names every event + its exact hook;
// this section gives the integrator one-call payload builders and
// outcome appliers so each remaining server.rs hook is 3-6 lines:
//   if mgr.has_listeners("inventory.craft", "before") {
//       let ev = mgr.fire_before("inventory.craft",
//           plugins::inventory_event_payload(player_json,
//               json!({"result": result, "count": count})));
//       let out = plugins::event_outcome("inventory.craft", &ev);
//       if out.cancelled { return; }
//       result = out.str_or("result", &result);
//       count = out.i64_or("count", count, 0, 64);
//   }
//   mgr.fire_after("inventory.craft", same payload with finals);
// Mutation whitelist / priorities / deadlines stay in the bus;
// outcome extraction only *validates* what a handler rewrote, so a
// plugin cannot push NaN velocity, a 10^9 count, or a gamemode 99
// into the server through a mutable field.
// ---------------------------------------------------------------------------

/// Next wiring batch, in integrator order (072-wave2-C). Every
/// name is in EVENT_CATALOG, currently unwired in server.rs, and
/// has a payload builder + outcome applier below. Hot-path rows
/// (toggles/input are auth-input edges, move_item is hopper-rate)
/// must keep the `has_listeners` gate before building payloads.
pub const NEXT_WAVE_EVENTS: &[&str] = &[
    // player lifecycle / state edges
    "player.bed_enter", "player.bed_leave",
    "player.sneak_toggle", "player.sprint_toggle",
    "player.flight_toggle", "player.exp_change",
    "player.level_change", "player.food_change", "player.fish",
    "player.enchant", "player.trade", "player.bucket_fill",
    "player.bucket_empty", "player.portal", 
    "player.velocity", "player.resource_pack_status",
    // block interactions with a single call site each
    "block.damage", "block.dispense",
    "block.fertilize", "block.drop_item", 
    // entity actions already funnelled through server.rs
    "entity.regain_health", "entity.teleport",
    "entity.projectile_launch", "entity.projectile_hit",
    "entity.shoot_bow", "entity.tame", "entity.transform",
    "entity.potion_effect", "entity.combust", "entity.leash",
    "entity.unleash",
    // inventory stations / transfers
    "inventory.craft", "inventory.prepare_craft",
    "inventory.smelt", "inventory.brew", "inventory.anvil",
    "inventory.grindstone", "inventory.smithing",
    "inventory.move_item", "inventory.item_break",
    "inventory.item_damage", "inventory.armor_change",
    // world / server edges
    "world.load", "world.save", 
    "world.thunder_change", "world.time_skip",
    "world.structure_grow",
    "server.load", "server.shutdown", "server.command",
    "server.broadcast",
];

pub fn pos_json(x: f64, y: f64, z: f64) -> Json {
    json!({"x": x, "y": y, "z": z})
}

pub fn block_pos_json(pos: (i32, i32, i32)) -> Json {
    json!({"x": pos.0, "y": pos.1, "z": pos.2})
}

/// Item stack shape used by every payload/snapshot in this API:
/// `{"item": "minecraft:…", "count": n, "meta": m}` or null.
pub fn item_json(name: &str, count: i64, meta: i64) -> Json {
    if name.is_empty() || count <= 0 {
        Json::Null
    } else {
        json!({"item": name, "count": count, "meta": meta})
    }
}

fn merge_payload(base: Json, extra: Json) -> Json {
    let mut out = match base {
        Json::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    if let Json::Object(map) = extra {
        for (k, v) in map {
            out.insert(k, v);
        }
    }
    out.entry("cancelled".to_string())
        .or_insert(json!(false));
    Json::Object(out)
}

/// `{"player": <record>, ...extra, "cancelled": false}`.
pub fn player_event_payload(player: Json, extra: Json) -> Json {
    merge_payload(json!({"player": player}), extra)
}

/// Block payload: name + position + dimension are identity
/// fields (restored by the bus); `extra` carries the mutable
/// fields for the specific event (drop_items, progress, …).
pub fn block_event_payload(
    block: &str, pos: (i32, i32, i32), dimension: i32, extra: Json,
) -> Json {
    merge_payload(json!({
        "block": block, "position": block_pos_json(pos),
        "dimension": dimension,
    }), extra)
}

pub fn entity_event_payload(entity: Json, extra: Json) -> Json {
    merge_payload(json!({"entity": entity}), extra)
}

pub fn inventory_event_payload(player: Json, extra: Json) -> Json {
    player_event_payload(player, extra)
}

pub fn world_event_payload(dimension: i32, extra: Json) -> Json {
    merge_payload(json!({"dimension": dimension}), extra)
}

pub fn server_event_payload(extra: Json) -> Json {
    merge_payload(json!({}), extra)
}

/// Validated view of a before-event result. Only fields the
/// catalog lists as mutable for `event` are readable; anything
/// else falls back to the caller's default, so an integrator
/// cannot accidentally honour a non-mutable rewrite even if the
/// bus whitelist changes.
#[derive(Clone, Debug)]
pub struct EventOutcome {
    pub cancelled: bool,
    event: String,
    data: Json,
}

pub fn event_outcome(event: &str, data: &Json) -> EventOutcome {
    let def = event_def(event);
    EventOutcome {
        cancelled: def.map(|d| d.cancellable).unwrap_or(false)
            && data.get("cancelled")
                .and_then(|c| c.as_bool()).unwrap_or(false),
        event: normalize_event_name(event),
        data: data.clone(),
    }
}

impl EventOutcome {
    fn mutable_value(&self, field: &str) -> Option<&Json> {
        let def = event_def(&self.event)?;
        if def.mutable.contains(&field) {
            self.data.get(field)
        } else {
            None
        }
    }

    pub fn bool_or(&self, field: &str, default: bool) -> bool {
        self.mutable_value(field)
            .and_then(|v| v.as_bool()).unwrap_or(default)
    }

    /// Clamped integer rewrite (count/slot/cost/damage/…).
    pub fn i64_or(
        &self, field: &str, default: i64, min: i64, max: i64,
    ) -> i64 {
        self.mutable_value(field)
            .and_then(|v| v.as_i64())
            .map(|v| v.clamp(min, max))
            .unwrap_or(default)
    }

    /// Finite, clamped float rewrite (amount/velocity axis/…).
    /// NaN/inf from a handler falls back to the default.
    pub fn f64_or(
        &self, field: &str, default: f64, min: f64, max: f64,
    ) -> f64 {
        self.mutable_value(field)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(min, max))
            .unwrap_or(default)
    }

    pub fn str_or<'a>(&'a self, field: &str, default: &'a str)
        -> &'a str
    {
        self.mutable_value(field)
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty() && v.len() <= 256)
            .unwrap_or(default)
    }

    /// Position rewrite (`to_position`/`position`): all three
    /// axes must be finite numbers inside the Bedrock world
    /// border, else the whole rewrite is rejected.
    pub fn pos_or(
        &self, field: &str, default: (f64, f64, f64),
    ) -> (f64, f64, f64) {
        let Some(p) = self.mutable_value(field) else {
            return default;
        };
        let axis = |k: &str| p.get(k).and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && v.abs() <= 30_000_000.0);
        match (axis("x"), axis("y"), axis("z")) {
            (Some(x), Some(y), Some(z)) => (x, y, z),
            _ => default,
        }
    }

    /// Velocity rewrite: per-axis clamp to the same ±100 the
    /// `player.set_velocity` host call enforces.
    pub fn velocity_or(
        &self, field: &str, default: (f64, f64, f64),
    ) -> (f64, f64, f64) {
        let (x, y, z) = self.pos_or(field, default);
        (x.clamp(-100.0, 100.0), y.clamp(-100.0, 100.0),
         z.clamp(-100.0, 100.0))
    }

    /// String-list rewrite (drops/recipients/lines): bounded
    /// length + entry size, non-strings dropped.
    pub fn str_list_or(
        &self, field: &str, default: &[String],
    ) -> Vec<String> {
        match self.mutable_value(field)
            .and_then(|v| v.as_array())
        {
            Some(list) => list.iter().take(64)
                .filter_map(|v| v.as_str())
                .filter(|v| v.len() <= 256)
                .map(|v| v.to_string()).collect(),
            None => default.to_vec(),
        }
    }
}

/// Snapshot-feed key for one chunk's biome. server.rs feeds
/// `biomes: {"<dim>:<cx>,<cz>": "minecraft:…"}` (chunk coords);
/// `world.get_biome` takes block coords and must convert — the
/// wave-1 feed and the wave-1 reader disagreed on this, so the
/// read only answered when a caller passed chunk coords by luck.
pub fn biome_snapshot_key(
    dimension: i64, block_x: i64, block_z: i64,
) -> String {
    format!("{}:{},{}", dimension,
            block_x.div_euclid(16), block_z.div_euclid(16))
}

/// Merge one snapshot feed section into the stored world
/// snapshot without dropping the others, so server.rs can feed
/// biomes at 1 Hz, entities on demand, and chunks on load
/// independently instead of rebuilding the whole object (and
/// accidentally wiping a section another feed just wrote).
pub fn merge_snapshot_section(
    snapshot: &mut Json, section: &str, value: Json,
) {
    if !snapshot.is_object() {
        *snapshot = json!({});
    }
    snapshot[section] = value;
}

#[derive(Clone, Debug)]
struct Listener {
    plugin_id: String,
    /// Canonical catalog name (or wildcard/custom pattern).
    event: String,
    /// Name exactly as the SDK registered it. Subprocess SDKs
    /// dispatch locally by (event, phase), so the wire `event`
    /// must be this string or an alias/wildcard handler would
    /// never run; the canonical name rides in data._event.
    registered_event: String,
    phase: String, // before | after
    priority: u8,
    ignore_cancelled: bool,
    order: u64,
    /// SDK-side handler identifier (method name / index), so a
    /// plugin with several handlers for one event runs exactly the
    /// one this listener represents, in priority order.
    handler: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PluginState {
    Loaded,
    Enabled,
    Disabled,
    Failed,
}

struct Task {
    id: u64,
    plugin_id: String,
    name: String,
    due_tick: u64,
    period_ticks: Option<u64>,
    cancelled: Arc<AtomicBool>,
}

struct Service {
    plugin_id: String,
    version: String,
    priority: i64,
}

// ---------------------------------------------------------------------------
// Platform support (Android / WASM guards) + handler watchdog/stats
// ---------------------------------------------------------------------------

/// What plugin transports can actually run on this platform.
/// Headline honesty: on Android today the answer is "none" —
/// subprocess has no interpreter/exec, native `.so` loading from
/// app storage is restricted, and WASM has no transport yet.
pub fn platform_plugin_support() -> Json {
    let android = cfg!(target_os = "android");
    json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "subprocess": !android,
        "native": !android
            || std::env::var_os("VELORS_ALLOW_NATIVE_ANDROID").is_some(),
        "wasm": false,
        "api": PLUGIN_API_VERSION,
        "notes": if android {
            "Android: subprocess plugins cannot run (no interpreter, \
             exec restricted); native .so loading from app storage \
             is restricted (set VELORS_ALLOW_NATIVE_ANDROID=1 only \
             for a verified sideload); WASM transport not yet \
             implemented — plugins are desktop-only for now."
        } else {
            "Desktop: subprocess (Python/PHP/Go) and native Rust \
             plugins run; WASM transport not yet implemented."
        },
    })
}

/// Per-plugin handler timing (all transports). Surfaced in
/// `/plugins info <id>` and the `plugin.stats` host call so a slow
/// plugin is named with numbers, not vibes.
#[derive(Clone, Copy, Default, Debug)]
struct HandlerStats {
    calls: u64,
    total_us: u64,
    max_us: u64,
    overruns: u64,
}

impl HandlerStats {
    fn record(&mut self, elapsed: Duration, deadline_ms: u64) -> bool {
        let us = elapsed.as_micros() as u64;
        self.calls += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
        let over = elapsed > Duration::from_millis(deadline_ms);
        if over {
            self.overruns += 1;
        }
        over
    }
    fn to_json(&self, deadline_ms: u64, strikes: u32) -> Json {
        json!({
            "calls": self.calls,
            "avg_us": if self.calls > 0 {
                self.total_us / self.calls } else { 0 },
            "max_us": self.max_us,
            "overruns": self.overruns,
            "deadline_ms": deadline_ms,
            "strikes": strikes,
            "max_strikes": MAX_STRIKES,
        })
    }
}

/// One in-flight native handler, watched by the watchdog thread.
/// Native code cannot be killed safely, so the watchdog's job is
/// to *name* the stuck plugin/event in the log while the tick is
/// frozen (Paper-watchdog shape); the strike lands on return.
#[derive(Clone)]
struct WatchdogSlot {
    generation: u64,
    plugin_id: String,
    what: String,
    started: Instant,
    deadline_ms: u64,
    warned: bool,
}

#[derive(Clone, Default)]
struct Watchdog {
    slot: Arc<Mutex<Option<WatchdogSlot>>>,
    stop: Arc<AtomicBool>,
    generation: Arc<std::sync::atomic::AtomicU64>,
}

impl Watchdog {
    /// Spawn the watcher thread (lazily, first native call).
    fn ensure_thread(&self, started_flag: &mut bool) {
        if *started_flag {
            return;
        }
        *started_flag = true;
        let slot = self.slot.clone();
        let stop = self.stop.clone();
        let _ = std::thread::Builder::new()
            .name("velors-plugin-watchdog".into())
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                    if let Ok(mut guard) = slot.lock() {
                        if let Some(s) = guard.as_mut() {
                            let elapsed = s.started.elapsed();
                            if !s.warned
                                && elapsed
                                    > Duration::from_millis(s.deadline_ms)
                            {
                                s.warned = true;
                                log_line(format!(
                                    "[plugins] WATCHDOG: tick thread \
                                     stuck in native plugin {} ({}) \
                                     for {} ms (deadline {} ms) — \
                                     native code cannot be killed; \
                                     it will be struck on return, \
                                     3 strikes auto-disable",
                                    s.plugin_id, s.what,
                                    elapsed.as_millis(), s.deadline_ms));
                            }
                        }
                    }
                }
            });
    }
    fn begin(&self, plugin_id: &str, what: &str, deadline_ms: u64) -> u64 {
        let generation = self.generation
            .fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut guard) = self.slot.lock() {
            *guard = Some(WatchdogSlot {
                generation,
                plugin_id: plugin_id.to_string(),
                what: what.to_string(),
                started: Instant::now(),
                deadline_ms,
                warned: false,
            });
        }
        generation
    }
    fn end(&self, generation: u64) {
        if let Ok(mut guard) = self.slot.lock() {
            if guard.as_ref().map(|s| s.generation) == Some(generation) {
                *guard = None;
            }
        }
    }
}

/// Live read callbacks `server.rs` may register so host reads
/// answer from the real world instead of snapshot data. Each
/// returns the same JSON shape the snapshot uses (documented in
/// docs/PLUGINS.md); `None` = not found / not available, which the
/// host call turns into a stable error, never invented data.
/// Closures must be cheap and must not call back into the plugin
/// manager (they run on the tick thread inside a handler).
#[derive(Default, Clone)]
pub struct HostCallbacks {
    /// (dimension, x, y, z) -> {"block": "minecraft:stone", …}
    pub get_block: Option<Arc<dyn Fn(i32, i32, i32, i32) -> Option<Json>
        + Send + Sync>>,
    /// (entity id) -> entity record
    pub get_entity: Option<Arc<dyn Fn(i64) -> Option<Json> + Send + Sync>>,
    /// (player name) -> player record (health/xp/food/…)
    pub get_player: Option<Arc<dyn Fn(&str) -> Option<Json> + Send + Sync>>,
    /// () -> {"time_of_day": …, "weather": …, "tick": …}
    pub world_info: Option<Arc<dyn Fn() -> Json + Send + Sync>>,
}

// ---------------------------------------------------------------------------
// Subprocess transport
// ---------------------------------------------------------------------------

struct Proc {
    child: Child,
    writer: Arc<Mutex<ChildStdin>>,
    lines: flume::Receiver<String>,
    next_id: u64,
}

fn spawn_subprocess(m: &Manifest, dir: &Path) -> Result<Proc, String> {
    if cfg!(target_os = "android") {
        return Err(format!(
            "plugin {}: subprocess plugins cannot run on Android \
             (no Python/PHP/Go interpreter in the APK, exec \
             restricted) — desktop only; WASM is the planned \
             Android transport (not yet implemented)", m.id));
    }
    let argv: Vec<String> = if let Some(cmd) = &m.command {
        cmd.clone()
    } else if m.entry.ends_with(".py") {
        vec![python_exe(), m.entry.clone()]
    } else if m.entry.ends_with(".php") {
        vec!["php".into(), m.entry.clone()]
    } else if m.entry.ends_with(".go") {
        vec!["go".into(), "run".into(), m.entry.clone()]
    } else {
        vec![format!("./{}", m.entry)]
    };
    if argv.is_empty() {
        return Err("empty runtime command".into());
    }
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(dir)
        .env("VELORS_PLUGIN_ID", &m.id)
        .env("VELORS_PLUGIN_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!(
            "spawn {:?} failed: {} (subprocess plugins need the \
             interpreter/binary present; on Android there is none)",
            argv, e))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let (tx, rx) = flume::unbounded::<String>();
    std::thread::Builder::new()
        .name(format!("velors-plugin-{}-out", m.id))
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let id = m.id.clone();
    std::thread::Builder::new()
        .name(format!("velors-plugin-{}-err", m.id))
        .spawn(move || {
            for line in BufReader::new(stderr).lines() {
                match line {
                    Ok(l) => log_line(format!("[plugin:{}] {}", id, l)),
                    Err(_) => return,
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Proc {
        child,
        writer: Arc::new(Mutex::new(stdin)),
        lines: rx,
        next_id: 1,
    })
}

fn python_exe() -> String {
    if cfg!(windows) { "python".into() } else { "python3".into() }
}

fn proc_write(writer: &Arc<Mutex<ChildStdin>>, value: &Json) -> Result<(), String> {
    let mut w = writer.lock().map_err(|_| "stdin lock poisoned")?;
    writeln!(w, "{}", value).map_err(|e| format!("write to plugin: {}", e))?;
    w.flush().map_err(|e| format!("flush to plugin: {}", e))
}

// ---------------------------------------------------------------------------
// Native (cdylib C ABI) transport — trusted plugins only
// ---------------------------------------------------------------------------

type NativeFn = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type NativeEventFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> *const c_char;
type NativeCommandFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> *const c_char;
type NativeTaskFn = unsafe extern "C" fn(*mut c_void, u64, *const c_char);
type NativeVoidFn = unsafe extern "C" fn(*mut c_void);
type NativeFreeFn = unsafe extern "C" fn(*mut c_void, *const c_char);

#[repr(C)]
struct HostApi {
    abi_version: u32,
    log: unsafe extern "C" fn(*const c_char, *const c_char),
    host_call: unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VTable {
    abi_version: u32,
    on_load: Option<NativeFn>,
    on_enable: Option<NativeVoidFn>,
    on_disable: Option<NativeVoidFn>,
    handle_event: Option<NativeEventFn>,
    handle_command: Option<NativeCommandFn>,
    handle_task: Option<NativeTaskFn>,
    handle_service: Option<NativeCommandFn>,
    free_string: Option<NativeFreeFn>,
    destroy: Option<NativeVoidFn>,
}

struct Native {
    _lib: libloading::Library,
    vtable: VTable,
    self_ptr: *mut c_void,
}

thread_local! {
    static CURRENT_MANAGER: Cell<*mut PluginManager> = const { Cell::new(std::ptr::null_mut()) };
    static CURRENT_PLUGIN: RefCell<String> = const { RefCell::new(String::new()) };
    static HOST_RESULT: RefCell<Option<CString>> = const { RefCell::new(None) };
}

unsafe extern "C" fn native_host_log(level: *const c_char, msg: *const c_char) {
    let level = if level.is_null() { "info" } else {
        CStr::from_ptr(level).to_str().unwrap_or("info")
    };
    let msg = if msg.is_null() { "" } else {
        CStr::from_ptr(msg).to_str().unwrap_or("")
    };
    let plugin = CURRENT_PLUGIN.with(|p| p.borrow().clone());
    log_line(format!("[plugin:{}] [{}] {}", plugin, level, msg));
}

/// Returns a host-owned NUL-terminated JSON string, valid until the
/// next host_call on this thread (the SDK copies it immediately).
unsafe extern "C" fn native_host_call(
    call: *const c_char,
    args_json: *const c_char,
) -> *const c_char {
    let call = if call.is_null() { "" } else {
        CStr::from_ptr(call).to_str().unwrap_or("")
    }.to_string();
    let args: Json = if args_json.is_null() {
        json!({})
    } else {
        serde_json::from_str(CStr::from_ptr(args_json).to_str().unwrap_or("{}"))
            .unwrap_or_else(|_| json!({}))
    };
    let mgr_ptr = CURRENT_MANAGER.with(|c| c.get());
    let plugin = CURRENT_PLUGIN.with(|p| p.borrow().clone());
    let result = if mgr_ptr.is_null() {
        json!({"error": "no plugin context"})
    } else {
        match (*mgr_ptr).handle_host_call(&plugin, &call, &args) {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        }
    };
    let text = result.to_string();
    HOST_RESULT.with(|cell| {
        let mut slot = cell.borrow_mut();
        *slot = CString::new(text).ok();
        slot.as_ref().map(|c| c.as_ptr()).unwrap_or(std::ptr::null())
    })
}

fn load_native(m: &Manifest, dir: &Path) -> Result<(Native, Json), String> {
    if cfg!(target_os = "android")
        && std::env::var_os("VELORS_ALLOW_NATIVE_ANDROID").is_none()
    {
        return Err(format!(
            "plugin {}: native plugins are disabled on Android \
             (loading a .so from app storage is restricted and \
             unverified on device) — desktop only for now; set \
             VELORS_ALLOW_NATIVE_ANDROID=1 only for a verified \
             sideload. WASM is the planned Android transport \
             (not yet implemented)", m.id));
    }
    let path = dir.join(&m.entry);
    let lib = unsafe { libloading::Library::new(&path) }.map_err(|e| {
        format!("load native plugin {}: {} (native plugins are \
                 per-platform builds; on Android loading a .so from \
                 app storage is restricted)", path.display(), e)
    })?;
    type InitFn = unsafe extern "C" fn(
        *const HostApi, *mut VTable, *mut *mut c_void,
    ) -> i32;
    let init: libloading::Symbol<InitFn> = unsafe {
        lib.get(b"velors_plugin_init\0")
    }.map_err(|e| format!("{}: missing velors_plugin_init: {}", path.display(), e))?;
    // The plugin stores this pointer for its whole lifetime
    // (PluginBox in the SDK), so it must be 'static, not a stack
    // local — a dangling host pointer segfaults on first host call.
    static HOST_API: HostApi = HostApi {
        abi_version: NATIVE_ABI_VERSION,
        log: native_host_log,
        host_call: native_host_call,
    };
    let host = &HOST_API;
    let mut vtable = VTable {
        abi_version: 0,
        on_load: None,
        on_enable: None,
        on_disable: None,
        handle_event: None,
        handle_command: None,
        handle_task: None,
        handle_service: None,
        free_string: None,
        destroy: None,
    };
    let mut self_ptr: *mut c_void = std::ptr::null_mut();
    let rc = unsafe { init(host, &mut vtable, &mut self_ptr) };
    if rc != 0 {
        return Err(format!("plugin {}: velors_plugin_init returned {}", m.id, rc));
    }
    if vtable.abi_version != NATIVE_ABI_VERSION {
        return Err(format!(
            "plugin {}: native ABI {} != host {} (rebuild against the \
             current SDK)", m.id, vtable.abi_version, NATIVE_ABI_VERSION));
    }
    log_line(format!(
        "[plugins] WARNING: native plugin {} loaded — trusted code, \
         shares the server address space, cannot be unloaded/reloaded \
         without a restart", m.id));
    Ok((Native { _lib: lib, vtable, self_ptr }, json!({})))
}

enum Runtime {
    None,
    Subprocess(Box<Proc>),
    Native(Box<Native>),
}

struct Plugin {
    manifest: Manifest,
    dir: PathBuf,
    state: PluginState,
    runtime: Runtime,
    strikes: u32,
    config: Json,
    kv: serde_json::Map<String, Json>,
    last_error: String,
    stats: HandlerStats,
    /// Manifest+entry fingerprint at load, for `reload_changed`.
    fingerprint: String,
    /// Staged copy of the plugin folder taken at load time, so
    /// transactional reload can roll back to the *running* code
    /// even though the files on disk have already changed.
    rollback_dir: Option<PathBuf>,
}

// ---------------------------------------------------------------------------
// PluginManager
// ---------------------------------------------------------------------------

pub struct PluginManager {
    data_dir: PathBuf,
    enabled: bool,
    plugins: Vec<Plugin>,
    listeners: Vec<Listener>,
    next_order: u64,
    tasks: Vec<Task>,
    next_task_id: u64,
    /// Async scheduler completions: (plugin_id, task_id, name).
    async_tx: flume::Sender<(String, u64, String)>,
    async_rx: flume::Receiver<(String, u64, String)>,
    services: HashMap<String, Service>,
    /// node -> (default, children), merged from all manifests.
    perm_defaults: HashMap<String, (String, Vec<String>)>,
    /// player name (lowercase) -> granted nodes, persisted.
    grants: HashMap<String, HashSet<String>>,
    /// Queued world-mutating host actions for server.rs to apply.
    actions: Vec<Json>,
    /// Snapshot for read host calls (refreshed by server.rs).
    snapshot_players: Json,
    snapshot_server: Json,
    /// World snapshot data: {"time_of_day", "weather", "tick",
    /// "blocks": {"dim:x,y,z": {"block": …}}, "entities": […]}.
    snapshot_world: Json,
    /// Live read callbacks (preferred over snapshot data).
    host_callbacks: HostCallbacks,
    watchdog: Watchdog,
    watchdog_started: bool,
    /// Pending forms: form_id -> (plugin_id, player name).
    pending_forms: HashMap<u64, (String, String)>,
    next_form_id: u64,
    /// Plugin-set scoreboard/bossbar mirror (server is
    /// authoritative; this is what plugins set, for readback).
    scoreboard_state: Json,
    bossbar_state: Json,
    current_tick: u64,
    service_depth: u32,
}

impl Drop for PluginManager {
    fn drop(&mut self) {
        self.watchdog.stop.store(true, Ordering::SeqCst);
    }
}

impl PluginManager {
    pub fn new(data_dir: PathBuf, enabled: bool) -> Self {
        let (async_tx, async_rx) = flume::unbounded();
        let mut mgr = PluginManager {
            data_dir,
            enabled,
            plugins: Vec::new(),
            listeners: Vec::new(),
            next_order: 1,
            tasks: Vec::new(),
            next_task_id: 1,
            async_tx,
            async_rx,
            services: HashMap::new(),
            perm_defaults: HashMap::new(),
            grants: HashMap::new(),
            actions: Vec::new(),
            snapshot_players: json!([]),
            snapshot_server: json!({}),
            snapshot_world: json!({}),
            host_callbacks: HostCallbacks::default(),
            watchdog: Watchdog::default(),
            watchdog_started: false,
            pending_forms: HashMap::new(),
            next_form_id: 1,
            scoreboard_state: json!({"objectives": {}}),
            bossbar_state: json!({"bars": {}}),
            current_tick: 0,
            service_depth: 0,
        };
        mgr.load_grants();
        mgr
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.data_dir.join("plugins")
    }

    pub fn set_snapshot(&mut self, players: Json, server: Json) {
        self.snapshot_players = players;
        self.snapshot_server = server;
    }

    /// World/entity snapshot data for read host calls. Shape:
    /// `{"time_of_day": 6000, "weather": "clear", "tick": 123,
    ///   "blocks": {"0:10,64,-3": {"block": "minecraft:stone"}},
    ///   "entities": [{"id": 7, "type": "minecraft:zombie",
    ///                 "dimension": 0, "position": {"x":…},
    ///                 "health": 20, "max_health": 20}]}`.
    /// `time_of_day`/`weather`/`tick` may also ride in the server
    /// snapshot (they already do); world snapshot wins when set.
    pub fn set_world_snapshot(&mut self, world: Json) {
        self.snapshot_world = world;
    }

    /// Feed one world-snapshot section (`biomes`, `entities`,
    /// `chunks`, …) without wiping the others. server.rs feeds
    /// biomes/entities at 1 Hz today; chunk/height feeds can
    /// land independently through here (072-wave2-C).
    pub fn feed_world_snapshot_section(
        &mut self, section: &str, value: Json,
    ) {
        merge_snapshot_section(
            &mut self.snapshot_world, section, value);
    }

    /// Register live read callbacks (preferred over snapshots).
    /// server.rs hook: call once after constructing the manager
    /// with closures over shared world state, or keep feeding
    /// snapshots — either makes the read API answer real data.
    pub fn set_host_callbacks(&mut self, callbacks: HostCallbacks) {
        self.host_callbacks = callbacks;
    }

    /// True when any plugin could receive a form response etc.
    /// (cheap gate for server.rs packet paths).
    pub fn has_pending_forms(&self) -> bool {
        !self.pending_forms.is_empty()
    }

    pub fn drain_actions(&mut self) -> Vec<Json> {
        std::mem::take(&mut self.actions)
    }

    pub fn has_listeners(&self, event: &str, phase: &str) -> bool {
        if !self.enabled || self.listeners.is_empty() {
            return false;
        }
        let event = normalize_event_name(event);
        self.listeners.iter().any(|l| {
            event_matches(&l.event, &event) && l.phase == phase
                && self.plugin_enabled(&l.plugin_id)
        })
    }

    fn plugin_enabled(&self, id: &str) -> bool {
        self.plugins.iter().any(|p| {
            p.manifest.id == id && p.state == PluginState::Enabled
        })
    }

    fn plugin_index(&self, id: &str) -> Option<usize> {
        self.plugins.iter().position(|p| p.manifest.id == id)
    }

    // -- discovery / lifecycle -------------------------------------------

    /// Scan plugins/, resolve dependencies, load + enable everything.
    pub fn load_all(&mut self) {
        if !self.enabled {
            log_line("[plugins] plugins-enabled=false; plugin runtime off");
            return;
        }
        let dir = self.plugins_dir();
        let mut manifests: Vec<(Manifest, PathBuf)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries.flatten()
                .map(|e| e.path()).filter(|p| p.is_dir()).collect();
            paths.sort();
            for path in paths {
                if !path.join("velors-plugin.toml").exists() {
                    continue;
                }
                match parse_manifest(&path) {
                    Ok(m) => {
                        if !api_compatible(&m.api) {
                            log_line(format!(
                                "[plugins] {}: api {:?} does not accept \
                                 host {} — skipped (rebuild against \
                                 plugin API {})",
                                m.id, m.api, PLUGIN_API_VERSION,
                                PLUGIN_API_VERSION));
                            continue;
                        }
                        if m.capabilities.is_none() {
                            log_line(format!(
                                "[plugins] {}: no [capabilities] in \
                                 manifest — legacy unrestricted host \
                                 API (declare capabilities to gate \
                                 sensitive calls)", m.id));
                        }
                        manifests.push((m, path));
                    }
                    Err(e) => log_line(format!("[plugins] [!] {}", e)),
                }
            }
        }
        // Dependency order: repeated passes, required deps first.
        let known: HashSet<String> = manifests.iter()
            .flat_map(|(m, _)| {
                let mut ids = vec![m.id.clone()];
                ids.extend(m.provides.clone());
                ids
            })
            .collect();
        let mut ordered: Vec<(Manifest, PathBuf)> = Vec::new();
        let mut remaining = manifests;
        let mut placed: HashSet<String> = HashSet::new();
        loop {
            let mut progress = false;
            let mut i = 0;
            while i < remaining.len() {
                let (m, _) = &remaining[i];
                let missing_required: Vec<&str> = m.dependencies.iter()
                    .filter(|(d, req)| *req && !known.contains(d))
                    .map(|(d, _)| d.as_str()).collect();
                if !missing_required.is_empty() {
                    log_line(format!(
                        "[plugins] {}: missing required dependencies {:?} — skipped",
                        m.id, missing_required));
                    remaining.remove(i);
                    progress = true;
                    continue;
                }
                let ready = m.dependencies.iter().all(|(d, _)| {
                    placed.contains(d) || !known.contains(d)
                });
                if ready {
                    let (m, path) = remaining.remove(i);
                    placed.insert(m.id.clone());
                    for p in &m.provides {
                        placed.insert(p.clone());
                    }
                    ordered.push((m, path));
                    progress = true;
                } else {
                    i += 1;
                }
            }
            if remaining.is_empty() || !progress {
                break;
            }
        }
        for (m, _) in &remaining {
            log_line(format!(
                "[plugins] {}: dependency cycle — skipped", m.id));
        }
        if ordered.is_empty() {
            log_line("[plugins] no plugins found in plugins/ \
                      (see docs/PLUGINS.md, examples/plugins/)");
            return;
        }
        for (manifest, path) in ordered {
            self.load_one(manifest, path);
        }
        // Enable phase (all on_load first, Bukkit order).
        let ids: Vec<String> = self.plugins.iter()
            .filter(|p| p.state == PluginState::Loaded)
            .map(|p| p.manifest.id.clone()).collect();
        for id in ids {
            let _ = self.enable(&id);
        }
        let enabled = self.plugins.iter()
            .filter(|p| p.state == PluginState::Enabled).count();
        log_line(format!(
            "[plugins] {} plugin(s) enabled, {} listener(s), {} command(s)",
            enabled, self.listeners.len(),
            self.all_commands().len()));
    }

    fn load_one(&mut self, manifest: Manifest, dir: PathBuf) {
        let id = manifest.id.clone();
        // Per-plugin config.toml + data/ (created from defaults).
        let _ = std::fs::create_dir_all(dir.join("data"));
        let config_path = dir.join("config.toml");
        if !config_path.exists() {
            let default = dir.join("config.default.toml");
            if default.exists() {
                let _ = std::fs::copy(&default, &config_path);
            } else {
                let _ = std::fs::write(
                    &config_path,
                    format!("# {} configuration (velors plugin)\n", id));
            }
        }
        let config = read_toml_json(&config_path);
        let kv = std::fs::read_to_string(dir.join("data").join("kv.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Json>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        for (node, default, children) in &manifest.permissions {
            self.perm_defaults.insert(
                node.clone(), (default.clone(), children.clone()));
        }
        let fingerprint = plugin_fingerprint(&dir, &manifest.entry);
        self.plugins.push(Plugin {
            manifest,
            dir,
            state: PluginState::Loaded,
            runtime: Runtime::None,
            strikes: 0,
            config,
            kv,
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint,
            rollback_dir: None,
        });
        let idx = self.plugins.len() - 1;
        match self.start_runtime(idx) {
            Ok(registration) => {
                self.register_listeners(&id, &registration);
                // Stage the running code for transactional
                // reload rollback (subprocess only; native
                // cannot reload). Copy is code+config, no data/.
                if self.plugins[idx].manifest.runtime_kind
                    == "subprocess"
                {
                    static STAGE_SEQ: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let stage = std::env::temp_dir().join(format!(
                        "velors-plugin-stage-{}-{}-{}", id,
                        std::process::id(),
                        STAGE_SEQ.fetch_add(1, Ordering::SeqCst)));
                    let src = self.plugins[idx].dir.clone();
                    if copy_plugin_dir(&src, &stage).is_ok() {
                        self.plugins[idx].rollback_dir = Some(stage);
                    }
                }
                let p = &self.plugins[idx];
                log_line(format!(
                    "[plugins] loaded {} v{} ({}, {})",
                    p.manifest.name, p.manifest.version,
                    p.manifest.runtime_kind, p.manifest.entry));
                self.fire_after("plugin.load", json!({"plugin": id}));
            }
            Err(e) => {
                self.plugins[idx].state = PluginState::Failed;
                self.plugins[idx].last_error = e.clone();
                log_line(format!("[plugins] [!] {} failed to load: {}", id, e));
            }
        }
    }

    /// Spawn/load the runtime and run the hello/on_load handshake.
    /// Returns the registration JSON {listeners:[...], commands:[...]}.
    fn start_runtime(&mut self, idx: usize) -> Result<Json, String> {
        let (kind, manifest, dir) = {
            let p = &self.plugins[idx];
            (p.manifest.runtime_kind.clone(), p.manifest.clone(), p.dir.clone())
        };
        if kind == "wasm" {
            return Err(format!(
                "plugin {}: WASM transport is not implemented yet \
                 (manifest/entry recognised; feasibility + spike \
                 criteria in docs/PLUGINS.md) — use subprocess \
                 (desktop) or native Rust for now", manifest.id));
        }
        if kind == "native" {
            let (native, _) = load_native(&manifest, &dir)?;
            self.plugins[idx].runtime = Runtime::Native(Box::new(native));
            let reg = self.native_call_json(
                idx, "on_load", &[],
                manifest.deadline_ms.max(1000))?;
            return Ok(reg);
        }
        let proc = spawn_subprocess(&manifest, &dir)?;
        self.plugins[idx].runtime = Runtime::Subprocess(Box::new(proc));
        let hello = json!({
            "api": PLUGIN_API_VERSION,
            "plugin": {
                "id": manifest.id, "name": manifest.name,
                "version": manifest.version,
                "dir": dir.to_string_lossy(),
                "data_dir": dir.join("data").to_string_lossy(),
                "config": self.plugins[idx].config.clone(),
            },
            "server": self.snapshot_server.clone(),
        });
        let reg = self.rpc_request(
            idx, "lifecycle.hello", hello, 5000)?;
        // on_load is a *request*, not a notification: host calls
        // inside on_load are serviced inline and on_enable can
        // never interleave before on_load returns. An on_load
        // error/timeout fails the load (transactional reload
        // relies on this to roll back).
        let deadline = manifest.deadline_ms.max(1000);
        self.rpc_request(idx, "lifecycle.load", json!({}), deadline)?;
        Ok(reg)
    }

    fn register_listeners(&mut self, plugin_id: &str, reg: &Json) {
        if let Some(list) = reg.get("listeners").and_then(|l| l.as_array()) {
            for l in list {
                let registered_event = s(l, "event");
                if registered_event.is_empty() {
                    continue;
                }
                let event = normalize_event_name(&registered_event);
                let phase = {
                    let p = s(l, "phase");
                    if p == "after" { "after".into() } else { "before".into() }
                };
                // Honest registration warnings (never silent
                // dead handlers): wrong phase for a catalog
                // event, or a name outside the catalog (custom
                // event — fires only via events.fire_custom, or
                // a typo of a builtin).
                match event_def(&event) {
                    Some(def) => {
                        if !def.phases.split('|').any(|p| p == phase) {
                            log_line(format!(
                                "[plugins] {}: {} is {}-only, handler \
                                 registered as {} will not fire — \
                                 use phase={:?}",
                                plugin_id, event, def.phases, phase,
                                def.phases.split('|').next().unwrap_or("before")));
                        }
                        if !def.wired {
                            log_line(format!(
                                "[plugins] {}: {} registered; server.rs \
                                 does not fire it yet (wiring: {})",
                                plugin_id, event, def.wiring));
                        }
                    }
                    None if event != "*" && !event.ends_with(".*") => {
                        log_line(format!(
                            "[plugins] {}: {:?} is not a builtin event \
                             (custom event: fires via \
                             events.fire_custom only; see \
                             events.list for the catalog)",
                            plugin_id, registered_event));
                    }
                    None => {}
                }
                self.listeners.push(Listener {
                    plugin_id: plugin_id.to_string(),
                    event,
                    registered_event,
                    phase,
                    priority: match l.get("priority") {
                        Some(Json::Number(n)) => n.as_u64()
                            .map(|v| v.min(5) as u8).unwrap_or(2),
                        _ => priority_rank(&s(l, "priority")),
                    },
                    ignore_cancelled: l.get("ignore_cancelled")
                        .and_then(|v| v.as_bool()).unwrap_or(false),
                    order: self.next_order,
                    handler: s(l, "handler"),
                });
                self.next_order += 1;
            }
        }
        // Commands registered in code merge with manifest commands
        // (manifest wins on name conflict; code-only commands are
        // added so AvailableCommands still advertises them).
        if let Some(cmds) = reg.get("commands").and_then(|c| c.as_array()) {
            if let Some(idx) = self.plugin_index(plugin_id) {
                for c in cmds {
                    let name = s(c, "name").to_lowercase();
                    if name.is_empty()
                        || self.plugins[idx].manifest.commands.iter()
                            .any(|mc| mc.name == name)
                    {
                        continue;
                    }
                    let params = str_list(c.get("params")).iter()
                        .map(|p| parse_param_spec(p)).collect();
                    self.plugins[idx].manifest.commands.push(PluginCommand {
                        name,
                        description: s(c, "description"),
                        usage: s(c, "usage"),
                        aliases: str_list(c.get("aliases")),
                        permission: c.get("permission")
                            .and_then(|p| p.as_str()).map(str::to_string),
                        params,
                        console: c.get("console")
                            .and_then(|x| x.as_bool()).unwrap_or(true),
                    });
                }
            }
        }
    }

    pub fn enable(&mut self, id: &str) -> Result<(), String> {
        let idx = self.plugin_index(id)
            .ok_or_else(|| format!("unknown plugin {}", id))?;
        match self.plugins[idx].state {
            PluginState::Enabled => return Ok(()),
            PluginState::Failed => {
                return Err(format!("{} failed to load: {}",
                                   id, self.plugins[idx].last_error));
            }
            PluginState::Disabled => {
                // Re-start runtime (native: cannot unload, so a
                // disabled native plugin just becomes active again;
                // its listeners were kept on disable, gated by
                // state, so re-enable does not lose them).
                if matches!(self.plugins[idx].runtime, Runtime::None) {
                    let reg = self.start_runtime(idx)?;
                    self.register_listeners(id, &reg);
                }
            }
            PluginState::Loaded => {}
        }
        // Enabled *before* on_enable so host calls / listener
        // checks inside it see a live plugin; an on_enable
        // error/timeout then fails the enable honestly (state
        // Failed, registrations cleaned) instead of leaving a
        // half-enabled plugin — transactional reload needs this.
        self.plugins[idx].state = PluginState::Enabled;
        self.plugins[idx].strikes = 0;
        if let Err(e) = self.call_lifecycle(idx, "enable") {
            self.plugins[idx].state = PluginState::Failed;
            self.plugins[idx].last_error = e.clone();
            self.cleanup_registrations(id, false);
            log_line(format!("[plugins] [!] {} on_enable failed: {}", id, e));
            return Err(format!("{} on_enable failed: {}", id, e));
        }
        self.fire_after("plugin.enable", json!({"plugin": id}));
        log_line(format!("[plugins] enabled {}", id));
        Ok(())
    }

    /// Drop a plugin's tasks/services (and listeners unless
    /// `keep_native_listeners`), pending forms. Shared by
    /// disable / failed enable / failed reload cleanup.
    fn cleanup_registrations(&mut self, id: &str, keep_native_listeners: bool) {
        for t in self.tasks.iter().filter(|t| t.plugin_id == id) {
            t.cancelled.store(true, Ordering::SeqCst);
        }
        self.tasks.retain(|t| t.plugin_id != id);
        let is_native = self.plugin_index(id)
            .map(|i| self.plugins[i].manifest.runtime_kind == "native")
            .unwrap_or(false);
        if !(keep_native_listeners && is_native) {
            self.listeners.retain(|l| l.plugin_id != id);
        }
        let dropped_services: Vec<String> = self.services.iter()
            .filter(|(_, svc)| svc.plugin_id == id)
            .map(|(name, _)| name.clone()).collect();
        self.services.retain(|_, svc| svc.plugin_id != id);
        for name in dropped_services {
            self.fire_after("service.unregister",
                json!({"service": name, "plugin": id}));
        }
        self.pending_forms.retain(|_, (pid, _)| pid != id);
    }

    pub fn disable(&mut self, id: &str) -> Result<(), String> {
        let idx = self.plugin_index(id)
            .ok_or_else(|| format!("unknown plugin {}", id))?;
        if self.plugins[idx].state != PluginState::Enabled
            && self.plugins[idx].state != PluginState::Loaded
        {
            return Ok(());
        }
        let _ = self.call_lifecycle(idx, "disable");
        self.plugins[idx].state = PluginState::Disabled;
        // Cancel tasks, drop services. Listeners: subprocess
        // listeners go (re-registered on restart); native
        // listeners stay registered but gated by state in
        // dispatch, so disable -> enable keeps working (the
        // library cannot be unloaded/re-registered anyway).
        self.cleanup_registrations(id, true);
        self.save_kv(idx);
        // Subprocess: graceful shutdown then kill. Native: mark
        // inactive only — the library stays mapped (documented).
        if let Runtime::Subprocess(proc) = &mut self.plugins[idx].runtime {
            let _ = proc_write(&proc.writer, &json!({
                "jsonrpc": "2.0", "method": "lifecycle.shutdown",
                "params": {},
            }));
            std::thread::sleep(Duration::from_millis(50));
            let _ = proc.child.kill();
            let _ = proc.child.wait();
        }
        if matches!(self.plugins[idx].runtime, Runtime::Subprocess(_)) {
            self.plugins[idx].runtime = Runtime::None;
        }
        log_line(format!("[plugins] disabled {}", id));
        self.fire_after("plugin.disable", json!({"plugin": id}));
        Ok(())
    }

    /// Remove a plugin entry entirely (kill subprocess, drop
    /// registrations). Used by transactional reload; not a
    /// public uninstall (files stay on disk).
    fn remove_plugin_entry(&mut self, id: &str) {
        let Some(idx) = self.plugin_index(id) else { return };
        if self.plugins[idx].state == PluginState::Enabled
            || self.plugins[idx].state == PluginState::Loaded
        {
            let _ = self.disable(id);
        }
        self.cleanup_registrations(id, false);
        if let Some(idx) = self.plugin_index(id) {
            if let Runtime::Subprocess(proc) =
                &mut self.plugins[idx].runtime
            {
                let _ = proc.child.kill();
                let _ = proc.child.wait();
            }
            if let Some(stage) = self.plugins[idx].rollback_dir.take() {
                let _ = std::fs::remove_dir_all(stage);
            }
            self.plugins.remove(idx);
        }
    }

    /// Transactional hot reload (subprocess plugins): the new
    /// manifest is parsed/validated *before* the old plugin is
    /// touched, the old folder is staged to a temp backup, and
    /// if the new code fails to load/enable the old version is
    /// reloaded from the backup (config/KV still point at the
    /// real folder) instead of vanishing mid-game. Native/WASM:
    /// reported honestly, old plugin untouched.
    pub fn reload(&mut self, id: Option<&str>) -> String {
        match id {
            Some(id) => {
                let Some(idx) = self.plugin_index(id) else {
                    // Maybe a newly dropped folder: rescan.
                    self.load_all();
                    return format!("rescanned plugins/ ({} not previously known)", id);
                };
                let kind = self.plugins[idx].manifest.runtime_kind.clone();
                if kind == "native" {
                    return format!(
                        "{} is a native plugin: reload needs a server \
                         restart (library cannot be unloaded)", id);
                }
                if kind == "wasm" {
                    return format!(
                        "{} is a WASM plugin: no WASM transport yet, \
                         nothing to reload", id);
                }
                let dir = self.plugins[idx].dir.clone();
                let old_manifest = self.plugins[idx].manifest.clone();
                let old_stats = self.plugins[idx].stats;
                // 1) Validate the new manifest first — a typo
                //    must not take the running plugin down.
                let new_manifest = match parse_manifest(&dir) {
                    Ok(m) => m,
                    Err(e) => return format!(
                        "reload {} aborted, old version still \
                         running: {}", id, e),
                };
                if new_manifest.id != id {
                    return format!(
                        "reload {} aborted, old version still \
                         running: manifest id changed to {}",
                        id, new_manifest.id);
                }
                if !api_compatible(&new_manifest.api) {
                    return format!(
                        "reload {} aborted, old version still \
                         running: api {:?} does not accept host {}",
                        id, new_manifest.api, PLUGIN_API_VERSION);
                }
                if new_manifest.runtime_kind != "subprocess" {
                    return format!(
                        "reload {} aborted, old version still \
                         running: runtime kind changed to {} \
                         (restart to switch transports)",
                        id, new_manifest.runtime_kind);
                }
                if new_manifest.command.is_none()
                    && !dir.join(&new_manifest.entry).exists()
                {
                    return format!(
                        "reload {} aborted, old version still \
                         running: entry {:?} not found",
                        id, new_manifest.entry);
                }
                // 2) The rollback copy was staged at load time
                //    (files on disk are already the new code).
                let backup = self.plugins[idx].rollback_dir.take()
                    .unwrap_or_default();
                let staged = !backup.as_os_str().is_empty()
                    && backup.join(&old_manifest.entry).exists();
                // 3) Swap.
                self.remove_plugin_entry(id);
                self.load_one(new_manifest, dir.clone());
                let new_ok = self.plugin_index(id)
                    .map(|i| self.plugins[i].state != PluginState::Failed)
                    .unwrap_or(false)
                    && self.enable(id).is_ok();
                if new_ok {
                    if let Some(i) = self.plugin_index(id) {
                        self.plugins[i].stats = old_stats;
                    }
                    let _ = std::fs::remove_dir_all(&backup);
                    self.fire_after("plugin.reload",
                        json!({"plugin": id, "rolled_back": false}));
                    return format!("reloaded {}", id);
                }
                let why = self.plugin_index(id)
                    .map(|i| self.plugins[i].last_error.clone())
                    .unwrap_or_else(|| "load failed".into());
                // 4) Roll back to the staged old version. The
                //    new (broken) files stay on disk for fixing;
                //    the running process comes from the backup,
                //    config/KV/data_dir point at the real folder.
                self.remove_plugin_entry(id);
                if staged {
                    self.load_one(old_manifest, backup.clone());
                    match self.enable(id) {
                        Ok(()) => {
                            if let Some(i) = self.plugin_index(id) {
                                self.plugins[i].stats = old_stats;
                                self.plugins[i].dir = dir.clone();
                                self.plugins[i].fingerprint =
                                    plugin_fingerprint(
                                        &dir,
                                        &self.plugins[i].manifest
                                            .entry.clone());
                            }
                            self.fire_after("plugin.reload",
                                json!({"plugin": id,
                                       "rolled_back": true}));
                            format!(
                                "reload {} failed ({}); rolled back \
                                 to previous version", id, why)
                        }
                        Err(e) => format!(
                            "reload {} failed ({}); rollback also \
                             failed: {}", id, why, e),
                    }
                } else {
                    format!(
                        "reload {} failed ({}); no rollback staged \
                         (backup copy failed)", id, why)
                }
            }
            None => {
                let ids: Vec<String> = self.plugins.iter()
                    .map(|p| p.manifest.id.clone()).collect();
                let mut out = Vec::new();
                for id in ids {
                    out.push(self.reload(Some(&id)));
                }
                // Pick up newly added plugin folders too.
                let before = self.plugins.len();
                self.load_all_new();
                if self.plugins.len() > before {
                    out.push(format!(
                        "loaded {} new plugin(s)",
                        self.plugins.len() - before));
                }
                if out.is_empty() {
                    "no plugins to reload".into()
                } else {
                    out.join("; ")
                }
            }
        }
    }

    /// Reload subprocess plugins whose manifest/entry changed on
    /// disk since load (file-watcher without a watcher thread).
    /// server.rs hook: call ~1/s from the tick loop (cheap stat
    /// per plugin) or on `/plugins reload`. Returns summaries.
    pub fn reload_changed(&mut self) -> Vec<String> {
        let changed: Vec<String> = self.plugins.iter()
            .filter(|p| {
                p.state == PluginState::Enabled
                    && p.manifest.runtime_kind == "subprocess"
                    && plugin_fingerprint(&p.dir, &p.manifest.entry)
                        != p.fingerprint
            })
            .map(|p| p.manifest.id.clone())
            .collect();
        changed.iter().map(|id| self.reload(Some(id))).collect()
    }

    fn load_all_new(&mut self) {
        let dir = self.plugins_dir();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries.flatten()
                .map(|e| e.path()).filter(|p| p.is_dir()).collect();
            paths.sort();
            for path in paths {
                if !path.join("velors-plugin.toml").exists() {
                    continue;
                }
                if let Ok(m) = parse_manifest(&path) {
                    if self.plugin_index(&m.id).is_none()
                        && api_compatible(&m.api)
                    {
                        let id = m.id.clone();
                        self.load_one(m, path);
                        let _ = self.enable(&id);
                    }
                }
            }
        }
    }

    fn call_lifecycle(&mut self, idx: usize, what: &str) -> Result<(), String> {
        match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => {
                let method = if what == "enable" {
                    "lifecycle.enable"
                } else {
                    "lifecycle.disable"
                };
                // Request (not notify) so host calls made inside
                // on_enable/on_disable are serviced synchronously.
                let deadline = self.plugins[idx].manifest.deadline_ms.max(1000);
                self.rpc_request(idx, method, json!({}), deadline)?;
                Ok(())
            }
            Runtime::Native(_) => {
                let deadline =
                    self.plugins[idx].manifest.deadline_ms.max(1000);
                self.native_call_void(idx, what, deadline)
            }
            Runtime::None => Ok(()),
        }
    }

    fn save_kv(&self, idx: usize) {
        let p = &self.plugins[idx];
        let path = p.dir.join("data").join("kv.json");
        let _ = std::fs::write(
            &path, Json::Object(p.kv.clone()).to_string());
    }

    // -- subprocess RPC ---------------------------------------------------

    fn rpc_notify(&mut self, idx: usize, method: &str, params: Json)
        -> Result<(), String>
    {
        let writer = match &self.plugins[idx].runtime {
            Runtime::Subprocess(proc) => proc.writer.clone(),
            _ => return Err("not a subprocess plugin".into()),
        };
        proc_write(&writer, &json!({
            "jsonrpc": "2.0", "method": method, "params": params,
        }))
    }

    /// Synchronous request/response. While waiting, `host.call`
    /// requests from the plugin are serviced inline (full-duplex
    /// pipe), which is what lets a before-handler call
    /// `player.send_message(...)` and then return the mutated event.
    fn rpc_request(
        &mut self,
        idx: usize,
        method: &str,
        params: Json,
        deadline_ms: u64,
    ) -> Result<Json, String> {
        // Handler timing stats (event/command/task/service only;
        // lifecycle/hello are not handler latency).
        let started = Instant::now();
        let result = self.rpc_request_inner(idx, method, params, deadline_ms);
        if method.starts_with("event.")
            || method.starts_with("command.")
            || method.starts_with("task.")
            || method.starts_with("service.")
        {
            self.record_handler(idx, started.elapsed(), deadline_ms);
        }
        result
    }

    fn rpc_request_inner(
        &mut self,
        idx: usize,
        method: &str,
        params: Json,
        deadline_ms: u64,
    ) -> Result<Json, String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let (writer, lines, req_id) = match &mut self.plugins[idx].runtime {
            Runtime::Subprocess(proc) => {
                let id = proc.next_id;
                proc.next_id += 1;
                (proc.writer.clone(), proc.lines.clone(), id)
            }
            _ => return Err("not a subprocess plugin".into()),
        };
        proc_write(&writer, &json!({
            "jsonrpc": "2.0", "id": req_id, "method": method,
            "params": params,
        }))?;
        let deadline = Instant::now() + Duration::from_millis(deadline_ms);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "plugin {} timed out on {} ({} ms)",
                    plugin_id, method, deadline_ms));
            }
            let line = match lines.recv_timeout(remaining) {
                Ok(l) => l,
                Err(_) => {
                    return Err(format!(
                        "plugin {} timed out / exited on {}",
                        plugin_id, method));
                }
            };
            let msg: Json = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => {
                    // SDKs must keep stdout protocol-only; anything
                    // else is treated as a log line, not a crash.
                    log_line(format!("[plugin:{}] {}", plugin_id, line));
                    continue;
                }
            };
            if msg.get("method").and_then(|m| m.as_str()) == Some("host.call") {
                let call_id = msg.get("id").cloned().unwrap_or(json!(null));
                let p = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                let call = s(&p, "call");
                let args = p.get("args").cloned().unwrap_or_else(|| json!({}));
                let reply = match self.handle_host_call(&plugin_id, &call, &args) {
                    Ok(v) => json!({"jsonrpc": "2.0", "id": call_id, "result": v}),
                    Err(e) => json!({"jsonrpc": "2.0", "id": call_id,
                        "error": {"code": -32000, "message": e}}),
                };
                proc_write(&writer, &reply)?;
                continue;
            }
            if msg.get("id").and_then(|i| i.as_u64()) == Some(req_id) {
                if let Some(err) = msg.get("error") {
                    return Err(format!(
                        "plugin {} error on {}: {}",
                        plugin_id, method,
                        err.get("message").and_then(|m| m.as_str())
                            .unwrap_or("unknown")));
                }
                return Ok(msg.get("result").cloned().unwrap_or(json!(null)));
            }
            // Stale/late response or notification: ignore.
        }
    }

    /// Drain unsolicited host.call requests (from after-event /
    /// task / background-thread code in subprocess plugins).
    pub fn poll(&mut self) {
        if !self.enabled {
            return;
        }
        for idx in 0..self.plugins.len() {
            if self.plugins[idx].state != PluginState::Enabled {
                continue;
            }
            let (writer, lines, plugin_id) = match &self.plugins[idx].runtime {
                Runtime::Subprocess(proc) => (
                    proc.writer.clone(), proc.lines.clone(),
                    self.plugins[idx].manifest.id.clone(),
                ),
                _ => continue,
            };
            // Bounded drain so one chatty plugin cannot eat the tick.
            for _ in 0..64 {
                let Ok(line) = lines.try_recv() else { break };
                let Ok(msg) = serde_json::from_str::<Json>(&line) else {
                    log_line(format!("[plugin:{}] {}", plugin_id, line));
                    continue;
                };
                if msg.get("method").and_then(|m| m.as_str())
                    == Some("host.call")
                {
                    let call_id = msg.get("id").cloned().unwrap_or(json!(null));
                    let p = msg.get("params").cloned()
                        .unwrap_or_else(|| json!({}));
                    let reply = match self.handle_host_call(
                        &plugin_id, &s(&p, "call"),
                        &p.get("args").cloned().unwrap_or_else(|| json!({})),
                    ) {
                        Ok(v) => json!({"jsonrpc": "2.0", "id": call_id,
                                        "result": v}),
                        Err(e) => json!({"jsonrpc": "2.0", "id": call_id,
                            "error": {"code": -32000, "message": e}}),
                    };
                    let _ = proc_write(&writer, &reply);
                }
            }
            // Reap dead subprocesses.
            if let Runtime::Subprocess(proc) = &mut self.plugins[idx].runtime {
                if let Ok(Some(status)) = proc.child.try_wait() {
                    log_line(format!(
                        "[plugins] [!] {} process exited ({}) — disabled",
                        plugin_id, status));
                    self.plugins[idx].state = PluginState::Failed;
                    self.plugins[idx].last_error =
                        format!("process exited {}", status);
                    self.plugins[idx].runtime = Runtime::None;
                    self.listeners.retain(|l| l.plugin_id != plugin_id);
                }
            }
        }
    }

    // -- native calls ------------------------------------------------------

    fn with_native_context<R>(
        &mut self,
        idx: usize,
        f: impl FnOnce(&Native) -> R,
    ) -> Option<R> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        CURRENT_MANAGER.with(|c| c.set(self as *mut PluginManager));
        CURRENT_PLUGIN.with(|p| *p.borrow_mut() = plugin_id);
        let out = match &self.plugins[idx].runtime {
            Runtime::Native(native) => Some(f(native)),
            _ => None,
        };
        CURRENT_MANAGER.with(|c| c.set(std::ptr::null_mut()));
        CURRENT_PLUGIN.with(|p| p.borrow_mut().clear());
        out
    }

    fn native_take_string(&mut self, idx: usize, ptr: *const c_char)
        -> Option<String>
    {
        if ptr.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(ptr) }
            .to_str().map(str::to_string).ok();
        // Let the plugin free its allocation.
        let _ = self.with_native_context(idx, |native| unsafe {
            if let Some(free) = native.vtable.free_string {
                free(native.self_ptr, ptr);
            }
        });
        text
    }

    /// Record one handler timing; returns true on deadline overrun.
    fn record_handler(&mut self, idx: usize, elapsed: Duration,
                      deadline_ms: u64) -> bool {
        if idx < self.plugins.len() {
            self.plugins[idx].stats.record(elapsed, deadline_ms)
        } else {
            elapsed > Duration::from_millis(deadline_ms)
        }
    }

    /// Native handler call with deadline accounting + watchdog.
    /// Native code cannot be preempted/killed safely, so an
    /// overrun is detected on return: the result is discarded
    /// (Err) and the caller strikes the plugin. The watchdog
    /// thread logs the stuck plugin/event *while* it runs.
    fn native_call_json(
        &mut self,
        idx: usize,
        what: &str,
        args: &[&str],
        deadline_ms: u64,
    ) -> Result<Json, String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let label = if what == "event" && !args.is_empty() {
            format!("event {} ({})", args[0],
                    args.get(1).copied().unwrap_or(""))
        } else {
            what.to_string()
        };
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(&plugin_id, &label, deadline_ms);
        let started = Instant::now();
        let cargs: Vec<CString> = args.iter()
            .map(|a| CString::new(*a).unwrap_or_default()).collect();
        let ptr = self.with_native_context(idx, |native| unsafe {
            match what {
                "on_load" => native.vtable.on_load
                    .map(|f| f(native.self_ptr)),
                "event" => native.vtable.handle_event.map(|f| {
                    f(native.self_ptr, cargs[0].as_ptr(),
                      cargs[1].as_ptr(), cargs[2].as_ptr())
                }),
                "command" | "service" => {
                    let f = if what == "command" {
                        native.vtable.handle_command
                    } else {
                        native.vtable.handle_service
                    };
                    f.map(|f| f(native.self_ptr, cargs[0].as_ptr(),
                                cargs[1].as_ptr(), cargs[2].as_ptr()))
                }
                _ => None,
            }
        }).flatten();
        let result = match ptr {
            Some(p) => match self.native_take_string(idx, p) {
                Some(text) => serde_json::from_str(&text)
                    .map_err(|e| format!("native plugin bad JSON: {}", e)),
                None => Ok(json!(null)),
            },
            None => Ok(json!(null)),
        };
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            log_line(format!(
                "[plugins] WATCHDOG: native plugin {} {} took {} ms \
                 (deadline {} ms) — result discarded",
                plugin_id, label, elapsed.as_millis(), deadline_ms));
            return Err(format!(
                "native handler {} exceeded deadline ({} ms > {} ms)",
                label, elapsed.as_millis(), deadline_ms));
        }
        result
    }

    fn native_call_void(&mut self, idx: usize, what: &str,
                        deadline_ms: u64) -> Result<(), String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(
            &plugin_id, &format!("lifecycle.{}", what), deadline_ms);
        let started = Instant::now();
        let _ = self.with_native_context(idx, |native| unsafe {
            let f = if what == "enable" {
                native.vtable.on_enable
            } else {
                native.vtable.on_disable
            };
            if let Some(f) = f {
                f(native.self_ptr);
            }
        });
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            log_line(format!(
                "[plugins] WATCHDOG: native plugin {} lifecycle.{} \
                 took {} ms (deadline {} ms)",
                plugin_id, what, elapsed.as_millis(), deadline_ms));
            return Err(format!(
                "native lifecycle.{} exceeded deadline ({} ms > {} ms)",
                what, elapsed.as_millis(), deadline_ms));
        }
        Ok(())
    }

    fn native_call_task(&mut self, idx: usize, task_id: u64, name: &str)
        -> Result<(), String>
    {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let deadline_ms = self.plugins[idx].manifest.deadline_ms;
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(
            &plugin_id, &format!("task {}", name), deadline_ms);
        let started = Instant::now();
        let cname = CString::new(name).unwrap_or_default();
        let _ = self.with_native_context(idx, |native| unsafe {
            if let Some(f) = native.vtable.handle_task {
                f(native.self_ptr, task_id, cname.as_ptr());
            }
        });
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            return Err(format!(
                "native task {} exceeded deadline ({} ms > {} ms)",
                name, elapsed.as_millis(), deadline_ms));
        }
        Ok(())
    }

    // -- events ------------------------------------------------------------

    fn sorted_listeners(&self, event: &str, phase: &str) -> Vec<Listener> {
        let event = normalize_event_name(event);
        let mut list: Vec<Listener> = self.listeners.iter()
            .filter(|l| {
                event_matches(&l.event, &event) && l.phase == phase
                    && self.plugin_enabled(&l.plugin_id)
            })
            .cloned().collect();
        list.sort_by_key(|l| (l.priority, l.order));
        list
    }

    fn strike(&mut self, plugin_id: &str, why: &str) {
        if let Some(idx) = self.plugin_index(plugin_id) {
            self.plugins[idx].strikes += 1;
            let strikes = self.plugins[idx].strikes;
            log_line(format!(
                "[plugins] [!] {} handler error (strike {}/{}): {}",
                plugin_id, strikes, MAX_STRIKES, why));
            if strikes >= MAX_STRIKES {
                log_line(format!(
                    "[plugins] [!] {} auto-disabled after {} strikes",
                    plugin_id, strikes));
                let _ = self.disable(plugin_id);
            }
        }
    }

    /// Before-event: cancellable + mutable, priority ordered.
    /// Returns the (possibly mutated) event object; check
    /// `cancelled`. Monitor-priority mutations are ignored.
    pub fn fire_before(&mut self, event: &str, mut data: Json) -> Json {
        let event_owned = normalize_event_name(event);
        let event = event_owned.as_str();
        if !self.enabled {
            return data;
        }
        if !data.is_object() {
            data = json!({"value": data});
        }
        if data.get("cancelled").is_none() {
            data["cancelled"] = json!(false);
        }
        data["_event"] = json!(event);
        data["_phase"] = json!("before");
        let def = event_def(event);
        if let Some(def) = def {
            data["_cancellable"] = json!(def.cancellable);
            if !def.cancellable {
                data["cancelled"] = json!(false);
            }
        }
        // Global per-event budget: N listeners cannot stack N
        // deadlines into one tick stall. Each handler gets
        // min(its manifest deadline, remaining budget).
        let budget_end = Instant::now()
            + Duration::from_millis(EVENT_BUDGET_MS);
        for listener in self.sorted_listeners(event, "before") {
            // Re-check per listener: a strike earlier in this
            // dispatch may have auto-disabled this plugin.
            if !self.plugin_enabled(&listener.plugin_id) {
                continue;
            }
            let cancelled = data.get("cancelled")
                .and_then(|c| c.as_bool()).unwrap_or(false);
            if cancelled && listener.ignore_cancelled {
                continue;
            }
            let remaining = budget_end
                .saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                log_line(format!(
                    "[plugins] {} before-event budget ({} ms) \
                     exhausted; skipping {} and later listeners",
                    event, EVENT_BUDGET_MS, listener.plugin_id));
                break;
            }
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            let deadline = self.plugins[idx].manifest.deadline_ms
                .min(remaining.as_millis() as u64).max(1);
            let result = match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => self.rpc_request(
                    idx, "event.before",
                    json!({"event": listener.registered_event,
                           "data": data.clone(),
                           "handler": listener.handler}),
                    deadline),
                Runtime::Native(_) => self.native_call_json(
                    idx, "event",
                    &[event, "before", &data.to_string()], deadline),
                Runtime::None => continue,
            };
            match result {
                Ok(mutated) if mutated.is_object() => {
                    if listener.priority >= 5 {
                        // MONITOR: observe-only.
                        continue;
                    }
                    match def {
                        // Builtin event: only declared mutable
                        // fields (+ cancelled when cancellable)
                        // may change; identity fields (player,
                        // entity, position, ...) are restored so
                        // a handler cannot spoof the record the
                        // server passed in. Custom events keep
                        // the free-form payload contract.
                        Some(def) => {
                            for field in def.mutable {
                                if let Some(v) = mutated.get(*field) {
                                    data[*field] = v.clone();
                                }
                            }
                            if def.cancellable {
                                if let Some(c) =
                                    mutated.get("cancelled")
                                {
                                    data["cancelled"] = c.clone();
                                }
                            } else {
                                data["cancelled"] = json!(false);
                            }
                        }
                        None => {
                            data = mutated;
                            if data.get("cancelled").is_none() {
                                data["cancelled"] = json!(false);
                            }
                            data["_event"] = json!(event);
                            data["_phase"] = json!("before");
                        }
                    }
                }
                Ok(_) => {}
                // Includes native deadline overruns: mutation
                // discarded, strike counted (3 = auto-disable).
                Err(e) => self.strike(&listener.plugin_id, &e),
            }
        }
        data
    }

    /// After-event: observe-only, cannot cancel. Subprocess
    /// notifications are fire-and-forget; host calls they make are
    /// serviced by `poll()` on the next tick. Native after
    /// handlers are timed/watchdogged like before handlers.
    pub fn fire_after(&mut self, event: &str, mut data: Json) {
        let event_owned = normalize_event_name(event);
        let event = event_owned.as_str();
        if !self.enabled {
            return;
        }
        if !data.is_object() {
            data = json!({"value": data});
        }
        data["_event"] = json!(event);
        data["_phase"] = json!("after");
        if data.get("cancelled").is_none() {
            data["cancelled"] = json!(false);
        }
        for listener in self.sorted_listeners(event, "after") {
            if !self.plugin_enabled(&listener.plugin_id) {
                continue;
            }
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => {
                    let _ = self.rpc_notify(idx, "event.after",
                        json!({"event": listener.registered_event,
                               "data": data.clone(),
                               "handler": listener.handler}));
                }
                Runtime::Native(_) => {
                    let deadline =
                        self.plugins[idx].manifest.deadline_ms;
                    if let Err(e) = self.native_call_json(
                        idx, "event",
                        &[event, "after", &data.to_string()], deadline)
                    {
                        self.strike(&listener.plugin_id, &e);
                    }
                }
                Runtime::None => {}
            }
        }
    }

    /// Deliver an after-event to one plugin only (form responses).
    fn fire_after_to(&mut self, plugin_id: &str, event: &str,
                     mut data: Json) {
        let event_owned = normalize_event_name(event);
        let event = event_owned.as_str();
        if !self.enabled || !self.plugin_enabled(plugin_id) {
            return;
        }
        if !data.is_object() {
            data = json!({"value": data});
        }
        data["_event"] = json!(event);
        data["_phase"] = json!("after");
        for listener in self.sorted_listeners(event, "after") {
            if listener.plugin_id != plugin_id
                || !self.plugin_enabled(plugin_id)
            {
                continue;
            }
            let Some(idx) = self.plugin_index(plugin_id) else {
                return;
            };
            match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => {
                    let _ = self.rpc_notify(idx, "event.after",
                        json!({"event": listener.registered_event,
                               "data": data.clone(),
                               "handler": listener.handler}));
                }
                Runtime::Native(_) => {
                    let deadline =
                        self.plugins[idx].manifest.deadline_ms;
                    if let Err(e) = self.native_call_json(
                        idx, "event",
                        &[event, "after", &data.to_string()], deadline)
                    {
                        self.strike(plugin_id, &e);
                    }
                }
                Runtime::None => {}
            }
        }
    }

    /// A Bedrock form response came back. server.rs hook: call
    /// from the ModalFormResponse packet handler with the player
    /// record/name, the form_id from the queued
    /// `player.send_form` action, and the decoded response
    /// (button index / array / null when closed). Delivers
    /// `form.response` (after) to the owning plugin only.
    /// Returns false for unknown/stale form ids.
    pub fn handle_form_response(
        &mut self,
        player: Json,
        form_id: u64,
        response: Json,
    ) -> bool {
        let Some((plugin_id, _player_name)) =
            self.pending_forms.remove(&form_id)
        else {
            return false;
        };
        self.fire_after_to(&plugin_id, "form.response", json!({
            "player": player,
            "form_id": form_id,
            "response": response,
            "closed": response.is_null(),
        }));
        true
    }

    // -- commands ------------------------------------------------------------

    pub fn all_commands(&self) -> Vec<(String, PluginCommand)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if p.state != PluginState::Enabled {
                continue;
            }
            for c in &p.manifest.commands {
                out.push((p.manifest.id.clone(), c.clone()));
            }
        }
        out
    }

    /// AvailableCommands entries for plugin commands (+ /plugins).
    pub fn command_defs(&self) -> Vec<CommandDef> {
        let mut defs = vec![CommandDef {
            name: "plugins".into(),
            description: "List/manage velors plugins".into(),
            permission: 1,
            aliases: vec!["pl".into()],
            overloads: vec![
                vec![],
                vec![CommandParam::new(
                    "action", CommandParamKind::Type(ARG_STRING), true)],
                vec![
                    CommandParam::new(
                        "action", CommandParamKind::Type(ARG_STRING), false),
                    CommandParam::new(
                        "plugin", CommandParamKind::Type(ARG_STRING), false),
                ],
            ],
        }];
        for (_, c) in self.all_commands() {
            let overload = c.params.iter().map(|(name, ty, optional)| {
                let kind = match ty.as_str() {
                    "int" | "bool" => CommandParamKind::Type(ARG_INT),
                    "float" => CommandParamKind::Type(ARG_FLOAT),
                    "player" | "entity" | "target" =>
                        CommandParamKind::Type(ARG_TARGET),
                    "position" => CommandParamKind::Type(ARG_POSITION),
                    "blockpos" => CommandParamKind::Type(ARG_INT_POSITION),
                    "message" => CommandParamKind::Type(ARG_MESSAGE),
                    "block" => CommandParamKind::SoftEnum("Block".into()),
                    "item" => CommandParamKind::SoftEnum("Item".into()),
                    _ => CommandParamKind::Type(ARG_STRING),
                };
                CommandParam::new(name.clone(), kind, *optional)
            }).collect::<Vec<_>>();
            defs.push(CommandDef {
                name: c.name.clone(),
                description: if c.description.is_empty() {
                    format!("Plugin command /{}", c.name)
                } else {
                    c.description.clone()
                },
                permission: 0,
                aliases: c.aliases.clone(),
                overloads: vec![overload],
            });
        }
        defs
    }

    pub fn find_command(&self, name: &str)
        -> Option<(String, PluginCommand)>
    {
        let name = name.to_lowercase();
        // Namespaced form /pluginid:command always works.
        let (ns, bare) = match name.split_once(':') {
            Some((ns, bare)) => (Some(ns.to_string()), bare.to_string()),
            None => (None, name.clone()),
        };
        self.all_commands().into_iter().find(|(pid, c)| {
            (ns.is_none() || ns.as_deref() == Some(pid.as_str()))
                && (c.name == bare || c.aliases.iter().any(|a| a == &bare))
        })
    }

    pub fn execute_plugin_command(
        &mut self,
        plugin_id: &str,
        command: &str,
        sender: Json,
        args: Vec<String>,
    ) -> Result<String, String> {
        let idx = self.plugin_index(plugin_id)
            .ok_or_else(|| format!("unknown plugin {}", plugin_id))?;
        // Typed args: parse/validate against the declared params
        // *before* the handler runs. Invalid input is a usage
        // error to the sender, never garbage into the handler.
        let spec = self.plugins[idx].manifest.commands.iter()
            .find(|c| c.name == command
                || c.aliases.iter().any(|a| a == command))
            .cloned();
        let mut sender = sender;
        let is_console = sender.get("console")
            .and_then(|c| c.as_bool()).unwrap_or(false);
        if sender.get("console").is_none() {
            sender["console"] = json!(false);
        }
        let typed = match &spec {
            Some(cmd) => {
                if is_console && !cmd.console {
                    return Err(format!(
                        "/{} is player-only (console = false)", cmd.name));
                }
                let typed = parse_typed_args(cmd, &args, &sender)?;
                // player/entity params must resolve online when
                // we have a player snapshot to check against.
                if let Some(players) = self.snapshot_players.as_array() {
                    if !players.is_empty() {
                        for (name, ty, _) in &cmd.params {
                            if matches!(ty.as_str(),
                                        "player" | "entity" | "target")
                            {
                                if let Some(who) = typed.get(name)
                                    .and_then(|v| v.as_str())
                                {
                                    let known = who.starts_with('@')
                                        || players.iter().any(|pl| {
                                            s(pl, "name")
                                                .eq_ignore_ascii_case(who)
                                        });
                                    if !known {
                                        return Err(format!(
                                            "player {:?} not found \
                                             (online: {})", who,
                                            players.iter()
                                                .map(|pl| s(pl, "name"))
                                                .collect::<Vec<_>>()
                                                .join(", ")));
                                    }
                                }
                            }
                        }
                    }
                }
                typed
            }
            None => json!({}),
        };
        let deadline = self.plugins[idx].manifest.deadline_ms.max(1000);
        // Native SDK compat: args stay a string array; typed
        // values ride in sender.typed_args (subprocess handlers
        // get params.typed_args). SDK surfacing is a follow-up.
        let mut native_sender = sender.clone();
        native_sender["typed_args"] = typed.clone();
        let result = match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => self.rpc_request(
                idx, "command.execute",
                json!({"command": command, "sender": sender,
                       "args": args, "typed_args": typed}),
                deadline),
            Runtime::Native(_) => self.native_call_json(
                idx, "command",
                &[command, &native_sender.to_string(),
                  &Json::Array(args.iter().map(|a| json!(a)).collect())
                      .to_string()], deadline),
            Runtime::None => Err("plugin not running".into()),
        };
        let result = match result {
            Ok(r) => r,
            Err(e) => {
                if e.contains("exceeded deadline") {
                    self.strike(plugin_id, &e);
                }
                return Err(e);
            }
        };
        if let Some(err) = result.get("error").and_then(|e| e.as_str()) {
            return Err(err.to_string());
        }
        Ok(result.get("message").and_then(|m| m.as_str())
            .unwrap_or("").to_string())
    }

    /// Run a plugin command as the server console. server.rs
    /// hook: route console input here when `find_command(head)`
    /// matches (before the vanilla console handler), print the
    /// returned message. Console is op; `console = false`
    /// commands and typed-arg validation still apply.
    pub fn execute_console_command(&mut self, line: &str)
        -> Result<String, String>
    {
        let trimmed = line.trim().trim_start_matches('/');
        let mut parts = trimmed.split_whitespace();
        let head = parts.next().unwrap_or("").to_lowercase();
        if head.is_empty() {
            return Err("empty command".into());
        }
        if head == "plugins" || head == "pl" {
            let rest: Vec<&str> = parts.collect();
            return Ok(self.plugins_command(&rest));
        }
        let (plugin_id, cmd) = self.find_command(&head)
            .ok_or_else(|| format!("unknown plugin command /{}", head))?;
        let args: Vec<String> = parts.map(str::to_string).collect();
        self.execute_plugin_command(
            &plugin_id, &cmd.name, console_sender(), args)
    }

    // -- scheduler -----------------------------------------------------------

    /// Called once per server tick from tick_world.
    pub fn tick(&mut self, current_tick: u64) {
        if !self.enabled {
            return;
        }
        self.current_tick = current_tick;
        self.poll();
        // Async completions (real-time delays, delivered on tick).
        while let Ok((plugin_id, task_id, name)) = self.async_rx.try_recv() {
            self.deliver_task(&plugin_id, task_id, &name);
        }
        let due: Vec<(u64, String, String, Option<u64>)> = self.tasks.iter()
            .filter(|t| t.due_tick <= current_tick
                && !t.cancelled.load(Ordering::SeqCst))
            .map(|t| (t.id, t.plugin_id.clone(), t.name.clone(),
                      t.period_ticks))
            .collect();
        for (task_id, plugin_id, name, period) in due {
            self.deliver_task(&plugin_id, task_id, &name);
            match period {
                Some(period) if period > 0 => {
                    if let Some(t) = self.tasks.iter_mut()
                        .find(|t| t.id == task_id)
                    {
                        t.due_tick = current_tick + period;
                    }
                }
                _ => self.tasks.retain(|t| t.id != task_id),
            }
        }
    }

    fn deliver_task(&mut self, plugin_id: &str, task_id: u64, name: &str) {
        let Some(idx) = self.plugin_index(plugin_id) else { return };
        if self.plugins[idx].state != PluginState::Enabled {
            return;
        }
        match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => {
                // Request so host calls inside the task are serviced
                // synchronously; deadline from the manifest.
                let deadline = self.plugins[idx].manifest.deadline_ms;
                if let Err(e) = self.rpc_request(
                    idx, "task.run",
                    json!({"task_id": task_id, "name": name}), deadline)
                {
                    self.strike(plugin_id, &e);
                }
            }
            Runtime::Native(_) => {
                if let Err(e) = self.native_call_task(idx, task_id, name) {
                    self.strike(plugin_id, &e);
                }
            }
            Runtime::None => {}
        }
    }

    fn schedule(
        &mut self,
        plugin_id: &str,
        name: &str,
        delay_ticks: u64,
        period_ticks: Option<u64>,
        async_ms: Option<(u64, Option<u64>)>,
    ) -> u64 {
        let id = self.next_task_id;
        self.next_task_id += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Some((delay_ms, period_ms)) = async_ms {
            // Async: a sleeper thread waits in real time, then the
            // callback is delivered on the tick thread (safe API
            // access, Folia-style). The plugin's own background work
            // (HTTP/DB) belongs in its process/threads.
            let tx = self.async_tx.clone();
            let flag = cancelled.clone();
            let (pid, tname) = (plugin_id.to_string(), name.to_string());
            std::thread::Builder::new()
                .name(format!("velors-plugin-{}-async", plugin_id))
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    loop {
                        if flag.load(Ordering::SeqCst) {
                            return;
                        }
                        if tx.send((pid.clone(), id, tname.clone())).is_err() {
                            return;
                        }
                        match period_ms {
                            Some(p) if p > 0 => {
                                std::thread::sleep(Duration::from_millis(p));
                            }
                            _ => return,
                        }
                    }
                })
                .ok();
            self.tasks.push(Task {
                id,
                plugin_id: plugin_id.to_string(),
                name: name.to_string(),
                due_tick: u64::MAX, // async tasks are not tick-driven
                period_ticks: None,
                cancelled,
            });
        } else {
            self.tasks.push(Task {
                id,
                plugin_id: plugin_id.to_string(),
                name: name.to_string(),
                due_tick: self.current_tick + delay_ticks.max(1),
                period_ticks,
                cancelled,
            });
        }
        id
    }

    // -- permissions ---------------------------------------------------------

    fn load_grants(&mut self) {
        let path = self.plugins_dir().join("permissions.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(Json::Object(map)) = serde_json::from_str::<Json>(&text) {
                for (player, nodes) in map {
                    self.grants.insert(
                        player.to_lowercase(),
                        str_list(Some(&nodes)).into_iter().collect());
                }
            }
        }
    }

    fn save_grants(&self) {
        let map: serde_json::Map<String, Json> = self.grants.iter()
            .map(|(p, nodes)| {
                (p.clone(), Json::Array(
                    nodes.iter().map(|n| json!(n)).collect()))
            })
            .collect();
        let _ = std::fs::create_dir_all(self.plugins_dir());
        let _ = std::fs::write(
            self.plugins_dir().join("permissions.json"),
            Json::Object(map).to_string());
    }

    pub fn has_permission(&self, player: &str, node: &str, is_op: bool)
        -> bool
    {
        if is_op {
            return true;
        }
        let granted = self.grants.get(&player.to_lowercase());
        let has_grant = |n: &str| granted
            .map(|g| g.contains(n) || g.contains("*"))
            .unwrap_or(false);
        if has_grant(node) {
            return true;
        }
        // Children: a granted/default parent node implies children.
        for (parent, (default, children)) in &self.perm_defaults {
            if children.iter().any(|c| c == node)
                && (has_grant(parent) || default == "everyone")
            {
                return true;
            }
        }
        match self.perm_defaults.get(node) {
            Some((default, _)) => default == "everyone",
            None => false,
        }
    }

    // -- host calls ------------------------------------------------------------


    fn queue_action(&mut self, plugin_id: &str, call: &str, args: &Json)
        -> Json
    {
        let mut action = args.clone();
        action["action"] = json!(call);
        action["plugin"] = json!(plugin_id);
        self.actions.push(action);
        json!({"ok": true, "queued": true})
    }

    /// Player record from callback (live) or snapshot (data).
    /// `player` arg may be a name, an id, or a player record.
    fn player_record(&self, args: &Json) -> Option<Json> {
        let who = args.get("player").cloned()
            .unwrap_or_else(|| json!(s(args, "name")));
        let name = match &who {
            Json::String(n) => n.clone(),
            Json::Object(_) => s(&who, "name"),
            _ => String::new(),
        };
        if !name.is_empty() {
            if let Some(cb) = &self.host_callbacks.get_player {
                if let Some(rec) = cb(&name) {
                    return Some(rec);
                }
            }
        }
        let id = who.as_i64()
            .or_else(|| who.get("id").and_then(|i| i.as_i64()));
        self.snapshot_players.as_array()?.iter().find(|pl| {
            (!name.is_empty()
                && s(pl, "name").eq_ignore_ascii_case(&name))
                || (id.is_some()
                    && pl.get("id").and_then(|i| i.as_i64()) == id)
        }).cloned()
    }

    fn entity_record(&self, id: i64) -> Option<Json> {
        if let Some(cb) = &self.host_callbacks.get_entity {
            if let Some(rec) = cb(id) {
                return Some(rec);
            }
        }
        // Players are entities too.
        if let Some(pl) = self.snapshot_players.as_array()
            .and_then(|list| list.iter().find(|pl| {
                pl.get("id").and_then(|i| i.as_i64()) == Some(id)
            }).cloned())
        {
            return Some(pl);
        }
        self.snapshot_world.get("entities")?.as_array()?.iter()
            .find(|e| e.get("id").and_then(|i| i.as_i64()) == Some(id))
            .cloned()
    }

    /// Merged world info: callback > world snapshot > server
    /// snapshot (which already carries time/weather/tick).
    fn world_info(&self) -> Json {
        let mut info = json!({});
        for src in [&self.snapshot_server, &self.snapshot_world] {
            for key in ["time_of_day", "weather", "tick"] {
                if let Some(v) = src.get(key) {
                    info[key] = v.clone();
                }
            }
        }
        if let Some(cb) = &self.host_callbacks.world_info {
            let live = cb();
            if let Some(obj) = live.as_object() {
                for (k, v) in obj {
                    info[k] = v.clone();
                }
            }
        }
        info
    }

    /// One host API call from a plugin. World-mutating calls queue an
    /// action for server.rs; reads answer from the snapshot/config/KV.
    pub fn handle_host_call(
        &mut self,
        plugin_id: &str,
        call: &str,
        args: &Json,
    ) -> Result<Json, String> {
        let arg_s = |k: &str| s(args, k);
        // Capability gate: only when the manifest declared
        // [capabilities] (absent = legacy unrestricted). Unknown
        // plugin ids (internal/test calls) are not gated; real
        // transports always pass a loaded plugin's id.
        if let Some(cap) = required_capability(call) {
            if let Some(idx) = self.plugin_index(plugin_id) {
                if !self.plugins[idx].manifest.has_capability(cap) {
                    return Err(format!(
                        "permission_denied: plugin {} did not declare                          capability {:?} in [capabilities] (needed                          for {})", plugin_id, cap, call));
                }
            }
        }
        match call {
            "log" => {
                log_line(format!(
                    "[plugin:{}] [{}] {}", plugin_id,
                    if arg_s("level").is_empty() { "info".into() }
                    else { arg_s("level") },
                    arg_s("message")));
                Ok(json!({"ok": true}))
            }
            "server.info" => Ok(self.snapshot_server.clone()),
            "server.capabilities" | "plugin.platform" => {
                let mut out = platform_plugin_support();
                if let Some(idx) = self.plugin_index(plugin_id) {
                    out["declared_capabilities"] =
                        match &self.plugins[idx].manifest.capabilities {
                            Some(caps) => json!(caps),
                            None => json!(null),
                        };
                }
                Ok(out)
            }
            "plugin.stats" => {
                let who = if arg_s("plugin").is_empty() {
                    plugin_id.to_string()
                } else {
                    arg_s("plugin")
                };
                match self.plugin_index(&who) {
                    Some(idx) => Ok(self.plugins[idx].stats.to_json(
                        self.plugins[idx].manifest.deadline_ms,
                        self.plugins[idx].strikes)),
                    None => Err(format!("not_found: plugin {:?}", who)),
                }
            }
            "players.list" => Ok(self.snapshot_players.clone()),
            "broadcast" | "player.send_message" | "player.send_title"
            | "player.kick" | "player.teleport" | "player.give"
            | "player.set_gamemode" | "world.set_block"
            | "command.dispatch" => {
                let mut action = args.clone();
                action["action"] = json!(call);
                action["plugin"] = json!(plugin_id);
                self.actions.push(action);
                Ok(json!({"ok": true, "queued": true}))
            }
            "player.has_permission" => {
                let player = arg_s("player");
                let node = arg_s("node");
                // op flag from the snapshot when available.
                let is_op = self.snapshot_players.as_array()
                    .map(|list| list.iter().any(|p| {
                        s(p, "name").eq_ignore_ascii_case(&player)
                            && p.get("op").and_then(|o| o.as_bool())
                                .unwrap_or(false)
                    }))
                    .unwrap_or(false)
                    || args.get("op").and_then(|o| o.as_bool())
                        .unwrap_or(false);
                Ok(json!({"result":
                    self.has_permission(&player, &node, is_op)}))
            }
            "permissions.grant" | "permissions.revoke" => {
                let player = arg_s("player").to_lowercase();
                let node = arg_s("node");
                if player.is_empty() || node.is_empty() {
                    return Err("player and node required".into());
                }
                if call == "permissions.grant" {
                    self.grants.entry(player.clone())
                        .or_default().insert(node.clone());
                } else if let Some(g) = self.grants.get_mut(&player) {
                    g.remove(&node);
                }
                self.save_grants();
                self.fire_after(
                    if call == "permissions.grant" {
                        "permission.grant"
                    } else {
                        "permission.revoke"
                    },
                    json!({"player": player, "node": node,
                           "source": plugin_id}));
                Ok(json!({"ok": true}))
            }
            "config.get" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                // Re-read so /plugins reload + hand edits apply.
                let path = self.plugins[idx].dir.join("config.toml");
                self.plugins[idx].config = read_toml_json(&path);
                Ok(self.plugins[idx].config.clone())
            }
            "data_dir" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({"path": self.plugins[idx].dir.join("data")
                    .to_string_lossy()}))
            }
            "kv.get" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({"value": self.plugins[idx].kv
                    .get(&arg_s("key")).cloned().unwrap_or(json!(null))}))
            }
            "kv.set" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                self.plugins[idx].kv.insert(
                    arg_s("key"),
                    args.get("value").cloned().unwrap_or(json!(null)));
                self.save_kv(idx);
                Ok(json!({"ok": true}))
            }
            "kv.delete" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                self.plugins[idx].kv.remove(&arg_s("key"));
                self.save_kv(idx);
                Ok(json!({"ok": true}))
            }
            "scheduler.run_later" | "scheduler.run_timer"
            | "scheduler.run_async_later" | "scheduler.run_async_timer" => {
                let name = arg_s("name");
                if name.is_empty() {
                    return Err("task name required".into());
                }
                let delay = args.get("delay_ticks")
                    .and_then(|d| d.as_u64()).unwrap_or(1);
                let period = args.get("period_ticks")
                    .and_then(|d| d.as_u64());
                let id = if call.contains("async") {
                    let delay_ms = args.get("delay_ms")
                        .and_then(|d| d.as_u64())
                        .unwrap_or(delay * 50);
                    let period_ms = args.get("period_ms")
                        .and_then(|d| d.as_u64())
                        .or_else(|| period.map(|p| p * 50));
                    self.schedule(plugin_id, &name, 0, None,
                                  Some((delay_ms, period_ms)))
                } else {
                    self.schedule(plugin_id, &name, delay,
                                  if call.ends_with("timer") { period }
                                  else { None },
                                  None)
                };
                Ok(json!({"task_id": id}))
            }
            "scheduler.cancel" => {
                let task_id = args.get("task_id")
                    .and_then(|d| d.as_u64()).unwrap_or(0);
                for t in self.tasks.iter()
                    .filter(|t| t.id == task_id && t.plugin_id == plugin_id)
                {
                    t.cancelled.store(true, Ordering::SeqCst);
                }
                self.tasks.retain(|t| t.id != task_id);
                Ok(json!({"ok": true}))
            }
            "services.register" => {
                let name = arg_s("name");
                if name.is_empty() {
                    return Err("service name required".into());
                }
                let priority = args.get("priority")
                    .and_then(|p| p.as_i64()).unwrap_or(0);
                let replace = self.services.get(&name)
                    .map(|svc| priority >= svc.priority
                        || svc.plugin_id == plugin_id)
                    .unwrap_or(true);
                if replace {
                    self.services.insert(name.clone(), Service {
                        plugin_id: plugin_id.to_string(),
                        version: arg_s("version"),
                        priority,
                    });
                    self.fire_after("service.register", json!({
                        "service": name, "plugin": plugin_id,
                        "version": arg_s("version"),
                        "priority": priority}));
                }
                Ok(json!({"ok": replace}))
            }
            "services.call" => {
                if self.service_depth >= 8 {
                    return Err("service call depth exceeded".into());
                }
                let name = arg_s("name");
                let provider = self.services.get(&name)
                    .map(|svc| svc.plugin_id.clone())
                    .ok_or_else(|| format!("no service {:?}", name))?;
                let idx = self.plugin_index(&provider)
                    .ok_or("service provider gone")?;
                let deadline = self.plugins[idx].manifest.deadline_ms
                    .max(1000);
                self.service_depth += 1;
                let result = match &self.plugins[idx].runtime {
                    Runtime::Subprocess(_) => self.rpc_request(
                        idx, "service.call",
                        json!({"name": name, "method": arg_s("method"),
                               "payload": args.get("payload").cloned()
                                   .unwrap_or(json!(null)),
                               "caller": plugin_id}),
                        deadline),
                    Runtime::Native(_) => self.native_call_json(
                        idx, "service",
                        &[&arg_s("method"),
                          &args.get("payload").cloned()
                              .unwrap_or(json!(null)).to_string(),
                          plugin_id], deadline),
                    Runtime::None => Err("provider not running".into()),
                };
                self.service_depth -= 1;
                result
            }
            "events.fire_custom" => {
                let event = normalize_event_name(&arg_s("event"));
                if event.is_empty() {
                    return Err("invalid_argument: event required".into());
                }
                if is_builtin_event(&event) {
                    return Err(format!(
                        "permission_denied: {:?} is a builtin event; \
                         plugins cannot spoof it via \
                         events.fire_custom (use a namespaced \
                         custom name like \"{}.my_event\")",
                        event, plugin_id));
                }
                let data = args.get("data").cloned()
                    .unwrap_or_else(|| json!({}));
                let before = self.fire_before(&event, data);
                let cancelled = before.get("cancelled")
                    .and_then(|c| c.as_bool()).unwrap_or(false);
                if !cancelled {
                    self.fire_after(&event, before.clone());
                }
                Ok(before)
            }

            // -- world / entity / player reads -------------------
            // Callback (live) first, snapshot data second, stable
            // not_available error last — never invented data.
            "world.get_block" => {
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let coord = |k: &str| pos.get(k)
                    .and_then(|v| v.as_i64());
                let (Some(x), Some(y), Some(z)) =
                    (coord("x"), coord("y"), coord("z"))
                else {
                    return Err("invalid_argument: world.get_block \
                                needs x, y, z".into());
                };
                let dim = args.get("dimension")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                if !(-64..=319).contains(&y)
                    || x.abs() > 30_000_000 || z.abs() > 30_000_000
                    || !(0..=2).contains(&dim)
                {
                    return Err(format!(
                        "invalid_argument: block position \
                         ({}, {}, {}) dimension {} out of range",
                        x, y, z, dim));
                }
                if let Some(cb) = &self.host_callbacks.get_block {
                    if let Some(rec) = cb(dim as i32, x as i32,
                                          y as i32, z as i32)
                    {
                        return Ok(rec);
                    }
                }
                let key = format!("{}:{},{},{}", dim, x, y, z);
                if let Some(rec) = self.snapshot_world.get("blocks")
                    .and_then(|b| b.get(&key))
                {
                    let mut rec = rec.clone();
                    if rec.get("position").is_none() {
                        rec["position"] =
                            json!({"x": x, "y": y, "z": z});
                        rec["dimension"] = json!(dim);
                    }
                    return Ok(rec);
                }
                Err("not_available: world.get_block needs a host \
                     callback (set_host_callbacks) or world snapshot \
                     block data from server.rs".into())
            }
            "world.get_time" | "world.time" => {
                let info = self.world_info();
                match info.get("time_of_day") {
                    Some(t) => Ok(json!({
                        "time_of_day": t,
                        "tick": info.get("tick").cloned()
                            .unwrap_or(json!(null)),
                    })),
                    None => Err("not_available: no time_of_day in \
                                 world/server snapshot".into()),
                }
            }
            "world.get_weather" | "world.weather" => {
                let info = self.world_info();
                match info.get("weather") {
                    Some(w) => Ok(json!({"weather": w})),
                    None => Err("not_available: no weather in \
                                 world/server snapshot".into()),
                }
            }
            "world.set_time" => {
                let time = args.get("time_of_day")
                    .or_else(|| args.get("time"))
                    .and_then(|v| v.as_i64())
                    .ok_or("invalid_argument: time_of_day required")?;
                if !(0..24000).contains(&time) {
                    return Err("invalid_argument: time_of_day \
                                must be 0..24000".into());
                }
                let mut a = args.clone();
                a["time_of_day"] = json!(time);
                Ok(self.queue_action(plugin_id, call, &a))
            }
            "world.set_weather" => {
                let weather = match arg_s("weather").to_lowercase()
                    .as_str()
                {
                    "clear" | "sunny" | "sun" => "clear",
                    "rain" | "raining" => "rain",
                    "thunder" | "thunderstorm" | "storm" => "thunder",
                    other => return Err(format!(
                        "invalid_argument: weather {:?} \
                         (want clear|rain|thunder)", other)),
                };
                let mut a = args.clone();
                a["weather"] = json!(weather);
                Ok(self.queue_action(plugin_id, call, &a))
            }
            "entity.get" => {
                let id = args.get("id")
                    .or_else(|| args.get("entity"))
                    .and_then(|v| v.as_i64()
                        .or_else(|| v.get("id")
                            .and_then(|i| i.as_i64())))
                    .ok_or("invalid_argument: entity id required")?;
                self.entity_record(id)
                    .ok_or_else(|| format!(
                        "not_found: entity {} (no callback/snapshot \
                         record)", id))
            }
            "entity.list" => {
                let dim = args.get("dimension")
                    .and_then(|d| d.as_i64());
                let ty = arg_s("type");
                let mut out: Vec<Json> = Vec::new();
                if let Some(players) = self.snapshot_players.as_array() {
                    out.extend(players.iter().cloned());
                }
                if let Some(entities) = self.snapshot_world
                    .get("entities").and_then(|e| e.as_array())
                {
                    out.extend(entities.iter().cloned());
                }
                out.retain(|e| {
                    (dim.is_none()
                        || e.get("dimension").and_then(|d| d.as_i64())
                            == dim)
                        && (ty.is_empty()
                            || s(e, "type") == ty
                            || s(e, "entity_type") == ty)
                });
                Ok(json!(out))
            }
            "entity.spawn" | "entity.remove" | "entity.damage"
            | "entity.heal" => {
                if call == "entity.spawn" && arg_s("type").is_empty()
                    && arg_s("entity_type").is_empty()
                {
                    return Err("invalid_argument: entity.spawn \
                                needs type".into());
                }
                if call != "entity.spawn"
                    && args.get("id").is_none()
                    && args.get("entity").is_none()
                {
                    return Err("invalid_argument: entity id \
                                required".into());
                }
                if (call == "entity.damage" || call == "entity.heal")
                    && args.get("amount")
                        .and_then(|a| a.as_f64())
                        .map(|a| !(0.0..=1000.0).contains(&a))
                        .unwrap_or(true)
                {
                    return Err("invalid_argument: amount must be \
                                0..1000".into());
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "player.get" => {
                self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })
            }
            "player.health" | "player.food" | "player.xp"
            | "player.inventory" => {
                let rec = self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })?;
                let field = |keys: &[&str]| keys.iter()
                    .find_map(|k| rec.get(k).cloned());
                match call {
                    "player.health" => match field(&["health"]) {
                        Some(h) => Ok(json!({
                            "health": h,
                            "max_health": field(&["max_health"])
                                .unwrap_or(json!(20)),
                        })),
                        None => Err("not_available: player record \
                                     has no health (server.rs must \
                                     include it in the snapshot)"
                            .into()),
                    },
                    "player.food" => {
                        match field(&["food", "hunger", "food_level"]) {
                            Some(f) => Ok(json!({
                                "food": f,
                                "saturation": field(&["saturation"])
                                    .unwrap_or(json!(null)),
                            })),
                            None => Err("not_available: player \
                                         record has no food/hunger \
                                         (server.rs snapshot must \
                                         include it)".into()),
                        }
                    }
                    "player.xp" => {
                        match field(&["xp_level", "level",
                                      "experience_level"]) {
                            Some(level) => Ok(json!({
                                "level": level,
                                "xp_level": level,
                                "progress": field(
                                    &["xp_progress",
                                      "experience_progress"])
                                    .unwrap_or(json!(null)),
                                "total": field(
                                    &["xp_total",
                                      "experience_total"])
                                    .unwrap_or(json!(null)),
                            })),
                            None => Err("not_available: player \
                                         record has no xp_level \
                                         (server.rs snapshot must \
                                         include it)".into()),
                        }
                    }
                    _ => match field(&["inventory"]) {
                        Some(inv) => Ok(json!({"inventory": inv})),
                        None => Err("not_available: player record \
                                     has no inventory (server.rs \
                                     snapshot must include it)"
                            .into()),
                    },
                }
            }
            "player.set_health" | "player.set_food"
            | "player.set_xp" | "player.add_xp" => {
                if args.get("player").is_none() {
                    return Err("invalid_argument: player required"
                        .into());
                }
                let (key, lo, hi) = match call {
                    "player.set_health" => ("health", 0.0, 100.0),
                    "player.set_food" => ("food", 0.0, 20.0),
                    _ => ("level", 0.0, 10000.0),
                };
                let value = args.get(key)
                    .or_else(|| args.get("value"))
                    .or_else(|| args.get("amount"))
                    .and_then(|v| v.as_f64());
                match value {
                    Some(v) if (lo..=hi).contains(&v) => {
                        Ok(self.queue_action(plugin_id, call, args))
                    }
                    _ => Err(format!(
                        "invalid_argument: {} must be {}..{}",
                        key, lo, hi)),
                }
            }
            // -- Bedrock UI: forms / scoreboard / bossbar -------
            // Validated + queued as actions for server.rs packet
            // hooks; scoreboard/bossbar keep a plugin-set mirror
            // for readback (server remains authoritative).
            "player.send_form" => {
                if args.get("player").is_none() {
                    return Err("invalid_argument: player required"
                        .into());
                }
                let form_type = {
                    let t = arg_s("type");
                    if t.is_empty() { "simple".to_string() } else { t }
                };
                if !matches!(form_type.as_str(),
                             "simple" | "modal" | "custom")
                {
                    return Err(format!(
                        "invalid_argument: form type {:?} \
                         (want simple|modal|custom)", form_type));
                }
                let title = arg_s("title");
                if title.chars().count() > 200
                    || arg_s("content").chars().count() > 2000
                {
                    return Err("invalid_argument: form title/content \
                                too long".into());
                }
                let buttons = args.get("buttons")
                    .and_then(|b| b.as_array()).cloned()
                    .unwrap_or_default();
                if buttons.len() > 100 {
                    return Err("invalid_argument: form buttons \
                                > 100".into());
                }
                for b in &buttons {
                    let text = b.as_str().map(str::to_string)
                        .unwrap_or_else(|| s(b, "text"));
                    if text.is_empty() {
                        return Err("invalid_argument: form button \
                                    needs text".into());
                    }
                }
                let elements = args.get("elements")
                    .and_then(|b| b.as_array()).cloned()
                    .unwrap_or_default();
                if elements.len() > 50 {
                    return Err("invalid_argument: form elements \
                                > 50".into());
                }
                for el in &elements {
                    if !matches!(s(el, "type").as_str(),
                                 "label" | "input" | "toggle"
                                 | "slider" | "dropdown"
                                 | "step_slider")
                    {
                        return Err(format!(
                            "invalid_argument: form element type \
                             {:?} (want label|input|toggle|slider|\
                             dropdown|step_slider)", s(el, "type")));
                    }
                }
                let form_id = args.get("form_id")
                    .and_then(|f| f.as_u64())
                    .unwrap_or_else(|| {
                        let id = self.next_form_id;
                        self.next_form_id += 1;
                        id
                    });
                if form_id >= self.next_form_id {
                    self.next_form_id = form_id + 1;
                }
                let player_name = match args.get("player") {
                    Some(Json::String(n)) => n.clone(),
                    Some(obj) => s(obj, "name"),
                    _ => String::new(),
                };
                self.pending_forms.insert(
                    form_id, (plugin_id.to_string(), player_name));
                let mut a = args.clone();
                a["form_id"] = json!(form_id);
                a["form"] = json!({
                    "type": form_type,
                    "title": title,
                    "content": arg_s("content"),
                    "buttons": buttons.iter().map(|b| {
                        if b.is_string() {
                            json!({"text": b})
                        } else {
                            b.clone()
                        }
                    }).collect::<Vec<_>>(),
                    "button1": arg_s("button1"),
                    "button2": arg_s("button2"),
                    "elements": elements,
                });
                let mut out = self.queue_action(plugin_id, call, &a);
                out["form_id"] = json!(form_id);
                Ok(out)
            }
            "scoreboard.set_objective" | "scoreboard.set_score"
            | "scoreboard.remove_score"
            | "scoreboard.remove_objective"
            | "scoreboard.clear_display" => {
                let objective = arg_s("objective");
                if objective.is_empty()
                    || objective.chars().count() > 64
                    || !objective.chars().all(|c| {
                        c.is_ascii_alphanumeric() || "._-".contains(c)
                    })
                {
                    return Err("invalid_argument: scoreboard \
                                objective name".into());
                }
                if call == "scoreboard.set_objective" {
                    let slot = {
                        let sl = arg_s("slot");
                        if sl.is_empty() { "sidebar".into() } else { sl }
                    };
                    if !matches!(slot.as_str(),
                                 "sidebar" | "list" | "belowname")
                    {
                        return Err(format!(
                            "invalid_argument: scoreboard slot {:?} \
                             (want sidebar|list|belowname)", slot));
                    }
                    let display_name = {
                        let d = arg_s("display_name");
                        if d.is_empty() { objective.clone() } else { d }
                    };
                    let prev_scores = self.scoreboard_state
                        ["objectives"][&objective]["scores"].clone();
                    self.scoreboard_state["objectives"][&objective] =
                        json!({
                            "display_name": display_name,
                            "slot": slot,
                            "scores": prev_scores,
                        });
                    if self.scoreboard_state["objectives"]
                        [&objective]["scores"].is_null()
                    {
                        self.scoreboard_state["objectives"]
                            [&objective]["scores"] = json!({});
                    }
                } else if call == "scoreboard.set_score" {
                    let entry = {
                        let e = arg_s("entry");
                        if e.is_empty() {
                            match args.get("player") {
                                Some(Json::String(n)) => n.clone(),
                                Some(obj) => s(obj, "name"),
                                _ => String::new(),
                            }
                        } else { e }
                    };
                    let score = args.get("score")
                        .and_then(|v| v.as_i64());
                    if entry.is_empty() || score.is_none() {
                        return Err("invalid_argument: set_score \
                                    needs entry/player and score"
                            .into());
                    }
                    if self.scoreboard_state["objectives"]
                        [&objective].is_null()
                    {
                        self.scoreboard_state["objectives"]
                            [&objective] = json!({
                                "display_name": objective,
                                "slot": "sidebar", "scores": {}});
                    }
                    self.scoreboard_state["objectives"][&objective]
                        ["scores"][&entry] = json!(score.unwrap());
                } else if call == "scoreboard.remove_score" {
                    let entry = arg_s("entry");
                    if let Some(scores) = self.scoreboard_state
                        ["objectives"][&objective]["scores"]
                        .as_object_mut()
                    {
                        scores.remove(&entry);
                    }
                } else if call == "scoreboard.remove_objective" {
                    if let Some(objs) = self.scoreboard_state
                        ["objectives"].as_object_mut()
                    {
                        objs.remove(&objective);
                    }
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "scoreboard.get" => Ok(self.scoreboard_state.clone()),
            "bossbar.show" | "bossbar.update" | "bossbar.hide" => {
                let id = {
                    let i = arg_s("id");
                    if i.is_empty() { plugin_id.to_string() } else { i }
                };
                if call == "bossbar.hide" {
                    if let Some(bars) = self.bossbar_state["bars"]
                        .as_object_mut()
                    {
                        bars.remove(&id);
                    }
                } else {
                    let health = args.get("health")
                        .or_else(|| args.get("percent"))
                        .and_then(|v| v.as_f64()).unwrap_or(1.0);
                    // Accept 0..1 fraction or 0..100 percent.
                    let frac = if health > 1.0 {
                        health / 100.0
                    } else {
                        health
                    };
                    if !(0.0..=1.0).contains(&frac) {
                        return Err("invalid_argument: bossbar \
                                    health must be 0..1 or 0..100"
                            .into());
                    }
                    let color = {
                        let c = arg_s("color");
                        if c.is_empty() { "purple".into() } else { c }
                    };
                    if !matches!(color.as_str(),
                                 "pink" | "blue" | "red" | "green"
                                 | "yellow" | "purple" | "white")
                    {
                        return Err(format!(
                            "invalid_argument: bossbar color {:?}",
                            color));
                    }
                    let prev = self.bossbar_state["bars"][&id].clone();
                    let bar_title = {
                        let t = arg_s("title");
                        if t.is_empty() { s(&prev, "title") } else { t }
                    };
                    let overlay = {
                        let o = arg_s("overlay");
                        if o.is_empty() { "progress".into() } else { o }
                    };
                    let bar_player = args.get("player").cloned()
                        .unwrap_or(json!(null));
                    self.bossbar_state["bars"][&id] = json!({
                        "title": bar_title,
                        "health": frac,
                        "color": color,
                        "overlay": overlay,
                        "player": bar_player,
                    });
                }
                let mut a = args.clone();
                a["id"] = json!(id);
                Ok(self.queue_action(plugin_id, call, &a))
            }
            "bossbar.get" => Ok(self.bossbar_state.clone()),
            // -- catalog / introspection (072) -------------------
            "events.list" => {
                let cat = arg_s("category");
                Ok(event_catalog_json(
                    if cat.is_empty() { None } else { Some(&cat) }))
            }
            "events.info" => {
                let name = normalize_event_name(&arg_s("event"));
                match event_def(&name) {
                    Some(def) => Ok(event_def_json(def)),
                    None => Ok(json!({
                        "name": name, "builtin": false,
                        "note": "custom event: fires only via \
                                 events.fire_custom; see \
                                 events.list for builtin events"})),
                }
            }
            "plugin.list" => Ok(Json::Array(self.plugins.iter()
                .map(|p| json!({
                    "id": p.manifest.id, "name": p.manifest.name,
                    "version": p.manifest.version,
                    "runtime": p.manifest.runtime_kind,
                    "state": format!("{:?}", p.state).to_lowercase(),
                    "listeners": self.listeners.iter()
                        .filter(|l| l.plugin_id == p.manifest.id)
                        .map(|l| json!({
                            "event": l.event, "phase": l.phase,
                            "priority": priority_name(l.priority),
                            "ignore_cancelled": l.ignore_cancelled,
                        })).collect::<Vec<_>>(),
                    "commands": p.manifest.commands.iter()
                        .map(|c| c.name.clone()).collect::<Vec<_>>(),
                })).collect())),
            "scheduler.list" => Ok(Json::Array(self.tasks.iter()
                .filter(|t| t.plugin_id == plugin_id)
                .map(|t| json!({
                    "task_id": t.id, "name": t.name,
                    "due_tick": if t.due_tick == u64::MAX {
                        json!(null)
                    } else {
                        json!(t.due_tick)
                    },
                    "period_ticks": t.period_ticks,
                    "async": t.due_tick == u64::MAX,
                })).collect())),
            "scheduler.cancel_all" => {
                let mut n = 0;
                for t in self.tasks.iter()
                    .filter(|t| t.plugin_id == plugin_id)
                {
                    t.cancelled.store(true, Ordering::SeqCst);
                    n += 1;
                }
                self.tasks.retain(|t| t.plugin_id != plugin_id);
                Ok(json!({"ok": true, "cancelled": n}))
            }
            "permissions.list" => Ok(json!({
                "defaults": self.perm_defaults.iter()
                    .map(|(node, (default, children))| json!({
                        "node": node, "default": default,
                        "children": children}))
                    .collect::<Vec<_>>(),
                "grants": self.grants.iter()
                    .map(|(player, nodes)| json!({
                        "player": player,
                        "nodes": nodes.iter().collect::<Vec<_>>()}))
                    .collect::<Vec<_>>(),
            })),
            "kv.list" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({
                    "keys": self.plugins[idx].kv.keys()
                        .cloned().collect::<Vec<_>>(),
                    "values": Json::Object(
                        self.plugins[idx].kv.clone()),
                }))
            }
            "world.get_biome" => {
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let (Some(x), Some(z)) = (
                    pos.get("x").and_then(|v| v.as_i64()),
                    pos.get("z").and_then(|v| v.as_i64()),
                ) else {
                    return Err("invalid_argument: world.get_biome \
                                needs x, z".into());
                };
                let dim = args.get("dimension")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                // Feed keys are chunk coords (biome_snapshot_key);
                // callers pass block coords. Exact-key fallback
                // keeps a hand-fed snapshot working.
                let key = biome_snapshot_key(dim, x, z);
                let legacy = format!("{}:{},{}", dim, x, z);
                match self.snapshot_world.get("biomes")
                    .and_then(|b| b.get(&key).or_else(|| b.get(&legacy)))
                {
                    Some(biome) => Ok(json!({
                        "biome": biome,
                        "position": {"x": x, "z": z},
                        "dimension": dim})),
                    None => Err("not_available: world.get_biome \
                                 needs biome data in the world \
                                 snapshot from server.rs".into()),
                }
            }
            "player.effects" => {
                let rec = self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })?;
                match rec.get("effects") {
                    Some(effects) => Ok(json!({"effects": effects})),
                    None => Err("not_available: player record has \
                                 no effects (server.rs snapshot \
                                 must include it)".into()),
                }
            }
            // -- validated queued writes (072) -------------------
            // Same contract as the original write set: validate
            // here, queue an action, server.rs applies it after
            // dispatch (wiring per action in docs/PLUGINS.md).
            "player.send_actionbar" | "player.set_velocity"
            | "player.add_effect" | "player.remove_effect"
            | "player.clear_effects" | "player.set_saturation"
            | "player.clear_inventory" | "player.set_op"
            | "player.close_form"
            | "inventory.set_item" | "inventory.clear"
            | "inventory.remove_item"
            | "entity.teleport" | "entity.set_health"
            | "entity.set_velocity" | "entity.add_effect"
            | "entity.remove_effect" | "entity.set_name"
            | "world.drop_item" | "world.create_explosion"
            | "world.strike_lightning" | "world.play_sound"
            | "world.spawn_particle"
            | "server.save" | "server.shutdown" | "server.set_motd"
            | "scoreboard.team_create" | "scoreboard.team_remove"
            | "scoreboard.team_add_member"
            | "scoreboard.team_remove_member" => {
                let need_player = call.starts_with("player.")
                    || call.starts_with("inventory.");
                if need_player && args.get("player").is_none() {
                    return Err("invalid_argument: player required"
                        .into());
                }
                if call.starts_with("entity.")
                    && args.get("id").is_none()
                    && args.get("entity").is_none()
                {
                    return Err("invalid_argument: entity id \
                                required".into());
                }
                match call {
                    "player.send_actionbar"
                        if arg_s("message").is_empty() =>
                    {
                        return Err("invalid_argument: message \
                                    required".into());
                    }
                    "player.add_effect" | "entity.add_effect" => {
                        if arg_s("effect").is_empty() {
                            return Err("invalid_argument: effect \
                                        required".into());
                        }
                        if let Some(d) = args.get("duration")
                            .and_then(|d| d.as_i64())
                        {
                            if !(0..=1_000_000).contains(&d) {
                                return Err("invalid_argument: \
                                            duration ticks \
                                            0..1000000".into());
                            }
                        }
                        if let Some(a) = args.get("amplifier")
                            .and_then(|d| d.as_i64())
                        {
                            if !(0..=255).contains(&a) {
                                return Err("invalid_argument: \
                                            amplifier 0..255".into());
                            }
                        }
                    }
                    "player.remove_effect"
                    | "entity.remove_effect"
                        if arg_s("effect").is_empty() =>
                    {
                        return Err("invalid_argument: effect \
                                    required".into());
                    }
                    "player.set_velocity" | "entity.set_velocity" => {
                        let v = args.get("velocity")
                            .cloned().unwrap_or_else(|| json!({}));
                        for axis in ["x", "y", "z"] {
                            match v.get(axis).and_then(|n| n.as_f64())
                            {
                                Some(n) if n.is_finite()
                                    && n.abs() <= 100.0 => {}
                                _ => return Err(format!(
                                    "invalid_argument: velocity.{} \
                                     must be a number -100..100",
                                    axis)),
                            }
                        }
                    }
                    "player.set_saturation" => {
                        match args.get("saturation")
                            .or_else(|| args.get("value"))
                            .and_then(|v| v.as_f64())
                        {
                            Some(v) if (0.0..=20.0).contains(&v) => {}
                            _ => return Err("invalid_argument: \
                                             saturation 0..20"
                                             .into()),
                        }
                    }
                    "inventory.set_item" => {
                        if args.get("slot")
                            .and_then(|s| s.as_i64())
                            .map(|s| !(0..=200).contains(&s))
                            .unwrap_or(true)
                        {
                            return Err("invalid_argument: slot \
                                        0..200 required".into());
                        }
                    }
                    "inventory.remove_item" | "world.drop_item"
                        if arg_s("item").is_empty() =>
                    {
                        return Err("invalid_argument: item \
                                    required".into());
                    }
                    "entity.set_health" => {
                        match args.get("health")
                            .or_else(|| args.get("value"))
                            .and_then(|v| v.as_f64())
                        {
                            Some(v) if (0.0..=10000.0).contains(&v) =>
                                {}
                            _ => return Err("invalid_argument: \
                                             health 0..10000"
                                             .into()),
                        }
                    }
                    "world.create_explosion" => {
                        match args.get("radius")
                            .and_then(|v| v.as_f64())
                        {
                            Some(r) if (0.0..=64.0).contains(&r) => {}
                            _ => return Err("invalid_argument: \
                                             radius 0..64 required"
                                             .into()),
                        }
                        if args.get("position").is_none() {
                            return Err("invalid_argument: position \
                                        required".into());
                        }
                    }
                    "world.play_sound" if arg_s("sound").is_empty() =>
                    {
                        return Err("invalid_argument: sound \
                                    required".into());
                    }
                    "world.spawn_particle"
                        if arg_s("particle").is_empty() =>
                    {
                        return Err("invalid_argument: particle \
                                    required".into());
                    }
                    "server.set_motd" if arg_s("motd").is_empty() => {
                        return Err("invalid_argument: motd \
                                    required".into());
                    }
                    c if c.starts_with("scoreboard.team_")
                        && arg_s("team").is_empty() =>
                    {
                        return Err("invalid_argument: team \
                                    required".into());
                    }
                    _ => {}
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            // -- 072-wave2-C reads + animation writes -------------
            "server.tps" => {
                // Snapshot-fed (server snapshot tick/tps/mspt);
                // honest not_available until server.rs feeds
                // tps/mspt alongside tick.
                let info = self.world_info();
                match (self.snapshot_server.get("tps"),
                       self.snapshot_server.get("mspt")) {
                    (Some(tps), Some(mspt)) => Ok(json!({
                        "tps": tps, "mspt": mspt,
                        "tick": info.get("tick").cloned()
                            .unwrap_or(json!(null)),
                    })),
                    _ => Err("not_available: server.tps needs \
                              tps/mspt in the server snapshot \
                              from server.rs".into()),
                }
            }
            "world.list_chunks" => {
                // From a `chunks` feed when present, else the
                // biome feed's keys (chunks around players).
                if let Some(chunks) =
                    self.snapshot_world.get("chunks")
                {
                    return Ok(json!({"chunks": chunks}));
                }
                match self.snapshot_world.get("biomes")
                    .and_then(|b| b.as_object())
                {
                    Some(biomes) => Ok(json!({"chunks":
                        biomes.keys().cloned()
                            .collect::<Vec<_>>()})),
                    None => Err("not_available: world.list_chunks \
                                 needs a chunks/biomes feed in \
                                 the world snapshot".into()),
                }
            }
            "player.pose" | "entity.effects" => {
                // Snapshot-fed pose/effects (player record
                // `pose`/`effects`, entity record `effects`).
                let rec = if call == "player.pose" {
                    self.player_record(args)
                } else {
                    args.get("id").and_then(|i| i.as_i64())
                        .and_then(|id| self.entity_record(id))
                };
                let rec = rec.ok_or_else(|| {
                    "not_found: no snapshot record".to_string()
                })?;
                let field = if call == "player.pose" {
                    "pose"
                } else {
                    "effects"
                };
                match rec.get(field) {
                    Some(v) => Ok(json!({field: v})),
                    None => Err(format!(
                        "not_available: record has no {} \
                         (server.rs snapshot must include it)",
                        field)),
                }
            }
            // Bedrock /playanimation (wiki W110) as a host call:
            // validate here, queue, server.rs applier sends
            // Animate (swing/crit/…) or AnimateEntity 0x9E for a
            // named addon animation. Unknown names are refused,
            // never queued as a silent no-op.
            "player.play_animation" | "entity.play_animation"
            | "world.stop_sound" | "player.stop_sound" => {
                if call.starts_with("player.")
                    && args.get("player").is_none()
                {
                    return Err("invalid_argument: player required"
                        .into());
                }
                if call.starts_with("entity.")
                    && args.get("id").is_none()
                    && args.get("entity").is_none()
                {
                    return Err("invalid_argument: entity id \
                                required".into());
                }
                if call.ends_with("play_animation") {
                    let name = arg_s("animation");
                    let known = matches!(name.as_str(),
                        "swing" | "swing_arm" | "stop_sleep"
                        | "wake" | "critical_hit" | "crit"
                        | "magic_critical_hit" | "row_left"
                        | "row_right")
                        || crate::animations::catalog_lookup(&name)
                            .is_some()
                        || ((name.contains(':')
                            || name.starts_with("animation."))
                            && name.len() <= 128
                            && name.chars().all(|c| {
                                c.is_ascii_alphanumeric()
                                    || matches!(c, '_' | ':' | '.'
                                                   | '/' | '-')
                            }));
                    if !known {
                        return Err(format!(
                            "invalid_argument: unknown animation \
                             {:?} (swing|crit|wake|row_left|\
                             row_right, a catalog name, or a \
                             namespaced addon animation)",
                            name));
                    }
                } else if arg_s("sound").is_empty() {
                    return Err("invalid_argument: sound \
                                required".into());
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "services.list" => {
                let list: Vec<Json> = self.services.iter()
                    .map(|(name, svc)| json!({
                        "name": name, "plugin": svc.plugin_id,
                        "version": svc.version,
                        "priority": svc.priority,
                    })).collect();
                Ok(json!(list))
            }
            other => Err(format!(
                "unknown host call {:?} (see docs/PLUGINS.md host API)",
                other)),
        }
    }

    // -- /plugins command ------------------------------------------------------

    pub fn plugins_command(&mut self, args: &[&str]) -> String {
        match args.first().copied().unwrap_or("list") {
            "list" | "" => {
                if self.plugins.is_empty() {
                    return "No plugins loaded (plugins/ is empty or \
                            plugins-enabled=false). See docs/PLUGINS.md."
                        .into();
                }
                let mut lines = vec![format!(
                    "Plugins ({}):", self.plugins.len())];
                for p in &self.plugins {
                    lines.push(format!(
                        "  {} {} v{} [{}] {}",
                        match p.state {
                            PluginState::Enabled => "§a●",
                            PluginState::Failed => "§c●",
                            _ => "§7●",
                        },
                        p.manifest.id, p.manifest.version,
                        p.manifest.runtime_kind,
                        match p.state {
                            PluginState::Enabled => "enabled",
                            PluginState::Loaded => "loaded",
                            PluginState::Disabled => "disabled",
                            PluginState::Failed => "failed",
                        }));
                }
                lines.join("\n")
            }
            "info" => {
                let Some(id) = args.get(1) else {
                    return "Usage: /plugins info <id>".into();
                };
                match self.plugin_index(id) {
                    Some(idx) => {
                        let p = &self.plugins[idx];
                        format!(
                            "{} v{} ({}) by {}\n{}\nstate: {:?}, \
                             listeners: {}, commands: {}, tasks: {}\n\
                             deadline: {} ms, handler calls: {}, \
                             avg: {} us, max: {} us, overruns: {}, \
                             strikes: {}/{}\ncapabilities: {}{}",
                            p.manifest.name, p.manifest.version,
                            p.manifest.runtime_kind,
                            if p.manifest.authors.is_empty() {
                                "unknown".into()
                            } else {
                                p.manifest.authors.join(", ")
                            },
                            p.manifest.description, p.state,
                            self.listeners.iter()
                                .filter(|l| l.plugin_id == *id).count(),
                            p.manifest.commands.len(),
                            self.tasks.iter()
                                .filter(|t| t.plugin_id == *id).count(),
                            p.manifest.deadline_ms, p.stats.calls,
                            if p.stats.calls > 0 {
                                p.stats.total_us / p.stats.calls
                            } else { 0 },
                            p.stats.max_us, p.stats.overruns,
                            p.strikes, MAX_STRIKES,
                            match &p.manifest.capabilities {
                                Some(caps) => caps.join(", "),
                                None => "legacy unrestricted \
                                         (no [capabilities])".into(),
                            },
                            if p.last_error.is_empty() {
                                String::new()
                            } else {
                                format!("\nlast error: {}", p.last_error)
                            })
                    }
                    None => format!("Unknown plugin {}", id),
                }
            }
            "enable" => match args.get(1) {
                Some(id) => match self.enable(id) {
                    Ok(()) => format!("Enabled {}", id),
                    Err(e) => format!("Enable {}: {}", id, e),
                },
                None => "Usage: /plugins enable <id>".into(),
            },
            "disable" => match args.get(1) {
                Some(id) => match self.disable(id) {
                    Ok(()) => format!("Disabled {}", id),
                    Err(e) => format!("Disable {}: {}", id, e),
                },
                None => "Usage: /plugins disable <id>".into(),
            },
            "reload" => self.reload(args.get(1).copied()),
            "events" => {
                let cat = args.get(1).copied();
                let mut lines = vec![format!(
                    "Builtin events ({} total, {} wired in \
                     server.rs; rest fire once their wiring in \
                     docs/PLUGINS.md lands):",
                    EVENT_CATALOG.len(),
                    EVENT_CATALOG.iter().filter(|e| e.wired).count())];
                for e in EVENT_CATALOG.iter()
                    .filter(|e| cat.map(|c| e.category == c)
                        .unwrap_or(true))
                {
                    lines.push(format!(
                        "  {} [{}]{} {}{}",
                        e.name, e.phases,
                        if e.cancellable { " cancellable" } else { "" },
                        if e.wired { "wired" } else { "NOT WIRED" },
                        if e.mutable.is_empty() {
                            String::new()
                        } else {
                            format!(" mutable: {}", e.mutable.join(","))
                        }));
                }
                lines.join("\n")
            }
            other => format!(
                "Unknown /plugins action {:?}. Usage: /plugins \
                 [list|info <id>|enable <id>|disable <id>|\
                 reload [id]|events [category]]",
                other),
        }
    }
}


/// Capability a host call needs, if any. `None` = always allowed
/// (log, stats, platform info, custom events).
fn required_capability(call: &str) -> Option<&'static str> {
    Some(match call {
        "world.get_block" | "world.get_time" | "world.time"
        | "world.get_weather" | "world.weather"
        | "world.get_biome" | "world.list_chunks" => "world.read",
        "world.set_block" | "world.set_time"
        | "world.set_weather" | "world.drop_item"
        | "world.create_explosion" | "world.strike_lightning"
        | "world.play_sound" | "world.spawn_particle"
        | "world.stop_sound" =>
            "world.write",
        "entity.get" | "entity.list" | "entity.effects" => "entity.read",
        "entity.spawn" | "entity.remove" | "entity.damage"
        | "entity.heal" | "entity.teleport"
        | "entity.set_health" | "entity.set_velocity"
        | "entity.add_effect" | "entity.remove_effect"
        | "entity.set_name" | "entity.play_animation" =>
            "entity.write",
        "players.list" | "player.get" | "player.health"
        | "player.food" | "player.xp" | "player.inventory"
        | "player.effects" | "player.pose"
        | "player.has_permission" => "player.read",
        "player.kick" | "player.teleport" | "player.give"
        | "player.set_gamemode" | "player.set_health"
        | "player.set_food" | "player.set_xp"
        | "player.add_xp" | "player.set_velocity"
        | "player.add_effect" | "player.remove_effect"
        | "player.clear_effects" | "player.set_saturation"
        | "player.clear_inventory"
        | "inventory.set_item" | "inventory.clear"
        | "inventory.remove_item" | "player.play_animation"
        | "player.stop_sound" => "player.write",
        "broadcast" | "player.send_message"
        | "player.send_title" | "player.send_actionbar" =>
            "chat.send",
        "player.send_form" | "player.close_form" => "ui.forms",
        "scoreboard.set_objective" | "scoreboard.set_score"
        | "scoreboard.remove_score"
        | "scoreboard.remove_objective"
        | "scoreboard.clear_display" | "scoreboard.get"
        | "scoreboard.team_create" | "scoreboard.team_remove"
        | "scoreboard.team_add_member"
        | "scoreboard.team_remove_member" =>
            "ui.scoreboard",
        "bossbar.show" | "bossbar.update" | "bossbar.hide"
        | "bossbar.get" => "ui.bossbar",
        "command.dispatch" | "server.save" | "server.shutdown"
        | "server.set_motd" => "command.dispatch",
        "permissions.grant" | "permissions.revoke"
        | "permissions.list" | "player.set_op" =>
            "permissions.admin",
        "services.register" | "services.call"
        | "services.list" => "services",
        "scheduler.run_later" | "scheduler.run_timer"
        | "scheduler.run_async_later"
        | "scheduler.run_async_timer"
        | "scheduler.cancel" | "scheduler.cancel_all"
        | "scheduler.list" => "scheduler",
        "kv.get" | "kv.set" | "kv.delete" | "kv.list" => "kv",
        "config.get" => "config",
        "data_dir" => "filesystem.data",
        _ => return None,
    })
}

/// The server console as a command sender (op, not a player).
pub fn console_sender() -> Json {
    json!({
        "id": 0, "name": "CONSOLE", "uuid": "", "op": true,
        "console": true, "gamemode": -1, "dimension": 0,
        "position": {"x": 0, "y": 0, "z": 0}, "health": 20,
    })
}

pub fn is_console_sender(sender: &Json) -> bool {
    sender.get("console").and_then(|c| c.as_bool()).unwrap_or(false)
}

fn command_usage(cmd: &PluginCommand) -> String {
    if !cmd.usage.is_empty() {
        return cmd.usage.clone();
    }
    let mut out = format!("/{}", cmd.name);
    for (name, ty, optional) in &cmd.params {
        if *optional {
            out += &format!(" [{}:{}]", name, ty);
        } else {
            out += &format!(" <{}:{}>", name, ty);
        }
    }
    out
}

/// Parse raw command tokens against a command's declared typed
/// params. Returns `{param_name: typed_value}` (missing optional
/// = null). Types: string, int, float, bool, player/entity/
/// target (name), position (3 floats, `~` relative to sender),
/// blockpos (3 ints, `~` relative), message (rest joined),
/// block/item (namespaced id, `minecraft:` added), enum(a|b|c).
/// Errors are usage strings for the sender.
pub fn parse_typed_args(
    cmd: &PluginCommand,
    raw: &[String],
    sender: &Json,
) -> Result<Json, String> {
    let usage = command_usage(cmd);
    let err = |msg: String| format!("{} — usage: {}", msg, usage);
    let sender_pos = sender.get("position").cloned()
        .unwrap_or_else(|| json!({}));
    let coord = |tok: &str, axis: &str, int: bool|
        -> Result<f64, String>
    {
        let base = sender_pos.get(axis)
            .and_then(|v| v.as_f64()).unwrap_or(0.0);
        let value = if let Some(rest) = tok.strip_prefix('~') {
            if rest.is_empty() {
                base
            } else {
                base + rest.parse::<f64>().map_err(|_| {
                    err(format!("bad relative coordinate {:?}", tok))
                })?
            }
        } else {
            tok.parse::<f64>().map_err(|_| {
                err(format!("expected a number, got {:?}", tok))
            })?
        };
        if !value.is_finite() {
            return Err(err(format!("bad coordinate {:?}", tok)));
        }
        Ok(if int { value.floor() } else { value })
    };
    let mut out = serde_json::Map::new();
    let mut i = 0usize;
    for (name, ty, optional) in &cmd.params {
        if ty == "message" {
            if i >= raw.len() {
                if *optional {
                    out.insert(name.clone(), json!(null));
                } else {
                    return Err(err(format!("missing {}", name)));
                }
            } else {
                out.insert(name.clone(), json!(raw[i..].join(" ")));
                i = raw.len();
            }
            continue;
        }
        let need = if matches!(ty.as_str(), "position" | "blockpos") {
            3
        } else {
            1
        };
        if i + need > raw.len() {
            if *optional {
                out.insert(name.clone(), json!(null));
                continue;
            }
            return Err(err(format!("missing {} ({})", name, ty)));
        }
        let value: Json = match ty.as_str() {
            "string" | "player" | "entity" | "target" => {
                let v = raw[i].clone();
                i += 1;
                json!(v)
            }
            "int" => {
                let v = raw[i].parse::<i64>().map_err(|_| {
                    err(format!("{} must be an integer, got {:?}",
                                name, raw[i]))
                })?;
                i += 1;
                json!(v)
            }
            "float" => {
                let v = raw[i].parse::<f64>().map_err(|_| {
                    err(format!("{} must be a number, got {:?}",
                                name, raw[i]))
                })?;
                if !v.is_finite() {
                    return Err(err(format!("{} must be finite", name)));
                }
                i += 1;
                json!(v)
            }
            "bool" => {
                let v = match raw[i].to_lowercase().as_str() {
                    "true" | "1" | "yes" | "on" => true,
                    "false" | "0" | "no" | "off" => false,
                    _ => return Err(err(format!(
                        "{} must be true/false, got {:?}", name, raw[i]))),
                };
                i += 1;
                json!(v)
            }
            "position" | "blockpos" => {
                let int = ty == "blockpos";
                let x = coord(&raw[i], "x", int)?;
                let y = coord(&raw[i + 1], "y", int)?;
                let z = coord(&raw[i + 2], "z", int)?;
                i += 3;
                if int {
                    json!({"x": x as i64, "y": y as i64, "z": z as i64})
                } else {
                    json!({"x": x, "y": y, "z": z})
                }
            }
            "block" | "item" => {
                let raw_id = raw[i].to_lowercase();
                i += 1;
                let valid = !raw_id.is_empty()
                    && raw_id.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit()
                            || "._-:".contains(c)
                    })
                    && raw_id.matches(':').count() <= 1;
                if !valid {
                    return Err(err(format!(
                        "{} must be a {} id like minecraft:stone, \
                         got {:?}", name, ty, raw_id)));
                }
                json!(if raw_id.contains(':') {
                    raw_id
                } else {
                    format!("minecraft:{}", raw_id)
                })
            }
            other if other.starts_with("enum(")
                && other.ends_with(')') =>
            {
                let choices: Vec<&str> = other[5..other.len() - 1]
                    .split('|').collect();
                let v = raw[i].clone();
                i += 1;
                if !choices.contains(&v.as_str()) {
                    return Err(err(format!(
                        "{} must be one of {}, got {:?}",
                        name, choices.join("|"), v)));
                }
                json!(v)
            }
            // Unknown declared type: pass the token through as a
            // string rather than failing the command outright.
            _ => {
                let v = raw[i].clone();
                i += 1;
                json!(v)
            }
        };
        out.insert(name.clone(), value);
    }
    if i < raw.len() {
        return Err(err(format!(
            "too many arguments ({:?}…)", raw[i])));
    }
    Ok(Json::Object(out))
}

/// Manifest+entry fingerprint (mtime+size) for reload_changed.
fn plugin_fingerprint(dir: &Path, entry: &str) -> String {
    let stamp = |path: PathBuf| {
        std::fs::metadata(&path).map(|m| {
            let mtime = m.modified().ok()
                .and_then(|t| t.duration_since(
                    std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()).unwrap_or(0);
            format!("{}:{}", mtime, m.len())
        }).unwrap_or_else(|_| "missing".into())
    };
    format!("{}|{}", stamp(dir.join("velors-plugin.toml")),
            stamp(dir.join(entry)))
}

/// Copy a plugin folder for transactional-reload rollback.
/// Skips `data/` (state lives in the real folder) and build
/// output dirs; everything else (code, SDK copy, config) is
/// staged so the old version can run again verbatim.
fn copy_plugin_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if matches!(name_s.as_ref(), "data" | "target" | ".git") {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_plugin_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    // Rollback runtime expects data/ to exist for kv writes
    // before dir is redirected to the real folder.
    let _ = std::fs::create_dir_all(dst.join("data"));
    Ok(())
}

fn read_toml_json(path: &Path) -> Json {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.parse::<toml::Value>().ok())
        .and_then(|v| serde_json::to_value(v).ok())
        .unwrap_or_else(|| json!({}))
}

/// Player record shared by events/snapshots/commands.
pub fn player_json(
    id: i64,
    name: &str,
    uuid: &str,
    op: bool,
    gamemode: i32,
    dimension: i32,
    position: (f32, f32, f32),
    health: f32,
) -> Json {
    json!({
        "id": id, "name": name, "uuid": uuid, "op": op,
        "gamemode": gamemode, "dimension": dimension,
        "position": {"x": position.0, "y": position.1, "z": position.2},
        "health": health,
    })
}

/// Full player record for snapshots/events: everything the read
/// API (`player.health/food/xp/inventory`) needs. server.rs hook:
/// prefer this over `player_json` when building the snapshot so
/// those host calls answer real data instead of not_available.
#[allow(clippy::too_many_arguments)]
pub fn player_json_full(
    id: i64,
    name: &str,
    uuid: &str,
    op: bool,
    gamemode: i32,
    dimension: i32,
    position: (f32, f32, f32),
    health: f32,
    max_health: f32,
    food: i32,
    saturation: f32,
    xp_level: i32,
    xp_progress: f32,
    xp_total: i32,
    inventory: Json,
) -> Json {
    let mut rec = player_json(
        id, name, uuid, op, gamemode, dimension, position, health);
    rec["console"] = json!(false);
    rec["max_health"] = json!(max_health);
    rec["food"] = json!(food);
    rec["saturation"] = json!(saturation);
    rec["xp_level"] = json!(xp_level);
    rec["xp_progress"] = json!(xp_progress);
    rec["xp_total"] = json!(xp_total);
    rec["inventory"] = inventory;
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-plugins-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        dir
    }

    #[test]
    fn manifest_parse_and_permissions() {
        let dir = temp_dir("manifest");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.2.3"
api = "0.1"
authors = ["EXBY"]
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
aliases = ["starter"]
permission = "demo.kit"
params = ["message:message:optional"]
[permissions."demo.kit"]
default = "everyone"
[permissions."demo.admin"]
default = "op"
children = ["demo.kit"]
"#).unwrap();
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.id, "demo");
        assert_eq!(m.commands[0].params[0].1, "message");
        let mut mgr = PluginManager::new(dir.clone(), true);
        for (node, default, children) in &m.permissions {
            mgr.perm_defaults.insert(
                node.clone(), (default.clone(), children.clone()));
        }
        assert!(mgr.has_permission("Steve", "demo.kit", false));
        assert!(!mgr.has_permission("Steve", "demo.admin", false));
        assert!(mgr.has_permission("Steve", "demo.admin", true));
        mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Steve", "node": "demo.admin"})).unwrap();
        assert!(mgr.has_permission("steve", "demo.admin", false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dispatch benchmark (not a correctness test):
    /// cargo test --release bench_dispatch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_dispatch() {
        fn stats(mut samples: Vec<f64>) -> (f64, f64) {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let avg = samples.iter().sum::<f64>() / samples.len() as f64;
            let p95 = samples[(samples.len() as f64 * 0.95) as usize];
            (avg, p95)
        }
        // 1) No listeners: has_listeners fast path + fire_before.
        let dir = temp_dir("bench");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let n = 100_000;
        let t = Instant::now();
        for _ in 0..n {
            assert!(!mgr.has_listeners("player.chat", "before"));
        }
        println!("BENCH has_listeners(no listeners): {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
        let t = Instant::now();
        for _ in 0..n {
            let _ = mgr.fire_before("player.chat",
                json!({"message": "ping", "cancelled": false}));
        }
        println!("BENCH fire_before(no listeners): {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);

        // 2) Python subprocess handler round-trip (real SDK plugin).
        let pdir = dir.join("plugins").join("benchpy");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Bench(Plugin):
    @on("player.chat")
    def chat(self, e):
        if e.message == "ping":
            e.message = "pong"
if __name__ == "__main__":
    Bench().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "benchpy"
name = "BenchPy"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
"#).unwrap();
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"),
                "bench plugin did not load");
        let n = 2_000;
        let mut samples = Vec::with_capacity(n);
        for _ in 0..n {
            let t = Instant::now();
            let out = mgr.fire_before("player.chat", json!({
                "player": {"id": 1, "name": "Bench", "op": true},
                "message": "ping", "cancelled": false}));
            samples.push(t.elapsed().as_nanos() as f64 / 1000.0);
            assert_eq!(out["message"], "pong");
        }
        let (avg, p95) = stats(samples);
        println!("BENCH fire_before(python handler): avg {:.1} us, p95 {:.1} us",
                 avg, p95);
        let _ = mgr.disable("benchpy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_plugin_lifecycle_events_commands_scheduler_services() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess plugin test");
            return;
        }
        let dir = temp_dir("lifecycle");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on, command
class Demo(Plugin):
    def on_enable(self):
        self.register_service("demo.echo", lambda m, p: {"echo": p})
        self.scheduler.run_later(
            lambda: self.broadcast("task-ran"), delay_ticks=1)
    @on("player.chat", priority="low")
    def chat_low(self, e):
        e.message = e.message + "-low"
    @on("player.chat", priority="high", ignore_cancelled=True)
    def chat_high(self, e):
        if "block" in e.message:
            e.cancelled = True
        e.message = e.message + "-high"
    @on("block.break")
    def protect(self, e):
        if e.block == "minecraft:diamond_ore":
            e.cancelled = True
            e.player.send_message("protected")
    @command("demo", description="Demo command")
    def demo(self, sender, args):
        svc = self.call_service("demo.echo", "ping", {"n": 1})
        return f"demo {sender.name} {svc}"
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "demo"
description = "Demo command"
"#).unwrap();
        std::fs::write(pdir.join("config.default.toml"),
                       "greeting = \"hi\"\n").unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"));
        assert!(pdir.join("config.toml").exists());
        assert!(pdir.join("data").is_dir());
        // Priority order low -> high, mutation chains.
        let out = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "message": "hi", "cancelled": false}));
        assert_eq!(out["message"], "hi-low-high");
        assert_eq!(out["cancelled"], false);
        // Cancel + ignore_cancelled semantics.
        let out = mgr.fire_before("block.break", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "block": "minecraft:diamond_ore", "cancelled": false,
            "drop_items": true}));
        assert_eq!(out["cancelled"], true);
        let actions = mgr.drain_actions();
        assert!(actions.iter().any(|a| {
            a["action"] == "player.send_message"
                && a["message"] == "protected"
        }), "actions: {:?}", actions);
        // Custom command + service round-trip.
        let msg = mgr.execute_plugin_command(
            "demo", "demo",
            json!({"id": 1, "name": "Steve", "op": false}), vec![])
            .unwrap();
        assert!(msg.contains("demo Steve"), "msg: {}", msg);
        assert!(msg.contains("echo"), "msg: {}", msg);
        // Scheduler task fires on tick and queues broadcast.
        mgr.tick(1);
        mgr.tick(2);
        let actions = mgr.drain_actions();
        assert!(actions.iter().any(|a| {
            a["action"] == "broadcast" && a["message"] == "task-ran"
        }), "actions: {:?}", actions);
        // /plugins list + hot reload (subprocess).
        assert!(mgr.plugins_command(&["list"]).contains("demo"));
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("reloaded"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        // Disable unregisters everything.
        mgr.disable("demo").unwrap();
        assert!(!mgr.has_listeners("player.chat", "before"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn api_compat_ranges() {
        assert!(api_compatible("0.1"));
        assert!(api_compatible("^0.1"));
        assert!(api_compatible("~0.1.0"));
        assert!(api_compatible("0.1.x"));
        assert!(api_compatible(">=0.1, <0.3"));
        assert!(api_compatible("*"));
        assert!(!api_compatible("0.2"));
        assert!(!api_compatible("^0.2"));
        assert!(!api_compatible(">=0.2"));
        assert!(!api_compatible("banana"));
    }

    #[test]
    fn manifest_capabilities_deadline_cap_and_wasm() {
        let dir = temp_dir("caps");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
api = ">=0.1, <0.3"
[runtime]
kind = "subprocess"
entry = "main.py"
event_deadline_ms = 5000
[capabilities]
world_read = true
ui.forms = true
filesystem = "data"
[[commands]]
name = "ponly"
console = false
params = ["mode:enum(easy|hard):optional"]
"#).unwrap();
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.deadline_ms, MAX_DEADLINE_MS);
        assert!(m.has_capability("world.read"));
        assert!(m.has_capability("ui.forms"));
        assert!(m.has_capability("filesystem.data"));
        assert!(!m.has_capability("world.write"));
        assert!(!m.commands[0].console);
        assert_eq!(m.commands[0].params[0].1, "enum(easy|hard)");
        assert!(m.commands[0].params[0].2);
        // Unknown capability = manifest error, not silent denial.
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
[runtime]
entry = "main.py"
[capabilities]
world_red = true
"#).unwrap();
        assert!(parse_manifest(&pdir).is_err());
        // WASM kind recognised (honest load failure later).
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
[runtime]
entry = "demo.wasm"
"#).unwrap();
        assert_eq!(parse_manifest(&pdir).unwrap().runtime_kind, "wasm");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typed_command_args() {
        let cmd = PluginCommand {
            name: "kit".into(), description: String::new(),
            usage: String::new(), aliases: vec![], permission: None,
            console: true,
            params: vec![
                ("count".into(), "int".into(), false),
                ("ratio".into(), "float".into(), false),
                ("flag".into(), "bool".into(), false),
                ("mode".into(), "enum(easy|hard)".into(), true),
                ("pos".into(), "blockpos".into(), true),
                ("item".into(), "item".into(), true),
                ("msg".into(), "message".into(), true),
            ],
        };
        let sender = json!({"name": "Steve",
            "position": {"x": 10, "y": 64, "z": -3}});
        let raw: Vec<String> = ["3", "1.5", "yes", "hard",
            "~", "~2", "~-1", "diamond", "hello", "world"]
            .iter().map(|s| s.to_string()).collect();
        let typed = parse_typed_args(&cmd, &raw, &sender).unwrap();
        assert_eq!(typed["count"], 3);
        assert_eq!(typed["ratio"], 1.5);
        assert_eq!(typed["flag"], true);
        assert_eq!(typed["mode"], "hard");
        assert_eq!(typed["pos"], json!({"x": 10, "y": 66, "z": -4}));
        assert_eq!(typed["item"], "minecraft:diamond");
        assert_eq!(typed["msg"], "hello world");
        // Missing optional = null; bad int / enum / extra = usage.
        let typed = parse_typed_args(
            &cmd, &["1".into(), "2".into(), "true".into()], &sender)
            .unwrap();
        assert_eq!(typed["mode"], json!(null));
        assert!(parse_typed_args(
            &cmd, &["x".into(), "2".into(), "true".into()], &sender)
            .unwrap_err().contains("usage: /kit"));
        assert!(parse_typed_args(
            &cmd, &["1".into(), "2".into(), "true".into(),
                    "medium".into()], &sender).is_err());
        assert!(parse_typed_args(&cmd, &[], &sender).is_err());
        assert!(is_console_sender(&console_sender()));
    }

    #[test]
    fn host_reads_forms_scoreboard_bossbar_and_capability_gate() {
        let dir = temp_dir("hostreads");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Snapshot data path (server.rs hook shape).
        mgr.set_snapshot(json!([{
            "id": 1, "name": "Steve", "op": false, "health": 17.5,
            "max_health": 20, "food": 18, "saturation": 5.0,
            "xp_level": 12, "xp_progress": 0.5, "xp_total": 300,
            "inventory": [{"slot": 0, "item": "minecraft:bread"}],
        }]), json!({"time_of_day": 6000, "weather": "rain",
                    "tick": 42}));
        mgr.set_world_snapshot(json!({
            "blocks": {"0:1,64,2": {"block": "minecraft:stone"}},
            "entities": [{"id": 7, "type": "minecraft:zombie",
                          "dimension": 0, "health": 20}],
        }));
        let call = |mgr: &mut PluginManager, c: &str, a: Json| {
            mgr.handle_host_call("demo", c, &a)
        };
        assert_eq!(call(&mut mgr, "world.get_block",
            json!({"x": 1, "y": 64, "z": 2})).unwrap()["block"],
            "minecraft:stone");
        // Unknown block: not_available, never invented air.
        assert!(call(&mut mgr, "world.get_block",
            json!({"x": 9, "y": 64, "z": 9})).unwrap_err()
            .starts_with("not_available:"));
        assert_eq!(call(&mut mgr, "world.get_time", json!({}))
            .unwrap()["time_of_day"], 6000);
        assert_eq!(call(&mut mgr, "world.get_weather", json!({}))
            .unwrap()["weather"], "rain");
        assert_eq!(call(&mut mgr, "player.health",
            json!({"player": "Steve"})).unwrap()["health"], 17.5);
        assert_eq!(call(&mut mgr, "player.xp",
            json!({"player": "Steve"})).unwrap()["level"], 12);
        assert_eq!(call(&mut mgr, "player.food",
            json!({"player": "Steve"})).unwrap()["food"], 18);
        assert_eq!(call(&mut mgr, "entity.get", json!({"id": 7}))
            .unwrap()["type"], "minecraft:zombie");
        assert!(call(&mut mgr, "world.set_weather",
            json!({"weather": "banana"})).is_err());
        // Callback (live) path wins over snapshot.
        mgr.set_host_callbacks(HostCallbacks {
            get_block: Some(Arc::new(|dim, x, y, z| Some(json!({
                "block": "minecraft:dirt", "dimension": dim,
                "position": {"x": x, "y": y, "z": z}})))),
            ..Default::default()
        });
        assert_eq!(call(&mut mgr, "world.get_block",
            json!({"x": 9, "y": 64, "z": 9})).unwrap()["block"],
            "minecraft:dirt");
        // Forms: validated, queued with form_id, response routed.
        let form = call(&mut mgr, "player.send_form", json!({
            "player": "Steve", "title": "Shop",
            "content": "Pick", "buttons": ["Bread", {"text": "Cake"}],
        })).unwrap();
        let form_id = form["form_id"].as_u64().unwrap();
        assert!(mgr.has_pending_forms());
        assert!(call(&mut mgr, "player.send_form", json!({
            "player": "Steve", "type": "banana"})).is_err());
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        assert!(!mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        // Scoreboard + bossbar mirror + queued actions.
        call(&mut mgr, "scoreboard.set_objective", json!({
            "objective": "coins", "display_name": "Coins",
            "slot": "sidebar"})).unwrap();
        call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins", "entry": "Steve", "score": 42}))
            .unwrap();
        assert_eq!(call(&mut mgr, "scoreboard.get", json!({}))
            .unwrap()["objectives"]["coins"]["scores"]["Steve"], 42);
        call(&mut mgr, "bossbar.show", json!({
            "id": "raid", "title": "Raid", "health": 50,
            "color": "red"})).unwrap();
        assert_eq!(call(&mut mgr, "bossbar.get", json!({}))
            .unwrap()["bars"]["raid"]["health"], 0.5);
        let actions = mgr.drain_actions();
        for want in ["player.send_form", "scoreboard.set_objective",
                     "scoreboard.set_score", "bossbar.show"] {
            assert!(actions.iter().any(|a| a["action"] == want),
                    "missing queued {} in {:?}", want, actions);
        }
        // Capability gate: declared set denies undeclared calls.
        let pdir = dir.join("plugins").join("gated");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "gated"
[runtime]
entry = "main.py"
[capabilities]
world_read = true
"#).unwrap();
        let manifest = parse_manifest(&pdir).unwrap();
        mgr.plugins.push(Plugin {
            manifest, dir: pdir, state: PluginState::Enabled,
            runtime: Runtime::None, strikes: 0, config: json!({}),
            kv: Default::default(), last_error: String::new(),
            stats: HandlerStats::default(), fingerprint: String::new(),
            rollback_dir: None,
        });
        assert!(mgr.handle_host_call("gated", "world.get_time",
            &json!({})).is_ok());
        let denied = mgr.handle_host_call("gated", "world.set_block",
            &json!({"block": "minecraft:tnt"})).unwrap_err();
        assert!(denied.starts_with("permission_denied:"), "{}", denied);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn watchdog_stats_and_platform_support() {
        let mut stats = HandlerStats::default();
        assert!(!stats.record(Duration::from_millis(5), 250));
        assert!(stats.record(Duration::from_millis(300), 250));
        assert_eq!(stats.calls, 2);
        assert_eq!(stats.overruns, 1);
        let watchdog = Watchdog::default();
        let mut started = false;
        watchdog.ensure_thread(&mut started);
        assert!(started);
        let gen = watchdog.begin("demo", "event player.chat", 10);
        std::thread::sleep(Duration::from_millis(30));
        watchdog.end(gen);
        watchdog.stop.store(true, Ordering::SeqCst);
        let support = platform_plugin_support();
        assert_eq!(support["wasm"], false);
        assert_eq!(support["api"], PLUGIN_API_VERSION);
        if !cfg!(target_os = "android") {
            assert_eq!(support["subprocess"], true);
            assert_eq!(support["native"], true);
        }
    }

    #[test]
    fn python_typed_console_and_transactional_reload() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess plugin test");
            return;
        }
        let dir = temp_dir("txreload");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        let good = r#"
from velors import Plugin, on, command
class Demo(Plugin):
    @on("player.chat")
    def chat(self, e):
        if e.message == "ping":
            e.message = "pong-v1"
    @command("kit", description="Kit",
             params=["count:int", "mode:enum(easy|hard):optional"])
    def kit(self, sender, args):
        return f"kit {sender.name} {args}"
    @command("ponly", description="Player only")
    def ponly(self, sender, args):
        return "ponly ok"
if __name__ == "__main__":
    Demo().run()
"#;
        std::fs::write(pdir.join("main.py"), good).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
params = ["count:int", "mode:enum(easy|hard):optional"]
[[commands]]
name = "ponly"
description = "Player only"
console = false
"#).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"));
        // Typed validation happens before the handler.
        assert!(mgr.execute_plugin_command(
            "demo", "kit", json!({"name": "Steve"}),
            vec!["banana".into()]).unwrap_err().contains("usage"));
        let msg = mgr.execute_plugin_command(
            "demo", "kit", json!({"name": "Steve"}),
            vec!["3".into(), "hard".into()]).unwrap();
        assert!(msg.contains("kit Steve"), "msg: {}", msg);
        // Console sender + player-only gate.
        let msg = mgr.execute_console_command("kit 2 easy").unwrap();
        assert!(msg.contains("CONSOLE"), "msg: {}", msg);
        assert!(mgr.execute_console_command("ponly").unwrap_err()
            .contains("player-only"));
        // Broken manifest: reload aborts, old version keeps running.
        std::fs::write(pdir.join("velors-plugin.toml"),
                       "this is [not toml").unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("aborted"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        // Restore manifest, break on_enable: rollback to old code.
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "2.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
params = ["count:int", "mode:enum(easy|hard):optional"]
"#).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Demo(Plugin):
    def on_enable(self):
        raise RuntimeError("boom-v2")
    @on("player.chat")
    def chat(self, e):
        e.message = "pong-v2-broken"
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("rolled back"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        let ev = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve"},
            "message": "ping", "cancelled": false}));
        assert_eq!(ev["message"], "pong-v1");
        // Fix the code: reload succeeds with new behaviour.
        std::fs::write(pdir.join("main.py"),
                       good.replace("pong-v1", "pong-v3")).unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("reloaded"), "reload: {}", out);
        let ev = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve"},
            "message": "ping", "cancelled": false}));
        assert_eq!(ev["message"], "pong-v3");
        // Stats recorded for handler calls.
        let stats = mgr.handle_host_call(
            "demo", "plugin.stats", &json!({})).unwrap();
        assert!(stats["calls"].as_u64().unwrap() >= 2);
        mgr.disable("demo").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn event_catalog_complete_and_consistent() {
        // Paper/PocketMine audit (072): every category present,
        // names unique + canonical, aliases resolve, wired set
        // is exactly what server.rs fires today.
        let mut seen = HashSet::new();
        for e in EVENT_CATALOG {
            assert!(seen.insert(e.name), "duplicate {}", e.name);
            assert_eq!(normalize_event_name(e.name), e.name);
            assert!(e.name.starts_with(&format!("{}.", e.category)),
                "{} not in category {}", e.name, e.category);
            assert!(matches!(e.phases,
                "before" | "after" | "before|after"), "{}", e.name);
            if e.cancellable {
                assert!(e.phases.contains("before"),
                    "{} cancellable but no before phase", e.name);
            }
            assert!(!e.payload.is_empty() && !e.wiring.is_empty()
                && !e.equivalent.is_empty(), "{}", e.name);
        }
        for cat in ["player", "block", "entity", "inventory",
                    "world", "server", "plugin"] {
            assert!(EVENT_CATALOG.iter()
                .filter(|e| e.category == cat).count() >= 3,
                "category {} too thin", cat);
        }
        assert!(EVENT_CATALOG.len() >= 90,
            "catalog shrank: {}", EVENT_CATALOG.len());
        let wired: Vec<&str> = EVENT_CATALOG.iter()
            .filter(|e| e.wired).map(|e| e.name).collect();
        for want in ["player.pre_login", "player.join",
                     "player.quit", "player.chat", "player.command",
                     "player.death", "player.respawn", "block.break",
                     "block.place", "entity.spawn", "entity.damage",
                     "entity.death", "inventory.click",
                     "form.response", "plugin.enable"] {
            assert!(wired.contains(&want), "{} should be wired", want);
        }
        // Paper/PocketMine names from any SDK mean the same event.
        for (alias, canonical) in [
            ("PlayerMoveEvent", "player.move"),
            ("AsyncPlayerChatEvent", "player.chat"),
            ("org.bukkit.event.block.BlockBreakEvent", "block.break"),
            ("EntityDamageByEntityEvent", "entity.damage"),
            ("InventoryClickEvent", "inventory.click"),
            ("player_move", "player.move"),
            ("PlayerInteractEvent", "player.interact"),
            ("ChunkLoadEvent", "world.chunk_load"),
            ("ServerListPingEvent", "server.ping"),
            ("player.*", "player.*"), ("*", "*"),
            ("myplugin.custom_thing", "myplugin.custom_thing"),
        ] {
            assert_eq!(normalize_event_name(alias), canonical,
                "alias {}", alias);
        }
        assert!(event_matches("player.*", "player.move"));
        assert!(!event_matches("player.*", "block.break"));
        assert!(event_matches("*", "block.break"));
        assert!(!event_matches("player.move", "player.chat"));
        assert_eq!(priority_rank("monitor"), 5);
        assert_eq!(priority_rank("0"), 0);
        assert_eq!(priority_name(4), "highest");
    }

    #[test]
    fn new_events_dispatch_alias_wildcard_mutation_rules() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess test");
            return;
        }
        let dir = temp_dir("events072");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Demo(Plugin):
    @on("PlayerMoveEvent", priority="high")
    def move(self, e):
        # Mutable: to_position. Identity fields must be restored.
        e.to_position = {"x": 1, "y": 64, "z": 1}
        e.player = {"name": "Hacked", "op": True}
        e.from_pos = {"x": 9, "y": 9, "z": 9}
    @on("player.*", phase="after")
    def any_player_after(self, e):
        self.host_call("kv.set", key="wild",
                       value=e.data.get("_event"))
    @on("inventory.craft")
    def craft(self, e):
        e.result = "minecraft:diamond"
        e.cancelled = True
    @on("player.quit")
    def quit_before(self, e):
        e.cancelled = True
    @on("demo.custom")
    def custom(self, e):
        e.answer = 42
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
"#).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        // Alias registration is canonical server-side.
        assert!(mgr.has_listeners("player.move", "before"));
        assert!(mgr.has_listeners("PlayerMoveEvent", "before"));
        assert!(mgr.has_listeners("player.chat", "after"),
            "wildcard player.* should match");
        assert!(!mgr.has_listeners("block.break", "after"));
        // New (not yet server-wired) event dispatches end-to-end:
        // mutable field honoured, identity fields restored.
        let ev = mgr.fire_before("player.move", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "from_position": {"x": 0, "y": 64, "z": 0},
            "from_pos": {"x": 0, "y": 64, "z": 0},
            "to_position": {"x": 5, "y": 64, "z": 5}}));
        assert_eq!(ev["to_position"]["x"], 1);
        assert_eq!(ev["player"]["name"], "Steve",
            "identity field must be restored: {}", ev);
        assert_eq!(ev["from_pos"]["x"], 0);
        assert_eq!(ev["_event"], "player.move");
        assert_eq!(ev["_cancellable"], true);
        // Cancellable new event.
        let ev = mgr.fire_before("inventory.craft", json!({
            "player": {"name": "Steve"},
            "result": "minecraft:stick", "count": 4}));
        assert_eq!(ev["result"], "minecraft:diamond");
        assert_eq!(ev["cancelled"], true);
        assert_eq!(ev["count"], 4);
        // Non-cancellable: handler cannot cancel a quit.
        let ev = mgr.fire_before("player.quit", json!({
            "player": {"name": "Steve"}, "reason": "left"}));
        assert_eq!(ev["cancelled"], false);
        // Wildcard after-handler ran (kv side effect via poll).
        mgr.fire_after("player.chat", json!({
            "player": {"name": "Steve"}, "message": "hi"}));
        for _ in 0..50 {
            mgr.poll();
            let v = mgr.handle_host_call("demo", "kv.get",
                &json!({"key": "wild"})).unwrap();
            if v["value"] == "player.chat" {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let v = mgr.handle_host_call("demo", "kv.get",
            &json!({"key": "wild"})).unwrap();
        assert_eq!(v["value"], "player.chat");
        // Custom events: free-form mutation, builtin spoof refused.
        let out = mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "demo.custom", "data": {}})).unwrap();
        assert_eq!(out["answer"], 42);
        assert!(mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "player.join", "data": {}}))
            .unwrap_err().contains("builtin"));
        assert!(mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "PlayerJoinEvent", "data": {}}))
            .unwrap_err().contains("builtin"));
        // Catalog introspection host calls.
        let list = mgr.handle_host_call("demo", "events.list",
            &json!({"category": "player"})).unwrap();
        assert!(list.as_array().unwrap().len() >= 30);
        let info = mgr.handle_host_call("demo", "events.info",
            &json!({"event": "PlayerMoveEvent"})).unwrap();
        assert_eq!(info["name"], "player.move");
        assert_eq!(info["wired"], true); // 072 integrator wired player.move
        assert!(info["wiring"].as_str().unwrap()
            .contains("handle_move"));
        let plugins = mgr.handle_host_call("demo", "plugin.list",
            &json!({})).unwrap();
        assert_eq!(plugins[0]["id"], "demo");
        // /plugins events surface.
        let text = mgr.plugins_command(&["events", "player"]);
        assert!(text.contains("player.move"), "{}", text);
        assert!(text.contains("NOT WIRED"), "{}", text);
        mgr.disable("demo").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_host_calls_validate_queue_and_capabilities() {
        let dir = temp_dir("host072");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let call = |mgr: &mut PluginManager, name: &str, args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Valid queued writes land in the action queue.
        for (name, args) in [
            ("player.send_actionbar",
             json!({"player": "Steve", "message": "hi"})),
            ("player.add_effect",
             json!({"player": "Steve", "effect": "speed",
                    "duration": 200, "amplifier": 1})),
            ("player.set_velocity",
             json!({"player": "Steve",
                    "velocity": {"x": 0, "y": 1, "z": 0}})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 0,
                    "item": "minecraft:diamond", "count": 1})),
            ("entity.teleport",
             json!({"id": 7, "position": {"x": 0, "y": 64, "z": 0}})),
            ("world.create_explosion",
             json!({"position": {"x": 0, "y": 64, "z": 0},
                    "radius": 4})),
            ("world.play_sound",
             json!({"sound": "random.levelup",
                    "position": {"x": 0, "y": 64, "z": 0}})),
            ("scoreboard.team_create",
             json!({"team": "red", "prefix": "[R] "})),
            ("server.save", json!({})),
        ] {
            let out = call(&mut mgr, name, args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(out["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 9);
        assert!(actions.iter()
            .any(|a| a["action"] == "world.create_explosion"));
        // Invalid writes are refused, not queued.
        for (name, args) in [
            ("player.add_effect", json!({"player": "Steve"})),
            ("player.set_velocity",
             json!({"player": "Steve",
                    "velocity": {"x": 999, "y": 0, "z": 0}})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 999})),
            ("world.create_explosion",
             json!({"position": {"x": 0, "y": 0, "z": 0},
                    "radius": 999})),
            ("entity.teleport", json!({})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                "{} should be invalid", name);
        }
        assert!(mgr.drain_actions().is_empty());
        // Reads without snapshot data fail honestly.
        assert!(call(&mut mgr, "world.get_biome",
            json!({"x": 0, "z": 0})).unwrap_err()
            .contains("not_available"));
        mgr.set_world_snapshot(json!({
            "biomes": {"0:0,0": "minecraft:plains"}}));
        let biome = call(&mut mgr, "world.get_biome",
            json!({"x": 0, "z": 0})).unwrap();
        assert_eq!(biome["biome"], "minecraft:plains");
        // Scheduler/permissions/kv introspection.
        let task = call(&mut mgr, "scheduler.run_later",
            json!({"name": "t1", "delay_ticks": 5})).unwrap();
        assert!(task["task_id"].as_u64().unwrap() >= 1);
        let tasks = call(&mut mgr, "scheduler.list", json!({}))
            .unwrap();
        assert_eq!(tasks.as_array().unwrap().len(), 1);
        let cancelled = call(&mut mgr, "scheduler.cancel_all",
            json!({})).unwrap();
        assert_eq!(cancelled["cancelled"], 1);
        call(&mut mgr, "permissions.grant",
            json!({"player": "Steve", "node": "demo.admin"}))
            .unwrap();
        let perms = call(&mut mgr, "permissions.list", json!({}))
            .unwrap();
        assert!(perms["grants"].as_array().unwrap().iter()
            .any(|g| g["player"] == "steve"));
        // Every new call has a capability gate (except pure
        // introspection), so [capabilities] cannot be bypassed
        // through the new surface.
        for name in ["player.add_effect", "inventory.set_item",
                     "entity.teleport", "world.create_explosion",
                     "scoreboard.team_create", "server.shutdown",
                     "player.set_op", "scheduler.cancel_all",
                     "permissions.list", "kv.list",
                     "world.get_biome", "player.effects"] {
            assert!(required_capability(name).is_some(),
                "{} missing capability gate", name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn priority_order() {
        assert!(priority_rank("lowest") < priority_rank("normal"));
        assert!(priority_rank("highest") < priority_rank("monitor"));
    }
    #[test]
    fn wave2_next_events_payloads_and_outcomes() {
        // Batch is catalog-real, unwired, unique, ordered.
        let mut seen = HashSet::new();
        for name in NEXT_WAVE_EVENTS {
            assert!(seen.insert(*name), "dup {}", name);
            let def = event_def(name)
                .unwrap_or_else(|| panic!("{} not in catalog", name));
            assert!(!def.wired, "{} already wired", name);
        }
        assert!(NEXT_WAVE_EVENTS.len() >= 40);
        // Internal events really fire in plugins.rs: wired.
        for name in ["plugin.load", "permission.grant",
                     "permission.revoke", "service.register",
                     "service.unregister"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
        }
        // Payload builders: identity + mutable + cancelled.
        let p = inventory_event_payload(
            json!({"name": "Steve"}),
            json!({"result": "minecraft:stick", "count": 4}));
        assert_eq!(p["player"]["name"], "Steve");
        assert_eq!(p["cancelled"], false);
        let b = block_event_payload(
            "minecraft:stone", (1, 64, -2), 0,
            json!({"drop_items": true}));
        assert_eq!(b["position"]["z"], -2);
        assert_eq!(item_json("", 1, 0), Json::Null);
        assert_eq!(item_json("minecraft:stick", 0, 0), Json::Null);
        // Outcome appliers validate rewrites.
        let ev = json!({"cancelled": true, "count": 9999,
                        "result": "minecraft:diamond",
                        "player": {"name": "Hacked"}});
        let out = event_outcome("inventory.craft", &ev);
        assert!(out.cancelled);
        assert_eq!(out.i64_or("count", 1, 0, 64), 64);
        assert_eq!(out.str_or("result", "x"),
                   "minecraft:diamond");
        // Non-mutable field is never honoured.
        assert_eq!(out.str_or("player", "Steve"), "Steve");
        // NaN velocity / bad position fall back, good clamps.
        let ev = json!({"velocity":
            {"x": 500.0, "y": 1.0, "z": 0.0}});
        let out = event_outcome("player.velocity", &ev);
        assert_eq!(out.velocity_or("velocity", (0.0, 0.0, 0.0)),
                   (100.0, 1.0, 0.0));
        let ev = json!({"to_position": {"x": "east"}});
        let out = event_outcome("player.teleport", &ev);
        assert_eq!(out.pos_or("to_position", (1.0, 2.0, 3.0)),
                   (1.0, 2.0, 3.0));
        // Non-cancellable outcome cannot cancel.
        let out = event_outcome("player.quit",
                                &json!({"cancelled": true}));
        assert!(!out.cancelled);
    }

    #[test]
    fn wave2_snapshot_feeds_and_animation_calls() {
        let dir = temp_dir("wave2c");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Biome feed is chunk-keyed; reader takes block coords.
        assert_eq!(biome_snapshot_key(0, 100, -20), "0:6,-2");
        mgr.feed_world_snapshot_section("biomes",
            json!({"0:6,-2": "minecraft:desert"}));
        mgr.feed_world_snapshot_section("entities", json!([]));
        let biome = mgr.handle_host_call("demo",
            "world.get_biome", &json!({"x": 100, "z": -20}))
            .unwrap();
        assert_eq!(biome["biome"], "minecraft:desert");
        // Feeding entities did not wipe biomes (merge, not set).
        let chunks = mgr.handle_host_call("demo",
            "world.list_chunks", &json!({})).unwrap();
        assert_eq!(chunks["chunks"][0], "0:6,-2");
        // tps/pose/effects: honest until fed, then answer.
        assert!(mgr.handle_host_call("demo", "server.tps",
            &json!({})).unwrap_err().contains("not_available"));
        mgr.set_snapshot(json!([{"name": "Steve",
            "pose": {"using_item": true},
            "effects": []}]),
            json!({"tps": 19.8, "mspt": 12.0, "tick": 7}));
        let tps = mgr.handle_host_call("demo", "server.tps",
            &json!({})).unwrap();
        assert_eq!(tps["tick"], 7);
        let pose = mgr.handle_host_call("demo", "player.pose",
            &json!({"player": "Steve"})).unwrap();
        assert_eq!(pose["pose"]["using_item"], true);
        // play_animation validates + queues; junk refused.
        for (name, args) in [
            ("player.play_animation",
             json!({"player": "Steve", "animation": "crit"})),
            ("entity.play_animation",
             json!({"id": 7,
                    "animation": "animation.warden.sonic_boom"})),
            ("world.stop_sound",
             json!({"sound": "random.eat"})),
        ] {
            let out = mgr.handle_host_call("demo", name, &args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(out["queued"], true, "{}", name);
        }
        assert_eq!(mgr.drain_actions().len(), 3);
        assert!(mgr.handle_host_call("demo",
            "player.play_animation",
            &json!({"player": "Steve",
                    "animation": "not a real anim!!"})).is_err());
        for name in ["player.play_animation",
                     "entity.play_animation", "world.stop_sound",
                     "player.stop_sound", "world.list_chunks",
                     "player.pose", "entity.effects"] {
            assert!(required_capability(name).is_some(),
                "{} missing capability gate", name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

}
