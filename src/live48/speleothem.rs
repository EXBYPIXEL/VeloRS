//! live48 lane: small speleothems (`minecraft:speleothem`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/speleothem.rs` (210
//! lines: `SpeleothemFeature::from_json` /
//! `SpeleothemFeature::place`, both `pub`, module declared
//! `pub mod speleothem;` at
//! `crates/horizon-world/src/worldgen.rs:76`). Horizon's own
//! code makes every decision: ceiling/floor support from
//! `base_block` or `replaceable_blocks` (both together rolls
//! direction, neither places nothing and draws no RNG), the
//! base patch (`base_at` converts only replaceable cells to
//! the base block, spreading to the four horizontal
//! neighbours of the support cell and then radius-2/radius-3
//! random-direction walks), the taller roll (only into an
//! empty-or-water cell, frustum then tip), and the
//! waterlogged variant per pointed cell (`water_at`). This
//! file is only the Bedrock boundary: a synthetic Java
//! registry so the configured feature decodes, a
//! `FeatureWorld + PlacementContext` that classifies caller
//! terrain as air / water / base / replaceable / other,
//! overlays Horizon's own writes so later reads in the same
//! placement see them, and records every write in Horizon
//! order as Bedrock names/states. Nothing here stamps a
//! chunk, rolls placement attempts, or picks a biome; the
//! caller owns all three.
//!
//! Production caller + output effect (verified by grep
//! 2026-12-16, no cargo in this lane): mounted at
//! `src/live48/mod.rs:59` (`src/lib.rs:227` declares
//! `pub mod live48;`); `Gen::place_speleothem_attempt`
//! (`src/worldgen.rs:5108`) snapshots the origin +-3 box
//! (`src/worldgen.rs:5118`: overlay cells by registry
//! name via `from_bedrock_name`, carved air,
//! density-solid terrain as `Replaceable`, non-solid
//! `py <= -60` and surface layers `Other`, above-height
//! below-sea cells `Water`), calls `place_speleothem`
//! at `src/worldgen.rs:5155` with
//! `SpeleothemConfig::default()`, and stamps every write
//! in Horizon order via `put_states` with
//! `bedrock_name()`/`bedrock_states()` at
//! `src/worldgen.rs:5165`. It is reached only from the
//! dripstone-caves branch at `src/worldgen.rs:6665`,
//! behind per-direction `0.08` rolls
//! (`src/worldgen.rs:6670`), on a dedicated LegacyRandom
//! stream (`src/worldgen.rs:6555`), over carved-air,
//! density-void and overlay-water positions
//! (`src/worldgen.rs:6529`).
//! Bedrock has no waterlogged state for pointed
//! dripstone (`hanging` + `dripstone_thickness` only),
//! so `waterlogged` is reported for fluid bookkeeping
//! and dropped at stamp time. `SpeleothemConfig::
//! default()` is the vendored decode default (taller
//! 0.2, directional spread 0.7, radius2 0.5, radius3
//! 0.5; counterpart chances at
//! `crates/horizon-world/src/worldgen/speleothem.rs:81`).
//! So the worldgen body is live and output-affecting,
//! but NOT fully live / vanilla: the shared-file gaps
//! below remain, and no BDS count diff or phone test
//! has closed them.
//!
//! Remaining shared-file gaps — exact integrator patch,
//! not this lane, so not claimed closed here:
//! 1. CLOSED 2026-12-16 (G5 wave): water origins are
//!    attempted -- overlay water/flowing_water cells in
//!    the chunk join the candidate positions
//!    (`src/worldgen.rs:6529`), the loop gate admits
//!    them via `water_origin` (`:6560`, lush puts stay
//!    air-only), so Horizon's waterlogged variants are
//!    reachable in production.
//! 2. CLOSED (verified 2026-12-16): cross-boundary
//!    writes are not dropped -- underground bounds carry
//!    a 16-cell margin (`src/worldgen.rs:6338`), origins
//!    are in-chunk and Horizon writes reach origin +-3,
//!    and `chunk_overlay` merges the neighbourhood, so
//!    spill stamps land in the neighbour overlay.
//! 3. Classifier snapshot limits: density-solid terrain
//!    reads `Replaceable` (sandstone strata / terracotta
//!    bands at cave depth misread), aquifer water
//!    outside the overlay reads air unless above the
//!    heightmap below sea level, surface layers read
//!    `Other`. Patch: feed `place_speleothem_attempt` a
//!    real overlay-aware terrain name lookup for the
//!    +-3 box.
//! 4. Attempt distribution is not vanilla placed-feature
//!    data (attempts per chunk / height range / biome
//!    filter for `pointed_dripstone` do not exist
//!    in-repo); the per-position `0.08` rolls are a
//!    stand-in. Patch: land the placed-feature data and
//!    drive attempts from it, then re-baseline counts.
//! 5. CLOSED: level behaviour (growth, fluid transfer to
//!    cauldrons/mud, cauldron drip fill) is owned by the
//!    Bedrock boundary in vendored
//!    `crates/horizon-world/src/level/speleothem.rs`
//!    (`bedrock_speleothem_random_tick` /
//!    `bedrock_cauldron_drip_tick`, re-exported below as
//!    `speleothem_level_*`); `block_tick.rs` only adapts
//!    cells/writes and schedules `TickKind::CauldronDrip`.
//!    The `Sim` form needs the absent Java registry bundle,
//!    so the boundary runs the same decisions over Bedrock
//!    cell facts (Bedrock cauldron scale, no waterlogged
//!    state, drip-through shape collapsed). BDS/phone
//!    proof still owed.
use crate::registry::StateValue;
use horizon_core::random::RandomSource;
use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::placement::{
    PlacementContext, PlacementQueryError,
};
use horizon_world::worldgen::speleothem::SpeleothemFeature;
use std::collections::{BTreeSet, HashMap};
use std::fmt;

/// The four `minecraft:speleothem` chances, named as in the
/// configured-feature JSON Horizon decodes. Each must be in
/// `0.0..=1.0` (vendored validation also rejects `-0.0`);
/// invalid values error before any RNG draw or cell read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeleothemConfig {
    pub chance_of_taller_generation: f32,
    pub chance_of_directional_spread: f32,
    pub chance_of_spread_radius2: f32,
    pub chance_of_spread_radius3: f32,
}

impl Default for SpeleothemConfig {
    /// The vendored decode defaults
    /// (`crates/horizon-world/src/worldgen/
    /// speleothem.rs:81`):
    /// taller 0.2, directional spread 0.7, radius2 0.5,
    /// radius3 0.5.
    fn default() -> Self {
        Self {
            chance_of_taller_generation: 0.2,
            chance_of_directional_spread: 0.7,
            chance_of_spread_radius2: 0.5,
            chance_of_spread_radius3: 0.5,
        }
    }
}

