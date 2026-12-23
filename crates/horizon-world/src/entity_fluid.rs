//! Entity fluid immersion trackers and current accumulation across update ticks.
//!
//! Live production path: `src/entities.rs::mob_immersion` (once per mob
//! tick with the mob's real velocity, plus verdict-only `in_water` /
//! `in_lava` wrappers on a scratch velocity) drives
//! [`bedrock_immersion`], which delegates the step ordering and current
//! scales to `entity_fluid_tick::update`; the verdict and the current
//! push into velocity are the output. `horizon-client-lib` entities also
//! drive [`EntityFluidInteraction`] directly. Honest limits: the Bedrock
//! adapter is stateless (no persisted `wasTouchingWater` / fall-distance
//! / splash), the mob caller passes a bare block name plus `liquid_depth`
//! only, so a waterlogged cell still reads dry in production until that
//! caller passes the state-carrying name [`bedrock_fluid_state`] now
//! reads, its chunk/section answers are always-loaded stubs because
//! the Bedrock cell closure answers every cell, and a scan that exhausts
//! its 4096 budget reports a dry verdict with no push. Not phone-proven.
use crate::fluid::{FluidHeightWorld, FluidKind, FluidState};
use crate::fluid_flow::{flow_at, FluidFlowWorld};
use horizon_core::geometry::Direction;
use horizon_core::{
    geometry::{Aabb, Vec3},
    jmath,
    position::BlockPos,
};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidTagId(pub u32);
pub trait FluidMembership {
    fn fluid_in_tag(&self, fluid: FluidKind, tag: FluidTagId) -> bool;
}
#[derive(Clone, Copy, Debug)]
struct FluidTracker {
    fluid: FluidKind,
    height: f64,
    eyes_inside: bool,
}
#[derive(Clone, Copy, Debug)]
struct CurrentAccumulator {
    height: f64,
    accumulated: Vec3,
    count: i32,
}
impl Default for CurrentAccumulator {
    fn default() -> Self {
        Self {
            height: 0.0,
            accumulated: Vec3::ZERO,
            count: 0,
        }
    }
}
pub trait CurrentTarget {
    type Error;
    fn is_player_class(&self) -> bool;
    fn velocity(&mut self) -> Result<Vec3, Self::Error>;
    /// Entity.addDeltaMovement, including finite-addition filtering and a fresh
    /// velocity read. Entity-specific overrides remain the provider's dispatch.
    fn add_delta_movement(&mut self, delta: Vec3) -> Result<(), Self::Error>;
}
impl CurrentAccumulator {
    fn reset(&mut self) {
        *self = Self::default();
    }
    fn accumulate(&mut self, current: Vec3) {
        self.accumulated = add(self.accumulated, current);
        self.count = self.count.wrapping_add(1);
    }
    fn apply_to<W: CurrentTarget>(&self, world: &mut W, speed: f64) -> Result<(), W::Error> {
        if self.count == 0 || self.accumulated.length_squared() < f64::from(1.0e-5f32) {
            return Ok(());
        }
        let mut current = if world.is_player_class() {
            self.accumulated.scale(1.0 / f64::from(self.count))
        } else {
            self.accumulated.normalize()
        };
        let velocity = world.velocity()?;
        current = current.scale(speed);
        // Vanilla `Vec3.horizontalDistance()`: the stillness gate is the
        // horizontal speed sqrt(x^2 + z^2), not each axis separately, so a
        // diagonal drift whose components are each under 0.003 but whose
        // horizontal speed is over it takes the small push unlifted.
        let horizontal_distance = (velocity.x * velocity.x + velocity.z * velocity.z).sqrt();
        if horizontal_distance < 0.003 && current.length() < 0.0045000000000000005 {
            current = current.normalize().scale(0.0045000000000000005);
        }
        world.add_delta_movement(current)
    }
}
pub struct FluidSections<'a> {
    pub minimum_section_y: i32,
    pub has_fluid: &'a [bool],
}
pub trait FluidInteractionWorld: FluidMembership {
    type Error;
    type Chunk: Copy;
    fn interaction_box(&mut self) -> Result<Option<Aabb>, Self::Error>;
    /// FULL chunk lookup without generating/loading absent chunks.
    fn loaded_chunk(&mut self, x: i32, z: i32) -> Result<Option<Self::Chunk>, Self::Error>;
    fn chunk_sections(&mut self, chunk: Self::Chunk) -> Result<FluidSections<'_>, Self::Error>;
    fn bounding_box_min_y(&self) -> f64;
    fn block_x(&self) -> i32;
    fn eye_y(&mut self) -> Result<f64, Self::Error>;
    fn block_z(&self) -> i32;
    fn fluid_state(&mut self, position: BlockPos) -> Result<FluidState, Self::Error>;
    fn fluid_height(&mut self, state: FluidState, position: BlockPos) -> Result<f32, Self::Error>;
    fn camera_height(&mut self, state: FluidState, position: BlockPos) -> Result<f32, Self::Error>;
    fn flow(&mut self, state: FluidState, position: BlockPos) -> Result<Vec3, Self::Error>;
}
#[derive(Debug)]
pub enum FluidInteractionError<E> {
    World(E),
    NonFiniteBounds,
    BudgetExceeded,
}
impl<E: fmt::Display> fmt::Display for FluidInteractionError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::NonFiniteBounds => f.write_str("nonfinite immersion bounds"),
            Self::BudgetExceeded => f.write_str("immersion query budget exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FluidInteractionError<E> {}
fn spend<E>(budget: &mut usize) -> Result<(), FluidInteractionError<E>> {
    if *budget == 0 {
        return Err(FluidInteractionError::BudgetExceeded);
    }
    *budget -= 1;
    Ok(())
}
fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if b.is_nan() {
        b
    } else if a == 0.0 && b == 0.0 {
        f64::from_bits(a.to_bits() & b.to_bits())
    } else {
        a.max(b)
    }
}
/// Every required chunk must be loaded, even after a wet section is found.
/// Chunk order is Z then X; section order is ascending Y without early success.
fn has_fluid_and_loaded<W: FluidInteractionWorld>(
    world: &mut W,
    min: BlockPos,
    max: BlockPos,
    budget: &mut usize,
) -> Result<bool, FluidInteractionError<W::Error>> {
    let mut present = false;
    for z in (min.z >> 4)..=(max.z >> 4) {
        for x in (min.x >> 4)..=(max.x >> 4) {
            spend(budget)?;
            let Some(chunk) = world
                .loaded_chunk(x, z)
                .map_err(FluidInteractionError::World)?
            else {
                return Ok(false);
            };
            let sections = world
                .chunk_sections(chunk)
                .map_err(FluidInteractionError::World)?;
            // The section loop makes no provider calls, so its budget
            // can be spent in bulk and only the slice of `has_fluid`
            // the box actually overlaps scanned, instead of one spend
            // and index check per section per chunk. The total spent,
            // the exhaustion point (budget drained to zero, after the
            // `chunk_sections` call above and before the next chunk),
            // and the verdict are exactly the per-section loop's; an
            // inverted y range spends nothing, as the empty loop did.
            let (y0, y1) = (i64::from(min.y >> 4), i64::from(max.y >> 4));
            let count = (y1 - y0 + 1).max(0) as usize;
            if *budget < count {
                *budget = 0;
                return Err(FluidInteractionError::BudgetExceeded);
            }
            *budget -= count;
            if !present {
                let first = i64::from(sections.minimum_section_y);
                let lo = y0.max(first);
                let hi = y1.min(first + sections.has_fluid.len() as i64 - 1);
                if lo <= hi {
                    present = sections.has_fluid
                        [(lo - first) as usize..=(hi - first) as usize]
                        .iter()
                        .any(|&fluid| fluid);
                }
            }
        }
    }
    Ok(present)
}
/// Current accumulators in tag order. Every production caller
/// registers one or two tags (water, lava) and constructs the
/// interaction fresh per entity tick, so the first two entries live
/// inline instead of heap-allocating a `Vec` on every tick, wet or
/// dry; further tags spill to the heap in the same order, keeping
/// the unbounded tag-set API and first-match ownership unchanged.
#[derive(Clone, Default)]
struct Currents {
    inline: [Option<(FluidTagId, CurrentAccumulator)>; 2],
    inline_len: usize,
    heap: Vec<(FluidTagId, CurrentAccumulator)>,
}
impl Currents {
    fn push(&mut self, entry: (FluidTagId, CurrentAccumulator)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = Some(entry);
            self.inline_len += 1;
        } else {
            self.heap.push(entry);
        }
    }
    fn iter(&self) -> impl Iterator<Item = &(FluidTagId, CurrentAccumulator)> {
        self.inline[..self.inline_len]
            .iter()
            .filter_map(Option::as_ref)
            .chain(&self.heap)
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut (FluidTagId, CurrentAccumulator)> {
        let inline_len = self.inline_len;
        self.inline[..inline_len]
            .iter_mut()
            .filter_map(Option::as_mut)
            .chain(&mut self.heap)
    }
    fn get_mut(&mut self, index: usize) -> Option<&mut (FluidTagId, CurrentAccumulator)> {
        if index < self.inline_len {
            self.inline[index].as_mut()
        } else {
            self.heap.get_mut(index - self.inline_len)
        }
    }
}
#[derive(Clone, Default)]
pub struct EntityFluidInteraction {
    trackers: Vec<FluidTracker>,
    currents: Currents,
}
impl EntityFluidInteraction {
    /// Preserve the caller's tag-set iteration order: a fluid's current belongs
    /// to the first matching tag, even when several tags contain that fluid.
    pub fn new(tags: impl IntoIterator<Item = FluidTagId>) -> Self {
        let mut state = Self::default();
        for tag in tags {
            if !state.currents.iter().any(|(t, _)| *t == tag) {
                state.currents.push((tag, CurrentAccumulator::default()));
            }
        }
        state
    }
    pub fn fluid_height<W: FluidMembership>(&self, tags: &W, tag: FluidTagId) -> f64 {
        let mut height = 0.0;
        for t in &self.trackers {
            if t.height > height && tags.fluid_in_tag(t.fluid, tag) {
                height = t.height;
            }
        }
        height
    }
    pub fn is_in_fluid<W: FluidMembership>(&self, tags: &W, tag: FluidTagId) -> bool {
        self.fluid_height(tags, tag) > 0.0
    }
    pub fn is_eye_in_fluid<W: FluidMembership>(&self, tags: &W, tag: FluidTagId) -> bool {
        self.trackers
            .iter()
            .any(|t| t.eyes_inside && tags.fluid_in_tag(t.fluid, tag))
    }
    pub fn apply_current<W: CurrentTarget>(
        &self,
        world: &mut W,
        tag: FluidTagId,
        speed: f64,
    ) -> Result<(), W::Error> {
        if let Some((_, current)) = self.currents.iter().find(|(t, _)| *t == tag) {
            current.apply_to(world, speed)?;
        }
        Ok(())
    }
    /// Reset previous tick state before any query. Provider failures and budget
    /// exhaustion retain all preceding tracker/current writes.
    pub fn update<W: FluidInteractionWorld>(
        &mut self,
        world: &mut W,
        ignore_current: bool,
        mut budget: usize,
    ) -> Result<bool, FluidInteractionError<W::Error>> {
        self.trackers.retain_mut(|t| {
            if t.height == 0.0 && !t.eyes_inside {
                return false;
            }
            t.height = 0.0;
            t.eyes_inside = false;
            true
        });
        for (_, c) in self.currents.iter_mut() {
            c.reset();
        }
        let Some(bounds) = world
            .interaction_box()
            .map_err(FluidInteractionError::World)?
        else {
            return Ok(false);
        };
        let a = bounds.min_position();
        let b = bounds.max_position();
        if [a.x, a.y, a.z, b.x, b.y, b.z]
            .iter()
            .any(|v| !v.is_finite())
        {
            return Err(FluidInteractionError::NonFiniteBounds);
        }
        let low = BlockPos::new(
            jmath::floor_i32(a.x),
            jmath::floor_i32(a.y),
            jmath::floor_i32(a.z),
        );
        // Saturating, never wrapping: `floor_i32`/`ceil_i32` already
        // saturate at the `i32` ends, so a box straddling `i32::MIN`
        // has `low == high == i32::MIN` on that axis and the wrapping
        // expansion below jumped the gate's chunk range to
        // `i32::MAX >> 4 ..= i32::MIN >> 4` -- empty, so the gate
        // reported no fluid and the scan never ran, reading dry in
        // water. A box ending at or below `i32::MIN` likewise wrapped
        // `ceil - 1` to `i32::MAX` and blew the budget on a
        // world-wide range. Saturation keeps both ranges on the
        // saturated cell the box actually overlaps.
        let high = BlockPos::new(
            jmath::ceil_i32(b.x).saturating_sub(1),
            jmath::ceil_i32(b.y).saturating_sub(1),
            jmath::ceil_i32(b.z).saturating_sub(1),
        );
        if !has_fluid_and_loaded(
            world,
            BlockPos::new(low.x.saturating_sub(1), low.y, low.z.saturating_sub(1)),
            BlockPos::new(high.x.saturating_add(1), high.y, high.z.saturating_add(1)),
            &mut budget,
        )? {
            return Ok(false);
        }
        let base_y = world.bounding_box_min_y();
        let block_x = world.block_x();
        let eye = world.eye_y().map_err(FluidInteractionError::World)?;
        let block_z = world.block_z();
        let mut last: Option<(FluidKind, usize, Option<usize>)> = None;
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    spend(&mut budget)?;
                    let p = BlockPos::new(x, y, z);
                    let state = world.fluid_state(p).map_err(FluidInteractionError::World)?;
                    if state.kind() == FluidKind::Empty {
                        continue;
                    }
                    let surface = f64::from(y)
                        + f64::from(
                            world
                                .fluid_height(state, p)
                                .map_err(FluidInteractionError::World)?,
                        );
                    if surface < a.y {
                        continue;
                    }
                    let kind = state.kind();
                    let (_, index, current) = if let Some(last) =
                        last.filter(|(k, _, _)| *k == kind)
                    {
                        last
                    } else {
                        let index =
                            if let Some(i) = self.trackers.iter().position(|t| t.fluid == kind) {
                                i
                            } else {
                                self.trackers.push(FluidTracker {
                                    fluid: kind,
                                    height: 0.0,
                                    eyes_inside: false,
                                });
                                self.trackers.len() - 1
                            };
                        let current = if ignore_current {
                            None
                        } else {
                            self.currents
                                .iter()
                                .position(|(tag, _)| world.fluid_in_tag(kind, *tag))
                        };
                        let entry = (kind, index, current);
                        last = Some(entry);
                        entry
                    };
                    if x == block_x && z == block_z && eye >= f64::from(y) {
                        let top = f64::from(y)
                            + f64::from(
                                world
                                    .camera_height(state, p)
                                    .map_err(FluidInteractionError::World)?,
                            );
                        if eye <= top {
                            self.trackers[index].eyes_inside = true;
                        }
                    }
                    self.trackers[index].height =
                        java_max(surface - base_y, self.trackers[index].height);
                    if let Some(i) = current {
                        let mut flow =
                            world.flow(state, p).map_err(FluidInteractionError::World)?;
                        if let Some(c) = self.currents.get_mut(i).map(|entry| &mut entry.1) {
                            c.height = java_max(self.trackers[index].height, c.height);
                            if c.height < 0.4 {
                                flow = flow.scale(c.height);
                            }
                            c.accumulate(flow);
                        }
                    }
                }
            }
        }
        Ok(last.is_some())
    }
}


