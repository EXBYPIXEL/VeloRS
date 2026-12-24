"""velors Plugin SDK for Python (subprocess JSON-RPC transport).

Minimal plugin::

    from velors import Plugin, on, command

    class Hello(Plugin):
        @on("player.chat")
        def chat(self, e):
            if e.message == "ping":
                e.player.send_message("pong!")

        @command("hello", description="Say hello")
        def hello(self, sender, args):
            sender.send_simple_form(
                "Hi", "Pick one", ["A", "B"],
                callback=lambda r: self.logger.info(
                    f"{r.player_name} chose {r.button}"))
            return f"Hello, {sender.name}!"

    if __name__ == "__main__":
        Hello().run()

Copy this file next to your main.py (or put sdk/python on PYTHONPATH).
stdout is the protocol channel; print() is redirected to the server
log (stderr) automatically. Full API: docs/PLUGINS.md.
"""

import json
import sys
import threading
from collections import deque


def on(event, phase="before", priority="normal", ignore_cancelled=False):
    """Register an event handler: @on("player.chat") / @on("player.join", phase="after")."""
    def deco(fn):
        fn._velors_event = (event, phase, priority, ignore_cancelled)
        return fn
    return deco


def command(name, description="", usage="", aliases=None, permission=None,
            params=None):
    """Register a command: @command("kit", permission="hello.kit")."""
    def deco(fn):
        fn._velors_command = {
            "name": name, "description": description, "usage": usage,
            "aliases": aliases or [], "permission": permission,
            "params": params or [],
        }
        return fn
    return deco


class Player:
    def __init__(self, plugin, data):
        self._plugin = plugin
        self.data = data or {}
        self.id = self.data.get("id", 0)
        self.name = self.data.get("name", "")
        self.op = self.data.get("op", False)
        self.gamemode = self.data.get("gamemode", 0)
        self.dimension = self.data.get("dimension", 0)
        self.position = self.data.get("position", {})

    def send_message(self, message):
        return self._plugin.host_call(
            "player.send_message", player=self.name, message=message)

    def send_title(self, title, subtitle=""):
        return self._plugin.host_call(
            "player.send_title", player=self.name,
            title=title, subtitle=subtitle)

    def give(self, item, count=1):
        return self._plugin.host_call(
            "player.give", player=self.name, item=item, count=count)

    def teleport(self, x, y, z):
        return self._plugin.host_call(
            "player.teleport", player=self.name,
            position={"x": x, "y": y, "z": z})

    def kick(self, reason="Kicked by a plugin"):
        return self._plugin.host_call(
            "player.kick", player=self.name, reason=reason)

    def has_permission(self, node):
        return bool(self._plugin.host_call(
            "player.has_permission", player=self.name,
            node=node, op=self.op).get("result"))

    def send_form(self, callback=None, **args):
        """Send a raw form (type/title/content/buttons/elements...); the
        answer arrives exactly once on the callback as a FormResponse.
        Returns the form_id, or None when the host refused the send."""
        return self._plugin.send_form(self, callback=callback, **args)

    def send_simple_form(self, title, content, buttons, callback=None):
        return self._plugin.simple_form(self, title, content, buttons,
                                        callback=callback)

    def send_modal_form(self, title, content, yes_button="Yes",
                        no_button="No", callback=None):
        return self._plugin.modal_form(self, title, content, yes_button,
                                       no_button, callback=callback)

    def send_custom_form(self, title, elements, callback=None):
        return self._plugin.custom_form(self, title, elements,
                                        callback=callback)


class Event:
    """Attribute access over the event payload; mutations to fields
    (e.cancelled = True, e.message = ...) are sent back to the
    server for before-events."""

    def __init__(self, plugin, name, data):
        object.__setattr__(self, "_plugin", plugin)
        object.__setattr__(self, "name", name)
        object.__setattr__(self, "data", data or {})

    def __getattr__(self, key):
        value = self.data.get(key)
        if key in ("player", "entity") and isinstance(value, dict):
            return Player(self._plugin, value)
        return value

    def __setattr__(self, key, value):
        if key in ("data", "name", "_plugin"):
            object.__setattr__(self, key, value)
        else:
            self.data[key] = value


class FormResponse:
    """Decoded answer to a plugin form (form.response after-event).

    button is set for simple/modal answers, values for custom answers,
    both None when the player dismissed the form (closed=True).
    """

    __slots__ = ("player", "player_name", "form_id", "closed",
                 "button", "values", "raw")

    def __init__(self, plugin, data):
        player = data.get("player")
        if isinstance(player, dict):
            self.player = Player(plugin, player)
        else:
            self.player = Player(plugin, {"name": str(player or "")})
        self.player_name = self.player.name
        self.form_id = int(data.get("form_id") or 0)
        self.closed = bool(data.get("closed"))
        raw = data.get("response")
        self.raw = raw
        self.button = raw if isinstance(raw, int) \
            and not isinstance(raw, bool) else None
        self.values = raw if isinstance(raw, list) else None

    def has_answer(self):
        return not self.closed


