//! velors Plugin SDK for Rust — the recommended, type-safe path.
//!
//! A plugin is a `cdylib` exporting `velors_plugin_init` (generated
//! by [`export_plugin!`]). It runs in-process on the tick thread:
//! fastest dispatch, full API — and trusted code: a segfault in a
//! native plugin kills the server, and it cannot be hot-reloaded
//! (restart to unload). See docs/PLUGINS.md.
//!
//! Minimal plugin:
//!
//! ```ignore
//! use velors_plugin_sdk::*;
//!
//! #[derive(Default)]
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     const EVENTS: &'static [EventSpec] = &[
//!         EventSpec::before("player.chat"),
//!         EventSpec::after("player.join"),
//!     ];
//!     const COMMANDS: &'static [CommandSpec] = &[
//!         CommandSpec::new("hello", "Say hello"),
//!     ];
//!     fn on_chat(&mut self, ctx: &mut Context, e: &mut ChatEvent) {
//!         if e.message == "ping" {
//!             ctx.send_message(&e.player, "pong!");
//!         }
//!     }
//!     fn on_command(&mut self, _ctx: &mut Context, cmd: &CommandContext)
//!         -> Result<String, String>
//!     {
//!         Ok(format!("salam {}!", cmd.sender.name))
//!     }
//! }
//! export_plugin!(Hello);
//! ```

use serde_json::{json, Value as Json};
use std::ffi::{c_char, c_void, CStr, CString};

pub use serde_json;
pub use serde_json::Value as JsonValue;

pub const ABI_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Typed event / command surface
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct PlayerRef {
    pub id: i64,
    pub name: String,
    pub op: bool,
    pub gamemode: i32,
    pub dimension: i32,
    pub position: (f64, f64, f64),
}

fn player_from(v: &Json) -> PlayerRef {
    let pos = v.get("position").cloned().unwrap_or_else(|| json!({}));
    PlayerRef {
        id: v.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
        name: v.get("name").and_then(|x| x.as_str())
            .unwrap_or("").to_string(),
        op: v.get("op").and_then(|x| x.as_bool()).unwrap_or(false),
        gamemode: v.get("gamemode").and_then(|x| x.as_i64())
            .unwrap_or(0) as i32,
        dimension: v.get("dimension").and_then(|x| x.as_i64())
            .unwrap_or(0) as i32,
        position: (
            pos.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0),
            pos.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0),
            pos.get("z").and_then(|x| x.as_f64()).unwrap_or(0.0),
        ),
    }
}

#[derive(Clone, Debug)]
pub struct ChatEvent {
    pub player: PlayerRef,
    pub message: String,
    pub cancelled: bool,
}

#[derive(Clone, Debug)]
pub struct JoinEvent {
    pub player: PlayerRef,
    pub join_message: String,
    pub cancelled: bool,
}

#[derive(Clone, Debug)]
pub struct BlockEvent {
    pub player: PlayerRef,
    pub block: String,
    pub dimension: i32,
    pub position: (i32, i32, i32),
    pub drop_items: bool,
    pub cancelled: bool,
}

/// Generic event for everything without a typed struct yet
/// (entity.*, player.death, inventory.click, custom events...).
#[derive(Clone, Debug)]
pub struct GenericEvent {
    pub name: String,
    pub phase: String,
    pub data: Json,
}

impl GenericEvent {
    pub fn cancelled(&self) -> bool {
        self.data.get("cancelled").and_then(|c| c.as_bool())
            .unwrap_or(false)
    }
    pub fn cancel(&mut self) {
        self.data["cancelled"] = json!(true);
    }
    pub fn player(&self) -> PlayerRef {
        player_from(self.data.get("player").unwrap_or(&json!({})))
    }
}

