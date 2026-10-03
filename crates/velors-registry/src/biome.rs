//! Biome identifiers and the canonical `BiomeDefinitionList` payload.
//!
//! Network biome ids per the vanilla registry (cross-checked against Geyser's
//! mappings). The definition blob is Mojang's biome table as captured by
//! GeyserMC (`biome_definitions.dat`, MIT) — it is already network-NBT encoded,
//! so it is served verbatim as the packet payload.

/// A network biome id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BiomeId(pub u32);

/// Ocean — network id 0, the vanilla default fallback.
pub const OCEAN: BiomeId = BiomeId(0);
/// Plains — network id 1, used as the default surface biome.
pub const PLAINS: BiomeId = BiomeId(1);
/// The overworld biome used for empty/void columns.
pub const DEFAULT: BiomeId = PLAINS;

/// The canonical `BiomeDefinitionList` packet payload (network NBT).
///
/// Sourced from GeyserMC's `biome_definitions.dat`; served unmodified.
pub fn definition_list_nbt() -> &'static [u8] {
    include_bytes!("../data/biome_definitions.dat")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_list_decodes_as_network_nbt() {
        // A real cross-check of both this blob and velors-nbt: it must parse as a
        // non-empty compound of biome definitions.
        let root = velors_nbt::from_bytes(definition_list_nbt(), velors_nbt::Variant::Network)
            .expect("biome definitions must be valid network NBT");
        assert!(
            root.contains_key("plains"),
            "expected a plains biome definition"
        );
        assert!(root.len() > 20, "expected the full vanilla biome table");
    }
}
