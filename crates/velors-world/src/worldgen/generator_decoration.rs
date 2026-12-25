//! FEATURES status over a 3×3 neighborhood of generated chunks.
//!
//! Placed features are resolved by name from the bundled feature registries.
//! Roots whose algorithm or bindings are not implemented are left out of
//! execution (but keep their place in vanilla's per-step feature ordering, so
//! decoration seeds of the remaining features are unchanged).
//!
//! Bedrock boundary: this vendored `Decoration` is reached through the
//! generator pipeline (`generator::GeneratorWorker::decorate`) and its
//! `pub(crate)` helpers through the live level's feature world; Bedrock
//! production chunk decoration runs Velors's scheduling transitively via
//! the public decoration plan, not this type directly, so no direct
//! Bedrock-production claim is made for the name-resolution half. Names
//! crossing that boundary may be bare Bedrock ids (`chest`,
//! `end_island_decorated`): they are canonicalised through the one
//! `tags::identifier` owner before lookup, and foreign namespaces are
//! never guessed vanilla.
use super::{
    anchor::WorldGenerationContext,
    biome::BiomeId,
    biome_chunk::BiomeRegion,
    biome_predicate::BiomePredicateBindings,
    biome_source::ResolvedBiomeSource,
    biome_temperature::{BiomeTemperature, BiomeTemperatureSettings, TemperatureModifier},
    biome_weather::BiomeWeatherBindings,
    block_feature::{FeatureBlockBindings, FillLayerFeature},
    bulk_section::BulkSectionCache,
    decoration::{DecorationWorld, FeatureDecorationPlan},
    feature::{FeatureBlocks, FeatureWorld},
    feature_catalog::FeatureCatalog,
    feature_graph::PlacedFeatureDefinition,
    feature_region::{RegionError, TerrainRegion},
    feature_sort::FeatureIdentity,
    generator::{
        DecorateStats, GenBlockStates, GeneratorData, GeneratorError, ProtoChunk, WorkerState,
    },
    placement::{FeaturePlacer, LayerBlock, PlacementContext, PlacementQueryError},
    tags::TagDefinitions,
    terrain::PreLightChunkStage,
    write_zone::GenerationWriteZone,
};
use super::{
    generator_blocks::BlockBehavior,
    state_provider::{StateProviderBindings, StateProviderCatalog},
};
use crate::{
    block_collision::{DynamicCollisionWorld, ShulkerCollisionState},
    block_entities::PendingBlockEntities,
    block_placement::BlockPlacementBindings,
    block_support::SupportType,
    block_survival::SurvivalWorld,
    dynamic_support::DynamicSupportWorld,
    fluid::{FluidKind, FluidState},
    heightmap::{HeightmapState, HeightmapType},
    registry::BlockStateId,
};
use velors_core::random::{WorldgenRandom, XoroshiroRandom};
#[cfg(test)]
use velors_core::biome::obfuscate_seed;
use velors_core::{
    geometry::{Axis, Direction, VoxelShape},
    position::{BlockPos, ChunkPos},
};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use {
    super::structure::start::{STEPS, place_in_chunk},
    velors_core::bounding_box::BoundingBox,
};

