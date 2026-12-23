//! live48 lane `carving`: Bedrock boundary over the vendored
//! Horizon `worldgen::carving::apply_carving_mask`
//! (`crates/horizon-world/src/worldgen/carving.rs:69`, shared
//! form `:87`). LIVE (grep 2026-12-16): declared in
//! `src/live48/mod.rs`; production caller
//! `Gen::underground_features_uncached` in `src/worldgen.rs`
//! (reached via `chunk_overlay` -> `underground_features`)
//! calls `apply_mask_bedrock` under the
//! `options.caves` gate with the mask from
//! `live48::cave::horizon_carving_mask`, the snapshot
//! `CarvingHostAdapter`, the per-`Gen` `carving_shared`
//! slot, `surface_material_rule()` and `WalkQueries`; the local
//! `carve!` stamp + simplified repair are deleted, and
//! `outcome.carved` / `fluid_updates` / `writes` feed the
//! overlay, aquifer fluid queue and `Gen::put` there.
//! Nothing in this file reimplements Horizon's walk: packed
//! column order, top-to-bottom intervals, the real
//! uncarvable tag via `CarvingBlocks`, `found_surface`
//! (grass/mycelium) tracking even when the aquifer returns
//! no replacement, aquifer substance at density exactly
//! `0.0`, fluid postprocessing marks, and exposed-dirt
//! repair through the full top-material surface rule
//! (submerged variant included, edge columns immediate,
//! interior repairs deferred) are Horizon's own code
//! running on a synthetic `TerrainChunk` seeded from
//! Bedrock terrain names.
//!
//! Bedrock adaptation is only the boundary:
//! - a synthetic Java `BlockRegistry` whose palette is, in
//!   fixed order: required terrain names, the caller's
//!   `rule_block_names`, the caller's `uncarvable` set, then
//!   sorted extra terrain names found while seeding. The
//!   fixed prefix keeps rule/band state ids stable across
//!   chunks, so `apply_mask_shared` reuses one compiled
//!   rule exactly as Horizon's generator reuses `shared`:
//!   `apply_mask_bedrock` takes the caller's dedicated
//!   per-`Gen` `carving_shared` slot (never
//!   `Gen::surface_shared`, whose sentinel ids differ) and
//!   routes through `apply_mask_shared`, so production
//!   compiles the surface rule once per `Gen`, not per
//!   chunk. Reuse is sound because the rule
//!   (`surface_material_rule()`), `rule_block_names`
//!   (`material_stage::BLOCK_NAMES`) and the embedded
//!   uncarvable set are the same on every call; per-chunk
//!   queries/host answers are passed per call, not captured
//!   in the compiled rule. The generic non-shared
//!   `apply_mask` entry is test-only surface now (its
//!   production form is the shared path above).
//! - `worldgen::surface_material_rule` returns SENTINEL
//!   `BlockStateId`s indexing
//!   `live48::material_stage::BLOCK_NAMES`, and Horizon's
//!   `MaterialSurface::band` likewise returns clay-band
//!   sentinels `0..=6`. This file remaps every
//!   `MaterialRule::Block` / `OreVein` id through
//!   `rule_block_names` into palette ids and wraps the
//!   caller's `MaterialSurfaceQueries` to remap `band()`
//!   the same way. `biome()`/`biome_id()` are answered
//!   from the host's precomputed biomes (the aquifer
//!   adapter holds the host mutably during the Horizon
//!   call): exact-y (`CarvingHost::biome`) at potential
//!   repair cells, per-column surface
//!   (`CarvingHost::column_biome`) elsewhere, and an
//!   out-of-chunk query answers `None` instead of
//!   wrapping into a wrong column of this chunk.
//!   `possible_biomes`/`possible_biome_ids` are NOT
//!   delegated: the caller's set is surface-only, and
//!   Horizon's compile-time folding on it could fold a
//!   cave-biome condition to a constant before the
//!   exact-y answer is ever read. (The production
//!   `CarvingHostAdapter` in `worldgen.rs` honours this:
//!   `biome(pos)` answers `gen.cave_biome_at(pos)`
//!   falling back to the surface column biome, named via
//!   `material_biome_arc`, and `column_biome(x, z)`
//!   overrides with the surface answer, so the exact-y
//!   cave answer cannot poison the per-column fallback.)
//! - seeding: every column is seeded from the lower of
//!   `min(mask min_y) - 1` (the repair cell below the
//!   lowest carved cell) and its own column top (a low
//!   neighbour column must still prime the heightmap the
//!   repair gradient reads) up to the higher of the column
//!   top, the column's highest mask cell, and the top
//!   water block (`SEA_LEVEL - 1`) for submerged columns.
//!   Seeding only the mask cells would corrupt Horizon's
//!   repair: `top_material_cell` reads `WorldSurfaceWg`
//!   heightmap gradients from the chunk, and a carved
//!   surface must descend onto the real block below, not
//!   synthetic air. The host's `terrain` must therefore
//!   answer the REAL pre-carve block: density-cave air as
//!   `None`, sea water/ice above the column top by name,
//!   bedrock by name. Cost: a deep mask seeds most of the
//!   chunk volume (bounded by 256 x 384 name lookups);
//!   join-time before/after measurement still owed.
//! - the aquifer is the host's per-cell answer (`None` =
//!   Horizon `compute_substance` `None` = Solid, keep the
//!   original block; `Some((name, schedule))` = write that
//!   block, schedule a fluid update iff `schedule` and the
//!   block has fluid — Horizon checks both). Density
//!   passed to the host is Horizon's exact `0.0`.
//! - output is a diff: `writes` (final != seeded, Bedrock
//!   names, air variants canonicalised to plain air),
//!   `carved` (cells where the aquifer returned a substance
//!   and Horizon wrote it — including over seeded water/air,
//!   which downstream ore/blob/cave-decoration consumers
//!   read as non-solid), and `fluid_updates` decoded from
//!   the chunk's postprocessing marks, deduplicated in
//!   mark order (an edge-column fluid repair can be marked
//!   again when its cell is then carved). On a mid-mask
//!   Horizon error the prefix already written into the
//!   synthetic chunk is diffed and returned with
//!   `partial_error` naming the failure, matching Horizon's
//!   generator keeping prior writes; the caller stamps the
//!   prefix and logs the error. Validation refusals before
//!   the Horizon call still return `Err` with no diff.
//!
//! Behaviour vs the deleted local application (intended,
//! vanilla/Horizon, NOT output-preserving): uncarvable is
//! the real tag set, not bedrock+height+density-solid;
//! mask cells in sea water, ice, or density-cave air are
//! aquifer-asked exactly as vanilla does on the
//! pre-lighting chunk; exposed-dirt repair re-runs the
//! full surface rule (biome/noise/water/bandlands,
//! submerged included); a Solid aquifer result on a grass
//! cell still arms the dirt repair below it.
//!
//! Remaining honest limits (not in-file fixable):
//! - `UNCARVABLE_BLOCKS` embeds the vanilla tag's one value
//!   (`minecraft:bedrock`) from the current minecraft.wiki
//!   Block_tag page, NOT a 1.21.50 datapack extraction (none
//!   ships in this repo); pin against 1.21.50 data/BDS
//!   before claiming vanilla. The 7-block set
//!   bedrock/chest/spawner/end_portal_frame/
//!   reinforced_deepslate/trial_spawner/vault is
//!   `minecraft:features_cannot_replace`, a different tag —
//!   carvers DO carve those other six.
//! - seeding authority (closed): the caller seeds from
//!   the staged chunk itself -- `Gen::staged_chunk`
//!   caches the material_stage fill+walk result per
//!   (cx, cz, beard state) and both carving seeding and
//!   `generate` extraction consume that same chunk, so
//!   snow/powder-snow/ice/frozen-ocean skin, aquifer
//!   fluids and density-cave air seed exactly as staged;
//!   the surface-profile seeding duplicate is deleted.
//! - the preliminary-surface sampler wraps density's
//!   `preliminary_surface_level` with a per-column cache
//!   (the compiled density root is private); equal in
//!   value, not identical in cost to Horizon's generator.
//! - golden re-pin from printed actuals, BDS 1.21.50 diff,
//!   cargo test run and EXBY phone test are owed by the
//!   coordinator; this lane ran no cargo and claims no
//!   phone-proven/vanilla output.
use horizon_core::{
    carving::CarvingMask,
    density::{DensitySampler, SampleError, SamplerContext},
    nbt::Tag,
    position::{BlockPos, ChunkPos},
    random::{RandomSource, XoroshiroRandom},
};
use horizon_world::{
    heightmap::{HeightmapState, HeightmapType},
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        aquifer::AquiferError,
        carving::{apply_carving_mask, apply_carving_mask_shared, CarvingBlocks},
        material_condition::{
            CompiledSurfaceRule, MaterialRule, MaterialRuleError, MaterialSurfaceQueries,
        },
        material_stage::{SurfaceError, TopMaterialInputs},
        terrain::{TerrainAquifer, TerrainBlockStates, TerrainChunk, TerrainError},
        DecodeError,
    },
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex},
};

/// Overworld build bounds the synthetic chunk is seeded over
/// (`features::bedrock_carver_context`: min_y -64, height 384).
const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;
const MAX_Y: i32 = MIN_Y + HEIGHT - 1;
/// Sea-level datum the seeding constants assume.
const SEA_LEVEL: i32 = crate::features::SEA_LEVEL;
/// Top water block y (`features::SEA_LEVEL` is the 63 datum).
const TOP_WATER_Y: i32 = SEA_LEVEL - 1;

