//! Lazy block collision selection in vanilla `BlockCollisions` cursor/query
//! order (x fastest, then y, then z; outer layer only for large shapes, the
//! layer beyond only for moving pistons, corners never), harmonized to
//! Bedrock by leaving chunk availability, Bedrock state metadata, suffocation
//! predicates and context dispatch to providers. This is the sole scan owner:
//! the wired production callers are `world_movement` (movement resolution,
//! no-collision and in-range-of-ground, the first two also reached through
//! `collision_exclusions`) consuming its hits instead of re-walking cells.
//! Ground-support and free-space do not consume it. Every production caller
//! passes `only_suffocating: false`; the suffocating-only mode is exercised
//! only by tests until a caller (e.g. an entity suffocation check) wires it.
use crate::{collision_context::CollisionContext, registry::BlockStateId};
use horizon_core::{
    geometry::{Aabb, COLLISION_EPSILON, ShapeError, ShapeOp, Vec3, VoxelShape},
    position::{BlockPos, ChunkPos},
};

#[derive(Clone, Copy, Debug)]
pub struct CollisionBlock {
    pub state: BlockStateId,
    pub large_collision_shape: bool,
    pub moving_piston: bool,
    /// The shape is empty under every context (air, plants): a scan skips
    /// the block without asking for its shape. Providers whose shapes come
    /// from elsewhere leave it false.
    pub empty_shape: bool,
}

