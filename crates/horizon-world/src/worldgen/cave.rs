//! Underground structures expressed as features: lakes, monster rooms
//! (dungeons) and geodes.
//!
//! Horizon copy (byte-identical before this lane) harmonized to Bedrock:
//! the trio is live through the configured-feature dispatcher
//! (`feature_graph` decodes `minecraft:lake` / `minecraft:monster_room` /
//! `minecraft:geode` into these types and `place` writes through the
//! caller's `FeatureWorld`), and `dungeon_spawner_nbt` is called by the
//! production feature worlds to stamp the dungeon spawner. Bedrock
//! boundary: block/entity ids crossing into stored Bedrock data are
//! canonical `minecraft:`-namespaced (bare and empty-namespace spellings
//! resolve, foreign namespaces are never guessed vanilla).
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    double_range,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    int_range, optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::BlockStateProvider,
    tree::{TreeDecoder, TreeResult, kind, read, sample_state, write},
    tree_blocks::{self as tb, TreeBlocks},
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::Direction,
    noise::{Noise, NormalNoise},
    random::{LegacyRandom, RandomSource},
};
use std::{collections::BTreeSet, sync::Arc};

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}
fn state<E>(blocks: &TreeBlocks, name: &str) -> TreeResult<BlockStateId, E> {
    blocks
        .default_state(name)
        .ok_or(FeatureExecutionError::InvalidState)
}
/// Feature.safeSetBlock.
fn safe_set<W: FeatureWorld>(
    world: &mut W,
    p: [i32; 3],
    value: BlockStateId,
    cannot_replace: impl Fn(BlockStateId) -> bool,
) -> TreeResult<(), W::Error> {
    if !cannot_replace(read(world, p)?) {
        write(world, p, value, 2)?;
    }
    Ok(())
}
/// Feature.markAboveForPostProcessing.
fn mark_above<W: FeatureWorld + PlacementContext>(
    world: &mut W,
    blocks: &TreeBlocks,
    p: [i32; 3],
) -> TreeResult<(), W::Error> {
    let mut above = p;
    for _ in 0..2 {
        above = tb::offset(above, 0, 1, 0);
        if blocks.is_air(read(world, above)?) {
            return Ok(());
        }
        world.mark_postprocessing(above).map_err(query)?;
    }
    Ok(())
}

/// One lake ellipsoid spot into vanilla's 16x16x8 grid (bit `yy` of
/// column `xx * 16 + zz`), scanning only the cells the sampled
/// centre/radii can reach. With `xr, zr` in [3, 9) the centre
/// formulas put `xp` in [1 + xr/2, 15 - xr/2), so the x term alone
/// is >= 1 at `xx` 1 and 15 (likewise z); with `yr` in [2, 6) the
/// y term at `yy == 0` is always >= 1, but `yy == 7` IS reachable
/// (e.g. `yr` 5.9 with a high `yp`): the former `yy in 1..7` scan
/// silently dropped that top cave-air layer and its edge/barrier
/// cells. Columns whose x+z terms already reach 1 skip the y loop
/// (the y term is a square, so the sum cannot drop below 1).
fn lake_spot_grid(grid: &mut [u8; 256], center: [f64; 3], radii: [f64; 3]) {
    // Each axis term once per coordinate: the same expressions and
    // sum as vanilla's, without three divisions per cell.
    let square = |v: i32, p: f64, r: f64| {
        let d = (f64::from(v) - p) / (r / 2.0);
        d * d
    };
    let xs: [f64; 16] = std::array::from_fn(|v| square(v as i32, center[0], radii[0]));
    let ys: [f64; 8] = std::array::from_fn(|v| square(v as i32, center[1], radii[1]));
    let zs: [f64; 16] = std::array::from_fn(|v| square(v as i32, center[2], radii[2]));
    for xx in 2..15 {
        if xs[xx] >= 1.0 {
            continue;
        }
        for zz in 2..15 {
            let xz = xs[xx] + zs[zz];
            if xz >= 1.0 {
                continue;
            }
            for yy in 1..8 {
                // Vanilla's addition order, not `xz + ys[yy]`:
                // regrouping could flip a cell sitting on 1.0.
                if xs[xx] + ys[yy] + zs[zz] < 1.0 {
                    grid[xx * 16 + zz] |= 1 << yy;
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct LakeFeature {
    fluid: BlockStateProvider,
    barrier: BlockStateProvider,
    can_place: BlockPredicate,
    can_replace_air_or_fluid: BlockPredicate,
    can_replace_barrier: BlockPredicate,
    blocks: Arc<TreeBlocks>,
}
impl LakeFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:lake" {
            return Err(DecodeError::Field("lake type"));
        }
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let fluid = decoder.provider(required(&object, "fluid")?)?;
        let barrier = decoder.provider(required(&object, "barrier")?)?;
        let mut predicate = |name: &'static str| {
            BlockPredicate::decode_with_blocks(
                required(&object, name)?.get(),
                depth + 1,
                decoder.remaining,
                Some(bindings),
            )
        };
        Ok(Self {
            fluid,
            barrier,
            can_place: predicate("can_place_feature")?,
            can_replace_air_or_fluid: predicate("can_replace_with_air_or_fluid")?,
            can_replace_barrier: predicate("can_replace_with_barrier")?,
            blocks,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        if origin[1] <= world.min_y().map_err(query)?.wrapping_add(4) {
            return Ok(false);
        }
        let origin = tb::offset(origin, -8, -4, -8);
        // Vanilla's 16x16x8 grid, one byte per column (bit y).
        let mut grid = [0u8; 256];
        let spots = random.next_int_bound(4)? + 4;
        for _ in 0..spots {
            let xr = random.next_double() * 6.0 + 3.0;
            let yr = random.next_double() * 4.0 + 2.0;
            let zr = random.next_double() * 6.0 + 3.0;
            let xp = random.next_double() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
            let yp = random.next_double() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
            let zp = random.next_double() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
            lake_spot_grid(&mut grid, [xp, yp, zp], [xr, yr, zr]);
        }
        // Vanilla's edge test (not in the lake, a lake neighbour within the
        // grid) for a whole column at once.
        let edges: [u8; 256] = std::array::from_fn(|i| {
            let (x, z) = (i / 16, i % 16);
            let c = grid[i];
            let mut near = (c << 1) | (c >> 1);
            if x < 15 {
                near |= grid[i + 16];
            }
            if x > 0 {
                near |= grid[i - 16];
            }
            if z < 15 {
                near |= grid[i + 1];
            }
            if z > 0 {
                near |= grid[i - 1];
            }
            !c & near
        });
        // The Ys of a column's set bits, ascending (vanilla's Y loop order).
        let ys = |bits: u8| (0..8).filter(move |y| bits >> y & 1 != 0);
        let fluid = sample_state(&self.fluid, world, random, origin)?;
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in ys(edges[(xx * 16 + zz) as usize]) {
                    let p = tb::offset(origin, xx, yy, zz);
                    let state = read(world, p)?;
                    if yy >= 4 && self.blocks.has(state, tb::LIQUID) {
                        return Ok(false);
                    }
                    if yy < 4 && !self.blocks.has(state, tb::SOLID) && state != fluid {
                        return Ok(false);
                    }
                    if !self.can_place.test(world, p).map_err(query)? {
                        return Ok(false);
                    }
                }
            }
        }
        let cave_air = state(&self.blocks, "minecraft:cave_air")?;
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in ys(grid[(xx * 16 + zz) as usize]) {
                    let p = tb::offset(origin, xx, yy, zz);
                    if self
                        .can_replace_air_or_fluid
                        .test(world, p)
                        .map_err(query)?
                    {
                        let air = yy >= 4;
                        write(world, p, if air { cave_air } else { fluid }, 2)?;
                        if air {
                            world.schedule_block_tick(p, cave_air, 0).map_err(query)?;
                            mark_above(world, &self.blocks, p)?;
                        }
                    }
                }
            }
        }
        let barrier = sample_state(&self.barrier, world, random, origin)?;
        if !self.blocks.is_air(barrier) {
            for xx in 0..16 {
                for zz in 0..16 {
                    for yy in ys(edges[(xx * 16 + zz) as usize]) {
                        if yy < 4 || random.next_int_bound(2)? != 0 {
                            let p = tb::offset(origin, xx, yy, zz);
                            let state = read(world, p)?;
                            if self.blocks.has(state, tb::SOLID)
                                && self.can_replace_barrier.test(world, p).map_err(query)?
                            {
                                write(world, p, barrier, 2)?;
                                mark_above(world, &self.blocks, p)?;
                            }
                        }
                    }
                }
            }
        }
        if self.blocks.has(fluid, tb::WATER_FLUID) {
            let ice = state(&self.blocks, "minecraft:ice")?;
            for xx in 0..16 {
                for zz in 0..16 {
                    let p = tb::offset(origin, xx, 4, zz);
                    let biome = world.biome_identity(p).map_err(query)?;
                    if world.biome_should_freeze(biome, p, false).map_err(query)?
                        && self
                            .can_replace_air_or_fluid
                            .test(world, p)
                            .map_err(query)?
                    {
                        write(world, p, ice, 2)?;
                    }
                }
            }
        }
        Ok(true)
    }
}