impl SpeleothemConfig {
    fn chances(&self) -> [(&'static str, f32); 4] {
        [
            ("chance_of_taller_generation",
             self.chance_of_taller_generation),
            ("chance_of_directional_spread",
             self.chance_of_directional_spread),
            ("chance_of_spread_radius2",
             self.chance_of_spread_radius2),
            ("chance_of_spread_radius3",
             self.chance_of_spread_radius3),
        ]
    }

    fn validate(&self) -> Result<(), SpeleothemError> {
        for (field, value) in self.chances() {
            if !(0.0..=1.0).contains(&value)
                || value.is_sign_negative()
            {
                return Err(SpeleothemError::InvalidChance {
                    field,
                    value,
                });
            }
        }
        Ok(())
    }
}

/// The vanilla `#minecraft:dripstone_replaceable_blocks`
/// set the `pointed_dripstone` configured feature names
/// as `replaceable_blocks`, re-exported from the sibling
/// dripstone lane (which spells it out because the tag is
/// unbound in the features palette) so the cluster and
/// small-speleothem lanes share one list and cannot
/// drift. Short names, no `minecraft:` prefix.
pub use super::dripstone::REPLACEABLE_BLOCKS;

/// Caller terrain classification for one cell, in the terms
/// Horizon's `place` reads: support is `Base` or
/// `Replaceable` (only `Replaceable` is converted to the
/// base block), the tall cell must be `Air` or `Water`, and
/// `Water` also drives the waterlogged pointed variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeleothemCell {
    Air,
    Water,
    /// Already the base block (`minecraft:dripstone_block`).
    Base,
    /// In the configured `replaceable_blocks` set.
    Replaceable,
    /// Anything else: not support, not empty, never written
    /// over except by a pointed cell Horizon places blindly
    /// at the origin (Horizon does not test the origin).
    Other,
}

impl SpeleothemCell {
    /// Classify a caller block name: `None` is air (the
    /// snapshot/overlay reader shape), names may be short
    /// (`stone`) or prefixed (`minecraft:stone`). Lava,
    /// existing pointed dripstone and every unlisted block
    /// are `Other` — not support, not empty — exactly as
    /// Horizon's base/replaceable/empty-or-water sets see
    /// them. Out-of-bounds cells must arrive as some
    /// non-air name, never `None`, or Horizon would treat
    /// them as empty cave air.
    pub fn from_bedrock_name(name: Option<&str>) -> Self {
        let Some(name) = name else {
            return Self::Air;
        };
        match name.strip_prefix("minecraft:").unwrap_or(name) {
            "air" | "cave_air" | "void_air" => Self::Air,
            "water" | "flowing_water" => Self::Water,
            "dripstone_block" => Self::Base,
            short if REPLACEABLE_BLOCKS.contains(&short) => {
                Self::Replaceable
            }
            _ => Self::Other,
        }
    }

    /// Whether a caller may attempt a placement at an
    /// origin classified as this cell. Horizon never
    /// tests the origin and overwrites a solid one
    /// blindly, so attempts belong only on air or water;
    /// gating on air alone (the current production loop)
    /// makes the waterlogged variants unreachable.
    #[cfg(all(test, feature = "g5-tests"))]
    pub fn origin_attemptable(&self) -> bool {
        matches!(self, Self::Air | Self::Water)
    }
}

/// Pointed direction (`vertical_direction` in Java states).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeleothemDirection {
    Up,
    Down,
}

impl SpeleothemDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    /// Bedrock `hanging` state value (1 = stalactite).
    pub fn hanging(&self) -> i32 {
        match self {
            Self::Up => 0,
            Self::Down => 1,
        }
    }
}

/// Pointed thickness this feature writes. Horizon
/// `speleothem` only ever writes tip (single, or the far
/// cell of a tall pair) and frustum (the near cell of a
/// tall pair); base/middle/tip_merge belong to the cluster
/// and level-growth code, not this feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeleothemThickness {
    Tip,
    Frustum,
}

impl SpeleothemThickness {
    /// Java `thickness` and Bedrock `dripstone_thickness`
    /// share these two spellings.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Tip => "tip",
            Self::Frustum => "frustum",
        }
    }
}

/// What Horizon wrote at one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeleothemWriteKind {
    /// Base block (`minecraft:dripstone_block`), converted
    /// from a replaceable cell by the base patch.
    Base,
    Pointed {
        direction: SpeleothemDirection,
        thickness: SpeleothemThickness,
        waterlogged: bool,
    },
}

impl SpeleothemWriteKind {
    pub fn bedrock_name(&self) -> &'static str {
        match self {
            Self::Base => "minecraft:dripstone_block",
            Self::Pointed { .. } => {
                "minecraft:pointed_dripstone"
            }
        }
    }

    /// Bedrock state pairs for `put_states`-style stamping,
    /// in the sibling dripstone lane's shape: pointed
    /// writes carry `dripstone_thickness` + `hanging`
    /// (Bedrock has no waterlogged state, so that flag
    /// stays on the write for fluid bookkeeping only) and
    /// base writes carry none, so one stamp path with
    /// `bedrock_name()` serves both kinds.
    pub fn bedrock_states(&self) -> Vec<(String, StateValue)> {
        match self {
            Self::Base => Vec::new(),
            Self::Pointed {
                direction, thickness, ..
            } => vec![
                (
                    "dripstone_thickness".to_string(),
                    StateValue::Str(
                        thickness.as_str().to_string(),
                    ),
                ),
                (
                    "hanging".to_string(),
                    StateValue::Int(i64::from(
                        direction.hanging(),
                    )),
                ),
            ],
        }
    }
}

/// One Horizon write, in placement order. Stamp in order;
/// later writes to the same cell win.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeleothemWrite {
    pub pos: [i32; 3],
    pub kind: SpeleothemWriteKind,
}

/// Result of one Horizon placement: Horizon's own success
/// flag (false only when neither ceiling nor floor is
/// support, in which case nothing was drawn or written)
/// plus every write it made, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeleothemOutcome {
    pub placed: bool,
    pub writes: Vec<SpeleothemWrite>,
}

impl SpeleothemOutcome {
    /// Final write per position (last write wins), sorted
    /// by position — for callers that stamp a set, not a
    /// sequence.
    #[cfg(all(test, feature = "g5-tests"))]
    pub fn final_cells(&self) -> Vec<SpeleothemWrite> {
        let mut by_pos: std::collections::BTreeMap<
            [i32; 3],
            SpeleothemWrite,
        > = std::collections::BTreeMap::new();
        for write in &self.writes {
            by_pos.insert(write.pos, *write);
        }
        by_pos.into_values().collect()
    }

    /// Writes outside an x/z rectangle
    /// (`min_x <= x < max_x`, `min_z <= z < max_z`, the
    /// chunk-bounds shape `put_states` clips to), in
    /// placement order. Horizon writes reach origin +-3,
    /// so a caller stamping into one chunk must route
    /// these to the neighbour chunk instead of letting
    /// the clip drop them silently.
    #[cfg(all(test, feature = "g5-tests"))]
    pub fn writes_outside_xz(
        &self,
        min_x: i32,
        min_z: i32,
        max_x: i32,
        max_z: i32,
    ) -> Vec<SpeleothemWrite> {
        self.writes
            .iter()
            .copied()
            .filter(|write| {
                !(min_x <= write.pos[0]
                    && write.pos[0] < max_x
                    && min_z <= write.pos[2]
                    && write.pos[2] < max_z)
            })
            .collect()
    }
}