/// Vanilla `minecraft:uncarvable` block tag, embedded
/// exactly one value, `minecraft:bedrock`
/// (minecraft.wiki Block_tag, re-checked
/// 2026-12-16; current wiki, NOT a 1.21.50 datapack
/// extraction — pin owed, see module header). Not to
/// confuse with `minecraft:features_cannot_replace`
/// (bedrock/chest/spawner/end_portal_frame/
/// reinforced_deepslate/trial_spawner/vault) — carvers DO
/// carve those other six in vanilla. No datapack bundle
/// ships with this server, so the tag lives here like
/// `rule_test::TAGS` instead of being read via the vendored
/// generator's `tag_set("minecraft:uncarvable")`.
pub const UNCARVABLE_BLOCKS: &[&str] = &["minecraft:bedrock"];

/// `UNCARVABLE_BLOCKS` in the set shape `ApplyMask` takes;
/// build once per `Gen` and reuse (palette prefix stays
/// stable for `apply_mask_shared`).
pub fn uncarvable_blocks() -> BTreeSet<String> {
    UNCARVABLE_BLOCKS.iter().map(|name| (*name).to_owned()).collect()
}

/// Bedrock-side host: real pre-carve terrain, aquifer answers,
/// per-column biome. See the module header for the exact
/// `worldgen.rs` adapter. All positions are world coordinates
/// inside the target chunk.
///
/// Contract (the tests below pin the observable
/// parts):
/// - Snapshot consistency: `column_top`, `terrain` and
///   `biome` must answer from ONE pre-carve snapshot for
///   the whole call. `column_top` is that snapshot's
///   terrain surface (highest terrain block; below the
///   water surface on submerged columns, where `terrain`
///   answers water/ice above it) and must lie in
///   `MIN_Y..=MAX_Y` or the call is refused. Answers that
///   change mid-call (e.g. re-reading a column cache a
///   neighbour chunk just invalidated) corrupt the repair
///   heightmap silently; pre-bind a snapshot instead.
/// - Call order/counts: validation first (generation,
///   uncarvable, rule ids, mask/target bounds — a refused
///   or empty-mask call touches the host ZERO times);
///   then `filter` once per mask cell, `column_biome`
///   once per column plus `biome` once per distinct
///   potential repair cell (below a non-rejected mask
///   cell, at its exact y),
///   `column_top` once per column and `terrain`
///   once per seeded cell; then `aquifer` at most once
///   per mask cell that is neither filter-rejected nor
///   uncarvable, in Horizon's packed column order,
///   top-to-bottom within a column. No host method is
///   called re-entrantly, and none may assume a later
///   phase has run.
/// - `aquifer` may mutate host cache state (the Bedrock
///   adapter's aquifer cache) but must be deterministic
///   for a given position+density: on `Err` no diff is
///   returned yet earlier aquifer calls have happened, so
///   a retry must not observe different answers.
/// - Names are Java/Bedrock `minecraft:*` names. Air
///   variants (`air`/`cave_air`/`void_air`) normalise to
///   air on both `terrain` and `aquifer`; any other
///   aquifer name outside the palette fails the whole
///   application (see `aquifer`).
pub trait CarvingHost {
    /// Column surface height (top terrain block y).
    fn column_top(&mut self, x: i32, z: i32) -> i32;
    /// Real pre-carve block at a cell, `None` for air
    /// (including density-cave air). Sea water/ice and bedrock
    /// are answered by name.
    fn terrain(&mut self, x: i32, y: i32, z: i32) -> Option<&'static str>;
    /// Horizon aquifer substance at `density` (always `0.0`
    /// from `apply_carving_mask`): `None` = Solid, keep the
    /// original block; `Some((name, schedule))` = write `name`,
    /// schedule a fluid update iff `schedule` (Horizon also
    /// requires the written block to have fluid). `name` must
    /// be in the palette (required air/water/lava/bedrock/
    /// stone/deepslate/grass/mycelium/dirt, a rule name, an
    /// uncarvable name, or a seeded terrain name); anything
    /// else fails the Horizon application mid-mask; the
    /// prefix diff returns with `partial_error` set.
    fn aquifer(&mut self, position: [i32; 3], density: f64)
        -> Option<(&'static str, bool)>;
    /// Biome at `position` as a Java name
    /// (`minecraft:plains`), at the position's exact y;
    /// read before the Horizon call once per potential
    /// repair cell, so a 3-D (cave) biome answer is
    /// honoured where Horizon evaluates the repair rule.
    /// A host with cave biomes MUST answer the cave biome
    /// winning at `position.y` here (production:
    /// `Gen::cave_biome_at`), falling back to the surface
    /// biome only when no cave biome wins. `None` makes
    /// Biome conditions in the surface rule error if a
    /// repair evaluates them.
    fn biome(&mut self, position: BlockPos) -> Option<Arc<str>>;
    /// Surface biome of a column, the fallback for biome
    /// queries away from a potential repair cell. Kept
    /// separate from `biome` so an exact-y cave answer
    /// cannot poison the fallback at whatever height a
    /// column probe would use. Default: `biome` at y=0,
    /// correct only for hosts whose `biome` is already
    /// surface-only; exact-y hosts MUST override.
    fn column_biome(&mut self, x: i32, z: i32) -> Option<Arc<str>> {
        self.biome(BlockPos::new(x, 0, z))
    }
    /// Horizon carving filter: receives local x/z and absolute
    /// y, before any block or aquifer lookup. Default keeps
    /// every cell (no blending filter on Bedrock). Rejected
    /// cells are precomputed from the mask before the call.
    fn filter(&mut self, _local: [i32; 3]) -> bool {
        true
    }
}

/// One mask application. `rule` block ids index
/// `rule_block_names` (sentinels, as `worldgen` builds them);
/// `uncarvable` is the vanilla `minecraft:uncarvable` tag set
/// (`uncarvable_blocks()`) and must contain
/// `minecraft:bedrock`.
pub struct ApplyMask<'a, R: RandomSource, S: MaterialSurfaceQueries, H: CarvingHost> {
    pub target: (i32, i32),
    pub mask: &'a CarvingMask,
    pub rule: MaterialRule,
    pub rule_block_names: &'a [&'static str],
    pub uncarvable: &'a BTreeSet<String>,
    pub inputs: TopMaterialInputs<'a, R, S>,
    pub host: &'a mut H,
}

/// Diff of one Horizon mask application, Bedrock names.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CarvingOutcome {
    /// Cells whose final block differs from the seeded
    /// terrain, in seeding order (column x, then z, then y).
    pub writes: Vec<((i32, i32, i32), &'static str)>,
    /// Cells where the aquifer returned a substance and
    /// Horizon wrote it (repair cells are not included).
    pub carved: Vec<(i32, i32, i32)>,
    /// Fluid postprocessing positions Horizon marked.
    pub fluid_updates: Vec<(i32, i32, i32)>,
    /// Horizon failed mid-mask; writes/carved/fluid_updates
    /// are the prefix Horizon had already applied to the
    /// synthetic chunk (its generator keeps prior writes),
    /// and this names the error. `None` on a clean run.
    /// Validation refusals still return `Err` with no diff:
    /// nothing was applied yet.
    pub partial_error: Option<String>,
}

#[derive(Debug)]
pub enum CarvingError {
    /// Horizon `apply_carving_mask` setup failed before
    /// any write. Mid-mask failures return the prefix diff
    /// with `CarvingOutcome::partial_error` instead.
    Surface(SurfaceError),
    Terrain(TerrainError),
    Registry(std::io::Error),
    /// A rule block id outside `rule_block_names`.
    UnknownRuleBlock(u32),
    /// Rule tree deeper than Horizon's own compile cap
    /// (256, material_condition): refused before the host
    /// is touched instead of recursing forever on a cyclic
    /// `Reference` in validation/remapping.
    RuleTooDeep,
    /// `uncarvable` without `minecraft:bedrock`: refused
    /// rather than carving bedrock (see header).
    MissingBedrockUncarvable,
    /// Generation context is not the overworld -64/384,
    /// sea level 63 the synthetic chunk is seeded over.
    InvalidGeneration,
    /// A mask cell outside `MIN_Y..=MAX_Y`: Horizon would
    /// record it carved while the synthetic chunk silently
    /// drops the write (void-air section), so refuse
    /// before touching the host. The production mask is
    /// bounded -63..=312 (`features::horizon_carve_origin`).
    InvalidMaskY(i32),
    /// Target chunk whose world origin overflows `i32`.
    InvalidTarget((i32, i32)),
    /// `column_top` outside `MIN_Y..=MAX_Y` at (x, z):
    /// seeding/heightmap arithmetic would clamp it into a
    /// surface the host never claimed.
    InvalidColumnTop { x: i32, z: i32, top: i32 },
}
impl From<SurfaceError> for CarvingError {
    fn from(value: SurfaceError) -> Self {
        Self::Surface(value)
    }
}
impl From<TerrainError> for CarvingError {
    fn from(value: TerrainError) -> Self {
        Self::Terrain(value)
    }
}

