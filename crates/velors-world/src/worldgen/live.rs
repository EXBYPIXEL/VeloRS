//! Configured and placed features for a live level: what vanilla block
//! behaviour reaches through `Feature.place(level, generator, random, pos)`
//! on a `ServerLevel` (sapling and fungus growth, bone meal on grass, nylium,
//! moss, huge mushrooms). Definitions are decoded lazily by name from the same
//! worldgen bundle as decoration and cached.
use super::{
    biome::BiomeId,
    biome_predicate::BiomePredicateBindings,
    block_feature::FeatureBlockBindings,
    feature::{FeatureBlocks, FeatureWorld},
    feature_catalog::FeatureCatalog,
    feature_graph::{FeatureDefinition, PlacedFeatureDefinition},
    generator::{GeneratorData, GeneratorError},
    placement::PlacementContext,
    state_provider::{StateProviderBindings, StateProviderCatalog},
    tags::TagDefinitions,
};
use crate::block_placement::BlockPlacementBindings;
use velors_core::random::RandomSource;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex, OnceLock},
};

type Cache<T> = Mutex<HashMap<String, Option<Arc<T>>>>;

/// Outcome of direct `PlacedFeature.place` (without a biome-checked top feature).
///
/// Honesty contract for this seam: `Placed` is returned only when the
/// feature actually executed. A feature that could not execute (unsupported
/// type, decode or execution error, missing binding) must be reported as
/// [`PlacedFeatureOutcome::NotLive`] — never collapsed into `Placed(false)`,
/// which means "ran, placed nothing" and would pretend a non-executing
/// feature behaved like vanilla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedFeatureOutcome {
    /// The placed feature ran; the bool is whether any placement succeeded.
    Placed(bool),
    /// No placed feature of that id is installed in the world's feature catalog.
    UnknownFeature,
    /// Evaluation reached a `minecraft:biome` filter without a top feature.
    BiomeFilter,
    /// The feature did not execute: its execution path is not live
    /// (unsupported, undecodable, or errored). Distinct from `Placed(false)`.
    NotLive,
}

impl PlacedFeatureOutcome {
    /// Whether the feature actually executed (regardless of what it placed).
    /// Callers must not treat a non-executed outcome as a vanilla no-op.
    pub const fn executed(self) -> bool {
        matches!(self, Self::Placed(_))
    }
}

/// Outcome of direct `ConfiguredFeature.place`, with the same honesty
/// contract as [`PlacedFeatureOutcome`]: a feature that could not execute
/// (unknown id, decode failure, execution error) is never collapsed into
/// `Placed(false)` ("ran, placed nothing").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfiguredFeatureOutcome {
    /// The configured feature ran; the bool is whether any placement succeeded.
    Placed(bool),
    /// No configured feature of that id is installed in the feature catalog.
    UnknownFeature,
    /// The feature did not execute: its execution path is not live
    /// (unsupported, undecodable, or errored). Distinct from `Placed(false)`.
    NotLive,
}

impl ConfiguredFeatureOutcome {
    /// Whether the feature actually executed (regardless of what it placed).
    pub const fn executed(self) -> bool {
        matches!(self, Self::Placed(_))
    }
}

pub struct LiveFeatures {
    data: Arc<GeneratorData>,
    catalog: FeatureCatalog,
    bindings: FeatureBlockBindings<'static>,
    blocks: FeatureBlocks,
    configured: Cache<FeatureDefinition>,
    placed: Cache<PlacedFeatureDefinition>,
    configured_ids: OnceLock<BTreeSet<String>>,
    placed_ids: OnceLock<BTreeSet<String>>,
    provider_ids: OnceLock<BTreeSet<String>>,
    configured_tags: OnceLock<std::collections::BTreeMap<String, Vec<String>>>,
    /// `BiomeGenerationSettings.getBoneMealFeatures` per biome, in vanilla order.
    bone_meal: Vec<Vec<String>>,
    /// Temperature settings per biome (`Biome.getTemperature`).
    temperatures: Vec<super::biome_temperature::BiomeTemperatureSettings>,
    /// `Biome.shouldFreeze` / `shouldSnow`'s block sets; None when the
    /// registry lacks water, lava or snow.
    weather: Option<super::biome_weather::BiomeWeatherBindings>,
}

fn resource(message: impl Into<String>) -> GeneratorError {
    GeneratorError::Resource(message.into())
}

/// `ConfiguredFeature.getFeatures`: nested configured-feature references of a
/// feature JSON, depth first (each reference followed by its own children).
///
/// `ancestors` is the chain of feature references currently being expanded.
/// A reference back to an ancestor is recorded (it still counts for
/// bone-meal membership/weighting) but not re-expanded: the depth cap alone
/// does not stop a branching cycle (`self` referencing itself twice expands
/// 2^depth entries before the cap bites, hanging `LiveFeatures::new` on
/// cyclic bundle data). Non-cyclic duplicates still expand at every
/// occurrence, as vanilla's stream does.
fn nested_features(
    json: &Value,
    features: &std::collections::BTreeMap<String, String>,
    depth: usize,
    ancestors: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    if depth > 64 {
        return;
    }
    match json {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "feature"
                    && let Some(name) = value.as_str()
                {
                    let name = super::tags::identifier(name).unwrap_or_else(|_| name.to_owned());
                    out.push(name.clone());
                    if !ancestors.contains(&name)
                        && let Some(child) = features
                            .get(&name)
                            .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    {
                        ancestors.push(name);
                        nested_features(&child, features, depth + 1, ancestors, out);
                        ancestors.pop();
                    }
                } else {
                    nested_features(value, features, depth + 1, ancestors, out);
                }
            }
        }
        Value::Array(values) => {
            for value in values {
                nested_features(value, features, depth + 1, ancestors, out);
            }
        }
        _ => {}
    }
}

