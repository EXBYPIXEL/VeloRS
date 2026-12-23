//! Neighbor-derived water/lava currents and falling-fluid wall deflection.
//!
//! Production owner of the current vector: `flow_at` is reached per mob
//! tick via `entity_fluid::bedrock_immersion` (Bedrock adapter) and via
//! `registry_fluid` / client `pushing_flow`; its vector is accumulated
//! into the entity velocity push. Block/fluid classification is supplied
//! by those adapters through `FluidFlowWorld`; this module owns only the
//! neighbour-height arithmetic and the falling wall test. `solid_face`
//! has no caller outside this module and stays private.
use crate::fluid::{FluidKind, FluidState};
use horizon_core::{
    geometry::{Direction, Vec3},
    position::BlockPos,
};

pub trait FluidFlowWorld {
    type Error;
    type Block: Copy;
    fn fluid(&mut self, position: BlockPos) -> Result<FluidState, Self::Error>;
    fn block(&mut self, position: BlockPos) -> Result<Self::Block, Self::Error>;
    /// Resolved BLOCKS_FLUID_FLOW tag membership for the captured state.
    fn blocks_fluid_flow(&self, state: Self::Block) -> bool;
    /// Actual IceBlock class membership, including its subclasses.
    fn is_ice_class(&self, state: Self::Block) -> bool;
    fn is_face_sturdy(
        &mut self,
        state: Self::Block,
        position: BlockPos,
        direction: Direction,
    ) -> Result<bool, Self::Error>;
}
/// Native wall test reads both block and fluid before any early return. The
/// supplied direction runs from the fluid toward the neighbour cell, so the
/// sturdy face under test is that cell's face turned back toward the fluid:
/// the opposite direction, as in Horizon's `isSolidFace`.
fn solid_face<W: FluidFlowWorld>(
    world: &mut W,
    kind: FluidKind,
    position: BlockPos,
    direction: Direction,
) -> Result<bool, W::Error> {
    let block = world.block(position)?;
    let fluid = world.fluid(position)?;
    solid_face_of(world, kind, position, direction, Some(block), fluid)
}
/// `solid_face` on a cell whose fluid is already read: `flow_at`'s
/// falling scan reuses the neighbour cells its horizontal scan just read
/// instead of reading them again (on the Bedrock caller every re-read
/// rebuilds the whole cell: name, `liquid_depth` parse and collision
/// lookup, per mob tick). `block` is `None` when the horizontal scan
/// never needed it; it is still read here before the same-family and
/// `Up` early returns, because the native wall test reads the block
/// state before either return — skipping it would silently swallow a
/// block-read failure (e.g. an unregistered state id on the registry
/// caller) that Horizon propagates, and report a current instead.
fn solid_face_of<W: FluidFlowWorld>(
    world: &mut W,
    kind: FluidKind,
    position: BlockPos,
    direction: Direction,
    block: Option<W::Block>,
    fluid: FluidState,
) -> Result<bool, W::Error> {
    let block = match block {
        Some(block) => block,
        None => world.block(position)?,
    };
    if fluid.kind().same_family(kind) {
        return Ok(false);
    }
    if direction == Direction::Up {
        return Ok(true);
    }
    if world.is_ice_class(block) {
        return Ok(false);
    }
    world.is_face_sturdy(block, position, direction.opposite())
}
fn affects_flow(kind: FluidKind, neighbor_kind: FluidKind) -> bool {
    neighbor_kind == FluidKind::Empty || neighbor_kind.same_family(kind)
}
// Flow heights come from `FluidState::own_height`, the single owner
// of the canonicalization (empty = 0, source/falling = full cell,
// flowing amount saturates into 1..=8). A local copy lived here
// and could drift from `fluid.rs` silently; do not re-add one.
/// Scan order is north, east, south, west; each entry carries its
/// unit offset so the per-neighbour loop does not re-derive it from
/// `Direction::normal` (a match plus an array) on every mob tick.
const HORIZONTAL: [(Direction, i32, i32); 4] = [
    (Direction::North, 0, -1),
    (Direction::East, 1, 0),
    (Direction::South, 0, 1),
    (Direction::West, -1, 0),
];
/// The height differences and directional products round as f32 before being
/// accumulated in f64. Falling currents normalize before and after the Y push.
pub fn flow_at<W: FluidFlowWorld>(
    world: &mut W,
    state: FluidState,
    position: BlockPos,
) -> Result<Vec3, W::Error> {
    let kind = state.kind();
    if kind == FluidKind::Empty {
        return Ok(Vec3::ZERO);
    }
    // The centre height is loop-invariant, and `own_height` divides
    // by nine: computing it once here saves up to three f32 divisions
    // (and the source/falling canonicalization match) per flow query,
    // which runs per mob tick. The value is bit-identical to the
    // per-neighbour calls it replaces.
    let own_height = state.own_height();
    // Canonical fullness, decided once: a full centre and a full
    // neighbour share the exact full-cell height, whatever their
    // kinds/amounts/flags, so the scan below can skip their zero
    // difference (and reuse this height over a full drop) without
    // another `own_height` canonicalization per such cell.
    let own_full = state.is_full();
    // Falling is a flowing-state property: a source kind carrying the
    // flag (hand-built/serde, as with the empty kind above) is the
    // canonical non-falling source `depth`/`own_height` already read,
    // so it must not take the wall-deflection scan a source never has.
    // Decided before the scan because it also gates the neighbour
    // stores below.
    let falling = state.falling() && !state.is_source();
    let mut x = 0.0;
    let mut z = 0.0;
    // Neighbour cells as read here, reused by the falling scan below so
    // no cell is read twice for one flow query. Only that scan reads
    // them, so a non-falling query — the common per-mob-tick case —
    // does not even initialize the arrays: zeroing four
    // `Option<Block>` slots (the Bedrock block cell is the wide one)
    // plus the fluid/position slots per query was dead work there.
    // Their positions ride along so the falling scan does not
    // recompute the checked offsets it just derived; a position slot
    // stays `None` exactly where the scan below must skip.
    let mut neighbors = falling.then(|| ([FluidState::EMPTY; 4], [None; 4], [None; 4]));
    for (slot, (_direction, dx, dz)) in HORIZONTAL.into_iter().enumerate() {
        // `BlockPos::offset` wraps, as vanilla's does: at an `i32`
        // edge the east/west/north/south neighbour would wrap to the
        // opposite edge and that unrelated cell's fluid would pull
        // (or push) this current. There is no cell past the edge, so
        // it contributes nothing — the same guard `height_at` puts
        // on the cell above at `y == i32::MAX`. The falling scan
        // below skips the same slot, so its default empty slot is
        // never wall-tested against the wrapped cell either.
        let Some(p) = position
            .x
            .checked_add(dx)
            .zip(position.z.checked_add(dz))
            .map(|(x, z)| BlockPos::new(x, position.y, z))
        else {
            continue;
        };
        let neighbor = world.fluid(p)?;
        if let Some((neighbor_fluid, _, neighbor_pos)) = &mut neighbors {
            neighbor_fluid[slot] = neighbor;
            neighbor_pos[slot] = Some(p);
        }
        // A neighbour in the identical state has the identical
        // `own_height`, so its difference is exactly zero and it
        // contributes nothing — the uniform pool/flow case, per mob
        // tick. The same holds for any full neighbour beside a full
        // centre (a flowing-8 or falling cell beside a source, say):
        // both canonicalize to the full-cell height. Skipping either
        // here saves the `own_height` canonicalization (a division
        // by nine) per such neighbour; the falling store above
        // already happened, so the wall scan still sees this cell
        // exactly as before. The centre is non-empty here, so an
        // equal neighbour is never the empty/drop branch below, and
        // a full neighbour is never empty-kind (`is_full` excludes
        // it), so no drop pull is skipped either. An other-family
        // full neighbour contributed nothing anyway.
        if neighbor == state || (own_full && neighbor.is_full()) {
            continue;
        }
        // The kind is read once and decides both branches below:
        // by the `own_height` contract above, an empty cell's
        // height is exactly 0 and every non-empty cell's is at
        // least 1/9, so testing the kind replaces the old
        // `height == 0.0` / `height > 0.0` float gates and skips
        // the height canonicalization for empty cells entirely.
        let neighbor_kind = neighbor.kind();
        if !affects_flow(kind, neighbor_kind) {
            continue;
        }
        let mut difference = 0.0f32;
        if neighbor_kind == FluidKind::Empty {
            let block = world.block(p)?;
            if let Some((_, neighbor_block, _)) = &mut neighbors {
                neighbor_block[slot] = Some(block);
            }
            // At `y == i32::MIN` there is no cell below the empty
            // neighbour; the wrapping offset would read the drop at
            // `y == i32::MAX` and pull the current toward a fall
            // that is not there.
            if !world.blocks_fluid_flow(block) && p.y.checked_sub(1).is_some() {
                let below = world.fluid(p.offset(0, -1, 0))?;
                // Only a non-empty same-family cell below is a
                // drop; an empty one has height 0 and never pulled.
                let below_kind = below.kind();
                if below_kind != FluidKind::Empty && below_kind.same_family(kind) {
                    // An identical state below has the centre height
                    // already computed, as does any full cell below
                    // a full centre; reuse it instead of a second
                    // canonicalization/division. The drop formula
                    // itself is unchanged, so the pull stays exact.
                    let below_height = if below == state || (own_full && below.is_full()) {
                        own_height
                    } else {
                        below.own_height()
                    };
                    difference = own_height - (below_height - 0.8888889f32);
                }
            }
        } else {
            difference = own_height - neighbor.own_height();
        }
        if difference != 0.0 {
            // One axis is always zero for a horizontal neighbour:
            // accumulate only the axis that moves instead of a
            // multiply-add of ±0.0 on the other. The moving axis
            // keeps the exact f32 product-then-widen rounding.
            if dx != 0 {
                x += f64::from(dx as f32 * difference);
            } else {
                z += f64::from(dz as f32 * difference);
            }
        }
    }
    let mut result = Vec3::new(x, 0.0, z);
    if let Some((neighbor_fluid, neighbor_block, neighbor_pos)) = &neighbors {
        for (slot, (direction, _, _)) in HORIZONTAL.into_iter().enumerate() {
            // Past an `i32` edge there is no neighbour cell and so
            // no wall: that slot's cached position is `None`, and
            // skipping it keeps the horizontal scan's empty default
            // fluid slot from being wall-tested at the wrapped
            // position on the opposite edge.
            let Some(p) = neighbor_pos[slot] else {
                continue;
            };
            // Likewise the cell above the neighbour does not exist
            // at `y == i32::MAX`; its wrapping offset would deflect
            // the falling current off a wall at `y == i32::MIN`.
            // The same-level wall still short-circuits first, so the
            // above cell is read only when it can change the answer.
            let wall = solid_face_of(
                world,
                kind,
                p,
                direction,
                neighbor_block[slot],
                neighbor_fluid[slot],
            )? || match p.y.checked_add(1) {
                Some(_) => solid_face(world, kind, p.offset(0, 1, 0), direction)?,
                None => false,
            };
            if wall {
                result = result.normalize().add_vector(Vec3::new(0.0, -6.0, 0.0));
                break;
            }
        }
    }
    // Still fluid (the common mob-in-a-pool query) accumulates an
    // exact zero, whose normalize is ZERO by the length threshold;
    // returning it directly skips the square root. A falling
    // deflection has already made `result.y` nonzero above, so this
    // never swallows the downward push.
    if result.x == 0.0 && result.y == 0.0 && result.z == 0.0 {
        return Ok(Vec3::ZERO);
    }
    Ok(result.normalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Block flags: 1 = BLOCKS_FLUID_FLOW, 2 = IceBlock class, 4 = sturdy face.
    #[derive(Default)]
    struct World {
        cells: BTreeMap<(i32, i32, i32), (FluidState, u8)>,
        fluid_reads: usize,
        block_reads: usize,
        sturdy_dirs: Vec<Direction>,
        /// When set, the sturdy flag holds for this face only.
        sturdy_only: Option<Direction>,
        fail_block_at: Option<(i32, i32, i32)>,
    }
    impl World {
        fn put(&mut self, p: (i32, i32, i32), fluid: FluidState, flags: u8) {
            self.cells.insert(p, (fluid, flags));
        }
        fn cell(&self, p: BlockPos) -> (FluidState, u8) {
            self.cells
                .get(&(p.x, p.y, p.z))
                .copied()
                .unwrap_or((FluidState::EMPTY, 0))
        }
    }
    impl FluidFlowWorld for World {
        type Error = ();
        type Block = u8;
        fn fluid(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
            self.fluid_reads += 1;
            Ok(self.cell(p).0)
        }
        fn block(&mut self, p: BlockPos) -> Result<u8, Self::Error> {
            self.block_reads += 1;
            if self.fail_block_at == Some((p.x, p.y, p.z)) {
                return Err(());
            }
            Ok(self.cell(p).1)
        }
        fn blocks_fluid_flow(&self, s: u8) -> bool {
            s & 1 != 0
        }
        fn is_ice_class(&self, s: u8) -> bool {
            s & 2 != 0
        }
        fn is_face_sturdy(
            &mut self,
            s: u8,
            _p: BlockPos,
            d: Direction,
        ) -> Result<bool, Self::Error> {
            self.sturdy_dirs.push(d);
            Ok(s & 4 != 0 && self.sturdy_only.map_or(true, |only| only == d))
        }
    }

    fn flowing(amount: u8) -> FluidState {
        FluidState::new(FluidKind::FlowingWater, amount, false)
    }
    /// Source at origin ringed by sources, so only the east cell can pull.
    fn ringed() -> World {
        let mut w = World::default();
        for p in [(0, 64, 0), (-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, FluidState::WATER, 0);
        }
        w
    }

    #[test]
    fn empty_state_never_flows() {
        let mut w = World::default();
        let v = flow_at(&mut w, FluidState::EMPTY, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn current_runs_toward_the_shallower_neighbour() {
        let mut w = ringed();
        w.put((1, 64, 0), flowing(4), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn an_amount_above_eight_reads_as_a_full_cell_not_a_taller_one() {
        // Serde/cache amounts are unvalidated: amount 255 must saturate
        // to the full-cell height 8/9. Unclamped its height is 255/9 and
        // the east difference alone reverses the current westward.
        let mut w = ringed();
        w.put((1, 64, 0), flowing(u8::MAX), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        // The centre state saturates the same way: against a half-full
        // east neighbour it pulls exactly like a source does.
        w.put((1, 64, 0), flowing(4), 0);
        let v = flow_at(&mut w, flowing(u8::MAX), BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn flow_heights_canonicalize_unvalidated_amounts_at_both_ends() {
        // `FluidState::new` strips an empty state's amount and falling
        // flag, so only the serde form can carry the corrupt empty
        // state this branch exists for; building it with `new` would
        // silently test plain `EMPTY` instead. Pin the preserved
        // fields so the fixture cannot degrade that way again.
        let corrupt_empty: FluidState =
            serde_json::from_str(r#"{"kind":"Empty","amount":255,"falling":true}"#).unwrap();
        assert_eq!(corrupt_empty.amount(), u8::MAX);
        assert!(corrupt_empty.falling());
        assert_eq!(corrupt_empty.own_height(), 0.0);
        // As the centre state it still never flows: the empty return
        // precedes the falling wall scan, so no cell is even read.
        let mut w = World::default();
        let v = flow_at(&mut w, corrupt_empty, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (0, 0));
        assert_eq!(flowing(0).own_height(), 1.0 / 9.0);
        assert_eq!(
            FluidState::new(FluidKind::Water, 0, false).own_height(),
            8.0 / 9.0
        );
        // An empty-kind east neighbour carrying a corrupt amount is
        // still empty: the full cell below it pulls the current east
        // instead of the phantom height cancelling the difference.
        let mut w = ringed();
        w.put((1, 64, 0), corrupt_empty, 0);
        w.put((1, 63, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn a_falling_state_reads_as_a_full_cell_whatever_its_amount() {
        // Falling depths 8..=15 all decode to amount 8, but
        // `FluidState::new`/serde do not validate the amount a
        // falling state carries. Amount 4 must not read as a
        // half-height cell: as a neighbour it would pull a source
        // centre east, and as the centre it would cancel against
        // the half-full east neighbour instead of flowing to it.
        let falling = FluidState::new(FluidKind::FlowingWater, 4, true);
        assert_eq!(falling.own_height(), 8.0 / 9.0);
        let mut w = ringed();
        w.put((1, 64, 0), falling, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        w.put((1, 64, 0), flowing(4), 0);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn a_source_carrying_the_falling_flag_does_not_deflect_off_a_wall() {
        // `FluidState::new`/serde do not validate the flag a source
        // kind carries, but falling exists only on flowing states:
        // depth/height already read this as the plain full source, so
        // the east wall must not add the falling scan's downward push
        // (or even be sturdy-tested). The flowing counterpart in the
        // same fixture still deflects.
        let source = FluidState::new(FluidKind::Water, 8, true);
        assert!(source.is_source() && source.falling());
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, source, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert!(w.sturdy_dirs.is_empty(), "{:?}", w.sturdy_dirs);
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
    }

    #[test]
    fn a_drop_below_an_empty_neighbour_pulls_the_current() {
        let mut w = ringed();
        // East is empty at this level but full one block down: the
        // 0.8888889 offset makes that a pull, not a push back.
        w.put((1, 63, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99, "{v:?}");
        // A BLOCKS_FLUID_FLOW cell (ladder/sign class) hides the drop.
        w.put((1, 64, 0), FluidState::EMPTY, 1);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn a_drop_below_reads_the_below_cell_at_its_canonical_height() {
        // The below cell goes through the same canonical height as a
        // neighbour: amount 255 saturates to the full cell, so the
        // drop pulls east; unclamped its height (255/9) would make
        // the difference hugely negative and push the current west.
        let mut w = ringed();
        w.put((1, 63, 0), flowing(u8::MAX), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
        // Amount 0 saturates up to 1/9, still a real drop that pulls;
        // read as height zero it would fail the `height > 0` gate and
        // the ringed source would sit still.
        w.put((1, 63, 0), flowing(0), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn falling_fluid_deflects_down_off_a_wall_but_not_off_ice() {
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
        // IceBlock is never a solid face, however sturdy its shape is.
        w.put((1, 64, 0), FluidState::EMPTY, 2 | 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn falling_scan_reuses_the_neighbour_cells_already_read() {
        // East wall deflects the falling current. Fluid reads: the four
        // neighbours, the empty cell below the east wall, and the cell
        // above the north neighbour during the wall scan — no neighbour
        // fluid is read twice. Block reads: the east wall in the
        // horizontal scan (reused by the wall scan), the same-family
        // north neighbour in the wall scan (the native wall test reads
        // the block state before its same-family return), and that
        // above-north cell.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
        assert_eq!(w.fluid_reads, 6);
        assert_eq!(w.block_reads, 3);
    }

    #[test]
    fn a_block_read_failure_on_a_same_family_neighbour_propagates() {
        // The native wall test reads the block state before its
        // same-family early return, so a failing block read on the
        // same-family north neighbour surfaces from the falling scan
        // instead of being swallowed and the east wall deflecting.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        w.fail_block_at = Some((0, 64, -1));
        assert_eq!(flow_at(&mut w, falling, BlockPos::new(0, 64, 0)), Err(()));
    }

    #[test]
    fn solid_face_reads_family_then_up_then_ice() {
        let mut w = World::default();
        let p = BlockPos::new(1, 64, 0);
        w.put((1, 64, 0), FluidState::WATER, 4);
        assert!(!solid_face(&mut w, FluidKind::Water, p, Direction::East).unwrap());
        assert!(!solid_face(&mut w, FluidKind::Water, p, Direction::Up).unwrap());
        w.put((1, 64, 0), FluidState::EMPTY, 0);
        assert!(solid_face(&mut w, FluidKind::Water, p, Direction::Up).unwrap());
        assert!(!solid_face(&mut w, FluidKind::Water, p, Direction::East).unwrap());
    }

    #[test]
    fn a_taller_neighbour_pushes_the_current_back() {
        // Centre and three neighbours at amount 4 cancel out; the east
        // source is taller, so its difference is negative and the
        // current runs west, away from it.
        let mut w = World::default();
        for p in [(-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, flowing(4), 0);
        }
        w.put((1, 64, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, flowing(4), BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x < -0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn other_family_fluid_neither_pulls_nor_hides_a_drop() {
        // Lava beside water is not an affecting neighbour, and lava
        // below an empty east cell is not a drop the water falls to:
        // both leave the ringed source still.
        let lava = FluidState::new(FluidKind::Lava, 8, false);
        let mut w = ringed();
        w.put((1, 64, 0), lava, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        w.put((1, 64, 0), FluidState::EMPTY, 0);
        w.put((1, 63, 0), lava, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn falling_fluid_deflects_off_a_wall_above_the_neighbour() {
        // No same-level wall: the sturdy cell one above the east
        // neighbour still deflects, and the sturdy test is asked for
        // that cell's west face, the one turned toward the fluid —
        // a stair's east and west faces differ.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 0);
        w.put((1, 65, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
        assert_eq!(w.sturdy_dirs.last(), Some(&Direction::West));
    }

    #[test]
    fn falling_fluid_deflects_only_off_the_face_turned_toward_it() {
        // The east neighbour is a wall only through its west face,
        // the face the falling fluid actually meets. A block sturdy
        // solely on its east face (the far side, e.g. a stair facing
        // away) presents no wall to this fluid and must not deflect
        // it; asking for the scan direction instead of its opposite
        // inverts both outcomes.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        w.sturdy_only = Some(Direction::West);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
        w.sturdy_only = Some(Direction::East);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn falling_deflection_normalizes_before_the_downward_push() {
        // A weak north pull (source against amount 7, difference 1/9)
        // beside an east wall (a same-family cell is never a wall, so
        // pull and wall come from different neighbours): vanilla
        // normalizes the horizontal current to unit length before
        // adding (0,-6,0), so the final vector is (0,-6,-1)/sqrt(37)
        // however weak the pull was. Skipping the first normalize
        // would leave z near -0.018.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((0, 64, -1), flowing(7), 0);
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        let inv = 1.0 / 37.0f64.sqrt();
        assert!(v.x.abs() < 1e-9, "{v:?}");
        assert!((v.y + 6.0 * inv).abs() < 1e-9, "{v:?}");
        assert!((v.z + inv).abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn hoisted_centre_height_serves_drop_and_plain_neighbours_exactly() {
        // The centre height is computed once for the whole scan; pin
        // that both branches reading it still produce the exact
        // vector: east is an empty cell over a full drop (difference
        // 8/9) and north is amount 4 (difference 4/9 toward -z), so
        // the current is (2, 0, -1)/sqrt(5). Reads stay minimal:
        // four neighbours plus the cell below the east drop, and the
        // east block alone.
        let mut w = ringed();
        w.put((0, 64, -1), flowing(4), 0);
        w.put((1, 63, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        let inv = 1.0 / 5.0f64.sqrt();
        assert!((v.x - 2.0 * inv).abs() < 1e-6, "{v:?}");
        assert_eq!(v.y, 0.0);
        assert!((v.z + inv).abs() < 1e-6, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (5, 1));
    }

    #[test]
    fn still_fluid_returns_zero_without_extra_reads() {
        // A source ringed by sources accumulates an exact zero and
        // takes the no-normalize return: the vector is ZERO and the
        // scan read only the four neighbour fluids — no block, drop,
        // or wall reads sneak in. The falling counterpart in the
        // same still fixture still deflects off the east wall, so
        // the zero return never swallows the downward push.
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (4, 0));
        assert!(w.sturdy_dirs.is_empty(), "{:?}", w.sturdy_dirs);
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99, "{v:?}");
    }

    #[test]
    fn neighbour_cells_are_stored_only_for_the_falling_scan() {
        // East is an empty sturdy cell over a full drop. The
        // non-falling source is pulled east by the drop and never
        // wall-tests that cell: four neighbour fluids, the drop
        // below east, and the east block are all it reads. The
        // falling state in the same fixture still deflects off the
        // east wall, reusing the east fluid/block its horizontal
        // scan read — its only extra reads are the north neighbour's
        // block (read before the same-family return) and the cell
        // above north. Gating the stores on the wrong condition
        // breaks one side or the other: a falling scan left with the
        // empty initial slots re-reads the east block, and a
        // non-falling query taking the scan sturdy-tests the wall.
        let mut w = ringed();
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        w.put((1, 63, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (5, 1));
        assert!(w.sturdy_dirs.is_empty(), "{:?}", w.sturdy_dirs);
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        // Unit east current normalized, then (0,-6,0), normalized
        // again: (1,-6,0)/sqrt(37).
        let inv = 1.0 / 37.0f64.sqrt();
        assert!((v.x - inv).abs() < 1e-9, "{v:?}");
        assert!((v.y + 6.0 * inv).abs() < 1e-9, "{v:?}");
        assert!(v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (11, 4));
        assert_eq!(w.sturdy_dirs, [Direction::South, Direction::West]);
    }

    #[test]
    fn falling_wall_scan_uses_each_cached_neighbour_position_in_order() {
        // The falling scan reuses the neighbour positions the
        // horizontal scan cached, paired with their directions in
        // scan order. A sturdy empty north neighbour (over an empty
        // cell below, so no drop pull) deflects on the first slot:
        // its block is reused, the cell above it is never read, and
        // the sturdy test asks for its south face. Pairing a cached
        // position with the wrong direction, or rescanning out of
        // order, changes the read counts or the faces asked for.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = ringed();
        w.put((0, 64, -1), FluidState::EMPTY, 4);
        w.put((1, 64, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99 && v.x.abs() < 1e-9 && v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (5, 1));
        assert_eq!(w.sturdy_dirs, [Direction::South]);
        // With the wall only on the east slot, the scan first clears
        // the empty north neighbour and the cell above it (both
        // south-face tests) before the east wall's west face
        // deflects. Reads: four neighbours, the empty cells below
        // north and east, and above north; the north and east blocks
        // from the horizontal scan plus the above-north block.
        let mut w = ringed();
        w.put((0, 64, -1), FluidState::EMPTY, 0);
        w.put((1, 64, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.y < -0.99 && v.x.abs() < 1e-9 && v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (7, 3));
        assert_eq!(
            w.sturdy_dirs,
            [Direction::South, Direction::South, Direction::West]
        );
    }

    #[test]
    fn cells_past_an_i32_edge_never_pull_drop_or_deflect() {
        // `BlockPos::offset` wraps: without the checked offsets each
        // fixture below reads the cell on the opposite edge — a
        // shallower east neighbour at `x == i32::MIN`, a full drop
        // at `y == i32::MAX`, a sturdy wall above at `y == i32::MIN`
        // — and the still current moves. Past the edge there is no
        // cell, so every fixture stays still and the wrapped cell
        // is not even read.
        let mut w = World::default();
        for p in [
            (i32::MAX - 1, 64, 0),
            (i32::MAX, 64, 1),
            (i32::MAX, 64, -1),
        ] {
            w.put(p, FluidState::WATER, 0);
        }
        w.put((i32::MIN, 64, 0), flowing(4), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(i32::MAX, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (3, 0));
        // The falling scan skips the missing east slot too: a sturdy
        // wrapped east cell is no wall to deflect off.
        w.put((i32::MIN, 64, 0), FluidState::EMPTY, 4);
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let v = flow_at(&mut w, falling, BlockPos::new(i32::MAX, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));

        // Empty east neighbour at the bottom of the coordinate
        // range: no cell below it, so the full wrapped drop at the
        // top pulls nothing and is never read.
        let mut w = World::default();
        for p in [(-1, i32::MIN, 0), (0, i32::MIN, 1), (0, i32::MIN, -1)] {
            w.put(p, FluidState::WATER, 0);
        }
        w.put((1, i32::MAX, 0), FluidState::WATER, 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, i32::MIN, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (4, 1));

        // Falling at the top of the range: no cell above the empty
        // east neighbour, so the sturdy wrapped cell at the bottom
        // deflects nothing. Reads: four neighbours plus the drop
        // below east; the east block in the horizontal scan plus
        // the three same-family neighbours' blocks in the wall scan.
        let mut w = World::default();
        for p in [(-1, i32::MAX, 0), (0, i32::MAX, 1), (0, i32::MAX, -1)] {
            w.put(p, FluidState::WATER, 0);
        }
        w.put((1, i32::MIN, 0), FluidState::EMPTY, 4);
        let v = flow_at(&mut w, falling, BlockPos::new(0, i32::MAX, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (5, 4));
        assert_eq!(w.sturdy_dirs, [Direction::West]);
    }

    #[test]
    fn south_and_west_neighbours_pull_on_their_own_axes() {
        // The scan accumulates only the axis each neighbour moves:
        // shallower south (amount 4) and west (amount 4) neighbours
        // beside full north/east sources pull the centre source
        // equally toward -x and +z, (-1, 0, 1) / sqrt(2) — a
        // swapped or sign-flipped axis in the single-axis
        // accumulation turns this diagonal. Reads stay the four
        // neighbour fluids alone.
        let mut w = World::default();
        w.put((0, 64, -1), FluidState::WATER, 0);
        w.put((1, 64, 0), FluidState::WATER, 0);
        w.put((0, 64, 1), flowing(4), 0);
        w.put((-1, 64, 0), flowing(4), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        let inv = 1.0 / 2.0f64.sqrt();
        assert!((v.x + inv).abs() < 1e-9, "{v:?}");
        assert_eq!(v.y, 0.0);
        assert!((v.z - inv).abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (4, 0));
    }

    #[test]
    fn identical_neighbours_contribute_nothing_but_still_wall_test() {
        // Neighbours in the identical state as the centre are
        // skipped without an `own_height` division: their
        // difference is exactly zero. A uniform flowing ring stays
        // still on the four neighbour reads alone, and a shallower
        // north neighbour beside identical east/south/west cells
        // still pulls exactly north — the skip swallows neither
        // the other neighbours nor their accumulation.
        let mut w = World::default();
        for p in [(1, 64, 0), (-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, flowing(4), 0);
        }
        let v = flow_at(&mut w, flowing(4), BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (4, 0));
        w.put((0, 64, -1), flowing(1), 0);
        let v = flow_at(&mut w, flowing(4), BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.z < -0.99 && v.x.abs() < 1e-9 && v.y == 0.0, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (8, 0));
        // The identical state below an empty east neighbour reuses
        // the centre height in the drop formula: the pull east is
        // the full 0.8888889 offset, not zero.
        let mut w = World::default();
        for p in [(-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, flowing(4), 0);
        }
        w.put((1, 63, 0), flowing(4), 0);
        let v = flow_at(&mut w, flowing(4), BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (5, 1));
        // Falling centre ringed by identical falling neighbours:
        // the horizontal skip must not hide those cells from the
        // wall scan, which still reads each neighbour's block
        // (before its same-family return) and the cell above it.
        // No wall anywhere, so the current stays still.
        let falling = FluidState::new(FluidKind::FlowingWater, 8, true);
        let mut w = World::default();
        for p in [(1, 64, 0), (-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, falling, 0);
        }
        let v = flow_at(&mut w, falling, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (8, 8));
    }

    #[test]
    fn full_neighbours_beside_a_full_centre_contribute_nothing() {
        // Non-identical full states canonicalize to the centre
        // source's full-cell height, so their difference is exactly
        // zero and the scan skips their `own_height` division: a
        // source ringed by flowing-8, falling amount-4, an
        // over-full amount-255, and a source carrying the falling
        // flag stays still on the four neighbour reads alone. The
        // skip must not swallow a real pull beside them, nor the
        // drop under an empty neighbour (an empty-kind cell is
        // never full, however corrupt its amount/flag).
        let mut w = World::default();
        w.put((0, 64, -1), flowing(8), 0);
        w.put(
            (1, 64, 0),
            FluidState::new(FluidKind::FlowingWater, 4, true),
            0,
        );
        w.put((0, 64, 1), flowing(u8::MAX), 0);
        w.put((-1, 64, 0), FluidState::new(FluidKind::Water, 8, true), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        assert_eq!((w.fluid_reads, w.block_reads), (4, 0));
        // A shallower south neighbour beside full east/west/north
        // cells still pulls exactly south.
        w.put((0, 64, 1), flowing(4), 0);
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.z > 0.99 && v.x.abs() < 1e-9 && v.y == 0.0, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (8, 0));
        // A full-but-not-identical cell below an empty east
        // neighbour reuses the centre height in the drop formula:
        // the pull east is the full 0.8888889 offset, not zero.
        let mut w = World::default();
        for p in [(-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, flowing(8), 0);
        }
        w.put(
            (1, 63, 0),
            FluidState::new(FluidKind::FlowingWater, 4, true),
            0,
        );
        let v = flow_at(&mut w, FluidState::WATER, BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x > 0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
        assert_eq!((w.fluid_reads, w.block_reads), (5, 1));
        // A non-full centre gets no such skip: a full east
        // neighbour is taller and pushes the current west.
        let mut w = World::default();
        for p in [(-1, 64, 0), (0, 64, 1), (0, 64, -1)] {
            w.put(p, flowing(4), 0);
        }
        w.put((1, 64, 0), flowing(8), 0);
        let v = flow_at(&mut w, flowing(4), BlockPos::new(0, 64, 0)).unwrap();
        assert!(v.x < -0.99 && v.y == 0.0 && v.z.abs() < 1e-9, "{v:?}");
    }
}
