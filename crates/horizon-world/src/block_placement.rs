//! Block placement operations used by the simple-block world-generation feature.
//!
//! Horizon copy, harmonized to the Bedrock registry: `SimpleBlockFeature`
//! dispatch onto `DoublePlantBlock.placeAt` and
//! `MossyCarpetBlock.getUpdatedState` / `createTopperWithSideChance`.
//! Registry default states are never assumed to carry vanilla property
//! values (e.g. moss `bottom`); placement states are built explicitly.
//!
//! Live caller chain (feature placement only): `generator_decoration` /
//! `live` build [`BlockPlacementBindings`] from the resource block sets,
//! `worldgen::simple_block::SimpleBlockFeature` holds the shared
//! [`BlockPlacement`] and calls `place` (flags 2) plus `schedule_tick`
//! (delay 1, for the candidate block) when the feature requests it,
//! writing through `FeatureWorld`.
//! Player block placement (`level::place`) and bone-meal growth
//! (`level::bonemeal`) are separate owners for their own paths; this
//! module is the single owner for simple-block feature placement.
//!
//! On the double-plant/moss paths, queries are resolved before writing
//! and a write error rolls back earlier writes: an error-path
//! harmonization vanilla does not need. A refused write (`Ok(false)`
//! with the old block still in place, e.g. outside the writable
//! region) of a later part keeps vanilla's observable result, and a
//! refused first (lower) write skips the remaining parts instead of
//! orphaning an upper half / topper whose state was computed against
//! a lower part that never landed; the placement still reports
//! success, as vanilla `placeAt` does, so the caller's tick
//! scheduling is unchanged. `Ok(false)` also means the write was a
//! no-op because the position already held exactly that state
//! (vanilla `Level.setBlock` / `WorldGenRegion.setBlock` return
//! false for an unchanged state): that is not a refusal, the lower
//! part is in place, and the remaining parts are still written.
use crate::{
    block_properties::{BlockPropertiesRegistry, BlockProperty, BoundBlockProperty},
    compression::invalid,
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        feature::FeatureWorld,
        placement::{PlacementContext, PlacementQueryError},
    },
};
use horizon_core::geometry::Direction;
use std::{collections::BTreeSet, io, sync::Arc};

const HORIZONTAL: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];
const SIDE_NAMES: [&str; 4] = ["north", "east", "south", "west"];

#[derive(Clone, Copy, Debug)]
enum Placement {
    Single,
    // Index into `doubles`, bounded by the registry state count,
    // which is itself `u32`-addressed (`BlockStateId`): a `u32`
    // keeps each `kinds` entry at 8 bytes instead of the 16 a
    // `usize` index costs on 64-bit, halving the table `place`
    // dispatches through for every candidate.
    Double(u32),
    Moss,
}
#[derive(Clone, Copy, Debug)]
struct DoublePlant {
    halves: [[BlockStateId; 2]; 2],
    waterlogged: bool,
}
#[derive(Clone, Copy, Debug)]
struct Moss {
    bottom: bool,
    sides: [u8; 4],
}
impl Moss {
    fn code(self) -> usize {
        self.sides
            .into_iter()
            .fold(usize::from(self.bottom), |code, side| {
                code * 3 + usize::from(side)
            })
    }
    fn has_faces(self) -> bool {
        self.bottom || self.sides.into_iter().any(|side| side != 0)
    }
}
#[derive(Debug)]
pub enum BlockPlacementError<E> {
    World(E),
    Registry(io::Error),
    Query(PlacementQueryError),
}
impl<E: std::fmt::Display> std::fmt::Display for BlockPlacementError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(error) => error.fmt(f),
            Self::Registry(error) => error.fmt(f),
            Self::Query(error) => error.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlockPlacementError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::World(error) => Some(error),
            Self::Registry(error) => Some(error),
            Self::Query(error) => Some(error),
        }
    }
}

