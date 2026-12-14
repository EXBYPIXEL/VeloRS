# velors Plugin API (0.1, velors 0.5.0)

Write plugins in **Rust (recommended), Python, Go or PHP** with the
same small API surface: register an event handler or a command in a
few lines, no boilerplate.

| Language | Transport | Runs on | Crash isolation | Hot reload |
|---|---|---|---|---|
| Rust | native cdylib, C ABI v1 (`sdk/rust`) | Linux/Windows/Android\* | ❌ trusted code | ❌ restart |
| Python | subprocess JSON-RPC (`sdk/python/velors.py`) | desktop (python3) | ✅ process | ✅ |
| Go | subprocess JSON-RPC (`sdk/go`) | desktop (binary or `go run`) | ✅ process | ✅ |
| PHP | subprocess JSON-RPC (`sdk/php/Velors.php`) | desktop (php 8+) | ✅ process | ✅ |

\* Android: there is no Python/PHP interpreter inside the APK and
Android restricts exec, so subprocess plugins cannot load there
(the server logs the failure and keeps running). Native `.so`
loading from app storage is restricted by Android; treat native
plugins as desktop-first until verified on a phone. WASM was
evaluated and deferred: wasmtime is a lower support tier on
Android and would bloat the APK (see `PLUGIN_API_DESIGN.md`).

Subprocess and native plugins are **trusted code** (like Bukkit
jars): they run with the server user's filesystem/network access.
Only install plugins you trust. A native plugin shares the server
address space — a segfault in it kills velors.

## Quick start

Copy one example into `plugins/` and restart (or `/plugins reload`):

```sh
cp -r examples/plugins/hello-python plugins/
# restart velors, join, type "ping" in chat, run /hello
```

Enable only **one** hello example at a time — they all register
`/hello`.

### Python (~15 lines)

```python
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
```

### Go

```go
velors.On("player.chat", func(e *velors.Event) {
    if e.String("message") == "ping" {
        e.Player().SendMessage("pong!")
    }
})
velors.Command("hello", velors.CommandOpts{Description: "Say hello"},
    func(sender *velors.Player, args []string) string {
        return "Hello, " + sender.Name + "!"
    })
velors.Run()
```

### PHP (PocketMine-shaped)

```php
final class Hello extends PluginBase {
    #[On("player.chat")]
    public function chat($e): void {
        if ($e->message === "ping") $e->player->sendMessage("pong!");
    }
    #[Command("hello", description: "Say hello")]
    public function hello($sender, array $args): string {
        return "Hello, {$sender->name}!";
    }
}
(new Hello())->run();
```

### Rust (type-safe, fastest)

```rust
use velors_plugin_sdk::*;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    const EVENTS: &'static [EventSpec] =
        &[EventSpec::before("player.chat")];
    const COMMANDS: &'static [CommandSpec] =
        &[CommandSpec::new("hello", "Say hello")];

    fn on_chat(&mut self, ctx: &mut Context, e: &mut ChatEvent) {
        if e.message == "ping" {
            ctx.send_message(&e.player, "pong!");
        }
    }
    fn on_command(&mut self, _ctx: &mut Context, cmd: &CommandContext)
        -> Result<String, String>
    {
        Ok(format!("Hello, {}!", cmd.sender.name))
    }
}
export_plugin!(Hello);
```

Build with `cargo build --release` (crate-type `cdylib`,
`panic = "unwind"` — the SDK catches panics at the ABI boundary)
and copy the `.so`/`.dll` into `plugins/<id>/`.

## Plugin folder & manifest

```
plugins/
  hello-python/
    velors-plugin.toml   # manifest (required)
    main.py              # entry (per runtime)
    velors.py            # SDK copy (Python/PHP examples bundle it)
    config.default.toml  # copied to config.toml on first load
    config.toml          # user-edited config (created automatically)
    data/                # plugin-owned files + kv.json (created)
  permissions.json       # persisted permission grants (server-managed)
```

```toml
id = "hello-python"          # unique, [a-z0-9-_]
name = "Hello (Python)"
version = "1.0.0"
api = "0.1"                  # must match the server plugin API
authors = ["EXBY"]
description = "..."
load = "postworld"           # or "startup" (ordering hint)
provides = ["economy"]       # optional: satisfy others' dependencies

[runtime]
kind = "subprocess"          # subprocess | native (rust = native)
entry = "main.py"            # .py/.php/.go/binary, or .so/.dll/.dylib
# command = ["python3", "main.py"]   # optional explicit argv
# event_deadline_ms = 250    # per-handler deadline (subprocess)

[dependencies]
economy = { required = false }   # load order + missing-dep handling

[[commands]]                 # advertised in AvailableCommands/help
name = "hello"
description = "Say hello"
usage = "/hello [message]"
aliases = ["hi"]
permission = "hello.use"     # checked by the server before dispatch
params = ["message:message:optional"]  # name:type[:optional]
# types: string int float bool player entity position blockpos
#        message block item

[permissions."hello.use"]
description = "Use /hello"
default = "everyone"         # everyone | op | nobody
[permissions."hello.admin"]
default = "op"
children = ["hello.use"]     # admin implies use
```

