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

    @property
    def world(self):
        return World(self._plugin, self.dimension)

    @property
    def inventory(self):
        return Inventory(self._plugin, self.name)

    def get_health(self):
        return self._plugin.host_call("player.health", player=self.name)["health"]

    def set_health(self, health):
        return self._plugin.host_call("player.set_health", player=self.name, health=health)

    def set_gamemode(self, gamemode):
        return self._plugin.host_call("player.set_gamemode", player=self.name, gamemode=gamemode)

    def get_food(self):
        return self._plugin.host_call("player.food", player=self.name)["food"]

    def set_food(self, food):
        return self._plugin.host_call("player.set_food", player=self.name, food=food)

    def add_xp(self, amount):
        return self._plugin.host_call("player.add_xp", player=self.name, amount=amount)

    def send_actionbar(self, message):
        return self._plugin.host_call(
            "player.send_actionbar", player=self.name,
            message=message)

    def send_toast(self, title, message=""):
        return self._plugin.host_call(
            "player.send_toast", player=self.name,
            title=title, message=message)

    def send_form(self, title, content="", buttons=None,
                  on_response=None):
        """Simple form (button list). on_response(player,
        button_index_or_None_if_closed)."""
        return self._plugin.ui.simple_form(
            self, title, content, buttons or [], on_response)

    def send_modal(self, title, content="", button1="Yes",
                   button2="No", on_response=None):
        """Modal form. on_response(player, True/False/None)."""
        return self._plugin.ui.modal_form(
            self, title, content, button1, button2, on_response)

    def send_custom_form(self, title, elements, on_response=None):
        """Custom form. elements: list of dicts, e.g.
        {"type": "input", "text": "Name", "placeholder": "..."},
        {"type": "toggle", "text": "PvP", "default": True},
        {"type": "slider", "text": "Level", "min": 0, "max": 10},
        {"type": "dropdown", "text": "Kit", "options": ["a"]}.
        on_response(player, values_list_or_None_if_closed)."""
        return self._plugin.ui.custom_form(
            self, title, elements, on_response)

    def set_sidebar(self, title, lines):
        """Per-player sidebar in one call (diffed server-side,
        no flicker). lines: up to 15 strings."""
        return self._plugin.ui.sidebar(self, title, lines)

    def clear_sidebar(self):
        return self._plugin.ui.clear_sidebar(self)

    def show_custom_ui(self, screen, data=None):
        """Custom JSON UI screen (needs the resource pack that
        defines `screen`; see docs/PLUGINS.md)."""
        return self._plugin.ui.custom(self, screen, data or {})

    def clear_custom_ui(self):
        return self._plugin.ui.clear_custom(self)


class World:
    """Block access is dimension aware; world spawn is Overworld only."""

    def __init__(self, plugin, dimension=0):
        self._plugin, self.dimension = plugin, dimension

    def get_block(self, x, y, z):
        return self._plugin.host_call("world.get_block", x=x, y=y, z=z, dimension=self.dimension)

    def set_block(self, x, y, z, block):
        return self._plugin.host_call("world.set_block", position={"x": x, "y": y, "z": z}, block=block, dimension=self.dimension)

    def get_spawn(self):
        return self._plugin.host_call("world.get_spawn", dimension=self.dimension)["position"]

    def set_spawn(self, x, y, z):
        return self._plugin.host_call("world.set_spawn", position={"x": x, "y": y, "z": z}, dimension=self.dimension)

    def get_biome(self, x, z):
        return self._plugin.host_call("world.get_biome", x=x, z=z, dimension=self.dimension)


class Inventory:
    def __init__(self, plugin, player):
        self._plugin, self.player = plugin, player

    def get_contents(self):
        return self._plugin.host_call("player.inventory", player=self.player)["inventory"]

    def set_item(self, slot, item, count=1):
        return self._plugin.host_call("inventory.set_item", player=self.player, slot=slot, item=item, count=count)

    def add_item(self, item, count=1):
        return self._plugin.host_call("player.give", player=self.player, item=item, count=count)

    def remove_item(self, item, count=1):
        return self._plugin.host_call("inventory.remove_item", player=self.player, item=item, count=count)

    def clear(self):
        return self._plugin.host_call("inventory.clear", player=self.player)