/// Apply `mask` through Horizon's `apply_carving_mask`.
#[cfg(all(test, feature = "g2-tests"))]
pub fn apply_mask<R, S, H>(request: ApplyMask<'_, R, S, H>)
    -> Result<CarvingOutcome, CarvingError>
where
    R: RandomSource,
    R::Positional: Clone,
    S: MaterialSurfaceQueries,
    H: CarvingHost,
{
    apply_inner(request, None)
}

/// `apply_mask` with the surface rule compiled once into
/// `shared`, as Horizon's generator does per worker. Reuse is
/// sound only across calls with the same rule,
/// `rule_block_names` and `uncarvable` (the palette prefix
/// rule/band ids resolve through is fixed; extra terrain
/// names sort after it). Never reuse a slot compiled for a
/// different id space (e.g. `Gen::surface_shared`, whose
/// rule holds material_stage sentinel ids, not these
/// palette-remapped ids).
pub fn apply_mask_shared<R, S, H>(
    request: ApplyMask<'_, R, S, H>,
    shared: &mut Option<CompiledSurfaceRule<R>>,
) -> Result<CarvingOutcome, CarvingError>
where
    R: RandomSource,
    R::Positional: Clone,
    S: MaterialSurfaceQueries,
    H: CarvingHost,
{
    apply_inner(request, Some(shared))
}

/// Per-`Gen` compiled-rule slot for `apply_mask_bedrock`:
/// Horizon's generator `shared`, dedicated to this lane's
/// palette-remapped id space. Never substitute
/// `Gen::surface_shared` (material_stage sentinel ids).
pub type CarvingSharedRule = Option<CompiledSurfaceRule<XoroshiroRandom>>;

/// Caller-ready Bedrock entry: `apply_mask_shared` with
/// every Bedrock constant filled in — embedded vanilla
/// uncarvable tag, `material_stage::BLOCK_NAMES` rule names
/// (so `rule` must be a worldgen surface rule whose sentinel
/// ids index that table, band sentinels 0..=6 included),
/// `features::bedrock_carver_context` generation, the seed
/// root positional exactly as `Gen::new` builds it, and a
/// preliminary-surface sampler over `preliminary_level`
/// (`DensityEngine::preliminary_surface_level`). The
/// caller supplies seed/target/mask/rule/queries/host and
/// its per-`Gen` `shared` slot, reused across chunks (see
/// the module header for why reuse is sound here); see
/// the header for the production caller and the
/// staged-chunk seeding the caller supplies via its host.
pub fn apply_mask_bedrock<S, H, F>(
    seed: i64,
    target: (i32, i32),
    mask: &CarvingMask,
    rule: MaterialRule,
    surface: S,
    preliminary_level: F,
    host: &mut H,
    shared: &mut CarvingSharedRule,
) -> Result<CarvingOutcome, CarvingError>
where
    S: MaterialSurfaceQueries,
    H: CarvingHost,
    F: Fn(i32, i32) -> i32 + Send + Sync + 'static,
{
    let uncarvable = uncarvable_blocks();
    let mut density_context = SamplerContext::default();
    apply_mask_shared(ApplyMask {
        target,
        mask,
        rule,
        rule_block_names: crate::live48::material_stage::BLOCK_NAMES,
        uncarvable: &uncarvable,
        inputs: TopMaterialInputs::<XoroshiroRandom, S> {
            generation: crate::features::bedrock_carver_context(),
            root: crate::live48::material_extensions::root_positional(seed),
            surface,
            preliminary_surface: preliminary_sampler(preliminary_level),
            density_context: &mut density_context,
        },
        host,
    }, shared)
}

fn apply_inner<R, S, H>(
    request: ApplyMask<'_, R, S, H>,
    shared: Option<&mut Option<CompiledSurfaceRule<R>>>,
) -> Result<CarvingOutcome, CarvingError>
where
    R: RandomSource,
    R::Positional: Clone,
    S: MaterialSurfaceQueries,
    H: CarvingHost,
{
    let ApplyMask {
        target,
        mask,
        rule,
        rule_block_names,
        uncarvable,
        inputs,
        host,
    } = request;
    if inputs.generation.min_y != MIN_Y
        || inputs.generation.height != HEIGHT
        || inputs.generation.sea_level != SEA_LEVEL
    {
        return Err(CarvingError::InvalidGeneration);
    }
    if !uncarvable.contains("minecraft:bedrock") {
        return Err(CarvingError::MissingBedrockUncarvable);
    }
    check_rule_ids(&rule, rule_block_names.len(), 0)?;
    if mask.is_empty() {
        // Horizon returns Ok before touching the chunk; do not
        // seed or query the host either.
        return Ok(CarvingOutcome::default());
    }
    let (cx, cz) = target;
    if cx.checked_mul(16).is_none() || cz.checked_mul(16).is_none() {
        return Err(CarvingError::InvalidTarget(target));
    }
    for column in mask.columns() {
        if column.min_y < MIN_Y || column.max_y > MAX_Y {
            return Err(CarvingError::InvalidMaskY(
                if column.min_y < MIN_Y {
                    column.min_y
                } else {
                    column.max_y
                },
            ));
        }
    }
    // Per-column mask extent + rejected filter cells + biomes,
    // all read from the host before the aquifer adapter takes
    // it mutably for the Horizon call.
    let mut column_mask_max = [i32::MIN; 256];
    let mut seed_lo = i32::MAX;
    let mut rejected: HashSet<(i32, i32, i32)> = HashSet::new();
    // Potential repair cells (below a carved cell), world
    // coords: Horizon evaluates the surface rule there, and
    // its Biome condition reads the biome at that exact
    // position — a cave biome below a surface column must
    // not be answered with the column's surface biome.
    let mut repair_cells: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    for column in mask.columns() {
        seed_lo = seed_lo.min(column.min_y);
        let index = (column.x * 16 + column.z) as usize;
        column_mask_max[index] = column_mask_max[index].max(column.max_y);
        for y in column.min_y..=column.max_y {
            if !host.filter([column.x, y, column.z]) {
                rejected.insert((column.x, y, column.z));
            } else if y > MIN_Y {
                repair_cells.insert((cx * 16 + column.x, y - 1, cz * 16 + column.z));
            }
        }
    }
    // One below the lowest carved cell: the repair candidate.
    let seed_lo = (seed_lo - 1).max(MIN_Y);
    let mut biomes: Vec<Option<Arc<str>>> = Vec::with_capacity(256);
    for lx in 0..16 {
        for lz in 0..16 {
            biomes.push(host.column_biome(cx * 16 + lx, cz * 16 + lz));
        }
    }
    let repair_biomes: HashMap<(i32, i32, i32), Option<Arc<str>>> = repair_cells
        .into_iter()
        .map(|(x, y, z)| ((x, y, z), host.biome(BlockPos::new(x, y, z))))
        .collect();

    // Seed real pre-carve terrain (see header for why the full
    // column span, not just mask cells).
    let mut seeded: Vec<((i32, i32, i32), Option<&'static str>)> = Vec::new();
    for lx in 0..16 {
        for lz in 0..16 {
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            let top = host.column_top(x, z);
            if !(MIN_Y..=MAX_Y).contains(&top) {
                return Err(CarvingError::InvalidColumnTop { x, z, top });
            }
            let mut hi = top.max(column_mask_max[(lx * 16 + lz) as usize]);
            if top < TOP_WATER_Y {
                hi = hi.max(TOP_WATER_Y);
            }
            // Seed from the column top when it sits
            // below the mask floor, else this column primes
            // as chunk-floor air and the repair gradient
            // reads a cliff that does not exist.
            for y in seed_lo.min(top)..=hi.min(MAX_Y) {
                let name = match host.terrain(x, y, z) {
                    Some(
                        "minecraft:air"
                        | "minecraft:cave_air"
                        | "minecraft:void_air",
                    ) => None,
                    name => name,
                };
                seeded.push(((x, y, z), name));
            }
        }
    }

    // Palette: fixed prefix (required, rule names, uncarvable),
    // then sorted extra terrain names.
    let mut palette = Palette::default();
    for name in [
        "minecraft:air",
        "minecraft:void_air",
        "minecraft:cave_air",
        "minecraft:grass_block",
        "minecraft:mycelium",
        "minecraft:dirt",
        "minecraft:water",
        "minecraft:lava",
        "minecraft:bedrock",
        "minecraft:stone",
        "minecraft:deepslate",
    ] {
        palette.add_static(name);
    }
    let rule_ids: Vec<BlockStateId> = rule_block_names
        .iter()
        .map(|name| BlockStateId(palette.add_static(name)))
        .collect();
    for name in uncarvable {
        palette.add_owned(name);
    }
    let mut extras: BTreeSet<&'static str> = BTreeSet::new();
    for (_, name) in &seeded {
        if let Some(name) = name {
            extras.insert(name);
        }
    }
    for name in extras {
        palette.add_static(name);
    }

    let registry = palette.registry()?;
    let blocks = CarvingBlocks::from_registry(&registry, uncarvable)?;
    let mut chunk = TerrainChunk::new(
        ChunkPos::new(cx, cz),
        MIN_Y,
        HEIGHT,
        &registry,
        PaletteStates {
            props: palette.props(),
        },
    )?;
    for &((x, y, z), name) in &seeded {
        if let Some(name) = name {
            if name != "minecraft:air" {
                chunk.set_block_worldgen(x, y, z, BlockStateId(palette.id(name)))?;
            }
        }
    }
    // Repair gradients read WorldSurfaceWg; prime it from the
    // seeded terrain before Horizon writes anything.
    chunk.prime_heightmaps(&[HeightmapType::WorldSurfaceWg])?;

    let rule = remap_rule(rule, &rule_ids);
    let inputs = TopMaterialInputs {
        generation: inputs.generation,
        root: inputs.root,
        surface: RemapQueries {
            inner: inputs.surface,
            band_ids: rule_ids,
            biomes,
            repair_biomes,
            target,
        },
        preliminary_surface: inputs.preliminary_surface,
        density_context: inputs.density_context,
    };
    let mut aquifer = HostAquifer {
        host,
        palette: &palette.index,
        carved: Vec::new(),
        written_names: HashMap::new(),
        schedule: false,
    };
    let filter = |local: [i32; 3]| !rejected.contains(&(local[0], local[1], local[2]));
    // Horizon generator behaviour on a mid-mask error:
    // writes already applied to the chunk stay. Capture
    // the error and still diff the prefix instead of
    // discarding the whole chunk's carving.
    let apply_result = match shared {
        Some(shared) => apply_carving_mask_shared(
            &mut chunk,
            mask,
            &rule,
            shared,
            inputs,
            &mut aquifer,
            &blocks,
            filter,
        ),
        None => apply_carving_mask(
            &mut chunk,
            mask,
            rule,
            inputs,
            &mut aquifer,
            &blocks,
            filter,
        ),
    };
    let partial_error = apply_result.err().map(|e| format!("{e:?}"));

    let HostAquifer {
        carved,
        written_names,
        ..
    } = aquifer;
    let mut outcome = CarvingOutcome {
        carved,
        partial_error,
        ..CarvingOutcome::default()
    };
    for &((x, y, z), seeded_name) in &seeded {
        let final_id = chunk.block(x, y, z).0 as usize;
        // Canonicalise the final name the same way seeding
        // canonicalised `seeded_name`: every air variant is
        // `None`. Without this, a seeded air cell (`None`)
        // that Horizon carves to `minecraft:air`
        // (`Some("minecraft:air")`) diffs as a spurious
        // air-over-air write, and a rule/band `cave_air` /
        // `void_air` replacement would stamp a name Bedrock
        // does not have instead of plain air.
        // A name that entered the palette only through the
        // owned uncarvable set has no static entry; if the
        // aquifer wrote it, `written_names` carries the
        // host's static name for that id. Without this the
        // diff read it as `None` and stamped silent air.
        let final_name = match palette
            .static_name(final_id)
            .or_else(|| written_names.get(&(final_id as u32)).copied())
        {
            Some(
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air",
            ) => None,
            name => name,
        };
        if final_name != seeded_name {
            // `None` here is air: rule/band/seeded names are
            // static palette entries, aquifer names resolve
            // through `written_names` above.
            outcome
                .writes
                .push(((x, y, z), final_name.unwrap_or("minecraft:air")));
        }
    }
    // Horizon's `mark_postprocessing` pushes duplicates
    // (an edge-column fluid repair marked again when its
    // cell is then carved to a scheduled fluid); the
    // caller's fluid queue must see each cell once.
    let mut marked: HashSet<(i32, i32, i32)> = HashSet::new();
    for (section, marks) in chunk.postprocessing().iter().enumerate() {
        for &mark in marks {
            let pos = (
                cx * 16 + i32::from(mark & 15),
                MIN_Y + section as i32 * 16 + i32::from((mark >> 4) & 15),
                cz * 16 + i32::from((mark >> 8) & 15),
            );
            if marked.insert(pos) {
                outcome.fluid_updates.push(pos);
            }
        }
    }
    Ok(outcome)
}

/// Synthetic palette: name -> state id, in insertion order.
#[derive(Default)]
struct Palette {
    /// (name, static name if a Bedrock caller supplied it).
    entries: Vec<(String, Option<&'static str>)>,
    index: HashMap<String, u32>,
}
impl Palette {
    fn add_static(&mut self, name: &'static str) -> u32 {
        if let Some(&id) = self.index.get(name) {
            // Promote an owned (uncarvable-only) entry.
            self.entries[id as usize].1 = Some(name);
            return id;
        }
        let id = self.entries.len() as u32;
        self.entries.push((name.to_owned(), Some(name)));
        self.index.insert(name.to_owned(), id);
        id
    }
    fn add_owned(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.index.get(name) {
            return id;
        }
        let id = self.entries.len() as u32;
        self.entries.push((name.to_owned(), None));
        self.index.insert(name.to_owned(), id);
        id
    }
    fn id(&self, name: &str) -> u32 {
        self.index[name]
    }
    fn static_name(&self, id: usize) -> Option<&'static str> {
        self.entries.get(id).and_then(|entry| entry.1)
    }
    fn registry(&self) -> Result<BlockRegistry, CarvingError> {
        let states: Vec<Tag> = self
            .entries
            .iter()
            .map(|(name, _)| Tag::compound([("id", Tag::String(name.as_str().into()))]))
            .collect();
        let defaults: Vec<(&str, Tag)> = self
            .entries
            .iter()
            .enumerate()
            .map(|(id, (name, _))| (name.as_str(), Tag::Int(id as i32)))
            .collect();
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .map_err(CarvingError::Registry)
    }
    fn props(&self) -> Vec<CellProps> {
        self.entries
            .iter()
            .map(|(name, _)| {
                let air = matches!(
                    name.as_str(),
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                );
                // Fluid-bearing states Horizon checks via
                // `has_fluid` for postprocessing marks: the
                // liquids, their Bedrock flowing forms, and
                // the waterlogged-by-default terrain blocks.
                let fluid = matches!(
                    name.as_str(),
                    "minecraft:water"
                        | "minecraft:lava"
                        | "minecraft:flowing_water"
                        | "minecraft:flowing_lava"
                        | "minecraft:kelp"
                        | "minecraft:kelp_plant"
                        | "minecraft:seagrass"
                        | "minecraft:tall_seagrass"
                        | "minecraft:bubble_column"
                );
                // Powder snow does not block motion
                // (entities sink through it), matching
                // `live48::material_stage`'s sentinel props.
                let motion = !air && !fluid && name != "minecraft:powder_snow";
                CellProps {
                    air,
                    air_block: name == "minecraft:air",
                    fluid,
                    motion,
                    no_leaves: motion && !name.ends_with("_leaves"),
                }
            })
            .collect()
    }
}

/// Heightmap properties by palette name.
#[derive(Clone, Copy)]
struct CellProps {
    air: bool,
    air_block: bool,
    fluid: bool,
    motion: bool,
    no_leaves: bool,
}
impl HeightmapState for CellProps {
    fn is_air(self) -> bool {
        self.air
    }
    fn is_air_block(self) -> bool {
        self.air_block
    }
    fn has_fluid(self) -> bool {
        self.fluid
    }
    fn blocks_motion_in_heightmap(self) -> bool {
        self.motion
    }
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.no_leaves
    }
}
struct PaletteStates {
    props: Vec<CellProps>,
}
impl TerrainBlockStates for PaletteStates {
    type State = CellProps;
    fn heightmap_state(&self, id: BlockStateId) -> CellProps {
        self.props[id.0 as usize]
    }
}

/// Host aquifer as Horizon's `TerrainAquifer`; records every
/// cell Horizon writes through it.
struct HostAquifer<'h, H: CarvingHost> {
    host: &'h mut H,
    palette: &'h HashMap<String, u32>,
    carved: Vec<(i32, i32, i32)>,
    /// Palette id -> host static name for every substance
    /// written; resolves owned (uncarvable-only) palette
    /// entries in the outcome diff.
    written_names: HashMap<u32, &'static str>,
    schedule: bool,
}
impl<H: CarvingHost> TerrainAquifer for HostAquifer<'_, H> {
    fn compute_substance(
        &mut self,
        _context: &mut SamplerContext,
        position: [i32; 3],
        density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError> {
        self.schedule = false;
        match self.host.aquifer(position, density) {
            None => Ok(None),
            Some((name, schedule)) => {
                // Bedrock has one air; a cave_air/void_air
                // stamp would degrade to stone in the
                // overlay runtime lookup.
                let name = match name {
                    "minecraft:cave_air" | "minecraft:void_air" => {
                        "minecraft:air"
                    }
                    name => name,
                };
                let id = self
                    .palette
                    .get(name)
                    .copied()
                    .ok_or(AquiferError::MissingBlock)?;
                self.schedule = schedule;
                self.written_names.insert(id, name);
                self.carved.push((position[0], position[1], position[2]));
                Ok(Some(BlockStateId(id)))
            }
        }
    }
    fn should_schedule_fluid_update(&self) -> bool {
        self.schedule
    }
}

