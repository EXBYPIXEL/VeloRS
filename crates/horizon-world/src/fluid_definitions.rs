//! Fluid definitions exported from the pinned game's registry, validated at load.
//!
//! Production caller: `level::data` loads this table while building
//! `Behaviours` and the behaviour cache round-trips it, so a malformed or
//! subset export fails startup instead of publishing a partial table.
//! Honest limit: `Behaviours::fluid_definitions()` exposes the table, but
//! no production code reads `properties`/`default` yet; today the output
//! effect is load-time validation only, not gameplay behaviour.
use crate::fluid::{FluidKind, FluidState};
use std::{
    collections::{BTreeMap, HashMap},
    fmt, io,
};

/// Why prepared fluid definitions cannot be loaded.
#[derive(Debug)]
pub(crate) enum FluidDefinitionLoadError {
    /// The preparation predates this export.
    Missing,
    /// An entry, property, value or default is malformed.
    Invalid,
}
impl fmt::Display for FluidDefinitionLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "fluid_state_definitions {self:?}: re-run horizon-prepare"
        )
    }
}
impl std::error::Error for FluidDefinitionLoadError {}

/// One world fluid's validated definition and decoded default.
#[derive(Clone, Debug, serde::Serialize)]
pub struct FluidDefinition {
    /// Legal serialized values, in property-name order.
    pub properties: Vec<(String, Vec<String>)>,
    /// Decoded once, never reparsed by API queries.
    pub default: FluidState,
}

// The behaviour cache restores definitions through this impl, bypassing
// `load`, so deserialization must re-check the same invariant instead of
// trusting the bytes: a subset/duplicated/out-of-order property table
// (`load` collects through a `BTreeMap`, so properties are documented
// and delivered in property-name order), or a default
// the codec can never produce (a source at amount 3, a flowing form at
// amount 0 or above 8, a non-empty "empty"), or a vanilla default that
// is merely a legal state instead of the registered default (falling
// source water, flowing lava at level 8), is corrupt cache data, not
// a definition. The helper keeps the wire format field-for-field.
impl<'de> serde::Deserialize<'de> for FluidDefinition {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Raw {
            properties: Vec<(String, Vec<String>)>,
            default: FluidState,
        }
        let raw = Raw::deserialize(deserializer)?;
        let kind = raw.default.kind();
        let amount_ok = if kind == FluidKind::Empty {
            raw.default == FluidState::EMPTY
        } else if raw.default.is_source() {
            raw.default.amount() == 8
        } else {
            (1..=8).contains(&raw.default.amount())
        };
        let ordered = raw
            .properties
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0);
        let default_ok =
            vanilla_default(kind).is_none_or(|expected| raw.default == expected);
        // Enumerating the legal table round-trips every state through
        // JSON; a default already known corrupt (or an out-of-order
        // table) is rejected without paying for that enumeration.
        let properties_ok = amount_ok
            && default_ok
            && ordered
            && legal_properties(kind).is_some_and(|legal| {
                // `ordered` above and `legal`'s BTreeMap order align
                // both tables by name, so zip instead of rescanning
                // `raw.properties` for every legal property.
                raw.properties.len() == legal.len()
                    && raw.properties.iter().zip(&legal).all(
                        |((name, exported), (legal_name, values))| {
                            name == legal_name
                                && exported.len() == values.len()
                                && values.iter().all(|v| exported.contains(v))
                        },
                    )
            });
        if properties_ok {
            Ok(Self {
                properties: raw.properties,
                default: raw.default,
            })
        } else {
            Err(serde::de::Error::custom(
                "fluid definition does not match its default's legal properties",
            ))
        }
    }
}