/// Wrapper failures. Invalid input is rejected before any
/// RNG draw or cell read; decode/place failures can only
/// come from the synthetic registry or Horizon's own
/// invalid-state path, never from caller terrain.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeleothemError {
    InvalidChance { field: &'static str, value: f32 },
    InvalidBounds { min_y: i32, max_y: i32 },
    Decode(String),
    Place(String),
}

impl fmt::Display for SpeleothemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidChance { field, value } => write!(
                f,
                "speleothem chance {field} must be in \
                 0.0..=1.0, got {value}"
            ),
            Self::InvalidBounds { min_y, max_y } => write!(
                f,
                "speleothem bounds must satisfy \
                 min_y <= max_y, got {min_y}..={max_y}"
            ),
            Self::Decode(message) => {
                write!(f, "speleothem decode failed: {message}")
            }
            Self::Place(message) => {
                write!(f, "speleothem place failed: {message}")
            }
        }
    }
}

impl std::error::Error for SpeleothemError {}

// Synthetic registry layout. The ids are pinned by a test
// against the built registry's own state names, so the
// table below and these constants cannot drift silently.
const AIR_ID: BlockStateId = BlockStateId(0);
const WATER_ID: BlockStateId = BlockStateId(3);
const BASE_ID: BlockStateId = BlockStateId(4);
const REPLACEABLE_ID: BlockStateId = BlockStateId(5);
const OTHER_ID: BlockStateId = BlockStateId(6);
const POINTED_FIRST_ID: u32 = 7;

fn cell_state(cell: SpeleothemCell) -> BlockStateId {
    match cell {
        SpeleothemCell::Air => AIR_ID,
        SpeleothemCell::Water => WATER_ID,
        SpeleothemCell::Base => BASE_ID,
        SpeleothemCell::Replaceable => REPLACEABLE_ID,
        SpeleothemCell::Other => OTHER_ID,
    }
}

fn write_kind(state: BlockStateId) -> Option<SpeleothemWriteKind> {
    if state == BASE_ID {
        return Some(SpeleothemWriteKind::Base);
    }
    let index = state.0.checked_sub(POINTED_FIRST_ID)?;
    if index >= 8 {
        return None;
    }
    // Layout: thickness (tip, frustum) x direction (up,
    // down) x waterlogged (false, true), as built below.
    Some(SpeleothemWriteKind::Pointed {
        thickness: if index / 4 == 0 {
            SpeleothemThickness::Tip
        } else {
            SpeleothemThickness::Frustum
        },
        direction: if (index % 4) / 2 == 0 {
            SpeleothemDirection::Up
        } else {
            SpeleothemDirection::Down
        },
        waterlogged: index % 2 == 1,
    })
}

/// The synthetic Java registry Horizon decodes against:
/// the three airs and water the bindings require, the base
/// and pointed blocks, and one sentinel each for
/// replaceable (`minecraft:stone`, named in the configured
/// JSON below) and other (`minecraft:bedrock`). Pointed
/// carries only the tip/frustum states this feature can
/// write, in the layout `write_kind` decodes.
fn synthetic_registry(
) -> Result<horizon_world::registry::BlockRegistry, SpeleothemError>
{
    use horizon_core::nbt::Tag;
    let mut states: Vec<Tag> = Vec::new();
    let mut defaults: Vec<(&'static str, Tag)> = Vec::new();
    let push = |states: &mut Vec<Tag>,
                    name: &'static str,
                    properties: &[(&'static str, &'static str)]| {
        let mut entries = vec![(
            "id",
            Tag::String(name.into()),
        )];
        if !properties.is_empty() {
            entries.push((
                "properties",
                Tag::compound(properties.iter().map(
                    |(key, value)| {
                        (*key, Tag::String((*value).into()))
                    },
                )),
            ));
        }
        states.push(Tag::compound(entries));
    };
    for name in [
        "minecraft:air",
        "minecraft:cave_air",
        "minecraft:void_air",
    ] {
        defaults.push((name, Tag::Int(states.len() as i32)));
        push(&mut states, name, &[]);
    }
    defaults.push((
        "minecraft:water",
        Tag::Int(states.len() as i32),
    ));
    push(&mut states, "minecraft:water", &[("level", "0")]);
    for name in [
        "minecraft:dripstone_block",
        "minecraft:stone",
        "minecraft:bedrock",
    ] {
        defaults.push((name, Tag::Int(states.len() as i32)));
        push(&mut states, name, &[]);
    }
    defaults.push((
        "minecraft:pointed_dripstone",
        Tag::Int(states.len() as i32),
    ));
    for thickness in ["tip", "frustum"] {
        for direction in ["up", "down"] {
            for waterlogged in ["false", "true"] {
                push(
                    &mut states,
                    "minecraft:pointed_dripstone",
                    &[
                        ("thickness", thickness),
                        ("vertical_direction", direction),
                        ("waterlogged", waterlogged),
                    ],
                );
            }
        }
    }
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            (
                "DataVersion",
                Tag::Int(horizon_world::DATA_VERSION),
            ),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]),
    )
    .map_err(|e| SpeleothemError::Decode(e.to_string()))
}

/// Cache bound: configs are normally one datapack
/// feature, but a caller sweeping chances must not grow
/// the thread-local cache without limit. On overflow the
/// whole cache is dropped (rebuild is a synthetic
/// registry decode, not caller-visible state).
const MAX_CACHED_FEATURES: usize = 16;

thread_local! {
    /// Decoded Horizon features, cached per thread by the
    /// exact chance bits (bindings/registry are rebuilt
    /// only on a cache miss), at most
    /// `MAX_CACHED_FEATURES` entries. No locking, no
    /// sharing, no state that outlives the thread.
    static SPELEOTHEM_FEATURES: std::cell::RefCell<
        HashMap<[u32; 4], SpeleothemFeature>,
    > = std::cell::RefCell::new(HashMap::new());
}