/// Members of `minecraft:can_spawn_from_bone_meal`
/// (`FeatureTags.CAN_SPAWN_FROM_BONE_MEAL`, a configured-feature
/// tag), resolved through the same [`TagDefinitions::build`] the
/// placed-feature tags below use. The previous hand-rolled scan
/// of the raw tag JSON only kept plain string entries: an
/// object entry (`{"id": ..., "required": false}`) was silently
/// dropped from the bone-meal list, a `#tag` inclusion failed
/// `identifier` and failed all of `LiveFeatures::new`, and
/// `replace`/`remove` were ignored. Building against the
/// configured-feature names also gives vanilla tag semantics
/// for free: an optional entry naming an absent feature is
/// dropped, a required one invalidates the tag (empty here,
/// as `feature.is(tag)` is then false for every feature), and
/// a bundle without the tag yields an empty set — but that is
/// missing data (`tags/worldgen/feature/` never reached the
/// bundle), not a vanilla empty tag, so `LiveFeatures::new`
/// warns instead of letting bone meal silently do nothing.
fn bone_meal_tag_members(
    feature_tags: &TagDefinitions,
    features: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, GeneratorError> {
    let built = feature_tags
        .build(|name, _| features.contains_key(name).then(|| name.to_owned()))
        .map_err(|e| resource(format!("feature tags: {e:?}")))?;
    Ok(built
        .tags
        .get("minecraft:can_spawn_from_bone_meal")
        .map(|members| members.iter().cloned().collect())
        .unwrap_or_default())
}

/// The normalized spelling of `id` when it differs from the
/// spelling given (bare `name` / `:name` -> `minecraft:name`).
/// Registry and tag tables store normalized ids, and the
/// placed-feature side already normalizes its name
/// (`placed_in_tag`), so an exact-only check answered a
/// checked `false` for a bare id naming an installed feature.
/// `None` when `id` is already normalized or not a valid
/// identifier (the exact check then decides, as before).
fn normalized_spelling(id: &str) -> Option<String> {
    super::tags::identifier(id)
        .ok()
        .filter(|normalized| normalized != id)
}

/// Whether the stored (normalized) id `stored` is the id spelled
/// `id`: exact, or the bare/`:name` spelling of the same id.
/// Every live seam below must agree on this: the catalog decoder
/// normalizes a bare feature name and places it, so an exact-only
/// known/tag/json check beside it reported that same installed
/// feature as unknown, not-in-tag, or absent.
fn id_is(stored: &str, id: &str) -> bool {
    stored == id
        || normalized_spelling(id).is_some_and(|normalized| normalized == stored)
}

/// Members of `tag` in a built tag table, under any spelling of
/// the tag (bare, `:name`, `#name`, normalized). `None` when the
/// tag is not in the table at all; a present-but-empty tag is
/// `Some(&[])`, so callers can tell unknown from checked-empty.
fn tag_members<'a>(
    tags: &'a BTreeMap<String, Vec<String>>,
    tag: &str,
) -> Option<&'a [String]> {
    if let Some(members) = tags.get(tag) {
        return Some(members);
    }
    let tag = super::tags::identifier(tag.strip_prefix('#').unwrap_or(tag)).ok()?;
    tags.get(&tag).map(Vec::as_slice)
}

/// Membership of `id` in a configured-feature tag table.
/// `None` when the tag is not in the table at all — including
/// an empty table from a bundle whose `feature_tags` never
/// arrived (`tags/worldgen/feature/` missing): that is
/// unknown, not a checked `false` claiming the feature is
/// known not to be in the tag. A tag present but empty is
/// `Some(false)`. Bare, `:name` and `#name` spellings of the
/// tag, and bare/`:name` spellings of `id`, reach the same
/// normalized entry, as placed-feature tags do.
fn configured_tag_membership(
    tags: &BTreeMap<String, Vec<String>>,
    tag: &str,
    id: &str,
) -> Option<bool> {
    let members = tag_members(tags, tag)?;
    Some(members.iter().any(|member| id_is(member, id)))
}