/// Caller queries with sentinel remapping: `band()` ids index
/// `rule_block_names` exactly like rule block ids; `biome()`
/// answers the host's precomputed biome — exact-y at
/// potential repair cells, per-column elsewhere in the
/// target chunk, `None` outside it. Everything else
/// delegates unchanged.
struct RemapQueries<S> {
    inner: S,
    band_ids: Vec<BlockStateId>,
    biomes: Vec<Option<Arc<str>>>,
    repair_biomes: HashMap<(i32, i32, i32), Option<Arc<str>>>,
    target: (i32, i32),
}
impl<S: MaterialSurfaceQueries> MaterialSurfaceQueries for RemapQueries<S> {
    fn bind_density(
        &mut self,
        sampler: Arc<dyn DensitySampler>,
        eager: bool,
    ) -> Result<usize, DecodeError> {
        self.inner.bind_density(sampler, eager)
    }
    fn bind_density_rows(
        &mut self,
        sampler: Arc<dyn DensitySampler>,
        eager: bool,
        rows: [i32; 2],
    ) -> Result<usize, DecodeError> {
        self.inner.bind_density_rows(sampler, eager, rows)
    }
    fn density(&mut self, index: usize, position: BlockPos)
        -> Result<f32, MaterialRuleError>
    {
        self.inner.density(index, position)
    }
    fn preliminary_surface(&mut self, position: BlockPos)
        -> Result<f32, MaterialRuleError>
    {
        self.inner.preliminary_surface(position)
    }
    fn possible_biomes(&self) -> Option<BTreeSet<String>> {
        // Never delegate: the caller's possible set is
        // surface-only, so Horizon's compile-time folding
        // could constant-fold a cave-biome condition
        // (lush/dripstone/deep-dark) away before the
        // exact-y repair answer is read.
        None
    }
    fn possible_biome_ids(&self) -> Option<&[u64]> {
        None
    }
    fn biome(&mut self, position: BlockPos)
        -> Result<Option<Arc<str>>, MaterialRuleError>
    {
        // Out-of-chunk: `None`, never wrap (`& 15`) into a
        // wrong column of this chunk — the same guard the
        // caller's `WalkQueries::biome` applies, which this
        // override would otherwise defeat.
        if position.x.div_euclid(16) != self.target.0
            || position.z.div_euclid(16) != self.target.1
        {
            return Ok(None);
        }
        // Repair cells were probed at their exact y; the
        // column answer is only the fallback.
        if let Some(biome) = self
            .repair_biomes
            .get(&(position.x, position.y, position.z))
        {
            return Ok(biome.clone());
        }
        let index = ((position.x & 15) * 16 + (position.z & 15)) as usize;
        Ok(self.biomes[index].clone())
    }
    fn biome_id(&mut self, position: BlockPos)
        -> Result<Option<u32>, MaterialRuleError>
    {
        // Resolve through the same exact-y name `biome`
        // answers, never the caller's surface-only
        // `biome_id`: a `BiomeIds` condition must see the
        // cave biome at a repair cell too.
        match self.biome(position)? {
            None => Ok(None),
            Some(name) => match self.inner.biome_index(&name) {
                Some(id) => Ok(id),
                None => Err(MaterialRuleError::MissingBiomeProvider),
            },
        }
    }
    fn biome_index(&self, name: &str) -> Option<Option<u32>> {
        self.inner.biome_index(name)
    }
    fn melts_frozen_ocean(
        &mut self,
        biome: &str,
        position: BlockPos,
        sea_level: i32,
    ) -> Result<bool, MaterialRuleError> {
        self.inner.melts_frozen_ocean(biome, position, sea_level)
    }
    fn cold_enough_to_snow(
        &mut self,
        biome: &str,
        position: BlockPos,
        sea_level: i32,
    ) -> Result<bool, MaterialRuleError> {
        self.inner.cold_enough_to_snow(biome, position, sea_level)
    }
    fn bind_noise(&mut self, name: &str)
        -> Result<Arc<dyn horizon_core::noise::Noise>, DecodeError>
    {
        self.inner.bind_noise(name)
    }
    fn surface_depth(&mut self, x: i32, z: i32) -> i32 {
        self.inner.surface_depth(x, z)
    }
    fn surface_secondary(&mut self, x: i32, z: i32) -> f64 {
        self.inner.surface_secondary(x, z)
    }
    fn band(&mut self, position: BlockPos)
        -> Result<BlockStateId, MaterialRuleError>
    {
        let sentinel = self.inner.band(position)?;
        self.band_ids
            .get(sentinel.0 as usize)
            .copied()
            .ok_or(MaterialRuleError::InvalidBandIndex)
    }
}

