# Plugin Guide

Velors plugins are native Rust crates that implement the `Plugin` trait from
`velors-plugin`. A plugin registers **event handlers** and **scheduled tasks**
during its lifecycle; the server drives both.

## A minimal plugin

```rust
use velors_plugin::{
    Plugin, PluginContext, PluginMeta, PlayerJoinEvent, ChatEvent, EventPriority,
};

struct Welcome;

impl Plugin for Welcome {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("Welcome", "1.0.0")
    }

    fn on_enable(&mut self, ctx: &mut PluginContext) {
        // Rewrite the join broadcast.
        ctx.events.on::<PlayerJoinEvent, _>(EventPriority::Normal, |e| {
            e.message = format!("Welcome, {}!", e.name);
        });

        // Brand the chat format.
        ctx.events.on::<ChatEvent, _>(EventPriority::High, |e| {
            e.format = "[Velors] {name}: {message}".into();
        });

        // Announce every 30 seconds (600 ticks).
        ctx.scheduler.run_repeating(600, 600, || {
            // broadcast here
        });
    }
}
```

See `crates/velors-plugin/examples/welcome.rs` for the full, tested example.

## Events

Events are typed structs dispatched through the bus. Handlers run in
`EventPriority` order (`Lowest` → `Highest`, then `Monitor` for observation).

| Event | Cancellable | Fires when |
|---|---|---|
| `PlayerJoinEvent` / `PlayerQuitEvent` | no | a player joins / leaves |
| `PlayerMoveEvent` | yes | a player moves (cancel to snap back) |
| `BlockBreakEvent` / `BlockPlaceEvent` | yes | a block is broken / placed |
| `EntityDamageEvent` | yes | an entity is about to take damage |
| `ChatEvent` | yes | a player sends chat (edit `message`/`format`) |
| `ChunkLoadEvent` | no | a chunk loads |
| `ServerTickEvent` | no | every server tick |

Cancelling a cancellable event stops lower-priority handlers unless they opted
in with `on_with(.., ignore_cancelled = true, ..)`. `Monitor` handlers must not
mutate the event — they are for logging and metrics.

## The scheduler

`ctx.scheduler` runs tasks against the tick loop:

- `run_later(delay, task)` — run once after `delay` ticks.
- `run_repeating(delay, period, task)` — run every `period` ticks.
- `cancel(handle)` — stop a task by its returned `TaskHandle`.

Sync tasks run inline on the tick thread; hand long work to an async runtime and
post the result back as a follow-up task.

## Lifecycle

`on_load` runs for every plugin before any are enabled; `on_enable` runs in
dependency order (a plugin's `depends` load first); `on_disable` runs in reverse
on shutdown. Register handlers and tasks in `on_enable`.

## Stability

The plugin API is semver-stable from v0.1. Breaking changes ship with a
documented migration note. Events carry plain data (ids, positions, names); the
engine supplies concrete world/player/command handles on the `PluginContext` as
those APIs stabilize.
