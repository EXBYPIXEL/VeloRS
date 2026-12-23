//! A superflat world (`FlatLevelSource`): its layers where the noise terrain would be, moved out
//! of `generator.rs` unchanged.
//!
//! Bedrock boundary: reached from `OverworldGenerator::for_world_with_settings` when a
//! level stem's generator is `minecraft:flat` (a data pack's or mod's stem; Bedrock
//! 1.21.50 has no flat world preset of its own), and from the public
//! `OverworldGenerator::flat`. The production generator flip has not landed yet, so
//! this is not claimed completely fully live in the Bedrock server. Ids at this
//! boundary are canonicalised by the one owner, `horizon_core::identifier::Identifier`
//! (bare and `:stone` spellings are `minecraft:stone`; foreign namespaces are kept,
//! never guessed vanilla), instead of a local `contains(':')` copy.
use super::*;

/// Canonical form of a flat-settings id, or `None` when it is not a valid
/// identifier with a path (`minecraft:` alone names nothing).
fn canonical_id(name: &str) -> Option<String> {
    let id = horizon_core::identifier::Identifier::try_parse(name)?;
    (!id.path().is_empty()).then(|| id.to_string())
}

/// `FlatLevelGeneratorSettings.getLayers` as `FlatLevelSource` reads them: the states from the
/// level's minimum Y up, with the layers `adjustGenerationSettings` replaced by `null`
/// (not opaque to `MOTION_BLOCKING`: a feature fills them later) marked.
pub(super) struct FlatLayers {
    pub(super) min_y: i32,
    pub(super) states: Vec<BlockStateId>,
    /// `layers.get(i) == null`: `getBaseHeight` skips it, `getBaseColumn` reads it as air, and
    /// `buildTerrain` leaves it for the `FillLayerFeature` that runs after the structures.
    pub(super) null: Vec<bool>,
}
/// A superflat world's generator settings (`FlatLevelGeneratorSettings`).
#[derive(Clone, Debug)]
pub struct FlatSettings {
    /// The layers, bottom up: block id and height.
    pub layers: Vec<(String, i32)>,
    /// The biome the whole world is.
    pub biome: String,
    /// `structure_overrides`: the structure sets that may generate (all of them when `None`).
    pub structure_overrides: Option<Vec<String>>,
    /// `features`: the biome's own placed features decorate the world.
    pub features: bool,
    /// `lakes`: the lava lakes (`createLakesList`) take the biome's lakes step.
    pub lakes: bool,
}
/// `DimensionType.Y_SIZE`: the most layers `FlatLevelGeneratorSettings` takes.
const Y_SIZE: i32 = 4064;

/// The overworld noise range of `settings_json` held within the flat
/// level's build range, as `(min_y, height)` to write back, or `None`
/// to leave the document untouched for the settings decoder to refuse
/// (a missing or non-integer field is its error to name). A present
/// integer range the decoder would refuse -- past 32 bits, a negative
/// height, or an end past `i32::MAX` -- is refused here instead of
/// truncated (`as i32` wrapped e.g. `2^32 - 64` onto a plausible
/// `-64`) or silently replaced by the level range below, matching
/// the fail-closed acceptance in `noise_settings::heights`. A valid
/// range wholly outside the level still stands in as the level range:
/// no noise is sampled for a flat world.
fn flat_noise_range(
    settings_json: &Value,
    level_min_y: i32,
    level_height: i32,
) -> Result<Option<(i32, i32)>, GeneratorError> {
    let (Some(min_y), Some(height)) = (
        settings_json["noise"]["min_y"].as_i64(),
        settings_json["noise"]["height"].as_i64(),
    ) else {
        return Ok(None);
    };
    let (Ok(min_y), Ok(height)) = (i32::try_from(min_y), i32::try_from(height)) else {
        return Err(resource("flat noise range beyond 32-bit heights"));
    };
    if height < 0 || min_y.checked_add(height).is_none() {
        return Err(resource("flat noise range beyond 32-bit heights"));
    }
    let mut noise = NoiseSettings::new(min_y, height).clamp_to_height(level_min_y, level_height);
    // A level wholly outside that range: its own range stands in (a dimension type's
    // is always whole sections), as no noise is sampled.
    if noise.height <= 0 {
        noise = NoiseSettings::new(level_min_y, level_height);
    }
    Ok(Some((noise.min_y, noise.height)))
}

