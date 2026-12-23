//! `PortalShape`: the obsidian frame search used by nether portal blocks.
//!
//! Horizon copy first: the frame search below is Horizon's
//! `PortalShape.findAnyShape` ordering and bounds. Bedrock
//! harmonization is only the plain-name boundary at the bottom
//! (`minecraft:portal`, obsidian frame, air/fire interior); it runs
//! the same copied search instead of keeping a second frame scanner
//! in the Bedrock server.
use super::{LevelAccess, Sim};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos, random::RandomSource};

const MIN_WIDTH: i32 = 2;
const MAX_WIDTH: i32 = 21;
const MIN_HEIGHT: i32 = 3;
const MAX_HEIGHT: i32 = 21;

/// The result of `PortalShape.findAnyShape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalShape {
    pub x_axis: bool,
    pub right: Direction,
    pub bottom_left: BlockPos,
    pub width: i32,
    pub height: i32,
    pub portal_blocks: i32,
}

impl PortalShape {
    pub const fn is_valid(&self) -> bool {
        self.width >= MIN_WIDTH
            && self.width <= MAX_WIDTH
            && self.height >= MIN_HEIGHT
            && self.height <= MAX_HEIGHT
    }
    pub const fn is_complete(&self) -> bool {
        self.is_valid() && self.portal_blocks == self.width * self.height
    }
    /// Interior cells in Horizon's `createPortalBlocks` order
    /// (bottom row first, then upward; each row along `right`).
    pub fn cells(&self) -> Vec<BlockPos> {
        let mut cells = Vec::new();
        if !self.is_valid() {
            return cells;
        }
        cells.reserve((self.width * self.height) as usize);
        for h in 0..self.height {
            for w in 0..self.width {
                // A crafted/restored shape at the i32 edge must
                // not wrap its interior to the opposite side of
                // the world; no partial fill either.
                let Some(row) = checked_step(self.bottom_left, Direction::Up, h)
                else {
                    return Vec::new();
                };
                let Some(cell) = checked_step(row, self.right, w) else {
                    return Vec::new();
                };
                cells.push(cell);
            }
        }
        cells
    }
}

/// The three facts Horizon's portal search reads from a cell.
/// `Empty` is air/fire; portal blocks are also empty for shape
/// purposes but are counted separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PortalCell {
    Frame,
    Empty,
    Portal,
    Other,
}

impl PortalCell {
    const fn is_empty(self) -> bool {
        matches!(self, Self::Empty | Self::Portal)
    }
    const fn is_frame(self) -> bool {
        matches!(self, Self::Frame)
    }
}

/// Stepping without the wrapping `BlockPos::offset`: a probe past
/// the i32 edge is outside the world, never the far side of it.
fn checked_step(pos: BlockPos, dir: Direction, n: i32) -> Option<BlockPos> {
    let [dx, dy, dz] = dir.normal();
    Some(BlockPos::new(
        pos.x.checked_add(dx.checked_mul(n)?)?,
        pos.y.checked_add(dy.checked_mul(n)?)?,
        pos.z.checked_add(dz.checked_mul(n)?)?,
    ))
}

/// Preferred axis first, then the other; the one axis-order
/// owner for the Bedrock boundary and the registry simulation.
fn preferred_shape<F, P>(preferred_x_axis: bool, find: F, accept: P) -> Option<PortalShape>
where
    F: Fn(bool) -> PortalShape,
    P: Fn(&PortalShape) -> bool,
{
    [preferred_x_axis, !preferred_x_axis]
        .into_iter()
        .map(find)
        .find(|shape| accept(shape))
}

