//! BlockGetter clipping: ordered block/fluid queries and interaction-shape override.
//!
//! Horizon copy (`BlockGetter.clip` / `traverseBlocks` ordering, solid vs
//! liquid nearest-hit, interaction-shape override, fall-reset shapes).
//! Bedrock harmonization is the plain boundary at the bottom of this file:
//! the live Bedrock server answers only full-cube solidity by cell, so
//! `bedrock_line_of_sight` runs that verdict through the copied
//! `clip_world` traversal instead of a second local DDA. Endpoint cells
//! stay excluded there (eye/target inside a block does not self-block),
//! matching the Bedrock mob-sensing contract; fluids never block sight.
//!
//! Wiring, honestly: `bedrock_line_of_sight` is the only entry with a
//! production caller (the server's mob `line_of_sight`). `clip_world`
//! and `fall_reset_shape` are reached only through
//! `registry_fall_ray::fall_reset_ray`, which itself has no production
//! caller yet (the live fall path uses that module's name-only
//! composition), and the `Outline`/`Visual` block modes and
//! `SourceOnly`/`Any` fluid modes have no caller at all; they stay as
//! the copied Horizon surface, not as live behavior.
use crate::entity_obstruction::EntityIdentity;
use horizon_core::{
    geometry::{BlockHit, Direction, TraversalError, Vec3, VoxelShape, traverse_blocks_in_height},
    position::BlockPos,
};
use std::fmt;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RayBlockMode {
    Collider,
    Outline,
    Visual,
    FallDamageResetting,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RayFluidMode {
    None,
    SourceOnly,
    Any,
    Water,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayResult {
    pub hit: BlockHit,
    pub miss: bool,
}
#[derive(Debug)]
pub enum RayError<E> {
    Traversal(TraversalError),
    World(E),
}
impl<E: fmt::Display> fmt::Display for RayError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Traversal(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for RayError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Traversal(e) => Some(e),
            Self::World(e) => Some(e),
        }
    }
}
/// Block/shape providers retain the captured collision context for the query.
/// State handles must remain valid when later provider calls change the world.
pub trait RayWorld {
    type Error;
    type Block: Copy;
    type Fluid: Copy;
    /// Outside this height only query the column's first block for availability.
    /// No solid or fluid can be hit there.
    fn clip_height(&self) -> Option<std::ops::Range<i32>> {
        None
    }
    fn block_state(&mut self, p: BlockPos) -> Result<Self::Block, Self::Error>;
    fn fluid_state(&mut self, p: BlockPos) -> Result<Self::Fluid, Self::Error>;
    fn block_shape(
        &mut self,
        state: Self::Block,
        p: BlockPos,
        mode: RayBlockMode,
    ) -> Result<VoxelShape, Self::Error>;
    fn interaction_shape(
        &mut self,
        state: Self::Block,
        p: BlockPos,
    ) -> Result<VoxelShape, Self::Error>;
    fn fluid_is_source(&mut self, state: Self::Fluid) -> Result<bool, Self::Error>;
    fn fluid_is_empty(&mut self, state: Self::Fluid) -> Result<bool, Self::Error>;
    fn fluid_is_water(&mut self, state: Self::Fluid) -> Result<bool, Self::Error>;
    fn fluid_shape(&mut self, state: Self::Fluid, p: BlockPos) -> Result<VoxelShape, Self::Error>;
}
/// Crate-internal: `clip_world` is its only caller; no production or
/// cross-crate surface needs the override on its own.
pub(crate) fn clip_with_interaction<W: RayWorld>(
    world: &mut W,
    start: Vec3,
    end: Vec3,
    p: BlockPos,
    shape: &VoxelShape,
    state: W::Block,
) -> Result<Option<BlockHit>, W::Error> {
    // Horizon `clipWithInteractionOverride`: an empty interaction
    // shape leaves the primary clip alone; otherwise both shapes
    // clip and the interaction hit wins whole (location and face)
    // when it is nearer than the primary hit or the primary shape
    // misses entirely. That is the point of the override blocks
    // (cauldron/composter/hopper/scaffolding): their interaction
    // shape fills the hollow interior the outline/collider shape
    // lets a ray through, so a ray into the interior hits the
    // interaction entry, not the farther interior wall behind it
    // and not nothing. Fetching the interaction shape only after
    // a primary hit, or copying only its face onto the primary
    // hit, both lose that entry.
    let interaction_shape = world.interaction_shape(state, p)?;
    if interaction_shape.is_empty() {
        // An empty primary shape clips to `None` by definition
        // (`VoxelShape::clip` early-outs on empty), so answer here
        // instead of paying that cross-crate call for every empty
        // cell — the common case on the sight path, twice per
        // segment. Provider order is unchanged: the interaction
        // shape was still fetched above, so its failure surfaces
        // exactly as before.
        return Ok(if shape.is_empty() {
            None
        } else {
            shape.clip(start, end, p)
        });
    }
    let hit = shape.clip(start, end, p);
    let interaction = interaction_shape.clip(start, end, p);
    Ok(match (hit, interaction) {
        (Some(hit), Some(interaction))
            if interaction.location.subtract(start).length_squared()
                < hit.location.subtract(start).length_squared() =>
        {
            Some(interaction)
        }
        (None, interaction) => interaction,
        (hit, _) => hit,
    })
}
fn pick_fluid<W: RayWorld>(
    world: &mut W,
    state: W::Fluid,
    mode: RayFluidMode,
) -> Result<bool, W::Error> {
    match mode {
        RayFluidMode::None => Ok(false),
        RayFluidMode::SourceOnly => world.fluid_is_source(state),
        RayFluidMode::Any => Ok(!world.fluid_is_empty(state)?),
        RayFluidMode::Water => world.fluid_is_water(state),
    }
}
/// Finite rays only, with an explicit traversal budget. Budget/provider failures
/// preserve preceding queries and return an error rather than a fabricated miss.
/// Endpoints whose cell lies outside the `BlockPos` i32 range are a
/// `TraversalError::NonFinite` error too: the traversal and the miss
/// position would otherwise saturate the cast and silently answer for
/// a different cell than the one asked about. The traversal-expanded
/// finish (`end` pushed `-1e-7` of the segment past itself) must stay
/// in range too: crossing the last cell's far face would wrap the
/// DDA position to the opposite edge cell and query the provider
/// there, aliasing the far side of the world into this ray. The
/// expanded origin (`start` pushed `-1e-7` of the segment behind
/// itself) likewise: crossing the first cell's near face saturates
/// the DDA position onto that cell while its boundary fraction is
/// computed from the out-of-range origin, so the traversal steps
/// into the next column almost immediately — before the segment
/// enters it — and can return a farther hit there ahead of a nearer
/// hit in the start column.
/// `RayFluidMode::None` never queries the provider's fluid state, so
/// a fluid-side failure
/// cannot fail a ray that ignores fluids.
pub fn clip_world<W: RayWorld>(
    world: &mut W,
    start: Vec3,
    end: Vec3,
    blocks: RayBlockMode,
    fluids: RayFluidMode,
    max_visits: usize,
) -> Result<RayResult, RayError<W::Error>> {
    let cell_in_range = |v: Vec3| {
        v.components().iter().all(|c| {
            c.is_finite() && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&c.floor())
        })
    };
    // The expanded-endpoint checks mirror
    // `traverse_blocks_in_height`'s own expansion, so a ray the DDA
    // would wrap or saturate past the i32 edge is rejected before
    // any provider query instead of visiting the opposite edge cell
    // or stepping into the next column before the segment does.
    if !cell_in_range(start)
        || !cell_in_range(end)
        || !cell_in_range(end.lerp(start, -1e-7))
        || !cell_in_range(start.lerp(end, -1e-7))
    {
        return Err(RayError::Traversal(TraversalError::NonFinite));
    }
    let height = world.clip_height();
    // Last column already probed outside `height`. The trait
    // contract is that only a column's first outside block is
    // queried, for availability; probing every outside cell made a
    // vertical ray above the build height pay one provider query
    // (and one chance to error) per cell it crossed, for a verdict
    // that can never hit. Remembering only the last probed column
    // is enough: traversal steps are monotonic per axis, so a
    // column's outside cells are visited in one run, and the same
    // column can only recur after the ray passes through the height
    // range in that column, where availability is already proven.
    // A different column always probes again.
    let mut outside_column: Option<(i32, i32)> = None;
    let result = traverse_blocks_in_height(start, end, max_visits, height.as_ref(), |p| {
        let mut query = || -> Result<Option<BlockHit>, W::Error> {
            let outside = height.as_ref().is_some_and(|h| !h.contains(&p.y));
            if outside && outside_column == Some((p.x, p.z)) {
                return Ok(None);
            }
            let block = world.block_state(p)?;
            if outside {
                outside_column = Some((p.x, p.z));
                return Ok(None);
            }
            // Fluid state is fetched before the block shape (Horizon
            // query order), except in `None` mode, which must not
            // touch the fluid provider at all.
            let fluid = if fluids == RayFluidMode::None {
                None
            } else {
                Some(world.fluid_state(p)?)
            };
            let shape = world.block_shape(block, p, blocks)?;
            let solid = clip_with_interaction(world, start, end, p, &shape, block)?;
            let liquid = match fluid {
                Some(fluid) if pick_fluid(world, fluid, fluids)? => {
                    world.fluid_shape(fluid, p)?.clip(start, end, p)
                }
                _ => None,
            };
            let solid_distance = solid.map_or(f64::MAX, |h| start.distance_squared(h.location));
            let liquid_distance = liquid.map_or(f64::MAX, |h| start.distance_squared(h.location));
            Ok(if solid_distance <= liquid_distance {
                solid
            } else {
                liquid
            })
        };
        match query() {
            Ok(Some(hit)) => Some(Ok(hit)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        }
    })
    .map_err(RayError::Traversal)?;
    match result {
        Some(hit) => Ok(RayResult {
            hit: hit.map_err(RayError::World)?,
            miss: false,
        }),
        None => Ok(RayResult {
            hit: BlockHit {
                location: end,
                direction: Direction::approximate_nearest(start.subtract(end)),
                block: BlockPos::new(
                    end.x.floor() as i32,
                    end.y.floor() as i32,
                    end.z.floor() as i32,
                ),
                inside: false,
            },
            miss: true,
        }),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetPortal {
    EndGateway,
    EndPortal,
    NetherPortal,
}
pub trait FallResetWorld {
    type Error;
    type Block: Copy;
    fn fall_reset_tag(&mut self, state: Self::Block) -> Result<bool, Self::Error>;
    fn entity_is_player(&mut self, entity: EntityIdentity) -> Result<bool, Self::Error>;
    fn is_portal(&mut self, state: Self::Block, portal: ResetPortal) -> Result<bool, Self::Error>;
    fn is_server_level(&self) -> bool;
    fn players_nether_portal_delay(&mut self) -> Result<i32, Self::Error>;
}
/// Supply an entity only when the native context is an EntityCollisionContext
/// containing one. Player testing is entity type identity, not a class check.
pub fn fall_reset_shape<W: FallResetWorld>(
    world: &mut W,
    state: W::Block,
    entity: Option<EntityIdentity>,
) -> Result<VoxelShape, W::Error> {
    if world.fall_reset_tag(state)? {
        return Ok(VoxelShape::block());
    }
    if let Some(entity) = entity
        && world.entity_is_player(entity)?
    {
        if world.is_portal(state, ResetPortal::EndGateway)?
            || world.is_portal(state, ResetPortal::EndPortal)?
        {
            return Ok(VoxelShape::block());
        }
        if world.is_server_level()
            && world.is_portal(state, ResetPortal::NetherPortal)?
            && world.players_nether_portal_delay()? == 0
        {
            return Ok(VoxelShape::block());
        }
    }
    Ok(VoxelShape::empty())
}

/// Bedrock plain-data world for [`bedrock_line_of_sight`]: `Block` is the
/// full-cube solidity verdict for a cell, fluids are always absent.
struct BedrockSightWorld<F> {
    solid: F,
    start_cell: BlockPos,
    end_cell: BlockPos,
}
impl<F: FnMut(BlockPos) -> bool> RayWorld for BedrockSightWorld<F> {
    type Error = std::convert::Infallible;
    type Block = bool;
    type Fluid = bool;
    fn block_state(&mut self, p: BlockPos) -> Result<bool, Self::Error> {
        // Endpoint voxels never self-block (Bedrock sensing contract).
        Ok(p != self.start_cell && p != self.end_cell && (self.solid)(p))
    }
    fn fluid_state(&mut self, _: BlockPos) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn block_shape(
        &mut self,
        solid: bool,
        _: BlockPos,
        _: RayBlockMode,
    ) -> Result<VoxelShape, Self::Error> {
        Ok(if solid {
            VoxelShape::block()
        } else {
            VoxelShape::empty()
        })
    }
    fn interaction_shape(
        &mut self,
        _: bool,
        _: BlockPos,
    ) -> Result<VoxelShape, Self::Error> {
        Ok(VoxelShape::empty())
    }
    fn fluid_is_source(&mut self, _: bool) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn fluid_is_empty(&mut self, _: bool) -> Result<bool, Self::Error> {
        Ok(true)
    }
    fn fluid_is_water(&mut self, _: bool) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn fluid_shape(
        &mut self,
        _: bool,
        _: BlockPos,
    ) -> Result<VoxelShape, Self::Error> {
        Ok(VoxelShape::empty())
    }
}

/// Bedrock line of sight over full-cube solidity, decided by the copied
/// Horizon [`clip_world`] traversal (single ray owner; no local DDA).
/// Non-finite endpoints fail closed, as do endpoints whose cell lies
/// outside the `BlockPos` i32 range (saturating the cast would alias
/// distinct far-apart cells onto one another and could report a clear
/// segment that was never traversed, and a long segment whose
/// traversal-expanded finish crosses the last cell's far face fails
/// closed instead of wrapping the DDA to the opposite edge cell and
/// querying solidity there, as does one whose expanded origin
/// crosses the first cell's near face and would saturate the DDA
/// into stepping to the next column early); a segment inside one cell is
/// clear; the start/end cells themselves never block. The segment is
/// clipped in both directions and is clear only when both miss: the
/// traversal's tie order visits only one of the side cells a segment
/// through an exact grid corner touches, so a single-direction clip
/// would let that corner wall block sight one way but not the other.
/// Partial shapes still read as whole cubes here because the Bedrock
/// caller supplies only the full-cube verdict — shape-accurate sight
/// needs a shape accessor there. A segment crossing more than
/// `MAX_SIGHT_CELLS` cells fails closed without querying `solid`:
/// mob sensing distances are far below that, and an unbounded
/// invented budget would let far-apart endpoints walk billions of
/// cells (one `solid` call each) on the tick thread.
pub fn bedrock_line_of_sight(
    start: [f64; 3],
    end: [f64; 3],
    mut solid: impl FnMut(BlockPos) -> bool,
) -> bool {
    if !start.iter().chain(end.iter()).all(|v| v.is_finite()) {
        return false;
    }
    let cell = |v: [f64; 3]| -> Option<BlockPos> {
        let mut axes = [0i32; 3];
        for (axis, value) in axes.iter_mut().zip(v) {
            let floored = value.floor();
            if floored < f64::from(i32::MIN) || floored > f64::from(i32::MAX) {
                return None;
            }
            *axis = floored as i32;
        }
        Some(BlockPos::new(axes[0], axes[1], axes[2]))
    };
    let (Some(start_cell), Some(end_cell)) = (cell(start), cell(end)) else {
        return false;
    };
    if start_cell == end_cell {
        return true;
    }
    // A segment crosses at most |dx|+|dy|+|dz| cells; the margin covers
    // the traversal's endpoint expansion cells.
    const MAX_SIGHT_CELLS: usize = 1_000_000;
    // Sum in `u64`, not `usize`: opposite-edge endpoints differ by
    // ~4.3e9 cells per axis, so a 32-bit `usize` sum overflows
    // (panic in debug, wrap in release) before the cap check and
    // could wrap under the cap, walking billions of cells instead
    // of failing closed. The cast back is safe after the check.
    let crossed = [end_cell.x as i64 - start_cell.x as i64,
                   end_cell.y as i64 - start_cell.y as i64,
                   end_cell.z as i64 - start_cell.z as i64]
        .iter()
        .map(|d| d.unsigned_abs())
        .sum::<u64>();
    if crossed > MAX_SIGHT_CELLS as u64 {
        return false;
    }
    let budget = crossed as usize + 16;
    // Both directions visit (nearly) the same cells, so a clear ray
    // -- the common sensing outcome -- would query `solid` twice
    // per crossed cell. Cache verdicts on the stack for the short
    // rays mob sensing actually makes; past the cache size the
    // linear scan would cost more than it saves, so long rays keep
    // querying directly. The cache is per call and a cached verdict
    // is the same answer the forward clip already acted on, so the
    // reverse clip cannot disagree with it mid-segment.
    const SIGHT_CACHE_CELLS: usize = 64;
    let cache_sight = crossed <= SIGHT_CACHE_CELLS as u64;
    let mut sight_cache = [(start_cell, false); SIGHT_CACHE_CELLS];
    let mut sight_cache_len = 0usize;
    let mut cached_solid = |p: BlockPos| {
        if cache_sight
            && let Some((_, verdict)) = sight_cache[..sight_cache_len]
                .iter()
                .find(|(cell, _)| *cell == p)
        {
            return *verdict;
        }
        let verdict = solid(p);
        if cache_sight && sight_cache_len < SIGHT_CACHE_CELLS {
            sight_cache[sight_cache_len] = (p, verdict);
            sight_cache_len += 1;
        }
        verdict
    };
    // Both directions, for the corner-tie symmetry in the doc above:
    // the reverse clip visits the complementary side cells, and the
    // conjunction is symmetric by construction. Errors (budget,
    // expanded-endpoint range) fail closed in either direction; the
    // expanded-endpoint pair is the same swapped, so the reverse
    // clip cannot newly reject a segment the forward one accepted.
    let mut clear = |from: [f64; 3], to: [f64; 3]| {
        let mut world = BedrockSightWorld {
            solid: &mut cached_solid,
            start_cell,
            end_cell,
        };
        matches!(
            clip_world(
                &mut world,
                Vec3::new(from[0], from[1], from[2]),
                Vec3::new(to[0], to[1], to[2]),
                RayBlockMode::Collider,
                RayFluidMode::None,
                budget,
            ),
            Ok(result) if result.miss
        )
    };
    clear(start, end) && clear(end, start)
}

#[cfg(test)]
mod bedrock_sight_tests {
    use super::{
        RayBlockMode, RayError, RayFluidMode, RayWorld, bedrock_line_of_sight, clip_world,
    };
    use horizon_core::{
        geometry::{Aabb, Direction, TraversalError, Vec3, VoxelShape},
        position::BlockPos,
    };
    use std::cell::Cell;

    #[test]
    fn bedrock_sight_blocks_on_crossed_solid_and_excludes_endpoints() {
        let walls = |cells: &[[i32; 3]]| {
            let cells = cells.to_vec();
            move |p: BlockPos| cells.contains(&[p.x, p.y, p.z])
        };
        // Corner voxel the segment only clips still blocks.
        assert!(!bedrock_line_of_sight(
            [0.0, 64.5, 0.9],
            [3.0, 64.5, 1.21],
            walls(&[[0, 64, 1]]),
        ));
        // Endpoint voxels never self-block; a crossed wall does.
        assert!(bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [4.5, 64.5, 0.5],
            walls(&[[0, 64, 0], [4, 64, 0]]),
        ));
        assert!(!bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [4.5, 64.5, 0.5],
            walls(&[[2, 64, 0]]),
        ));
        // Solids behind the eye / beyond the target do not block.
        assert!(bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [4.5, 64.5, 0.5],
            walls(&[[-1, 64, 0], [5, 64, 0]]),
        ));
        // Same cell is clear even when solid; non-finite fails closed.
        assert!(bedrock_line_of_sight(
            [0.1, 64.1, 0.1],
            [0.9, 64.9, 0.9],
            walls(&[[0, 64, 0]]),
        ));
        assert!(!bedrock_line_of_sight(
            [f64::NAN, 64.5, 0.5],
            [4.5, 64.5, 0.5],
            walls(&[]),
        ));
        // Cells outside the i32 BlockPos range fail closed instead of
        // saturating onto one another: both endpoints past i32::MAX
        // used to alias to the same cell and read as clear, and a
        // segment reaching past the edge queried unrelated saturated
        // cells. The last representable cell still answers normally.
        assert!(!bedrock_line_of_sight(
            [3_000_000_000.5, 64.5, 0.5],
            [4_000_000_000.5, 64.5, 0.5],
            walls(&[]),
        ));
        assert!(!bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [-3_000_000_000.5, 64.5, 0.5],
            walls(&[]),
        ));
        assert!(bedrock_line_of_sight(
            [2_147_483_646.5, 64.5, 0.5],
            [2_147_483_647.5, 64.5, 0.5],
            walls(&[]),
        ));
    }

    #[test]
    fn bedrock_sight_is_symmetric_and_covers_vertical_and_diagonal_rays() {
        let walls = |cells: &[[i32; 3]]| {
            let cells = cells.to_vec();
            move |p: BlockPos| cells.contains(&[p.x, p.y, p.z])
        };
        // Vertical ray blocked by the crossed cell, clear beside it.
        assert!(!bedrock_line_of_sight(
            [0.5, 60.5, 0.5],
            [0.5, 66.5, 0.5],
            walls(&[[0, 63, 0]]),
        ));
        assert!(bedrock_line_of_sight(
            [0.5, 60.5, 0.5],
            [0.5, 66.5, 0.5],
            walls(&[[1, 63, 0]]),
        ));
        // Diagonal ray: the wall on the segment blocks from either
        // end; one off the segment does not.
        let (a, b) = ([0.5, 64.5, 0.5], [4.5, 64.5, 4.5]);
        assert!(!bedrock_line_of_sight(a, b, walls(&[[2, 64, 2]])));
        assert!(!bedrock_line_of_sight(b, a, walls(&[[2, 64, 2]])));
        assert!(bedrock_line_of_sight(a, b, walls(&[[2, 64, 0]])));
        assert!(bedrock_line_of_sight(b, a, walls(&[[2, 64, 0]])));
        // Negative coordinates floor toward the crossed cell.
        assert!(!bedrock_line_of_sight(
            [-0.5, 64.5, -0.5],
            [-4.5, 64.5, -0.5],
            walls(&[[-3, 64, -1]]),
        ));
    }

    #[test]
    fn bedrock_sight_corner_side_walls_block_symmetrically() {
        let walls = |cells: &[[i32; 3]]| {
            let cells = cells.to_vec();
            move |p: BlockPos| cells.contains(&[p.x, p.y, p.z])
        };
        // The segment passes exactly through the grid corner at
        // (1, 64, 1) and (2, 64, 2). Traversal tie order visits
        // only one side cell of each corner per direction, so a
        // single-direction clip blocked on [0, 64, 1] forward but
        // not in reverse, and on [1, 64, 0] only in reverse.
        // Sight is symmetric: either side wall blocks both ways,
        // and no wall stays clear both ways.
        let (a, b) = ([0.5, 64.5, 0.5], [2.5, 64.5, 2.5]);
        for wall in [[0, 64, 1], [1, 64, 0], [1, 64, 2], [2, 64, 1]] {
            assert!(!bedrock_line_of_sight(a, b, walls(&[wall])), "{wall:?}");
            assert!(!bedrock_line_of_sight(b, a, walls(&[wall])), "{wall:?}");
        }
        assert!(bedrock_line_of_sight(a, b, walls(&[])));
        assert!(bedrock_line_of_sight(b, a, walls(&[])));
    }

    #[test]
    fn bedrock_sight_clear_ray_queries_each_crossed_cell_once() {
        // Both clip directions visit the same intermediate cells;
        // the per-call verdict cache must keep a clear ray (the
        // common sensing outcome) from paying the provider lookup
        // twice per cell, without changing any verdict.
        let calls = Cell::new(0usize);
        assert!(bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [10.5, 64.5, 0.5],
            |_| {
                calls.set(calls.get() + 1);
                false
            },
        ));
        // Cells 1..=9 are crossed; endpoint cells never queried.
        assert_eq!(calls.get(), 9);
        // A crossed wall still blocks, and a ray past the cache
        // size still answers correctly uncached.
        assert!(!bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [10.5, 64.5, 0.5],
            |p: BlockPos| p == BlockPos::new(5, 64, 0),
        ));
        assert!(bedrock_line_of_sight(
            [0.5, 64.5, 0.5],
            [100.5, 64.5, 0.5],
            |_| false,
        ));
    }

    #[test]
    fn bedrock_sight_over_the_cell_cap_fails_closed_without_querying() {
        let calls = Cell::new(0usize);
        let clear = bedrock_line_of_sight([0.5, 64.5, 0.5], [1_000_001.5, 64.5, 0.5], |_| {
            calls.set(calls.get() + 1);
            false
        });
        assert!(!clear);
        assert_eq!(calls.get(), 0);
        // The cap is on the Manhattan total across axes, summed
        // wide enough that opposite i32-edge endpoints cannot wrap
        // it under the cap on a 32-bit `usize` and walk anyway.
        let clear = bedrock_line_of_sight(
            [-2_147_483_647.5, 64.5, -2_147_483_647.5],
            [2_147_483_647.5, 64.5, 2_147_483_647.5],
            |_| {
                calls.set(calls.get() + 1);
                false
            },
        );
        assert!(!clear);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn bedrock_sight_long_ray_to_the_i32_edge_fails_closed_without_wrapping() {
        // The traversal expands the finish by 1e-7 of the segment; a
        // ~1000-cell ray ending a hair inside the last cell pushes
        // that finish past the far face, where the DDA position
        // would wrap to the opposite edge cell and query solidity
        // there. Fail closed before any query, at both edges; a
        // short ray in the edge cell still answers normally.
        for (start, end) in [
            ([2_147_482_647.5, 64.5, 0.5], [2_147_483_647.999_99, 64.5, 0.5]),
            ([-2_147_482_647.5, 64.5, 0.5], [-2_147_483_647.999_99, 64.5, 0.5]),
        ] {
            let calls = Cell::new(0usize);
            let clear = bedrock_line_of_sight(start, end, |_| {
                calls.set(calls.get() + 1);
                false
            });
            assert!(!clear);
            assert_eq!(calls.get(), 0);
        }
        assert!(bedrock_line_of_sight(
            [-2_147_483_647.5, 64.5, 0.5],
            [-2_147_483_646.5, 64.5, 0.5],
            |_| false,
        ));
    }

    #[test]
    fn bedrock_sight_long_ray_from_the_i32_edge_fails_closed_without_saturating() {
        // Mirror of the finish case at the origin: the traversal
        // expands the origin by 1e-7 of the segment behind the
        // start, so a ~1000-cell ray starting a hair inside an edge
        // cell pushes that origin past the near face. The DDA
        // position saturates onto the edge cell but its boundary
        // fraction comes from the out-of-range origin, stepping
        // into the next column before the segment enters it. Fail
        // closed before any query, at both edges; a short ray from
        // the edge cell still answers normally.
        for (start, end) in [
            ([-2_147_483_647.999_99, 64.5, 0.5], [-2_147_482_647.999_99, 64.5, 0.5]),
            ([2_147_483_647.999_99, 64.5, 0.5], [2_147_482_647.999_99, 64.5, 0.5]),
        ] {
            let calls = Cell::new(0usize);
            let clear = bedrock_line_of_sight(start, end, |_| {
                calls.set(calls.get() + 1);
                false
            });
            assert!(!clear);
            assert_eq!(calls.get(), 0);
        }
        assert!(bedrock_line_of_sight(
            [2_147_483_647.5, 64.5, 0.5],
            [2_147_483_646.5, 64.5, 0.5],
            |_| false,
        ));
    }

    /// Provider whose fluid side always errors: a `None`-fluid ray
    /// (the mode the wired sight path uses) must never touch it.
    struct FluidlessWorld;
    impl RayWorld for FluidlessWorld {
        type Error = &'static str;
        type Block = bool;
        type Fluid = bool;
        fn block_state(&mut self, p: BlockPos) -> Result<bool, Self::Error> {
            Ok(p == BlockPos::new(2, 64, 0))
        }
        fn fluid_state(&mut self, _: BlockPos) -> Result<bool, Self::Error> {
            Err("fluid provider must not be queried in None mode")
        }
        fn block_shape(
            &mut self,
            solid: bool,
            _: BlockPos,
            _: RayBlockMode,
        ) -> Result<VoxelShape, Self::Error> {
            Ok(if solid {
                VoxelShape::block()
            } else {
                VoxelShape::empty()
            })
        }
        fn interaction_shape(&mut self, _: bool, _: BlockPos) -> Result<VoxelShape, Self::Error> {
            Ok(VoxelShape::empty())
        }
        fn fluid_is_source(&mut self, _: bool) -> Result<bool, Self::Error> {
            Err("unreachable")
        }
        fn fluid_is_empty(&mut self, _: bool) -> Result<bool, Self::Error> {
            Err("unreachable")
        }
        fn fluid_is_water(&mut self, _: bool) -> Result<bool, Self::Error> {
            Err("unreachable")
        }
        fn fluid_shape(&mut self, _: bool, _: BlockPos) -> Result<VoxelShape, Self::Error> {
            Err("unreachable")
        }
    }

    #[test]
    fn clip_world_none_fluid_mode_never_queries_fluids_and_rejects_out_of_range_cells() {
        let start = Vec3::new(0.5, 64.5, 0.5);
        let hit = clip_world(
            &mut FluidlessWorld,
            start,
            Vec3::new(4.5, 64.5, 0.5),
            RayBlockMode::Collider,
            RayFluidMode::None,
            64,
        )
        .expect("solid hit without fluid queries");
        assert!(!hit.miss);
        assert_eq!(hit.hit.block, BlockPos::new(2, 64, 0));
        // Endpoints outside the i32 cell range error instead of
        // saturating onto an unrelated cell (miss position included).
        for end in [Vec3::new(3_000_000_000.5, 64.5, 0.5), Vec3::new(f64::NAN, 64.5, 0.5)] {
            let err = clip_world(
                &mut FluidlessWorld,
                start,
                end,
                RayBlockMode::Collider,
                RayFluidMode::None,
                64,
            )
            .expect_err("out-of-range endpoint");
            assert!(matches!(
                err,
                RayError::Traversal(TraversalError::NonFinite)
            ));
        }
    }

    /// Height-limited provider, solid everywhere inside `0..10`:
    /// any fluid/shape query outside that range errors, so an
    /// outside ray proves only the availability probe ran there.
    struct HeightWorld {
        calls: Vec<BlockPos>,
    }
    impl RayWorld for HeightWorld {
        type Error = &'static str;
        type Block = bool;
        type Fluid = bool;
        fn clip_height(&self) -> Option<std::ops::Range<i32>> {
            Some(0..10)
        }
        fn block_state(&mut self, p: BlockPos) -> Result<bool, Self::Error> {
            self.calls.push(p);
            Ok(true)
        }
        fn fluid_state(&mut self, p: BlockPos) -> Result<bool, Self::Error> {
            if (0..10).contains(&p.y) {
                Ok(false)
            } else {
                Err("fluid queried outside height")
            }
        }
        fn block_shape(
            &mut self,
            _: bool,
            p: BlockPos,
            _: RayBlockMode,
        ) -> Result<VoxelShape, Self::Error> {
            if (0..10).contains(&p.y) {
                Ok(VoxelShape::block())
            } else {
                Err("shape queried outside height")
            }
        }
        fn interaction_shape(&mut self, _: bool, _: BlockPos) -> Result<VoxelShape, Self::Error> {
            Ok(VoxelShape::empty())
        }
        fn fluid_is_source(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fluid_is_empty(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn fluid_is_water(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fluid_shape(&mut self, _: bool, _: BlockPos) -> Result<VoxelShape, Self::Error> {
            Err("fluid shape queried for empty fluid")
        }
    }

    #[test]
    fn clip_world_outside_height_probes_only_each_columns_first_block() {
        // The `clip_height` contract: outside the height range only
        // a column's first block is queried, for availability, and
        // nothing there can hit. Probing every outside cell made a
        // vertical ray above the height pay a provider query (and
        // a chance to error) per crossed cell for a forced miss.
        let ray = |world: &mut HeightWorld, start: Vec3, end: Vec3| {
            clip_world(
                world,
                start,
                end,
                RayBlockMode::Collider,
                RayFluidMode::Any,
                64,
            )
        };
        // Vertical, one column: a single probe, then a miss even
        // though the provider reports solid everywhere.
        let mut world = HeightWorld { calls: Vec::new() };
        let result = ray(
            &mut world,
            Vec3::new(0.5, 20.5, 0.5),
            Vec3::new(0.5, 30.5, 0.5),
        )
        .expect("outside-height ray");
        assert!(result.miss);
        assert_eq!(world.calls, vec![BlockPos::new(0, 20, 0)]);
        // Horizontal above the height: each new column probes once.
        let mut world = HeightWorld { calls: Vec::new() };
        let result = ray(
            &mut world,
            Vec3::new(0.5, 20.5, 0.5),
            Vec3::new(3.5, 20.5, 0.5),
        )
        .expect("outside-height ray");
        assert!(result.miss);
        assert_eq!(
            world.calls,
            vec![
                BlockPos::new(0, 20, 0),
                BlockPos::new(1, 20, 0),
                BlockPos::new(2, 20, 0),
                BlockPos::new(3, 20, 0),
            ]
        );
        // Descending into the height range in the probed column:
        // the skipped outside cells do not suppress the inside
        // query, and the first inside solid still hits.
        let mut world = HeightWorld { calls: Vec::new() };
        let result = ray(
            &mut world,
            Vec3::new(0.5, 20.5, 0.5),
            Vec3::new(0.5, 5.5, 0.5),
        )
        .expect("ray entering height range");
        assert!(!result.miss);
        assert_eq!(result.hit.block, BlockPos::new(0, 9, 0));
        assert_eq!(
            world.calls,
            vec![BlockPos::new(0, 20, 0), BlockPos::new(0, 9, 0)]
        );
    }

    /// Primary/interaction shape kinds for the override cell at
    /// (2, 64, 0); every other cell is empty on both sides.
    /// `Half` is the cell's far half in x, so its entry face sits
    /// half a cell behind `Full`'s on an eastbound ray.
    #[derive(Clone, Copy)]
    enum ShapeKind {
        Empty,
        Full,
        Half,
    }
    fn shape_of(kind: ShapeKind) -> VoxelShape {
        match kind {
            ShapeKind::Empty => VoxelShape::empty(),
            ShapeKind::Full => VoxelShape::block(),
            ShapeKind::Half => VoxelShape::from_box(Aabb::new(
                Vec3::new(0.5, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 1.0),
            ))
            .expect("valid half box"),
        }
    }
    struct InteractionWorld {
        primary: ShapeKind,
        interaction: Result<ShapeKind, &'static str>,
    }
    impl RayWorld for InteractionWorld {
        type Error = &'static str;
        type Block = bool;
        type Fluid = bool;
        fn block_state(&mut self, _: BlockPos) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fluid_state(&mut self, _: BlockPos) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn block_shape(
            &mut self,
            _: bool,
            p: BlockPos,
            _: RayBlockMode,
        ) -> Result<VoxelShape, Self::Error> {
            Ok(if p == BlockPos::new(2, 64, 0) {
                shape_of(self.primary)
            } else {
                VoxelShape::empty()
            })
        }
        fn interaction_shape(
            &mut self,
            _: bool,
            p: BlockPos,
        ) -> Result<VoxelShape, Self::Error> {
            if p == BlockPos::new(2, 64, 0) {
                self.interaction.map(shape_of)
            } else {
                Ok(VoxelShape::empty())
            }
        }
        fn fluid_is_source(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fluid_is_empty(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn fluid_is_water(&mut self, _: bool) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fluid_shape(&mut self, _: bool, _: BlockPos) -> Result<VoxelShape, Self::Error> {
            Ok(VoxelShape::empty())
        }
    }

    #[test]
    fn clip_world_interaction_hit_wins_whole_over_primary_miss_and_farther_hit() {
        // Horizon `clipWithInteractionOverride`: the interaction
        // hit is returned whole when nearer, and also when the
        // primary shape misses entirely (the hollow-interior
        // blocks: cauldron/composter/hopper/scaffolding). Copying
        // only its face onto the primary hit, or fetching it only
        // after a primary hit, loses the interaction entry point.
        let ray = |primary: ShapeKind, interaction: Result<ShapeKind, &'static str>| {
            clip_world(
                &mut InteractionWorld {
                    primary,
                    interaction,
                },
                Vec3::new(0.5, 64.5, 0.5),
                Vec3::new(4.5, 64.5, 0.5),
                RayBlockMode::Collider,
                RayFluidMode::None,
                64,
            )
        };
        // Primary misses, interaction fills the cell: hit at its
        // entry face, not a miss.
        let hit = ray(ShapeKind::Empty, Ok(ShapeKind::Full)).expect("interaction-only hit");
        assert!(!hit.miss);
        assert_eq!(hit.hit.block, BlockPos::new(2, 64, 0));
        assert_eq!(hit.hit.location.x, 2.0);
        assert_eq!(hit.hit.direction, Direction::West);
        // Both hit, interaction nearer: its location wins, not
        // just its face on the primary's farther location.
        let hit = ray(ShapeKind::Half, Ok(ShapeKind::Full)).expect("nearer interaction hit");
        assert_eq!(hit.hit.location.x, 2.0);
        assert_eq!(hit.hit.direction, Direction::West);
        // Primary nearer: it stays the hit.
        let hit = ray(ShapeKind::Full, Ok(ShapeKind::Half)).expect("nearer primary hit");
        assert_eq!(hit.hit.location.x, 2.0);
        // Empty interaction shape: primary clip alone decides.
        assert!(ray(ShapeKind::Empty, Ok(ShapeKind::Empty))
            .expect("empty interaction miss")
            .miss);
        let hit = ray(ShapeKind::Half, Ok(ShapeKind::Empty)).expect("primary-only hit");
        assert_eq!(hit.hit.location.x, 2.5);
        // The interaction provider is queried for the cell even
        // when the primary shape misses, so its failure surfaces
        // either way instead of silently reading as a miss.
        for primary in [ShapeKind::Empty, ShapeKind::Full] {
            let err = ray(primary, Err("malformed interaction shape"))
                .expect_err("interaction provider failure");
            assert!(matches!(
                err,
                RayError::World("malformed interaction shape")
            ));
        }
    }
}