fn speleothem_feature(
    config: &SpeleothemConfig,
) -> Result<SpeleothemFeature, SpeleothemError> {
    config.validate()?;
    let key = [
        config.chance_of_taller_generation.to_bits(),
        config.chance_of_directional_spread.to_bits(),
        config.chance_of_spread_radius2.to_bits(),
        config.chance_of_spread_radius3.to_bits(),
    ];
    SPELEOTHEM_FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&key) {
            return Ok(feature.clone());
        }
        let registry = synthetic_registry()?;
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry,
                BTreeSet::new(),
            )
            .map_err(|e| {
                SpeleothemError::Decode(e.to_string())
            })?;
        let json = format!(
            "{{\"type\":\"minecraft:speleothem\",\
             \"base_block\":{{\"id\":\
             \"minecraft:dripstone_block\"}},\
             \"pointed_block\":{{\"id\":\
             \"minecraft:pointed_dripstone\"}},\
             \"replaceable_blocks\":\"minecraft:stone\",\
             \"chance_of_taller_generation\":{:?},\
             \"chance_of_directional_spread\":{:?},\
             \"chance_of_spread_radius2\":{:?},\
             \"chance_of_spread_radius3\":{:?}}}",
            config.chance_of_taller_generation,
            config.chance_of_directional_spread,
            config.chance_of_spread_radius2,
            config.chance_of_spread_radius3,
        );
        let feature = SpeleothemFeature::from_json(
            &json, &bindings,
        )
        .map_err(|e| SpeleothemError::Decode(e.to_string()))?;
        let mut cache = cache.borrow_mut();
        if cache.len() >= MAX_CACHED_FEATURES {
            cache.clear();
        }
        cache.insert(key, feature.clone());
        Ok(feature)
    })
}

/// Virtual world over caller classification. Horizon's
/// writes overlay the classification, so support, spread
/// and tall reads later in the same placement see the base
/// patch it just wrote, exactly as a real world would.
struct SpeleothemWorld<F> {
    classify: F,
    overlay: HashMap<[i32; 3], BlockStateId>,
    writes: Vec<SpeleothemWrite>,
    unknown_write: bool,
    min_y: i32,
    max_y: i32,
}

impl<F: FnMut(i32, i32, i32) -> SpeleothemCell>
    SpeleothemWorld<F>
{
    fn state_at(&mut self, pos: [i32; 3]) -> BlockStateId {
        if let Some(state) = self.overlay.get(&pos) {
            return *state;
        }
        cell_state((self.classify)(pos[0], pos[1], pos[2]))
    }
}

impl<F: FnMut(i32, i32, i32) -> SpeleothemCell>
    horizon_world::worldgen::feature::FeatureWorld
    for SpeleothemWorld<F>
{
    type Error = std::convert::Infallible;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        Ok(self.state_at(position))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.overlay.insert(position, state);
        match write_kind(state) {
            Some(kind) => self.writes.push(SpeleothemWrite {
                pos: position,
                kind,
            }),
            // Horizon only writes the base and pointed
            // states of the synthetic registry; anything
            // else is a wrapper bug, reported by the caller
            // entry point instead of silently dropped.
            None => self.unknown_write = true,
        }
        Ok(true)
    }
}

impl<F: FnMut(i32, i32, i32) -> SpeleothemCell>
    PlacementContext for SpeleothemWorld<F>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        // Sea level is never queried by this feature; the
        // vanilla overworld datum keeps the context honest
        // for any future query that reads it.
        horizon_world::worldgen::anchor::
            WorldGenerationContext::from_inclusive_bounds(
                self.min_y,
                self.max_y,
                63,
            )
    }

    fn min_y(
        &mut self,
    ) -> Result<i32, PlacementQueryError> {
        Ok(self.min_y)
    }

    fn max_y(
        &mut self,
    ) -> Result<i32, PlacementQueryError> {
        Ok(self.max_y)
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<i32, PlacementQueryError> {
        Err(PlacementQueryError::Unavailable)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.state_at(position))
    }

    fn water_at(
        &mut self,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        let state = self.state_at(position);
        Ok(state == WATER_ID
            || matches!(
                write_kind(state),
                Some(SpeleothemWriteKind::Pointed {
                    waterlogged: true,
                    ..
                })
            ))
    }
}

/// Place one small speleothem with Horizon's own
/// `SpeleothemFeature::place`, draw-for-draw on the
/// caller's stream. `origin` is the pointed cell and the
/// caller must attempt only where it is `Air` or `Water`
/// (Horizon never tests it and overwrites a solid origin
/// blindly); support is read at `origin ± 1` vertically
/// and every read/write stays in the origin ± 3 bounding
/// box (radius walks step vertically too), so `classify`
/// must answer for that whole neighbourhood
/// (out-of-bounds cells as `Other`). `placed == true`
/// guarantees at least one pointed write.
/// `min_y`/`max_y` are the dimension build height handed
/// to Horizon's placement context; Horizon itself does not
/// clip writes to them, so the caller still clips at stamp
/// time. Coordinates follow Horizon's Java wrapping
/// offsets, so an origin at an `i32` extreme wraps the
/// neighbourhood reads instead of panicking — real callers
/// pass in-world origins, and `classify` must still answer
/// (as `Other`) for whatever it is asked. Invalid chances
/// or bounds error before any RNG draw or cell read.
pub fn place_speleothem<R, F>(
    origin: [i32; 3],
    min_y: i32,
    max_y: i32,
    config: SpeleothemConfig,
    rng: &mut R,
    classify: F,
) -> Result<SpeleothemOutcome, SpeleothemError>
where
    R: RandomSource,
    F: FnMut(i32, i32, i32) -> SpeleothemCell,
{
    config.validate()?;
    if min_y > max_y
        || max_y.checked_sub(min_y).is_none_or(|span| {
            span == i32::MAX
        })
    {
        return Err(SpeleothemError::InvalidBounds {
            min_y,
            max_y,
        });
    }
    let feature = speleothem_feature(&config)?;
    let mut world = SpeleothemWorld {
        classify,
        overlay: HashMap::new(),
        writes: Vec::new(),
        unknown_write: false,
        min_y,
        max_y,
    };
    let placed = feature
        .place(&mut world, rng, origin)
        .map_err(|e| SpeleothemError::Place(e.to_string()))?;
    if world.unknown_write {
        return Err(SpeleothemError::Place(
            "horizon wrote a state outside the synthetic \
             speleothem registry"
                .into(),
        ));
    }
    Ok(SpeleothemOutcome {
        placed,
        writes: world.writes,
    })
}

// Level behaviour (growth + fluid transfer) is owned by the
// Horizon copy's Bedrock boundary in
// `crates/horizon-world/src/level/speleothem.rs`
// (`bedrock_speleothem_random_tick` / `bedrock_cauldron_drip_tick`);
// this file only re-exports it under the live48 names.
pub use horizon_world::level::{
    bedrock_cauldron_drip_tick as speleothem_level_cauldron_tick,
    bedrock_speleothem_random_tick as speleothem_level_random_tick,
    BedrockDripFluid as LevelDripFluid,
    BedrockSpeleothemCell as LevelSpeleothemCell,
    BedrockSpeleothemOutcome as LevelSpeleothemOutcome,
    BedrockSpeleothemWrite as LevelSpeleothemWrite,
};

#[cfg(all(test, feature = "g5-tests"))]
mod level_tests {
    use super::*;
    use std::collections::HashMap;
    use horizon_core::position::BlockPos;