// ---------------------------------------------------------------------------
// Bedrock harmonization: the copied Horizon immersion scan above, driven by
// Bedrock block names / `liquid_depth` instead of a Java-shaped world. This
// is the single owner of mob fluid immersion + current pushing on the
// Bedrock server; the old centre-block `in_water`/`in_lava` name matches in
// `src/entities.rs` delegate here and keep no parallel logic.
// ---------------------------------------------------------------------------

/// `FluidTags.WATER` / `FluidTags.LAVA` on the Bedrock side.
const BEDROCK_WATER: FluidTagId = FluidTagId(0);
const BEDROCK_LAVA: FluidTagId = FluidTagId(1);

/// Bedrock fluid cell -> Horizon `FluidState`. `liquid_depth` is Bedrock's
/// level (0 source, 1..=7 flowing shallower as it grows, >=8 falling);
/// `None` is a name-only lookup, where a flowing name keeps full amount
/// rather than inventing a depth. Kelp/seagrass/bubble-column cells hold
/// source water, as in `FluidState::from_block`, and so does any other
/// cell whose state suffix states it waterlogged (`waterlogged=true`,
/// Bedrock's `waterlogged_bit=1`; copper grates hold falling source
/// water, again as in `FluidState::from_block`) -- a bare name states
/// neither, so it stays dry rather than inventing the flag.
pub fn bedrock_fluid_state(name: &str, liquid_depth: Option<i64>) -> FluidState {
    // Same name contract as the other Bedrock tables in this tree
    // (`registry_fluid::bedrock_bare_name`): bare and `minecraft:`-prefixed
    // spellings are the same block, a foreign namespace is never guessed,
    // and a `[state=...]` suffix does not change the block. Without this
    // the bare-name callers of the old duplicate mapping would read dry.
    // The suffix entries that are not mere spelling are the depth
    // and the waterlogged flag below; the depth first: a state-carrying `flowing_water[liquid_depth=7]` with no
    // separate depth argument is the shallowest flowing cell, not a
    // full-amount one (the same property `FluidState::from_block`
    // reads). A valid explicit argument wins over the suffix.
    // Split the base name from the suffix once; the base alone decides
    // the family, so classify it before reading any suffix entry.
    let (base, suffix) = match name.split_once('[') {
        Some((base, rest)) => (base, rest.strip_suffix(']')),
        None => (name, None),
    };
    let bare = match base.split_once(':') {
        // The empty namespace is the same vanilla shorthand
        // `registry_fluid::bedrock_bare_name` resolves (`:ice` is
        // `minecraft:ice` there); without it a `:water` cell classified
        // for flow/ice yet read dry here.
        Some(("minecraft" | "", bare)) => bare,
        Some(_) => return FluidState::EMPTY,
        None => base,
    };
    let family = match bare {
        "water" | "flowing_water" => Some((FluidKind::Water, FluidKind::FlowingWater)),
        "lava" | "flowing_lava" => Some((FluidKind::Lava, FluidKind::FlowingLava)),
        "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" | "bubble_column" => {
            return FluidState::WATER
        }
        _ => None,
    };
    let explicit_depth = liquid_depth.filter(|depth| (0..=15).contains(depth));
    // One pass over the suffix entries (this runs per scanned cell),
    // but only where an entry can still change the state: a fluid
    // cell with a valid explicit depth needs neither suffix depth
    // (the argument wins) nor the waterlogged flag (the named fluid
    // wins), and the kelp/foreign returns above need nothing either,
    // so those cells skip the entry scan and its depth parses. What
    // remains is a fluid cell reading its suffix depth and a
    // non-fluid cell reading its waterlogged flag; the match guards
    // below keep each from collecting the other's entries. A depth
    // outside the liquid byte (0 source, 1..=7 flowing, 8..=15
    // falling -- the range `FluidState::from_block` accepts) states
    // nothing, like an undecodable suffix depth: clamping it invented
    // a source from a negative depth on a flowing cell and a falling
    // column from an over-range one.
    let (mut level_depth, mut suffix_depth) = (None, None);
    let (mut java_wet, mut bit_wet) = (None, None);
    if family.is_none() || explicit_depth.is_none() {
        if let Some(suffix) = suffix {
            for entry in suffix.split(',') {
                let Some((key, value)) = entry.trim().split_once('=') else {
                    continue;
                };
                let value = value.trim();
                let depth = |slot: Option<i64>| {
                    slot.or_else(|| {
                        value
                            .parse::<i64>()
                            .ok()
                            .filter(|depth| (0..=15).contains(depth))
                    })
                };
                match key.trim() {
                    "level" if family.is_some() => level_depth = depth(level_depth),
                    "liquid_depth" if family.is_some() => {
                        suffix_depth = depth(suffix_depth)
                    }
                    // The one other suffix entry that is not mere spelling:
                    // a waterlogged slab/stair/fence cell holds source
                    // water in vanilla (`FluidState::from_block`), so
                    // reading only the bare name made such a cell dry for
                    // immersion, eye and current alike.
                    "waterlogged" if family.is_none() => {
                        java_wet = match value {
                            "true" => Some(true),
                            "false" => Some(false),
                            _ => java_wet,
                        }
                    }
                    "waterlogged_bit" if family.is_none() => {
                        bit_wet = match value {
                            "1" => Some(true),
                            "0" => Some(false),
                            _ if value.eq_ignore_ascii_case("true") => Some(true),
                            _ if value.eq_ignore_ascii_case("false") => Some(false),
                            _ => bit_wet,
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // A valid explicit argument wins over the suffix; within the
    // suffix Horizon's `level` wins over Bedrock's `liquid_depth`
    // regardless of entry order, as in `FluidState::from_block`
    // (which reads `level` first) -- taking whichever entry came
    // first made the same cell source or shallow by spelling order.
    // An invalid explicit argument falls back to a valid suffix
    // depth, then to the name alone.
    let liquid_depth = explicit_depth.or(level_depth).or(suffix_depth);
    // An explicit Java `waterlogged` wins over Bedrock's
    // `waterlogged_bit`, as in `from_block`; an undecodable value
    // states nothing.
    let waterlogged = java_wet.or(bit_wet).unwrap_or(false);
    let (source, flowing) = match family {
        Some(family) => family,
        // An explicit fluid/air name above already won; a waterlogged
        // flag on air is a contradictory input, never invented water.
        None if waterlogged && !matches!(bare, "air" | "cave_air" | "void_air") => {
            return if matches!(
                bare,
                "copper_grate"
                    | "exposed_copper_grate"
                    | "weathered_copper_grate"
                    | "oxidized_copper_grate"
                    | "waxed_copper_grate"
                    | "waxed_exposed_copper_grate"
                    | "waxed_weathered_copper_grate"
                    | "waxed_oxidized_copper_grate"
            ) {
                FluidState::new(FluidKind::Water, 8, true)
            } else {
                FluidState::WATER
            };
        }
        None => return FluidState::EMPTY,
    };
    match liquid_depth {
        Some(depth) if depth >= 8 => FluidState::new(flowing, 8, true),
        Some(depth) if depth > 0 => {
            FluidState::new(flowing, (8 - depth.clamp(1, 7)) as u8, false)
        }
        Some(_) => FluidState::new(source, 8, false),
        None if bare.starts_with("flowing_") => FluidState::new(flowing, 8, false),
        None => FluidState::new(source, 8, false),
    }
}

/// One tick's immersion verdict for a Bedrock entity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BedrockImmersion {
    pub water_height: f64,
    pub lava_height: f64,
    pub eye_in_water: bool,
    pub eye_in_lava: bool,
}
impl BedrockImmersion {
    pub fn in_water(&self) -> bool {
        self.water_height > 0.0
    }
    pub fn in_lava(&self) -> bool {
        self.lava_height > 0.0
    }
}

/// Bedrock world for the scan over plain-data registry rows
/// (`registry_fluid::BedrockFluidCell`): fluid contents plus the real
/// blocks-flow / ice-class / full-face-sturdy facts, so flow drop-hiding,
/// the ice exemption and falling-fluid wall deflection all read live
/// values instead of constant `false` stubs.
struct BedrockFluidWorld<'a, F> {
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &'a mut Vec3,
    fluid_at: F,
    fast_lava: bool,
    was_touching_water: bool,
}
impl<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell> FluidMembership for BedrockFluidWorld<'_, F> {
    fn fluid_in_tag(&self, kind: FluidKind, tag: FluidTagId) -> bool {
        if tag == BEDROCK_WATER {
            matches!(kind, FluidKind::Water | FluidKind::FlowingWater)
        } else if tag == BEDROCK_LAVA {
            matches!(kind, FluidKind::Lava | FluidKind::FlowingLava)
        } else {
            false
        }
    }
}
impl<F> CurrentTarget for BedrockFluidWorld<'_, F> {
    type Error = std::convert::Infallible;
    fn is_player_class(&self) -> bool {
        false
    }
    fn velocity(&mut self) -> Result<Vec3, Self::Error> {
        Ok(*self.velocity)
    }
    fn add_delta_movement(&mut self, delta: Vec3) -> Result<(), Self::Error> {
        let sum = self.velocity.add_vector(delta);
        if delta.is_finite() && sum.is_finite() {
            *self.velocity = sum;
        }
        Ok(())
    }
}
impl<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell> FluidHeightWorld for BedrockFluidWorld<'_, F> {
    type Error = std::convert::Infallible;
    fn fluid(&mut self, p: [i32; 3]) -> Result<FluidState, Self::Error> {
        Ok((self.fluid_at)(p[0], p[1], p[2]).fluid)
    }
    fn sturdy_down(&mut self, p: [i32; 3]) -> Result<bool, Self::Error> {
        Ok((self.fluid_at)(p[0], p[1], p[2]).sturdy)
    }
}
impl<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell> FluidFlowWorld for BedrockFluidWorld<'_, F> {
    type Error = std::convert::Infallible;
    type Block = crate::registry_fluid::BedrockFluidCell;
    fn fluid(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
        Ok((self.fluid_at)(p.x, p.y, p.z).fluid)
    }
    fn block(&mut self, p: BlockPos) -> Result<Self::Block, Self::Error> {
        Ok((self.fluid_at)(p.x, p.y, p.z))
    }
    fn blocks_fluid_flow(&self, cell: Self::Block) -> bool {
        cell.blocks_flow
    }
    fn is_ice_class(&self, cell: Self::Block) -> bool {
        cell.ice
    }
    fn is_face_sturdy(
        &mut self,
        cell: Self::Block,
        _p: BlockPos,
        _d: Direction,
    ) -> Result<bool, Self::Error> {
        Ok(cell.sturdy)
    }
}
impl<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell> FluidInteractionWorld for BedrockFluidWorld<'_, F> {
    type Error = std::convert::Infallible;
    type Chunk = ();
    fn interaction_box(&mut self) -> Result<Option<Aabb>, Self::Error> {
        // Horizon fluid_box single owner; not a boat passenger here.
        Ok(crate::fluid_box::passenger_interaction_box(self.bounds, None))
    }
    fn loaded_chunk(&mut self, _x: i32, _z: i32) -> Result<Option<()>, Self::Error> {
        // Bedrock `BlockAccess` answers every cell (air when unloaded).
        Ok(Some(()))
    }
    fn chunk_sections(&mut self, _chunk: ()) -> Result<FluidSections<'_>, Self::Error> {
        // `fluid_at` answers every cell, so this gate must never be the
        // reason a cell reads dry. A fixed section span (the old
        // -2048..2047, y -32768..32767) still read dry outside it, so
        // anchor the all-fluid span at the entity's own section: the
        // interaction box spans at most 64 blocks, so every section it
        // overlaps lands inside the span at any height. The clamp keeps
        // the span inside the section range of an `i32` block y, where
        // the scan's saturated coordinates still index it.
        static EVERY: [bool; 4096] = [true; 4096];
        let section = (self.bounds.min_position().y / 16.0).floor() as i32;
        Ok(FluidSections {
            minimum_section_y: section.clamp(i32::MIN >> 4, (i32::MAX >> 4) - 4095),
            has_fluid: &EVERY,
        })
    }
    fn bounding_box_min_y(&self) -> f64 {
        self.position.y
    }
    fn block_x(&self) -> i32 {
        self.position.x.floor() as i32
    }
    fn eye_y(&mut self) -> Result<f64, Self::Error> {
        Ok(self.eye_y)
    }
    fn block_z(&self) -> i32 {
        self.position.z.floor() as i32
    }
    fn fluid_state(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
        Ok((self.fluid_at)(p.x, p.y, p.z).fluid)
    }
    fn fluid_height(&mut self, state: FluidState, p: BlockPos) -> Result<f32, Self::Error> {
        state.height_at(self, [p.x, p.y, p.z])
    }
    fn camera_height(&mut self, state: FluidState, p: BlockPos) -> Result<f32, Self::Error> {
        state.camera_height_at(self, [p.x, p.y, p.z])
    }
    fn flow(&mut self, state: FluidState, p: BlockPos) -> Result<Vec3, Self::Error> {
        flow_at(self, state, p)
    }
}

