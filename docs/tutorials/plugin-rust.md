# Writing a velors plugin in Rust (recommended)

Rust plugins are native `cdylib`s loaded in-process: fastest
dispatch (~5 µs/handler measured), type-safe typed events, full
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
