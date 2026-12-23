//! `SpeleothemBlock` growth (pointed dripstone, sulfur spikes) and
//! `PointedDripstoneBlock` fluid transfer into cauldrons and mud.
use super::{
    LevelAccess, LevelEvent, Sim,
    classes::Class,
    states::BlockId,
    update::{above, below, rel},
};
use crate::{fluid::FluidKind, registry::BlockStateId};
use horizon_core::{geometry::Direction, position::BlockPos};

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    fn speleothem_tag(&self, state: BlockStateId) -> bool {
        self.b
            .tag("minecraft:speleothems")
            .is_some_and(|tag| self.b.in_set(state, tag))
    }
    fn speleothem_with(&self, state: BlockStateId, direction: Direction) -> bool {
        self.speleothem_tag(state)
            && self.b.table.dir(state, self.b.props.vertical_direction) == Some(direction)
    }
    fn speleothem_is_tip(&self, state: BlockStateId, include_merged: bool) -> bool {
        if !self.speleothem_tag(state) {
            return false;
        }
        let thickness = self.b.table.text(state, self.b.props.thickness);
        thickness == "tip" || (include_merged && thickness == "tip_merge")
    }
    fn is_free_hanging_stalactite(&self, state: BlockStateId) -> bool {
        self.speleothem_with(state, Direction::Down)
            && self.b.table.text(state, self.b.props.thickness) == "tip"
            && !self.b.is_waterlogged(state)
    }
    /// `SpeleothemBlock.findBlockVertical`.
    fn find_block_vertical(
        &self,
        pos: BlockPos,
        up: bool,
        path: impl Fn(&Self, BlockPos, BlockStateId) -> bool,
        target: impl Fn(&Self, BlockStateId) -> bool,
        max_steps: i32,
    ) -> Option<BlockPos> {
        let mut current = pos;
        for _ in 1..max_steps {
            current = if up { above(current) } else { below(current) };
            let state = self.state(current);
            if target(self, state) {
                return Some(current);
            }
            if !self.is_inside_build_height(current.y) || !path(self, current, state) {
                return None;
            }
        }
        None
    }
    fn speleothem_find_tip(
        &self,
        state: BlockStateId,
        pos: BlockPos,
        max: i32,
        include_merged: bool,
    ) -> Option<BlockPos> {
        if self.speleothem_is_tip(state, include_merged) {
            return Some(pos);
        }
        let b = self.b;
        let direction = b
            .table
            .dir(state, b.props.vertical_direction)
            .unwrap_or(Direction::Up);
        let block = b.block(state);
        self.find_block_vertical(
            pos,
            direction == Direction::Up,
            |sim, _, s| {
                sim.b.is_block(s, block)
                    && sim.b.table.dir(s, sim.b.props.vertical_direction) == Some(direction)
            },
            |sim, s| sim.speleothem_is_tip(s, include_merged),
            max,
        )
    }
    /// `SpeleothemBlock.randomTick` (+ `PointedDripstoneBlock.maybeTransferFluid`).
    pub(crate) fn speleothem_random_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        if b.instance_of(state, Class::PointedDripstone) {
            let value = self.random().next_float();
            self.dripstone_transfer_fluid(state, pos, value);
        }
        let start = self.speleothem_with(state, Direction::Down)
            && !b.is_block(self.above_state(pos), b.block(state));
        if self.random().next_float() < 0.011_377_778 && start {
            self.speleothem_grow(state, pos);
        }
    }
    fn speleothem_grow(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let block = b.block(state);
        let data = b.data(state);
        let mut can_grow = data
            .link
            .is_some_and(|grow_on| b.is_block(self.above_state(pos), grow_on));
        if data.is(Class::PointedDripstone) {
            let fluid = b.fluid(self.state(pos.offset(0, 2, 0)));
            can_grow &= fluid.kind() == FluidKind::Water;
        }
        if !can_grow {
            return;
        }
        let max = if data.is(Class::SulfurSpike) { 2 } else { 7 };
        let Some(tip_pos) = self.speleothem_find_tip(state, pos, max, false) else {
            return;
        };
        let tip = self.state(tip_pos);
        if self.is_free_hanging_stalactite(tip) && self.speleothem_can_tip_grow(block, tip, tip_pos)
        {
            if self.random().next_boolean() {
                self.speleothem_grow_to(block, tip_pos, Direction::Down);
            } else {
                self.speleothem_grow_stalagmite_below(block, tip_pos);
            }
        }
    }
    fn speleothem_unmerged_tip(
        &self,
        block: BlockId,
        state: BlockStateId,
        direction: Direction,
    ) -> bool {
        self.speleothem_is_tip(state, false)
            && self.b.table.dir(state, self.b.props.vertical_direction) == Some(direction)
            && self.b.is_block(state, block)
    }
    fn speleothem_can_tip_grow(
        &self,
        block: BlockId,
        tip: BlockStateId,
        tip_pos: BlockPos,
    ) -> bool {
        let direction = self
            .b
            .table
            .dir(tip, self.b.props.vertical_direction)
            .unwrap_or(Direction::Up);
        let grow = self.rel_state(tip_pos, direction);
        if self.b.fluid(grow).kind() != FluidKind::Empty {
            false
        } else {
            self.b.is_air(grow) || self.speleothem_unmerged_tip(block, grow, direction.opposite())
        }
    }
    fn speleothem_create(
        &mut self,
        block: BlockId,
        pos: BlockPos,
        direction: Direction,
        thickness: &str,
    ) {
        let b = self.b;
        let state = b
            .table
            .set_dir(b.default_of(block), b.props.vertical_direction, direction);
        let state = b.table.set_text(state, b.props.thickness, thickness);
        let water = self.fluid_at(pos) == crate::fluid::FluidState::WATER
            || self.fluid_at(pos).kind() == FluidKind::Water;
        self.set_block_and_update(pos, b.table.set_bool(state, b.props.waterlogged, water));
    }
    fn speleothem_grow_to(&mut self, block: BlockId, from: BlockPos, direction: Direction) {
        let b = self.b;
        let target = rel(from, direction);
        let existing = self.state(target);
        if self.speleothem_unmerged_tip(block, existing, direction.opposite()) {
            let (stalactite, stalagmite) =
                if b.table.dir(existing, b.props.vertical_direction) == Some(Direction::Up) {
                    (above(target), target)
                } else {
                    (target, below(target))
                };
            self.speleothem_create(block, stalactite, Direction::Down, "tip_merge");
            self.speleothem_create(block, stalagmite, Direction::Up, "tip_merge");
        } else if b.is_air(existing) || b.is_block(existing, b.named.water) {
            self.speleothem_create(block, target, direction, "tip");
        }
    }
    fn speleothem_grow_stalagmite_below(&mut self, block: BlockId, from: BlockPos) {
        let b = self.b;
        let mut pos = from;
        for _ in 0..10 {
            pos = below(pos);
            let state = self.state(pos);
            if b.fluid(state).kind() != FluidKind::Empty {
                return;
            }
            if self.speleothem_unmerged_tip(block, state, Direction::Up)
                && self.speleothem_can_tip_grow(block, state, pos)
            {
                self.speleothem_grow_to(block, pos, Direction::Up);
                return;
            }
            if self.is_valid_speleothem_placement(block, pos, Direction::Up)
                && !self.is_water_at(below(pos))
            {
                self.speleothem_grow_to(block, below(pos), Direction::Up);
                return;
            }
            if b.data(b.default_of(block)).is(Class::PointedDripstone)
                && !self.dripstone_can_drip_through(state)
            {
                return;
            }
        }
    }
    /// `PointedDripstoneBlock.canDripThrough`.
    fn dripstone_can_drip_through(&self, state: BlockStateId) -> bool {
        let b = self.b;
        if b.is_air(state) {
            return true;
        }
        if b.solid_render(state) || b.fluid(state).kind() != FluidKind::Empty {
            return false;
        }
        // REQUIRED_SPACE_TO_DRIP_THROUGH_NON_SOLID_BLOCK = column(4, 0, 16).
        match b.collision_shape(state) {
            None => true,
            Some(shape) => {
                let column = horizon_core::geometry::VoxelShape::from_box(
                    horizon_core::geometry::Aabb::new(
                        horizon_core::geometry::Vec3::new(0.375, 0.0, 0.375),
                        horizon_core::geometry::Vec3::new(0.625, 1.0, 0.625),
                    ),
                );
                column.is_ok_and(|column| {
                    !column
                        .join_is_not_empty(shape, horizon_core::geometry::ShapeOp::AND)
                        .unwrap_or(true)
                })
            }
        }
    }
    /// `PointedDripstoneBlock.getFluidAboveStalactite`: (position above the
    /// root, fluid, state there).
    fn dripstone_fluid_above(
        &self,
        state: BlockStateId,
        pos: BlockPos,
    ) -> Option<(BlockPos, FluidKind, BlockStateId)> {
        let b = self.b;
        if !self.speleothem_with(state, Direction::Down) {
            return None;
        }
        let block = b.block(state);
        let direction = Direction::Down;
        let root = self.find_block_vertical(
            pos,
            true,
            |sim, _, s| {
                sim.b.is_block(s, block)
                    && sim.b.table.dir(s, sim.b.props.vertical_direction) == Some(direction)
            },
            |sim, s| !sim.b.is_block(s, block),
            11,
        )?;
        let above_pos = above(root);
        let above_state = self.state(above_pos);
        let fluid = if b.is_block(above_state, b.named.mud)
            && !self.level.dimension_type().water_evaporates
        {
            FluidKind::Water
        } else {
            b.fluid(above_state).kind()
        };
        Some((above_pos, fluid, above_state))
    }
    fn dripstone_transfer_fluid(&mut self, state: BlockStateId, pos: BlockPos, value: f32) {
        let b = self.b;
        if value > 0.175_781_25 {
            return;
        }
        if !self.speleothem_with(state, Direction::Down)
            || b.is_block(self.above_state(pos), b.block(state))
        {
            return;
        }
        let Some((source_pos, fluid, source_state)) = self.dripstone_fluid_above(state, pos) else {
            return;
        };
        let probability = match fluid {
            FluidKind::Water => 0.175_781_25,
            FluidKind::Lava => 0.058_593_75,
            _ => return,
        };
        if value >= probability {
            return;
        }
        let Some(tip) = self.speleothem_find_tip(state, pos, 11, false) else {
            return;
        };
        if b.is_block(source_state, b.named.mud) && fluid == FluidKind::Water {
            self.emit(LevelEvent::BlockEvent {
                pos: source_pos,
                state: source_state,
                kind: "push_entities_up",
            });
            let next = b.default_of(b.named.clay);
            self.set_block_and_update(source_pos, next);
            self.game_event_state(source_pos, "minecraft:block_change", next);
            self.level_event(1504, tip, 0);
        } else if let Some(cauldron) = self.dripstone_find_cauldron(tip, fluid) {
            self.level_event(1504, tip, 0);
            let delay = 50 + tip.y - cauldron.y;
            let block = b.block(self.state(cauldron));
            self.schedule_tick(cauldron, block, delay);
        }
    }
    fn cauldron_can_receive(&self, state: BlockStateId, fluid: FluidKind) -> bool {
        let b = self.b;
        let data = b.data(state);
        if data.is(Class::Cauldron) {
            true
        } else if data.is(Class::LayeredCauldron) {
            fluid == FluidKind::Water && b.is_block(state, b.named.water_cauldron)
        } else {
            false
        }
    }
    fn dripstone_find_cauldron(&self, tip: BlockPos, fluid: FluidKind) -> Option<BlockPos> {
        self.find_block_vertical(
            tip,
            false,
            |sim, _, s| sim.dripstone_can_drip_through(s),
            |sim, s| sim.cauldron_can_receive(s, fluid),
            11,
        )
    }
    /// `AbstractCauldronBlock.tick`: receive a drip from a stalactite above.
    pub(crate) fn cauldron_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let Some(tip) = self.find_block_vertical(
            pos,
            true,
            |sim, _, s| sim.dripstone_can_drip_through(s),
            |sim, s| sim.is_free_hanging_stalactite(s),
            11,
        ) else {
            return;
        };
        let tip_state = self.state(tip);
        let fluid = self
            .dripstone_fluid_above(tip_state, tip)
            .map(|(_, f, _)| f)
            .filter(|f| matches!(*f, FluidKind::Water | FluidKind::Lava))
            .unwrap_or(FluidKind::Empty);
        if fluid == FluidKind::Empty || !self.cauldron_can_receive(state, fluid) {
            return;
        }
        let data = b.data(state);
        if data.is(Class::Cauldron) {
            let (next, event) = if fluid == FluidKind::Water {
                (b.named.water_cauldron, 1047)
            } else {
                (b.named.lava_cauldron, 1046)
            };
            let to = if fluid == FluidKind::Water { 1 } else { 3 };
            if !self
                .level
                .allow_cauldron_level_change(pos, 0, to, "dripstone")
            {
                return;
            }
            self.set_block_and_update(pos, b.default_of(next));
            self.game_event(pos, "minecraft:block_change");
            self.level_event(event, pos, 0);
        } else if data.is(Class::LayeredCauldron) {
            let level = b.table.int(state, b.props.level);
            if level < 3 {
                if !self
                    .level
                    .allow_cauldron_level_change(pos, level, level + 1, "dripstone")
                {
                    return;
                }
                self.set_block_and_update(pos, b.table.set_int(state, b.props.level, level + 1));
                self.game_event(pos, "minecraft:block_change");
                self.level_event(1047, pos, 0);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Bedrock boundary (plain-data form of the Horizon copy above).
//
// The live Bedrock server has no Java registry bundle, so it cannot
// run `Sim::speleothem_random_tick` / `Sim::cauldron_tick` through
// the registry; instead the same decisions, probabilities, search
// bounds and write order run here over Bedrock cell facts the
// caller reads. This is the single owner: `src/block_tick.rs`
// only adapts cells/writes and schedules the cauldron tick, and
// `src/live48/speleothem.rs` only re-exports these names.
// Bedrock harmonisation: pointed cells carry `hanging` +
// `dripstone_thickness` (`merge`, not Java `tip_merge`; no
// waterlogged state, so a hanging tip is never waterlogged here),
// cauldron contents are Bedrock `fill_level` 0..=6 +
// `cauldron_liquid` (0 water, 1 lava, 2 powder snow): a water drip
// adds one Bedrock level, a lava drip fills an empty cauldron
// (Horizon Java: water layered +1 of 3, lava full). Drip-through
// collision shapes collapse to: air passes, solid/fluid/pointed
// blocks, other non-solid cells pass. Sulfur spikes have no
// Bedrock 1.21.50 counterpart, so only pointed dripstone is
// classified here.

/// One live cell in the terms level speleothem reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockSpeleothemCell {
    /// Short Bedrock name, no `minecraft:` prefix.
    pub name: String,
    pub hanging: bool,
    /// `dripstone_thickness` (`tip`/`merge`/`frustum`/..).
    pub thickness: Option<String>,
    pub fill_level: i64,
    pub cauldron_liquid: i64,
    pub solid: bool,
}

impl BedrockSpeleothemCell {
    pub fn air() -> Self {
        Self { name: "air".into(), hanging: false,
               thickness: None, fill_level: 0,
               cauldron_liquid: 0, solid: false }
    }
    fn is_air(&self) -> bool {
        matches!(self.name.as_str(),
                 "air" | "cave_air" | "void_air")
    }
    fn is_pointed(&self) -> bool {
        self.name == "pointed_dripstone"
    }
    /// Any fluid cell, flowing included: this is the
    /// blocking term (drip-through, tip growth), where
    /// Horizon tests the fluid state for emptiness.
    fn fluid(&self) -> Option<BedrockDripFluid> {
        match self.name.as_str() {
            "water" | "flowing_water" =>
                Some(BedrockDripFluid::Water),
            "lava" | "flowing_lava" =>
                Some(BedrockDripFluid::Lava),
            _ => None,
        }
    }
    /// Source fluid only (`Fluids.WATER` / `Fluids.LAVA`):
    /// the drip source above the root and the water above
    /// the dripstone block for growth. Flowing water/lava
    /// there drips and grows nothing, exactly as the `Sim`
    /// form above reads `FluidKind::Water`/`Lava` (the
    /// flowing kinds are distinct there).
    fn source_fluid(&self) -> Option<BedrockDripFluid> {
        match self.name.as_str() {
            "water" => Some(BedrockDripFluid::Water),
            "lava" => Some(BedrockDripFluid::Lava),
            _ => None,
        }
    }
    fn is_tip(&self, include_merged: bool) -> bool {
        self.is_pointed()
            && (self.thickness.as_deref() == Some("tip")
                || (include_merged
                    && matches!(self.thickness.as_deref(),
                                Some("merge" | "tip_merge"))))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockDripFluid { Water, Lava }

/// One level write for the caller to stamp + notify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BedrockSpeleothemWrite {
    Pointed { hanging: bool, thickness: &'static str },
    Block(&'static str),
    Cauldron { fill_level: i64, cauldron_liquid: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BedrockSpeleothemOutcome {
    pub writes: Vec<(BlockPos, BedrockSpeleothemWrite)>,
    /// Cauldron cell + delay ticks (Horizon schedules the
    /// cauldron tick `50 + tip.y - cauldron.y` out).
    pub schedule_cauldron: Option<(BlockPos, u64)>,
}


/// Horizon `findBlockVertical`: step up/down, target first,
/// then path must hold, at most `max_steps - 1` cells.
fn bedrock_find_vertical(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    pos: BlockPos, up: bool, max_steps: i32,
    path: &dyn Fn(&BedrockSpeleothemCell) -> bool,
    target: &dyn Fn(&BedrockSpeleothemCell) -> bool,
) -> Option<BlockPos> {
    let mut cur = pos;
    for _ in 1..max_steps {
        cur = if up { above(cur) } else { below(cur) };
        let state = cell(cur);
        if target(&state) { return Some(cur); }
        if !path(&state) { return None; }
    }
    None
}

fn bedrock_find_tip(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    state: &BedrockSpeleothemCell, pos: BlockPos,
    max: i32, include_merged: bool,
) -> Option<BlockPos> {
    if state.is_tip(include_merged) { return Some(pos); }
    let hanging = state.hanging;
    bedrock_find_vertical(cell, pos, !hanging, max,
        &|s| s.is_pointed() && s.hanging == hanging,
        &|s| s.is_tip(include_merged))
}

fn bedrock_can_drip_through(state: &BedrockSpeleothemCell) -> bool {
    if state.is_air() { return true; }
    !(state.solid || state.fluid().is_some()
      || state.is_pointed())
}

fn bedrock_cauldron_can_receive(
    state: &BedrockSpeleothemCell, fluid: BedrockDripFluid,
) -> bool {
    // Bedrock single cauldron block: empty receives either,
    // matching water/lava content receives more of the same
    // (layered `fill_level`), powder snow and mismatched
    // content receive nothing from a drip.
    state.name == "cauldron"
        && (state.fill_level <= 0
            || (state.fill_level < 6
                && match fluid {
                    BedrockDripFluid::Water =>
                        state.cauldron_liquid == 0,
                    BedrockDripFluid::Lava =>
                        state.cauldron_liquid == 1,
                }))
}

/// Horizon `getFluidAboveStalactite`: root = first non-pointed
/// cell above the hanging column; the fluid source is the cell
/// above the root, mud there reads as water unless the
/// dimension evaporates water.
fn bedrock_fluid_above(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    state: &BedrockSpeleothemCell, pos: BlockPos,
    water_evaporates: bool,
) -> Option<(BlockPos, Option<BedrockDripFluid>,
             BedrockSpeleothemCell)> {
    if !state.is_pointed() || !state.hanging { return None; }
    // Horizon target is `!is_block(block)`, not merely
    // "not a hanging pointed cell": an upward pointed cell
    // above the column is the same block, fails the path
    // direction, and stops the search with no fluid source.
    let root = bedrock_find_vertical(cell, pos, true, 11,
        &|s| s.is_pointed() && s.hanging,
        &|s| !s.is_pointed())?;
    // Horizon reads the cell ABOVE the root (attachment)
    // block: water/lava/mud sits on top of it.
    let source_pos = above(root);
    let source = cell(source_pos);
    let fluid = if source.name == "mud" && !water_evaporates {
        Some(BedrockDripFluid::Water)
    } else {
        source.source_fluid()
    };
    Some((source_pos, fluid, source))
}

fn bedrock_unmerged_tip(state: &BedrockSpeleothemCell, hanging: bool)
    -> bool
{
    state.is_tip(false) && state.hanging == hanging
}

fn bedrock_can_tip_grow(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    tip: &BedrockSpeleothemCell, tip_pos: BlockPos,
) -> bool {
    let target = if tip.hanging {
        below(tip_pos)
    } else {
        above(tip_pos)
    };
    let grow = cell(target);
    grow.fluid().is_none()
        && (grow.is_air() || bedrock_unmerged_tip(&grow, !tip.hanging))
}

fn bedrock_grow_to(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    out: &mut BedrockSpeleothemOutcome,
    from: BlockPos, hanging: bool,
) {
    let target = if hanging { below(from) } else { above(from) };
    let existing = cell(target);
    if bedrock_unmerged_tip(&existing, !hanging) {
        // Merge: stalactite cell above, stalagmite below.
        let (stalactite, stalagmite) = if !existing.hanging {
            (above(target), target)
        } else {
            (target, below(target))
        };
        out.writes.push((stalactite,
            BedrockSpeleothemWrite::Pointed {
                hanging: true, thickness: "merge" }));
        out.writes.push((stalagmite,
            BedrockSpeleothemWrite::Pointed {
                hanging: false, thickness: "merge" }));
    } else if existing.is_air() || existing.name == "water" {
        out.writes.push((target,
            BedrockSpeleothemWrite::Pointed {
                hanging, thickness: "tip" }));
    }
}

fn bedrock_grow_stalagmite_below(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    out: &mut BedrockSpeleothemOutcome, from: BlockPos,
) {
    let mut pos = from;
    for _ in 0..10 {
        pos = below(pos);
        let state = cell(pos);
        if state.fluid().is_some() { return; }
        if bedrock_unmerged_tip(&state, false)
            && bedrock_can_tip_grow(cell, &state, pos)
        {
            bedrock_grow_to(cell, out, pos, false);
            return;
        }
        // Valid upward placement: sturdy cell below, or a
        // same-direction pointed cell below.
        let behind = cell(below(pos));
        let valid = behind.solid
            || (behind.is_pointed() && !behind.hanging);
        if valid && behind.source_fluid()
            != Some(BedrockDripFluid::Water)
        {
            bedrock_grow_to(cell, out, below(pos), false);
            return;
        }
        if !bedrock_can_drip_through(&state) { return; }
    }
}

/// Horizon `SpeleothemBlock.randomTick` +
/// `PointedDripstoneBlock.maybeTransferFluid`, in draw order:
/// transfer float, growth float, grow-direction boolean.
/// `next_float`/`next_boolean` are the caller's Horizon
/// random stream; draws happen exactly where Horizon draws.
pub fn bedrock_speleothem_random_tick(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    pos: BlockPos, water_evaporates: bool,
    next_float: &mut dyn FnMut() -> f32,
    next_boolean: &mut dyn FnMut() -> bool,
) -> BedrockSpeleothemOutcome {
    let mut out = BedrockSpeleothemOutcome::default();
    let state = cell(pos);
    if !state.is_pointed() { return out; }
    // Fluid transfer (pointed dripstone only).
    let value = next_float();
    if value <= 0.175_781_25 && state.hanging
        && !cell(above(pos)).is_pointed()
    {
        if let Some((source_pos, Some(fluid), source)) =
            bedrock_fluid_above(cell, &state, pos, water_evaporates)
        {
            let probability = match fluid {
                BedrockDripFluid::Water => 0.175_781_25,
                BedrockDripFluid::Lava => 0.058_593_75,
            };
            if value < probability {
                if let Some(tip) =
                    bedrock_find_tip(cell, &state, pos, 11, false)
                {
                    if source.name == "mud"
                        && fluid == BedrockDripFluid::Water
                    {
                        out.writes.push((source_pos,
                            BedrockSpeleothemWrite::Block(
                                "minecraft:clay")));
                    } else if let Some(cauldron) =
                        bedrock_find_vertical(cell, tip, false, 11,
                            &bedrock_can_drip_through,
                            &|s| bedrock_cauldron_can_receive(s, fluid))
                    {
                        let delay =
                            (50 + tip.y - cauldron.y).max(1);
                        out.schedule_cauldron =
                            Some((cauldron, delay as u64));
                    }
                }
            }
        }
    }
    // Growth: only the column root (hanging, nothing pointed
    // above) starts, at Horizon's exact probability.
    let start = state.hanging
        && !cell(above(pos)).is_pointed();
    if next_float() < 0.011_377_778 && start {
        let can_grow = cell(above(pos)).name
                == "dripstone_block"
            && cell(pos.offset(0, 2, 0)).source_fluid()
                == Some(BedrockDripFluid::Water);
        if can_grow {
            if let Some(tip_pos) =
                bedrock_find_tip(cell, &state, pos, 7, false)
            {
                let tip = cell(tip_pos);
                if tip.hanging && tip.is_tip(false)
                    && bedrock_can_tip_grow(cell, &tip, tip_pos)
                {
                    if next_boolean() {
                        bedrock_grow_to(cell, &mut out, tip_pos, true);
                    } else {
                        bedrock_grow_stalagmite_below(
                            cell, &mut out, tip_pos);
                    }
                }
            }
        }
    }
    out
}

/// Horizon `AbstractCauldronBlock.tick`: receive one drip
/// from a free-hanging stalactite tip above.
pub fn bedrock_cauldron_drip_tick(
    cell: &dyn Fn(BlockPos) -> BedrockSpeleothemCell,
    pos: BlockPos, water_evaporates: bool,
) -> BedrockSpeleothemOutcome {
    let mut out = BedrockSpeleothemOutcome::default();
    let state = cell(pos);
    if state.name != "cauldron" { return out; }
    let Some(tip) = bedrock_find_vertical(cell, pos, true, 11,
        &bedrock_can_drip_through,
        &|s| s.hanging && s.is_tip(false))
    else { return out };
    let tip_state = cell(tip);
    let Some((_, Some(fluid), _)) =
        bedrock_fluid_above(cell, &tip_state, tip, water_evaporates)
    else { return out };
    if !bedrock_cauldron_can_receive(&state, fluid) { return out; }
    let write = match fluid {
        BedrockDripFluid::Water => BedrockSpeleothemWrite::Cauldron {
            // A corrupt negative fill reads as empty in
            // `bedrock_cauldron_can_receive`; never write the
            // negative level back incremented.
            fill_level: (state.fill_level.max(0) + 1).min(6),
            cauldron_liquid: 0,
        },
        BedrockDripFluid::Lava => BedrockSpeleothemWrite::Cauldron {
            fill_level: 6, cauldron_liquid: 1,
        },
    };
    out.writes.push((pos, write));
    out
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    use std::collections::HashMap;

    fn pointed(hanging: bool, thickness: &str) -> BedrockSpeleothemCell {
        BedrockSpeleothemCell {
            name: "pointed_dripstone".into(),
            hanging,
            thickness: Some(thickness.into()),
            ..BedrockSpeleothemCell::air()
        }
    }
    fn named(name: &str, solid: bool) -> BedrockSpeleothemCell {
        BedrockSpeleothemCell {
            name: name.into(),
            solid,
            ..BedrockSpeleothemCell::air()
        }
    }
    fn world(
        cells: Vec<(BlockPos, BedrockSpeleothemCell)>,
    ) -> impl Fn(BlockPos) -> BedrockSpeleothemCell {
        let map: HashMap<_, _> = cells.into_iter().collect();
        move |p| map.get(&p).cloned().unwrap_or_else(BedrockSpeleothemCell::air)
    }
    fn floats(vals: Vec<f32>) -> impl FnMut() -> f32 {
        let mut it = vals.into_iter();
        move || it.next().unwrap_or(0.99)
    }

    #[test]
    fn growth_extends_tip_down_and_merges() {
        // water / dripstone_block / root tip, air below.
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
        ]);
        let out = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.99, 0.0]), &mut || true);
        assert_eq!(out.writes, vec![(BlockPos::new(0, 9, 0),
            BedrockSpeleothemWrite::Pointed { hanging: true, thickness: "tip" })]);
        // Stalagmite tip directly below: both cells become merge.
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 9, 0), pointed(false, "tip")),
        ]);
        let out = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.99, 0.0]), &mut || true);
        assert_eq!(out.writes.len(), 2);
        assert!(out.writes.iter().all(|(_, w)| matches!(w,
            BedrockSpeleothemWrite::Pointed { thickness: "merge", .. })));
    }

    #[test]
    fn transfer_schedules_cauldron_and_tick_fills() {
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 6, 0), named("cauldron", true)),
        ]);
        let out = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert_eq!(out.schedule_cauldron, Some((BlockPos::new(0, 6, 0), 54)));
        let filled = bedrock_cauldron_drip_tick(&cell, BlockPos::new(0, 6, 0), false);
        assert_eq!(filled.writes, vec![(BlockPos::new(0, 6, 0),
            BedrockSpeleothemWrite::Cauldron { fill_level: 1, cauldron_liquid: 0 })]);
    }

    #[test]
    fn mud_above_becomes_clay_unless_water_evaporates() {
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("mud", true)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
        ]);
        let out = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert_eq!(out.writes, vec![(BlockPos::new(0, 12, 0),
            BedrockSpeleothemWrite::Block("minecraft:clay"))]);
        let dry = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), true,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert!(dry.writes.is_empty());
    }

    #[test]
    fn upward_pointed_above_column_is_not_the_root() {
        // Horizon `getFluidAboveStalactite` stops at the same
        // block facing up: mud above it must not drip through
        // the hanging column below it into the cauldron.
        let cell = world(vec![
            (BlockPos::new(0, 13, 0), named("mud", true)),
            (BlockPos::new(0, 12, 0), pointed(false, "frustum")),
            (BlockPos::new(0, 11, 0), pointed(true, "frustum")),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 6, 0), named("cauldron", true)),
        ]);
        let out = bedrock_cauldron_drip_tick(
            &cell, BlockPos::new(0, 6, 0), false);
        assert!(out.writes.is_empty());
        assert_eq!(out.schedule_cauldron, None);
    }

    #[test]
    fn partial_lava_cauldron_receives_lava_drip() {
        // Bedrock `fill_level` is layered for lava too: a
        // part-filled lava cauldron must still schedule and
        // receive a lava drip, like part-filled water does.
        let mut cauldron = named("cauldron", true);
        cauldron.fill_level = 3;
        cauldron.cauldron_liquid = 1;
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("lava", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 6, 0), cauldron),
        ]);
        let out = bedrock_speleothem_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert_eq!(out.schedule_cauldron,
                   Some((BlockPos::new(0, 6, 0), 54)));
        let filled = bedrock_cauldron_drip_tick(
            &cell, BlockPos::new(0, 6, 0), false);
        assert_eq!(filled.writes, vec![(BlockPos::new(0, 6, 0),
            BedrockSpeleothemWrite::Cauldron {
                fill_level: 6, cauldron_liquid: 1 })]);
    }

    #[test]
    fn flowing_fluid_above_is_not_a_drip_or_growth_source() {
        // Horizon reads `Fluids.WATER`/`Fluids.LAVA` (source
        // only) above the root and above the dripstone
        // block: flowing water/lava there schedules no
        // cauldron, fills none, and grows nothing.
        for flowing in ["flowing_water", "flowing_lava"] {
            let cell = world(vec![
                (BlockPos::new(0, 12, 0), named(flowing, false)),
                (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
                (BlockPos::new(0, 10, 0), pointed(true, "tip")),
                (BlockPos::new(0, 6, 0), named("cauldron", true)),
            ]);
            // Transfer roll and growth roll both pass.
            let out = bedrock_speleothem_random_tick(
                &cell, BlockPos::new(0, 10, 0), false,
                &mut floats(vec![0.0, 0.0]), &mut || true);
            assert!(out.writes.is_empty(), "{flowing}");
            assert_eq!(out.schedule_cauldron, None, "{flowing}");
            let filled = bedrock_cauldron_drip_tick(
                &cell, BlockPos::new(0, 6, 0), false);
            assert!(filled.writes.is_empty(), "{flowing}");
        }
        // Flowing fluid still blocks the drip path itself:
        // a source-fed tip above flowing water fills no
        // cauldron below it.
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 8, 0), named("flowing_water", false)),
            (BlockPos::new(0, 6, 0), named("cauldron", true)),
        ]);
        let filled = bedrock_cauldron_drip_tick(
            &cell, BlockPos::new(0, 6, 0), false);
        assert!(filled.writes.is_empty());
    }

    #[test]
    fn corrupt_negative_cauldron_fill_receives_as_empty() {
        let mut cauldron = named("cauldron", true);
        cauldron.fill_level = -5;
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 6, 0), cauldron),
        ]);
        let filled = bedrock_cauldron_drip_tick(
            &cell, BlockPos::new(0, 6, 0), false);
        assert_eq!(filled.writes, vec![(BlockPos::new(0, 6, 0),
            BedrockSpeleothemWrite::Cauldron {
                fill_level: 1, cauldron_liquid: 0 })]);
    }
}
