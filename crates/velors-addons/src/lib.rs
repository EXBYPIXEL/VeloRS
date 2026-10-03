//! Bedrock addon support for Velors, modeled on BDS behavior.
//!
//! Three sub-systems, matching the three ways BDS extends a world:
//!
//! - **Resource packs** ([`pack`]): folders (or unzipped `.mcpack`/`.zip`) with
//!   a [`manifest`], served to the client in fixed-size chunks
//!   ([`pack::ResourcePackServing`]) via the pack-download sequence.
//! - **Behavior packs** ([`behavior`]): data-driven JSON — custom items, blocks,
//!   and recipes — parsed into intermediate structs that the engine compiles
//!   into the same registry/ECS structures as vanilla content at load time, so
//!   there is zero per-tick JSON parsing.
//! - **Script API** ([`script`]): the experimental, tiered `@minecraft/server`
//!   surface; the tier map decides which symbols the embedded JS engine binds
//!   and which throw a clear error.
//!
//! Everything here parses and classifies addon content without a live client or
//! JS engine, so it is fully unit-tested. The engine hooks (serving bytes over
//! the network, feeding definitions into `velors-registry`/`velors-entity`,
//! running the JS host) consume these types. The whole layer is gated by
//! `[resource-packs] enabled` / `[behavior-packs] enabled`.

#![deny(missing_docs)]

pub mod behavior;
pub mod error;
pub mod manifest;
pub mod pack;
pub mod script;

pub use behavior::{BlockDefinition, ItemDefinition, RecipeDefinition};
pub use error::AddonError;
pub use manifest::{Manifest, PackKind};
pub use pack::{Pack, ResourcePackServing, load_all};
pub use script::{ScriptTier, api_tier, resolve};

/// Whether behavior-pack scripting should run, given the config toggle. Even
/// when enabled, scripts only execute if the JS engine is built in (the
/// `script-engine` feature); the tier map in [`script`] is always available.
pub fn scripting_enabled(config_enabled: bool) -> bool {
    config_enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_surface_wires_together() {
        // A resource manifest classifies as a resource pack.
        let m = Manifest::parse(
            r#"{"format_version":2,"header":{"name":"RP","uuid":"u","version":[0,0,1]},
                "modules":[{"type":"resources"}]}"#,
        )
        .unwrap();
        assert_eq!(m.kind(), PackKind::Resource);

        // A data-driven item parses.
        let item = ItemDefinition::parse(
            r#"{"minecraft:item":{"description":{"identifier":"a:ruby"},"components":{}}}"#,
        )
        .unwrap();
        assert_eq!(item.identifier, "a:ruby");

        // The script tier map answers.
        assert_eq!(api_tier("world.sendMessage"), ScriptTier::Tier1);
        assert!(resolve("GameTest.register").is_err());
    }

    #[test]
    fn scripting_off_by_default() {
        assert!(!scripting_enabled(false));
        assert!(scripting_enabled(true));
    }
}
