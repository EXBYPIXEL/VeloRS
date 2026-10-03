//! The event model: the [`Event`] marker, [`Cancellable`] events, and handler
//! [`EventPriority`].
//!
//! Design follows Bukkit/Paper + PocketMine event conventions: handlers run in
//! priority order from lowest to highest, a cancellable event can be cancelled
//! by a handler, and a handler may opt to still run for already-cancelled
//! events. Events are plain typed structs the bus dispatches by type.

/// Marker for a type that can be dispatched through the [`crate::EventBus`].
///
/// `'static` so the bus can key handlers by `TypeId`; `Send` so events can
/// cross the tick/worker boundary.
pub trait Event: 'static + Send {}

/// An event whose handlers can cancel it (block placement, chat, damage, …).
pub trait Cancellable {
    /// Whether the event has been cancelled.
    fn is_cancelled(&self) -> bool;
    /// Sets the cancelled state.
    fn set_cancelled(&mut self, cancelled: bool);
    /// Cancels the event.
    fn cancel(&mut self) {
        self.set_cancelled(true);
    }
}

/// Handler execution order (lowest runs first; `Monitor` runs last and must not
/// mutate the event — for observation/logging only), matching Bukkit/pmmp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum EventPriority {
    /// Runs first; least authoritative.
    Lowest = 0,
    /// Low priority.
    Low = 1,
    /// Default priority.
    #[default]
    Normal = 2,
    /// High priority.
    High = 3,
    /// Runs last among mutating handlers; most authoritative.
    Highest = 4,
    /// Observation only; runs after all others and must not change the event.
    Monitor = 5,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priorities_order_lowest_to_monitor() {
        assert!(EventPriority::Lowest < EventPriority::Normal);
        assert!(EventPriority::Normal < EventPriority::Highest);
        assert!(EventPriority::Highest < EventPriority::Monitor);
        assert_eq!(EventPriority::default(), EventPriority::Normal);
    }
}
