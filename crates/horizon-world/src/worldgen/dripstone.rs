//! `minecraft:speleothem_cluster` and `minecraft:large_dripstone`
//! (SpeleothemClusterFeature, LargeDripstoneFeature and SpeleothemUtils).
//!
//! Horizon copy first, then Bedrock harmonization: the feature bodies
//! below are the copied Horizon logic (the only prior diff was the
//! `column_radius` codec bound, noted inline). Production caller is
//! `feature_graph` (`FeatureDefinition` decode + `place` dispatch for
//! both kinds), reached from worldgen decoration; there is no second
//! local dripstone generator to delete. Bedrock boundary: registry
//! states stay Java-shaped here (`vertical_direction`/`thickness`,
//! `tip_merge`); `src/registry.rs` owns the wire conversion to
//! Bedrock `hanging`/`dripstone_thickness` (`merge`), and
//! `tree_blocks::waterlogged` owns the waterlogged flag, so this file
//! never spells Bedrock property names.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    int_range, number_text, optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
    tree::{TreeDecoder, TreeResult, kind, read, scan_column, unit_float, write},
    tree_blocks::{self as tb, TreeBlocks},
    value_provider::{FloatProvider, IntProvider},
};
use crate::{heightmap::HeightmapType, registry::BlockStateId};
use horizon_core::{geometry::trig, random::RandomSource};
use std::{collections::BTreeSet, sync::Arc};

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}
/// Column.scan result: optional floor and ceiling edge heights,
/// with the edge states the scan already read. The cluster column
/// used to re-read both edges from the world just to test them
/// against lava (and the floor again for the pool check) -- up to
/// three redundant world reads per column, on top of the scan and
/// the grow base check that legitimately re-reads after writes.
/// A cached state is `None` when its edge is absent, or when a
/// pool write moved the floor below the scanned edge, in which
/// case the caller reads the new floor exactly as before.
#[derive(Clone, Copy, Debug)]
struct Column {
    floor: Option<i32>,
    ceiling: Option<i32>,
    floor_state: Option<BlockStateId>,
    ceiling_state: Option<BlockStateId>,
}
impl Column {
    fn height(&self) -> Option<i32> {
        match (self.floor, self.ceiling) {
            (Some(floor), Some(ceiling)) => Some(ceiling - floor - 1),
            _ => None,
        }
    }
}

/// Single-thickness cache for one `grow`: the resolved pointed
/// state plus its dry and waterlogged variants. The repeated
/// "middle" run of a tall speleothem otherwise redoes three
/// registry property lookups per block (`vertical_direction`,
/// `thickness`, then `waterlogged`); with this, each variant is
/// resolved once per thickness, including a run that crosses the
/// waterline and alternates. `base` is resolved before the caller
/// reads the target block, exactly as the uncached grow did, so
/// error precedence is unchanged; a failed resolve leaves the
/// previous thickness cached.
#[derive(Default)]
struct GrowCache {
    thickness: Option<&'static str>,
    base: Option<BlockStateId>,
    dry: Option<BlockStateId>,
    wet: Option<BlockStateId>,
}
impl GrowCache {
    fn base(
        &mut self,
        thickness: &'static str,
        resolve: impl FnOnce() -> Option<BlockStateId>,
    ) -> Option<BlockStateId> {
        if self.thickness != Some(thickness) {
            let base = resolve()?;
            *self = Self {
                thickness: Some(thickness),
                base: Some(base),
                dry: None,
                wet: None,
            };
        }
        self.base
    }
    fn waterlogged(
        &mut self,
        water: bool,
        resolve: impl FnOnce(BlockStateId) -> BlockStateId,
    ) -> Option<BlockStateId> {
        let base = self.base?;
        let slot = if water { &mut self.wet } else { &mut self.dry };
        Some(*slot.get_or_insert_with(|| resolve(base)))
    }
}

/// Shared speleothem block classification.
#[derive(Clone, Debug)]
struct Speleothem {
    base: BlockStateId,
    pointed: BlockStateId,
    replaceable: Arc<BTreeSet<BlockStateId>>,
    lava: BlockStateId,
    blocks: Arc<TreeBlocks>,
}
impl Speleothem {
    fn new(
        bindings: &FeatureBlockBindings<'_>,
        base: BlockStateId,
        pointed: BlockStateId,
        replaceable: Arc<BTreeSet<BlockStateId>>,
    ) -> Result<Self, DecodeError> {
        let registry = bindings.registry();
        // A stale/foreign state id is a decode error, never a panic:
        // feature JSON is pack-supplied input.
        let default = |state: BlockStateId| {
            let name = &registry
                .state(state)
                .ok_or(DecodeError::Field("speleothem block"))?
                .name;
            registry
                .default_state(name)
                .ok_or(DecodeError::Field("speleothem block"))
        };
        Ok(Self {
            base: default(base)?,
            pointed: default(pointed)?,
            replaceable,
            lava: registry
                .default_state("minecraft:lava")
                .ok_or(DecodeError::Field("lava"))?,
            blocks: bindings.tree_blocks()?,
        })
    }
    fn empty_or_water(&self, s: BlockStateId) -> bool {
        self.blocks.is_air(s) || self.blocks.has(s, tb::WATER_BLOCK)
    }
    fn empty_water_or_lava(&self, s: BlockStateId) -> bool {
        self.empty_or_water(s) || self.blocks.same_block(s, self.lava)
    }
    fn is_base(&self, s: BlockStateId) -> bool {
        self.blocks.same_block(s, self.base) || self.replaceable.contains(&s)
    }
    /// Lava test for a scanned edge: the cached state when the
    /// scan (or no intervening write) still describes `pos`, a
    /// fresh read only when the cache was invalidated.
    fn not_lava<W: FeatureWorld>(
        &self,
        world: &mut W,
        pos: [i32; 3],
        cached: Option<BlockStateId>,
    ) -> TreeResult<bool, W::Error> {
        let state = match cached {
            Some(state) => state,
            None => read(world, pos)?,
        };
        Ok(!self.blocks.same_block(state, self.lava))
    }
    fn scan<W: FeatureWorld>(
        &self,
        world: &mut W,
        pos: [i32; 3],
        range: i32,
        edge: impl Fn(&Self, BlockStateId) -> bool,
    ) -> TreeResult<Option<Column>, W::Error> {
        if !self.empty_or_water(read(world, pos)?) {
            return Ok(None);
        }
        // Column.scan: up to range - 1 empty blocks from pos, then the edge.
        // pos is known empty, and the block that ended the walk was read
        // by it: neither is read again.
        let mut scan = |step: i32| -> TreeResult<Option<(i32, BlockStateId)>, W::Error> {
            let (start, limit) = match range - 1 {
                ..=0 => (pos, 0),
                n => ([pos[0], pos[1].wrapping_add(step), pos[2]], n - 1),
            };
            let mut stop = None;
            let y = scan_column(world, start, step, limit, |s| {
                let keep = self.empty_or_water(s);
                if !keep {
                    stop = Some(s);
                }
                keep
            })?;
            let state = match stop {
                Some(state) => state,
                None => read(world, [pos[0], y, pos[2]])?,
            };
            Ok(edge(self, state).then_some((y, state)))
        };
        let ceiling = scan(1)?;
        let floor = scan(-1)?;
        Ok(Some(Column {
            floor: floor.map(|(y, _)| y),
            ceiling: ceiling.map(|(y, _)| y),
            floor_state: floor.map(|(_, state)| state),
            ceiling_state: ceiling.map(|(_, state)| state),
        }))
    }
    fn pointed_state(&self, up: bool, thickness: &str) -> Option<BlockStateId> {
        let state = self.blocks.with(
            self.pointed,
            "vertical_direction",
            if up { "up" } else { "down" },
        )?;
        self.blocks.with(state, "thickness", thickness)
    }
    /// SpeleothemUtils.growSpeleothem.
    #[allow(clippy::too_many_arguments)]
    fn grow<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        start: [i32; 3],
        up: bool,
        height: i32,
        merged: bool,
    ) -> TreeResult<(), W::Error> {
        let step = if up { 1 } else { -1 };
        if !self.is_base(read(world, tb::offset(start, 0, -step, 0))?) {
            return Ok(());
        }
        let mut p = start;
        // No per-grow Vec: a cluster grows up to two speleothems per
        // column, so the thickness order is indexed in place, and
        // `GrowCache` reuses the resolved dry/wet states across the
        // repeated "middle" run instead of registry lookups per block.
        let mut cache = GrowCache::default();
        for index in 0..height {
            let thickness = thickness_at(height, merged, index)
                .ok_or(FeatureExecutionError::InvalidState)?;
            cache
                .base(thickness, || self.pointed_state(up, thickness))
                .ok_or(FeatureExecutionError::InvalidState)?;
            let water = self.blocks.has(read(world, p)?, tb::WATER_FLUID);
            let state = cache
                .waterlogged(water, |base| self.blocks.waterlogged(base, water))
                .ok_or(FeatureExecutionError::InvalidState)?;
            write(world, p, state, 2)?;
            p[1] = p[1].wrapping_add(step);
        }
        Ok(())
    }
    fn place_base_if_possible<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        if self.replaceable.contains(&read(world, p)?) {
            write(world, p, self.base, 2)?;
            return Ok(true);
        }
        Ok(false)
    }
}