const DUNGEON_MOBS: [&str; 4] = [
    "minecraft:skeleton",
    "minecraft:zombie",
    "minecraft:zombie",
    "minecraft:spider",
];
/// Initial data for a fresh dungeon spawner, preserving the generation
/// sink's fields and insertion order. The entity was already selected.
pub(crate) fn dungeon_spawner_nbt(entity: &str) -> horizon_core::nbt::Compound {
    use horizon_core::nbt::Tag;
    // Bedrock stored entity ids are canonical namespaced ids: a bare
    // (`zombie`) or empty-namespace (`:zombie`) spelling from a Bedrock
    // caller resolves to `minecraft:zombie`, matching `Identifier.parse`;
    // a foreign namespace is stored as given, never guessed vanilla.
    let entity = match entity.split_once(':') {
        None if !entity.is_empty() => format!("minecraft:{entity}"),
        Some(("", path)) if !path.is_empty() => format!("minecraft:{path}"),
        _ => entity.to_owned(),
    };
    let mut mob = horizon_core::nbt::Compound::new();
    mob.insert("id".into(), Tag::String(entity.into()));
    let mut data = horizon_core::nbt::Compound::new();
    data.insert("entity".into(), Tag::Compound(mob));
    let mut nbt = horizon_core::nbt::Compound::new();
    nbt.insert("id".into(), Tag::String("minecraft:mob_spawner".into()));
    nbt.insert("SpawnData".into(), Tag::Compound(data));
    nbt.insert("SpawnPotentials".into(), Tag::List(Vec::new()));
    nbt
}
/// Whether a monster-room cell is shell (floor, walls, ceiling)
/// rather than interior. The placement loop scans `dy` in
/// `-1..=3`, so the ceiling is `dy == 3`; `dy == 4` is only the
/// solid layer the validation pass requires above the ceiling.
/// (This predicate previously tested `dy == 4` inline, which the
/// loop can never reach, so the ceiling's non-edge cells fell into
/// the interior branch and were carved to cave air instead of
/// cobblestone.)
fn dungeon_is_wall(
    dx: i32,
    dy: i32,
    dz: i32,
    min_x: i32,
    max_x: i32,
    min_z: i32,
    max_z: i32,
) -> bool {
    dx == min_x || dy == -1 || dz == min_z || dx == max_x || dy == 3 || dz == max_z
}
#[derive(Clone, Debug)]
pub struct MonsterRoomFeature {
    blocks: Arc<TreeBlocks>,
}
impl MonsterRoomFeature {
    pub(crate) fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            blocks: bindings.tree_blocks()?,
        })
    }
    fn solid<W: FeatureWorld>(&self, world: &mut W, p: [i32; 3]) -> TreeResult<bool, W::Error> {
        Ok(self.blocks.has(read(world, p)?, tb::SOLID))
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let blocks = &*self.blocks;
        let cannot = |s: BlockStateId| blocks.has(s, tb::FEATURES_CANNOT_REPLACE);
        let xr = random.next_int_bound(2)? + 2;
        let (min_x, max_x) = (-xr - 1, xr + 1);
        let zr = random.next_int_bound(2)? + 2;
        let (min_z, max_z) = (-zr - 1, zr + 1);
        let mut holes = 0;
        for dx in min_x..=max_x {
            for dy in -1..=4 {
                for dz in min_z..=max_z {
                    let p = tb::offset(origin, dx, dy, dz);
                    let cell = read(world, p)?;
                    let solid = blocks.has(cell, tb::SOLID);
                    if (dy == -1 || dy == 4) && !solid {
                        return Ok(false);
                    }
                    if (dx == min_x || dx == max_x || dz == min_z || dz == max_z)
                        && dy == 0
                        && blocks.is_air(cell)
                        && blocks.is_air(read(world, tb::offset(p, 0, 1, 0))?)
                    {
                        holes += 1;
                    }
                }
            }
        }
        if !(1..=5).contains(&holes) {
            return Ok(false);
        }
        let cave_air = state(blocks, "minecraft:cave_air")?;
        let cobble = state(blocks, "minecraft:cobblestone")?;
        let mossy = state(blocks, "minecraft:mossy_cobblestone")?;
        let min_y = world.min_y().map_err(query)?;
        for dx in min_x..=max_x {
            for dy in (-1..=3).rev() {
                for dz in min_z..=max_z {
                    let p = tb::offset(origin, dx, dy, dz);
                    let wall = read(world, p)?;
                    if dungeon_is_wall(dx, dy, dz, min_x, max_x, min_z, max_z) {
                        if p[1] >= min_y && !self.solid(world, tb::offset(p, 0, -1, 0))? {
                            write(world, p, cave_air, 2)?;
                        } else if blocks.has(wall, tb::SOLID) && !blocks.has(wall, tb::CHEST) {
                            let value = if dy == -1 && random.next_int_bound(4)? != 0 {
                                mossy
                            } else {
                                cobble
                            };
                            safe_set(world, p, value, cannot)?;
                        }
                    } else if !blocks.has(wall, tb::CHEST | tb::SPAWNER) {
                        safe_set(world, p, cave_air, cannot)?;
                    }
                }
            }
        }
        let chest = state(blocks, "minecraft:chest")?;
        for _ in 0..2 {
            for _ in 0..3 {
                let x = origin[0]
                    .wrapping_add(random.next_int_bound(xr * 2 + 1)?)
                    .wrapping_sub(xr);
                let z = origin[2]
                    .wrapping_add(random.next_int_bound(zr * 2 + 1)?)
                    .wrapping_sub(zr);
                let p = [x, origin[1], z];
                if !blocks.is_air(read(world, p)?) {
                    continue;
                }
                let mut walls = 0;
                for direction in tb::HORIZONTAL {
                    if self.solid(world, tb::relative(p, direction, 1))? {
                        walls += 1;
                    }
                }
                if walls == 1 {
                    let oriented = self.reorient(world, p, chest)?;
                    safe_set(world, p, oriented, cannot)?;
                    world
                        .set_block_entity_loot_table(p, "minecraft:chests/simple_dungeon", random)
                        .map_err(query)?;
                    break;
                }
            }
        }
        let spawner = state(blocks, "minecraft:spawner")?;
        safe_set(world, origin, spawner, cannot)?;
        if read(world, origin)? == spawner {
            let mob = DUNGEON_MOBS[random.next_int_bound(4)? as usize];
            world.configure_spawner(origin, mob).map_err(query)?;
        }
        Ok(true)
    }
    /// StructurePiece.reorient for the chest's horizontal facing.
    fn reorient<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        chest: BlockStateId,
    ) -> TreeResult<BlockStateId, W::Error> {
        let blocks = &*self.blocks;
        let mut solid_neighbor = None;
        for direction in tb::HORIZONTAL {
            let state = read(world, tb::relative(p, direction, 1))?;
            if blocks.has(state, tb::CHEST) {
                return Ok(chest);
            }
            if blocks.has(state, tb::SOLID_RENDER) {
                if solid_neighbor.is_some() {
                    solid_neighbor = None;
                    break;
                }
                solid_neighbor = Some(direction);
            }
        }
        let facing = |d: Direction| {
            blocks
                .with(chest, "facing", tb::direction_name(d))
                .ok_or(FeatureExecutionError::InvalidState)
        };
        if let Some(direction) = solid_neighbor {
            return facing(direction.opposite());
        }
        let mut lock = blocks
            .properties
            .value(chest, "facing")
            .and_then(|v| tb::decode_direction(v).ok())
            .ok_or(FeatureExecutionError::InvalidState)?;
        let mut rel = tb::relative(p, lock, 1);
        if blocks.has(read(world, rel)?, tb::SOLID_RENDER) {
            lock = lock.opposite();
            rel = tb::relative(p, lock, 1);
        }
        if blocks.has(read(world, rel)?, tb::SOLID_RENDER) {
            lock = tb::clockwise(lock);
            rel = tb::relative(p, lock, 1);
        }
        if blocks.has(read(world, rel)?, tb::SOLID_RENDER) {
            lock = lock.opposite();
        }
        facing(lock)
    }
}

