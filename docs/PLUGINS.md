# velors Plugin API (0.1)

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
        # World read + Bedrock form in two more lines (raw
        # host_call; typed SDK wrappers are a follow-up):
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
`ui.scoreboard`, `ui.bossbar`, `command.dispatch`,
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

The canonical catalog has **130 builtin events**
(Paper + PocketMine-MP + Pumpkin audit), defined once in
`src/plugins.rs` (`EVENT_CATALOG`) and introspectable at runtime:
`events.list` / `events.info` host calls, or `/plugins events
[category]` in game/console. **41 are wired today** (✅ below: 36 in `server.rs` /
form response + 5 internal plugin/permission/service events
fired inside `plugins.rs` itself); the rest already dispatch end-to-end through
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

### Next-wave events (072-wave2-C, wire-ready)

`NEXT_WAVE_EVENTS` in `src/plugins.rs` is the ordered batch of
58 catalog events that dispatch through the bus today and fire
in game as soon as their one server.rs hook lands (each row's
Wiring column is the exact call site). Payload builders
(`player_event_payload`, `block_event_payload`,
`entity_event_payload`, `inventory_event_payload`,
`world_event_payload`, `server_event_payload`, `pos_json`,
`item_json`) and the validated outcome applier
(`event_outcome(...).cancelled / .i64_or / .f64_or / .str_or /
.pos_or / .velocity_or / .str_list_or`) make each hook 3–6
lines; outcome extraction only honours catalog-mutable fields
and clamps counts/velocity/positions, so a handler cannot push
NaN or a 10⁹ count into the server. Registering a ❌ event
still logs "not wired yet" — do not claim it works in game
until its hook is in and phone-tested.

Example plugin using next-wave events (works the day the
`inventory.craft` + `player.food_change` hooks land; the
`player.chat` handler works today):

