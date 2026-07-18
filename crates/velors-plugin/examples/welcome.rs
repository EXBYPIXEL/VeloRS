//! Example plugin: greets joining players and announces on an interval.
//!
//! Demonstrates the public API surface — event handlers (PlayerJoin, Chat) and
//! a repeating scheduler task — with no engine forking. Run the tests in this
//! file with `cargo test --example welcome`.

use velors_plugin::{
    ChatEvent, EventPriority, PlayerJoinEvent, Plugin, PluginContext, PluginManager, PluginMeta,
};

/// A plugin that customizes join messages and the chat format.
struct WelcomePlugin;

impl Plugin for WelcomePlugin {
    fn meta(&self) -> PluginMeta {
        let mut meta = PluginMeta::new("Welcome", "1.0.0");
        meta.authors = vec!["Velors".into()];
        meta
    }

    fn on_enable(&mut self, ctx: &mut PluginContext) {
        // Rewrite the join broadcast.
        ctx.events
            .on::<PlayerJoinEvent, _>(EventPriority::Normal, |event| {
                event.message = format!("Welcome, {}! Enjoy your stay.", event.name);
            });
        // Give chat a server-branded format.
        ctx.events.on::<ChatEvent, _>(EventPriority::High, |event| {
            event.format = "[Velors] {name}: {message}".into();
        });
        // Announce every 30 seconds (600 ticks) via the scheduler.
        ctx.scheduler.run_repeating(600, 600, || {
            // A real plugin would broadcast; the example just shows the hook.
        });
    }
}

fn main() {
    let mut manager = PluginManager::new();
    manager.load(Box::new(WelcomePlugin));
    manager.enable_all();
    println!(
        "Welcome plugin enabled with {} handler(s)",
        manager.events.handler_count()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_plugin_customizes_join_and_chat() {
        let mut manager = PluginManager::new();
        manager.load(Box::new(WelcomePlugin));
        manager.enable_all();

        let mut join = PlayerJoinEvent {
            player_id: 1,
            name: "Steve".into(),
            message: "Steve joined".into(),
        };
        manager.events.dispatch(&mut join);
        assert_eq!(join.message, "Welcome, Steve! Enjoy your stay.");

        let mut chat = ChatEvent::new(1, "Steve".into(), "hi".into());
        manager.events.dispatch_cancellable(&mut chat);
        assert_eq!(chat.rendered(), "[Velors] Steve: hi");
    }
}