#[derive(Clone, Debug)]
pub struct GeodeFeature {
    filling: BlockStateProvider,
    inner: BlockStateProvider,
    alternate_inner: BlockStateProvider,
    middle: BlockStateProvider,
    outer: BlockStateProvider,
    inner_placements: Vec<BlockStateId>,
    cannot_replace: Arc<BTreeSet<BlockStateId>>,
    invalid_blocks: Arc<BTreeSet<BlockStateId>>,
    layers: [f64; 4],
    crack_chance: f64,
    base_crack_size: f64,
    crack_point_offset: i32,
    potential_chance: f64,
    alternate_chance: f64,
    require_alternate: bool,
    outer_wall_distance: IntProvider,
    distribution_points: IntProvider,
    point_offset: IntProvider,
    min_gen_offset: i32,
    max_gen_offset: i32,
    noise_multiplier: f64,
    invalid_threshold: i32,
    noise: NormalNoise,
    blocks: Arc<TreeBlocks>,
}
/// Squared distance between two origin-relative geode offsets. The
/// differences are tiny integers, so this is bit-identical to
/// vanilla's double distSqr on the absolute positions (exact
/// squares/sum either way) without an iterator and three f64
/// conversions of world coordinates per point per cell.
fn geode_dist_sqr(a: [i32; 3], b: [i32; 3]) -> i32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}
/// Most distribution points a decoded geode can sample:
/// `distribution_points` is decoded with bounds 1..=20 (and the
/// default provider is 3..=4), so the scan's per-point tables fit
/// fixed stack arrays instead of three heap allocations per
/// placement (`column_sq`, `row_partial` and the per-cell `terms`
/// vector, the last also pushed to once per point per cell).
const GEODE_MAX_POINTS: usize = 20;
/// The three crack distribution points for a sampled corner index,
/// in vanilla's order. Fixed-size so crack placement needs no heap
/// allocation; the coordinates are exactly the ones the former
/// `Vec` pushes produced.
fn geode_crack_points(index: i32, num_points: i32) -> [[i32; 3]; 3] {
    let o = num_points * 2 + 1;
    let (cx, cz) = match index {
        0 => (o, 0),
        1 => (0, o),
        2 => (o, o),
        _ => (0, 0),
    };
    [[cx, 7, cz], [cx, 5, cz], [cx, 1, cz]]
}
/// Per-point squared x differences for every scanned column
/// (`scan_lo_x..=scan_hi_x`, at most the -16..=16 decode box, so 33
/// entries), indexed by `dx - scan_lo_x`; rows at or past
/// `points.len()` stay zero and are never read. The scan's x-fastest
/// rows otherwise recompute all three axis squares for every point
/// in every cell; with this table plus `geode_row_partial` a cell's
/// distance is one load and one add. The split is exact integer
/// arithmetic, so `column[i] + row_partial` equals
/// `geode_dist_sqr([dx, dy, dz], point)` for the matching column,
/// and the shell terms, scan order and RNG use are unchanged.
fn geode_column_sq(
    points: &[([i32; 3], i32)],
    scan_lo_x: i32,
    scan_hi_x: i32,
) -> [[i32; 33]; GEODE_MAX_POINTS] {
    debug_assert!(points.len() <= GEODE_MAX_POINTS);
    let mut table = [[0i32; 33]; GEODE_MAX_POINTS];
    for (row, (point, _)) in table.iter_mut().zip(points) {
        for (index, dx) in (scan_lo_x..=scan_hi_x).enumerate() {
            let diff = dx - point[0];
            row[index] = diff * diff;
        }
    }
    table
}
/// Per-point `dy`/`dz` squared-difference sum for one scan row,
/// written into `out` (one slot per point). Constant across the
/// row's x-fastest cells; see `geode_column_sq`.
fn geode_row_partial(points: &[([i32; 3], i32)], dy: i32, dz: i32, out: &mut [i32]) {
    for ((point, _), slot) in points.iter().zip(out.iter_mut()) {
        let diff_y = dy - point[1];
        let diff_z = dz - point[2];
        *slot = diff_y * diff_y + diff_z * diff_z;
    }
}
/// Largest `dist_sqr + offset` the geode scan can produce under the
/// decode bounds: scan cells are within -16..=16, distribution
/// points within 1..=20 per axis and point offsets within 0..=10,
/// so the sum is at most 3 * 36^2 + 10 = 3898. Typical crack points
/// (offset at most 9 per horizontal axis) also stay below this.
const GEODE_INV_SQRT_MAX: i32 = 4096;
/// `1.0 / sqrt(n)` for every integer `n` in `0..=GEODE_INV_SQRT_MAX`,
/// built once. The scan evaluates one such term per distribution
/// point per cell (tens of thousands per geode) and every argument
/// is a small integer, so a table lookup replaces an f64 sqrt in
/// the hot loop; entries are computed with the same expression the
/// scan used inline, so terms are bit-identical.
fn geode_inv_sqrt_table() -> &'static [f64] {
    static TABLE: std::sync::OnceLock<Box<[f64]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=GEODE_INV_SQRT_MAX)
            .map(|n| 1.0 / f64::from(n).sqrt())
            .collect()
    })
}
/// One shell/crack term, `1.0 / sqrt(dist_sqr + offset)`. Arguments
/// outside the table (only reachable from extreme datapack crack
/// geometry) fall back to the direct expression, unchanged.
#[inline]
fn geode_term(table: &[f64], dist_sqr: i32, offset: i32) -> f64 {
    let n = dist_sqr + offset;
    match usize::try_from(n).ok().and_then(|index| table.get(index)) {
        Some(term) => *term,
        None => 1.0 / f64::from(n).sqrt(),
    }
}
/// Whether a geode cell's noise-free shell sum `base` cannot reach
/// `outer_crust` even if every distribution point added the largest
/// possible noise offset (`max_noise_contrib` bounds that total, from
/// the noise stack's interval range). The slack absorbs the rounding
/// difference between summing the terms alone and vanilla's
/// interleaved term-plus-noise additions (and f32 range rounding);
/// cells inside the slack still sample the noise and compute the
/// exact shell, so placement output is unchanged. A non-finite bound
/// or base never skips.
fn geode_noise_cannot_reach(base: f64, max_noise_contrib: f64, outer_crust: f64) -> bool {
    base + max_noise_contrib + 1e-4 < outer_crust
}
/// Whether a geode cell is filling (`shell >= inner_air`) even if
/// every distribution point added the most negative possible noise
/// offset: the symmetric upper bound to `geode_noise_cannot_reach`,
/// with the same slack for the interleaved-addition rounding. Such
/// cells (the geode's deep interior) need neither the Perlin sample
/// nor the shell sum; both are deterministic and consume no
/// randomness, so skipping them leaves placement and RNG use
/// unchanged. The caller passes `inner_air.max(outer_crust)` as the
/// threshold, so the outer-crust check ahead of the filling branch
/// is guaranteed too even if a datapack orders the layers so that
/// `inner_air < outer_crust`. A non-finite or negative bound never
/// shortcuts, and a NaN base compares false.
fn geode_filling_guaranteed(base: f64, max_noise_contrib: f64, threshold: f64) -> bool {
    max_noise_contrib.is_finite()
        && max_noise_contrib >= 0.0
        && base - max_noise_contrib - 1e-4 >= threshold
}