fn check_rule_ids(
    rule: &MaterialRule,
    names: usize,
    depth: usize,
) -> Result<(), CarvingError> {
    if depth >= 256 {
        return Err(CarvingError::RuleTooDeep);
    }
    let check = |id: BlockStateId| {
        if (id.0 as usize) < names {
            Ok(())
        } else {
            Err(CarvingError::UnknownRuleBlock(id.0))
        }
    };
    match rule {
        MaterialRule::Block(id) => check(*id),
        MaterialRule::Reference(inner) => check_rule_ids(inner, names, depth + 1),
        MaterialRule::OreVein {
            ore, raw_ore, filler, ..
        } => {
            check(*ore)?;
            check(*raw_ore)?;
            check(*filler)
        }
        MaterialRule::Sequence(rules) => {
            for rule in rules {
                check_rule_ids(rule, names, depth + 1)?;
            }
            Ok(())
        }
        MaterialRule::Condition { then_run, .. } => {
            check_rule_ids(then_run, names, depth + 1)
        }
        MaterialRule::Bandlands => Ok(()),
    }
}

fn remap_rule(rule: MaterialRule, ids: &[BlockStateId]) -> MaterialRule {
    match rule {
        MaterialRule::Block(id) => MaterialRule::Block(ids[id.0 as usize]),
        MaterialRule::Reference(inner) => {
            MaterialRule::Reference(Arc::new(remap_rule((*inner).clone(), ids)))
        }
        MaterialRule::OreVein {
            ore,
            raw_ore,
            filler,
            raw_ore_chance,
            density,
            richness,
            filler_gap,
            positive_y,
        } => MaterialRule::OreVein {
            ore: ids[ore.0 as usize],
            raw_ore: ids[raw_ore.0 as usize],
            filler: ids[filler.0 as usize],
            raw_ore_chance,
            density,
            richness,
            filler_gap,
            positive_y,
        },
        MaterialRule::Sequence(rules) => {
            MaterialRule::Sequence(rules.into_iter().map(|r| remap_rule(r, ids)).collect())
        }
        MaterialRule::Condition { if_true, then_run } => MaterialRule::Condition {
            if_true,
            then_run: Box::new(remap_rule(*then_run, ids)),
        },
        MaterialRule::Bandlands => MaterialRule::Bandlands,
    }
}

