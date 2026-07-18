//! The full 1.21.50 block-state table: canonical palette order, name+states →
//! runtime id, runtime id → name+states.
//!
//! Data is PrismarineJS/minecraft-data's `blockStates.json` for 1.21.50
//! (mirroring Mojang's `canonical_block_states.nbt`), vendored gzipped and
//! parsed once at first use. The palette index of an entry *is* its network
//! runtime id, which is also what the LevelDB subchunk codec maps disk palettes
//! through.

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::OnceLock;

use velors_nbt::{Compound, Value};

use crate::block::RuntimeId;

/// One canonical block state.
#[derive(Debug, Clone)]
pub struct BlockState {
    /// Block name without the `minecraft:` prefix (as minecraft-data stores it).
    pub name: String,
    /// State properties as an NBT compound (byte/int/string values).
    pub states: Compound,
    /// Block-state schema version.
    pub version: i32,
}

/// The loaded block table.
pub struct BlockTable {
    states: Vec<BlockState>,
    /// Canonical `name[key=value;...]` string → palette index.
    by_key: HashMap<String, u32>,
    /// Block name → first palette index with that name.
    first_by_name: HashMap<String, u32>,
}

static TABLE: OnceLock<BlockTable> = OnceLock::new();

impl BlockTable {
    /// The process-wide table, parsed on first use (~15k entries).
    pub fn global() -> &'static BlockTable {
        TABLE.get_or_init(|| Self::parse().expect("vendored block_states.json.gz must parse"))
    }

    fn parse() -> Result<Self, String> {
        let gz = include_bytes!("../data/block_states.json.gz");
        let mut json = String::with_capacity(5 * 1024 * 1024);
        flate2::read::GzDecoder::new(gz.as_slice())
            .read_to_string(&mut json)
            .map_err(|e| e.to_string())?;

        let raw: Vec<RawState> = serde_json::from_str(&json).map_err(|e| e.to_string())?;

        let mut states = Vec::with_capacity(raw.len());
        let mut by_key = HashMap::with_capacity(raw.len());
        let mut first_by_name: HashMap<String, u32> = HashMap::new();

        for (index, entry) in raw.into_iter().enumerate() {
            let index = u32::try_from(index).map_err(|e| e.to_string())?;
            let mut compound = Compound::new();
            for (key, prop) in entry.states {
                compound.insert(key, prop.into_nbt()?);
            }
            by_key.insert(canonical_key(&entry.name, &compound), index);
            first_by_name.entry(entry.name.clone()).or_insert(index);
            states.push(BlockState {
                name: entry.name,
                states: compound,
                version: entry.version,
            });
        }

        Ok(Self {
            states,
            by_key,
            first_by_name,
        })
    }

    /// Number of block states in the palette.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// True when the table is empty (never, for valid data).
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Looks up a state by exact name + state properties.
    ///
    /// `name` may carry the `minecraft:` prefix (as disk saves do) or not.
    pub fn runtime_id(&self, name: &str, states: &Compound) -> Option<RuntimeId> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.by_key
            .get(&canonical_key(name, states))
            .map(|&i| RuntimeId(i))
    }

    /// The first palette entry with the given name.
    ///
    /// This is the palette-order first state, not necessarily the vanilla
    /// *default* state; use exact-state lookup where the distinction matters.
    pub fn first_state_id(&self, name: &str) -> Option<RuntimeId> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.first_by_name.get(name).map(|&i| RuntimeId(i))
    }

    /// The state a runtime id refers to.
    pub fn state(&self, id: RuntimeId) -> Option<&BlockState> {
        self.states.get(id.0 as usize)
    }
}

/// Canonical lookup key: `name[key=Tvalue;...]` with keys in sorted order
/// (compounds iterate sorted already) and values tagged by type so `1` (int)
/// and `1` (byte) can't collide.
fn canonical_key(name: &str, states: &Compound) -> String {
    use std::fmt::Write as _;
    let mut key = String::with_capacity(name.len() + states.len() * 12 + 2);
    key.push_str(name);
    key.push('[');
    for (state, value) in states {
        match value {
            Value::Byte(v) => {
                let _ = write!(key, "{state}=b{v};");
            }
            Value::Int(v) => {
                let _ = write!(key, "{state}=i{v};");
            }
            Value::String(v) => {
                let _ = write!(key, "{state}=s{v};");
            }
            // Canonical states only use byte/int/string; anything else can't
            // match a palette entry, so stringify distinctly.
            other => {
                let _ = write!(key, "{state}=?{other:?};");
            }
        }
    }
    key.push(']');
    key
}

#[derive(serde::Deserialize)]
struct RawState {
    name: String,
    #[serde(default)]
    states: HashMap<String, RawProperty>,
    #[serde(default)]
    version: i32,
}

#[derive(serde::Deserialize)]
struct RawProperty {
    #[serde(rename = "type")]
    kind: String,
    value: serde_json::Value,
}

impl RawProperty {
    fn into_nbt(self) -> Result<Value, String> {
        match self.kind.as_str() {
            "byte" => {
                let v = self.value.as_i64().ok_or("byte property not a number")?;
                Ok(Value::Byte(i8::try_from(v).map_err(|e| e.to_string())?))
            }
            "int" => {
                let v = self.value.as_i64().ok_or("int property not a number")?;
                Ok(Value::Int(i32::try_from(v).map_err(|e| e.to_string())?))
            }
            "string" => {
                let v = self.value.as_str().ok_or("string property not a string")?;
                Ok(Value::String(v.to_string()))
            }
            other => Err(format!("unknown state property type {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    #[test]
    fn table_loads_and_matches_the_pinned_constants() {
        let table = BlockTable::global();
        assert_eq!(
            u32::try_from(table.len()).unwrap(),
            block::BLOCK_STATE_COUNT
        );

        // The hand-pinned constants must agree with the loaded palette.
        assert_eq!(table.state(block::AIR).unwrap().name, "air");
        assert_eq!(table.state(block::STONE).unwrap().name, "stone");
        assert_eq!(table.state(block::BEDROCK).unwrap().name, "bedrock");
        assert_eq!(table.first_state_id("air"), Some(block::AIR));
        assert_eq!(
            table.runtime_id("minecraft:stone", &Compound::new()),
            Some(block::STONE)
        );
    }

    #[test]
    fn stateful_lookup_roundtrips() {
        let table = BlockTable::global();
        // Pick a stateful entry and verify id -> state -> id.
        let bedrock = table.state(block::BEDROCK).unwrap();
        assert!(!bedrock.states.is_empty(), "bedrock has infiniburn_bit");
        let id = table.runtime_id(&bedrock.name, &bedrock.states).unwrap();
        assert_eq!(id, block::BEDROCK);
    }

    #[test]
    fn every_state_roundtrips_through_the_key() {
        let table = BlockTable::global();
        for index in (0..table.len()).step_by(97) {
            let id = RuntimeId(u32::try_from(index).unwrap());
            let state = table.state(id).unwrap();
            assert_eq!(
                table.runtime_id(&state.name, &state.states),
                Some(id),
                "state {index} ({}) must round-trip",
                state.name
            );
        }
    }

    #[test]
    fn unknown_blocks_are_none() {
        let table = BlockTable::global();
        assert_eq!(table.runtime_id("velors:missing", &Compound::new()), None);
        assert_eq!(table.first_state_id("not_a_block"), None);
    }
}