fn distance_until_edge_above_frame<F>(
    pos: BlockPos,
    dir: Direction,
    cell_at: &F,
) -> i32
where
    F: Fn(BlockPos) -> PortalCell,
{
    for width in 0..=MAX_WIDTH {
        let Some(at) = checked_step(pos, dir, width) else {
            return 0;
        };
        let cell = cell_at(at);
        if !cell.is_empty() {
            return if cell.is_frame() { width } else { 0 };
        }
        let below_is_frame = checked_step(at, Direction::Down, 1)
            .is_some_and(|below| cell_at(below).is_frame());
        if !below_is_frame {
            break;
        }
    }
    0
}

/// Horizon's `PortalShape.findAnyShape`, shared by the registry
/// simulation and the Bedrock name boundary so there is one frame
/// search owner.
fn find_shape_with<F>(
    pos: BlockPos,
    x_axis: bool,
    level_min_y: i32,
    cell_at: &F,
) -> PortalShape
where
    F: Fn(BlockPos) -> PortalCell,
{
    let right = if x_axis {
        Direction::West
    } else {
        Direction::South
    };
    let mut shape = PortalShape {
        x_axis,
        right,
        bottom_left: pos,
        width: 0,
        height: 0,
        portal_blocks: 0,
    };
    // calculateBottomLeft
    let min_y = level_min_y.max(pos.y.saturating_sub(MAX_HEIGHT));
    let mut start = pos;
    while start.y > min_y {
        let Some(below) = checked_step(start, Direction::Down, 1) else {
            break;
        };
        if !cell_at(below).is_empty() {
            break;
        }
        start = below;
    }
    let left = right.opposite();
    let edge = distance_until_edge_above_frame(start, left, cell_at) - 1;
    if edge < 0 {
        return shape;
    }
    let Some(bottom_left) = checked_step(start, left, edge) else {
        return shape;
    };
    shape.bottom_left = bottom_left;
    // calculateWidth
    let width = distance_until_edge_above_frame(shape.bottom_left, right, cell_at);
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
        return shape;
    }
    shape.width = width;
    // calculateHeight: getDistanceUntilTop counts portal blocks as it goes.
    let mut height = MAX_HEIGHT;
    // Probes past the i32 edge read as `Other`, never wrapped.
    let probe = |from: BlockPos, dir: Direction, n: i32| {
        checked_step(from, dir, n).map_or(PortalCell::Other, cell_at)
    };
    'rows: for h in 0..MAX_HEIGHT {
        let Some(row) = checked_step(shape.bottom_left, Direction::Up, h) else {
            height = h;
            break;
        };
        if !probe(row, right, -1).is_frame() || !probe(row, right, width).is_frame() {
            height = h;
            break;
        }
        for i in 0..width {
            let cell = probe(row, right, i);
            if !cell.is_empty() {
                height = h;
                break 'rows;
            }
            if cell == PortalCell::Portal {
                shape.portal_blocks += 1;
            }
        }
    }
    let has_top = checked_step(shape.bottom_left, Direction::Up, height)
        .is_some_and(|top| (0..width).all(|i| probe(top, right, i).is_frame()));
    shape.height = if (MIN_HEIGHT..=MAX_HEIGHT).contains(&height) && has_top {
        height
    } else {
        0
    };
    shape
}

/// Whether any face-neighbour is a frame block. Probes use
/// `checked_step`, not the wrapping neighbour offset: at the i32
/// edge the wrapped neighbour is the far side of the world, and
/// obsidian there must not make this cell a portal interior.
fn has_adjacent_frame<F>(pos: BlockPos, is_frame: F) -> bool
where
    F: Fn(BlockPos) -> bool,
{
    Direction::ALL
        .into_iter()
        .filter_map(|face| checked_step(pos, face, 1))
        .any(is_frame)
}

