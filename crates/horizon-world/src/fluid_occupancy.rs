//! `LevelReader.containsAnyLiquid` (Horizon copy, Bedrock-harmonized):
//! section-ordered liquid occupancy over resident registered block states.
//! The predicate is vanilla's `!state.getFluidState().isEmpty()`, so
//! waterlogged blocks, kelp/seagrass and bubble columns count, exactly as
//! [`FluidState::from_block`] resolves them for Bedrock state names
//! (`flowing_water`/`liquid_depth` included). The entries share the scan:
//! `contains_any_liquid` over resident [`BlockSection`]s, and
//! `contains_any_liquid_cells` over a per-cell reader for production
//! worlds that store sparse cells instead of sections (the Bedrock server
//! world), so neither materializes the other's storage. That world stores
//! Bedrock names plus state properties, not registry ids, so its entry is
//! [`bedrock_contains_any_liquid_cells`], which resolves the same
//! `getFluidState` predicate through [`FluidState::from_block`] per cell.
//! The only production caller today is the Bedrock entry:
//! `src/player.rs` physics answers `Entity.isFree`'s liquid probe (see
//! `free_space::offset_is_free`: no collision and no liquid in the offset
//! box, gating `jumpOutOfFluid`) through
//! [`bedrock_contains_any_liquid_cells`], so that result reaches the
//! player's climb velocity. The section entry (`contains_any_liquid`,
//! with `FluidPresence`/`FluidOccupancyWorld`) and the registry-id
//! cell entry (`contains_any_liquid_cells`) have no production caller
//! yet -- the live Bedrock world holds no resident registry sections to
//! feed them -- so they are crate-internal (`pub(crate)`, `dead_code`
//! allowed until a registry world wires them) and exercised by this
//! module's tests; `registry_collision_scan` forwards
//! `FluidOccupancyWorld` for its wrapped world. One local duplicate
//! scan remains outside this module, in the teleport host in
//! `src/server.rs` (integrator-owned shared caller file): it answers its
//! own `contains_liquid` probe with a name/waterlogged scan instead of
//! this module's Bedrock entry, so this module is not yet the single
//! owner of every liquid-occupancy answer.
use crate::{
    chunk::{BlockSection, BlockState},
    compression::invalid,
    fluid::FluidState,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::{geometry::Aabb, position::BlockPos};
use std::{fmt, io};

// No production caller yet (see module header): crate-internal until a
// registry world wires the section/registry-cell entries.
#[allow(dead_code)]
pub(crate) struct FluidPresence<'r> {
    registry: &'r BlockRegistry,
    present: Vec<bool>,
}
impl<'r> FluidPresence<'r> {
    #[allow(dead_code)]
    pub(crate) fn new(registry: &'r BlockRegistry) -> io::Result<Self> {
        let present = (0..registry.len())
            .map(|i| {
                // No unwrap: a registry whose len/state views disagree is
                // corrupt data, reported like any other bad state.
                let id = u32::try_from(i)
                    .map_err(|_| invalid("fluid presence registry too large"))?;
                let state = registry
                    .state(BlockStateId(id))
                    .ok_or_else(|| invalid("fluid presence state outside registry"))?;
                FluidState::from_block(state).map(|f| f != FluidState::EMPTY)
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self { registry, present })
    }
    #[allow(dead_code)]
    pub(crate) fn has_fluid(&self, state: BlockStateId) -> io::Result<bool> {
        self.present
            .get(state.0 as usize)
            .copied()
            .ok_or_else(|| invalid("fluid presence state outside registry"))
    }
}
pub(crate) trait FluidOccupancyWorld {
    type Error;
    type Chunk: Copy;
    fn minimum_section_y(&mut self) -> Result<i32, Self::Error>;
    fn maximum_section_y(&mut self) -> Result<i32, Self::Error>;
    /// Native getChunk, including calls when the requested Y interval is empty.
    fn chunk(&mut self, x: i32, z: i32) -> Result<Self::Chunk, Self::Error>;
    fn section(&mut self, chunk: Self::Chunk, y: i32) -> Result<&BlockSection<'_>, Self::Error>;
    fn minimum_y(&mut self) -> Result<i32, Self::Error>;
    fn maximum_y(&mut self) -> Result<i32, Self::Error>;
}
#[derive(Debug)]
pub enum FluidOccupancyError<E> {
    World(E),
    Data(io::Error),
    NonFiniteBounds,
    BudgetExceeded,
}
impl<E: fmt::Display> fmt::Display for FluidOccupancyError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Data(e) => e.fmt(f),
            Self::NonFiniteBounds => f.write_str("nonfinite fluid query bounds"),
            Self::BudgetExceeded => f.write_str("fluid query budget exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FluidOccupancyError<E> {}
fn spend<E>(budget: &mut usize) -> Result<(), FluidOccupancyError<E>> {
    if *budget == 0 {
        return Err(FluidOccupancyError::BudgetExceeded);
    }
    *budget -= 1;
    Ok(())
}
/// Inclusive floored AABB endpoints (`BlockPos.containing` on both corners,
/// then min/max per axis), as in `LevelReader.findBlocksIn`. The `as i32`
/// cast saturates like Java's `(int)` cast on huge finite bounds; the budget
/// then bounds the scan instead of the range doing so.
fn floored_bounds<E>(bounds: Aabb) -> Result<(BlockPos, BlockPos), FluidOccupancyError<E>> {
    let a = bounds.min_position();
    let b = bounds.max_position();
    if [a.x, a.y, a.z, b.x, b.y, b.z]
        .iter()
        .any(|v| !v.is_finite())
    {
        return Err(FluidOccupancyError::NonFiniteBounds);
    }
    let a = BlockPos::new(a.x.floor() as i32, a.y.floor() as i32, a.z.floor() as i32);
    let b = BlockPos::new(b.x.floor() as i32, b.y.floor() as i32, b.z.floor() as i32);
    Ok((
        BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
        BlockPos::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
    ))
}
/// Inclusive floored AABB endpoints, as in LevelReader.findBlocksIn. Budget
/// counts chunk requests, section requests and inspected cells. Exhaustion is an
/// explicit error, never an empty-world result. Dry palettes avoid cell scans.
#[allow(dead_code)]
pub(crate) fn contains_any_liquid<W: FluidOccupancyWorld>(
    world: &mut W,
    registry: &FluidPresence<'_>,
    bounds: Aabb,
    mut budget: usize,
) -> Result<bool, FluidOccupancyError<W::Error>> {
    use FluidOccupancyError::{Data, World};
    let (low, high) = floored_bounds(bounds)?;
    // Height guards bound the scan itself, as in the cell entries:
    // native `getBlockState` outside build height reads air even when
    // the edge section (which may extend past a non-section-aligned
    // height) still stores liquid there, so that liquid must not count.
    let minimum_section_y = world.minimum_section_y().map_err(World)?;
    let maximum_section_y = world.maximum_section_y().map_err(World)?;
    let low_y = low.y.max(world.minimum_y().map_err(World)?);
    let high_y = high.y.min(world.maximum_y().map_err(World)?);
    // An empty guarded interval still requests chunks (see the trait),
    // but no sections: 1..=0 is empty.
    let (min_y, max_y) = if low_y > high_y {
        (1, 0)
    } else {
        (
            minimum_section_y.max(low_y >> 4),
            maximum_section_y.min(high_y >> 4),
        )
    };
    for x in (low.x >> 4)..=(high.x >> 4) {
        for z in (low.z >> 4)..=(high.z >> 4) {
            spend(&mut budget)?;
            let chunk = world.chunk(x, z).map_err(World)?;
            for y in min_y..=max_y {
                spend(&mut budget)?;
                let section = world.section(chunk, y).map_err(World)?;
                if !std::ptr::eq(section.registry(), registry.registry) {
                    return Err(Data(invalid("fluid query section registry mismatch")));
                }
                // A palette id outside the presence table is corrupt data,
                // never a dry section: record it and fail after the scan of
                // the palette instead of panicking on the index.
                let mut unknown = false;
                let wet = section.any_state(|id| match registry.present.get(id.0 as usize) {
                    Some(&present) => present,
                    None => {
                        unknown = true;
                        false
                    }
                });
                if unknown {
                    return Err(Data(invalid("fluid query state outside registry")));
                }
                if !wet {
                    continue;
                }
                let origin = BlockPos::new(x.wrapping_shl(4), y.wrapping_shl(4), z.wrapping_shl(4));
                let min = BlockPos::new(
                    origin.x.max(low.x) & 15,
                    origin.y.max(low_y) & 15,
                    origin.z.max(low.z) & 15,
                );
                let max = BlockPos::new(
                    origin.x.wrapping_add(15).min(high.x) & 15,
                    origin.y.wrapping_add(15).min(high_y) & 15,
                    origin.z.wrapping_add(15).min(high.z) & 15,
                );
                for sy in min.y..=max.y {
                    for sz in min.z..=max.z {
                        for sx in min.x..=max.x {
                            spend(&mut budget)?;
                            let id = section
                                .get((sy * 256 + sz * 16 + sx) as usize)
                                .map_err(Data)?;
                            if registry.has_fluid(id).map_err(Data)? {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

/// [`contains_any_liquid`] for a production world that reads single cells
/// (sparse Bedrock storage) instead of resident sections: same floored
/// inclusive bounds, same section order (chunk x, chunk z, section y, then
/// y/z/x inside the section), same liquid predicate. `minimum_y`/
/// `maximum_y` are the level height guards; cells outside them read as air
/// and the liquid predicate rejects air, so they are never requested.
/// Budget counts inspected cells only (there are no chunk/section
/// requests); exhaustion is an explicit error, never a dry result. A cell
/// state outside the presence registry is a data error, never dry.
#[allow(dead_code)]
pub(crate) fn contains_any_liquid_cells<E>(
    registry: &FluidPresence<'_>,
    bounds: Aabb,
    budget: usize,
    minimum_y: i32,
    maximum_y: i32,
    mut cell: impl FnMut(BlockPos) -> Result<BlockStateId, E>,
) -> Result<bool, FluidOccupancyError<E>> {
    scan_cells(bounds, budget, minimum_y, maximum_y, |pos| {
        let id = cell(pos).map_err(FluidOccupancyError::World)?;
        registry
            .has_fluid(id)
            .map_err(FluidOccupancyError::Data)
    })
}

/// `contains_any_liquid_cells` for the sparse Bedrock world, whose cells
/// are a block name plus state properties rather than a registry id: the
/// predicate is still vanilla's `!state.getFluidState().isEmpty()`,
/// resolved by [`FluidState::from_block`] (Bedrock `flowing_water`/
/// `liquid_depth`, kelp/seagrass/bubble column and `waterlogged` included).
/// Bedrock storage also embeds state in the name (`kelp[age=25]`,
/// `oak_slab[waterlogged=true]`); embedded pairs fill in only properties
/// the caller did not supply explicitly, so decoded state stays
/// authoritative. An undecodable liquid property is a data error, never
/// a dry cell. Same bounds, order, height guards and budget as
/// `contains_any_liquid_cells`.
pub fn bedrock_contains_any_liquid_cells<E>(
    bounds: Aabb,
    budget: usize,
    minimum_y: i32,
    maximum_y: i32,
    mut cell: impl FnMut(BlockPos) -> Result<BlockState, E>,
) -> Result<bool, FluidOccupancyError<E>> {
    scan_cells(bounds, budget, minimum_y, maximum_y, |pos| {
        let mut state = cell(pos).map_err(FluidOccupancyError::World)?;
        if let Some(open) = state.name.find('[') {
            let embedded = state.name.split_off(open);
            // A malformed embedded state (`kelp[age=25`, trailing junk
            // after `]`) is undecodable data, never a dry cell. The base
            // name must still be a name: `[waterlogged=true]` has no
            // block to be waterlogged, and `kelp [age=25]` would
            // otherwise read dry under a name no registry holds.
            if state.name.is_empty()
                || state
                    .name
                    .chars()
                    .any(|c| c.is_whitespace() || c == ']')
            {
                return Err(FluidOccupancyError::Data(invalid(
                    "malformed embedded block state",
                )));
            }
            let Some(inner) = embedded
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .filter(|inner| !inner.contains(['[', ']']))
            else {
                return Err(FluidOccupancyError::Data(invalid(
                    "malformed embedded block state",
                )));
            };
            // Snapshot the explicit keys before inserting anything:
            // `from_block` ranks alias spellings (`waterlogged` over
            // `waterlogged_bit`, `level` over `liquid_depth`), so an
            // embedded alias must not override an explicit decoded
            // property spelled the other way. Checking the mutating
            // map instead would also suppress a later embedded alias
            // in favour of an earlier embedded one, changing the
            // embedded state's own precedence.
            let explicit_waterlogged = state.properties.contains_key("waterlogged")
                || state.properties.contains_key("waterlogged_bit");
            let explicit_level = state.properties.contains_key("level")
                || state.properties.contains_key("liquid_depth");
            let mut seen: Vec<&str> = Vec::new();
            for pair in inner.split(',') {
                // Every embedded pair must be a decodable `key=value`:
                // a bare key (`oak_slab[waterlogged]`), an empty state
                // (`kelp[]`) or a dangling comma is the same malformed
                // data as a missing `]`, never a silently dry cell.
                let Some((key, value)) = pair.split_once('=') else {
                    return Err(FluidOccupancyError::Data(invalid(
                        "malformed embedded block state",
                    )));
                };
                let (key, value) = (key.trim(), value.trim());
                if key.is_empty() || value.is_empty() {
                    return Err(FluidOccupancyError::Data(invalid(
                        "malformed embedded block state",
                    )));
                }
                // A repeated embedded key is ambiguous state, not
                // first-wins: `waterlogged=false,waterlogged=true`
                // must not silently pick one spelling of the cell.
                if seen.contains(&key) {
                    return Err(FluidOccupancyError::Data(invalid(
                        "malformed embedded block state",
                    )));
                }
                seen.push(key);
                let explicit_alias = match key {
                    "waterlogged" | "waterlogged_bit" => explicit_waterlogged,
                    "level" | "liquid_depth" => explicit_level,
                    _ => false,
                };
                if !explicit_alias && !state.properties.contains_key(key) {
                    state
                        .properties
                        .insert(key.to_string(), value.to_string());
                }
            }
        }
        // No `waterlogged_bit` harmonization copy here:
        // `FluidState::from_block` already reads the Bedrock bit
        // spelling itself (explicit `waterlogged` wins, an
        // undecodable bit is a data error), so cloning/inserting a
        // synthesized `waterlogged` property per cell would only
        // allocate on this per-cell physics path.
        FluidState::from_block(&state)
            .map(|fluid| fluid != FluidState::EMPTY)
            .map_err(FluidOccupancyError::Data)
    })
}

/// The one cell scan both cell entries share: floored inclusive bounds in
/// section order, height-guarded, budget-counted per inspected cell.
fn scan_cells<E>(
    bounds: Aabb,
    mut budget: usize,
    minimum_y: i32,
    maximum_y: i32,
    mut has_fluid: impl FnMut(BlockPos) -> Result<bool, FluidOccupancyError<E>>,
) -> Result<bool, FluidOccupancyError<E>> {
    let (low, high) = floored_bounds(bounds)?;
    let low_y = low.y.max(minimum_y);
    let high_y = high.y.min(maximum_y);
    if low_y > high_y {
        return Ok(false);
    }
    for x in (low.x >> 4)..=(high.x >> 4) {
        for z in (low.z >> 4)..=(high.z >> 4) {
            for section_y in (low_y >> 4)..=(high_y >> 4) {
                let origin = BlockPos::new(
                    x.wrapping_shl(4),
                    section_y.wrapping_shl(4),
                    z.wrapping_shl(4),
                );
                let min = BlockPos::new(
                    origin.x.max(low.x),
                    origin.y.max(low_y),
                    origin.z.max(low.z),
                );
                let max = BlockPos::new(
                    origin.x.wrapping_add(15).min(high.x),
                    origin.y.wrapping_add(15).min(high_y),
                    origin.z.wrapping_add(15).min(high.z),
                );
                for y in min.y..=max.y {
                    for z in min.z..=max.z {
                        for x in min.x..=max.x {
                            spend(&mut budget)?;
                            if has_fluid(BlockPos::new(x, y, z))? {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::{geometry::Vec3, nbt::Tag};
    use std::collections::HashMap;

    // air=0, stone=1, water=2, flowing_water=3 (Bedrock name, depth absent).
    fn registry() -> &'static BlockRegistry {
        let names = [
            "minecraft:air",
            "minecraft:stone",
            "minecraft:water",
            "minecraft:flowing_water",
        ];
        Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ))
    }
    fn box_at(x: f64, y: f64, z: f64) -> Aabb {
        Aabb::new(Vec3::new(x, y, z), Vec3::new(x + 0.6, y + 1.8, z + 0.6))
    }

    struct Sections<'r> {
        map: HashMap<(i32, i32, i32), BlockSection<'r>>,
        registry: &'r BlockRegistry,
        chunk_calls: usize,
        minimum_y: i32,
        maximum_y: i32,
    }
    impl<'r> FluidOccupancyWorld for Sections<'r> {
        type Error = io::Error;
        type Chunk = (i32, i32);
        fn minimum_section_y(&mut self) -> io::Result<i32> {
            Ok(-4)
        }
        fn maximum_section_y(&mut self) -> io::Result<i32> {
            Ok(19)
        }
        fn chunk(&mut self, x: i32, z: i32) -> io::Result<(i32, i32)> {
            self.chunk_calls += 1;
            Ok((x, z))
        }
        fn section(&mut self, chunk: (i32, i32), y: i32) -> io::Result<&BlockSection<'_>> {
            // Absent sections materialize as uniform air on first request.
            let registry = self.registry;
            Ok(self
                .map
                .entry((chunk.0, y, chunk.1))
                .or_insert_with(|| BlockSection::uniform(BlockStateId(0), registry).unwrap()))
        }
        fn minimum_y(&mut self) -> io::Result<i32> {
            Ok(self.minimum_y)
        }
        fn maximum_y(&mut self) -> io::Result<i32> {
            Ok(self.maximum_y)
        }
    }
    fn wet_section(registry: &'static BlockRegistry, local: (i32, i32, i32), state: u32) -> Sections<'static> {
        let mut section = BlockSection::uniform(BlockStateId(1), registry).unwrap();
        section
            .set((local.1 * 256 + local.2 * 16 + local.0) as usize, BlockStateId(state))
            .unwrap();
        Sections {
            map: HashMap::from([((0, 0, 0), section)]),
            registry,
            chunk_calls: 0,
            minimum_y: -64,
            maximum_y: 319,
        }
    }

    #[test]
    fn section_scan_finds_water_and_flowing_water_only_inside_the_box() {
        let registry = registry();
        let presence = FluidPresence::new(registry).unwrap();
        assert!(!presence.has_fluid(BlockStateId(1)).unwrap());
        assert!(presence.has_fluid(BlockStateId(2)).unwrap());
        assert!(presence.has_fluid(BlockStateId(3)).unwrap());
        assert!(presence.has_fluid(BlockStateId(99)).is_err());
        // Water at local (2,1,2); the entity box at (2.2,0.5,2.2) covers it.
        let mut world = wet_section(registry, (2, 1, 2), 2);
        assert!(contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 10_000).unwrap());
        // Same section, box moved off the water cell: dry, no false positive
        // from the wet palette alone.
        let mut world = wet_section(registry, (2, 1, 2), 2);
        assert!(!contains_any_liquid(&mut world, &presence, box_at(5.2, 0.5, 5.2), 10_000).unwrap());
        // Bedrock flowing_water counts as liquid too.
        let mut world = wet_section(registry, (2, 1, 2), 3);
        assert!(contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 10_000).unwrap());
    }

    #[test]
    fn section_scan_ignores_liquid_outside_the_height_guards() {
        let registry = registry();
        let presence = FluidPresence::new(registry).unwrap();
        // Water at world y=1, inside section 0. A non-section-aligned
        // height guard excluding y=1 must read it as air (as the cell
        // entries do), not count the stored liquid.
        let mut world = wet_section(registry, (2, 1, 2), 2);
        world.maximum_y = 0;
        assert!(!contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 10_000).unwrap());
        let mut world = wet_section(registry, (2, 1, 2), 2);
        world.minimum_y = 2;
        assert!(!contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 10_000).unwrap());
        // Guards that include y=1 still find it.
        let mut world = wet_section(registry, (2, 1, 2), 2);
        world.minimum_y = 1;
        world.maximum_y = 1;
        assert!(contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 10_000).unwrap());
    }

    #[test]
    fn budget_and_nonfinite_bounds_are_explicit_errors() {
        let registry = registry();
        let presence = FluidPresence::new(registry).unwrap();
        let mut world = wet_section(registry, (2, 1, 2), 2);
        assert!(matches!(
            contains_any_liquid(&mut world, &presence, box_at(2.2, 0.5, 2.2), 1),
            Err(FluidOccupancyError::BudgetExceeded)
        ));
        let mut world = wet_section(registry, (2, 1, 2), 2);
        assert!(matches!(
            contains_any_liquid(&mut world, &presence, box_at(f64::NAN, 0.5, 2.2), 10_000),
            Err(FluidOccupancyError::NonFiniteBounds)
        ));
    }

    #[test]
    fn cell_scan_matches_section_scan_across_negative_chunks_and_height_guards() {
        let registry = registry();
        let presence = FluidPresence::new(registry).unwrap();
        // Water at (-3, 64, -3); everything else stone, outside height air.
        let cell = |p: BlockPos| -> Result<BlockStateId, io::Error> {
            Ok(BlockStateId(if (p.x, p.y, p.z) == (-3, 64, -3) { 2 } else { 1 }))
        };
        assert!(contains_any_liquid_cells(&presence, box_at(-3.4, 63.5, -3.4), 10_000, -64, 319, cell).unwrap());
        assert!(!contains_any_liquid_cells(&presence, box_at(4.2, 63.5, 4.2), 10_000, -64, 319, cell).unwrap());
        // Height guard above the water: never requested, reads dry.
        assert!(!contains_any_liquid_cells(&presence, box_at(-3.4, 63.5, -3.4), 10_000, -64, 63, cell).unwrap());
        // Unknown state id is a data error, not dry.
        let bad = |_p: BlockPos| -> Result<BlockStateId, io::Error> { Ok(BlockStateId(99)) };
        assert!(matches!(
            contains_any_liquid_cells(&presence, box_at(0.2, 0.5, 0.2), 10_000, -64, 319, bad),
            Err(FluidOccupancyError::Data(_))
        ));
        // Budget exhaustion is explicit.
        assert!(matches!(
            contains_any_liquid_cells(&presence, box_at(0.2, 0.5, 0.2), 1, -64, 319, cell),
            Err(FluidOccupancyError::BudgetExceeded)
        ));
    }

    #[test]
    fn bedrock_cell_scan_reads_names_embedded_state_and_explicit_props() {
        let state = |name: &str, props: &[(&str, &str)]| BlockState {
            name: name.into(),
            properties: props
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        };
        let scan = |cell_state: BlockState| {
            bedrock_contains_any_liquid_cells(
                box_at(0.2, 0.5, 0.2),
                10_000,
                -64,
                319,
                |_p| -> Result<BlockState, io::Error> { Ok(cell_state.clone()) },
            )
        };
        // Embedded Bedrock state is state, not part of the name: kelp and a
        // waterlogged slab are liquid, a dry slab and stone are not.
        assert!(scan(state("minecraft:kelp[age=25]", &[])).unwrap());
        assert!(scan(state("minecraft:oak_slab[waterlogged=true]", &[])).unwrap());
        assert!(!scan(state("minecraft:oak_slab[waterlogged=false]", &[])).unwrap());
        assert!(!scan(state("minecraft:stone", &[])).unwrap());
        assert!(scan(state("minecraft:flowing_lava[liquid_depth=3]", &[])).unwrap());
        // Explicit decoded props beat the embedded spelling.
        assert!(!scan(state(
            "minecraft:oak_slab[waterlogged=true]",
            &[("waterlogged", "false")],
        ))
        .unwrap());
        assert!(scan(state(
            "minecraft:oak_slab",
            &[("waterlogged", "true")],
        ))
        .unwrap());
        // Explicit props stay authoritative across alias spellings:
        // `from_block` ranks `waterlogged` over `waterlogged_bit`
        // and `level` over `liquid_depth`, so an embedded alias must
        // not override the explicit spelling in either direction,
        // nor fail the cell with an out-of-range embedded depth the
        // explicit depth already superseded.
        assert!(!scan(state(
            "minecraft:oak_slab[waterlogged=true]",
            &[("waterlogged_bit", "0")],
        ))
        .unwrap());
        assert!(scan(state(
            "minecraft:oak_slab[waterlogged=false]",
            &[("waterlogged_bit", "1")],
        ))
        .unwrap());
        assert!(scan(state(
            "minecraft:flowing_water[level=99]",
            &[("liquid_depth", "3")],
        ))
        .unwrap());
        // With no explicit props, both embedded aliases still reach
        // `from_block` and keep its own precedence.
        assert!(!scan(state(
            "minecraft:oak_slab[waterlogged_bit=1,waterlogged=false]",
            &[],
        ))
        .unwrap());
        // Bedrock's `waterlogged_bit` spelling, both truthy forms.
        assert!(scan(state(
            "minecraft:oak_slab",
            &[("waterlogged_bit", "1")],
        ))
        .unwrap());
        assert!(!scan(state(
            "minecraft:oak_slab",
            &[("waterlogged_bit", "0")],
        ))
        .unwrap());
        // An undecodable bit / malformed embedded state is a data
        // error, never a silently dry cell.
        assert!(matches!(
            scan(state("minecraft:oak_slab", &[("waterlogged_bit", "banana")])),
            Err(FluidOccupancyError::Data(_))
        ));
        // The bit spelling reaches `from_block` uncopied, in every
        // form it accepts: embedded, case-insensitive, padded; an
        // explicit `waterlogged` still wins over the bit, and an
        // undecodable embedded bit is still a data error.
        assert!(scan(state("minecraft:oak_slab[waterlogged_bit=1]", &[])).unwrap());
        assert!(scan(state(
            "minecraft:oak_slab",
            &[("waterlogged_bit", " TRUE ")],
        ))
        .unwrap());
        assert!(!scan(state(
            "minecraft:oak_slab",
            &[("waterlogged", "false"), ("waterlogged_bit", "1")],
        ))
        .unwrap());
        assert!(scan(state(
            "minecraft:oak_slab",
            &[("waterlogged", "true"), ("waterlogged_bit", "0")],
        ))
        .unwrap());
        assert!(matches!(
            scan(state("minecraft:oak_slab[waterlogged_bit=banana]", &[])),
            Err(FluidOccupancyError::Data(_))
        ));
        assert!(matches!(
            scan(state("minecraft:oak_slab[waterlogged=false", &[])),
            Err(FluidOccupancyError::Data(_))
        ));
        // A bare key, an empty state and a dangling comma are malformed
        // embedded state too, not a dry slab / wet kelp.
        for name in [
            "minecraft:oak_slab[waterlogged]",
            "minecraft:kelp[]",
            "minecraft:kelp[age=25,]",
            "minecraft:oak_slab[=true]",
            "minecraft:oak_slab[waterlogged=]",
            // No base name, a spaced base name, nested brackets and a
            // repeated key are malformed too: the first would count as
            // waterlogged liquid, the second read silently dry, and
            // the last silently keep the first value.
            "[waterlogged=true]",
            "minecraft:kelp [age=25]",
            "minecraft:kelp[age=25]]",
            "minecraft:kelp[[age=25]",
            "minecraft:oak_slab[waterlogged=false,waterlogged=true]",
        ] {
            assert!(
                matches!(scan(state(name, &[])), Err(FluidOccupancyError::Data(_))),
                "{name}"
            );
        }
        // An undecodable liquid depth is a data error, never dry.
        assert!(matches!(
            scan(state("minecraft:flowing_water[liquid_depth=99]", &[])),
            Err(FluidOccupancyError::Data(_))
        ));
    }
}