/// Decode the full export against the same registry; never publish a partial table.
pub(crate) fn load(
    value: &serde_json::Value,
    fluids: &[&str],
) -> io::Result<HashMap<String, FluidDefinition>> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Export {
        properties: BTreeMap<String, Vec<String>>,
        default: serde_json::Value,
    }
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            FluidDefinitionLoadError::Invalid,
        )
    };
    // `Missing` means the preparation predates this export, which only
    // an object without the key can show; a non-object root is a
    // malformed preparation, and reporting it as `Missing` would send
    // the operator to re-run horizon-prepare for the wrong reason.
    let entries = value
        .as_object()
        .ok_or_else(invalid)?
        .get("fluid_state_definitions")
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                FluidDefinitionLoadError::Missing,
            )
        })?
        .as_object()
        .ok_or_else(invalid)?;
    if entries.len() != fluids.len()
        || fluids
            .iter()
            .enumerate()
            .any(|(i, id)| fluids[..i].contains(id))
    {
        return Err(invalid());
    }
    fluids
        .iter()
        .map(|&id| {
            // Borrow the entry instead of cloning its whole JSON tree
            // (properties plus default) only to consume the clone; the
            // derive still copies the owned fields it keeps.
            let export: Export =
                <Export as serde::Deserialize>::deserialize(entries.get(id).ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
            let default = decode_exact(&export.default).ok_or_else(invalid)?;
            if default.kind().name() != id {
                return Err(invalid());
            }
            // The default must be the registered default, not merely a
            // legal state: an export claiming falling source water (or
            // flowing lava at level 8) as the default is a mismatched
            // preparation, and publishing it would hand API consumers a
            // default the game never has.
            if vanilla_default(default.kind()).is_some_and(|expected| default != expected) {
                return Err(invalid());
            }
            let defaults = export
                .default
                .get("properties")
                .and_then(serde_json::Value::as_object);
            if defaults.map_or(0, |p| p.len()) != export.properties.len() {
                return Err(invalid());
            }
            for (name, values) in &export.properties {
                if values.is_empty()
                    || values
                        .iter()
                        .enumerate()
                        .any(|(i, v)| values[..i].contains(v))
                    || !defaults
                        .and_then(|p| p.get(name))
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|v| values.iter().any(|allowed| allowed == v))
                {
                    return Err(invalid());
                }
            }
            // The export must name every legal value, not a subset: a
            // definition claiming water only falls (or flowing lava only
            // has level 1) would make API consumers reject states the
            // fluid really has. The codec's own state space is the one
            // owner of legality, so compare against it exactly (value
            // order is the exporter's, hence set equality).
            let legal = legal_properties(default.kind()).ok_or_else(invalid)?;
            if export.properties.len() != legal.len()
                || legal.iter().any(|(name, values)| {
                    export.properties.get(name).is_none_or(|exported| {
                        exported.len() != values.len()
                            || values.iter().any(|v| !exported.contains(v))
                    })
                })
            {
                return Err(invalid());
            }
            Ok((
                id.to_owned(),
                FluidDefinition {
                    properties: export.properties.into_iter().collect(),
                    default,
                },
            ))
        })
        .collect()
}

/// The pinned game's registered default state for a vanilla fluid:
/// sources and flowing forms alike default to not falling, and a
/// flowing form defaults to level 1. `None` for a mod fluid, whose
/// default this vanilla table does not define.
fn vanilla_default(kind: FluidKind) -> Option<FluidState> {
    Some(match kind {
        FluidKind::Empty => FluidState::EMPTY,
        FluidKind::FlowingWater | FluidKind::FlowingLava => FluidState::new(kind, 1, false),
        FluidKind::Water | FluidKind::Lava => FluidState::new(kind, 8, false),
        FluidKind::Mod(_) | FluidKind::ModFlowing(_) => return None,
    })
}

