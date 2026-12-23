//! The part of `facts.json` the block registry reads, deserialized as it
//! streams: each row's state (its fifth column) and the defaults.
//!
//! Horizon copy, harmonized to Bedrock at this boundary: a state may use
//! Horizon's `{"id", "properties"}`, legacy `{"Name", "Properties"}`, or
//! Bedrock's `{"name", "states", "version"}` spelling; Bedrock property
//! values may be typed booleans/integers and bare block ids read in the
//! `minecraft:` namespace. All forms produce the same Horizon state table.
use crate::{
    block_state_properties::{SharedStrings, deserialize_property_value},
    chunk::{BlockProperties, BlockState},
    datafix::dynamic::namespaced,
};
use serde::{
    Deserialize, Deserializer,
    de::{self, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use std::{cell::RefCell, collections::BTreeMap, fmt};

#[derive(Deserialize)]
pub(super) struct Facts {
    pub states: Vec<Row>,
    #[serde(deserialize_with = "defaults")]
    pub defaults: BTreeMap<String, i64>,
}

/// Default-state ids by canonical block name. Bare Bedrock names and the
/// empty-namespace spelling name the same block as `minecraft:<name>`; two
/// spellings of one default are a duplicate, not a silent overwrite.
fn defaults<'de, D>(deserializer: D) -> Result<BTreeMap<String, i64>, D::Error>
where
    D: Deserializer<'de>,
{
    struct DefaultsVisitor;
    impl<'de> Visitor<'de> for DefaultsVisitor {
        type Value = BTreeMap<String, i64>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("default block state ids by block name")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut defaults = BTreeMap::new();
            while let Some((name, id)) = map.next_entry::<String, i64>()? {
                let name = namespaced(&name);
                if defaults.insert(name.clone(), id).is_some() {
                    return Err(de::Error::custom(format!(
                        "duplicate default block state for {name}"
                    )));
                }
            }
            Ok(defaults)
        }
    }
    deserializer.deserialize_map(DefaultsVisitor)
}

/// One `states` row: `[name, air, fluid, description, state, ...]`, keeping
/// the two flags and the state.
pub(super) struct Row {
    pub air: bool,
    pub fluid: bool,
    pub state: BlockState,
}

impl<'de> Deserialize<'de> for Row {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RowVisitor;
        impl<'de> Visitor<'de> for RowVisitor {
            type Value = Row;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a registry state row")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Row, A::Error> {
                let length = |i| de::Error::invalid_length(i, &self);
                seq.next_element::<IgnoredAny>()?.ok_or_else(|| length(0))?;
                let air = seq.next_element::<bool>()?.ok_or_else(|| length(1))?;
                let fluid = seq.next_element::<bool>()?.ok_or_else(|| length(2))?;
                seq.next_element::<IgnoredAny>()?.ok_or_else(|| length(3))?;
                let state = seq.next_element::<State>()?.ok_or_else(|| length(4))?;
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Row {
                    air,
                    fluid,
                    state: state.0,
                })
            }
        }
        deserializer.deserialize_seq(RowVisitor)
    }
}

thread_local! {
    /// The strings the states being read share (`with_shared_strings`).
    static STRINGS: RefCell<Option<SharedStrings>> = const { RefCell::new(None) };
}

/// Runs `read` with the states it reads sharing their property strings.
/// The previous table is restored afterwards, including on panic or a
/// nested read, so one registry load cannot leak its table into another.
pub(super) fn with_shared_strings<T>(read: impl FnOnce() -> T) -> T {
    struct Restore(Option<SharedStrings>);
    impl Drop for Restore {
        fn drop(&mut self) {
            STRINGS.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    let previous = STRINGS.with(|s| s.borrow_mut().replace(SharedStrings::default()));
    let _restore = Restore(previous);
    read()
}

fn shared(text: &str) -> &'static String {
    STRINGS.with(|s| match s.borrow_mut().as_mut() {
        Some(strings) => strings.get(text),
        None => SharedStrings::default().get(text),
    })
}

/// A property name or value, shared with the other states' equal ones.
struct Shared(&'static String);
impl<'de> Deserialize<'de> for Shared {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SharedVisitor;
        impl Visitor<'_> for SharedVisitor {
            type Value = Shared;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string")
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Shared, E> {
                Ok(Shared(shared(text)))
            }
        }
        deserializer.deserialize_str(SharedVisitor)
    }
}

/// A property value in Horizon's string form, shared with the other
/// states' equal ones. The typed spellings are read by the one owner,
/// [`deserialize_property_value`], so they share the same interned strings
/// as their `"true"`/`"5"` spellings.
struct SharedValue(&'static String);
impl<'de> Deserialize<'de> for SharedValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_property_value(deserializer, |text| SharedValue(shared(text)))
    }
}