    fn pointed(hanging: bool, thickness: &str)
        -> LevelSpeleothemCell
    {
        LevelSpeleothemCell {
            name: "pointed_dripstone".into(), hanging,
            thickness: Some(thickness.into()),
            ..LevelSpeleothemCell::air()
        }
    }
    fn named(name: &str, solid: bool) -> LevelSpeleothemCell {
        LevelSpeleothemCell {
            name: name.into(), solid,
            ..LevelSpeleothemCell::air()
        }
    }
    fn world(cells: Vec<(BlockPos, LevelSpeleothemCell)>)
        -> impl Fn(BlockPos) -> LevelSpeleothemCell
    {
        let map: HashMap<_, _> = cells.into_iter().collect();
        move |p| map.get(&p).cloned()
            .unwrap_or_else(LevelSpeleothemCell::air)
    }
    fn floats(vals: Vec<f32>) -> impl FnMut() -> f32 {
        let mut it = vals.into_iter();
        move || it.next().unwrap_or(0.99)
    }

    #[test]
    fn growth_extends_tip_down() {
        // water / dripstone_block / root tip, air below.
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
        ]);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.99, 0.0]), &mut || true);
        assert_eq!(out.writes, vec![(BlockPos::new(0, 9, 0),
            LevelSpeleothemWrite::Pointed {
                hanging: true, thickness: "tip" })]);
    }

    #[test]
    fn growth_merges_with_stalagmite() {
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 9, 0), pointed(false, "tip")),
        ]);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.99, 0.0]), &mut || true);
        assert_eq!(out.writes.len(), 2);
        assert!(out.writes.iter().all(|(_, w)| matches!(w,
            LevelSpeleothemWrite::Pointed {
                thickness: "merge", .. })));
    }

    #[test]
    fn no_water_above_root_no_growth() {
        let cell = world(vec![
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
        ]);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.99, 0.0]), &mut || true);
        assert!(out.writes.is_empty());
    }

    #[test]
    fn transfer_schedules_cauldron_and_tick_fills() {
        let mut cauldron = named("cauldron", true);
        cauldron.fill_level = 0;
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("water", false)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
            (BlockPos::new(0, 6, 0), cauldron),
        ]);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert_eq!(out.schedule_cauldron,
                   Some((BlockPos::new(0, 6, 0), 54)));
        let filled = speleothem_level_cauldron_tick(
            &cell, BlockPos::new(0, 6, 0), false);
        assert_eq!(filled.writes, vec![(BlockPos::new(0, 6, 0),
            LevelSpeleothemWrite::Cauldron {
                fill_level: 1, cauldron_liquid: 0 })]);
    }

    #[test]
    fn mud_above_becomes_clay() {
        // Mud sits above the root (attachment) block.
        let cell = world(vec![
            (BlockPos::new(0, 12, 0), named("mud", true)),
            (BlockPos::new(0, 11, 0), named("dripstone_block", true)),
            (BlockPos::new(0, 10, 0), pointed(true, "tip")),
        ]);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), false,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert_eq!(out.writes, vec![(BlockPos::new(0, 12, 0),
            LevelSpeleothemWrite::Block("minecraft:clay"))]);
        // Evaporating dimension: mud does not drip.
        let dry = speleothem_level_random_tick(
            &cell, BlockPos::new(0, 10, 0), true,
            &mut floats(vec![0.0, 0.99]), &mut || true);
        assert!(dry.writes.is_empty());
    }
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;
    use std::cell::Cell;

    fn no_spread(taller: f32) -> SpeleothemConfig {
        SpeleothemConfig {
            chance_of_taller_generation: taller,
            chance_of_directional_spread: 0.0,
            chance_of_spread_radius2: 0.0,
            chance_of_spread_radius3: 0.0,
        }
    }

    fn pointed(
        pos: [i32; 3],
        direction: SpeleothemDirection,
        thickness: SpeleothemThickness,
        waterlogged: bool,
    ) -> SpeleothemWrite {
        SpeleothemWrite {
            pos,
            kind: SpeleothemWriteKind::Pointed {
                direction,
                thickness,
                waterlogged,
            },
        }
    }

    #[test]
    fn default_config_is_vendored_decode_default() {
        let config = SpeleothemConfig::default();
        assert_eq!(config.chance_of_taller_generation, 0.2);
        assert_eq!(config.chance_of_directional_spread, 0.7);
        assert_eq!(config.chance_of_spread_radius2, 0.5);
        assert_eq!(config.chance_of_spread_radius3, 0.5);
    }

    #[test]
    fn synthetic_registry_ids_match_layout() {
        let registry = synthetic_registry().unwrap();
        let name = |id: BlockStateId| {
            registry.state(id).unwrap().name.as_str()
        };
        assert_eq!(name(AIR_ID), "minecraft:air");
        assert_eq!(name(WATER_ID), "minecraft:water");
        assert_eq!(name(BASE_ID), "minecraft:dripstone_block");
        assert_eq!(name(REPLACEABLE_ID), "minecraft:stone");
        assert_eq!(name(OTHER_ID), "minecraft:bedrock");
        assert_eq!(
            registry.len(),
            POINTED_FIRST_ID as usize + 8
        );
        for index in 0..8u32 {
            let id = BlockStateId(POINTED_FIRST_ID + index);
            assert_eq!(
                name(id),
                "minecraft:pointed_dripstone"
            );
            let state = registry.state(id).unwrap();
            let kind = write_kind(id).unwrap();
            let SpeleothemWriteKind::Pointed {
                direction,
                thickness,
                waterlogged,
            } = kind
            else {
                panic!("pointed layout decoded as base");
            };
            assert_eq!(
                state.properties["thickness"],
                thickness.as_str()
            );
            assert_eq!(
                state.properties["vertical_direction"],
                direction.as_str()
            );
            assert_eq!(
                state.properties["waterlogged"],
                waterlogged.to_string()
            );
        }
    }

    #[test]
    fn no_support_places_nothing_and_draws_no_rng() {
        let mut rng = LegacyRandom::new(42);
        let before = rng.state();
        let outcome = place_speleothem(
            [10, 40, -3],
            -64,
            319,
            SpeleothemConfig::default(),
            &mut rng,
            |_, _, _| SpeleothemCell::Air,
        )
        .unwrap();
        assert!(!outcome.placed);
        assert!(outcome.writes.is_empty());
        assert_eq!(rng.state(), before);
    }

    #[test]
    fn floor_base_grows_single_up_tip() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(0.0),
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 39, 0) {
                    SpeleothemCell::Base
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        assert!(outcome.placed);
        // Base support is not rewritten, air neighbours are
        // not converted, taller chance 0 never fires.
        assert_eq!(
            outcome.writes,
            vec![pointed(
                [0, 40, 0],
                SpeleothemDirection::Up,
                SpeleothemThickness::Tip,
                false,
            )]
        );
    }

    #[test]
    fn ceiling_replaceable_converts_then_hangs_tip() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(0.0),
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 41, 0) {
                    SpeleothemCell::Replaceable
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(
            outcome.writes,
            vec![
                SpeleothemWrite {
                    pos: [0, 41, 0],
                    kind: SpeleothemWriteKind::Base,
                },
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Down,
                    SpeleothemThickness::Tip,
                    false,
                ),
            ]
        );
        assert_eq!(
            outcome.writes[1].kind.bedrock_name(),
            "minecraft:pointed_dripstone"
        );
        assert_eq!(
            SpeleothemDirection::Down.hanging(),
            1
        );
    }

    #[test]
    fn tall_into_water_writes_frustum_then_tip() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(1.0),
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 39, 0) => SpeleothemCell::Base,
                (0, 40, 0) | (0, 41, 0) => {
                    SpeleothemCell::Water
                }
                _ => SpeleothemCell::Air,
            },
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(
            outcome.writes,
            vec![
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Frustum,
                    true,
                ),
                pointed(
                    [0, 41, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    true,
                ),
            ]
        );
    }

    #[test]
    fn tall_blocked_by_solid_above_stays_single() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(1.0),
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 39, 0) => SpeleothemCell::Base,
                (0, 41, 0) => SpeleothemCell::Other,
                _ => SpeleothemCell::Air,
            },
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(
            outcome.writes,
            vec![pointed(
                [0, 40, 0],
                SpeleothemDirection::Up,
                SpeleothemThickness::Tip,
                false,
            )]
        );
    }

    #[test]
    fn both_supports_roll_one_pointed_at_origin() {
        for seed in 0..16 {
            let mut rng = LegacyRandom::new(seed);
            let outcome = place_speleothem(
                [0, 40, 0],
                -64,
                319,
                no_spread(0.0),
                &mut rng,
                |x, y, z| {
                    if x == 0 && z == 0 && (y == 39 || y == 41)
                    {
                        SpeleothemCell::Base
                    } else {
                        SpeleothemCell::Air
                    }
                },
            )
            .unwrap();
            assert!(outcome.placed);
            assert_eq!(outcome.writes.len(), 1);
            assert_eq!(outcome.writes[0].pos, [0, 40, 0]);
            assert!(matches!(
                outcome.writes[0].kind,
                SpeleothemWriteKind::Pointed {
                    thickness: SpeleothemThickness::Tip,
                    waterlogged: false,
                    ..
                }
            ));
        }
    }

    #[test]
    fn full_spread_converts_base_neighbours() {
        let mut rng = LegacyRandom::new(99);
        let config = SpeleothemConfig {
            chance_of_taller_generation: 0.0,
            chance_of_directional_spread: 1.0,
            chance_of_spread_radius2: 1.0,
            chance_of_spread_radius3: 1.0,
        };
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            config,
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 40, 0) | (0, 41, 0) => {
                    SpeleothemCell::Air
                }
                _ => SpeleothemCell::Replaceable,
            },
        )
        .unwrap();
        assert!(outcome.placed);
        // Support cell plus its four horizontal neighbours
        // are converted before any radius walk; the walks
        // may convert more, and may reach the origin, but
        // the pointed tip is the final write there.
        for pos in [
            [0, 39, 0],
            [0, 39, -1],
            [1, 39, 0],
            [0, 39, 1],
            [-1, 39, 0],
        ] {
            assert!(
                outcome.writes.contains(&SpeleothemWrite {
                    pos,
                    kind: SpeleothemWriteKind::Base,
                }),
                "missing base conversion at {pos:?}"
            );
        }
        let finals = outcome.final_cells();
        let origin = finals
            .iter()
            .find(|write| write.pos == [0, 40, 0])
            .unwrap();
        assert_eq!(
            origin.kind,
            SpeleothemWriteKind::Pointed {
                direction: SpeleothemDirection::Up,
                thickness: SpeleothemThickness::Tip,
                waterlogged: false,
            }
        );
    }

    #[test]
    fn invalid_input_errors_before_rng_or_reads() {
        for config in [
            SpeleothemConfig {
                chance_of_taller_generation: f32::NAN,
                ..SpeleothemConfig::default()
            },
            SpeleothemConfig {
                chance_of_directional_spread: 1.5,
                ..SpeleothemConfig::default()
            },
            SpeleothemConfig {
                chance_of_spread_radius2: -0.0,
                ..SpeleothemConfig::default()
            },
        ] {
            let mut rng = LegacyRandom::new(3);
            let before = rng.state();
            let reads = Cell::new(0);
            let result = place_speleothem(
                [0, 40, 0],
                -64,
                319,
                config,
                &mut rng,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    SpeleothemCell::Base
                },
            );
            assert!(matches!(
                result,
                Err(SpeleothemError::InvalidChance { .. })
            ));
            assert_eq!(rng.state(), before);
            assert_eq!(reads.get(), 0);
        }
        let mut rng = LegacyRandom::new(3);
        let before = rng.state();
        assert!(matches!(
            place_speleothem(
                [0, 40, 0],
                319,
                -64,
                SpeleothemConfig::default(),
                &mut rng,
                |_, _, _| SpeleothemCell::Base,
            ),
            Err(SpeleothemError::InvalidBounds { .. })
        ));
        assert_eq!(rng.state(), before);
    }

    #[test]
    fn final_cells_last_write_wins_sorted() {
        let outcome = SpeleothemOutcome {
            placed: true,
            writes: vec![
                SpeleothemWrite {
                    pos: [1, 40, 0],
                    kind: SpeleothemWriteKind::Base,
                },
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    false,
                ),
                pointed(
                    [1, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    false,
                ),
            ],
        };
        let finals = outcome.final_cells();
        assert_eq!(finals.len(), 2);
        assert_eq!(finals[0].pos, [0, 40, 0]);
        assert_eq!(finals[1].pos, [1, 40, 0]);
        assert!(matches!(
            finals[1].kind,
            SpeleothemWriteKind::Pointed { .. }
        ));
        assert!(SpeleothemOutcome::default()
            .final_cells()
            .is_empty());
    }

    #[test]
    fn ceiling_tall_hangs_frustum_then_tip() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(1.0),
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 41, 0) => SpeleothemCell::Base,
                (0, 39, 0) => SpeleothemCell::Water,
                _ => SpeleothemCell::Air,
            },
        )
        .unwrap();
        assert!(outcome.placed);
        // Waterlogged is per pointed cell: the dry origin
        // frustum stays dry, the tip in water is wet.
        assert_eq!(
            outcome.writes,
            vec![
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Down,
                    SpeleothemThickness::Frustum,
                    false,
                ),
                pointed(
                    [0, 39, 0],
                    SpeleothemDirection::Down,
                    SpeleothemThickness::Tip,
                    true,
                ),
            ]
        );
    }

    #[test]
    fn tall_mixed_water_is_per_cell() {
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            no_spread(1.0),
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 39, 0) => SpeleothemCell::Base,
                (0, 41, 0) => SpeleothemCell::Water,
                _ => SpeleothemCell::Air,
            },
        )
        .unwrap();
        assert_eq!(
            outcome.writes,
            vec![
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Frustum,
                    false,
                ),
                pointed(
                    [0, 41, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    true,
                ),
            ]
        );
    }

    #[test]
    fn origin_cell_is_overwritten_blindly() {
        // Horizon never tests the origin: a solid origin is
        // replaced by the tip, a water origin makes it
        // waterlogged. Callers gate attempts on air.
        for (origin, waterlogged) in [
            (SpeleothemCell::Other, false),
            (SpeleothemCell::Water, true),
        ] {
            let mut rng = LegacyRandom::new(7);
            let outcome = place_speleothem(
                [0, 40, 0],
                -64,
                319,
                no_spread(0.0),
                &mut rng,
                |x, y, z| match (x, y, z) {
                    (0, 39, 0) => SpeleothemCell::Base,
                    (0, 40, 0) => origin,
                    _ => SpeleothemCell::Air,
                },
            )
            .unwrap();
            assert_eq!(
                outcome.writes,
                vec![pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    waterlogged,
                )]
            );
        }
    }

    #[test]
    fn directional_spread_order_is_horizon_order() {
        let mut rng = LegacyRandom::new(7);
        let config = SpeleothemConfig {
            chance_of_taller_generation: 0.0,
            chance_of_directional_spread: 1.0,
            chance_of_spread_radius2: 0.0,
            chance_of_spread_radius3: 0.0,
        };
        let outcome = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            config,
            &mut rng,
            |_, y, _| {
                if y == 39 {
                    SpeleothemCell::Replaceable
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        // Support, then north/east/south/west neighbours,
        // then the tip: the stamp order a caller replays.
        let base = |pos| SpeleothemWrite {
            pos,
            kind: SpeleothemWriteKind::Base,
        };
        assert_eq!(
            outcome.writes,
            vec![
                base([0, 39, 0]),
                base([0, 39, -1]),
                base([1, 39, 0]),
                base([0, 39, 1]),
                base([-1, 39, 0]),
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    false,
                ),
            ]
        );
    }

    #[test]
    fn both_supports_roll_both_directions() {
        // Strided seeds, not 0..64: the Java LCG's first
        // `next_boolean` is `true` for every small seed
        // 0..64 (seed scrambling leaves the top bit set),
        // so consecutive seeds only ever roll Down and
        // prove nothing about the Up branch. Striding by
        // a prime spreads the scrambled states; the first
        // boolean then splits the 64 seeds evenly.
        let mut counts = std::collections::BTreeMap::new();
        for seed in (0..64).map(|i| i * 7919) {
            let mut rng = LegacyRandom::new(seed);
            let outcome = place_speleothem(
                [0, 40, 0],
                -64,
                319,
                no_spread(0.0),
                &mut rng,
                |x, y, z| {
                    if x == 0 && z == 0 && (y == 39 || y == 41)
                    {
                        SpeleothemCell::Base
                    } else {
                        SpeleothemCell::Air
                    }
                },
            )
            .unwrap();
            let SpeleothemWriteKind::Pointed {
                direction, ..
            } = outcome.writes[0].kind
            else {
                panic!("both-support write is not pointed");
            };
            *counts.entry(direction.as_str()).or_insert(0) += 1;
        }
        // Both directions, neither a rare fluke: the
        // strided seeds split 32/32 on the first boolean.
        assert_eq!(counts["down"], 32);
        assert_eq!(counts["up"], 32);
    }

    #[test]
    fn from_bedrock_name_classifies_caller_names() {
        use SpeleothemCell::*;
        assert_eq!(SpeleothemCell::from_bedrock_name(None), Air);
        for name in ["air", "minecraft:cave_air", "void_air"] {
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(name)),
                Air
            );
        }
        for name in ["water", "minecraft:flowing_water"] {
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(name)),
                Water
            );
        }
        assert_eq!(
            SpeleothemCell::from_bedrock_name(Some(
                "minecraft:dripstone_block"
            )),
            Base
        );
        for name in REPLACEABLE_BLOCKS {
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(name)),
                Replaceable
            );
            let prefixed = format!("minecraft:{name}");
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(
                    &prefixed
                )),
                Replaceable
            );
        }
        // Not support and not empty in Horizon's sets.
        for name in [
            "lava",
            "flowing_lava",
            "pointed_dripstone",
            "minecraft:bedrock",
            "dirt",
        ] {
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(name)),
                Other
            );
        }
    }

    #[test]
    fn bedrock_states_match_stamp_shape() {
        assert!(SpeleothemWriteKind::Base
            .bedrock_states()
            .is_empty());
        assert_eq!(
            SpeleothemWriteKind::Base.bedrock_name(),
            "minecraft:dripstone_block"
        );
        let kind = SpeleothemWriteKind::Pointed {
            direction: SpeleothemDirection::Down,
            thickness: SpeleothemThickness::Frustum,
            waterlogged: true,
        };
        assert_eq!(
            kind.bedrock_states(),
            vec![
                (
                    "dripstone_thickness".to_string(),
                    StateValue::Str("frustum".to_string()),
                ),
                (
                    "hanging".to_string(),
                    StateValue::Int(1),
                ),
            ]
        );
        assert_eq!(SpeleothemDirection::Up.hanging(), 0);
        assert_eq!(SpeleothemDirection::Up.as_str(), "up");
    }

    #[test]
    fn repeat_placement_is_deterministic() {
        // Second run hits the thread-local feature cache;
        // same seed and terrain must replay identically.
        let run = || {
            let mut rng = LegacyRandom::new(1234);
            place_speleothem(
                [3, 40, -2],
                -64,
                319,
                SpeleothemConfig::default(),
                &mut rng,
                |_, y, _| {
                    if y <= 39 {
                        SpeleothemCell::Replaceable
                    } else {
                        SpeleothemCell::Air
                    }
                },
            )
            .unwrap()
        };
        let first = run();
        assert!(first.placed);
        assert_eq!(first, run());
    }

    #[test]
    fn degenerate_bounds_and_extreme_origin() {
        // min_y == max_y is a one-high dimension, not an
        // error; Horizon does not clip to it.
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            40,
            40,
            no_spread(0.0),
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 39, 0) {
                    SpeleothemCell::Base
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        assert!(outcome.placed);
        // Origin at the i32 edge: neighbourhood reads wrap
        // (Horizon offsets), nothing panics.
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [i32::MAX, 40, 0],
            -64,
            319,
            no_spread(0.0),
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (i32::MAX, 39, 0) {
                    SpeleothemCell::Base
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        assert_eq!(
            outcome.writes,
            vec![pointed(
                [i32::MAX, 40, 0],
                SpeleothemDirection::Up,
                SpeleothemThickness::Tip,
                false,
            )]
        );
    }

    #[test]
    fn error_display_names_field_and_bounds() {
        let mut rng = LegacyRandom::new(3);
        let err = place_speleothem(
            [0, 40, 0],
            -64,
            319,
            SpeleothemConfig {
                chance_of_spread_radius3: f32::INFINITY,
                ..SpeleothemConfig::default()
            },
            &mut rng,
            |_, _, _| SpeleothemCell::Base,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            SpeleothemError::InvalidChance {
                field: "chance_of_spread_radius3",
                ..
            }
        ));
        assert!(err
            .to_string()
            .contains("chance_of_spread_radius3"));
        let bounds = SpeleothemError::InvalidBounds {
            min_y: 319,
            max_y: -64,
        };
        assert!(bounds.to_string().contains("319..=-64"));
    }

    #[test]
    fn writes_stay_in_box_and_placed_means_pointed() {
        // Replaceable everywhere except the origin column
        // air: maximal spread in every direction, many
        // seeds. Every write stays in origin ± 3, and a
        // placed outcome always carries a pointed write
        // whose final cell is at the origin.
        for seed in 0..32 {
            let mut rng = LegacyRandom::new(seed);
            let outcome = place_speleothem(
                [10, 40, -5],
                -64,
                319,
                SpeleothemConfig {
                    chance_of_taller_generation: 1.0,
                    chance_of_directional_spread: 1.0,
                    chance_of_spread_radius2: 1.0,
                    chance_of_spread_radius3: 1.0,
                },
                &mut rng,
                |x, y, z| {
                    if (x, z) == (10, -5) && y >= 40 {
                        SpeleothemCell::Air
                    } else {
                        SpeleothemCell::Replaceable
                    }
                },
            )
            .unwrap();
            assert!(outcome.placed, "seed {seed}");
            assert!(
                outcome.writes.iter().any(|w| matches!(
                    w.kind,
                    SpeleothemWriteKind::Pointed { .. }
                )),
                "seed {seed}: placed without pointed"
            );
            for write in &outcome.writes {
                for (axis, origin) in
                    write.pos.iter().zip([10, 40, -5])
                {
                    assert!(
                        (axis - origin).abs() <= 3,
                        "seed {seed}: write {write:?} \
                         outside origin ± 3"
                    );
                }
            }
            let finals = outcome.final_cells();
            let origin = finals
                .iter()
                .find(|w| w.pos == [10, 40, -5])
                .unwrap();
            assert!(matches!(
                origin.kind,
                SpeleothemWriteKind::Pointed { .. }
            ));
        }
    }

    #[test]
    fn origin_attemptable_is_air_or_water_only() {
        use SpeleothemCell::*;
        assert!(Air.origin_attemptable());
        assert!(Water.origin_attemptable());
        for cell in [Base, Replaceable, Other] {
            assert!(!cell.origin_attemptable());
        }
        // The production gate shape: overlay names, not
        // just the air runtime id.
        assert!(SpeleothemCell::from_bedrock_name(Some(
            "minecraft:flowing_water"
        ))
        .origin_attemptable());
        assert!(!SpeleothemCell::from_bedrock_name(Some(
            "minecraft:pointed_dripstone"
        ))
        .origin_attemptable());
    }

    #[test]
    fn writes_outside_xz_splits_chunk_border_writes() {
        // Origin at a chunk corner: spread writes cross
        // both borders and must be routable, not clipped.
        let outcome = SpeleothemOutcome {
            placed: true,
            writes: vec![
                SpeleothemWrite {
                    pos: [-1, 39, 0],
                    kind: SpeleothemWriteKind::Base,
                },
                SpeleothemWrite {
                    pos: [0, 39, 0],
                    kind: SpeleothemWriteKind::Base,
                },
                SpeleothemWrite {
                    pos: [0, 39, -1],
                    kind: SpeleothemWriteKind::Base,
                },
                pointed(
                    [0, 40, 0],
                    SpeleothemDirection::Up,
                    SpeleothemThickness::Tip,
                    false,
                ),
                SpeleothemWrite {
                    pos: [16, 39, 0],
                    kind: SpeleothemWriteKind::Base,
                },
            ],
        };
        let outside = outcome.writes_outside_xz(0, 0, 16, 16);
        assert_eq!(
            outside
                .iter()
                .map(|write| write.pos)
                .collect::<Vec<_>>(),
            vec![[-1, 39, 0], [0, 39, -1], [16, 39, 0]]
        );
        assert!(SpeleothemOutcome::default()
            .writes_outside_xz(0, 0, 16, 16)
            .is_empty());
    }

    #[test]
    fn extreme_bounds_span_overflow_rejected() {
        // Height is max_y - min_y + 1: a span of i32::MAX
        // (or an unrepresentable span) would overflow it,
        // so it errors before any read; the widest span
        // that fits (height i32::MAX) still places.
        for (min_y, max_y) in [
            (i32::MIN, -1),
            (0, i32::MAX),
            (i32::MIN, i32::MAX),
        ] {
            let mut rng = LegacyRandom::new(3);
            let before = rng.state();
            let reads = Cell::new(0);
            assert!(matches!(
                place_speleothem(
                    [0, 40, 0],
                    min_y,
                    max_y,
                    SpeleothemConfig::default(),
                    &mut rng,
                    |_, _, _| {
                        reads.set(reads.get() + 1);
                        SpeleothemCell::Base
                    },
                ),
                Err(SpeleothemError::InvalidBounds { .. })
            ));
            assert_eq!(rng.state(), before);
            assert_eq!(reads.get(), 0);
        }
        let mut rng = LegacyRandom::new(7);
        let outcome = place_speleothem(
            [0, 40, 0],
            0,
            i32::MAX - 1,
            no_spread(0.0),
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 39, 0) {
                    SpeleothemCell::Base
                } else {
                    SpeleothemCell::Air
                }
            },
        )
        .unwrap();
        assert!(outcome.placed);
    }

    #[test]
    fn edge_chances_decode_through_json() {
        // Chances reach Horizon as JSON numbers formatted
        // from f32: the 0.0/1.0 ends, a subnormal-scale
        // value and a near-1 value must all decode, not
        // error or silently clamp.
        for chance in [0.0, 1.0, f32::MIN_POSITIVE, 1e-7,
                       0.999_999_9] {
            speleothem_feature(&SpeleothemConfig {
                chance_of_taller_generation: chance,
                chance_of_directional_spread: chance,
                chance_of_spread_radius2: chance,
                chance_of_spread_radius3: chance,
            })
            .unwrap();
        }
        // Degenerate caller names are Other, never air or
        // support: an empty overlay name must not open a
        // placement origin.
        for name in ["", "minecraft:", "minecraft:unknown"] {
            assert_eq!(
                SpeleothemCell::from_bedrock_name(Some(name)),
                SpeleothemCell::Other
            );
            assert!(!SpeleothemCell::from_bedrock_name(
                Some(name)
            )
            .origin_attemptable());
        }
    }

    #[test]
    fn feature_cache_stays_bounded() {
        // Sweeping distinct chances must not grow the
        // thread-local cache past its bound.
        for i in 0..(MAX_CACHED_FEATURES + 8) {
            speleothem_feature(&SpeleothemConfig {
                chance_of_taller_generation: i as f32 / 64.0,
                ..SpeleothemConfig::default()
            })
            .unwrap();
        }
        SPELEOTHEM_FEATURES.with(|cache| {
            assert!(cache.borrow().len() <= MAX_CACHED_FEATURES)
        });
    }
}
