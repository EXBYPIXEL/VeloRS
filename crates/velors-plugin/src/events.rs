//! The core gameplay events plugins subscribe to.
//!
//! Event set and cancellability follow Bukkit/Paper + PocketMine: player
//! lifecycle, movement, block break/place, entity damage, chat, chunk load,
//! and the server tick. Events carry plain data (ids, positions, names) rather
//! than engine handles, so `velors-plugin` stays independent of the world/
//! entity crates; the engine fills the data in and applies the outcome.

use crate::event::{Cancellable, Event};

/// A player joined the server.
#[derive(Debug, Clone)]
pub struct PlayerJoinEvent {
    /// The player's runtime entity id.
    pub player_id: u64,
    /// The player's name.
    pub name: String,
    /// The join message broadcast to others (editable).
    pub message: String,
}
impl Event for PlayerJoinEvent {}

/// A player left the server.
#[derive(Debug, Clone)]
pub struct PlayerQuitEvent {
    /// The player's runtime entity id.
    pub player_id: u64,
    /// The player's name.
    pub name: String,
    /// The quit message broadcast to others (editable).
    pub message: String,
}
impl Event for PlayerQuitEvent {}

/// A player moved. Cancellable — cancelling snaps them back.
#[derive(Debug, Clone)]
pub struct PlayerMoveEvent {
    /// The player's runtime entity id.
    pub player_id: u64,
    /// Previous position.
    pub from: (f64, f64, f64),
    /// Attempted position (a handler may overwrite it to redirect).
    pub to: (f64, f64, f64),
    cancelled: bool,
}
impl PlayerMoveEvent {
    /// A move event from `from` to `to`.
    pub fn new(player_id: u64, from: (f64, f64, f64), to: (f64, f64, f64)) -> Self {
        Self {
            player_id,
            from,
            to,
            cancelled: false,
        }
    }
}
impl Event for PlayerMoveEvent {}
impl Cancellable for PlayerMoveEvent {
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }
}

/// A block is being broken. Cancellable.
#[derive(Debug, Clone)]
pub struct BlockBreakEvent {
    /// The breaking player's runtime entity id.
    pub player_id: u64,
    /// Block position.
    pub position: (i32, i32, i32),
    /// The block's runtime id.
    pub block: u32,
    cancelled: bool,
}
impl BlockBreakEvent {
    /// A break event.
    pub fn new(player_id: u64, position: (i32, i32, i32), block: u32) -> Self {
        Self {
            player_id,
            position,
            block,
            cancelled: false,
        }
    }
}
impl Event for BlockBreakEvent {}
impl Cancellable for BlockBreakEvent {
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }
}

/// A block is being placed. Cancellable.
#[derive(Debug, Clone)]
pub struct BlockPlaceEvent {
    /// The placing player's runtime entity id.
    pub player_id: u64,
    /// Block position.
    pub position: (i32, i32, i32),
    /// The block runtime id being placed.
    pub block: u32,
    cancelled: bool,
}
impl BlockPlaceEvent {
    /// A place event.
    pub fn new(player_id: u64, position: (i32, i32, i32), block: u32) -> Self {
        Self {
            player_id,
            position,
            block,
            cancelled: false,
        }
    }
}
impl Event for BlockPlaceEvent {}
impl Cancellable for BlockPlaceEvent {
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }
}

/// An entity is about to take damage. Cancellable; damage is editable.
#[derive(Debug, Clone)]
pub struct EntityDamageEvent {
    /// The victim's runtime entity id.
    pub victim_id: u64,
    /// The attacker's runtime entity id, if any.
    pub attacker_id: Option<u64>,
    /// Base damage (a handler may scale it).
    pub damage: f32,
    cancelled: bool,
}
impl EntityDamageEvent {
    /// A damage event.
    pub fn new(victim_id: u64, attacker_id: Option<u64>, damage: f32) -> Self {
        Self {
            victim_id,
            attacker_id,
            damage,
            cancelled: false,
        }
    }
}
impl Event for EntityDamageEvent {}
impl Cancellable for EntityDamageEvent {
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }
}

/// A player sent a chat message. Cancellable; format/message editable.
#[derive(Debug, Clone)]
pub struct ChatEvent {
    /// The sender's runtime entity id.
    pub player_id: u64,
    /// The sender's name.
    pub name: String,
    /// The message (a handler may rewrite it).
    pub message: String,
    /// The broadcast format (`{name}`, `{message}` placeholders).
    pub format: String,
    cancelled: bool,
}
impl ChatEvent {
    /// A chat event with the default format.
    pub fn new(player_id: u64, name: String, message: String) -> Self {
        Self {
            player_id,
            name,
            message,
            format: "<{name}> {message}".into(),
            cancelled: false,
        }
    }

    /// The rendered chat line after applying the format.
    pub fn rendered(&self) -> String {
        self.format
            .replace("{name}", &self.name)
            .replace("{message}", &self.message)
    }
}
impl Event for ChatEvent {}
impl Cancellable for ChatEvent {
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }
}

/// A chunk was loaded (not cancellable; observational).
#[derive(Debug, Clone, Copy)]
pub struct ChunkLoadEvent {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
    /// Whether the chunk was newly generated (vs. loaded from disk).
    pub newly_generated: bool,
}
impl Event for ChunkLoadEvent {}

/// The server ticked (not cancellable; observational). Carries the tick number.
#[derive(Debug, Clone, Copy)]
pub struct ServerTickEvent {
    /// The current tick counter.
    pub tick: u64,
}
impl Event for ServerTickEvent {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellable_events_toggle() {
        let mut e = BlockBreakEvent::new(1, (0, 64, 0), 2403);
        assert!(!e.is_cancelled());
        e.cancel();
        assert!(e.is_cancelled());
    }

    #[test]
    fn chat_renders_with_format() {
        let mut e = ChatEvent::new(1, "Steve".into(), "hi".into());
        assert_eq!(e.rendered(), "<Steve> hi");
        e.format = "[{name}] {message}!".into();
        assert_eq!(e.rendered(), "[Steve] hi!");
    }
}
