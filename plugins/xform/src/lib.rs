use velors_plugin_sdk::export_plugin;
use velors_plugin_sdk::*;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;

const STATE_KEY: &str = "form_state";
const MAX_FORMS: usize = 256;
const MAX_ID_LEN: usize = 64;
const MAX_TITLE: usize = 64;
const MAX_CONTENT: usize = 512;
const MAX_BUTTONS: usize = 16;
const MAX_BUTTON_TEXT: usize = 32;
const MAX_IMAGE: usize = 64;
const MAX_CALLBACK: usize = 64;
const MAX_OWNER: usize = 32;
const MAX_ELEMENTS: usize = 16;
const MAX_ELEMENT_TEXT: usize = 64;
const MAX_OPTIONS: usize = 32;
const MAX_OPTION_LEN: usize = 32;
const MAX_PENDING: usize = 128;

#[derive(Clone)]
struct Pending {
    player: String,
    owner: String,
    form_id: String,
    callbacks: Vec<String>,
    buttons: Vec<String>,
    kind: String,
}

#[derive(Default)]
struct XFormAPI {
    pending: RefCell<HashMap<u64, Pending>>,
}

impl XFormAPI {
    fn load_state(&self, ctx: &Context) -> Value {
        let s = ctx.kv_get(STATE_KEY);
        if s.get("forms").and_then(Value::as_object).is_some() {
            s
        } else {
            json!({"forms": {}})
        }
    }

    fn save_state(&self, ctx: &Context, s: Value) {
        ctx.kv_set(STATE_KEY, s);
    }

    fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= MAX_ID_LEN
            && id.chars().all(|c| {
                c.is_ascii_alphanumeric() || "_-:.".contains(c)
            })
    }

    fn valid_owner(o: &str) -> bool {
        !o.is_empty()
            && o.len() <= MAX_OWNER
            && o.chars().all(|c| {
                c.is_ascii_alphanumeric() || "_-".contains(c)
            })
    }

    fn text_ok(s: &str, max: usize) -> bool {
        !s.is_empty() && s.len() <= max && !s.chars().any(|c| c.is_control())
    }

    fn parse_buttons(raw: &Value) -> Result<Vec<Value>, String> {
        let arr = raw.as_array().ok_or("buttons must be array")?;
        if arr.is_empty() {
            return Err("buttons empty".into());
        }
        if arr.len() > MAX_BUTTONS {
            return Err(format!("max {} buttons", MAX_BUTTONS));
        }
        let mut out = Vec::with_capacity(arr.len());
        for (i, b) in arr.iter().enumerate() {
            let text = b
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("button[{}] needs text", i))?;
            if !Self::text_ok(text, MAX_BUTTON_TEXT) {
                return Err(format!("button[{}] bad text", i));
            }
            let image = b.get("image").and_then(Value::as_str).unwrap_or("");
            if image.len() > MAX_IMAGE {
                return Err(format!("button[{}] image too long", i));
            }
            let cb = b.get("callback").and_then(Value::as_str).unwrap_or("");
            if cb.len() > MAX_CALLBACK {
                return Err(format!("button[{}] callback too long", i));
            }
            let mut obj = Map::new();
            obj.insert("text".into(), json!(text));
            if !image.is_empty() {
                obj.insert("image".into(), json!(image));
            }
            if !cb.is_empty() {
                obj.insert("callback".into(), json!(cb));
            }
            out.push(Value::Object(obj));
        }
        Ok(out)
    }

    fn parse_elements(raw: &Value) -> Result<Vec<Value>, String> {
        let arr = raw.as_array().ok_or("elements must be array")?;
        if arr.is_empty() {
            return Err("elements empty".into());
        }
        if arr.len() > MAX_ELEMENTS {
            return Err(format!("max {} elements", MAX_ELEMENTS));
        }
        let mut out = Vec::with_capacity(arr.len());
        for (i, e) in arr.iter().enumerate() {
            let kind = e
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("element[{}] needs type", i))?;
            let text = e.get("text").and_then(Value::as_str).unwrap_or("");
            if !Self::text_ok(text, MAX_ELEMENT_TEXT) {
                return Err(format!("element[{}] bad text", i));
            }
            match kind {
                "label" => {
                    out.push(json!({"type": "label", "text": text}));
                }
                "input" => {
                    let p = e
                        .get("placeholder")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if p.len() > MAX_ELEMENT_TEXT {
                        return Err(format!("element[{}] placeholder too long", i));
                    }
                    let d = e.get("default").and_then(Value::as_str).unwrap_or("");
                    if d.len() > MAX_CONTENT {
                        return Err(format!("element[{}] default too long", i));
                    }
                    out.push(json!({
                        "type": "input",
                        "text": text,
                        "placeholder": p,
                        "default": d
                    }));
                }
                "toggle" => {
                    let d = e.get("default").and_then(Value::as_bool).unwrap_or(false);
                    out.push(json!({"type": "toggle", "text": text, "default": d}));
                }
                "slider" => {
                    let min = e.get("min").and_then(Value::as_f64).ok_or("slider min")?;
                    let max = e.get("max").and_then(Value::as_f64).ok_or("slider max")?;
                    if !min.is_finite() || !max.is_finite() || max <= min {
                        return Err(format!("element[{}] bad slider range", i));
                    }
                    let step = e.get("step").and_then(Value::as_f64).unwrap_or(1.0);
                    if !step.is_finite() || step <= 0.0 {
                        return Err(format!("element[{}] bad step", i));
                    }
                    let d = e.get("default").and_then(Value::as_f64).unwrap_or(min);
                    if !d.is_finite() || d < min || d > max {
                        return Err(format!("element[{}] default out of range", i));
                    }
                    out.push(json!({
                        "type": "slider",
                        "text": text,
                        "min": min,
                        "max": max,
                        "step": step,
                        "default": d
                    }));
                }
                "dropdown" => {
                    let opts = e
                        .get("options")
                        .and_then(Value::as_array)
                        .ok_or_else(|| format!("element[{}] needs options", i))?;
                    if opts.is_empty() || opts.len() > MAX_OPTIONS {
                        return Err(format!("element[{}] options 1..{}", i, MAX_OPTIONS));
                    }
                    let mut list = Vec::with_capacity(opts.len());
                    for o in opts {
                        let s = o
                            .as_str()
                            .ok_or_else(|| format!("element[{}] option must be string", i))?;
                        if !Self::text_ok(s, MAX_OPTION_LEN) {
                            return Err(format!("element[{}] bad option", i));
                        }
                        list.push(json!(s));
                    }
                    let d = e.get("default").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if d >= list.len() {
                        return Err(format!("element[{}] default out of range", i));
                    }
                    out.push(json!({
                        "type": "dropdown",
                        "text": text,
                        "options": list,
                        "default": d
                    }));
                }
                other => return Err(format!("element[{}] unknown type '{}'", i, other)),
            }
        }
        Ok(out)
    }

    fn parse_spec(kind: &str, raw: &Value) -> Result<Value, String> {
        match kind {
            "simple" => {
                let title = raw.get("title").and_then(Value::as_str).ok_or("title")?;
                if !Self::text_ok(title, MAX_TITLE) {
                    return Err("bad title".into());
                }
                let content = raw.get("content").and_then(Value::as_str).unwrap_or("");
                if content.len() > MAX_CONTENT {
                    return Err("content too long".into());
                }
                let buttons = Self::parse_buttons(
                    raw.get("buttons").ok_or("buttons required")?,
                )?;
                Ok(json!({
                    "title": title,
                    "content": content,
                    "buttons": buttons
                }))
            }
            "modal" => {
                let title = raw.get("title").and_then(Value::as_str).ok_or("title")?;
                if !Self::text_ok(title, MAX_TITLE) {
                    return Err("bad title".into());
                }
                let content = raw.get("content").and_then(Value::as_str).unwrap_or("");
                if content.len() > MAX_CONTENT {
                    return Err("content too long".into());
                }
                let b1 = raw.get("button1").and_then(Value::as_str).unwrap_or("Yes");
                let b2 = raw.get("button2").and_then(Value::as_str).unwrap_or("No");
                if !Self::text_ok(b1, MAX_BUTTON_TEXT) || !Self::text_ok(b2, MAX_BUTTON_TEXT) {
                    return Err("bad button text".into());
                }
                Ok(json!({
                    "title": title,
                    "content": content,
                    "button1": b1,
                    "button2": b2
                }))
            }
            "custom" => {
                let title = raw.get("title").and_then(Value::as_str).ok_or("title")?;
                if !Self::text_ok(title, MAX_TITLE) {
                    return Err("bad title".into());
                }
                let elements = Self::parse_elements(
                    raw.get("elements").ok_or("elements required")?,
                )?;
                Ok(json!({
                    "title": title,
                    "elements": elements
                }))
            }
            other => Err(format!("unknown kind '{}'", other)),
        }
    }

    fn parse_callbacks(kind: &str, spec: &Value, raw: Option<&Value>) -> Vec<String> {
        let mut cbs = Vec::new();
        match kind {
            "simple" => {
                if let Some(arr) = spec.get("buttons").and_then(Value::as_array) {
                    for b in arr {
                        cbs.push(
                            b.get("callback")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        );
                    }
                }
            }
            "modal" => {
                let c1 = raw
                    .and_then(|v| v.get("callback1"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let c2 = raw
                    .and_then(|v| v.get("callback2"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                cbs.push(c1);
                cbs.push(c2);
            }
            "custom" => {
                let c = raw
                    .and_then(|v| v.get("callback"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                cbs.push(c);
            }
            _ => {}
        }
        cbs
    }

    fn register(&self, ctx: &Context, p: &Value) -> Result<Value, String> {
        let id = p.get("id").and_then(Value::as_str).ok_or("id required")?;
        if !Self::valid_id(id) {
            return Err(format!("bad id (max {} chars [a-zA-Z0-9_:-.])", MAX_ID_LEN));
        }
        let owner = p.get("owner").and_then(Value::as_str).ok_or("owner required")?;
        if !Self::valid_owner(owner) {
            return Err("bad owner".into());
        }
        let kind = p.get("kind").and_then(Value::as_str).unwrap_or("simple");
        let raw_spec = p.get("form").ok_or("form required")?;
        let spec = Self::parse_spec(kind, raw_spec)?;
        let cbs = Self::parse_callbacks(kind, &spec, Some(raw_spec));

        let mut state = self.load_state(ctx);
        let count = state["forms"].as_object().map(|m| m.len()).unwrap_or(0);
        let exists = state["forms"].get(id).is_some();
        if !exists && count >= MAX_FORMS {
            return Err(format!("form limit {} reached", MAX_FORMS));
        }

        let record = json!({
            "id": id,
            "owner": owner,
            "kind": kind,
            "spec": spec,
            "callbacks": cbs
        });
        if !state["forms"].is_object() {
            state["forms"] = Value::Object(Map::new());
        }
        state["forms"][id] = record;
        self.save_state(ctx, state);
        Ok(json!({"ok": true, "id": id}))
    }

    fn get(&self, ctx: &Context, id: &str) -> Result<Value, String> {
        let s = self.load_state(ctx);
        s["forms"].get(id).cloned().ok_or_else(|| format!("form '{}' not found", id))
    }

    fn delete(&self, ctx: &Context, id: &str, requester: Option<&str>) -> Result<(), String> {
        let mut state = self.load_state(ctx);
        let existing = state["forms"]
            .get(id)
            .cloned()
            .ok_or_else(|| format!("form '{}' not found", id))?;
        if let Some(req) = requester {
            let owner = existing.get("owner").and_then(Value::as_str).unwrap_or("");
            if owner != req {
                return Err(format!("owned by '{}'", owner));
            }
        }
        state["forms"].as_object_mut().unwrap().remove(id);
        self.save_state(ctx, state);
        Ok(())
    }

    fn list(&self, ctx: &Context, owner: Option<&str>) -> Value {
        let s = self.load_state(ctx);
        let forms = match s["forms"].as_object() {
            Some(f) => f,
            None => return json!({"ok": true, "forms": []}),
        };
        let items: Vec<Value> = forms
            .iter()
            .filter(|(_, f)| match owner {
                Some(o) => f.get("owner").and_then(Value::as_str) == Some(o),
                None => true,
            })
            .map(|(id, f)| {
                json!({
                    "id": id,
                    "kind": f.get("kind").and_then(Value::as_str).unwrap_or("simple"),
                    "owner": f.get("owner").and_then(Value::as_str).unwrap_or("?"),
                    "title": f
                        .get("spec")
                        .and_then(|v| v.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                })
            })
            .collect();
        json!({"ok": true, "forms": items})
    }

    fn open(&self, ctx: &Context, id: &str, player: &PlayerRef) -> Result<Value, String> {
        let rec = self.get(ctx, id)?;
        let kind = rec.get("kind").and_then(Value::as_str).unwrap_or("simple");
        let owner = rec.get("owner").and_then(Value::as_str).unwrap_or("").to_string();
        let spec = rec.get("spec").cloned().unwrap_or(Value::Null);
        let cbs: Vec<String> = rec
            .get("callbacks")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|v| v.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();

        let form_id = match kind {
            "simple" => {
                let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
                let content = spec.get("content").and_then(Value::as_str).unwrap_or("");
                let buttons: Vec<String> = spec
                    .get("buttons")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|b| b.get("text").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let refs: Vec<&str> = buttons.iter().map(String::as_str).collect();
                ctx.send_simple_form(player, title, content, &refs)
            }
            "modal" => {
                let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
                let content = spec.get("content").and_then(Value::as_str).unwrap_or("");
                let b1 = spec.get("button1").and_then(Value::as_str).unwrap_or("Yes");
                let b2 = spec.get("button2").and_then(Value::as_str).unwrap_or("No");
                ctx.send_modal_form(player, title, content, b1, b2)
            }
            "custom" => {
                let title = spec.get("title").and_then(Value::as_str).unwrap_or("");
                let elements = spec.get("elements").cloned().unwrap_or(json!([]));
                ctx.send_custom_form(player, title, elements)
            }
            _ => return Err("unknown kind".into()),
        };

        if form_id == 0 {
            return Err("server refused the form".into());
        }

        let mut pending = self.pending.borrow_mut();
        if pending.len() >= MAX_PENDING {
            return Err(format!("too many pending forms ({})", MAX_PENDING));
        }
        pending.insert(
            form_id,
            Pending {
                player: player.name.clone(),
                owner,
                form_id: id.to_string(),
                callbacks: cbs,
                buttons: Vec::new(),
                kind: kind.to_string(),
            },
        );

        Ok(json!({"ok": true, "form_id": form_id}))
    }

    fn dispatch_response(
        &self,
        ctx: &mut Context,
        player: &str,
        form_id: u64,
        response: Value,
        closed: bool,
    ) {
        let entry = self.pending.borrow_mut().remove(&form_id);
        let Some(p) = entry else { return };
        if !p.player.eq_ignore_ascii_case(player) {
            return;
        }

        let callback = match p.kind.as_str() {
            "simple" => response
                .as_u64()
                .and_then(|i| p.callbacks.get(i as usize).cloned())
                .unwrap_or_default(),
            "modal" => {
                if response.as_bool() == Some(true) {
                    p.callbacks.get(0).cloned().unwrap_or_default()
                } else {
                    p.callbacks.get(1).cloned().unwrap_or_default()
                }
            }
            "custom" => p.callbacks.get(0).cloned().unwrap_or_default(),
            _ => String::new(),
        };

        let payload = json!({
            "form_id": p.form_id,
            "callback": callback,
            "response": response,
            "closed": closed,
            "player": player
        });

        ctx.call_service(&p.owner, "form_response", payload);
    }
}

impl Plugin for XFormAPI {
    const EVENTS: &'static [EventSpec] = &[
        EventSpec::after("form.response").priority("monitor"),
    ];

    const COMMANDS: &'static [CommandSpec] = &[
        CommandSpec::new("form", "Open a form")
            .params(&["id:string"]),
        CommandSpec::new("forms", "List all forms"),
        CommandSpec::new("formdelete", "Delete a form")
            .permission("xform.admin")
            .params(&["id:string"]),
        CommandSpec::new("formtest", "Test all form kinds"),
    ];

    fn on_enable(&mut self, ctx: &mut Context) {
        ctx.info("XFormAPI enabled.");
        ctx.register_service("xform", "0.1.0", 100);
        ctx.info("XFormAPI service registered as 'xform'");
    }

    fn on_event(&mut self, ctx: &mut Context, e: &mut GenericEvent) {
        if e.name != "form.response" {
            return;
        }
        let player = e.data.get("player").and_then(Value::as_str).unwrap_or("");
        let form_id = e.data.get("form_id").and_then(Value::as_u64).unwrap_or(0);
        let response = e.data.get("response").cloned().unwrap_or(Value::Null);
        let closed = e.data.get("closed").and_then(Value::as_bool).unwrap_or(false);
        if form_id == 0 {
            return;
        }
        self.dispatch_response(ctx, player, form_id, response, closed);
    }

    fn on_command(
        &mut self,
        ctx: &mut Context,
        cmd: &CommandContext,
    ) -> Result<String, String> {
        match cmd.name.as_str() {
            "form" => {
                let id = cmd.args.get(0).ok_or("Usage: /form <id>")?;
                let player = cmd.sender.clone();
                if player.name == "CONSOLE" {
                    return Err("in-game only".into());
                }
                let r = self.open(ctx, id, &player)?;
                Ok(format!("Form opened (id={})", r.get("form_id").and_then(Value::as_u64).unwrap_or(0)))
            }
            "forms" => {
                let l = self.list(ctx, None);
                let arr = l.get("forms").and_then(Value::as_array).cloned().unwrap_or_default();
                if arr.is_empty() {
                    return Ok("No forms registered.".into());
                }
                let lines: Vec<String> = arr
                    .iter()
                    .map(|f| {
                        format!(
                            "{} ({}): {}",
                            f.get("id").and_then(Value::as_str).unwrap_or("?"),
                            f.get("owner").and_then(Value::as_str).unwrap_or("?"),
                            f.get("title").and_then(Value::as_str).unwrap_or("?")
                        )
                    })
                    .collect();
                Ok(format!("Forms: {}", lines.join(" | ")))
            }
            "formdelete" => {
                let id = cmd.args.get(0).ok_or("Usage: /formdelete <id>")?;
                self.delete(ctx, id, None)?;
                Ok(format!("Deleted '{}'.", id))
            }
            "formtest" => {
                let player = cmd.sender.clone();
                if player.name == "CONSOLE" {
                    return Err("in-game only".into());
                }
                ctx.send_simple_form(
                    &player,
                    "Test SimpleForm",
                    "Click any button:",
                    &["Button 1", "Button 2", "Button 3"],
                );
                ctx.send_modal_form(
                    &player,
                    "Test ModalForm",
                    "Do you like XFormAPI?",
                    "Yes",
                    "No",
                );
                let elements = json!([
                    {"type": "label", "text": "Custom form test"},
                    {"type": "input", "text": "Your name", "placeholder": "type...", "default": ""},
                    {"type": "toggle", "text": "Enable feature?", "default": false},
                    {"type": "slider", "text": "Level", "min": 1, "max": 10, "step": 1, "default": 5},
                    {"type": "dropdown", "text": "Color", "options": ["Red", "Green", "Blue"], "default": 0}
                ]);
                ctx.send_custom_form(&player, "Test CustomForm", elements);
                Ok("Sent 3 test forms.".into())
            }
            _ => Err("unknown command".into()),
        }
    }

    fn on_service(
        &mut self,
        ctx: &mut Context,
        method: &str,
        payload: Value,
    ) -> Value {
        match method {
            "register" => match self.register(ctx, &payload) {
                Ok(r) => r,
                Err(e) => json!({"ok": false, "error": e}),
            },
            "get" => {
                let Some(id) = payload.get("id").and_then(Value::as_str) else {
                    return json!({"ok": false, "error": "id required"});
                };
                match self.get(ctx, id) {
                    Ok(f) => json!({
                        "ok": true,
                        "kind": f.get("kind").cloned().unwrap_or(json!("simple")),
                        "owner": f.get("owner").cloned().unwrap_or(Value::Null),
                        "spec": f.get("spec").cloned().unwrap_or(Value::Null)
                    }),
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "list" => {
                let owner = payload.get("owner").and_then(Value::as_str);
                self.list(ctx, owner)
            }
            "delete" => {
                let Some(id) = payload.get("id").and_then(Value::as_str) else {
                    return json!({"ok": false, "error": "id required"});
                };
                let req = payload.get("requester").and_then(Value::as_str);
                match self.delete(ctx, id, req) {
                    Ok(()) => json!({"ok": true}),
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "open" => {
                let Some(id) = payload.get("id").and_then(Value::as_str) else {
                    return json!({"ok": false, "error": "id required"});
                };
                let Some(p) = payload.get("player") else {
                    return json!({"ok": false, "error": "player required"});
                };
                let Some(player) = player_from_value(p) else {
                    return json!({"ok": false, "error": "player must be name or id"});
                };
                match self.open(ctx, id, &player) {
                    Ok(r) => r,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "exists" => {
                let Some(id) = payload.get("id").and_then(Value::as_str) else {
                    return json!({"ok": false, "error": "id required"});
                };
                let s = self.load_state(ctx);
                json!({"ok": true, "exists": s["forms"].get(id).is_some()})
            }
            _ => json!({"ok": false, "error": "unknown method"}),
        }
    }
}

fn player_from_value(v: &Value) -> Option<PlayerRef> {
    match v {
        Value::String(name) => Some(PlayerRef {
            id: 0,
            name: name.clone(),
            op: false,
            gamemode: 0,
            dimension: 0,
            position: (0.0, 0.0, 0.0),
        }),
        Value::Object(_) => {
            let name = v.get("name").and_then(Value::as_str)?;
            let id = v.get("id").and_then(Value::as_i64).unwrap_or(0);
            Some(PlayerRef {
                id,
                name: name.to_string(),
                op: v.get("op").and_then(Value::as_bool).unwrap_or(false),
                gamemode: v.get("gamemode").and_then(Value::as_i64).unwrap_or(0) as i32,
                dimension: v.get("dimension").and_then(Value::as_i64).unwrap_or(0) as i32,
                position: (0.0, 0.0, 0.0),
            })
        }
        _ => None,
    }
}

export_plugin!(XFormAPI);
