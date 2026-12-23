//! Registry-bound biome-source definitions. Inline full biome objects are separate.
use crate::worldgen::{
    DecodeError, Object, RawValue,
    climate::{ParameterPoint, decode_parameter_point, quantize, unquantize},
    density::identifier,
    int_range,
    mod_biome_sources::{LevelBiomeSource, mod_biome_mapper_types, mod_biome_sources},
    optional, required,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const MAX_MAPPER_CONFIG_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BiomeSet {
    Direct(Vec<String>),
    Tag { name: String, members: Vec<String> },
}
impl BiomeSet {
    pub fn members(&self) -> &[String] {
        match self {
            Self::Direct(values) => values,
            Self::Tag { members, .. } => members,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BiomeSourceDefinition {
    Fixed(String),
    Checkerboard {
        biomes: BiomeSet,
        scale: i32,
    },
    End,
    MultiNoise(Vec<(ParameterPoint, String)>),
    Preset {
        name: String,
        inline: bool,
    },
    /// A biome source a mod registered, by its id (`modid:chaos`).
    Registered(String),
    /// A native mapper over the base source named by a saved level stem.
    Mapped(Box<MappedBiomeSource>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedBiomeSource {
    pub(super) id: String,
    pub(super) base: BiomeSourceDefinition,
    pub(super) config: String,
    pub(super) known_biomes: Arc<BTreeSet<String>>,
}
impl MappedBiomeSource {
    /// Transform the nested base definition, preserving the
    /// mapper id, its config document and the known-biome set
    /// exactly. The fields stay private so a caller cannot
    /// forge or rebind a mapper, but a boundary that renames
    /// biomes (e.g. canonicalising alias spellings the codec
    /// accepted) can still reach the names nested under a
    /// mapper structurally, instead of rewriting encoded JSON.
    /// The transform must keep the base a non-mapper source,
    /// as decode enforces; `encode` re-decodes its output, so
    /// a base that broke that rule is refused there.
    pub fn map_base(
        self,
        transform: impl FnOnce(BiomeSourceDefinition) -> BiomeSourceDefinition,
    ) -> Self {
        Self {
            base: transform(self.base),
            ..self
        }
    }
}
#[derive(Clone, Debug)]
pub struct BiomeSourceCatalog {
    biomes: Arc<BTreeSet<String>>,
    tags: BTreeMap<String, Vec<String>>,
    presets: BTreeSet<String>,
}
impl BiomeSourceCatalog {
    pub fn new(
        biomes: &BTreeSet<String>,
        tags: &BTreeMap<String, Vec<String>>,
        presets: &BTreeSet<String>,
    ) -> Result<Self, DecodeError> {
        let biomes = biomes
            .iter()
            .map(|v| identifier(v))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let presets = presets
            .iter()
            .map(|v| identifier(v))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let mut resolved = BTreeMap::new();
        for (name, members) in tags {
            let members = members
                .iter()
                .map(|v| identifier(v))
                .collect::<Result<Vec<_>, _>>()?;
            if members.iter().any(|v| !biomes.contains(v)) {
                return Err(DecodeError::Field("unknown biome tag member"));
            }
            if resolved.insert(identifier(name)?, members).is_some() {
                return Err(DecodeError::Field("duplicate biome tag"));
            }
        }
        Ok(Self {
            biomes: Arc::new(biomes),
            tags: resolved,
            presets,
        })
    }
    fn biome(&self, raw: &RawValue) -> Result<String, DecodeError> {
        let name = identifier(&serde_json::from_str::<String>(raw.get())?)?;
        if !self.biomes.contains(&name) {
            return Err(DecodeError::Field("unknown biome"));
        }
        Ok(name)
    }
    fn set(&self, raw: &RawValue) -> Result<BiomeSet, DecodeError> {
        // NeoForge's set objects resolve through the shared decoder, in set order;
        // a plain list keeps its own order (checkerboard reads it).
        if raw.get().starts_with('{') {
            let set: serde_json::Value = serde_json::from_str(raw.get())?;
            return crate::holder_set::resolve(&set, self)
                .map(|ids| BiomeSet::Direct(ids.into_iter().collect()))
                .map_err(DecodeError::Registry);
        }
        if raw.get().starts_with('"') {
            let name: String = serde_json::from_str(raw.get())?;
            if let Some(name) = name.strip_prefix('#') {
                let name = identifier(name)?;
                let members = self
                    .tags
                    .get(&name)
                    .ok_or(DecodeError::Field("unknown biome tag"))?
                    .clone();
                return Ok(BiomeSet::Tag { name, members });
            }
            return Ok(BiomeSet::Direct(vec![self.biome(raw)?]));
        }
        let values: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
        Ok(BiomeSet::Direct(
            values
                .iter()
                .map(|v| self.biome(v))
                .collect::<Result<_, _>>()?,
        ))
    }
    fn inline(&self, raw: &RawValue) -> Result<BiomeSourceDefinition, DecodeError> {
        let entries: Vec<Object> = serde_json::from_str(raw.get())?;
        if entries.is_empty() {
            return Err(DecodeError::Field("multi-noise entry count"));
        }
        let mut result = Vec::with_capacity(entries.len());
        for entry in entries {
            result.push((
                decode_parameter_point(required(&entry, "parameters")?.get())?,
                self.biome(required(&entry, "biome")?)?,
            ));
        }
        Ok(BiomeSourceDefinition::MultiNoise(result))
    }
    pub fn decode(&self, json: &str) -> Result<BiomeSourceDefinition, DecodeError> {
        self.decode_source(json, true)
    }
    fn decode_source(
        &self,
        json: &str,
        allow_mapper: bool,
    ) -> Result<BiomeSourceDefinition, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let kind = identifier(&serde_json::from_str::<String>(
            required(&object, "type")?.get(),
        )?)?;
        Ok(match kind.as_str() {
            "minecraft:fixed" => {
                BiomeSourceDefinition::Fixed(self.biome(required(&object, "biome")?)?)
            }
            "minecraft:checkerboard" => BiomeSourceDefinition::Checkerboard {
                biomes: self.set(required(&object, "biomes")?)?,
                scale: optional(&object, "scale")
                    .map_or(Ok(2), |v| int_range(v, "biome scale", 0, 62))?,
            },
            "minecraft:the_end" => {
                for name in [
                    "the_end",
                    "end_highlands",
                    "end_midlands",
                    "small_end_islands",
                    "end_barrens",
                ] {
                    if !self.biomes.contains(&format!("minecraft:{name}")) {
                        return Err(DecodeError::Field("missing End biome"));
                    }
                }
                BiomeSourceDefinition::End
            }
            "minecraft:multi_noise" => {
                // mapEither prefers a successful inline list, then tries preset.
                if let Some(raw) = optional(&object, "biomes")
                    && let Ok(value) = self.inline(raw)
                {
                    return Ok(value);
                }
                let raw = required(&object, "preset")?;
                if raw.get().starts_with('"') {
                    let name = identifier(&serde_json::from_str::<String>(raw.get())?)?;
                    if !self.presets.contains(&name) {
                        return Err(DecodeError::Field("unknown biome preset holder"));
                    }
                    BiomeSourceDefinition::Preset {
                        name,
                        inline: false,
                    }
                } else {
                    let preset: Object = serde_json::from_str(raw.get())?;
                    let name = identifier(&serde_json::from_str::<String>(
                        required(&preset, "preset")?.get(),
                    )?)?;
                    if !matches!(name.as_str(), "minecraft:overworld" | "minecraft:nether") {
                        return Err(DecodeError::Field("unknown built-in biome preset"));
                    }
                    BiomeSourceDefinition::Preset { name, inline: true }
                }
            }
            _ if mod_biome_mapper_types().contains_key(&kind) => {
                if !allow_mapper {
                    return Err(DecodeError::Field("nested biome mapper"));
                }
                let config = required(&object, "config")?.get();
                if config.len() > MAX_MAPPER_CONFIG_BYTES || !config.starts_with('{') {
                    return Err(DecodeError::Field("biome mapper config"));
                }
                let base = self.decode_source(required(&object, "base")?.get(), false)?;
                BiomeSourceDefinition::Mapped(Box::new(MappedBiomeSource {
                    id: kind,
                    base,
                    config: config.to_owned(),
                    known_biomes: Arc::clone(&self.biomes),
                }))
            }
            _ => {
                // A mod's source: its possible biomes must be the world's.
                LevelBiomeSource::resolve(&kind, mod_biome_sources(), 0, |name| {
                    self.biomes.contains(name).then_some(())
                })
                .ok_or_else(|| DecodeError::Registry(format!("unknown biome source {kind}")))?
                .map_err(DecodeError::Registry)?;
                BiomeSourceDefinition::Registered(kind)
            }
        })
    }
    /// Encode definitions in the vanilla canonical shape; decoding the result
    /// validates registry references and bounds before publishing JSON.
    /// Encoding never silently changes the definition's arm, drops a tag
    /// set's resolved members, or rebinds a mapper to another catalog:
    /// a registered id naming a built-in (or mapper) type, a tag whose
    /// members differ from this catalog's membership, and a mapper decoded
    /// against a different known-biome set all refuse instead.
    pub fn encode(&self, definition: &BiomeSourceDefinition) -> Result<String, DecodeError> {
        let json = self.encode_unchecked(definition)?;
        self.decode(&json)?;
        Ok(json)
    }
    fn encode_unchecked(
        &self,
        definition: &BiomeSourceDefinition,
    ) -> Result<String, DecodeError> {
        let (kind, fields) = match definition {
            BiomeSourceDefinition::Fixed(name) => ("fixed", format!(",\"biome\":{}", quoted(name))),
            BiomeSourceDefinition::End => ("the_end", String::new()),
            BiomeSourceDefinition::Checkerboard { biomes, scale } => {
                let values = match biomes {
                    BiomeSet::Tag { name, members } => {
                        // The document carries only `#name`; the
                        // resolved members are this catalog's to
                        // supply on re-decode. Refuse a snapshot
                        // that differs (order and repeats are
                        // checkerboard slots) rather than publish
                        // a different board under the same tag.
                        let registered = self
                            .tags
                            .get(&identifier(name)?)
                            .ok_or(DecodeError::Field("unknown biome tag"))?;
                        let members = members
                            .iter()
                            .map(|member| identifier(member))
                            .collect::<Result<Vec<_>, _>>()?;
                        if members != *registered {
                            return Err(DecodeError::Field("biome tag members"));
                        }
                        quoted(&format!("#{name}"))
                    }
                    BiomeSet::Direct(values) if values.len() == 1 => quoted(&values[0]),
                    BiomeSet::Direct(values) => serde_json::to_string(values)?,
                };
                (
                    "checkerboard",
                    format!(
                        ",\"biomes\":{values}{}",
                        if *scale == 2 {
                            String::new()
                        } else {
                            format!(",\"scale\":{scale}")
                        }
                    ),
                )
            }
            BiomeSourceDefinition::MultiNoise(entries) => {
                let values = entries
                    .iter()
                    .map(|(point, name)| {
                        format!(
                            "{{\"parameters\":{},\"biome\":{}}}",
                            point_json(point),
                            quoted(name)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                ("multi_noise", format!(",\"biomes\":[{values}]"))
            }
            BiomeSourceDefinition::Preset { name, inline } => {
                let value = if *inline {
                    format!("{{\"preset\":{}}}", quoted(name))
                } else {
                    quoted(name)
                };
                ("multi_noise", format!(",\"preset\":{value}"))
            }
            BiomeSourceDefinition::Registered(id) => {
                // Decode dispatches built-in and mapper type ids
                // before registered sources, so no document can
                // name a registered source by one: `the_end`
                // would re-decode as the End arm, the rest as
                // missing-field errors. Refuse as the unknown
                // registered source resolve reports.
                let canonical = identifier(id)?;
                if matches!(
                    canonical.as_str(),
                    "minecraft:fixed"
                        | "minecraft:checkerboard"
                        | "minecraft:the_end"
                        | "minecraft:multi_noise"
                ) || mod_biome_mapper_types().contains_key(&canonical)
                {
                    return Err(DecodeError::Registry(format!(
                        "unknown biome source {canonical}"
                    )));
                }
                return Ok(format!("{{\"type\":{}}}", quoted(id)));
            }
            BiomeSourceDefinition::Mapped(source) => {
                // The mapper was bound to the catalog it decoded
                // against; encoding through another catalog would
                // silently rebind its known-biome set on
                // re-decode. The id must still name an installed
                // mapper type, or decode would dispatch the
                // document to another arm and drop base/config.
                if source.known_biomes != self.biomes {
                    return Err(DecodeError::Field("biome mapper catalog"));
                }
                let canonical = identifier(&source.id)?;
                if !mod_biome_mapper_types().contains_key(&canonical) {
                    return Err(DecodeError::Registry(format!(
                        "unknown biome mapper {canonical}"
                    )));
                }
                let base = self.encode_unchecked(&source.base)?;
                return Ok(format!(
                    "{{\"type\":{},\"base\":{base},\"config\":{}}}",
                    quoted(&source.id),
                    source.config
                ));
            }
        };
        Ok(format!("{{\"type\":\"minecraft:{kind}\"{fields}}}"))
    }
}
fn quoted(value: &str) -> String {
    serde_json::to_string(value).expect("string serializes")
}
/// One quantized coordinate as a JSON number that re-decodes to
/// exactly itself. The plain `unquantize` float does not: Horizon's
/// truncating quantize reads 2286 of the 40001 in-bound values back
/// one unit toward zero (e.g. -16383 -> -1.6383 -> -16382, offset
/// 7 -> 0.0007 -> 6), so an encode/decode round trip silently moved
/// those parameter points and the biome boundaries they select.
/// Values that survive keep their exact decimal; the rest are
/// written at their quantization cell's midpoint
/// (`(2q + sign q) / 20000`), half a unit past the truncation edge,
/// which quantizes back to `q` for every in-bound value. Bounds are
/// untouched: the codec's [-2, 2] / [0, 1] endpoints are exact
/// decimals, and out-of-bound values still fail re-decode in
/// `encode` instead of being clamped here.
fn quantized_json(value: i64) -> String {
    let exact = quantize(unquantize(value)) == value;
    // (numerator, denominator) as an exact decimal: value/10000, or
    // the cell midpoint (2*value + sign)/20000.
    let (numerator, denominator): (i128, i128) = if exact {
        (i128::from(value), 10_000)
    } else {
        (2 * i128::from(value) + i128::from(value.signum()), 20_000)
    };
    let sign = if numerator < 0 { "-" } else { "" };
    let magnitude = numerator.unsigned_abs();
    let denominator = denominator as u128;
    let whole = magnitude / denominator;
    // Exact decimals carry at most 4 fractional digits, midpoints 5.
    let digits = if denominator == 10_000 { 4 } else { 5 };
    let mut fraction = format!(
        "{:0width$}",
        magnitude % denominator * 10u128.pow(digits) / denominator,
        width = digits as usize
    );
    while fraction.len() > 1 && fraction.ends_with('0') {
        fraction.pop();
    }
    format!("{sign}{whole}.{fraction}")
}
fn point_json(point: &ParameterPoint) -> String {
    let names = [
        "temperature",
        "humidity",
        "continentalness",
        "erosion",
        "depth",
        "weirdness",
    ];
    let mut fields = Vec::with_capacity(7);
    for (name, p) in names.into_iter().zip(point.coordinates) {
        let min = quantized_json(p.min);
        let max = quantized_json(p.max);
        let value = if min == max {
            min
        } else {
            format!("[{min},{max}]")
        };
        fields.push(format!("{}:{value}", quoted(name)));
    }
    fields.push(format!("\"offset\":{}", quantized_json(point.offset)));
    format!("{{{}}}", fields.join(","))
}

impl crate::holder_set::HolderLookup for BiomeSourceCatalog {
    type Id = String;
    fn what(&self) -> &str {
        "biome"
    }
    fn entry(&self, id: &str) -> Result<Vec<String>, String> {
        let id = identifier(id).map_err(|e| e.to_string())?;
        if self.biomes.contains(&id) {
            Ok(vec![id])
        } else {
            Err(format!("unknown biome {id}"))
        }
    }
    fn tag(&self, tag: &str) -> Result<Vec<String>, String> {
        let tag = identifier(tag).map_err(|e| e.to_string())?;
        self.tags
            .get(&tag)
            .cloned()
            .ok_or_else(|| format!("unknown biome tag #{tag}"))
    }
    fn all(&self) -> Result<Vec<String>, String> {
        Ok(self.biomes.iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    fn catalog() -> BiomeSourceCatalog {
        BiomeSourceCatalog::new(
            &BTreeSet::from([
                "minecraft:desert".to_owned(),
                "minecraft:ocean".to_owned(),
                "minecraft:plains".to_owned(),
            ]),
            &BTreeMap::from([(
                "minecraft:is_dry".to_owned(),
                vec![
                    "minecraft:desert".to_owned(),
                    "minecraft:plains".to_owned(),
                ],
            )]),
            &BTreeSet::new(),
        )
        .unwrap()
    }

    #[test]
    fn encode_tag_set_must_match_catalog_membership() {
        let catalog = catalog();
        let exact = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:is_dry".to_owned(),
                members: vec![
                    "minecraft:desert".to_owned(),
                    "minecraft:plains".to_owned(),
                ],
            },
            scale: 2,
        };
        let encoded = catalog.encode(&exact).unwrap();
        assert_eq!(catalog.decode(&encoded).unwrap(), exact);
        // Order, repeats and subsets are different boards:
        // the `#name` document alone would silently replace
        // each with the catalog membership on re-decode.
        for members in [
            vec![
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ],
            vec![
                "minecraft:desert".to_owned(),
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
            ],
            vec!["minecraft:desert".to_owned()],
            Vec::new(),
        ] {
            let stale = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_dry".to_owned(),
                    members,
                },
                scale: 2,
            };
            assert!(matches!(
                catalog.encode(&stale),
                Err(DecodeError::Field("biome tag members"))
            ));
        }
        let unknown = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:is_ocean".to_owned(),
                members: vec!["minecraft:ocean".to_owned()],
            },
            scale: 2,
        };
        assert!(matches!(
            catalog.encode(&unknown),
            Err(DecodeError::Field("unknown biome tag"))
        ));
    }

    #[test]
    fn encode_registered_builtin_id_refuses_instead_of_changing_arm() {
        let catalog = catalog();
        for id in [
            "fixed",
            "minecraft:checkerboard",
            ":the_end",
            "minecraft:multi_noise",
        ] {
            assert!(
                matches!(
                    catalog.encode(&BiomeSourceDefinition::Registered(id.to_owned())),
                    Err(DecodeError::Registry(message))
                        if message.starts_with("unknown biome source minecraft:")
                ),
                "id {id}"
            );
        }
    }

    #[test]
    fn encode_mapped_refuses_catalog_rebind_and_non_mapper_id() {
        let catalog = catalog();
        let mapped = |known_biomes: BTreeSet<String>| {
            BiomeSourceDefinition::Mapped(Box::new(MappedBiomeSource {
                id: "minecraft:the_end".to_owned(),
                base: BiomeSourceDefinition::Fixed("minecraft:plains".to_owned()),
                config: "{}".to_owned(),
                known_biomes: Arc::new(known_biomes),
            }))
        };
        // Decoded against another catalog: encoding here
        // would rebind the mapper's known-biome set.
        assert!(matches!(
            catalog.encode(&mapped(BTreeSet::from([
                "minecraft:plains".to_owned()
            ]))),
            Err(DecodeError::Field("biome mapper catalog"))
        ));
        // Same catalog, but the id names no installed mapper:
        // the document would dispatch to the End arm and drop
        // base/config instead of refusing.
        assert!(matches!(
            catalog.encode(&mapped(BTreeSet::from([
                "minecraft:desert".to_owned(),
                "minecraft:ocean".to_owned(),
                "minecraft:plains".to_owned(),
            ]))),
            Err(DecodeError::Registry(message))
                if message == "unknown biome mapper minecraft:the_end"
        ));
    }

    #[test]
    fn multi_noise_encode_round_trips_every_quantized_coordinate() {
        use crate::worldgen::climate::{Parameter, decode_parameter};
        // Every in-bound quantized value re-decodes to itself,
        // including the ones plain unquantize lost a unit on
        // (-16383, offset 7); a shifted point would move the
        // biome boundary it selects after a reload.
        for value in -20_000..=20_000 {
            assert_eq!(
                decode_parameter(&quantized_json(value)).unwrap(),
                Parameter::new(value, value),
                "quantized {value} encoded {}",
                quantized_json(value)
            );
        }
        // End to end: a point built from broken values survives
        // encode -> decode unchanged, offset included.
        let catalog = catalog();
        let point = ParameterPoint {
            coordinates: [
                Parameter::new(-16_383, -16_376),
                Parameter::new(7, 14),
                Parameter::new(-20_000, 20_000),
                Parameter::new(0, 0),
                Parameter::new(-4_500, -1_500),
                Parameter::new(2_500, 2_500),
            ],
            offset: 7,
        };
        let definition = BiomeSourceDefinition::MultiNoise(vec![
            (point, "minecraft:plains".to_owned()),
            (point, "minecraft:desert".to_owned()),
        ]);
        let encoded = catalog.encode(&definition).unwrap();
        assert_eq!(catalog.decode(&encoded).unwrap(), definition, "{encoded}");
        // Reload is stable: re-encoding gives the same document.
        assert_eq!(
            catalog.encode(&catalog.decode(&encoded).unwrap()).unwrap(),
            encoded
        );
    }

    /// The Bedrock-boundary alias flush, at the layer that can
    /// construct a `Mapped` source: `map_base` reaches the
    /// biome names nested under the mapper (here both Bedrock
    /// aliases in a checkerboard base) while the mapper id,
    /// config and known-biome set pass through untouched.
    /// The live48 lane supplies its real canonicalisation as
    /// the transform; this pins the structural reach it
    /// recurses through, with no JSON rewriting involved.
    #[test]
    fn map_base_flushes_nested_aliases_preserving_mapper() {
        let known = Arc::new(BTreeSet::from([
            "minecraft:hell".to_owned(),
            "minecraft:nether_wastes".to_owned(),
            "minecraft:soul_sand_valley".to_owned(),
            "minecraft:soulsand_valley".to_owned(),
        ]));
        let mapped = MappedBiomeSource {
            id: "modid:mapper".to_owned(),
            base: BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:hell".to_owned(),
                    "minecraft:soulsand_valley".to_owned(),
                ]),
                scale: 0,
            },
            config: r#"{"keep":true}"#.to_owned(),
            known_biomes: Arc::clone(&known),
        };
        let flushed = mapped.map_base(|base| match base {
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(names),
                scale,
            } => BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(
                    names
                        .iter()
                        .map(|name| match name.as_str() {
                            "minecraft:hell" => {
                                "minecraft:nether_wastes".to_owned()
                            }
                            "minecraft:soulsand_valley" => {
                                "minecraft:soul_sand_valley".to_owned()
                            }
                            other => other.to_owned(),
                        })
                        .collect(),
                ),
                scale,
            },
            other => other,
        });
        assert_eq!(
            flushed,
            MappedBiomeSource {
                id: "modid:mapper".to_owned(),
                base: BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:nether_wastes".to_owned(),
                        "minecraft:soul_sand_valley".to_owned(),
                    ]),
                    scale: 0,
                },
                config: r#"{"keep":true}"#.to_owned(),
                known_biomes: Arc::clone(&known),
            }
        );
        assert!(Arc::ptr_eq(&flushed.known_biomes, &known));
    }
}