Commands may also be registered in code (SDK decorators/attributes);
manifest and code registrations merge, manifest wins on conflicts.
Plugin commands never shadow vanilla commands; `/<pluginid>:<command>`
always works. `/plugins [list|info <id>|enable <id>|disable <id>|reload [id]]`
manages plugins in-game (op or `velors.plugins` node) and from the
desktop console (`plugins ...`).

## Lifecycle

`load` (manifest + registration) → `enable` → `disable`.
Dependencies load first; a missing required dependency skips the
plugin with a log line, the server continues. Disabling cancels the
plugin's tasks and unregisters its listeners/commands/services.
Subprocess plugins get `lifecycle.shutdown`, then are killed.
Native plugins are only marked inactive (the library stays mapped;
reload needs a restart — reported honestly by `/plugins reload`).

Hooks: `on_load` / `on_enable` / `on_disable`
(Python/PHP methods, Go `velors.OnEnable(...)`, Rust trait methods).

## Events

**Before** events are cancellable and mutable, dispatched in
priority order `lowest → low → normal → high → highest → monitor`
(later wins; monitor is observe-only), with per-handler
`ignore_cancelled`. **After** events are observe-only.

| Event | Phase | Mutable fields |
|---|---|---|
| `player.pre_login` | before | `cancelled`, `kick_message` |
| `player.join` | before+after | `join_message`, `cancelled` (kick) |
| `player.quit` | after | — (`reason`) |
| `player.chat` | before+after | `message`, `cancelled` |
| `player.command` | before | `command` (rewrite), `cancelled` |
| `block.break` | before+after | `cancelled`, `drop_items` |
| `block.place` | before+after | `cancelled` |
| `entity.spawn` | before+after | `cancelled` |
| `entity.damage` | before+after | `amount`, `cancelled` (player + mob targets via projectile/attack paths; mob-on-mob damage inside the mob tick does not fire before in 0.1) |
| `entity.death` | after | — |
| `player.death` | after | — (`death_message`) |
| `player.respawn` | after | — |
| `inventory.click` | before | `cancelled` (payload opaque in 0.1; cancelling resyncs inventory) |
| `plugin.enable` | after | — |
| custom (`events.fire_custom`) | before+after | your payload |

Event payloads carry `player`/`entity` records
(`id, name, uuid, op, gamemode, dimension, position, health`),
`block`, `position`, `dimension`, etc. — see the examples.
Handlers that error or exceed the deadline (subprocess, default
250 ms) are logged and count as a strike; 3 strikes auto-disable
the plugin. The event proceeds uncancelled.

Inside a handler you may call the host API; world-mutating calls
are queued and applied right after dispatch, so handlers never
mutate the world mid-event.

## Host API

Same calls in every SDK (typed wrappers where shown in examples;
raw `host_call`/`HostCall` everywhere):

- `log(level, message)` — tagged `[plugin:<id>]` server log
- `server.info`, `players.list` — snapshots
- `broadcast(message)`, `player.send_message`, `player.send_title`,
  `player.kick`, `player.teleport`, `player.give`,
  `player.set_gamemode`, `world.set_block`, `command.dispatch`
  (queued actions)
- `player.has_permission(player, node)`,
  `permissions.grant` / `permissions.revoke` (persisted to
  `plugins/permissions.json`)
- `config.get` — re-reads `config.toml`
- `kv.get` / `kv.set` / `kv.delete` — persisted `data/kv.json`
- `data_dir`
- `scheduler.run_later` / `run_timer` (ticks, 20/s),
  `scheduler.run_async_later` / `run_async_timer` (real-time ms;
  callback still delivered on the tick thread), `scheduler.cancel`
- `services.register(name, version, priority)`,
  `services.call(name, method, payload)` — cross-plugin services,
  JSON payloads, priority-ordered providers
- `events.fire_custom(event, data)` — custom before/after events

Scheduler tasks are owned by the plugin: disable cancels them all.

## Performance

Dispatch is on the tick thread. Hooks check `has_listeners` before
building payloads on hot paths (spawn/damage/inventory), so with no
plugin subscribed the cost is a hash-free scan of the (usually
empty) listener list. Native Rust handlers are direct function
calls; subprocess handlers are one JSON line each way over a pipe.
Measured numbers are in `RELEASE_NOTES.md` (benchmark:
`cargo test --release bench_dispatch -- --ignored --nocapture`).
Payloads are JSON in API 0.1 — not zero-copy; typed Rust events are
parsed from JSON by the SDK. Keep before-handlers fast: they run
inside the 50 ms tick.

## Honest limits (API 0.1)

- No WASM transport yet (Android wasmtime risk); Rust = native.
- No Bukkit/PocketMine plugin compatibility.
- No custom blocks/items/entities (Bedrock clients need packs).
- No packet-level events, no forms/scoreboard/bossbar API yet.
- `inventory.click` payload is opaque; mob-on-mob before-damage
  inside the mob tick is not fired.
- Subprocess plugins need the interpreter/binary on the machine
  (desktop only); native plugins are per-platform builds, trusted,
  and cannot hot-reload.
- Permission grants are name-based (offline mode), like ops.txt.