fn bedrock_portal_cell(name: &str) -> PortalCell {
    // Bare Bedrock names and the canonical `minecraft:` spelling
    // are the same block; a foreign namespace is never guessed to
    // be vanilla obsidian/air/fire/portal. The live name-with-state
    // spelling (`minecraft:portal[portal_axis=x]`,
    // `minecraft:fire[age=0]`) names the same block too — without
    // stripping it, a lit frame read as `Other` and never matched.
    let name = match name.split_once('[') {
        Some((head, state)) if state.len() > 1 && state.ends_with(']') => head,
        Some(_) => return PortalCell::Other,
        None => name,
    };
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    if bare.contains(':') {
        return PortalCell::Other;
    }
    match bare {
        "obsidian" => PortalCell::Frame,
        "portal" => PortalCell::Portal,
        "air" | "cave_air" | "void_air" | "fire" | "soul_fire" => {
            PortalCell::Empty
        }
        _ => PortalCell::Other,
    }
}

/// Bedrock boundary for Horizon's `findAnyShape`: the live server
/// stores canonical block names rather than registry state ids.
/// The ignition cell itself must be interior (air/fire/portal),
/// matching the Bedrock caller's contract; the frame search and
/// bounds are Horizon's copied search above.
pub fn bedrock_find_portal_shape<F>(
    pos: BlockPos,
    x_axis: bool,
    level_min_y: i32,
    name_at: F,
) -> PortalShape
where
    F: Fn(BlockPos) -> String,
{
    let cell_at = |at: BlockPos| bedrock_portal_cell(&name_at(at));
    if !cell_at(pos).is_empty() {
        return PortalShape {
            x_axis,
            right: if x_axis {
                Direction::West
            } else {
                Direction::South
            },
            bottom_left: pos,
            width: 0,
            height: 0,
            portal_blocks: 0,
        };
    }
    find_shape_with(pos, x_axis, level_min_y, &cell_at)
}

/// Bedrock boundary trying the preferred axis first, then the
/// other axis, returning the first valid Horizon shape. This is
/// the production ignition search; `portal_blocks` distinguishes
/// an already-lit frame from an empty one.
pub fn bedrock_find_portal_shape_preferred<F>(
    pos: BlockPos,
    preferred_x_axis: bool,
    level_min_y: i32,
    name_at: F,
) -> Option<PortalShape>
where
    F: Fn(BlockPos) -> String,
{
    preferred_shape(
        preferred_x_axis,
        |axis| bedrock_find_portal_shape(pos, axis, level_min_y, &name_at),
        |shape| shape.is_valid(),
    )
}

