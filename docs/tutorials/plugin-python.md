# Writing a velors plugin in Python

Python plugins run as a subprocess (real CPython, pip packages work)
on desktop builds. Crash-isolated, hot-reloadable with
`/plugins reload <id>`. Full reference: [../PLUGINS.md](../PLUGINS.md).
Working example: `examples/plugins/hello-python/`.

## 1. Folder + manifest

```
plugins/my-plugin/
  velors-plugin.toml
  main.py
  velors.py            # copy from sdk/python/velors.py
  config.default.toml  # optional
```

```toml
id = "my-plugin"
name = "My Plugin"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
```

## 2. Code

```python
from velors import Plugin, on, command

class MyPlugin(Plugin):
    def on_enable(self):
        self.logger.info("my-plugin enabled")
        self.scheduler.run_timer(
            lambda: self.broadcast("hello from my-plugin"),
            delay_ticks=20 * 60, period_ticks=20 * 60)

    @on("player.join", phase="after")
    def join(self, e):
        e.player.send_message(f"khosh umadi, {e.player.name}!")

    @on("player.chat")                      # before: cancellable
    def chat(self, e):
        if e.message == "ping":
            e.player.send_message("pong!")

    @on("block.break", priority="high", ignore_cancelled=True)
    def protect(self, e):
        if e.block == "minecraft:diamond_ore":
            e.cancelled = True              # cancel the break
            e.player.send_message("protected!")

    @command("kit", description="Claim a kit",
             permission="my-plugin.kit")
    def kit(self, sender, args):
        sender.give("minecraft:bread", 4)
        return "kit dadi!"

if __name__ == "__main__":
    MyPlugin().run()
```

## 3. Run it

Restart velors (or `/plugins reload`), join, type `ping`, run
`/kit`. Manage with `/plugins list|info|enable|disable|reload`.

Notes: `print()` goes to the server log (stdout is the protocol
channel). Config: `self.config` / `self.get_config()` reads
`config.toml`. Persistent state: `self.kv_get/kv_set`.
Permissions: `e.player.has_permission("node")`. Services and
custom events: `register_service` / `call_service` / `fire_custom`.
Keep before-handlers fast (250 ms deadline, 3 strikes = disabled).

## 4. Capabilities, typed args, console, new API

Declare what you use in the manifest (undeclared sensitive calls
are denied; no section = legacy unrestricted):

```toml
[capabilities]
chat_send = true
world_read = true
ui_forms = true
kv = true
config = true
scheduler = true
```

Command params are typed and validated before your handler runs
(`params=["count:int", "mode:enum(easy|hard):optional"]` — bad
input is a usage error, handler never runs). Commands also run
from the server console (`sender.name == "CONSOLE"`) unless the
manifest sets `console = false`. World/UI in a few lines:

```python
block = self.host_call("world.get_block", x=0, y=64, z=0)
hp = self.host_call("player.health", player=sender.name)
self.host_call("player.send_form", player=sender.name,
               title="Hi", content=str(block), buttons=["OK"])
# answer arrives as the form.response after-event
```

Reads with no server snapshot/callback data raise
`not_available:` — guard them. Hot reload is transactional:
broken new code rolls back to the running version. Desktop only
(no Android transport yet — see ../PLUGINS.md).