#[derive(Clone, Debug)]
pub struct CommandContext {
    pub name: String,
    pub sender: PlayerRef,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct EventSpec {
    pub event: &'static str,
    pub phase: &'static str,
    pub priority: &'static str,
    pub ignore_cancelled: bool,
}

impl EventSpec {
    pub const fn before(event: &'static str) -> Self {
        EventSpec { event, phase: "before", priority: "normal",
                    ignore_cancelled: false }
    }
    pub const fn after(event: &'static str) -> Self {
        EventSpec { event, phase: "after", priority: "normal",
                    ignore_cancelled: false }
    }
    pub const fn priority(mut self, priority: &'static str) -> Self {
        self.priority = priority;
        self
    }
    pub const fn ignore_cancelled(mut self) -> Self {
        self.ignore_cancelled = true;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub usage: &'static str,
    pub permission: Option<&'static str>,
    pub params: &'static [&'static str],
}

impl CommandSpec {
    pub const fn new(name: &'static str, description: &'static str)
        -> Self
    {
        CommandSpec { name, description, usage: "",
                      permission: None, params: &[] }
    }
    pub const fn permission(mut self, node: &'static str) -> Self {
        self.permission = Some(node);
        self
    }
    pub const fn params(mut self, params: &'static [&'static str])
        -> Self
    {
        self.params = params;
        self
    }
}

/// The plugin trait. Override only what you use; declare the events
/// and commands you handle in `EVENTS`/`COMMANDS` so the server
/// only dispatches those to you (zero cost for everything else).
pub trait Plugin: Default + Send {
    const EVENTS: &'static [EventSpec] = &[];
    const COMMANDS: &'static [CommandSpec] = &[];

    fn on_load(&mut self, _ctx: &mut Context) {}
    fn on_enable(&mut self, _ctx: &mut Context) {}
    fn on_disable(&mut self, _ctx: &mut Context) {}
    fn on_join(&mut self, _ctx: &mut Context, _e: &mut JoinEvent) {}
    fn on_chat(&mut self, _ctx: &mut Context, _e: &mut ChatEvent) {}
    fn on_block_break(&mut self, _ctx: &mut Context, _e: &mut BlockEvent) {}
    fn on_block_place(&mut self, _ctx: &mut Context, _e: &mut BlockEvent) {}
    /// All other events (see EVENTS) land here.
    fn on_event(&mut self, _ctx: &mut Context, _e: &mut GenericEvent) {}
    fn on_command(
        &mut self,
        _ctx: &mut Context,
        _cmd: &CommandContext,
    ) -> Result<String, String> {
        Err("command not implemented".into())
    }
    fn on_task(&mut self, _ctx: &mut Context, _task_id: u64, _name: &str) {}
    fn on_service(
        &mut self,
        _ctx: &mut Context,
        _method: &str,
        _payload: Json,
    ) -> Json {
        json!({"error": "service not implemented"})
    }
}

// ---------------------------------------------------------------------------
// Context: host API
// ---------------------------------------------------------------------------

type HostLogFn = unsafe extern "C" fn(*const c_char, *const c_char);
type HostCallFn =
    unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char;

#[repr(C)]
pub struct HostApi {
    pub abi_version: u32,
    pub log: HostLogFn,
    pub host_call: HostCallFn,
}

/// Dimension-aware world handle. Writes return queued/cancelled host results.
pub struct World<'a> { ctx: &'a Context, pub dimension: i32 }
impl World<'_> {
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> Json { self.ctx.host_call("world.get_block", json!({"x":x,"y":y,"z":z,"dimension":self.dimension})) }
    pub fn set_block(&self, x: i32, y: i32, z: i32, block: &str) -> Json { self.ctx.host_call("world.set_block", json!({"position":{"x":x,"y":y,"z":z},"block":block,"dimension":self.dimension})) }
    pub fn get_spawn(&self) -> Json { self.ctx.host_call("world.get_spawn", json!({"dimension":self.dimension})) }
    pub fn set_spawn(&self, x: f64, y: f64, z: f64) -> Json { self.ctx.host_call("world.set_spawn", json!({"position":{"x":x,"y":y,"z":z},"dimension":self.dimension})) }
    pub fn get_biome(&self, x: i32, z: i32) -> Json { self.ctx.host_call("world.get_biome", json!({"x":x,"z":z,"dimension":self.dimension})) }
}
pub struct Inventory<'a> { ctx: &'a Context, player: &'a PlayerRef }
impl Inventory<'_> {
    pub fn contents(&self) -> Json { self.ctx.host_call("player.inventory", json!({"player":self.player.name})) }
    pub fn set_item(&self, slot: i32, item: &str, count: i32) -> Json { self.ctx.host_call("inventory.set_item", json!({"player":self.player.name,"slot":slot,"item":item,"count":count})) }
    pub fn add_item(&self, item: &str, count: i32) -> Json { self.ctx.host_call("player.give", json!({"player":self.player.name,"item":item,"count":count})) }
    pub fn remove_item(&self, item: &str, count: i32) -> Json { self.ctx.host_call("inventory.remove_item", json!({"player":self.player.name,"item":item,"count":count})) }
    pub fn clear(&self) -> Json { self.ctx.host_call("inventory.clear", json!({"player":self.player.name})) }
}