/// A state's property object, read straight into shared strings. Pairs are
/// kept in file order so the state reader can merge the legacy, Bedrock and
/// Horizon spellings weakest-to-strongest through the one
/// [`BlockProperties::from_shared`] owner.
struct Properties(Vec<(&'static String, &'static String)>);
impl<'de> Deserialize<'de> for Properties {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PropertiesVisitor;
        impl<'de> Visitor<'de> for PropertiesVisitor {
            type Value = Properties;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("block state properties")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Properties, A::Error> {
                let mut pairs = Vec::new();
                while let Some((Shared(k), SharedValue(v))) = map.next_entry()? {
                    pairs.push((k, v));
                }
                Ok(Properties(pairs))
            }
        }
        deserializer.deserialize_map(PropertiesVisitor)
    }
}

/// A state in any spelling the registry boundary reads: a bare name,
/// Horizon's `{"id", "properties"}`, legacy `{"Name", "Properties"}`, or
/// Bedrock's `{"name", "states", "version"}`. Name precedence is the saved
/// entry's (`Name`, then `name`, then `id`); property objects merge
/// weakest-to-strongest (`Properties`, then `states`, then `properties`),
/// so a later spelling's value wins for a repeated property.
struct State(BlockState);

impl<'de> Deserialize<'de> for State {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StateVisitor;
        impl<'de> Visitor<'de> for StateVisitor {
            type Value = State;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(
                    "a block state name or {\"id\", \"properties\"} / \
                     {\"Name\", \"Properties\"} / {\"name\", \"states\"}",
                )
            }
            fn visit_str<E: de::Error>(self, name: &str) -> Result<State, E> {
                Ok(State(BlockState {
                    name: namespaced(name),
                    properties: BlockProperties::new(),
                }))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<State, A::Error> {
                // Name slots in precedence order, property slots weakest first.
                let mut names: [Option<String>; 3] = [None, None, None];
                let mut property_sets: [Option<Vec<(&'static String, &'static String)>>; 3] =
                    [None, None, None];
                while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
                    let name_slot = match &*key {
                        "Name" => Some(0),
                        "name" => Some(1),
                        "id" => Some(2),
                        _ => None,
                    };
                    if let Some(slot) = name_slot {
                        if names[slot].is_some() {
                            return Err(de::Error::duplicate_field(match slot {
                                0 => "Name",
                                1 => "name",
                                _ => "id",
                            }));
                        }
                        names[slot] = Some(map.next_value::<String>()?);
                        continue;
                    }
                    let property_slot = match &*key {
                        "Properties" => Some(0),
                        "states" => Some(1),
                        "properties" => Some(2),
                        _ => None,
                    };
                    if let Some(slot) = property_slot {
                        if property_sets[slot].is_some() {
                            return Err(de::Error::duplicate_field(match slot {
                                0 => "Properties",
                                1 => "states",
                                _ => "properties",
                            }));
                        }
                        property_sets[slot] = Some(map.next_value::<Properties>()?.0);
                        continue;
                    }
                    map.next_value::<IgnoredAny>()?;
                }
                let name = names
                    .into_iter()
                    .flatten()
                    .next()
                    .ok_or_else(|| de::Error::missing_field("id"))?;
                let pairs = property_sets
                    .into_iter()
                    .flatten()
                    .flat_map(|pairs| pairs.into_iter())
                    .collect();
                Ok(State(BlockState {
                    name: namespaced(&name),
                    properties: BlockProperties::from_shared(pairs),
                }))
            }
        }
        deserializer.deserialize_any(StateVisitor)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use std::path::Path;
    use {
        crate::{
            DATA_VERSION,
            chunk::BlockState,
            registry::{BlockRegistry, BlockStateId},
        },
        horizon_core::nbt::Tag,
    };

    #[test]
    fn reads_states_and_defaults() {
        let json = br#"{"defaults": {"minecraft:air": 0, "minecraft:oak_slab": 2},
            "states": [
              ["minecraft:air", true, false, "Block{minecraft:air}", "minecraft:air"],
              ["minecraft:oak_slab", false, false, "x", {"id": "minecraft:oak_slab", "properties": {"type": "top"}}, "extra"],
              ["minecraft:oak_slab", false, true, "x", {"id": "minecraft:oak_slab", "properties": {"type": "bottom"}}]
            ], "other": [1, 2]}"#;
        let (registry, flags) = BlockRegistry::from_facts_json_with_flags(&json[..]).unwrap();
        assert_eq!(registry.len(), 3);
        assert_eq!(flags, [(true, false), (false, false), (false, true)]);
        assert_eq!(
            registry.default_state("minecraft:oak_slab"),
            Some(BlockStateId(2))
        );
        let top = BlockState {
            name: "minecraft:oak_slab".into(),
            properties: [("type".into(), "top".into())].into(),
        };
        assert_eq!(registry.id(&top), Some(BlockStateId(1)));
        // A default naming another block, a short row, a missing default.
        for bad in [
            &br#"{"defaults": {"minecraft:air": 1}, "states": [["minecraft:air", true, false, "", "minecraft:air"], ["minecraft:stone", false, false, "", "minecraft:stone"]]}"#[..],
            br#"{"defaults": {"minecraft:air": 0}, "states": [["minecraft:air", true, false, ""]]}"#,
            br#"{"defaults": {}, "states": [["minecraft:air", true, false, "", "minecraft:air"]]}"#,
        ] {
            assert!(BlockRegistry::from_facts_json(bad).is_err());
        }
    }

    #[test]
    fn reads_bedrock_and_legacy_state_spellings() {
        // Bedrock palette form (bare name, typed `states`, ignored
        // `version`), legacy form, and bare defaults all land in the one
        // canonical Horizon table; `properties` outranks `states`.
        let json = br#"{"defaults": {"air": 0, ":oak_door": 1},
            "states": [
              ["air", true, false, "", "air"],
              ["oak_door", false, false, "", {"name": "oak_door", "version": 18168865,
                 "states": {"open_bit": true, "facing_direction": 5, "half": "lower"},
                 "properties": {"half": "upper"}}],
              ["oak_door", false, false, "", {"Name": "minecraft:oak_door",
                 "Properties": {"open_bit": false, "facing_direction": 5, "half": "upper"}}]
            ]}"#;
        let registry = BlockRegistry::from_facts_json(&json[..]).unwrap();
        assert_eq!(registry.len(), 3);
        assert_eq!(
            registry.default_state("minecraft:oak_door"),
            Some(BlockStateId(1))
        );
        let open = registry.state(BlockStateId(1)).unwrap();
        assert_eq!(open.name, "minecraft:oak_door");
        assert_eq!(
            open.properties.get("open_bit").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            open.properties.get("facing_direction").map(String::as_str),
            Some("5")
        );
        assert_eq!(open.properties.get("half").map(String::as_str), Some("upper"));
        let closed = registry.state(BlockStateId(2)).unwrap();
        assert_eq!(
            closed.properties.get("open_bit").map(String::as_str),
            Some("false")
        );
        // A non-scalar typed value and two spellings of one default refuse.
        for bad in [
            &br#"{"defaults": {"minecraft:air": 0}, "states": [["air", true, false, "", {"name": "air", "states": {"half": ["top"]}}]]}"#[..],
            br#"{"defaults": {"air": 0, "minecraft:air": 0}, "states": [["air", true, false, "", "minecraft:air"]]}"#,
        ] {
            assert!(BlockRegistry::from_facts_json(bad).is_err());
        }
    }

    /// The streamed registry is the one the JSON and NBT trees built.
    #[test]
    fn matches_the_tree_built_registry() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/horizon-client/26.3/facts.json");
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("skipped: no prepared facts.json");
            return;
        };
        fn tag(v: &Value) -> Tag {
            match v {
                Value::String(s) => Tag::String(s.as_str().into()),
                Value::Number(n) => Tag::Int(n.as_i64().unwrap() as i32),
                Value::Object(o) => {
                    Tag::Compound(o.iter().map(|(k, v)| (k.as_str().into(), tag(v))).collect())
                }
                _ => unreachable!(),
            }
        }
        let facts: Value = serde_json::from_slice(&bytes).unwrap();
        let rows = facts["states"].as_array().unwrap();
        let tree = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(rows.iter().map(|r| tag(&r[4])).collect()),
            ),
            ("defaults", tag(&facts["defaults"])),
        ]))
        .unwrap();
        let (streamed, flags) = BlockRegistry::from_facts_json_with_flags(&bytes[..]).unwrap();
        assert_eq!(streamed.len(), tree.len());
        for (i, row) in rows.iter().enumerate() {
            let id = BlockStateId(i as u32);
            assert_eq!(streamed.state(id), tree.state(id));
            assert_eq!(
                flags[i],
                (row[1].as_bool().unwrap(), row[2].as_bool().unwrap())
            );
        }
        for name in facts["defaults"].as_object().unwrap().keys() {
            assert_eq!(streamed.default_state(name), tree.default_state(name));
        }
    }
}
