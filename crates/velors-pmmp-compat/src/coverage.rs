//! The PocketMine-MP API coverage map: which API surfaces the shim bridges,
//! and at what tier.
//!
//! Coverage is tiered exactly as the project promises (see the crate docs):
//! **Tier 1** = events, commands, scheduler, chat, player basics;
//! **Tier 2** = world & inventory APIs; **Tier 3** = reflection-heavy
//! internals, which are *unsupported* and must fail with a clear message
//! naming the missing method. This module is the single source of truth the
//! bridge consults before dispatching any pmmp API call.

/// The support tier of a pmmp API surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Events, commands, scheduler, chat, player basics — bridged.
    Tier1,
    /// World & inventory APIs — bridged.
    Tier2,
    /// Reflection-heavy internals — not supported; calls fail clearly.
    Tier3Unsupported,
}

impl Tier {
    /// Whether calls at this tier are bridged to the native API.
    pub fn is_supported(self) -> bool {
        !matches!(self, Tier::Tier3Unsupported)
    }
}

/// Looks up the support tier for a fully-qualified pmmp method
/// (`Class::method`). Unknown methods default to
/// [`Tier::Tier3Unsupported`] — the shim never silently accepts a call it
/// doesn't understand.
pub fn tier_of(method: &str) -> Tier {
    // The map is intentionally explicit: adding a method here is a deliberate
    // statement that the bridge handles it. Grouped by pmmp class.
    match method {
        // --- Tier 1: events / commands / scheduler / chat / player basics ---
        "PluginManager::registerEvent"
        | "PluginManager::callEvent"
        | "Server::getPluginManager"
        | "Server::broadcastMessage"
        | "Server::getScheduler"
        | "TaskScheduler::scheduleTask"
        | "TaskScheduler::scheduleDelayedTask"
        | "TaskScheduler::scheduleRepeatingTask"
        | "PluginBase::onEnable"
        | "PluginBase::onDisable"
        | "PluginBase::onLoad"
        | "PluginBase::getServer"
        | "PluginBase::getLogger"
        | "CommandMap::register"
        | "Command::execute"
        | "Player::sendMessage"
        | "Player::getName"
        | "Player::kick"
        | "Player::isOnline"
        | "CommandSender::sendMessage" => Tier::Tier1,

        // --- Tier 2: world & inventory ---
        "Player::getPosition"
        | "Player::teleport"
        | "Player::getInventory"
        | "Inventory::addItem"
        | "Inventory::setItem"
        | "Inventory::getItem"
        | "World::getBlock"
        | "World::setBlock"
        | "World::getBlockAt"
        | "Server::getWorldManager" => Tier::Tier2,

        // Tier 3 (reflection-heavy internals like Server::getMemoryManager,
        // ReflectionClass::newInstance, NetworkSession::getHandler) and every
        // unrecognized method fall through to unsupported — the shim never
        // silently accepts a call it doesn't explicitly bridge.
        _ => Tier::Tier3Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier1_surfaces_are_supported() {
        assert_eq!(tier_of("PluginManager::registerEvent"), Tier::Tier1);
        assert_eq!(tier_of("Player::sendMessage"), Tier::Tier1);
        assert!(tier_of("Server::getScheduler").is_supported());
    }

    #[test]
    fn tier2_world_and_inventory_are_supported() {
        assert_eq!(tier_of("World::setBlock"), Tier::Tier2);
        assert_eq!(tier_of("Inventory::addItem"), Tier::Tier2);
        assert!(tier_of("Player::teleport").is_supported());
    }

    #[test]
    fn tier3_and_unknown_are_unsupported() {
        assert_eq!(tier_of("Server::getMemoryManager"), Tier::Tier3Unsupported);
        assert_eq!(tier_of("Totally::madeUp"), Tier::Tier3Unsupported);
        assert!(!tier_of("ReflectionClass::newInstance").is_supported());
    }
}
