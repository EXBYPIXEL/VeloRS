//! The typed event bus: register handlers per event type and priority, then
//! dispatch an event through them in order.
//!
//! Handlers are stored type-erased keyed by the event's `TypeId` and, within a
//! type, sorted by [`EventPriority`]. Dispatch downcasts back to the concrete
//! event and runs each handler; cancellable events skip lower-priority handlers
//! that opted out of cancelled events. This mirrors Bukkit/pmmp's
//! `HandlerList` but with Rust's type system instead of reflection.

use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::event::{Cancellable, Event, EventPriority};

/// A type-erased handler callback: takes the event as `&mut dyn Any`.
type Callback = Box<dyn FnMut(&mut dyn Any) + Send>;

/// A registered handler: its priority, whether it ignores cancelled events, and
/// the type-erased closure.
struct Handler {
    priority: EventPriority,
    ignore_cancelled: bool,
    callback: Callback,
}

/// Dispatches events to registered handlers by type and priority.
///
/// Thread affinity: owned by the plugin manager on the main/tick thread; not
/// internally synchronized (handlers run synchronously during dispatch).
pub struct EventBus {
    handlers: HashMap<TypeId, Vec<Handler>>,
}

impl EventBus {
    /// A new, empty bus.
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }

    /// Registers a handler for event type `E` at `priority`.
    ///
    /// The handler runs for every dispatched `E` in priority order. Use
    /// [`EventBus::on_with`] to also receive already-cancelled events.
    pub fn on<E, F>(&mut self, priority: EventPriority, handler: F)
    where
        E: Event,
        F: FnMut(&mut E) + Send + 'static,
    {
        self.on_with::<E, F>(priority, false, handler);
    }

    /// Registers a handler, choosing whether it still runs for cancelled events.
    pub fn on_with<E, F>(&mut self, priority: EventPriority, ignore_cancelled: bool, mut handler: F)
    where
        E: Event,
        F: FnMut(&mut E) + Send + 'static,
    {
        let callback = Box::new(move |any: &mut dyn Any| {
            if let Some(event) = any.downcast_mut::<E>() {
                handler(event);
            }
        });
        let list = self.handlers.entry(TypeId::of::<E>()).or_default();
        list.push(Handler {
            priority,
            ignore_cancelled,
            callback,
        });
        // Keep handlers sorted by priority (stable within a priority).
        list.sort_by_key(|h| h.priority);
    }

    /// Number of registered handlers across all event types.
    pub fn handler_count(&self) -> usize {
        self.handlers.values().map(Vec::len).sum()
    }

    /// Dispatches an event that is not cancellable; runs every handler.
    pub fn dispatch<E: Event>(&mut self, event: &mut E) {
        if let Some(handlers) = self.handlers.get_mut(&TypeId::of::<E>()) {
            for handler in handlers.iter_mut() {
                (handler.callback)(event);
            }
        }
    }

    /// Dispatches a cancellable event; handlers that don't ignore cancellation
    /// are skipped once the event is cancelled (Monitor-priority handlers still
    /// observe it if they opted in). Returns whether the event ended cancelled.
    pub fn dispatch_cancellable<E: Event + Cancellable>(&mut self, event: &mut E) -> bool {
        if let Some(handlers) = self.handlers.get_mut(&TypeId::of::<E>()) {
            for handler in handlers.iter_mut() {
                if event.is_cancelled() && !handler.ignore_cancelled {
                    continue;
                }
                (handler.callback)(event);
            }
        }
        event.is_cancelled()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Ping {
        hits: u32,
    }
    impl Event for Ping {}

    struct Chat {
        cancelled: bool,
    }
    impl Event for Chat {}
    impl Cancellable for Chat {
        fn is_cancelled(&self) -> bool {
            self.cancelled
        }
        fn set_cancelled(&mut self, cancelled: bool) {
            self.cancelled = cancelled;
        }
    }

    #[test]
    fn handlers_run_in_priority_order() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut bus = EventBus::new();
        for (label, prio) in [
            ("normal", EventPriority::Normal),
            ("lowest", EventPriority::Lowest),
            ("highest", EventPriority::Highest),
        ] {
            let order = Arc::clone(&order);
            bus.on::<Ping, _>(prio, move |_e| order.lock().unwrap().push(label));
        }
        let mut event = Ping { hits: 0 };
        bus.dispatch(&mut event);
        assert_eq!(*order.lock().unwrap(), vec!["lowest", "normal", "highest"]);
    }

    #[test]
    fn handlers_mutate_the_event() {
        let mut bus = EventBus::new();
        bus.on::<Ping, _>(EventPriority::Normal, |e| e.hits += 1);
        bus.on::<Ping, _>(EventPriority::High, |e| e.hits += 10);
        let mut event = Ping { hits: 0 };
        bus.dispatch(&mut event);
        assert_eq!(event.hits, 11);
    }

    #[test]
    fn cancelled_events_skip_later_normal_handlers() {
        let ran_after = Arc::new(AtomicU32::new(0));
        let mut bus = EventBus::new();
        bus.on::<Chat, _>(EventPriority::Low, Cancellable::cancel);
        {
            let ran = Arc::clone(&ran_after);
            bus.on::<Chat, _>(EventPriority::High, move |_e| {
                ran.fetch_add(1, Ordering::Relaxed);
            });
        }
        let mut event = Chat { cancelled: false };
        let cancelled = bus.dispatch_cancellable(&mut event);
        assert!(cancelled);
        assert_eq!(ran_after.load(Ordering::Relaxed), 0, "skipped after cancel");
    }

    #[test]
    fn ignore_cancelled_handlers_still_run() {
        let observed = Arc::new(AtomicU32::new(0));
        let mut bus = EventBus::new();
        bus.on::<Chat, _>(EventPriority::Low, Cancellable::cancel);
        {
            let obs = Arc::clone(&observed);
            bus.on_with::<Chat, _>(EventPriority::Monitor, true, move |_e| {
                obs.fetch_add(1, Ordering::Relaxed);
            });
        }
        let mut event = Chat { cancelled: false };
        bus.dispatch_cancellable(&mut event);
        assert_eq!(
            observed.load(Ordering::Relaxed),
            1,
            "monitor still observed"
        );
    }

    #[test]
    fn events_of_different_types_are_isolated() {
        let mut bus = EventBus::new();
        bus.on::<Ping, _>(EventPriority::Normal, |e| e.hits += 1);
        // Dispatching a Chat must not touch Ping handlers.
        let mut chat = Chat { cancelled: false };
        bus.dispatch_cancellable(&mut chat);
        let mut ping = Ping { hits: 5 };
        bus.dispatch(&mut ping);
        assert_eq!(ping.hits, 6);
        assert_eq!(bus.handler_count(), 1);
    }
}