pub(super) struct Decoration {
    plan: FeatureDecorationPlan,
    names: Vec<String>,
    /// Identity by stored name: the map `new_with` already built, kept so
    /// `seed` is a lookup instead of a linear scan of `names` per call.
    ids: BTreeMap<String, FeatureIdentity>,
    /// Executable roots by identity, or why the root cannot be executed.
    features: Vec<Result<PlacedFeatureDefinition, String>>,
    /// Placed features of each biome's generation settings, by BiomeId: a
    /// bit per FeatureIdentity.
    biome_features: Vec<Vec<u64>>,
    bindings: FeatureBlockBindings<'static>,
    weather: Option<BiomeWeatherBindings>,
    blocks: FeatureBlocks,
    catalog: FeatureCatalog,
    /// Placed features referenced by name (feature pool elements), decoded lazily.
    named: std::sync::Mutex<HashMap<String, Option<Arc<PlacedFeatureDefinition>>>>,
    /// BlockBehaviour.Properties.postProcess: states whose worldgen writes mark
    /// their own position (mushrooms) or the one above (soul sand, magma).
    /// Exactly two of each, checked on every block write: fixed arrays keep
    /// that check heap-free and unrolled instead of scanning two `Vec`s whose
    /// length the compiler cannot see. A missing registry entry stays `None`
    /// and never matches a written state.
    postprocess_self: [Option<BlockStateId>; 2],
    postprocess_above: [Option<BlockStateId>; 2],
    /// A superflat world's `FillLayerFeature`s (`TOP_LAYER_MODIFICATION`): each layer that is
    /// not opaque to `MOTION_BLOCKING`, filled after the structures by
    /// `FillLayerFeature::place` itself (the one owner of that walk).
    pub(super) top_layers: Vec<FillLayerFeature>,
}
fn resource(message: impl Into<String>) -> GeneratorError {
    GeneratorError::Resource(message.into())
}
/// Canonical stored spelling of a name crossing the Bedrock boundary: bare
/// and empty-namespace ids gain `minecraft:` via the one identifier owner;
/// an invalid spelling is kept as written (it then simply matches nothing).
/// A spelling with a non-empty namespace is already that form — a valid
/// identifier displays as written and an invalid one is kept as written —
/// so it is borrowed: the per-placement named-feature lookup pays neither
/// the identifier parse nor its allocation for the usual namespaced name.
fn canonical_name(name: &str) -> Cow<'_, str> {
    if name.find(':').is_some_and(|colon| colon > 0) {
        return Cow::Borrowed(name);
    }
    Cow::Owned(super::tags::identifier(name).unwrap_or_else(|_| name.to_owned()))
}
/// Slot of `chunk` in the 3×3 region around `center`, or `None` outside it.
/// One owner for the redistribution below: the open-coded
/// `(dz + 1) * 3 + dx + 1` arithmetic aliased out-of-region positions into
/// a wrong in-region chunk (e.g. dx=3, dz=-1 landed on the centre slot).
fn region_index(center: ChunkPos, chunk: ChunkPos) -> Option<usize> {
    let dx = i64::from(chunk.x) - i64::from(center.x) + 1;
    let dz = i64::from(chunk.z) - i64::from(center.z) + 1;
    ((0..3).contains(&dx) && (0..3).contains(&dz)).then_some((dz * 3 + dx) as usize)
}
/// Bitmask of the region's full chunks, one bit per `region_index` slot.
/// `region_write_slot` runs on every block write of the decoration, so it
/// must be a bit test, not a scan of up to nine chunk positions per write.
/// Positions outside the 3×3 set no bit (they can never be written anyway).
fn full_chunk_mask(center: ChunkPos, full: impl IntoIterator<Item = ChunkPos>) -> u16 {
    full.into_iter()
        .filter_map(|chunk| region_index(center, chunk))
        .fold(0u16, |mask, slot| mask | 1 << slot)
}
/// The region slot of block `[x, _, z]` and whether that chunk is full, or
/// `None` outside the 3×3. One slot computation serves both write-path
/// answers — the full-chunk refusal and the `floor_bounds` raise — instead
/// of each recomputing the chunk's slot from the block position per write.
fn region_write_slot(mask: u16, center: ChunkPos, [x, _, z]: [i32; 3]) -> Option<(usize, bool)> {
    region_index(center, ChunkPos::new(x >> 4, z >> 4))
        .map(|slot| (slot, mask >> slot & 1 != 0))
}
/// Whether block `[x, _, z]` lies in a chunk whose bit `mask` holds.
fn mask_has_block(mask: u16, center: ChunkPos, position: [i32; 3]) -> bool {
    region_write_slot(mask, center, position).is_some_and(|(_, full)| full)
}
/// Whether two states are the same block, by registry name. An unregistered
/// state has no name, so it proves nothing: `None == None` must not count
/// as the same block (that kept a block entity across an unknown-to-unknown
/// replacement).
fn same_block(old: Option<&str>, new: Option<&str>) -> bool {
    matches!((old, new), (Some(a), Some(b)) if a == b)
}
/// The Y a worldgen write of `state` at height `y` marks for post-processing:
/// `y` for a self state, `y + 1` (wrapping, as before) for an above state,
/// self winning if a state were somehow in both sets, and `None` otherwise.
/// `None` slots (names the registry lacks) match nothing.
fn postprocess_mark(
    self_states: [Option<BlockStateId>; 2],
    above_states: [Option<BlockStateId>; 2],
    state: BlockStateId,
    y: i32,
) -> Option<i32> {
    if self_states.contains(&Some(state)) {
        Some(y)
    } else if above_states.contains(&Some(state)) {
        Some(y.wrapping_add(1))
    } else {
        None
    }
}
/// `FlatLevelGeneratorSettings.adjustGenerationSettings`: what a superflat world keeps of its
/// biome's generation settings.
#[derive(Clone, Copy, Debug)]
pub(super) struct FlatDecoration {
    /// `(!voidGen || biome is the_void) && decoration`: the biome's own placed features, but
    /// those of the two structure steps (and of the lakes step when `lakes` is on).
    pub(super) features: bool,
    /// `addLakes`: the lakes step is `createLakesList`.
    pub(super) lakes: bool,
}
/// `GenerationStep.Decoration` ordinals `adjustGenerationSettings` treats on their own.
const LAKES_STEP: usize = 1;
const UNDERGROUND_STRUCTURES_STEP: usize = 3;
const SURFACE_STRUCTURES_STEP: usize = 4;
/// `FlatLevelGeneratorSettings.createLakesList`.
const FLAT_LAKES: [&str; 2] = [
    "minecraft:lake_lava_underground",
    "minecraft:lake_lava_surface",
];
impl FlatDecoration {
    /// None of the biome's entries: the structure pieces alone, for a mod's chunk generator that
    /// asks for no features.
    pub(super) const NONE: Self = Self {
        features: false,
        lakes: false,
    };
    /// The settings' `features` and `lakes`, for layers that are all air (`void_gen`) or not and a
    /// biome that is the_void or not.
    pub(super) fn new(features: bool, lakes: bool, void_gen: bool, the_void: bool) -> Self {
        Self {
            features: (!void_gen || the_void) && features,
            lakes,
        }
    }
    /// Which of the biome's own entries step `step` keeps.
    fn keeps_biome_step(self, step: usize) -> bool {
        self.features
            && step != UNDERGROUND_STRUCTURES_STEP
            && step != SURFACE_STRUCTURES_STEP
            && !(self.lakes && step == LAKES_STEP)
    }
}
impl Decoration {
    pub(super) fn new(
        data: &Arc<GeneratorData>,
        source: &ResolvedBiomeSource,
    ) -> Result<Option<Self>, GeneratorError> {
        Self::new_with(data, source, None)
    }
    /// `new` for a superflat world (`flat`): its fixed biome's settings as
    /// `adjustGenerationSettings` leaves them. The steps stay (structures place in them);
    /// the `FillLayerFeature`s are `top_layers`.
    pub(super) fn new_with(
        data: &Arc<GeneratorData>,
        source: &ResolvedBiomeSource,
        flat: Option<FlatDecoration>,
    ) -> Result<Option<Self>, GeneratorError> {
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
                (0..data.biome_names().len())
                    .map(|i| -> Result<_, super::DecodeError> {
                        Ok((
                            BiomeId(i as u32),
                            super::biome_temperature::BiomeTemperatureSettings::from_json(
                                data.biome_json(BiomeId(i as u32)),
                            )?,
                        ))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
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
        let tags = feature_tags
            .build(|name, _| resources.placed.contains_key(name).then(|| name.to_owned()))
            .map_err(|e| resource(format!("feature tags: {e:?}")))?
            .tags;
        let mut ids = BTreeMap::<String, FeatureIdentity>::new();
        let mut names = Vec::new();
        let mut features = Vec::new();
        let mut identity = |name: &str| -> FeatureIdentity {
            *ids.entry(name.to_owned()).or_insert_with(|| {
                let id = FeatureIdentity(names.len() as u32);
                names.push(name.to_owned());
                features.push(
                    catalog
                        .placed_feature_with_blocks(&Value::from(name).to_string(), &bindings)
                        .map_err(|e| e.to_string()),
                );
                id
            })
        };
        let mut biome_features = vec![Vec::new(); data.biome_names().len()];
        let mut plan = Vec::new();
        for name in source.possible_biomes_in_order() {
            let id = data
                .biome_id(name)
                .ok_or_else(|| resource(format!("unknown biome {name}")))?;
            let json: Value = serde_json::from_str(data.biome_json(id))?;
            let mut steps = Vec::new();
            for (index, step) in json["features"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let mut list = Vec::new();
                // The builder takes the lakes first, then the biome's steps it keeps.
                if flat.is_some_and(|f| f.lakes) && index == LAKES_STEP {
                    for name in FLAT_LAKES {
                        let feature = identity(name);
                        list.push(feature);
                        set_feature_bit(&mut biome_features[id.0 as usize], feature);
                    }
                }
                if flat.is_some_and(|f| !f.keeps_biome_step(index)) {
                    steps.push(list);
                    continue;
                }
                let entries = match step {
                    Value::String(tag) if tag.starts_with('#') => tags
                        .get(&super::tags::identifier(&tag[1..])?)
                        .cloned()
                        .ok_or_else(|| resource(format!("unknown feature tag {tag}")))?,
                    Value::String(name) => vec![name.clone()],
                    Value::Array(values) => values
                        .iter()
                        .map(|v| {
                            v.as_str()
                                .map(str::to_owned)
                                .ok_or_else(|| resource("inline placed feature in biome"))
                        })
                        .collect::<Result<_, _>>()?,
                    _ => return Err(resource("biome feature step")),
                };
                for entry in entries {
                    let feature = identity(&super::tags::identifier(&entry)?);
                    list.push(feature);
                    set_feature_bit(&mut biome_features[id.0 as usize], feature);
                }
                steps.push(list);
            }
            // A biome with fewer steps still gets the lakes (`PlainBuilder` grows its list).
            if flat.is_some_and(|f| f.lakes) && steps.len() <= LAKES_STEP {
                steps.resize_with(LAKES_STEP, Vec::new);
                let lakes = FLAT_LAKES.map(&mut identity).to_vec();
                for &feature in &lakes {
                    set_feature_bit(&mut biome_features[id.0 as usize], feature);
                }
                steps.push(lakes);
            }
            plan.push((id, steps));
        }
        let plan = FeatureDecorationPlan::new(plan).map_err(|e| resource(e.to_string()))?;
        let weather = BiomeWeatherBindings::new(&bindings).ok();
        let states = |names: [&str; 2]| names.map(|n| registry.default_state(n));
        let postprocess_self = states(["minecraft:brown_mushroom", "minecraft:red_mushroom"]);
        let postprocess_above = states(["minecraft:soul_sand", "minecraft:magma_block"]);
        Ok(Some(Self {
            postprocess_self,
            postprocess_above,
            plan,
            names,
            ids,
            features,
            biome_features,
            weather,
            blocks: FeatureBlocks::from_registry(registry)?,
            bindings,
            catalog,
            named: std::sync::Mutex::new(HashMap::new()),
            top_layers: Vec::new(),
        }))
    }
    fn named_feature(&self, name: &str) -> Option<Arc<PlacedFeatureDefinition>> {
        let name = canonical_name(name);
        // Double-checked: a hit clones no key (and a namespaced name
        // allocated none either), and the decode runs without the lock
        // held, so one slow decode cannot stall every other thread's
        // lookup. A racing duplicate decode is discarded by `or_insert`,
        // which keeps the first stored value.
        if let Some(hit) = self.named.lock().unwrap().get(name.as_ref()) {
            return hit.clone();
        }
        let decoded = self
            .catalog
            .placed_feature_with_blocks(&Value::from(name.as_ref()).to_string(), &self.bindings)
            .ok()
            .map(Arc::new);
        self.named
            .lock()
            .unwrap()
            .entry(name.into_owned())
            .or_insert(decoded)
            .clone()
    }
    /// Bind a superflat world's top layers (`(level Y, state)` pairs from the
    /// flat settings) as `FillLayerFeature`s over this decoration's bindings:
    /// the feature's height is the layer Y above the level minimum.
    pub(super) fn set_top_layers(
        &mut self,
        layers: impl IntoIterator<Item = (i32, BlockStateId)>,
        min_y: i32,
    ) {
        self.top_layers = layers
            .into_iter()
            .map(|(y, state)| {
                FillLayerFeature::bound(y.wrapping_sub(min_y), state, &self.bindings)
            })
            .collect();
    }
    /// Vanilla's feature identity and the step-local index/step mixed into
    /// `set_feature_seed`.
    pub(super) fn seed(&self, name: &str) -> Option<(u32, i32, i32)> {
        // An exact stored spelling needs no canonicalisation allocation;
        // anything else (bare Bedrock ids) canonicalises, then looks up.
        let identity = match self.ids.get(name) {
            Some(identity) => *identity,
            None => *self.ids.get(canonical_name(name).as_ref())?,
        };
        let (index, step) = self.plan.seed(identity)?;
        Some((identity.0, index as i32, step as i32))
    }
    /// Replays a feature's placement chain and the feature itself on a no-op
    /// world. This advances vanilla's random stream but writes no blocks, so a
    /// caller can reproduce the exact origins without generating terrain.
    pub(super) fn origins(
        &self,
        world_seed: i64,
        chunk: ChunkPos,
        mut biome_allows: impl FnMut([i32; 3]) -> bool,
    ) -> Vec<[i32; 3]> {
        let Some((identity, index, step)) = self.seed("minecraft:end_island_decorated") else {
            return Vec::new();
        };
        let Ok(feature) = &self.features[identity as usize] else {
            return Vec::new();
        };
        let blocks = self.blocks;
        let mut random = WorldgenRandom::new(XoroshiroRandom::new(0));
        let seed = random.set_decoration_seed(
            world_seed,
            chunk.x.wrapping_mul(16),
            chunk.z.wrapping_mul(16),
        );
        random.set_feature_seed(seed, index, step);
        let mut world = OriginWorld {
            air: blocks.air,
            generation: WorldGenerationContext::new(0, 256, 0),
            biome_allows: &mut biome_allows,
        };
        let mut origins = Vec::new();
        let mut placer = FeaturePlacer::new();
        let _ = placer.place_with_biome_check(
            &feature.placement,
            &mut world,
            &mut random,
            [chunk.x.wrapping_mul(16), 0, chunk.z.wrapping_mul(16)],
            FeatureIdentity(identity),
            |world, random, position| {
                origins.push(position);
                feature
                    .feature
                    .place(world, random, position, blocks)
                    .map(|_| true)
                    .map_err(|_| ())
            },
        );
        origins
    }
    /// Placed-feature roots that cannot run, with their decode errors.
    pub(super) fn unsupported(&self) -> Vec<(String, String)> {
        self.names
            .iter()
            .zip(&self.features)
            .filter_map(|(name, feature)| feature.as_ref().err().map(|e| (name.clone(), e.clone())))
            .collect()
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decorate(
        &self,
        data: &Arc<GeneratorData>,
        seed: i64,
        generation: WorldGenerationContext,
        worker: &mut WorkerState,
        region: &mut [ProtoChunk; 9],
        level_random: &mut dyn super::structure::legacy::PieceRandom,
        structures: Option<&super::generator_structures::StructureState>,
    ) -> Result<DecorateStats, GeneratorError> {
        let center = region[4].position();
        for (i, chunk) in region.iter().enumerate() {
            let expected = ChunkPos::new(
                center.x.wrapping_add(i as i32 % 3 - 1),
                center.z.wrapping_add(i as i32 / 3 - 1),
            );
            if chunk.position() != expected {
                return Err(resource("decoration region is not a 3×3 neighborhood"));
            }
            if (chunk.terrain.generation_stage() as u8) < PreLightChunkStage::Terrain as u8 {
                return Err(resource("decoration requires terrain-stage chunks"));
            }
        }
        if region[4].is_decorated() {
            return Ok(DecorateStats::default());
        }
        // The full chunks of the region, before their terrain moves into it.
        let full = full_chunk_mask(
            center,
            region
                .iter()
                .filter(|chunk| chunk.is_full())
                .map(|chunk| chunk.position()),
        );
        let (min_y, height, registry) = (
            region[4].terrain.min_y(),
            region[4].terrain.height(),
            region[4].terrain.registry(),
        );
        // Validate every fallible TerrainRegion, BiomeRegion, binding, and
        // stand-in precondition BEFORE moving caller terrain into stand-ins so
        // an error can never leave recycled stand-ins (with unrelated chunk
        // coordinates) inside caller chunks.
        if region.iter().any(|c| {
            c.terrain.min_y() != min_y
                || c.terrain.height() != height
                || !std::ptr::eq(c.terrain.registry(), registry)
        }) {
            return Err(resource(RegionError::InvalidChunks.to_string()));
        }
        if !std::ptr::eq(registry, self.bindings.registry()) {
            return Err(resource(RegionError::InvalidBindings.to_string()));
        }
        let mut biomes = Vec::with_capacity(9);
        for chunk in region.iter() {
            biomes.push(chunk.biomes().clone());
        }
        // The biome zoom is test-support only in velors-core
        // (vendored, not Bedrock-live): tests obfuscate the seed for
        // the real zoom, production stores it plainly and
        // `BiomeRegion` answers from the stored noise quart.
        #[cfg(test)]
        let biome_seed = obfuscate_seed(seed);
        #[cfg(not(test))]
        let biome_seed = seed;
        let biomes =
            BiomeRegion::new(biomes, biome_seed).map_err(|e| resource(e.to_string()))?;
        // The blocks' facts: `BlockState.isSolidRender` and the rest, the
        // structure pieces ask them of the blocks around them.
        let tree_blocks = self
            .bindings
            .tree_blocks()
            .map_err(|e| resource(e.to_string()))?;
        while worker.decor_standins.len() < 9 {
            // A one-section stand-in while the region holds the terrain: it
            // is swapped back below and recycled across chunks on this worker.
            let empty = super::terrain::TerrainChunk::new(
                center,
                min_y,
                16,
                data.registry(),
                data.block_states().clone(),
            )
            .map_err(|e| resource(e.to_string()))?;
            worker.decor_standins.push(empty);
        }
        let mut standins = std::mem::take(&mut worker.decor_standins);
        let mut chunks = Vec::with_capacity(9);
        for chunk in region.iter_mut() {
            let empty = standins.pop().expect("pre-allocated 9 stand-ins");
            chunks.push(std::mem::replace(&mut chunk.terrain, empty));
        }
        // All `TerrainRegion::new` (including `ChunkIndex::new` uniqueness from
        // the 3×3 neighborhood check above) and `with_block_bindings`
        // preconditions were validated before swapping stand-ins into `region`.
        let terrain = TerrainRegion::new(chunks, generation)
            .and_then(|region| region.with_block_bindings(&self.bindings))
            .map(|region| region.with_world_seed(seed))
            .map_err(|e| resource(e.to_string()))?;
        let structures_only = worker.structures_only;
        let references = region[4].structure_starts.clone();
        // The nine chunks' pending records move into the one
        // `crate::block_entities` store the decoration writes replace/remove
        // in; they are redistributed into the chunks below, in write order.
        let mut block_entities = PendingBlockEntities::new(center);
        for chunk in region.iter_mut() {
            for (pos, nbt) in std::mem::take(&mut chunk.block_entities) {
                block_entities.set_pending_at(
                    BlockPos::new(pos[0], pos[1], pos[2]),
                    velors_core::nbt::Tag::Compound(nbt),
                );
            }
        }
        let mut uniform_biomes = std::mem::take(&mut worker.decor_uniform_biomes);
        uniform_biomes.clear();
        let uniform_sections = uniform_sections(height);
        uniform_biomes.resize(9 * uniform_sections, UNKNOWN_BIOME);
        let mut world = World {
            block_entities,
            entities: Vec::new(),
            level_random,
            structure_mobs: worker.structure_mobs.clone(),
            starts: references.clone(),
            biome_names: data.biome_names(),
            blocks: data
                .feature_resources
                .as_ref()
                .and_then(|r| r.blocks.as_ref()),
            region: terrain,
            bulk: BulkSectionCache::new(),
            biomes,
            zone: GenerationWriteZone::new(center, 1),
            center,
            uniform_biomes,
            uniform_sections,
            biome_quarts: region[4].biomes().quart_range(),
            decoration: self,
            temperatures: &mut worker.temperatures,
            behaviours: data.behaviours.as_deref(),
            // WorldGenRegion.isOutsideBuildHeight: the level's range, not the noise's.
            build: (min_y, min_y + height),
            shape_ticks: std::cell::RefCell::new(crate::level::Ticks::new(0)),
            last_tag: None,
            floor_bounds: [None; 9],
            shape_capture: std::cell::RefCell::new(Vec::new()),
            full,
        };
        let mut stats = DecorateStats::default();
        let blocks = self.blocks;
        // ChunkGenerator.getWritableArea: the chunk's minimum Y + 1 to its maximum Y.
        let chunk_box = BoundingBox::new(
            [
                center.x.wrapping_mul(16),
                min_y + 1,
                center.z.wrapping_mul(16),
            ],
            [
                center.x.wrapping_mul(16).wrapping_add(15),
                min_y + height - 1,
                center.z.wrapping_mul(16).wrapping_add(15),
            ],
        );
        let mut structure_errors = 0;
        let result = self.plan.decorate(
            &mut world,
            center,
            seed,
            STEPS.len(),
            |world, random, decoration_seed, step| {
                let Some(structures) = structures else {
                    return Ok(());
                };
                let Some(in_step) = structures.by_step.get(step) else {
                    return Ok(());
                };
                for (index, &structure) in in_step.iter().enumerate() {
                    random.set_feature_seed(decoration_seed, index as i32, step as i32);
                    for start in references.iter().filter(|s| s.structure == structure) {
                        let mut place_feature =
                            |world: &mut World<'_>,
                             random: &mut WorldgenRandom<XoroshiroRandom>,
                             name: &str,
                             pos: [i32; 3]| {
                                match self.named_feature(name) {
                                    Some(feature) => feature
                                        .place(world, random, pos, blocks)
                                        .map_err(|e| PlacementQueryError::Failed(e.to_string())),
                                    None => Ok(false),
                                }
                            };
                        if place_in_chunk(
                            start,
                            world,
                            &structures.resources,
                            &tree_blocks,
                            random,
                            chunk_box,
                            &mut place_feature,
                        )
                        .is_err()
                        {
                            structure_errors += 1;
                        }
                    }
                }
                Ok(())
            },
            |world, placer, random, id, origin| {
                if structures_only {
                    return Ok(false);
                }
                let Ok(feature) = &self.features[id.0 as usize] else {
                    stats.unsupported += 1;
                    stats.skipped.insert(self.names[id.0 as usize].clone());
                    return Ok(false);
                };
                stats.placed += 1;
                let placed = placer.place_with_biome_check(
                    &feature.placement,
                    world,
                    random,
                    origin,
                    id,
                    |world, random, p| feature.feature.place(world, random, p, blocks),
                );
                if placed.is_err() {
                    stats.failed += 1;
                    stats.skipped.insert(self.names[id.0 as usize].clone());
                }
                Ok(placed.unwrap_or(false))
            },
        );
        // `FillLayerFeature.place` for the chunk: air at the layer's Y becomes the layer.
        // Fold into `result` so any error still restores caller terrain, stand-ins,
        // block entities, entities, and worker scratch before returning.
        let result = result
            .map_err(|e| GeneratorError::Stage("features", e.to_string()))
            .and_then(|()| {
                if !structures_only {
                    for layer in &self.top_layers {
                        layer
                            .place(
                                &mut world,
                                [
                                    center.x.wrapping_mul(16),
                                    0,
                                    center.z.wrapping_mul(16),
                                ],
                            )
                            .map_err(|e| {
                                GeneratorError::Stage("features", e.to_string())
                            })?;
                    }
                }
                Ok(())
            });
        let World {
            block_entities,
            entities,
            region: world_region,
            uniform_biomes,
            ..
        } = world;
        for terrain in world_region.into_chunks() {
            let index = region_index(center, terrain.position())
                .expect("region chunks are the 3×3 neighborhood");
            let standin = std::mem::replace(&mut region[index].terrain, terrain);
            standins.push(standin);
        }
        worker.decor_standins = standins;
        worker.decor_uniform_biomes = uniform_biomes;
        for (pos, nbt) in block_entities.into_pending_compounds() {
            let chunk = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
            if let Some(chunk) = region_index(center, chunk).and_then(|i| region.get_mut(i)) {
                chunk.block_entities.push((pos, nbt));
            }
        }
        // WorldGenRegion.addFreshEntity: into the chunk holding the position.
        for nbt in entities {
            let Some(at) = block_of(&nbt) else {
                continue;
            };
            let chunk = ChunkPos::new(at[0] >> 4, at[2] >> 4);
            if let Some(chunk) = region_index(center, chunk).and_then(|i| region.get_mut(i)) {
                chunk.entities.push(nbt);
            }
        }
        result?;
        stats.failed += structure_errors;
        region[4]
            .terrain
            .set_generation_stage(PreLightChunkStage::Features);
        region[4].set_decorated();
        Ok(stats)
    }
}

/// `a`, and `b` when it differs.
fn span<T: PartialEq>(a: T, b: T) -> (T, Option<T>) {
    let b = (a != b).then_some(b);
    (a, b)
}
const UNKNOWN_BIOME: u32 = u32::MAX;
const MIXED_BIOMES: u32 = u32::MAX - 1;
/// Biome sections per chunk in `uniform_biomes` for terrain `height`: one
/// owner for the resize in `decorate` and the count `World` keeps, so the
/// two cannot drift apart.
fn uniform_sections(height: i32) -> usize {
    (height / 16).max(0) as usize
}
/// Slot of `section` of region chunk `chunk_slot` in the chunk-major
/// `uniform_biomes`, or `None` when the section is out of range.
fn uniform_slot(chunk_slot: usize, sections: usize, section: usize) -> Option<usize> {
    (section < sections).then_some(chunk_slot * sections + section)
}
impl World<'_> {
    /// The biome of a biome section when all its quarts hold the same one
    /// (and its chunk has biomes); `None` when mixed or outside the region.
    fn uniform_section(&mut self, cx: i32, cz: i32, section: usize) -> Option<BiomeId> {
        // The kept section count and the shared chunk slot: no `len / 9`
        // division and no second copy of the 3×3 arithmetic per lookup
        // (`uniform_biome` asks up to eight sections per biome query).
        let slot = uniform_slot(self.chunk_slot(cx, cz)?, self.uniform_sections, section)?;
        if self.uniform_biomes[slot] == UNKNOWN_BIOME {
            let chunk = ChunkPos::new(cx, cz);
            let ready = self.region.chunk(cx, cz).is_ok_and(|c| {
                c.highest_generated_status() >= crate::chunk_status::ChunkStatus::Biomes
            });
            let values = self
                .biomes
                .chunk(chunk)
                .ok()
                .and_then(|c| c.section(section));
            self.uniform_biomes[slot] = match values {
                Some(values) if ready && values.iter().all(|b| *b == values[0]) => values[0].0,
                _ => MIXED_BIOMES,
            };
        }
        match self.uniform_biomes[slot] {
            MIXED_BIOMES => None,
            id => Some(BiomeId(id)),
        }
    }
    /// The region chunk slot of chunk `cx`, `cz` (as `uniform_section`):
    /// `region_index` is the one owner of the 3×3 arithmetic.
    fn chunk_slot(&self, cx: i32, cz: i32) -> Option<usize> {
        region_index(self.center, ChunkPos::new(cx, cz))
    }
    /// A block write at height `y` in region slot `slot` (from
    /// `region_write_slot`) may raise its chunk's heights up to y + 1.
    fn raise_floor_bound(&mut self, slot: usize, y: i32) {
        if let Some(bound) = &mut self.floor_bounds[slot] {
            *bound = (*bound).max(y.saturating_add(1));
        }
    }
    /// `floor_bounds` for chunk `cx`, `cz`, computed from its heightmap on
    /// first use; `None` outside the region or without the heightmap.
    fn floor_bound(&mut self, cx: i32, cz: i32) -> Option<i32> {
        let slot = self.chunk_slot(cx, cz)?;
        if self.floor_bounds[slot].is_none() {
            let map = self
                .region
                .chunk(cx, cz)
                .ok()?
                .heightmap(HeightmapType::OceanFloorWg)?;
            let mut bound = i32::MIN;
            for x in 0..16 {
                for z in 0..16 {
                    bound = bound.max(map.first_available(x, z).ok()?);
                }
            }
            self.floor_bounds[slot] = Some(bound);
        }
        self.floor_bounds[slot]
    }
    /// BiomeManager.getBiome without the zoom when every quart it can pick
    /// lies in biome sections of one and the same biome.
    fn uniform_biome(&mut self, [x, y, z]: [i32; 3]) -> Option<BiomeId> {
        let base = [x, y, z].map(|v| v.wrapping_sub(2) >> 2);
        let (bottom, top) = self.biome_quarts;
        let section = |q: i32| ((q.clamp(bottom, top) - bottom) >> 2) as usize;
        // The chunks and sections holding the quarts base..=base + 1.
        let (x0, x1) = span(base[0] >> 2, base[0].wrapping_add(1) >> 2);
        let (z0, z1) = span(base[2] >> 2, base[2].wrapping_add(1) >> 2);
        let (s0, s1) = span(section(base[1]), section(base[1].wrapping_add(1)));
        let found = self.uniform_section(x0, z0, s0)?;
        for cx in std::iter::once(x0).chain(x1) {
            for cz in std::iter::once(z0).chain(z1) {
                for s in std::iter::once(s0).chain(s1) {
                    if self.uniform_section(cx, cz, s)? != found {
                        return None;
                    }
                }
            }
        }
        Some(found)
    }
}
/// Advances a feature's random stream with no block storage; every write is
/// discarded. Placement modifiers still see the real biome and build bounds.
struct OriginWorld<'a> {
    air: BlockStateId,
    generation: WorldGenerationContext,
    biome_allows: &'a mut dyn FnMut([i32; 3]) -> bool,
}
impl FeatureWorld for OriginWorld<'_> {
    type Error = ();
    fn block(&mut self, _: [i32; 3]) -> Result<BlockStateId, ()> {
        Ok(self.air)
    }
    fn set_block(&mut self, _: [i32; 3], _: BlockStateId, _: i32) -> Result<bool, ()> {
        Ok(false)
    }
}
impl PlacementContext for OriginWorld<'_> {
    fn generation(&self) -> WorldGenerationContext {
        self.generation
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.generation.min_y)
    }
    fn height(&mut self, _: HeightmapType, _: i32, _: i32) -> Result<i32, PlacementQueryError> {
        Ok(self.generation.min_y + self.generation.height)
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.generation.min_y + self.generation.height - 1)
    }
    fn biome_allows_feature(
        &mut self,
        position: [i32; 3],
        _: FeatureIdentity,
    ) -> Result<bool, PlacementQueryError> {
        Ok((self.biome_allows)(position))
    }
}

