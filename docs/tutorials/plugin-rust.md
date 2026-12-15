# Writing a velors plugin in Rust (recommended)

Rust plugins are native `cdylib`s loaded in-process: fastest
dispatch, type-safe typed events, full
API. Trusted code only — a segfault kills the server, and reload
needs a restart. Full reference: [../PLUGINS.md](../PLUGINS.md).
Example: `examples/plugins/hello-rust/`, SDK: `sdk/rust/`.

## 1. Crate

```toml
[package]
name = "my-plugin"
version = "1.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
velors-plugin-sdk = { path = "../../sdk/rust" }  # adjust path

[profile.release]
panic = "unwind"   # SDK catches panics at the ABI boundary
```

## 2. Code

```rust
use velors_plugin_sdk::*;

#[derive(Default)]
struct MyPlugin;

impl Plugin for MyPlugin {
    const EVENTS: &'static [EventSpec] = &[
        EventSpec::after("player.join"),
        EventSpec::before("player.chat"),
        EventSpec::before("block.break")
            .priority("high").ignore_cancelled(),
    ];
    const COMMANDS: &'static [CommandSpec] = &[
        CommandSpec::new("kit", "Claim a kit")
            .permission("my-plugin.kit"),
    ];

    fn on_enable(&mut self, ctx: &mut Context) {
        ctx.info("my-plugin enabled");
        ctx.run_timer("announce", 20 * 60, 20 * 60);
    }

    fn on_task(&mut self, ctx: &mut Context, _id: u64, name: &str) {
        if name == "announce" {
            ctx.broadcast("hello from my-plugin");
        }
    }

    fn on_join(&mut self, ctx: &mut Context, e: &mut JoinEvent) {
        ctx.send_message(&e.player, "khosh umadi!");
    }

    fn on_chat(&mut self, ctx: &mut Context, e: &mut ChatEvent) {
        if e.message == "ping" {
            ctx.send_message(&e.player, "pong!");
        }
    }

    fn on_block_break(&mut self, ctx: &mut Context, e: &mut BlockEvent) {
        if e.block == "minecraft:diamond_ore" {
            e.cancelled = true;
            ctx.send_message(&e.player, "protected!");
        }
    }

    fn on_command(&mut self, ctx: &mut Context, cmd: &CommandContext)
        -> Result<String, String>
    {
        ctx.give(&cmd.sender, "minecraft:bread", 4);
        Ok("kit dadi!".into())
    }
}

export_plugin!(MyPlugin);
```

Only events listed in `EVENTS` are dispatched to you — everything
else costs nothing. Other events arrive via `on_event`
(`GenericEvent`).

## 3. Build + install

```sh
cargo build --release
mkdir -p plugins/my-plugin
cp target/release/libmy_plugin.so plugins/my-plugin/   # .dll on Windows
cat > plugins/my-plugin/velors-plugin.toml <<'TOML'
id = "my-plugin"
name = "My Plugin"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "native"
entry = "libmy_plugin.so"
TOML
```

Restart velors. Native plugins are per-platform builds and cannot
hot-reload (`/plugins reload` says so honestly).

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
(`.params(&["count:int", "mode:enum(easy|hard):optional"])`;
typed values ride in `sender.typed_args` until the SDK surfaces
them). Commands also run from the server console
(`cmd.sender.name == "CONSOLE"`) unless the manifest sets
`console = false`. World/UI in a few lines:

```rust
let block = ctx.host_call("world.get_block",
    serde_json::json!({"x": 0, "y": 64, "z": 0}));
ctx.host_call("player.send_form", serde_json::json!({
    "player": cmd.sender.name, "title": "Hi",
    "content": "salam!", "buttons": ["OK"]}));
// answer arrives via on_event as form.response
```

Native handlers are timed: over the manifest deadline (default
250 ms, cap 1000 ms) the watchdog logs the stuck handler, the
result is discarded and a strike counts (3 = auto-disable). A
handler that never returns still freezes the server — trusted
code. Desktop only (no Android transport yet — see
../PLUGINS.md).