pub struct Context {
    host: *const HostApi,
}

impl Context {
    fn new(host: *const HostApi) -> Self {
        Context { host }
    }

    pub fn log(&self, level: &str, message: &str) {
        let level = CString::new(level).unwrap_or_default();
        let message = CString::new(message).unwrap_or_default();
        unsafe { ((*self.host).log)(level.as_ptr(), message.as_ptr()) }
    }

    pub fn info(&self, message: &str) {
        self.log("info", message);
    }

    /// Raw host call (docs/PLUGINS.md lists every call).
    pub fn host_call(&self, call: &str, args: Json) -> Json {
        let call = CString::new(call).unwrap_or_default();
        let args = CString::new(args.to_string()).unwrap_or_default();
        let ptr = unsafe {
            ((*self.host).host_call)(call.as_ptr(), args.as_ptr())
        };
        if ptr.is_null() {
            return json!(null);
        }
        // Host-owned buffer, valid until the next host_call: copy now.
        let text = unsafe { CStr::from_ptr(ptr) }
            .to_str().unwrap_or("null").to_string();
        serde_json::from_str(&text).unwrap_or(json!(null))
    }

    pub fn broadcast(&self, message: &str) {
        self.host_call("broadcast", json!({"message": message}));
    }

    pub fn send_message(&self, player: &PlayerRef, message: &str) {
        self.host_call("player.send_message",
                       json!({"player": player.name, "message": message}));
    }

    pub fn send_title(&self, player: &PlayerRef, title: &str,
                      subtitle: &str) {
        self.host_call("player.send_title", json!({
            "player": player.name, "title": title, "subtitle": subtitle}));
    }

    pub fn give(&self, player: &PlayerRef, item: &str, count: i32) {
        self.host_call("player.give", json!({
            "player": player.name, "item": item, "count": count}));
    }

    pub fn teleport(&self, player: &PlayerRef, x: f64, y: f64, z: f64) {
        self.host_call("player.teleport", json!({
            "player": player.name,
            "position": {"x": x, "y": y, "z": z}}));
    }

    pub fn kick(&self, player: &PlayerRef, reason: &str) {
        self.host_call("player.kick",
                       json!({"player": player.name, "reason": reason}));
    }

    pub fn world(&self, dimension: i32) -> World<'_> { World { ctx: self, dimension } }
    pub fn inventory<'a>(&'a self, player: &'a PlayerRef) -> Inventory<'a> { Inventory { ctx: self, player } }
    pub fn get_player(&self, name: &str) -> Json { self.host_call("player.get", json!({"player": name})) }
    pub fn player_health(&self, player: &PlayerRef) -> Json { self.host_call("player.health", json!({"player": player.name})) }
    pub fn set_health(&self, player: &PlayerRef, health: f64) -> Json { self.host_call("player.set_health", json!({"player": player.name, "health": health})) }
    pub fn set_gamemode(&self, player: &PlayerRef, gamemode: i32) -> Json { self.host_call("player.set_gamemode", json!({"player": player.name, "gamemode": gamemode})) }
    pub fn player_food(&self, player: &PlayerRef) -> Json { self.host_call("player.food", json!({"player": player.name})) }
    pub fn set_food(&self, player: &PlayerRef, food: i32) -> Json { self.host_call("player.set_food", json!({"player": player.name, "food": food})) }
    pub fn add_xp(&self, player: &PlayerRef, amount: i32) -> Json { self.host_call("player.add_xp", json!({"player": player.name, "amount": amount})) }
    pub fn event_info(&self, event: &str) -> Json { self.host_call("events.info", json!({"event": event})) }
    pub fn event_counts(&self) -> Json { self.host_call("events.counts", json!({})) }

