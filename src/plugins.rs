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
//! `server.info`) answer from a snapshot the server refreshes before
//! dispatch.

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
const MAX_STRIKES: u32 = 3;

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
    /// position|blockpos|message|block|item|entity
    pub params: Vec<(String, String, bool)>,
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
            } else {
                "subprocess".into()
            }
        }
        "rust" | "native" | "cdylib" => "native".into(),
        "subprocess" | "python" | "php" | "go" => "subprocess".into(),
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
            let mut params = Vec::new();
            for p in str_list(c.get("params")) {
                // "name:type" or "name:type:optional"
                let parts: Vec<&str> = p.split(':').collect();
                params.push((
                    parts.first().copied().unwrap_or("arg").to_string(),
                    parts.get(1).copied().unwrap_or("string").to_string(),
                    parts.get(2).map(|x| *x == "optional").unwrap_or(false),
                ));
            }
            commands.push(PluginCommand {
                name,
                description: s(c, "description"),
                usage: s(c, "usage"),
                aliases: str_list(c.get("aliases")),
                permission: c.get("permission")
                    .and_then(|p| p.as_str()).map(str::to_string),
                params,
            });
        }
    }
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
            let l = s(&v, "load");
            if l.is_empty() { "postworld".into() } else { l }
        },
        runtime_kind: kind,
        entry,
        command: runtime.get("command").map(|c| str_list(Some(c)))
            .filter(|c| !c.is_empty()),
        deadline_ms: runtime.get("event_deadline_ms")
            .and_then(|d| d.as_u64()).unwrap_or(DEFAULT_DEADLINE_MS)
            .clamp(10, 5000),
        dependencies,
        provides: str_list(v.get("provides")),
        commands,
        permissions,
        id,
    })
}

// ---------------------------------------------------------------------------
// Event bus types
// ---------------------------------------------------------------------------

pub fn priority_rank(p: &str) -> u8 {
    match p.to_lowercase().as_str() {
        "lowest" => 0,
        "low" => 1,
        "normal" => 2,
        "high" => 3,
        "highest" => 4,
        "monitor" => 5,
        _ => 2,
    }
}

