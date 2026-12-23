//! Java 26.3 compact/full block-state JSON codecs over a pinned registry.
//!
//! Horizon copy, harmonized to Bedrock at the JSON boundary: the registry
//! itself stays Horizon's Java-shaped state table (all property values are
//! strings), while decoding also reads the legacy `{Name, Properties}` and
//! Bedrock `{name, states, version}` spellings. Bedrock state values are
//! typed (`true`, `5`, `"east"`) instead of Horizon's all-string
//! properties, so they are projected to the registry's string form here —
//! the same boundary `BlockRegistry::tolerant_state_id_from_nbt` applies to
//! saved NBT entries. Encoding stays Horizon's Java form, which is what the
//! live worldgen callers round-trip.
use super::{BlockRegistry, BlockStateId, SAVED_NAME_KEYS, SAVED_PROPERTY_KEYS};
use crate::compression::invalid;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

/// Property kinds accompany the imported state registry. Integer properties
/// parse Java decimal strings; enum and boolean properties use exact names.
pub struct BlockStateJsonCodec<'a> {
    registry: &'a BlockRegistry,
    integers: BTreeSet<(String, String)>,
    counts: BTreeMap<String, usize>,
}
impl<'a> BlockStateJsonCodec<'a> {
    pub fn new(
        registry: &'a BlockRegistry,
        integers: BTreeSet<(String, String)>,
    ) -> io::Result<Self> {
        for (block, property) in &integers {
            let state = registry
                .default_state(block)
                .and_then(|id| registry.state(id));
            if !state.is_some_and(|state| state.properties.contains_key(property)) {
                return Err(invalid("integer property is absent from block registry"));
            }
        }
        let mut counts = BTreeMap::new();
        for state in &registry.data.states {
            *counts.entry(state.name.clone()).or_insert(0) += 1;
        }
        Ok(Self {
            registry,
            integers,
            counts,
        })
    }
    /// `full` selects FULL_CODEC, which requires the object representation.
    /// Invalid/missing properties keep their defaults, as vanilla's codec does.
    pub fn decode(&self, json: &str, full: bool) -> io::Result<BlockStateId> {
        // Pack files authored on Windows/Android may carry a UTF-8 BOM,
        // which `serde_json` would otherwise reject at column 1.
        let value: Value = serde_json::from_str(json.trim_start_matches('\u{feff}'))
            .map_err(|e| invalid(e.to_string()))?;
        let name = if !full && value.is_string() {
            value.as_str()
        } else {
            // Legacy `Name` first, then Bedrock `name`, then Horizon's
            // `id` — the saved-entry precedence of the registry boundary.
            SAVED_NAME_KEYS
                .iter()
                .find_map(|key| value.get(key).and_then(Value::as_str))
        }
        .ok_or_else(|| invalid("missing block identifier"))?;
        // Identifier canonicalisation/validation is horizon-core's single
        // owner (bare or `:path` ids gain `minecraft:`); no local copy.
        let name = horizon_core::identifier::Identifier::parse(name)
            .map_err(|e| invalid(e.to_string()))?
            .to_string();
        let default = self
            .registry
            .default_state(&name)
            .ok_or_else(|| invalid("unknown block identifier"))?;
        let mut state = self.registry.state(default).unwrap().clone();
        // Weakest to strongest spelling, so a later valid value wins:
        // legacy `Properties`, Bedrock `states`, Horizon `properties`.
        for field in SAVED_PROPERTY_KEYS {
            let Some(properties) = value.get(field).and_then(Value::as_object) else {
                continue;
            };
            for (key, raw) in properties {
                if !state.properties.contains_key(key) {
                    continue;
                }
                for candidate in self.candidates(&name, key, raw) {
                    let previous = state
                        .properties
                        .insert(key.clone(), candidate)
                        .unwrap();
                    if self.registry.id(&state).is_some() {
                        break;
                    }
                    state.properties.insert(key.clone(), previous);
                }
            }
        }
        self.registry
            .id(&state)
            .ok_or_else(|| invalid("block state is absent from registry"))
    }
    /// One JSON property value in the registry's string form(s), in the
    /// order tolerant resolution should try them. A Bedrock byte state is
    /// both its number and (for 0/1) its boolean spelling; anything that is
    /// not a string, boolean, or integral number contributes nothing, so
    /// the property keeps its previous/default value as vanilla's codec
    /// does for invalid properties.
    fn candidates(&self, block: &str, key: &str, raw: &Value) -> Vec<String> {
        let integer = self
            .integers
            .contains(&(block.to_owned(), key.to_owned()));
        match raw {
            Value::String(value) => {
                if integer {
                    java_integer(value)
                        .map(|value| vec![value.to_string()])
                        .unwrap_or_default()
                } else {
                    vec![value.clone()]
                }
            }
            Value::Bool(value) => vec![value.to_string()],
            Value::Number(value) => {
                let Some(value) = value
                    .as_i64()
                    .or_else(|| value.as_u64().and_then(|v| i64::try_from(v).ok()))
                    .or_else(|| {
                        value
                            .as_f64()
                            .filter(|v| v.is_finite() && v.fract() == 0.0)
                            .map(|v| v as i64)
                    })
                else {
                    return Vec::new();
                };
                let mut candidates = vec![value.to_string()];
                match value {
                    0 => candidates.push("false".to_owned()),
                    1 => candidates.push("true".to_owned()),
                    _ => {}
                }
                candidates
            }
            _ => Vec::new(),
        }
    }
    pub fn encode(&self, id: BlockStateId, full: bool) -> io::Result<String> {
        let state = self
            .registry
            .state(id)
            .ok_or_else(|| invalid("unknown block state ID"))?;
        let value = if !full && self.registry.default_state(&state.name) == Some(id) {
            Value::String(state.name.clone())
        } else if self.counts[&state.name] == 1 {
            serde_json::json!({"id":state.name})
        } else {
            serde_json::json!({"id":state.name,"properties":state.properties})
        };
        serde_json::to_string(&value).map_err(|e| invalid(e.to_string()))
    }
}