    pub fn has_permission(&self, player: &PlayerRef, node: &str) -> bool {
        self.host_call("player.has_permission", json!({
            "player": player.name, "node": node, "op": player.op}))
            .get("result").and_then(|r| r.as_bool()).unwrap_or(false)
    }

    pub fn config(&self) -> Json {
        self.host_call("config.get", json!({}))
    }

    pub fn kv_get(&self, key: &str) -> Json {
        self.host_call("kv.get", json!({"key": key}))
            .get("value").cloned().unwrap_or(json!(null))
    }

    pub fn kv_set(&self, key: &str, value: Json) {
        self.host_call("kv.set", json!({"key": key, "value": value}));
    }

    pub fn kv_has(&self, key: &str) -> bool {
        self.host_call("kv.has", json!({"key": key}))
            .get("has").and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn kv_clear(&self) {
        self.host_call("kv.clear", json!({}));
    }

    /// Read a text file from this plugin's data folder.
    pub fn file_read(&self, path: &str) -> Option<String> {
        self.host_call("files.read", json!({"path": path}))
            .get("content").and_then(|v| v.as_str())
            .map(|s| s.to_string())
    }

    pub fn file_write(&self, path: &str, content: &str) {
        self.host_call("files.write",
            json!({"path": path, "content": content}));
    }

    pub fn file_list(&self, path: &str) -> Json {
        self.host_call("files.list", json!({"path": path}))
            .get("entries").cloned().unwrap_or(json!([]))
    }

    pub fn file_exists(&self, path: &str) -> bool {
        self.host_call("files.exists", json!({"path": path}))
            .get("exists").and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn file_delete(&self, path: &str) {
        self.host_call("files.delete", json!({"path": path}));
    }

    pub fn service_exists(&self, name: &str) -> bool {
        self.host_call("services.exists", json!({"name": name}))
            .get("exists").and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn unregister_service(&self, name: &str) {
        self.host_call("services.unregister", json!({"name": name}));
    }

    /// Schedule a named task; delivered to `Plugin::on_task`.
    pub fn run_later(&self, name: &str, delay_ticks: u64) -> u64 {
        self.host_call("scheduler.run_later",
                       json!({"name": name, "delay_ticks": delay_ticks}))
            .get("task_id").and_then(|t| t.as_u64()).unwrap_or(0)
    }

    pub fn run_timer(&self, name: &str, delay_ticks: u64,
                     period_ticks: u64) -> u64 {
        self.host_call("scheduler.run_timer", json!({
            "name": name, "delay_ticks": delay_ticks,
            "period_ticks": period_ticks}))
            .get("task_id").and_then(|t| t.as_u64()).unwrap_or(0)
    }

    pub fn run_async_later(&self, name: &str, delay_ms: u64) -> u64 {
        self.host_call("scheduler.run_async_later",
                       json!({"name": name, "delay_ms": delay_ms}))
            .get("task_id").and_then(|t| t.as_u64()).unwrap_or(0)
    }

    pub fn cancel_task(&self, task_id: u64) {
        self.host_call("scheduler.cancel", json!({"task_id": task_id}));
    }

    // -- UI + plugin AI --------------------------------------
    // Form answers arrive as the `form.response` after-event
    // (declare it in EVENTS, read it in on_event): payload
    // {player, form_id, response, closed}.

    /// Simple (button list) form; returns the form id.
    pub fn send_simple_form(&self, player: &PlayerRef,
                            title: &str, content: &str,
                            buttons: &[&str]) -> u64 {
        self.host_call("player.send_form", json!({
            "player": player.name, "type": "simple",
            "title": title, "content": content,
            "buttons": buttons}))
            .get("form_id").and_then(|f| f.as_u64()).unwrap_or(0)
    }

    /// Modal (two-button) form; returns the form id.
    pub fn send_modal_form(&self, player: &PlayerRef,
                           title: &str, content: &str,
                           button1: &str, button2: &str) -> u64 {
        self.host_call("player.send_form", json!({
            "player": player.name, "type": "modal",
            "title": title, "content": content,
            "button1": button1, "button2": button2}))
            .get("form_id").and_then(|f| f.as_u64()).unwrap_or(0)
    }

    /// Custom form; `elements` is a JSON array of element
    /// objects (label/input/toggle/slider/dropdown/step_slider).
    pub fn send_custom_form(&self, player: &PlayerRef,
                            title: &str, elements: Json) -> u64 {
        self.host_call("player.send_form", json!({
            "player": player.name, "type": "custom",
            "title": title, "elements": elements}))
            .get("form_id").and_then(|f| f.as_u64()).unwrap_or(0)
    }

    /// Per-player sidebar in one call (max 15 lines, diffed
    /// server-side so refreshes never flicker).
    pub fn set_sidebar(&self, player: &PlayerRef, title: &str,
                       lines: &[&str]) {
        self.host_call("ui.sidebar", json!({
            "player": player.name, "title": title,
            "lines": lines}));
    }

    pub fn clear_sidebar(&self, player: &PlayerRef) {
        self.host_call("ui.clear_sidebar",
                       json!({"player": player.name}));
    }

    /// Show/update a boss bar (health 0..1).
    pub fn bossbar(&self, id: &str, title: &str, health: f64,
                   color: &str, overlay: &str) {
        self.host_call("bossbar.show", json!({
            "id": id, "title": title, "health": health,
            "color": color, "overlay": overlay}));
    }

    pub fn hide_bossbar(&self, id: &str) {
        self.host_call("bossbar.hide", json!({"id": id}));
    }

    /// Custom JSON UI screen (resource pack defines it).
    pub fn custom_ui(&self, player: &PlayerRef, screen: &str,
                     data: Json) {
        self.host_call("ui.custom", json!({
            "player": player.name, "screen": screen,
            "data": data}));
    }

    pub fn send_toast(&self, player: &PlayerRef, title: &str,
                      message: &str) {
        self.host_call("player.send_toast", json!({
            "player": player.name, "title": title,
            "message": message}));
    }

    pub fn send_actionbar(&self, player: &PlayerRef,
                          message: &str) {
        self.host_call("player.send_actionbar", json!({
            "player": player.name, "message": message}));
    }

    /// Register a named mob-AI profile from a goal list (goal
    /// names or goal objects; see docs/PLUGINS.md). Data
    /// executed by the server tick loop — no per-tick callback
    /// into the plugin — and it runs even when vanilla mob AI
    /// is disabled server-wide.
    pub fn register_ai(&self, name: &str, goals: Json) -> Json {
        self.host_call("ai.register",
                       json!({"name": name, "goals": goals}))
    }

    /// Register a profile composed from a donor mob
    /// ("zombie") or another profile, adding/removing goals.
    pub fn register_ai_base(&self, name: &str, base: &str,
                            add: Json, remove: Json) -> Json {
        self.host_call("ai.register", json!({
            "name": name, "base": base,
            "add": add, "remove": remove}))
    }

    /// Spawn a mob. `ai`: json!("own") | json!("none") |
    /// json!("vanilla:zombie") | json!("my-profile") | goal
    /// array | json!({"base": "zombie", "add": [...]}).
    pub fn spawn_entity(&self, entity_type: &str,
                        position: (f64, f64, f64), ai: Json) {
        self.host_call("entity.spawn", json!({
            "type": entity_type,
            "position": {"x": position.0, "y": position.1,
                         "z": position.2},
            "ai": ai}));
    }

    /// Change a live mob's AI (same `ai` forms as spawn).
    pub fn set_ai(&self, entity_id: i64, ai: Json) {
        self.host_call("entity.set_ai",
                       json!({"id": entity_id, "ai": ai}));
    }

    pub fn register_service(&self, name: &str, version: &str,
                            priority: i64) {
        self.host_call("services.register", json!({
            "name": name, "version": version, "priority": priority}));
    }

    pub fn call_service(&self, name: &str, method: &str,
                        payload: Json) -> Json {
        self.host_call("services.call", json!({
            "name": name, "method": method, "payload": payload}))
    }
}

// ---------------------------------------------------------------------------
// ABI plumbing (generated by export_plugin!)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct VTable {
    pub abi_version: u32,
    pub on_load: Option<unsafe extern "C" fn(*mut c_void) -> *const c_char>,
    pub on_enable: Option<unsafe extern "C" fn(*mut c_void)>,
    pub on_disable: Option<unsafe extern "C" fn(*mut c_void)>,
    pub handle_event: Option<unsafe extern "C" fn(
        *mut c_void, *const c_char, *const c_char, *const c_char)
        -> *const c_char>,
    pub handle_command: Option<unsafe extern "C" fn(
        *mut c_void, *const c_char, *const c_char, *const c_char)
        -> *const c_char>,
    pub handle_task:
        Option<unsafe extern "C" fn(*mut c_void, u64, *const c_char)>,
    pub handle_service: Option<unsafe extern "C" fn(
        *mut c_void, *const c_char, *const c_char, *const c_char)
        -> *const c_char>,
    pub free_string:
        Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    pub destroy: Option<unsafe extern "C" fn(*mut c_void)>,
}

pub struct PluginBox<P: Plugin> {
    pub plugin: P,
    pub host: *const HostApi,
}

fn cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("").to_string()
}

fn into_cstring(text: String) -> *const c_char {
    CString::new(text).map(|c| c.into_raw() as *const c_char)
        .unwrap_or(std::ptr::null())
}

pub unsafe extern "C" fn abi_on_load<P: Plugin>(self_ptr: *mut c_void)
    -> *const c_char
{
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let _ = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| boxed.plugin.on_load(&mut ctx)));
    let listeners: Vec<Json> = P::EVENTS.iter().map(|e| json!({
        "event": e.event, "phase": e.phase, "priority": e.priority,
        "ignore_cancelled": e.ignore_cancelled,
    })).collect();
    let commands: Vec<Json> = P::COMMANDS.iter().map(|c| json!({
        "name": c.name, "description": c.description, "usage": c.usage,
        "permission": c.permission, "params": c.params,
    })).collect();
    into_cstring(json!({
        "listeners": listeners, "commands": commands}).to_string())
}