#[derive(Clone, Debug)]
struct Listener {
    plugin_id: String,
    event: String,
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
// Subprocess transport
// ---------------------------------------------------------------------------

struct Proc {
    child: Child,
    writer: Arc<Mutex<ChildStdin>>,
    lines: flume::Receiver<String>,
    next_id: u64,
}

fn spawn_subprocess(m: &Manifest, dir: &Path) -> Result<Proc, String> {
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
    current_tick: u64,
    service_depth: u32,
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

    pub fn drain_actions(&mut self) -> Vec<Json> {
        std::mem::take(&mut self.actions)
    }

    pub fn has_listeners(&self, event: &str, phase: &str) -> bool {
        self.enabled && self.listeners.iter().any(|l| {
            l.event == event && l.phase == phase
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
                        if m.api != PLUGIN_API_VERSION {
                            log_line(format!(
                                "[plugins] {}: api {} != host {} — skipped \
                                 (rebuild against plugin API {})",
                                m.id, m.api, PLUGIN_API_VERSION,
                                PLUGIN_API_VERSION));
                            continue;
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
            self.enable(&id);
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
        self.plugins.push(Plugin {
            manifest,
            dir,
            state: PluginState::Loaded,
            runtime: Runtime::None,
            strikes: 0,
            config,
            kv,
            last_error: String::new(),
        });
        let idx = self.plugins.len() - 1;
        match self.start_runtime(idx) {
            Ok(registration) => {
                self.register_listeners(&id, &registration);
                let p = &self.plugins[idx];
                log_line(format!(
                    "[plugins] loaded {} v{} ({}, {})",
                    p.manifest.name, p.manifest.version,
                    p.manifest.runtime_kind, p.manifest.entry));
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
        if kind == "native" {
            let (native, _) = load_native(&manifest, &dir)?;
            self.plugins[idx].runtime = Runtime::Native(Box::new(native));
            let reg = self.native_call_json(idx, "on_load", &[])?;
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
        // on_load hook (notification; host calls serviced on poll).
        let _ = self.rpc_notify(idx, "lifecycle.load", json!({}));
        Ok(reg)
    }

    fn register_listeners(&mut self, plugin_id: &str, reg: &Json) {
        if let Some(list) = reg.get("listeners").and_then(|l| l.as_array()) {
            for l in list {
                let event = s(l, "event");
                if event.is_empty() {
                    continue;
                }
                let phase = {
                    let p = s(l, "phase");
                    if p == "after" { "after".into() } else { "before".into() }
                };
                self.listeners.push(Listener {
                    plugin_id: plugin_id.to_string(),
                    event,
                    phase,
                    priority: priority_rank(&s(l, "priority")),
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
                    let mut params = Vec::new();
                    for p in str_list(c.get("params")) {
                        let parts: Vec<&str> = p.split(':').collect();
                        params.push((
                            parts.first().copied().unwrap_or("arg").to_string(),
                            parts.get(1).copied().unwrap_or("string").to_string(),
                            parts.get(2).map(|x| *x == "optional")
                                .unwrap_or(false),
                        ));
                    }
                    self.plugins[idx].manifest.commands.push(PluginCommand {
                        name,
                        description: s(c, "description"),
                        usage: s(c, "usage"),
                        aliases: str_list(c.get("aliases")),
                        permission: c.get("permission")
                            .and_then(|p| p.as_str()).map(str::to_string),
                        params,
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
                // disabled native plugin just becomes active again).
                if matches!(self.plugins[idx].runtime, Runtime::None) {
                    let reg = self.start_runtime(idx)?;
                    self.register_listeners(id, &reg);
                }
            }
            PluginState::Loaded => {}
        }
        self.plugins[idx].state = PluginState::Enabled;
        self.plugins[idx].strikes = 0;
        let _ = self.call_lifecycle(idx, "enable");
        self.fire_after("plugin.enable", json!({"plugin": id}));
        log_line(format!("[plugins] enabled {}", id));
        Ok(())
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
        // Cancel tasks, drop listeners/services (Bukkit semantics).
        for t in self.tasks.iter().filter(|t| t.plugin_id == id) {
            t.cancelled.store(true, Ordering::SeqCst);
        }
        self.tasks.retain(|t| t.plugin_id != id);
        self.listeners.retain(|l| l.plugin_id != id);
        self.services.retain(|_, svc| svc.plugin_id != id);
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
        Ok(())
    }

    /// Reload one plugin (or all when id is None). Native plugins
    /// cannot reload without a restart — reported honestly.
    pub fn reload(&mut self, id: Option<&str>) -> String {
        match id {
            Some(id) => {
                let Some(idx) = self.plugin_index(id) else {
                    // Maybe a newly dropped folder: rescan.
                    self.load_all();
                    return format!("rescanned plugins/ ({} not previously known)", id);
                };
                if self.plugins[idx].manifest.runtime_kind == "native" {
                    return format!(
                        "{} is a native plugin: reload needs a server \
                         restart (library cannot be unloaded)", id);
                }
                let dir = self.plugins[idx].dir.clone();
                let _ = self.disable(id);
                self.plugins.remove(idx);
                match parse_manifest(&dir) {
                    Ok(manifest) => {
                        self.load_one(manifest, dir);
                        match self.enable(id) {
                            Ok(()) => format!("reloaded {}", id),
                            Err(e) => format!("reload {}: {}", id, e),
                        }
                    }
                    Err(e) => format!("reload {}: {}", id, e),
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
                        && m.api == PLUGIN_API_VERSION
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
                self.native_call_void(idx, what);
                Ok(())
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

    fn native_call_json(
        &mut self,
        idx: usize,
        what: &str,
        args: &[&str],
    ) -> Result<Json, String> {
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
        match ptr {
            Some(p) => match self.native_take_string(idx, p) {
                Some(text) => serde_json::from_str(&text)
                    .map_err(|e| format!("native plugin bad JSON: {}", e)),
                None => Ok(json!(null)),
            },
            None => Ok(json!(null)),
        }
    }

    fn native_call_void(&mut self, idx: usize, what: &str) {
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
    }

    fn native_call_task(&mut self, idx: usize, task_id: u64, name: &str) {
        let cname = CString::new(name).unwrap_or_default();
        let _ = self.with_native_context(idx, |native| unsafe {
            if let Some(f) = native.vtable.handle_task {
                f(native.self_ptr, task_id, cname.as_ptr());
            }
        });
    }

    // -- events ------------------------------------------------------------

    fn sorted_listeners(&self, event: &str, phase: &str) -> Vec<Listener> {
        let mut list: Vec<Listener> = self.listeners.iter()
            .filter(|l| {
                l.event == event && l.phase == phase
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
        if !self.enabled {
            return data;
        }
        if data.get("cancelled").is_none() {
            data["cancelled"] = json!(false);
        }
        for listener in self.sorted_listeners(event, "before") {
            let cancelled = data.get("cancelled")
                .and_then(|c| c.as_bool()).unwrap_or(false);
            if cancelled && listener.ignore_cancelled {
                continue;
            }
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            let deadline = self.plugins[idx].manifest.deadline_ms;
            let result = match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => self.rpc_request(
                    idx, "event.before",
                    json!({"event": event, "data": data.clone(),
                           "handler": listener.handler}),
                    deadline),
                Runtime::Native(_) => self.native_call_json(
                    idx, "event",
                    &[event, "before", &data.to_string()]),
                Runtime::None => continue,
            };
            match result {
                Ok(mutated) if mutated.is_object() => {
                    if listener.priority >= 5 {
                        // MONITOR: observe-only.
                        continue;
                    }
                    data = mutated;
                    if data.get("cancelled").is_none() {
                        data["cancelled"] = json!(false);
                    }
                }
                Ok(_) => {}
                Err(e) => self.strike(&listener.plugin_id, &e),
            }
        }
        data
    }

    /// After-event: observe-only, cannot cancel. Subprocess
    /// notifications are fire-and-forget; host calls they make are
    /// serviced by `poll()` on the next tick.
    pub fn fire_after(&mut self, event: &str, data: Json) {
        if !self.enabled {
            return;
        }
        for listener in self.sorted_listeners(event, "after") {
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => {
                    let _ = self.rpc_notify(idx, "event.after",
                        json!({"event": event, "data": data.clone(),
                               "handler": listener.handler}));
                }
                Runtime::Native(_) => {
                    let _ = self.native_call_json(
                        idx, "event",
                        &[event, "after", &data.to_string()]);
                }
                Runtime::None => {}
            }
        }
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
        let deadline = self.plugins[idx].manifest.deadline_ms.max(1000);
        let result = match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => self.rpc_request(
                idx, "command.execute",
                json!({"command": command, "sender": sender,
                       "args": args}),
                deadline)?,
            Runtime::Native(_) => self.native_call_json(
                idx, "command",
                &[command, &sender.to_string(),
                  &Json::Array(args.iter().map(|a| json!(a)).collect())
                      .to_string()])?,
            Runtime::None => return Err("plugin not running".into()),
        };
        if let Some(err) = result.get("error").and_then(|e| e.as_str()) {
            return Err(err.to_string());
        }
        Ok(result.get("message").and_then(|m| m.as_str())
            .unwrap_or("").to_string())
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
            Runtime::Native(_) => self.native_call_task(idx, task_id, name),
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

    /// One host API call from a plugin. World-mutating calls queue an
    /// action for server.rs; reads answer from the snapshot/config/KV.
    pub fn handle_host_call(
        &mut self,
        plugin_id: &str,
        call: &str,
        args: &Json,
    ) -> Result<Json, String> {
        let arg_s = |k: &str| s(args, k);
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
                    self.grants.entry(player).or_default().insert(node);
                } else if let Some(g) = self.grants.get_mut(&player) {
                    g.remove(&node);
                }
                self.save_grants();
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
                          plugin_id]),
                    Runtime::None => Err("provider not running".into()),
                };
                self.service_depth -= 1;
                result
            }
            "events.fire_custom" => {
                let event = arg_s("event");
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
            other => Err(format!("unknown host call {:?}", other)),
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
                             listeners: {}, commands: {}, tasks: {}{}",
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
            other => format!(
                "Unknown /plugins action {:?}. Usage: /plugins \
                 [list|info <id>|enable <id>|disable <id>|reload [id]]",
                other),
        }
    }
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
    fn priority_order() {
        assert!(priority_rank("lowest") < priority_rank("normal"));
        assert!(priority_rank("highest") < priority_rank("monitor"));
    }
}
