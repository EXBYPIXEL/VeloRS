//! Shared NoiseGeneratorSettings acceptance for terrain construction and registry reads.
//!
//! Horizon copy, harmonized to Bedrock at this boundary: the copied decoder
//! is the single acceptance owner for both live callers (terrain
//! construction in `Pipeline::new` and the noise-settings registry read in
//! `GeneratorData::decode_settings_names`), so a settings document the
//! registry advertises is exactly one terrain construction accepts. Bare
//! Bedrock spellings inside the document (default block/fluid, material
//! rule, density and spawn-target names) are canonicalised by their own
//! single owners downstream, never by a second table here. What this
//! boundary adds is fail-closed acceptance of the optional fields: a
//! present-but-malformed `legacy_random_source`,
//! `disable_mob_generation`, `debug_functions` or `spawn_target` is
//! refused instead of silently defaulting, because each silent default
//! changes generated output (random source, mob generation, spawn choice)
////! without any error surfacing.
use super::*;

pub(super) struct DecodedNoiseSettings {
    pub(super) settings: Settings,
    pub(super) router: RouterSamplers,
    pub(super) debug_density: Vec<(String, Arc<dyn DensitySampler>)>,
    pub(super) aquifer: Option<[Arc<dyn DensitySampler>; 6]>,
    pub(super) rule: MaterialRule,
    pub(super) spawn_target: Vec<SpawnTargetPoint>,
}

/// The 32-bit heights of a noise-settings definition, inside its level's build height.
#[derive(Debug, PartialEq)]
struct Heights {
    min_y: i32,
    height: i32,
    level_min_y: i32,
    level_height: i32,
    sea_level: i32,
}

/// Reads the heights of `settings_json`, refusing a value or a range past 32 bits, a negative
/// height and a noise range outside `level` (the noise range itself when `level` is `None`).
fn heights(settings_json: &Value, level: Option<(i32, i32)>) -> Result<Heights, GeneratorError> {
    let int = |value: &Value, what: &str| {
        value
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .ok_or_else(|| resource(what))
    };
    let noise = &settings_json["noise"];
    let min_y = int(&noise["min_y"], "noise min_y")?;
    let height = int(&noise["height"], "noise height")?;
    let (level_min_y, level_height) = level.unwrap_or((min_y, height));
    let (Some(end), Some(level_end)) = (
        min_y.checked_add(height),
        level_min_y.checked_add(level_height),
    ) else {
        return Err(resource("noise range beyond 32-bit heights"));
    };
    if height < 0 || min_y < level_min_y || end > level_end {
        return Err(resource("noise range outside the dimension's build height"));
    }
    Ok(Heights {
        min_y,
        height,
        level_min_y,
        level_height,
        sea_level: int(&settings_json["sea_level"], "sea_level")?,
    })
}

/// An optional boolean field: absent or `null` keeps Horizon's `false`
/// default, a present non-boolean (a Bedrock pack's `"true"` string, say)
/// is refused rather than silently flipping the setting off.
fn optional_bool(settings_json: &Value, field: &str) -> Result<bool, GeneratorError> {
    match settings_json.get(field) {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| resource(field.to_owned())),
    }
}

/// An optional array field: absent or `null` is empty, a present
/// non-array is refused rather than silently dropping the entries.
fn optional_array<'a>(
    settings_json: &'a Value,
    field: &str,
) -> Result<&'a [Value], GeneratorError> {
    match settings_json.get(field) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(entries)) => Ok(entries),
        Some(_) => Err(resource(field.to_owned())),
    }
}