```python
from velors import Plugin, on

class Guard(Plugin):
    @on("inventory.craft")            # next-wave
    def no_diamonds(self, e):
        if e.result == "minecraft:diamond":
            e.cancelled = True
            e.player.send_message("diamond crafting is off")

    @on("player.food_change")         # next-wave
    def never_starve(self, e):
        if e.food < 6:
            e.food = 6                # mutable, clamped server-side

    @on("entity.potion_effect")       # next-wave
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

#### player (40)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `player.pre_login` | before | yes | `kick_message` | player{name,uuid,address}, kick_message | AsyncPlayerPreLoginEvent / PlayerPreLoginEvent | ✅ | WIRED server.rs handle_login before accept; cancelled=kick |
| `player.login` | before+after | yes | `kick_message` | player, kick_message | PlayerLoginEvent | ❌ | server.rs handle_login after pre_login passes, before spawn packets; cancelled=kick with kick_message |
| `player.join` | before+after | yes | `join_message` | player, join_message | PlayerJoinEvent | ✅ | WIRED server.rs spawn path; before cancelled=kick, after observe |
| `player.quit` | after | no | `quit_message` | player, reason, quit_message | PlayerQuitEvent | ✅ | WIRED server.rs disconnect; after only (quit_message advisory until broadcast hook reads it) |
| `player.kick` | before+after | yes | `reason`, `kick_message` | player, reason, kick_message, source | PlayerKickEvent | ✅ | server.rs disconnect()/kick paths + apply_plugin_action player.kick: fire before, cancelled=do not disconnect (except shutdown), after on disconnect |
| `player.chat` | before+after | yes | `message`, `format`, `recipients` | player, message, format, recipients | AsyncChatEvent/AsyncPlayerChatEvent / PlayerChatEvent | ✅ | WIRED server.rs handle_chat; message rewrite + cancelled honoured |
| `player.command` | before+after | yes | `command` | player, command | PlayerCommandPreprocessEvent / PlayerCommandPreprocessEvent | ✅ | WIRED(before) server.rs handle_command_request; ADD after with success+result once command returns |
| `player.move` | before+after | yes | `to_position` | player, from_position, to_position, on_ground | PlayerMoveEvent / PlayerMoveEvent | ✅ | server.rs handle_move/handle_auth_input: gate has_listeners (hot path), fire before only when block coords change or handler exists, cancelled=snap back to from (teleport packet), to_position rewrite=redirect; after observe |
| `player.teleport` | before+after | yes | `to_position`, `cause` | player, from_position, to_position, cause | PlayerTeleportEvent / EntityTeleportEvent | ✅ | server.rs teleport() + portal travel + apply_plugin_action player.teleport: before cancelled=stay, to_position rewrite=retarget; after on arrival |
| `player.dimension_change` | before+after | yes | `to_dimension`, `to_position` | player, from_dimension, to_dimension, to_position | PlayerChangedWorldEvent / PlayerDimensionChangeEvent | ✅ | server.rs change_dimension/travel_*_portal before dimension packets; cancelled=abort travel (stagger heavy packets, black-screen rule) |
| `player.gamemode_change` | before+after | yes | `gamemode` | player, from_gamemode, gamemode, cause | PlayerGameModeChangeEvent / PlayerGameModeChangeEvent | ✅ | server.rs set_gamemode + apply_plugin_action player.set_gamemode; cancelled=keep old mode, gamemode rewrite |
| `player.death` | before+after | yes | `death_message`, `keep_inventory`, `keep_level`, `drops`, `xp_drop` | player, cause, killer, death_message, keep_inventory, drops | PlayerDeathEvent / PlayerDeathEvent | ✅ | WIRED(after) server.rs kill_player; ADD before at kill_player entry: cancelled=survive at 1hp, honour keep_*/drops/death_message |
| `player.respawn` | before+after | yes | `position`, `dimension` | player, position, dimension, bed_spawn | PlayerRespawnEvent / PlayerRespawnEvent | ✅ | WIRED(after) server.rs handle_respawn; ADD before: position/dimension rewrite = respawn point, cancelled=delay respawn |
| `player.interact` | before+after | yes | `item` | player, action, block, position, face, item, hand | PlayerInteractEvent / PlayerInteractEvent | ✅ | server.rs interact_block/try_hand_block/handle_block_action (use + attack air/block): before cancelled=no interaction; gate has_listeners |
| `player.interact_entity` | before+after | yes | — | player, entity, position, hand | PlayerInteractEntityEvent / PlayerInteractEntityEvent | ✅ | server.rs interact_mob (trade/mount/feed/shear/leash entry); cancelled=no interact |
| `player.item_use` | before+after | yes | `item` | player, item, hand | PlayerItemConsumeEvent(pre)/PlayerUseItemEvent | ✅ | server.rs use_item_air/handle_use_item_data start; cancelled=do not start use |
| `player.item_consume` | before+after | yes | `item` | player, item | PlayerItemConsumeEvent / PlayerItemConsumeEvent | ✅ | server.rs complete_eating + potion drink finish; cancelled=no effect, item kept |
| `player.item_drop` | before+after | yes | `item`, `count` | player, item, count | PlayerDropItemEvent / PlayerDropItemEvent | ✅ | server.rs drop_item (Q + inventory drop); cancelled=item stays |
| `player.item_pickup` | before+after | yes | `count` | player, item, count, entity_id | EntityPickupItemEvent / EntityItemPickupEvent | ✅ | server.rs try_pickup_item before merge into inventory; cancelled=leave on ground, count rewrite=partial pickup |
| `player.held_item_change` | before+after | yes | `slot` | player, from_slot, slot | PlayerItemHeldEvent / PlayerItemHeldEvent | ✅ | server.rs set_selected_slot (MobEquipment packet); cancelled=resync old slot |
| `player.bed_enter` | before+after | yes | — | player, position | PlayerBedEnterEvent | ❌ | server.rs bed interact in interact_block; cancelled=do not sleep |
| `player.bed_leave` | after | no | — | player, position | PlayerBedLeaveEvent | ❌ | server.rs try_skip_night/wake path after leaving bed |
| `player.sneak_toggle` | before+after | yes | `sneaking` | player, sneaking | PlayerToggleSneakEvent / PlayerToggleSneakEvent | ❌ | server.rs handle_auth_input sneak flag edge; cancelled=ignore toggle + resync metadata |
| `player.sprint_toggle` | before+after | yes | `sprinting` | player, sprinting | PlayerToggleSprintEvent / PlayerToggleSprintEvent | ❌ | server.rs handle_auth_input sprint flag edge; cancelled=ignore toggle |
| `player.flight_toggle` | before+after | yes | `flying` | player, flying | PlayerToggleFlightEvent / PlayerToggleFlightEvent | ❌ | server.rs set_flying/handle_request_ability; cancelled=keep state + resend abilities |
| `player.exp_change` | before+after | yes | `amount` | player, amount | PlayerExpChangeEvent / PlayerExperienceChangeEvent | ❌ | server.rs xp orb pickup + add_xp paths; amount rewrite, cancelled=no gain |
| `player.level_change` | after | no | — | player, old_level, new_level | PlayerLevelChangeEvent | ❌ | server.rs wherever xp_level changes (orb/command/plugin) after apply |
| `player.food_change` | before+after | yes | `food`, `saturation` | player, food, saturation, cause | FoodLevelChangeEvent / PlayerExhaustionEvent | ❌ | server.rs tick_player_survival + complete_eating + set_food action; cancelled/rewrite honoured |
| `player.fish` | before+after | yes | `catch`, `xp` | player, state, catch, xp, hook_position | PlayerFishEvent | ❌ | server.rs reel_fishing; cancelled=no catch, catch rewrite=loot |
| `player.enchant` | before+after | yes | `enchants`, `cost` | player, item, enchants, cost, position | EnchantItemEvent | ❌ | server.rs station enchant apply (handle_station_request); cancelled=no enchant, cost rewrite |
| `player.trade` | before+after | yes | `result`, `cost` | player, villager, result, cost | VillagerTradeEvent/PlayerTradeEvent | ❌ | server.rs execute_trade_for before consuming inputs; cancelled=refuse trade |
| `player.sign_edit` | before+after | yes | `lines` | player, position, lines, side | SignChangeEvent / SignChangeEvent | ❌ | server.rs sign block-actor update packet handler; lines rewrite (filter), cancelled=keep old text |
| `player.book_edit` | before+after | yes | `title`, `pages` | player, item, title, pages, signing | PlayerEditBookEvent | ❌ | server.rs book edit packet handler; cancelled=discard edit |
| `player.bucket_fill` | before+after | yes | `item` | player, block, position, item | PlayerBucketFillEvent | ❌ | server.rs try_cauldron/bucket use in try_item_on_block; cancelled=no fill |
| `player.bucket_empty` | before+after | yes | `block` | player, block, position, item | PlayerBucketEmptyEvent | ❌ | server.rs bucket place in try_item_on_block; cancelled=no place |
| `player.portal` | before+after | yes | `to_position`, `to_dimension` | player, from_position, to_position, to_dimension, portal_type | PlayerPortalEvent | ❌ | server.rs tick_portals/travel_* before dimension change; cancelled=stay (see dimension_change) |
| `player.animation` | before+after | yes | `animation` | player, animation | PlayerAnimationEvent / PlayerAnimationEvent | ❌ | server.rs swing_arm + animate packet; cancelled=do not broadcast |
| `player.velocity` | before+after | yes | `velocity` | player, velocity, cause | PlayerVelocityEvent | ❌ | server.rs knockback_player + set_velocity action before Motion packet; velocity rewrite, cancelled=no knockback |
| `player.resource_pack_status` | after | no | — | player, status, pack_id | PlayerResourcePackStatusEvent / PlayerResourcePackResponseEvent | ❌ | server.rs resource-pack response packet handler |
| `player.input` | after | no | — | player, input_flags | PlayerInputEvent (PocketMine) | ❌ | server.rs handle_auth_input after apply; after-only, gate has_listeners (per-tick hot path) |

#### block (21)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `block.break` | before+after | yes | `drop_items`, `xp_drop` | player, block, position, dimension, drop_items, tool | BlockBreakEvent / BlockBreakEvent | ✅ | WIRED server.rs break_block; cancelled + drop_items honoured |
| `block.place` | before+after | yes | `block` | player, block, position, dimension, against, face, item | BlockPlaceEvent / BlockPlaceEvent | ✅ | WIRED server.rs place path; cancelled honoured, block rewrite TODO in integrator |
| `block.damage` | before+after | yes | `progress` | player, block, position, progress | BlockDamageEvent / BlockDamageEvent | ❌ | server.rs attack_block/tick_block_breaking start; cancelled=no crack progress |
| `block.interact` | before+after | yes | — | player, block, position, face, item | PlayerInteractEvent(block) / PlayerInteractEvent | ❌ | server.rs interact_block entry (doors/buttons/containers); cancelled=no use. Fires alongside player.interact |
| `block.form` | before+after | yes | `block` | block, position, dimension, cause | BlockFormEvent | ❌ | server.rs tick_weather_cycle snow/ice + concrete powder water; cancelled=no form |
| `block.fade` | before+after | yes | — | block, position, dimension | BlockFadeEvent | ❌ | server.rs ice/snow melt in tick_block_engines; cancelled=keep block |
| `block.grow` | before+after | yes | `block` | block, position, dimension, cause | BlockGrowEvent / BlockGrowEvent | ❌ | server.rs crop/sapling growth + grow_tree_at; cancelled=no growth |
| `block.spread` | before+after | yes | `block` | block, source, position, dimension | BlockSpreadEvent / BlockSpreadEvent | ❌ | server.rs grass/mycelium/fire spread in block tick; cancelled=no spread |
| `block.burn` | before+after | yes | — | block, position, dimension | BlockBurnEvent | ❌ | server.rs fire tick destroying block; cancelled=block survives |
| `block.ignite` | before+after | yes | `cause` | block, position, dimension, cause, player | BlockIgniteEvent | ❌ | server.rs try_ignite_portal/fire aspect/lava ignite; cancelled=no fire |
| `block.explode` | before+after | yes | `blocks`, `yield` | block, position, dimension, blocks, yield | BlockExplodeEvent / BlockExplodeEvent | ❌ | server.rs explode() for bed/anchor/respawn explosion; blocks rewrite=protected set, cancelled=no block damage |
| `block.piston_extend` | before+after | yes | `blocks` | position, direction, blocks, dimension | BlockPistonExtendEvent | ❌ | redstone.rs piston push via server.rs tick_block_engines; cancelled=piston stalls |
| `block.piston_retract` | before+after | yes | `blocks` | position, direction, blocks, dimension | BlockPistonRetractEvent | ❌ | redstone.rs piston pull (sticky) via server.rs; cancelled=stall |
| `block.dispense` | before+after | yes | `item` | block, position, item, velocity | BlockDispenseEvent | ❌ | server.rs dispense_from; cancelled=keep item, item rewrite |
| `block.redstone_change` | before+after | yes | `new_current` | block, position, old_current, new_current | BlockRedstoneEvent | ❌ | redstone.rs power change notify via server.rs; new_current rewrite; gate has_listeners (hot) |
| `block.leaves_decay` | before+after | yes | — | block, position, dimension | LeavesDecayEvent | ❌ | server.rs leaf decay in block tick; cancelled=keep leaves |
| `block.fertilize` | before+after | yes | — | player, block, position, item | BlockFertilizeEvent | ❌ | server.rs bonemeal use; cancelled=no growth, item kept |
| `block.fluid_flow` | before+after | yes | `block` | block, from_position, to_position, dimension | BlockFromToEvent / LiquidFlowEvent | ❌ | server.rs fluid tick; cancelled=no flow; gate has_listeners (very hot) |
| `block.physics` | before+after | yes | — | block, position, dimension | BlockPhysicsEvent | ❌ | server.rs notify_block_changed gravity/support checks; cancelled=skip physics; gate has_listeners (very hot) |
| `block.drop_item` | before+after | yes | `drops` | block, position, dimension, drops, player | BlockDropItemEvent | ❌ | server.rs block_drops/drop_at_block; drops rewrite, cancelled=no drops |
| `block.container_open` | before+after | yes | — | player, block, position, container_type | InventoryOpenEvent(container) | ❌ | server.rs open_container; cancelled=do not open (also inventory.open) |

#### entity (28)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `entity.spawn` | before+after | yes | `position`, `entity_type` | entity, entity_type, position, dimension, reason | EntitySpawnEvent/CreatureSpawnEvent / EntitySpawnEvent | ✅ | WIRED server.rs spawn_mob; cancelled honoured |
| `entity.despawn` | before+after | yes | `reason` | entity, reason | EntityRemoveEvent / EntityDespawnEvent | ❌ | server.rs remove_mob/despawn tick; cancelled=keep entity (not on death) |
| `entity.death` | before+after | yes | `drops`, `xp_drop` | entity, cause, killer, drops, xp_drop | EntityDeathEvent / EntityDeathEvent | ✅ | WIRED(after) server.rs mob death; ADD before: cancelled=survive, drops/xp rewrite |
| `entity.damage` | before+after | yes | `amount`, `cause` | entity, player, amount, cause, damager, projectile | EntityDamageByEntityEvent/EntityDamageEvent / EntityDamageEvent | ✅ | WIRED server.rs player_attack_mob + damage_player; TODO mob-on-mob inside entities tick (needs event queue out of mob tick) |
| `entity.regain_health` | before+after | yes | `amount` | entity, amount, cause | EntityRegainHealthEvent / EntityRegainHealthEvent | ❌ | server.rs heal paths + entity.heal action + regen tick; amount rewrite |
| `entity.target` | before+after | yes | `target` | entity, target, cause | EntityTargetEvent / EntityTargetEvent | ❌ | entities.rs AI target acquire -> server.rs event queue; cancelled=no aggro, target rewrite |
| `entity.teleport` | before+after | yes | `to_position` | entity, from_position, to_position, cause | EntityTeleportEvent / EntityTeleportEvent | ❌ | server.rs mob teleport (enderman/chorus/portal) + entity.teleport action; cancelled=stay |
| `entity.portal` | before+after | yes | `to_position`, `to_dimension` | entity, from_position, to_position, to_dimension | EntityPortalEvent | ❌ | server.rs tick_portals for mobs/items; cancelled=stay |
| `entity.explode` | before+after | yes | `blocks`, `yield`, `radius` | entity, position, dimension, blocks, radius, yield | EntityExplodeEvent / EntityExplodeEvent | ❌ | server.rs explode()/prime_tnt detonation; blocks rewrite, cancelled=no block damage |
| `entity.projectile_launch` | before+after | yes | `velocity`, `projectile_type` | entity, shooter, projectile_type, velocity | ProjectileLaunchEvent / ProjectileLaunchEvent | ❌ | server.rs throw_projectile/release_item bow; cancelled=no launch |
| `entity.projectile_hit` | before+after | yes | — | entity, shooter, hit_entity, hit_block, position | ProjectileHitEvent / ProjectileHitEvent | ❌ | server.rs projectile collision in tick_entities; cancelled=no hit effect |
| `entity.shoot_bow` | before+after | yes | `force`, `arrow` | entity, bow, arrow, force | EntityShootBowEvent | ❌ | server.rs release_item bow path; force rewrite, cancelled=no shot |
| `entity.tame` | before+after | yes | `owner` | entity, owner, player | EntityTameEvent | ❌ | server.rs interact_mob tame success; cancelled=stay wild |
| `entity.breed` | before+after | yes | `baby` | entity, mother, father, breeder, baby, xp | EntityBreedEvent | ❌ | entities.rs breeding -> server.rs spawn baby; cancelled=no baby |
| `entity.transform` | before+after | yes | — | entity, from_type, to_type, cause | EntityTransformEvent | ❌ | server.rs convert_mob (zombify/cure/lightning); cancelled=no convert |
| `entity.potion_effect` | before+after | yes | `effect`, `duration`, `amplifier` | entity, effect, duration, amplifier, cause, action | EntityPotionEffectEvent / EntityEffectEvent | ❌ | server.rs apply_potion_effect/apply_effect_player + add_effect actions; action=add\|remove\|clear, cancelled=no change |
| `entity.combust` | before+after | yes | `duration` | entity, duration, cause | EntityCombustEvent | ❌ | server.rs ignite_player/mob fire set; cancelled=do not ignite |
| `entity.mount` | before+after | yes | — | entity, vehicle, player | EntityMountEvent / EntityMountEvent | ✅ | server.rs mount_vehicle; cancelled=no mount |
| `entity.dismount` | before+after | yes | — | entity, vehicle, player | EntityDismountEvent | ✅ | server.rs dismount_vehicle; cancelled=stay mounted (not on death/quit) |
| `entity.leash` | before+after | yes | — | entity, holder, player | PlayerLeashEntityEvent | ❌ | server.rs interact_mob leash; cancelled=no leash |
| `entity.unleash` | before+after | yes | `reason` | entity, holder, reason | EntityUnleashEvent | ❌ | server.rs leash break/detach paths; cancelled=keep leash where possible |
| `entity.pickup_item` | before+after | yes | `count` | entity, item, count | EntityPickupItemEvent | ❌ | server.rs mob pickup (zombie/villager) in tick_entities; cancelled=leave item |
| `entity.drop_item` | before+after | yes | `item`, `count` | entity, item, count, cause | EntityDropItemEvent | ❌ | server.rs mob death/held drop paths; cancelled=no drop |
| `entity.interact` | before+after | yes | — | entity, player, item | PlayerInteractEntityEvent / EntityInteractEvent | ❌ | server.rs interact_mob entry; mirror of player.interact_entity from entity side |
| `entity.villager_trade` | before+after | yes | `result` | entity, player, result, cost | VillagerAcquireTradeEvent/TradeSelectEvent | ❌ | server.rs execute_trade_for (entity side of player.trade); cancelled=refuse |
| `entity.villager_profession` | before+after | yes | `profession` | entity, profession, position | VillagerCareerChangeEvent | ❌ | entities.rs profession claim/loss -> server.rs queue; cancelled=keep profession |
| `entity.raid` | before+after | yes | `wave` | position, dimension, wave, state | RaidTriggerEvent/RaidSpawnWaveEvent | ❌ | server.rs tick_raids start/wave; cancelled=skip wave/raid |
| `entity.lightning` | before+after | yes | `position` | position, dimension, cause | LightningStrikeEvent | ❌ | server.rs lightning spawn (weather/channeling); cancelled=no strike |

#### inventory (15)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `inventory.click` | before+after | yes | `result_item` | player, slot, item, cursor, action, container_type, raw | InventoryClickEvent / InventoryTransactionEvent | ✅ | WIRED(before) server.rs handle_inventory_transaction/item_stack_request; cancelled=resync; ADD after + decode slot/item/cursor into payload |
| `inventory.drag` | before+after | yes | — | player, slots, item, container_type | InventoryDragEvent | ❌ | server.rs stack-request drag handling; cancelled=resync inventory |
| `inventory.open` | before+after | yes | — | player, container_type, position, title | InventoryOpenEvent / InventoryOpenEvent | ✅ | server.rs open_container/open_main_inventory/open_trade; cancelled=do not open |
| `inventory.close` | after | no | — | player, container_type, position | InventoryCloseEvent / InventoryCloseEvent | ✅ | server.rs handle_container_close/close_current_window after close |
| `inventory.craft` | before+after | yes | `result`, `count` | player, result, count, recipe, grid | CraftItemEvent / CraftItemEvent | ❌ | server.rs craft_output/take_result_output; cancelled=no craft, result rewrite |
| `inventory.prepare_craft` | after | no | `result` | player, result, grid | PrepareItemCraftEvent | ❌ | server.rs craft_grid recompute after grid change; result advisory |
| `inventory.smelt` | before+after | yes | `result`, `xp` | position, input, result, xp, dimension | FurnaceSmeltEvent | ❌ | server.rs tick_containers furnace finish; cancelled=stall, result rewrite |
| `inventory.brew` | before+after | yes | `results` | position, ingredient, results, dimension | BrewEvent | ❌ | server.rs tick_containers brewing finish; cancelled=no brew |
| `inventory.anvil` | before+after | yes | `result`, `cost`, `rename` | player, result, cost, rename, position | PrepareAnvilEvent | ❌ | server.rs anvil_rename_and_book_combine; cancelled=no output, cost rewrite |
| `inventory.grindstone` | before+after | yes | `result`, `xp` | player, result, xp, position | GrindstoneEvent | ❌ | server.rs grindstone output take; cancelled=no take |
| `inventory.smithing` | before+after | yes | `result` | player, result, position | SmithItemEvent | ❌ | server.rs smithing_output take; cancelled=no take |
| `inventory.move_item` | before+after | yes | `count`, `item` | from_position, to_position, item, count, cause | InventoryMoveItemEvent / InventoryMoveItemEvent | ❌ | server.rs hopper/dropper transfer in tick_containers; cancelled=no transfer; gate has_listeners |
| `inventory.item_break` | after | no | — | player, item, slot | PlayerItemBreakEvent | ❌ | server.rs damage_held when durability hits 0 |
| `inventory.item_damage` | before+after | yes | `damage` | player, item, slot, damage | PlayerItemDamageEvent | ❌ | server.rs damage_held; damage rewrite (0=unbreakable), cancelled=no wear |
| `inventory.armor_change` | before+after | yes | `new_item` | player, slot, old_item, new_item | PlayerArmorChangeEvent | ❌ | server.rs armor slot equip paths (click/right-click equip); cancelled=revert equip |

#### world (11)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `world.load` | after | no | — | world, dimension, seed | WorldLoadEvent / WorldLoadEvent | ❌ | server.rs Game::new world init + dimension first load |
| `world.unload` | before+after | yes | — | world, dimension | WorldUnloadEvent / WorldUnloadEvent | ❌ | server.rs shutdown/dimension unload; cancelled=keep loaded (not on shutdown) |
| `world.save` | before+after | yes | — | world, dimension, cause | WorldSaveEvent / WorldSaveEvent | ❌ | server.rs tick_autosave/save_all_players; cancelled=skip this save (not shutdown save) |
| `world.chunk_load` | after | no | — | chunk, dimension, new_chunk | ChunkLoadEvent / ChunkLoadEvent | ❌ | server.rs materialise_chunk/chunk first generated; after only, gate has_listeners |
| `world.chunk_unload` | before+after | yes | — | chunk, dimension | ChunkUnloadEvent / ChunkUnloadEvent | ❌ | server.rs chunk eviction; cancelled=keep loaded |
| `world.weather_change` | before+after | yes | `weather` | weather, previous_weather, dimension | WeatherChangeEvent / WeatherChangeEvent | ✅ | server.rs tick_weather_cycle + world.set_weather action; cancelled=keep weather |
| `world.thunder_change` | before+after | yes | `thundering` | thundering, dimension | ThunderChangeEvent | ❌ | server.rs tick_weather_cycle thunder edge; cancelled=keep state |
| `world.time_skip` | before+after | yes | `skip_amount`, `reason` | skip_amount, reason, time_of_day | TimeSkipEvent | ❌ | server.rs try_skip_night + world.set_time action; skip_amount rewrite |
| `world.portal_create` | before+after | yes | — | position, dimension, portal_type, player | PortalCreateEvent | ❌ | server.rs try_ignite_portal success; cancelled=no portal frame activation |
| `world.structure_grow` | before+after | yes | — | position, dimension, species, player | StructureGrowEvent | ❌ | server.rs grow_tree_at (sapling/bonemeal); cancelled=no tree |
| `world.explosion` | before+after | yes | `blocks`, `radius` | position, dimension, blocks, radius, cause | ExplosionPrimeEvent/EntityExplodeEvent | ✅ | server.rs explode() entry (any cause); cancelled=no explosion at all |

#### server (6)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `server.load` | after | no | — | version, motd | ServerLoadEvent | ❌ | server.rs run() after plugins load_all + world ready, before accepting joins |
| `server.shutdown` | before+after | no | `reason` | reason | ServerShutdownEvent (PocketMine) | ❌ | server.rs shutdown() entry: before = last chance (not cancellable), after = plugins disabling |
| `server.tick` | after | no | — | tick, tps, mspt | ServerTickEvent (Endstone/PocketMine-ish) | ✅ | server.rs tick_world end; after only, gate has_listeners (every tick) |
| `server.command` | before+after | yes | `command` | sender, command, source | ServerCommandEvent / ServerCommandEvent | ❌ | server.rs console_command entry; cancelled=do not run, command rewrite |
| `server.ping` | before+after | yes | `motd`, `max_players`, `online_players` | address, motd, online_players, max_players, version | ServerListPingEvent / QueryRegenerateEvent | ❌ | raknet.rs unconnected ping reply builder via server.rs callback; motd/count rewrite |
| `server.broadcast` | before+after | yes | `message`, `recipients` | message, recipients, source | BroadcastMessageEvent | ❌ | server.rs broadcast() + broadcast action; message rewrite, cancelled=suppress |

#### plugin (4)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `plugin.load` | after | no | — | plugin | PluginLoadEvent (PocketMine-ish) | ✅ | WIRED plugins.rs load_one success fire_after |
| `plugin.enable` | after | no | — | plugin | PluginEnableEvent / PluginEnableEvent | ✅ | WIRED plugins.rs enable() |
| `plugin.disable` | after | no | — | plugin | PluginDisableEvent / PluginDisableEvent | ✅ | WIRED plugins.rs disable() |
| `plugin.reload` | after | no | — | plugin, rolled_back | (velors) plugin reload | ✅ | WIRED plugins.rs reload() |

#### form (1)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `form.response` | after | no | — | player, form_id, response, closed | (Bedrock) ModalFormResponse | ✅ | WIRED plugins.rs handle_form_response, owning plugin only |

#### permission (2)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `permission.grant` | after | no | — | player, node, source | (velors) permission grant | ✅ | WIRED plugins.rs permissions.grant host call after save_grants |
| `permission.revoke` | after | no | — | player, node, source | (velors) permission revoke | ✅ | WIRED plugins.rs permissions.revoke host call after save_grants |

#### service (2)

| Event | Phase | Cancellable | Mutable | Payload | Paper/PocketMine | Wired | Wiring |
|---|---|---|---|---|---|---|---|
| `service.register` | after | no | — | service, plugin, version, priority | ServiceRegisterEvent | ✅ | WIRED plugins.rs services.register success |
| `service.unregister` | after | no | — | service, plugin | ServiceUnregisterEvent | ✅ | WIRED plugins.rs cleanup_registrations service drop |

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
  `world.set_block`, `world.set_time(time_of_day 0..24000)`,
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
   supplies payload + honours the result. Suggested order:
   player.move/interact/item_*/held_item_change, inventory
   open/close/craft, entity target/projectile/potion_effect,
   world weather/time/chunk, server command/shutdown/tick/ping,
   then block physics-family (hot, gate carefully). Mob-on-mob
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

9. **Next-wave events + animation actions (072-wave2-C)**:
   wire `NEXT_WAVE_EVENTS` in order using the payload builders
   + `event_outcome` applier in `plugins.rs` (exact call site
   per event is its Wiring column above; PARALLEL_NOTES
   072-wave2-C groups them by server.rs function). Appliers
   for `player/entity.play_animation` (Animate action for
   swing/crit/wake/row, AnimateEntity 0x9E for named addon
   animations) and `world/player.stop_sound` (StopSound 0x57,
   builder `animations::stop_sound_packet`). Snapshot feeds:
   add `tps`/`mspt` to the server snapshot, `pose` to the
   player record, `effects` to entity records; biomes already
   fed chunk-keyed (reader fixed wave2-C).

## Honest limits (API 0.1)

- No WASM transport yet; Android has no working plugin transport.
- No Bukkit/PocketMine plugin compatibility.
- No custom blocks/items/entities (Bedrock clients need packs).
- No packet-level events. Forms/scoreboard/bossbar API data is
  validated/queued in `plugins.rs`; packet application needs the
  server hooks above.
- `inventory.click` payload is opaque; mob-on-mob before-damage
  inside the mob tick is not fired.
- Event catalog is complete (130) but only the ✅ rows are wired
  (41 today); ❌ events dispatch through the bus and log
  "not wired yet" at registration until their hook lands.
- Subprocess plugins need the interpreter/binary on the machine
  (desktop only); native plugins are per-platform builds, trusted,
  and cannot hot-reload. A hung native handler freezes the tick
  (watchdog names it; it cannot be killed).
- Capabilities gate the host API, not the OS. Permission grants
  are name-based (offline mode), like ops.txt.
- Typed command values are validated server-side; typed SDK
  parameter surfacing is a follow-up (raw `args` still delivered).
