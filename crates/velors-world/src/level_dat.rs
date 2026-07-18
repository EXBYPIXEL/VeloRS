//! `level.dat`: the world's root metadata file.
//!
//! Format per dragonfly `mcdb/leveldat` and pmmp `BedrockWorldData`: an
//! 8-byte header (LE `i32` storage version, LE `i32` payload length) followed
//! by one LittleEndian-NBT compound. Storage version 10 is current (pmmp
//! `WorldDataVersions::STORAGE`, dragonfly `leveldat.Version`).
//!
//! The full compound is preserved as loaded — foreign fields written by other
//! servers/tools survive a Velors round-trip untouched.

use std::path::Path;

use velors_nbt::{Compound, Value, Variant};

use crate::error::WorldError;

/// Current level.dat storage version.
pub const STORAGE_VERSION: i32 = 10;
/// Oldest header version this reader accepts (1.0-era worlds).
const MIN_STORAGE_VERSION: i32 = 4;

/// A loaded (or freshly created) level.dat.
#[derive(Debug, Clone)]
pub struct LevelDat {
    /// The full root compound; typed accessors read/write known keys.
    pub root: Compound,
}

impl LevelDat {
    /// Creates metadata for a brand-new world.
    pub fn create(name: &str, seed: i64) -> Self {
        let version = Value::List(velors_nbt::List {
            element_tag: velors_nbt::tag::INT,
            items: vec![
                Value::Int(1),
                Value::Int(21),
                Value::Int(50),
                Value::Int(0),
                Value::Int(0),
            ],
        });
        let mut root = Compound::new();
        root.insert("LevelName".into(), Value::String(name.into()));
        root.insert("StorageVersion".into(), Value::Int(STORAGE_VERSION));
        root.insert("NetworkVersion".into(), Value::Int(766));
        root.insert("InventoryVersion".into(), Value::String("1.21.50".into()));
        root.insert("MinimumCompatibleClientVersion".into(), version.clone());
        root.insert("lastOpenedWithVersion".into(), version);
        root.insert("RandomSeed".into(), Value::Long(seed));
        root.insert("GameType".into(), Value::Int(0));
        root.insert("Difficulty".into(), Value::Int(2));
        // Generator 2 = flat; closest to the void generator until Phase 5.
        root.insert("Generator".into(), Value::Int(2));
        root.insert("SpawnX".into(), Value::Int(0));
        root.insert("SpawnY".into(), Value::Int(32_767));
        root.insert("SpawnZ".into(), Value::Int(0));
        root.insert("Time".into(), Value::Long(0));
        root.insert("LastPlayed".into(), Value::Long(0));
        root.insert("commandsEnabled".into(), Value::Byte(1));
        Self { root }
    }

    /// Loads `level.dat` from a file.
    pub fn load(path: &Path) -> Result<Self, WorldError> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    /// Parses the header + NBT payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, WorldError> {
        if bytes.len() < 8 {
            return Err(WorldError::corrupt("level.dat", "shorter than its header"));
        }
        let version = i32::from_le_bytes(bytes[0..4].try_into().expect("4 bytes"));
        if !(MIN_STORAGE_VERSION..=STORAGE_VERSION).contains(&version) {
            return Err(WorldError::UnsupportedVersion {
                what: "level.dat",
                version: i64::from(version),
            });
        }
        let length = i32::from_le_bytes(bytes[4..8].try_into().expect("4 bytes")) as usize;
        let payload = bytes
            .get(8..8 + length)
            .ok_or_else(|| WorldError::corrupt("level.dat", "payload shorter than header says"))?;
        let root = velors_nbt::from_bytes(payload, Variant::LittleEndian)
            .map_err(|e| WorldError::corrupt("level.dat", e.to_string()))?;
        Ok(Self { root })
    }

    /// Serializes the header + NBT payload.
    pub fn to_bytes(&self) -> Vec<u8> {
        let payload = velors_nbt::to_bytes(&self.root, Variant::LittleEndian);
        let mut out = Vec::with_capacity(payload.len() + 8);
        out.extend_from_slice(&STORAGE_VERSION.to_le_bytes());
        out.extend_from_slice(&(payload.len() as i32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    /// Writes `level.dat` (atomically via a sibling temp file).
    pub fn save(&self, path: &Path) -> Result<(), WorldError> {
        let tmp = path.with_extension("dat.tmp");
        std::fs::write(&tmp, self.to_bytes())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// The world's display name.
    pub fn name(&self) -> &str {
        match self.root.get("LevelName") {
            Some(Value::String(s)) => s,
            _ => "world",
        }
    }

    /// The world seed.
    pub fn seed(&self) -> i64 {
        match self.root.get("RandomSeed") {
            Some(Value::Long(v)) => *v,
            Some(Value::Int(v)) => i64::from(*v),
            _ => 0,
        }
    }

    /// The stored spawn position (`SpawnY` 32767 = "compute on load").
    pub fn spawn(&self) -> (i32, i32, i32) {
        let get = |key: &str| match self.root.get(key) {
            Some(Value::Int(v)) => *v,
            _ => 0,
        };
        (get("SpawnX"), get("SpawnY"), get("SpawnZ"))
    }

    /// Updates the stored spawn position.
    pub fn set_spawn(&mut self, x: i32, y: i32, z: i32) {
        self.root.insert("SpawnX".into(), Value::Int(x));
        self.root.insert("SpawnY".into(), Value::Int(y));
        self.root.insert("SpawnZ".into(), Value::Int(z));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_roundtrips_through_bytes() {
        let dat = LevelDat::create("Velors Test", 12_345);
        let bytes = dat.to_bytes();
        assert_eq!(&bytes[0..4], &10i32.to_le_bytes(), "header version 10");
        let reparsed = LevelDat::from_bytes(&bytes).unwrap();
        assert_eq!(reparsed.name(), "Velors Test");
        assert_eq!(reparsed.seed(), 12_345);
        assert_eq!(reparsed.root, dat.root, "no field lost");
    }

    #[test]
    fn foreign_fields_survive_a_round_trip() {
        let mut dat = LevelDat::create("w", 1);
        dat.root
            .insert("experiments".into(), Value::Compound(Compound::new()));
        let reparsed = LevelDat::from_bytes(&dat.to_bytes()).unwrap();
        assert!(reparsed.root.contains_key("experiments"));
    }

    #[test]
    fn saves_and_loads_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.dat");
        let mut dat = LevelDat::create("disk", 7);
        dat.set_spawn(8, 66, -8);
        dat.save(&path).unwrap();
        let loaded = LevelDat::load(&path).unwrap();
        assert_eq!(loaded.spawn(), (8, 66, -8));
    }

    #[test]
    fn malformed_headers_error_cleanly() {
        assert!(LevelDat::from_bytes(&[]).is_err());
        assert!(LevelDat::from_bytes(&[10, 0, 0, 0, 255, 0, 0, 0]).is_err());
        let mut future = LevelDat::create("w", 1).to_bytes();
        future[0] = 99;
        assert!(matches!(
            LevelDat::from_bytes(&future),
            Err(WorldError::UnsupportedVersion { .. })
        ));
    }
}