impl GeneratorData {
    pub(super) fn decode_noise_settings(
        &self,
        settings_json: &Value,
        seed: i64,
        level: Option<(i32, i32)>,
    ) -> Result<DecodedNoiseSettings, GeneratorError> {
        let data = self;
        let registry = data.registry;
        let heights = heights(settings_json, level)?;
        let codec = crate::registry::BlockStateJsonCodec::new(registry, data.integers.clone())
            .map_err(|e| resource(e.to_string()))?;
        let settings = Settings {
            noise_min_y: heights.min_y,
            noise_height: heights.height,
            level_min_y: heights.level_min_y,
            level_height: heights.level_height,
            sea_level: heights.sea_level,
            default_block: state(&codec, &settings_json["default_block"])?,
            default_fluid: state(&codec, &settings_json["default_fluid"])?,
            legacy: optional_bool(settings_json, "legacy_random_source")?,
            disable_mob_generation: optional_bool(settings_json, "disable_mob_generation")?,
        };
        let mut densities = DensityRegistry::from_json(&data.noises, &data.densities)?;
        let router =
            NoiseRouter::from_json(&settings_json["noise_router"].to_string(), &mut densities)?;
        // NoiseGeneratorSettings.debugFunctions: a registered density or an
        // inline one, each with its label.
        let debug_functions = optional_array(settings_json, "debug_functions")?
            .iter()
            .map(|entry| {
                let label = entry["label"]
                    .as_str()
                    .ok_or_else(|| resource("debug label"))?;
                let id = match &entry["function"] {
                    Value::String(name) => densities
                        .reference(name)
                        .ok_or_else(|| resource(format!("debug function {name}")))?,
                    inline => densities.decode_functions(&[&inline.to_string()])?[0],
                };
                Ok((label.to_owned(), id))
            })
            .collect::<Result<Vec<_>, GeneratorError>>()?;
        let aquifers = settings_json
            .get("aquifers")
            .filter(|v| !v.is_null())
            .map(|v| AquiferConfig::from_json(&v.to_string(), &mut densities))
            .transpose()?;
        let mut library = MaterialRuleLibrary::from_json(
            &data.rules,
            &data.conditions,
            &codec,
            densities,
            seed,
            settings.legacy,
        )?;
        let router = library.compile_router(router)?;
        let debug_density = debug_functions
            .into_iter()
            .map(|(label, id)| Ok((label, library.function_sampler(id)?)))
            .collect::<Result<Vec<_>, GeneratorError>>()?;
        let aquifer = aquifers
            .map(|config| library.compile_aquifer(config))
            .transpose()?
            .map(|samplers| AquiferField::ALL.map(|field| samplers.get(field).clone()));
        let rule_name = settings_json["material_rule"]
            .as_str()
            .ok_or_else(|| resource("material_rule"))?;
        let rule = library.rule(rule_name)?;
        let spawn_target = optional_array(settings_json, "spawn_target")?
            .iter()
            .map(|point| {
                let Value::Object(fields) = point else {
                    return Err(resource("spawn_target point"));
                };
                // One entry per density: a bare Bedrock spelling and its
                // `minecraft:` form name the same parameter, and keeping
                // both would double-weight it in the fitness sum.
                let mut seen = std::collections::BTreeSet::new();
                let mut parameters = Vec::with_capacity(fields.len());
                for (name, interval) in fields {
                    let canonical = horizon_core::identifier::Identifier::parse(name)
                        .map(|id| id.to_string())
                        .map_err(|_| resource(format!("spawn_target parameter {name}")))?;
                    if !seen.insert(canonical) {
                        return Err(resource(format!(
                            "duplicate spawn_target parameter {name}"
                        )));
                    }
                    parameters.push((
                        library.named_density(name)?,
                        decode_parameter(&interval.to_string())?,
                    ));
                }
                Ok(SpawnTargetPoint { parameters })
            })
            .collect::<Result<_, GeneratorError>>()?;
        Ok(DecodedNoiseSettings {
            settings,
            router,
            debug_density,
            aquifer,
            rule,
            spawn_target,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(min_y: i64, height: i64, sea_level: i64) -> Result<Heights, String> {
        let settings = json!({"noise": {"min_y": min_y, "height": height}, "sea_level": sea_level});
        heights(&settings, None).map_err(|error| error.to_string())
    }

    #[test]
    fn heights_stop_at_the_32_bit_boundary() {
        let top = i64::from(i32::MAX);
        assert_eq!(
            read(top - 1, 1, top),
            Ok(Heights {
                min_y: i32::MAX - 1,
                height: 1,
                level_min_y: i32::MAX - 1,
                level_height: 1,
                sea_level: i32::MAX,
            })
        );
        assert_eq!(
            read(top, 1, 0).unwrap_err(),
            "invalid generator resources: noise range beyond 32-bit heights"
        );
        assert_eq!(
            read(top + 1, 0, 0).unwrap_err(),
            "invalid generator resources: noise min_y"
        );
        assert_eq!(
            read(0, top + 1, 0).unwrap_err(),
            "invalid generator resources: noise height"
        );
        assert_eq!(
            read(0, 16, top + 1).unwrap_err(),
            "invalid generator resources: sea_level"
        );
        assert_eq!(
            read(0, 16, i64::from(i32::MIN) - 1).unwrap_err(),
            "invalid generator resources: sea_level"
        );
    }

    #[test]
    fn a_negative_height_or_a_range_outside_the_level_is_refused() {
        let outside =
            "invalid generator resources: noise range outside the dimension's build height";
        assert_eq!(read(0, -1, 0).unwrap_err(), outside);
        let settings = json!({"noise": {"min_y": -64, "height": 384}, "sea_level": 63});
        assert!(heights(&settings, Some((-64, 384))).is_ok());
        assert_eq!(
            heights(&settings, Some((-63, 384)))
                .unwrap_err()
                .to_string(),
            outside
        );
        assert_eq!(
            heights(&settings, Some((-64, 383)))
                .unwrap_err()
                .to_string(),
            outside
        );
    }

    #[test]
    fn malformed_optional_fields_are_refused_not_defaulted() {
        let absent = json!({});
        assert_eq!(optional_bool(&absent, "legacy_random_source").unwrap(), false);
        assert!(optional_array(&absent, "spawn_target").unwrap().is_empty());
        let nulls = json!({"legacy_random_source": null, "spawn_target": null});
        assert_eq!(optional_bool(&nulls, "legacy_random_source").unwrap(), false);
        assert!(optional_array(&nulls, "spawn_target").unwrap().is_empty());
        let good = json!({"legacy_random_source": true, "debug_functions": [1, 2]});
        assert_eq!(optional_bool(&good, "legacy_random_source").unwrap(), true);
        assert_eq!(optional_array(&good, "debug_functions").unwrap().len(), 2);
        // A Bedrock pack's string boolean must not silently read as false.
        let string_bool = json!({"legacy_random_source": "true"});
        assert_eq!(
            optional_bool(&string_bool, "legacy_random_source")
                .unwrap_err()
                .to_string(),
            "invalid generator resources: legacy_random_source"
        );
        let object_target = json!({"spawn_target": {"temperature": [0, 1]}});
        assert_eq!(
            optional_array(&object_target, "spawn_target")
                .unwrap_err()
                .to_string(),
            "invalid generator resources: spawn_target"
        );
    }
}
