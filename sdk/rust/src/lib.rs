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
use std::cell::RefCell;
use std::collections::HashMap;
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

/// Decoded answer to a plugin form (form.response after-event).
/// `button` is set for simple/modal answers, `values` for custom
/// answers, both None when the player dismissed the form (closed).
#[derive(Clone, Debug)]
pub struct FormResponseEvent {
    pub player: PlayerRef,
    pub form_id: u64,
    pub closed: bool,
    pub button: Option<i64>,
    pub values: Option<Vec<Json>>,
    pub raw: Json,
}

impl FormResponseEvent {
    pub fn has_answer(&self) -> bool {
        !self.closed
    }
}

// One-shot form answer callbacks keyed by form_id. Native plugins run
// in-process on the tick thread, so a thread-local registry is safe; the
// callback is taken out of the map before it runs, so it can send a new
// form (or otherwise re-enter the SDK) without reentrant borrows.
thread_local! {
    static FORM_CALLBACKS: RefCell<HashMap<
        u64,
        Box<dyn FnMut(&mut Context, &mut FormResponseEvent) + Send>,
    >> = RefCell::new(HashMap::new());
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
    /// Form answer (form.response). Called when no one-shot callback was
    /// registered via Context::send_form_with_callback for the form id.
    fn on_form_response(
        &mut self,
        _ctx: &mut Context,
        _e: &mut FormResponseEvent,
    ) {
    }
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

    pub fn has_permission(&self, player: &PlayerRef, node: &str) -> bool {
        self.host_call("player.has_permission", json!({
            "player": player.name, "node": node, "op": player.op}))
            .get("result").and_then(|r| r.as_bool()).unwrap_or(false)
    }

    /// Send a form to a player (type/title/content/buttons/elements...).
    /// Returns the form_id, or 0 when the host refused the send.
    pub fn send_form(&self, player: &PlayerRef, form: Json) -> u64 {
        let mut args = form;
        if !args.is_object() {
            args = json!({});
        }
        args["player"] = json!(player.name);
        self.host_call("player.send_form", args)
            .get("form_id").and_then(|f| f.as_u64()).unwrap_or(0)
    }

    /// send_form plus a one-shot answer callback: the answer arrives
    /// exactly once on `cb` as a FormResponseEvent (closed=true when the
    /// player dismissed it). The server only delivers form answers to
    /// plugins that registered a form.response listener, so the SDK
    /// always registers one for you (see the events registration).
    pub fn send_form_with_callback<F>(
        &self,
        player: &PlayerRef,
        form: Json,
        cb: F,
    ) -> u64
    where
        F: FnMut(&mut Context, &mut FormResponseEvent) + Send + 'static,
    {
        let form_id = self.send_form(player, form);
        if form_id != 0 {
            FORM_CALLBACKS.with(|m| {
                m.borrow_mut().insert(form_id, Box::new(cb));
            });
        }
        form_id
    }

    /// Drop a pending form callback (the answer then goes to
    /// Plugin::on_form_response instead).
    pub fn cancel_form_callback(&self, form_id: u64) {
        FORM_CALLBACKS.with(|m| {
            m.borrow_mut().remove(&form_id);
        });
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

/// Pop the one-shot callback for a form_id and run it; returns false
/// when none was registered (Plugin::on_form_response should run instead).
fn take_form_callback(
    form_id: u64,
    ctx: &mut Context,
    e: &mut FormResponseEvent,
) -> bool {
    let cb = FORM_CALLBACKS.with(|m| m.borrow_mut().remove(&form_id));
    match cb {
        Some(mut cb) => {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| cb(ctx, e)));
            if result.is_err() {
                ctx.log("error",
                    "form callback panicked (caught at ABI boundary)");
            }
            true
        }
        None => false,
    }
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
    let listeners: Vec<Json> = {
        let mut listeners: Vec<Json> = P::EVENTS.iter().map(|e| json!({
            "event": e.event, "phase": e.phase, "priority": e.priority,
            "ignore_cancelled": e.ignore_cancelled,
        })).collect();
        // The server only delivers a form answer to plugins that
        // registered a form.response listener, so the one-shot callback
        // registry always needs this subscription (deduped when the
        // plugin declared it itself).
        if !P::EVENTS.iter()
            .any(|e| e.event == "form.response" && e.phase == "after")
        {
            listeners.push(json!({
                "event": "form.response", "phase": "after",
                "priority": "normal", "ignore_cancelled": false,
            }));
        }
        listeners
    };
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
                _ if event == "form.response" => {
                    let raw = data.get("response")
                        .cloned().unwrap_or(json!(null));
                    let mut e = FormResponseEvent {
                        player: player_from(
                            data.get("player").unwrap_or(&json!({}))),
                        form_id: data.get("form_id")
                            .and_then(|f| f.as_u64()).unwrap_or(0),
                        closed: data.get("closed")
                            .and_then(|c| c.as_bool()).unwrap_or(false),
                        button: raw.as_i64(),
                        values: raw.as_array().cloned(),
                        raw: raw.clone(),
                    };
                    if take_form_callback(e.form_id, &mut ctx, &mut e) {
                        return; // answered through the one-shot callback
                    }
                    plugin.on_form_response(&mut ctx, &mut e);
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