impl<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell>
    crate::entity_fluid_tick::EntityFluidTickWorld for BedrockFluidWorld<'_, F>
{
    /// Bedrock mobs are pushed by fluid; kinds that are not never
    /// reach the once-per-tick immersion driver.
    fn is_pushed_by_fluid(&mut self) -> Result<bool, std::convert::Infallible> {
        Ok(true)
    }
    fn reset_fall_distance(&mut self) -> Result<(), std::convert::Infallible> {
        Ok(())
    }
    fn was_touching_water(&self) -> bool {
        self.was_touching_water
    }
    fn first_tick(&self) -> bool {
        true
    }
    fn water_splash(&mut self) -> Result<(), std::convert::Infallible> {
        Ok(())
    }
    fn set_was_touching_water(&mut self, value: bool) {
        self.was_touching_water = value;
    }
    fn fast_lava(&mut self) -> Result<bool, std::convert::Infallible> {
        Ok(self.fast_lava)
    }
}

/// `Entity.baseTick`'s fluid step for a Bedrock entity, owned by
/// `entity_fluid_tick::update`: scan immersion with the copied Horizon
/// tracker, then apply the water and lava currents to `velocity`.
/// Callers that only need the verdict pass a scratch velocity; the
/// once-per-tick mob driver passes the mob's real velocity so the push
/// lands. Stateless here (no `wasTouchingWater`/`fallDistance` to keep),
/// so the water-entry splash/fall-reset land in locals and never fire.
pub fn bedrock_immersion<F: FnMut(i32, i32, i32) -> crate::registry_fluid::BedrockFluidCell>(
    bounds: Aabb,
    position: Vec3,
    eye_y: f64,
    velocity: &mut Vec3,
    fast_lava: bool,
    fluid_at: F,
) -> BedrockImmersion {
    let mut interaction = EntityFluidInteraction::new([BEDROCK_WATER, BEDROCK_LAVA]);
    let mut world = BedrockFluidWorld {
        bounds,
        position,
        eye_y,
        velocity,
        fluid_at,
        fast_lava,
        // Stateless verdict: suppress the splash a stateless caller
        // could not emit anyway.
        was_touching_water: true,
    };
    if crate::entity_fluid_tick::update(
        &mut interaction,
        &mut world,
        BEDROCK_WATER,
        BEDROCK_LAVA,
        4096,
    )
    .is_err()
    {
        return BedrockImmersion::default();
    }
    BedrockImmersion {
        water_height: interaction.fluid_height(&world, BEDROCK_WATER),
        lava_height: interaction.fluid_height(&world, BEDROCK_LAVA),
        eye_in_water: interaction.is_eye_in_fluid(&world, BEDROCK_WATER),
        eye_in_lava: interaction.is_eye_in_fluid(&world, BEDROCK_LAVA),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body the accumulator pushes: the player flag and the velocity it
    /// reads are the only things `apply_to` asks for.
    struct Body {
        player: bool,
        velocity: Vec3,
        added: Vec3,
    }
    impl CurrentTarget for Body {
        type Error = std::convert::Infallible;
        fn is_player_class(&self) -> bool {
            self.player
        }
        fn velocity(&mut self) -> Result<Vec3, Self::Error> {
            Ok(self.velocity)
        }
        fn add_delta_movement(&mut self, delta: Vec3) -> Result<(), Self::Error> {
            self.added = self.added.add_vector(delta);
            Ok(())
        }
    }

    /// `EntityFluidInteraction$CurrentAccumulator.applyTo`: a body that is not
    /// a player takes the direction of the accumulated current, so two samples
    /// of one block push as hard as one; a player takes their average, so the
    /// push grows with the number of blocks and is halved by two of them.
    #[test]
    fn a_current_pushes_a_player_by_its_average_and_anything_else_by_its_direction() {
        let mut acc = CurrentAccumulator::default();
        acc.accumulate(Vec3::new(1.0, 0.0, 0.0));
        let mut mob = Body {
            player: false,
            velocity: Vec3::ZERO,
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut mob, 0.014).unwrap();
        assert!((mob.added.x - 0.014).abs() < 1e-12, "mob: {}", mob.added.x);
        acc.accumulate(Vec3::new(1.0, 0.0, 0.0));
        let mut mob = Body {
            player: false,
            velocity: Vec3::ZERO,
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut mob, 0.014).unwrap();
        assert!(
            (mob.added.x - 0.014).abs() < 1e-12,
            "a second sample does not double a mob's push: {}",
            mob.added.x
        );
        let mut player = Body {
            player: true,
            velocity: Vec3::ZERO,
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut player, 0.014).unwrap();
        assert!(
            (player.added.x - 0.014).abs() < 1e-12,
            "the average of two (1,0,0) samples is (1,0,0): {}",
            player.added.x
        );
    }

    /// The same body with a single weak sample: the average is (0.5,0,0) for a
    /// player, and a nearly still body gets the 0.0045 lift either way.
    #[test]
    fn a_weak_current_on_a_still_body_is_lifted_to_the_minimum() {
        let mut acc = CurrentAccumulator::default();
        // A tenth of a block a tick: 0.0014 once scaled, under the minimum.
        acc.accumulate(Vec3::new(0.1, 0.0, 0.0));
        let mut player = Body {
            player: true,
            velocity: Vec3::ZERO,
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut player, 0.014).unwrap();
        assert!(
            (player.added.x - 0.0045).abs() < 1e-12,
            "{}",
            player.added.x
        );
        // A body that is already moving on x or z takes the small push as it is.
        let mut moving = Body {
            player: true,
            velocity: Vec3::new(0.05, 0.0, 0.0),
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut moving, 0.014).unwrap();
        assert!(
            (moving.added.x - 0.0014).abs() < 1e-12,
            "{}",
            moving.added.x
        );
    }

    /// The stillness gate is the horizontal speed, not each axis: a diagonal
    /// drift of (0.0029, 0, 0.0029) has both components under 0.003 but a
    /// horizontal distance of about 0.0041 over it, so the weak push is not
    /// lifted to the 0.0045 minimum.
    #[test]
    fn a_diagonally_drifting_body_is_not_still_enough_for_the_minimum_lift() {
        let mut acc = CurrentAccumulator::default();
        acc.accumulate(Vec3::new(0.1, 0.0, 0.0));
        let mut drifting = Body {
            player: true,
            velocity: Vec3::new(0.0029, 0.0, 0.0029),
            added: Vec3::ZERO,
        };
        acc.apply_to(&mut drifting, 0.014).unwrap();
        assert!(
            (drifting.added.x - 0.0014).abs() < 1e-12,
            "horizontal speed over 0.003 takes the push unlifted: {}",
            drifting.added.x
        );
    }

    /// `applyTo` returns before reading the velocity with no samples, and when
    /// the accumulated current is under the 1e-5 of a squared length.
    #[test]
    fn no_current_and_a_current_under_the_threshold_push_nothing() {
        let mut body = Body {
            player: false,
            velocity: Vec3::ZERO,
            added: Vec3::ZERO,
        };
        CurrentAccumulator::default()
            .apply_to(&mut body, 0.014)
            .unwrap();
        assert_eq!(body.added, Vec3::ZERO);
        let mut acc = CurrentAccumulator::default();
        acc.accumulate(Vec3::new(0.001, 0.0, 0.0));
        acc.apply_to(&mut body, 0.014).unwrap();
        assert_eq!(body.added, Vec3::ZERO);
    }

    fn bedrock_scan(
        cells: &[(i32, i32, i32, FluidState)],
        velocity: &mut Vec3,
    ) -> BedrockImmersion {
        let bounds = Aabb::new(Vec3::new(0.2, 64.0, 0.2), Vec3::new(0.8, 65.8, 0.8));
        bedrock_immersion(
            bounds,
            Vec3::new(0.5, 64.0, 0.5),
            65.53,
            velocity,
            false,
            |x, y, z| {
                cells
                    .iter()
                    .find(|c| c.0 == x && c.1 == y && c.2 == z)
                    .map_or(crate::registry_fluid::BedrockFluidCell::EMPTY, |c| {
                        crate::registry_fluid::BedrockFluidCell {
                            fluid: c.3,
                            ..crate::registry_fluid::BedrockFluidCell::EMPTY
                        }
                    })
            },
        )
    }

    /// Bedrock names/depths map to Horizon states: source, flowing by
    /// `liquid_depth`, falling at depth >= 8, kelp holds source water.
    #[test]
    fn bedrock_names_and_depths_map_to_horizon_states() {
        let src = bedrock_fluid_state("minecraft:water", Some(0));
        assert_eq!((src.kind(), src.amount(), src.falling()), (FluidKind::Water, 8, false));
        let flow = bedrock_fluid_state("minecraft:flowing_water", Some(3));
        assert_eq!((flow.kind(), flow.amount()), (FluidKind::FlowingWater, 5));
        let fall = bedrock_fluid_state("minecraft:flowing_lava", Some(9));
        assert_eq!((fall.kind(), fall.amount(), fall.falling()), (FluidKind::FlowingLava, 8, true));
        assert_eq!(bedrock_fluid_state("minecraft:kelp", None), FluidState::WATER);
        assert_eq!(bedrock_fluid_state("minecraft:stone", None), FluidState::EMPTY);
        // Bare spellings (the other Bedrock tables' contract) and a state
        // suffix read as the same block; a foreign namespace never does.
        assert_eq!(bedrock_fluid_state("flowing_water", Some(3)), flow);
        assert_eq!(bedrock_fluid_state("kelp", None), FluidState::WATER);
        assert_eq!(
            bedrock_fluid_state("minecraft:water[liquid_depth=0]", Some(0)),
            src
        );
        assert_eq!(bedrock_fluid_state("mod:water", Some(0)), FluidState::EMPTY);
        // A depth carried only by the state suffix is the cell's depth,
        // not full amount; an explicit argument overrides the suffix,
        // and an undecodable suffix depth falls back to name-only.
        let shallow = bedrock_fluid_state("minecraft:flowing_water[liquid_depth=7]", None);
        assert_eq!((shallow.kind(), shallow.amount()), (FluidKind::FlowingWater, 1));
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[liquid_depth=7]", Some(0)),
            src
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[liquid_depth=x]", None).amount(),
            8
        );
        // A depth outside the liquid byte 0..=15 states nothing
        // (the range `FluidState::from_block` accepts): it must not
        // invent a source on a flowing cell or a falling column,
        // whether it arrives as the argument or in the suffix. The
        // name alone decides, and a valid suffix depth still counts
        // when the explicit argument is the invalid one.
        let name_only = bedrock_fluid_state("minecraft:flowing_water", None);
        for depth in [-1, 16, 100] {
            assert_eq!(
                bedrock_fluid_state("minecraft:flowing_water", Some(depth)),
                name_only,
                "depth {depth} must not invent a state"
            );
            assert_eq!(
                bedrock_fluid_state(
                    &format!("minecraft:flowing_water[liquid_depth={depth}]"),
                    None
                ),
                name_only,
                "suffix depth {depth} must not invent a state"
            );
        }
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[liquid_depth=7]", Some(-1)),
            shallow,
            "a valid suffix depth survives an invalid explicit argument"
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:water", Some(16)),
            src,
            "an over-range depth does not make a source fall"
        );
        // The top of the byte is still falling, as in `from_block`.
        assert!(bedrock_fluid_state("minecraft:flowing_water", Some(15)).falling());
    }

    /// A state suffix stating the cell waterlogged holds source water
    /// (vanilla waterlogging, as `FluidState::from_block` reads it):
    /// both spellings, explicit `waterlogged` winning over
    /// `waterlogged_bit`, copper grates falling, and the bare or
    /// explicitly dry name staying dry. A foreign namespace and air
    /// never gain invented water.
    #[test]
    fn waterlogged_suffix_cells_hold_source_water() {
        for name in [
            "minecraft:oak_slab[waterlogged=true]",
            "oak_slab[waterlogged_bit=1]",
            "minecraft:oak_stairs[waterlogged_bit=true]",
            ":oak_fence[waterlogged=true]",
        ] {
            assert_eq!(bedrock_fluid_state(name, None), FluidState::WATER, "{name}");
        }
        assert_eq!(
            bedrock_fluid_state("minecraft:oak_slab[waterlogged_bit=0]", None),
            FluidState::EMPTY
        );
        assert_eq!(
            bedrock_fluid_state(
                "minecraft:oak_slab[waterlogged=false,waterlogged_bit=1]",
                None
            ),
            FluidState::EMPTY,
            "explicit waterlogged wins over the bit"
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:oak_slab", None),
            FluidState::EMPTY,
            "a bare name does not invent the flag"
        );
        let grate = bedrock_fluid_state("minecraft:copper_grate[waterlogged=true]", None);
        assert_eq!(
            (grate.kind(), grate.amount(), grate.falling()),
            (FluidKind::Water, 8, true)
        );
        assert_eq!(
            bedrock_fluid_state("mod:oak_slab[waterlogged=true]", None),
            FluidState::EMPTY
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:air[waterlogged=true]", None),
            FluidState::EMPTY
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:lava[waterlogged=true]", Some(0)).kind(),
            FluidKind::Lava,
            "the named fluid wins over the flag"
        );
    }

    /// The empty-namespace shorthand resolves like `minecraft:` (the
    /// `registry_fluid::bedrock_bare_name` contract), depth suffix and
    /// all; it must not read dry while the same cell's flow/ice facts
    /// classify as vanilla.
    #[test]
    fn empty_namespace_fluid_names_resolve_as_vanilla() {
        assert_eq!(
            bedrock_fluid_state(":water", Some(0)),
            bedrock_fluid_state("minecraft:water", Some(0))
        );
        assert_eq!(
            bedrock_fluid_state(":flowing_water[liquid_depth=7]", None).amount(),
            1
        );
        assert_eq!(bedrock_fluid_state(":kelp", None), FluidState::WATER);
        assert_eq!(bedrock_fluid_state(":stone", None), FluidState::EMPTY);
    }

    /// Within a state suffix Horizon's `level` wins over Bedrock's
    /// `liquid_depth` in either entry order (as `FluidState::from_block`
    /// reads `level` first), an undecodable `level` states nothing and
    /// falls back to `liquid_depth`, a valid explicit argument still
    /// wins over both, and the waterlogged flag is still read when it
    /// shares the suffix with depth entries.
    #[test]
    fn level_wins_over_liquid_depth_in_the_suffix() {
        let src = bedrock_fluid_state("minecraft:water", Some(0));
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[liquid_depth=7,level=0]", None),
            src
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[level=7,liquid_depth=0]", None)
                .amount(),
            1
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:flowing_water[level=x,liquid_depth=7]", None)
                .amount(),
            1
        );
        assert_eq!(
            bedrock_fluid_state(
                "minecraft:flowing_water[level=7,liquid_depth=7]",
                Some(3)
            )
            .amount(),
            5
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:oak_slab[liquid_depth=7,waterlogged=true]", None),
            FluidState::WATER
        );
    }

    /// The suffix is read only where it can change the state, and
    /// skipping it elsewhere changes nothing: a fluid cell with a
    /// valid explicit depth keeps that depth against a contradictory
    /// suffix depth/flag, kelp and a foreign namespace keep their
    /// verdicts against any suffix, a non-fluid cell's depth entries
    /// neither wet it nor hide its waterlogged flag, and a suffix
    /// with no closing bracket (or trailing junk after it) states
    /// nothing, leaving the base name alone to decide.
    #[test]
    fn suffix_is_only_read_where_it_can_change_the_state() {
        let src = bedrock_fluid_state("minecraft:water", Some(0));
        assert_eq!(
            bedrock_fluid_state(
                "minecraft:flowing_water[liquid_depth=7,waterlogged=false]",
                Some(0)
            ),
            src
        );
        let lava = bedrock_fluid_state("minecraft:lava[level=7,waterlogged=true]", Some(0));
        assert_eq!(
            (lava.kind(), lava.amount(), lava.falling()),
            (FluidKind::Lava, 8, false)
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:kelp[waterlogged=false,liquid_depth=7]", None),
            FluidState::WATER
        );
        assert_eq!(
            bedrock_fluid_state("mod:water[liquid_depth=0,waterlogged=true]", Some(0)),
            FluidState::EMPTY
        );
        assert_eq!(
            bedrock_fluid_state("minecraft:oak_slab[level=0,waterlogged=true]", None),
            FluidState::WATER
        );
        for name in [
            "minecraft:oak_slab[level=0]",
            "minecraft:oak_slab[liquid_depth=0]",
            "minecraft:oak_slab[waterlogged=true",
        ] {
            assert_eq!(bedrock_fluid_state(name, None), FluidState::EMPTY, "{name}");
        }
        for name in [
            "minecraft:flowing_water[liquid_depth=7",
            "minecraft:flowing_water[liquid_depth=7]extra",
        ] {
            assert_eq!(
                bedrock_fluid_state(name, None).amount(),
                8,
                "{name}: an unclosed suffix states no depth"
            );
        }
    }

    /// Source water at the feet: immersion height is the 8/9 surface above
    /// the box base, eyes above it stay dry, no lava verdict.
    #[test]
    fn bedrock_source_water_immerses_without_eye_or_lava() {
        let mut velocity = Vec3::ZERO;
        let v = bedrock_scan(&[(0, 64, 0, FluidState::WATER)], &mut velocity);
        assert!(v.in_water() && !v.in_lava() && !v.eye_in_water, "{v:?}");
        assert!((v.water_height - 8.0 / 9.0).abs() < 1e-12, "{v:?}");
    }

    /// A shallow flowing cell (depth 7, amount 1) beside a deeper one
    /// pushes the entity toward the shallower side: velocity gains +x
    /// current from the copied accumulator, and dry ground pushes nothing.
    #[test]
    fn bedrock_current_pushes_toward_shallower_water() {
        let deep = bedrock_fluid_state("minecraft:flowing_water", Some(1));
        let shallow = bedrock_fluid_state("minecraft:flowing_water", Some(7));
        let mut velocity = Vec3::ZERO;
        let v = bedrock_scan(&[(0, 64, 0, deep), (1, 64, 0, shallow)], &mut velocity);
        assert!(v.in_water(), "{v:?}");
        assert!(velocity.x > 0.0, "current must push +x, got {velocity:?}");
        let mut dry_velocity = Vec3::ZERO;
        let dry = bedrock_scan(&[], &mut dry_velocity);
        assert_eq!(dry, BedrockImmersion::default());
        assert_eq!(dry_velocity, Vec3::ZERO);
    }

    /// The always-loaded section stub must not read dry outside the old
    /// y -64..447 span, nor outside the fixed -32768..32767 span that
    /// replaced it: the cell closure answers every cell, so water at
    /// any height still immerses.
    #[test]
    fn bedrock_water_outside_the_old_section_span_still_immerses() {
        for y in [512, -128, 40_000, -40_000, 1_000_000, -1_000_000] {
            let mut velocity = Vec3::ZERO;
            let v = bedrock_immersion(
                Aabb::new(
                    Vec3::new(0.2, f64::from(y), 0.2),
                    Vec3::new(0.8, f64::from(y) + 1.8, 0.8),
                ),
                Vec3::new(0.5, f64::from(y), 0.5),
                f64::from(y) + 1.53,
                &mut velocity,
                false,
                |x, cy, z| {
                    if (x, cy, z) == (0, y, 0) {
                        crate::registry_fluid::BedrockFluidCell {
                            fluid: FluidState::WATER,
                            ..crate::registry_fluid::BedrockFluidCell::EMPTY
                        }
                    } else {
                        crate::registry_fluid::BedrockFluidCell::EMPTY
                    }
                },
            );
            assert!(v.in_water(), "y={y}: {v:?}");
        }
    }

    /// A box straddling `i32::MIN` on x or z still immerses in the
    /// saturated cell it overlaps: the gate's one-cell expansion used
    /// to wrap `i32::MIN - 1` to `i32::MAX`, making its chunk range
    /// empty, so the gate reported no fluid and the scan never ran.
    #[test]
    fn bedrock_water_at_the_i32_min_edge_still_immerses() {
        let edge = f64::from(i32::MIN);
        let cases = [
            (
                Aabb::new(
                    Vec3::new(edge - 0.3, 64.0, 0.2),
                    Vec3::new(edge + 0.3, 65.8, 0.8),
                ),
                Vec3::new(edge, 64.0, 0.5),
                (i32::MIN, 64, 0),
            ),
            (
                Aabb::new(
                    Vec3::new(0.2, 64.0, edge - 0.3),
                    Vec3::new(0.8, 65.8, edge + 0.3),
                ),
                Vec3::new(0.5, 64.0, edge),
                (0, 64, i32::MIN),
            ),
        ];
        for (bounds, position, cell) in cases {
            let mut velocity = Vec3::ZERO;
            let v = bedrock_immersion(bounds, position, 65.53, &mut velocity, false, |x, y, z| {
                if (x, y, z) == cell {
                    crate::registry_fluid::BedrockFluidCell {
                        fluid: FluidState::WATER,
                        ..crate::registry_fluid::BedrockFluidCell::EMPTY
                    }
                } else {
                    crate::registry_fluid::BedrockFluidCell::EMPTY
                }
            });
            assert!(v.in_water() && !v.eye_in_water, "cell {cell:?}: {v:?}");
            assert!(
                (v.water_height - 8.0 / 9.0).abs() < 1e-12,
                "cell {cell:?}: {v:?}"
            );
        }
    }

    /// Only the water and lava tags hold fluids; an unknown tag is not
    /// lava by elimination.
    #[test]
    fn an_unknown_fluid_tag_holds_nothing() {
        let mut velocity = Vec3::ZERO;
        let world = BedrockFluidWorld {
            bounds: Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)),
            position: Vec3::ZERO,
            eye_y: 0.0,
            velocity: &mut velocity,
            fluid_at: |_, _, _| crate::registry_fluid::BedrockFluidCell::EMPTY,
            fast_lava: false,
            was_touching_water: true,
        };
        assert!(world.fluid_in_tag(FluidKind::Water, BEDROCK_WATER));
        assert!(world.fluid_in_tag(FluidKind::Lava, BEDROCK_LAVA));
        assert!(!world.fluid_in_tag(FluidKind::Lava, FluidTagId(99)));
        assert!(!world.fluid_in_tag(FluidKind::Water, FluidTagId(99)));
    }

    /// The gate's section budget is spent in bulk: the verdict, the
    /// total spent (one per chunk plus one per overlapped section),
    /// and the exhaustion error match the old per-section loop,
    /// including a section span that misses the box, an inverted y
    /// range spending nothing on sections, and a box taller than
    /// the budget erroring with the budget drained.
    #[test]
    fn the_fluid_gate_spends_its_section_budget_in_bulk() {
        struct Gate {
            minimum_section_y: i32,
            has_fluid: Vec<bool>,
        }
        impl FluidMembership for Gate {
            fn fluid_in_tag(&self, _fluid: FluidKind, _tag: FluidTagId) -> bool {
                false
            }
        }
        impl FluidInteractionWorld for Gate {
            type Error = std::convert::Infallible;
            type Chunk = ();
            fn interaction_box(&mut self) -> Result<Option<Aabb>, Self::Error> {
                Ok(None)
            }
            fn loaded_chunk(&mut self, _x: i32, _z: i32) -> Result<Option<()>, Self::Error> {
                Ok(Some(()))
            }
            fn chunk_sections(&mut self, _chunk: ()) -> Result<FluidSections<'_>, Self::Error> {
                Ok(FluidSections {
                    minimum_section_y: self.minimum_section_y,
                    has_fluid: &self.has_fluid,
                })
            }
            fn bounding_box_min_y(&self) -> f64 {
                0.0
            }
            fn block_x(&self) -> i32 {
                0
            }
            fn eye_y(&mut self) -> Result<f64, Self::Error> {
                Ok(0.0)
            }
            fn block_z(&self) -> i32 {
                0
            }
            fn fluid_state(&mut self, _p: BlockPos) -> Result<FluidState, Self::Error> {
                Ok(FluidState::EMPTY)
            }
            fn fluid_height(
                &mut self,
                _state: FluidState,
                _p: BlockPos,
            ) -> Result<f32, Self::Error> {
                Ok(0.0)
            }
            fn camera_height(
                &mut self,
                _state: FluidState,
                _p: BlockPos,
            ) -> Result<f32, Self::Error> {
                Ok(0.0)
            }
            fn flow(&mut self, _state: FluidState, _p: BlockPos) -> Result<Vec3, Self::Error> {
                Ok(Vec3::ZERO)
            }
        }
        // One chunk, sections y 0..=2, fluid only in section 2: the
        // slice index is offset by `minimum_section_y`.
        let mut gate = Gate {
            minimum_section_y: 1,
            has_fluid: vec![false, true],
        };
        let mut budget = 10;
        assert!(has_fluid_and_loaded(
            &mut gate,
            BlockPos::new(0, 0, 0),
            BlockPos::new(0, 47, 0),
            &mut budget,
        )
        .unwrap());
        assert_eq!(budget, 10 - 1 - 3, "one chunk plus three sections");
        // The same span shifted clear of the box reads dry but
        // still spends every section.
        gate.minimum_section_y = 100;
        let mut budget = 10;
        assert!(!has_fluid_and_loaded(
            &mut gate,
            BlockPos::new(0, 0, 0),
            BlockPos::new(0, 47, 0),
            &mut budget,
        )
        .unwrap());
        assert_eq!(budget, 6);
        // An inverted y range has no sections to spend on.
        let mut budget = 10;
        assert!(!has_fluid_and_loaded(
            &mut gate,
            BlockPos::new(0, 65, 0),
            BlockPos::new(0, 63, 0),
            &mut budget,
        )
        .unwrap());
        assert_eq!(budget, 9, "only the chunk");
        // One short of the section count: exhaustion, drained.
        let mut budget = 3;
        assert!(matches!(
            has_fluid_and_loaded(
                &mut gate,
                BlockPos::new(0, 0, 0),
                BlockPos::new(0, 47, 0),
                &mut budget,
            ),
            Err(FluidInteractionError::BudgetExceeded)
        ));
        assert_eq!(budget, 0);
        // A world-tall box errors on the count, not by iterating.
        let mut budget = 4096;
        assert!(matches!(
            has_fluid_and_loaded(
                &mut gate,
                BlockPos::new(0, i32::MIN, 0),
                BlockPos::new(0, i32::MAX, 0),
                &mut budget,
            ),
            Err(FluidInteractionError::BudgetExceeded)
        ));
        assert_eq!(budget, 0);
    }

    /// The first two current accumulators live inline (no per-tick
    /// heap allocation for the water/lava pair) and further tags
    /// spill over without changing tag order, duplicate handling, or
    /// which accumulator a push reads: seeding the first and the
    /// fourth (spilled) accumulator pushes from exactly those tags.
    #[test]
    fn currents_spill_past_the_inline_pair_in_tag_order() {
        let mut interaction = EntityFluidInteraction::new([
            FluidTagId(0),
            FluidTagId(1),
            FluidTagId(2),
            FluidTagId(0),
            FluidTagId(3),
            FluidTagId(1),
        ]);
        let tags: Vec<FluidTagId> = interaction.currents.iter().map(|(tag, _)| *tag).collect();
        assert_eq!(
            tags,
            [FluidTagId(0), FluidTagId(1), FluidTagId(2), FluidTagId(3)],
            "registration order kept, duplicates dropped, spill included"
        );
        for index in [0, 3] {
            interaction
                .currents
                .get_mut(index)
                .unwrap()
                .1
                .accumulate(Vec3::new(1.0, 0.0, 0.0));
        }
        for tag in [FluidTagId(0), FluidTagId(3)] {
            let mut mob = Body {
                player: false,
                velocity: Vec3::ZERO,
                added: Vec3::ZERO,
            };
            interaction.apply_current(&mut mob, tag, 0.014).unwrap();
            assert!(
                (mob.added.x - 0.014).abs() < 1e-12,
                "tag {}: {}",
                tag.0,
                mob.added.x
            );
        }
        // An unseeded spilled tag and an unknown tag push nothing.
        for tag in [FluidTagId(2), FluidTagId(99)] {
            let mut mob = Body {
                player: false,
                velocity: Vec3::ZERO,
                added: Vec3::ZERO,
            };
            interaction.apply_current(&mut mob, tag, 0.014).unwrap();
            assert_eq!(mob.added, Vec3::ZERO, "tag {}", tag.0);
        }
    }
}
