//! The Velors plugin API: a typed event bus, plugin lifecycle, and the tick
//! scheduler.
//!
//! Phase 10 delivers the public plugin surface: cancellable, priority-ordered
//! [`events`] on a typed [`EventBus`]; the [`Plugin`] trait and
//! [`PluginManager`] lifecycle (load → enable in dependency order → disable);
//! and a tick [`Scheduler`] for delayed/repeating tasks. Plugins register
//! handlers and tasks through a [`PluginContext`]; the events carry plain data
//! so this crate is independent of the world/entity crates, and the engine
//! wires concrete world/player/command handles onto the context in a later
//! integration slice.

#![deny(missing_docs)]

pub mod bus;
pub mod event;
pub mod events;
pub mod plugin;
pub mod scheduler;

pub use bus::EventBus;
pub use event::{Cancellable, Event, EventPriority};
pub use events::{
    BlockBreakEvent, BlockPlaceEvent, ChatEvent, ChunkLoadEvent, EntityDamageEvent,
    PlayerJoinEvent, PlayerMoveEvent, PlayerQuitEvent, ServerTickEvent,
};
pub use plugin::{Plugin, PluginContext, PluginManager, PluginMeta};
pub use scheduler::{Scheduler, TaskHandle};
