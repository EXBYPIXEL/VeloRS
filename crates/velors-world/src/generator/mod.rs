//! Chunk generation: the [`ChunkGenerator`] trait and the built-in
//! generators (`vanilla`, `flat`, `void`), all pure functions of
//! `(seed, chunk x, chunk z)` so generation parallelizes trivially and is
//! deterministic per seed.
//!
//! Plugin-provided generators (Phase 10) register additional ids alongside
//! the built-ins through the same factory entry point.

pub mod flat;
pub mod noise;
pub mod overworld;
pub mod random;
pub mod void_gen;

pub use flat::FlatGenerator;
pub use overworld::OverworldGenerator;
pub use void_gen::{PLATFORM_Y as VOID_PLATFORM_Y, VoidGenerator};

use crate::chunk::Chunk;

/// Feature toggles and the seed a generator is built with (mapped from
/// `[world.generation]` config by the binary; velors-world stays
/// config-crate-agnostic).
#[derive(Debug, Clone)]
pub struct GeneratorSettings {
    /// World seed.
    pub seed: i64,
    /// Carve caves.
    pub caves: bool,
    /// Place ore veins.
    pub ores: bool,
    /// Generate structures (no structures exist yet; reserved for villages
    /// and mineshafts so world options don't change shape later).
    pub structures: bool,
}

impl GeneratorSettings {
    /// Settings with every feature on.
    pub fn full(seed: i64) -> Self {
        Self {
            seed,
            caves: true,
            ores: true,
            structures: true,
        }
    }
}

/// A chunk generator: stateless after construction, safe to call from any
/// number of threads at once.
pub trait ChunkGenerator: Send + Sync {
    /// The generator id (`vanilla`, `flat`, `void`, plugin ids later).
    fn name(&self) -> &'static str;
    /// Generates the column at chunk coordinates `(x, z)`.
    fn generate(&self, x: i32, z: i32) -> Chunk;
}

/// Instantiates a built-in generator by config id.
pub fn create(id: &str, settings: &GeneratorSettings) -> Option<Box<dyn ChunkGenerator>> {
    match id {
        "vanilla" | "normal" => Some(Box::new(OverworldGenerator::new(settings))),
        "flat" => Some(Box::new(FlatGenerator::new())),
        "void" => Some(Box::new(VoidGenerator::new())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_knows_the_builtin_ids() {
        let settings = GeneratorSettings::full(1);
        for (id, name) in [("vanilla", "vanilla"), ("flat", "flat"), ("void", "void")] {
            let generator = create(id, &settings).unwrap();
            assert_eq!(generator.name(), name);
        }
        assert!(create("plugin:custom", &settings).is_none());
    }
}
