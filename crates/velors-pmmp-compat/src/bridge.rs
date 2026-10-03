//! The API bridge: maps PocketMine API calls and events onto the native
//! Velors plugin API, and reports unsupported calls clearly.
//!
//! Every pmmp API call from a shimmed plugin flows through [`Bridge::call`],
//! which consults the [`coverage`] map: supported calls are dispatched to the
//! native engine, unsupported ones return an [`UnsupportedApi`] error naming
//! the exact method — never a silent no-op. pmmp event class names map to
//! native [`velors_plugin`] events through [`event_for`].

use crate::coverage::{Tier, tier_of};

/// An error from a pmmp API call the shim cannot honor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedApi {
    /// The fully-qualified method that was called (`Class::method`).
    pub method: String,
    /// Its coverage tier (always `Tier3Unsupported` for an error).
    pub tier: Tier,
}

impl std::fmt::Display for UnsupportedApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "PocketMine API {} is not supported by the Velors compatibility layer \
             (tier 3 / reflection-heavy); the plugin must avoid it",
            self.method
        )
    }
}

impl std::error::Error for UnsupportedApi {}

/// The native velors-plugin event a pmmp event class maps to (by name).
///
/// Returns the native event type name for a pmmp event class, or `None` if the
/// event has no native equivalent (the shim then reports it unsupported when a
/// plugin tries to listen for it).
pub fn event_for(pmmp_event: &str) -> Option<&'static str> {
    Some(match pmmp_event {
        "PlayerJoinEvent" => "PlayerJoinEvent",
        "PlayerQuitEvent" => "PlayerQuitEvent",
        "PlayerMoveEvent" => "PlayerMoveEvent",
        "BlockBreakEvent" => "BlockBreakEvent",
        "BlockPlaceEvent" => "BlockPlaceEvent",
        "EntityDamageEvent" | "EntityDamageByEntityEvent" => "EntityDamageEvent",
        "PlayerChatEvent" => "ChatEvent",
        "ChunkLoadEvent" => "ChunkLoadEvent",
        _ => return None,
    })
}

/// pmmp `EventPriority` constants → native `EventPriority`.
///
/// pmmp uses the Bukkit numbering (LOWEST=0 … MONITOR=5), the same order the
/// native bus uses, so the mapping is direct.
pub fn priority_for(pmmp_priority: i32) -> velors_plugin::EventPriority {
    use velors_plugin::EventPriority::{High, Highest, Low, Lowest, Monitor, Normal};
    match pmmp_priority {
        0 => Lowest,
        1 => Low,
        3 => High,
        4 => Highest,
        5 => Monitor,
        _ => Normal,
    }
}

/// Dispatches pmmp API calls, bridging supported ones and rejecting the rest.
///
/// The concrete engine wiring (turning a bridged call into a native effect) is
/// supplied by the host; this type owns the *decision* — supported vs. not —
/// and the failure reporting, which is the part that must be correct and
/// testable without a live PHP interpreter.
#[derive(Debug, Default)]
pub struct Bridge {
    /// Methods that were rejected, for the "which APIs did this plugin need"
    /// diagnostics the loader logs.
    rejected: Vec<String>,
}

impl Bridge {
    /// A new bridge.
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether a pmmp API call is supported. Supported calls return
    /// `Ok(tier)` for the host to dispatch; unsupported calls are recorded and
    /// returned as an error naming the method.
    pub fn call(&mut self, method: &str) -> Result<Tier, UnsupportedApi> {
        let tier = tier_of(method);
        if tier.is_supported() {
            Ok(tier)
        } else {
            self.rejected.push(method.to_string());
            Err(UnsupportedApi {
                method: method.to_string(),
                tier,
            })
        }
    }

    /// Resolves a pmmp event listener registration to a native event, or an
    /// error if the event has no equivalent.
    pub fn register_event(&mut self, pmmp_event: &str) -> Result<&'static str, UnsupportedApi> {
        event_for(pmmp_event).ok_or_else(|| {
            let method = format!("PluginManager::registerEvent({pmmp_event})");
            self.rejected.push(method.clone());
            UnsupportedApi {
                method,
                tier: Tier::Tier3Unsupported,
            }
        })
    }

    /// The distinct methods this bridge rejected (for loader diagnostics).
    pub fn rejected(&self) -> &[String] {
        &self.rejected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velors_plugin::EventPriority;

    #[test]
    fn supported_calls_pass_and_unsupported_are_reported() {
        let mut bridge = Bridge::new();
        assert_eq!(bridge.call("Player::sendMessage"), Ok(Tier::Tier1));
        assert_eq!(bridge.call("World::setBlock"), Ok(Tier::Tier2));

        let err = bridge.call("Server::getMemoryManager").unwrap_err();
        assert_eq!(err.method, "Server::getMemoryManager");
        assert!(err.to_string().contains("not supported"));
        assert!(err.to_string().contains("Server::getMemoryManager"));
        assert_eq!(bridge.rejected(), &["Server::getMemoryManager".to_string()]);
    }

    #[test]
    fn events_map_to_native_types() {
        assert_eq!(event_for("PlayerJoinEvent"), Some("PlayerJoinEvent"));
        assert_eq!(event_for("PlayerChatEvent"), Some("ChatEvent"));
        assert_eq!(
            event_for("EntityDamageByEntityEvent"),
            Some("EntityDamageEvent")
        );
        assert_eq!(event_for("SomeCustomEvent"), None);
    }

    #[test]
    fn registering_an_unknown_event_is_reported() {
        let mut bridge = Bridge::new();
        assert!(bridge.register_event("PlayerJoinEvent").is_ok());
        let err = bridge.register_event("WeatherChangeEvent").unwrap_err();
        assert!(err.method.contains("WeatherChangeEvent"));
    }

    #[test]
    fn priorities_map_to_the_native_order() {
        assert_eq!(priority_for(0), EventPriority::Lowest);
        assert_eq!(priority_for(2), EventPriority::Normal);
        assert_eq!(priority_for(5), EventPriority::Monitor);
        assert_eq!(priority_for(99), EventPriority::Normal, "unknown -> normal");
    }
}