fn float_provider(
    raw: &serde_json::value::RawValue,
    low: f32,
    high: f32,
) -> Result<FloatProvider, DecodeError> {
    let value = FloatProvider::from_json(raw.get())?;
    let [min, max] = value.bounds();
    if min < low || max > high {
        return Err(DecodeError::Field("float provider bounds"));
    }
    Ok(value)
}
fn float_range(
    raw: &serde_json::value::RawValue,
    name: &'static str,
    low: f32,
    high: f32,
) -> Result<f32, DecodeError> {
    let value: f32 = number_text(raw)?
        .parse()
        .map_err(|_| DecodeError::Field(name))?;
    if !(low..=high).contains(&value) {
        return Err(DecodeError::Field(name));
    }
    Ok(value)
}
fn block_state(
    bindings: &FeatureBlockBindings<'_>,
    raw: &serde_json::value::RawValue,
) -> Result<BlockStateId, DecodeError> {
    bindings
        .codec
        .decode(raw.get(), false)
        .map_err(|e| DecodeError::Registry(e.to_string()))
}
/// `SpeleothemUtils.growSpeleothem` thickness order, root to tip:
/// the single owner both directions grow through, indexed without
/// allocating a sequence per grow. Heights below 1 grow nothing
/// (every index is out of range); a merged tip is `tip_merge`
/// (Bedrock `merge`).
fn thickness_at(height: i32, merged: bool, index: i32) -> Option<&'static str> {
    if index < 0 || index >= height {
        return None;
    }
    Some(if height >= 3 && index == 0 {
        "base"
    } else if index == height - 1 {
        if merged { "tip_merge" } else { "tip" }
    } else if index == height - 2 {
        "frustum"
    } else {
        "middle"
    })
}
/// Resolve a stalactite/stalagmite pair that would overlap in one
/// column: Horizon picks the stalactite's bottom with
/// `Mth.nextInt(random, lowestBottom, highestTop + 1)`. The `+ 1`
/// is load-bearing: `bottom` is the first y *below* the stalactite
/// (its height is `ceiling - bottom`), so `bottom == highestTop + 1`
/// is exactly the split where the stalagmite keeps its full rolled
/// height and the stalactite gives up the contested block — and
/// where the two rolled heights just touch (`lowest == highest`,
/// e.g. both 5 in a 9-high column) it makes the split a fair
/// two-way draw instead of always awarding the block to the
/// stalactite. Dropping the `+ 1` also drops that draw, desyncing
/// every later roll in the cluster. Non-overlapping pairs pass
/// through untouched and draw nothing.
fn resolve_overlap<E>(
    random: &mut impl RandomSource,
    ceiling: i32,
    floor: i32,
    stalactite: i32,
    stalagmite: i32,
) -> TreeResult<(i32, i32), E> {
    if ceiling - stalactite > floor + stalagmite {
        return Ok((stalactite, stalagmite));
    }
    let lowest_bottom = (ceiling - stalactite).max(floor + 1);
    let highest_top = (floor + stalagmite).min(ceiling - 1);
    let bottom = random.next_int_between_inclusive(lowest_bottom, highest_top + 1)?;
    Ok((ceiling - bottom, bottom - 1 - floor))
}
/// Stalactite height cap: Horizon's
/// `Math.min(clusterHeight, column.getHeight().orElse(clusterHeight))`.
/// The column height is the empty span `ceiling - floor - 1`
/// (`Column::height`), not the edge distance `ceiling - floor`:
/// the latter let the roll reach one block past the available
/// span, biasing both the mean (`cap / 2`) and the clamp of
/// `speleothem_height` and inflating the stalagmite height
/// derived from it, before `resolve_overlap` silently trimmed
/// the pair back to the span.
fn stalactite_height_cap(cluster_height: i32, ceiling: i32, floor: Option<i32>) -> i32 {
    match floor {
        Some(floor) => cluster_height.min(ceiling - floor - 1),
        None => cluster_height,
    }
}
/// Stalagmite height from the stalactite's, when both share a
/// column: Horizon's `Mth.nextInt(random, -diff, diff)`, inclusive
/// at both ends and drawing **nothing** when `diff == 0` (a valid
/// codec value). The bound form `next_int_bound(2 * diff + 1) - diff`
/// draws `nextInt(1)` there, desyncing the merge roll and every
/// later column.
fn stalagmite_from_stalactite<E>(
    random: &mut impl RandomSource,
    stalactite: i32,
    diff: i32,
) -> TreeResult<i32, E> {
    Ok(0.max(stalactite + random.next_int_between_inclusive(-diff, diff)?))
}
/// Large-dripstone column radius: Horizon's
/// `Mth.nextInt(random, minRadius, maxRadius)`. When the cave-height
/// cap squeezes `maxRadius` down to `minRadius` (or the provider is
/// constant) that draws nothing; `next_int_bound(max - min + 1) + min`
/// drew `nextInt(1)` and desynced bluntness/scale/wind after it.
fn column_radius_roll<E>(
    random: &mut impl RandomSource,
    min_radius: i32,
    max_radius: i32,
) -> TreeResult<i32, E> {
    Ok(random.next_int_between_inclusive(min_radius, max_radius)?)
}
/// Horizon's `Mth.clampedLerp`, one definition for both widths so
/// the f32 chance path and the f64 height path cannot drift apart.
macro_rules! clamped_lerp {
    ($name:ident, $t:ty) => {
        fn $name(factor: $t, min: $t, max: $t) -> $t {
            if factor < 0.0 {
                min
            } else if factor > 1.0 {
                max
            } else {
                min + factor * (max - min)
            }
        }
    };
}
clamped_lerp!(clamped_lerp, f64);
clamped_lerp!(clamped_lerp_f32, f32);