pub unsafe extern "C" fn abi_on_enable<P: Plugin>(self_ptr: *mut c_void) {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let _ = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| boxed.plugin.on_enable(&mut ctx)));
}

pub unsafe extern "C" fn abi_on_disable<P: Plugin>(self_ptr: *mut c_void) {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let _ = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| boxed.plugin.on_disable(&mut ctx)));
}

pub unsafe extern "C" fn abi_handle_event<P: Plugin>(
    self_ptr: *mut c_void,
    event: *const c_char,
    phase: *const c_char,
    payload: *const c_char,
) -> *const c_char {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let event = cstr(event);
    let phase = cstr(phase);
    let mut data: Json = serde_json::from_str(&cstr(payload))
        .unwrap_or_else(|_| json!({}));
    let plugin = &mut boxed.plugin;
    let result = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| {
            match event.as_str() {
                "player.chat" => {
                    let mut e = ChatEvent {
                        player: player_from(
                            data.get("player").unwrap_or(&json!({}))),
                        message: data.get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("").to_string(),
                        cancelled: data.get("cancelled")
                            .and_then(|c| c.as_bool()).unwrap_or(false),
                    };
                    plugin.on_chat(&mut ctx, &mut e);
                    data["message"] = json!(e.message);
                    data["cancelled"] = json!(e.cancelled);
                }
                "player.join" => {
                    let mut e = JoinEvent {
                        player: player_from(
                            data.get("player").unwrap_or(&json!({}))),
                        join_message: data.get("join_message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("").to_string(),
                        cancelled: data.get("cancelled")
                            .and_then(|c| c.as_bool()).unwrap_or(false),
                    };
                    plugin.on_join(&mut ctx, &mut e);
                    data["join_message"] = json!(e.join_message);
                    data["cancelled"] = json!(e.cancelled);
                }
                "block.break" | "block.place" => {
                    let pos = data.get("position")
                        .cloned().unwrap_or_else(|| json!({}));
                    let mut e = BlockEvent {
                        player: player_from(
                            data.get("player").unwrap_or(&json!({}))),
                        block: data.get("block")
                            .and_then(|b| b.as_str())
                            .unwrap_or("").to_string(),
                        dimension: data.get("dimension")
                            .and_then(|d| d.as_i64()).unwrap_or(0) as i32,
                        position: (
                            pos.get("x").and_then(|v| v.as_i64())
                                .unwrap_or(0) as i32,
                            pos.get("y").and_then(|v| v.as_i64())
                                .unwrap_or(0) as i32,
                            pos.get("z").and_then(|v| v.as_i64())
                                .unwrap_or(0) as i32,
                        ),
                        drop_items: data.get("drop_items")
                            .and_then(|d| d.as_bool()).unwrap_or(true),
                        cancelled: data.get("cancelled")
                            .and_then(|c| c.as_bool()).unwrap_or(false),
                    };
                    if event == "block.break" {
                        plugin.on_block_break(&mut ctx, &mut e);
                    } else {
                        plugin.on_block_place(&mut ctx, &mut e);
                    }
                    data["cancelled"] = json!(e.cancelled);
                    data["drop_items"] = json!(e.drop_items);
                }
                _ => {
                    let mut e = GenericEvent {
                        name: event.clone(), phase: phase.clone(),
                        data: data.clone(),
                    };
                    plugin.on_event(&mut ctx, &mut e);
                    data = e.data;
                }
            }
        }));
    if result.is_err() {
        ctx.log("error", "plugin handler panicked (caught at ABI boundary)");
    }
    into_cstring(data.to_string())
}

