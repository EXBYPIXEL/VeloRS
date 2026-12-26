# velors Plugin API (0.1)

Start with [the four-language plugin quickstart and generator](tutorials/plugin-quickstart.md) for a self-contained starter and the high-level Player, World and Inventory helpers.

Write plugins in **Rust (recommended), Python, Go or PHP** with the
same small API surface: register an event handler or a command in a
few lines, no boilerplate.

> **Platform headline: plugins are desktop-only today.** On Android
> there is no Python/PHP interpreter in the APK and exec is
> restricted (subprocess cannot run), native `.so` loading from app
> storage is restricted and unverified on device (guarded off
> unless `VELORS_ALLOW_NATIVE_ANDROID=1`), and the WASM transport
> does not exist yet. The server logs this and keeps running;
> `server.capabilities` reports it to plugins. See
> [Android & WASM](#android--wasm-feasibility).

| Language | Transport | Runs on | Crash isolation | Hot reload |
|---|---|---|---|---|
| Rust | native cdylib, C ABI v1 (`sdk/rust`) | Linux/Windows | ❌ trusted code | ❌ restart |
| Python | subprocess JSON-RPC (`sdk/python/velors.py`) | desktop (python3) | ✅ process | ✅ transactional |
| Go | subprocess JSON-RPC (`sdk/go`) | desktop (binary or `go run`) | ✅ process | ✅ transactional |
| PHP | subprocess JSON-RPC (`sdk/php/Velors.php`) | desktop (php 8+) | ✅ process | ✅ transactional |
| WASM | — | — | — | ❌ not implemented yet |

Subprocess and native plugins are **trusted code** (like Bukkit
jars): they run with the server user's filesystem/network access.
Only install plugins you trust. A native plugin shares the server
address space — a segfault in it kills velors. Declaring
[capabilities](#capabilities) gates the host API surface; it is
not an OS sandbox.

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
        # World read + Bedrock form in two more lines:
        block = self.host_call("world.get_block", x=0, y=64, z=0)
        self.host_call("player.send_form", player=sender.name,
                       title="Hello", content=str(block),
                       buttons=["OK"])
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
        velors.HostCall("player.send_form", map[string]any{
            "player": sender.Name, "title": "Hello",
            "content": "salam!", "buttons": []string{"OK"}})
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
        $this->hostCall("player.send_form", [
            "player" => $sender->name, "title" => "Hello",
            "content" => "salam!", "buttons" => ["OK"]]);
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
    fn on_command(&mut self, ctx: &mut Context, cmd: &CommandContext)
        -> Result<String, String>
    {
        ctx.host_call("player.send_form", serde_json::json!({
            "player": cmd.sender.name, "title": "Hello",
            "content": "salam!", "buttons": ["OK"]}));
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
api = "^0.1"                 # exact, ^, ~, 0.1.x, or ">=0.1, <0.3"
authors = ["EXBY"]
description = "..."
load = "postworld"           # startup|postworld (ordering hint)
provides = ["economy"]       # optional: satisfy others' dependencies

[runtime]
kind = "subprocess"          # subprocess | native | wasm (not yet)
entry = "main.py"            # .py/.php/.go/binary, .so/.dll/.dylib, .wasm
# command = ["python3", "main.py"]   # optional explicit argv
# event_deadline_ms = 250    # per-handler deadline, hard cap 1000

[capabilities]               # see below; absent = legacy unrestricted
chat_send = true
world_read = true
ui_forms = true
kv = true
config = true
scheduler = true

[dependencies]
economy = { required = false }   # load order + missing-dep handling

[[commands]]                 # advertised in AvailableCommands/help
name = "hello"
description = "Say hello"
usage = "/hello [message]"
aliases = ["hi"]
permission = "hello.use"     # checked by the server before dispatch
console = true               # may the server console run it? (default true)
params = ["count:int", "mode:enum(easy|hard):optional",
          "message:message:optional"]  # name:type[:optional]
# types: string int float bool player entity target position
#        blockpos message block item enum(a|b|c)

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
desktop console (`plugins ...`). `/plugins info <id>` shows handler
timing stats, strikes and declared capabilities.

### Typed command args

Args are parsed and validated by the server against the declared
`params` **before** your handler runs. Bad input (`/kit banana`
for `count:int`, a missing required arg, an enum value outside the
list, extra tokens) returns a usage error to the sender and the
handler never runs. `message` consumes the rest of the line joined;
`position`/`blockpos` take 3 coordinates with `~` relative to the
sender; `block`/`item` ids are normalised (`diamond` →
`minecraft:diamond`); `player`/`entity`/`target` must resolve to an
online player when a player snapshot is available. Missing optional
params are `null` in the typed values.

Handlers still receive the raw string `args` list (SDK compat);
typed values ride along as `typed_args` in the subprocess
`command.execute` params and as `sender.typed_args` for native
plugins. Surfacing them as typed SDK parameters is a follow-up —
validation already happens either way.

### Console sender

Plugin commands run from the server console too (sender
`{name: "CONSOLE", op: true, console: true}`), unless the command
sets `console = false` (player-only). Check `sender.name ==
"CONSOLE"` (or the `console` flag where your SDK exposes it)
before player-only actions like sending a form.

### Capabilities

When `[capabilities]` is present, sensitive host calls you did not
declare are denied with a `permission_denied:` error. When it is
absent the plugin is legacy-unrestricted (the load log says so) so
old plugins keep working. Declare only what you use:

`world.read`, `world.write`, `entity.read`, `entity.write`,
`player.read`, `player.write`, `chat.send`, `ui.forms`,
`ui.scoreboard`, `ui.bossbar`, `ui.custom`, `entity.ai`,
`command.dispatch`,
`permissions.admin`, `services`, `scheduler`, `kv`, `config`,
`network`, `filesystem.data`, `filesystem.full`

Table form (`world_read = true`, `ui.forms = true`,
`filesystem = "data"|"full"|"none"`) and list form
(`capabilities = ["world.read", "ui.forms"]`) both work. Unknown
capability names are a manifest error (a typo must not become a
silent denial later). This gates the host API only — trusted
subprocess/native code still has OS-level access.

## Lifecycle & transactional hot reload

`load` (manifest + registration) → `enable` → `disable`.
Dependencies load first; a missing required dependency skips the
plugin with a log line, the server continues. Disabling cancels the
plugin's tasks and unregisters its commands/services (native
listeners stay registered but gated, so disable → enable works;
the library stays mapped). Subprocess plugins get
`lifecycle.shutdown`, then are killed. An `on_enable` error or
timeout fails the enable honestly instead of leaving a
half-enabled plugin.

Hooks: `on_load` / `on_enable` / `on_disable`
(Python/PHP methods, Go `velors.OnEnable(...)`, Rust trait methods).
`on_load` is a synchronous request: host calls inside it are
serviced inline and `on_enable` cannot interleave before it returns.

**Hot reload is transactional** (subprocess): `/plugins reload <id>`
parses/validates the new manifest before touching the running
plugin (a typo aborts, old version keeps running), then swaps. The
running code was staged to a temp copy at load time, so if the new
code fails to load or enable, the old version is reloaded from the
stage (config/KV still point at the real folder) and the broken
files stay on disk for fixing. The reply says `reloaded`,
`aborted … old version still running`, or `rolled back to previous
version`. Handler stats survive reloads. Native plugins cannot
reload without a restart — reported honestly. State handoff is via
KV/config (there is no `on_reload` hook yet); dependent plugins are
not auto-reloaded, but `plugin.reload` / `plugin.disable` /
`plugin.enable` after-events fire so they can react.

## Events

**Before** events are cancellable and mutable, dispatched in
priority order `lowest → low → normal → high → highest → monitor`
(later wins; monitor is observe-only), with per-handler
`ignore_cancelled`. **After** events are observe-only. Priorities
also accept numeric `0`–`5`.

The canonical catalog has **223 builtin events**
(Paper + PocketMine-MP audit, BH lane19: player 63, block 36,
entity 55, inventory 20, world 18, server 12, vehicle 8,
hanging 2, plugin 4, form 1, permission 2, service 2), defined
once in `src/plugins.rs` (`EVENT_CATALOG`) and introspectable at
runtime: `events.list` / `events.info` host calls, or `/plugins
events [category]` in game/console. Every event also resolves
from its Paper/PocketMine class name (`PlayerSwapHandItemsEvent`,
`DataPacketReceiveEvent`, `VehicleEnterEvent`, …; 243 aliases).

**102 of the 223 are wired today, per phase** (✅ below,
`WIRED_PHASES` in `src/plugins.rs`; counts re-derived
2026-12-16 from `EVENT_CATALOG` / `WIRED_PHASES` /
`NEXT_WAVE_EVENTS` — `event_counts()` derives
`(223, 102, 5, 116)`): 56 fire before+after, 9 before-only
(their after-handlers do not fire yet — e.g. `player.move`),
and 37 after-only (their before-handlers cannot cancel yet —
e.g. `entity.death`). That is **not** 102 fully wired events:
25 of the 102 are partial-phase (8 of the 9 before-only and
17 of the 37 after-only have a second catalog phase that does
not fire yet; the other 1 + 20 are catalog-single-phase), and
16 of the 56 before+after events (`entity.potion_effect`,
`entity.regain_health`, `entity.teleport`, `player.exp_change`,
`player.food_change`, `player.velocity`, `server.broadcast`,
`server.command`, `server.shutdown`, `world.save`,
`world.thunder_change`, `world.time_skip`, `entity.lightning`,
`entity.item_spawn`, `entity.motion`, `world.time_change`)
fire **only at their `plugins.rs` host-call gate** — the
natural in-game path named in their Wiring column does not
fire them yet, so do not describe those 16 as fully wired
(`world.weather_change` / `world.explosion` / `entity.despawn`
likewise gate their before phase at the host call; only their
after phase fires on the natural `server.rs` path). Of the
102, 71 fire from `server.rs` trigger sites and 31 never do:
those 16 at the host-call gate, 9 internally in `plugins.rs`
(plugin/form/permission/service), and 6 snapshot/load-only
(`player.level_change`, `entity.gliding_toggle`,
`entity.swim_toggle`, `player.swap_hand_items`, `world.load`,
`server.load`). Only 64
of the 189 catalog-cancellable events are cancellable today
(a before phase is wired; the 65th before-wired event,
`server.shutdown`, is not cancellable). The other 121 are
unwired: 5 queued in `NEXT_WAVE_EVENTS` plus 116 not yet
queued (vehicle 0/8 and hanging 0/2 are untouched). None of
the 102 is phone-proven yet — the count is a phase-table /
fire-site audit, not an in-game guarantee. `events.info`
exposes this as `wired_phases`,
`/plugins events` prints `wired:before|after`, and registering a
handler for an unwired phase logs a warning naming the wired
phases — never a silent dead handler. The rest already dispatch
end-to-end through
the plugin bus (registration, priorities, cancellation, mutation
rules, all four SDKs) and fire as soon as the exact `server.rs`
hook in the table lands — registering one logs that it is not
wired yet, never a silent dead handler. Do not claim a ❌ event
works in game until its hook is in and phone-tested.

Naming is consistent across Rust/Python/Go/PHP: register the
canonical `category.action` name, a Paper/PocketMine class name
(`PlayerMoveEvent`, `AsyncPlayerChatEvent`,
`EntityDamageByEntityEvent`), or `player_move` — all resolve to
the same event. Wildcards work too: `player.*` or `*` (the real
name is in `data._event`; every payload also carries `_phase`
and `_cancellable`). Names outside the catalog are custom events
(fire with `events.fire_custom`, namespaced like
`myplugin.thing`); `fire_custom` refuses builtin names so a
plugin cannot spoof `player.join`.

Mutation rules for builtin before-events: only the **Mutable**
fields in the table (plus `cancelled` when cancellable) may
change; identity fields (`player`, `entity`, `position`, …) are
restored after each handler. Non-cancellable events force
`cancelled=false`. Custom events keep free-form payloads.
Payload position pairs are `from_position`/`to_position`
(`from` is a Python keyword).

### Examples (same event, four SDKs)

```python
@on("player.move", priority="high")
def region_guard(self, e):
    if e.to_position["x"] > 1000:
        e.cancelled = True
        e.player.send_message("border!")
@on("inventory.craft")
def no_diamonds(self, e):
    if e.result == "minecraft:diamond":
        e.cancelled = True
```

```go
velors.OnOpts("player.move", velors.EventOpts{Priority: "high"},
    func(e *velors.Event) {
        if to, ok := e.Data["to_position"].(map[string]any); ok &&
            to["x"].(float64) > 1000 {
            e.Data["cancelled"] = true
        }
    })
```

```php
#[On("player.move", priority: "high")]
public function regionGuard($e): void {
    if ($e->to_position["x"] > 1000) $e->cancelled = true;
}
```

```rust
const EVENTS: &'static [EventSpec] =
    &[EventSpec::before("player.move"),
      EventSpec::before("inventory.craft")];
fn on_event(&mut self, ctx: &mut Context, e: &mut GenericEvent) {
    if e.name == "player.move"
        && e.data["to_position"]["x"].as_f64().unwrap_or(0.0) > 1000.0
    {
        e.data["cancelled"] = serde_json::json!(true);
    }
}
```

(Rust typed helpers exist for chat/join/block; every other event
arrives via `on_event`/`GenericEvent` with the same JSON payload
the other SDKs see. Typed per-event Rust structs are a follow-up,
not a different API.)

### Next-wave events (5 queued, all class X)

`NEXT_WAVE_EVENTS` in `src/plugins.rs` is down to the last 5
catalog events that dispatch through the bus today but do
not fire in game yet — all class X: `entity.projectile_hit`,
`entity.transform`, `inventory.smelt`, `inventory.brew`,
`inventory.move_item`. Their decision points live in
`entities.rs`/`containers.rs` tick code, so a cancellable
before-phase for each needs a new gate/effect channel out of
that tick code, and claiming one from a `server.rs`-only hook
would be false; none of the 5 occurs in `server.rs`,
`entities.rs` or `containers.rs` yet (audit:
`docs/SUPERVISOR_C2_PLUGINS_AUDIT2.md` §3). They count toward
the 121 unwired, not the 102 wired, until a verified hook and
a `WIRED_PHASES` row land in the same change. (Three former
X events — `entity.tame`, `entity.leash`, `entity.unleash` —
were promoted after-only; their before phase is still owed,
see their Wiring rows. `entity.combust` is wired for players
only; mob ignition is still X.) Payload builders
(`player_event_payload`, `block_event_payload`,
`entity_event_payload`, `inventory_event_payload`,
`world_event_payload`, `server_event_payload`, `pos_json`,
`item_json`) and the validated outcome applier
(`event_outcome(...).cancelled / .i64_or / .f64_or / .str_or /
.pos_or / .velocity_or / .str_list_or`) are ready on the
`plugins.rs` side; outcome extraction only honours
catalog-mutable fields and clamps counts/velocity/positions,
so a handler cannot push NaN or a 10⁹ count into the server.
What is missing for the 5 is the tick-code channel, not the
dispatch. Registering a ❌ event
still logs "not wired yet" — do not claim it works in game
until its hook is in and phone-tested.

Example plugin (`inventory.craft` and `player.chat` are wired
before+after today — craft cancel is honoured, its result
rewrite is not yet, see the Wiring row; `player.food_change`
and `entity.potion_effect` are wired at the host-call gate
only, so they fire when a plugin host call triggers them,
not yet on natural eating/potion use):

```python
from velors import Plugin, on

class Guard(Plugin):
    @on("inventory.craft")            # wired before+after
    def no_diamonds(self, e):
        if e.result == "minecraft:diamond":
            e.cancelled = True
            e.player.send_message("diamond crafting is off")

    @on("player.food_change")         # host-call gate only
    def never_starve(self, e):
        if e.food < 6:
            e.food = 6                # mutable, clamped server-side

    @on("entity.potion_effect")       # host-call gate only
    def no_poison(self, e):
        if e.effect == "poison":
            e.cancelled = True

    @on("player.chat")                # wired today
    def animate(self, e):
        if e.message == "wave":
            # Bedrock /playanimation as a host call (wave2-C):
            self.host_call("player.play_animation",
                           player=e.player.name,
                           animation="crit")
```

#### player (63)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `player.pre_login` | before | yes | `kick_message` | player{name,uuid,address}, kick_message | AsyncPlayerPreLoginEvent / PlayerPreLoginEvent | ✅ before | WIRED(before only) server.rs handle_login before accept; cancelled=kick; after phase NOT fired yet |
| `player.login` | before+after | yes | `kick_message` | player, kick_message | PlayerLoginEvent | ✅ after | WIRED(after only) server.rs handle_login after pre_login passes, before spawn packets; before phase NOT fired yet, so cancel/kick_message rewrite NOT honoured today (use player.pre_login to kick) |
| `player.join` | before+after | yes | `join_message` | player, join_message | PlayerJoinEvent | ✅ before\|after | WIRED server.rs spawn path; before cancelled=kick, after observe |
| `player.quit` | after | no | `quit_message` | player, reason, quit_message | PlayerQuitEvent | ✅ after | WIRED server.rs disconnect; after only (quit_message advisory until broadcast hook reads it) |
| `player.kick` | before+after | yes | `reason`, `kick_message` | player, reason, kick_message, source | PlayerKickEvent | ✅ before\|after | WIRED server.rs disconnect()/kick paths + apply_plugin_action player.kick before+after: cancelled=do not disconnect (except shutdown) |
| `player.chat` | before+after | yes | `message`, `format`, `recipients` | player, message, format, recipients | AsyncChatEvent/AsyncPlayerChatEvent / PlayerChatEvent | ✅ before\|after | WIRED server.rs handle_chat; message rewrite + cancelled honoured |
| `player.command` | before+after | yes | `command` | player, command | PlayerCommandPreprocessEvent / PlayerCommandPreprocessEvent | ✅ before\|after | WIRED server.rs handle_command_request before+after; cancelled=do not run, command rewrite |
| `player.move` | before+after | yes | `to_position` | player, from_position, to_position, on_ground | PlayerMoveEvent / PlayerMoveEvent | ✅ before | WIRED(before only) server.rs handle_move/handle_auth_input: gate has_listeners (hot path), fires when block coords change, cancelled=snap back to from (teleport packet), to_position rewrite=redirect; after phase NOT fired yet |
| `player.teleport` | before+after | yes | `to_position`, `cause` | player, from_position, to_position, cause | PlayerTeleportEvent / EntityTeleportEvent | ✅ before\|after | WIRED server.rs teleport() + portal travel + apply_plugin_action player.teleport before+after: cancelled=stay, to_position rewrite=retarget |
| `player.dimension_change` | before+after | yes | `to_dimension`, `to_position` | player, from_dimension, to_dimension, to_position | PlayerChangedWorldEvent / PlayerDimensionChangeEvent | ✅ before\|after | WIRED server.rs change_dimension/travel_*_portal before dimension packets (cancelled=abort travel; stagger heavy packets, black-screen rule) + plugins.rs snapshot dimension diff after (from_dimension/to_dimension/to_position, source=snapshot; first sighting, missing/out-of-range dimension and brief double-hops between refreshes fire nothing/coalesce; cause is NOT in the snapshot payload) |
| `player.gamemode_change` | before+after | yes | `gamemode` | player, from_gamemode, gamemode, cause | PlayerGameModeChangeEvent / PlayerGameModeChangeEvent | ✅ before\|after | WIRED server.rs set_gamemode + apply_plugin_action player.set_gamemode before+after; cancelled=keep old mode, gamemode rewrite |
| `player.death` | before+after | yes | `death_message`, `keep_inventory`, `keep_level`, `drops`, `xp_drop` | player, cause, killer, death_message, keep_inventory, keep_level, drops, xp_drop | PlayerDeathEvent / PlayerDeathEvent | ✅ before\|after | WIRED server.rs kill_player before+after; cancelled=survive, honour keep_*/drops/death_message |
| `player.respawn` | before+after | yes | `position`, `dimension` | player, position, dimension, bed_spawn | PlayerRespawnEvent / PlayerRespawnEvent | ✅ after | WIRED(after only) server.rs handle_respawn; before phase NOT fired yet, so position/dimension rewrite and cancel NOT honoured today |
| `player.interact` | before+after | yes | `item` | player, action, block, position, face, item, hand | PlayerInteractEvent / PlayerInteractEvent | ✅ before | WIRED(before only) server.rs interact_block/try_hand_block/handle_block_action (use + attack air/block): cancelled=no interaction; gate has_listeners; after phase NOT fired yet |
| `player.interact_entity` | before+after | yes | — | player, entity, position, hand | PlayerInteractEntityEvent / PlayerInteractEntityEvent | ✅ before | WIRED(before only) server.rs interact_mob (trade/mount/feed/shear/leash entry); cancelled=no interact; after phase NOT fired yet |
| `player.item_use` | before+after | yes | `item` | player, item, hand | PlayerItemConsumeEvent(pre)/PlayerUseItemEvent | ✅ before | WIRED(before only) server.rs use_item_air/handle_use_item_data start; cancelled=do not start use; after phase NOT fired yet |
| `player.item_consume` | before+after | yes | `item` | player, item | PlayerItemConsumeEvent / PlayerItemConsumeEvent | ✅ before | WIRED(before only) server.rs complete_eating + potion drink finish; cancelled=no effect, item kept; after phase NOT fired yet |
| `player.item_drop` | before+after | yes | `item`, `count` | player, item, count | PlayerDropItemEvent / PlayerDropItemEvent | ✅ after | WIRED(after only) server.rs drop_item (Q + inventory drop); before phase NOT fired yet, so cancel/item/count rewrite NOT honoured today |
| `player.item_pickup` | before+after | yes | `count` | player, item, count, entity_id | EntityPickupItemEvent / EntityItemPickupEvent | ✅ after | WIRED(after only) server.rs try_pickup_item after merge into inventory; before phase NOT fired yet, so cancel/count rewrite NOT honoured today |
| `player.held_item_change` | before+after | yes | `slot` | player, from_slot, slot | PlayerItemHeldEvent / PlayerItemHeldEvent | ✅ before\|after | WIRED server.rs set_selected_slot (MobEquipment packet) before+after; cancelled=resync old slot |
| `player.bed_enter` | before+after | yes | — | player, position | PlayerBedEnterEvent | ✅ before\|after | WIRED server.rs bed interact before begin_sleep (cancelled=no sleep; respawn point already set) + after; plugins.rs snapshot pose.sleeping edge also fires after, duplicate-after guard delivers one (server wrapper snapshots first, so the snapshot payload may win until claim_server_after is justified) |
| `player.bed_leave` | after | no | — | player, position | PlayerBedLeaveEvent | ✅ after | WIRED(after only) server.rs wake_player + damage wake (position=bed, reason) and plugins.rs snapshot pose.sleeping edge for wake causes outside those funnels; duplicate-after guard delivers one per wake |
| `player.sneak_toggle` | before+after | yes | `sneaking` | player, sneaking | PlayerToggleSneakEvent / PlayerToggleSneakEvent | ✅ before\|after | WIRED server.rs handle_auth_input sneak edge before+after (cancelled/rewrite back restores old state + resync); plugins.rs snapshot pose.sneaking edge also fires after, duplicate-after guard delivers one |
| `player.sprint_toggle` | before+after | yes | `sprinting` | player, sprinting | PlayerToggleSprintEvent / PlayerToggleSprintEvent | ✅ before\|after | WIRED server.rs handle_auth_input sprint edge before+after (cancelled/rewrite back restores old state + resync); plugins.rs snapshot pose.sprinting edge also fires after, duplicate-after guard delivers one |
| `player.flight_toggle` | before+after | yes | `flying` | player, flying | PlayerToggleFlightEvent / PlayerToggleFlightEvent | ✅ before\|after | WIRED server.rs set_flying after flight_allowed gate, before assign; cancelled/flying rewrite to current state=keep state + resend abilities; after with final state |
| `player.exp_change` | before+after | yes | `amount` | player, amount | PlayerExpChangeEvent / PlayerExperienceChangeEvent | ✅ before\|after | WIRED plugins.rs player.add_xp host call (amount/value XP points only; level-form add_xp and orb/command gains NOT fired yet); amount rewrite + cancelled honoured before queueing, after=queued not yet applied |
| `player.level_change` | after | no | — | player, old_level, new_level | PlayerLevelChangeEvent | ✅ after | WIRED(after only) plugins.rs set_snapshot xp_level diff (player_json_full feed; covers orb/command/plugin gains once the snapshot refreshes, intermediate levels between snapshots coalesce, join/restore first sighting NOT fired); a direct server.rs xp funnel hook is NOT fired yet |
| `player.food_change` | before+after | yes | `food`, `saturation` | player, food, saturation, cause | FoodLevelChangeEvent / PlayerExhaustionEvent | ✅ before\|after | WIRED plugins.rs player.set_food + player.set_saturation host calls; food/saturation rewrite + cancelled honoured before queueing, after=queued; survival tick/eating paths NOT fired yet |
| `player.fish` | before+after | yes | `catch`, `xp` | player, state, catch, xp, hook_position | PlayerFishEvent | ✅ before\|after | WIRED server.rs reel_fishing after loot roll, before spawn; cancelled=no catch (hook removal + rod damage still happen), catch rewrite honoured when it names an item, xp rewrite NOT honoured yet |
| `player.enchant` | before+after | yes | `enchants`, `cost` | player, item, enchants, cost, position | EnchantItemEvent | ✅ before\|after | WIRED server.rs handle_station_request enchanting arm before consume/deduct; cancelled=no enchant + resync, cost rewrite honoured, enchants rewrite NOT honoured yet |
| `player.trade` | before+after | yes | `result`, `cost` | player, villager, result, cost | VillagerTradeEvent/PlayerTradeEvent | ✅ before\|after | WIRED server.rs execute_trade_for after can_pay, before execute_trade; cancelled=refuse trade, result/cost rewrites NOT honoured yet (v1 cancel-only) |
| `player.sign_edit` | before+after | yes | `lines` | player, position, lines, side | SignChangeEvent / SignChangeEvent | ❌ | server.rs sign block-actor update packet handler; lines rewrite (filter), cancelled=keep old text |
| `player.book_edit` | before+after | yes | `title`, `pages` | player, item, title, pages, signing | PlayerEditBookEvent | ❌ | server.rs book edit packet handler; cancelled=discard edit |
| `player.bucket_fill` | before+after | yes | `item` | player, block, position, item | PlayerBucketFillEvent | ✅ before\|after | WIRED server.rs try_item_on_block BucketFill arm + try_cauldron fill arm before set_block/replace_held; cancelled=no fill, item rewrite honoured at the item-on-block site only |
| `player.bucket_empty` | before+after | yes | `block` | player, block, position, item | PlayerBucketEmptyEvent | ✅ before\|after | WIRED server.rs BucketEmpty/mob-bucket arm + fluid placement + try_cauldron empty arm before place/replace_held; cancelled=no place, block rewrite honoured at the mob-bucket site only |
| `player.portal` | before+after | yes | `to_position`, `to_dimension` | player, from_position, to_position, to_dimension, portal_type | PlayerPortalEvent | ✅ before\|after | WIRED server.rs gate_portal before change_dimension (fires before player.dimension_change, sends no packets so heavy-packet stagger is untouched); cancelled=stay + portal cooldown, to_position/to_dimension rewrites honoured (dimension clamped 0..=2); after via fire_portal_after |
| `player.animation` | before+after | yes | `animation` | player, animation | PlayerAnimationEvent / PlayerAnimationEvent | ✅ before | WIRED(before only) server.rs swing_arm + animate packet + plugins.rs player.play_animation host call (cancelled=do not queue/broadcast, animation rewrite honoured at the host-call site when revalidated as a known animation); after phase NOT fired yet |
| `player.velocity` | before+after | yes | `velocity` | player, velocity, cause | PlayerVelocityEvent | ✅ before\|after | WIRED plugins.rs player.set_velocity host call; velocity rewrite (clamped +-100) + cancelled honoured before queueing, after=queued; knockback_player path NOT fired yet |
| `player.resource_pack_status` | after | no | — | player, status, pack_id | PlayerResourcePackStatusEvent / PlayerResourcePackResponseEvent | ✅ after | WIRED(after only) server.rs resource-pack response dispatch after the status match (pack_id=null, no packs served; never delays send_pre_spawn/heavy stagger) |
| `player.input` | after | no | — | player, input_flags | PlayerInputEvent (PocketMine) | ❌ | server.rs handle_auth_input after apply; after-only, gate has_listeners (per-tick hot path) |
| `player.advancement_done` | after | no | — | player, advancement | PlayerAdvancementDoneEvent | ❌ | server.rs advancement award path after grant |
| `player.statistic_increment` | before+after | yes | `amount` | player, statistic, amount, previous_value | PlayerStatisticIncrementEvent | ❌ | server.rs statistic increment paths; cancelled=no increment, amount rewrite |
| `player.recipe_discover` | before+after | yes | — | player, recipe | PlayerRecipeDiscoverEvent | ❌ | server.rs recipe unlock (craft/pickup) before unlock packet; cancelled=stay locked |
| `player.egg_throw` | before+after | yes | `num_hatches`, `hatching_type` | player, egg, num_hatches, hatching_type | PlayerEggThrowEvent | ❌ | server.rs egg projectile hit in tick_entities; cancelled=no hatch |
| `player.shear_entity` | before+after | yes | — | player, entity, item | PlayerShearEntityEvent | ❌ | server.rs interact_mob shear entry; cancelled=no shear, item kept |
| `player.riptide` | before+after | yes | `velocity` | player, item, velocity | PlayerRiptideEvent | ❌ | server.rs trident riptide release; velocity rewrite, cancelled=no launch |
| `player.swap_hand_items` | before+after | yes | `main_hand`, `off_hand` | player, main_hand, off_hand | PlayerSwapHandItemsEvent | ✅ after | WIRED(after only) plugins.rs snapshot inventory hand diff (selected-slot stack and offhand stack exchange exactly, both occupied, same selected slot; covers right-click shield/totem equip + manual inventory swaps once the snapshot refreshes); before phase NOT fired yet, so cancel/main_hand/off_hand rewrites NOT honoured today, and empty-hand swaps, identical stacks and double-swaps between refreshes are NOT fired |
| `player.item_mend` | before+after | yes | `repair_amount` | player, item, repair_amount, xp_orb | PlayerItemMendEvent | ❌ | server.rs xp orb pickup mending path; cancelled=xp to bar instead |
| `player.harvest_block` | before+after | yes | `items` | player, block, position, items | PlayerHarvestBlockEvent | ❌ | server.rs crop harvest (right-click ripe crop); items rewrite, cancelled=no harvest |
| `player.spawn_change` | before+after | yes | `spawn_position`, `dimension` | player, spawn_position, dimension, cause | PlayerSpawnChangeEvent | ❌ | server.rs bed/anchor spawn set + set_spawn action; cancelled=keep old spawn |
| `player.allow_flight_change` | before+after | yes | `allowed` | player, allowed, cause | PlayerAllowFlightChangeEvent | ❌ | server.rs gamemode/ability allow-flight edge before abilities packet; cancelled=keep |
| `player.locale_change` | after | no | — | player, locale | PlayerLocaleChangeEvent | ❌ | server.rs login/client-settings locale after apply |
| `player.chunk_load` | after | no | — | player, chunk, dimension | PlayerChunkLoadEvent | ❌ | server.rs chunk send to player (join/move streaming); after only, gate has_listeners |
| `player.chunk_unload` | after | no | — | player, chunk, dimension | PlayerChunkUnloadEvent | ❌ | server.rs chunk forget packet to player; after only, gate has_listeners |
| `player.spectate_entity` | before+after | yes | `target` | player, target | PlayerStartSpectatingEntityEvent | ❌ | server.rs spectator target set; cancelled=stay free, target rewrite |
| `player.stop_spectating` | before+after | yes | — | player, target | PlayerStopSpectatingEntityEvent | ❌ | server.rs spectator target clear; cancelled=keep spectating |
| `player.hide_entity` | before+after | yes | — | player, entity | PlayerHideEntityEvent | ❌ | server.rs per-player entity hide (vanish) before remove packet; cancelled=stay visible |
| `player.show_entity` | before+after | yes | — | player, entity | PlayerShowEntityEvent | ❌ | server.rs per-player entity show before add packet; cancelled=stay hidden |
| `player.transfer` | before+after | yes | `address`, `port` | player, address, port | PlayerTransferEvent (PocketMine) | ❌ | server.rs transfer packet send (proxy move); cancelled=stay, address/port rewrite |
| `player.creation` | before+after | yes | `display_name` | player, display_name | PlayerCreationEvent (PocketMine) | ❌ | server.rs handle_login player record creation; display_name rewrite |
| `player.data_save` | after | no | — | player | PlayerDataSaveEvent (PocketMine) | ❌ | server.rs save_all_players per-player write after save |
| `player.exhaustion` | before+after | yes | `amount` | player, amount, cause | PlayerExhaustionEvent (PocketMine) | ❌ | server.rs survival exhaustion add (sprint/jump/damage); amount rewrite |
| `player.armor_stand_manipulate` | before+after | yes | `item` | player, entity, slot, item | PlayerArmorStandManipulateEvent | ❌ | server.rs interact_mob armor-stand equip/take; cancelled=no swap |

#### block (36)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `block.break` | before+after | yes | `drop_items`, `xp_drop` | player, block, position, dimension, drop_items, xp_drop, tool | BlockBreakEvent / BlockBreakEvent | ✅ before\|after | WIRED server.rs break_block; cancelled + drop_items honoured |
| `block.place` | before+after | yes | `block` | player, block, position, dimension, against, face, item | BlockPlaceEvent / BlockPlaceEvent | ✅ before\|after | WIRED server.rs place path before+after; cancelled honoured, block rewrite NOT honoured yet (integrator TODO) |
| `block.damage` | before+after | yes | `progress` | player, block, position, progress | BlockDamageEvent / BlockDamageEvent | ✅ before\|after | WIRED server.rs attack_block start only (progress 0, never per tick); cancelled=stop_break + crack resync, progress rewrite clamped 0..1 as initial progress; after with final progress |
| `block.interact` | before+after | yes | — | player, block, position, face, item | PlayerInteractEvent(block) / PlayerInteractEvent | ✅ after | WIRED(after only) server.rs interact_block entry (doors/buttons/containers); cannot cancel today (before phase NOT fired; player.interact before can). Fires alongside player.interact |
| `block.form` | before+after | yes | `block` | block, position, dimension, cause | BlockFormEvent | ❌ | server.rs tick_weather_cycle snow/ice + concrete powder water; cancelled=no form |
| `block.fade` | before+after | yes | — | block, position, dimension | BlockFadeEvent | ❌ | server.rs ice/snow melt in tick_block_engines; cancelled=keep block |
| `block.grow` | before+after | yes | `block` | block, position, dimension, cause | BlockGrowEvent / BlockGrowEvent | ❌ | server.rs crop/sapling growth + grow_tree_at; cancelled=no growth |
| `block.spread` | before+after | yes | `block` | block, source, position, dimension | BlockSpreadEvent / BlockSpreadEvent | ❌ | server.rs grass/mycelium/fire spread in block tick; cancelled=no spread |
| `block.burn` | before+after | yes | — | block, position, dimension | BlockBurnEvent | ❌ | server.rs fire tick destroying block; cancelled=block survives |
| `block.ignite` | before+after | yes | `cause` | block, position, dimension, cause, player | BlockIgniteEvent | ❌ | server.rs try_ignite_portal/fire aspect/lava ignite; cancelled=no fire |
| `block.explode` | before+after | yes | `blocks`, `yield` | block, position, dimension, blocks, yield | BlockExplodeEvent / BlockExplodeEvent | ❌ | server.rs explode() for bed/anchor/respawn explosion; blocks rewrite=protected set, cancelled=no block damage |
| `block.piston_extend` | before+after | yes | `blocks` | position, direction, blocks, dimension | BlockPistonExtendEvent | ❌ | redstone.rs piston push via server.rs tick_block_engines; cancelled=piston stalls |
| `block.piston_retract` | before+after | yes | `blocks` | position, direction, blocks, dimension | BlockPistonRetractEvent | ❌ | redstone.rs piston pull (sticky) via server.rs; cancelled=stall |
| `block.dispense` | before+after | yes | `item` | block, position, item, velocity | BlockDispenseEvent | ✅ after | WIRED(after only) server.rs dispense_from after dispense_one committed; before phase NOT fired yet, so cancel/item rewrite NOT honoured today (needs containers.rs peek-then-commit) |
| `block.redstone_change` | before+after | yes | `new_current` | block, position, old_current, new_current | BlockRedstoneEvent | ❌ | redstone.rs power change notify via server.rs; new_current rewrite; gate has_listeners (hot) |
| `block.leaves_decay` | before+after | yes | — | block, position, dimension | LeavesDecayEvent | ❌ | server.rs leaf decay in block tick; cancelled=keep leaves |
| `block.fertilize` | before+after | yes | — | player, block, position, item | BlockFertilizeEvent | ✅ before\|after | WIRED server.rs bonemeal arm in try_item_on_block before bonemeal_use (pass targets never fire); cancelled=no growth, item kept |
| `block.fluid_flow` | before+after | yes | `block` | block, from_position, to_position, dimension | BlockFromToEvent / LiquidFlowEvent | ❌ | server.rs fluid tick; cancelled=no flow; gate has_listeners (very hot) |
| `block.physics` | before+after | yes | — | block, position, dimension | BlockPhysicsEvent | ❌ | server.rs notify_block_changed gravity/support checks; cancelled=skip physics; gate has_listeners (very hot) |
| `block.drop_item` | before+after | yes | `drops` | block, position, dimension, drops, player | BlockDropItemEvent | ✅ before\|after | WIRED server.rs break_block drop loop (full list known, after block.break before, before spawning); cancelled=no drops, drops rewrite=item names at count 1 each (unchanged list keeps original counts); other drop sources NOT fired yet |
| `block.container_open` | before+after | yes | — | player, block, position, container_type | InventoryOpenEvent(container) | ✅ after | WIRED(after only) server.rs open_container; cannot cancel today (before phase NOT fired; inventory.open before can) |
| `block.can_build` | before+after | yes | `buildable` | player, block, position, buildable | BlockCanBuildEvent | ❌ | server.rs place path buildability check; buildable rewrite (protection plugins) |
| `block.multi_place` | before+after | yes | `blocks` | player, blocks, position, item | BlockMultiPlaceEvent | ❌ | server.rs bed/door/tall-plant two-block place; cancelled=no part placed |
| `block.cauldron_level_change` | before+after | yes | `level` | block, position, dimension, level, cause, player | CauldronLevelChangeEvent | ❌ | server.rs try_cauldron fill/drain + rain drip; level rewrite |
| `block.note_play` | before+after | yes | `note` | block, position, dimension, note, instrument | NotePlayEvent | ❌ | server.rs note block play (interact/redstone); note rewrite, cancelled=silent |
| `block.furnace_burn` | before+after | yes | `burn_time` | position, dimension, fuel, burn_time | FurnaceBurnEvent | ❌ | server.rs tick_containers furnace fuel consume; burn_time rewrite, cancelled=no burn |
| `block.furnace_extract` | before+after | yes | `xp` | player, position, dimension, item, xp | FurnaceExtractEvent | ❌ | server.rs furnace result take; xp rewrite, cancelled=no take |
| `block.furnace_start_smelt` | before+after | yes | `total_cook_time` | position, dimension, input, total_cook_time | FurnaceStartSmeltEvent | ❌ | server.rs tick_containers smelt start; total_cook_time rewrite |
| `block.cook` | before+after | yes | `result` | position, dimension, input, result | BlockCookEvent | ❌ | server.rs tick_containers cook finish (furnace/campfire/smoker); result rewrite |
| `block.bell_ring` | before+after | yes | — | block, position, dimension, player, direction | BellRingEvent | ❌ | server.rs bell interact/projectile hit; cancelled=no ring |
| `block.flower_pot_manipulate` | before+after | yes | `item` | player, block, position, item, placing | PlayerFlowerPotManipulateEvent | ❌ | server.rs flower pot interact; cancelled=no insert/take |
| `block.beacon_effect` | before+after | yes | `effect`, `duration`, `amplifier` | block, position, dimension, player, effect, duration, amplifier | BeaconEffectEvent | ❌ | server.rs beacon effect apply tick; effect/duration rewrite |
| `block.sponge_absorb` | before+after | yes | `blocks` | block, position, dimension, blocks | SpongeAbsorbEvent | ❌ | server.rs sponge place water absorb; blocks rewrite=kept water |
| `block.crafter_craft` | before+after | yes | `result` | position, dimension, result, recipe | CrafterCraftEvent | ❌ | server.rs crafter redstone craft; result rewrite, cancelled=no craft |
| `block.update` | before+after | yes | — | block, position, dimension | BlockUpdateEvent (PocketMine) | ❌ | server.rs notify_block_changed entry; cancelled=skip neighbour update; gate has_listeners (very hot) |
| `block.sculk_bloom` | before+after | yes | — | block, position, dimension, charge | SculkBloomEvent | ❌ | server.rs sculk catalyst bloom; cancelled=no spread |

#### entity (55)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `entity.spawn` | before+after | yes | `position`, `entity_type` | entity, entity_type, position, dimension, reason | EntitySpawnEvent/CreatureSpawnEvent / EntitySpawnEvent | ✅ before\|after | WIRED server.rs spawn_mob; cancelled honoured |
| `entity.despawn` | before+after | yes | `reason` | entity, reason | EntityRemoveEvent / EntityDespawnEvent | ✅ before\|after | WIRED server.rs remove_mob/despawn tick after + plugins.rs entity.remove host call before (cancelled=do not queue removal; known-player ids queue ungated as the applier refuses them; reason rewrite rides the queued action but the applier does NOT honour it yet); natural despawn before phase NOT fired yet |
| `entity.death` | before+after | yes | `drops`, `xp_drop` | entity, cause, killer, drops, xp_drop | EntityDeathEvent / EntityDeathEvent | ✅ after | WIRED(after only) server.rs mob death; before phase NOT fired yet, so cancel/drops/xp_drop rewrite NOT honoured today |
| `entity.damage` | before+after | yes | `amount`, `cause` | entity, player, amount, cause, damager, projectile | EntityDamageByEntityEvent/EntityDamageEvent / EntityDamageEvent | ✅ before\|after | WIRED server.rs player_attack_mob + damage_player before+after (player-involved damage only); mob-on-mob damage NOT fired yet (needs event queue out of mob tick) |
| `entity.regain_health` | before+after | yes | `amount` | entity, amount, cause | EntityRegainHealthEvent / EntityRegainHealthEvent | ✅ before\|after | WIRED plugins.rs entity.heal host call; amount rewrite + cancelled honoured before queueing, after=queued; regen/natural heal paths NOT fired yet |
| `entity.target` | before+after | yes | `target` | entity, target, cause | EntityTargetEvent / EntityTargetEvent | ❌ | entities.rs AI target acquire -> server.rs event queue; cancelled=no aggro, target rewrite |
| `entity.teleport` | before+after | yes | `to_position` | entity, from_position, to_position, cause | EntityTeleportEvent / EntityTeleportEvent | ✅ before\|after | WIRED plugins.rs entity.teleport host call (skipped for a snapshot-known player id, whose entity.* action server.rs refuses); to_position rewrite + cancelled honoured before queueing, after=queued; enderman/chorus/portal mob teleports NOT fired yet |
| `entity.portal` | before+after | yes | `to_position`, `to_dimension` | entity, from_position, to_position, to_dimension | EntityPortalEvent | ❌ | server.rs tick_portals for mobs/items; cancelled=stay |
| `entity.explode` | before+after | yes | `blocks`, `yield`, `radius` | entity, position, dimension, blocks, radius, yield | EntityExplodeEvent / EntityExplodeEvent | ❌ | server.rs explode()/prime_tnt detonation; blocks rewrite, cancelled=no block damage |
| `entity.projectile_launch` | before+after | yes | `velocity`, `projectile_type` | entity, shooter, projectile_type, velocity | ProjectileLaunchEvent / ProjectileLaunchEvent | ✅ before\|after | WIRED server.rs throw_projectile (player-thrown) + mob/dispenser SpawnProjectile site before push; cancelled=no launch (sentinel id 0, callers audited), velocity/projectile_type rewrites honoured at the player site |
| `entity.projectile_hit` | before+after | yes | — | entity, shooter, hit_entity, hit_block, position | ProjectileHitEvent / ProjectileHitEvent | ❌ | server.rs projectile collision in tick_entities; cancelled=no hit effect |
| `entity.shoot_bow` | before+after | yes | `force`, `arrow` | entity, bow, arrow, force | EntityShootBowEvent | ✅ before\|after | WIRED server.rs release_item bow arm (crossbow excluded) before arrow consumption/throw_projectile; cancelled=arrow kept, force rewrite clamped 0..1, arrow rewrite NOT honoured yet |
| `entity.tame` | before+after | yes | `owner` | entity, owner, player | EntityTameEvent | ✅ after | WIRED(after only) server.rs interact_mob owner pre/post diff; before phase NOT fired yet, so cancel/owner rewrite NOT honoured today (decision inside entities::interact_mob, needs entities gate channel) |
| `entity.breed` | before+after | yes | `baby` | entity, mother, father, breeder, baby, xp | EntityBreedEvent | ❌ | entities.rs breeding -> server.rs spawn baby; cancelled=no baby |
| `entity.transform` | before+after | yes | — | entity, from_type, to_type, cause | EntityTransformEvent | ❌ | server.rs convert_mob (zombify/cure/lightning); cancelled=no convert |
| `entity.potion_effect` | before+after | yes | `effect`, `duration`, `amplifier` | entity, effect, duration, amplifier, cause, action | EntityPotionEffectEvent / EntityEffectEvent | ✅ before\|after | WIRED plugins.rs player/entity add_effect+remove_effect and player.clear_effects host calls (entity.* skipped for a snapshot-known player id); effect/duration/amplifier rewrite + cancelled honoured before queueing (clear: effect rewrite NOT honoured), after=queued; natural apply_potion_effect paths NOT fired yet |
| `entity.combust` | before+after | yes | `duration` | entity, duration, cause | EntityCombustEvent | ✅ before\|after | WIRED server.rs ignite_player funnel (players only, gate only when the burn would extend; duration rewrite clamped, cancelled=no ignite) + after; plugins.rs snapshot on_fire edge also fires after, duplicate-after guard delivers one; mob ignition NOT fired yet (entities.rs fire_ticks, X class) |
| `entity.mount` | before+after | yes | — | entity, vehicle, player | EntityMountEvent / EntityMountEvent | ✅ after | WIRED(after only) server.rs mount_vehicle; before phase NOT fired yet, so cancel NOT honoured today |
| `entity.dismount` | before+after | yes | — | entity, vehicle, player | EntityDismountEvent | ✅ after | WIRED(after only) server.rs dismount_vehicle; before phase NOT fired yet, so cancel NOT honoured today |
| `entity.leash` | before+after | yes | — | entity, holder, player | PlayerLeashEntityEvent | ✅ after | WIRED(after only) server.rs interact_mob leashed_by pre/post diff; before phase NOT fired yet, so cancel NOT honoured today (decision inside entities::interact_mob, needs entities gate channel) |
| `entity.unleash` | before+after | yes | `reason` | entity, holder, reason | EntityUnleashEvent | ✅ after | WIRED(after only) server.rs interact_mob detach diff (reason=interact); before phase NOT fired yet, so cancel/reason rewrite NOT honoured today; tick leash-break + death detach paths NOT fired yet (needs entities channel) |
| `entity.pickup_item` | before+after | yes | `count` | entity, item, count | EntityPickupItemEvent | ❌ | server.rs mob pickup (zombie/villager) in tick_entities; cancelled=leave item |
| `entity.drop_item` | before+after | yes | `item`, `count` | entity, item, count, cause | EntityDropItemEvent | ❌ | server.rs mob death/held drop paths; cancelled=no drop |
| `entity.interact` | before+after | yes | — | entity, player, item | PlayerInteractEntityEvent / EntityInteractEvent | ❌ | server.rs interact_mob entry; mirror of player.interact_entity from entity side |
| `entity.villager_trade` | before+after | yes | `result` | entity, player, result, cost | VillagerAcquireTradeEvent/TradeSelectEvent | ❌ | server.rs execute_trade_for (entity side of player.trade); cancelled=refuse |
| `entity.villager_profession` | before+after | yes | `profession` | entity, profession, position | VillagerCareerChangeEvent | ❌ | entities.rs profession claim/loss -> server.rs queue; cancelled=keep profession |
| `entity.raid` | before+after | yes | `wave` | position, dimension, wave, state | RaidTriggerEvent/RaidSpawnWaveEvent | ❌ | server.rs tick_raids start/wave; cancelled=skip wave/raid |
| `entity.lightning` | before+after | yes | `position` | position, dimension, cause | LightningStrikeEvent | ✅ before\|after | WIRED plugins.rs world.strike_lightning host call; position rewrite + cancelled honoured before queueing, after=queued not yet applied; weather/channeling natural strikes NOT fired yet |
| `entity.air_change` | before+after | yes | `amount` | entity, amount | EntityAirChangeEvent | ❌ | server.rs drowning air tick + air restore; amount rewrite |
| `entity.break_door` | before+after | yes | — | entity, block, position, dimension | EntityBreakDoorEvent | ❌ | entities.rs zombie door-break goal -> server.rs queue; cancelled=door holds |
| `entity.change_block` | before+after | yes | `block` | entity, block, position, dimension, cause | EntityChangeBlockEvent | ❌ | server.rs mob block change (enderman/ravager/sheep-eat/falling land); block rewrite |
| `entity.dye` | before+after | yes | `color` | entity, player, color, item | EntityDyeEvent | ❌ | server.rs interact_mob dye sheep/wolf collar; color rewrite |
| `entity.enter_block` | before+after | yes | — | entity, block, position, dimension | EntityEnterBlockEvent | ❌ | server.rs mob enters portal/cobweb/powder-snow block; cancelled=no enter effect |
| `entity.enter_love_mode` | before+after | yes | — | entity, player, item | EntityEnterLoveModeEvent | ❌ | server.rs interact_mob feed-to-breed; cancelled=no love mode |
| `entity.exhaustion` | before+after | yes | `amount` | entity, amount, cause | EntityExhaustionEvent | ❌ | server.rs entity exhaustion add; amount rewrite |
| `entity.gliding_toggle` | before+after | yes | `gliding` | entity, gliding | EntityToggleGlideEvent | ✅ after | WIRED(after only) plugins.rs snapshot pose.gliding edge (players only; server.rs plugin_player_record feeds pose.gliding, brief toggles between refreshes coalesce); before phase NOT fired yet, so cancel/gliding rewrite NOT honoured today, and mob glide edges are NOT fired yet |
| `entity.swim_toggle` | before+after | yes | `swimming` | entity, swimming | EntityToggleSwimEvent | ✅ after | WIRED(after only) plugins.rs snapshot pose.swimming edge (players only; server.rs plugin_player_record feeds pose.swimming, brief toggles between refreshes coalesce); before phase NOT fired yet, so cancel/swimming rewrite NOT honoured today, and mob swim edges are NOT fired yet |
| `entity.horse_jump` | before+after | yes | `power` | entity, player, power | HorseJumpEvent | ❌ | server.rs mount jump charge release; power rewrite |
| `entity.item_merge` | before+after | yes | — | entity, target, item, count | ItemMergeEvent | ❌ | server.rs dropped-item merge in tick_entities; cancelled=stay separate |
| `entity.item_spawn` | before+after | yes | `item`, `count` | entity, item, count, position, dimension | ItemSpawnEvent | ✅ before\|after | WIRED plugins.rs world.drop_item host call (entity=null until server.rs spawns it); item/count rewrite + cancelled honoured before queueing, after=queued; natural drop_at_block/mob/player drops NOT fired yet |
| `entity.item_despawn` | before+after | yes | — | entity, item, count | ItemDespawnEvent | ❌ | server.rs item entity age despawn; cancelled=keep (reset age) |
| `entity.jump` | before+after | yes | `velocity` | entity, velocity | EntityJumpEvent | ❌ | server.rs mob/player jump velocity apply; velocity rewrite, cancelled=no jump |
| `entity.knockback` | before+after | yes | `velocity` | entity, velocity, cause, damager | EntityKnockbackByEntityEvent | ❌ | server.rs knockback paths (entity side of player.velocity); velocity rewrite |
| `entity.pickup_arrow` | before+after | yes | — | entity, arrow, item | PlayerPickupArrowEvent | ❌ | server.rs arrow pickup in try_pickup_item; cancelled=leave arrow |
| `entity.place` | before+after | yes | — | entity, player, block, position, face | EntityPlaceEvent | ❌ | server.rs hanging/boat/minecart place; cancelled=no place |
| `entity.resurrect` | before+after | yes | — | entity, hand, item | EntityResurrectEvent | ❌ | server.rs totem of undying trigger in damage path; cancelled=die anyway |
| `entity.slime_split` | before+after | yes | `count` | entity, count | SlimeSplitEvent | ❌ | server.rs slime/magma death split spawn; count rewrite, cancelled=no split |
| `entity.spell_cast` | before+after | yes | `spell` | entity, spell, target | EntitySpellCastEvent | ❌ | entities.rs evoker/illusioner cast -> server.rs queue; cancelled=no cast |
| `entity.villager_replenish_trade` | before+after | yes | `result` | entity, result, cost | VillagerReplenishTradeEvent | ❌ | server.rs villager restock tick; cancelled=no restock |
| `entity.creeper_power` | before+after | yes | `cause` | entity, cause, lightning | CreeperPowerEvent | ❌ | server.rs lightning creeper charge; cancelled=stay uncharged |
| `entity.pig_lightning` | before+after | yes | — | entity, lightning | PigZapEvent | ❌ | server.rs lightning pig->zombified piglin convert; cancelled=stay pig |
| `entity.sheep_regrow_wool` | before+after | yes | — | entity | SheepRegrowWoolEvent | ❌ | server.rs sheep grass-eat wool regrow; cancelled=stay sheared |
| `entity.uncollar` | before+after | yes | `owner` | entity, owner, player | EntityUncollarEvent | ❌ | server.rs wolf collar remove path; cancelled=keep collar |
| `entity.level_change` | before+after | yes | `to_dimension`, `to_position` | entity, from_dimension, to_dimension, to_position | EntityLevelChangeEvent (PocketMine) | ❌ | server.rs mob dimension travel (entity side of dimension_change); cancelled=stay |
| `entity.motion` | before+after | yes | `velocity` | entity, velocity | EntityMotionEvent (PocketMine) | ✅ before\|after | WIRED plugins.rs entity.set_velocity host call (non-player mobs; known-player ids queue ungated as server.rs applies velocity to mobs only); velocity rewrite + cancelled honoured before queueing, after=queued; explosion/knockback/AI motion NOT fired yet |

#### inventory (20)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `inventory.click` | before+after | yes | `result_item` | player, slot, item, cursor, result_item, action, container_type, raw | InventoryClickEvent / InventoryTransactionEvent | ✅ before | WIRED(before only) server.rs handle_inventory_transaction/item_stack_request; cancelled=resync; after phase NOT fired yet and slot/item/cursor not yet decoded into payload |
| `inventory.drag` | before+after | yes | — | player, slots, item, container_type | InventoryDragEvent | ❌ | server.rs stack-request drag handling; cancelled=resync inventory |
| `inventory.open` | before+after | yes | — | player, container_type, position, title | InventoryOpenEvent / InventoryOpenEvent | ✅ before | WIRED(before only) server.rs open_container/open_main_inventory/open_trade; cancelled=do not open; after phase NOT fired yet |
| `inventory.close` | after | no | — | player, container_type, position | InventoryCloseEvent / InventoryCloseEvent | ✅ after | WIRED(after only) server.rs handle_container_close/close_current_window after close |
| `inventory.craft` | before+after | yes | `result`, `count` | player, result, count, recipe, grid | CraftItemEvent / CraftItemEvent | ✅ before\|after | WIRED server.rs take_result_output crafting arm (src 14), once per take before the repeat loop; cancelled=no craft, count rewrite clamped 0..64, result rewrite NOT honoured yet; after with delivered count |
| `inventory.prepare_craft` | after | no | `result` | player, result, grid | PrepareItemCraftEvent | ✅ after | WIRED(after only) server.rs set_craft_grid_cell grid-change site; result advisory (rewrite NOT honoured, after-only) |
| `inventory.smelt` | before+after | yes | `result`, `xp` | position, input, result, xp, dimension | FurnaceSmeltEvent | ❌ | server.rs tick_containers furnace finish; cancelled=stall, result rewrite |
| `inventory.brew` | before+after | yes | `results` | position, ingredient, results, dimension | BrewEvent | ❌ | server.rs tick_containers brewing finish; cancelled=no brew |
| `inventory.anvil` | before+after | yes | `result`, `cost`, `rename` | player, result, cost, rename, position | PrepareAnvilEvent | ✅ before\|after | WIRED server.rs take_result_output station arm + handle_station_request anvil arm before consume/deduct; cancelled=no output, cost rewrite clamped >=0, result/rename rewrites NOT honoured yet |
| `inventory.grindstone` | before+after | yes | `result`, `xp` | player, result, xp, position | GrindstoneEvent | ✅ before\|after | WIRED server.rs take_result_output station arm + handle_station_request grindstone arm before consume; cancelled=no take, xp rewrite=orbs spawned, result rewrite NOT honoured yet |
| `inventory.smithing` | before+after | yes | `result` | player, result, position | SmithItemEvent | ✅ before\|after | WIRED server.rs take_result_output smithing arm (src 5), once per take before consuming inputs; cancelled=no take, result rewrite NOT honoured yet |
| `inventory.move_item` | before+after | yes | `count`, `item` | from_position, to_position, item, count, cause | InventoryMoveItemEvent / InventoryMoveItemEvent | ❌ | server.rs hopper/dropper transfer in tick_containers; cancelled=no transfer; gate has_listeners |
| `inventory.item_break` | after | no | — | player, item, slot | PlayerItemBreakEvent | ✅ after | WIRED(after only) server.rs damage_held when the held slot empties; armor breakage bypasses damage_held and is NOT fired yet |
| `inventory.item_damage` | before+after | yes | `damage` | player, item, slot, damage | PlayerItemDamageEvent | ✅ before\|after | WIRED server.rs damage_held before applying (creative/no-durability held items skip); cancelled=amount 0, damage rewrite clamped >=0 (0=unbreakable) |
| `inventory.armor_change` | before+after | yes | `new_item` | player, slot, old_item, new_item | PlayerArmorChangeEvent | ✅ before\|after | WIRED server.rs before at right-click equip + plugin inventory.set_item armor sites only (cancelled=no equip/set + resync; new_item rewrite NOT honoured yet; inventory click/drag/death armor changes have no before phase yet) + after from sync_inventory armor diff (death clears silent) and plugins.rs snapshot armor diff (any cause, slot=36+armor_slot); duplicate-after guard delivers one per slot change |
| `inventory.creative` | before+after | yes | `result_item` | player, slot, item, result_item, action | InventoryCreativeEvent | ❌ | server.rs creative inventory transaction; cancelled=resync |
| `inventory.hopper_pickup` | before+after | yes | `count` | position, dimension, item, count, entity_id | InventoryPickupItemEvent | ❌ | server.rs hopper item-entity pickup in tick_containers; count rewrite |
| `inventory.prepare_smithing` | after | no | `result` | player, result, position | PrepareSmithingEvent | ❌ | server.rs smithing output recompute; result advisory |
| `inventory.prepare_grindstone` | after | no | `result`, `xp` | player, result, xp, position | PrepareGrindstoneEvent | ❌ | server.rs grindstone output recompute; result/xp advisory |
| `inventory.trade_select` | before+after | yes | `trade_index` | player, villager, trade_index | TradeSelectEvent | ❌ | server.rs trade UI selection packet; trade_index rewrite |

#### world (18)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `world.load` | after | no | — | world, dimension, seed | WorldLoadEvent / WorldLoadEvent | ✅ after | WIRED(after only) plugins.rs load_all completion, once per preallocated dimension 0/1/2 (seed/world from snapshot when fed, else null/default); server.rs run() world-ready/restore point NOT fired yet, so this is plugin-load-time, not first-chunk load |
| `world.unload` | before+after | yes | — | world, dimension | WorldUnloadEvent / WorldUnloadEvent | ❌ | server.rs shutdown/dimension unload; cancelled=keep loaded (not on shutdown) |
| `world.save` | before+after | yes | — | world, dimension, cause | WorldSaveEvent / WorldSaveEvent | ✅ before\|after | WIRED plugins.rs server.save host call; cancelled=do not queue the save, after=queued; autosave/save_all_players/shutdown saves NOT fired yet |
| `world.chunk_load` | after | no | — | chunk, dimension, new_chunk | ChunkLoadEvent / ChunkLoadEvent | ✅ after | WIRED(after only) server.rs materialise_chunk/chunk first generated; after only, gate has_listeners |
| `world.chunk_unload` | before+after | yes | — | chunk, dimension | ChunkUnloadEvent / ChunkUnloadEvent | ❌ | server.rs chunk eviction; cancelled=keep loaded |
| `world.weather_change` | before+after | yes | `weather` | weather, previous_weather, dimension | WeatherChangeEvent / WeatherChangeEvent | ✅ before\|after | WIRED plugins.rs world.set_weather host call before+after (after=queued; weather rewrite/cancel honoured, then the thunder_change gate may upgrade/downgrade on a thunder edge) + server.rs tick_weather_cycle after for natural changes; natural-cycle before NOT fired yet, so cancel/rewrite NOT honoured there |
| `world.thunder_change` | before+after | yes | `thundering` | thundering, dimension | ThunderChangeEvent | ✅ before\|after | WIRED plugins.rs world.set_weather host call only on a thunder edge vs the snapshot weather (unknown previous weather = NOT fired); thundering rewrite upgrades to thunder / downgrades to rain, cancelled=keep state, after=queued; natural weather cycle NOT fired yet |
| `world.time_skip` | before+after | yes | `skip_amount`, `reason` | skip_amount, reason, time_of_day | TimeSkipEvent | ✅ before\|after | WIRED plugins.rs world.set_time host call; skip_amount rewrite retargets time_of_day when previous time is in the snapshot (else NOT honoured), cancelled=do not queue, after=queued; sleep/try_skip_night NOT fired yet |
| `world.portal_create` | before+after | yes | — | position, dimension, portal_type, player | PortalCreateEvent | ✅ after | WIRED(after only) server.rs try_ignite_portal success; before phase NOT fired yet, so cancel NOT honoured today |
| `world.structure_grow` | before+after | yes | — | position, dimension, species, player | StructureGrowEvent | ✅ before\|after | WIRED server.rs grow_tree_at entry (bonemeal + sapling callers, player null on sapling path); cancelled=return without growing |
| `world.explosion` | before+after | yes | `blocks`, `radius` | position, dimension, blocks, radius, cause | ExplosionPrimeEvent/EntityExplodeEvent | ✅ before\|after | WIRED plugins.rs world.create_explosion host call before (cancel=no queue, radius rewrite; blocks rewrite NOT honoured, the block set is unknown before detonation) + server.rs explode() after (any cause, incl. plugin-created); TNT/creeper/natural before NOT fired yet |
| `world.init` | after | no | — | world, dimension, seed | WorldInitEvent | ❌ | server.rs Game::new before world.load (generator ready) |
| `world.spawn_change` | before+after | yes | `spawn_position` | dimension, spawn_position | SpawnChangeEvent | ✅ before\|after | WIRED `/setworldspawn` command and `world.set_spawn` host call; cancelled=keep spawn; validated coordinate rewrite honoured; plugin after=queued; command after=applied |
| `world.chunk_populate` | after | no | — | chunk, dimension | ChunkPopulateEvent (PocketMine) | ❌ | server.rs chunk decoration/populate finish; after only, gate has_listeners |
| `world.entities_load` | after | no | — | chunk, dimension, entities | EntitiesLoadEvent | ❌ | server.rs chunk entity load from storage; after only |
| `world.entities_unload` | after | no | — | chunk, dimension, entities | EntitiesUnloadEvent | ❌ | server.rs chunk entity unload to storage; after only |
| `world.loot_generate` | before+after | yes | `loot` | position, dimension, loot_table, loot, player | LootGenerateEvent | ❌ | server.rs structure/container loot roll; loot rewrite, cancelled=empty |
| `world.time_change` | before+after | yes | `time` | dimension, time, previous_time | TimeChangeEvent (PocketMine-ish) | ✅ before\|after | WIRED plugins.rs world.set_time host call before+after (after=queued, gated after world.time_skip; time rewrite/cancel honoured); daylight tick, sleep and command paths NOT fired yet |

#### server (12)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `server.load` | after | no | — | version, motd | ServerLoadEvent | ✅ after | WIRED(after only) plugins.rs load_all completion after all plugins enabled, once (version/motd from snapshot when fed, else null; api_version always present); server.rs run() post-restore/pre-join point NOT fired yet |
| `server.shutdown` | before+after | no | `reason` | reason | ServerShutdownEvent (PocketMine) | ✅ before\|after | WIRED plugins.rs server.shutdown host call only (not cancellable; reason rewrite rides the queued action but server.rs applier does NOT honour it yet, after=queued); console/process shutdown entry NOT fired yet |
| `server.tick` | after | no | — | tick, tps, mspt | ServerTickEvent (Endstone/PocketMine-ish) | ✅ after | WIRED(after only) server.rs tick_world end; gate has_listeners (every tick) |
| `server.command` | before+after | yes | `command` | sender, command, source | ServerCommandEvent / ServerCommandEvent | ✅ before\|after | WIRED plugins.rs command.dispatch host call; command rewrite + cancelled honoured before queueing, after=queued; real console_command entry NOT fired yet |
| `server.ping` | before+after | yes | `motd`, `max_players`, `online_players` | address, motd, online_players, max_players, version | ServerListPingEvent / QueryRegenerateEvent | ❌ | raknet.rs unconnected ping reply builder via server.rs callback; motd/count rewrite |
| `server.broadcast` | before+after | yes | `message`, `recipients` | message, recipients, source | BroadcastMessageEvent | ✅ before\|after | WIRED plugins.rs broadcast host call; message rewrite + cancelled honoured before queueing, recipients rewrite NOT honoured (server.rs broadcast is global), after=queued; internal server.rs broadcast() NOT fired yet |
| `server.tab_complete` | before+after | yes | `completions` | sender, buffer, completions, position | TabCompleteEvent/AsyncTabCompleteEvent | ❌ | server.rs command autocomplete packet; completions rewrite |
| `server.map_initialize` | after | no | — | map_id, dimension | MapInitializeEvent | ❌ | server.rs filled-map creation; after only |
| `server.remote_command` | before+after | yes | `command` | sender, command, source | RemoteServerCommandEvent | ❌ | server.rs RCON/remote console entry; cancelled=do not run |
| `server.whitelist_toggle` | before+after | yes | `enabled` | enabled | WhitelistToggleEvent | ❌ | server.rs whitelist on/off command+reload; cancelled=keep state |
| `server.data_packet_receive` | before+after | yes | — | player, packet, packet_id | DataPacketReceiveEvent (PocketMine) | ❌ | server.rs packet dispatch entry; cancelled=drop packet; gate has_listeners (very hot) |
| `server.data_packet_send` | before+after | yes | — | player, packet, packet_id | DataPacketSendEvent (PocketMine) | ❌ | server.rs packet send path; cancelled=drop packet; gate has_listeners (very hot) |

#### vehicle (8)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `vehicle.create` | before+after | yes | — | entity, player, position, dimension | VehicleCreateEvent | ❌ | server.rs boat/minecart place create; cancelled=no vehicle |
| `vehicle.destroy` | before+after | yes | — | entity, attacker | VehicleDestroyEvent | ❌ | server.rs vehicle break/despawn; cancelled=keep vehicle (not on chunk unload) |
| `vehicle.enter` | before+after | yes | — | entity, vehicle, player | VehicleEnterEvent | ❌ | server.rs mount_vehicle vehicle side; cancelled=no enter |
| `vehicle.exit` | before+after | yes | — | entity, vehicle, player | VehicleExitEvent | ❌ | server.rs dismount_vehicle vehicle side; cancelled=stay seated |
| `vehicle.move` | before+after | yes | `to_position` | entity, from_position, to_position | VehicleMoveEvent | ❌ | server.rs vehicle tick move; gate has_listeners (per-tick hot) |
| `vehicle.collide_entity` | before+after | yes | — | entity, vehicle, hit_entity | VehicleEntityCollisionEvent | ❌ | server.rs vehicle entity collision; cancelled=no push/pickup |
| `vehicle.collide_block` | before+after | yes | — | entity, vehicle, block, position | VehicleBlockCollisionEvent | ❌ | server.rs minecart/boat block collision; cancelled=no bounce |
| `vehicle.damage` | before+after | yes | `amount` | entity, vehicle, attacker, amount | VehicleDamageEvent | ❌ | server.rs vehicle hit damage; amount rewrite, cancelled=no damage |

#### hanging (2)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `hanging.place` | before+after | yes | — | entity, player, block, position, face | HangingPlaceEvent | ❌ | server.rs painting/item-frame place; cancelled=no place |
| `hanging.break` | before+after | yes | — | entity, player, cause | HangingBreakByEntityEvent/HangingBreakEvent | ❌ | server.rs painting/item-frame break; cancelled=keep hanging |

#### plugin (4)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `plugin.load` | after | no | — | plugin | PluginLoadEvent (PocketMine-ish) | ✅ after | WIRED plugins.rs load_one success fire_after |
| `plugin.enable` | after | no | — | plugin | PluginEnableEvent / PluginEnableEvent | ✅ after | WIRED plugins.rs enable() |
| `plugin.disable` | after | no | — | plugin | PluginDisableEvent / PluginDisableEvent | ✅ after | WIRED plugins.rs disable() |
| `plugin.reload` | after | no | — | plugin, rolled_back | (velors) plugin reload | ✅ after | WIRED plugins.rs reload() |

#### form (1)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `form.response` | after | no | — | player, form_id, response, closed | (Bedrock) ModalFormResponse | ✅ after | WIRED plugins.rs handle_form_response, owning plugin only |

#### permission (2)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `permission.grant` | after | no | — | player, node, source | (velors) permission grant | ✅ after | WIRED plugins.rs permissions.grant host call after save_grants |
| `permission.revoke` | after | no | — | player, node, source | (velors) permission revoke | ✅ after | WIRED plugins.rs permissions.revoke host call after save_grants |

#### service (2)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `service.register` | after | no | — | service, plugin, version, priority | ServiceRegisterEvent | ✅ after | WIRED plugins.rs services.register success |
| `service.unregister` | after | no | — | service, plugin | ServiceUnregisterEvent | ✅ after | WIRED plugins.rs cleanup_registrations service drop |
### Deadlines, watchdog, strikes

Every handler is timed against the manifest deadline (default
250 ms, hard server cap 1000 ms — a manifest cannot ask for 5 s).
A whole before-event dispatch is capped at 250 ms across **all**
listeners, so slow plugins cannot stack deadlines into one tick
stall; later listeners are skipped with a log line when the budget
is exhausted.

- Subprocess handlers are cut off at the deadline.
- Native handlers cannot be killed safely (trusted in-process
  code), so a watchdog thread logs
  `WATCHDOG: tick thread stuck in native plugin X (event …) for N ms`
  while it runs; on return the result/mutation is discarded and
  the overrun counts as a strike. A native handler that never
  returns still freezes the server — that is the trusted-code
  contract, now at least named in the log.
- Handler errors and overruns are strikes; 3 strikes auto-disable
  the plugin (remaining listeners in the same dispatch are
  re-checked and skipped). The event proceeds uncancelled.
- Per-plugin calls/avg/max/overruns: `/plugins info <id>` or the
  `plugin.stats` host call.

Inside a handler you may call the host API; world-mutating calls
are queued and applied right after dispatch, so handlers never
mutate the world mid-event.

## Host API

Same calls in every SDK (typed wrappers where shown in examples;
raw `host_call` / `HostCall` / `hostCall` everywhere). Errors are
strings with stable prefixes: `not_found:`, `not_available:`,
`invalid_argument:`, `permission_denied:`.

Reads answer from live host callbacks when the server registers
them, else from snapshot data the server refreshes before dispatch.
A read with neither source fails `not_available:` — it never
invents an air block, full health, or clear weather. Writes are
validated, then queued as actions for the server to apply after
dispatch.

- `log(level, message)` — tagged `[plugin:<id>]` server log
- `server.info`, `server.capabilities` (platform transports +
  your declared capabilities), `plugin.stats`
- `players.list`, `player.get(player)`,
  `player.health(player)` → `{health, max_health}`,
  `player.food(player)` → `{food, saturation}`,
  `player.xp(player)` → `{level, progress, total}`,
  `player.inventory(player)`
- `world.get_block(x, y, z, dimension?)` → `{block, position, …}`,
  `world.get_time()` → `{time_of_day, tick}`,
  `world.get_weather()` → `{weather}`
- `entity.get(id)`, `entity.list(dimension?, type?)`
- Writes (queued): `broadcast`, `player.send_message`,
  `player.send_title`, `player.kick`, `player.teleport`,
  `player.give`, `player.set_gamemode`, `player.set_health`,
  `player.set_food`, `player.set_xp`, `player.add_xp`,
  `world.set_block`, `world.set_spawn(position {x,y,z})`, `world.set_time(time_of_day 0..24000)`,
  `world.set_weather(clear|rain|thunder)`, `entity.spawn(type, …)`,
  `entity.remove(id)`, `entity.damage(id, amount)`,
  `entity.heal(id, amount)`, `command.dispatch`
- Bedrock UI (queued, validated):
  - `player.send_form(player, type=simple|modal|custom, title,
    content, buttons=[…], elements=[…])` → `{form_id}`; the answer
    arrives as the `form.response` after-event (button index,
    element values array, or `closed: true`). Custom element types:
    `label|input|toggle|slider|dropdown|step_slider`.
  - `scoreboard.set_objective(objective, display_name?, slot=
    sidebar|list|belowname)`, `scoreboard.set_score(objective,
    entry|player, score)`, `scoreboard.remove_score`,
    `scoreboard.remove_objective`, `scoreboard.clear_display`,
    `scoreboard.get()` (plugin-set mirror; server is authoritative)
  - `bossbar.show(id?, player?, title, health 0..1 or 0..100,
    color, overlay)`, `bossbar.update`, `bossbar.hide(id)`,
    `bossbar.get()`
- Multiworld (`world.read` for list/get/info,
  `world.write` for the rest; synchronous registry
  answers, teleport/force-unload queue for the server):
  `worlds.list`, `worlds.get(name)`, `worlds.info(name)`,
  `worlds.create{name,seed?,generator?,gamemode?,
  difficulty?,pvp?,autoload?}`, `worlds.load{name}`,
  `worlds.unload{name,force?}`, `worlds.delete{name}`,
  `worlds.clone{from,to}`, `worlds.set{name,key,value}`,
  `worlds.teleport{player,world,x?,y?,z?}`.
  Imported Bedrock worlds report `generator:"imported"`
  plus an `imported` metadata object (seed, spawn,
  chunk counts, unknown/substituted blocks).
  `worlds.import{name,source?}` converts a `.mcworld`/
  `.zip` file or Bedrock world folder named by bare
  filename under `worlds/` or `imports/` only (no
  absolute/traversal sources) into an extra world;
  a folder dropped into `worlds/<name>/` with
  `level.dat` + `db/` is auto-discovered at boot.
  `worlds.import_main{source,confirm?}` stages a
  main-world replacement: without `confirm:true` it only
  returns the warning; with it, conversion stages
  beside the live main folder and the swap — old main
  backed up to `worlds/<main>.backup-<timestamp>` —
  happens at next boot (`restart_required:true`).
- `player.has_permission(player, node)`,
  `permissions.grant` / `permissions.revoke` (persisted to
  `plugins/permissions.json`)
- `config.get` — re-reads `config.toml`
- `kv.get` / `kv.set` / `kv.delete` — persisted `data/kv.json`
- `data_dir`
- `scheduler.run_later` / `run_timer` (ticks, 20/s),
  `scheduler.run_async_later` / `run_async_timer` (real-time ms;
  callback still delivered on the tick thread), `scheduler.cancel`,
  `scheduler.cancel_all`, `scheduler.list` (own tasks)
- `services.register(name, version, priority)`,
  `services.call(name, method, payload)`, `services.list` —
  cross-plugin services, JSON payloads, priority-ordered providers
- `events.fire_custom(event, data)` — custom before/after events
  (builtin names refused), `events.list(category?)`,
  `events.info(event)` — the catalog above, at runtime
- `plugin.list` — loaded plugins with listeners/commands/state
- `permissions.list` — defaults + grants (grant/revoke also fire
  `permission.grant`/`permission.revoke` after-events;
  service register/drop fire `service.register`/`unregister`)
- `kv.list` — own keys + values
- More validated queued writes (072; same queue contract,
  capability-gated, server applier per action — see hooks below):
  `player.send_actionbar`, `player.set_velocity`,
  `player.add_effect`/`remove_effect`/`clear_effects`,
  `player.set_saturation`, `player.clear_inventory`,
  `player.set_op` (permissions.admin), `player.close_form`,
  `inventory.set_item(player, slot, item, count)`,
  `inventory.clear`, `inventory.remove_item`,
  `entity.teleport`, `entity.set_health`, `entity.set_velocity`,
  `entity.add_effect`/`remove_effect`, `entity.set_name`,
  `world.drop_item`, `world.create_explosion(position, radius)`,
  `world.strike_lightning`, `world.play_sound`,
  `world.spawn_particle`, `server.save`, `server.shutdown`,
  `server.set_motd`, `scoreboard.team_create`/`team_remove`/
  `team_add_member`/`team_remove_member`
- `world.get_spawn()` returns the Overworld spawn `{dimension: 0, position: {x,y,z}}`; `world.set_spawn(position)` requires `world.write`, returns `{queued: true}` or `{cancelled: true, queued: false}` when a spawn-change listener prevents it. Both calls reject non-Overworld dimensions. Coordinates must be finite, x/z within ±30,000,000 and y within -64..319. Read requires `world.read` and reflects the live-fed snapshot, not pending queued writes.
- More reads: `world.get_biome(x, z, dimension?)` (world-snapshot
  `biomes` map, keyed by chunk coords — pass block coords, the
  host converts; wave2-C fixed the feed/reader key mismatch),
  `player.effects` (snapshot `effects` field) —
  `not_available:` until server.rs feeds them, never invented
- Wave2-C reads/writes: `server.tps` → `{tps, mspt, tick}`
  (server-snapshot fed), `world.list_chunks` (chunks/biomes
  feed keys), `player.pose` (player-record `pose` field),
  `entity.effects` (entity-record `effects` field);
  `player.play_animation(player, animation)` /
  `entity.play_animation(id, animation)` — Bedrock
  `/playanimation` (wiki W110): `swing|crit|magic_critical_hit|
  wake|row_left|row_right`, a catalog animation name, or a
  namespaced/`animation.*` addon animation, validated then
  queued for the server applier (Animate / AnimateEntity 0x9E);
  `world.stop_sound(sound)` / `player.stop_sound(player, sound)`
  queued for StopSound 0x57. Snapshot sections can be fed
  independently via `feed_world_snapshot_section` (merge, never
  wipes sibling sections).

Scheduler tasks are owned by the plugin: disable cancels them all.

> Server-side note: some queued actions (forms, scoreboard,
> bossbar, entity/world/player writes beyond the original set) and
> some reads (arbitrary `world.get_block`, food/xp/inventory)
> need the `server.rs` hooks listed in
> [Server integration hooks](#server-integration-hooks-contributors).
> Until a hook lands, the call validates and queues (writes) or
> answers from snapshot data / `not_available:` (reads) — it does
> not silently pretend to have applied.

## Plugin mob AI

Register behaviour once as **data**; the server tick loop executes
it directly. No per-tick callback into your plugin (a subprocess
plugin pays zero pipe round-trips per mob), and plugin AI runs
**even when `mob-ai-enabled=false`** — that toggle gates only the
vanilla engines. Capability: `entity.ai` (register/set) +
`entity.write` (spawn).

```python
# Compose from a donor mob, add/remove goals:
self.ai.register("guard", base="zombie",
                 add=[{"type": "guard", "priority": 1,
                       "radius": 16}],
                 remove=["wander"])
# Or hand-write the goal list (priority: lower runs first):
self.ai.register("pet", goals=[
    {"type": "follow_player", "range": 32, "stop_distance": 2.5},
    "look_at_player",
    {"type": "wander", "radius": 6}])

self.spawn_entity("iron_golem", (x, y, z), ai="guard")
self.spawn_entity("pig", (x, y, z), ai="vanilla:zombie")  # donor AI
self.spawn_entity("zombie", (x, y, z), ai="none")         # statue
self.spawn_entity("cow", (x, y, z), ai=["wander"])        # inline
self.spawn_entity("cow", (x, y, z),
                  ai={"base": "zombie", "remove": ["wander"]})
self.set_ai(entity_id, "guard")   # or "own" to hand it back
```

`ai` spec forms (spawn + `entity.set_ai`, all SDKs):
`"own"` (default, the mob's vanilla AI) · `"none"` (no decisions,
body physics only) · `"vanilla:<mob>"` (donor behaviour template:
category/behaviour/follow-range/damage become goals — a pig with
zombie AI chases and bites; species-only systems like door-breaking
or villager conversion do **not** transplant) · a registered
profile name · a goal array · `{goals: [...]}` ·
`{base, add, remove, speed_mult, damage_mult}`.
An unknown profile/goal **refuses the call** — never a silent
vanilla fallback. `entity.get` reports `ai: {mode, profile}`.

Goals (`ai.goals` lists them at runtime): `melee_attack`,
`ranged_attack` (projectile, keeps `stop_distance`),
`follow_player`, `flee_player`, `flee_hurt` (panic), `wander`
(around home), `patrol` (`points: [[x,y,z],…]`), `guard` (leash
to home, attack intruders), `look_at_player` (concurrent),
`idle`. Common fields: `priority`, `range`, `speed_mult`,
`damage` (0 = host mob's table), `cooldown_ticks`,
`stop_distance`, `radius`, `target`
(`players|hostile_mobs|passive_mobs|mobs|all`), `projectile`.

Host calls: `ai.register(name, goals|base+add+remove)`,
`ai.unregister`, `ai.list`, `ai.get`, `ai.goals`,
`entity.set_ai(id, ai)`, `entity.spawn(..., ai, name?, health?)`.

Persistence: registered/donor/`none` AI is tagged on the mob and
re-attaches after a restart once the plugin registers the same
name again. Inline profiles are session-only. Disabling a plugin
drops its registrations (new spawns refuse) but live mobs keep
their already-attached profile until `set_ai`/death.

## UI: forms, sidebar, bossbar, custom JSON UI, toast

Typed wrappers exist in every SDK (`player.send_form(...)` /
`ui.*` / `ai.*` in Python, `SimpleForm`/`Sidebar`/`RegisterAI`
in Go, `simpleForm`/`sidebar`/`registerAi` in PHP,
`ctx.send_simple_form`/`ctx.set_sidebar`/`ctx.register_ai` in
Rust); the host calls below are the same surface raw.

- **Forms** — `player.send_form(player, type=simple|modal|custom,
  title, content, buttons=[{text, image:{type:path|url, data}}],
  button1, button2, elements=[label|input|toggle|slider|
  dropdown|step_slider])` → `{form_id}`. The answer is delivered
  to the sending plugin as `form.response` **whether or not it
  registered a listener**, so SDK `on_response` callbacks just
  work: button index / bool / values array, `null` when closed.
  `player.close_form(player)` closes it.
- **Per-player sidebar** — `ui.sidebar(player, title, lines[≤15])`
  in one call; the server diffs against the last lines sent to
  that player (changed entries only, no flicker, duplicate lines
  padded invisibly). `ui.clear_sidebar(player)`,
  `ui.get_sidebar()`. This is separate from the global
  `scoreboard.*` objectives (sidebar/list/belowname slots, teams).
  Capability `ui.scoreboard`.
- **Boss bar** — `bossbar.show(id, title, health 0..1, color,
  overlay, players?|player?)`, `bossbar.update`, `bossbar.hide`,
  `bossbar.get`. Per-plugin namespaced; disable hides them.
- **Custom JSON UI** — `ui.custom(player, screen, data)`,
  `ui.clear_custom(player)`. Bedrock renders custom screens from
  a **resource pack's** JSON UI; the server channel packs bind
  to is the title/actionbar text, so velors sends a versioned
  payload (`velors-ui:1:<screen>:<data-json>`) as a JSON
  actionbar title. Without the pack nothing extra renders; with
  it, the pack's `hud_screen.json` shows the screen when
  `$actionbar_text` carries the prefix. Starter pack:
  `examples/plugins/showcase-python/ui-pack/` (not phone-verified
  yet). Capability `ui.custom`.
- **Toast / actionbar / title** — `player.send_toast(player,
  title, message)` (ToastRequest), `player.send_actionbar`,
  `player.send_title`.

Full working example using all of the above:
`examples/plugins/showcase-python/` (`/showcase`, `/showcase ai`,
`/showcase form`, `/showcase ui`).

## Performance

Dispatch is on the tick thread. Hooks check `has_listeners` before
building payloads on hot paths (spawn/damage/inventory), so with no
plugin subscribed the cost is a scan of the (usually empty) listener
list. Native Rust handlers are direct function calls; subprocess
handlers are one JSON line each way over a pipe. Payloads are JSON
in API 0.1 — not zero-copy; typed Rust events are parsed from JSON
by the SDK. Keep before-handlers fast: they run inside the 50 ms
tick, under the deadline/budget rules above.

Benchmark harness: `cargo test --release bench_dispatch --
--ignored --nocapture`. No dispatch numbers are recorded yet —
run it on an idle machine before quoting any figure.

## Android & WASM feasibility

Today: **desktop only** (see headline). A `wasm` runtime kind /
`.wasm` entry is recognised in manifests and fails to load with an
honest message instead of "unknown runtime".

WASM is the intended Android path because it is the only transport
that can be both sandboxed and hot-reloadable there. Feasibility
notes / spike criteria before committing:

- Runtime choice: wasmtime (Component Model/WIT, epoch-interruption
  deadlines, fuel + memory caps) vs a smaller interpreter
  (wasmi / Rhai / Lua) for APK size. Measure: APK size delta,
  cold-start, per-event dispatch cost on the phone (Xiaomi 12T Pro
  class), Android support tier of the runtime.
- The host API above is already JSON-shaped, so a WIT interface can
  mirror it 1:1 (`world.get_block`, forms, scoreboard, …) with the
  same capability manifest enforced by the host, plus fuel/memory
  caps declared next to `event_deadline_ms`.
- Deadline enforcement becomes real preemption (epoch/fuel), unlike
  native code; a hung WASM handler can be trapped and struck.
- Until that spike passes on device, do not promise Android
  plugins in release notes.

## Server integration hooks (contributors)

`src/plugins.rs` is self-contained; `server.rs` glue needed to make
every surface live (in priority order):

1. **Snapshot/callbacks for reads**: build the player snapshot with
   `player_json_full` (health/max/food/saturation/xp/inventory), and
   either `set_world_snapshot({time_of_day, weather, tick, blocks,
   entities})` before dispatch or register `set_host_callbacks`
   (`get_block`/`get_entity`/`get_player`/`world_info` over shared
   world state). Without this, `world.get_block` and food/xp/
   inventory reads return `not_available:`.
2. **Queued action appliers** in `apply_plugin_actions` for:
   `world.set_time`, `world.set_weather`, `player.set_health`,
   `player.set_food`, `player.set_xp`, `player.add_xp`,
   `entity.spawn/remove/damage/heal`, `player.send_form`
   (ModalFormRequest packet; remember form_id → player),
   `scoreboard.*` (SetDisplayObjective/SetScore packets),
   `bossbar.*` (BossEvent packet). Unknown actions are currently
   ignored by the applier — each needs its packet path.
3. **Form responses**: ModalFormResponse handler →
   `plugins.handle_form_response(player_json, form_id, response)`
   (gate on `has_pending_forms()`), then `apply_plugin_actions()`.
4. **Console commands**: route console input to
   `plugins.execute_console_command(line)` when
   `find_command(head)` matches, print the result, then apply
   actions + resend AvailableCommands if registrations changed.
5. **Auto-reload**: call `plugins.reload_changed()` ~1/s from the
   tick loop (cheap stat per subprocess plugin) if file-watcher
   reload is wanted; apply actions afterwards.
6. **Command dispatch**: player plugin commands already flow
   through `execute_plugin_command` (typed validation inside);
   consider the `allow-cheats` gate policy for plugin commands.
7. **Event hooks (072)**: every ❌ row in the Events table names
   its exact hook. Pattern, identical to the wired events:
   `if plugins.has_listeners("player.move", "before")` (cheap
   gate on hot paths: move/input/redstone/fluid/physics/tick/
   chunk_load), build payload with `plugin_player_json` /
   entity record / block+position+dimension, `fire_plugin_before`,
   honour `cancelled` + the Mutable fields, apply, then
   `fire_plugin_after` with the final values. Priority order,
   `ignore_cancelled`, monitor, mutation whitelist, deadlines
   and strikes are already enforced by the bus — the hook only
   supplies payload + honours the result. 102 events already
   have their hook (✅ rows); for the 121 ❌ rows and the
   missing phases of the 25 partial-phase ✅ rows, suggested
   order: entity target/projectile_hit, the natural in-game
   paths for the 16 host-call-gate-only events (potion_effect,
   food_change, server command/shutdown, …), vehicle/hanging
   (0 wired so far), then block physics-family (hot, gate
   carefully). Mob-on-mob
   `entity.damage`/`entity.target` need an event queue out of
   the entities tick (collect during tick, fire after).
8. **New queued actions (072)** in `apply_plugin_action`:
   `player.send_actionbar` (TextPacket actionbar),
   `player.set_velocity`/`entity.set_velocity` (Motion packet),
   `*_effect` (MobEffect packet + effect state),
   `player.set_saturation`, `player.clear_inventory` /
   `inventory.*` (slot writes + sync_inventory),
   `player.set_op` (ops list + abilities resend),
   `player.close_form`, `entity.teleport/set_health/set_name`,
   `world.drop_item` (spawn_item_entity), `world.create_explosion`
   (explode), `world.strike_lightning`, `world.play_sound` /
   `world.spawn_particle` (LevelSound/LevelEvent packets),
   `server.save` (save_all_players+world), `server.shutdown`,
   `server.set_motd`, `scoreboard.team_*` (SetScoreboardIdentity/
   team packets). Until each applier lands the call validates +
   queues and the applier logs it unhandled — not silently applied.

9. **Next-wave events + animation actions**: wire the 5
   remaining `NEXT_WAVE_EVENTS` (`entity.projectile_hit`,
   `entity.transform`, `inventory.smelt`, `inventory.brew`,
   `inventory.move_item`) — all X-class, so each first needs
   its gate/effect channel out of `entities.rs`/`containers.rs`
   tick code; do not claim a cancellable before-phase for one
   until its channel exists. The payload builders +
   `event_outcome` applier in `plugins.rs` are ready for them.
   Appliers
   for `player/entity.play_animation` (Animate action for
   swing/crit/wake/row, AnimateEntity 0x9E for named addon
   animations) and `world/player.stop_sound` (StopSound 0x57,
   builder `animations::stop_sound_packet`). Snapshot feeds:
   add `tps`/`mspt` to the server snapshot, `pose` to the
   player record, `effects` to entity records; biomes already
   fed chunk-keyed (reader fixed wave2-C).

10. **BH lane19 catalog additions**: 93 new Paper/PocketMine
    events (vehicle/hanging categories, furnace/bell/beacon/
    cauldron block events, resurrect/knockback/jump entity
    events, tab-complete/data-packet server events, …) are
    bus-ready with payload/mutable/wiring per row above; wire
    them in the same pattern as item 7, hot ones
    (`vehicle.move`, the natural `entity.motion` path
    (host-call gate only today), `block.update`,
    `server.data_packet_*`, `player.chunk_*`) behind
    `has_listeners`. Also complete the 25 partial-phase wired
    events: missing after-phases for 8 of the 9 before-only
    and missing before-phases for 17 of the 37 after-only
    (the rest are catalog-single-phase), plus the natural
    in-game paths for the 16 host-call-gate-only events and
    the natural before phases of `world.weather_change` /
    `world.explosion`, updating
    `WIRED_PHASES`
    only for phases/paths that truly fire.

## Honest limits (API 0.1)

- No WASM transport yet; Android has no working plugin transport.
- No Bukkit/PocketMine plugin compatibility.
- No custom blocks/items/entities (Bedrock clients need packs).
- Packet-level events (`server.data_packet_receive/send`,
  PocketMine-shaped) are catalogued but ❌ unwired: they need a
  `has_listeners`-gated hook in the packet dispatch/send path,
  and payloads are packet name/id only (no raw Bedrock bytes).
  Forms/scoreboard/bossbar/sidebar/custom-UI/toast are
  validated/queued in `plugins.rs` and applied by `server.rs`
  packet appliers (ModalFormRequest, SetDisplayObjective/SetScore,
  BossEvent, SetTitle JSON actionbar, ToastRequest); none is
  phone-verified yet. Custom JSON UI additionally needs the
  resource pack that defines the screen.
- `inventory.click` payload is opaque; mob-on-mob before-damage
  inside the mob tick is not fired.
- Event catalog is complete (223 Paper/PocketMine events, every
  one with a class-name alias) but only the ✅ rows are wired
  (102 today: 56 before+after, 9 before-only, 37 after-only —
  see `wired_phases`), and even those are partial: 25 lack
  their second catalog phase, 16 of the before+after set
  fire only at the `plugins.rs` host-call gate, not on their
  natural in-game path, and 31 of the 102 never fire from
  `server.rs` at all (16 host-call gate + 9 internal
  lifecycle/registry + 6 snapshot/load-only); only 64 of 189
  catalog-cancellable events can actually be cancelled today,
  and none of the 102 is phone-proven yet. 121 events are
  unwired (5 in `NEXT_WAVE_EVENTS`, 116 not yet queued;
  vehicle 0/8, hanging 0/2); ❌ events and unwired phases
  dispatch
  through the bus and log a per-phase warning at registration
  until their `server.rs` hook lands. When a hook lands, extend
  `WIRED_PHASES` in `src/plugins.rs` in the same change — that
  table is the wired claim, and a unit test pins it.
- Subprocess plugins need the interpreter/binary on the machine
  (desktop only); native plugins are per-platform builds, trusted,
  and cannot hot-reload. A hung native handler freezes the tick
  (watchdog names it; it cannot be killed).
- Capabilities gate the host API, not the OS. Permission grants
  are name-based (offline mode), like ops.txt.
- Typed command values are validated server-side; typed SDK
  parameter surfacing is a follow-up (raw `args` still delivered).
- Plugin AI goals are steering-level (shared physics/collision,
  no per-goal pathfinding yet): a guard/follow mob can get stuck
  on complex terrain the way a steering mob does. Donor profiles
  transplant behaviour, not species-only systems. Inline AI
  profiles do not persist across restarts (registered/donor/none
  do, via mob tags).