pub(crate) use horizon_core::text::parse_java_integer as java_integer;

#[cfg(test)]
mod tests {
    use super::*;

    fn codec<'a>(registry: &'a BlockRegistry) -> BlockStateJsonCodec<'a> {
        BlockStateJsonCodec::new(
            registry,
            BTreeSet::from([("minecraft:door".to_owned(), "facing_direction".to_owned())]),
        )
        .unwrap()
    }

    fn registry() -> BlockRegistry {
        // Default door: closed, facing north (2). The other states cover
        // the typed Bedrock values below.
        let facts = br#"{"states": [
            ["minecraft:door", false, false, "x", {"id": "minecraft:door", "properties": {"open_bit": "false", "facing_direction": "2"}}],
            ["minecraft:door", false, false, "x", {"id": "minecraft:door", "properties": {"open_bit": "true", "facing_direction": "2"}}],
            ["minecraft:door", false, false, "x", {"id": "minecraft:door", "properties": {"open_bit": "true", "facing_direction": "5"}}],
            ["minecraft:stone", false, false, "x", "minecraft:stone"]
        ], "defaults": {"minecraft:door": 0, "minecraft:stone": 3}}"#;
        BlockRegistry::from_facts_json_bytes(facts).unwrap().0
    }

    #[test]
    fn bedrock_typed_states_read_as_the_registry_string_form() {
        let registry = registry();
        let codec = codec(&registry);
        // Bedrock palette spelling: `name` + typed `states`.
        assert_eq!(
            codec
                .decode(
                    r#"{"name":"minecraft:door","states":{"open_bit":true,"facing_direction":5},"version":1}"#,
                    false,
                )
                .unwrap(),
            BlockStateId(2)
        );
        // A byte-valued boolean state resolves through its boolean
        // spelling when the numeric one is not a registry value.
        assert_eq!(
            codec
                .decode(r#"{"name":"door","states":{"open_bit":1}}"#, false)
                .unwrap(),
            BlockStateId(1)
        );
        // Legacy spelling, and `properties` winning over `states`.
        assert_eq!(
            codec
                .decode(
                    r#"{"Name":"minecraft:door","Properties":{"open_bit":"true"},"states":{"open_bit":false},"properties":{"open_bit":true}}"#,
                    true,
                )
                .unwrap(),
            BlockStateId(1)
        );
        // Invalid typed values keep the default, as vanilla's codec does.
        assert_eq!(
            codec
                .decode(
                    r#"{"id":"minecraft:door","properties":{"open_bit":2,"facing_direction":2.5}}"#,
                    false,
                )
                .unwrap(),
            BlockStateId(0)
        );
        // Horizon forms are unchanged, BOM included.
        assert_eq!(codec.decode("\"stone\"", false).unwrap(), BlockStateId(3));
        assert_eq!(
            codec
                .decode(
                    "\u{feff}{\"id\":\"minecraft:door\",\"properties\":{\"open_bit\":\"true\",\"facing_direction\":\"5\"}}",
                    true,
                )
                .unwrap(),
            BlockStateId(2)
        );
        assert!(codec.decode(r#"{"name":"mod:gone"}"#, false).is_err());
        assert!(codec.decode(r#"{"states":{}}"#, false).is_err());
    }
}