pub unsafe extern "C" fn abi_handle_command<P: Plugin>(
    self_ptr: *mut c_void,
    name: *const c_char,
    sender: *const c_char,
    args: *const c_char,
) -> *const c_char {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let sender_json: Json = serde_json::from_str(&cstr(sender))
        .unwrap_or_else(|_| json!({}));
    let args_json: Json = serde_json::from_str(&cstr(args))
        .unwrap_or_else(|_| json!([]));
    let cmd = CommandContext {
        name: cstr(name),
        sender: player_from(&sender_json),
        args: args_json.as_array().map(|a| {
            a.iter().filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        }).unwrap_or_default(),
    };
    let plugin = &mut boxed.plugin;
    let result = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| plugin.on_command(&mut ctx, &cmd)));
    let out = match result {
        Ok(Ok(message)) => json!({"message": message}),
        Ok(Err(e)) => json!({"error": e}),
        Err(_) => json!({"error": "plugin command panicked"}),
    };
    into_cstring(out.to_string())
}

pub unsafe extern "C" fn abi_handle_task<P: Plugin>(
    self_ptr: *mut c_void,
    task_id: u64,
    name: *const c_char,
) {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let name = cstr(name);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        boxed.plugin.on_task(&mut ctx, task_id, &name)
    }));
}