/// Every serialized property and value `kind`'s states can carry,
/// enumerated through the codec itself rather than a second table.
fn legal_properties(kind: FluidKind) -> Option<BTreeMap<String, Vec<String>>> {
    // Ask the codec which form this kind is instead of restating its
    // source/flowing table here: sources only carry amount 8, flowing
    // forms carry every level, and the empty fluid carries neither.
    let amounts: &[u8] = if kind == FluidKind::Empty {
        &[0]
    } else if FluidState::new(kind, 8, false).is_source() {
        &[8]
    } else {
        &[1, 2, 3, 4, 5, 6, 7, 8]
    };
    let mut legal: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for &amount in amounts {
        for falling in [false, true] {
            let state = FluidState::new(kind, amount, falling);
            let json: serde_json::Value = serde_json::from_str(&state.to_json().ok()?).ok()?;
            if let Some(properties) = json
                .get("properties")
                .and_then(serde_json::Value::as_object)
            {
                for (name, value) in properties {
                    let values = legal.entry(name.clone()).or_default();
                    let value = value.as_str()?;
                    if !values.iter().any(|known| known == value) {
                        values.push(value.to_owned());
                    }
                }
            }
        }
    }
    Some(legal)
}

// The engine codec is lenient; preparation metadata must roundtrip exactly.
fn decode_exact(value: &serde_json::Value) -> Option<FluidState> {
    let state = FluidState::from_json(&value.to_string()).ok()?;
    let canonical: serde_json::Value = serde_json::from_str(&state.to_json().ok()?).ok()?;
    (canonical == *value).then_some(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_exact_and_errors_are_typed() {
        let mut value = serde_json::json!({"fluid_state_definitions":{"minecraft:water":{"properties":{"falling":["true","false"]},"default":{"id":"minecraft:water","properties":{"falling":"false"}}}}});
        // `load` borrows the export; it must neither consume nor mutate it.
        let unchanged = value.clone();
        let definitions = load(&value, &["minecraft:water"]).unwrap();
        assert_eq!(value, unchanged);
        assert!(definitions["minecraft:water"].default.is_source());
        assert!(!definitions["minecraft:water"].default.falling());
        let cached = postcard::to_allocvec(&definitions).unwrap();
        let restored: HashMap<String, FluidDefinition> = postcard::from_bytes(&cached).unwrap();
        assert_eq!(
            restored["minecraft:water"].default,
            definitions["minecraft:water"].default
        );
        assert_eq!(
            restored["minecraft:water"].properties,
            definitions["minecraft:water"].properties
        );
        for properties in [
            serde_json::json!({"falling": []}),
            serde_json::json!({"falling": ["true", "true"]}),
            serde_json::json!({"falling": ["true", "bad"]}),
        ] {
            let mut malformed = value.clone();
            malformed["fluid_state_definitions"]["minecraft:water"]["properties"] = properties;
            assert!(load(&malformed, &["minecraft:water"]).is_err());
        }
        // A subset of the legal values is not a definition: water that
        // only falls, or flowing water stuck at one level, must not load.
        let mut subset = value.clone();
        subset["fluid_state_definitions"]["minecraft:water"]["properties"] =
            serde_json::json!({"falling": ["true"]});
        assert!(load(&subset, &["minecraft:water"]).is_err());
        let flowing = serde_json::json!({"fluid_state_definitions":{"minecraft:flowing_water":{"properties":{"falling":["true","false"],"level":["1","2","3","4","5","6","7","8"]},"default":{"id":"minecraft:flowing_water","properties":{"falling":"false","level":"1"}}}}});
        let definitions = load(&flowing, &["minecraft:flowing_water"]).unwrap();
        assert_eq!(definitions["minecraft:flowing_water"].default.amount(), 1);
        let mut subset = flowing.clone();
        subset["fluid_state_definitions"]["minecraft:flowing_water"]["properties"]["level"] =
            serde_json::json!(["1"]);
        assert!(load(&subset, &["minecraft:flowing_water"]).is_err());
        // A merely legal state is not the registered default: falling
        // source water, and flowing water at level 8 or falling, must
        // not load as definitions.
        let mut falling_source = value.clone();
        falling_source["fluid_state_definitions"]["minecraft:water"]["default"]["properties"]
            ["falling"] = serde_json::json!("true");
        assert!(load(&falling_source, &["minecraft:water"]).is_err());
        for default in [
            serde_json::json!({"id":"minecraft:flowing_water","properties":{"falling":"false","level":"8"}}),
            serde_json::json!({"id":"minecraft:flowing_water","properties":{"falling":"true","level":"1"}}),
        ] {
            let mut wrong_default = flowing.clone();
            wrong_default["fluid_state_definitions"]["minecraft:flowing_water"]["default"] =
                default;
            assert!(load(&wrong_default, &["minecraft:flowing_water"]).is_err());
        }
        assert!(load(&value, &["minecraft:lava"]).is_err());
        // A duplicated registry id must not collapse into a partial table.
        let duplicated = serde_json::json!({"fluid_state_definitions":{"minecraft:water":{"properties":{"falling":["true","false"]},"default":{"id":"minecraft:water","properties":{"falling":"false"}}},"minecraft:lava":{"properties":{"falling":["true","false"]},"default":{"id":"minecraft:lava","properties":{"falling":"false"}}}}});
        assert!(load(&duplicated, &["minecraft:water", "minecraft:water"]).is_err());
        for malformed in [
            serde_json::json!({"id":"water","properties":{"falling":"true"}}),
            serde_json::json!({"id":"minecraft:water","properties":{"falling":"bad"}}),
            serde_json::json!({"id":"minecraft:lava","properties":{"falling":"true"}}),
        ] {
            value["fluid_state_definitions"]["minecraft:water"]["default"] = malformed;
            let error = load(&value, &["minecraft:water"]).unwrap_err();
            assert!(matches!(
                error
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<FluidDefinitionLoadError>()),
                Some(FluidDefinitionLoadError::Invalid)
            ));
        }
        // The production registry always includes the empty fluid, whose
        // definition carries no properties at all; it must load, and a
        // properties table invented for it must not.
        let empty = serde_json::json!({"fluid_state_definitions":{"minecraft:empty":{"properties":{},"default":{"id":"minecraft:empty"}}}});
        let definitions = load(&empty, &["minecraft:empty"]).unwrap();
        assert!(definitions["minecraft:empty"].properties.is_empty());
        assert_eq!(definitions["minecraft:empty"].default, FluidState::EMPTY);
        let mut invented = empty.clone();
        invented["fluid_state_definitions"]["minecraft:empty"]["properties"] =
            serde_json::json!({"falling": ["true", "false"]});
        assert!(load(&invented, &["minecraft:empty"]).is_err());
        // An entry the registry never asked for, or a field the export
        // never defined, is a preparation mismatch, not extra data.
        let mut extra = value.clone();
        extra["fluid_state_definitions"]["minecraft:lava"] =
            serde_json::json!({"properties":{"falling":["true","false"]},"default":{"id":"minecraft:lava","properties":{"falling":"false"}}});
        assert!(load(&extra, &["minecraft:water"]).is_err());
        let mut unknown_field = empty.clone();
        unknown_field["fluid_state_definitions"]["minecraft:empty"]["viscosity"] =
            serde_json::json!(1);
        assert!(load(&unknown_field, &["minecraft:empty"]).is_err());
        let error = load(&serde_json::json!({}), &[]).unwrap_err();
        assert!(matches!(
            error
                .get_ref()
                .and_then(|e| e.downcast_ref::<FluidDefinitionLoadError>()),
            Some(FluidDefinitionLoadError::Missing)
        ));
        // A non-object root is malformed, not a preparation predating
        // this export, so it must not be reported as `Missing`; the
        // same holds for the key present but not holding an object.
        for malformed_root in [
            serde_json::Value::Null,
            serde_json::json!([]),
            serde_json::json!("fluid_state_definitions"),
            serde_json::json!({"fluid_state_definitions": null}),
        ] {
            let error = load(&malformed_root, &[]).unwrap_err();
            assert!(matches!(
                error
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<FluidDefinitionLoadError>()),
                Some(FluidDefinitionLoadError::Invalid)
            ));
        }
        // The cache path bypasses `load`, so restoring must reject what
        // `load` would: a subset property table, a duplicated property,
        // an out-of-order property table (`load` delivers property-name
        // order), a default the codec can never produce, and a merely
        // legal non-vanilla default. The same
        // flowing table in order must still restore.
        let ordered_flowing = FluidDefinition {
            properties: vec![
                ("falling".into(), vec!["true".into(), "false".into()]),
                (
                    "level".into(),
                    (1..=8).map(|level| level.to_string()).collect(),
                ),
            ],
            default: FluidState::new(FluidKind::FlowingWater, 1, false),
        };
        let cached = postcard::to_allocvec(&ordered_flowing).unwrap();
        let restored: FluidDefinition = postcard::from_bytes(&cached).unwrap();
        assert_eq!(restored.properties, ordered_flowing.properties);
        assert_eq!(restored.default, ordered_flowing.default);
        for corrupt in [
            FluidDefinition {
                properties: vec![("falling".into(), vec!["true".into()])],
                default: FluidState::new(FluidKind::Water, 8, false),
            },
            FluidDefinition {
                properties: vec![
                    ("falling".into(), vec!["true".into(), "false".into()]),
                    ("falling".into(), vec!["true".into(), "false".into()]),
                ],
                default: FluidState::new(FluidKind::Water, 8, false),
            },
            FluidDefinition {
                properties: vec![
                    (
                        "level".into(),
                        (1..=8).map(|level| level.to_string()).collect(),
                    ),
                    ("falling".into(), vec!["true".into(), "false".into()]),
                ],
                default: FluidState::new(FluidKind::FlowingWater, 1, false),
            },
            // Ordered and the right shape, but the second property is
            // misnamed, or its values duplicate one level and drop
            // another: aligning the tables by position must still
            // compare names and values, not just lengths.
            FluidDefinition {
                properties: vec![
                    ("falling".into(), vec!["true".into(), "false".into()]),
                    (
                        "levels".into(),
                        (1..=8).map(|level| level.to_string()).collect(),
                    ),
                ],
                default: FluidState::new(FluidKind::FlowingWater, 1, false),
            },
            FluidDefinition {
                properties: vec![
                    ("falling".into(), vec!["true".into(), "false".into()]),
                    (
                        "level".into(),
                        (1..=7)
                            .map(|level| level.to_string())
                            .chain(std::iter::once("7".into()))
                            .collect(),
                    ),
                ],
                default: FluidState::new(FluidKind::FlowingWater, 1, false),
            },
            FluidDefinition {
                properties: vec![("falling".into(), vec!["true".into(), "false".into()])],
                default: FluidState::new(FluidKind::Water, 3, false),
            },
            FluidDefinition {
                properties: vec![
                    ("falling".into(), vec!["true".into(), "false".into()]),
                    (
                        "level".into(),
                        (1..=8).map(|level| level.to_string()).collect(),
                    ),
                ],
                default: FluidState::new(FluidKind::FlowingWater, 0, false),
            },
            FluidDefinition {
                properties: vec![("falling".into(), vec!["true".into(), "false".into()])],
                default: FluidState::new(FluidKind::Water, 8, true),
            },
            FluidDefinition {
                properties: vec![
                    ("falling".into(), vec!["true".into(), "false".into()]),
                    (
                        "level".into(),
                        (1..=8).map(|level| level.to_string()).collect(),
                    ),
                ],
                default: FluidState::new(FluidKind::FlowingWater, 8, false),
            },
        ] {
            let cached = postcard::to_allocvec(&corrupt).unwrap();
            assert!(postcard::from_bytes::<FluidDefinition>(&cached).is_err());
        }
    }
}
