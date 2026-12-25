//! Seed-independent registry resources and their load boundary.
//!
//! Bedrock boundary: stored resource ids are canonical `minecraft:` ids,
//! but Bedrock callers spell them bare (`plains`), empty-namespaced
//! (`:plains`) or, for tags, `#plains`-style. `canonical_id` below is the
//! single owner of that spelling resolution for every lookup in this
//! module: an exact stored key always wins, a foreign namespace is never
//! guessed vanilla, and an empty id resolves to nothing.
use super::super::biome::BiomeColors;
use super::super::biome_source::BiomeSourceDefinition;
use super::*;
/// Feature resources for the FEATURES status, keyed by resource identifier.
pub(in crate::worldgen) struct FeatureResources {
    pub(in crate::worldgen) features: BTreeMap<String, String>,
    pub(in crate::worldgen) placed: BTreeMap<String, String>,
    pub(in crate::worldgen) feature_tags: BTreeMap<String, String>,
    pub(in crate::worldgen) fluid_tags: BTreeMap<String, Vec<String>>,
    pub(in crate::worldgen) state_providers: BTreeMap<String, String>,
    /// Block properties, support, collision and survival for placement checks.
    pub(in crate::worldgen) blocks: Option<super::super::generator_blocks::BlockBehavior>,
    /// Property/placement tables derived from the prepared behaviours
    /// when the bundle has no exported `blocks/` tables. Decoration and
    /// live features bind state providers from this; survival/support/
    /// collision queries then answer from the behaviours themselves.
    pub(in crate::worldgen) derived: Option<DerivedBlocks>,
}

/// The derived half of [`FeatureResources::derived`].
pub(in crate::worldgen) struct DerivedBlocks {
    pub(in crate::worldgen) properties:
        crate::block_properties::BlockPropertiesRegistry<'static>,
    pub(in crate::worldgen) double_plants: BTreeSet<String>,
    pub(in crate::worldgen) mossy_carpets: BTreeSet<String>,
}

/// Raw structure, structure-set and template-pool resources.
pub(in crate::worldgen) struct StructureBundles {
    pub(in crate::worldgen) structures: BTreeMap<String, String>,
    pub(in crate::worldgen) sets: BTreeMap<String, String>,
    pub(in crate::worldgen) pools: BTreeMap<String, String>,
}

type RegistryNames = BTreeSet<String>;
type RegistryDecoder = fn(&GeneratorData) -> Option<RegistryNames>;
type RegistryCache = BTreeMap<&'static str, (OnceLock<Option<RegistryNames>>, RegistryDecoder)>;

/// Seed-independent generation resources, loaded once and shared by every
/// generator. Biome identities are indices into the sorted biome registry.
pub struct GeneratorData {
    pub(super) registry: &'static BlockRegistry,
    pub(super) states: GenBlockStates,
    pub(super) integers: BTreeSet<(String, String)>,
    pub(super) noises: BTreeMap<String, String>,
    pub(super) densities: BTreeMap<String, String>,
    pub(super) rules: BTreeMap<String, String>,
    pub(super) settings: BTreeMap<String, String>,
    pub(super) presets: BTreeMap<String, String>,
    pub(super) world_presets: BTreeMap<String, String>,
    /// Data packs' level stems (`dimension/<id>.json`), by dimension id:
    /// they replace the world preset's.
    pub(super) dimensions: BTreeMap<String, String>,
    /// Data packs' dimension types (`dimension_type/<id>.json`), by id:
    /// they replace the vanilla ones' build ranges.
    pub(super) dimension_types: BTreeMap<String, String>,
    /// What loading the data packs' entries left out, for the log.
    pub(super) warnings: Vec<String>,
    pub(super) conditions: MaterialConditionRegistry,
    pub(super) source_catalog: BiomeSourceCatalog,
    pub(super) biome_names: Vec<Arc<str>>,
    pub(super) biome_ids: BTreeMap<String, BiomeId>,
    pub(super) biome_json: Vec<String>,
    pub(super) temperatures: Vec<BiomeTemperatureSettings>,
    /// Velors's `BiomeSpecialEffects` colors per biome, decoded from the
    /// same biome JSON as `temperatures` (single owner: `biome::BiomeColors`).
    pub(super) biome_colors: Vec<BiomeColors>,
    pub(super) biome_carvers: Vec<Vec<Arc<WorldCarver>>>,
    carvers: CarverCatalog,
    accepted_registries: OnceLock<RegistryCache>,
    decoded_structures: OnceLock<Option<super::super::structure::start::StructureRegistry>>,
    pub(super) carving_blocks: CarvingBlocks,
    pub(in crate::worldgen) block_tags: BTreeMap<String, Vec<String>>,
    /// `block_tags` bound to block states, once for the feature bindings of
    /// decoration, structures and live features (`feature_block_bindings`).
    pub(super) bound_block_tags: std::sync::OnceLock<super::super::block_feature::BoundBlockTags>,
    pub(in crate::worldgen) biome_tags: BTreeMap<String, Vec<String>>,
    pub(in crate::worldgen) feature_resources: Option<FeatureResources>,
    /// Templates, processor lists and per-state template transforms.
    pub(in crate::worldgen) structures: Option<Arc<super::super::structure::StructureResources>>,
    pub(in crate::worldgen) structure_resources: Option<StructureBundles>,
    /// Block shape-update behaviour (`block-behaviours.json` next to the
    /// worldgen directory) for template placement's neighbor updates.
    pub(in crate::worldgen) behaviours: Option<Arc<crate::level::Behaviours>>,
    /// Concentric ring positions by seed and dimension generator (see
    /// `rings_for`), most recent last.
    pub(super) ring_cache: Mutex<Vec<RingCacheEntry>>,
    /// Placed-feature decoration by biome source (see `decoration_for`),
    /// most recent last.
    pub(super) decorations: Mutex<Vec<(String, DecorationSlot)>>,
    /// What `BlendingData` asks of the blocks of an old chunk, by state.
    pub(super) old_chunk_facts: OnceLock<OldChunkFacts>,
}
/// `BlendingData.isGround` and `SURFACE_BLOCKS`, by block state id.
pub(super) struct OldChunkFacts {
    ground: Vec<bool>,
    surface: Vec<bool>,
}
type RingCacheEntry = (
    (i64, String),
    Arc<OnceLock<super::super::structure::start::Rings>>,
);
/// Generators whose ring positions are kept: the dimensions of a few worlds.
pub(super) const RING_CACHE_LIMIT: usize = 8;
type DecorationSlot =
    Arc<OnceLock<Result<Option<Arc<super::super::generator_decoration::Decoration>>, String>>>;