impl LiveFeatures {
    /// None when the bundle carries no feature resources.
    pub fn new(data: &Arc<GeneratorData>) -> Result<Option<Self>, GeneratorError> {
        let Some(resources) = &data.feature_resources else {
            return Ok(None);
        };
        let registry = data.registry();
        let mut feature_tags = TagDefinitions::default();
        for (name, json) in &resources.feature_tags {
            feature_tags.apply_json(name, "vanilla", json)?;
        }
        let catalog =
            FeatureCatalog::from_resources(&resources.features, &resources.placed, &feature_tags)?;
        // Parsed once: the same settings feed the biome-predicate climate
        // bindings and `biome_temperature` (previously parsed twice).
        let temperatures = (0..data.biome_names().len())
            .map(|i| {
                super::biome_temperature::BiomeTemperatureSettings::from_json(
                    data.biome_json(BiomeId(i as u32)),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let biomes = Arc::new(
            BiomePredicateBindings::new(
                &data
                    .biome_names()
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (name.to_string(), BiomeId(i as u32)))
                    .collect(),
                &data.biome_tags,
            )?
            .with_climate(
                temperatures
                    .iter()
                    .enumerate()
                    .map(|(i, settings)| (BiomeId(i as u32), *settings))
                    .collect::<Vec<_>>(),
            )?,
        );
        let mut bindings = data
            .feature_block_bindings()?
            .with_fluid_tags(&resources.fluid_tags)?
            .with_biomes(biomes.clone());
        if let Some(structures) = &data.structures {
            bindings = bindings.with_structures(structures.clone());
        }
        // Exported block tables when present; otherwise the tables
        // derived from the prepared behaviours at load. Either way
        // state providers bind — never silently unbound.
        let bound = resources
            .blocks
            .as_ref()
            .map(|blocks| {
                (
                    &blocks.properties,
                    &blocks.double_plants,
                    &blocks.mossy_carpets,
                )
            })
            .or_else(|| {
                resources.derived.as_ref().map(|derived| {
                    (
                        &derived.properties,
                        &derived.double_plants,
                        &derived.mossy_carpets,
                    )
                })
            });
        if let Some((properties, double_plants, mossy_carpets)) = bound {
            bindings = bindings
                .with_block_properties(properties)?
                .with_state_providers(
                    StateProviderBindings::new(
                        registry,
                        data.integers().clone(),
                        &data.block_tags,
                    )?
                    .with_block_properties(properties)?
                    .with_fluid_tags(&resources.fluid_tags)?
                    .with_biomes(biomes),
                    StateProviderCatalog::from_resources(&resources.state_providers)?,
                    BlockPlacementBindings::new(
                        registry,
                        properties,
                        double_plants,
                        mossy_carpets,
                    )?,
                )?;
        }
        // Configured-feature tag membership (feature_tags names
        // configured features), resolved by the tag builder, not
        // a raw-JSON scan: see `bone_meal_tag_members`.
        let bone_meal_tag = bone_meal_tag_members(&feature_tags, &resources.features)?;
        if !resources.feature_tags.keys().any(|name| {
            matches!(super::tags::identifier(name).as_deref(), Ok("minecraft:can_spawn_from_bone_meal"))
        }) {
            // The configured-feature tag file
            // (`data/minecraft/tags/worldgen/feature/can_spawn_from_bone_meal.json`)
            // is absent from the bundle (empty `feature_tags`):
            // every biome's bone-meal list is empty and grass
            // bone meal silently places nothing. Say so; do not
            // fabricate the members here.
            eprintln!(
                "Velors: feature_tags has no minecraft:can_spawn_from_bone_meal \
                 (tags/worldgen/feature data missing from bundle); \
                 bone-meal features are not live"
            );
        }
        let placed_tags = feature_tags
            .build(|name, _| resources.placed.contains_key(name).then(|| name.to_owned()))
            .map_err(|e| resource(format!("feature tags: {e:?}")))?
            .tags;
        let mut bone_meal = Vec::with_capacity(data.biome_names().len());
        // A placed feature's bone-meal expansion depends only on its name
        // (and the fixed tag set), but placed features repeat across most
        // biomes: expand each distinct name once instead of re-parsing its
        // placed/configured JSON for every biome step that lists it.
        let mut placed_bone_meal: HashMap<String, Vec<String>> = HashMap::new();
        for i in 0..data.biome_names().len() {
            let biome: Value = serde_json::from_str(data.biome_json(BiomeId(i as u32)))?;
            let mut list = Vec::new();
            for step in biome["features"].as_array().into_iter().flatten() {
                let entries: Vec<String> = match step {
                    Value::String(tag) if tag.starts_with('#') => placed_tags
                        .get(&super::tags::identifier(&tag[1..])?)
                        .cloned()
                        .unwrap_or_default(),
                    Value::String(name) => vec![name.clone()],
                    Value::Array(values) => values
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect(),
                    _ => Vec::new(),
                };
                for entry in entries {
                    let name = super::tags::identifier(&entry)?;
                    if let Some(cached) = placed_bone_meal.get(&name) {
                        list.extend(cached.iter().cloned());
                        continue;
                    }
                    // Missing/unparseable placed feature: empty expansion,
                    // cached like any other (same result in every biome).
                    let mut filtered = Vec::new();
                    if let Some(placed) = resources
                        .placed
                        .get(&name)
                        .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    {
                        // PlacedFeature.getFeatures: its feature, then that feature's children.
                        let mut found = Vec::new();
                        match &placed["feature"] {
                            Value::String(feature) => {
                                let feature = super::tags::identifier(feature)?;
                                found.push(feature.clone());
                                if let Some(child) = resources
                                    .features
                                    .get(&feature)
                                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                                {
                                    nested_features(
                                        &child,
                                        &resources.features,
                                        0,
                                        &mut vec![feature],
                                        &mut found,
                                    );
                                }
                            }
                            inline => nested_features(
                                inline,
                                &resources.features,
                                0,
                                &mut Vec::new(),
                                &mut found,
                            ),
                        }
                        filtered = found
                            .into_iter()
                            .filter(|f| bone_meal_tag.contains(f))
                            .collect();
                    }
                    list.extend(filtered.iter().cloned());
                    placed_bone_meal.insert(name, filtered);
                }
            }
            bone_meal.push(list);
        }
        let weather = super::biome_weather::BiomeWeatherBindings::new(&bindings).ok();
        Ok(Some(Self {
            temperatures,
            weather,
            data: data.clone(),
            catalog,
            bindings,
            blocks: FeatureBlocks::from_registry(registry)?,
            configured: Mutex::new(HashMap::new()),
            placed: Mutex::new(HashMap::new()),
            configured_ids: OnceLock::new(),
            placed_ids: OnceLock::new(),
            provider_ids: OnceLock::new(),
            configured_tags: OnceLock::new(),
            bone_meal,
        }))
    }
    pub fn data(&self) -> &Arc<GeneratorData> {
        &self.data
    }
    /// The block registry the live features were decoded over.
    pub(crate) fn block_registry(&self) -> &crate::registry::BlockRegistry {
        self.bindings.registry()
    }
    /// Registry identities are admitted by the same codecs used for live placement,
    /// not by the presence of source JSON in the worldgen bundle.
    pub fn registry_ids(&self, registry: &str) -> Option<&BTreeSet<String>> {
        // A bare registry spelling (`worldgen/feature`) names the
        // same registry the generator side canonicalizes to
        // `minecraft:worldgen/feature`; exact-only matching here
        // answered unknown for a registry that is live.
        let registry = super::tags::identifier(registry).ok()?;
        Some(match registry.as_str() {
            "minecraft:worldgen/feature" => self.configured_ids.get_or_init(|| {
                self.catalog
                    .feature_names()
                    .filter(|name| self.configured(name).is_some())
                    .map(str::to_owned)
                    .collect()
            }),
            "minecraft:worldgen/placed_feature" => self.placed_ids.get_or_init(|| {
                self.catalog
                    .placed_names()
                    .filter(|name| self.placed(name).is_some())
                    .map(str::to_owned)
                    .collect()
            }),
            "minecraft:worldgen/block_state_provider" => {
                // No state-provider bindings installed: this registry is not
                // live here. Answer unknown (None), not an empty registry
                // that reads as checked-and-absent for every provider.
                let (bindings, catalog, _) = self.bindings.simple_blocks.as_ref()?;
                self.provider_ids.get_or_init(|| {
                    catalog
                        .names()
                        .filter(|name| {
                            catalog
                                .provider(&Value::from(*name).to_string(), bindings)
                                .is_ok()
                        })
                        .map(str::to_owned)
                        .collect()
                })
            }
            _ => return None,
        })
    }
    pub fn registry_contains(&self, registry: &str, id: &str) -> Option<bool> {
        let ids = self.registry_ids(registry)?;
        // Exact hit first (no allocation on the normalized
        // spelling callers normally pass); a bare/`:name` id
        // then reaches the same normalized entry instead of a
        // checked `false` for an installed feature.
        Some(
            ids.contains(id)
                || normalized_spelling(id).is_some_and(|normalized| ids.contains(&normalized)),
        )
    }
    fn configured_feature_tags(&self) -> &std::collections::BTreeMap<String, Vec<String>> {
        self.configured_tags.get_or_init(|| {
            let mut definitions = TagDefinitions::default();
            if let Some(resources) = &self.data.feature_resources {
                for (name, json) in &resources.feature_tags {
                    if let Err(e) = definitions.apply_json(name, "live features", json) {
                        eprintln!("Velors: feature tag {name} cannot be applied: {e}");
                    }
                }
            }
            definitions
                .build(|name, _| {
                    self.registry_contains("minecraft:worldgen/feature", name)
                        .filter(|accepted| *accepted)
                        .map(|_| name.to_owned())
                })
                .map(|built| built.tags)
                .unwrap_or_else(|e| {
                    // Tag membership is not live; say so instead of silently
                    // answering every tag query from an empty table.
                    eprintln!("Velors: configured feature tags cannot be built: {e:?}");
                    Default::default()
                })
        })
    }
    pub fn registry_tag_contains(&self, registry: &str, id: &str, tag: &str) -> Option<bool> {
        if !self.registry_contains(registry, id)? {
            return None;
        }
        let registry = super::tags::identifier(registry).ok()?;
        if registry == "minecraft:worldgen/placed_feature" {
            // A tag absent from the table (empty `feature_tags`)
            // is unknown, not a checked false.
            self.catalog.placed_tag_members(tag)?;
            return Some(self.catalog.placed_in_tag(id, tag));
        }
        if registry != "minecraft:worldgen/feature" {
            // Another registry's tags are not answered here (e.g.
            // block_state_provider): unknown, not a checked false.
            return None;
        }
        configured_tag_membership(self.configured_feature_tags(), tag, id)
    }
    pub fn registry_tag_members(&self, registry: &str, tag: &str) -> Option<&[String]> {
        let registry = super::tags::identifier(registry).ok()?;
        if registry == "minecraft:worldgen/placed_feature" {
            return self.catalog.placed_tag_members(tag);
        }
        if registry != "minecraft:worldgen/feature" {
            return None;
        }
        tag_members(self.configured_feature_tags(), tag)
    }
    /// The structure templates and processor lists of this bundle, for the
    /// pieces a level places live (`/place structure`).
    pub(crate) fn structures(&self) -> Option<&super::structure::StructureResources> {
        self.bindings.structures.as_deref()
    }
    /// `BlockState.isSolidRender` facts, which legacy structure pieces ask of
    /// the blocks around them.
    pub(crate) fn tree_blocks(&self) -> Option<Arc<super::tree_blocks::TreeBlocks>> {
        match self.bindings.tree_blocks() {
            Ok(blocks) => Some(blocks),
            Err(e) => {
                eprintln!("Velors: tree blocks cannot be built: {e}");
                None
            }
        }
    }
    pub fn biome_id(&self, name: &str) -> Option<BiomeId> {
        self.data.biome_id(name)
    }
    /// Raw JSON of a configured feature (for configuration values such as a
    /// trunk placer's base height).
    pub fn configured_json(&self, name: &str) -> Option<Value> {
        let resources = self.data.feature_resources.as_ref()?;
        // Same spelling rule as placement: a bare name the catalog
        // would decode and place must not read as absent here
        // (mushroom/tree height checks gate on this JSON).
        let text = resources.features.get(name).or_else(|| {
            normalized_spelling(name)
                .and_then(|normalized| resources.features.get(&normalized))
        })?;
        match serde_json::from_str(text) {
            Ok(value) => Some(value),
            Err(e) => {
                eprintln!("Velors: configured feature {name} JSON cannot be parsed: {e}");
                None
            }
        }
    }
    /// The structure templates and processor lists features place from.
    pub fn structure_resources(&self) -> Option<Arc<super::structure::StructureResources>> {
        self.bindings.structures.clone()
    }
    /// Shared lazy-decode cache behind [`Self::configured`] and
    /// [`Self::placed`]: one owner for the lock/entry/log/clone sequence,
    /// so the two registries cannot drift. A decode failure is cached as
    /// `None` (and logged, as `Velors: {kind} {name} ...`); callers
    /// distinguish unknown from not-live via the catalog name lists.
    ///
    /// The hit path neither allocates a key nor waits on another
    /// thread's decode: the lock is dropped while decoding and only
    /// retaken to insert, so a slow first decode of one feature no
    /// longer stalls hits (or first decodes) of every other feature.
    /// Two threads racing the same miss may both decode; the first
    /// insert wins and both callers observe that same cached value.
    fn cached<T, E: std::fmt::Display>(
        cache: &Cache<T>,
        name: &str,
        kind: &str,
        decode: impl FnOnce(&str) -> Result<T, E>,
    ) -> Option<Arc<T>> {
        if let Some(cached) = cache.lock().unwrap().get(name) {
            return cached.clone();
        }
        let decoded = match decode(&Value::from(name).to_string()) {
            Ok(f) => Some(Arc::new(f)),
            Err(e) => {
                eprintln!("Velors: {kind} {name} cannot be placed: {e}");
                None
            }
        };
        cache
            .lock()
            .unwrap()
            .entry(name.to_owned())
            .or_insert(decoded)
            .clone()
    }
    pub fn configured(&self, name: &str) -> Option<Arc<FeatureDefinition>> {
        // Cache under the normalized spelling: `oak` and
        // `minecraft:oak` are one feature, not two decodes (and
        // two cached failures) of it.
        let normalized = normalized_spelling(name);
        Self::cached(
            &self.configured,
            normalized.as_deref().unwrap_or(name),
            "feature",
            |json| self.catalog.feature_with_blocks(json, &self.bindings),
        )
    }
    pub fn placed(&self, name: &str) -> Option<Arc<PlacedFeatureDefinition>> {
        let normalized = normalized_spelling(name);
        Self::cached(
            &self.placed,
            normalized.as_deref().unwrap_or(name),
            "placed feature",
            |json| self.catalog.placed_feature_with_blocks(json, &self.bindings),
        )
    }
    /// `ConfiguredFeature.place`, distinguishing an unknown id from an
    /// installed feature that failed to decode (logged by `configured`) or
    /// whose execution errored (`NotLive`: nothing executed, but the id is
    /// not unknown and it did not run-and-place-nothing).
    pub fn place_configured_outcome<W: FeatureWorld + PlacementContext>(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> ConfiguredFeatureOutcome
    where
        W::Error: std::fmt::Display,
    {
        let Some(feature) = self.configured(name) else {
            if self.catalog.feature_names().any(|known| id_is(known, name)) {
                return ConfiguredFeatureOutcome::NotLive;
            }
            return ConfiguredFeatureOutcome::UnknownFeature;
        };
        match feature.place(world, random, origin, self.blocks) {
            Ok(placed) => ConfiguredFeatureOutcome::Placed(placed),
            Err(e) => {
                eprintln!("Velors: placing {name} failed: {e}");
                ConfiguredFeatureOutcome::NotLive
            }
        }
    }
    /// `ConfiguredFeature.place` as a plain bool. Demoted wrapper: it
    /// collapses unknown/not-live/error into `false`, so callers that must
    /// not mistake a non-executing feature for a vanilla no-op should use
    /// [`Self::place_configured_outcome`] instead.
    pub fn place_configured<W: FeatureWorld + PlacementContext>(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        matches!(
            self.place_configured_outcome(name, world, random, origin),
            ConfiguredFeatureOutcome::Placed(true)
        )
    }
    /// An inline feature value (`ResourceOrHolderArgument`), decoded by the
    /// same codec as a named feature; it is not cached. `None` when it does
    /// not decode.
    pub fn configured_inline(&self, json: &str) -> Option<FeatureDefinition> {
        match self.decode_inline(json) {
            Ok(feature) => Some(feature),
            Err(e) => {
                eprintln!("Velors: inline feature cannot be placed: {e}");
                None
            }
        }
    }
    /// The `ConfiguredFeature` codec on an inline value, over the same
    /// catalog and block bindings as [`Self::configured_inline`]: nothing is
    /// placed, logged or cached.
    pub fn decode_inline(
        &self,
        json: &str,
    ) -> Result<FeatureDefinition, crate::worldgen::DecodeError> {
        self.catalog.feature_with_blocks(json, &self.bindings)
    }
    /// `Feature.place` for a decoded feature; `label` names it in errors.
    /// Execution errors report failure.
    pub fn place_definition<W: FeatureWorld + PlacementContext>(
        &self,
        feature: &FeatureDefinition,
        label: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        match feature.place(world, random, origin, self.blocks) {
            Ok(placed) => placed,
            Err(e) => {
                eprintln!("Velors: placing {label} failed: {e}");
                false
            }
        }
    }
    /// `PlacedFeature.place` (placement modifiers, then the feature) as a
    /// plain bool. Demoted wrapper, like [`Self::place_configured`]: it
    /// collapses unknown/not-live/biome-filter/error into `false`, so
    /// callers that must not mistake a non-executing feature for a vanilla
    /// no-op should use [`Self::place_placed_outcome`] instead.
    pub fn place_placed<W: FeatureWorld + PlacementContext>(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        matches!(
            self.place_placed_outcome(name, world, random, origin),
            PlacedFeatureOutcome::Placed(true)
        )
    }
    /// Direct `PlacedFeature.place` (modifiers depth-first, no top feature),
    /// distinguishing an unknown id and a reached `minecraft:biome` filter.
    /// An installed feature that failed to decode (logged by `placed`), or
    /// whose execution errored, is `NotLive`: nothing executed, but the id
    /// is not unknown and it did not run-and-place-nothing.
    pub fn place_placed_outcome<W: FeatureWorld + PlacementContext>(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> PlacedFeatureOutcome
    where
        W::Error: std::fmt::Display,
    {
        let Some(feature) = self.placed(name) else {
            if self.catalog.placed_names().any(|known| id_is(known, name)) {
                return PlacedFeatureOutcome::NotLive;
            }
            return PlacedFeatureOutcome::UnknownFeature;
        };
        match feature.place(world, random, origin, self.blocks) {
            Ok(placed) => PlacedFeatureOutcome::Placed(placed),
            Err(super::feature_graph::FeatureExecutionError::Query(
                super::placement::PlacementQueryError::MissingTopFeature,
            )) => PlacedFeatureOutcome::BiomeFilter,
            Err(e) => {
                eprintln!("Velors: placing {name} failed: {e}");
                PlacedFeatureOutcome::NotLive
            }
        }
    }
    /// Temperature settings of a biome.
    pub fn biome_temperature(
        &self,
        biome: BiomeId,
    ) -> Option<super::biome_temperature::BiomeTemperatureSettings> {
        self.temperatures.get(biome.0 as usize).copied()
    }
    /// The block sets `Biome.shouldFreeze` and `shouldSnow` test.
    pub fn biome_weather(&self) -> Option<&super::biome_weather::BiomeWeatherBindings> {
        self.weather.as_ref()
    }
    /// Whether the named biome is in a biome tag (`minecraft:...`).
    pub fn biome_in_tag(&self, biome: &str, tag: &str) -> bool {
        // Bare biome/tag spellings reach the same built table
        // `biome_id` already canonicalizes into; exact-only here
        // silently disabled coral bone meal for a bare biome name.
        tag_members(&self.data.biome_tags, tag)
            .is_some_and(|members| members.iter().any(|m| id_is(m, biome)))
    }
    /// A block tag's members in registry tag order (for `getRandomElementOf`).
    pub fn block_tag_entries(&self, tag: &str) -> &[String] {
        tag_members(&self.data.block_tags, tag).unwrap_or(&[])
    }
    /// Whether the block named `block` is in the block tag `tag` (`minecraft:...`); a tag
    /// the world has none of holds nothing.
    pub fn block_tag_contains(&self, tag: &str, block: &str) -> bool {
        self.block_tag_entries(tag)
            .iter()
            .any(|member| id_is(member, block))
    }
    /// `BiomeGenerationSettings.getBoneMealFeatures` of a biome.
    pub fn bone_meal_features(&self, biome: BiomeId) -> &[String] {
        self.bone_meal
            .get(biome.0 as usize)
            .map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_executed_outcomes_are_not_vanilla_no_ops() {
        assert!(PlacedFeatureOutcome::Placed(false).executed());
        assert!(!PlacedFeatureOutcome::UnknownFeature.executed());
        assert!(!PlacedFeatureOutcome::BiomeFilter.executed());
        assert!(!PlacedFeatureOutcome::NotLive.executed());
        assert!(ConfiguredFeatureOutcome::Placed(false).executed());
        assert!(!ConfiguredFeatureOutcome::UnknownFeature.executed());
        assert!(!ConfiguredFeatureOutcome::NotLive.executed());
        assert_ne!(
            ConfiguredFeatureOutcome::NotLive,
            ConfiguredFeatureOutcome::Placed(false)
        );
    }

    #[test]
    fn nested_features_are_depth_first_and_depth_capped() {
        let features: BTreeMap<String, String> = [
            (
                "minecraft:child".to_owned(),
                r#"{"feature":"minecraft:leaf"}"#.to_owned(),
            ),
            ("minecraft:leaf".to_owned(), "{}".to_owned()),
        ]
        .into_iter()
        .collect();
        let json: Value =
            serde_json::from_str(r#"{"a":{"feature":"child"},"b":[{"feature":"minecraft:leaf"}]}"#)
                .unwrap();
        let mut out = Vec::new();
        nested_features(&json, &features, 0, &mut Vec::new(), &mut out);
        assert_eq!(
            out,
            ["minecraft:child", "minecraft:leaf", "minecraft:leaf"]
        );
        // A self-referencing feature terminates: the cyclic reference is
        // recorded once, not re-expanded.
        let selfish: BTreeMap<String, String> = [(
            "minecraft:self".to_owned(),
            r#"{"feature":"minecraft:self"}"#.to_owned(),
        )]
        .into_iter()
        .collect();
        let json: Value = serde_json::from_str(r#"{"feature":"minecraft:self"}"#).unwrap();
        let mut out = Vec::new();
        nested_features(&json, &selfish, 0, &mut Vec::new(), &mut out);
        assert_eq!(out, ["minecraft:self", "minecraft:self"]);
    }

    #[test]
    fn nested_features_branching_cycle_does_not_explode() {
        // Regression: a feature referencing itself twice expanded 2^depth
        // entries before the depth cap stopped it, hanging
        // `LiveFeatures::new` on cyclic bundle data. Each cyclic reference
        // is recorded but not re-expanded; sibling branches still expand.
        let features: BTreeMap<String, String> = [
            (
                "minecraft:self".to_owned(),
                r#"{"a":[{"feature":"minecraft:self"},{"feature":"minecraft:self"}]}"#
                    .to_owned(),
            ),
            (
                "minecraft:a".to_owned(),
                r#"{"feature":"minecraft:b"}"#.to_owned(),
            ),
            (
                "minecraft:b".to_owned(),
                r#"{"x":[{"feature":"minecraft:a"},{"feature":"minecraft:leaf"}]}"#.to_owned(),
            ),
            ("minecraft:leaf".to_owned(), "{}".to_owned()),
        ]
        .into_iter()
        .collect();
        let json: Value = serde_json::from_str(
            r#"[{"feature":"minecraft:self"},{"feature":"minecraft:self"}]"#,
        )
        .unwrap();
        let mut out = Vec::new();
        nested_features(&json, &features, 0, &mut Vec::new(), &mut out);
        assert_eq!(out, vec!["minecraft:self".to_owned(); 6]);
        // Mutual cycle a -> b -> a: the back-reference is recorded, its
        // sibling leaf still expands, and nothing recurses further.
        let json: Value = serde_json::from_str(r#"{"feature":"minecraft:a"}"#).unwrap();
        let mut out = Vec::new();
        nested_features(&json, &features, 0, &mut Vec::new(), &mut out);
        assert_eq!(
            out,
            [
                "minecraft:a",
                "minecraft:b",
                "minecraft:a",
                "minecraft:leaf"
            ]
        );
    }

    #[test]
    fn bone_meal_tag_resolves_object_and_included_entries() {
        // Regression: the raw-JSON scan dropped object entries
        // silently and failed `LiveFeatures::new` outright on a
        // `#tag` inclusion (`identifier("#...")` is invalid),
        // although both are ordinary tag-file forms the tag
        // builder already resolves.
        let features: BTreeMap<String, String> = [
            "minecraft:grass",
            "minecraft:tall_grass",
            "minecraft:flowers",
        ]
        .into_iter()
        .map(|name| (name.to_owned(), "{}".to_owned()))
        .collect();
        let mut definitions = TagDefinitions::default();
        definitions
            .apply_json(
                "minecraft:can_spawn_from_bone_meal",
                "vanilla",
                r##"{"values":["minecraft:grass",
                    {"id":"minecraft:tall_grass","required":false},
                    {"id":"minecraft:ghost","required":false},
                    "#minecraft:bone_meal_extra"]}"##,
            )
            .unwrap();
        definitions
            .apply_json(
                "minecraft:bone_meal_extra",
                "vanilla",
                r#"{"values":["flowers"]}"#,
            )
            .unwrap();
        let members = bone_meal_tag_members(&definitions, &features).unwrap();
        assert_eq!(
            members,
            BTreeSet::from([
                "minecraft:flowers".to_owned(),
                "minecraft:grass".to_owned(),
                "minecraft:tall_grass".to_owned(),
            ])
        );
        // A required entry naming an absent feature invalidates
        // the tag (vanilla), instead of keeping the rest.
        let mut definitions = TagDefinitions::default();
        definitions
            .apply_json(
                "minecraft:can_spawn_from_bone_meal",
                "vanilla",
                r#"{"values":["minecraft:grass","minecraft:ghost"]}"#,
            )
            .unwrap();
        assert!(
            bone_meal_tag_members(&definitions, &features)
                .unwrap()
                .is_empty()
        );
        // No tag in the bundle: empty, as before.
        assert!(
            bone_meal_tag_members(&TagDefinitions::default(), &features)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn absent_feature_tag_is_unknown_not_checked_false() {
        // Regression: with an empty `feature_tags` bundle
        // (`tags/worldgen/feature/` never converted),
        // `registry_tag_contains` answered `Some(false)` for
        // `minecraft:can_spawn_from_bone_meal`, claiming a
        // checked non-membership for data that was never
        // loaded. Absent tag = unknown; present-but-empty
        // tag = checked false.
        let empty: BTreeMap<String, Vec<String>> = BTreeMap::new();
        assert_eq!(
            configured_tag_membership(
                &empty,
                "minecraft:can_spawn_from_bone_meal",
                "minecraft:flower_default"
            ),
            None
        );
        let tags: BTreeMap<String, Vec<String>> = [
            (
                "minecraft:can_spawn_from_bone_meal".to_owned(),
                vec!["minecraft:flower_default".to_owned()],
            ),
            ("minecraft:empty_tag".to_owned(), Vec::new()),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            configured_tag_membership(
                &tags,
                "#can_spawn_from_bone_meal",
                "minecraft:flower_default"
            ),
            Some(true)
        );
        assert_eq!(
            configured_tag_membership(
                &tags,
                "minecraft:can_spawn_from_bone_meal",
                "minecraft:oak"
            ),
            Some(false)
        );
        assert_eq!(
            configured_tag_membership(&tags, "minecraft:empty_tag", "minecraft:oak"),
            Some(false)
        );
        assert_eq!(
            configured_tag_membership(&tags, "minecraft:no_such_tag", "minecraft:oak"),
            None
        );
        // Regression: the tag spelling was normalized but the
        // id was not, so a bare/`:name` id naming a member
        // answered a checked `Some(false)` (and
        // `registry_contains` gated it out the same way),
        // although the placed-feature side normalizes its
        // name. Bare spellings reach the normalized member;
        // a bare non-member and an invalid id stay checked
        // false, and an absent tag stays unknown.
        for id in ["flower_default", ":flower_default"] {
            assert_eq!(
                configured_tag_membership(&tags, "minecraft:can_spawn_from_bone_meal", id),
                Some(true),
                "bare id spelling {id}"
            );
        }
        assert_eq!(
            configured_tag_membership(&tags, "minecraft:can_spawn_from_bone_meal", "oak"),
            Some(false)
        );
        assert_eq!(
            configured_tag_membership(
                &tags,
                "minecraft:can_spawn_from_bone_meal",
                "Not A Feature!"
            ),
            Some(false)
        );
        assert_eq!(
            configured_tag_membership(&tags, "minecraft:no_such_tag", "flower_default"),
            None
        );
        assert_eq!(
            normalized_spelling("flower_default").as_deref(),
            Some("minecraft:flower_default")
        );
        assert_eq!(normalized_spelling("minecraft:flower_default"), None);
        assert_eq!(normalized_spelling("Not A Feature!"), None);
    }

    #[test]
    fn bare_spellings_reach_the_same_live_tables() {
        // Regression: the catalog decoder normalizes a bare
        // feature name and places it, but the seams beside it
        // were exact-only — a bare installed-but-undecodable
        // feature reported UnknownFeature instead of NotLive,
        // `configured_json` read it as absent, a bare registry
        // (`worldgen/feature`) read as not live, and bare
        // biome/block tag spellings matched nothing. All of
        // them now go through `id_is`/`tag_members`.
        assert!(id_is("minecraft:oak", "oak"));
        assert!(id_is("minecraft:oak", ":oak"));
        assert!(id_is("minecraft:oak", "minecraft:oak"));
        assert!(id_is("custom:oak", "custom:oak"));
        assert!(!id_is("minecraft:oak", "custom:oak"));
        assert!(!id_is("minecraft:oak", "birch"));
        assert!(!id_is("minecraft:oak", "Not A Feature!"));
        let tags: BTreeMap<String, Vec<String>> = [
            (
                "minecraft:produces_corals_from_bonemeal".to_owned(),
                vec!["minecraft:warm_ocean".to_owned()],
            ),
            ("minecraft:empty_tag".to_owned(), Vec::new()),
        ]
        .into_iter()
        .collect();
        for tag in [
            "minecraft:produces_corals_from_bonemeal",
            "produces_corals_from_bonemeal",
            ":produces_corals_from_bonemeal",
            "#produces_corals_from_bonemeal",
            "#minecraft:produces_corals_from_bonemeal",
        ] {
            let members = tag_members(&tags, tag).expect("tag spelling resolves");
            assert!(members.iter().any(|m| id_is(m, "warm_ocean")), "{tag}");
        }
        // Present-but-empty stays distinct from absent.
        assert_eq!(tag_members(&tags, "empty_tag"), Some(&[][..]));
        assert_eq!(tag_members(&tags, "no_such_tag"), None);
        assert_eq!(tag_members(&tags, "Not A Tag!"), None);
    }

    #[test]
    fn cached_decode_does_not_hold_the_cache_lock() {
        // Regression: `cached` held the cache mutex across the
        // whole decode (and allocated an owned key on every
        // hit), so one slow first decode stalled every other
        // lookup. The decode closure must observe the lock free;
        // hits and cached failures must not decode again.
        use std::cell::Cell;
        let cache: Cache<i32> = Mutex::new(HashMap::new());
        let decodes = Cell::new(0);
        let first = LiveFeatures::cached(&cache, "minecraft:x", "feature", |_| {
            assert!(cache.try_lock().is_ok(), "cache lock held across decode");
            decodes.set(decodes.get() + 1);
            Ok::<i32, String>(7)
        })
        .unwrap();
        let second = LiveFeatures::cached(&cache, "minecraft:x", "feature", |_| -> Result<i32, String> {
            panic!("cache hit decoded again")
        })
        .unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(*first, 7);
        assert_eq!(decodes.get(), 1);
        // A failure is cached as `None`, not retried per lookup.
        assert!(
            LiveFeatures::cached(&cache, "minecraft:bad", "feature", |_| {
                decodes.set(decodes.get() + 1);
                Err::<i32, String>("boom".to_owned())
            })
            .is_none()
        );
        assert!(
            LiveFeatures::cached(&cache, "minecraft:bad", "feature", |_| -> Result<i32, String> {
                panic!("cached failure decoded again")
            })
            .is_none()
        );
        assert_eq!(decodes.get(), 2);
    }
}