pub struct BlockPlacementBindings<'r> {
    registry: &'r BlockRegistry,
    operations: Arc<BlockPlacement>,
}
/// Precompiled transitions shared by decoded features in one registry snapshot.
#[derive(Debug)]
pub struct BlockPlacement {
    kinds: Vec<Placement>,
    doubles: Vec<DoublePlant>,
    replaceable: BoundBlockProperty,
    air: Vec<bool>,
    defaults: Vec<BlockStateId>,
    // Per-state moss value packed into one byte: 0 for a non-moss
    // state, otherwise `Moss::code() + 1` (codes run 0..=161, so
    // the packed byte runs 1..=162). A `Vec<Option<Moss>>` spent
    // six bytes on every registry state, moss or not; decoding in
    // `moss_state` is the exact inverse of `code`.
    moss: Vec<u8>,
    moss_ids: [BlockStateId; 162],
    moss_default: BlockStateId,
}
impl<'r> BlockPlacementBindings<'r> {
    pub fn new(
        registry: &'r BlockRegistry,
        properties: &BlockPropertiesRegistry<'r>,
        double_plants: &BTreeSet<String>,
        mossy_carpets: &BTreeSet<String>,
    ) -> io::Result<Self> {
        if !std::ptr::eq(registry, properties.registry()) {
            return Err(invalid("placement properties use another registry"));
        }
        // Canonicalise the definition names once, here: the registry's
        // default lookup resolves the Bedrock bare spelling
        // (`tall_grass`, `:tall_grass`) to `minecraft:tall_grass`, but
        // the dispatch below matches exact state names, so a bare
        // double-plant name used to pass validation and then silently
        // dispatch as `Single`, and a bare/canonical pair across the
        // two sets slipped past the overlap check below. An exact
        // registered name wins, so a mod block literally named
        // `tall_grass` is not shadowed by the vanilla block.
        let canonical = |name: &String| -> io::Result<String> {
            if registry.block_names().any(|exact| exact == name.as_str()) {
                return Ok(name.clone());
            }
            let canonical = match name.split_once(':') {
                None if !name.is_empty() => Some(format!("minecraft:{name}")),
                Some(("", path)) if !path.is_empty() => Some(format!("minecraft:{path}")),
                _ => None,
            };
            match canonical {
                Some(canonical)
                    if registry
                        .block_names()
                        .any(|exact| exact == canonical.as_str()) =>
                {
                    Ok(canonical)
                }
                _ => Err(invalid("unknown placement definition")),
            }
        };
        let double_plants: BTreeSet<String> =
            double_plants.iter().map(&canonical).collect::<io::Result<_>>()?;
        let mossy_carpets: BTreeSet<String> =
            mossy_carpets.iter().map(&canonical).collect::<io::Result<_>>()?;
        // `MossyCarpetBlock` is only pale moss carpet; another name here
        // would silently place pale moss states, so reject it instead.
        // The bound name is the exact registered spelling the
        // canonicalisation above resolved to: a palette registering
        // the carpet under the bare Bedrock spelling
        // (`pale_moss_carpet` / `:pale_moss_carpet`, exact name wins)
        // binds that block, exactly as a bare double-plant name binds
        // its block, instead of being rejected as unsupported while
        // the moss table below still hard-coded the canonical name.
        // Two distinct registered spellings bound at once are two
        // different blocks claiming the one moss table: reject.
        let moss_name = match mossy_carpets.len() {
            0 => None,
            1 => {
                let name = mossy_carpets.iter().next().unwrap();
                if !matches!(
                    name.as_str(),
                    "minecraft:pale_moss_carpet" | "pale_moss_carpet" | ":pale_moss_carpet"
                ) {
                    return Err(invalid("unsupported mossy carpet placement"));
                }
                Some(name.as_str())
            }
            _ => return Err(invalid("ambiguous mossy carpet placement")),
        };
        // A name in both sets would silently dispatch as a double plant
        // (the `kinds` match below checks it first) while still forcing
        // the full 162-state moss table; reject the ambiguous binding.
        if double_plants.iter().any(|name| mossy_carpets.contains(name)) {
            return Err(invalid(
                "placement definition is both double plant and mossy carpet",
            ));
        }
        let default = |name: &str| {
            registry
                .default_state(name)
                .ok_or_else(|| invalid("missing placement block"))
        };
        let mut kinds = Vec::with_capacity(registry.len());
        let mut air = Vec::with_capacity(registry.len());
        let mut doubles = Vec::new();
        // `defaults` and `moss` also grow by exactly one entry per
        // registry state below, like `kinds`/`air`: size them once
        // instead of reallocating through every growth step.
        let mut defaults = Vec::with_capacity(registry.len());
        let mut moss = Vec::with_capacity(registry.len());
        let mut moss_ids = [None; 162];
        // States of one block are consecutive in the registry, and
        // the default id, air test and set memberships below are
        // functions of the block name alone: cache them for a run of
        // same-name states instead of repeating the default hash
        // lookup, the nine-name air match and two `BTreeSet` probes
        // for every state (162 times for the moss carpet alone).
        // The cache is keyed by exact name equality with the
        // previous state, so a name that recurs after another block
        // is simply resolved again; nothing is assumed about order.
        let mut last: Option<(&str, BlockStateId, bool, bool, bool)> = None;
        for index in 0..registry.len() {
            let id = BlockStateId(index as u32);
            let state = registry.state(id).unwrap();
            let (default_id, is_air, is_double, is_moss) = match last {
                Some((name, default_id, is_air, is_double, is_moss))
                    if name == state.name.as_str() =>
                {
                    (default_id, is_air, is_double, is_moss)
                }
                _ => {
                    let default_id = default(&state.name)?;
                    // `isAir` is a block-type test, not a
                    // default-state test: every state of an
                    // air-family block is empty, and a Bedrock-shaped
                    // palette without `cave_air`/`void_air` simply
                    // never presents those names. The bare and
                    // empty-namespace spellings count too, exactly as
                    // a bare-registered pale moss carpet binds above
                    // and as `chunk`'s air test already treats them:
                    // a palette registering `air` bare otherwise made
                    // every double plant refuse, its empty position
                    // above never reading as empty.
                    let is_air = matches!(
                        state.name.as_str(),
                        "minecraft:air"
                            | "minecraft:cave_air"
                            | "minecraft:void_air"
                            | "air"
                            | ":air"
                            | "cave_air"
                            | ":cave_air"
                            | "void_air"
                            | ":void_air"
                    );
                    let is_double = double_plants.contains(&state.name);
                    let is_moss = mossy_carpets.contains(&state.name);
                    last = Some((state.name.as_str(), default_id, is_air, is_double, is_moss));
                    (default_id, is_air, is_double, is_moss)
                }
            };
            defaults.push(default_id);
            air.push(is_air);
            let kind = if is_double {
                let waterlogged = state.properties.contains_key("waterlogged");
                let mut halves = [[id; 2]; 2];
                // One descriptor clone per state, reused for all
                // four half/water combinations: each lookup only
                // overwrites the `half` (and, when present,
                // `waterlogged`) property, so the descriptor seen
                // by `registry.id` is identical to a fresh clone
                // with those inserts, without cloning the name and
                // property map four times. Without a `waterlogged`
                // property the two water slots are the same
                // descriptor, so the second slot copies the first
                // instead of repeating the identical lookup.
                let mut descriptor = state.clone();
                for half in 0..2 {
                    descriptor.properties.insert(
                        "half".into(),
                        if half == 0 { "lower" } else { "upper" }.into(),
                    );
                    for water in 0..2 {
                        if waterlogged {
                            descriptor.properties.insert(
                                "waterlogged".into(),
                                if water == 0 { "false" } else { "true" }.into(),
                            );
                        } else if water == 1 {
                            halves[half][1] = halves[half][0];
                            continue;
                        }
                        halves[half][water] = registry
                            .id(&descriptor)
                            .ok_or_else(|| invalid("missing double-plant transition"))?;
                    }
                }
                let selected = u32::try_from(doubles.len())
                    .map_err(|_| invalid("too many double-plant transitions"))?;
                doubles.push(DoublePlant {
                    halves,
                    waterlogged,
                });
                Placement::Double(selected)
            } else if is_moss {
                Placement::Moss
            } else {
                Placement::Single
            };
            kinds.push(kind);
            // Only parse moss states when a mossy carpet can be placed;
            // a registry carrying pale moss in another (Bedrock) shape
            // must not fail bindings that never place it.
            // `is_moss` is exactly `moss_name == Some(name)`: the
            // bound moss name above is the sole element of
            // `mossy_carpets`, or `None` when that set is empty.
            let value = if is_moss {
                let bottom = match state.properties.get("bottom").map(String::as_str) {
                    Some("true") => true,
                    Some("false") => false,
                    _ => return Err(invalid("invalid moss bottom")),
                };
                let mut sides = [0; 4];
                for (slot, name) in sides.iter_mut().zip(SIDE_NAMES) {
                    *slot = match state.properties.get(name).map(String::as_str) {
                        Some("none") => 0,
                        Some("low") => 1,
                        Some("tall") => 2,
                        _ => return Err(invalid("invalid moss side")),
                    };
                }
                let value = Moss { bottom, sides };
                if moss_ids[value.code()].replace(id).is_some() {
                    return Err(invalid("ambiguous moss state"));
                }
                Some(value)
            } else {
                None
            };
            moss.push(value.map_or(0, |value| value.code() as u8 + 1));
        }
        // Plain air is not required either: it only ever served as
        // the inert moss-table filler below, and that table is read
        // solely for `Placement::Moss`, which requires a bound mossy
        // carpet and therefore the complete real table. Requiring an
        // air default made bindings fail outright on a palette
        // without one, even for single-block placement that never
        // reads the empty-above test (which is name-based above, so
        // `cave_air`/`void_air` still count as empty without it).
        let filler = registry
            .default_state("minecraft:air")
            .unwrap_or(BlockStateId(0));
        // The 162-state moss table is only required when a mossy carpet
        // can actually be placed; other registries (e.g. a Bedrock
        // palette without pale moss) must not fail binding construction.
        let (moss_ids, moss_default) = match moss_name {
            None => ([filler; 162], filler),
            Some(name) => (
                moss_ids
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| invalid("incomplete moss states"))?
                    .try_into()
                    .map_err(|_| invalid("invalid moss state count"))?,
                default(name)?,
            ),
        };
        Ok(Self {
            registry,
            operations: Arc::new(BlockPlacement {
                kinds,
                doubles,
                replaceable: properties.bind(BlockProperty::Replaceable),
                air,
                defaults,
                moss,
                moss_ids,
                moss_default,
            }),
        })
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    pub fn operations(&self) -> Arc<BlockPlacement> {
        self.operations.clone()
    }
}
impl BlockPlacement {
    fn moss_state(&self, state: BlockStateId) -> Option<Moss> {
        // Bounds-safe: an unregistered neighbour id (e.g. an
        // unmapped Bedrock palette state) reads as non-moss, never
        // a panic and never a placement error.
        let packed = *self.moss.get(state.0 as usize)?;
        if packed == 0 {
            return None;
        }
        // Inverse of `Moss::code`: `bottom * 81` plus the four
        // sides as base-3 digits, north most significant.
        let code = usize::from(packed - 1);
        let mut rest = code % 81;
        let mut sides = [0; 4];
        for slot in sides.iter_mut().rev() {
            *slot = (rest % 3) as u8;
            rest /= 3;
        }
        Some(Moss {
            bottom: code >= 81,
            sides,
        })
    }
    fn moss_base<E>(&self) -> Result<Moss, BlockPlacementError<E>> {
        // Only reachable for `Placement::Moss`, which requires a bound
        // mossy carpet and therefore a complete moss table; surface a
        // broken invariant as an error instead of panicking.
        self.moss_state(self.moss_default).ok_or_else(|| {
            BlockPlacementError::Registry(invalid("missing moss placement state"))
        })
    }
    fn updated_moss<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        state: Moss,
        position: [i32; 3],
        force: bool,
        // A neighbour whose moss value is already known because it is
        // about to be written (the lower carpet under a topper, or the
        // topper above the lower carpet): resolving queries before any
        // write must still see that pending state, not the old block.
        known: Option<([i32; 3], Option<Moss>)>,
    ) -> Result<Moss, BlockPlacementError<W::Error>> {
        let force = force | state.bottom;
        let mut result = state;
        let mut above = None;
        let mut below = None;
        // The known carpet below a forced topper update decides a
        // side on its own when it has no side there: attached or
        // not, the below check in the loop forces that side to
        // `none`, so issuing the attachment query for it only
        // repeats the neighbour/face-sturdy/collision work and can
        // fail the whole placement on a neighbour the result never
        // reads (the same reason the coordinate-edge skip below
        // never queries past the range). Only the forced update
        // is predetermined this way: unforced, an initial `tall`
        // side skips the below check and still needs attachment.
        let known_below = match known {
            Some((at, Some(moss))) if Some(at) == relative(position, Direction::Down) => {
                Some(moss)
            }
            _ => None,
        };
        for (index, direction) in HORIZONTAL.into_iter().enumerate() {
            if force && !state.bottom && known_below.is_some_and(|moss| moss.sides[index] == 0) {
                result.sides[index] = 0;
                continue;
            }
            // No neighbour past the coordinate range (e.g. east of
            // `i32::MAX`): nothing to attach to, and querying would
            // wrap to / fail on the opposite extreme, the same
            // aliasing the checked above/below reads avoid.
            let attached = relative(position, direction).is_some()
                && world
                    .attachment_at(position, direction)
                    .map_err(BlockPlacementError::Query)?;
            let mut side = if attached {
                if force { 1 } else { state.sides[index] }
            } else {
                0
            };
            if side == 1 {
                let upper = match above {
                    Some(value) => value,
                    None => {
                        let at = relative(position, Direction::Up);
                        let value = match known {
                            Some((at_known, value)) if Some(at_known) == at => value,
                            // Above the coordinate range there is no
                            // moss neighbour (vanilla reads air outside
                            // the build height), never the wrapped
                            // position at the opposite extreme.
                            _ => match at {
                                Some(at) => self.moss_state(
                                    world.block(at).map_err(BlockPlacementError::World)?,
                                ),
                                None => None,
                            },
                        };
                        above = Some(value);
                        value
                    }
                };
                if upper.is_some_and(|value| !value.bottom && value.sides[index] != 0) {
                    side = 2;
                }
                if !state.bottom {
                    let lower = match below {
                        Some(value) => value,
                        None => {
                            let at = relative(position, Direction::Down);
                            let value = match known {
                                Some((at_known, value)) if Some(at_known) == at => value,
                                _ => match at {
                                    Some(at) => self.moss_state(
                                        world.block(at).map_err(BlockPlacementError::World)?,
                                    ),
                                    None => None,
                                },
                            };
                            below = Some(value);
                            value
                        }
                    };
                    if lower.is_some_and(|value| value.sides[index] == 0) {
                        side = 0;
                    }
                }
            }
            result.sides[index] = side;
        }
        Ok(result)
    }
    fn topper<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        position: [i32; 3],
        above: [i32; 3],
        // The state already read at `above` by the caller (for
        // rollback): no write happens between that read and here, so
        // re-reading the cell would only repeat the world query.
        current: BlockStateId,
        lower: Moss,
    ) -> Result<Option<(BlockStateId, Moss)>, BlockPlacementError<W::Error>> {
        let current_moss = self.moss_state(current);
        if current_moss.is_some_and(|value| value.bottom)
            || (current_moss.is_none() && !self.replaceable.contains(current))
        {
            return Ok(None);
        }
        let mut state = self.moss_base()?;
        state.bottom = false;
        state.sides = [0; 4];
        state = self.updated_moss(world, state, above, true, Some((position, Some(lower))))?;
        for side in &mut state.sides {
            if *side != 0
                && !world
                    .next_world_boolean()
                    .map_err(BlockPlacementError::Query)?
            {
                *side = 0;
            }
        }
        let id = self.moss_ids[state.code()];
        // Vanilla `createTopperWithSideChance` returns the topper only
        // when it has faces AND differs from the block already above
        // (`topper != above`, as the `level::place` / `level::bonemeal`
        // copies keep). An identical existing topper yields no topper,
        // so `placeAt` does not rewrite it or raise the lower carpet.
        Ok((state.has_faces() && id != current).then_some((id, state)))
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: [i32; 3],
        flags: i32,
    ) -> Result<bool, BlockPlacementError<W::Error>> {
        let kind = *self.kinds.get(state.0 as usize).ok_or_else(|| {
            BlockPlacementError::Registry(invalid("unregistered placement candidate"))
        })?;
        match kind {
            Placement::Single => {
                world
                    .set_block(position, state, flags)
                    .map_err(BlockPlacementError::World)?;
            }
            Placement::Double(index) => {
                // At the top of the coordinate range there is no
                // empty position above, so the feature refuses, as
                // it does for a non-empty block above; wrapping
                // would read/write the upper half at `i32::MIN`.
                let Some(above) = relative(position, Direction::Up) else {
                    return Ok(false);
                };
                let current = world.block(above).map_err(BlockPlacementError::World)?;
                // `SimpleBlockFeature`: `!level.isEmptyBlock(pos.above())`
                // refuses — empty is air only, not replaceable/fluid.
                // An unregistered state above is not air either, so
                // it refuses instead of erroring the whole feature.
                if !self.air.get(current.0 as usize).copied().unwrap_or(false) {
                    return Ok(false);
                }
                let plant = self.doubles[index as usize];
                // The state being overwritten, read before any write
                // (the caller already read this position for the
                // survival check) so a failed upper write can roll
                // the lower half back instead of orphaning it: the
                // pre-read queries below only cover query failures,
                // not a `set_block` error on the second half. Raw
                // read, not `read`: restoring must not newly reject
                // an unregistered state the write would have replaced.
                let previous = world.block(position).map_err(BlockPlacementError::World)?;
                // Resolve both waterlogged values before writing either
                // half: `DoublePlantBlock.placeAt` reads the fluid at each
                // position, and the lower write cannot change the fluid
                // above, so pre-reading is output-identical. Querying the
                // upper half after writing the lower would leave an orphan
                // lower half in the world when the query fails.
                let mut water = [false; 2];
                if plant.waterlogged {
                    for (slot, at) in water.iter_mut().zip([position, above]) {
                        *slot = world.water_at(at).map_err(BlockPlacementError::Query)?;
                    }
                }
                let lower_state = plant.halves[0][usize::from(water[0])];
                let lower_written = world
                    .set_block(position, lower_state, flags)
                    .map_err(BlockPlacementError::World)?;
                if !lower_written && previous != lower_state {
                    // Refused lower half (e.g. below the build
                    // height while the position above is writable):
                    // writing the upper half would orphan it. An
                    // unchanged lower half (`previous == lower_state`,
                    // `setBlock` returning false for a no-op write)
                    // is already in place, so the upper half is
                    // still written, as vanilla `placeAt` does.
                    return Ok(true);
                }
                if let Err(error) = world.set_block(
                    above,
                    plant.halves[1][usize::from(water[1])],
                    flags,
                ) {
                    // Best-effort rollback; the upper error is the
                    // one reported either way.
                    let _ = world.set_block(position, previous, flags);
                    return Err(BlockPlacementError::World(error));
                }
            }
            Placement::Moss => {
                // The state being overwritten above is read before
                // any write (it is already read by the caller /
                // `topper`) so a failed topper or raised write rolls
                // back instead of leaving a partial carpet behind,
                // the write-error counterpart of the query pre-reads
                // below. Raw read, as in the double-plant arm. The
                // overwritten lower state is read further down, only
                // when a topper actually needs it.
                // `None` at the top of the coordinate range: the
                // lower carpet is still written, with no topper.
                let above = relative(position, Direction::Up);
                let previous_above = match above {
                    Some(at) => Some(world.block(at).map_err(BlockPlacementError::World)?),
                    None => None,
                };
                // `MossyCarpetBlock.placeAt` starts from BOTTOM=true;
                // do not inherit the registry default's bottom/sides.
                let mut base = self.moss_base()?;
                base.bottom = true;
                base.sides = [0; 4];
                // The cell above is already known from the rollback
                // read, and nothing writes before this update, so
                // pass it as the known neighbour instead of letting
                // `updated_moss` query the same cell again for its
                // tall-side check.
                let lower = self.updated_moss(
                    world,
                    base,
                    position,
                    true,
                    match (above, previous_above) {
                        (Some(at), Some(id)) => Some((at, self.moss_state(id))),
                        _ => None,
                    },
                )?;
                // Resolve the topper and the raised lower state before
                // writing anything: its attachment/random queries can
                // fail, and writing the lower carpet first would leave a
                // partial moss placement in the world on such a failure
                // (the same orphan the double-plant path pre-reads its
                // water queries to avoid). The pending lower/topper
                // states are passed as `known` neighbours, so the
                // precomputed states are identical to the vanilla
                // write-then-update order; only the random draws move
                // ahead of the lower write.
                // No position above the coordinate range: no topper
                // (and no side-chance draws for one that cannot land).
                let top = match (above, previous_above) {
                    (Some(at), Some(current)) => {
                        self.topper(world, position, at, current, lower)?
                    }
                    _ => None,
                };
                // Derive the raised lower state instead of running
                // `updated_moss` on `position` a second time: that
                // re-issued all four attachment queries (neighbour
                // read + face-sturdy + collision shape each in the
                // live world) against neighbours nothing has written
                // since `lower` was computed. `lower` was built with
                // `force` and `bottom`, so a non-`none` side is
                // exactly "attached that way", and the raised update
                // (same force/bottom, topper known above, no
                // below-check for a bottom carpet) maps each attached
                // side to `tall` when the topper has a side there and
                // `low` otherwise — including dropping a `tall` the
                // old block above had caused when the new topper has
                // no side there.
                let raised = top.map(|(_, top_state)| {
                    let mut raised = lower;
                    for (side, top_side) in raised.sides.iter_mut().zip(top_state.sides) {
                        if *side != 0 {
                            *side = if top_side != 0 { 2 } else { 1 };
                        }
                    }
                    raised
                });
                // The overwritten lower state is only read when a
                // topper exists: it decides the refused-lower skip
                // below and the rollback target, and with no topper
                // neither can happen (a refused or unchanged lower
                // write returns success with nothing further to
                // write), so reading it unconditionally spent a
                // world query on every topper-less placement — and
                // on every placement whose attachment/random query
                // above fails. Reading it here, after the queries
                // but before any write, still sees the state being
                // overwritten, as the queries write nothing.
                let previous = match top {
                    Some(_) => Some(world.block(position).map_err(BlockPlacementError::World)?),
                    None => None,
                };
                let lower_state = self.moss_ids[lower.code()];
                let lower_written = world
                    .set_block(position, lower_state, flags)
                    .map_err(BlockPlacementError::World)?;
                if !lower_written && previous.is_some_and(|previous| previous != lower_state) {
                    // Refused lower carpet: the precomputed topper
                    // assumed that carpet below it (its sides are
                    // forced to `none` wherever the lower carpet has
                    // none), so writing it would orphan a topper
                    // computed against a carpet that never landed.
                    // An unchanged lower carpet (`previous ==
                    // lower_state`, `setBlock` returning false for a
                    // no-op write) is already in place, so the
                    // topper and raised writes still happen, as
                    // vanilla `placeAt` does.
                    return Ok(true);
                }
                if let (
                    Some((top, _)),
                    Some(raised),
                    Some(above),
                    Some(previous_above),
                    Some(previous),
                ) = (top, raised, above, previous_above, previous)
                {
                    // Vanilla `placeAt` recomputes the raised lower
                    // state by re-reading the block above after the
                    // topper write. If that write is refused
                    // (`Ok(false)`: outside the writable region or
                    // build height), the old block is still above and
                    // the recomputation reproduces the lower state
                    // already written, which accounted for that old
                    // block. Writing the precomputed raised state
                    // would raise sides toward a topper that is not
                    // there, so only write it when the topper landed.
                    // Landed includes an unchanged topper
                    // (`previous_above == top`): `topper` already
                    // returns `None` for an identical existing
                    // topper, so that arm is unreachable today, but
                    // `Ok(false)` alone must not be read as refused.
                    let top_written = match world.set_block(above, top, flags) {
                        Ok(written) => written || previous_above == top,
                        Err(error) => {
                            let _ = world.set_block(position, previous, flags);
                            return Err(BlockPlacementError::World(error));
                        }
                    };
                    if top_written {
                        if let Err(error) =
                            world.set_block(position, self.moss_ids[raised.code()], flags)
                        {
                            let _ = world.set_block(position, previous, flags);
                            let _ = world.set_block(above, previous_above, flags);
                            return Err(BlockPlacementError::World(error));
                        }
                    }
                }
            }
        }
        Ok(true)
    }
    /// Vanilla `SimpleBlockFeature` schedules
    /// `level.scheduleTick(pos, state.getBlock(), 1)` for the
    /// *candidate* state, not whatever block the world holds at the
    /// position afterwards: `setBlock` may refuse the write (outside
    /// the writable region it returns false and the old block stays),
    /// and re-reading the position would then schedule a tick for
    /// that old block instead of the candidate.
    pub fn schedule_tick<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        candidate: BlockStateId,
        position: [i32; 3],
        delay: i32,
    ) -> Result<(), BlockPlacementError<W::Error>> {
        let block = *self.defaults.get(candidate.0 as usize).ok_or_else(|| {
            BlockPlacementError::Registry(invalid("unregistered placement candidate"))
        })?;
        world
            .schedule_block_tick(position, block, delay)
            .map_err(BlockPlacementError::Query)
    }
}
/// Checked neighbour position: `None` past the coordinate range,
/// where a wrapping step would alias the opposite extreme
/// (`i32::MAX + 1` reading/writing at `i32::MIN`).
fn relative(position: [i32; 3], direction: Direction) -> Option<[i32; 3]> {
    let step = direction.normal();
    let mut neighbour = [0; 3];
    for (slot, (coordinate, step)) in neighbour.iter_mut().zip(position.into_iter().zip(step)) {
        *slot = coordinate.checked_add(step)?;
    }
    Some(neighbour)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        collision::CachedCollisionRegistry, heightmap::HeightmapType,
        worldgen::anchor::WorldGenerationContext,
    };
    use horizon_core::nbt::Tag;
    use std::collections::BTreeMap;

    const AIR: BlockStateId = BlockStateId(0);
    const SHORT_GRASS: BlockStateId = BlockStateId(4);
    const TALL_LOWER: BlockStateId = BlockStateId(5);
    const TALL_UPPER: BlockStateId = BlockStateId(7);

    fn bindings(mossy: bool) -> io::Result<Arc<BlockPlacement>> {
        bindings_with(mossy, false, false)
    }

    fn tall_grass() -> BTreeSet<String> {
        BTreeSet::from(["minecraft:tall_grass".to_string()])
    }

    fn bindings_with(
        mossy: bool,
        overlap: bool,
        full_moss: bool,
    ) -> io::Result<Arc<BlockPlacement>> {
        let mossy_carpets = if mossy {
            BTreeSet::from(["minecraft:pale_moss_carpet".to_string()])
        } else {
            BTreeSet::new()
        };
        let double_plants = if overlap {
            BTreeSet::from([
                "minecraft:tall_grass".to_string(),
                "minecraft:pale_moss_carpet".to_string(),
            ])
        } else {
            tall_grass()
        };
        bindings_full(full_moss, true, true, double_plants, mossy_carpets)
    }

    fn bindings_full(
        full_moss: bool,
        full_air: bool,
        has_air: bool,
        double_plants: BTreeSet<String>,
        mossy_carpets: BTreeSet<String>,
    ) -> io::Result<Arc<BlockPlacement>> {
        bindings_full_moss_name(
            full_moss,
            full_air,
            has_air,
            double_plants,
            mossy_carpets,
            "minecraft:pale_moss_carpet",
            "minecraft:air",
        )
    }

    fn bindings_full_moss_name(
        full_moss: bool,
        full_air: bool,
        has_air: bool,
        double_plants: BTreeSet<String>,
        mossy_carpets: BTreeSet<String>,
        // The registered name of the pale moss states, so a palette
        // carrying the bare Bedrock spelling can be exercised too.
        moss_name: &str,
        // Likewise the registered name of the plain-air state.
        air_name: &str,
    ) -> io::Result<Arc<BlockPlacement>> {
        // `full_air: false` is the Bedrock-shaped palette: plain air
        // only, no `cave_air`/`void_air` states or defaults at all.
        // `has_air: false` drops plain air too.
        let plain: Vec<&str> = if full_air {
            vec![
                air_name,
                "minecraft:cave_air",
                "minecraft:void_air",
                "minecraft:stone",
                "minecraft:short_grass",
            ]
        } else if has_air {
            vec![air_name, "minecraft:stone", "minecraft:short_grass"]
        } else {
            vec!["minecraft:stone", "minecraft:short_grass"]
        };
        let mut states: Vec<Tag> = plain
            .iter()
            .map(|name| Tag::String((*name).into()))
            .collect();
        for half in ["lower", "upper"] {
            for waterlogged in ["false", "true"] {
                states.push(Tag::compound([
                    ("id", Tag::String("minecraft:tall_grass".into())),
                    (
                        "properties",
                        Tag::Compound(BTreeMap::from([
                            ("half".into(), Tag::String(half.into())),
                            ("waterlogged".into(), Tag::String(waterlogged.into())),
                        ])),
                    ),
                ]));
            }
        }
        if full_moss {
            // All 162 Java moss states, in `Moss::code` order, so the
            // state at index `9 + code` is the one `moss_ids[code]`
            // resolves to.
            for code in 0..162usize {
                let mut rest = code % 81;
                let mut sides = [0usize; 4];
                for slot in sides.iter_mut().rev() {
                    *slot = rest % 3;
                    rest /= 3;
                }
                let mut properties = BTreeMap::from([(
                    "bottom".into(),
                    Tag::String(if code >= 81 { "true" } else { "false" }.into()),
                )]);
                for (name, side) in SIDE_NAMES.into_iter().zip(sides) {
                    properties.insert(
                        name.into(),
                        Tag::String(["none", "low", "tall"][side].into()),
                    );
                }
                states.push(Tag::compound([
                    ("id", Tag::String(moss_name.into())),
                    ("properties", Tag::Compound(properties)),
                ]));
            }
        } else {
            // Pale moss in a non-Java shape: no bottom/side properties.
            states.push(Tag::String(moss_name.into()));
        }
        let mut defaults: BTreeMap<_, _> = plain
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        defaults.insert(
            "minecraft:tall_grass".into(),
            Tag::Int(plain.len() as i32),
        );
        defaults.insert(moss_name.into(), Tag::Int(plain.len() as i32 + 4));
        // Leak the registry/properties: bindings borrow them, the test
        // only needs the owned operations.
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states.clone())),
                ("defaults", Tag::Compound(defaults)),
            ]))
            .unwrap(),
        ));
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(vec![])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let collision_tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&collision_tag, registry).unwrap();
        let blocks = plain
            .iter()
            .copied()
            .chain(["minecraft:tall_grass", moss_name])
            .map(|name| {
                (
                    name.into(),
                    // Definition flag 4 = replaceable.
                    Tag::Byte(if name == air_name || name == "minecraft:short_grass" {
                        4
                    } else {
                        0
                    }),
                )
            })
            .collect();
        let properties: &'static BlockPropertiesRegistry<'static> = Box::leak(Box::new(
            BlockPropertiesRegistry::from_nbt(
                &Tag::compound([
                    ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                    ("states", Tag::List(states)),
                    ("blocks", Tag::Compound(blocks)),
                    ("occlusion", collision_tag),
                ]),
                &collisions,
            )
            .unwrap(),
        ));
        Ok(BlockPlacementBindings::new(
            registry,
            properties,
            &double_plants,
            &mossy_carpets,
        )?
        .operations())
    }

    #[derive(Default)]
    struct World {
        cells: BTreeMap<[i32; 3], BlockStateId>,
        block_reads: Vec<[i32; 3]>,
        writes: Vec<([i32; 3], BlockStateId)>,
        flags_seen: Vec<i32>,
        ticks: Vec<([i32; 3], BlockStateId, i32)>,
        fail_water_above: bool,
        water: BTreeSet<[i32; 3]>,
        attached: bool,
        attach_only_y: Option<i32>,
        fail_attachment_above: bool,
        attachment_directions: Vec<Direction>,
        boolean: Option<bool>,
        boolean_sequence: Vec<bool>,
        boolean_draws: usize,
        fail_write_y: Option<i32>,
        fail_write_state: Option<BlockStateId>,
        refuse_write_y: Option<i32>,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.block_reads.push(position);
            Ok(self.cells.get(&position).copied().unwrap_or(AIR))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            flags: i32,
        ) -> Result<bool, String> {
            if self.refuse_write_y == Some(position[1]) {
                return Ok(false);
            }
            // Vanilla `Level.setBlock` / `WorldGenRegion.setBlock`
            // return false for an unchanged state too: a no-op
            // write, not a refusal, and nothing is recorded.
            if self.cells.get(&position).copied().unwrap_or(AIR) == state {
                return Ok(false);
            }
            if self.fail_write_y == Some(position[1]) || self.fail_write_state == Some(state) {
                return Err("write failed".into());
            }
            self.cells.insert(position, state);
            self.writes.push((position, state));
            self.flags_seen.push(flags);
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
            _kind: HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(64)
        }
        fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
            if self.fail_water_above && position[1] == 65 {
                return Err(PlacementQueryError::Unavailable);
            }
            Ok(self.water.contains(&position))
        }
        fn attachment_at(
            &mut self,
            position: [i32; 3],
            direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            self.attachment_directions.push(direction);
            if self.fail_attachment_above && position[1] == 65 {
                return Err(PlacementQueryError::Unavailable);
            }
            Ok(self.attached && self.attach_only_y.is_none_or(|y| y == position[1]))
        }
        fn next_world_boolean(&mut self) -> Result<bool, PlacementQueryError> {
            self.boolean_draws += 1;
            if self.boolean_sequence.is_empty() {
                Ok(self.boolean.unwrap_or(true))
            } else {
                Ok(self.boolean_sequence.remove(0))
            }
        }
        fn schedule_block_tick(
            &mut self,
            position: [i32; 3],
            block: BlockStateId,
            delay: i32,
        ) -> Result<(), PlacementQueryError> {
            self.ticks.push((position, block, delay));
            Ok(())
        }
    }

    #[test]
    fn double_plant_refuses_replaceable_above_and_places_into_air() {
        let operations = bindings(false).unwrap();
        // Vanilla `isEmptyBlock` is air only: replaceable short grass
        // above refuses the whole placement, with no writes.
        let mut world = World::default();
        world.cells.insert([0, 65, 0], SHORT_GRASS);
        assert!(!operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert!(world.writes.is_empty());
        let mut world = World::default();
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert_eq!(
            world.writes,
            [([0, 64, 0], TALL_LOWER), ([0, 65, 0], TALL_UPPER)]
        );
    }

    #[test]
    fn double_plant_water_query_failure_writes_no_orphan_lower_half() {
        let operations = bindings(false).unwrap();
        let mut world = World {
            fail_water_above: true,
            ..World::default()
        };
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).is_err());
        assert!(world.writes.is_empty());
    }

    #[test]
    fn upper_write_failure_rolls_back_the_lower_write() {
        // Query failures were already pre-read; a `set_block` error
        // on the second write must not orphan the first either. The
        // rollback restores the overwritten state (short grass), not
        // air, and the original error still propagates.
        let operations = bindings(false).unwrap();
        let mut world = World {
            fail_write_y: Some(65),
            ..World::default()
        };
        world.cells.insert([0, 64, 0], SHORT_GRASS);
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).is_err());
        assert_eq!(
            world.writes,
            [([0, 64, 0], TALL_LOWER), ([0, 64, 0], SHORT_GRASS)]
        );
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&SHORT_GRASS));
        assert!(!world.cells.contains_key(&[0, 65, 0]));
        // Moss topper write failure: same rollback of the lower carpet.
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            fail_write_y: Some(65),
            ..World::default()
        };
        world.cells.insert([0, 64, 0], SHORT_GRASS);
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .is_err()
        );
        assert_eq!(
            world.writes,
            [([0, 64, 0], BlockStateId(9 + 121)), ([0, 64, 0], SHORT_GRASS)]
        );
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&SHORT_GRASS));
        // Moss raised write failure (the tall lower state, code 161):
        // both the lower carpet and the topper are rolled back.
        let mut world = World {
            attached: true,
            fail_write_state: Some(BlockStateId(9 + 161)),
            ..World::default()
        };
        world.cells.insert([0, 64, 0], SHORT_GRASS);
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .is_err()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], SHORT_GRASS),
                ([0, 65, 0], AIR),
            ]
        );
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&SHORT_GRASS));
        assert_eq!(world.cells.get(&[0, 65, 0]), Some(&AIR));
    }

    #[test]
    fn double_plant_and_mossy_carpet_overlap_is_rejected() {
        // Without the overlap check this binding would dispatch pale
        // moss as a double plant; it must fail at construction.
        assert!(bindings_with(true, true, false).is_err());
    }

    #[test]
    fn bare_bedrock_spellings_dispatch_like_canonical_names() {
        // The registry resolves `tall_grass` / `:tall_grass` to
        // `minecraft:tall_grass`, so bindings must too: a bare
        // double-plant name used to pass validation and then dispatch
        // as a single block, writing only the lower half.
        for spelling in ["tall_grass", ":tall_grass"] {
            let operations = bindings_full(
                false,
                true,
                true,
                BTreeSet::from([spelling.to_string()]),
                BTreeSet::new(),
            )
            .unwrap();
            let mut world = World::default();
            assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
            assert_eq!(
                world.writes,
                [([0, 64, 0], TALL_LOWER), ([0, 65, 0], TALL_UPPER)]
            );
        }
        // A bare mossy-carpet name likewise binds the pale moss
        // placement (lower, topper, raised lower) instead of being
        // rejected as an unsupported carpet.
        let operations = bindings_full(
            true,
            true,
            true,
            tall_grass(),
            BTreeSet::from(["pale_moss_carpet".to_string()]),
        )
        .unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        // The overlap rejection sees through spellings, both ways.
        for (double, mossy) in [
            ("pale_moss_carpet", "minecraft:pale_moss_carpet"),
            ("minecraft:pale_moss_carpet", ":pale_moss_carpet"),
        ] {
            assert!(
                bindings_full(
                    true,
                    true,
                    true,
                    BTreeSet::from([double.to_string()]),
                    BTreeSet::from([mossy.to_string()]),
                )
                .is_err()
            );
        }
        // An unknown bare name is still rejected, not guessed.
        assert!(
            bindings_full(
                false,
                true,
                true,
                BTreeSet::from(["no_such_plant".to_string()]),
                BTreeSet::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn bare_registered_pale_moss_carpet_binds_like_the_canonical_name() {
        // A palette registering the carpet under the bare Bedrock
        // spelling (exact name wins in the canonicalisation) used to
        // be rejected as an unsupported mossy carpet, and the moss
        // table hard-coded the canonical name, even though a bare
        // double-plant name binds its block. The bare-registered
        // carpet must bind and place lower, topper and raised lower
        // exactly as the canonical-registered one does.
        let operations = bindings_full_moss_name(
            true,
            true,
            true,
            tall_grass(),
            BTreeSet::from(["pale_moss_carpet".to_string()]),
            "pale_moss_carpet",
            "minecraft:air",
        )
        .unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        // The canonical definition against the bare registry is not
        // guessed in reverse: no such registered block, as with a
        // canonical double-plant name against a bare registry.
        assert!(
            bindings_full_moss_name(
                true,
                true,
                true,
                tall_grass(),
                BTreeSet::from(["minecraft:pale_moss_carpet".to_string()]),
                "pale_moss_carpet",
                "minecraft:air",
            )
            .is_err()
        );
    }

    #[test]
    fn moss_places_lower_topper_and_raised_lower() {
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        // Candidate is the first moss state (index 9); writes are the
        // lower carpet (bottom, all sides low: code 121), the topper
        // (no bottom, all sides low: code 40), then the lower carpet
        // raised to tall sides by the topper (code 161).
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
    }

    #[test]
    fn moss_raised_lower_derives_without_requerying_attachment() {
        // The raised lower state used to run `updated_moss` on the
        // lower position again: four more attachment queries (each a
        // neighbour read plus face-sturdy/collision work in the live
        // world) against neighbours nothing had written. It is now
        // derived from the lower/topper sides, so a placement with a
        // topper queries attachment eight times (lower + topper),
        // not twelve, with identical writes — including when a
        // side-chance draw drops a topper side (that lower side
        // stays low, code 152, not tall) and when an existing
        // partial topper had already raised one lower side (lower
        // code 148, then the full new topper raises every side).
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        assert_eq!(world.attachment_directions.len(), 8);
        let mut world = World {
            attached: true,
            boolean_sequence: vec![true, false, true, true],
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 31)),
                ([0, 64, 0], BlockStateId(9 + 152)),
            ]
        );
        assert_eq!(world.attachment_directions.len(), 8);
        assert_eq!(world.boolean_draws, 4);
        let mut world = World {
            attached: true,
            ..World::default()
        };
        world.cells.insert([0, 65, 0], BlockStateId(9 + 54));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 148)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        assert_eq!(world.attachment_directions.len(), 8);
    }

    #[test]
    fn moss_under_identical_existing_topper_writes_lower_only() {
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        // An identical topper (no bottom, all sides low: code 40)
        // already sits above; vanilla `createTopperWithSideChance`
        // returns null for it (`topper != above` fails), so there is
        // no topper rewrite and no second raised write. The single
        // lower write is already tall (code 161), not low (code
        // 121): `placeAt`'s first `getUpdatedState` sees the
        // existing topper above and raises every attached side to
        // tall before the topper check runs. The side-chance draws
        // still happen, one per side, before the identity check.
        world.cells.insert([0, 65, 0], BlockStateId(9 + 40));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 161))]);
        assert_eq!(world.boolean_draws, 4);
    }

    #[test]
    fn moss_refused_topper_write_leaves_lower_carpet_unraised() {
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            refuse_write_y: Some(65),
            ..World::default()
        };
        // The topper write is refused (above the writable region /
        // build height), so vanilla `placeAt`'s second
        // `getUpdatedState` re-reads the old air above and
        // reproduces the low lower carpet (code 121). The
        // precomputed raised state (code 161) must not be written:
        // its tall sides would point at a topper that never landed.
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 121))]);
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&BlockStateId(9 + 121)));
        assert!(!world.cells.contains_key(&[0, 65, 0]));
        assert_eq!(world.boolean_draws, 4);
    }

    #[test]
    fn refused_lower_write_orphans_no_upper_half_or_topper() {
        // The lower write is refused (e.g. below the build height
        // while the position above is writable): neither multi-write
        // path may write its remaining part on its own. Placement
        // still reports success, as vanilla `placeAt` does, so the
        // caller still schedules the candidate tick.
        let operations = bindings(false).unwrap();
        let mut world = World {
            refuse_write_y: Some(64),
            ..World::default()
        };
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert!(world.writes.is_empty());
        assert!(world.cells.is_empty());
        // Single placement likewise reports success on a refused
        // write, writing nothing.
        assert!(
            operations
                .place(&mut world, SHORT_GRASS, [0, 64, 0], 2)
                .unwrap()
        );
        assert!(world.writes.is_empty());
        // Moss: no orphan topper above the refused lower carpet.
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            refuse_write_y: Some(64),
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert!(world.writes.is_empty());
        assert!(world.cells.is_empty());
    }

    #[test]
    fn unchanged_lower_write_still_places_upper_half_and_topper() {
        // `setBlock` returns false for an unchanged state as well as
        // for a refused write. When the lower part already holds
        // exactly the computed state, that false is a no-op, not a
        // refusal: vanilla `placeAt` still writes the remaining
        // parts, so neither path may skip them.
        let operations = bindings(false).unwrap();
        let mut world = World::default();
        world.cells.insert([0, 64, 0], TALL_LOWER);
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert_eq!(world.writes, [([0, 65, 0], TALL_UPPER)]);
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&TALL_LOWER));
        assert_eq!(world.cells.get(&[0, 65, 0]), Some(&TALL_UPPER));
        // An upper write error after an unchanged lower half rolls
        // back to that same lower state: a no-op, leaving the
        // pre-existing lower half intact and recording no writes.
        let mut world = World {
            fail_write_y: Some(65),
            ..World::default()
        };
        world.cells.insert([0, 64, 0], TALL_LOWER);
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).is_err());
        assert!(world.writes.is_empty());
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&TALL_LOWER));
        // Moss: the low lower carpet (code 121) already sits at the
        // position with no topper above; the topper (code 40) and
        // the raised lower carpet (code 161) are still written.
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        world.cells.insert([0, 64, 0], BlockStateId(9 + 121));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        assert_eq!(world.cells.get(&[0, 64, 0]), Some(&BlockStateId(9 + 161)));
        assert_eq!(world.cells.get(&[0, 65, 0]), Some(&BlockStateId(9 + 40)));
    }

    #[test]
    fn moss_topper_query_failure_writes_no_partial_lower_carpet() {
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            fail_attachment_above: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .is_err()
        );
        assert!(world.writes.is_empty());
    }

    #[test]
    fn non_java_moss_shape_only_fails_when_mossy_placement_is_bound() {
        assert!(bindings(false).is_ok());
        assert!(bindings(true).is_err());
    }

    #[test]
    fn single_placement_writes_candidate_state_and_flags_verbatim() {
        let operations = bindings(false).unwrap();
        let mut world = World::default();
        assert!(
            operations
                .place(&mut world, SHORT_GRASS, [1, 64, -2], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([1, 64, -2], SHORT_GRASS)]);
        assert_eq!(world.flags_seen, [2]);
    }

    #[test]
    fn double_plant_waterlogged_is_resolved_per_half() {
        let operations = bindings(false).unwrap();
        // Water only at the lower position: `placeAt` reads the fluid
        // at each half independently (lower wet id 6, upper dry id 7),
        // even when the candidate state itself is the upper half.
        let mut world = World {
            water: BTreeSet::from([[0, 64, 0]]),
            ..World::default()
        };
        assert!(operations.place(&mut world, TALL_UPPER, [0, 64, 0], 2).unwrap());
        assert_eq!(
            world.writes,
            [([0, 64, 0], BlockStateId(6)), ([0, 65, 0], TALL_UPPER)]
        );
        // Cave/void air above are empty too (`isAir`), not just air.
        for empty in [BlockStateId(1), BlockStateId(2)] {
            let mut world = World::default();
            world.cells.insert([0, 65, 0], empty);
            assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
            assert_eq!(world.writes.len(), 2);
        }
    }

    #[test]
    fn moss_side_chance_dropping_every_side_writes_no_topper() {
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            boolean: Some(false),
            ..World::default()
        };
        // Every topper side loses its `nextBoolean` draw, so the
        // topper has no faces and `createTopperWithSideChance`
        // returns air: only the low lower carpet (code 121) is
        // written, with exactly one draw per side.
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 121))]);
        assert_eq!(world.boolean_draws, 4);
    }

    #[test]
    fn moss_attachment_only_above_or_only_below_writes_no_topper() {
        let operations = bindings_with(true, false, true).unwrap();
        // Attached only at the topper height: the lower carpet keeps
        // `none` sides (bottom only, code 81), and `getUpdatedState`
        // then forces every topper side to `none` because the carpet
        // below has no side there — no topper, no random draws.
        let mut world = World {
            attached: true,
            attach_only_y: Some(65),
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 81))]);
        assert_eq!(world.boolean_draws, 0);
        // The topper update issues no attachment queries of its
        // own: every lower side is `none`, so every topper side
        // is forced `none` whatever attachment above would say.
        // Only the lower carpet's four queries were issued, and
        // an attachment query above that would fail (neighbour
        // unavailable) cannot fail the placement either.
        assert_eq!(world.attachment_directions.len(), 4);
        let mut world = World {
            attached: true,
            attach_only_y: Some(65),
            fail_attachment_above: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 81))]);
        assert_eq!(world.attachment_directions.len(), 4);
        assert_eq!(world.boolean_draws, 0);
        // Attached only at the lower height: the topper cannot attach
        // to anything, has no faces, and is not written; the lower
        // carpet stays low (code 121), never raised to tall.
        let mut world = World {
            attached: true,
            attach_only_y: Some(64),
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 121))]);
        assert_eq!(world.boolean_draws, 0);
    }

    #[test]
    fn schedule_tick_schedules_the_candidate_blocks_default_state() {
        let operations = bindings(false).unwrap();
        let mut world = World::default();
        // The write was refused (outside the writable region), so
        // stone still sits at the position; vanilla schedules
        // `state.getBlock()` for the candidate (wet upper half, id 8),
        // i.e. tall grass's default state (id 5) with the delay
        // verbatim — never the block left at the position.
        world.cells.insert([0, 64, 0], BlockStateId(3));
        operations
            .schedule_tick(&mut world, BlockStateId(8), [0, 64, 0], 1)
            .unwrap();
        assert_eq!(world.ticks, [([0, 64, 0], TALL_LOWER, 1)]);
        // An unregistered candidate schedules nothing.
        assert!(
            operations
                .schedule_tick(&mut world, BlockStateId(999), [0, 64, 0], 1)
                .is_err()
        );
        assert_eq!(world.ticks.len(), 1);
    }

    #[test]
    fn bindings_without_cave_or_void_air_still_place() {
        // A Bedrock-shaped palette has plain air only: bindings must
        // not fail on the missing `cave_air`/`void_air` defaults, and
        // the double-plant empty-above test must still accept plain
        // air (tall grass lower/upper dry are ids 3/5 in this
        // palette) while refusing the stone (id 1) above.
        let operations = bindings_full(false, false, true, tall_grass(), BTreeSet::new()).unwrap();
        let mut world = World::default();
        assert!(
            operations
                .place(&mut world, BlockStateId(3), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [([0, 64, 0], BlockStateId(3)), ([0, 65, 0], BlockStateId(5))]
        );
        let mut world = World::default();
        world.cells.insert([0, 65, 0], BlockStateId(1));
        assert!(
            !operations
                .place(&mut world, BlockStateId(3), [0, 64, 0], 2)
                .unwrap()
        );
        assert!(world.writes.is_empty());
    }

    #[test]
    fn bindings_without_any_air_still_place_single_blocks() {
        // A palette with no air state at all (stone id 0, short
        // grass id 1): plain air only ever filled the inert moss
        // table, so bindings must construct and single placement
        // plus candidate tick scheduling must work without it.
        let operations = bindings_full(false, false, false, tall_grass(), BTreeSet::new()).unwrap();
        let mut world = World::default();
        assert!(
            operations
                .place(&mut world, BlockStateId(1), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(1))]);
        operations
            .schedule_tick(&mut world, BlockStateId(1), [0, 64, 0], 1)
            .unwrap();
        assert_eq!(world.ticks, [([0, 64, 0], BlockStateId(1), 1)]);
    }

    #[test]
    fn placement_at_the_coordinate_top_writes_nothing_wrapped() {
        // The neighbour step used to wrap: a double plant at
        // `i32::MAX` read the "empty" block at `i32::MIN` and wrote
        // its upper half there, and a moss carpet wrote its topper
        // there. There is no position above the range, so the
        // double plant refuses outright and the moss carpet writes
        // only its lower part, with no topper side-chance draws.
        let operations = bindings(false).unwrap();
        let mut world = World::default();
        assert!(
            !operations
                .place(&mut world, TALL_LOWER, [0, i32::MAX, 0], 2)
                .unwrap()
        );
        assert!(world.writes.is_empty());
        assert!(world.cells.is_empty());
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, i32::MAX, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [([0, i32::MAX, 0], BlockStateId(9 + 121))]
        );
        assert!(!world.cells.contains_key(&[0, i32::MIN, 0]));
        assert_eq!(world.boolean_draws, 0);
    }

    #[test]
    fn moss_at_the_horizontal_coordinate_edge_attaches_to_no_wrapped_neighbour() {
        // East of `i32::MAX` there is no neighbour: the east side
        // stays `none` and the attachment query is never issued for
        // it (a wrapping query would attach to the block at
        // `i32::MIN`, a chunk-resolving one would fail the whole
        // placement), exactly as the checked above/below reads
        // already treat the vertical edge. The other sides attach
        // normally: lower code 112 (bottom, low/none/low/low),
        // topper code 31 (low/none/low/low), raised lower code 143
        // (bottom, tall/none/tall/tall).
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [i32::MAX, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([i32::MAX, 64, 0], BlockStateId(9 + 112)),
                ([i32::MAX, 65, 0], BlockStateId(9 + 31)),
                ([i32::MAX, 64, 0], BlockStateId(9 + 143)),
            ]
        );
        assert!(!world.attachment_directions.contains(&Direction::East));
        // Lower and topper updates each query the three in-range
        // sides (the raised lower state is derived, not re-queried);
        // the topper draws once per attached side.
        assert_eq!(world.attachment_directions.len(), 6);
        assert_eq!(world.boolean_draws, 3);
    }

    #[test]
    fn unregistered_neighbour_state_refuses_or_skips_instead_of_erroring() {
        // A world state outside the registry (e.g. an unmapped
        // Bedrock palette id) is an opaque block: above a double
        // plant it is not empty, so the feature refuses with no
        // writes; above a moss carpet it is neither moss nor
        // replaceable, so the lower carpet is written with no
        // topper and no side-chance draws. Neither path may fail
        // the whole placement with a registry error — the same
        // tolerance the overwritten-state reads already keep. (The
        // candidate state itself must still be registered; see the
        // `schedule_tick` test.)
        let operations = bindings(false).unwrap();
        let mut world = World::default();
        world.cells.insert([0, 65, 0], BlockStateId(999));
        assert!(!operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert!(world.writes.is_empty());
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        world.cells.insert([0, 65, 0], BlockStateId(999));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 121))]);
        assert_eq!(world.boolean_draws, 0);
    }

    #[test]
    fn moss_placement_reads_the_cell_above_once() {
        // The cell above is read once for rollback; the lower
        // carpet's tall-side check and the topper's replaceable
        // check reuse that known state instead of querying the
        // same cell again (three reads before, one now), with the
        // writes unchanged.
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        assert_eq!(
            world
                .block_reads
                .iter()
                .filter(|position| **position == [0, 65, 0])
                .count(),
            1
        );
    }

    #[test]
    fn moss_without_topper_does_not_read_the_overwritten_cell() {
        // The overwritten lower state only decides the
        // refused-lower skip and the rollback target, both of
        // which need a topper; with no topper it was read
        // unconditionally and never used. It is now read only
        // when a topper exists, after the queries and before
        // any write, so every topper-less placement saves that
        // world query with identical writes.
        let operations = bindings_with(true, false, true).unwrap();
        // No attachment: lower carpet only (bottom, code 81),
        // and the only cell read is the one above.
        let mut world = World::default();
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 81))]);
        assert_eq!(world.block_reads, [[0, 65, 0]]);
        // A refused lower write with no topper still reports
        // success and writes nothing, without the read either:
        // there is no remaining part to skip.
        let mut world = World {
            refuse_write_y: Some(64),
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert!(world.writes.is_empty());
        assert_eq!(world.block_reads, [[0, 65, 0]]);
        // Non-replaceable block above: no topper, low lower
        // carpet (code 121), still no read of the lower cell.
        let mut world = World {
            attached: true,
            ..World::default()
        };
        world.cells.insert([0, 65, 0], BlockStateId(3));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 121))]);
        assert_eq!(world.block_reads, [[0, 65, 0]]);
        // Identical existing topper: no topper is produced, the
        // single lower write is already tall (code 161), and
        // the lower cell is not read (the topper update reads
        // the cell above the topper, never the lower cell).
        let mut world = World {
            attached: true,
            ..World::default()
        };
        world.cells.insert([0, 65, 0], BlockStateId(9 + 40));
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(world.writes, [([0, 64, 0], BlockStateId(9 + 161))]);
        assert!(!world.block_reads.contains(&[0, 64, 0]));
        // A topper query failure likewise happens before the
        // lower cell is read, and writes nothing.
        let mut world = World {
            attached: true,
            fail_attachment_above: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .is_err()
        );
        assert!(world.writes.is_empty());
        assert_eq!(world.block_reads, [[0, 65, 0]]);
        // With a topper the lower cell is still read exactly
        // once, before any write, so the refused-lower skip
        // and rollback keep their target: reads are the cell
        // above, the cell above the topper (its tall-side
        // check), then the lower cell; writes are unchanged.
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
        assert_eq!(world.block_reads, [[0, 65, 0], [0, 66, 0], [0, 64, 0]]);
    }

    #[test]
    fn double_plant_places_into_bare_registered_air() {
        // A palette registering its air family under the bare
        // Bedrock spelling (exact name wins, as with the bare pale
        // moss carpet) used to make every double plant refuse: the
        // empty-above test only recognised the `minecraft:` names,
        // so the bare air above never read as empty. Each bare
        // air-family name at id 0 must count as empty (tall grass
        // lower/upper dry are ids 3/5 in this palette), while the
        // stone (id 1) above still refuses.
        for air_name in ["air", "cave_air", "void_air"] {
            let operations = bindings_full_moss_name(
                false,
                false,
                true,
                tall_grass(),
                BTreeSet::new(),
                "minecraft:pale_moss_carpet",
                air_name,
            )
            .unwrap();
            let mut world = World::default();
            world.cells.insert([0, 65, 0], AIR);
            assert!(
                operations
                    .place(&mut world, BlockStateId(3), [0, 64, 0], 2)
                    .unwrap(),
                "bare {air_name} above must read as empty"
            );
            assert_eq!(
                world.writes,
                [([0, 64, 0], BlockStateId(3)), ([0, 65, 0], BlockStateId(5))]
            );
            let mut world = World::default();
            world.cells.insert([0, 65, 0], BlockStateId(1));
            assert!(
                !operations
                    .place(&mut world, BlockStateId(3), [0, 64, 0], 2)
                    .unwrap()
            );
            assert!(world.writes.is_empty());
        }
    }

    #[test]
    fn bindings_name_cache_never_crosses_a_block_boundary() {
        // Bindings cache the default id / air / set memberships for
        // a run of same-name states. The cached default must stay
        // per-block: candidates from each consecutive run (plain
        // blocks, the four tall-grass states, the 162 moss states)
        // schedule a tick for their own block's default state, and
        // the moss run still places as moss, not as whatever block
        // preceded it.
        let operations = bindings_with(true, false, true).unwrap();
        let mut world = World::default();
        for (candidate, expected_default) in [
            (0, 0),   // air
            (1, 1),   // cave_air
            (3, 3),   // stone
            (4, 4),   // short_grass
            (8, 5),   // tall_grass, last state of its run
            (9, 9),   // pale_moss_carpet, first state of its run
            (170, 9), // pale_moss_carpet, last state of its run
        ] {
            operations
                .schedule_tick(&mut world, BlockStateId(candidate), [0, 64, 0], 1)
                .unwrap();
            assert_eq!(
                world.ticks.last(),
                Some(&([0, 64, 0], BlockStateId(expected_default), 1)),
                "candidate {candidate}"
            );
        }
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(
            operations
                .place(&mut world, BlockStateId(170), [0, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], BlockStateId(9 + 121)),
                ([0, 65, 0], BlockStateId(9 + 40)),
                ([0, 64, 0], BlockStateId(9 + 161)),
            ]
        );
    }

    #[test]
    fn double_plant_all_waterlogged_combinations_resolve_both_halves() {
        // Bindings resolve the four half/water transitions from one
        // reused descriptor, overwriting `half`/`waterlogged` per
        // lookup: a stale value leaking across combinations would
        // surface here as a wrong half id. State ids: lower dry 5,
        // lower wet 6, upper dry 7, upper wet 8.
        let operations = bindings(false).unwrap();
        for (water, lower, upper) in [
            (vec![], 5, 7),
            (vec![[0, 64, 0]], 6, 7),
            (vec![[0, 65, 0]], 5, 8),
            (vec![[0, 64, 0], [0, 65, 0]], 6, 8),
        ] {
            let mut world = World {
                water: water.into_iter().collect(),
                ..World::default()
            };
            assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
            assert_eq!(
                world.writes,
                [
                    ([0, 64, 0], BlockStateId(lower)),
                    ([0, 65, 0], BlockStateId(upper)),
                ]
            );
        }
    }

    #[test]
    fn compact_placement_tables_round_trip_every_moss_code() {
        // The precompiled per-state tables are packed: `kinds`
        // entries are 8 bytes (the double-plant index is `u32`,
        // not `usize`) and the moss table is one packed byte per
        // state (`code + 1`, 0 for non-moss) instead of an
        // `Option<Moss>` per state. Decoding must be the exact
        // inverse of `Moss::code` for all 162 moss states (ids
        // 9..=170 in this palette, generated in code order), and
        // non-moss / unregistered states must still read as
        // non-moss.
        assert_eq!(std::mem::size_of::<Placement>(), 8);
        let operations = bindings_with(true, false, true).unwrap();
        assert_eq!(operations.moss.len(), 171);
        for code in 0..162usize {
            let value = operations.moss_state(BlockStateId(9 + code as u32)).unwrap();
            assert_eq!(value.code(), code, "code {code}");
            assert_eq!(value.bottom, code >= 81, "code {code}");
            let mut rest = code % 81;
            let mut sides = [0usize; 4];
            for slot in sides.iter_mut().rev() {
                *slot = rest % 3;
                rest /= 3;
            }
            assert_eq!(value.sides.map(usize::from), sides, "code {code}");
        }
        assert!(operations.moss_state(AIR).is_none());
        assert!(operations.moss_state(TALL_LOWER).is_none());
        assert!(operations.moss_state(BlockStateId(999)).is_none());
        // Dispatch through the packed tables is unchanged: a
        // double plant still places both halves and a moss carpet
        // still places lower, topper and raised lower.
        let mut world = World {
            attached: true,
            ..World::default()
        };
        assert!(operations.place(&mut world, TALL_LOWER, [0, 64, 0], 2).unwrap());
        assert!(
            operations
                .place(&mut world, BlockStateId(9), [2, 64, 0], 2)
                .unwrap()
        );
        assert_eq!(
            world.writes,
            [
                ([0, 64, 0], TALL_LOWER),
                ([0, 65, 0], TALL_UPPER),
                ([2, 64, 0], BlockStateId(9 + 121)),
                ([2, 65, 0], BlockStateId(9 + 40)),
                ([2, 64, 0], BlockStateId(9 + 161)),
            ]
        );
    }
}