/// Biome sources whose decoration is kept: the three dimensions and a spare.
const DECORATION_CACHE_LIMIT: usize = 4;
type Bundle = BTreeMap<String, String>;
/// Canonical form of a possibly bare Bedrock resource id (see module docs).
fn canonical_id(name: &str) -> Option<String> {
    let name = name.strip_prefix('#').unwrap_or(name);
    match name.split_once(':') {
        Some(("", path)) if !path.is_empty() => Some(format!("minecraft:{path}")),
        Some((namespace, path)) if !namespace.is_empty() && !path.is_empty() => {
            Some(name.to_owned())
        }
        Some(_) => None,
        None if !name.is_empty() => Some(format!("minecraft:{name}")),
        None => None,
    }
}
/// Exact-key-first lookup of a possibly bare id in a stored bundle.
fn bundle_get<'a>(bundle: &'a Bundle, name: &str) -> Option<&'a String> {
    bundle
        .get(name)
        .or_else(|| canonical_id(name).and_then(|id| bundle.get(&id)))
}
/// Most-recent-last cache slot shared by the ring and decoration caches:
/// a hit moves to the back, a miss is built by `make`, and the oldest
/// entry is evicted past `limit`.
fn lru_slot<K: PartialEq, V: Clone>(
    cache: &mut Vec<(K, V)>,
    key: K,
    limit: usize,
    make: impl FnOnce() -> V,
) -> V {
    let value = match cache.iter().position(|(k, _)| *k == key) {
        Some(i) => cache.remove(i).1,
        None => make(),
    };
    if cache.len() >= limit {
        cache.remove(0);
    }
    cache.push((key, value.clone()));
    value
}
/// The bundle `name` with the data packs' entries over it.
fn read_bundle(
    dir: &Path,
    overrides: &WorldgenOverrides,
    name: &str,
) -> Result<Bundle, GeneratorError> {
    let path = dir.join(format!("{name}.json"));
    let text =
        fs::read_to_string(&path).map_err(|e| resource(format!("{}: {e}", path.display())))?;
    Ok(overrides.apply(name, serde_json::from_str(&text)?))
}
fn read_optional_bundle(
    dir: &Path,
    overrides: &WorldgenOverrides,
    name: &str,
) -> Result<Option<Bundle>, GeneratorError> {
    if dir.join(format!("{name}.json")).exists() {
        read_bundle(dir, overrides, name).map(Some)
    } else {
        Ok(None)
    }
}
/// The tags of the bundle `name`, the data packs' tag files after the
/// prepared ones. A tag naming what is not there fails on its own, as
/// vanilla's TagLoader leaves it out. Without packs the prepared tags must
/// all resolve; with them (a pack's tag can also break a prepared tag that
/// includes it), each failed tag goes into `dropped` for the log. A tag
/// file that does not decode, prepared or from a pack, is likewise skipped
/// into `dropped`, naming its source and tag, instead of aborting the
/// build: one malformed file cannot stop the remaining ones loading.
pub(super) fn build_tags(
    raw: &Bundle,
    overrides: &WorldgenOverrides,
    name: &str,
    dropped: &mut Vec<String>,
    known: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<String>>, GeneratorError> {
    let mut definitions = TagDefinitions::default();
    for (tag, json) in raw {
        // A malformed prepared file is skipped, not fatal, as in vanilla's
        // `TagLoader.load`. `apply_json` decodes before applying, so a
        // codec-rejected file leaves at most the empty tag it created and
        // a syntax-rejected one leaves none; the no-packs unresolved check
        // below then only sees tags other prepared tags require.
        if let Err(e) = definitions.apply_json(tag, "vanilla", json) {
            dropped.push(format!("{name}: tag {tag} from vanilla skipped: {e}"));
        }
    }
    let mut has_pack_layers = false;
    for (id, pack, json) in overrides.tags(name) {
        has_pack_layers = true;
        // A malformed layer is skipped, not fatal. `apply_json` decodes the
        // file before applying it, so a skipped `replace` layer cannot
        // clear entries earlier layers contributed.
        if let Err(e) = definitions.apply_json(id, pack, json) {
            dropped.push(format!("{name}: pack {pack} tag {id} skipped: {e}"));
        }
    }
    let built = definitions
        .build(|id, _| known(id).then(|| id.to_owned()))
        .map_err(|e| resource(format!("tags: {e:?}")))?;
    if !has_pack_layers && !built.missing.is_empty() {
        return Err(resource(format!(
            "unresolved tag entries in {:?}",
            built.missing.keys().collect::<Vec<_>>()
        )));
    }
    for (tag, entries) in &built.missing {
        dropped.push(format!(
            "{name}: tag {tag} names what is missing: {}",
            entries
                .iter()
                .map(|e| format!("{:?} ({})", e.entry, e.source))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(built.tags)
}
impl DerivedBlocks {
    fn from_behaviours(
        registry: &'static BlockRegistry,
        behaviours: &crate::level::Behaviours,
    ) -> Result<Self, GeneratorError> {
        use crate::level::{BlockId, classes::Class};
        let properties =
            crate::block_properties::BlockPropertiesRegistry::from_behaviours(
                registry, behaviours,
            )
            .map_err(|e| resource(format!("derived block properties: {e}")))?;
        let mut double_plants = BTreeSet::new();
        let mut mossy_carpets = BTreeSet::new();
        for index in 0..behaviours.table.block_count() {
            let block = BlockId(index as u16);
            let data = behaviours.block_data(block);
            let name = behaviours.table.info(block).name.to_string();
            if data.is(Class::DoublePlant) {
                double_plants.insert(name.clone());
            }
            if data.is(Class::MossyCarpet) {
                mossy_carpets.insert(name);
            }
        }
        Ok(Self {
            properties,
            double_plants,
            mossy_carpets,
        })
    }
}
impl GeneratorData {
    /// Load a worldgen bundle directory. Required files are JSON objects mapping
    /// resource identifiers to the resource's JSON text: `noises`, `densities`,
    /// `rules` (material rules), `conditions` (material conditions), `settings`
    /// (noise settings), `carvers`, `biomes`, `biome_tags`, `block_tags`,
    /// `world_presets`; `block_flags.json` is an array of `[is_air, has_fluid]`
    /// per registry state. Multi-noise tables come from `presets.json`
    /// (quantized) or `biome_parameters/<name>.json` data-generator reports.
    /// Optional decoration inputs: `features`, `placed_features`,
    /// `feature_tags`, `fluid_tags`, `state_providers` and the Java-exported
    /// block behavior files in `blocks/` (see `generator_blocks`). Integer block properties are derived from
    /// the registry: properties whose every value is a decimal integer.
    pub fn load(dir: &Path, registry: &'static BlockRegistry) -> Result<Arc<Self>, GeneratorError> {
        Self::load_with(dir, registry, &WorldgenOverrides::default())
    }
    /// `load` with the prepared-resources directory beside the bundle:
    /// the block behaviours live there (`block-behaviours.json` and
    /// friends), not in the bundle's parent. Production java-engine
    /// callers pass it; without it only the legacy parent layout is read.
    pub fn load_with_resources(
        dir: &Path,
        resources_dir: &Path,
        registry: &'static BlockRegistry,
    ) -> Result<Arc<Self>, GeneratorError> {
        Self::load_inner(
            dir,
            Some(resources_dir),
            registry,
            &WorldgenOverrides::default(),
        )
    }
    /// `load` with a world's data packs over the bundles (see `overrides`).
    pub fn load_with(
        dir: &Path,
        registry: &'static BlockRegistry,
        ov: &WorldgenOverrides,
    ) -> Result<Arc<Self>, GeneratorError> {
        Self::load_inner(dir, None, registry, ov)
    }
    fn load_inner(
        dir: &Path,
        resources_dir: Option<&Path>,
        registry: &'static BlockRegistry,
        ov: &WorldgenOverrides,
    ) -> Result<Arc<Self>, GeneratorError> {
        let mut warnings = Vec::new();
        let flags: Vec<(bool, bool)> =
            serde_json::from_str(&fs::read_to_string(dir.join("block_flags.json"))?)?;
        if flags.len() != registry.len() {
            return Err(resource("block_flags.json does not match the registry"));
        }
        let block_tags = build_tags(
            &read_bundle(dir, ov, "block_tags")?,
            ov,
            "block_tags",
            &mut warnings,
            |id| registry.default_state(id).is_some(),
        )?;
        let fluid_tags = match read_optional_bundle(dir, ov, "fluid_tags")? {
            Some(raw) => build_tags(&raw, ov, "fluid_tags", &mut warnings, |id| {
                crate::fluid::FluidKind::from_name(id).is_some()
            })?,
            None => BTreeMap::new(),
        };
        // The three biggest reads (the block tables, the structure templates
        // and the block behaviours) need only the tags: they run on threads of
        // their own while this one reads the rest. A new world's first chunks
        // wait for all of it, with the chunk workers idle.
        // The block tables ask which templates ask their own ground, which is the class
        // chain in the behaviours: those load first and hand the answer over, still on
        // threads of their own.
        let (ground_askers_tx, ground_askers_rx) = std::sync::mpsc::channel();
        let behaviours = loading({
            // Prepared resources first (the installed layout: bundle and
            // resources are siblings), then the legacy bundle-parent
            // layout the tests use.
            let roots: Vec<std::path::PathBuf> = resources_dir
                .map(Path::to_owned)
                .into_iter()
                .chain(dir.parent().map(Path::to_owned))
                .collect();
            move || {
                let behaviours = roots
                    .iter()
                    .filter(|root| root.join("block-behaviours.json").exists())
                    .find_map(|root| {
                        crate::level::Behaviours::load(registry, root)
                            .map_err(|e| {
                                eprintln!(
                                    "Velors: block behaviours in {} failed to load: {e}",
                                    root.display()
                                )
                            })
                            .ok()
                    })
                    .map(Arc::new);
                let askers = behaviours
                    .as_deref()
                    .map(crate::level::Behaviours::states_asking_their_ground)
                    .unwrap_or_default();
                let _ = ground_askers_tx.send(askers);
                behaviours
            }
        })?;
        let blocks = loading({
            let (dir, tags, fluids) = (dir.join("blocks"), block_tags.clone(), fluid_tags.clone());
            move || {
                let askers = ground_askers_rx.recv().unwrap_or_default();
                super::super::generator_blocks::BlockBehavior::load(
                    &dir, registry, &tags, &fluids, askers,
                )
            }
        })?;
        let structures = loading({
            let (dir, tags, ov) = (dir.to_owned(), block_tags.clone(), ov.clone());
            move || -> Result<_, GeneratorError> {
                let Ok(json) = fs::read_to_string(dir.join("blocks/structure-blocks.json")) else {
                    return Ok(None);
                };
                Ok(Some(Arc::new(
                    super::super::structure::StructureResources::new(
                        registry,
                        super::super::structure::StateTransforms::from_json(&json, registry.len())?,
                        &dir.join("structure"),
                        read_optional_bundle(&dir, &ov, "processor_lists")?.unwrap_or_default(),
                        &tags,
                    )
                    .with_templates(ov.templates().clone()),
                )))
            }
        })?;
        let tag_set = |name: &str| -> Result<BTreeSet<&str>, GeneratorError> {
            Ok(block_tags
                .get(name)
                .ok_or_else(|| resource(format!("missing block tag {name}")))?
                .iter()
                .map(String::as_str)
                .collect())
        };
        let motion = tag_set("minecraft:blocks_motion_in_heightmap")?;
        let no_leaves = tag_set("minecraft:blocks_motion_in_heightmap_no_leaves")?;
        let states = (0..registry.len())
            .map(|i| {
                let state = registry.state(BlockStateId(i as u32)).unwrap();
                GenBlockState {
                    air: flags[i].0,
                    air_block: state.name == "minecraft:air",
                    fluid: flags[i].1,
                    motion: motion.contains(state.name.as_str()),
                    no_leaves: no_leaves.contains(state.name.as_str()),
                }
            })
            .collect::<Vec<_>>();
        let integers = super::super::block_feature::integer_properties(registry);
        let biomes = read_bundle(dir, ov, "biomes")?;
        let biome_tags = build_tags(
            &read_bundle(dir, ov, "biome_tags")?,
            ov,
            "biome_tags",
            &mut warnings,
            |id| biomes.contains_key(id),
        )?;
        let biome_set = biomes.keys().cloned().collect::<BTreeSet<_>>();
        let conditions = MaterialConditionRegistry::from_json_with_biome_tags(
            &read_bundle(dir, ov, "conditions")?,
            &biome_set,
            &biome_tags,
        )?;
        let mut presets = read_optional_bundle(dir, ov, "presets")?.unwrap_or_default();
        let reports = dir.join("biome_parameters");
        if reports.is_dir() {
            for entry in fs::read_dir(&reports)? {
                let path = entry?.path();
                let Some(stem) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|_| path.extension().is_some_and(|e| e == "json"))
                else {
                    continue;
                };
                presets
                    .entry(format!("minecraft:{stem}"))
                    .or_insert(quantize_parameter_report(&fs::read_to_string(&path)?)?);
            }
        }
        let source_catalog =
            BiomeSourceCatalog::new(&biome_set, &biome_tags, &presets.keys().cloned().collect())?;
        let carvers = CarverCatalog::from_json(&read_bundle(dir, ov, "carvers")?)?;
        let left_out: BTreeSet<String> =
            match fs::read_to_string(dir.join(crate::worldgen::carver::LEFT_OUT)) {
                Ok(text) => serde_json::from_str(&text)?,
                Err(_) => BTreeSet::new(),
            };
        let mut biome_names = Vec::new();
        let mut biome_ids = BTreeMap::new();
        let mut biome_json = Vec::new();
        let mut temperatures = Vec::new();
        let mut biome_colors = Vec::new();
        let mut biome_carvers = Vec::new();
        for (name, json) in &biomes {
            biome_ids.insert(name.clone(), BiomeId(biome_names.len() as u32));
            biome_names.push(Arc::<str>::from(name.as_str()));
            temperatures.push(BiomeTemperatureSettings::from_json(json)?);
            biome_colors.push(BiomeColors::from_json(json)?);
            let value: Value = serde_json::from_str(json)?;
            let (set, dropped) =
                carvers.decode_set_leaving_out(&value["carvers"].to_string(), &left_out)?;
            warnings.extend(dropped.into_iter().map(|id| {
                format!("biome {name}: carver {id} was left out of the mods' content, dropped")
            }));
            biome_carvers.push(set);
            biome_json.push(json.clone());
        }
        let carving_blocks = CarvingBlocks::from_registry(
            registry,
            &tag_set("minecraft:uncarvable")?
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
        .map_err(|e| resource(format!("carving blocks: {e}")))?;
        let behaviours = joined(behaviours);
        let feature_resources = match (
            read_optional_bundle(dir, ov, "features")?,
            read_optional_bundle(dir, ov, "placed_features")?,
        ) {
            (Some(features), Some(placed)) => {
                let blocks = joined(blocks)?;
                // Decoration cannot bind state providers without either
                // the exported block tables or the prepared behaviours
                // to derive them from. Refuse here, at load, instead of
                // reporting the engine live and failing mid-generation.
                let derived = match (&blocks, &behaviours) {
                    (Some(_), _) => None,
                    (None, Some(behaviours)) => Some(DerivedBlocks::from_behaviours(
                        registry, behaviours,
                    )?),
                    (None, None) => {
                        return Err(resource(
                            "feature resources present but neither blocks/ tables                              nor prepared block behaviours are available;                              decoration cannot bind",
                        ));
                    }
                };
                Some(FeatureResources {
                    features,
                    placed,
                    feature_tags: read_optional_bundle(dir, ov, "feature_tags")?
                        .unwrap_or_default(),
                    blocks,
                    derived,
                    fluid_tags,
                    state_providers: read_optional_bundle(dir, ov, "state_providers")?
                        .unwrap_or_default(),
                })
            }
            _ => None,
        };
        let structures = joined(structures)?;
        let structure_resources = match (
            read_optional_bundle(dir, ov, "structures")?,
            read_optional_bundle(dir, ov, "structure_sets")?,
            read_optional_bundle(dir, ov, "template_pools")?,
        ) {
            (Some(structures), Some(sets), Some(pools)) => Some(StructureBundles {
                structures,
                sets,
                pools,
            }),
            _ => None,
        };
        Ok(Arc::new(Self {
            behaviours,
            structure_resources,
            structures,
            registry,
            states: GenBlockStates(states.into()),
            integers,
            noises: read_bundle(dir, ov, "noises")?,
            densities: read_bundle(dir, ov, "densities")?,
            rules: read_bundle(dir, ov, "rules")?,
            settings: read_bundle(dir, ov, "settings")?,
            world_presets: read_bundle(dir, ov, "world_presets")?,
            dimensions: ov.apply(overrides::DIMENSIONS, BTreeMap::new()),
            dimension_types: ov.apply(overrides::DIMENSION_TYPES, BTreeMap::new()),
            warnings,
            presets,
            conditions,
            source_catalog,
            biome_names,
            biome_ids,
            biome_json,
            temperatures,
            biome_colors,
            biome_carvers,
            carvers,
            accepted_registries: OnceLock::new(),
            decoded_structures: OnceLock::new(),
            carving_blocks,
            block_tags,
            biome_tags,
            feature_resources,
            ring_cache: Mutex::new(Vec::new()),
            decorations: Mutex::new(Vec::new()),
            old_chunk_facts: OnceLock::new(),
            bound_block_tags: std::sync::OnceLock::new(),
        }))
    }
    /// The concentric ring positions (strongholds) of the generator for
    /// `seed` and the dimension `generator` definition, shared by every
    /// generator built for them. They depend on nothing else, so returning
    /// to a dimension, which builds its generator again, finds them done.
    pub(in crate::worldgen) fn rings_for(
        &self,
        seed: i64,
        generator: &Value,
    ) -> Arc<OnceLock<super::super::structure::start::Rings>> {
        let key = (seed, generator.to_string());
        let mut cache = self.ring_cache.lock().unwrap_or_else(|e| e.into_inner());
        lru_slot(&mut cache, key, RING_CACHE_LIMIT, || {
            Arc::new(OnceLock::new())
        })
    }
    /// The placed-feature decoration of the biome source `source_json`
    /// (resolved: `source`), shared by every generator that uses it. It
    /// depends on these resources and the source alone, not on the seed, and
    /// building it (decoding the placed features of every biome the source
    /// can place) took about 140 ms of each world opening. A caller that
    /// arrives while another builds it waits for that build.
    pub(in crate::worldgen) fn decoration_for(
        self: &Arc<Self>,
        source_json: &str,
        source: &ResolvedBiomeSource,
    ) -> Result<Option<Arc<super::super::generator_decoration::Decoration>>, GeneratorError> {
        // A configured mapper declares its possible additions when the level opens.
        if matches!(source, ResolvedBiomeSource::Mapped(..)) {
            return super::super::generator_decoration::Decoration::new(self, source)
                .map(|decoration| decoration.map(Arc::new));
        }
        let slot = {
            let mut cache = self.decorations.lock().unwrap_or_else(|e| e.into_inner());
            lru_slot(
                &mut cache,
                source_json.to_owned(),
                DECORATION_CACHE_LIMIT,
                || Arc::new(OnceLock::new()),
            )
        };
        slot.get_or_init(|| {
            super::super::generator_decoration::Decoration::new(self, source)
                .map(|d| d.map(Arc::new))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(resource)
    }
    /// Builds the decoration of `preset`'s `dimension` generator before a
    /// world needs it (the world screens' preload), so opening the world
    /// finds it ready.
    pub fn prepare_decoration(
        self: &Arc<Self>,
        preset: &str,
        dimension: &str,
    ) -> Result<(), GeneratorError> {
        let preset_json: Value = serde_json::from_str(
            bundle_get(&self.world_presets, preset)
                .ok_or_else(|| resource(format!("missing world preset {preset}")))?,
        )?;
        let dimensions = &preset_json["dimensions"];
        let dimension = dimensions
            .get(dimension)
            .or_else(|| canonical_id(dimension).and_then(|id| dimensions.get(&id)))
            .unwrap_or(&Value::Null);
        let source_json = dimension["generator"]["biome_source"].to_string();
        let definition = self.source_catalog.decode(&source_json)?;
        if matches!(definition, BiomeSourceDefinition::Mapped(_)) {
            return Ok(());
        }
        let source = definition
            .resolve(&self.presets, 0)
            .map_err(|e| resource(format!("biome source: {e}")))?;
        self.decoration_for(&source_json, &source).map(drop)
    }
    pub fn registry(&self) -> &'static BlockRegistry {
        self.registry
    }
    /// What loading the data packs' entries left out (tags naming what is
    /// missing), for the log.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
    pub fn block_states(&self) -> &GenBlockStates {
        &self.states
    }
    /// Biome identifiers in registry (identifier-sorted) order.
    pub fn configured_feature_json(&self, name: &str) -> Option<&str> {
        bundle_get(&self.feature_resources.as_ref()?.features, name).map(String::as_str)
    }
    pub fn placed_feature_json(&self, name: &str) -> Option<&str> {
        bundle_get(&self.feature_resources.as_ref()?.placed, name).map(String::as_str)
    }
    pub fn biome_names(&self) -> &[Arc<str>] {
        &self.biome_names
    }
    fn old_chunk_facts(&self) -> &OldChunkFacts {
        self.old_chunk_facts.get_or_init(|| {
            let members = |tag: &str| -> std::collections::HashSet<&str> {
                self.block_tags
                    .get(tag)
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .collect()
            };
            let (leaves, logs) = (members("minecraft:leaves"), members("minecraft:logs"));
            let collision = self
                .feature_resources
                .as_ref()
                .and_then(|resources| resources.blocks.as_ref())
                .map(|blocks| &blocks.collision);
            let surface_names = [
                "minecraft:podzol",
                "minecraft:gravel",
                "minecraft:grass_block",
                "minecraft:stone",
                "minecraft:coarse_dirt",
                "minecraft:sand",
                "minecraft:red_sand",
                "minecraft:mycelium",
                "minecraft:snow_block",
                "minecraft:terracotta",
                "minecraft:dirt",
            ];
            let (mut ground, mut surface) = (Vec::new(), Vec::new());
            for index in 0..self.registry.len() {
                let id = BlockStateId(index as u32);
                let name = self.registry.state(id).map_or("", |s| s.name.as_str());
                surface.push(surface_names.contains(&name));
                // An empty collision shape: air, the liquids (no entity stands
                // on them), powder snow and the like; and leaves, logs and
                // huge mushrooms, which `isGround` leaves out.
                let excluded = self.states.get(id).air
                    || leaves.contains(name)
                    || logs.contains(name)
                    || matches!(
                        name,
                        "minecraft:brown_mushroom_block"
                            | "minecraft:red_mushroom_block"
                            | "minecraft:water"
                            | "minecraft:lava"
                            | "minecraft:powder_snow"
                    );
                ground.push(
                    !excluded
                        && match collision {
                            Some(registry) => registry
                                .collision_block(id)
                                .map_or(true, |block| !block.empty_shape),
                            None => self.states.get(id).motion,
                        },
                );
            }
            OldChunkFacts { ground, surface }
        })
    }
    /// `BlendingData.isGround` of a block state of an old chunk.
    pub fn is_old_chunk_ground(&self, state: BlockStateId) -> bool {
        self.old_chunk_facts()
            .ground
            .get(state.0 as usize)
            .copied()
            .unwrap_or(false)
    }
    /// Whether the block state is one of `BlendingData.SURFACE_BLOCKS`.
    pub fn is_old_chunk_surface(&self, state: BlockStateId) -> bool {
        self.old_chunk_facts()
            .surface
            .get(state.0 as usize)
            .copied()
            .unwrap_or(false)
    }
    pub fn biome_name(&self, id: BiomeId) -> &str {
        self.biome_names
            .get(id.0 as usize)
            .map_or("", |name| name.as_ref())
    }
    pub fn biome_id(&self, name: &str) -> Option<BiomeId> {
        self.biome_ids
            .get(name)
            .or_else(|| canonical_id(name).and_then(|id| self.biome_ids.get(&id)))
            .copied()
    }
    /// The biome's resource JSON (climate, effects such as water/sky/foliage
    /// colors, attributes, carvers and features).
    pub fn biome_json(&self, id: BiomeId) -> &str {
        self.biome_json.get(id.0 as usize).map_or("{}", String::as_str)
    }
    /// The biome's decoded `BiomeSpecialEffects` colors (fog/water/sky/
    /// grass/foliage), single owner `biome::BiomeColors`.
    pub fn biome_colors(&self, id: BiomeId) -> BiomeColors {
        self.biome_colors
            .get(id.0 as usize)
            .copied()
            .unwrap_or_default()
    }
    pub(in crate::worldgen) fn integers(&self) -> &BTreeSet<(String, String)> {
        &self.integers
    }
    /// Feature block bindings over this data's blocks and block tags. The tags'
    /// state sets are bound once and shared: each binding held 5 MB of them.
    pub(in crate::worldgen) fn feature_block_bindings(
        &self,
    ) -> Result<super::super::block_feature::FeatureBlockBindings<'static>, DecodeError> {
        use super::super::block_feature::{FeatureBlockBindings, MultifaceClasses};
        let bound = match self.bound_block_tags.get() {
            Some(bound) => bound.clone(),
            None => {
                let bound = FeatureBlockBindings::bind_tags(self.registry, &self.block_tags)?;
                self.bound_block_tags.get_or_init(|| bound).clone()
            }
        };
        let bindings =
            FeatureBlockBindings::with_bound_tags(self.registry, self.integers.clone(), bound)?;
        // Class answers exist only where the block behaviours were loaded.
        Ok(match &self.behaviours {
            Some(behaviours) => bindings.with_multiface_classes(MultifaceClasses::new(behaviours)),
            None => bindings,
        })
    }
}

impl GeneratorData {
    /// The loaded worldgen registry's retained table, not files present in a resource pack.
    /// Lazily retain successful codec results. Raw bundles are resources, not registry entries.
    fn named_registry(&self, registry: &str) -> Option<&RegistryNames> {
        let decoders = self.accepted_registries.get_or_init(|| {
            let decoders: [(&str, RegistryDecoder); 9] = [
                ("minecraft:worldgen/noise", Self::decode_noise_names),
                (
                    "minecraft:worldgen/density_function",
                    Self::decode_density_names,
                ),
                ("minecraft:worldgen/material_rule", Self::decode_rule_names),
                (
                    "minecraft:worldgen/noise_settings",
                    Self::decode_settings_names,
                ),
                (
                    "minecraft:worldgen/multi_noise_biome_source_parameter_list",
                    Self::decode_preset_names,
                ),
                (
                    "minecraft:worldgen/processor_list",
                    Self::decode_processor_names,
                ),
                ("minecraft:worldgen/structure", Self::decode_structure_names),
                (
                    "minecraft:worldgen/structure_set",
                    Self::decode_structure_set_names,
                ),
                ("minecraft:worldgen/template_pool", Self::decode_pool_names),
            ];
            decoders
                .into_iter()
                .map(|(name, decode)| (name, (OnceLock::new(), decode)))
                .collect()
        });
        let (names, decode) = decoders.get(registry)?;
        names.get_or_init(|| decode(self)).as_ref()
    }

    fn decode_noise_names(&self) -> Option<RegistryNames> {
        DensityRegistry::from_json(&self.noises, &BTreeMap::new()).ok()?;
        Some(
            self.noises
                .keys()
                .filter_map(|name| super::super::density::identifier(name).ok())
                .collect(),
        )
    }

    fn decode_density_names(&self) -> Option<RegistryNames> {
        let densities = DensityRegistry::from_json(&self.noises, &self.densities).ok()?;
        Some(
            densities
                .entries()
                .map(|(name, _)| name.to_owned())
                .collect(),
        )
    }

    fn decode_rule_names(&self) -> Option<RegistryNames> {
        let densities = DensityRegistry::from_json(&self.noises, &self.densities).ok()?;
        let codec =
            crate::registry::BlockStateJsonCodec::new(self.registry, self.integers.clone()).ok()?;
        let rules = MaterialRuleLibrary::from_json(
            &self.rules,
            &self.conditions,
            &codec,
            densities,
            0,
            false,
        )
        .ok()?;
        Some(rules.names().map(str::to_owned).collect())
    }

    fn decode_settings_names(&self) -> Option<RegistryNames> {
        Some(
            self.settings
                .iter()
                .filter_map(|(name, json)| {
                    let value: Value = serde_json::from_str(json).ok()?;
                    self.decode_noise_settings(&value, 0, None).ok()?;
                    super::super::density::identifier(name).ok()
                })
                .collect(),
        )
    }

    fn decode_preset_names(&self) -> Option<RegistryNames> {
        Some(
            self.presets
                .keys()
                .filter_map(|name| {
                    let source = BiomeSourceDefinition::Preset {
                        name: name.clone(),
                        inline: false,
                    };
                    source.resolve(&self.presets, 0).ok()?;
                    super::super::density::identifier(name).ok()
                })
                .collect(),
        )
    }

    fn decode_processor_names(&self) -> Option<RegistryNames> {
        let resources = self.structures.as_ref()?;
        let bindings = self.structure_block_bindings().ok()?;
        Some(
            resources
                .processor_lists
                .iter()
                .filter_map(|(name, json)| {
                    resources.processor_list(json, &bindings).ok()?;
                    super::super::density::identifier(name).ok()
                })
                .collect(),
        )
    }

    fn decoded_structure_registry(
        &self,
    ) -> Option<&super::super::structure::start::StructureRegistry> {
        self.decoded_structures
            .get_or_init(|| {
                let raw = self.structure_resources.as_ref()?;
                super::super::structure::start::StructureRegistry::new(
                    &raw.structures,
                    &raw.sets,
                    raw.pools.clone(),
                    &|value| self.structure_biome_set(value),
                    super::super::structure::mod_types::mod_structure_types(),
                )
                .ok()
            })
            .as_ref()
    }

    fn decode_structure_names(&self) -> Option<RegistryNames> {
        Some(
            self.decoded_structure_registry()?
                .structures
                .iter()
                .map(|entry| entry.name.clone())
                .collect(),
        )
    }

    fn decode_structure_set_names(&self) -> Option<RegistryNames> {
        Some(
            self.decoded_structure_registry()?
                .sets
                .iter()
                .map(|entry| entry.name.clone())
                .collect(),
        )
    }

    fn decode_pool_names(&self) -> Option<RegistryNames> {
        let structures = self.decoded_structure_registry()?;
        let raw = self.structure_resources.as_ref()?;
        let resources = self.structures.as_ref()?;
        let bindings = self.structure_block_bindings().ok()?;
        Some(
            raw.pools
                .keys()
                .filter_map(|name| {
                    structures.pools.get(name, resources, &bindings)?;
                    super::super::density::identifier(name).ok()
                })
                .collect(),
        )
    }

    /// `RegistryAccess.lookup` / `Registry.containsKey` on this generator's immutable snapshot.
    /// None distinguishes an unavailable registry from an absent entry in a loaded registry.
    pub fn registry_contains(&self, registry: &str, id: &str) -> Option<bool> {
        let registry = canonical_id(registry)?;
        let id = canonical_id(id)?;
        Some(match registry.as_str() {
            "minecraft:worldgen/biome" => self.biome_ids.contains_key(&id),
            "minecraft:worldgen/carver" => self.carvers.contains(&id),
            "minecraft:worldgen/material_condition" => self.conditions.contains(&id),
            _ => self.named_registry(&registry)?.contains(&id),
        })
    }

    /// `HolderLookup.listElementIds` from the same table used by `registry_contains`.
    pub fn registry_ids(&self, registry: &str) -> Option<Vec<&str>> {
        let registry = canonical_id(registry)?;
        Some(match registry.as_str() {
            "minecraft:worldgen/biome" => self.biome_names.iter().map(AsRef::as_ref).collect(),
            "minecraft:worldgen/carver" => self.carvers.names().collect(),
            "minecraft:worldgen/material_condition" => {
                self.conditions.entries().map(|(id, _)| id).collect()
            }
            _ => self
                .named_registry(&registry)?
                .iter()
                .map(String::as_str)
                .collect(),
        })
    }

    /// Tags retained by the generator, resolved against its own accepted entry names.
    pub fn registry_tag_contains(&self, registry: &str, id: &str, tag: &str) -> Option<bool> {
        if !self.registry_contains(registry, id)? {
            return None;
        }
        // Only biome tags are the generator's own; the owner of another
        // registry's tags answers for them.
        if canonical_id(registry).as_deref() != Some("minecraft:worldgen/biome") {
            return None;
        }
        let id = canonical_id(id)?;
        Some(
            self.registry_tag_members(registry, tag)
                .is_some_and(|members| {
                    members
                        .iter()
                        .any(|member| canonical_id(member).as_deref() == Some(id.as_str()))
                }),
        )
    }

    /// Ordered members of a biome tag retained by the generator, or `None` for another registry or
    /// an unbound tag.
    pub fn registry_tag_members(&self, registry: &str, tag: &str) -> Option<&[String]> {
        if canonical_id(registry).as_deref() != Some("minecraft:worldgen/biome") {
            return None;
        }
        self.biome_tags
            .get(tag)
            .or_else(|| canonical_id(tag).and_then(|id| self.biome_tags.get(&id)))
            .map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::{bundle_get, canonical_id, lru_slot, Bundle};

    #[test]
    fn bare_bedrock_ids_canonicalize_without_guessing_foreign_namespaces() {
        assert_eq!(canonical_id("plains").as_deref(), Some("minecraft:plains"));
        assert_eq!(canonical_id(":plains").as_deref(), Some("minecraft:plains"));
        assert_eq!(
            canonical_id("#minecraft:is_overworld").as_deref(),
            Some("minecraft:is_overworld")
        );
        assert_eq!(
            canonical_id("custom:plains").as_deref(),
            Some("custom:plains")
        );
        assert_eq!(canonical_id(""), None);
        assert_eq!(canonical_id("minecraft:"), None);
    }

    #[test]
    fn exact_stored_key_wins_over_canonical_spelling() {
        let bundle: Bundle = [
            ("plains".to_owned(), "exact".to_owned()),
            ("minecraft:plains".to_owned(), "canonical".to_owned()),
        ]
        .into_iter()
        .collect();
        assert_eq!(bundle_get(&bundle, "plains").map(String::as_str), Some("exact"));
        assert_eq!(
            bundle_get(&bundle, ":plains").map(String::as_str),
            Some("canonical")
        );
        assert_eq!(bundle_get(&bundle, "custom:plains"), None);
    }

    #[test]
    fn lru_slot_moves_hits_back_and_evicts_oldest() {
        let mut cache = vec![("a", 1), ("b", 2)];
        assert_eq!(lru_slot(&mut cache, "a", 2, || 9), 1);
        assert_eq!(cache, vec![("b", 2), ("a", 1)]);
        assert_eq!(lru_slot(&mut cache, "c", 2, || 3), 3);
        assert_eq!(cache, vec![("a", 1), ("c", 3)]);
    }
}