/// WorldGenRegion-style view: reads anywhere in the 3×3 region, writes within
/// the FEATURES step's write radius, biome lookups through the biome zoom.
struct World<'a> {
    /// The region's full chunks as a `full_chunk_mask` bitmask.
    full: u16,
    block_entities: PendingBlockEntities,
    entities: Vec<velors_core::nbt::Compound>,
    level_random: &'a mut dyn super::structure::legacy::PieceRandom,
    structure_mobs: Option<Arc<dyn super::generator::StructureMobs>>,
    starts: Vec<Arc<super::structure::start::StructureStart>>,
    biome_names: &'a [Arc<str>],
    blocks: Option<&'a BlockBehavior>,
    region: TerrainRegion<'static, GenBlockStates>,
    /// Resident bulk-section reads/writes delegate to `bulk_section`, the
    /// single owner (ore veins, structure processors).
    bulk: BulkSectionCache,
    biomes: BiomeRegion<BiomeId>,
    zone: GenerationWriteZone,
    center: ChunkPos,
    /// Per biome section of the nine chunks (chunk-major): its one biome id,
    /// MIXED_BIOMES, or UNKNOWN_BIOME until first asked.
    uniform_biomes: Vec<u32>,
    /// Sections per chunk in `uniform_biomes` (`uniform_biomes.len() / 9`),
    /// kept from construction so `uniform_section` never divides.
    uniform_sections: usize,
    /// The quart Ys biome lookups clamp to (`BiomeChunk::quart_range`).
    biome_quarts: (i32, i32),
    decoration: &'a Decoration,
    temperatures: &'a mut [BiomeTemperature],
    behaviours: Option<&'a crate::level::Behaviours>,
    /// Inclusive minimum and exclusive maximum build height.
    build: (i32, i32),
    /// The tick capture `shape_update` passes to `updateShape`.
    shape_ticks: std::cell::RefCell<crate::level::Ticks>,
    /// `block_matches_tag`'s last tag and its states.
    last_tag: Option<(Box<str>, Option<Arc<BTreeSet<BlockStateId>>>)>,
    /// Per region chunk (X-major in Z rows, as `uniform_biomes`): a bound no
    /// OCEAN_FLOOR_WG first-available height in it exceeds, once asked.
    /// Heightmaps change only through this world's writes, which raise it.
    floor_bounds: [Option<i32>; 9],
    /// Reusable capture storage for shape updates in this decoration region.
    shape_capture: std::cell::RefCell<Vec<crate::level::ticks::CapturedTick>>,
}
/// Read-only `LevelAccess` view of the decoration region for
/// `BlockState.updateShape` (writes go through `World::set_block`).
struct ShapeLevel<'w, 'a> {
    world: &'w World<'a>,
    random: velors_core::random::LegacyRandom,
}
impl crate::level::BlockEntityNeighbors for ShapeLevel<'_, '_> {}
impl crate::level::LevelAccess for ShapeLevel<'_, '_> {
    fn block_state(&self, pos: BlockPos) -> BlockStateId {
        self.world
            .region
            .block([pos.x, pos.y, pos.z])
            .unwrap_or(BlockStateId(0))
    }
    fn set_raw(&mut self, _: BlockPos, _: BlockStateId) -> Option<BlockStateId> {
        None
    }
    fn is_loaded(&self, pos: BlockPos) -> bool {
        self.world.region.block([pos.x, pos.y, pos.z]).is_ok()
    }
    fn min_y(&self) -> i32 {
        self.world.build.0
    }
    fn max_y(&self) -> i32 {
        self.world.build.1
    }
    fn random(&mut self) -> &mut velors_core::random::LegacyRandom {
        &mut self.random
    }
    fn game_time(&self) -> i64 {
        0
    }
    /// The parts' `canSurvive` answer for `state` at `pos`, asked before the block's own rule
    /// exactly as the live game's level asks it: a mod's answer replaces the rule, so a feature
    /// and a hand placement agree (#17943).
    fn before_can_survive(&self, pos: BlockPos, state: BlockStateId, survives: &mut Option<bool>) {
        *survives = crate::native_worldgen_hooks::can_survive(state, [pos.x, pos.y, pos.z]);
    }
    /// The parts of the soil `ground`'s answer for the plant `state` above it, asked before the
    /// plant's own `mayPlaceOn`, as the live game's level asks it.
    fn before_can_sustain_plant(
        &self,
        state: BlockStateId,
        ground: BlockStateId,
        ground_pos: BlockPos,
        sustains: &mut Option<bool>,
    ) {
        *sustains = crate::native_worldgen_hooks::can_sustain_plant(
            state,
            ground,
            [ground_pos.x, ground_pos.y, ground_pos.z],
        );
    }
    /// The parts' `mayPlaceOn` answer for the plant `state` on `ground` at `ground_pos`, asked
    /// where the plant's own rule would be.
    fn before_may_place_on(
        &self,
        state: BlockStateId,
        ground: BlockStateId,
        ground_pos: BlockPos,
        may: &mut Option<bool>,
    ) {
        *may = crate::native_worldgen_hooks::may_place_on(
            state,
            ground,
            [ground_pos.x, ground_pos.y, ground_pos.z],
        );
    }
    /// Lighting has not run during FEATURES: the light engine has no data for
    /// these chunks, so sky light reads zero too (MushroomBlock.canSurvive).
    fn sky_light(&self, _: BlockPos) -> i32 {
        0
    }
}
impl World<'_> {
    /// `BlockState.updateShape` of the state at `pos` against `neighbor`.
    fn shape_update(
        &self,
        behaviours: &crate::level::Behaviours,
        state: BlockStateId,
        pos: [i32; 3],
        direction: Direction,
        neighbor_pos: [i32; 3],
        neighbor: BlockStateId,
    ) -> (BlockStateId, Vec<crate::level::ticks::CapturedTick>) {
        let mut level = ShapeLevel {
            world: self,
            random: velors_core::random::LegacyRandom::new(0),
        };
        // The ticks updateShape schedules (LeavesBlock re-measuring its
        // distance, waterlogged blocks' fluid) go to the proto chunks. While
        // capturing, scheduling leaves the rest of `Ticks` untouched, so the
        // region keeps one instead of building one per update.
        let mut ticks = self.shape_ticks.borrow_mut();
        ticks.capture = Some(std::mem::take(&mut *self.shape_capture.borrow_mut()));
        let updated = behaviours.update_shape(
            &mut level,
            &mut ticks,
            state,
            BlockPos::new(pos[0], pos[1], pos[2]),
            direction,
            BlockPos::new(neighbor_pos[0], neighbor_pos[1], neighbor_pos[2]),
            neighbor,
        );
        (updated, ticks.capture.take().unwrap_or_default())
    }
    /// Schedule ticks a shape update requested in the region's proto chunks.
    fn schedule_captured(
        &mut self,
        behaviours: &crate::level::Behaviours,
        mut ticks: Vec<crate::level::ticks::CapturedTick>,
    ) -> Result<(), PlacementQueryError> {
        let result = (|| {
            for t in &ticks {
                let at = [t.pos.x, t.pos.y, t.pos.z];
                if t.fluid {
                    if let Some(fluid) = crate::fluid::FluidKind::from_tick_id(t.kind) {
                        self.schedule_fluid_tick(at, fluid, t.delay)?;
                    }
                } else {
                    let state = behaviours
                        .table
                        .default_state(crate::level::BlockId(t.kind as u16));
                    self.schedule_block_tick(at, state, t.delay)?;
                }
            }
            Ok(())
        })();
        ticks.clear();
        *self.shape_capture.borrow_mut() = ticks;
        result
    }
}
impl DecorationWorld for World<'_> {
    type Error = RegionError;
    fn min_section_y(&mut self) -> Result<i32, RegionError> {
        Ok(self
            .region
            .min_y()
            .map_err(|_| RegionError::InvalidChunks)?
            >> 4)
    }
    /// Distinct biome ids in the chunk, ascending: owned by
    /// `BiomeChunk::present_ids`, not re-derived here.
    fn chunk_biomes(&mut self, chunk: ChunkPos) -> Result<Vec<BiomeId>, RegionError> {
        Ok(self
            .biomes
            .chunk(chunk)
            .map_err(RegionError::Biome)?
            .present_ids())
    }
    fn set_currently_generating(&mut self, _: Option<FeatureIdentity>) -> Result<(), RegionError> {
        Ok(())
    }
}
impl FeatureWorld for World<'_> {
    type Error = RegionError;
    #[inline]
    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, RegionError> {
        self.region.block(position)
    }
    fn scan_column(
        &mut self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, RegionError> {
        self.region.scan_column(position, step, limit, keep)
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, RegionError> {
        if !self
            .zone
            .contains_block(BlockPos::new(position[0], position[1], position[2]))
        {
            return Ok(false);
        }
        // ImposterProtoChunk(chunk, false): setBlockState, setBlockEntity,
        // removeBlockEntity and markPosForPostProcessing change nothing, and
        // WorldGenRegion.setBlock still answers true.
        let write = region_write_slot(self.full, self.center, position);
        if write.is_some_and(|(_, full)| full) {
            return Ok(true);
        }
        let old = self.region.set_block_worldgen(position, state)?;
        if let Some((slot, _)) = write {
            self.raise_floor_bound(slot, position[1]);
        }
        // ProtoChunk keeps a block entity that already exists when the same kind
        // of block is set again (a chest turning waterlogged); other changes drop it.
        if !self.block_entities.is_empty() && old != state {
            let registry = self.decoration.bindings.registry();
            let same = same_block(
                registry.state(old).map(|s| s.name.as_str()),
                registry.state(state).map(|s| s.name.as_str()),
            );
            if !same {
                self.block_entities
                    .remove(BlockPos::new(position[0], position[1], position[2]));
            }
        }
        // WorldGenRegion.setBlock: BlockState.getPostProcessPos unless UPDATE_KNOWN_SHAPE.
        if flags & 16 == 0 {
            let [x, y, z] = position;
            let mark = postprocess_mark(
                self.decoration.postprocess_self,
                self.decoration.postprocess_above,
                state,
                y,
            );
            if let Some(y) = mark {
                self.region
                    .chunk_mut(x >> 4, z >> 4)?
                    .mark_postprocessing(x, y, z);
            }
        }
        Ok(true)
    }
}
fn query(e: impl std::fmt::Display) -> PlacementQueryError {
    PlacementQueryError::Failed(e.to_string())
}
/// The blocks whose block entity is a `RandomizableContainer`: every
/// `RandomizableContainerBlockEntity` subclass (chest, trapped chest, barrel,
/// dispenser, dropper, hopper, shulker box, crafter) and the decorated pot, which
/// implements the interface on a plain `BlockEntity`. `RandomizableContainer`'s
/// `setBlockEntityLootTable` hands a loot table to those and to nothing else.
const RANDOMIZABLE_CONTAINERS: [&str; 25] = [
    "minecraft:chest",
    "minecraft:trapped_chest",
    "minecraft:barrel",
    "minecraft:dispenser",
    "minecraft:dropper",
    "minecraft:hopper",
    "minecraft:shulker_box",
    "minecraft:white_shulker_box",
    "minecraft:orange_shulker_box",
    "minecraft:magenta_shulker_box",
    "minecraft:light_blue_shulker_box",
    "minecraft:yellow_shulker_box",
    "minecraft:lime_shulker_box",
    "minecraft:pink_shulker_box",
    "minecraft:gray_shulker_box",
    "minecraft:light_gray_shulker_box",
    "minecraft:cyan_shulker_box",
    "minecraft:purple_shulker_box",
    "minecraft:blue_shulker_box",
    "minecraft:brown_shulker_box",
    "minecraft:green_shulker_box",
    "minecraft:red_shulker_box",
    "minecraft:black_shulker_box",
    "minecraft:crafter",
    "minecraft:decorated_pot",
];
/// Whether the block entity of a block with this canonical name is a
/// `RandomizableContainer`. Every worldgen caller places a chest today, so
/// the wider set is defensive. The caller canonicalises once and reuses
/// that spelling for the NBT id, instead of allocating it again here.
fn randomizable_container(canonical: &str) -> bool {
    RANDOMIZABLE_CONTAINERS.contains(&canonical)
}

/// `RandomizableContainer.setBlockEntityLootTable` for a world that keeps block
/// entities as NBT: the compound a randomizable container's block entity takes, or
/// None when the block there is not one. The seed is drawn only where vanilla draws
/// it, inside the `instanceof RandomizableContainer` branch.
fn loot_table_nbt(
    registry: &crate::registry::BlockRegistry,
    state: BlockStateId,
    table: &str,
    random: &mut impl velors_core::random::RandomSource,
) -> Option<velors_core::nbt::Compound> {
    loot_table_nbt_for(&registry.state(state)?.name, table, random)
}
/// [`loot_table_nbt`] for the block named `name`, for worlds that read the
/// block's name themselves (the live level's `LevelFeatureWorld`).
pub(crate) fn loot_table_nbt_for(
    name: &str,
    table: &str,
    random: &mut impl velors_core::random::RandomSource,
) -> Option<velors_core::nbt::Compound> {
    use velors_core::nbt::Tag;
    let canonical = canonical_name(name);
    if !randomizable_container(&canonical) {
        return None;
    }
    let mut nbt = velors_core::nbt::Compound::new();
    nbt.insert("id".into(), Tag::String(canonical.as_ref().into()));
    nbt.insert(
        "LootTable".into(),
        Tag::String(canonical_name(table).as_ref().into()),
    );
    nbt.insert("LootTableSeed".into(), Tag::Long(random.next_long()));
    Some(nbt)
}
/// `SpikeFeature.placeSpike`'s crystal as entity NBT: `EndCrystal` with its
/// beam target and invulnerability, `snapTo(position, yaw, 0)`.
pub(crate) fn end_crystal_nbt(
    position: [f64; 3],
    yaw: f32,
    beam_target: Option<[i32; 3]>,
    invulnerable: bool,
) -> velors_core::nbt::Compound {
    use velors_core::nbt::Tag;
    let mut nbt = velors_core::nbt::Compound::new();
    nbt.insert("id".into(), Tag::String("minecraft:end_crystal".into()));
    nbt.insert(
        "Pos".into(),
        Tag::List(position.iter().map(|v| Tag::Double(v.to_bits())).collect()),
    );
    nbt.insert(
        "Rotation".into(),
        Tag::List(vec![Tag::Float(yaw.to_bits()), Tag::Float(0)]),
    );
    nbt.insert("Invulnerable".into(), Tag::Byte(i8::from(invulnerable)));
    nbt.insert("ShowBottom".into(), Tag::Byte(1));
    if let Some(b) = beam_target {
        nbt.insert("beam_target".into(), Tag::IntArray(b.to_vec()));
    }
    nbt
}
/// A new End gateway's block entity after
/// `TheEndGatewayBlockEntity.setExitPosition(exit, exact)`.
pub(crate) fn end_gateway_exit_nbt(exit: [i32; 3], exact: bool) -> velors_core::nbt::Compound {
    use velors_core::nbt::Tag;
    let mut nbt = velors_core::nbt::Compound::new();
    nbt.insert("id".into(), Tag::String("minecraft:end_gateway".into()));
    nbt.insert("Age".into(), Tag::Long(0));
    nbt.insert("exit_portal".into(), Tag::IntArray(exit.to_vec()));
    if exact {
        nbt.insert("ExactTeleport".into(), Tag::Byte(1));
    }
    nbt
}
impl<'a> World<'a> {
    fn blocks(&self) -> Result<&'a BlockBehavior, PlacementQueryError> {
        self.blocks.ok_or(PlacementQueryError::Unavailable)
    }
}
/// Proto chunks hold no block entities, so dynamic shapes resolve to absent.
impl DynamicSupportWorld for World<'_> {
    type Error = PlacementQueryError;
    fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, PlacementQueryError> {
        Ok(None)
    }
    fn moving_piston_shape(
        &mut self,
        _: [i32; 3],
    ) -> Result<Option<VoxelShape>, PlacementQueryError> {
        Ok(None)
    }
}
impl DynamicCollisionWorld for World<'_> {
    fn shulker_collision_state(
        &mut self,
        _: [i32; 3],
    ) -> Result<Option<ShulkerCollisionState>, PlacementQueryError> {
        Ok(None)
    }
}
impl SurvivalWorld for World<'_> {
    fn fluid_state(&mut self, position: [i32; 3]) -> Result<FluidState, PlacementQueryError> {
        self.region.fluid_state(position)
    }
    /// Unlit generation chunks report no sky or block light.
    fn raw_brightness(&mut self, _: [i32; 3], _: i32) -> Result<i32, PlacementQueryError> {
        Ok(0)
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        self.region.block_state(position)
    }
}
impl PlacementContext for World<'_> {
    fn block_registry(&self) -> Option<&crate::registry::BlockRegistry> {
        Some(self.decoration.bindings.registry())
    }
    fn state_collision_empty(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            return Ok(behaviours.has_flag(
                state,
                crate::level::data::state_flags::COLLISION_EMPTY,
            ));
        }
        let collision = &self.blocks()?.collision;
        collision
            .collision_shape(self, state, position)
            .map(|shape| shape.is_empty())
            .map_err(query)
    }
    /// RandomizableContainer.setBlockEntityLootTable: only a container block that
    /// is actually there takes the table, and then it draws the loot seed.
    fn set_block_entity_loot_table(
        &mut self,
        position: [i32; 3],
        table: &str,
        random: &mut impl velors_core::random::RandomSource,
    ) -> Result<(), PlacementQueryError> {
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        let registry = self.decoration.bindings.registry();
        let Some(nbt) = loot_table_nbt(registry, state, table, random) else {
            return Ok(());
        };
        self.set_block_entity(position, nbt)
    }
    /// BeehiveDecorator: `getBlockEntity(pos, BEEHIVE)` then
    /// `storeBee(Occupant.create(ticks))` for each bee.
    fn store_beehive_occupants(
        &mut self,
        position: [i32; 3],
        ticks_in_hive: &[i32],
    ) -> Result<(), PlacementQueryError> {
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        let registry = self.decoration.bindings.registry();
        if !matches!(
            registry.state(state).map(|s| s.name.as_str()),
            Some("minecraft:bee_nest" | "minecraft:beehive")
        ) {
            return Ok(());
        }
        self.set_block_entity(position, super::tree::beehive_occupants(ticks_in_hive))
    }
    /// SpawnerBlockEntity.setEntityId: the next spawn data and no potentials.
    fn configure_spawner(
        &mut self,
        position: [i32; 3],
        entity: &str,
    ) -> Result<(), PlacementQueryError> {
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        let registry = self.decoration.bindings.registry();
        if registry.state(state).map(|s| s.name.as_str()) != Some("minecraft:spawner") {
            return Ok(());
        }
        self.set_block_entity(position, super::cave::dungeon_spawner_nbt(entity))
    }
    fn attachment_at(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            let n = direction.normal();
            let neighbour = self.region.block_state([
                position[0] + n[0],
                position[1] + n[1],
                position[2] + n[2],
            ])?;
            return Ok(behaviours.multiface_can_attach(neighbour, direction));
        }
        let blocks = self.blocks()?;
        blocks
            .survival
            .can_attach_to(self, position, direction)
            .map_err(query)
    }
    fn next_world_boolean(&mut self) -> Result<bool, PlacementQueryError> {
        Ok(self.level_random.boolean())
    }
    fn next_world_float(&mut self) -> Result<f32, PlacementQueryError> {
        Ok(self.level_random.float())
    }
    fn next_world_int(&mut self, bound: i32) -> Result<i32, PlacementQueryError> {
        Ok(self.level_random.int(bound))
    }
    fn block_survives(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            let mut level = ShapeLevel {
                world: self,
                random: velors_core::random::LegacyRandom::new(0),
            };
            let mut ticks = crate::level::Ticks::new(0);
            let pos = BlockPos::new(position[0], position[1], position[2]);
            return Ok(behaviours.can_survive(&mut level, &mut ticks, pos, state));
        }
        let blocks = self.blocks()?;
        blocks
            .survival
            .can_survive(self, state, position)
            .map_err(query)
    }
    fn face_sturdy(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.region.block_state(position)?;
        self.state_face_sturdy(state, position, direction)
    }
    fn state_face_sturdy(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        // Without the exported support tables, fall back to the gameplay
        // behaviour's empty-level sturdiness cache.
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            return Ok(behaviours.is_face_sturdy(state, direction));
        }
        let support = &self.blocks()?.support;
        support
            .is_face_sturdy(self, state, position, direction, SupportType::Full)
            .map_err(query)
    }
    fn center_sturdy(
        &mut self,
        position: [i32; 3],
        direction: Direction,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.region.block_state(position)?;
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            return Ok(behaviours.is_face_sturdy_center(state, direction));
        }
        let support = &self.blocks()?.support;
        support
            .is_face_sturdy(self, state, position, direction, SupportType::Center)
            .map_err(query)
    }
    fn can_occlude(&mut self, state: BlockStateId) -> Result<bool, PlacementQueryError> {
        if let Some(behaviours) = self.behaviours {
            return Ok(behaviours.has_flag(state, crate::level::data::state_flags::CAN_OCCLUDE));
        }
        let properties = &self.blocks()?.properties;
        // Borrow the registry name instead of cloning it per query.
        let name = &properties
            .registry()
            .state(state)
            .ok_or(PlacementQueryError::Unavailable)?
            .name;
        Ok(properties.definition(name).is_some_and(|d| d.can_occlude))
    }
    fn collision_full_block(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        if let (None, Some(behaviours)) = (self.blocks, self.behaviours) {
            return Ok(behaviours.full_collision(state));
        }
        let collision = &self.blocks()?.collision;
        let shape = collision
            .collision_shape(self, state, position)
            .map_err(query)?;
        let [nx, ny, nz] = shape.sizes();
        Ok(!shape.is_empty()
            && [Axis::X, Axis::Y, Axis::Z]
                .into_iter()
                .all(|axis| shape.min(axis) == 0.0 && shape.max(axis) == 1.0)
            && (0..nx).all(|x| {
                (0..ny).all(|y| (0..nz).all(|z| shape.is_full(x as i32, y as i32, z as i32)))
            }))
    }
    fn add_entity(
        &mut self,
        mut nbt: velors_core::nbt::Compound,
    ) -> Result<(), PlacementQueryError> {
        // The marker check first: entities without it (nearly all) pay no
        // `Arc` clone of the structure-mob finaliser.
        if nbt.contains_key(&"velors:finalize".into())
            && let Some(mobs) = self.structure_mobs.clone()
        {
            let at = block_of(&nbt).unwrap_or([0; 3]);
            let biome = self
                .biome_identity(at)
                .ok()
                .and_then(|b| self.biome_names.get(b.0 as usize))
                .map_or("", |n| &**n)
                .to_owned();
            let structures: Vec<String> = self
                .starts
                .iter()
                .filter(|s| s.pieces.iter().any(|p| p.bounding_box().is_inside(at)))
                .map(|s| s.name.clone())
                .collect();
            if mobs.finalize(&mut nbt, &biome, &structures, self.level_random) {
                nbt.remove(&"velors:finalize".into());
            }
        }
        self.entities.push(nbt);
        Ok(())
    }
    /// SpikeFeature.placeSpike: the crystal is a fresh entity of the region,
    /// saved with the chunk.
    fn spawn_end_crystal(
        &mut self,
        position: [f64; 3],
        yaw: f32,
        beam_target: Option<[i32; 3]>,
        invulnerable: bool,
    ) -> Result<(), PlacementQueryError> {
        self.add_entity(end_crystal_nbt(position, yaw, beam_target, invulnerable))
    }
    fn set_block_entity(
        &mut self,
        position: [i32; 3],
        nbt: velors_core::nbt::Compound,
    ) -> Result<(), PlacementQueryError> {
        self.block_entities.set_pending_at(
            BlockPos::new(position[0], position[1], position[2]),
            velors_core::nbt::Tag::Compound(nbt),
        );
        Ok(())
    }
    /// WorldGenRegion.getBlockEntity creates the gateway's block entity when the
    /// block is an End gateway; TheEndGatewayBlockEntity.setExitPosition.
    fn configure_end_gateway(
        &mut self,
        position: [i32; 3],
        exit: [i32; 3],
        exact: bool,
    ) -> Result<(), PlacementQueryError> {
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        let registry = self.decoration.bindings.registry();
        if registry.state(state).map(|s| s.name.as_str()) != Some("minecraft:end_gateway") {
            return Ok(());
        }
        self.set_block_entity(position, end_gateway_exit_nbt(exit, exact))
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        self.region.world_seed()
    }
    fn update_shape_at_face(
        &mut self,
        position: [i32; 3],
        direction: Direction,
        flags: i32,
    ) -> Result<(), PlacementQueryError> {
        let Some(behaviours) = self.behaviours else {
            return Ok(());
        };
        let n = direction.normal();
        let neighbor_pos = [position[0] + n[0], position[1] + n[1], position[2] + n[2]];
        let state = self.region.block(position).map_err(query)?;
        let neighbor = self.region.block(neighbor_pos).map_err(query)?;
        let (new_state, ticks) = self.shape_update(
            behaviours,
            state,
            position,
            direction,
            neighbor_pos,
            neighbor,
        );
        self.schedule_captured(behaviours, ticks)?;
        if new_state != state {
            self.set_block(position, new_state, flags & !1)
                .map_err(query)?;
        }
        let (new_neighbor, ticks) = self.shape_update(
            behaviours,
            neighbor,
            neighbor_pos,
            direction.opposite(),
            position,
            new_state,
        );
        self.schedule_captured(behaviours, ticks)?;
        if new_neighbor != neighbor {
            self.set_block(neighbor_pos, new_neighbor, flags & !1)
                .map_err(query)?;
        }
        Ok(())
    }
    fn update_from_neighbour_shapes(
        &mut self,
        position: [i32; 3],
        flags: i32,
    ) -> Result<(), PlacementQueryError> {
        let Some(behaviours) = self.behaviours else {
            return Ok(());
        };
        let state = self.region.block(position).map_err(query)?;
        // Block.UPDATE_SHAPE_ORDER.
        let mut new_state = state;
        for direction in [
            Direction::West,
            Direction::East,
            Direction::North,
            Direction::South,
            Direction::Down,
            Direction::Up,
        ] {
            let n = direction.normal();
            let neighbor_pos = [position[0] + n[0], position[1] + n[1], position[2] + n[2]];
            let neighbor = self.region.block(neighbor_pos).map_err(query)?;
            let (updated, ticks) = self.shape_update(
                behaviours,
                new_state,
                position,
                direction,
                neighbor_pos,
                neighbor,
            );
            self.schedule_captured(behaviours, ticks)?;
            new_state = updated;
        }
        if new_state != state {
            self.set_block(position, new_state, flags).map_err(query)?;
        }
        Ok(())
    }
    fn ensure_can_write(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        Ok(self
            .zone
            .contains_block(BlockPos::new(position[0], position[1], position[2])))
    }
    /// ProtoChunk.setBlockState: the section and the stage's heightmaps
    /// (nothing on a full chunk: ImposterProtoChunk(chunk, false)).
    fn set_chunk_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        let write = region_write_slot(self.full, self.center, position);
        if write.is_some_and(|(_, full)| full) {
            return Ok(());
        }
        self.region
            .set_block_worldgen(position, state)
            .map_err(|e| query(format!("{e:?}")))?;
        if let Some((slot, _)) = write {
            self.raise_floor_bound(slot, position[1]);
        }
        Ok(())
    }
    /// BulkSectionAccess read, owned by `bulk_section`: None outside the
    /// section range, cave/void air retained inside it.
    fn section_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<BlockStateId>, PlacementQueryError> {
        self.bulk
            .section_block(&self.region, position)
            .map_err(Into::into)
    }
    /// BulkSectionAccess write: section storage only, no heightmap updates.
    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        self.bulk.set_block(&mut self.region, position, state)?;
        Ok(())
    }
    /// Generation regions contain no entities.
    fn unobstructed_block(&mut self, _: [i32; 3]) -> Result<bool, PlacementQueryError> {
        Ok(true)
    }
    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        _drop_resources: bool,
    ) -> Result<bool, PlacementQueryError> {
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        if chunk.block_properties(state).is_air() {
            return Ok(false);
        }
        let air = self
            .decoration
            .bindings
            .registry()
            .default_state("minecraft:air")
            .ok_or(PlacementQueryError::Unavailable)?;
        self.set_block(position, air, 3).map_err(query)
    }
    fn biome_should_freeze(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
        require_edge: bool,
    ) -> Result<bool, PlacementQueryError> {
        let weather = self
            .decoration
            .weather
            .as_ref()
            .ok_or(PlacementQueryError::Unavailable)?;
        let settings = self.temperatures[biome.0 as usize].settings();
        if cannot_freeze_fast(settings, position[1], self.sea_level()?) {
            return Ok(false);
        }
        let mut temperature = std::mem::replace(
            &mut self.temperatures[biome.0 as usize],
            BiomeTemperature::new(settings),
        );
        let result = weather.should_freeze(self, &mut temperature, position, require_edge);
        self.temperatures[biome.0 as usize] = temperature;
        result
    }
    fn biome_should_snow(
        &mut self,
        biome: BiomeId,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        let weather = self
            .decoration
            .weather
            .as_ref()
            .ok_or(PlacementQueryError::Unavailable)?;
        let settings = self.temperatures[biome.0 as usize].settings();
        if cannot_snow_fast(settings, position[1], self.sea_level()?) {
            return Ok(false);
        }
        let mut temperature = std::mem::replace(
            &mut self.temperatures[biome.0 as usize],
            BiomeTemperature::new(settings),
        );
        let result = weather.should_snow(self, &mut temperature, position);
        self.temperatures[biome.0 as usize] = temperature;
        result
    }
    /// Lighting has not run during FEATURES; block light reads zero.
    fn block_brightness(&mut self, _: [i32; 3]) -> Result<i32, PlacementQueryError> {
        Ok(0)
    }
    fn fluid_state(&mut self, position: [i32; 3]) -> Result<FluidState, PlacementQueryError> {
        self.region.fluid_state(position)
    }
    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.sea_level()
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.region.schedule_fluid_tick(position, fluid, delay)
    }
    fn mark_postprocessing(&mut self, position: [i32; 3]) -> Result<(), PlacementQueryError> {
        self.region.mark_postprocessing(position)
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        self.region.water_at(position)
    }
    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.region.schedule_block_tick(position, block, delay)
    }
    fn noise_biome_is(&mut self, quart: [i32; 3], id: &str) -> Result<bool, PlacementQueryError> {
        // Read the stored quart directly. biome_identity applies the block-position zoom.
        let biome = self.region.noise_biome(&self.biomes, quart)?;
        let name = self
            .biome_names
            .get(biome.0 as usize)
            .ok_or_else(|| query("unknown biome in the generation palette"))?;
        Ok(name.as_ref() == id)
    }
    fn biome_identity(&mut self, position: [i32; 3]) -> Result<BiomeId, PlacementQueryError> {
        if let Some(biome) = self.uniform_biome(position) {
            return Ok(biome);
        }
        self.region
            .biome_at(
                &self.biomes,
                BlockPos::new(position[0], position[1], position[2]),
            )
            .copied()
            .map_err(Into::into)
    }
    fn biome_allows_feature(
        &mut self,
        position: [i32; 3],
        feature: FeatureIdentity,
    ) -> Result<bool, PlacementQueryError> {
        let biome = self.biome_identity(position)?;
        let bits = &self.decoration.biome_features[biome.0 as usize];
        let word = feature.0 as usize / 64;
        Ok(bits
            .get(word)
            .is_some_and(|w| w >> (feature.0 % 64) & 1 != 0))
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        self.region.block_state(position)
    }
    /// TerrainRegion::block_matches_tag (the region holds the same tag
    /// table), with the last tag's states kept: predicates ask one tag for
    /// many positions (environment scans), and the table is keyed by name.
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        let state = self.region.block(position)?;
        if self
            .last_tag
            .as_ref()
            .is_none_or(|(name, _)| **name != *tag)
        {
            let states = self.decoration.bindings.tags.get(tag).cloned();
            self.last_tag = Some((tag.into(), states));
        }
        let states = self
            .last_tag
            .as_ref()
            .and_then(|(_, states)| states.as_ref());
        Ok(states.is_some_and(|states| states.contains(&state)))
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.max_y()
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<LayerBlock, PlacementQueryError> {
        self.region.layer_block(position)
    }
    fn generation(&self) -> WorldGenerationContext {
        self.region.generation()
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.min_y()
    }
    fn height(&mut self, kind: HeightmapType, x: i32, z: i32) -> Result<i32, PlacementQueryError> {
        self.region.height(kind, x, z)
    }
    /// OreFeature's search for a column under its blob, without a trait call
    /// per column. Defers to `height` when a heightmap still has to be primed.
    fn any_height_at_least(
        &mut self,
        kind: HeightmapType,
        [x0, z0]: [i32; 2],
        size: i32,
        y: i32,
    ) -> Result<Option<bool>, PlacementQueryError> {
        let (x1, z1) = (x0.wrapping_add(size), z0.wrapping_add(size));
        if size < 0 || x1 < x0 || z1 < z0 {
            return Ok(None);
        }
        // Most ore attempts in To The Max's tall range sit above every
        // column: answered from the chunks' bounds without reading columns.
        if kind == HeightmapType::OceanFloorWg {
            let mut below = true;
            for cx in x0 >> 4..=x1 >> 4 {
                for cz in z0 >> 4..=z1 >> 4 {
                    below &= self.floor_bound(cx, cz).is_some_and(|bound| bound < y);
                }
            }
            if below {
                return Ok(Some(false));
            }
        }
        for cx in x0 >> 4..=x1 >> 4 {
            for cz in z0 >> 4..=z1 >> 4 {
                if !self
                    .region
                    .chunk(cx, cz)
                    .is_ok_and(|c| c.heightmap(kind).is_some())
                {
                    return Ok(None);
                }
            }
        }
        // Any column will do, so each chunk's part of the square is read
        // from its heightmap in one go.
        for cx in x0 >> 4..=x1 >> 4 {
            let xs = [x0.max(cx << 4) & 15, x1.min((cx << 4) + 15) & 15];
            for cz in z0 >> 4..=z1 >> 4 {
                let zs = [z0.max(cz << 4) & 15, z1.min((cz << 4) + 15) & 15];
                let map = self.region.chunk(cx, cz)?.heightmap(kind).unwrap();
                if map.any_first_available_at_least(xs, zs, y) {
                    return Ok(Some(true));
                }
            }
        }
        Ok(Some(false))
    }
}