class Logger:
    def __init__(self, plugin):
        self._plugin = plugin

    def _log(self, level, message):
        try:
            self._plugin.host_call("log", level=level, message=str(message))
        except Exception:
            print(f"[{level}] {message}", file=sys.stderr)

    def info(self, message):
        self._log("info", message)

    def warn(self, message):
        self._log("warn", message)

    def error(self, message):
        self._log("error", message)


class Scheduler:
    def __init__(self, plugin):
        self._plugin = plugin

    def run_later(self, fn, delay_ticks=1):
        return self._plugin._schedule(
            fn, "scheduler.run_later", delay_ticks=delay_ticks)

    def run_timer(self, fn, delay_ticks=1, period_ticks=20):
        return self._plugin._schedule(
            fn, "scheduler.run_timer",
            delay_ticks=delay_ticks, period_ticks=period_ticks)

    def run_async_later(self, fn, delay_ms=1000):
        return self._plugin._schedule(
            fn, "scheduler.run_async_later", delay_ms=delay_ms)

    def run_async_timer(self, fn, delay_ms=1000, period_ms=1000):
        return self._plugin._schedule(
            fn, "scheduler.run_async_timer",
            delay_ms=delay_ms, period_ms=period_ms)

    def cancel(self, task_id):
        return self._plugin.host_call("scheduler.cancel", task_id=task_id)