pub unsafe extern "C" fn abi_handle_service<P: Plugin>(
    self_ptr: *mut c_void,
    method: *const c_char,
    payload: *const c_char,
    _caller: *const c_char,
) -> *const c_char {
    let boxed = &mut *(self_ptr as *mut PluginBox<P>);
    let mut ctx = Context::new(boxed.host);
    let method = cstr(method);
    let payload: Json = serde_json::from_str(&cstr(payload))
        .unwrap_or(json!(null));
    let plugin = &mut boxed.plugin;
    let result = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| {
            plugin.on_service(&mut ctx, &method, payload)
        }));
    into_cstring(result.unwrap_or_else(|_| {
        json!({"error": "plugin service panicked"})
    }).to_string())
}

pub unsafe extern "C" fn abi_free_string(_self_ptr: *mut c_void, ptr: *const c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr as *mut c_char));
    }
}

pub unsafe extern "C" fn abi_destroy<P: Plugin>(self_ptr: *mut c_void) {
    if !self_ptr.is_null() {
        drop(Box::from_raw(self_ptr as *mut PluginBox<P>));
    }
}

pub unsafe extern "C" fn abi_init<P: Plugin>(
    host: *const HostApi,
    out_vtable: *mut VTable,
    out_self: *mut *mut c_void,
) -> i32 {
    if host.is_null() || out_vtable.is_null() || out_self.is_null() {
        return 1;
    }
    if (*host).abi_version != ABI_VERSION {
        return 2;
    }
    *out_vtable = VTable {
        abi_version: ABI_VERSION,
        on_load: Some(abi_on_load::<P>),
        on_enable: Some(abi_on_enable::<P>),
        on_disable: Some(abi_on_disable::<P>),
        handle_event: Some(abi_handle_event::<P>),
        handle_command: Some(abi_handle_command::<P>),
        handle_task: Some(abi_handle_task::<P>),
        handle_service: Some(abi_handle_service::<P>),
        free_string: Some(abi_free_string),
        destroy: Some(abi_destroy::<P>),
    };
    *out_self = Box::into_raw(Box::new(PluginBox {
        plugin: P::default(),
        host,
    })) as *mut c_void;
    0
}