/// The block an entity's `Pos` is in. A malformed `Pos` (short, not
/// doubles, or non-finite) has no block: defaulting the bad axes to 0
/// silently redistributed such an entity into the chunk holding the
/// origin instead of dropping it.
fn block_of(nbt: &velors_core::nbt::Compound) -> Option<[i32; 3]> {
    let Some(velors_core::nbt::Tag::List(p)) = nbt.get(&"Pos".into()) else {
        return None;
    };
    let mut block = [0; 3];
    for (axis, slot) in block.iter_mut().enumerate() {
        let Some(velors_core::nbt::Tag::Double(bits)) = p.get(axis) else {
            return None;
        };
        let value = f64::from_bits(*bits);
        if !value.is_finite() {
            return None;
        }
        *slot = value.floor() as i32;
    }
    Some(block)
}

/// Marks `feature` in a biome's feature bitset (one bit per feature identity).
fn set_feature_bit(bits: &mut Vec<u64>, feature: FeatureIdentity) {
    let word = feature.0 as usize / 64;
    if bits.len() <= word {
        bits.resize(word + 1, 0);
    }
    bits[word] |= 1 << (feature.0 % 64);
}
/// Vanilla 26.3 `Biome.shouldFreeze` / `warmEnoughToRain` /
/// `getHeightAdjustedTemperature` fast check: when `modifier == None` and `y`
/// is at or below `snow_line::height_cooling_start` (`sea_level + 17`), height
/// cooling is not applied, so temperature is identically `base_temperature`
/// (`>= 0.15_f32` is `false` for `< 0.15_f32` or `NaN`). Note `shouldFreeze`
/// intentionally ignores `has_precipitation`.
#[inline]
pub(crate) fn cannot_freeze_fast(
    settings: BiomeTemperatureSettings,
    y: i32,
    sea_level: i32,
) -> bool {
    settings.modifier == TemperatureModifier::None
        && settings.base_temperature >= 0.15_f32
        && y <= super::snow_line::height_cooling_start(sea_level)
}