/// Axis bounds of the part of the geode scan box (`lo..=hi` on every
/// axis) that can still reach `outer_crust`. A cell outside the
/// returned bounds is separated from every distribution point by at
/// least `radius + 1` on one axis, so each of its shell terms is at
/// most `1 / sqrt((radius + 1)^2 + min_offset)` and its whole shell
/// stays below `outer_crust` even with the largest noise contribution
/// (the same bound and slack as `geode_noise_cannot_reach`). Such
/// cells placed nothing and consumed no randomness, so not scanning
/// them leaves placement output unchanged while skipping a quarter
/// or more of the default 33^3 box. An unprovable bound (non-finite
/// or noise alone able to reach the crust) keeps the full box.
fn geode_scan_bounds(
    lo: i32,
    hi: i32,
    points: &[([i32; 3], i32)],
    max_noise_contrib: f64,
    outer_crust: f64,
) -> ([i32; 3], [i32; 3]) {
    let full = ([lo; 3], [hi; 3]);
    let headroom = outer_crust - max_noise_contrib - 1e-4;
    if points.is_empty() || !headroom.is_finite() || headroom <= 0.0 {
        return full;
    }
    let min_offset = points.iter().map(|(_, offset)| *offset).min().unwrap();
    // Want points.len() / sqrt((radius + 1)^2 + min_offset) < headroom,
    // i.e. (radius + 1)^2 > (points.len() / headroom)^2 - min_offset.
    // A dropped cell is already separated by at least radius + 1 (it
    // lies strictly outside mins - radius ..= maxs + radius), so
    // radius = floor(sqrt(need_sq)) suffices: radius + 1 > sqrt(need_sq)
    // for need_sq >= 0, and for need_sq < 0 radius 0 gives
    // 1 + min_offset > (points.len() / headroom)^2. The former extra
    // +1 scanned one needless shell of cells on every face (the
    // default-shaped box was 30^3 cells instead of 29^3). The 1e-4
    // slack in headroom absorbs f64 rounding of the sqrt/floor at an
    // exact-integer boundary, as it does for the term sums.
    let need_sq = (points.len() as f64 / headroom).powi(2) - f64::from(min_offset);
    if !need_sq.is_finite() {
        return full;
    }
    let radius = need_sq.max(0.0).sqrt().floor() as i64;
    if radius > 64 {
        return full;
    }
    let radius = radius as i32;
    let mut mins = [i32::MAX; 3];
    let mut maxs = [i32::MIN; 3];
    for (point, _) in points {
        for axis in 0..3 {
            mins[axis] = mins[axis].min(point[axis]);
            maxs[axis] = maxs[axis].max(point[axis]);
        }
    }
    (
        std::array::from_fn(|axis| lo.max(mins[axis].saturating_sub(radius))),
        std::array::from_fn(|axis| hi.min(maxs[axis].saturating_add(radius))),
    )
}