/// Generate the `velors_plugin_init` export for a plugin type.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        #[no_mangle]
        pub unsafe extern "C" fn velors_plugin_init(
            host: *const $crate::HostApi,
            out_vtable: *mut $crate::VTable,
            out_self: *mut *mut std::ffi::c_void,
        ) -> i32 {
            $crate::abi_init::<$plugin>(host, out_vtable, out_self)
        }
    };
}

#[cfg(test)]
mod easy_api_tests {
    use super::*;
    use std::sync::Mutex;
    static CALLS: Mutex<Vec<(String, Json)>> = Mutex::new(Vec::new());
    unsafe extern "C" fn log(_: *const c_char, _: *const c_char) {}
    unsafe extern "C" fn call(name: *const c_char, args: *const c_char) -> *const c_char {
        let name = CStr::from_ptr(name).to_str().unwrap().to_string();
        let args = serde_json::from_str(CStr::from_ptr(args).to_str().unwrap()).unwrap();
        CALLS.lock().unwrap().push((name,args));
        b"{\"queued\":false,\"cancelled\":true}\0".as_ptr().cast()
    }
    #[test]
    fn easy_api_preserves_host_result_and_arguments() {
        let host=HostApi{abi_version:ABI_VERSION,log,host_call:call};
        let ctx=Context::new(&host);
        let p=PlayerRef{name:"Steve".into(),dimension:2,..Default::default()};
        ctx.world(p.dimension).get_block(1,64,3);
        assert_eq!(ctx.world(0).set_spawn(1.0,64.0,2.0)["cancelled"],true);
        ctx.inventory(&p).set_item(4,"minecraft:bread",3);
        ctx.set_health(&p,18.0);
        let calls=CALLS.lock().unwrap();
        assert_eq!(calls[0],("world.get_block".into(),json!({"x":1,"y":64,"z":3,"dimension":2})));
        assert_eq!(calls[1].0,"world.set_spawn");
        assert_eq!(calls[2],("inventory.set_item".into(),json!({"player":"Steve","slot":4,"item":"minecraft:bread","count":3})));
        assert_eq!(calls[3].0,"player.set_health");
    }
}