impl OverworldGenerator {
    /// A superflat overworld (`FlatLevelSource`): the layers where the terrain would be, a
    /// fixed biome, and the structure sets `structure_overrides` allows (every one when it
    /// names none) generating on the flat ground, with or without structures.
    pub fn flat(
        data: Arc<GeneratorData>,
        seed: i64,
        flat: &FlatSettings,
        structures: bool,
    ) -> Result<Self, GeneratorError> {
        Self::flat_of_type(
            data,
            seed,
            flat,
            structures,
            &Value::from("minecraft:overworld"),
            None,
        )
    }
    /// A flat level from a `minecraft:flat` level stem, preserving an explicit mod sea level
    /// when `dimension` registered one.
    pub(super) fn flat_of_stem(
        data: Arc<GeneratorData>,
        seed: i64,
        dimension: &str,
        stem: &Value,
        with_structures: bool,
    ) -> Result<Self, GeneratorError> {
        let flat = Self::flat_settings_of(&stem["generator"]["settings"])?;
        let sea_level = overrides::mod_dimensions()
            .iter()
            .find(|d| d.id == dimension)
            .and_then(|d| d.sea_level);
        Self::flat_of_type(data, seed, &flat, with_structures, &stem["type"], sea_level)
    }
    /// A flat level of dimension type `level_type` (a level stem's `type`, a name or inline),
    /// built over that type's build range. An explicit `sea_level` (for example from a mod's
    /// `ModDimension::sea_level`) overrides the `-63` flat default when supplied.
    pub(super) fn flat_of_type(
        data: Arc<GeneratorData>,
        seed: i64,
        flat: &FlatSettings,
        structures: bool,
        level_type: &Value,
        sea_level: Option<i32>,
    ) -> Result<Self, GeneratorError> {
        Ok(Self {
            pipeline: Arc::new(Self::flat_pipeline_of_type(
                data, seed, flat, structures, level_type, sea_level,
            )?),
            noise_clamped: None,
            chunk_shaper: None,
        }
        .with_chunk_shaper("minecraft:overworld", seed))
    }
    /// The settings of a level stem's `minecraft:flat` generator, read as
    /// `FlatLevelGeneratorSettings.CODEC` reads them: `layers` is required, each layer a
    /// `block` and a `height` in `0..=4064` (`FlatLayerInfo`) and their sum at most 4064
    /// (`validateHeight`); `lakes` and `features` default to false, an absent `biome` is
    /// Plains, and ids may leave out `minecraft:`.
    pub(super) fn flat_settings_of(settings: &Value) -> Result<FlatSettings, GeneratorError> {
        fn id(name: &str) -> Result<String, GeneratorError> {
            canonical_id(name)
                .ok_or_else(|| resource(format!("flat generator settings: invalid id {name:?}")))
        }
        fn flag(settings: &Value, name: &str) -> Result<bool, GeneratorError> {
            match &settings[name] {
                Value::Null => Ok(false),
                Value::Bool(value) => Ok(*value),
                _ => Err(resource(format!(
                    "flat generator settings: {name} is not a boolean"
                ))),
            }
        }
        let layers = settings["layers"]
            .as_array()
            .ok_or_else(|| resource("flat generator settings have no layers"))?;
        let mut total = 0i64;
        let mut parsed = Vec::with_capacity(layers.len());
        for layer in layers {
            let block = layer["block"]
                .as_str()
                .ok_or_else(|| resource("a flat layer has no block"))?;
            let height = layer["height"]
                .as_i64()
                .filter(|h| (0..=i64::from(Y_SIZE)).contains(h))
                .ok_or_else(|| {
                    resource(format!("flat layer {block}: height not in 0..={Y_SIZE}"))
                })?;
            total += height;
            parsed.push((id(block)?, height as i32));
        }
        if total > i64::from(Y_SIZE) {
            return Err(resource(format!(
                "flat layers are {total} blocks high, more than {Y_SIZE}"
            )));
        }
        // A present-but-malformed override list is a codec error, not silently
        // dropped entries (dropping one would let a structure set generate that
        // the settings meant to exclude, or exclude one meant to generate).
        let structure_overrides = match &settings["structure_overrides"] {
            Value::Null => None,
            Value::Array(sets) => Some(
                sets.iter()
                    .map(|set| {
                        set.as_str()
                            .ok_or_else(|| {
                                resource("flat structure_overrides entry is not a string")
                            })
                            .and_then(id)
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Value::String(set) => Some(vec![id(set)?]),
            _ => {
                return Err(resource(
                    "flat structure_overrides is neither a string nor a list",
                ))
            }
        };
        Ok(FlatSettings {
            layers: parsed,
            // `Biome.CODEC.lenientOptionalFieldOf("biome")`: absent, malformed or
            // invalid is Plains; a valid bare/empty-namespace spelling canonicalises.
            biome: settings["biome"]
                .as_str()
                .and_then(canonical_id)
                .unwrap_or_else(|| "minecraft:plains".to_owned()),
            structure_overrides,
            features: flag(settings, "features")?,
            lakes: flag(settings, "lakes")?,
        })
    }
    /// [`OverworldGenerator::flat`]'s pipeline.
    #[cfg(test)]
    pub(super) fn flat_pipeline(
        data: Arc<GeneratorData>,
        seed: i64,
        flat: &FlatSettings,
        structures: bool,
    ) -> Result<Pipeline<XoroshiroRandom>, GeneratorError> {
        let overworld = Value::from("minecraft:overworld");
        Self::flat_pipeline_of_type(data, seed, flat, structures, &overworld, None)
    }
    fn flat_pipeline_of_type(
        data: Arc<GeneratorData>,
        seed: i64,
        flat: &FlatSettings,
        structures: bool,
        level_type: &Value,
        sea_level: Option<i32>,
    ) -> Result<Pipeline<XoroshiroRandom>, GeneratorError> {
        let registry = data.registry;
        let (level_min_y, level_height) =
            overrides::LevelHeight::of_type(level_type, &data.dimension_types)
                .map_or((-64, 384), |h| (h.min_y, h.height));
        // The overworld's own noise settings give the level its sea level and the rest of
        // the generator its data; no noise is ever sampled.
        let mut settings_json: Value = serde_json::from_str(
            data.settings
                .get("minecraft:overworld")
                .ok_or_else(|| resource("missing noise settings minecraft:overworld"))?,
        )?;
        // Those settings' noise range is the Overworld's; a level of another dimension type
        // (a data pack's flat level stem) holds it within its own build range.
        if let Some((min_y, height)) = flat_noise_range(&settings_json, level_min_y, level_height)?
        {
            settings_json["noise"]["min_y"] = min_y.into();
            settings_json["noise"]["height"] = height.into();
        }
        // `Biome.CODEC.lenientOptionalFieldOf("biome")`: an unknown biome is Plains.
        // Canonicalise first, so a directly-built `FlatSettings` with a bare
        // `the_void` still hits the void check below instead of decorating.
        let biome_owned = canonical_id(&flat.biome)
            .filter(|biome| data.biome_id(biome).is_some())
            .unwrap_or_else(|| "minecraft:plains".to_owned());
        let biome = biome_owned.as_str();
        let generator = serde_json::json!({
            "type": "minecraft:noise",
            "settings": "minecraft:overworld",
            "biome_source": { "type": "minecraft:fixed", "biome": biome },
            "structure_overrides": flat.structure_overrides,
        });
        let mut pipeline = Pipeline::new(
            data.clone(),
            seed,
            XoroshiroRandom::new(seed),
            &generator,
            &settings_json,
            structures,
            Some((level_min_y, level_height)),
            None,
        )?;
        let mut states = Vec::new();
        let mut null = Vec::new();
        for (block, height) in &flat.layers {
            // A directly-built `FlatSettings` may spell layers bare or `:stone`;
            // resolve through the same canonical owner as the settings codec.
            let canonical = canonical_id(block);
            let id = canonical
                .as_deref()
                .and_then(|block| registry.default_state(block))
                .ok_or_else(|| resource(format!("missing block {block}")))?;
            // `adjustGenerationSettings`: a layer that is not opaque to MOTION_BLOCKING is
            // `null` in the layers `FlatLevelSource` reads.
            let hole = !HeightmapType::MotionBlocking.is_opaque(data.states.get(id));
            // `validateHeight`'s bound: settings from elsewhere never expand past it.
            let room = (Y_SIZE as usize).saturating_sub(states.len());
            for _ in 0..((*height).max(0) as usize).min(room) {
                states.push(id);
                null.push(hole);
            }
        }
        // `updateLayers`: `voidGen` when every layer is air (no layers at all, too).
        let air = registry.default_state("minecraft:air");
        let void_gen = states.iter().all(|&id| Some(id) == air);
        states.truncate(level_height.max(0) as usize);
        null.truncate(states.len());
        // `FlatLevelSource.getSeaLevel`; its minimum Y and depth are in `generation`.
        // Preserve an explicit mod sea level when supplied; otherwise use the flat default.
        pipeline.settings.sea_level = sea_level.unwrap_or(-63);
        let top_layers: Vec<(i32, BlockStateId)> = null
            .iter()
            .zip(&states)
            .enumerate()
            .filter(|(_, (hole, _))| **hole)
            .map(|(i, (_, &state))| (level_min_y + i as i32, state))
            .collect();
        pipeline.flat = Some(FlatLayers {
            min_y: level_min_y,
            states,
            null,
        });
        // `FlatLevelSource` decorates with `adjustGenerationSettings` of the biome.
        let adjust = super::super::generator_decoration::FlatDecoration::new(
            flat.features,
            flat.lakes,
            void_gen,
            biome == "minecraft:the_void",
        );
        pipeline.decoration = super::super::generator_decoration::Decoration::new_with(
            &data,
            &pipeline.source,
            Some(adjust),
        )?
        .map(|mut decoration| {
            decoration.set_top_layers(top_layers, level_min_y);
            Arc::new(decoration)
        });
        if let (Some(state), Some(only)) = (pipeline.structures.as_mut(), &flat.structure_overrides)
        {
            state.restrict_to(only);
        }
        // `ChunkGeneratorStructureState.createForFlat`: the stronghold rings use seed 0.
        if let Some(state) = pipeline.structures.as_mut() {
            state.ring_seed = Some(0);
        }
        Ok(pipeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_generator_preserves_explicit_sea_level_and_defaults_to_minus_63() {
        let mut fixture = super::super::tests::build_synthetic_reuse_data();
        let synthetic = fixture.data.settings["minecraft:synthetic_overworld"].clone();
        Arc::get_mut(&mut fixture.data)
            .expect("unique fixture data")
            .settings
            .insert("minecraft:overworld".into(), synthetic);
        let settings = FlatSettings {
            layers: vec![
                ("minecraft:bedrock".into(), 1),
                ("minecraft:stone".into(), 3),
            ],
            biome: "minecraft:plains".into(),
            structure_overrides: None,
            features: false,
            lakes: false,
        };
        let level_type = Value::from("minecraft:overworld");
        let with_explicit = OverworldGenerator::flat_of_type(
            fixture.data.clone(),
            0,
            &settings,
            false,
            &level_type,
            Some(42),
        )
        .expect("flat generator with explicit sea level");
        assert_eq!(with_explicit.sea_level(), 42);

        let with_default = OverworldGenerator::flat_of_type(
            fixture.data.clone(),
            0,
            &settings,
            false,
            &level_type,
            None,
        )
        .expect("flat generator with default sea level");
        assert_eq!(with_default.sea_level(), -63);
    }

    #[test]
    fn flat_settings_canonicalise_bedrock_spellings_and_refuse_malformed_fields() {
        let settings = OverworldGenerator::flat_settings_of(&serde_json::json!({
            "layers": [
                {"block": "bedrock", "height": 1},
                {"block": ":stone", "height": 2},
                {"block": "custom:glass", "height": 1},
            ],
            "biome": ":the_void",
            "structure_overrides": ["villages", ":mineshafts"],
            "features": true,
        }))
        .expect("valid flat settings");
        assert_eq!(
            settings.layers,
            vec![
                ("minecraft:bedrock".to_owned(), 1),
                ("minecraft:stone".to_owned(), 2),
                ("custom:glass".to_owned(), 1),
            ]
        );
        assert_eq!(settings.biome, "minecraft:the_void");
        assert_eq!(
            settings.structure_overrides,
            Some(vec![
                "minecraft:villages".to_owned(),
                "minecraft:mineshafts".to_owned(),
            ])
        );
        assert!(settings.features);
        assert!(!settings.lakes);

        // Malformed fields refuse instead of silently dropping/defaulting.
        for bad in [
            serde_json::json!({"layers": [{"block": "minecraft:", "height": 1}]}),
            serde_json::json!({"layers": [], "structure_overrides": [42]}),
            serde_json::json!({"layers": [], "structure_overrides": 42}),
            serde_json::json!({"layers": [], "features": "yes"}),
            serde_json::json!({"layers": [], "lakes": 1}),
        ] {
            assert!(
                OverworldGenerator::flat_settings_of(&bad).is_err(),
                "{bad}"
            );
        }
        // The lenient biome field still falls back to Plains.
        let lenient = OverworldGenerator::flat_settings_of(&serde_json::json!({
            "layers": [], "biome": 42,
        }))
        .expect("lenient biome");
        assert_eq!(lenient.biome, "minecraft:plains");
    }

    #[test]
    fn flat_noise_range_clamps_valid_and_refuses_unrepresentable() {
        let range = |min_y: serde_json::Value, height: serde_json::Value| {
            flat_noise_range(
                &serde_json::json!({"noise": {"min_y": min_y, "height": height}}),
                -64,
                384,
            )
            .map_err(|error| error.to_string())
        };
        // Inside the level: unchanged. Taller: held to the level.
        assert_eq!(range((-64).into(), 384.into()), Ok(Some((-64, 384))));
        assert_eq!(range((-128).into(), 512.into()), Ok(Some((-64, 384))));
        // Valid but wholly outside: the level range stands in.
        assert_eq!(range(1000.into(), 16.into()), Ok(Some((-64, 384))));
        assert_eq!(range((-128).into(), 16.into()), Ok(Some((-64, 384))));
        // Missing/non-integer: left for the settings decoder to name.
        assert_eq!(range(serde_json::Value::Null, 384.into()), Ok(None));
        assert_eq!(range((-64).into(), "384".into()), Ok(None));
        // Past 32 bits must refuse, never truncate onto a plausible
        // range (`2^32 - 64` used to wrap to `-64`).
        let beyond = "invalid generator resources: flat noise range beyond 32-bit heights";
        assert_eq!(range(((1i64 << 32) - 64).into(), 384.into()), Err(beyond.to_owned()));
        assert_eq!(range((-64).into(), ((1i64 << 32) + 384).into()), Err(beyond.to_owned()));
        // An end past i32::MAX and a negative height refuse too,
        // instead of wrapping in the clamp or standing in silently.
        assert_eq!(
            range((i64::from(i32::MAX) - 8).into(), 16.into()),
            Err(beyond.to_owned())
        );
        assert_eq!(range(0.into(), (-16).into()), Err(beyond.to_owned()));
    }
}