fn chance(object: &Object, name: &'static str, default: f64) -> Result<f64, DecodeError> {
    optional(object, name)
        .map(|raw| double_range(raw, name, 0.0, 1.0))
        .transpose()
        .map(|v| v.unwrap_or(default))
}
impl GeodeFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:geode" {
            return Err(DecodeError::Field("geode type"));
        }
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let settings: Object = serde_json::from_str(required(&object, "blocks")?.get())?;
        let placements: Vec<Box<serde_json::value::RawValue>> =
            serde_json::from_str(required(&settings, "inner_placements")?.get())?;
        if placements.is_empty() || placements.len() > 8192 {
            return Err(DecodeError::Field("geode inner placements"));
        }
        let inner_placements = placements
            .iter()
            .map(|raw| {
                bindings
                    .codec
                    .decode(raw.get(), false)
                    .map_err(|e| DecodeError::Registry(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        let layers: Object = serde_json::from_str(required(&object, "layers")?.get())?;
        let layer = |name: &'static str, default: f64| {
            optional(&layers, name)
                .map(|raw| double_range(raw, name, 0.01, 50.0))
                .transpose()
                .map(|v| v.unwrap_or(default))
        };
        let crack: Object = serde_json::from_str(required(&object, "crack")?.get())?;
        let mut provider =
            |name: &'static str, default: [i32; 2], low: i32, high: i32| match optional(
                &object, name,
            ) {
                Some(raw) => decoder.int_provider(raw, low, high),
                None => Ok(IntProvider::Uniform {
                    min: default[0],
                    max: default[1],
                }),
            };
        let outer_wall_distance = provider("outer_wall_distance", [4, 5], 1, 20)?;
        let distribution_points = provider("distribution_points", [3, 4], 1, 20)?;
        let point_offset = provider("point_offset", [1, 2], 0, 10)?;
        // Vanilla's GeodeConfiguration codec bounds both generation
        // offsets to -16..=16 (ExtraCodecs.intRange). The unbounded
        // integer read this replaces let a datapack geode scan a box
        // billions of cells wide (hanging generation, with tb::offset
        // wrapping onto aliased cells) instead of failing decode.
        let offset_or = |name: &'static str, default: i32| {
            optional(&object, name)
                .map(|raw| int_range(raw, name, -16, 16))
                .transpose()
                .map(|v| v.unwrap_or(default))
        };
        // An inverted generation box would scan no cells yet report a
        // successful placement; refuse it at decode instead.
        let min_gen_offset = offset_or("min_gen_offset", -16)?;
        let max_gen_offset = offset_or("max_gen_offset", 16)?;
        if min_gen_offset > max_gen_offset {
            return Err(DecodeError::Field("geode gen offsets"));
        }
        Ok(Self {
            filling: decoder.provider(required(&settings, "filling_provider")?)?,
            inner: decoder.provider(required(&settings, "inner_layer_provider")?)?,
            alternate_inner: decoder
                .provider(required(&settings, "alternate_inner_layer_provider")?)?,
            middle: decoder.provider(required(&settings, "middle_layer_provider")?)?,
            outer: decoder.provider(required(&settings, "outer_layer_provider")?)?,
            inner_placements,
            cannot_replace: decoder.block_set(required(&settings, "cannot_replace")?)?,
            invalid_blocks: decoder.block_set(required(&settings, "invalid_blocks")?)?,
            layers: [
                layer("filling", 1.7)?,
                layer("inner_layer", 2.2)?,
                layer("middle_layer", 3.2)?,
                layer("outer_layer", 4.2)?,
            ],
            crack_chance: chance(&crack, "generate_crack_chance", 1.0)?,
            base_crack_size: optional(&crack, "base_crack_size")
                .map(|raw| double_range(raw, "base_crack_size", 0.0, 5.0))
                .transpose()?
                .unwrap_or(2.0),
            crack_point_offset: optional(&crack, "crack_point_offset")
                .map(|raw| int_range(raw, "crack_point_offset", 0, 10))
                .transpose()?
                .unwrap_or(2),
            potential_chance: chance(&object, "use_potential_placements_chance", 0.35)?,
            alternate_chance: chance(&object, "use_alternate_layer0_chance", 0.0)?,
            require_alternate: optional(&object, "placements_require_layer0_alternate")
                .map(|raw| serde_json::from_str::<bool>(raw.get()))
                .transpose()?
                .unwrap_or(true),
            outer_wall_distance,
            distribution_points,
            point_offset,
            min_gen_offset,
            max_gen_offset,
            noise_multiplier: chance(&object, "noise_multiplier", 0.05)?,
            // Vanilla bounds this to 1..=10; a non-positive threshold
            // aborted on the first distribution point and a huge one
            // never aborted, neither of which the codec admits.
            invalid_threshold: int_range(
                required(&object, "invalid_blocks_threshold")?,
                "invalid_blocks_threshold",
                1,
                10,
            )?,
            noise: NormalNoise::create_parity(-4, &[1.0])?,
            blocks,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let blocks = &*self.blocks;
        let cannot = |s: BlockStateId| self.cannot_replace.contains(&s);
        let num_points = self.distribution_points.sample(random)?;
        let seed = world.world_seed().map_err(query)?;
        let noise = self
            .noise
            .create(&mut LegacyRandom::new(seed))
            .map_err(|_| FeatureExecutionError::InvalidState)?;
        let crack_adjust = f64::from(num_points) / f64::from(self.outer_wall_distance.bounds()[1]);
        let [filling, inner, middle, outer] = self.layers;
        let inner_air = 1.0 / filling.sqrt();
        let innermost = 1.0 / (inner + crack_adjust).sqrt();
        let inner_crust = 1.0 / (middle + crack_adjust).sqrt();
        let outer_crust = 1.0 / (outer + crack_adjust).sqrt();
        let crack_size = 1.0
            / (self.base_crack_size
                + random.next_double() / 2.0
                + if num_points > 3 { crack_adjust } else { 0.0 })
            .sqrt();
        let crack = f64::from(random.next_float()) < self.crack_chance;
        let mut invalid = 0;
        // Stack storage sized by the decode bound (see
        // GEODE_MAX_POINTS): sampling into a `Vec` heap-allocated
        // once per placement for at most 20 small points. Only the
        // first `points_len` slots are filled, in sample order.
        let mut points = [([0; 3], 0); GEODE_MAX_POINTS];
        let mut points_len = 0;
        for _ in 0..num_points {
            let x = self.outer_wall_distance.sample(random)?;
            let y = self.outer_wall_distance.sample(random)?;
            let z = self.outer_wall_distance.sample(random)?;
            let p = tb::offset(origin, x, y, z);
            let state = read(world, p)?;
            if blocks.is_air(state) || self.invalid_blocks.contains(&state) {
                invalid += 1;
                if invalid > self.invalid_threshold {
                    return Ok(false);
                }
            }
            // Stored as an offset from `origin`, not an absolute
            // position: distances below are then small exact integers
            // and cannot wrap/alias when the origin is near an i32
            // coordinate edge, unlike tb::offset on absolute points.
            let offset = self.point_offset.sample(random)?;
            points[points_len] = ([x, y, z], offset);
            points_len += 1;
        }
        let points = &points[..points_len];
        // Empty slice when no crack: the shell loop below then sums
        // zero crack terms, exactly as the empty `Vec` did.
        let crack_storage;
        let crack_points: &[[i32; 3]] = if crack {
            crack_storage = geode_crack_points(random.next_int_bound(4)?, num_points);
            &crack_storage
        } else {
            &[]
        };
        let mut potential = Vec::new();
        let air_state = blocks
            .default_state("minecraft:air")
            .ok_or(FeatureExecutionError::InvalidState)?;
        let (lo, hi) = (self.min_gen_offset, self.max_gen_offset);
        // Largest total the per-point noise offsets can add to a
        // cell's shell sum; most of the scan box is far outside the
        // outer crust, so those cells skip the Perlin sample below
        // entirely instead of evaluating it for all ~33^3 cells.
        let max_noise_contrib = noise
            .range()
            .map(|[low, high]| {
                points.len() as f64
                    * f64::from(low.abs().max(high.abs()))
                    * self.noise_multiplier
            })
            .unwrap_or(f64::INFINITY);
        let inv_sqrt = geode_inv_sqrt_table();
        // Stack tables sized by the decode bound (see
        // GEODE_MAX_POINTS); only the first `points.len()` slots
        // are written or read, in the same order the vectors held.
        let mut terms = [0.0f64; GEODE_MAX_POINTS];
        // Only the sub-box that can reach the outer crust; cells
        // outside it would all take the noise-skip below.
        let (scan_lo, scan_hi) =
            geode_scan_bounds(lo, hi, points, max_noise_contrib, outer_crust);
        // Axis squares split out of the per-cell distance (exact
        // integers; see geode_column_sq), so the hot loop does one
        // load and one add per point instead of three subtracts,
        // three multiplies and two adds.
        let column_sq = geode_column_sq(points, scan_lo[0], scan_hi[0]);
        let mut row_partial = [0i32; GEODE_MAX_POINTS];
        // BlockPos.betweenClosed iterates x fastest, then y, then z.
        for dz in scan_lo[2]..=scan_hi[2] {
            for dy in scan_lo[1]..=scan_hi[1] {
                geode_row_partial(points, dy, dz, &mut row_partial);
                for dx in scan_lo[0]..=scan_hi[0] {
                    let mut base = 0.0;
                    let column = (dx - scan_lo[0]) as usize;
                    for (index, (_, offset)) in points.iter().enumerate() {
                        let dist_sqr = column_sq[index][column] + row_partial[index];
                        let term = geode_term(inv_sqrt, dist_sqr, *offset);
                        terms[index] = term;
                        base += term;
                    }
                    if geode_noise_cannot_reach(base, max_noise_contrib, outer_crust) {
                        continue;
                    }
                    let p = tb::offset(origin, dx, dy, dz);
                    // Deep-interior cells are filling under every
                    // possible noise offset; do not sample the noise
                    // or sum the shell for them (see
                    // geode_filling_guaranteed). The infinite shell
                    // takes the same filling branch below, and the
                    // unused noise offset is never read on that path.
                    let guaranteed_filling = geode_filling_guaranteed(
                        base,
                        max_noise_contrib,
                        inner_air.max(outer_crust),
                    );
                    // A zero multiplier makes the offset exactly zero
                    // for any finite noise value; do not sample it.
                    let noise_offset = if guaranteed_filling || self.noise_multiplier == 0.0 {
                        0.0
                    } else {
                        f64::from(noise.get3(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])))
                            * self.noise_multiplier
                    };
                    // Vanilla's interleaved additions, unchanged.
                    let shell = if guaranteed_filling {
                        f64::INFINITY
                    } else {
                        let mut shell = 0.0;
                        for term in &terms[..points.len()] {
                            shell += term + noise_offset;
                        }
                        shell
                    };
                    if shell < outer_crust {
                        continue;
                    }
                    if shell >= inner_air {
                        let value = sample_state(&self.filling, world, random, p)?;
                        safe_set(world, p, value, cannot)?;
                        continue;
                    }
                    let mut crack_sum = 0.0;
                    for point in crack_points {
                        crack_sum += geode_term(
                            inv_sqrt,
                            geode_dist_sqr([dx, dy, dz], *point),
                            self.crack_point_offset,
                        ) + noise_offset;
                    }
                    if crack && crack_sum >= crack_size {
                        safe_set(world, p, air_state, cannot)?;
                        for direction in Direction::ALL {
                            let q = tb::relative(p, direction, 1);
                            let fluid = world.fluid_state(q).map_err(query)?;
                            if fluid.kind() != crate::fluid::FluidKind::Empty {
                                world
                                    .schedule_fluid_tick(q, fluid.kind(), 0)
                                    .map_err(query)?;
                            }
                        }
                    } else if shell >= innermost {
                        let alternate = f64::from(random.next_float()) < self.alternate_chance;
                        let provider = if alternate {
                            &self.alternate_inner
                        } else {
                            &self.inner
                        };
                        let value = sample_state(provider, world, random, p)?;
                        safe_set(world, p, value, cannot)?;
                        if (!self.require_alternate || alternate)
                            && f64::from(random.next_float()) < self.potential_chance
                        {
                            potential.push(p);
                        }
                    } else if shell >= inner_crust {
                        let value = sample_state(&self.middle, world, random, p)?;
                        safe_set(world, p, value, cannot)?;
                    } else if shell >= outer_crust {
                        let value = sample_state(&self.outer, world, random, p)?;
                        safe_set(world, p, value, cannot)?;
                    }
                }
            }
        }
        for crystal in potential {
            let index = random.next_int_bound(self.inner_placements.len() as i32)? as usize;
            let mut state = self.inner_placements[index];
            let has_facing = blocks
                .properties
                .values(state, "facing")
                .is_some_and(|v| v.len() == 6);
            let waterloggable = blocks.has(state, tb::WATERLOGGABLE);
            for direction in Direction::ALL {
                if has_facing {
                    state = blocks
                        .with(state, "facing", tb::direction_name(direction))
                        .ok_or(FeatureExecutionError::InvalidState)?;
                }
                let target = tb::relative(crystal, direction, 1);
                let existing = read(world, target)?;
                if waterloggable {
                    state = blocks.waterlogged(state, blocks.has(existing, tb::FLUID_SOURCE));
                }
                // BuddingAmethystBlock.canClusterGrowAtState.
                if blocks.is_air(existing)
                    || (blocks.has(existing, tb::WATER_BLOCK)
                        && blocks.has(existing, tb::FLUID_FULL))
                {
                    safe_set(world, target, state, cannot)?;
                    break;
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod dungeon_spawner_data_tests {
    use super::*;
    #[test]
    fn lake_spot_grid_matches_vanilla_full_box_including_top_layer() {
        // Regression: the spot scan used to stop at `yy in 1..7`,
        // dropping the reachable top layer (bit 7) whenever a tall
        // ellipsoid (`yr > 5`) sat high. The narrowed scan must
        // reproduce vanilla's full 16x8x16 box exactly, bit for bit.
        let brute = |center: [f64; 3], radii: [f64; 3]| {
            let square = |v: i32, p: f64, r: f64| {
                let d = (f64::from(v) - p) / (r / 2.0);
                d * d
            };
            let mut grid = [0u8; 256];
            for xx in 0..16 {
                for zz in 0..16 {
                    for yy in 0..8 {
                        if square(xx, center[0], radii[0])
                            + square(yy, center[1], radii[1])
                            + square(zz, center[2], radii[2])
                            < 1.0
                        {
                            grid[(xx * 16 + zz) as usize] |= 1 << yy;
                        }
                    }
                }
            }
            grid
        };
        // The concrete dropped cell: y term 0.483, x/z terms 0.111
        // each, so (2, 7, 2) is inside the ellipsoid.
        let mut grid = [0u8; 256];
        lake_spot_grid(&mut grid, [2.5, 4.95, 2.5], [3.0, 5.9, 3.0]);
        assert_ne!(grid[2 * 16 + 2] & (1 << 7), 0);
        assert_eq!(grid, brute([2.5, 4.95, 2.5], [3.0, 5.9, 3.0]));
        // Sampled spots with place()'s exact centre/radius formulas
        // (deterministic LCG doubles in [0, 1)).
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next_double = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 11) as f64 / 9007199254740992.0
        };
        let mut saw_top_bit = false;
        for _ in 0..512 {
            let xr = next_double() * 6.0 + 3.0;
            let yr = next_double() * 4.0 + 2.0;
            let zr = next_double() * 6.0 + 3.0;
            let xp = next_double() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
            let yp = next_double() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
            let zp = next_double() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
            let mut grid = [0u8; 256];
            lake_spot_grid(&mut grid, [xp, yp, zp], [xr, yr, zr]);
            saw_top_bit |= grid.iter().any(|column| column & (1 << 7) != 0);
            assert_eq!(grid, brute([xp, yp, zp], [xr, yr, zr]), "{xp} {yp} {zp}");
        }
        assert!(saw_top_bit, "sampled spots never exercised bit 7");
    }
    #[test]
    fn extracted_generation_builder_preserves_exact_payload_and_order() {
        use horizon_core::nbt::{Limits, Tag, write_network};
        for entity in [
            "minecraft:skeleton",
            "minecraft:zombie",
            "minecraft:spider",
            "example:bound_entity",
        ] {
            let expected = {
                let mut mob = horizon_core::nbt::Compound::new();
                mob.insert("id".into(), Tag::String(entity.into()));
                let mut data = horizon_core::nbt::Compound::new();
                data.insert("entity".into(), Tag::Compound(mob));
                let mut nbt = horizon_core::nbt::Compound::new();
                nbt.insert("id".into(), Tag::String("minecraft:mob_spawner".into()));
                nbt.insert("SpawnData".into(), Tag::Compound(data));
                nbt.insert("SpawnPotentials".into(), Tag::List(Vec::new()));

                nbt
            };
            let actual = dungeon_spawner_nbt(entity);
            assert_eq!(
                write_network(&Tag::Compound(actual), Limits::default()).unwrap(),
                write_network(&Tag::Compound(expected), Limits::default()).unwrap()
            );
        }
    }
    #[test]
    fn bedrock_bare_entity_ids_resolve_foreign_namespaces_kept() {
        let stored_id = |entity: &str| {
            let nbt = dungeon_spawner_nbt(entity);
            let Some(Tag::Compound(data)) = nbt.get("SpawnData") else {
                panic!("SpawnData");
            };
            let Some(Tag::Compound(mob)) = data.get("entity") else {
                panic!("entity");
            };
            let Some(Tag::String(id)) = mob.get("id") else {
                panic!("id");
            };
            id.clone()
        };
        assert_eq!(stored_id("zombie"), "minecraft:zombie");
        assert_eq!(stored_id(":spider"), "minecraft:spider");
        assert_eq!(stored_id("minecraft:skeleton"), "minecraft:skeleton");
        assert_eq!(stored_id("example:bound_entity"), "example:bound_entity");
        assert_eq!(stored_id(""), "");
    }
    #[test]
    fn geode_offset_dist_sqr_matches_absolute_double_math() {
        // The geode scan's offset distance must equal vanilla's
        // double distSqr on absolute positions, even at world-edge
        // origins where absolute tb::offset points would wrap.
        for origin in [[0, 0, 0], [29_999_984, -64, -29_999_984]] {
            for cell in [[-16, -16, -16], [0, 0, 0], [16, 16, 16], [-16, 16, 3]] {
                for point in [[1, 1, 1], [20, 20, 20], [0, 7, 0], [9, 1, 9]] {
                    let absolute: f64 = (0..3)
                        .map(|i| {
                            let d = f64::from(origin[i] + cell[i])
                                - f64::from(origin[i] + point[i]);
                            d * d
                        })
                        .sum();
                    assert_eq!(f64::from(geode_dist_sqr(cell, point)), absolute);
                }
            }
        }
        assert_eq!(geode_dist_sqr([-16, -16, -16], [20, 20, 20]), 3888);
    }
    #[test]
    fn geode_split_axis_squares_match_dist_sqr_for_every_cell() {
        // Regression for the column/row split: for full and narrowed
        // scan boxes and extreme distribution points, the split
        // distance the hot loop feeds geode_term must equal the
        // unsplit geode_dist_sqr in every cell, so shell sums and
        // placement cannot drift.
        let point_sets: Vec<Vec<([i32; 3], i32)>> = vec![
            vec![([4, 5, 4], 1), ([5, 4, 5], 2), ([4, 4, 5], 1), ([5, 5, 4], 2)],
            vec![([1, 1, 1], 0), ([20, 20, 20], 10)],
            vec![([20, 1, 20], 2)],
            // The decode maximum fills every stack row exactly.
            vec![([4, 5, 4], 1); GEODE_MAX_POINTS],
        ];
        for points in &point_sets {
            for (scan_lo, scan_hi) in [
                ([-16; 3], [16; 3]),
                ([-12; 3], [16; 3]),
                ([3, 4, 5], [3, 4, 5]),
            ] {
                let column_sq = geode_column_sq(points, scan_lo[0], scan_hi[0]);
                // Rows past the sampled points are never read and
                // must stay zero, so a stale row cannot leak into a
                // later cell's shell sum.
                assert!(column_sq[points.len()..].iter().all(|row| *row == [0; 33]));
                let mut row_partial = [0i32; GEODE_MAX_POINTS];
                for dz in scan_lo[2]..=scan_hi[2] {
                    for dy in scan_lo[1]..=scan_hi[1] {
                        geode_row_partial(points, dy, dz, &mut row_partial);
                        for dx in scan_lo[0]..=scan_hi[0] {
                            let column = (dx - scan_lo[0]) as usize;
                            for (index, (point, _)) in points.iter().enumerate() {
                                assert_eq!(
                                    column_sq[index][column] + row_partial[index],
                                    geode_dist_sqr([dx, dy, dz], *point),
                                    "{points:?} [{dx}, {dy}, {dz}] {index}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn geode_term_table_is_bit_identical_to_direct_sqrt() {
        // Every table entry must equal the inline expression the
        // scan used before, bit for bit, including the infinite
        // term of a cell sitting on a zero-offset point; arguments
        // past the table take the same direct expression.
        let table = geode_inv_sqrt_table();
        assert_eq!(table.len(), (GEODE_INV_SQRT_MAX + 1) as usize);
        for n in 0..=GEODE_INV_SQRT_MAX {
            let direct = 1.0 / f64::from(n).sqrt();
            assert_eq!(geode_term(table, n, 0).to_bits(), direct.to_bits(), "{n}");
        }
        // Split arguments (dist_sqr + offset) hit the same entry.
        assert_eq!(
            geode_term(table, 3888, 10).to_bits(),
            (1.0 / 3898.0f64.sqrt()).to_bits()
        );
        for n in [GEODE_INV_SQRT_MAX + 1, 7037, 1_000_000] {
            let direct = 1.0 / f64::from(n).sqrt();
            assert_eq!(geode_term(table, n, 0).to_bits(), direct.to_bits(), "{n}");
        }
        assert!(geode_term(table, 0, 0).is_infinite());
    }
    #[test]
    fn geode_noise_skip_never_skips_a_reachable_cell() {
        // Whenever the skip fires, vanilla's interleaved shell sum
        // must stay below the outer crust for every noise offset
        // within the bound it was given.
        let outer_crust = 1.0 / 5.0f64.sqrt();
        for terms in [
            vec![0.03, 0.03, 0.03, 0.03],
            vec![0.1, 0.05, 0.02],
            vec![0.2, 0.2],
            vec![1.0],
            vec![0.44],
        ] {
            let base: f64 = terms.iter().sum();
            for max_offset in [0.0, 0.01, 0.05, 0.2] {
                let contrib = terms.len() as f64 * max_offset;
                if !geode_noise_cannot_reach(base, contrib, outer_crust) {
                    continue;
                }
                for step in -10..=10 {
                    let noise_offset = max_offset * f64::from(step) / 10.0;
                    let mut shell = 0.0;
                    for term in &terms {
                        shell += term + noise_offset;
                    }
                    assert!(shell < outer_crust, "{terms:?} {noise_offset}");
                }
            }
        }
        // Near-threshold, infinite-base (cell on a point with zero
        // offset) and unprovable-bound cells are never skipped.
        assert!(!geode_noise_cannot_reach(0.447, 0.0, outer_crust));
        assert!(!geode_noise_cannot_reach(
            f64::INFINITY,
            0.2,
            outer_crust
        ));
        assert!(!geode_noise_cannot_reach(0.0, f64::NAN, outer_crust));
        assert!(!geode_noise_cannot_reach(0.0, f64::INFINITY, outer_crust));
        assert!(geode_noise_cannot_reach(0.1, 0.2, outer_crust));
    }
    #[test]
    fn geode_filling_shortcut_never_promotes_a_non_filling_cell() {
        // Whenever the shortcut fires, vanilla's interleaved shell
        // sum must reach the filling threshold for every noise
        // offset within the bound it was given, so skipping the
        // Perlin sample and shell sum cannot change placement.
        let inner_air = 1.0 / 1.7f64.sqrt();
        for terms in [
            vec![0.5, 0.5, 0.5, 0.5],
            vec![0.45, 0.45, 0.45, 0.45],
            vec![1.0, 0.5],
            vec![0.8],
            vec![0.2, 0.2],
            vec![f64::INFINITY, 0.1],
        ] {
            let base: f64 = terms.iter().sum();
            for max_offset in [0.0, 0.01, 0.05, 0.2] {
                let contrib = terms.len() as f64 * max_offset;
                if !geode_filling_guaranteed(base, contrib, inner_air) {
                    continue;
                }
                for step in -10..=10 {
                    let noise_offset = max_offset * f64::from(step) / 10.0;
                    let mut shell = 0.0;
                    for term in &terms {
                        shell += term + noise_offset;
                    }
                    assert!(shell >= inner_air, "{terms:?} {noise_offset}");
                }
            }
        }
        // The shortcut actually fires for a deep-interior base, and
        // the slack keeps near-threshold cells on the exact path.
        assert!(geode_filling_guaranteed(2.0, 0.2, inner_air));
        assert!(geode_filling_guaranteed(
            inner_air + 0.2 + 2e-4,
            0.2,
            inner_air
        ));
        assert!(!geode_filling_guaranteed(inner_air + 0.2, 0.2, inner_air));
        assert!(!geode_filling_guaranteed(0.8, 0.2, inner_air));
        // With datapack layers ordered so outer_crust exceeds
        // inner_air, the caller passes their max: a base above
        // inner_air but below outer_crust must not shortcut, since
        // the exact shell would be dropped by the outer check.
        let outer_crust = 1.0 / 0.5f64.sqrt();
        assert!(outer_crust > inner_air);
        assert!(!geode_filling_guaranteed(
            1.0,
            0.0,
            inner_air.max(outer_crust)
        ));
        assert!(geode_filling_guaranteed(
            2.0,
            0.2,
            inner_air.max(outer_crust)
        ));
        // Infinite base (cell on a point with zero offset) is
        // filling under any finite bound; unprovable bounds and a
        // NaN base never shortcut.
        assert!(geode_filling_guaranteed(f64::INFINITY, 0.2, inner_air));
        assert!(!geode_filling_guaranteed(
            f64::INFINITY,
            f64::INFINITY,
            inner_air
        ));
        assert!(!geode_filling_guaranteed(2.0, f64::NAN, inner_air));
        assert!(!geode_filling_guaranteed(2.0, -0.2, inner_air));
        assert!(!geode_filling_guaranteed(f64::NAN, 0.0, inner_air));
    }

    #[test]
    fn geode_scan_bounds_only_drop_unreachable_cells() {
        // Every dropped cell's shell must stay below the outer crust
        // even with the largest noise contribution, so scanning only
        // the returned bounds cannot change placement or RNG use.
        let point_sets: Vec<Vec<([i32; 3], i32)>> = vec![
            vec![([4, 5, 4], 1), ([5, 4, 5], 2), ([4, 4, 5], 1), ([5, 5, 4], 2)],
            vec![([1, 20, 1], 0)],
            vec![([20, 1, 20], 10), ([1, 1, 1], 0)],
            vec![([20, 20, 20], 2), ([20, 20, 20], 1), ([19, 20, 20], 2)],
        ];
        for points in &point_sets {
            for (contrib, crust) in [
                (0.2, 1.0 / 5.0f64.sqrt()),
                (0.0, 1.0 / 5.0f64.sqrt()),
                (0.05, 1.0),
                (0.0, 2.0),
                (10.0, 0.4),
                (f64::NAN, 0.4),
                (0.2, f64::INFINITY),
            ] {
                let (scan_lo, scan_hi) = geode_scan_bounds(-16, 16, points, contrib, crust);
                for axis in 0..3 {
                    assert!(scan_lo[axis] >= -16 && scan_hi[axis] <= 16);
                }
                for dz in -16..=16 {
                    for dy in -16..=16 {
                        for dx in -16..=16 {
                            let cell = [dx, dy, dz];
                            if (0..3).all(|a| cell[a] >= scan_lo[a] && cell[a] <= scan_hi[a]) {
                                continue;
                            }
                            let base: f64 = points
                                .iter()
                                .map(|(point, offset)| {
                                    geode_term(
                                        geode_inv_sqrt_table(),
                                        geode_dist_sqr(cell, *point),
                                        *offset,
                                    )
                                })
                                .sum();
                            assert!(
                                base + contrib < crust,
                                "{points:?} {contrib} {crust} {cell:?} {base}"
                            );
                        }
                    }
                }
            }
        }
        // A default-shaped geode actually scans a smaller box, and an
        // unprovable bound keeps the full box.
        let points = [([4, 5, 4], 1), ([5, 4, 5], 2), ([4, 4, 5], 1), ([5, 5, 4], 2)];
        let crust = 1.0 / 5.0f64.sqrt();
        // Regression: the radius must not carry a spare +1 shell.
        // Separation of a dropped cell is at least radius + 1, so
        // floor(sqrt(need_sq)) already proves it unreachable; the
        // default-shaped box is 29^3 cells, not 30^3.
        assert_eq!(
            geode_scan_bounds(-16, 16, &points, 0.2, crust),
            ([-12; 3], [16; 3])
        );
        // Exact-integer boundary: headroom 0.25, one point, offset 0
        // gives need_sq = 16, radius 4; a dropped cell at distance 5
        // has term 1/5 = 0.2 < crust 0.2501.
        assert_eq!(
            geode_scan_bounds(-16, 16, &[([0, 0, 0], 0)], 0.0, 0.2501),
            ([-4; 3], [4; 3])
        );
        // need_sq < 0 (large point offset): radius 0, only the point
        // cell itself is scanned; neighbours have term
        // 1/sqrt(1 + 10) < crust 1.0.
        assert_eq!(
            geode_scan_bounds(-16, 16, &[([3, 4, 5], 10)], 0.0, 1.0),
            ([3, 4, 5], [3, 4, 5])
        );
        assert_eq!(
            geode_scan_bounds(-16, 16, &points, f64::INFINITY, crust),
            ([-16; 3], [16; 3])
        );
        assert_eq!(
            geode_scan_bounds(-16, 16, &points, crust, crust),
            ([-16; 3], [16; 3])
        );
    }
    #[test]
    fn geode_crack_points_match_former_vec_pushes() {
        // Regression for the stack-array crack storage: every corner
        // index and point count must yield exactly the coordinates
        // (and order) the former `Vec` pushes produced, so crack
        // sums and placement cannot drift. Index 3 is the `_` arm;
        // out-of-range indices take it too, as before.
        for num_points in [1, 3, 4, 20] {
            let o = num_points * 2 + 1;
            assert_eq!(
                geode_crack_points(0, num_points),
                [[o, 7, 0], [o, 5, 0], [o, 1, 0]]
            );
            assert_eq!(
                geode_crack_points(1, num_points),
                [[0, 7, o], [0, 5, o], [0, 1, o]]
            );
            assert_eq!(
                geode_crack_points(2, num_points),
                [[o, 7, o], [o, 5, o], [o, 1, o]]
            );
            for index in [3, -1, 99] {
                assert_eq!(
                    geode_crack_points(index, num_points),
                    [[0, 7, 0], [0, 5, 0], [0, 1, 0]]
                );
            }
        }
    }
    #[test]
    fn dungeon_ceiling_row_is_wall_not_interior() {
        // Regression: the placement loop scans dy in -1..=3, so the
        // ceiling row is dy == 3. Testing dy == 4 (unreachable)
        // carved the ceiling's non-edge cells to cave air.
        for (min_x, max_x, min_z, max_z) in [(-3, 3, -3, 3), (-4, 4, -3, 3), (-3, 3, -4, 4)] {
            for dx in min_x..=max_x {
                for dz in min_z..=max_z {
                    // Floor and ceiling are shell everywhere.
                    assert!(dungeon_is_wall(dx, -1, dz, min_x, max_x, min_z, max_z));
                    assert!(dungeon_is_wall(dx, 3, dz, min_x, max_x, min_z, max_z));
                    // Interior rows are shell only on the side walls.
                    for dy in 0..=2 {
                        let edge = dx == min_x || dx == max_x || dz == min_z || dz == max_z;
                        assert_eq!(
                            dungeon_is_wall(dx, dy, dz, min_x, max_x, min_z, max_z),
                            edge,
                            "[{dx}, {dy}, {dz}]"
                        );
                    }
                }
            }
        }
    }
}