class Ui:
    """Forms, sidebar, boss bars, custom JSON UI, toasts."""

    def __init__(self, plugin):
        self._plugin = plugin

    def _form(self, player, form, on_response):
        name = player.name if isinstance(player, Player) else player
        result = self._plugin.host_call(
            "player.send_form", player=name, **form)
        form_id = result.get("form_id")
        if on_response is not None and form_id is not None:
            self._plugin._form_callbacks[form_id] = on_response
        return form_id

    def simple_form(self, player, title, content="", buttons=None,
                    on_response=None):
        return self._form(player, {
            "type": "simple", "title": title, "content": content,
            "buttons": list(buttons or [])}, on_response)

    def modal_form(self, player, title, content="",
                   button1="Yes", button2="No", on_response=None):
        return self._form(player, {
            "type": "modal", "title": title, "content": content,
            "button1": button1, "button2": button2}, on_response)

    def custom_form(self, player, title, elements,
                    on_response=None):
        return self._form(player, {
            "type": "custom", "title": title,
            "elements": list(elements)}, on_response)

    def close_form(self, player):
        name = player.name if isinstance(player, Player) else player
        return self._plugin.host_call(
            "player.close_form", player=name)

    def sidebar(self, player, title, lines):
        name = player.name if isinstance(player, Player) else player
        return self._plugin.host_call(
            "ui.sidebar", player=name, title=title,
            lines=list(lines))

    def clear_sidebar(self, player):
        name = player.name if isinstance(player, Player) else player
        return self._plugin.host_call(
            "ui.clear_sidebar", player=name)

    def bossbar(self, bar_id, title, health=1.0, color="purple",
                overlay="progress", players=None):
        """Show/update a boss bar. players=None = everyone."""
        args = {"id": bar_id, "title": title, "health": health,
                "color": color, "overlay": overlay}
        if players is not None:
            args["players"] = [
                p.name if isinstance(p, Player) else p
                for p in players]
        return self._plugin.host_call("bossbar.show", **args)

    def hide_bossbar(self, bar_id):
        return self._plugin.host_call("bossbar.hide", id=bar_id)

    def scoreboard_objective(self, objective, display_name=None,
                             slot="sidebar"):
        return self._plugin.host_call(
            "scoreboard.set_objective", objective=objective,
            display_name=display_name or objective, slot=slot)

    def set_score(self, objective, entry, score):
        return self._plugin.host_call(
            "scoreboard.set_score", objective=objective,
            entry=entry, score=score)

    def custom(self, player, screen, data=None):
        name = player.name if isinstance(player, Player) else player
        return self._plugin.host_call(
            "ui.custom", player=name, screen=screen,
            data=data or {})

    def clear_custom(self, player):
        name = player.name if isinstance(player, Player) else player
        return self._plugin.host_call(
            "ui.clear_custom", player=name)