pub trait BlockCollisionWorld {
    type Error;
    type Chunk: Copy;
    /// None is a missing collision chunk; native iteration retries missing chunks.
    fn collision_chunk(&mut self, position: ChunkPos) -> Result<Option<Self::Chunk>, Self::Error>;
    fn collision_block(
        &mut self,
        chunk: Self::Chunk,
        position: BlockPos,
    ) -> Result<CollisionBlock, Self::Error>;
    fn is_suffocating(
        &mut self,
        chunk: Self::Chunk,
        block: CollisionBlock,
        position: BlockPos,
    ) -> Result<bool, Self::Error>;
    /// Query against the global collision world, not the cached chunk provider.
    /// Shapes must preserve canonical block identity (including imported shapes).
    fn context_shape(
        &mut self,
        block: CollisionBlock,
        position: BlockPos,
        context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, Self::Error>;
    /// Whether a block of the chunk's section `section_y` (block y >> 4) may
    /// have a large collision shape or be a moving piston: the only blocks
    /// the scan keeps outside the box's own cells. False lets the scan pass
    /// that section's outer cells without reading them; true reads them all.
    fn may_reach_out(&mut self, _chunk: Self::Chunk, _section_y: i32) -> Result<bool, Self::Error> {
        Ok(true)
    }
    /// Whether every block of the chunk's section `section_y` has an empty collision shape under
    /// every context (all air): true lets the scan pass that section's cells without reading
    /// them. False, the default, reads every cell.
    fn section_is_empty(
        &mut self,
        _chunk: Self::Chunk,
        _section_y: i32,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    /// Whether the chunks `collision_chunk` reports, missing or not, stay as they are for the
    /// whole scan, and asking again has no effect: true lets the scan pass the rest of a row in
    /// a missing chunk without asking, and go back to the chunk it just left without asking
    /// again. False, the default, asks at every cell of a missing chunk and at every change of
    /// chunk, as vanilla's `BlockCollisions` does.
    fn missing_chunks_stay_missing(&self) -> bool {
        false
    }
}

#[derive(Debug)]
pub enum CollisionScanError<E> {
    InvalidBounds,
    TooLarge,
    VisitBudget,
    World(E),
    Shape(ShapeError),
}
impl<E: std::fmt::Display> std::fmt::Display for CollisionScanError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidBounds => f.write_str("collision scan bounds must be finite"),
            Self::TooLarge => {
                f.write_str("collision scan exceeds the positive Java-int cursor domain")
            }
            Self::VisitBudget => f.write_str("collision scan candidate budget exhausted"),
            Self::World(error) => error.fmt(f),
            Self::Shape(error) => error.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for CollisionScanError<E> {}

#[derive(Debug)]
pub struct BlockCollisionHit {
    pub position: BlockPos,
    pub shape: VoxelShape,
}

#[derive(Clone, Copy, Debug)]
enum CellError {
    InvalidBounds,
    TooLarge,
}

/// The cursor a scan of `bounds` walks: its padded start, the box's extents in
/// cells and the cell count. `new` and [`scan_cells`] share it, so a caller
/// that sizes a budget from a box counts exactly what the scan will visit.
fn cells(bounds: Aabb) -> Result<(BlockPos, [i32; 3], usize), CellError> {
    let min = bounds.min_position();
    let max = bounds.max_position();
    if !min.is_finite() || !max.is_finite() {
        return Err(CellError::InvalidBounds);
    }
    let inner_start =
        BlockPos::containing(Vec3::new(min.x - 1.0e-7, min.y - 1.0e-7, min.z - 1.0e-7));
    let inner_end =
        BlockPos::containing(Vec3::new(max.x + 1.0e-7, max.y + 1.0e-7, max.z + 1.0e-7));
    // `containing` saturates outside the i32 domain, so padding a saturated
    // end would wrap the cursor to the opposite side of the world and the
    // wrapping size arithmetic below would call it a small scan. Bounds
    // whose padded cursor leaves the Java-int domain are refused instead.
    if [inner_start.x, inner_start.y, inner_start.z]
        .into_iter()
        .any(|coord| coord == i32::MIN)
        || [inner_end.x, inner_end.y, inner_end.z]
            .into_iter()
            .any(|coord| coord == i32::MAX)
    {
        return Err(CellError::TooLarge);
    }
    let start = inner_start.offset(-1, -1, -1);
    let end = inner_end.offset(1, 1, 1);
    let sizes = [
        end.x.wrapping_sub(start.x).wrapping_add(1),
        end.y.wrapping_sub(start.y).wrapping_add(1),
        end.z.wrapping_sub(start.z).wrapping_add(1),
    ];
    if sizes.iter().any(|size| *size <= 0) {
        return Err(CellError::TooLarge);
    }
    let count = sizes
        .into_iter()
        .try_fold(1u64, |n, size| {
            n.checked_mul(size as u64).filter(|n| *n <= i32::MAX as u64)
        })
        .ok_or(CellError::TooLarge)? as usize;
    Ok((start, sizes, count))
}

/// The cells a scan of `bounds` visits, or `None` for a box `new` refuses
/// (`InvalidBounds`, `TooLarge`): the most a budget can usefully be.
pub fn scan_cells(bounds: Aabb) -> Option<usize> {
    cells(bounds).ok().map(|(_, _, count)| count)
}

/// Sections whose facts a scan remembers: 2 x 2 columns by two
/// sections holds every section of a box up to 16 blocks on each side.
const REACH_SECTIONS: usize = 8;

/// What a scan asked the world about one section, once.
#[derive(Clone, Copy)]
struct SectionFacts {
    at: ChunkPos,
    section_y: i32,
    /// `section_is_empty`.
    empty: bool,
    /// `may_reach_out`; not asked (false) for an empty section, whose cells are all passed.
    reaches: bool,
}

/// Entries of the per-thread cache of moved multi-cell non-full shapes (stairs, slabs, walls, fences...).
const MOVED_SHAPES: usize = 512;
type MovedShapes = [Option<(BlockPos, VoxelShape, VoxelShape)>; MOVED_SHAPES];
thread_local! {
    static MOVED_NON_FULL: std::cell::RefCell<Box<MovedShapes>> =
        std::cell::RefCell::new(Box::new(std::array::from_fn(|_| None)));
}

/// `shape.moved(offset)` for a non-full `shape` at block `p`, keyed by position and exact
/// unmoved shape identity (`VoxelShape::same_identity`), so context-dependent shapes never alias.
/// Single-cell shapes that move inline without heap allocation bypass the cache so they do not
/// evict multi-cell shapes.
fn moved_shape(p: BlockPos, offset: Vec3, shape: &VoxelShape) -> VoxelShape {
    // The cache key is the position alone, which is sound only because the
    // sole caller always moves by the block position itself.
    debug_assert_eq!(
        offset,
        Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z))
    );
    if shape.sizes() == [1, 1, 1]
        && shape.bounds().is_some_and(|b| {
            // `moved` stores a single cell inline (no heap allocation) when
            // every axis is cube-like, its moved interval contains neither
            // face probe (`COLLISION_EPSILON`, `0.9999999`) that decides
            // canonical faces in horizon-core, or the axis containing a
            // probe is flanked by two cube-like axes (horizon-core's
            // `has_only_canonical_faces`: a bottom slab at y = 0, whose y
            // interval contains the lower probe, is still inline). Missing
            // any of these sends an inline shape into the cache, where it
            // evicts the multi-cell shape sharing its slot.
            let lo = b.min_position();
            let hi = b.max_position();
            let intervals = [
                (lo.x + offset.x, hi.x + offset.x),
                (lo.y + offset.y, hi.y + offset.y),
                (lo.z + offset.z, hi.z + offset.z),
            ];
            let cube = intervals.map(|(lo, hi)| {
                lo.abs() <= COLLISION_EPSILON && (hi - 1.0).abs() <= COLLISION_EPSILON
            });
            intervals.into_iter().enumerate().all(|(axis, (lo, hi))| {
                cube[axis]
                    || ((COLLISION_EPSILON < lo || COLLISION_EPSILON >= hi)
                        && (0.9999999 < lo || 0.9999999 >= hi))
                    || (cube[(axis + 1) % 3] && cube[(axis + 2) % 3])
            })
        })
    {
        return shape.moved(offset);
    }
    let slot = (p.x.wrapping_mul(73_856_093)
        ^ p.y.wrapping_mul(19_349_663)
        ^ p.z.wrapping_mul(83_492_791)) as u32 as usize
        % MOVED_SHAPES;
    MOVED_NON_FULL.with(|cache| {
        let Ok(mut cache) = cache.try_borrow_mut() else {
            return shape.moved(offset);
        };
        if let Some((at, src, moved)) = &cache[slot]
            && *at == p
            && src.same_identity(shape)
        {
            return moved.clone();
        }
        let moved = shape.moved(offset);
        cache[slot] = Some((p, shape.clone(), moved.clone()));
        moved
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FastOverlap {
    Inside,
    Outside,
    Boundary,
}

/// Exact zero-allocation classification of `shape.moved(offset).join_is_not_empty(from_box(bounds), AND)`.
/// Returns `Inside` only when some box overlaps `bounds` by strictly more than `2 * COLLISION_EPSILON`
/// on all three axes, `Outside` when every box touches or misses `bounds` on some axis
/// (zero shared volume, the same fact the caller's overall-bounds precheck relies on;
/// or `bounds` is degenerate), and `Boundary` only for a positive overlap inside the
/// microscopic `(0, 2e-7]` band on some axis, so the caller falls back to the exact
/// `VoxelShape::join_is_not_empty` path.
#[inline]
fn fast_box_overlap(shape: &VoxelShape, offset: Vec3, bounds: Aabb) -> FastOverlap {
    const EPS: f64 = 2.0 * COLLISION_EPSILON;
    let bmin = bounds.min_position();
    let bmax = bounds.max_position();
    if bmax.x - bmin.x < COLLISION_EPSILON
        || bmax.y - bmin.y < COLLISION_EPSILON
        || bmax.z - bmin.z < COLLISION_EPSILON
    {
        return FastOverlap::Outside;
    }
    let mut boundary = false;
    for b in shape.boxes() {
        let lo = b.min_position();
        let hi = b.max_position();
        let ox = (hi.x + offset.x).min(bmax.x) - (lo.x + offset.x).max(bmin.x);
        if ox <= 0.0 {
            continue;
        }
        let oy = (hi.y + offset.y).min(bmax.y) - (lo.y + offset.y).max(bmin.y);
        if oy <= 0.0 {
            continue;
        }
        let oz = (hi.z + offset.z).min(bmax.z) - (lo.z + offset.z).max(bmin.z);
        if oz <= 0.0 {
            continue;
        }
        if ox > EPS && oy > EPS && oz > EPS {
            return FastOverlap::Inside;
        }
        boundary = true;
    }
    if boundary {
        FastOverlap::Boundary
    } else {
        FastOverlap::Outside
    }
}

pub struct BlockCollisionScan<'w, 'c, W: BlockCollisionWorld> {
    world: &'w mut W,
    context: CollisionContext<'c>,
    bounds: Aabb,
    /// `Shapes.create(box)`, built the first time a block's shape is not
    /// the unit cube (finite bounds always make one).
    entity_shape: Option<VoxelShape>,
    only_suffocating: bool,
    /// A boolean collision query does not need translated full-cube geometry.
    presence_only: bool,
    start: BlockPos,
    sizes: [usize; 3],
    index: usize,
    /// The cell at `index`, relative to `start` (x fastest, then y, then z).
    cursor: [usize; 3],
    count: usize,
    budget: usize,
    /// The last cell's chunk and its section's facts: the cells of a row in one chunk share
    /// them, so most cells need one comparison.
    here: Option<(W::Chunk, SectionFacts)>,
    /// The `here` before, with `missing_stays`: a row across a chunk border goes back and forth
    /// between the two.
    there: Option<(W::Chunk, SectionFacts)>,
    /// The chunk and facts of sections cells were in. A box across a
    /// chunk border goes back and forth between two columns on every row,
    /// so one remembered section is asked again at
    /// each crossing; a wider box cycles through more columns than `here`
    /// and `there` hold, and remembering the chunk with its section's facts
    /// keeps each of those columns from being asked for again on every row.
    /// A section is remembered only in an empty slot or one whose chunk
    /// row the cursor has passed and never returns to (`at.z` only grows):
    /// replacing live sections in turn would evict every section of a
    /// cycle wider than the cache before its next row, re-asking for all
    /// of them on every row, while keeping the sections that fit lets
    /// those rows hit and only the sections that never fit are re-asked.
    sections: [Option<(W::Chunk, SectionFacts)>; REACH_SECTIONS],
    /// Chunk columns reported missing, remembered under the same rule,
    /// with `missing_stays`: a sweep over unloaded chunks crosses the same
    /// missing columns on every row, and asking again has no effect.
    missing: [Option<ChunkPos>; REACH_SECTIONS],
    /// `missing_chunks_stay_missing`, asked once.
    missing_stays: bool,
    failed: bool,
}
impl<'w, 'c, W: BlockCollisionWorld> BlockCollisionScan<'w, 'c, W> {
    /// Finite bounds and a positive-Java-int candidate volume are supported.
    /// Budget counts every cursor cell, including skipped corners. After an error
    /// iteration terminates; already performed queries are not rolled back.
    pub fn new(
        world: &'w mut W,
        context: CollisionContext<'c>,
        bounds: Aabb,
        only_suffocating: bool,
        candidate_budget: usize,
    ) -> Result<Self, CollisionScanError<W::Error>> {
        let (start, sizes, count) = cells(bounds).map_err(|error| match error {
            CellError::InvalidBounds => CollisionScanError::InvalidBounds,
            CellError::TooLarge => CollisionScanError::TooLarge,
        })?;
        let missing_stays = world.missing_chunks_stay_missing();
        Ok(Self {
            world,
            context,
            bounds,
            entity_shape: None,
            only_suffocating,
            presence_only: false,
            start,
            sizes: sizes.map(|s| s as usize),
            index: 0,
            cursor: [0; 3],
            count,
            budget: candidate_budget,
            here: None,
            there: None,
            sections: [None; REACH_SECTIONS],
            missing: [None; REACH_SECTIONS],
            missing_stays,
            failed: false,
        })
    }

    /// Boolean collision query with the same cursor, budget, and callback order
    /// as the ordinary iterator. Avoid constructing translated geometry for a
    /// full collision cube, since the caller only needs to know whether one exists.
    pub fn any_collision(
        world: &'w mut W,
        context: CollisionContext<'c>,
        bounds: Aabb,
        only_suffocating: bool,
        candidate_budget: usize,
    ) -> Result<bool, CollisionScanError<W::Error>> {
        let mut scan = Self::new(world, context, bounds, only_suffocating, candidate_budget)?;
        scan.presence_only = true;
        Ok(scan.find_next()?.is_some())
    }

    /// The cells after the current one (cell `x` of its row, block x `block_x`) that are in the
    /// same row and chunk, never more than the budget has left: what can be passed at once.
    fn rest_in_chunk(&self, x: usize, block_x: i32) -> usize {
        (self.sizes[0] - 1 - x)
            .min(15 - (block_x & 15) as usize)
            .min(self.budget.saturating_sub(self.index))
    }

    /// The chunk and section facts of a cell in another chunk or section than the last one's;
    /// None in a missing chunk.
    fn enter(
        &mut self,
        at: ChunkPos,
        section_y: i32,
    ) -> Result<Option<(W::Chunk, SectionFacts)>, CollisionScanError<W::Error>> {
        if self.missing_stays
            && let Some((chunk, facts)) = self.there
            && facts.at == at
            && facts.section_y == section_y
        {
            std::mem::swap(&mut self.here, &mut self.there);
            return Ok(Some((chunk, facts)));
        }
        let here_elsewhere = !matches!(self.here, Some((_, facts)) if facts.at == at);
        if self.missing_stays && here_elsewhere && self.missing.contains(&Some(at)) {
            // A column already reported missing stays missing: it is not
            // asked for again when a later row cycles back to it. `here`
            // stays, as no cell of the missing column matches it.
            return Ok(None);
        }
        // One pass over the remembered sections finds both this section's
        // facts, if it was entered before, and the first remembered chunk
        // of its column. A remembered section keeps its chunk and facts:
        // neither is asked for again when a later row cycles back to it.
        // Without the stability promise nothing is remembered, so
        // there is nothing to find and the pass is skipped.
        let mut remembered = None;
        if self.missing_stays {
            for &(chunk, facts) in self.sections.iter().flatten() {
                if facts.at != at {
                    continue;
                }
                if facts.section_y == section_y {
                    // Another section of `here`'s own column keeps `here`'s
                    // chunk handle; any other column takes the remembered
                    // one. Either way no provider query is made.
                    let chunk = match self.here {
                        Some((here_chunk, here_facts)) if here_facts.at == at => here_chunk,
                        _ => chunk,
                    };
                    self.there = self.here;
                    self.here = Some((chunk, facts));
                    return Ok(Some((chunk, facts)));
                }
                if remembered.is_none() {
                    remembered = Some(chunk);
                }
            }
        }
        let chunk = match self.here {
            Some((chunk, facts)) if facts.at == at => chunk,
            _ => match remembered {
                // Another section of this column was entered before, so its
                // chunk is already known; only the new section's facts are
                // asked below.
                Some(chunk) => chunk,
                None => match self
                    .world
                    .collision_chunk(at)
                    .map_err(CollisionScanError::World)?
                {
                    Some(chunk) => chunk,
                    None => {
                        // Vanilla forgets its chunk after a missing one and asks for it again. With
                        // `missing_stays` asking has no effect: `here` stays, as no cell of the
                        // missing chunk matches it, and the column is remembered
                        // above if a slot is empty or its chunk row is passed.
                        if self.missing_stays {
                            if let Some(slot) = self
                                .missing
                                .iter_mut()
                                .find(|slot| slot.is_none_or(|column| column.z < at.z))
                            {
                                *slot = Some(at);
                            }
                        } else {
                            self.here = None;
                        }
                        return Ok(None);
                    }
                },
            },
        };
        let facts = self.section_facts(at, chunk, section_y)?;
        self.there = self.here;
        self.here = Some((chunk, facts));
        Ok(Some((chunk, facts)))
    }

    /// Ask the world for a section's facts and remember them if a slot is
    /// empty or its chunk row is passed. The sole caller, `enter`, has
    /// already established that the section is not remembered (with the
    /// stability promise) or that nothing is
    /// remembered (without it), so this never re-asks for a remembered
    /// section. Facts are remembered across re-entries only when the world
    /// promises its chunks stay as they are for the whole scan
    /// (`missing_chunks_stay_missing`); without that promise a section
    /// entered again may have gained or lost blocks since the last entry,
    /// so its facts are asked again, as vanilla re-asks for the chunk
    /// itself. Reusing the stale facts would skip the section's cells (or
    /// its outer layer) on the strength of an answer the world no longer
    /// gives.
    fn section_facts(
        &mut self,
        at: ChunkPos,
        chunk: W::Chunk,
        section_y: i32,
    ) -> Result<SectionFacts, CollisionScanError<W::Error>> {
        let empty = self
            .world
            .section_is_empty(chunk, section_y)
            .map_err(CollisionScanError::World)?;
        let reaches = !empty
            && self
                .world
                .may_reach_out(chunk, section_y)
                .map_err(CollisionScanError::World)?;
        let facts = SectionFacts {
            at,
            section_y,
            empty,
            reaches,
        };
        if self.missing_stays
            && let Some(slot) = self
                .sections
                .iter_mut()
                .find(|slot| slot.is_none_or(|(_, held)| held.at.z < at.z))
        {
            *slot = Some((chunk, facts));
        }
        Ok(facts)
    }

    /// Move the cursor `n` cells further along its row; `n` must not pass
    /// the row's end.
    fn skip(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let [width, height, _] = self.sizes;
        self.index += n;
        self.cursor[0] += n;
        if self.cursor[0] == width {
            self.cursor[0] = 0;
            self.cursor[1] += 1;
            if self.cursor[1] == height {
                self.cursor[1] = 0;
                self.cursor[2] += 1;
            }
        }
    }

    /// Vanilla's exact `joinIsNotEmpty(moved, Shapes.create(bounds), AND)`
    /// for the microscopic boundary band `fast_box_overlap` cannot decide.
    fn join_hits(
        &mut self,
        moved: &VoxelShape,
    ) -> Result<bool, CollisionScanError<W::Error>> {
        let entity_shape = match &self.entity_shape {
            Some(shape) => shape,
            None => self.entity_shape.insert(
                VoxelShape::from_box(self.bounds).map_err(CollisionScanError::Shape)?,
            ),
        };
        Ok(!moved.is_empty()
            && moved
                .join_is_not_empty(entity_shape, ShapeOp::AND)
                .map_err(CollisionScanError::Shape)?)
    }

    fn find_next(&mut self) -> Result<Option<BlockCollisionHit>, CollisionScanError<W::Error>> {
        while self.index < self.count {
            if self.index >= self.budget {
                return Err(CollisionScanError::VisitBudget);
            }
            let [width, height, depth] = self.sizes;
            let relative = self.cursor;
            self.index += 1;
            self.cursor[0] += 1;
            if self.cursor[0] == width {
                self.cursor[0] = 0;
                self.cursor[1] += 1;
                if self.cursor[1] == height {
                    self.cursor[1] = 0;
                    self.cursor[2] += 1;
                }
            }
            // How many of the cell's three coordinates lie on the box's outer layer.
            let kind = usize::from(relative[0] == 0 || relative[0] == width - 1)
                + usize::from(relative[1] == 0 || relative[1] == height - 1)
                + usize::from(relative[2] == 0 || relative[2] == depth - 1);
            if kind == 3 {
                continue;
            }
            let p = self
                .start
                .offset(relative[0] as i32, relative[1] as i32, relative[2] as i32);
            let chunk_position = p.chunk();
            let section_y = p.y >> 4;
            let (chunk, facts) = match self.here {
                Some((chunk, facts))
                    if facts.at == chunk_position && facts.section_y == section_y =>
                {
                    (chunk, facts)
                }
                _ => match self.enter(chunk_position, section_y)? {
                    Some(here) => here,
                    None => {
                        // A chunk that stays missing has nothing in the rest of the row's cells
                        // in it: they are passed at once, as a section without blocks is below.
                        if self.missing_stays {
                            let rest = self.rest_in_chunk(relative[0], p.x);
                            self.skip(rest);
                        }
                        continue;
                    }
                },
            };
            // A section whose blocks have no collision shape gives nothing for any cell in it,
            // inner or outer: the rest of the row in it is passed at once (never beyond the
            // budget, which still ends the scan where it would have). A far move's sweep is
            // mostly sky and chunks not loaded.
            if facts.empty {
                let rest = self.rest_in_chunk(relative[0], p.x);
                self.skip(rest);
                continue;
            }
            // An outer cell only counts for a block reaching out of its own
            // cell: most sections hold none, so their outer cells go unread
            // (the result is the same, with a fifth of the block reads for a
            // mob's box).
            if kind != 0 && !facts.reaches {
                // On a row along the box's bottom, top or sides every
                // cell is outer: the rest of it in this chunk is passed
                // at once (never beyond the budget, which still ends the
                // scan where it would have).
                if relative[1] == 0
                    || relative[1] == height - 1
                    || relative[2] == 0
                    || relative[2] == depth - 1
                {
                    let rest = self.rest_in_chunk(relative[0], p.x);
                    self.skip(rest);
                }
                continue;
            }
            let block = self
                .world
                .collision_block(chunk, p)
                .map_err(CollisionScanError::World)?;
            // A cell that cannot hit (outer layer without a large shape /
            // moving piston, or an empty shape) is passed before the
            // suffocating query: that query may itself resolve a dynamic
            // shape and fail, and its failure must not abort a scan over a
            // block that could never contribute a hit.
            if kind == 1 && !block.large_collision_shape || kind == 2 && !block.moving_piston {
                continue;
            }
            if block.empty_shape {
                continue;
            }
            if self.only_suffocating
                && !self
                    .world
                    .is_suffocating(chunk, block, p)
                    .map_err(CollisionScanError::World)?
            {
                continue;
            }
            let shape = self
                .world
                .context_shape(block, p, &self.context)
                .map_err(CollisionScanError::World)?;
            let offset = Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z));
            let moved = if shape.is_block() {
                // Vanilla `BlockCollisions` special-cases `Shapes.block()`:
                // it tests plain `box.intersects(posX, posY, posZ, posX + 1,
                // posY + 1, posZ + 1)`, NOT the
                // `joinIsNotEmpty(shape, Shapes.create(bounds), AND)` used
                // for every other shape below. So a full cube is hit even
                // by a box thinner than COLLISION_EPSILON on an axis (whose
                // `Shapes.create` is empty) or grazing it by less than
                // COLLISION_EPSILON (whose join the merger collapses),
                // as long as the strict AABB intersection holds.
                if !self.bounds.intersects_corners(
                    offset,
                    Vec3::new(offset.x + 1.0, offset.y + 1.0, offset.z + 1.0),
                ) {
                    continue;
                }
                if self.presence_only {
                    VoxelShape::block()
                } else {
                    shape.moved(offset)
                }
            } else {
                // Shapes whose overall bounds miss the box share no volume
                // with it: joinIsNotEmpty(AND) is false without moving
                // them. A single-box shape skips that precheck: it only
                // recomputes the one box `fast_box_overlap` is about to
                // classify, which already answers Outside for a touch, a
                // miss, and degenerate bounds alike. Multi-box shapes keep
                // it, so a miss does not walk every box.
                if shape.boxes().len() != 1
                    && !shape
                        .bounds()
                        .is_some_and(|b| b.move_by(offset).intersects(self.bounds))
                {
                    continue;
                }
                match fast_box_overlap(&shape, offset, self.bounds) {
                    FastOverlap::Outside => continue,
                    FastOverlap::Inside => {
                        if self.presence_only {
                            VoxelShape::block()
                        } else {
                            moved_shape(p, offset, &shape)
                        }
                    }
                    FastOverlap::Boundary => {
                        let moved = moved_shape(p, offset, &shape);
                        if !self.join_hits(&moved)? {
                            continue;
                        }
                        if self.presence_only {
                            VoxelShape::block()
                        } else {
                            moved
                        }
                    }
                }
            };
            return Ok(Some(BlockCollisionHit {
                position: p,
                shape: moved,
            }));
        }
        Ok(None)
    }
}
impl<W: BlockCollisionWorld> Iterator for BlockCollisionScan<'_, '_, W> {
    type Item = Result<BlockCollisionHit, CollisionScanError<W::Error>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.find_next() {
            Ok(hit) => hit.map(Ok),
            Err(error) => {
                self.failed = true;
                Some(Err(error))
            }
        }
    }
}
impl<W: BlockCollisionWorld> std::iter::FusedIterator for BlockCollisionScan<'_, '_, W> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Kind {
        Full,
        Slab,
        /// Shape reaching a block past its own cell on every axis.
        Oversized,
    }

    #[derive(Clone, Copy)]
    struct Cell {
        at: BlockPos,
        kind: Kind,
        large: bool,
        moving_piston: bool,
        suffocating: bool,
    }

    impl Cell {
        fn new(at: BlockPos, kind: Kind) -> Self {
            Self {
                at,
                kind,
                large: false,
                moving_piston: false,
                suffocating: false,
            }
        }
    }

    #[derive(Default)]
    struct World {
        cells: Vec<Cell>,
        missing: bool,
        empty_sections: bool,
        reads: Vec<BlockPos>,
        chunk_calls: usize,
        shape_calls: usize,
        fail_block: bool,
        fail_chunk: bool,
        fail_shape: bool,
        no_reach: bool,
        vanilla_reask: bool,
        /// Section 0 reports empty on its first query only, then populated:
        /// a section that gains blocks while a scan is elsewhere.
        empty_first_section_zero: bool,
        section_zero_queries: usize,
        section_queries: usize,
        suffocating_calls: usize,
        suffocating_error_at: Option<BlockPos>,
    }

    impl World {
        fn cell(&self, at: BlockPos) -> Option<Cell> {
            self.cells.iter().find(|cell| cell.at == at).copied()
        }
    }

    impl BlockCollisionWorld for World {
        type Error = &'static str;
        type Chunk = ();

        fn collision_chunk(
            &mut self,
            _position: ChunkPos,
        ) -> Result<Option<Self::Chunk>, Self::Error> {
            self.chunk_calls += 1;
            if self.fail_chunk {
                return Err("chunk query failed");
            }
            Ok((!self.missing).then_some(()))
        }

        fn collision_block(
            &mut self,
            _chunk: Self::Chunk,
            position: BlockPos,
        ) -> Result<CollisionBlock, Self::Error> {
            self.reads.push(position);
            if self.fail_block {
                return Err("block read failed");
            }
            let cell = self.cell(position);
            Ok(CollisionBlock {
                state: BlockStateId(1),
                large_collision_shape: cell.is_some_and(|cell| cell.large),
                moving_piston: cell.is_some_and(|cell| cell.moving_piston),
                empty_shape: cell.is_none(),
            })
        }

        fn is_suffocating(
            &mut self,
            _chunk: Self::Chunk,
            _block: CollisionBlock,
            position: BlockPos,
        ) -> Result<bool, Self::Error> {
            self.suffocating_calls += 1;
            if self.suffocating_error_at == Some(position) {
                return Err("suffocating query failed");
            }
            Ok(self.cell(position).is_some_and(|cell| cell.suffocating))
        }

        fn context_shape(
            &mut self,
            _block: CollisionBlock,
            position: BlockPos,
            _context: &CollisionContext<'_>,
        ) -> Result<VoxelShape, Self::Error> {
            self.shape_calls += 1;
            if self.fail_shape {
                return Err("shape query failed");
            }
            Ok(match self.cell(position).map(|cell| cell.kind) {
                Some(Kind::Full) => VoxelShape::block(),
                Some(Kind::Slab) => VoxelShape::from_box(Aabb::new(
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(1.0, 0.5, 1.0),
                ))
                .expect("slab"),
                Some(Kind::Oversized) => VoxelShape::from_box(Aabb::new(
                    Vec3::new(-1.0, -1.0, -1.0),
                    Vec3::new(2.0, 2.0, 2.0),
                ))
                .expect("oversized"),
                None => VoxelShape::empty(),
            })
        }

        fn may_reach_out(
            &mut self,
            _chunk: Self::Chunk,
            _section_y: i32,
        ) -> Result<bool, Self::Error> {
            Ok(!self.no_reach)
        }

        fn section_is_empty(
            &mut self,
            _chunk: Self::Chunk,
            section_y: i32,
        ) -> Result<bool, Self::Error> {
            self.section_queries += 1;
            if self.empty_first_section_zero && section_y == 0 {
                self.section_zero_queries += 1;
                return Ok(self.section_zero_queries == 1);
            }
            Ok(self.empty_sections)
        }

        fn missing_chunks_stay_missing(&self) -> bool {
            !self.vanilla_reask
        }
    }

    fn bounds(min: [f64; 3], max: [f64; 3]) -> Aabb {
        Aabb::new(
            Vec3::new(min[0], min[1], min[2]),
            Vec3::new(max[0], max[1], max[2]),
        )
    }

    /// A box inside block (0, 0, 0): the scan walks (-1..=1) on every axis.
    fn unit_bounds() -> Aabb {
        bounds([0.2, 0.2, 0.2], [0.8, 0.8, 0.8])
    }

    fn hits(world: &mut World, bounds: Aabb, only_suffocating: bool) -> Vec<BlockPos> {
        BlockCollisionScan::new(
            world,
            CollisionContext::empty(false),
            bounds,
            only_suffocating,
            1_000_000,
        )
        .expect("scan")
        .map(|hit| hit.expect("hit").position)
        .collect()
    }

    #[test]
    fn cursor_order_and_outer_layer_kinds() {
        let mut corner = Cell::new(BlockPos::new(-1, -1, -1), Kind::Oversized);
        corner.large = true;
        corner.moving_piston = true;
        let mut edge_not_piston = Cell::new(BlockPos::new(-1, -1, 0), Kind::Oversized);
        edge_not_piston.large = true;
        let mut edge_piston = Cell::new(BlockPos::new(1, 1, 0), Kind::Oversized);
        edge_piston.moving_piston = true;
        let face_not_large = Cell::new(BlockPos::new(-1, 0, 0), Kind::Oversized);
        let mut face_large = Cell::new(BlockPos::new(1, 0, 0), Kind::Oversized);
        face_large.large = true;
        let inner = Cell::new(BlockPos::new(0, 0, 0), Kind::Oversized);
        let mut world = World {
            cells: vec![
                corner,
                edge_not_piston,
                edge_piston,
                face_not_large,
                face_large,
                inner,
            ],
            ..World::default()
        };

        // x fastest, then y, then z; corners never read, edges need a moving
        // piston, faces need a large collision shape.
        assert_eq!(
            hits(&mut world, unit_bounds(), false),
            [
                BlockPos::new(0, 0, 0),
                BlockPos::new(1, 0, 0),
                BlockPos::new(1, 1, 0),
            ]
        );
        assert!(!world.reads.contains(&BlockPos::new(-1, -1, -1)));
    }

    #[test]
    fn thin_bounds_hit_only_a_full_cube() {
        // `Shapes.create(bounds)` is empty below COLLISION_EPSILON on an
        // axis, so vanilla's join is empty for a partial shape; but the
        // `Shapes.block()` shortcut tests plain `box.intersects(...)`, so
        // the same thin box still hits a full cube it strictly overlaps.
        for kind in [Kind::Full, Kind::Slab] {
            let mut world = World {
                cells: vec![Cell::new(BlockPos::new(0, 0, 0), kind)],
                ..World::default()
            };
            let thin = bounds([0.2, 0.2, 0.2], [0.2 + 5.0e-8, 0.8, 0.8]);
            let expected: &[BlockPos] = if kind == Kind::Full {
                &[BlockPos::new(0, 0, 0)]
            } else {
                &[]
            };
            assert_eq!(hits(&mut world, thin, false), expected, "{kind:?}");
            assert_eq!(
                BlockCollisionScan::any_collision(
                    &mut world,
                    CollisionContext::empty(false),
                    thin,
                    false,
                    1_000_000,
                )
                .expect("any_collision"),
                kind == Kind::Full,
                "{kind:?}"
            );
            // The same block is hit by an ordinary box.
            assert_eq!(
                hits(&mut world, unit_bounds(), false),
                [BlockPos::new(0, 0, 0)],
                "{kind:?}"
            );
        }
    }

    #[test]
    fn sub_epsilon_overlap_hits_only_a_full_cube() {
        // The merger collapses an overlap of at most COLLISION_EPSILON on
        // an axis: a box grazing a slab by 5e-8 joins empty with it, while
        // 1.5e-7 of overlap is a real hit. A full cube takes vanilla's
        // `box.intersects(...)` shortcut instead, so even the 5e-8 graze
        // hits it.
        for kind in [Kind::Full, Kind::Slab] {
            let mut world = World {
                cells: vec![Cell::new(BlockPos::new(0, 0, 0), kind)],
                ..World::default()
            };
            let top = if kind == Kind::Full { 1.0 } else { 0.5 };
            let grazing = bounds([0.2, top - 5.0e-8, 0.2], [0.8, top + 0.6, 0.8]);
            let expected: &[BlockPos] = if kind == Kind::Full {
                &[BlockPos::new(0, 0, 0)]
            } else {
                &[]
            };
            assert_eq!(hits(&mut world, grazing, false), expected, "{kind:?}");
            assert_eq!(
                BlockCollisionScan::any_collision(
                    &mut world,
                    CollisionContext::empty(false),
                    grazing,
                    false,
                    1_000_000,
                )
                .expect("any_collision"),
                kind == Kind::Full,
                "{kind:?}"
            );
            let overlapping = bounds([0.2, top - 1.5e-7, 0.2], [0.8, top + 0.6, 0.8]);
            assert_eq!(
                hits(&mut world, overlapping, false),
                [BlockPos::new(0, 0, 0)],
                "{kind:?}"
            );
        }
    }

    #[test]
    fn only_suffocating_budget_and_scan_cells() {
        assert_eq!(scan_cells(unit_bounds()), Some(27));

        let mut world = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            ..World::default()
        };
        assert!(hits(&mut world, unit_bounds(), true).is_empty());
        world.cells[0].suffocating = true;
        assert_eq!(
            hits(&mut world, unit_bounds(), true),
            [BlockPos::new(0, 0, 0)]
        );

        // One cell short of the cursor: the hit is yielded, then the budget
        // error terminates iteration exactly once.
        let mut scan = BlockCollisionScan::new(
            &mut world,
            CollisionContext::empty(false),
            unit_bounds(),
            false,
            26,
        )
        .expect("scan");
        assert_eq!(
            scan.next().expect("hit").expect("ok").position,
            BlockPos::new(0, 0, 0)
        );
        assert!(matches!(
            scan.next(),
            Some(Err(CollisionScanError::VisitBudget))
        ));
        assert!(scan.next().is_none());
    }

    #[test]
    fn missing_chunks_and_empty_sections_are_not_read() {
        let wide = bounds([0.2, 0.2, 0.2], [2.8, 0.8, 0.8]);
        let mut missing = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            missing: true,
            ..World::default()
        };
        assert!(hits(&mut missing, wide, false).is_empty());
        assert!(missing.reads.is_empty());
        assert!(missing.chunk_calls < scan_cells(wide).expect("cells"));

        let mut empty = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            empty_sections: true,
            ..World::default()
        };
        assert!(hits(&mut empty, wide, false).is_empty());
        assert!(empty.reads.is_empty());
    }

    #[test]
    fn chunk_columns_are_asked_once_across_rows_with_stability_promise() {
        // Five chunk columns (block x -1..=49) cycled through on every one
        // of the nine rows: `here`/`there` alone hold only the last two, so
        // without remembering each column the world is asked for the other
        // three again on every row. With `missing_chunks_stay_missing`
        // (the test world's default) each column is asked exactly once,
        // present or missing, and the hits are unchanged.
        let wide = bounds([0.2, 1.2, 1.2], [48.8, 1.8, 1.8]);

        let mut present = World {
            cells: vec![
                Cell::new(BlockPos::new(0, 1, 1), Kind::Full),
                Cell::new(BlockPos::new(40, 1, 1), Kind::Full),
            ],
            ..World::default()
        };
        assert_eq!(
            hits(&mut present, wide, false),
            [BlockPos::new(0, 1, 1), BlockPos::new(40, 1, 1)]
        );
        assert_eq!(present.chunk_calls, 5);

        let mut missing = World {
            cells: vec![Cell::new(BlockPos::new(0, 1, 1), Kind::Full)],
            missing: true,
            ..World::default()
        };
        assert!(hits(&mut missing, wide, false).is_empty());
        assert!(missing.reads.is_empty());
        assert_eq!(missing.chunk_calls, 5);

        // Crossing into a second section of columns already entered asks
        // only the new sections' facts, not for their chunks again: four
        // columns, two sections each, four chunk queries in all. Each of
        // the eight (column, section) pairs is asked for its facts exactly
        // once across all twelve rows, whether its cells are passed unread
        // (empty sections) or read one by one (populated sections): a
        // remembered section re-entered from another column, from the same
        // column's other section, or through `there` is never re-asked.
        let crossing = bounds([0.2, 15.2, 1.2], [32.8, 16.8, 1.8]);
        let mut sections = World {
            empty_sections: true,
            ..World::default()
        };
        assert!(hits(&mut sections, crossing, false).is_empty());
        assert!(sections.reads.is_empty());
        assert_eq!(sections.chunk_calls, 4);
        assert_eq!(sections.section_queries, 8);

        let mut populated = World::default();
        assert!(hits(&mut populated, crossing, false).is_empty());
        assert!(!populated.reads.is_empty());
        assert_eq!(populated.chunk_calls, 4);
        assert_eq!(populated.section_queries, 8);

        // Twelve columns (block x -1..=161) cycle wider than the eight
        // remembered sections: the sections that fit stay remembered, so
        // only the columns that never fit are re-asked on later rows.
        // Replacing live sections in turn instead evicted each column
        // before its next row and re-asked for nearly every column on
        // every row, present or missing alike.
        let wider = bounds([0.2, 1.2, 1.2], [160.8, 1.8, 1.8]);
        let mut present = World {
            cells: vec![
                Cell::new(BlockPos::new(0, 1, 1), Kind::Full),
                Cell::new(BlockPos::new(160, 1, 1), Kind::Full),
            ],
            ..World::default()
        };
        assert_eq!(
            hits(&mut present, wider, false),
            [BlockPos::new(0, 1, 1), BlockPos::new(160, 1, 1)]
        );
        assert_eq!(present.chunk_calls, 40);
        assert_eq!(present.section_queries, 40);

        let mut missing = World {
            cells: vec![Cell::new(BlockPos::new(0, 1, 1), Kind::Full)],
            missing: true,
            ..World::default()
        };
        assert!(hits(&mut missing, wider, false).is_empty());
        assert!(missing.reads.is_empty());
        assert_eq!(missing.chunk_calls, 40);
    }

    #[test]
    fn invalid_and_too_large_bounds_are_refused() {
        let mut world = World::default();
        let nan = bounds([f64::NAN, 0.0, 0.0], [1.0, 1.0, 1.0]);
        assert_eq!(scan_cells(nan), None);
        assert!(matches!(
            BlockCollisionScan::new(
                &mut world,
                CollisionContext::empty(false),
                nan,
                false,
                1_000_000,
            ),
            Err(CollisionScanError::InvalidBounds)
        ));

        let huge = bounds([-1.0e9, -1.0e9, -1.0e9], [1.0e9, 1.0e9, 1.0e9]);
        assert_eq!(scan_cells(huge), None);
        assert!(matches!(
            BlockCollisionScan::new(
                &mut world,
                CollisionContext::empty(false),
                huge,
                false,
                1_000_000,
            ),
            Err(CollisionScanError::TooLarge)
        ));

        // Finite bounds past either end of the i32 cursor domain: padding
        // must not wrap the cursor to the opposite side of the world.
        for outside in [
            bounds([3.0e9, 0.2, 0.2], [3.0e9 + 0.6, 0.8, 0.8]),
            bounds([-3.0e9 - 0.6, 0.2, 0.2], [-3.0e9, 0.8, 0.8]),
            bounds([0.2, 3.0e9, 0.2], [0.8, 3.0e9 + 0.6, 0.8]),
        ] {
            assert_eq!(scan_cells(outside), None);
            assert!(matches!(
                BlockCollisionScan::new(
                    &mut world,
                    CollisionContext::empty(false),
                    outside,
                    false,
                    1_000_000,
                ),
                Err(CollisionScanError::TooLarge)
            ));
        }
        assert!(world.reads.is_empty());
        assert_eq!(world.chunk_calls, 0);
    }

    #[test]
    fn world_error_terminates_iteration_and_empty_shapes_skip_shape_query() {
        // A provider error is yielded once; the fused iterator then ends
        // instead of re-querying the world on every poll.
        let mut failing = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            fail_block: true,
            ..World::default()
        };
        let mut scan = BlockCollisionScan::new(
            &mut failing,
            CollisionContext::empty(false),
            unit_bounds(),
            false,
            1_000_000,
        )
        .expect("scan");
        assert!(matches!(
            scan.next(),
            Some(Err(CollisionScanError::World("block read failed")))
        ));
        assert!(scan.next().is_none());
        assert!(scan.next().is_none());
        drop(scan);
        assert_eq!(failing.shape_calls, 0);

        // Zero budget refuses before reading any cell.
        let mut world = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            ..World::default()
        };
        assert!(matches!(
            BlockCollisionScan::any_collision(
                &mut world,
                CollisionContext::empty(false),
                unit_bounds(),
                false,
                0,
            ),
            Err(CollisionScanError::VisitBudget)
        ));
        assert!(world.reads.is_empty());

        // Empty-shape blocks (air) are skipped without a context-shape query.
        let mut air = World::default();
        assert!(hits(&mut air, unit_bounds(), false).is_empty());
        assert!(!air.reads.is_empty());
        assert_eq!(air.shape_calls, 0);
    }

    #[test]
    fn vanilla_missing_chunks_are_reasked_at_every_non_corner_cell() {
        // With `missing_chunks_stay_missing` false (the trait default) the
        // scan may not skip a missing chunk's row: it asks again at every
        // cell it does not skip as a corner (45 cells, 8 corners).
        let wide = bounds([0.2, 0.2, 0.2], [2.8, 0.8, 0.8]);
        assert_eq!(scan_cells(wide), Some(45));
        let mut world = World {
            missing: true,
            vanilla_reask: true,
            ..World::default()
        };
        assert!(hits(&mut world, wide, false).is_empty());
        assert!(world.reads.is_empty());
        assert_eq!(world.chunk_calls, 37);
    }

    #[test]
    fn section_facts_are_reasked_on_reentry_without_stability_promise() {
        // Without `missing_chunks_stay_missing` the world may change under
        // the scan: section 0 reports empty when the cursor first enters
        // it (z = 4 slice) and populated when the cursor returns to the
        // same chunk and section (z = 5 slice, after section 1). The
        // remembered empty answer must not skip the returning slice's
        // cells, or the full cube at (5, 15, 5) is never read.
        let crossing = bounds([5.2, 15.2, 5.2], [5.8, 16.8, 5.8]);
        let mut world = World {
            cells: vec![Cell::new(BlockPos::new(5, 15, 5), Kind::Full)],
            vanilla_reask: true,
            empty_first_section_zero: true,
            ..World::default()
        };
        assert_eq!(hits(&mut world, crossing, false), [BlockPos::new(5, 15, 5)]);
        // One query per z slice's entry into section 0 (z = 4, 5, 6).
        assert_eq!(world.section_zero_queries, 3);
    }

    #[test]
    fn domain_edge_bounds_still_scan() {
        // The last cells inside the domain still scan: the padded cursor
        // reaches exactly i32::MIN / i32::MAX without wrapping.
        assert_eq!(
            scan_cells(bounds(
                [2_147_483_646.2, 0.2, 0.2],
                [2_147_483_646.8, 0.8, 0.8]
            )),
            Some(27)
        );
        assert_eq!(
            scan_cells(bounds(
                [-2_147_483_646.8, 0.2, 0.2],
                [-2_147_483_646.2, 0.8, 0.8]
            )),
            Some(27)
        );
    }

    #[test]
    fn outer_cells_go_unread_when_no_section_reaches_out() {
        // The Bedrock movement adapter answers `may_reach_out` per section;
        // when it says no block reaches out of its cell, outer cells must
        // not even be read, while the inner hit still lands. Skipped cells
        // still count against the candidate budget.
        let mut face_large = Cell::new(BlockPos::new(1, 0, 0), Kind::Oversized);
        face_large.large = true;
        let cells = vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full), face_large];

        let mut reaching = World {
            cells: cells.clone(),
            ..World::default()
        };
        assert_eq!(
            hits(&mut reaching, unit_bounds(), false),
            [BlockPos::new(0, 0, 0), BlockPos::new(1, 0, 0)]
        );

        let mut contained = World {
            cells,
            no_reach: true,
            ..World::default()
        };
        assert_eq!(
            hits(&mut contained, unit_bounds(), false),
            [BlockPos::new(0, 0, 0)]
        );
        assert_eq!(contained.reads, [BlockPos::new(0, 0, 0)]);

        // The inner cell is cursor cell 14 of 27: a budget of 13 ends the
        // scan before it, even though every earlier cell was skipped
        // unread, and nothing was read on the way.
        let mut starved = World {
            cells: contained.cells.clone(),
            no_reach: true,
            ..World::default()
        };
        let mut scan = BlockCollisionScan::new(
            &mut starved,
            CollisionContext::empty(false),
            unit_bounds(),
            false,
            13,
        )
        .expect("scan");
        assert!(matches!(
            scan.next(),
            Some(Err(CollisionScanError::VisitBudget))
        ));
        assert!(scan.next().is_none());
        drop(scan);
        assert!(starved.reads.is_empty());
    }

    #[test]
    fn any_collision_honours_only_suffocating() {
        // The boolean query behind `no_world_collision`, in its
        // suffocating-only mode: a colliding but non-suffocating block
        // (slab or full cube) does not count until the provider calls it
        // suffocating.
        for kind in [Kind::Full, Kind::Slab] {
            let mut world = World {
                cells: vec![Cell::new(BlockPos::new(0, 0, 0), kind)],
                ..World::default()
            };
            let any = |world: &mut World, only_suffocating: bool| {
                BlockCollisionScan::any_collision(
                    world,
                    CollisionContext::empty(false),
                    unit_bounds(),
                    only_suffocating,
                    1_000_000,
                )
                .expect("any_collision")
            };
            assert!(any(&mut world, false), "{kind:?}");
            assert!(!any(&mut world, true), "{kind:?}");
            world.cells[0].suffocating = true;
            assert!(any(&mut world, true), "{kind:?}");
        }
    }

    #[test]
    fn suffocating_query_skips_cells_that_cannot_hit() {
        // The face cell (1, 0, 0) is outer-layer without a large shape, so
        // it can never hit; the empty cells around the box cannot either.
        // A suffocating query that fails there (it may resolve a dynamic
        // shape) must not abort the scan, and only the inner hit's cell is
        // ever asked.
        let mut inner = Cell::new(BlockPos::new(0, 0, 0), Kind::Full);
        inner.suffocating = true;
        let mut face = Cell::new(BlockPos::new(1, 0, 0), Kind::Oversized);
        face.suffocating = true;
        let mut world = World {
            cells: vec![inner, face],
            suffocating_error_at: Some(BlockPos::new(1, 0, 0)),
            ..World::default()
        };
        assert_eq!(
            hits(&mut world, unit_bounds(), true),
            [BlockPos::new(0, 0, 0)]
        );
        assert_eq!(world.suffocating_calls, 1);
    }

    #[test]
    fn chunk_and_shape_errors_terminate_iteration() {
        // Like a block-read error, a chunk or shape provider error is
        // yielded once and the fused iterator then ends without
        // re-querying the world.
        let mut no_chunk = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            fail_chunk: true,
            ..World::default()
        };
        let mut scan = BlockCollisionScan::new(
            &mut no_chunk,
            CollisionContext::empty(false),
            unit_bounds(),
            false,
            1_000_000,
        )
        .expect("scan");
        assert!(matches!(
            scan.next(),
            Some(Err(CollisionScanError::World("chunk query failed")))
        ));
        assert!(scan.next().is_none());
        drop(scan);
        assert_eq!(no_chunk.chunk_calls, 1);
        assert!(no_chunk.reads.is_empty());

        let mut no_shape = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Full)],
            fail_shape: true,
            ..World::default()
        };
        let mut scan = BlockCollisionScan::new(
            &mut no_shape,
            CollisionContext::empty(false),
            unit_bounds(),
            false,
            1_000_000,
        )
        .expect("scan");
        assert!(matches!(
            scan.next(),
            Some(Err(CollisionScanError::World("shape query failed")))
        ));
        assert!(scan.next().is_none());
        assert!(scan.next().is_none());
        drop(scan);
        assert_eq!(no_shape.shape_calls, 1);
    }

    #[test]
    fn inline_single_cell_shape_does_not_evict_cached_multi_cell_shape() {
        // A multi-cell shape's moved form heap-allocates, so it is cached;
        // a single-cell shape whose moved form is stored inline must bypass
        // the cache instead of evicting it. At (0, 64, 0) the slab below is
        // inline (cube-like on x/z, past both face probes on y) even though
        // it sits on the x = 0 and z = 0 origin planes.
        let at = BlockPos::new(0, 64, 0);
        let offset = Vec3::new(0.0, 64.0, 0.0);
        let multi = VoxelShape::from_grid(
            [vec![0.0, 0.5, 1.0], vec![0.0, 0.5], vec![0.0, 1.0]],
            &[true, true],
        )
        .expect("multi-cell shape");
        let single = VoxelShape::from_grid(
            [vec![0.0, 1.0], vec![0.0, 0.5], vec![0.0, 1.0]],
            &[true],
        )
        .expect("single-cell shape");
        assert_eq!(single.sizes(), [1, 1, 1]);

        let moved_multi = moved_shape(at, offset, &multi);
        let moved_single = moved_shape(at, offset, &single);
        assert_eq!(
            moved_single.bounds(),
            Some(bounds([0.0, 64.0, 0.0], [1.0, 64.5, 1.0]))
        );
        // Same slot, same position: the multi-cell entry survived, so the
        // second move is the cached clone, not a fresh allocation.
        assert!(moved_shape(at, offset, &multi).same_identity(&moved_multi));

        // The same slab at the origin: its y interval [0, 0.5] contains the
        // lower face probe, but x and z are cube-like, so horizon-core
        // still stores the moved form inline and it must bypass the cache
        // instead of evicting the multi-cell shape at the same position.
        let origin = BlockPos::new(0, 0, 0);
        let zero = Vec3::new(0.0, 0.0, 0.0);
        let moved_origin_multi = moved_shape(origin, zero, &multi);
        assert_eq!(
            moved_shape(origin, zero, &single).bounds(),
            Some(bounds([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]))
        );
        assert!(moved_shape(origin, zero, &multi).same_identity(&moved_origin_multi));

        // A single-cell shape whose moved form does heap-allocate (here the
        // y interval contains a face probe while x is not cube-like) still
        // goes through the cache.
        let allocating_at = BlockPos::new(1, 0, 0);
        let allocating_offset = Vec3::new(1.0, 0.0, 0.0);
        let first = moved_shape(allocating_at, allocating_offset, &single);
        assert!(
            moved_shape(allocating_at, allocating_offset, &single).same_identity(&first)
        );
    }

    #[test]
    fn single_box_shape_touching_or_missing_bounds_does_not_hit() {
        // The single-box path skips the overall-bounds precheck and lets
        // `fast_box_overlap` decide alone: an exact touch or a separation
        // is still no hit (and no presence), while a real overlap hits.
        let mut world = World {
            cells: vec![Cell::new(BlockPos::new(0, 0, 0), Kind::Slab)],
            ..World::default()
        };
        for miss in [
            bounds([0.2, 0.5, 0.2], [0.8, 1.1, 0.8]),
            bounds([0.2, 0.6, 0.2], [0.8, 0.9, 0.8]),
            bounds([1.0, 0.2, 0.2], [1.6, 0.8, 0.8]),
        ] {
            assert!(hits(&mut world, miss, false).is_empty(), "{miss:?}");
            assert!(!BlockCollisionScan::any_collision(
                &mut world,
                CollisionContext::empty(false),
                miss,
                false,
                1_000_000,
            )
            .expect("any_collision"));
        }
        assert_eq!(
            hits(&mut world, bounds([0.2, 0.4, 0.2], [0.8, 0.9, 0.8]), false),
            [BlockPos::new(0, 0, 0)]
        );
    }

    #[test]
    fn touching_or_separated_box_is_outside_without_boundary_fallback() {
        // A box that only touches `bounds`, or misses it by less than the
        // boundary band, shares no volume with it: `Outside`, so the caller
        // never builds the moved shape or runs the exact join for it (the
        // multi-box case the overall-bounds precheck cannot decide, e.g. an
        // entity in a stair notch touching both boxes). A positive overlap
        // inside the band still falls back.
        let half = VoxelShape::from_grid(
            [vec![0.0, 0.5, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
            &[true, false],
        )
        .expect("half shape");
        let zero = Vec3::new(0.0, 0.0, 0.0);
        for min_x in [0.5, 0.5 + 5.0e-8] {
            assert!(
                matches!(
                    fast_box_overlap(&half, zero, bounds([min_x, 0.2, 0.2], [0.9, 0.8, 0.8])),
                    FastOverlap::Outside
                ),
                "min_x {min_x}"
            );
        }
        assert!(matches!(
            fast_box_overlap(
                &half,
                zero,
                bounds([0.5 - 5.0e-8, 0.2, 0.2], [0.9, 0.8, 0.8])
            ),
            FastOverlap::Boundary
        ));
    }
}
