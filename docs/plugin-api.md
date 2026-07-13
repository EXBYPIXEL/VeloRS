# Plugin API Reference

## Table of Contents

- [Overview](#overview)
- [Plugin Manifest](#plugin-manifest)
- [Plugin Lifecycle](#plugin-lifecycle)
- [Event Bus](#event-bus)
- [Service Registry](#service-registry)
- [Configuration](#configuration)
- [PocketMine Compatibility](#pocketmine-compatibility)
- [Versioning & Stability](#versioning--stability)

## Overview

VeloRS plugins are native Rust code compiled as dynamic libraries (`cdylib`), loaded by `velors-server` at startup. Plugins interact with the core server through `velors-plugin-api`: an event bus for reacting to gameplay events, a service registry for exposing/consuming functionality across plugins, and a configuration loader.

Because plugins share the server's process space, they run with full performance (no IPC or serialization overhead to talk to the core), at the cost of running with the same privileges as the server itself — see the note in [SECURITY.md](../SECURITY.md#security-relevant-design-notes).

## Plugin Manifest

Every plugin ships a `plugin.toml`:

```toml
[plugin]
name = "example-plugin"
version = "0.3.1"
api-version = "1.0"
entry = "libexample_plugin.so"      # .dll on Windows, .dylib on macOS
authors = ["Your Name"]
description = "Short description of what this plugin does"

[dependencies]
# other plugins this one requires to be loaded first
economy-core = ">=1.2"
```

`api-version` is checked against the running server's `velors-plugin-api` version at load time; a mismatch beyond the compatibility window described in [Versioning & Stability](#versioning--stability) prevents the plugin from loading, with a clear error rather than a crash.

## Plugin Lifecycle

```rust
use velors_plugin_api::{Plugin, EventBus, PluginContext};

pub struct ExamplePlugin {
    enabled_since: Option<std::time::Instant>,
}

impl Plugin for ExamplePlugin {
    fn on_load(&mut self, ctx: &PluginContext) {
        // Called once, before on_enable. Good place to read config.
    }

    fn on_enable(&mut self, bus: &mut EventBus, ctx: &PluginContext) {
        self.enabled_since = Some(std::time::Instant::now());
        // Subscribe to events, register services here.
    }

    fn on_disable(&mut self, ctx: &PluginContext) {
        // Called on server shutdown or plugin reload. Clean up any
        // resources (timers, background tasks) here.
    }
}

velors_plugin_api::export_plugin!(ExamplePlugin);
```

## Event Bus

Plugins subscribe to typed events. Handlers run synchronously within the tick they're dispatched from — long-running work should be handed off to a background task rather than blocking the handler.

```rust
bus.subscribe::<events::PlayerJoinEvent>(|event, ctx| {
    ctx.broadcast(&format!("{} joined the server", event.player_name()));
});

bus.subscribe::<events::BlockBreakEvent>(|event, ctx| {
    if event.block_type() == "bedrock" {
        event.cancel(); // prevent the break
    }
});
```

Common event categories: `PlayerJoinEvent` / `PlayerQuitEvent`, `BlockBreakEvent` / `BlockPlaceEvent`, `EntityDamageEvent` / `EntityDeathEvent`, `InventoryTransactionEvent`, `CommandExecuteEvent`. Events that represent an action the server hasn't yet committed to (block break, inventory transaction) are cancellable; events representing something that already happened (player quit) are not.

## Service Registry

Plugins can expose functionality for other plugins to consume, without a direct crate dependency between them:

```rust
// Plugin A: registers a service
ctx.services().register::<dyn EconomyService>(Box::new(MyEconomy::new()));

// Plugin B: consumes it, if present
if let Some(economy) = ctx.services().get::<dyn EconomyService>() {
    economy.withdraw(player_id, 100)?;
}
```

Service lookups are optional by design — a plugin depending on an unregistered service should degrade gracefully rather than panic, unless the dependency is declared as required in `plugin.toml`, in which case the server refuses to enable the dependent plugin with a clear error.

## Configuration

Each plugin owns `plugins/<name>/config.toml`, loaded and validated against a schema the plugin defines:

```rust
#[derive(serde::Deserialize, velors_plugin_api::Config)]
struct ExampleConfig {
    #[config(default = "5")]
    max_warps_per_player: u32,
}
```

## PocketMine Compatibility

The optional `velors-pmmp-compat` crate maps PocketMine-MP-shaped API calls (event names, method signatures, and the general listener/permission model) onto VeloRS's native event bus and service registry. It's a compatibility shim for **porting** plugin logic — VeloRS does not execute PHP.

| PMMP Concept | VeloRS Equivalent |
|---|---|
| `Listener` implementing `onEvent(Event $event)` | `EventBus::subscribe::<T>()` closure |
| `PlayerJoinEvent` | `events::PlayerJoinEvent` |
| `BlockBreakEvent::setCancelled()` | `event.cancel()` |
| Permission node string (`"myplugin.use"`) | Same string format, resolved via `permissions.toml` |
| `Server::getInstance()->broadcastMessage()` | `ctx.broadcast(&str)` |

Coverage is expanding over time — see [ROADMAP.md](../ROADMAP.md#m3--plugin-ecosystem) for what's mapped versus planned, and open an issue if a PMMP API shape you rely on isn't yet covered.

## Versioning & Stability

`velors-plugin-api` follows semantic versioning once VeloRS reaches 1.0. Before 1.0:

- Patch releases (`0.1.x`) never break the plugin API.
- Minor releases (`0.x.0`) may include breaking changes, always noted in `CHANGELOG.md` under a "Plugin API" heading with a migration note.
- A plugin's `api-version` field is checked against the server's version; the server will refuse to load a plugin built against an incompatible major/minor version rather than risk undefined behavior from an ABI mismatch.
