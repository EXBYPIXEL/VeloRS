//! Hello plugin (Rust, native cdylib) — the recommended path.
//! Build: cargo build --release
//! Then copy target/release/libhello_rust.so (hello_rust.dll on
//! Windows) + velors-plugin.toml + config.default.toml into
//! plugins/hello-rust/. See docs/PLUGINS.md.
use velors_plugin_sdk::*;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    const EVENTS: &'static [EventSpec] = &[
        EventSpec::after("player.join"),
        EventSpec::before("player.chat"),
        EventSpec::before("block.break")
            .priority("high")
            .ignore_cancelled(),
    ];
    const COMMANDS: &'static [CommandSpec] = &[
        CommandSpec::new("hello", "Say hello from the plugin")
            .params(&["message:message:optional"]),
    ];

    fn on_enable(&mut self, ctx: &mut Context) {
        ctx.info("hello-rust enabled");
        ctx.run_timer("announce", 20 * 60, 20 * 60);
    }

    fn on_task(&mut self, ctx: &mut Context, _id: u64, name: &str) {
        if name == "announce" {
            let greeting = ctx.config()
                .get("greeting")
                .and_then(|g| g.as_str())
                .unwrap_or("salam")
                .to_string();
            ctx.broadcast(&format!("[hello] {} az plugin!", greeting));
        }
    }

    fn on_join(&mut self, ctx: &mut Context, e: &mut JoinEvent) {
        ctx.send_message(&e.player, "khosh umadi! /hello ro emtehan kon");
    }

    fn on_chat(&mut self, ctx: &mut Context, e: &mut ChatEvent) {
        if e.message.trim().eq_ignore_ascii_case("ping") {
            ctx.send_message(&e.player, "pong! (az hello-rust)");
        }
    }

    fn on_block_break(&mut self, ctx: &mut Context, e: &mut BlockEvent) {
        if e.block == "minecraft:diamond_ore" { // demo protection
            e.cancelled = true;
            ctx.send_message(
                &e.player, "diamond ore protected-e (hello-rust)");
        }
    }

    fn on_command(
        &mut self,
        ctx: &mut Context,
        cmd: &CommandContext,
    ) -> Result<String, String> {
        let count = ctx.kv_get("hellos").as_i64().unwrap_or(0) + 1;
        ctx.kv_set("hellos", serde_json::json!(count));
        Ok(format!("salam {}! (hello #{})", cmd.sender.name, count))
    }
}

export_plugin!(Hello);