/// Preliminary-surface `DensitySampler` over a level function
/// (density's `preliminary_surface_level`), cached per column.
/// Clamped to -320..=320 like material_stage's sampler: the
/// `i32::MAX` no-surface sentinel (or a bogus `i32::MIN`)
/// would wrap Horizon's skip arithmetic.
pub fn preliminary_sampler<F>(level: F) -> Arc<dyn DensitySampler>
where
    F: Fn(i32, i32) -> i32 + Send + Sync + 'static,
{
    Arc::new(PreliminaryLevelSampler {
        level,
        cache: Mutex::new(HashMap::new()),
    })
}
struct PreliminaryLevelSampler<F> {
    level: F,
    cache: Mutex<HashMap<(i32, i32), i32>>,
}
impl<F> std::fmt::Debug for PreliminaryLevelSampler<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreliminaryLevelSampler").finish()
    }
}
impl<F> DensitySampler for PreliminaryLevelSampler<F>
where
    F: Fn(i32, i32) -> i32 + Send + Sync,
{
    fn sample_value(
        &self,
        _context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let key = (position[0], position[2]);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let level = *cache.entry(key).or_insert_with(|| (self.level)(key.0, key.1));
        Ok(level.clamp(-320, 320) as f32)
    }
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    const RULE_NAMES: &[&str] = &["minecraft:grass_block", "minecraft:orange_terracotta"];
    const TOP: i32 = 70;

    struct StubQueries;
    impl MaterialSurfaceQueries for StubQueries {
        fn surface_depth(&mut self, _x: i32, _z: i32) -> i32 {
            0
        }
        fn surface_secondary(&mut self, _x: i32, _z: i32) -> f64 {
            0.0
        }
        fn band(&mut self, _position: BlockPos)
            -> Result<BlockStateId, MaterialRuleError>
        {
            Ok(BlockStateId(1)) // sentinel: orange_terracotta
        }
    }

    struct TestHost {
        aquifer: Option<(&'static str, bool)>,
        terrain_calls: usize,
    }
    impl CarvingHost for TestHost {
        fn column_top(&mut self, _x: i32, _z: i32) -> i32 {
            TOP
        }
        fn terrain(&mut self, _x: i32, y: i32, _z: i32) -> Option<&'static str> {
            self.terrain_calls += 1;
            Some(match y {
                TOP => "minecraft:grass_block",
                69 => "minecraft:dirt",
                60 => "minecraft:bedrock",
                _ => "minecraft:stone",
            })
        }
        fn aquifer(&mut self, _position: [i32; 3], density: f64)
            -> Option<(&'static str, bool)>
        {
            assert_eq!(density, 0.0, "Horizon passes density exactly 0.0");
            self.aquifer
        }
        fn biome(&mut self, _position: BlockPos) -> Option<Arc<str>> {
            Some(Arc::from("minecraft:plains"))
        }
    }

    fn uncarvable() -> BTreeSet<String> {
        uncarvable_blocks()
    }

    fn run(
        mask: &CarvingMask,
        rule: MaterialRule,
        host: &mut TestHost,
    ) -> Result<CarvingOutcome, CarvingError> {
        let mut context = SamplerContext::default();
        apply_mask(ApplyMask {
            target: (0, 0),
            mask,
            rule,
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host,
        })
    }

    fn mask_of(cells: &[(i32, i32, i32)]) -> CarvingMask {
        let mut mask = CarvingMask::new(-63, 312).unwrap();
        for &(x, y, z) in cells {
            mask.carve(x, y, z).unwrap();
        }
        mask
    }

    #[test]
    fn vanilla_uncarvable_tag_is_bedrock_only() {
        // minecraft.wiki Block_tag (2026-12-16): #uncarvable
        // has 1 value. The features_cannot_replace six must
        // NOT leak in — vanilla carvers carve them.
        assert_eq!(UNCARVABLE_BLOCKS, ["minecraft:bedrock"]);
        let set = uncarvable_blocks();
        assert_eq!(set.len(), 1);
        for carvable in [
            "minecraft:chest",
            "minecraft:spawner",
            "minecraft:end_portal_frame",
            "minecraft:reinforced_deepslate",
            "minecraft:trial_spawner",
            "minecraft:vault",
        ] {
            assert!(!set.contains(carvable), "{carvable} is carvable");
        }
    }

    #[test]
    fn missing_bedrock_uncarvable_refused_before_host() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let mut context = SamplerContext::default();
        let err = apply_mask(ApplyMask {
            target: (0, 0),
            mask: &mask_of(&[(3, TOP, 4)]),
            rule: MaterialRule::Block(BlockStateId(0)),
            rule_block_names: RULE_NAMES,
            uncarvable: &BTreeSet::new(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        });
        assert!(matches!(err, Err(CarvingError::MissingBedrockUncarvable)));
        assert_eq!(host.terrain_calls, 0);
    }

    #[test]
    fn horizon_carves_grass_and_repairs_exposed_dirt() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert_eq!(outcome.carved, vec![(3, TOP, 4)]);
        assert!(outcome.fluid_updates.is_empty());
        assert!(outcome.writes.contains(&((3, TOP, 4), "minecraft:air")));
        // Dirt below the carved grass is repaired through the
        // surface rule (sentinel 0 remapped to grass_block).
        assert!(outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:grass_block")));
        assert_eq!(outcome.writes.len(), 2);
    }

    #[test]
    fn bandlands_repair_remaps_band_sentinel() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let outcome = run(&mask_of(&[(3, TOP, 4)]), MaterialRule::Bandlands, &mut host)
            .unwrap();
        assert!(outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:orange_terracotta")));
    }

    #[test]
    fn uncarvable_and_solid_aquifer_write_nothing() {
        // Bedrock cell: Horizon skips before the aquifer.
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[(1, 60, 1)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert_eq!(outcome, CarvingOutcome::default());
        // Solid aquifer (None): original grass stays, not carved.
        let mut host = TestHost {
            aquifer: None,
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert!(outcome.carved.is_empty());
        assert!(!outcome.writes.contains(&((3, TOP, 4), "minecraft:air")));
    }

    #[test]
    fn fluid_write_marks_postprocessing() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:water", true)),
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert!(outcome.writes.contains(&((3, TOP, 4), "minecraft:water")));
        assert_eq!(outcome.fluid_updates, vec![(3, TOP, 4)]);
    }

    #[test]
    fn empty_mask_and_bad_rule_never_touch_host() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert_eq!(outcome, CarvingOutcome::default());
        assert_eq!(host.terrain_calls, 0);
        let err = run(
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(9)),
            &mut host,
        );
        assert!(matches!(err, Err(CarvingError::UnknownRuleBlock(9))));
        assert_eq!(host.terrain_calls, 0);
    }

    #[test]
    fn bedrock_entry_fills_tag_names_context_and_root() {
        // Rule id 7 is BLOCK_NAMES grass_block; the entry
        // must supply BLOCK_NAMES + embedded uncarvable +
        // carver context or this repair cannot resolve.
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let mut shared: CarvingSharedRule = None;
        let outcome = apply_mask_bedrock(
            42,
            (0, 0),
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(7)),
            StubQueries,
            |_, _| TOP,
            &mut host,
            &mut shared,
        )
        .unwrap();
        assert!(shared.is_some(), "bedrock entry compiles into the shared slot");
        assert_eq!(outcome.carved, vec![(3, TOP, 4)]);
        assert!(outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:grass_block")));
    }

    #[test]
    fn negative_chunk_world_coords_and_fluid_decode() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:water", true)),
            terrain_calls: 0,
        };
        let mut context = SamplerContext::default();
        let outcome = apply_mask(ApplyMask {
            target: (-1, -2),
            mask: &mask_of(&[(3, TOP, 4)]),
            rule: MaterialRule::Block(BlockStateId(0)),
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        })
        .unwrap();
        assert_eq!(outcome.carved, vec![(-13, TOP, -28)]);
        assert_eq!(outcome.fluid_updates, vec![(-13, TOP, -28)]);
        assert!(outcome
            .writes
            .contains(&((-13, TOP, -28), "minecraft:water")));
    }

    struct RejectHost {
        inner: TestHost,
        reject: [i32; 3],
    }
    impl CarvingHost for RejectHost {
        fn column_top(&mut self, x: i32, z: i32) -> i32 {
            self.inner.column_top(x, z)
        }
        fn terrain(&mut self, x: i32, y: i32, z: i32) -> Option<&'static str> {
            self.inner.terrain(x, y, z)
        }
        fn aquifer(&mut self, pos: [i32; 3], density: f64)
            -> Option<(&'static str, bool)>
        {
            self.inner.aquifer(pos, density)
        }
        fn biome(&mut self, pos: BlockPos) -> Option<Arc<str>> {
            self.inner.biome(pos)
        }
        fn filter(&mut self, local: [i32; 3]) -> bool {
            local != self.reject
        }
    }

    #[test]
    fn filter_rejected_cell_is_not_carved() {
        let mut host = RejectHost {
            inner: TestHost {
                aquifer: Some(("minecraft:air", false)),
                terrain_calls: 0,
            },
            reject: [3, TOP, 4],
        };
        let mut context = SamplerContext::default();
        let outcome = apply_mask(ApplyMask {
            target: (0, 0),
            mask: &mask_of(&[(3, TOP, 4)]),
            rule: MaterialRule::Block(BlockStateId(0)),
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        })
        .unwrap();
        assert_eq!(outcome, CarvingOutcome::default());
    }

    #[test]
    fn shared_slot_reuse_repeats_outcome() {
        let mut shared: Option<CompiledSurfaceRule<LegacyRandom>> = None;
        let mut outcomes = Vec::new();
        for _ in 0..2 {
            let mut host = TestHost {
                aquifer: Some(("minecraft:air", false)),
                terrain_calls: 0,
            };
            let mut context = SamplerContext::default();
            outcomes.push(
                apply_mask_shared(
                    ApplyMask {
                        target: (0, 0),
                        mask: &mask_of(&[(3, TOP, 4)]),
                        rule: MaterialRule::Block(BlockStateId(0)),
                        rule_block_names: RULE_NAMES,
                        uncarvable: &uncarvable(),
                        inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                            generation: crate::features::bedrock_carver_context(),
                            root: LegacyRandom::new(1).fork_positional(),
                            surface: StubQueries,
                            preliminary_surface: preliminary_sampler(|_, _| TOP),
                            density_context: &mut context,
                        },
                        host: &mut host,
                    },
                    &mut shared,
                )
                .unwrap(),
            );
        }
        assert!(shared.is_some(), "first call compiles into the slot");
        assert_eq!(outcomes[0], outcomes[1]);
        assert_eq!(outcomes[0].carved, vec![(3, TOP, 4)]);
    }

    #[test]
    fn unknown_aquifer_name_keeps_prefix_with_partial_error() {
        // Not in palette (not required/rule/seeded): Horizon
        // MissingBlock mid-mask. The prefix diff returns
        // (here empty: the failing cell is the only mask
        // cell and nothing was written) with partial_error
        // naming the failure, instead of losing the chunk.
        let mut host = TestHost {
            aquifer: Some(("minecraft:diamond_block", false)),
            terrain_calls: 0,
        };
        let outcome = run(
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        assert!(outcome.partial_error.is_some());
        assert!(outcome.carved.is_empty());
        assert!(outcome.writes.is_empty());
    }

    fn run_host<H: CarvingHost>(
        target: (i32, i32),
        mask: &CarvingMask,
        rule: MaterialRule,
        host: &mut H,
    ) -> Result<CarvingOutcome, CarvingError> {
        let mut context = SamplerContext::default();
        apply_mask(ApplyMask {
            target,
            mask,
            rule,
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host,
        })
    }

    struct LowNeighbourHost;
    impl CarvingHost for LowNeighbourHost {
        fn column_top(&mut self, x: i32, _z: i32) -> i32 {
            if x == 4 { TOP - 2 } else { TOP }
        }
        fn terrain(&mut self, x: i32, y: i32, _z: i32)
            -> Option<&'static str>
        {
            let top = if x == 4 { TOP - 2 } else { TOP };
            Some(match y {
                y if y == top => "minecraft:grass_block",
                y if y == top - 1 => "minecraft:dirt",
                _ => "minecraft:stone",
            })
        }
        fn aquifer(&mut self, _pos: [i32; 3], _density: f64)
            -> Option<(&'static str, bool)>
        {
            Some(("minecraft:air", false))
        }
        fn biome(&mut self, _pos: BlockPos) -> Option<Arc<str>> {
            Some(Arc::from("minecraft:plains"))
        }
    }

    #[test]
    fn low_neighbour_column_primes_repair_gradient() {
        // Seeding regression: the x=4 column (top 68) sits
        // below the seed floor (69) and was not seeded, so
        // its heightmap read chunk-floor air, the repair
        // gradient saw gx << -4 and Steep fired. Seeded,
        // gx = 69 - 71 = -2: not steep, plain grass repair.
        use horizon_world::worldgen::material_condition::MaterialCondition;
        let rule = MaterialRule::Sequence(vec![
            MaterialRule::Condition {
                if_true: MaterialCondition::Steep,
                then_run: Box::new(MaterialRule::Block(BlockStateId(1))),
            },
            MaterialRule::Block(BlockStateId(0)),
        ]);
        let outcome = run_host(
            (0, 0),
            &mask_of(&[(3, TOP, 4)]),
            rule,
            &mut LowNeighbourHost,
        )
        .unwrap();
        assert!(outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:grass_block")));
        assert!(!outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:orange_terracotta")));
    }

    struct AirVariantHost {
        aquifer_name: &'static str,
    }
    impl CarvingHost for AirVariantHost {
        fn column_top(&mut self, _x: i32, _z: i32) -> i32 {
            TOP
        }
        fn terrain(&mut self, _x: i32, y: i32, _z: i32)
            -> Option<&'static str>
        {
            Some(match y {
                y if y > TOP => "minecraft:cave_air",
                TOP => "minecraft:grass_block",
                69 => "minecraft:dirt",
                _ => "minecraft:stone",
            })
        }
        fn aquifer(&mut self, _pos: [i32; 3], _density: f64)
            -> Option<(&'static str, bool)>
        {
            Some((self.aquifer_name, false))
        }
        fn biome(&mut self, _pos: BlockPos) -> Option<Arc<str>> {
            Some(Arc::from("minecraft:plains"))
        }
    }

    #[test]
    fn air_variants_normalise_to_bedrock_air() {
        // Terrain cave_air above the top, carved to air:
        // no spurious write for a cell that was already air.
        let outcome = run_host(
            (0, 0),
            &mask_of(&[(3, TOP + 1, 4), (3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut AirVariantHost { aquifer_name: "minecraft:air" },
        )
        .unwrap();
        assert!(!outcome.writes.iter().any(|((_, y, _), _)| *y == TOP + 1));
        // Aquifer cave_air stamps Bedrock air, never cave_air
        // (the overlay runtime lookup would degrade it).
        let outcome = run_host(
            (0, 0),
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut AirVariantHost { aquifer_name: "minecraft:cave_air" },
        )
        .unwrap();
        assert!(outcome.writes.contains(&((3, TOP, 4), "minecraft:air")));
        assert!(!outcome
            .writes
            .iter()
            .any(|(_, name)| *name == "minecraft:cave_air"));
    }

    #[derive(Default)]
    struct CountingHost {
        calls: usize,
        top: i32,
    }
    impl CarvingHost for CountingHost {
        fn column_top(&mut self, _x: i32, _z: i32) -> i32 {
            self.calls += 1;
            if self.top == 0 { TOP } else { self.top }
        }
        fn terrain(&mut self, _x: i32, _y: i32, _z: i32)
            -> Option<&'static str>
        {
            self.calls += 1;
            Some("minecraft:stone")
        }
        fn aquifer(&mut self, _pos: [i32; 3], _density: f64)
            -> Option<(&'static str, bool)>
        {
            self.calls += 1;
            Some(("minecraft:air", false))
        }
        fn biome(&mut self, _pos: BlockPos) -> Option<Arc<str>> {
            self.calls += 1;
            None
        }
        fn filter(&mut self, _local: [i32; 3]) -> bool {
            self.calls += 1;
            true
        }
    }

    #[test]
    fn out_of_world_inputs_refused_before_aquifer() {
        // Mask above the world: refused, host untouched.
        let mut mask = CarvingMask::new(300, 330).unwrap();
        mask.carve(3, 320, 4).unwrap();
        let mut host = CountingHost::default();
        let err = run_host(
            (0, 0),
            &mask,
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        );
        assert!(matches!(err, Err(CarvingError::InvalidMaskY(320))));
        assert_eq!(host.calls, 0);
        // Target origin overflow: refused, host untouched.
        let mut host = CountingHost::default();
        let err = run_host(
            (i32::MAX / 16 + 1, 0),
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        );
        assert!(matches!(err, Err(CarvingError::InvalidTarget(_))));
        assert_eq!(host.calls, 0);
        // Column top above the world: refused at seeding,
        // before any aquifer call could stamp a diff.
        let mut host = CountingHost { calls: 0, top: MAX_Y + 1 };
        let err = run_host(
            (0, 0),
            &mask_of(&[(3, TOP, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        );
        assert!(matches!(
            err,
            Err(CarvingError::InvalidColumnTop { top, .. })
                if top == MAX_Y + 1
        ));
    }

    #[derive(Default)]
    struct RecordingHost {
        events: Vec<&'static str>,
        aquifer_positions: Vec<[i32; 3]>,
    }
    impl CarvingHost for RecordingHost {
        fn column_top(&mut self, _x: i32, _z: i32) -> i32 {
            self.events.push("top");
            TOP
        }
        fn terrain(&mut self, _x: i32, y: i32, _z: i32)
            -> Option<&'static str>
        {
            self.events.push("terrain");
            Some(match y {
                TOP => "minecraft:grass_block",
                69 => "minecraft:dirt",
                _ => "minecraft:stone",
            })
        }
        fn aquifer(&mut self, pos: [i32; 3], density: f64)
            -> Option<(&'static str, bool)>
        {
            assert_eq!(density, 0.0);
            self.events.push("aquifer");
            self.aquifer_positions.push(pos);
            Some(("minecraft:air", false))
        }
        fn biome(&mut self, _pos: BlockPos) -> Option<Arc<str>> {
            self.events.push("biome");
            Some(Arc::from("minecraft:plains"))
        }
        fn filter(&mut self, _local: [i32; 3]) -> bool {
            self.events.push("filter");
            true
        }
    }

    #[test]
    fn host_call_order_and_counts_match_contract() {
        let mut host = RecordingHost::default();
        let outcome = run_host(
            (0, 0),
            &mask_of(&[(3, TOP, 4), (3, TOP - 1, 4)]),
            MaterialRule::Block(BlockStateId(0)),
            &mut host,
        )
        .unwrap();
        let count = |name: &str| {
            host.events.iter().filter(|event| **event == name).count()
        };
        assert_eq!(count("filter"), 2);
        // 256 column probes + 2 repair cells (below each
        // mask cell, exact y).
        assert_eq!(count("biome"), 258);
        assert_eq!(count("top"), 256);
        assert_eq!(count("aquifer"), 2);
        // Every snapshot read precedes the first aquifer
        // call; aquifer runs top-to-bottom in the column.
        let first_aquifer =
            host.events.iter().position(|event| *event == "aquifer").unwrap();
        assert!(host.events[first_aquifer..]
            .iter()
            .all(|event| *event == "aquifer"));
        assert_eq!(
            host.aquifer_positions,
            vec![[3, TOP, 4], [3, TOP - 1, 4]]
        );
        assert_eq!(outcome.carved, vec![(3, TOP, 4), (3, TOP - 1, 4)]);
    }

    #[test]
    fn preliminary_sampler_clamps_both_sentinels() {
        let sampler = preliminary_sampler(|x, _| {
            if x >= 0 { i32::MAX } else { i32::MIN }
        });
        let mut context = SamplerContext::default();
        assert_eq!(
            sampler.sample_value(&mut context, [1, 0, 0]).unwrap(),
            320.0
        );
        assert_eq!(
            sampler.sample_value(&mut context, [-1, 0, 0]).unwrap(),
            -320.0
        );
    }

    #[test]
    fn biome_query_outside_chunk_never_wraps() {
        // RemapQueries overrides the caller's biome(); an
        // out-of-chunk query must answer None, not wrap
        // (& 15) into a wrong column of this chunk.
        let mut queries = RemapQueries {
            inner: StubQueries,
            band_ids: Vec::new(),
            biomes: (0..256)
                .map(|_| Some(Arc::from("minecraft:plains")))
                .collect(),
            repair_biomes: HashMap::new(),
            target: (-1, 2),
        };
        assert_eq!(
            queries.biome(BlockPos::new(-1, 70, 32)).unwrap(),
            Some(Arc::from("minecraft:plains"))
        );
        assert_eq!(queries.biome(BlockPos::new(0, 70, 32)).unwrap(), None);
        assert_eq!(queries.biome(BlockPos::new(-1, 70, 31)).unwrap(), None);
        assert_eq!(queries.biome(BlockPos::new(-17, 70, 32)).unwrap(), None);
    }

    #[test]
    fn fluid_updates_are_deduplicated() {
        // Edge column (x=0): grass carved to scheduled
        // water; dirt below repaired to water by the rule
        // (fluid mark, immediate at the edge); the loop
        // then carves that same cell to scheduled water
        // (second mark). The queue sees it once.
        let mut host = TestHost {
            aquifer: Some(("minecraft:water", true)),
            terrain_calls: 0,
        };
        let mut context = SamplerContext::default();
        let outcome = apply_mask(ApplyMask {
            target: (0, 0),
            mask: &mask_of(&[(0, TOP, 4), (0, TOP - 1, 4)]),
            rule: MaterialRule::Block(BlockStateId(1)),
            rule_block_names: &["minecraft:grass_block", "minecraft:water"],
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        })
        .unwrap();
        assert_eq!(
            outcome.fluid_updates,
            vec![(0, TOP, 4), (0, TOP - 1, 4)]
        );
    }

    #[test]
    fn cyclic_rule_refused_before_host() {
        // A cyclic Reference (not constructible through
        // the public enum shape) or any rule deeper than
        // Horizon's compile cap must error, not recurse
        // forever in check/remap: pin it with a 300-deep
        // acyclic chain, which exercises the same guard.
        let mut deep = MaterialRule::Block(BlockStateId(0));
        for _ in 0..300 {
            deep = MaterialRule::Reference(Arc::new(deep));
        }
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let err = run(&mask_of(&[(3, TOP, 4)]), deep, &mut host);
        assert!(matches!(err, Err(CarvingError::RuleTooDeep)));
        assert_eq!(host.terrain_calls, 0);
    }

    struct DepthBiomeHost;
    impl CarvingHost for DepthBiomeHost {
        fn column_top(&mut self, _x: i32, _z: i32) -> i32 {
            TOP
        }
        fn terrain(&mut self, _x: i32, y: i32, _z: i32)
            -> Option<&'static str>
        {
            Some(match y {
                TOP => "minecraft:grass_block",
                69 => "minecraft:dirt",
                _ => "minecraft:stone",
            })
        }
        fn aquifer(&mut self, _pos: [i32; 3], _density: f64)
            -> Option<(&'static str, bool)>
        {
            Some(("minecraft:air", false))
        }
        fn biome(&mut self, pos: BlockPos) -> Option<Arc<str>> {
            // Exact-y cave biome at and below the repair
            // cell (y=0 included: a column probe through
            // `biome` would read desert, which is why the
            // fallback goes through `column_biome`).
            Some(Arc::from(if pos.y <= TOP - 1 {
                "minecraft:desert"
            } else {
                "minecraft:plains"
            }))
        }
        fn column_biome(&mut self, _x: i32, _z: i32)
            -> Option<Arc<str>>
        {
            Some(Arc::from("minecraft:plains"))
        }
    }

    #[test]
    fn repair_biome_uses_exact_y_not_surface_column() {
        use horizon_world::worldgen::material_condition::MaterialCondition;
        let rule = MaterialRule::Sequence(vec![
            MaterialRule::Condition {
                if_true: MaterialCondition::Biome(vec![
                    "minecraft:desert".to_owned(),
                ]),
                then_run: Box::new(MaterialRule::Block(BlockStateId(1))),
            },
            MaterialRule::Block(BlockStateId(0)),
        ]);
        let outcome = run_host(
            (0, 0),
            &mask_of(&[(3, TOP, 4)]),
            rule,
            &mut DepthBiomeHost,
        )
        .unwrap();
        assert!(outcome
            .writes
            .contains(&((3, TOP - 1, 4), "minecraft:orange_terracotta")));
    }

    #[test]
    fn aquifer_owned_uncarvable_name_does_not_stamp_air() {
        // `minecraft:chest` enters the palette only via
        // the owned uncarvable set (no static entry). An
        // aquifer write of it must diff as chest, not as
        // the silent air the `None` static name implied.
        let mut host = TestHost {
            aquifer: Some(("minecraft:chest", false)),
            terrain_calls: 0,
        };
        let mut context = SamplerContext::default();
        let uncarvable: BTreeSet<String> = [
            "minecraft:bedrock".to_owned(),
            "minecraft:chest".to_owned(),
        ]
        .into_iter()
        .collect();
        let outcome = apply_mask(ApplyMask {
            target: (0, 0),
            mask: &mask_of(&[(3, TOP, 4)]),
            rule: MaterialRule::Block(BlockStateId(0)),
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable,
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: crate::features::bedrock_carver_context(),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        })
        .unwrap();
        assert_eq!(outcome.carved, vec![(3, TOP, 4)]);
        assert!(outcome
            .writes
            .contains(&((3, TOP, 4), "minecraft:chest")));
        assert!(!outcome
            .writes
            .contains(&((3, TOP, 4), "minecraft:air")));
    }

    #[test]
    fn palette_props_match_material_stage_motion_and_fluid() {
        let mut palette = Palette::default();
        for name in [
            "minecraft:stone",
            "minecraft:powder_snow",
            "minecraft:oak_leaves",
            "minecraft:kelp",
            "minecraft:water",
            "minecraft:cave_air",
        ] {
            palette.add_static(name);
        }
        let props = palette.props();
        let at = |name: &str| props[palette.id(name) as usize];
        assert!(at("minecraft:stone").blocks_motion_in_heightmap());
        assert!(at("minecraft:stone")
            .blocks_motion_in_heightmap_no_leaves());
        // Powder snow: not air, but entities sink through.
        assert!(!at("minecraft:powder_snow").is_air());
        assert!(!at("minecraft:powder_snow")
            .blocks_motion_in_heightmap());
        assert!(at("minecraft:oak_leaves")
            .blocks_motion_in_heightmap());
        assert!(!at("minecraft:oak_leaves")
            .blocks_motion_in_heightmap_no_leaves());
        assert!(at("minecraft:kelp").has_fluid());
        assert!(!at("minecraft:kelp").blocks_motion_in_heightmap());
        assert!(at("minecraft:water").has_fluid());
        assert!(at("minecraft:cave_air").is_air());
        assert!(!at("minecraft:cave_air").is_air_block());
    }

    #[test]
    fn wrong_sea_level_refused_before_host() {
        let mut host = TestHost {
            aquifer: Some(("minecraft:air", false)),
            terrain_calls: 0,
        };
        let mut context = SamplerContext::default();
        let err = apply_mask(ApplyMask {
            target: (0, 0),
            mask: &mask_of(&[(3, TOP, 4)]),
            rule: MaterialRule::Block(BlockStateId(0)),
            rule_block_names: RULE_NAMES,
            uncarvable: &uncarvable(),
            inputs: TopMaterialInputs::<LegacyRandom, StubQueries> {
                generation: horizon_world::worldgen::anchor::
                    WorldGenerationContext::new(MIN_Y, HEIGHT, 0),
                root: LegacyRandom::new(1).fork_positional(),
                surface: StubQueries,
                preliminary_surface: preliminary_sampler(|_, _| TOP),
                density_context: &mut context,
            },
            host: &mut host,
        });
        assert!(matches!(err, Err(CarvingError::InvalidGeneration)));
        assert_eq!(host.terrain_calls, 0);
    }

    struct IndexedQueries;
    impl MaterialSurfaceQueries for IndexedQueries {
        fn surface_depth(&mut self, _x: i32, _z: i32) -> i32 { 0 }
        fn surface_secondary(&mut self, _x: i32, _z: i32) -> f64 { 0.0 }
        fn band(&mut self, _p: BlockPos)
            -> Result<BlockStateId, MaterialRuleError>
        {
            Ok(BlockStateId(1))
        }
        fn possible_biomes(&self) -> Option<BTreeSet<String>> {
            // Surface-only set: no cave biome in it.
            Some(["minecraft:plains".to_owned()].into_iter().collect())
        }
        fn biome_id(&mut self, _p: BlockPos)
            -> Result<Option<u32>, MaterialRuleError>
        {
            Ok(Some(0)) // surface plains, whatever the y
        }
        fn biome_index(&self, name: &str) -> Option<Option<u32>> {
            Some(match name {
                "minecraft:plains" => Some(0),
                "minecraft:desert" => Some(1),
                _ => None,
            })
        }
    }

    #[test]
    fn biome_id_and_possible_set_never_bypass_exact_y() {
        let mut queries = RemapQueries {
            inner: IndexedQueries,
            band_ids: Vec::new(),
            biomes: (0..256)
                .map(|_| Some(Arc::from("minecraft:plains")))
                .collect(),
            repair_biomes: [((3, TOP - 1, 4),
                Some(Arc::from("minecraft:desert")))]
                .into_iter().collect(),
            target: (0, 0),
        };
        // Repair cell: cave (desert) id, not surface id 0.
        assert_eq!(
            queries.biome_id(BlockPos::new(3, TOP - 1, 4)).unwrap(),
            Some(1));
        // Elsewhere: per-column surface fallback.
        assert_eq!(
            queries.biome_id(BlockPos::new(3, TOP, 4)).unwrap(),
            Some(0));
        assert_eq!(queries.biome_id(BlockPos::new(16, TOP, 4)).unwrap(), None);
        // Surface-only possible set must not fold cave
        // conditions at compile time.
        assert_eq!(queries.possible_biomes(), None);
        assert_eq!(queries.possible_biome_ids(), None);
    }

    #[test]
    fn column_fallback_is_surface_not_cave_at_probe_height() {
        // DepthBiomeHost::biome answers desert at y=0 too;
        // the repair still reads desert exact-y while a
        // non-repair query in the same column reads the
        // plains column fallback (pinned end-to-end by
        // repair_biome_uses_exact_y_not_surface_column
        // plus the RemapQueries shape here).
        let mut host = DepthBiomeHost;
        assert_eq!(host.biome(BlockPos::new(3, 0, 4)),
            Some(Arc::from("minecraft:desert")));
        assert_eq!(host.column_biome(3, 4),
            Some(Arc::from("minecraft:plains")));
    }
}
