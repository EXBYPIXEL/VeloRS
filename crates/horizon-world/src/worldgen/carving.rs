//! Apply ordered carving-mask intervals to pre-lighting terrain.
//!
//! Horizon copy (`apply_carving_mask`/`apply_carving_mask_shared`, dirt
//! repair, aquifer/fluid postprocessing) harmonized to Bedrock at the
//! registry-name boundary only: Bedrock palettes spell vanilla blocks bare
//! (`grass_block`, `dirt`, `bedrock`) where Horizon datapack names are
//! `minecraft:`-prefixed, so [`CarvingBlocks::from_registry`] canonicalizes
//! bare and empty-namespace spellings to `minecraft:` before matching the
//! uncarvable tag and the grass/mycelium/dirt surface-repair predicates.
//! Foreign namespaces are never guessed vanilla. Live callers:
//! `worldgen::generator` (shared-rule path) and the Bedrock server's
//! `live48::carving::apply_mask_bedrock`.
use super::{
    anchor::WorldGenerationContext,
    material_condition::{
        CompiledSurfaceRule, MaterialConditions, MaterialDensitySources, MaterialRule,
        MaterialSurfaceQueries,
    },
    material_stage::{SurfaceError, TopMaterialInputs, top_material_cell},
    terrain::{ColumnBounds, TerrainAquifer, TerrainBlockStates, TerrainChunk, TerrainError},
};
use crate::{
    heightmap::HeightmapState,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::{
    carving::{CarvingColumn, CarvingMask},
    density::{DensitySampler, SamplerContext},
    noise::DensityVolume,
    position::BlockPos,
    random::RandomSource,
};
use std::{collections::BTreeSet, sync::Arc};

/// Per-state predicates resolved once from the world's block registry and
/// `minecraft:uncarvable` tag. Keep these bound to the same registry as the chunk.
pub struct CarvingBlocks {
    flags: Vec<u8>,
}
/// Vanilla blocks whose carving exposes dirt that the surface rule repairs,
/// plus the dirt itself. Single owner for both the required-registry check
/// and the per-state flags below.
const SURFACE_BLOCKS: [&str; 2] = ["minecraft:grass_block", "minecraft:mycelium"];
const DIRT: &str = "minecraft:dirt";

/// Path of `name` when it canonicalizes to `minecraft:{path}`: bare
/// (`grass_block`) and empty-namespace (`:grass_block`) Bedrock names mean
/// `minecraft:`, exactly as `Identifier.parse` defaults the namespace, as
/// does the explicit `minecraft:` spelling. `None` for a foreign namespace,
/// so `custom:grass_block` is never guessed to be the vanilla surface
/// block. Borrowed, so [`CarvingBlocks::from_registry`] builds no canonical
/// copy of the uncarvable tag.
fn canonical_minecraft_path(name: &str) -> Option<&str> {
    match name.split_once(':') {
        None => Some(name),
        Some(("" | "minecraft", path)) => Some(path),
        Some(_) => None,
    }
}

impl CarvingBlocks {
    pub fn from_registry(
        registry: &BlockRegistry,
        uncarvable: &BTreeSet<String>,
    ) -> Result<Self, TerrainError> {
        // The uncarvable tag may spell vanilla blocks bare (Bedrock palette
        // spelling); match by borrowed canonical path instead of cloning
        // every entry into a canonical set.
        for name in uncarvable
            .iter()
            .map(String::as_str)
            .chain(SURFACE_BLOCKS)
            .chain([DIRT])
        {
            // Any spelling that canonicalizes to the same `minecraft:` name
            // satisfies the requirement, matching the spellings the flag
            // scan below canonicalizes. The bare spelling only counts when
            // the path itself is bare-able: a path containing `:` spelled
            // bare is a foreign namespace (`custom:stone` never satisfies
            // `minecraft:custom:stone`). Formatted spellings are only built
            // after the borrowed ones miss.
            let present = match canonical_minecraft_path(name) {
                Some(path) => {
                    registry.default_state(name).is_some()
                        || (!path.contains(':')
                            && path != name
                            && registry.default_state(path).is_some())
                        || (!name.starts_with("minecraft:")
                            && registry
                                .default_state(&format!("minecraft:{path}"))
                                .is_some())
                        || (!name.starts_with(':')
                            && registry.default_state(&format!(":{path}")).is_some())
                }
                // Foreign names match their exact spelling only.
                None => registry.default_state(name).is_some(),
            };
            if !present {
                return Err(TerrainError::InvalidState);
            }
        }
        // Paths of the vanilla uncarvable entries (any spelling), so a bare
        // or `minecraft:` registry name matches by path; foreign registry
        // names match the original tag set exactly and are never guessed
        // vanilla.
        let uncarvable_minecraft_paths: BTreeSet<&str> = uncarvable
            .iter()
            .filter_map(|name| canonical_minecraft_path(name))
            .collect();
        // States of one block are consecutive in the registry, so caching
        // the previous name's flags skips the set lookups for every
        // additional state of the same block.
        let mut flags = Vec::with_capacity(registry.len());
        let mut last: Option<(&str, u8)> = None;
        for index in 0..registry.len() {
            let name = registry
                .state(BlockStateId(index as u32))
                .unwrap()
                .name
                .as_str();
            if let Some((last_name, last_flags)) = last {
                if last_name == name {
                    flags.push(last_flags);
                    continue;
                }
            }
            let state_flags = match canonical_minecraft_path(name) {
                Some(path) => {
                    u8::from(uncarvable_minecraft_paths.contains(path))
                        | (u8::from(path == "grass_block" || path == "mycelium") << 1)
                        | (u8::from(path == "dirt") << 2)
                }
                None => u8::from(uncarvable.contains(name)),
            };
            last = Some((name, state_flags));
            flags.push(state_flags);
        }
        Ok(Self { flags })
    }
    fn flags(&self, state: BlockStateId) -> Result<u8, TerrainError> {
        self.flags
            .get(state.0 as usize)
            .copied()
            .ok_or(TerrainError::InvalidState)
    }
}

/// Visit columns in packed order (X outer, Z inner) and each column top to
/// bottom across all of its disjoint mask runs. The filter receives local
/// X/Z and absolute Y before any block or aquifer lookup. A column remembers
/// grass/mycelium even if its aquifer returns no replacement. Exposed
/// dirt below subsequent carved cells is restored through `top_material`.
/// Earlier writes, aquifer state and fluid postprocessing survive later errors.
pub fn apply_carving_mask<R: RandomSource, S: MaterialSurfaceQueries, B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    mask: &CarvingMask,
    rule: MaterialRule,
    inputs: TopMaterialInputs<'_, R, S>,
    aquifer: &mut (impl TerrainAquifer + ?Sized),
    blocks: &CarvingBlocks,
    filter: impl FnMut([i32; 3]) -> bool,
) -> Result<(), SurfaceError>
where
    R::Positional: Clone,
{
    apply_carving_mask_shared(
        chunk, mask, &rule, &mut None, inputs, aquifer, blocks, filter,
    )
}
/// `apply_carving_mask` with the rule compiled once for the chunks `shared`
/// serves (`MaterialConditions::add_shared_rule`).
pub fn apply_carving_mask_shared<
    R: RandomSource,
    S: MaterialSurfaceQueries,
    B: TerrainBlockStates,