/// Vanilla 26.3 `Biome.shouldSnow` checks
/// `getPrecipitationAt(pos, seaLevel) != Precipitation.SNOW`, which is always
/// false when `!has_precipitation` at every height in addition to the
/// `warmEnoughToRain` fast check.
#[inline]
pub(crate) fn cannot_snow_fast(settings: BiomeTemperatureSettings, y: i32, sea_level: i32) -> bool {
    !settings.has_precipitation || cannot_freeze_fast(settings, y, sea_level)
}

#[cfg(test)]
mod tests {
    use super::{
        BiomeTemperature, BiomeTemperatureSettings, BlockPos, ChunkPos, TemperatureModifier,
        block_of, cannot_freeze_fast, cannot_snow_fast, canonical_name, full_chunk_mask,
        loot_table_nbt, loot_table_nbt_for, mask_has_block, postprocess_mark, region_index,
        region_write_slot, same_block, uniform_sections, uniform_slot,
    };
    use crate::registry::BlockRegistry;
    use velors_core::random::{LegacyRandom, RandomSource};

    /// Air, a chest, a dispenser and a furnace: one randomizable container the
    /// worldgen callers place, three they do not, and one plain container.
    fn registry() -> &'static BlockRegistry {
        let names = [
            "minecraft:air",
            "minecraft:chest",
            "minecraft:dispenser",
            "minecraft:hopper",
            "minecraft:shulker_box",
            "minecraft:light_gray_shulker_box",
            "minecraft:crafter",
            "minecraft:decorated_pot",
            "minecraft:furnace",
            "minecraft:ender_chest",
        ];
        let rows: Vec<serde_json::Value> = names
            .iter()
            .map(|name| {
                serde_json::json!([name, name.ends_with("air"), false, "",
                    {"id": name, "properties": {}}])
            })
            .collect();
        let defaults: serde_json::Map<String, serde_json::Value> = (names.iter().enumerate())
            .map(|(i, name)| ((*name).to_owned(), serde_json::json!(i)))
            .collect();
        let facts = serde_json::json!({"states": rows, "defaults": defaults});
        let registry = BlockRegistry::from_facts_json(facts.to_string().as_bytes()).unwrap();
        Box::leak(Box::new(registry))
    }

    fn state(name: &str) -> crate::registry::BlockStateId {
        registry().default_state(name).unwrap()
    }

    /// `RandomizableContainer.setBlockEntityLootTable` hands the table to the block
    /// entity of any `RandomizableContainer`, not only the chests the two worldgen
    /// callers place today.
    #[test]
    fn a_randomizable_container_takes_a_loot_table() {
        for name in [
            "minecraft:chest",
            "minecraft:dispenser",
            "minecraft:hopper",
            "minecraft:shulker_box",
            "minecraft:light_gray_shulker_box",
            "minecraft:crafter",
            "minecraft:decorated_pot",
        ] {
            let mut random = LegacyRandom::new(4);
            let nbt = loot_table_nbt(
                registry(),
                state(name),
                "minecraft:chests/simple_dungeon",
                &mut random,
            )
            .unwrap_or_else(|| panic!("no loot table for {name}"));
            assert_eq!(
                nbt.get(&"id".into()),
                Some(&velors_core::nbt::Tag::String(name.into()))
            );
            assert_eq!(
                nbt.get(&"LootTable".into()),
                Some(&velors_core::nbt::Tag::String(
                    "minecraft:chests/simple_dungeon".into()
                ))
            );
            // The seed is the first long of the random: same seed, same draw.
            assert_eq!(
                nbt.get(&"LootTableSeed".into()),
                Some(&velors_core::nbt::Tag::Long(
                    LegacyRandom::new(4).next_long()
                ))
            );
        }
    }

    /// A block whose block entity is not a `RandomizableContainer` keeps no table,
    /// and the seed is not drawn for it.
    #[test]
    fn a_plain_container_takes_no_loot_table() {
        for name in [
            "minecraft:furnace",
            "minecraft:ender_chest",
            "minecraft:air",
        ] {
            let mut random = LegacyRandom::new(4);
            assert!(
                loot_table_nbt(
                    registry(),
                    state(name),
                    "minecraft:chests/simple_dungeon",
                    &mut random
                )
                .is_none(),
                "{name}"
            );
            assert_eq!(
                random.next_long(),
                LegacyRandom::new(4).next_long(),
                "{name}"
            );
        }
    }

    /// Bare Bedrock spellings resolve to the canonical container/table ids;
    /// a foreign namespace is never guessed vanilla and draws no seed.
    #[test]
    fn bare_bedrock_container_names_take_a_loot_table() {
        assert_eq!(canonical_name("chest"), "minecraft:chest");
        assert_eq!(canonical_name(":chest"), "minecraft:chest");
        assert_eq!(canonical_name("custom:chest"), "custom:chest");
        let mut random = LegacyRandom::new(4);
        let nbt = loot_table_nbt_for("chest", "chests/simple_dungeon", &mut random).unwrap();
        assert_eq!(
            nbt.get(&"id".into()),
            Some(&velors_core::nbt::Tag::String("minecraft:chest".into()))
        );
        assert_eq!(
            nbt.get(&"LootTable".into()),
            Some(&velors_core::nbt::Tag::String(
                "minecraft:chests/simple_dungeon".into()
            ))
        );
        let mut random = LegacyRandom::new(4);
        assert!(
            loot_table_nbt_for("custom:chest", "chests/simple_dungeon", &mut random).is_none()
        );
        assert_eq!(random.next_long(), LegacyRandom::new(4).next_long());
    }

    /// A namespaced spelling is its own canonical form, valid or not, so
    /// `canonical_name` borrows it instead of parsing and allocating on
    /// every named-feature lookup; only a bare or empty-namespace id
    /// allocates the `minecraft:` form. The borrowed spellings keep the
    /// exact strings the parse-and-keep-as-written form produced.
    #[test]
    fn a_namespaced_name_is_borrowed_unchanged() {
        use std::borrow::Cow;
        for name in [
            "minecraft:chest",
            "custom:chest",
            "minecraft:chests/simple_dungeon",
            // Invalid spellings: kept as written, never guessed vanilla.
            "Minecraft:Chest",
            "..:chest",
            "minecraft:",
            "a:b:c",
            "minecraft:chest ",
        ] {
            assert!(
                matches!(canonical_name(name), Cow::Borrowed(borrowed) if borrowed == name),
                "{name}"
            );
        }
        for name in ["chest", ":chest"] {
            assert!(
                matches!(canonical_name(name), Cow::Owned(ref owned) if owned == "minecraft:chest"),
                "{name}"
            );
        }
    }

    /// Out-of-region chunks have no slot instead of aliasing into a wrong
    /// in-region chunk (dx=3, dz=-1 used to compute the centre slot).
    #[test]
    fn region_index_refuses_outside_the_3x3() {
        let center = ChunkPos::new(10, -7);
        assert_eq!(region_index(center, center), Some(4));
        assert_eq!(region_index(center, ChunkPos::new(9, -8)), Some(0));
        assert_eq!(region_index(center, ChunkPos::new(11, -6)), Some(8));
        assert_eq!(region_index(center, ChunkPos::new(13, -8)), None);
        assert_eq!(region_index(center, ChunkPos::new(10, -4)), None);
        assert_eq!(region_index(center, ChunkPos::new(7, -7)), None);
    }

    /// The full-chunk bitmask answers exactly the old position scan: every
    /// block of a full chunk (negative coordinates included), no block of a
    /// non-full or out-of-region chunk — in particular no aliasing of the
    /// chunk two east of the centre onto a full centre slot.
    #[test]
    fn full_chunk_mask_matches_the_position_scan() {
        let center = ChunkPos::new(-2, 3);
        let full = [ChunkPos::new(-3, 2), center, ChunkPos::new(-1, 4)];
        let mask = full_chunk_mask(center, full);
        // Out-of-region positions set no bit.
        assert_eq!(full_chunk_mask(center, [ChunkPos::new(0, 3)]), 0);
        for cx in center.x - 3..=center.x + 3 {
            for cz in center.z - 3..=center.z + 3 {
                for (x, z) in [(cx * 16, cz * 16), (cx * 16 + 15, cz * 16 + 15)] {
                    assert_eq!(
                        mask_has_block(mask, center, [x, 64, z]),
                        full.contains(&ChunkPos::new(cx, cz)),
                        "block ({x}, {z})"
                    );
                }
            }
        }
        assert_eq!(full_chunk_mask(center, []), 0);
        assert!(!mask_has_block(0, center, [center.x * 16, 0, center.z * 16]));
    }

    /// The one slot computation on the write path answers exactly what the
    /// two it replaced did: the slot `raise_floor_bound` indexed
    /// `floor_bounds` with, and the full-chunk refusal `mask_has_block`
    /// gave — negative coordinates and out-of-region blocks (no slot, even
    /// with every mask bit set, so no aliasing onto a full centre) included.
    #[test]
    fn region_write_slot_matches_the_two_answers_it_replaced() {
        let center = ChunkPos::new(-2, 3);
        let full = [ChunkPos::new(-3, 2), center, ChunkPos::new(-1, 4)];
        let mask = full_chunk_mask(center, full);
        for cx in center.x - 3..=center.x + 3 {
            for cz in center.z - 3..=center.z + 3 {
                for (x, z) in [(cx * 16, cz * 16), (cx * 16 + 15, cz * 16 + 15)] {
                    let position = [x, 64, z];
                    assert_eq!(
                        region_write_slot(mask, center, position),
                        region_index(center, ChunkPos::new(cx, cz))
                            .map(|slot| (slot, mask_has_block(mask, center, position))),
                        "block ({x}, {z})"
                    );
                }
            }
        }
        // Every bit set still gives an out-of-region write no slot to raise.
        assert_eq!(
            region_write_slot(0x1ff, center, [(center.x + 2) * 16, 64, center.z * 16]),
            None
        );
        assert_eq!(
            region_write_slot(0x1ff, center, [center.x * 16, 64, center.z * 16]),
            Some((4, true))
        );
        assert_eq!(
            region_write_slot(0, center, [center.x * 16, 64, center.z * 16]),
            Some((4, false))
        );
    }

    #[test]
    fn warm_biome_shortcuts_match_vanilla_temperature_and_precipitation_thresholds() {
        use super::super::biome_temperature::Precipitation;

        let sea_level = 63;
        let temperatures = [
            -1.0_f32,
            0.0_f32,
            0.15_f32.next_down(),
            0.15_f32,
            0.15_f32.next_up(),
            0.2_f32,
            0.8_f32,
            2.0_f32,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        let heights = [
            sea_level - 10,
            sea_level + 16,
            sea_level + 17,
            sea_level + 18,
            256,
        ];
        for &base_temperature in &temperatures {
            for modifier in [TemperatureModifier::None, TemperatureModifier::Frozen] {
                for has_precipitation in [false, true] {
                    let settings = BiomeTemperatureSettings {
                        base_temperature,
                        modifier,
                        has_precipitation,
                        downfall: 0.5,
                    };
                    let mut temp = BiomeTemperature::new(settings);
                    for &y in &heights {
                        let skip_freeze = cannot_freeze_fast(settings, y, sea_level);
                        let skip_snow = cannot_snow_fast(settings, y, sea_level);
                        for (x, z) in [(0, 0), (17, -29), (-113, 64)] {
                            let pos = BlockPos::new(x, y, z);
                            let warm = temp.warm_enough_to_rain(pos, sea_level);
                            let snows =
                                temp.precipitation_at(pos, sea_level) == Precipitation::Snow;
                            if skip_freeze {
                                assert!(
                                    warm,
                                    "cannot_freeze_fast skipped cold pos ({x},{y},{z}) for {settings:?}"
                                );
                            }
                            if skip_snow {
                                assert!(
                                    !snows,
                                    "cannot_snow_fast skipped snowy pos ({x},{y},{z}) for {settings:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
        // Above sea_level + 17, a biome with base_temperature = 0.2_f32 cools below
        // 0.15_f32 and must NOT take the warm shortcut.
        let mountain = BiomeTemperatureSettings {
            base_temperature: 0.2_f32,
            modifier: TemperatureModifier::None,
            has_precipitation: true,
            downfall: 0.5,
        };
        assert!(!cannot_freeze_fast(mountain, 256, sea_level));
        assert!(!cannot_snow_fast(mountain, 256, sea_level));
        assert!(
            !BiomeTemperature::new(mountain)
                .warm_enough_to_rain(BlockPos::new(0, 256, 0), sea_level)
        );

        // Dry cold biomes can still freeze water (shouldFreeze ignores has_precipitation),
        // whereas shouldSnow always returns false when !has_precipitation.
        let dry_cold = BiomeTemperatureSettings {
            base_temperature: -0.5_f32,
            modifier: TemperatureModifier::None,
            has_precipitation: false,
            downfall: 0.0,
        };
        assert!(!cannot_freeze_fast(dry_cold, sea_level, sea_level));
        assert!(cannot_snow_fast(dry_cold, sea_level, sea_level));
        assert!(cannot_snow_fast(dry_cold, 256, sea_level));
    }

    /// A well-formed `Pos` floors per axis (negatives included); a malformed
    /// one has no block instead of defaulting its bad axes to 0, which used
    /// to redistribute the entity into the origin chunk.
    #[test]
    fn a_malformed_entity_pos_has_no_block() {
        use velors_core::nbt::{Compound, Tag};
        let pos = |values: Vec<Tag>| {
            let mut nbt = Compound::new();
            nbt.insert("Pos".into(), Tag::List(values));
            nbt
        };
        let doubles = |values: [f64; 3]| {
            pos(values
                .iter()
                .map(|v| Tag::Double(v.to_bits()))
                .collect())
        };
        assert_eq!(
            block_of(&doubles([-0.5, 64.9, -17.0])),
            Some([-1, 64, -17])
        );
        // Missing, short, mistyped, and non-finite positions are refused.
        assert_eq!(block_of(&Compound::new()), None);
        assert_eq!(
            block_of(&pos(vec![Tag::Double(1.0f64.to_bits())])),
            None
        );
        assert_eq!(
            block_of(&pos(vec![
                Tag::Double(1.0f64.to_bits()),
                Tag::String("64".into()),
                Tag::Double(1.0f64.to_bits()),
            ])),
            None
        );
        assert_eq!(block_of(&doubles([f64::NAN, 64.0, 0.0])), None);
        assert_eq!(block_of(&doubles([0.0, f64::INFINITY, 0.0])), None);
    }

    /// The kept section count and slot keep the old chunk-major layout
    /// (`chunk * (len / 9) + section`) exactly, boundaries included, so
    /// dropping the per-lookup division changes no cached answer.
    #[test]
    fn uniform_biome_slots_keep_the_chunk_major_layout() {
        assert_eq!(uniform_sections(-16), 0);
        assert_eq!(uniform_sections(0), 0);
        assert_eq!(uniform_sections(15), 0);
        assert_eq!(uniform_sections(16), 1);
        assert_eq!(uniform_sections(384), 24);
        assert_eq!(9 * uniform_sections(384), 216);
        for chunk in 0..9 {
            assert_eq!(uniform_slot(chunk, 24, 0), Some(chunk * 24));
            assert_eq!(uniform_slot(chunk, 24, 23), Some(chunk * 24 + 23));
            assert_eq!(uniform_slot(chunk, 24, 24), None);
        }
        assert_eq!(uniform_slot(4, 0, 0), None);
        assert_eq!(uniform_slot(4, 1, 0), Some(4));
    }

    /// Only two registered states with one name are the same block; an
    /// unregistered state (`None`) never matches, not even another `None`,
    /// so its block entity is not kept across the replacement.
    #[test]
    fn an_unregistered_state_is_never_the_same_block() {
        assert!(same_block(
            Some("minecraft:chest"),
            Some("minecraft:chest")
        ));
        assert!(!same_block(
            Some("minecraft:chest"),
            Some("minecraft:barrel")
        ));
        assert!(!same_block(None, None));
        assert!(!same_block(None, Some("minecraft:chest")));
        assert!(!same_block(Some("minecraft:chest"), None));
    }

    /// The fixed post-process sets keep the old `Vec` scan's answers: self
    /// marks its own Y and wins over above, above marks Y + 1 wrapping, and
    /// a `None` slot (a name the registry lacks) matches no written state —
    /// not even state 0, which a sentinel encoding would have claimed.
    #[test]
    fn postprocess_mark_keeps_self_above_and_missing_answers() {
        use super::BlockStateId;
        let self_states = [Some(BlockStateId(3)), None];
        let above_states = [Some(BlockStateId(3)), Some(BlockStateId(4))];
        assert_eq!(
            postprocess_mark(self_states, above_states, BlockStateId(3), 64),
            Some(64)
        );
        assert_eq!(
            postprocess_mark(self_states, above_states, BlockStateId(4), i32::MAX),
            Some(i32::MIN)
        );
        assert_eq!(
            postprocess_mark(self_states, above_states, BlockStateId(5), 64),
            None
        );
        assert_eq!(
            postprocess_mark([None, None], [None, None], BlockStateId(0), 64),
            None
        );
    }
}