#[derive(Clone, Debug)]
pub struct SpeleothemClusterFeature {
    speleothem: Speleothem,
    search_range: i32,
    height: IntProvider,
    radius: IntProvider,
    max_height_diff: i32,
    height_deviation: i32,
    layer_thickness: IntProvider,
    density: FloatProvider,
    wetness: FloatProvider,
    chance_at_max_distance: f32,
    max_distance_from_edge: i32,
    max_distance_from_center: i32,
}
impl SpeleothemClusterFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:speleothem_cluster" {
            return Err(DecodeError::Field("speleothem cluster type"));
        }
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let int = |name: &'static str, low: i32, high: i32| {
            int_range(required(&object, name)?, name, low, high)
        };
        Ok(Self {
            speleothem: Speleothem::new(
                bindings,
                block_state(bindings, required(&object, "base_block")?)?,
                block_state(bindings, required(&object, "pointed_block")?)?,
                decoder.block_set(required(&object, "replaceable_blocks")?)?,
            )?,
            search_range: int("floor_to_ceiling_search_range", 1, 512)?,
            height: decoder.int_provider(required(&object, "height")?, 1, 128)?,
            radius: decoder.int_provider(required(&object, "radius")?, 1, 128)?,
            max_height_diff: int("max_stalagmite_stalactite_height_diff", 0, 64)?,
            height_deviation: int("height_deviation", 1, 64)?,
            layer_thickness: decoder.int_provider(
                required(&object, "speleothem_block_layer_thickness")?,
                0,
                128,
            )?,
            density: float_provider(required(&object, "density")?, 0.0, 2.0)?,
            wetness: float_provider(required(&object, "wetness")?, 0.0, 2.0)?,
            chance_at_max_distance: unit_float(
                required(&object, "chance_of_speleothem_at_max_distance_from_center")?,
                "chance_of_speleothem_at_max_distance_from_center",
            )?,
            max_distance_from_edge: int(
                "max_distance_from_edge_affecting_chance_of_speleothem",
                1,
                64,
            )?,
            max_distance_from_center: int("max_distance_from_center_affecting_height_bias", 1, 64)?,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        if !self.speleothem.empty_or_water(read(world, origin)?) {
            return Ok(false);
        }
        let height = self.height.sample(random)?;
        let wetness = self.wetness.sample(random);
        let density = self.density.sample(random);
        let x_radius = self.radius.sample(random)?;
        let z_radius = self.radius.sample(random)?;
        for dx in -x_radius..=x_radius {
            for dz in -z_radius..=z_radius {
                let distance = (x_radius - dx.abs()).min(z_radius - dz.abs());
                let chance = f64::from(clamped_lerp_f32(
                    (distance as f32 - 0.0) / (self.max_distance_from_edge as f32 - 0.0),
                    self.chance_at_max_distance,
                    1.0,
                ));
                let p = tb::offset(origin, dx, 0, dz);
                self.column(world, random, p, dx, dz, wetness, chance, height, density)?;
            }
        }
        Ok(true)
    }
    #[allow(clippy::too_many_arguments)]
    fn column<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        pos: [i32; 3],
        dx: i32,
        dz: i32,
        chance_of_water: f32,
        chance: f64,
        cluster_height: i32,
        density: f32,
    ) -> TreeResult<(), W::Error> {
        let s = &self.speleothem;
        let Some(base_column) =
            s.scan(world, pos, self.search_range, |s, st| !s.empty_or_water(st))?
        else {
            return Ok(());
        };
        let ceiling = base_column.ceiling;
        let base_floor = base_column.floor;
        if ceiling.is_none() && base_floor.is_none() {
            return Ok(());
        }
        // Horizon rolls for the pool only inside the
        // floor-present conjunction (`floor.isPresent() &&
        // random.nextFloat() < chanceOfWater && canPlacePool(...)`):
        // a ceiling-only column draws nothing here, or the
        // stalactite/stalagmite/merge rolls and every later column
        // in the cluster desync.
        let want_pool = base_floor.is_some() && random.next_float() < chance_of_water;
        let column = match base_floor {
            Some(floor_y)
                if want_pool
                    && self.can_place_pool(
                        world,
                        [pos[0], floor_y, pos[2]],
                        base_column.floor_state,
                    )? =>
            {
                let water = s
                    .blocks
                    .default_state("minecraft:water")
                    .ok_or(FeatureExecutionError::InvalidState)?;
                write(world, [pos[0], floor_y, pos[2]], water, 2)?;
                Column {
                    floor: Some(floor_y - 1),
                    ceiling,
                    // The pool write moved the floor below the
                    // scanned edge: its state is unknown again.
                    // The ceiling edge is untouched by the write.
                    floor_state: None,
                    ceiling_state: base_column.ceiling_state,
                }
            }
            _ => base_column,
        };
        let floor = column.floor;
        let want_stalactite = random.next_double() < chance;
        let mut stalactite_height = 0;
        if want_stalactite {
            if let Some(c) = ceiling {
                if s.not_lava(world, [pos[0], c, pos[2]], column.ceiling_state)? {
                    let thickness = self.layer_thickness.sample(random)?;
                    self.replace_with_base(world, [pos[0], c, pos[2]], thickness, 1)?;
                    let max = stalactite_height_cap(cluster_height, c, floor);
                    stalactite_height = self.speleothem_height(random, dx, dz, density, max)?;
                }
            }
        }
        let want_stalagmite = random.next_double() < chance;
        let mut stalagmite_height = 0;
        if want_stalagmite {
            if let Some(f) = floor {
                // The stalactite layer writes upward from the
                // ceiling, never reaching the floor edge, so a
                // cached floor state is still exact here.
                if s.not_lava(world, [pos[0], f, pos[2]], column.floor_state)? {
                    let thickness = self.layer_thickness.sample(random)?;
                    self.replace_with_base(world, [pos[0], f, pos[2]], thickness, -1)?;
                    stalagmite_height = if ceiling.is_some() {
                        stalagmite_from_stalactite(
                            random,
                            stalactite_height,
                            self.max_height_diff,
                        )?
                    } else {
                        self.speleothem_height(random, dx, dz, density, cluster_height)?
                    };
                }
            }
        }
        let (actual_stalactite, actual_stalagmite) = match (ceiling, floor) {
            (Some(c), Some(f)) => {
                resolve_overlap(random, c, f, stalactite_height, stalagmite_height)?
            }
            _ => (stalactite_height, stalagmite_height),
        };
        let merge = random.next_boolean()
            && actual_stalactite > 0
            && actual_stalagmite > 0
            && column
                .height()
                .is_some_and(|h| actual_stalactite + actual_stalagmite == h);
        if let Some(c) = ceiling {
            s.grow(
                world,
                [pos[0], c - 1, pos[2]],
                false,
                actual_stalactite,
                merge,
            )?;
        }
        if let Some(f) = floor {
            s.grow(
                world,
                [pos[0], f + 1, pos[2]],
                true,
                actual_stalagmite,
                merge,
            )?;
        }
        Ok(())
    }
    fn speleothem_height<E>(
        &self,
        random: &mut impl RandomSource,
        dx: i32,
        dz: i32,
        density: f32,
        max_height: i32,
    ) -> TreeResult<i32, E> {
        if random.next_float() > density {
            return Ok(0);
        }
        let distance = dx.abs() + dz.abs();
        let mean = clamped_lerp(
            (f64::from(distance) - 0.0) / (f64::from(self.max_distance_from_center) - 0.0),
            f64::from(max_height) / 2.0,
            0.0,
        ) as f32;
        let value = mean + random.next_gaussian() as f32 * self.height_deviation as f32;
        let clamped = if value < 0.0 {
            0.0
        } else {
            value.min(max_height as f32)
        };
        Ok(clamped as i32)
    }
    fn can_place_pool<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
        cached: Option<BlockStateId>,
    ) -> TreeResult<bool, W::Error> {
        let s = &self.speleothem;
        // `p` is the scanned floor edge, read by the scan and
        // untouched since; only an absent cache re-reads it.
        let state = match cached {
            Some(state) => state,
            None => read(world, p)?,
        };
        if s.blocks.has(state, tb::WATER_BLOCK)
            || s.blocks.same_block(state, s.base)
            || s.blocks.same_block(state, s.pointed)
        {
            return Ok(false);
        }
        if s.blocks
            .has(read(world, tb::offset(p, 0, 1, 0))?, tb::WATER_FLUID)
        {
            return Ok(false);
        }
        for direction in tb::HORIZONTAL {
            if !self.adjacent_ok(world, tb::relative(p, direction, 1))? {
                return Ok(false);
            }
        }
        self.adjacent_ok(world, tb::offset(p, 0, -1, 0))
    }
    fn adjacent_ok<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let state = read(world, p)?;
        let b = &self.speleothem.blocks;
        Ok(b.has(state, tb::BASE_STONE_OVERWORLD) || b.has(state, tb::WATER_FLUID))
    }
    fn replace_with_base<W: FeatureWorld>(
        &self,
        world: &mut W,
        first: [i32; 3],
        count: i32,
        step: i32,
    ) -> TreeResult<(), W::Error> {
        let mut p = first;
        for _ in 0..count {
            if !self.speleothem.place_base_if_possible(world, p)? {
                return Ok(());
            }
            p[1] = p[1].wrapping_add(step);
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct LargeDripstoneFeature {
    speleothem: Speleothem,
    search_range: i32,
    column_radius: IntProvider,
    height_scale: FloatProvider,
    max_radius_ratio: f32,
    stalactite_bluntness: FloatProvider,
    stalagmite_bluntness: FloatProvider,
    wind_speed: FloatProvider,
    min_radius_for_wind: i32,
    min_bluntness_for_wind: f32,
}
struct LargeDripstone {
    root: [i32; 3],
    up: bool,
    radius: i32,
    bluntness: f64,
    scale: f64,
}
#[derive(Clone, Copy)]
struct Wind {
    origin_y: i32,
    speed: Option<[f64; 3]>,
    max_offset: i32,
}
impl Wind {
    fn offset(&self, p: [i32; 3]) -> [i32; 3] {
        let Some(speed) = self.speed else {
            return p;
        };
        let dy = f64::from(self.origin_y.wrapping_sub(p[1]));
        // Radius can exceed 16 (codec allows up to 60), making
        // 16 - radius negative; a negative limit would invert the
        // clamp and fling blocks sideways instead of no offset.
        let limit = self.max_offset.max(0);
        let clamp = |v: f64| {
            let v = v.floor() as i32;
            if v < -limit {
                -limit
            } else {
                v.min(limit)
            }
        };
        tb::offset(p, clamp(speed[0] * dy), 0, clamp(speed[2] * dy))
    }
}
fn speleothem_height(distance: f64, radius: f64, scale: f64, bluntness: f64) -> f64 {
    let distance = if distance < bluntness {
        bluntness
    } else {
        distance
    };
    let r = distance / radius * 0.384;
    let part1 = 0.75 * horizon_core::jmath::pow(r, 1.3333333333333333);
    let part2 = horizon_core::jmath::pow(r, 0.6666666666666666);
    let part3 = 0.3333333333333333 * horizon_core::jmath::log(r);
    let height = (scale * (part1 - part2 - part3)).max(0.0);
    height / 0.384 * radius
}
impl LargeDripstone {
    fn height_at(&self, radius: f32) -> i32 {
        speleothem_height(
            f64::from(radius),
            f64::from(self.radius),
            self.scale,
            self.bluntness,
        ) as i32
    }
}
/// Circle sample offsets for one radius, in Horizon's exact angle
/// order (`angle` from 0 by `6 / radius`, truncating
/// `cos`/`sin * radius`). The offsets depend only on the radius,
/// but `move_back` retries the embedded test up to ten times per
/// radius level, so the angle walk (two trig lookups per sample)
/// used to repeat for every try whose centre was stone. Callers
/// build this lazily on the first stone centre and reuse it for
/// the remaining tries at that radius; an empty centre still
/// fails before any trig, exactly as the inline walk did.
fn circle_offsets(radius: i32) -> Vec<[i32; 2]> {
    let increment = 6.0f32 / radius as f32;
    let mut angle = 0.0f32;
    let mut offsets = Vec::new();
    while angle < (std::f64::consts::PI * 2.0) as f32 {
        offsets.push([
            (trig::cos(f64::from(angle)) * radius as f32) as i32,
            (trig::sin(f64::from(angle)) * radius as f32) as i32,
        ]);
        angle += increment;
    }
    offsets
}
/// Half-width of the large-dripstone disc at column offset `dx`
/// (`|dx| <= radius`, codec radius at most 60): the largest
/// `|dz|` with `dx * dx + dz * dz <= radius * radius`.
/// `place_blocks` used to walk the whole `(2 * radius + 1)^2`
/// square and `continue` past the corners outside the disc --
/// 3352 of 14641 iterations at radius 60, each computing the
/// squared distance only to discard it. Narrowing the `dz` range
/// per `dx` visits exactly the disc columns in the same dx/dz
/// order, so the per-column random draws and writes are
/// unchanged. The squared remainder is at most 3600, exactly
/// representable in f64, and its square root is either an exact
/// integer (perfect square) or far enough from one that
/// truncation is the exact floor.
fn disc_half_width(radius: i32, dx: i32) -> i32 {
    let remaining = radius * radius - dx * dx;
    if remaining <= 0 {
        return 0;
    }
    (remaining as f64).sqrt() as i32
}
impl LargeDripstoneFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:large_dripstone" {
            return Err(DecodeError::Field("large dripstone type"));
        }
        let registry = bindings.registry();
        let dripstone = registry
            .default_state("minecraft:dripstone_block")
            .ok_or(DecodeError::Field("dripstone block"))?;
        let pointed = registry
            .default_state("minecraft:pointed_dripstone")
            .ok_or(DecodeError::Field("pointed dripstone"))?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        Ok(Self {
            speleothem: Speleothem::new(
                bindings,
                dripstone,
                pointed,
                decoder.block_set(required(&object, "replaceable_blocks")?)?,
            )?,
            search_range: optional(&object, "floor_to_ceiling_search_range")
                .map(|raw| int_range(raw, "floor_to_ceiling_search_range", 1, 512))
                .transpose()?
                .unwrap_or(30),
            // Harmonised bound: vanilla codec is 1..=60; the
            // copied 1..=16 rejected vanilla radius 3..=19.
            column_radius: decoder.int_provider(required(&object, "column_radius")?, 1, 60)?,
            height_scale: float_provider(required(&object, "height_scale")?, 0.0, 20.0)?,
            max_radius_ratio: float_range(
                required(&object, "max_column_radius_to_cave_height_ratio")?,
                "max_column_radius_to_cave_height_ratio",
                0.1,
                1.0,
            )?,
            stalactite_bluntness: float_provider(
                required(&object, "stalactite_bluntness")?,
                0.1,
                10.0,
            )?,
            stalagmite_bluntness: float_provider(
                required(&object, "stalagmite_bluntness")?,
                0.1,
                10.0,
            )?,
            wind_speed: float_provider(required(&object, "wind_speed")?, 0.0, 2.0)?,
            min_radius_for_wind: int_range(
                required(&object, "min_radius_for_wind")?,
                "min_radius_for_wind",
                0,
                100,
            )?,
            min_bluntness_for_wind: float_range(
                required(&object, "min_bluntness_for_wind")?,
                "min_bluntness_for_wind",
                0.0,
                5.0,
            )?,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let s = &self.speleothem;
        if !s.empty_or_water(read(world, origin)?) {
            return Ok(false);
        }
        let Some(column) = s.scan(world, origin, self.search_range, |s, st| {
            s.is_base(st) || s.blocks.same_block(st, s.lava)
        })?
        else {
            return Ok(false);
        };
        let (Some(floor), Some(ceiling)) = (column.floor, column.ceiling) else {
            return Ok(false);
        };
        let height = ceiling - floor - 1;
        if height < 4 {
            return Ok(false);
        }
        let by_height = (height as f32 * self.max_radius_ratio) as i32;
        let [min_r, max_r] = self.column_radius.bounds();
        let max_radius = if by_height < min_r {
            min_r
        } else {
            by_height.min(max_r)
        };
        let radius = column_radius_roll(random, min_r, max_radius)?;
        let mut stalactite = LargeDripstone {
            root: [origin[0], ceiling - 1, origin[2]],
            up: false,
            radius,
            bluntness: f64::from(self.stalactite_bluntness.sample(random)),
            scale: f64::from(self.height_scale.sample(random)),
        };
        let mut stalagmite = LargeDripstone {
            root: [origin[0], floor + 1, origin[2]],
            up: true,
            radius,
            bluntness: f64::from(self.stalagmite_bluntness.sample(random)),
            scale: f64::from(self.height_scale.sample(random)),
        };
        let suitable = |d: &LargeDripstone| {
            d.radius >= self.min_radius_for_wind
                && d.bluntness >= f64::from(self.min_bluntness_for_wind)
        };
        let wind = if suitable(&stalactite) && suitable(&stalagmite) {
            let speed = self.wind_speed.sample(random);
            let direction = random.next_float() * (std::f32::consts::PI - 0.0) + 0.0;
            Wind {
                origin_y: origin[1],
                speed: Some([
                    f64::from(trig::cos(f64::from(direction)) * speed),
                    0.0,
                    f64::from(trig::sin(f64::from(direction)) * speed),
                ]),
                max_offset: 16 - radius,
            }
        } else {
            Wind {
                origin_y: 0,
                speed: None,
                max_offset: 0,
            }
        };
        let top = self.move_back(world, &mut stalactite, wind)?;
        let bottom = self.move_back(world, &mut stalagmite, wind)?;
        if top {
            self.place_blocks(world, random, &stalactite, wind)?;
        }
        if bottom {
            self.place_blocks(world, random, &stalagmite, wind)?;
        }
        Ok(true)
    }
    fn move_back<W: FeatureWorld>(
        &self,
        world: &mut W,
        d: &mut LargeDripstone,
        wind: Wind,
    ) -> TreeResult<bool, W::Error> {
        let s = &self.speleothem;
        while d.radius > 1 {
            let mut root = d.root;
            let tries = 10.min(d.height_at(0.0));
            // Built on the first stone centre at this radius and
            // reused by later tries; reset when the radius halves.
            let mut offsets: Option<Vec<[i32; 2]>> = None;
            for _ in 0..tries {
                let root_state = read(world, root)?;
                if s.blocks.same_block(root_state, s.lava) {
                    return Ok(false);
                }
                // With no wind shift for this try (no wind, a
                // non-positive offset limit, or a sub-block shift)
                // the circle centre is the root just read for the
                // lava test, and nothing writes between the two:
                // reuse that state instead of reading the same
                // block again. A shifted centre is a different
                // block and is still read fresh.
                let center = wind.offset(root);
                let center_state = if center == root {
                    root_state
                } else {
                    read(world, center)?
                };
                if self.circle_embedded(world, center, center_state, d.radius, &mut offsets)? {
                    d.root = root;
                    return Ok(true);
                }
                root[1] = root[1].wrapping_add(if d.up { -1 } else { 1 });
            }
            d.radius /= 2;
        }
        Ok(false)
    }
    fn circle_embedded<W: FeatureWorld>(
        &self,
        world: &mut W,
        center: [i32; 3],
        center_state: BlockStateId,
        radius: i32,
        offsets: &mut Option<Vec<[i32; 2]>>,
    ) -> TreeResult<bool, W::Error> {
        let s = &self.speleothem;
        if s.empty_water_or_lava(center_state) {
            return Ok(false);
        }
        // Same samples, same order, same early exit as the inline
        // angle walk; only the trig is shared across tries.
        let offsets = offsets.get_or_insert_with(|| circle_offsets(radius));
        for [dx, dz] in offsets.iter().copied() {
            if s.empty_water_or_lava(read(world, tb::offset(center, dx, 0, dz))?) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn place_blocks<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        d: &LargeDripstone,
        wind: Wind,
    ) -> TreeResult<(), W::Error> {
        let s = &self.speleothem;
        // `height_at` is a pure function of the column's distance
        // (two `pow`s and a `log`), and squared distances repeat
        // across the disc — at radius 19 only ~100 distinct values
        // serve ~1100 columns. Memoize by squared distance; the
        // per-column random factor below still draws in the same
        // dx/dz order, so output and RNG stream are unchanged.
        // Heights are never negative for a positive radius
        // (`speleothem_height` clamps at 0), so -1 is the empty slot.
        let radius_sq = d.radius * d.radius;
        let mut heights = vec![-1i32; (radius_sq + 1) as usize];
        for dx in -d.radius..=d.radius {
            // Only the disc columns at this dx, in the same order
            // the square walk reached them; the corners outside
            // the disc are never iterated (see `disc_half_width`).
            let dz_max = disc_half_width(d.radius, dx);
            for dz in -dz_max..=dz_max {
                let dist_sq = dx * dx + dz * dz;
                let mut height = match heights[dist_sq as usize] {
                    -1 => {
                        let height = d.height_at((dist_sq as f32).sqrt());
                        heights[dist_sq as usize] = height;
                        height
                    }
                    height => height,
                };
                if height <= 0 {
                    continue;
                }
                if f64::from(random.next_float()) < 0.2 {
                    let factor = random.next_float() * (1.0f32 - 0.8f32) + 0.8f32;
                    height = (height as f32 * factor) as i32;
                }
                let mut pos = tb::offset(d.root, dx, 0, dz);
                let mut out_of_stone = false;
                let max_y = if d.up {
                    world
                        .height(HeightmapType::WorldSurfaceWg, pos[0], pos[2])
                        .map_err(query)?
                } else {
                    i32::MAX
                };
                let mut i = 0;
                while i < height && pos[1] < max_y {
                    let adjusted = wind.offset(pos);
                    let state = read(world, adjusted)?;
                    if s.empty_water_or_lava(state) {
                        out_of_stone = true;
                        write(world, adjusted, s.base, 2)?;
                    } else if out_of_stone && s.blocks.has(state, tb::BASE_STONE_OVERWORLD) {
                        break;
                    }
                    pos[1] = pos[1].wrapping_add(if d.up { 1 } else { -1 });
                    i += 1;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thickness_sequence(height: i32, merged: bool) -> Vec<&'static str> {
        (0..height)
            .map(|index| thickness_at(height, merged, index).unwrap())
            .collect()
    }

    #[test]
    fn thickness_sequence_root_to_tip() {
        assert_eq!(thickness_sequence(0, false), Vec::<&str>::new());
        assert_eq!(thickness_sequence(-2, true), Vec::<&str>::new());
        assert_eq!(thickness_sequence(1, false), ["tip"]);
        assert_eq!(thickness_sequence(1, true), ["tip_merge"]);
        assert_eq!(thickness_sequence(2, false), ["frustum", "tip"]);
        assert_eq!(thickness_sequence(3, true), ["base", "frustum", "tip_merge"]);
        assert_eq!(
            thickness_sequence(5, false),
            ["base", "middle", "middle", "frustum", "tip"]
        );
    }

    #[test]
    fn thickness_at_matches_allocating_sequence_for_all_small_heights() {
        // Regression for the allocation-free grow: the indexed order
        // must equal the old Vec-building order (base, middle*,
        // frustum, tip) for every height, merged or not, and reject
        // indices outside the grow instead of wrapping to a name.
        for height in -2..=16 {
            for merged in [false, true] {
                let mut expected = Vec::new();
                if height >= 3 {
                    expected.push("base");
                    expected.extend(std::iter::repeat_n("middle", (height - 3) as usize));
                }
                if height >= 2 {
                    expected.push("frustum");
                }
                if height >= 1 {
                    expected.push(if merged { "tip_merge" } else { "tip" });
                }
                assert_eq!(thickness_sequence(height, merged), expected, "h={height}");
                assert_eq!(thickness_at(height, merged, -1), None);
                assert_eq!(thickness_at(height, merged, height.max(0)), None);
            }
        }
    }

    #[test]
    fn grow_cache_resolves_each_thickness_variant_once() {
        use std::cell::Cell;
        // Regression: the grow cache keyed only on thickness, so
        // `waterlogged` (a registry property lookup) still ran for
        // every pointed block of the repeated "middle" run. Each
        // dry/wet variant must now resolve once per thickness --
        // and must never serve the dry state for a wet block (or
        // the previous thickness after a change) to save the lookup.
        fn grow_one(
            cache: &mut GrowCache,
            thickness: &'static str,
            water: bool,
            base_calls: &Cell<usize>,
            waterlog_calls: &Cell<usize>,
        ) -> Option<BlockStateId> {
            cache.base(thickness, || {
                base_calls.set(base_calls.get() + 1);
                match thickness {
                    "middle" => Some(BlockStateId(10)),
                    "frustum" => Some(BlockStateId(20)),
                    _ => None,
                }
            })?;
            cache.waterlogged(water, |base| {
                waterlog_calls.set(waterlog_calls.get() + 1);
                BlockStateId(base.0 + u32::from(water))
            })
        }
        let base_calls = Cell::new(0);
        let waterlog_calls = Cell::new(0);
        let mut cache = GrowCache::default();
        // Alternating across the waterline within one thickness:
        // one base resolve, one resolve per variant, exact states.
        for (water, expected) in [(false, 10), (false, 10), (true, 11), (false, 10), (true, 11)] {
            assert_eq!(
                grow_one(&mut cache, "middle", water, &base_calls, &waterlog_calls),
                Some(BlockStateId(expected)),
                "water={water}"
            );
        }
        assert_eq!((base_calls.get(), waterlog_calls.get()), (1, 2));
        // Thickness change evicts both variants.
        assert_eq!(
            grow_one(&mut cache, "frustum", false, &base_calls, &waterlog_calls),
            Some(BlockStateId(20))
        );
        assert_eq!(
            grow_one(&mut cache, "frustum", true, &base_calls, &waterlog_calls),
            Some(BlockStateId(21))
        );
        assert_eq!((base_calls.get(), waterlog_calls.get()), (2, 4));
        // Single-entry cache: returning to "middle" resolves again.
        assert_eq!(
            grow_one(&mut cache, "middle", false, &base_calls, &waterlog_calls),
            Some(BlockStateId(10))
        );
        assert_eq!((base_calls.get(), waterlog_calls.get()), (3, 5));
        // A failed resolve does not evict the cached thickness.
        assert_eq!(
            grow_one(&mut cache, "tip", false, &base_calls, &waterlog_calls),
            None
        );
        assert_eq!(
            grow_one(&mut cache, "middle", true, &base_calls, &waterlog_calls),
            Some(BlockStateId(11))
        );
        assert_eq!((base_calls.get(), waterlog_calls.get()), (4, 6));
        // No base resolved yet: no state, resolver untouched.
        let mut fresh = GrowCache::default();
        assert_eq!(fresh.waterlogged(true, |base| base), None);
    }

    #[test]
    fn clamped_lerp_both_widths_clamp() {
        assert_eq!(clamped_lerp(-0.5, 2.0, 6.0), 2.0);
        assert_eq!(clamped_lerp(1.5, 2.0, 6.0), 6.0);
        assert_eq!(clamped_lerp(0.25, 2.0, 6.0), 3.0);
        assert_eq!(clamped_lerp_f32(-0.5, 0.25, 1.0), 0.25);
        assert_eq!(clamped_lerp_f32(2.0, 0.25, 1.0), 1.0);
        assert_eq!(clamped_lerp_f32(0.5, 0.25, 1.0), 0.625);
    }

    #[test]
    fn column_height_needs_both_edges() {
        let column = |floor, ceiling| Column {
            floor,
            ceiling,
            floor_state: None,
            ceiling_state: None,
        };
        assert_eq!(column(Some(10), Some(20)).height(), Some(9));
        assert_eq!(column(None, Some(20)).height(), None);
        assert_eq!(column(Some(10), None).height(), None);
    }

    #[test]
    fn large_height_falls_with_distance() {
        let centre = speleothem_height(0.0, 8.0, 1.0, 0.5);
        let edge = speleothem_height(8.0, 8.0, 1.0, 0.5);
        assert!(centre > edge && edge >= 0.0, "{centre} {edge}");
    }

    #[test]
    fn wind_offset_clamps_and_no_speed_is_identity() {
        let still = Wind { origin_y: 64, speed: None, max_offset: 4 };
        assert_eq!(still.offset([1, 2, 3]), [1, 2, 3]);
        let gust = Wind { origin_y: 64, speed: Some([10.0, 0.0, -10.0]), max_offset: 4 };
        assert_eq!(gust.offset([0, 54, 0]), [4, 54, -4]);
        // Radius > 16 gives a negative 16 - radius limit: no offset,
        // never an inverted clamp.
        let wide = Wind { origin_y: 64, speed: Some([10.0, 0.0, -10.0]), max_offset: -44 };
        assert_eq!(wide.offset([0, 54, 0]), [0, 54, 0]);
    }

    #[test]
    fn circle_offsets_match_inline_angle_walk_for_all_radii() {
        // Regression: the embedded-circle samples were recomputed
        // (two trig lookups each) on every move-back try. They are
        // now built once per radius and reused, so the cached
        // sequence must equal the old inline angle walk exactly --
        // same samples, same order, same truncation -- for every
        // radius move_back can test (codec radius up to 60, halved
        // down to 2), or the embedded verdict and the world reads
        // that produce it would drift from Horizon.
        for radius in 2..=60 {
            let mut expected = Vec::new();
            let increment = 6.0f32 / radius as f32;
            let mut angle = 0.0f32;
            while angle < (std::f64::consts::PI * 2.0) as f32 {
                expected.push([
                    (trig::cos(f64::from(angle)) * radius as f32) as i32,
                    (trig::sin(f64::from(angle)) * radius as f32) as i32,
                ]);
                angle += increment;
            }
            assert_eq!(circle_offsets(radius), expected, "radius {radius}");
            assert!(!expected.is_empty(), "radius {radius}");
        }
        // The radius-2 samples the move-back test's stone rows are
        // built around.
        assert_eq!(circle_offsets(2), [[2, 0], [-1, 0], [1, 0]]);
    }

    #[test]
    fn overlap_split_bottom_range_includes_highest_top_plus_one() {
        use horizon_core::random::LegacyRandom;
        // Regression: the split drew the stalactite bottom from
        // `[lowest, highest_top]`, dropping Horizon's `+ 1`. The
        // stalagmite could then never keep its full rolled height
        // in an overlap, the contested block always went to the
        // stalactite, and the touching case consumed no draw at
        // all, desyncing the rest of the cluster.
        // Non-overlapping pair: unchanged, no draw.
        let mut rng = LegacyRandom::new(7);
        assert_eq!(
            resolve_overlap::<()>(&mut rng, 20, 10, 3, 3).ok(),
            Some((3, 3))
        );
        assert_eq!(rng.next_long(), LegacyRandom::new(7).next_long());
        // Touching pair (both rolled 5 in a 9-high column): bottom
        // is drawn from [15, 16], so both splits occur and exactly
        // one nextInt(2) is consumed.
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let split = resolve_overlap::<()>(&mut rng, 20, 10, 5, 5).ok().unwrap();
            assert!(split == (5, 4) || split == (4, 5), "seed {seed}: {split:?}");
            seen.insert(split);
            let mut expected = LegacyRandom::new(seed);
            expected.next_int_bound(2).unwrap();
            assert_eq!(rng.next_long(), expected.next_long(), "seed {seed}");
        }
        assert_eq!(seen.len(), 2, "both touching splits must occur");
        // Wide overlap: either side can keep its full rolled
        // height, the split fills the column exactly, and a
        // stalagmite reaching the ceiling erases the stalactite.
        let mut extremes = std::collections::BTreeSet::new();
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let (stalactite, stalagmite) =
                resolve_overlap::<()>(&mut rng, 20, 10, 8, 8).ok().unwrap();
            assert!((1..=8).contains(&stalactite), "seed {seed}: {stalactite}");
            assert!((1..=8).contains(&stalagmite), "seed {seed}: {stalagmite}");
            assert_eq!(stalactite + stalagmite, 9, "seed {seed}");
            extremes.insert((stalactite, stalagmite));
            let mut rng = LegacyRandom::new(seed);
            let (stalactite, stalagmite) =
                resolve_overlap::<()>(&mut rng, 20, 10, 2, 9).ok().unwrap();
            assert!((0..=2).contains(&stalactite), "seed {seed}: {stalactite}");
            assert!((7..=9).contains(&stalagmite), "seed {seed}: {stalagmite}");
            assert_eq!(stalactite + stalagmite, 9, "seed {seed}");
        }
        assert!(extremes.contains(&(8, 1)) && extremes.contains(&(1, 8)));
    }

    #[test]
    fn stalactite_height_cap_is_column_height_not_edge_distance() {
        // Regression: the cap was `cluster_height.min(ceiling -
        // floor)`, one more than the empty span between the
        // edges. A stalactite could roll height + 1 (its tip on
        // the floor block), with the height mean and clamp
        // computed from that inflated cap and the stalagmite
        // derived from the inflated roll, even though
        // `resolve_overlap` later trimmed the pair to the span.
        // Ceiling 20, floor 10: nine empty blocks, cap 9, not 10.
        assert_eq!(stalactite_height_cap(128, 20, Some(10)), 9);
        assert_eq!(stalactite_height_cap(10, 20, Some(10)), 9);
        assert_eq!(stalactite_height_cap(9, 20, Some(10)), 9);
        // A cluster height below the span still wins.
        assert_eq!(stalactite_height_cap(5, 20, Some(10)), 5);
        // No floor: the cluster height alone caps the roll.
        assert_eq!(stalactite_height_cap(128, 20, None), 128);
        // Edges two apart leave exactly one empty block.
        assert_eq!(stalactite_height_cap(128, 11, Some(9)), 1);
    }

    #[test]
    fn inclusive_rolls_draw_nothing_for_single_value() {
        use horizon_core::random::LegacyRandom;
        // Regression: both rolls used the bound form, which draws
        // nextInt(1) for a single-value range where Horizon's
        // Mth.nextInt draws nothing — desyncing every later roll.
        // diff == 0: stalagmite mirrors the stalactite, no draw.
        let mut rng = LegacyRandom::new(7);
        assert_eq!(
            stalagmite_from_stalactite::<()>(&mut rng, 4, 0).ok(),
            Some(4)
        );
        assert_eq!(rng.next_long(), LegacyRandom::new(7).next_long());
        // diff > 0: inclusive at both ends, clamped at 0, one draw.
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let height = stalagmite_from_stalactite::<()>(&mut rng, 1, 2).ok().unwrap();
            assert!((0..=3).contains(&height), "seed {seed}: {height}");
            seen.insert(height);
            let mut expected = LegacyRandom::new(seed);
            expected.next_int_bound(5).unwrap();
            assert_eq!(rng.next_long(), expected.next_long(), "seed {seed}");
        }
        assert_eq!(seen, [0, 1, 2, 3].into_iter().collect());
        // Radius squeezed to its minimum: exact, no draw.
        let mut rng = LegacyRandom::new(7);
        assert_eq!(column_radius_roll::<()>(&mut rng, 3, 3).ok(), Some(3));
        assert_eq!(rng.next_long(), LegacyRandom::new(7).next_long());
        // Radius range: both ends reachable, one draw.
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let radius = column_radius_roll::<()>(&mut rng, 3, 5).ok().unwrap();
            assert!((3..=5).contains(&radius), "seed {seed}: {radius}");
            seen.insert(radius);
            let mut expected = LegacyRandom::new(seed);
            expected.next_int_bound(3).unwrap();
            assert_eq!(rng.next_long(), expected.next_long(), "seed {seed}");
        }
        assert_eq!(seen, [3, 4, 5].into_iter().collect());
    }

    #[test]
    fn cluster_column_reuses_scanned_edge_states() {
        use crate::registry::BlockRegistry;
        use crate::worldgen::{
            anchor::WorldGenerationContext, state_provider::StateProviderBindings,
        };
        use horizon_core::random::LegacyRandom;
        use std::collections::{BTreeMap, HashMap};

        // Regression: the cluster column re-read the scanned
        // ceiling/floor edges from the world for the lava tests
        // (and the floor again for the pool check), although the
        // scan had just read both and nothing had written there.
        // Each edge must now be read exactly twice: once by the
        // scan, once by grow's base check after the layer writes.
        fn registry() -> &'static BlockRegistry {
            static REGISTRY: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();
            REGISTRY.get_or_init(|| {
                let names = [
                    "minecraft:air",
                    "minecraft:stone",
                    "minecraft:dirt",
                    "minecraft:bedrock",
                ];
                let rows: Vec<_> = names
                    .iter()
                    .map(|name| {
                        serde_json::json!([name, name.ends_with("air"), false, "", {"id": name, "properties": {}}])
                    })
                    .collect();
                let defaults: BTreeMap<_, _> =
                    names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
                let facts = serde_json::json!({"states": rows, "defaults": defaults});
                BlockRegistry::from_facts_json(facts.to_string().as_bytes()).unwrap()
            })
        }
        fn state(name: &str) -> BlockStateId {
            registry().default_state(name).unwrap()
        }
        #[derive(Default)]
        struct World {
            cells: HashMap<[i32; 3], BlockStateId>,
            reads: HashMap<[i32; 3], usize>,
            writes: Vec<[i32; 3]>,
        }
        impl FeatureWorld for World {
            type Error = String;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
                *self.reads.entry(position).or_insert(0) += 1;
                Ok(self
                    .cells
                    .get(&position)
                    .copied()
                    .unwrap_or_else(|| state("minecraft:air")))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, String> {
                self.cells.insert(position, state);
                self.writes.push(position);
                Ok(true)
            }
        }
        impl PlacementContext for World {
            fn generation(&self) -> WorldGenerationContext {
                WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _: HeightmapType,
                _: i32,
                _: i32,
            ) -> Result<i32, PlacementQueryError> {
                Ok(1000)
            }
        }

        let bindings =
            StateProviderBindings::new(registry(), BTreeSet::new(), &BTreeMap::new()).unwrap();
        let feature = SpeleothemClusterFeature {
            speleothem: Speleothem {
                base: state("minecraft:dirt"),
                pointed: state("minecraft:dirt"),
                replaceable: Arc::new([state("minecraft:stone")].into_iter().collect()),
                lava: state("minecraft:bedrock"),
                blocks: Arc::new(TreeBlocks::air_only(
                    registry(),
                    bindings.properties().unwrap(),
                )),
            },
            search_range: 10,
            height: IntProvider::Constant(3),
            radius: IntProvider::Constant(0),
            max_height_diff: 0,
            height_deviation: 1,
            layer_thickness: IntProvider::Constant(0),
            // Density below every roll: both heights are 0, so
            // grow only performs its base check. Wetness above
            // every roll: the pool check runs (and fails on the
            // air neighbours), exercising the cached floor state.
            density: FloatProvider::Constant(-1.0),
            wetness: FloatProvider::Constant(2.0),
            chance_at_max_distance: 1.0,
            max_distance_from_edge: 1,
            max_distance_from_center: 1,
        };
        let mut world = World::default();
        world.cells.insert([0, 15, 0], state("minecraft:stone"));
        world.cells.insert([0, 9, 0], state("minecraft:stone"));
        let mut rng = LegacyRandom::new(42);
        assert!(feature.place(&mut world, &mut rng, [0, 10, 0]).unwrap());
        assert!(world.writes.is_empty());
        assert_eq!(world.reads.get(&[0, 15, 0]), Some(&2), "ceiling reads");
        assert_eq!(world.reads.get(&[0, 9, 0]), Some(&2), "floor reads");
        // An invalidated cache (the pool-moved floor) reads the
        // world again; a cached lava edge still tests as lava
        // without a read.
        let s = &feature.speleothem;
        assert!(s
            .not_lava(&mut world, [0, 15, 0], Some(state("minecraft:stone")))
            .unwrap());
        assert_eq!(world.reads.get(&[0, 15, 0]), Some(&2));
        assert!(!s
            .not_lava(&mut world, [0, 15, 0], Some(state("minecraft:bedrock")))
            .unwrap());
        assert_eq!(world.reads.get(&[0, 15, 0]), Some(&2));
        assert!(s.not_lava(&mut world, [0, 15, 0], None).unwrap());
        assert_eq!(world.reads.get(&[0, 15, 0]), Some(&3));

        // Regression: the pool roll was drawn unconditionally,
        // although Horizon draws it only when a floor is present.
        // In this ceiling-only column the exact draw sequence is
        // stalactite chance (double), density check inside the
        // stalactite height (float; density -1 forces height 0),
        // stalagmite chance (double), merge (boolean) -- no pool
        // float before them, and constant providers draw nothing.
        let mut ceiling_only = World::default();
        ceiling_only
            .cells
            .insert([0, 15, 0], state("minecraft:stone"));
        let mut rng = LegacyRandom::new(42);
        assert!(feature
            .place(&mut ceiling_only, &mut rng, [0, 10, 0])
            .unwrap());
        assert!(ceiling_only.writes.is_empty());
        let mut expected = LegacyRandom::new(42);
        let _ = expected.next_double();
        let _ = expected.next_float();
        let _ = expected.next_double();
        let _ = expected.next_boolean();
        assert_eq!(rng.next_long(), expected.next_long());
    }

    #[test]
    fn move_back_reuses_root_state_when_wind_does_not_shift_centre() {
        use crate::registry::BlockRegistry;
        use crate::worldgen::state_provider::StateProviderBindings;
        use std::collections::{BTreeMap, HashMap};

        // Regression: every move-back try read the root for the
        // lava test and then read the circle centre again, even
        // when the wind offset left the centre on the root (the
        // common no-wind case), with no write in between. The
        // root/centre must now be read once per try, while a
        // wind-shifted centre is still read fresh -- reusing the
        // root state there would test the wrong block.
        fn registry() -> &'static BlockRegistry {
            static REGISTRY: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();
            REGISTRY.get_or_init(|| {
                let names = ["minecraft:air", "minecraft:stone", "minecraft:dirt"];
                let rows: Vec<_> = names
                    .iter()
                    .map(|name| {
                        serde_json::json!([name, name.ends_with("air"), false, "", {"id": name, "properties": {}}])
                    })
                    .collect();
                let defaults: BTreeMap<_, _> =
                    names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
                let facts = serde_json::json!({"states": rows, "defaults": defaults});
                BlockRegistry::from_facts_json(facts.to_string().as_bytes()).unwrap()
            })
        }
        fn state(name: &str) -> BlockStateId {
            registry().default_state(name).unwrap()
        }
        #[derive(Default)]
        struct World {
            cells: HashMap<[i32; 3], BlockStateId>,
            reads: HashMap<[i32; 3], usize>,
        }
        impl FeatureWorld for World {
            type Error = String;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
                *self.reads.entry(position).or_insert(0) += 1;
                Ok(self
                    .cells
                    .get(&position)
                    .copied()
                    .unwrap_or_else(|| state("minecraft:air")))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, String> {
                self.cells.insert(position, state);
                Ok(true)
            }
        }
        fn world() -> World {
            // Stone row at y=9: the radius-2 circle points around
            // [0, 9, 0] are [2, 9, 0], [-1, 9, 0] and [1, 9, 0].
            let mut world = World::default();
            for x in -1..=2 {
                world.cells.insert([x, 9, 0], state("minecraft:stone"));
            }
            world
        }

        let bindings =
            StateProviderBindings::new(registry(), BTreeSet::new(), &BTreeMap::new()).unwrap();
        let feature = LargeDripstoneFeature {
            speleothem: Speleothem {
                base: state("minecraft:stone"),
                pointed: state("minecraft:stone"),
                replaceable: Arc::new(BTreeSet::new()),
                lava: state("minecraft:dirt"),
                blocks: Arc::new(TreeBlocks::air_only(
                    registry(),
                    bindings.properties().unwrap(),
                )),
            },
            search_range: 30,
            column_radius: IntProvider::Constant(2),
            height_scale: FloatProvider::Constant(1.0),
            max_radius_ratio: 0.5,
            stalactite_bluntness: FloatProvider::Constant(0.5),
            stalagmite_bluntness: FloatProvider::Constant(0.5),
            wind_speed: FloatProvider::Constant(0.0),
            min_radius_for_wind: 0,
            min_bluntness_for_wind: 0.0,
        };
        let dripstone = || LargeDripstone {
            root: [0, 10, 0],
            up: true,
            radius: 2,
            bluntness: 0.5,
            scale: 1.0,
        };

        // No wind: try 1 centre is the air root, try 2 centre is
        // the stone below it and the circle is embedded. Each
        // root/centre is read exactly once (twice before the fix).
        let mut still_world = world();
        let mut still = dripstone();
        let still_wind = Wind {
            origin_y: 0,
            speed: None,
            max_offset: 0,
        };
        assert!(feature
            .move_back(&mut still_world, &mut still, still_wind)
            .unwrap());
        assert_eq!(still.root, [0, 9, 0]);
        assert_eq!(still.radius, 2);
        for pos in [[0, 10, 0], [0, 9, 0], [2, 9, 0], [-1, 9, 0], [1, 9, 0]] {
            assert_eq!(still_world.reads.get(&pos), Some(&1), "reads at {pos:?}");
        }

        // Wind shifts the centre one block east per step down:
        // the shifted centres are read fresh, the circle around
        // [1, 9, 0] fails on air at [3, 9, 0], no try embeds,
        // and the radius halves to 1 with the root unmoved.
        let mut gust_world = world();
        let mut gust = dripstone();
        let gust_wind = Wind {
            origin_y: 10,
            speed: Some([1.0, 0.0, 0.0]),
            max_offset: 4,
        };
        assert!(!feature
            .move_back(&mut gust_world, &mut gust, gust_wind)
            .unwrap());
        assert_eq!(gust.root, [0, 10, 0]);
        assert_eq!(gust.radius, 1);
        for pos in [[0, 10, 0], [0, 9, 0], [1, 9, 0], [3, 9, 0], [0, 8, 0], [2, 8, 0]] {
            assert_eq!(gust_world.reads.get(&pos), Some(&1), "reads at {pos:?}");
        }

        // Two stone centres at one radius: the first circle fails
        // on its first sample ([2, 9, 0] is air), the second --
        // reusing the offsets built for the first -- embeds. The
        // verdict, root and read set are exactly the uncached
        // walk's; a stale or reordered cache would read different
        // blocks or miss the embedding.
        let mut reuse_world = world();
        reuse_world.cells.remove(&[2, 9, 0]);
        for x in -1..=2 {
            reuse_world.cells.insert([x, 8, 0], state("minecraft:stone"));
        }
        let mut reuse = dripstone();
        assert!(feature
            .move_back(&mut reuse_world, &mut reuse, still_wind)
            .unwrap());
        assert_eq!(reuse.root, [0, 8, 0]);
        assert_eq!(reuse.radius, 2);
        for pos in [
            [0, 10, 0],
            [0, 9, 0],
            [2, 9, 0],
            [0, 8, 0],
            [2, 8, 0],
            [-1, 8, 0],
            [1, 8, 0],
        ] {
            assert_eq!(reuse_world.reads.get(&pos), Some(&1), "reads at {pos:?}");
        }
        // The failed first circle stopped at its first sample.
        assert_eq!(reuse_world.reads.get(&[-1, 9, 0]), None);
        assert_eq!(reuse_world.reads.get(&[1, 9, 0]), None);
    }

    #[test]
    fn disc_half_width_visits_exactly_the_disc_columns() {
        // Regression: `place_blocks` walked the whole
        // `(2 * radius + 1)^2` square and discarded the corners
        // outside the disc with a `continue`. The narrowed `dz`
        // range must visit exactly the columns the square walk
        // kept -- same set, same dx/dz order, so the random
        // factor draws and writes that follow are unchanged --
        // for every radius the codec allows. An off-by-one in
        // the square-root floor would drop or add a rim column.
        for radius in 0..=60 {
            let mut visited = Vec::new();
            for dx in -radius..=radius {
                let dz_max = disc_half_width(radius, dx);
                assert!(
                    (0..=radius).contains(&dz_max),
                    "radius {radius} dx {dx}: {dz_max}"
                );
                for dz in -dz_max..=dz_max {
                    visited.push((dx, dz));
                }
            }
            let expected: Vec<_> = (-radius..=radius)
                .flat_map(|dx| (-radius..=radius).map(move |dz| (dx, dz)))
                .filter(|(dx, dz)| dx * dx + dz * dz <= radius * radius)
                .collect();
            assert_eq!(visited, expected, "radius {radius}");
        }
        // Perfect-square remainders land exactly on the rim.
        assert_eq!(disc_half_width(60, 0), 60);
        assert_eq!(disc_half_width(60, 60), 0);
        assert_eq!(disc_half_width(60, -60), 0);
        assert_eq!(disc_half_width(5, 3), 4);
        assert_eq!(disc_half_width(5, 4), 3);
        assert_eq!(disc_half_width(5, -3), 4);
    }

    #[test]
    fn place_blocks_height_cache_matches_uncached_columns() {
        use crate::registry::BlockRegistry;
        use crate::worldgen::{
            anchor::WorldGenerationContext, state_provider::StateProviderBindings,
        };
        use horizon_core::random::LegacyRandom;
        use std::collections::{BTreeMap, HashMap};

        fn registry() -> &'static BlockRegistry {
            static REGISTRY: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();
            REGISTRY.get_or_init(|| {
                let names = ["minecraft:air", "minecraft:stone", "minecraft:dirt"];
                let rows: Vec<_> = names
                    .iter()
                    .map(|name| {
                        serde_json::json!([name, name.ends_with("air"), false, "", {"id": name, "properties": {}}])
                    })
                    .collect();
                let defaults: BTreeMap<_, _> =
                    names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
                let facts = serde_json::json!({"states": rows, "defaults": defaults});
                BlockRegistry::from_facts_json(facts.to_string().as_bytes()).unwrap()
            })
        }
        fn state(name: &str) -> BlockStateId {
            registry().default_state(name).unwrap()
        }
        #[derive(Default)]
        struct World {
            cells: HashMap<[i32; 3], BlockStateId>,
            writes: Vec<[i32; 3]>,
        }
        impl FeatureWorld for World {
            type Error = String;
            fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
                Ok(self
                    .cells
                    .get(&position)
                    .copied()
                    .unwrap_or_else(|| state("minecraft:air")))
            }
            fn set_block(
                &mut self,
                position: [i32; 3],
                state: BlockStateId,
                _flags: i32,
            ) -> Result<bool, String> {
                self.cells.insert(position, state);
                self.writes.push(position);
                Ok(true)
            }
        }
        impl PlacementContext for World {
            fn generation(&self) -> WorldGenerationContext {
                WorldGenerationContext::new(-64, 384, 63)
            }
            fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
                Ok(-64)
            }
            fn height(
                &mut self,
                _: HeightmapType,
                _: i32,
                _: i32,
            ) -> Result<i32, PlacementQueryError> {
                Ok(1000)
            }
        }

        let bindings =
            StateProviderBindings::new(registry(), BTreeSet::new(), &BTreeMap::new()).unwrap();
        let feature = LargeDripstoneFeature {
            speleothem: Speleothem {
                base: state("minecraft:stone"),
                pointed: state("minecraft:stone"),
                replaceable: Arc::new(BTreeSet::new()),
                lava: state("minecraft:dirt"),
                blocks: Arc::new(TreeBlocks::air_only(
                    registry(),
                    bindings.properties().unwrap(),
                )),
            },
            search_range: 30,
            column_radius: IntProvider::Constant(4),
            height_scale: FloatProvider::Constant(1.0),
            max_radius_ratio: 0.5,
            stalactite_bluntness: FloatProvider::Constant(0.5),
            stalagmite_bluntness: FloatProvider::Constant(0.5),
            wind_speed: FloatProvider::Constant(0.0),
            min_radius_for_wind: 0,
            min_bluntness_for_wind: 0.0,
        };
        let dripstone = LargeDripstone {
            root: [0, 10, 0],
            up: true,
            radius: 4,
            bluntness: 0.5,
            scale: 1.0,
        };
        let wind = Wind {
            origin_y: 0,
            speed: None,
            max_offset: 0,
        };
        let mut world = World::default();
        let mut rng = LegacyRandom::new(42);
        feature
            .place_blocks(&mut world, &mut rng, &dripstone, wind)
            .unwrap();

        // Expected writes from the uncached per-column height,
        // replaying the same random-factor draws in dx/dz order.
        // Squared distances repeat heavily at radius 4 (1, 2, 5, 8,
        // 9, 10, 13, 16, 17, 18, 20, 25), so a wrong cache key or
        // sentinel shows up as a wrong column height here.
        let mut expected = Vec::new();
        let mut replay = LegacyRandom::new(42);
        for dx in -4..=4 {
            for dz in -4..=4 {
                let current = ((dx * dx + dz * dz) as f32).sqrt();
                if current > 4.0 {
                    continue;
                }
                let mut height = dripstone.height_at(current);
                if height <= 0 {
                    continue;
                }
                if f64::from(replay.next_float()) < 0.2 {
                    let factor = replay.next_float() * (1.0f32 - 0.8f32) + 0.8f32;
                    height = (height as f32 * factor) as i32;
                }
                for i in 0..height {
                    expected.push([dx, 10 + i, dz]);
                }
            }
        }
        assert!(!expected.is_empty());
        assert_eq!(world.writes, expected);
        assert_eq!(rng.next_long(), replay.next_long());
    }
}