>(
    chunk: &mut TerrainChunk<'_, B>,
    mask: &CarvingMask,
    rule: &MaterialRule,
    shared: &mut Option<CompiledSurfaceRule<R>>,
    inputs: TopMaterialInputs<'_, R, S>,
    aquifer: &mut (impl TerrainAquifer + ?Sized),
    blocks: &CarvingBlocks,
    mut filter: impl FnMut([i32; 3]) -> bool,
) -> Result<(), SurfaceError>
where
    R::Positional: Clone,
{
    if mask.is_empty() {
        return Ok(());
    }
    // Most carved columns never expose dirt below grass/mycelium. When `shared`
    // is already compiled and has no eager density bindings, defer constructing
    // the per-cell top-material worker until an exposed dirt block actually
    // needs repair.
    //
    // Deferring in that case cannot hide a rule-compile, noise-binding, or
    // density-sampling error: `CompiledSurfaceRule` is only populated by
    // `MaterialConditions::add_shared_rule` after `CompiledRule::compile`
    // validates the rule and resolves every noise, and once populated
    // `add_shared_rule` reuses the already-bound rule and noise handles
    // directly without re-compiling `rule` or calling `bind_noise`. When
    // `shared` is `None` or has eager density bindings, initialize the worker
    // up front at `[0, 0, 0]` before any terrain write so invalid rules and
    // eager origin sampling errors still fail before mutating the chunk.
    let TopMaterialInputs {
        generation,
        root,
        surface,
        preliminary_surface,
        density_context,
    } = inputs;
    let defer_worker = shared
        .as_ref()
        .is_some_and(|compiled| !compiled.has_eager_density_bindings());
    let mut top_worker = None;
    let mut top_inputs = if defer_worker {
        Some((generation, root, surface, preliminary_surface))
    } else {
        let volume =
            DensityVolume::new([1; 3], [0; 3], [1; 3]).map_err(|_| SurfaceError::InvalidVolume)?;
        let sources = MaterialDensitySources::new(
            surface,
            volume,
            preliminary_surface,
            SamplerContext::default(),
        )?;
        let mut worker =
            MaterialConditions::<R, _>::with_possible_biomes(generation, root, sources, None);
        let rule_id = worker.add_shared_rule(rule, shared)?;
        top_worker = Some((worker, rule_id));
        None
    };
    let cx = chunk.position().x.wrapping_shl(4);
    let cz = chunk.position().z.wrapping_shl(4);
    // Dirt repairs in interior columns are deferred to the end of their
    // column. A repair whose cell a later iteration of the same column
    // carves would be overwritten unseen, so only survivors are evaluated,
    // in the original descending order. Rule randomness is positional and
    // density/biome queries are pure functions of position, so skipping an
    // overwritten evaluation cannot change a surviving one; an interior
    // column's `top_material_cell` heightmap gradients read only the
    // neighbouring columns, which are in the same state at column end as
    // mid-loop. At chunk edges the clamped gradients include this column
    // itself, whose heightmaps change as it is carved, so edge columns
    // evaluate repairs immediately, exactly as before. Remaining
    // divergences are confined to error paths (a skipped evaluation cannot
    // fail; a surviving evaluation's error surfaces after its column is
    // carved) and to a replacement that is itself uncarvable or fluid,
    // whose intermediate write the carve-then-repair order could expose.
    let mut repairs: Vec<(i32, bool)> = Vec::new();
    // `mask.columns()` yields a column's disjoint runs in ascending packed
    // order (lowest run first), but vanilla scans each column once from top
    // to bottom with `found_surface` armed for the whole column: grass in a
    // surface cave entrance also arms dirt repair under a separate deep run
    // of the same column, and the aquifer/filter/postprocessing order is
    // descending Y. Buffer one column's runs and walk them in reverse;
    // consecutive runs of one column are adjacent in packed order. Most
    // columns have a single run: those walk a stack array and never touch
    // the Vec, so an apply whose columns are all single-run allocates
    // nothing here; the Vec (reused, sized by the widest column) is only
    // allocated by the first multi-run column.
    let mut runs: Vec<CarvingColumn> = Vec::new();
    // `should_schedule_fluid_update` is a property of the aquifer, not of
    // the cell, so resolve it once instead of per carved cell (a virtual
    // call when the aquifer is `dyn`). The replacement state likewise
    // repeats for long runs (air, then water below the fluid level), so
    // `fluid_cache` remembers the last state's fluid flag instead of
    // re-looking-up its block properties per cell; properties are a pure
    // function of the state id and the cache is keyed by that id.
    let schedule_fluid = aquifer.should_schedule_fluid_update();
    let mut fluid_cache: Option<(BlockStateId, bool)> = None;
    let mut columns = mask.columns().peekable();
    while let Some(first) = columns.next() {
        let single = [first];
        let column_runs: &[CarvingColumn] = if columns
            .peek()
            .is_some_and(|next| next.x == first.x && next.z == first.z)
        {
            runs.clear();
            runs.push(first);
            while columns
                .peek()
                .is_some_and(|next| next.x == first.x && next.z == first.z)
            {
                runs.push(columns.next().expect("peeked column run"));
            }
            &runs
        } else {
            &single
        };
        let mut found_surface = false;
        let x = cx.wrapping_add(first.x);
        let z = cz.wrapping_add(first.z);
        let edge_column = first.x == 0 || first.x == 15 || first.z == 0 || first.z == 15;
        // Every write in this column (carves and dirt repairs alike) goes
        // through the column-bounds fast path: most cave writes sit far
        // below the heightmaps' first available y, where the general path
        // still re-checks every stage heightmap per write. `None` is lazy:
        // the first write takes the general path (priming any missing map)
        // and fills the bounds, so a column with no write pays nothing.
        // Repairs must share this cache rather than bypass it, or a repair
        // that moves a heightmap would leave the bounds stale for the
        // column's remaining carves.
        let mut bounds: Option<ColumnBounds> = None;
        // Flags of the cell below the last carved cell, read for the dirt
        // check there. In a contiguous run that cell is the next iteration,
        // so reusing its flags skips a duplicate `chunk.block` + flags
        // lookup per carved cell once the surface has been found. The cell
        // cannot change before that next iteration: interior repairs are
        // deferred to the column end, and an edge column's immediate repair
        // evaluation (the one write that could rewrite the cell) suppresses
        // the cache below. `take` plus the y match discards the cache when
        // the next cell is filtered out, uncarvable, aquifer-skipped, or
        // across a gap between runs.
        let mut next_flags: Option<(i32, u8)> = None;
        for column in column_runs.iter().rev() {
            for y in (column.min_y..=column.max_y).rev() {
                if !filter([column.x, y, column.z]) {
                    continue;
                }
                let flags = match next_flags.take() {
                    Some((cached_y, cached_flags)) if cached_y == y => cached_flags,
                    _ => blocks.flags(chunk.block(x, y, z))?,
                };
                // Vanilla arms `found_surface` before the uncarvable
                // (`canReplaceBlock`) check, so grass/mycelium that a
                // datapack put in the uncarvable tag survives yet still
                // arms dirt repair under later carved cells of the column.
                found_surface |= flags & 2 != 0;
                if flags & 1 != 0 {
                    continue;
                }
                let Some(state) = aquifer
                    .compute_substance(density_context, [x, y, z], 0.)
                    .map_err(TerrainError::from)?
                else {
                    continue;
                };
                chunk.set_block_worldgen_column(x, y, z, state, &mut bounds)?;
                // Repairs are recorded in descending-y order, so only the most
                // recent can name this cell; carving it cancels that repair.
                if repairs.last().is_some_and(|&(repair_y, _)| repair_y == y) {
                    repairs.pop();
                }
                // One fluid lookup serves both the postprocessing mark and the
                // repair's submerged flag below; when fluid updates are not
                // scheduled it is deferred until a repair actually needs it.
                let mut state_has_fluid =
                    schedule_fluid && cached_has_fluid(chunk, &mut fluid_cache, state);
                if state_has_fluid {
                    chunk.mark_postprocessing(x, y, z);
                }
                let below = y.wrapping_sub(1);
                if found_surface {
                    let below_flags = blocks.flags(chunk.block(x, below, z))?;
                    // An edge repair evaluated now may rewrite the cell
                    // below, so only cache its flags when no such
                    // evaluation happens (see `next_flags` above).
                    let mut cache_below = true;
                    if below_flags & 4 != 0 {
                        if !schedule_fluid {
                            state_has_fluid = cached_has_fluid(chunk, &mut fluid_cache, state);
                        }
                        repairs.push((below, state_has_fluid));
                        if edge_column {
                            cache_below = false;
                            evaluate_repairs(
                                chunk,
                                blocks,
                                x,
                                z,
                                &mut bounds,
                                &mut repairs,
                                &mut fluid_cache,
                                &mut top_worker,
                                &mut top_inputs,
                                rule,
                                shared,
                            )?;
                        }
                    }
                    if cache_below {
                        next_flags = Some((below, below_flags));
                    }
                }
            }
        }
        // Most columns record no repair; skip the generic call (and its
        // empty drain) for them instead of paying it per column.
        if !repairs.is_empty() {
            evaluate_repairs(
                chunk,
                blocks,
                x,
                z,
                &mut bounds,
                &mut repairs,
                &mut fluid_cache,
                &mut top_worker,
                &mut top_inputs,
                rule,
                shared,
            )?;
        }
    }
    Ok(())
}

/// Fluid flag of `state`, reusing the previous lookup when the state
/// repeats (see `fluid_cache` in `apply_carving_mask_shared`).
fn cached_has_fluid<B: TerrainBlockStates>(
    chunk: &TerrainChunk<'_, B>,
    cache: &mut Option<(BlockStateId, bool)>,
    state: BlockStateId,
) -> bool {
    if let Some((cached_state, has_fluid)) = *cache {
        if cached_state == state {
            return has_fluid;
        }
    }
    let has_fluid = chunk.block_properties(state).has_fluid();
    *cache = Some((state, has_fluid));
    has_fluid
}