class Plugin:
    def __init__(self):
        self._out = sys.stdout
        sys.stdout = sys.stderr  # print() -> server log, stdout = protocol
        self._lock = threading.RLock()  # reentrant: interleaved dispatch
        self._next_id = 1
        self._pending = deque()
        self._tasks = {}
        self._task_seq = 0
        self._services = {}
        self._form_callbacks = {}
        self.logger = Logger(self)
        self.scheduler = Scheduler(self)
        self.info = {}
        self.config = {}

    # -- lifecycle hooks (override as needed) --
    def on_load(self):
        pass

    def on_enable(self):
        pass

    def on_disable(self):
        pass

    # -- host API --
    def host_call(self, call, **args):
        with self._lock:
            req_id = self._next_id
            self._next_id += 1
            self._send({"jsonrpc": "2.0", "id": req_id,
                        "method": "host.call",
                        "params": {"call": call, "args": args}})
            while True:
                msg = self._read_message()
                if msg is None:
                    raise RuntimeError("server closed the plugin pipe")
                if msg.get("id") == req_id and "method" not in msg:
                    if "error" in msg:
                        raise RuntimeError(msg["error"].get("message", call))
                    return msg.get("result") or {}
                # Interleaved server request (e.g. service.call back
                # into this same plugin): dispatch inline so nested
                # host calls cannot deadlock the single thread.
                if msg.get("method"):
                    try:
                        result = self._dispatch(
                            msg["method"], msg.get("params") or {})
                    except Exception as exc:
                        result = {"error": str(exc)}
                    if msg.get("id") is not None:
                        self._send({"jsonrpc": "2.0", "id": msg["id"],
                                    "result": result})
                else:
                    self._pending.append(msg)

    def broadcast(self, message):
        return self.host_call("broadcast", message=message)

    def server_info(self):
        return self.host_call("server.info")

    def players(self):
        return [Player(self, p) for p in self.host_call("players.list")]

    def get_config(self):
        self.config = self.host_call("config.get")
        return self.config

    def kv_get(self, key, default=None):
        value = self.host_call("kv.get", key=key).get("value")
        return default if value is None else value

    def kv_set(self, key, value):
        return self.host_call("kv.set", key=key, value=value)

    def register_service(self, name, fn, version="1.0", priority=0):
        self._services[name] = fn
        return self.host_call("services.register", name=name,
                              version=version, priority=priority)

    def call_service(self, name, method, payload=None):
        return self.host_call("services.call", name=name, method=method,
                              payload=payload)

    def fire_custom(self, event, data=None):
        return self.host_call("events.fire_custom", event=event,
                              data=data or {})

    def _schedule(self, fn, call, **kw):
        self._task_seq += 1
        name = f"task-{self._task_seq}"
        self._tasks[name] = fn
        return self.host_call(call, name=name, **kw).get("task_id")

    # -- forms: send + one-shot answer callbacks --

    @staticmethod
    def _player_name(player):
        return player.name if isinstance(player, Player) else str(player)

    def send_form(self, player, callback=None, **args):
        """Send a raw form (type/title/content/buttons/elements...). The
        answer arrives exactly once on the optional callback as a
        FormResponse (closed=True when the player dismissed it). Returns
        the form_id, or None when the host refused the send."""
        args["player"] = self._player_name(player)
        result = self.host_call("player.send_form", **args)
        form_id = result.get("form_id")
        if form_id is None:
            return None
        form_id = int(form_id)
        if callback is not None:
            self._form_callbacks[form_id] = callback
        return form_id

    def simple_form(self, player, title, content, buttons, callback=None):
        """simple form: buttons is a list of strings (or text/image maps)."""
        return self.send_form(player, callback=callback, type="simple",
                              title=title, content=content, buttons=buttons)

    def modal_form(self, player, title, content, yes_button="Yes",
                   no_button="No", callback=None):
        """modal form: two buttons; the callback's button index is 0 or 1."""
        return self.send_form(player, callback=callback, type="modal",
                              title=title, content=content,
                              button1=yes_button, button2=no_button)

    def custom_form(self, player, title, elements, callback=None):
        """custom form: elements is a list of label/input/toggle/slider/
        dropdown/step_slider maps; the callback receives the values array."""
        return self.send_form(player, callback=callback, type="custom",
                              title=title, elements=elements)

    def cancel_form_callback(self, form_id):
        """Drop a pending callback (the form answer is then ignored)."""
        self._form_callbacks.pop(form_id, None)

    def _velors_form_response(self, e):
        form_id = e.data.get("form_id")
        callback = self._form_callbacks.pop(form_id, None)
        if callback is None and form_id is not None:
            callback = self._form_callbacks.pop(int(form_id), None)
        if callback is None:
            return
        try:
            callback(FormResponse(self, e.data))
        except Exception as exc:
            print(f"form callback error: {exc!r}", file=sys.stderr)

    _velors_form_response._velors_event = (
        "form.response", "after", "normal", False)

    # -- protocol loop --
    def _send(self, msg):
        self._out.write(json.dumps(msg) + "\n")
        self._out.flush()

    def _read_message(self):
        line = sys.stdin.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            return {}
        try:
            return json.loads(line)
        except ValueError:
            return {}

    def _registration(self):
        listeners, commands = [], []
        for attr in dir(self):
            fn = getattr(self, attr)
            ev = getattr(fn, "_velors_event", None)
            if ev:
                listeners.append({
                    "event": ev[0], "phase": ev[1], "priority": ev[2],
                    "ignore_cancelled": ev[3], "handler": attr})
            cmd = getattr(fn, "_velors_command", None)
            if cmd:
                commands.append(cmd)
        return {"listeners": listeners, "commands": commands}

    def _handlers(self, kind, key, handler=None):
        out = []
        for attr in dir(self):
            if handler and attr != handler:
                continue
            fn = getattr(self, attr)
            if kind == "event":
                ev = getattr(fn, "_velors_event", None)
                if ev and (ev[0], ev[1]) == key:
                    out.append(fn)
        return out

    def _handler(self, kind, key):
        for attr in dir(self):
            fn = getattr(self, attr)
            if kind == "event":
                ev = getattr(fn, "_velors_event", None)
                if ev and (ev[0], ev[1]) == key:
                    return fn
            else:
                cmd = getattr(fn, "_velors_command", None)
                if cmd and cmd["name"] == key:
                    return fn
        return None

    def run(self):
        while True:
            msg = self._pending.popleft() if self._pending \
                else self._read_message()
            if msg is None:
                return
            method = msg.get("method")
            params = msg.get("params") or {}
            req_id = msg.get("id")
            try:
                result = self._dispatch(method, params)
            except Exception as exc:  # handler error -> strike, not crash
                print(f"handler error in {method}: {exc!r}",
                      file=sys.stderr)
                if req_id is not None:
                    self._send({"jsonrpc": "2.0", "id": req_id, "error": {
                        "code": -32000, "message": str(exc)}})
                continue
            if result is _SHUTDOWN:
                return
            if req_id is not None:
                self._send({"jsonrpc": "2.0", "id": req_id,
                            "result": result})

    def _dispatch(self, method, params):
        if method == "lifecycle.hello":
            self.info = params.get("plugin") or {}
            self.config = self.info.get("config") or {}
            return self._registration()
        if method == "lifecycle.load":
            self.on_load()
            return {}
        if method == "lifecycle.enable":
            self.on_enable()
            return {}
        if method == "lifecycle.disable":
            self.on_disable()
            return {}
        if method == "lifecycle.shutdown":
            return _SHUTDOWN
        if method == "event.before":
            data = params.get("data") or {}
            event = Event(self, params.get("event"), data)
            for fn in self._handlers(
                    "event", (params.get("event"), "before"),
                    params.get("handler")):
                fn(event)
            return event.data
            return data
        if method == "event.after":
            for fn in self._handlers(
                    "event", (params.get("event"), "after"),
                    params.get("handler")):
                fn(Event(self, params.get("event"),
                         params.get("data") or {}))
            return {}
        if method == "command.execute":
            fn = self._handler("command", params.get("command"))
            if not fn:
                return {"error": f"unknown command {params.get('command')}"}
            sender = Player(self, params.get("sender") or {})
            result = fn(sender, params.get("args") or [])
            return {"message": "" if result is None else str(result)}
        if method == "task.run":
            fn = self._tasks.get(params.get("name"))
            if fn:
                fn()
            return {}
        if method == "service.call":
            fn = self._services.get(params.get("name"))
            if not fn:
                return {"error": f"no service {params.get('name')}"}
            return fn(params.get("method"), params.get("payload"))
        return {}


_SHUTDOWN = object()
