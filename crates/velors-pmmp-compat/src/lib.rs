//! Experimental PocketMine-MP plugin compatibility for Velors.
//!
//! This crate runs *real PHP pmmp plugins on a shim* — it is **not** a magic
//! translator. It embeds a PHP interpreter (behind the `php-embed` feature and
//! an ext-php-rs/PHP embed build) and re-implements the PocketMine API surface
//! by bridging every call into the native [`velors_plugin`] API. Coverage is
//! tiered: **Tier 1** events/commands/scheduler/chat/player basics and
//! **Tier 2** world/inventory are bridged; **Tier 3** reflection-heavy
//! internals are unsupported and fail with a clear message naming the missing
//! method — never silently. The whole layer is off unless
//! `[plugins.pocketmine-compat] enabled = true`.
//!
//! The parts that must be correct regardless of the PHP toolchain — the API
//! [`coverage`] map, the [`bridge`] that decides supported-vs-not and maps
//! events/priorities, and the manifest [`loader`] — build and test with no PHP
//! present. The PHP embed itself is the feature-gated integration point.

#![deny(missing_docs)]

pub mod bridge;
pub mod coverage;
pub mod loader;

pub use bridge::{Bridge, UnsupportedApi, event_for, priority_for};
pub use coverage::{Tier, tier_of};
pub use loader::{PmmpManifest, parse_manifest, php_available};

/// Whether the compatibility layer should run, given the config toggle. Even
/// when enabled, PHP plugins only *execute* if [`php_available`] is true.
pub fn is_enabled(config_enabled: bool) -> bool {
    config_enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default() {
        assert!(!is_enabled(false));
        assert!(is_enabled(true));
    }

    #[test]
    fn the_public_surface_is_reachable() {
        // A smoke test that the re-exports wire together: a supported call, an
        // event mapping, and a manifest parse.
        let mut bridge = Bridge::new();
        assert!(bridge.call("Player::sendMessage").is_ok());
        assert_eq!(event_for("PlayerJoinEvent"), Some("PlayerJoinEvent"));
        assert!(parse_manifest("name: P\nversion: 1\nmain: p\\M\n").is_some());
        assert_eq!(tier_of("World::setBlock"), Tier::Tier2);
    }
}