/// Evaluate deferred dirt repairs for one column in descending-y order,
/// creating the top-material worker on first use. A repair whose cell is no
/// longer dirt (carved after it was recorded) is skipped.
#[allow(clippy::too_many_arguments)]
fn evaluate_repairs<R, S, B>(
    chunk: &mut TerrainChunk<'_, B>,
    blocks: &CarvingBlocks,
    x: i32,
    z: i32,
    bounds: &mut Option<ColumnBounds>,
    repairs: &mut Vec<(i32, bool)>,
    fluid_cache: &mut Option<(BlockStateId, bool)>,
    top_worker: &mut Option<(MaterialConditions<R, MaterialDensitySources<S>>, usize)>,
    top_inputs: &mut Option<(
        WorldGenerationContext,
        R::Positional,
        S,
        Arc<dyn DensitySampler>,
    )>,
    rule: &MaterialRule,
    shared: &mut Option<CompiledSurfaceRule<R>>,
) -> Result<(), SurfaceError>
where
    R: RandomSource,
    S: MaterialSurfaceQueries,
    B: TerrainBlockStates,
    R::Positional: Clone,
{
    for (below, submerged) in repairs.drain(..) {
        if blocks.flags(chunk.block(x, below, z))? & 4 == 0 {
            continue;
        }
        let (worker, rule_id) = match top_worker {
            Some((worker, rule_id)) => {
                worker.retarget_surface_densities([x, below, z])?;
                (worker, *rule_id)
            }
            None => {
                let (generation, root, surface, preliminary_surface) =
                    top_inputs.take().expect("top material inputs");
                let volume = DensityVolume::new([1; 3], [x, below, z], [1; 3])
                    .map_err(|_| SurfaceError::InvalidVolume)?;
                let sources = MaterialDensitySources::new(
                    surface,
                    volume,
                    preliminary_surface,
                    SamplerContext::default(),
                )?;
                let mut worker = MaterialConditions::<R, _>::with_possible_biomes(
                    generation, root, sources, None,
                );
                let rule_id = worker.add_shared_rule(rule, shared)?;
                let (worker, rule_id) = top_worker.insert((worker, rule_id));
                (worker, *rule_id)
            }
        };
        let replacement = top_material_cell(
            worker,
            chunk,
            rule_id,
            BlockPos::new(x, below, z),
            submerged,
        )?;
        if let Some(replacement) = replacement {
            chunk.set_block_worldgen_column(x, below, z, replacement, bounds)?;
            if cached_has_fluid(chunk, fluid_cache, replacement) {
                chunk.mark_postprocessing(x, below, z);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DATA_VERSION,
        worldgen::{
            DecodeError,
            anchor::WorldGenerationContext,
            aquifer::{AquiferError, DisabledAquifer, GlobalFluidPicker},
            material_condition::{MaterialCondition, MaterialNoiseSources},
            material_stage::top_material,
            terrain::{TerrainAquifer, TerrainChunk},
        },
    };
    use horizon_core::{
        density::{DensitySampler, InterpolatedSampler, SampleError},
        nbt::Tag,
        position::ChunkPos,
        random::LegacyRandom,
    };
    use std::{collections::BTreeMap, sync::Arc};

    #[derive(Clone, Copy)]
    struct SimpleState {
        air: bool,
        fluid: bool,
    }
    impl HeightmapState for SimpleState {
        fn is_air(self) -> bool {
            self.air
        }
        fn is_air_block(self) -> bool {
            self.air
        }
        fn has_fluid(self) -> bool {
            self.fluid
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            !self.air && !self.fluid
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            !self.air && !self.fluid
        }
    }
    struct SimpleStates {
        air: BlockStateId,
        water: BlockStateId,
        lava: BlockStateId,
    }
    impl TerrainBlockStates for SimpleStates {
        type State = SimpleState;
        fn heightmap_state(&self, id: BlockStateId) -> SimpleState {
            SimpleState {
                air: id == self.air,
                fluid: id == self.water || id == self.lava,
            }
        }
    }
    #[derive(Debug)]
    struct ZeroSampler;
    impl DensitySampler for ZeroSampler {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            Ok(0.0)
        }
    }
    struct EmptySurface;
    impl MaterialSurfaceQueries for EmptySurface {
        fn surface_depth(&mut self, _: i32, _: i32) -> i32 {
            0
        }
        fn surface_secondary(&mut self, _: i32, _: i32) -> f64 {
            0.0
        }
    }

    fn test_registry() -> BlockRegistry {
        let names = [
            "minecraft:air",
            "minecraft:void_air",
            "minecraft:cave_air",
            "minecraft:water",
            "minecraft:lava",
            "minecraft:stone",
            "minecraft:grass_block",
            "minecraft:mycelium",
            "minecraft:dirt",
        ];
        let defaults: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, Tag::Int(i as i32)))
            .collect();
        let states: Vec<_> = names
            .iter()
            .map(|n| Tag::compound([("id", Tag::String((*n).into()))]))
            .collect();
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .unwrap()
    }

    fn assert_chunks_equal(
        a: &TerrainChunk<'_, SimpleStates>,
        b: &TerrainChunk<'_, SimpleStates>,
        min_y: i32,
        max_y_excl: i32,
        label: &str,
    ) {
        let ox = a.position().x * 16;
        let oz = a.position().z * 16;
        assert_eq!(a.position(), b.position(), "{label}: position mismatch");
        for y in min_y..max_y_excl {
            for lx in 0..16 {
                for lz in 0..16 {
                    let wx = ox + lx;
                    let wz = oz + lz;
                    assert_eq!(
                        a.block(wx, y, wz),
                        b.block(wx, y, wz),
                        "{label}: block mismatch at ({wx}, {y}, {wz})"
                    );
                }
            }
        }
        assert_eq!(
            a.postprocessing(),
            b.postprocessing(),
            "{label}: postprocessing mismatch"
        );
    }

    #[test]
    fn invalid_noise_threshold_fails_before_carving_writes_any_block() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        mask.carve(2, 10, 3).unwrap();
        let invalid_rule = MaterialRule::Condition {
            if_true: MaterialCondition::NoiseThreshold {
                noise: "minecraft:no_such_noise".to_owned(),
                min: 0.0,
                max: 1.0,
                is_3d: false,
            },
            then_run: Box::new(MaterialRule::Block(stone)),
        };
        let root = LegacyRandom::new(1).fork_positional();

        // Direct unshared call fails before writing any block.
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        chunk.set_block_worldgen(2, 10, 3, stone).unwrap();
        let mut aquifer = DisabledAquifer::new(GlobalFluidPicker::new(0, water, lava, air), air);
        let mut density_context = SamplerContext::default();
        let err = apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            invalid_rule.clone(),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root,
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |_| true,
        );
        assert!(matches!(err, Err(SurfaceError::Decode(_))));
        assert_eq!(chunk.block(2, 10, 3), stone);

        // Shared call with `shared = None` also fails before writing and keeps `shared = None`,
        // so a second call with the same cache slot still fails before carving any block.
        let mut shared = None;
        for attempt in 0..2 {
            let mut shared_chunk = TerrainChunk::new(
                ChunkPos::new(0, 0),
                0,
                32,
                &registry,
                SimpleStates { air, water, lava },
            )
            .unwrap();
            shared_chunk.set_block_worldgen(2, 10, 3, stone).unwrap();
            let mut aq = DisabledAquifer::new(GlobalFluidPicker::new(0, water, lava, air), air);
            let mut ctx = SamplerContext::default();
            let err = apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut shared_chunk,
                &mask,
                &invalid_rule,
                &mut shared,
                TopMaterialInputs {
                    generation: WorldGenerationContext::new(0, 32, 0),
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::new(ZeroSampler),
                    density_context: &mut ctx,
                },
                &mut aq,
                &blocks,
                |_| true,
            );
            assert!(
                matches!(err, Err(SurfaceError::Decode(_))),
                "attempt {attempt} should fail"
            );
            assert!(shared.is_none(), "failed compile must not populate shared");
            assert_eq!(shared_chunk.block(2, 10, 3), stone);
        }
    }

    #[test]
    fn shared_compiled_rule_without_exposed_dirt_matches_eager_and_never_defers_bind_error() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();

        let generation = WorldGenerationContext::new(0, 32, 12);
        let root = LegacyRandom::new(77).fork_positional();
        let prelim: Arc<dyn DensitySampler> = Arc::new(ZeroSampler);
        let noise_defs = BTreeMap::from([(
            "minecraft:test_noise".to_owned(),
            r#"{"base_octave":-4}"#.to_owned(),
        )]);
        let valid_noise_rule = MaterialRule::Sequence(vec![
            MaterialRule::Condition {
                if_true: MaterialCondition::NoiseThreshold {
                    noise: "minecraft:test_noise".to_owned(),
                    min: -0.1,
                    max: 0.1,
                    is_3d: false,
                },
                then_run: Box::new(MaterialRule::Block(mycelium)),
            },
            MaterialRule::Block(grass),
        ]);
        let invalid_noise_rule = MaterialRule::Condition {
            if_true: MaterialCondition::NoiseThreshold {
                noise: "minecraft:no_such_noise".to_owned(),
                min: 0.0,
                max: 1.0,
                is_3d: false,
            },
            then_run: Box::new(MaterialRule::Block(stone)),
        };

        // 1. Warm `shared` with the valid NoiseThreshold rule via MaterialNoiseSources.
        let mut shared = None;
        {
            let mut warmup = TerrainChunk::new(
                ChunkPos::new(0, 0),
                0,
                32,
                &registry,
                SimpleStates { air, water, lava },
            )
            .unwrap();
            let mut warmup_mask = CarvingMask::new(0, 31).unwrap();
            warmup_mask.carve(0, 10, 0).unwrap();
            let mut aq = DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx = SamplerContext::default();
            let noise_surface =
                MaterialNoiseSources::from_json(root, EmptySurface, &noise_defs).unwrap();
            apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut warmup,
                &warmup_mask,
                &valid_noise_rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: noise_surface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx,
                },
                &mut aq,
                &blocks,
                |_| false,
            )
            .unwrap();
        }
        assert!(
            shared
                .as_ref()
                .is_some_and(|compiled| !compiled.has_eager_density_bindings())
        );

        let build_chunk = |expose_dirt: bool| {
            let mut chunk = TerrainChunk::new(
                ChunkPos::new(2, 3),
                0,
                32,
                &registry,
                SimpleStates { air, water, lava },
            )
            .unwrap();
            let mut mask = CarvingMask::new(0, 31).unwrap();
            for (lx, lz, top_y) in [(1, 2, 18), (6, 9, 20), (12, 4, 22)] {
                let wx = 32 + lx;
                let wz = 48 + lz;
                chunk
                    .set_block_worldgen(wx, top_y, wz, if expose_dirt { grass } else { stone })
                    .unwrap();
                chunk.set_block_worldgen(wx, top_y - 1, wz, dirt).unwrap();
                mask.carve(lx, top_y, lz).unwrap();
            }
            (chunk, mask)
        };

        // 2 & 3. With `shared` already compiled, test both no exposed dirt and exposed dirt.
        // Passing `EmptySurface` (no noise provider) proves `bind_noise` is never re-invoked
        // even when dirt IS exposed, and outputs match eager `apply_carving_mask` with
        // `MaterialNoiseSources` identically in both cases.
        for expose_dirt in [false, true] {
            let (mut eager_chunk, mask) = build_chunk(expose_dirt);
            let (mut lazy_chunk, _) = build_chunk(expose_dirt);
            let (mut mismatched_rule_chunk, _) = build_chunk(expose_dirt);

            let mut aq_eager =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx_eager = SamplerContext::default();
            let noise_surface =
                MaterialNoiseSources::from_json(root, EmptySurface, &noise_defs).unwrap();
            apply_carving_mask::<LegacyRandom, _, _>(
                &mut eager_chunk,
                &mask,
                valid_noise_rule.clone(),
                TopMaterialInputs {
                    generation,
                    root,
                    surface: noise_surface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx_eager,
                },
                &mut aq_eager,
                &blocks,
                |_| true,
            )
            .unwrap();

            let mut aq_lazy =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx_lazy = SamplerContext::default();
            apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut lazy_chunk,
                &mask,
                &valid_noise_rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx_lazy,
                },
                &mut aq_lazy,
                &blocks,
                |_| true,
            )
            .unwrap();
            assert_chunks_equal(
                &eager_chunk,
                &lazy_chunk,
                0,
                32,
                if expose_dirt {
                    "compiled shared exposed dirt"
                } else {
                    "compiled shared no exposed dirt"
                },
            );
            for (lx, lz, top_y) in [(1, 2, 18), (6, 9, 20), (12, 4, 22)] {
                let wx = 32 + lx;
                let wz = 48 + lz;
                assert_eq!(lazy_chunk.block(wx, top_y, wz), air);
                let below = lazy_chunk.block(wx, top_y - 1, wz);
                if expose_dirt {
                    assert!(
                        below == grass || below == mycelium,
                        "expected exposed dirt at ({wx}, {}, {wz}) to be repaired",
                        top_y - 1
                    );
                } else {
                    assert_eq!(below, dirt);
                }
            }

            // 4. Even if a different invalid rule is passed alongside an already-compiled
            // `shared`, `add_shared_rule` reuses the already-compiled rule in `shared`
            // without re-binding noises, so no-exposed-dirt and exposed-dirt stay identical
            // (never failing only when dirt is exposed).
            let mut aq_mis =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx_mis = SamplerContext::default();
            apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut mismatched_rule_chunk,
                &mask,
                &invalid_noise_rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx_mis,
                },
                &mut aq_mis,
                &blocks,
                |_| true,
            )
            .unwrap();
            assert_chunks_equal(
                &eager_chunk,
                &mismatched_rule_chunk,
                0,
                32,
                if expose_dirt {
                    "compiled shared mismatched rule exposed dirt"
                } else {
                    "compiled shared mismatched rule no exposed dirt"
                },
            );
        }
    }

    #[derive(Debug)]
    struct WaveSampler;
    impl DensitySampler for WaveSampler {
        fn sample_value(&self, _: &mut SamplerContext, pos: [i32; 3]) -> Result<f32, SampleError> {
            Ok(((pos[0] * 13 + pos[1] * 7 + pos[2] * 5) & 7) as f32 * 0.25 - 0.5)
        }
    }

    #[derive(Debug)]
    struct SurfaceHeightSampler;
    impl DensitySampler for SurfaceHeightSampler {
        fn sample_value(&self, _: &mut SamplerContext, pos: [i32; 3]) -> Result<f32, SampleError> {
            Ok(14.0 + (pos[0] & 3) as f32)
        }
    }

    #[test]
    fn lazy_shared_top_material_worker_matches_eager_and_point_evaluation() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();

        let interp: Arc<dyn DensitySampler> =
            Arc::new(InterpolatedSampler::new(Arc::new(WaveSampler), 4, 8).unwrap());
        let rule = MaterialRule::Sequence(vec![
            MaterialRule::OreVein {
                ore: mycelium,
                raw_ore: stone,
                filler: stone,
                raw_ore_chance: 0.25,
                density: Arc::clone(&interp),
                richness: Arc::clone(&interp),
                filler_gap: Arc::clone(&interp),
                positive_y: [0, 31],
            },
            MaterialRule::Condition {
                if_true: MaterialCondition::AbovePreliminarySurface,
                then_run: Box::new(MaterialRule::Block(grass)),
            },
            MaterialRule::Block(stone),
        ]);

        let generation = WorldGenerationContext::new(0, 32, 12);
        let root = LegacyRandom::new(42).fork_positional();
        let prelim: Arc<dyn DensitySampler> = Arc::new(SurfaceHeightSampler);

        // Warm `shared` on a dummy pass so it is reused below.
        let mut shared = None;
        {
            let mut warmup = TerrainChunk::new(
                ChunkPos::new(0, 0),
                0,
                32,
                &registry,
                SimpleStates { air, water, lava },
            )
            .unwrap();
            let mut warmup_mask = CarvingMask::new(0, 31).unwrap();
            warmup_mask.carve(0, 0, 0).unwrap();
            let mut aquifer =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx = SamplerContext::default();
            apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut warmup,
                &warmup_mask,
                &rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx,
                },
                &mut aquifer,
                &blocks,
                |_| false,
            )
            .unwrap();
        }
        assert!(
            shared
                .as_ref()
                .is_some_and(CompiledSurfaceRule::has_eager_density_bindings)
        );

        let columns = [(1, 2, 20), (5, 7, 16), (9, 11, 10), (14, 3, 24)];
        let build_chunk = |expose_dirt: bool| {
            let mut chunk = TerrainChunk::new(
                ChunkPos::new(1, -1),
                0,
                32,
                &registry,
                SimpleStates { air, water, lava },
            )
            .unwrap();
            let mut mask = CarvingMask::new(0, 31).unwrap();
            for (lx, lz, top_y) in columns {
                let wx = 16 + lx;
                let wz = -16 + lz;
                chunk
                    .set_block_worldgen(wx, top_y, wz, if expose_dirt { grass } else { stone })
                    .unwrap();
                chunk.set_block_worldgen(wx, top_y - 1, wz, dirt).unwrap();
                chunk.set_block_worldgen(wx, top_y - 2, wz, stone).unwrap();
                mask.carve(lx, top_y, lz).unwrap();
            }
            (chunk, mask)
        };

        for expose_dirt in [false, true] {
            let (mut eager_chunk, mask) = build_chunk(expose_dirt);
            let (mut lazy_chunk, _) = build_chunk(expose_dirt);

            let mut aq_eager =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx_eager = SamplerContext::default();
            apply_carving_mask::<LegacyRandom, _, _>(
                &mut eager_chunk,
                &mask,
                rule.clone(),
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx_eager,
                },
                &mut aq_eager,
                &blocks,
                |_| true,
            )
            .unwrap();

            let mut aq_lazy =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut ctx_lazy = SamplerContext::default();
            apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut lazy_chunk,
                &mask,
                &rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut ctx_lazy,
                },
                &mut aq_lazy,
                &blocks,
                |_| true,
            )
            .unwrap();

            assert_chunks_equal(&eager_chunk, &lazy_chunk, 0, 32, "eager vs lazy");
            if expose_dirt {
                let (mut point_chunk, _) = build_chunk(true);
                let mut ctx_point = SamplerContext::default();
                let mut repaired = 0usize;
                for &(lx, lz, top_y) in &columns {
                    let wx = 16 + lx;
                    let wz = -16 + lz;
                    let carved = eager_chunk.block(wx, top_y, wz);
                    point_chunk
                        .set_block_worldgen(wx, top_y, wz, carved)
                        .unwrap();
                    let submerged = point_chunk.block_properties(carved).has_fluid();
                    let replacement = top_material::<LegacyRandom, _, _>(
                        &mut point_chunk,
                        rule.clone(),
                        TopMaterialInputs {
                            generation,
                            root,
                            surface: EmptySurface,
                            preliminary_surface: Arc::clone(&prelim),
                            density_context: &mut ctx_point,
                        },
                        BlockPos::new(wx, top_y - 1, wz),
                        submerged,
                    )
                    .unwrap();
                    if let Some(state) = replacement {
                        point_chunk
                            .set_block_worldgen(wx, top_y - 1, wz, state)
                            .unwrap();
                    }
                    assert_eq!(
                        point_chunk.block(wx, top_y - 1, wz),
                        lazy_chunk.block(wx, top_y - 1, wz),
                        "point vs lazy mismatch at ({wx}, {}, {wz})",
                        top_y - 1
                    );
                    if eager_chunk.block(wx, top_y - 1, wz) != dirt {
                        repaired += 1;
                    }
                }
                assert!(repaired > 0, "expected exposed dirt cells to be repaired");
            }
        }
    }

    #[test]
    fn shared_carving_reuse_across_shuffled_chunks_matches_fresh_workers() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();

        let generation = WorldGenerationContext::new(0, 32, 12);
        let root = LegacyRandom::new(999).fork_positional();
        let prelim: Arc<dyn DensitySampler> = Arc::new(SurfaceHeightSampler);
        let interp: Arc<dyn DensitySampler> =
            Arc::new(InterpolatedSampler::new(Arc::new(WaveSampler), 4, 8).unwrap());
        let noise_defs = BTreeMap::from([(
            "minecraft:shuffle_noise".to_owned(),
            r#"{"base_octave":-5}"#.to_owned(),
        )]);
        let rule = MaterialRule::Sequence(vec![
            MaterialRule::OreVein {
                ore: mycelium,
                raw_ore: stone,
                filler: stone,
                raw_ore_chance: 0.25,
                density: Arc::clone(&interp),
                richness: Arc::clone(&interp),
                filler_gap: Arc::clone(&interp),
                positive_y: [0, 31],
            },
            MaterialRule::Condition {
                if_true: MaterialCondition::NoiseThreshold {
                    noise: "minecraft:shuffle_noise".to_owned(),
                    min: -0.2,
                    max: 0.2,
                    is_3d: false,
                },
                then_run: Box::new(MaterialRule::Block(mycelium)),
            },
            MaterialRule::Condition {
                if_true: MaterialCondition::AbovePreliminarySurface,
                then_run: Box::new(MaterialRule::Block(grass)),
            },
            MaterialRule::Block(stone),
        ]);

        // Mix chunks with exposed dirt (grass & mycelium) and stone-only chunks (no exposed dirt).
        let specs = [
            (ChunkPos::new(-2, -1), true, grass),
            (ChunkPos::new(0, 0), false, stone),
            (ChunkPos::new(3, -2), true, mycelium),
            (ChunkPos::new(-1, 4), false, stone),
            (ChunkPos::new(5, 2), true, grass),
            (ChunkPos::new(-4, 1), true, mycelium),
        ];
        let build_case = |idx: usize| {
            let (pos, expose_dirt, surface_block) = specs[idx];
            let mut chunk =
                TerrainChunk::new(pos, 0, 32, &registry, SimpleStates { air, water, lava })
                    .unwrap();
            let mut mask = CarvingMask::new(0, 31).unwrap();
            let ox = pos.x * 16;
            let oz = pos.z * 16;
            for (lx, lz, top_y) in [(2, 3, 18), (7, 11, 15), (13, 5, 22)] {
                chunk
                    .set_block_worldgen(
                        ox + lx,
                        top_y,
                        oz + lz,
                        if expose_dirt { surface_block } else { stone },
                    )
                    .unwrap();
                chunk
                    .set_block_worldgen(ox + lx, top_y - 1, oz + lz, dirt)
                    .unwrap();
                chunk
                    .set_block_worldgen(ox + lx, top_y - 2, oz + lz, stone)
                    .unwrap();
                mask.carve(lx, top_y, lz).unwrap();
            }
            (chunk, mask)
        };

        // Baseline: fresh unshared worker per chunk.
        let baseline: Vec<_> = (0..specs.len())
            .map(|idx| {
                let (mut chunk, mask) = build_case(idx);
                let mut aq =
                    DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
                let mut ctx = SamplerContext::default();
                let surface =
                    MaterialNoiseSources::from_json(root, EmptySurface, &noise_defs).unwrap();
                apply_carving_mask::<LegacyRandom, _, _>(
                    &mut chunk,
                    &mask,
                    rule.clone(),
                    TopMaterialInputs {
                        generation,
                        root,
                        surface,
                        preliminary_surface: Arc::clone(&prelim),
                        density_context: &mut ctx,
                    },
                    &mut aq,
                    &blocks,
                    |_| true,
                )
                .unwrap();
                chunk
            })
            .collect();

        // Candidate: ONE reused `shared` cache across two different shuffled orders.
        let mut shared = None;
        for order in [[3, 0, 5, 1, 4, 2], [5, 2, 0, 4, 1, 3]] {
            for idx in order {
                let (mut chunk, mask) = build_case(idx);
                let mut aq =
                    DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
                let mut ctx = SamplerContext::default();
                let surface =
                    MaterialNoiseSources::from_json(root, EmptySurface, &noise_defs).unwrap();
                apply_carving_mask_shared::<LegacyRandom, _, _>(
                    &mut chunk,
                    &mask,
                    &rule,
                    &mut shared,
                    TopMaterialInputs {
                        generation,
                        root,
                        surface,
                        preliminary_surface: Arc::clone(&prelim),
                        density_context: &mut ctx,
                    },
                    &mut aq,
                    &blocks,
                    |_| true,
                )
                .unwrap();
                assert_chunks_equal(&baseline[idx], &chunk, 0, 32, "shuffled shared reuse");
            }
        }
        assert!(shared.is_some());
    }

    #[test]
    fn bedrock_bare_names_match_carving_predicates_foreign_names_do_not() {
        // Bedrock palette spelling: bare vanilla names, plus foreign blocks
        // that merely share a vanilla path.
        let names = [
            "air",
            "bedrock",
            "grass_block",
            "mycelium",
            "dirt",
            "custom:bedrock",
            "custom:grass_block",
            "custom:dirt",
        ];
        let defaults: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, Tag::Int(i as i32)))
            .collect();
        let states: Vec<_> = names
            .iter()
            .map(|n| Tag::compound([("id", Tag::String((*n).into()))]))
            .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .unwrap();
        // Uncarvable tag spelled bare, as a Bedrock palette would.
        let uncarvable = BTreeSet::from(["bedrock".to_owned()]);
        let blocks = CarvingBlocks::from_registry(&registry, &uncarvable).unwrap();
        let flag = |name: &str| blocks.flags(registry.default_state(name).unwrap()).unwrap();
        assert_eq!(flag("bedrock"), 1, "bare bedrock is uncarvable");
        assert_eq!(flag("grass_block"), 2);
        assert_eq!(flag("mycelium"), 2);
        assert_eq!(flag("dirt"), 4);
        assert_eq!(flag("air"), 0);
        assert_eq!(flag("custom:bedrock"), 0, "foreign namespace not guessed");
        assert_eq!(flag("custom:grass_block"), 0);
        assert_eq!(flag("custom:dirt"), 0);
        // The namespaced tag spelling matches the bare registry too.
        let blocks = CarvingBlocks::from_registry(
            &registry,
            &BTreeSet::from(["minecraft:bedrock".to_owned()]),
        )
        .unwrap();
        assert_eq!(
            blocks.flags(registry.default_state("bedrock").unwrap()).unwrap(),
            1
        );
    }

    #[derive(Debug)]
    struct FailAtOriginSampler;
    impl DensitySampler for FailAtOriginSampler {
        fn sample_value(&self, _: &mut SamplerContext, pos: [i32; 3]) -> Result<f32, SampleError> {
            if pos == [0, 0, 0] {
                Err(SampleError::ZeroGradientPeriod)
            } else {
                Ok(0.0)
            }
        }
    }

    #[test]
    fn warm_cache_eager_density_origin_error_leaves_chunk_untouched() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();

        let generation = WorldGenerationContext::new(0, 32, 12);
        let root = LegacyRandom::new(123).fork_positional();
        let prelim: Arc<dyn DensitySampler> = Arc::new(ZeroSampler);
        let zero: Arc<dyn DensitySampler> = Arc::new(ZeroSampler);
        let failing: Arc<dyn DensitySampler> = Arc::new(FailAtOriginSampler);

        let pos = ChunkPos::new(1, 1);
        let ox = pos.x * 16;
        let oz = pos.z * 16;
        let columns = [(2, 3, 18), (7, 11, 8), (13, 5, 22)];
        let build_stone_chunk = || {
            let mut chunk =
                TerrainChunk::new(pos, 0, 32, &registry, SimpleStates { air, water, lava })
                    .unwrap();
            for (lx, lz, top_y) in columns {
                chunk
                    .set_block_worldgen(ox + lx, top_y, oz + lz, stone)
                    .unwrap();
                chunk
                    .set_block_worldgen(ox + lx, top_y - 1, oz + lz, stone)
                    .unwrap();
                chunk
                    .set_block_worldgen(ox + lx, top_y - 2, oz + lz, stone)
                    .unwrap();
            }
            chunk
        };
        let mut mask = CarvingMask::new(0, 31).unwrap();
        for (lx, lz, top_y) in columns {
            mask.carve(lx, top_y, lz).unwrap();
        }
        assert!(!mask.is_empty());

        for fail_on_richness in [false, true] {
            let rule = MaterialRule::Sequence(vec![
                MaterialRule::OreVein {
                    ore: mycelium,
                    raw_ore: stone,
                    filler: stone,
                    raw_ore_chance: 0.25,
                    density: if fail_on_richness {
                        Arc::clone(&zero)
                    } else {
                        Arc::clone(&failing)
                    },
                    richness: if fail_on_richness {
                        Arc::clone(&failing)
                    } else {
                        Arc::clone(&zero)
                    },
                    filler_gap: Arc::clone(&zero),
                    positive_y: [0, 31],
                },
                MaterialRule::Block(grass),
            ]);

            // Warm `shared` on chunk (1, 1) (off-origin), matching surface building
            // before carving, so `shared` is populated without sampling `[0, 0, 0]`.
            let mut shared = None;
            {
                let volume = DensityVolume::new([16, 32, 16], [ox, 0, oz], [1; 3]).unwrap();
                let sources = MaterialDensitySources::new(
                    EmptySurface,
                    volume,
                    Arc::clone(&prelim),
                    SamplerContext::default(),
                )
                .unwrap();
                let mut warmup_worker = MaterialConditions::<LegacyRandom, _>::with_possible_biomes(
                    generation, root, sources, None,
                );
                warmup_worker.add_shared_rule(&rule, &mut shared).unwrap();
            }
            assert!(
                shared
                    .as_ref()
                    .is_some_and(CompiledSurfaceRule::has_eager_density_bindings)
            );

            // Nonempty carve with no exposed dirt must still run eager origin
            // sampling, return the sample error, and leave every block untouched.
            let expected_unchanged = build_stone_chunk();
            let mut chunk = build_stone_chunk();
            let mut aquifer =
                DisabledAquifer::new(GlobalFluidPicker::new(12, water, lava, air), air);
            let mut density_context = SamplerContext::default();
            let err = apply_carving_mask_shared::<LegacyRandom, _, _>(
                &mut chunk,
                &mask,
                &rule,
                &mut shared,
                TopMaterialInputs {
                    generation,
                    root,
                    surface: EmptySurface,
                    preliminary_surface: Arc::clone(&prelim),
                    density_context: &mut density_context,
                },
                &mut aquifer,
                &blocks,
                |_| true,
            );
            assert!(
                matches!(
                    err,
                    Err(SurfaceError::Decode(DecodeError::Sample(
                        SampleError::ZeroGradientPeriod
                    )))
                ),
                "expected origin sample error for fail_on_richness={fail_on_richness}, got {err:?}"
            );
            assert_chunks_equal(
                &expected_unchanged,
                &chunk,
                0,
                32,
                "warm cache origin sampling error",
            );
        }
    }

    #[test]
    fn repeated_and_mixed_spelling_states_share_carving_flags() {
        // Consecutive states of one block (the flag cache), the same block
        // under bare / empty-namespace / `minecraft:` spellings, and a
        // foreign block that is itself in the uncarvable tag. Repeated
        // states differ by a property, as a real registry's do.
        let state = |name: &str, property: Option<(&str, &str)>| {
            let mut fields = vec![("id", Tag::String(name.into()))];
            if let Some((key, value)) = property {
                fields.push((
                    "properties",
                    Tag::compound([(key, Tag::String(value.into()))]),
                ));
            }
            Tag::compound(fields)
        };
        let states = vec![
            state("air", None),                                  // 0
            state("bedrock", None),                              // 1
            state("grass_block", Some(("snowy", "false"))),      // 2
            state("grass_block", Some(("snowy", "true"))),       // 3 (cached)
            state(":mycelium", None),                            // 4
            state("mycelium", None),                             // 5
            state("minecraft:dirt", None),                       // 6
            state("dirt", Some(("variant", "a"))),               // 7
            state("dirt", Some(("variant", "b"))),               // 8 (cached)
            state("custom:dirt", None),                          // 9 (foreign uncarvable)
            state("custom:grass_block", None),                   // 10 (foreign, not vanilla)
        ];
        let defaults: Vec<_> = [
            ("air", 0),
            ("bedrock", 1),
            ("grass_block", 2),
            (":mycelium", 4),
            ("mycelium", 5),
            ("minecraft:dirt", 6),
            ("dirt", 7),
            ("custom:dirt", 9),
            ("custom:grass_block", 10),
        ]
        .into_iter()
        .map(|(n, i)| (n, Tag::Int(i)))
        .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .unwrap();
        let uncarvable = BTreeSet::from(["bedrock".to_owned(), "custom:dirt".to_owned()]);
        let blocks = CarvingBlocks::from_registry(&registry, &uncarvable).unwrap();
        let flags: Vec<u8> = (0..11)
            .map(|i| blocks.flags(BlockStateId(i)).unwrap())
            .collect();
        assert_eq!(flags, [0, 1, 2, 2, 2, 2, 4, 4, 4, 1, 0]);
    }

    struct AlwaysWater {
        water: BlockStateId,
    }
    impl TerrainAquifer for AlwaysWater {
        fn compute_substance(
            &mut self,
            _: &mut SamplerContext,
            _: [i32; 3],
            _: f64,
        ) -> Result<Option<BlockStateId>, AquiferError> {
            Ok(Some(self.water))
        }
        fn should_schedule_fluid_update(&self) -> bool {
            true
        }
    }

    #[test]
    fn fluid_carve_marks_postprocessing_and_repairs_submerged_dirt() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        chunk.set_block_worldgen(2, 10, 3, grass).unwrap();
        chunk.set_block_worldgen(2, 9, 3, dirt).unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        mask.carve(2, 10, 3).unwrap();
        let mut aquifer = AlwaysWater { water };
        let mut density_context = SamplerContext::default();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(mycelium),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |_| true,
        )
        .unwrap();
        assert_eq!(chunk.block(2, 10, 3), water);
        assert_eq!(chunk.block(2, 9, 3), mycelium, "submerged dirt repaired");
        assert_eq!(
            chunk.postprocessing()[0],
            [BlockPos::new(2, 10, 3).pack_offset_coordinates()],
            "only the fluid carve is marked for postprocessing"
        );
        assert!(chunk.postprocessing()[1..].iter().all(Vec::is_empty));
    }

    #[test]
    fn empty_namespace_only_registry_satisfies_required_blocks() {
        // Regression: the flag scan canonicalizes `:grass_block` etc. to
        // vanilla, but the required-registry check only tried the
        // `minecraft:` and bare spellings, so a registry spelled entirely
        // with the empty namespace was rejected before any flag was built.
        let names = [":air", ":bedrock", ":grass_block", ":mycelium", ":dirt"];
        let defaults: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, Tag::Int(i as i32)))
            .collect();
        let states: Vec<_> = names
            .iter()
            .map(|n| Tag::compound([("id", Tag::String((*n).into()))]))
            .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .unwrap();
        for uncarvable in ["bedrock", "minecraft:bedrock", ":bedrock"] {
            let blocks =
                CarvingBlocks::from_registry(&registry, &BTreeSet::from([uncarvable.to_owned()]))
                    .unwrap();
            let flag = |name: &str| blocks.flags(registry.default_state(name).unwrap()).unwrap();
            assert_eq!(flag(":bedrock"), 1, "uncarvable spelled {uncarvable}");
            assert_eq!(flag(":grass_block"), 2);
            assert_eq!(flag(":mycelium"), 2);
            assert_eq!(flag(":dirt"), 4);
            assert_eq!(flag(":air"), 0);
        }
    }

    #[test]
    fn disjoint_runs_of_one_column_scan_top_to_bottom_and_share_found_surface() {
        // Regression: `mask.columns()` yields a column's disjoint runs
        // lowest-first and the apply loop used to reset `found_surface` per
        // run, so grass carved in an upper run never armed dirt repair under
        // a separate lower run of the same column (and the lower run was
        // carved first). Vanilla scans the column once, top to bottom.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        // Edge column x=0 (immediate repairs) and interior column x=2
        // (deferred repairs), each with an upper grass run and a lower
        // stone run separated by a gap, dirt below both carved cells.
        for lx in [0, 2] {
            chunk.set_block_worldgen(lx, 20, 3, grass).unwrap();
            chunk.set_block_worldgen(lx, 19, 3, dirt).unwrap();
            chunk.set_block_worldgen(lx, 10, 3, stone).unwrap();
            chunk.set_block_worldgen(lx, 9, 3, dirt).unwrap();
            mask.carve(lx, 20, 3).unwrap();
            mask.carve(lx, 10, 3).unwrap();
        }
        let mut aquifer = DisabledAquifer::new(GlobalFluidPicker::new(0, water, lava, air), air);
        let mut density_context = SamplerContext::default();
        let mut visited = Vec::new();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(mycelium),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |pos| {
                visited.push(pos);
                true
            },
        )
        .unwrap();
        // Packed column order (x outer, z inner), descending Y within each
        // column across both runs.
        assert_eq!(visited, [[0, 20, 3], [0, 10, 3], [2, 20, 3], [2, 10, 3]]);
        for lx in [0, 2] {
            assert_eq!(chunk.block(lx, 20, 3), air);
            assert_eq!(chunk.block(lx, 10, 3), air);
            assert_eq!(
                chunk.block(lx, 19, 3),
                mycelium,
                "dirt below the upper run repaired at x={lx}"
            );
            assert_eq!(
                chunk.block(lx, 9, 3),
                mycelium,
                "grass in the upper run arms repair below the lower run at x={lx}"
            );
        }
    }

    #[test]
    fn mixed_uncarvable_spellings_match_by_path_foreign_suffix_never_satisfies_vanilla() {
        // Regression: the required-registry check stripped `minecraft:` and
        // tried the remainder as a bare spelling, so a foreign
        // `custom:stone` registry entry satisfied an uncarvable
        // `minecraft:custom:stone` requirement even though the flag scan
        // (correctly) never marks `custom:stone` uncarvable. Mixed tag
        // spellings must still match by canonical path.
        let names = [
            "air",
            "bedrock",
            "stone",
            "grass_block",
            "mycelium",
            "dirt",
            "custom:bedrock",
            "custom:stone",
        ];
        let defaults: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, Tag::Int(i as i32)))
            .collect();
        let states: Vec<_> = names
            .iter()
            .map(|n| Tag::compound([("id", Tag::String((*n).into()))]))
            .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .unwrap();
        let uncarvable = BTreeSet::from([
            "bedrock".to_owned(),
            ":stone".to_owned(),
            "minecraft:dirt".to_owned(),
            "custom:bedrock".to_owned(),
        ]);
        let blocks = CarvingBlocks::from_registry(&registry, &uncarvable).unwrap();
        let flag = |name: &str| blocks.flags(registry.default_state(name).unwrap()).unwrap();
        assert_eq!(flag("bedrock"), 1, "bare tag entry");
        assert_eq!(flag("stone"), 1, "empty-namespace tag entry");
        assert_eq!(flag("dirt"), 1 | 4, "uncarvable dirt keeps its dirt flag");
        assert_eq!(flag("custom:bedrock"), 1, "foreign entry matches exactly");
        assert_eq!(flag("custom:stone"), 0, "foreign suffix not guessed vanilla");
        assert_eq!(flag("grass_block"), 2);
        // Neither vanilla spelling of a colon-bearing path is satisfied by
        // the foreign registry entry sharing its suffix.
        for required in ["minecraft:custom:stone", ":custom:stone", "custom:missing"] {
            assert!(
                CarvingBlocks::from_registry(&registry, &BTreeSet::from([required.to_owned()]))
                    .is_err(),
                "uncarvable {required} must not be satisfied by a foreign suffix"
            );
        }
    }

    struct AirAtTopStoneBelow {
        air: BlockStateId,
        stone: BlockStateId,
    }
    impl TerrainAquifer for AirAtTopStoneBelow {
        fn compute_substance(
            &mut self,
            _: &mut SamplerContext,
            pos: [i32; 3],
            _: f64,
        ) -> Result<Option<BlockStateId>, AquiferError> {
            Ok(Some(if pos[1] >= 20 { self.air } else { self.stone }))
        }
        fn should_schedule_fluid_update(&self) -> bool {
            false
        }
    }

    #[test]
    fn column_bounds_writes_keep_heightmaps_exact_across_edge_repair_and_deep_run() {
        // Regression guard for the column-bounds write path: carve and
        // repair writes share one bounds cache per column. In the edge
        // column the immediate dirt repair (dirt -> air over an air gap)
        // drops the heightmaps from 20 to 16; the next carve writes stone
        // at y=17, inside the pre-repair bound (18) but above the new
        // first available y, so stale bounds would skip its heightmap
        // update and leave the maps at 16 instead of 18. The interior
        // column's deep run exercises writes far below the bound plus a
        // deferred repair at column end.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        // Edge column x=0: stone to y=15, air gap 16..=18, dirt, grass.
        for y in 0..=15 {
            chunk.set_block_worldgen(0, y, 3, stone).unwrap();
        }
        chunk.set_block_worldgen(0, 19, 3, dirt).unwrap();
        chunk.set_block_worldgen(0, 20, 3, grass).unwrap();
        // Interior column x=2: solid stone to y=18, dirt, grass.
        for y in 0..=18 {
            chunk.set_block_worldgen(2, y, 3, stone).unwrap();
        }
        chunk.set_block_worldgen(2, 19, 3, dirt).unwrap();
        chunk.set_block_worldgen(2, 20, 3, grass).unwrap();

        let mut mask = CarvingMask::new(0, 31).unwrap();
        for y in 17..=20 {
            mask.carve(0, y, 3).unwrap();
        }
        mask.carve(2, 20, 3).unwrap();
        for y in 12..=17 {
            mask.carve(2, y, 3).unwrap();
        }
        let mut aquifer = AirAtTopStoneBelow { air, stone };
        let mut density_context = SamplerContext::default();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(air),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            // The edge column's gap cells are filtered out, so the stone
            // write at y=17 is the first carve after the repair.
            |pos| !(pos[0] == 0 && (pos[1] == 18 || pos[1] == 19)),
        )
        .unwrap();

        assert_eq!(chunk.block(0, 20, 3), air);
        assert_eq!(chunk.block(0, 19, 3), air, "edge dirt repaired to air");
        assert_eq!(chunk.block(0, 18, 3), air);
        assert_eq!(chunk.block(0, 17, 3), stone);
        assert_eq!(chunk.block(2, 20, 3), air);
        assert_eq!(chunk.block(2, 19, 3), air, "deferred dirt repaired to air");
        assert_eq!(chunk.block(2, 18, 3), stone);
        assert_eq!(chunk.block(2, 12, 3), stone);
        for kind in [
            crate::heightmap::HeightmapType::WorldSurfaceWg,
            crate::heightmap::HeightmapType::OceanFloorWg,
        ] {
            let map = chunk.heightmap(kind).expect("stage heightmap primed");
            assert_eq!(
                map.first_available(0, 3).unwrap(),
                18,
                "{kind:?}: stone carved after the repair raises the map again"
            );
            assert_eq!(
                map.first_available(2, 3).unwrap(),
                19,
                "{kind:?}: deep run and deferred repair leave stone at y=18 on top"
            );
        }
    }

    struct NoneAtCell {
        air: BlockStateId,
        cell: [i32; 3],
    }
    impl TerrainAquifer for NoneAtCell {
        fn compute_substance(
            &mut self,
            _: &mut SamplerContext,
            pos: [i32; 3],
            _: f64,
        ) -> Result<Option<BlockStateId>, AquiferError> {
            Ok(if pos == self.cell {
                None
            } else {
                Some(self.air)
            })
        }
        fn should_schedule_fluid_update(&self) -> bool {
            false
        }
    }

    #[test]
    fn below_flags_cache_never_outlives_a_rewrite_filter_skip_or_aquifer_skip() {
        // Regression guard for the below-cell flags cache: the dirt check
        // under a carved cell caches that cell's flags for the next
        // iteration of a contiguous run. The cache must not be used after
        // an edge column's immediate repair rewrites the cell (here to
        // uncarvable stone, which must then survive), nor applied to a
        // different cell after the cached cell is filtered out (the stone
        // below it is uncarvable and must survive), and an aquifer `None`
        // on the cached cell must leave its recorded repair alive.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(
            &registry,
            &BTreeSet::from(["minecraft:stone".to_owned()]),
        )
        .unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        // Edge column x=0 and interior columns x=2 (plain contiguous run),
        // x=4 (cached cell filtered out, uncarvable stone below it) and
        // x=6 (aquifer returns `None` on the cached cell).
        for lx in [0, 2, 4, 6] {
            chunk.set_block_worldgen(lx, 20, 3, grass).unwrap();
            chunk.set_block_worldgen(lx, 19, 3, dirt).unwrap();
            chunk
                .set_block_worldgen(lx, 18, 3, if lx == 4 { stone } else { dirt })
                .unwrap();
            chunk.set_block_worldgen(lx, 17, 3, dirt).unwrap();
            for y in 18..=20 {
                mask.carve(lx, y, 3).unwrap();
            }
        }
        let mut aquifer = NoneAtCell {
            air,
            cell: [6, 19, 3],
        };
        let mut density_context = SamplerContext::default();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(stone),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |pos| pos != [4, 19, 3],
        )
        .unwrap();
        // Expected [y=20, y=19, y=18, y=17] per column. Edge x=0: the
        // immediate repair turns dirt at 19 into uncarvable stone, which
        // survives; interior x=2 carves through both dirt cells and only
        // the deepest repair lands; x=4 keeps its uncarvable stone at 18
        // and the dirt below it; x=6 keeps the repair at 19 because the
        // aquifer left that cell uncarved.
        for (lx, expected) in [
            (0, [air, stone, air, stone]),
            (2, [air, air, air, stone]),
            (4, [air, stone, stone, dirt]),
            (6, [air, stone, air, stone]),
        ] {
            for (i, y) in (17..=20).rev().enumerate() {
                assert_eq!(
                    chunk.block(lx, y, 3),
                    expected[i],
                    "column x={lx} at y={y}"
                );
            }
        }
    }

    struct CountingAlternatingFluid {
        air: BlockStateId,
        water: BlockStateId,
        schedule_calls: std::cell::Cell<usize>,
    }
    impl TerrainAquifer for CountingAlternatingFluid {
        fn compute_substance(
            &mut self,
            _: &mut SamplerContext,
            pos: [i32; 3],
            _: f64,
        ) -> Result<Option<BlockStateId>, AquiferError> {
            // Water on even y, air on odd y: the fluid cache misses on
            // every cell of a contiguous run, so a stale cache entry
            // would mark air cells (or miss water cells) below.
            Ok(Some(if pos[1] % 2 == 0 {
                self.water
            } else {
                self.air
            }))
        }
        fn should_schedule_fluid_update(&self) -> bool {
            self.schedule_calls.set(self.schedule_calls.get() + 1);
            true
        }
    }

    #[test]
    fn fluid_schedule_resolved_once_and_fluid_cache_tracks_alternating_states() {
        // Regression guard for resolving `should_schedule_fluid_update`
        // once per apply (it used to be called per carved cell) and for
        // the last-state fluid cache: with alternating water/air
        // replacements only the water cells are marked for
        // postprocessing, and exposed dirt is still repaired.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(&registry, &BTreeSet::new()).unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        // x=2: grass over dirt plus a stone run below; x=4: grass over
        // dirt carved to air; x=6: a plain stone run.
        chunk.set_block_worldgen(2, 20, 3, grass).unwrap();
        chunk.set_block_worldgen(2, 19, 3, dirt).unwrap();
        mask.carve(2, 20, 3).unwrap();
        for y in 12..=17 {
            chunk.set_block_worldgen(2, y, 3, stone).unwrap();
            mask.carve(2, y, 3).unwrap();
        }
        chunk.set_block_worldgen(4, 21, 3, grass).unwrap();
        chunk.set_block_worldgen(4, 20, 3, dirt).unwrap();
        mask.carve(4, 21, 3).unwrap();
        for y in 12..=20 {
            chunk.set_block_worldgen(6, y, 3, stone).unwrap();
            mask.carve(6, y, 3).unwrap();
        }
        let mut aquifer = CountingAlternatingFluid {
            air,
            water,
            schedule_calls: std::cell::Cell::new(0),
        };
        let mut density_context = SamplerContext::default();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(mycelium),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |_| true,
        )
        .unwrap();
        assert_eq!(
            aquifer.schedule_calls.get(),
            1,
            "fluid scheduling is a property of the aquifer, resolved once"
        );
        assert_eq!(chunk.block(2, 20, 3), water);
        assert_eq!(chunk.block(2, 19, 3), mycelium, "submerged dirt repaired");
        assert_eq!(chunk.block(2, 17, 3), air);
        assert_eq!(chunk.block(2, 16, 3), water);
        assert_eq!(chunk.block(4, 21, 3), air);
        assert_eq!(chunk.block(4, 20, 3), mycelium, "dry dirt repaired");
        // Exactly the even-y (water) carved cells are marked; the
        // mycelium repairs carry no fluid and add no mark.
        let mut marks: Vec<_> = chunk.postprocessing().iter().flatten().copied().collect();
        marks.sort_unstable();
        let mut expected: Vec<_> = [(2, 20), (2, 16), (2, 14), (2, 12)]
            .into_iter()
            .chain([20, 18, 16, 14, 12].into_iter().map(|y| (6, y)))
            .map(|(x, y)| BlockPos::new(x, y, 3).pack_offset_coordinates())
            .collect();
        expected.sort_unstable();
        assert_eq!(marks, expected);
    }

    #[test]
    fn uncarvable_surface_block_still_arms_dirt_repair_below_later_carves() {
        // Regression: vanilla arms `found_surface` before the uncarvable
        // check, but the apply loop skipped uncarvable cells first, so
        // grass/mycelium placed in the uncarvable tag by a datapack
        // survived without arming dirt repair under a separate lower run
        // (or the next cell of the same run). Also pins the single-run
        // column path and the no-repair column between repairing ones:
        // x=6 records no repair, x=8 after it still repairs.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let water = registry.default_state("minecraft:water").unwrap();
        let lava = registry.default_state("minecraft:lava").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let grass = registry.default_state("minecraft:grass_block").unwrap();
        let mycelium = registry.default_state("minecraft:mycelium").unwrap();
        let dirt = registry.default_state("minecraft:dirt").unwrap();
        let blocks = CarvingBlocks::from_registry(
            &registry,
            &BTreeSet::from([
                "minecraft:grass_block".to_owned(),
                "minecraft:mycelium".to_owned(),
            ]),
        )
        .unwrap();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            SimpleStates { air, water, lava },
        )
        .unwrap();
        let mut mask = CarvingMask::new(0, 31).unwrap();
        // Multi-run columns: uncarvable surface over dirt, then a lower
        // stone run over dirt.
        for (lx, surface) in [(2, grass), (4, mycelium)] {
            chunk.set_block_worldgen(lx, 20, 3, surface).unwrap();
            chunk.set_block_worldgen(lx, 19, 3, dirt).unwrap();
            chunk.set_block_worldgen(lx, 10, 3, stone).unwrap();
            chunk.set_block_worldgen(lx, 9, 3, dirt).unwrap();
            mask.carve(lx, 20, 3).unwrap();
            mask.carve(lx, 10, 3).unwrap();
        }
        // Single-run column with no surface: dirt below stays dirt.
        for y in 12..=14 {
            chunk.set_block_worldgen(6, y, 3, stone).unwrap();
            mask.carve(6, y, 3).unwrap();
        }
        chunk.set_block_worldgen(6, 11, 3, dirt).unwrap();
        // Single contiguous run: uncarvable grass, carved stone, dirt.
        chunk.set_block_worldgen(8, 20, 3, grass).unwrap();
        chunk.set_block_worldgen(8, 19, 3, stone).unwrap();
        chunk.set_block_worldgen(8, 18, 3, dirt).unwrap();
        mask.carve(8, 20, 3).unwrap();
        mask.carve(8, 19, 3).unwrap();

        let mut aquifer = DisabledAquifer::new(GlobalFluidPicker::new(0, water, lava, air), air);
        let mut density_context = SamplerContext::default();
        let mut visited = Vec::new();
        apply_carving_mask::<LegacyRandom, _, _>(
            &mut chunk,
            &mask,
            MaterialRule::Block(mycelium),
            TopMaterialInputs {
                generation: WorldGenerationContext::new(0, 32, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: EmptySurface,
                preliminary_surface: Arc::new(ZeroSampler),
                density_context: &mut density_context,
            },
            &mut aquifer,
            &blocks,
            |pos| {
                visited.push(pos);
                true
            },
        )
        .unwrap();
        assert_eq!(
            visited,
            [
                [2, 20, 3],
                [2, 10, 3],
                [4, 20, 3],
                [4, 10, 3],
                [6, 14, 3],
                [6, 13, 3],
                [6, 12, 3],
                [8, 20, 3],
                [8, 19, 3],
            ]
        );
        for (lx, surface) in [(2, grass), (4, mycelium)] {
            assert_eq!(chunk.block(lx, 20, 3), surface, "uncarvable surface survives");
            assert_eq!(
                chunk.block(lx, 19, 3),
                dirt,
                "dirt under an uncarved surface cell is not repaired"
            );
            assert_eq!(chunk.block(lx, 10, 3), air);
            assert_eq!(
                chunk.block(lx, 9, 3),
                mycelium,
                "uncarvable surface at x={lx} arms repair below the lower run"
            );
        }
        assert_eq!(chunk.block(6, 12, 3), air);
        assert_eq!(chunk.block(6, 11, 3), dirt, "no surface, no repair");
        assert_eq!(chunk.block(8, 20, 3), grass);
        assert_eq!(chunk.block(8, 19, 3), air);
        assert_eq!(
            chunk.block(8, 18, 3),
            mycelium,
            "uncarvable grass arms repair within the same run"
        );
    }
}