/// Bedrock boundary for Horizon's `findEmptyPortalShape`.
pub fn bedrock_find_empty_portal_shape<F>(
    pos: BlockPos,
    preferred_x_axis: bool,
    level_min_y: i32,
    name_at: F,
) -> Option<PortalShape>
where
    F: Fn(BlockPos) -> String,
{
    preferred_shape(
        preferred_x_axis,
        |axis| bedrock_find_portal_shape(pos, axis, level_min_y, &name_at),
        |shape| shape.is_valid() && shape.portal_blocks == 0,
    )
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    fn portal_frame(&self, state: BlockStateId) -> bool {
        let b = self.b;
        b.hot_tags
            .nether_portal_frame
            .as_deref()
            .is_some_and(|tag| b.in_set(state, tag))
    }
    fn portal_cell(&self, state: BlockStateId) -> PortalCell {
        let b = self.b;
        if self.portal_frame(state) {
            PortalCell::Frame
        } else if b.is_block(state, b.named.nether_portal) {
            PortalCell::Portal
        } else if b.is_air(state)
            || b.hot_tags
                .fire
                .as_deref()
                .is_some_and(|tag| b.in_set(state, tag))
        {
            PortalCell::Empty
        } else {
            PortalCell::Other
        }
    }
    /// `PortalShape.findAnyShape`.
    pub fn find_portal_shape(&self, pos: BlockPos, x_axis: bool) -> PortalShape {
        find_shape_with(pos, x_axis, self.level.min_y(), &|at| {
            self.portal_cell(self.state(at))
        })
    }
    /// `PortalShape.findEmptyPortalShape`: a valid frame holding no portal
    /// block yet, on the preferred axis first.
    pub fn find_empty_portal_shape(&self, pos: BlockPos, x_axis: bool) -> Option<PortalShape> {
        preferred_shape(
            x_axis,
            |axis| self.find_portal_shape(pos, axis),
            |shape| shape.is_valid() && shape.portal_blocks == 0,
        )
    }
    /// `PortalShape.createPortalBlocks`: fill the frame (flags 18).
    pub fn create_portal_blocks(&mut self, shape: &PortalShape) {
        let b = self.b;
        let base = b.default_of(b.named.nether_portal);
        let state = b
            .table
            .with_text(base, b.props.axis, if shape.x_axis { "x" } else { "z" })
            .unwrap_or(base);
        for at in shape.cells() {
            self.set_block(at, state, 18);
        }
    }
    /// `BaseFireBlock.canBePlacedAt(level, pos, forwardDirection)`: air where
    /// fire would survive, or the inside of an empty portal frame (vertical
    /// directions pick the frame axis with the level random).
    pub fn fire_can_be_placed_at(&mut self, pos: BlockPos, forward: Direction) -> bool {
        if !self.b.is_air(self.state(pos)) {
            return false;
        }
        if self.can_survive(self.fire_state_for(pos), pos) {
            return true;
        }
        // isPortal
        if !matches!(
            self.level.level_key(),
            super::LevelKey::OVERWORLD | super::LevelKey::NETHER
        ) {
            return false;
        }
        if has_adjacent_frame(pos, |at| self.portal_frame(self.state(at))) {
            // getCounterClockWise().getAxis(): north/south turn to X.
            let x_axis = match forward {
                Direction::North | Direction::South => true,
                Direction::West | Direction::East => false,
                Direction::Up | Direction::Down => {
                    self.random().next_int_bound(2).unwrap_or(0) == 0
                }
            };
            return self.find_empty_portal_shape(pos, x_axis).is_some();
        }
        false
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    use std::collections::HashMap;

    fn frame_world(x_axis: bool) -> HashMap<(i32, i32, i32), String> {
        let mut world = HashMap::new();
        for u in 9..=12 {
            for y in [63, 67] {
                let pos = if x_axis { (u, y, 20) } else { (20, y, u) };
                world.insert(pos, "minecraft:obsidian".to_string());
            }
        }
        for y in 64..=66 {
            for u in [9, 12] {
                let pos = if x_axis { (u, y, 20) } else { (20, y, u) };
                world.insert(pos, "obsidian".to_string());
            }
        }
        world
    }

    fn lookup(
        world: &HashMap<(i32, i32, i32), String>,
    ) -> impl Fn(BlockPos) -> String + '_ {
        move |pos| {
            world
                .get(&(pos.x, pos.y, pos.z))
                .cloned()
                .unwrap_or_else(|| "minecraft:air".to_string())
        }
    }

    #[test]
    fn bedrock_names_run_the_horizon_frame_search() {
        let mut world = frame_world(true);
        world.insert((10, 64, 20), "minecraft:cave_air".to_string());
        world.insert((11, 64, 20), "soul_fire".to_string());
        let shape = bedrock_find_empty_portal_shape(
            BlockPos::new(10, 66, 20),
            true,
            -64,
            lookup(&world),
        )
        .expect("empty x frame");
        assert_eq!(shape.bottom_left, BlockPos::new(11, 64, 20));
        assert_eq!(shape.right, Direction::West);
        assert_eq!((shape.width, shape.height, shape.portal_blocks), (2, 3, 0));
        assert_eq!(shape.cells().len(), 6);
        assert_eq!(shape.cells()[0], BlockPos::new(11, 64, 20));

        for pos in shape.cells() {
            world.insert((pos.x, pos.y, pos.z), "minecraft:portal".to_string());
        }
        let lit = bedrock_find_portal_shape_preferred(
            BlockPos::new(10, 64, 20),
            false,
            -64,
            lookup(&world),
        )
        .expect("preferred-axis fallback finds lit x frame");
        assert!(lit.is_complete());
        assert!(bedrock_find_empty_portal_shape(
            BlockPos::new(10, 64, 20),
            true,
            -64,
            lookup(&world),
        )
        .is_none());
    }

    #[test]
    fn bedrock_z_frame_and_foreign_names_are_strict() {
        let world = frame_world(false);
        let shape = bedrock_find_empty_portal_shape(
            BlockPos::new(20, 64, 10),
            false,
            0,
            lookup(&world),
        )
        .expect("empty z frame");
        assert_eq!(shape.bottom_left, BlockPos::new(20, 64, 10));
        assert_eq!(shape.right, Direction::South);

        let mut foreign = frame_world(true);
        foreign.insert((10, 63, 20), "custom:obsidian".to_string());
        assert!(bedrock_find_empty_portal_shape(
            BlockPos::new(10, 64, 20),
            true,
            -64,
            lookup(&foreign),
        )
        .is_none());
        assert!(!bedrock_find_portal_shape(
            BlockPos::new(9, 64, 20),
            true,
            -64,
            lookup(&world),
        )
        .is_valid());
    }

    #[test]
    fn bedrock_state_spellings_and_i32_edge_do_not_wrap() {
        // Name-with-state interior/frame cells are the same blocks.
        let mut world = frame_world(true);
        for pos in [(10, 64, 20), (11, 64, 20)] {
            world.insert(
                pos,
                "minecraft:portal[portal_axis=x]".to_string(),
            );
        }
        world.insert((10, 65, 20), "minecraft:fire[age=3]".to_string());
        let shape = bedrock_find_portal_shape(
            BlockPos::new(10, 64, 20),
            true,
            -64,
            lookup(&world),
        );
        assert!(shape.is_valid());
        assert_eq!(shape.portal_blocks, 2);
        // Malformed state suffix is not guessed vanilla.
        assert_eq!(
            bedrock_portal_cell("minecraft:obsidian["),
            PortalCell::Other
        );
        assert_eq!(
            bedrock_portal_cell("custom:portal[portal_axis=x]"),
            PortalCell::Other
        );

        // Probes at the i32 edge fail closed instead of wrapping
        // to the opposite side of the world.
        let probed = std::cell::RefCell::new(Vec::new());
        let edge = bedrock_find_portal_shape(
            BlockPos::new(i32::MIN, i32::MIN + 1, 20),
            true,
            i32::MIN,
            |pos| {
                probed.borrow_mut().push(pos);
                "minecraft:air".to_string()
            },
        );
        assert!(!edge.is_valid());
        assert!(probed.borrow().iter().all(|pos| pos.x < 0 && pos.y < 0));

        let wrapped = PortalShape {
            x_axis: true,
            right: Direction::West,
            bottom_left: BlockPos::new(i32::MIN, 64, 20),
            width: 2,
            height: 3,
            portal_blocks: 0,
        };
        assert!(wrapped.cells().is_empty());
    }

    #[test]
    fn adjacent_frame_probe_does_not_wrap_i32_edge() {
        // Obsidian only at the wrapped east neighbour (i32::MIN)
        // is on the far side of the world, not adjacent.
        let edge = BlockPos::new(i32::MAX, 64, 20);
        assert!(!has_adjacent_frame(edge, |at| {
            at == BlockPos::new(i32::MIN, 64, 20)
        }));
        // A real neighbour at the edge is still found, as is an
        // ordinary adjacent frame; a diagonal is not adjacent.
        assert!(has_adjacent_frame(edge, |at| {
            at == BlockPos::new(i32::MAX - 1, 64, 20)
        }));
        let pos = BlockPos::new(10, 64, 20);
        assert!(has_adjacent_frame(pos, |at| {
            at == BlockPos::new(10, 65, 20)
        }));
        assert!(!has_adjacent_frame(pos, |at| {
            at == BlockPos::new(11, 65, 20)
        }));
    }
}
