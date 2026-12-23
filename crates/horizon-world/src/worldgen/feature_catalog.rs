//! Immutable feature resource snapshots. Requested roots resolve named feature
//! and placed-feature holders and tags into bounded executable inline trees.
//! This is not a complete datapack registry loader or live-reload implementation.
//!
//! Bedrock boundary: resource keys and references may arrive bare (`oak`) or
//! with an empty namespace (`:oak`); they resolve to `minecraft:oak` through
//! the one `identifier` owner, exactly as the stored keys were normalized.
//! Foreign namespaces are never guessed vanilla. Pack JSON authored on
//! Windows/Android may carry a UTF-8 BOM, stripped before parsing.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    density::identifier,
    feature_graph::{FeatureDefinition, PlacedFeatureDefinition},
    required,
    tags::TagDefinitions,
};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

pub struct FeatureCatalog {
    features: BTreeMap<String, Box<RawValue>>,
    placed: BTreeMap<String, Box<RawValue>>,
    tags: BTreeMap<String, Vec<String>>,
    empty_tags: BTreeSet<String>,
}
struct Expansion {
    remaining: usize,
    active: Vec<(bool, String)>,
    bytes: usize,
}
/// Node count alone does not bound memory: one large inline feature
/// referenced repeatedly expands into a copy per reference, so the
/// expanded tree is also byte-bounded. Vanilla trees are far smaller.
const MAX_EXPANDED_BYTES: usize = 16 << 20;
impl Expansion {
    fn visit(&mut self, depth: usize) -> Result<(), DecodeError> {
        if depth > 128 || self.remaining == 0 {
            return Err(DecodeError::Field("feature resource expansion limit"));
        }
        self.remaining -= 1;
        Ok(())
    }
    fn finish(&mut self, start: usize, result: String) -> Result<String, DecodeError> {
        // Children charge cumulatively while siblings coexist; replacing
        // their total with the parent length keeps ancestors from being
        // charged again for bytes they merely wrap.
        self.bytes = start.saturating_add(result.len());
        if self.bytes > MAX_EXPANDED_BYTES {
            return Err(DecodeError::Field("feature resource expansion size"));
        }
        Ok(result)
    }
}
fn resources(
    source: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Box<RawValue>>, DecodeError> {
    if source.len() > 8192 {
        return Err(DecodeError::Field("feature resource count"));
    }
    let mut result = BTreeMap::new();
    for (name, json) in source {
        if result
            .insert(
                identifier(name)?,
                serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?,
            )
            .is_some()
        {
            return Err(DecodeError::Field("duplicate feature resource"));
        }
    }
    Ok(result)
}
fn raw(json: String) -> Result<Box<RawValue>, DecodeError> {
    Ok(RawValue::from_string(json)?)
}
fn entries(value: &RawValue) -> Result<Vec<Box<RawValue>>, DecodeError> {
    let values: Vec<Box<RawValue>> = serde_json::from_str(value.get())?;
    if values.len() > 8192 {
        return Err(DecodeError::Field("feature resource list"));
    }
    Ok(values)
}
impl FeatureCatalog {
    /// Stores source JSON without validating unused feature algorithms. Resolving
    /// a root validates its entire reachable tree, including unselected children.
    pub fn from_resources(
        features: &BTreeMap<String, String>,
        placed: &BTreeMap<String, String>,
        tags: &TagDefinitions,
    ) -> Result<Self, DecodeError> {
        let features = resources(features)?;
        let placed = resources(placed)?;
        let built = tags
            .build(|name, _| placed.contains_key(name).then(|| name.to_owned()))
            .map_err(|e| DecodeError::Registry(e.to_string()))?;
        Ok(Self {
            features,
            placed,
            empty_tags: built
                .tags
                .iter()
                .filter_map(|(name, values)| values.is_empty().then_some(name.clone()))
                .collect(),
            tags: built.tags,
        })
    }
    pub(super) fn feature_names(&self) -> impl Iterator<Item = &str> {
        self.features.keys().map(String::as_str)
    }
    pub(super) fn placed_names(&self) -> impl Iterator<Item = &str> {
        self.placed.keys().map(String::as_str)
    }
    pub(super) fn placed_in_tag(&self, name: &str, tag: &str) -> bool {
        let (Ok(name), Some(members)) = (identifier(name), self.placed_tag_members(tag)) else {
            return false;
        };
        members.iter().any(|member| member == &name)
    }
    pub(super) fn placed_tag_members(&self, tag: &str) -> Option<&[String]> {
        // Stored tag keys are normalized; a bare, `:name`, or `#name`
        // spelling from the Bedrock side must reach the same entry.
        let tag = identifier(tag.strip_prefix('#').unwrap_or(tag)).ok()?;
        self.tags.get(&tag).map(Vec::as_slice)
    }
    pub fn feature(&self, json: &str) -> Result<FeatureDefinition, DecodeError> {
        self.feature_with_optional_blocks(json, None)
    }
    pub fn feature_with_blocks(
        &self,
        json: &str,
        blocks: &FeatureBlockBindings<'_>,
    ) -> Result<FeatureDefinition, DecodeError> {
        self.feature_with_optional_blocks(json, Some(blocks))
    }
    fn feature_with_optional_blocks(
        &self,
        json: &str,
        blocks: Option<&FeatureBlockBindings<'_>>,
    ) -> Result<FeatureDefinition, DecodeError> {
        let value: Box<RawValue> =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        let expanded = self.expand_feature(
            &value,
            0,
            &mut Expansion {
                remaining: 65536,
                active: vec![],
                bytes: 0,
            },
        )?;
        FeatureDefinition::from_catalog_json(&expanded, &self.empty_tags, blocks)
    }
    pub fn placed_feature(&self, json: &str) -> Result<PlacedFeatureDefinition, DecodeError> {
        self.placed_with_optional_blocks(json, None)
    }
    pub fn placed_feature_with_blocks(
        &self,
        json: &str,
        blocks: &FeatureBlockBindings<'_>,
    ) -> Result<PlacedFeatureDefinition, DecodeError> {
        self.placed_with_optional_blocks(json, Some(blocks))
    }
    fn placed_with_optional_blocks(
        &self,
        json: &str,
        blocks: Option<&FeatureBlockBindings<'_>>,
    ) -> Result<PlacedFeatureDefinition, DecodeError> {
        let value: Box<RawValue> =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        let expanded = self.expand_placed(
            &value,
            0,
            &mut Expansion {
                remaining: 65536,
                active: vec![],
                bytes: 0,
            },
        )?;
        PlacedFeatureDefinition::from_catalog_json(&expanded, &self.empty_tags, blocks)
    }
    fn named(
        &self,
        name: &str,
        placed: bool,
        depth: usize,
        work: &mut Expansion,
    ) -> Result<String, DecodeError> {
        let name = identifier(name)?;
        let key = (placed, name.clone());
        if work.active.contains(&key) {
            return Err(DecodeError::Registry(format!(
                "cyclic feature reference {name}"
            )));
        }
        let value = if placed { &self.placed } else { &self.features }
            .get(&name)
            .ok_or_else(|| DecodeError::Registry(format!("unknown feature reference {name}")))?;
        work.active.push(key);
        let result = if placed {
            self.expand_placed(value, depth + 1, work)
        } else {
            self.expand_feature(value, depth + 1, work)
        };
        work.active.pop();
        result
    }
    fn expand_placed(
        &self,
        value: &RawValue,
        depth: usize,
        work: &mut Expansion,
    ) -> Result<String, DecodeError> {
        work.visit(depth)?;
        if let Ok(name) = serde_json::from_str::<String>(value.get()) {
            return self.named(&name, true, depth, work);
        }
        let start = work.bytes;
        let mut object: Object = serde_json::from_str(value.get())?;
        let feature = self.expand_feature(required(&object, "feature")?, depth + 1, work)?;
        object.insert("feature".into(), raw(feature)?);
        work.finish(start, serde_json::to_string(&object)?)
    }
    fn expand_set(
        &self,
        value: &RawValue,
        depth: usize,
        work: &mut Expansion,
    ) -> Result<String, DecodeError> {
        let start = work.bytes;
        let values = if let Ok(name) = serde_json::from_str::<String>(value.get()) {
            if let Some(tag) = name.strip_prefix('#') {
                let tag = identifier(tag)?;
                let names = self.tags.get(&tag).ok_or_else(|| {
                    DecodeError::Registry(format!("unknown placed-feature tag {tag}"))
                })?;
                // Native nonEmptyHolderSet validates direct lists, but permits
                // a named tag whose bound contents are empty.
                if names.is_empty() {
                    return work.finish(start, serde_json::to_string(&format!("#{tag}"))?);
                }
                if names.len() > super::state_provider::MAX_TAG_BLOCKS {
                    return Err(DecodeError::Field("placed-feature tag size"));
                }
                names
                    .iter()
                    .map(|name| raw(serde_json::to_string(name)?))
                    .collect::<Result<Vec<_>, DecodeError>>()?
            } else {
                vec![value.to_owned()]
            }
        } else if value.get().trim_start().starts_with('[') {
            entries(value)?
        } else {
            vec![value.to_owned()]
        };
        let expanded = values
            .iter()
            .map(|v| raw(self.expand_placed(v, depth + 1, work)?))
            .collect::<Result<Vec<_>, _>>()?;
        work.finish(start, serde_json::to_string(&expanded)?)
    }
    fn expand_feature(
        &self,
        value: &RawValue,
        depth: usize,
        work: &mut Expansion,
    ) -> Result<String, DecodeError> {
        work.visit(depth)?;
        if let Ok(name) = serde_json::from_str::<String>(value.get()) {
            return self.named(&name, false, depth, work);
        }
        let start = work.bytes;
        let mut object: Object = serde_json::from_str(value.get())?;
        let kind = identifier(&serde_json::from_str::<String>(
            required(&object, "type")?.get(),
        )?)?;
        match kind.as_str() {
            "minecraft:single_block_pillar" => {
                if let Some(value) = super::optional(&object, "cap_feature") {
                    let expanded = self.expand_placed(value, depth + 1, work)?;
                    object.insert("cap_feature".into(), raw(expanded)?);
                }
            }
            "minecraft:vegetation_patch" | "minecraft:waterlogged_vegetation_patch" => {
                let expanded =
                    self.expand_placed(required(&object, "vegetation_feature")?, depth + 1, work)?;
                object.insert("vegetation_feature".into(), raw(expanded)?);
            }
            "minecraft:coral_tree" | "minecraft:coral_claw" | "minecraft:root_system" => {
                let expanded =
                    self.expand_placed(required(&object, "feature")?, depth + 1, work)?;
                object.insert("feature".into(), raw(expanded)?);
            }
            "minecraft:tree" => {
                // PaleMossDecorator places the registry's pale_moss_patch by key.
                let pale_moss = super::optional(&object, "decorators")
                    .map(|raw| serde_json::from_str::<Vec<Object>>(raw.get()))
                    .transpose()?
                    .unwrap_or_default()
                    .iter()
                    .any(|d| {
                        d.get("type").is_some_and(|t| {
                            serde_json::from_str::<String>(t.get())
                                .ok()
                                .and_then(|t| identifier(&t).ok())
                                .as_deref()
                                == Some("minecraft:pale_moss")
                        })
                    });
                const PATCH: &str = "minecraft:pale_moss_patch";
                if pale_moss && self.features.contains_key(PATCH) {
                    let expanded = self.named(PATCH, false, depth, work)?;
                    object.insert(super::tree::GROUND_FEATURE_KEY.into(), raw(expanded)?);
                }
            }
            "minecraft:sequence" | "minecraft:overlay" | "minecraft:simple_random_selector" => {
                let expanded = self.expand_set(required(&object, "features")?, depth + 1, work)?;
                object.insert("features".into(), raw(expanded)?);
            }
            "minecraft:random_boolean_selector" => {
                for name in ["feature_true", "feature_false"] {
                    let expanded = self.expand_placed(required(&object, name)?, depth + 1, work)?;
                    object.insert(name.into(), raw(expanded)?);
                }
            }
            "minecraft:random_selector" | "minecraft:weighted_random_selector" => {
                let key = if kind == "minecraft:random_selector" {
                    "feature"
                } else {
                    "data"
                };
                let values = entries(required(&object, "features")?)?;
                let mut expanded = Vec::with_capacity(values.len());
                for value in values {
                    let mut entry: Object = serde_json::from_str(value.get())?;
                    let child = self.expand_placed(required(&entry, key)?, depth + 1, work)?;
                    entry.insert(key.into(), raw(child)?);
                    expanded.push(entry);
                }
                object.insert("features".into(), raw(serde_json::to_string(&expanded)?)?);
                if kind == "minecraft:random_selector" {
                    let child =
                        self.expand_placed(required(&object, "default")?, depth + 1, work)?;
                    object.insert("default".into(), raw(child)?);
                }
            }
            _ => {}
        }
        work.finish(start, serde_json::to_string(&object)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> FeatureCatalog {
        let features = BTreeMap::from([(
            "oak".to_owned(),
            "\u{feff}{\"type\":\"minecraft:no_op\"}".to_owned(),
        )]);
        let placed = BTreeMap::from([(
            "oak_placed".to_owned(),
            "{\"feature\":\"oak\",\"placement\":[]}".to_owned(),
        )]);
        let mut tags = TagDefinitions::default();
        tags.apply_json(
            "trees",
            "test",
            "{\"values\":[\"minecraft:oak_placed\"]}",
        )
        .unwrap();
        FeatureCatalog::from_resources(&features, &placed, &tags).unwrap()
    }

    #[test]
    fn bare_bedrock_spellings_reach_normalized_entries() {
        let catalog = catalog();
        assert!(catalog.placed_in_tag("oak_placed", "trees"));
        assert!(catalog.placed_in_tag(":oak_placed", "#minecraft:trees"));
        assert!(!catalog.placed_in_tag("custom:oak_placed", "trees"));
        assert_eq!(
            catalog.placed_tag_members("#trees").map(<[String]>::len),
            Some(1)
        );
        assert!(catalog.placed_tag_members("custom:trees").is_none());
    }

    #[test]
    fn repeated_large_feature_expansion_is_byte_bounded() {
        let pad = "x".repeat(1 << 20);
        let features = BTreeMap::from([(
            "big".to_owned(),
            format!("{{\"type\":\"minecraft:no_op\",\"pad\":\"{pad}\"}}"),
        )]);
        let placed = BTreeMap::from([(
            "big_placed".to_owned(),
            "{\"feature\":\"big\",\"placement\":[]}".to_owned(),
        )]);
        let catalog =
            FeatureCatalog::from_resources(&features, &placed, &TagDefinitions::default())
                .unwrap();
        let sequence = |count: usize| {
            format!(
                "{{\"type\":\"minecraft:sequence\",\"features\":[{}]}}",
                vec!["\"big_placed\""; count].join(",")
            )
        };
        assert!(catalog.feature(&sequence(4)).is_ok());
        assert!(matches!(
            catalog.feature(&sequence(32)),
            Err(DecodeError::Field("feature resource expansion size"))
        ));
    }

    #[test]
    fn bom_resource_and_root_json_resolve() {
        let catalog = catalog();
        assert!(catalog.feature("\u{feff}\"oak\"").is_ok());
        assert!(catalog.placed_feature("\"oak_placed\"").is_ok());
    }
}
