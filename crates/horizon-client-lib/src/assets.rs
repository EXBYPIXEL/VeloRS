//! Shim for the Bedrock server: see PROVENANCE.md.
//! The block registry handle gameplay reads through `Assets` (upstream
//! `horizon-client-render/src/assets.rs` also carries properties, material
//! states and fluid-flow tags loaded from the Java pack; the Bedrock server
//! has no such pack load, so only the registry field is kept).
use horizon_world::registry::BlockRegistry;

/// A handle to the process-lifetime block registry.
///
/// This is only a shared reference, so it is `Copy`: passing an `Assets`
/// by value must not consume the caller's handle (gameplay keeps reading
/// `assets.registry` after handing the handle to e.g. fluid setup).
#[derive(Clone, Copy)]
pub struct Assets {
    /// Leaked once per process upstream; here any registry reference with a
    /// `'static` lifetime the caller owns.
    pub registry: &'static BlockRegistry,
}

impl Assets {
    pub const fn new(registry: &'static BlockRegistry) -> Self {
        Self { registry }
    }
}

#[cfg(test)]
mod tests {
    use super::Assets;
    use horizon_world::registry::{BlockRegistry, BlockStateId};

    #[test]
    fn assets_handle_is_copy_and_shares_the_registry() {
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_facts_json(
                &br#"{"defaults":{"minecraft:stone":0},"states":[["stone",false,false,"","minecraft:stone"]]}"#[..],
            )
            .unwrap(),
        ));
        let assets = Assets::new(registry);
        // Copying must not move/consume the original handle.
        let copied = assets;
        assert!(std::ptr::eq(assets.registry, copied.registry));
        assert_eq!(assets.registry.len(), 1);
        assert_eq!(
            copied.registry.default_state("minecraft:stone"),
            Some(BlockStateId(0))
        );
    }
}