class Ai:
    """Plugin mob AI: register a profile once, spawn many.

    Goals are data executed by the server tick loop — no
    per-tick callback into your plugin, and they run even when
    the server-wide mob AI toggle is off.

        plugin.ai.register("guard", goals=[
            {"type": "guard", "priority": 1, "radius": 16},
            {"type": "look_at_player", "priority": 5},
            "wander"])
        plugin.spawn_entity("iron_golem", pos, ai="guard")
        plugin.spawn_entity("pig", pos, ai="vanilla:zombie")
        plugin.spawn_entity("zombie", pos, ai="none")
        plugin.spawn_entity("cow", pos, ai={
            "base": "zombie", "remove": ["wander"],
            "add": [{"type": "guard", "priority": 1}]})
    """

    def __init__(self, plugin):
        self._plugin = plugin

    def register(self, name, goals=None, base=None, add=None,
                 remove=None, speed_mult=None, damage_mult=None):
        args = {"name": name}
        if goals is not None:
            args["goals"] = list(goals)
        if base is not None:
            args["base"] = base
        if add is not None:
            args["add"] = list(add)
        if remove is not None:
            args["remove"] = list(remove)
        if speed_mult is not None:
            args["speed_mult"] = speed_mult
        if damage_mult is not None:
            args["damage_mult"] = damage_mult
        return self._plugin.host_call("ai.register", **args)

    def unregister(self, name):
        return self._plugin.host_call("ai.unregister", name=name)

    def list(self):
        return self._plugin.host_call("ai.list").get("profiles", [])

    def goals(self):
        return self._plugin.host_call("ai.goals")

    def set_ai(self, entity_id, ai):
        """ai: "own" | "none" | "vanilla:<mob>" | registered
        name | goal list | {base, add, remove} dict."""
        return self._plugin.host_call(
            "entity.set_ai", id=entity_id, ai=ai)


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

    def cancel(self):
        self.data["cancelled"] = True

    def is_cancelled(self):
        return bool(self.data.get("cancelled", False))

    def __setattr__(self, key, value):
        if key in ("data", "name", "_plugin"):
            object.__setattr__(self, key, value)
        else:
            self.data[key] = value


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
        self.logger = Logger(self)
        self.scheduler = Scheduler(self)
        self.ui = Ui(self)
        self.ai = Ai(self)
        self._form_callbacks = {}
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
                # An inline event handler may make another host call. That
                # nested call can read this outer call's response first.
                # Recover only our matching queued response, leaving others
                # in order for their respective waiters (or the main loop).
                msg = next((p for p in self._pending
                            if p.get("id") == req_id and "method" not in p), None)
                if msg is not None:
                    self._pending.remove(msg)
                else:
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

    def get_player(self, name):
        return Player(self, self.host_call("player.get", player=name))

    def get_online_players(self):
        return self.players()

    def get_world(self, dimension=0):
        return World(self, dimension)

    def event_info(self, event):
        return self.host_call("events.info", event=event)

    def event_counts(self):
        return self.host_call("events.counts")

    def get_config(self):
        self.config = self.host_call("config.get")
        return self.config

    def kv_get(self, key, default=None):
        value = self.host_call("kv.get", key=key).get("value")
        return default if value is None else value

    def kv_set(self, key, value):
        return self.host_call("kv.set", key=key, value=value)

    def kv_has(self, key):
        return bool(self.host_call("kv.has", key=key).get("has"))

    def kv_clear(self):
        return self.host_call("kv.clear")

    def file_read(self, path):
        """Read a text file from this plugin's data folder."""
        return self.host_call("files.read", path=path).get("content")

    def file_write(self, path, content):
        return self.host_call("files.write", path=path, content=content)

    def file_list(self, path=""):
        return self.host_call("files.list", path=path).get("entries", [])

    def file_exists(self, path):
        return bool(self.host_call("files.exists", path=path).get("exists"))

    def file_delete(self, path):
        return self.host_call("files.delete", path=path)

    def service_exists(self, name):
        return bool(self.host_call("services.exists", name=name).get("exists"))

    def get_service(self, name):
        return self.host_call("services.get", name=name)

    def unregister_service(self, name):
        return self.host_call("services.unregister", name=name)

    def get_task(self, task_id):
        return self.host_call("scheduler.get", task_id=task_id)

    def get_plugin(self, plugin_id):
        return self.host_call("plugin.get", id=plugin_id)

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

    def spawn_entity(self, entity_type, position=None, ai=None,
                     name=None, dimension=0, baby=False,
                     persistent=None, health=None):
        """Spawn a mob. ai: "own" (default) | "none" |
        "vanilla:<mob>" (that mob's behaviour) | registered
        profile name | goal list | {"base": ..., "add": [...],
        "remove": [...]}. position: (x, y, z) or {"x","y","z"}."""
        args = {"type": entity_type, "dimension": dimension,
                "baby": baby}
        if position is not None:
            if isinstance(position, (list, tuple)):
                args["position"] = {"x": position[0],
                                    "y": position[1],
                                    "z": position[2]}
            else:
                args["position"] = position
        if ai is not None:
            args["ai"] = ai
        if name is not None:
            args["name"] = name
        if persistent is not None:
            args["persistent"] = persistent
        if health is not None:
            args["health"] = health
        return self.host_call("entity.spawn", **args)

    def set_ai(self, entity_id, ai):
        return self.ai.set_ai(entity_id, ai)

    def get_entity(self, entity_id):
        return self.host_call("entity.get", id=entity_id)

    def list_entities(self, dimension=None, entity_type=None):
        args = {}
        if dimension is not None:
            args["dimension"] = dimension
        if entity_type is not None:
            args["type"] = entity_type
        return self.host_call("entity.list", **args)

    def _schedule(self, fn, call, **kw):
        self._task_seq += 1
        name = f"task-{self._task_seq}"
        self._tasks[name] = fn
        return self.host_call(call, name=name, **kw).get("task_id")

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
            if params.get("event") == "form.response":
                data = params.get("data") or {}
                cb = self._form_callbacks.pop(
                    data.get("form_id"), None)
                if cb is not None:
                    player = Player(self, data.get("player") or {})
                    cb(player, None if data.get("closed")
                       else data.get("response"))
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
