//! Entity metadata: the `DataFlags`/`EntityData` map synced to clients in
//! `AddActor`/`SetActorData`.
//!
//! Field ids and types follow pmmp `EntityMetadataProperties` /
//! `EntityMetadataTypes`. Only the property *container* and the common fields
//! needed to spawn and animate an entity live here; the full field catalog is
//! large and grows per entity type as behaviors land.

use std::collections::BTreeMap;

/// A metadata property value (a subset of Bedrock's metadata types).
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    /// `Byte` metadata (id 0).
    Byte(i8),
    /// `Short` metadata (id 1).
    Short(i16),
    /// `Int` metadata (id 2).
    Int(i32),
    /// `Float` metadata (id 3).
    Float(f32),
    /// `String` metadata (id 4).
    String(String),
    /// `Long`/flags metadata (id 7).
    Long(i64),
}

impl MetaValue {
    /// The Bedrock metadata type id for this value.
    pub fn type_id(&self) -> u32 {
        match self {
            MetaValue::Byte(_) => 0,
            MetaValue::Short(_) => 1,
            MetaValue::Int(_) => 2,
            MetaValue::Float(_) => 3,
            MetaValue::String(_) => 4,
            MetaValue::Long(_) => 7,
        }
    }
}

/// Common metadata property key ids (pmmp `EntityMetadataProperties`).
pub mod key {
    /// Bit flags (on-fire, sneaking, ...); type Long.
    pub const FLAGS: u32 = 0;
    /// Air supply ticks; type Short.
    pub const AIR: u32 = 1;
    /// Nameplate text; type String.
    pub const NAMETAG: u32 = 4;
    /// Scale multiplier; type Float.
    pub const SCALE: u32 = 38;
    /// Bounding-box width; type Float.
    pub const BOUNDING_BOX_WIDTH: u32 = 53;
    /// Bounding-box height; type Float.
    pub const BOUNDING_BOX_HEIGHT: u32 = 54;
}

/// Common metadata flag bits (pmmp `EntityMetadataFlags`).
pub mod flag {
    /// Entity is on fire.
    pub const ON_FIRE: u64 = 0;
    /// Entity is sneaking.
    pub const SNEAKING: u64 = 1;
    /// Entity is sprinting.
    pub const SPRINTING: u64 = 3;
    /// Entity is invisible.
    pub const INVISIBLE: u64 = 5;
    /// Entity can be affected by gravity.
    pub const HAS_GRAVITY: u64 = 46;
}

/// An entity's metadata property map, keyed by property id (sorted for a
/// deterministic wire order).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityMetadata {
    properties: BTreeMap<u32, MetaValue>,
    flags: u64,
}

impl EntityMetadata {
    /// An empty metadata map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a property.
    pub fn set(&mut self, key: u32, value: MetaValue) {
        self.properties.insert(key, value);
    }

    /// Gets a property.
    pub fn get(&self, key: u32) -> Option<&MetaValue> {
        self.properties.get(&key)
    }

    /// Sets or clears a flag bit (see [`flag`]).
    pub fn set_flag(&mut self, bit: u64, on: bool) {
        if on {
            self.flags |= 1 << bit;
        } else {
            self.flags &= !(1 << bit);
        }
    }

    /// Whether a flag bit is set.
    pub fn flag(&self, bit: u64) -> bool {
        self.flags & (1 << bit) != 0
    }

    /// The properties for encoding, with the flags field folded in as a Long
    /// under [`key::FLAGS`]. Iterates in ascending key order.
    pub fn entries(&self) -> Vec<(u32, MetaValue)> {
        let mut out: Vec<(u32, MetaValue)> = self
            .properties
            .iter()
            .filter(|(k, _)| **k != key::FLAGS)
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        // FLAGS is key 0 (the lowest id), so it always sorts first.
        out.insert(0, (key::FLAGS, MetaValue::Long(self.flags.cast_signed())));
        out
    }

    /// Sensible defaults for a living entity: gravity on, full-size box.
    pub fn living(width: f32, height: f32) -> Self {
        let mut meta = Self::new();
        meta.set_flag(flag::HAS_GRAVITY, true);
        meta.set(key::SCALE, MetaValue::Float(1.0));
        meta.set(key::BOUNDING_BOX_WIDTH, MetaValue::Float(width));
        meta.set(key::BOUNDING_BOX_HEIGHT, MetaValue::Float(height));
        meta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_pack_into_bits() {
        let mut meta = EntityMetadata::new();
        meta.set_flag(flag::ON_FIRE, true);
        meta.set_flag(flag::SPRINTING, true);
        assert!(meta.flag(flag::ON_FIRE));
        assert!(meta.flag(flag::SPRINTING));
        assert!(!meta.flag(flag::SNEAKING));
        meta.set_flag(flag::ON_FIRE, false);
        assert!(!meta.flag(flag::ON_FIRE));
    }

    #[test]
    fn entries_are_sorted_and_include_flags() {
        let mut meta = EntityMetadata::living(0.6, 1.8);
        meta.set(key::NAMETAG, MetaValue::String("Zombie".into()));
        let entries = meta.entries();
        // Ascending key order.
        assert!(entries.windows(2).all(|w| w[0].0 < w[1].0));
        // FLAGS present as a Long.
        let flags = entries.iter().find(|(k, _)| *k == key::FLAGS).unwrap();
        assert!(matches!(flags.1, MetaValue::Long(_)));
        // The nametag survived.
        assert!(
            entries
                .iter()
                .any(|(k, v)| *k == key::NAMETAG && *v == MetaValue::String("Zombie".into()))
        );
    }

    #[test]
    fn type_ids_match_bedrock() {
        assert_eq!(MetaValue::Byte(0).type_id(), 0);
        assert_eq!(MetaValue::Float(0.0).type_id(), 3);
        assert_eq!(MetaValue::Long(0).type_id(), 7);
    }
}
