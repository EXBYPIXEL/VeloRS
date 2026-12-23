//! `minecraft:vines` (one vine attachment cell) via
//! Horizon's own vendored feature — lush row and
//! jungle row both production-called (see wiring 4);
//! plus the lush-cave `cave_vine` growing-plant row
//! ([`cave_vine_output`], Horizon's `block_column`),
//! PRODUCTION-CALLED from worldgen `place_cave_vegetation_attempts` (188
//! attempts; wiring 5) — not a six-rule-complete
//! claim (no cargo / supervisor / phone proof here).
//!
//! Vendored body: `crates/horizon-world/src/worldgen/
//! vines.rs` (68 lines) `VinesFeature::place`: the origin
//! must currently be air / cave_air / void_air (the
//! bindings' air triple), then attachment is probed in
//! the fixed native priority Up, North, South, West, East
//! (`attachment_at` = the neighbour in that direction can
//! be attached to); the first attaching direction wins,
//! exactly one `minecraft:vine` state with that single
//! face property `true` is written with flags 2, and the
//! feature reports placed. No attaching neighbour (note:
//! Down is never probed — a vine does not rest on the
//! ground) or a non-air origin reports not-placed and
//! writes nothing. The vendored `place` takes no RNG and
//! draws none. None of that logic is reimplemented here;
//! this file only names the configured feature, forwards
//! to the real dispatcher, and converts the one written
//! cell to Bedrock's state encoding.
//!
//! Real API used (read, not guessed):
//! `crate::features::horizon_configured_feature_cells_in`
//! (features.rs; the plain `..._cells` entry is the
//! same call with overworld bounds) decodes the
//! configured-feature JSON through Horizon's public
//! dispatcher `horizon_world::worldgen::feature_graph::
//! FeatureDefinition::from_json_with_blocks`, whose
//! `"minecraft:vines"` arm (feature_graph.rs:395-398)
//! calls `VinesFeature::new(bindings)`, then
//! `FeatureDefinition::place` (feature_graph.rs:906-909)
//! over the features.rs veg-palette world adapter (the
//! palette already carries `vine` with the five face
//! properties, features.rs `VEG_VINE`). Direct
//! `VinesFeature::new` / `::place` is not used because
//! it needs a `FeatureBlockBindings` over a Horizon
//! `BlockRegistry` plus a `FeatureWorld +
//! PlacementContext` world, and the only Bedrock-side
//! construction of those is private inside features.rs
//! (`veg_palette` / `HorizonVegWorld`); going through
//! its public configured entry is the supported
//! boundary, exactly like the existing bamboo / chorus
//! presets in features.rs. Grep proof (header-truth
//! re-check 2026-12-16): `grep -rn VinesFeature src/` outside this
//! file = 0 hits; zero direct callers.
//!
//! Bedrock boundary: `block` answers short or
//! `minecraft:`-prefixed names, `None` = air, and must
//! answer real terrain + overlay (attachment reads the
//! five neighbours of the origin), not just an overlay.
//! The returned cell is named `vine` and carries the
//! Java face properties; stamp it as `minecraft:vine`
//! with `vine_direction_bits` = `VinePlacement::bedrock_bits`
//! (north 1, east 2, south 4, west 8 — the mapping
//! registry.rs and structures.rs already use). An
//! Up-attached (hanging) vine has no Bedrock bit and
//! stamps bits 0; do NOT also stamp `wall_post_bit`
//! for it. Nothing here stamps a chunk, and attempt
//! selection (which origins, how often, in which
//! biomes) stays the caller's — see Blocked below.
//!
//! Adapter limit, honestly: attachment through the
//! configured entry is the features.rs name-based
//! approximation `is_sturdy(name) && !name.ends_with(
//! "_leaves")` (features.rs `attachment_at`), not
//! Horizon's shape-based `can_attach_to` the vendored
//! generator uses. A leaf neighbour therefore never
//! attaches a vine through this entry, and neither
//! does a `vine` neighbour (features.rs `is_non_sturdy`
//! lists it) — even though worldgen.rs's validator
//! accepts a vine hanging under another vine — and
//! sturdy answers are name-based. Unknown names read
//! as `stone` in the palette (`veg_state_id` fallback),
//! so an unknown neighbour attaches and an unknown
//! origin is non-air: `block` must answer real palette
//! names. Fixing any of that is the features.rs
//! adapter lane's call, not this file's; tests below
//! pin the current behaviour so the change is visible
//! when it lands.
//!
//! Exact wiring for the integrator (this lane edits
//! only this file; no shared files, no cargo):
//! 1. DONE: mounted (`pub mod live48;` in src/lib.rs,
//!    `pub mod vines;` in src/live48/mod.rs) and, for
//!    the lush row, live (wiring 4).
//! 2. DONE: the duplicated preset in `src/features.rs`
//!    is deleted and its smoke test retargeted to
//!    `crate::live48::vines::horizon_vines_cells`
//!    (features.rs tests); `grep -rn
//!    horizon_vines_cells src/` now shows only this
//!    file plus that test. Nothing delete-local owed.
//! 3. Do NOT delete the tree-decorator vines in
//!    `src/features.rs` (`"minecraft:trunk_vine"` /
//!    `"minecraft:leave_vine"` in the tree JSON,
//!    features.rs:3820,3875-3883,3929 at this re-check):
//!    those are the live jungle-tree decorators, a
//!    different vanilla mechanism from the
//!    `minecraft:vines` configured feature, and this
//!    module does not replace them.
//! 4. Production callers: lush-cave row —
//!    `features::decoration_vines_attempts`
//!    (transcribed BDS row `VINES_LUSH_CAVE_*`) runs
//!    last in worldgen's `place_cave_vegetation_
//!    attempts`, lush-gated,
//!    stamped by `stamp_vine_placements`
//!    (worldgen). Jungle row — worldgen
//!    `decorate_jungle_vines` calls
//!    [`jungle_vines_output`]
//!    with the jungle-tag gate + heightmap anchor
//!    and stamps through the same
//!    `stamp_vine_placements`. The fixup scatter is
//!    now APPLIED inside [`jungle_vines_output`]
//!    (origin += (8, 0, 8) after gate/anchor, the
//!    scatter-offset-adds reading the waterlily /
//!    nether-scatter lanes already use), so the
//!    caller's snapshot margin is 9 (8 shift + 1
//!    probe neighbour; worldgen
//!    `decorate_jungle_vines`), so shifted origins
//!    read real terrain instead of the snapshot's
//!    out-of-margin `obsidian`; stamp bounds cover
//!    the +8 spill through the decoration overlay.
//!    Nothing here is phone-verified.
//!    Compile/tests are the integrator's (no cargo
//!    in this lane).
//! 5. Cave vine: PRODUCTION-CALLED —
//!    [`cave_vine_output`] is called
//!    last in worldgen
//!    `place_cave_vegetation_attempts`
//!    after the lush vines row,
//!    with the `BIOME_LUSH_CAVES` gate and the
//!    snapshot block reader; the row runs its 188
//!    attempts (`CAVE_VINE_ROW.iterations`) and
//!    placements stamp via worldgen's
//!    `stamp_cave_vine_placements`
//!    (worldgen; head age as
//!    `growing_plant_age`, cells folded into the
//!    snapshot as `cave_vines`/`cave_vines_plant`).
//!    The old local single
//!    `cave_vines_head_with_berries` put is deleted
//!    (its `r` draw stays for spore blossom, band
//!    0.05..0.065). PRODUCTION-CALLED is not a
//!    six-rule-complete claim: build/tests,
//!    duplicate-deletion audit, supervisor
//!    confirmation and phone verification are not
//!    proven in this lane (no cargo here).
//!
//! Jungle-row limits, honestly (provenance and
//! conflicts documented on the `VINES_JUNGLE_*`
//! constants in features.rs): the BDS jungle rule
//! (after_surface_pass, tag `jungle`, 50 iterations,
//! x/z uniform [0,16], y = `query.heightmap(...)`,
//! then a fixup scatter of 1 iteration at constant
//! offset (8,0,8) into `vines_feature`) conflicts
//! with an undated copy (y = 64) and the [0,16]
//! extent vs in_square's 16 cells is unresolved.
//! The fixup scatter IS applied now, read as every
//! other in-repo `minecraft:scatter_feature` lane
//! reads it (waterlily gaussian, nether ground
//! cover): the scatter coordinates are offsets
//! ADDED to the rule-drawn origin, iterations 1,
//! constant (8, 0, 8), `project_input_to_floor:
//! false` — so gate + heightmap anchor evaluate at
//! the drawn column and the vine origin lands 8
//! east / 8 south of it, spilling into the
//! neighbour chunk exactly as the BDS chain
//! describes; whether BDS's engine origin makes
//! that a no-op re-centring is the named BDS-diff
//! question, not silently assumed either way.
//! Heightmap-vs-64 is still not picked here: the
//! caller supplies the anchor y per column (its
//! heightmap — worldgen's wiring picks the 1.18.0
//! row — or 64 if a BDS harvest proves the undated
//! copy). Attempt x/z come from the same
//! count/in_square chain as the lush row
//! (`decoration_vines_attempts`); the drawn y is
//! discarded by the anchor, so no BDS-exact RNG
//! stream is claimed.

use crate::features::{
    decoration_vines_attempts,
    horizon_configured_feature_cells_in, HorizonFeatureOutcome,
    HorizonPlacedCell, LegacyRandom, LegacyRandomExt,
    SEA_LEVEL,
    VINES_JUNGLE_FIXUP_ITERATIONS, VINES_JUNGLE_FIXUP_OFFSET,
    VINES_JUNGLE_ITERATIONS,
};
use crate::worldgen::MIN_Y;

use super::block_column::{
    horizon_block_column_provider_cells_in,
    AllowedPlacement, ColumnDirection, CAVE_VINE_LAYERS,
};

/// The configured-feature JSON Horizon's dispatcher
/// decodes into `VinesFeature` (feature_graph.rs
/// `"minecraft:vines"` arm). The feature takes no
/// config fields; this is the whole definition.
const VINES_FEATURE_JSON: &str =
    "{\"type\":\"minecraft:vines\"}";

/// The face a placed vine attaches through: the
/// neighbour in this direction is the support, and
/// the Java state property of the same name is the
/// single `true` face on the written cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VineFace {
    Up,
    North,
    South,
    West,
    East,
}

/// Horizon's probe order (`DIRECTIONS` in vendored
/// `vines.rs`): Up first, then North, South, West,
/// East. The first attaching neighbour in this order
/// is the face the vine gets; Down is never probed.
const VINE_FACE_PRIORITY: [VineFace; 5] = [
    VineFace::Up,
    VineFace::North,
    VineFace::South,
    VineFace::West,
    VineFace::East,
];

impl VineFace {
    /// Java vine state property for this face.
    const fn property_name(self) -> &'static str {
        match self {
            VineFace::Up => "up",
            VineFace::North => "north",
            VineFace::South => "south",
            VineFace::West => "west",
            VineFace::East => "east",
        }
    }

    /// Offset from the vine cell to the supporting
    /// neighbour (the direction Horizon's
    /// `attachment_at` probes).
    #[cfg(all(test, feature = "g6-tests"))]
    const fn neighbour_offset(self) -> (i32, i32, i32) {
        match self {
            VineFace::Up => (0, 1, 0),
            VineFace::North => (0, 0, -1),
            VineFace::South => (0, 0, 1),
            VineFace::West => (-1, 0, 0),
            VineFace::East => (1, 0, 0),
        }
    }

    /// Bedrock `vine_direction_bits` value for this
    /// face (north 1, east 2, south 4, west 8, as in
    /// registry.rs / structures.rs). Up has no bit:
    /// a hanging vine stamps 0.
    pub(crate) const fn bedrock_bits(self) -> i64 {
        match self {
            VineFace::Up => 0,
            VineFace::North => 1,
            VineFace::South => 4,
            VineFace::West => 8,
            VineFace::East => 2,
        }
    }
}

/// One vine attachment at `origin` in overworld
/// bounds, through Horizon's `VinesFeature` (see
/// module doc for priority / air / no-RNG rules).
/// `block` must answer terrain + overlay names;
/// `None` = air. Live via the lush and jungle
/// rows (module doc wiring 4).
pub(crate) fn horizon_vines_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_vines_cells_in(
        origin, rng, &block, MIN_Y, MIN_Y + 383,
        SEA_LEVEL, 0)
}

/// `horizon_vines_cells` with explicit dimension
/// bounds, sea level and world seed, for
/// non-overworld callers (the plain entry runs with
/// overworld bounds / sea level / seed 0). Inverted
/// bounds, an origin y outside `min_y..=max_y` (the
/// vendored write is unchecked, so it would return a
/// placed cell outside the dimension), and an origin
/// coordinate at an `i32` extreme (the neighbour
/// probe `position + normal` in features.rs
/// `attachment_at` would overflow/wrap to the far
/// side of the world) all error before any block
/// query or RNG draw.
#[allow(clippy::too_many_arguments)]
fn horizon_vines_cells_in(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    if min_y > max_y {
        return Err(format!(
            "inverted dimension bounds {min_y} > {max_y}"));
    }
    if [origin.0, origin.1, origin.2]
        .iter()
        .any(|c| *c == i32::MIN || *c == i32::MAX)
    {
        return Err(format!(
            "vine origin {origin:?} at i32 extreme"));
    }
    if !(min_y..=max_y).contains(&origin.1) {
        return Err(format!(
            "vine origin y {} outside {min_y}..={max_y}",
            origin.1));
    }
    horizon_configured_feature_cells_in(
        VINES_FEATURE_JSON, origin, rng, block, None,
        min_y, max_y, sea_level, world_seed)
}

/// The single attaching face of a written vine cell,
/// or `None` if the cell is not a (short-named) vine
/// or does not carry exactly one `true` property in
/// total, on a known face (Horizon's feature always
/// writes exactly one; a multi-face, duplicate-key or
/// unknown-`true`-property cell came from somewhere
/// else and is not guessed at).
fn vine_face(cell: &HorizonPlacedCell) -> Option<VineFace> {
    if cell.name != "vine" {
        return None;
    }
    let mut found = None;
    for (key, value) in &cell.properties {
        if *value != "true" {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(VINE_FACE_PRIORITY.iter().copied().find(
            |face| face.property_name() == *key)?);
    }
    found
}

/// Bedrock `vine_direction_bits` to stamp for a
/// written vine cell (see [`VineFace::bedrock_bits`];
/// Up stamps 0). `None` exactly when `vine_face`
/// is `None`.
#[cfg(all(test, feature = "g6-tests"))]
fn vine_direction_bits(
    cell: &HorizonPlacedCell,
) -> Option<i64> {
    vine_face(cell).map(VineFace::bedrock_bits)
}

/// Bedrock block name to stamp a [`VinePlacement`]
/// as, with state `vine_direction_bits` =
/// [`VinePlacement::bedrock_bits`] (and no
/// `wall_post_bit`, including for Up/hanging).
pub const VINE_BEDROCK_NAME: &str = "minecraft:vine";

/// One stamp-ready vine: where it goes and which
/// face it attaches through. This is the whole
/// production-caller surface — the caller supplies
/// origins (lush row live, jungle row via
/// [`jungle_vines_output`]) and stamps `pos` as
/// [`VINE_BEDROCK_NAME`] with `bedrock_bits()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VinePlacement {
    pub pos: (i32, i32, i32),
    pub face: VineFace,
}

impl VinePlacement {
    /// Bedrock `vine_direction_bits` for this vine
    /// (Up/hanging stamps 0).
    pub const fn bedrock_bits(self) -> i64 {
        self.face.bedrock_bits()
    }
}

/// Convert a raw feature outcome to the typed
/// placement, refusing anything Horizon's
/// `VinesFeature` cannot have written: a placed
/// outcome must be exactly one single-face `vine`
/// cell at `origin`; a not-placed outcome must have
/// written nothing. Anything else is an error, never
/// a guess — a silent stamp of a malformed cell
/// would hide an adapter/dispatcher change.
fn placement_from_outcome(
    origin: (i32, i32, i32),
    outcome: &HorizonFeatureOutcome,
) -> Result<Option<VinePlacement>, String> {
    if !outcome.placed {
        if outcome.cells.is_empty() {
            return Ok(None);
        }
        return Err(format!(
            "vines at {origin:?} not placed but wrote \
             {} cell(s): {outcome:?}",
            outcome.cells.len()));
    }
    let cells = outcome.final_cells();
    if cells.len() != 1 || outcome.cells.len() != 1 {
        return Err(format!(
            "vines at {origin:?} placed {} cell(s), \
             expected exactly 1: {outcome:?}",
            outcome.cells.len()));
    }
    let cell = &cells[0];
    if cell.pos != origin {
        return Err(format!(
            "vines at {origin:?} wrote at {:?}, \
             expected the origin: {outcome:?}",
            cell.pos));
    }
    match vine_face(cell) {
        Some(face) => Ok(Some(VinePlacement {
            pos: origin,
            face,
        })),
        None => Err(format!(
            "vines at {origin:?} wrote a non-single-face \
             cell: {outcome:?}")),
    }
}

/// Try one vine attachment at `origin` (overworld
/// bounds): `Ok(Some(_))` = stamp it, `Ok(None)` =
/// no attaching neighbour / non-air origin, nothing
/// to stamp. Same rules, adapter limits and no-RNG
/// guarantee as [`horizon_vines_cells`]; origin
/// selection and attempt frequency stay the
/// caller's (module doc wiring 4: lush and
/// jungle rows both production-called).
pub fn try_place_vine(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Option<VinePlacement>, String> {
    let outcome = horizon_vines_cells(origin, rng, block)?;
    placement_from_outcome(origin, &outcome)
}

/// [`try_place_vine`] with explicit dimension
/// bounds, sea level and world seed; same
/// pre-validation as [`horizon_vines_cells_in`].
#[allow(clippy::too_many_arguments)]
#[cfg(all(test, feature = "g6-tests"))]
fn try_place_vine_in(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<Option<VinePlacement>, String> {
    let outcome = horizon_vines_cells_in(
        origin, rng, block, min_y, max_y, sea_level,
        world_seed)?;
    placement_from_outcome(origin, &outcome)
}

/// The jungle placed-vine row (production-called
/// by worldgen `decorate_jungle_vines`, module doc
/// wiring 4). Every number is the
/// features.rs transcribed BDS constant of the same
/// meaning (`VINES_JUNGLE_*`; provenance, the
/// heightmap-vs-y=64 conflict and the unresolved
/// fixup/extent semantics are documented there and
/// in the module doc) — nothing is re-typed or
/// invented in this file, so a constants correction
/// flows through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct JungleVinesRow {
    /// BDS biome tag the rule gates on; the caller
    /// resolves tag membership (jungle / sparse /
    /// hills …) — this file bakes in no biome list.
    biome_tag: &'static str,
    /// Attempts per chunk
    /// (`VINES_JUNGLE_ITERATIONS`).
    iterations: i32,
    /// Fixup scatter iterations
    /// (`VINES_JUNGLE_FIXUP_ITERATIONS`); applied
    /// by [`jungle_vines_output`] (module doc).
    fixup_iterations: i32,
    /// Fixup scatter constant offset
    /// (`VINES_JUNGLE_FIXUP_OFFSET`); added to the
    /// drawn origin by [`jungle_vines_output`].
    fixup_offset: (i32, i32, i32),
}

/// The one jungle vines row; see `JungleVinesRow`.
const JUNGLE_VINES_ROW: JungleVinesRow = JungleVinesRow {
    biome_tag: "jungle",
    iterations: VINES_JUNGLE_ITERATIONS,
    fixup_iterations: VINES_JUNGLE_FIXUP_ITERATIONS,
    fixup_offset: VINES_JUNGLE_FIXUP_OFFSET,
};

/// Jungle vines output for one chunk: the row's
/// `iterations` attempts through the same
/// count/in_square chain and Horizon `VinesFeature`
/// probe as the live lush row
/// (`features::decoration_vines_attempts`), then the
/// BDS fixup scatter applied per attempt: the
/// origin shifts by the jungle row's
/// `fixup_offset` (8, 0, 8), `fixup_iterations`
/// times (1), returning only placed, stamp-ready
/// [`VinePlacement`]s (duplicates kept, as vanilla;
/// stamp like the lush row — [`VINE_BEDROCK_NAME`]
/// + `bedrock_bits()`). Placements therefore land
/// up to 8 columns east/south of the drawn chunk
/// columns; the caller's block reader and stamp
/// bounds must cover that spill (module doc
/// wiring 4: snapshot margin 9).
///
/// `anchor(x, z)` is the caller's jungle gate +
/// origin anchor in one, evaluated at the DRAWN
/// column (the rule's biome filter and
/// `query.heightmap` run before the fixup scatter):
/// `Some(y)` for a column in the row's biome tag,
/// with `y` the origin height (the caller's
/// heightmap per the 1.18.0 rule, or 64 if a BDS
/// harvest proves the undated copy — not picked
/// here), `None` to reject the column. The chain's
/// drawn y is discarded, so no BDS-exact RNG stream
/// is claimed. `block` must answer real terrain +
/// overlay names at each SHIFTED origin and its
/// five probe neighbours; `None` = air (adapter
/// limits in the module doc: leaf/vine neighbours
/// never attach). An anchor y outside overworld
/// bounds errors and stamps nothing; a shifted
/// origin overflowing `i32` rejects that attempt.
pub fn jungle_vines_output(
    cx: i32,
    cz: i32,
    rng: &mut LegacyRandom,
    anchor: impl Fn(i32, i32) -> Option<i32>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<VinePlacement>, String> {
    let (fx, fy, fz) = JUNGLE_VINES_ROW.fixup_offset;
    decoration_vines_attempts(
        cx, cz, JUNGLE_VINES_ROW.iterations, (0, 0), rng,
        |x, _drawn_y, z| {
            let y = anchor(x, z)?;
            // Fixup scatter: constant offset added to
            // the rule-drawn origin, once per fixup
            // iteration (1 in the transcribed row).
            let mut origin = (x, y, z);
            for _ in 0..JUNGLE_VINES_ROW.fixup_iterations {
                origin = (
                    origin.0.checked_add(fx)?,
                    origin.1.checked_add(fy)?,
                    origin.2.checked_add(fz)?,
                );
            }
            Some(origin)
        },
        block)
}

/// The lush-cave cave-vine row, transcribed from
/// the in-repo BDS packs (last overrides on disk,
/// NOT 1.21.50-verified): rule
/// `vanilla_1.18.10/feature_rules/lush_caves_after_
/// surface_cave_vines_feature.json` (188 iterations,
/// x/z uniform [0,16], y uniform [-64,256], tag
/// `lush_caves`, places the snap feature),
/// `vanilla_1.17.0/features/cave_vine_snap_to_
/// ceiling_feature.json` (`snap_to_surface`,
/// ceiling, vertical search range 12) and
/// `cave_vine_feature.json` (`growing_plant`, DOWN,
/// height distribution weighted [1..13 w2,
/// 1..2 w3, 1..7 w10], age 17..26, body/head
/// berries weighted 4:1). No numbers invented
/// here; the [0,16] extent reads as in_square's 16
/// cells, as the lush vine row already does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CaveVineRow {
    biome_tag: &'static str,
    iterations: i32,
    y_range: (i32, i32),
    snap_search_range: i32,
}

/// The one cave-vine row; see [`CaveVineRow`].
const CAVE_VINE_ROW: CaveVineRow = CaveVineRow {
    biome_tag: "lush_caves",
    iterations: 188,
    y_range: (-64, 256),
    snap_search_range: 12,
};

// The cave-vine column itself is NOT hand-built here:
// `super::block_column::CAVE_VINE_LAYERS` is the typed
// preset (direction down, `prioritize_tip`, air-triple
// allowed placement at the call below; body height =
// BDS total minus head, weighted uniform [0..12 w2,
// 0..1 w3, 0..6 w10], berries false:true = 4:1 on
// both layers (P(berries) = 1/5 per cell; weights
// pinned by block_column's exact-JSON test, and the
// converter below neither re-rolls nor filters them,
// so the ratio reaches the stamp unchanged), head
// `randomized_int` age drawn Uniform(17, 26) as drawn
// — NOT narrowed to 17..25. The clamp to the
// Java/palette max 25 happens only here, at stamp
// conversion (`age.min(25)` in
// `cave_vine_placements_from_outcome`), so stamped
// age 25 absorbs both drawn 25 and 26 (2/10 of heads,
// vs 1/10 for each of 17..=24), stamped
// `growing_plant_age`. Berries and age are drawn and
// converted independently: clamping age 26 never
// flips the head's berries name, either way (pinned
// by `cave_vine_berries_ratio_and_age_clamp`).
// Its generated JSON is pinned exactly (literal
// string) by block_column's
// `provider_json_reproduces_cave_vine_shape_exactly`
// test — no hand-built JSON constant remains in
// src/ — so this swap changes no decode/place
// behaviour; no column walk here either.

/// One stamp-ready cave-vine cell: Bedrock name
/// (registry mapping: body+berries ->
/// `cave_vines_body_with_berries`, head+berries ->
/// `cave_vines_head_with_berries`, no berries ->
/// plain `cave_vines` for both) and, on the head
/// only, the age to stamp as `growing_plant_age`:
/// the drawn Uniform(17, 26) age clamped to at
/// most 25 (drawn 26 stamps 25; berries name is
/// unaffected by the clamp).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CaveVinePlacement {
    pub pos: (i32, i32, i32),
    pub bedrock_name: &'static str,
    pub age: Option<i32>,
}

/// Snap a drawn cave-vine origin to the ceiling:
/// the first air cell at or above the origin
/// (within the row's search range) whose cell
/// above is a solid support (named, not leaves /
/// vine / cave-vine / fluid — the name-based
/// approximation the features adapter already
/// uses). A non-air drawn origin fails the snap
/// immediately (environment-scan allowed-condition
/// reading); no ceiling in range, no placement.
/// BDS snap internals beyond range/surface are not
/// in-repo, so this reading is stated, not claimed
/// vanilla.
fn snap_to_ceiling(
    origin: (i32, i32, i32),
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
) -> Option<(i32, i32, i32)> {
    // Air is the bindings' triple, named or `None`:
    // a reader answering `Some("cave_air")` must not
    // read as a solid origin or a ceiling support.
    let air = |name: Option<&'static str>| match name {
        None => true,
        Some(name) => matches!(
            name.strip_prefix("minecraft:").unwrap_or(name),
            "air" | "cave_air" | "void_air"),
    };
    let (x, y, z) = origin;
    if !air(block(x, y, z)) {
        return None;
    }
    for dy in 0..=CAVE_VINE_ROW.snap_search_range {
        let cy = y.checked_add(dy)?;
        if !air(block(x, cy, z)) {
            return None;
        }
        // Air above is not a failed snap: keep
        // scanning up to the ceiling. (The previous
        // `block(...)?` returned `None` on the first
        // air-above cell, so only an origin already
        // touching its ceiling could ever snap.)
        let Some(above) = block(x, cy.checked_add(1)?, z)
            .filter(|name| !air(Some(name)))
        else {
            continue;
        };
        let short = above.strip_prefix("minecraft:")
            .unwrap_or(above);
        // Strip a `[state]` suffix: a reader answering
        // `torch[..]` / `oak_leaves[..]` must classify
        // like the bare name, not slip past the
        // suffix checks below as a solid ceiling.
        let short = short.split('[').next().unwrap_or(short);
        if !ceiling_supports_cave_vine(short) {
            // A non-support ceiling cell stops the
            // scan; the column does not snap through
            // it to a solid cell higher up.
            return None;
        }
        return Some((x, cy, z));
    }
    None
}

/// Whether a named ceiling cell can support a cave
/// vine hanging from its underside: vanilla growing
/// plants attach to a sturdy face (or their own
/// plant, which the snap deliberately does not chain
/// through — see `snap_to_ceiling`). Name-based
/// mirror of features.rs `is_non_sturdy` (private
/// there, so the families are restated here) plus
/// leaves, which this lane already pinned as
/// non-support: the previous short denylist let a
/// cave vine snap under a torch, twisting/weeping
/// vines, a dripleaf, an azalea, snow layer, carpet,
/// sapling, ladder or cobweb ceiling — every named
/// non-air cell it did not list read as solid.
/// Slab/stairs/trapdoor/fence/wall keep the sturdy
/// answer (name-only reading cannot see half/open
/// state, same as features.rs); unknown names stay
/// sturdy, the conservative-obstacle reading the
/// rest of the adapter uses.
fn ceiling_supports_cave_vine(short: &str) -> bool {
    !(short.ends_with("_leaves")
        || short.ends_with("_sapling")
        || short.ends_with("_carpet")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_candle")
        || short.ends_with("_candle_cake")
        || short.ends_with("_coral")
        || short.ends_with("_coral_fan")
        || short.ends_with("_coral_wall_fan")
        || short.ends_with("_standing_sign")
        || short.ends_with("_wall_sign")
        || short.ends_with("_hanging_sign")
        || short.ends_with("_amethyst_bud")
        || short.ends_with("_skull")
        || short.ends_with("_head")
        || short.ends_with("_glass_pane")
        || short.ends_with("_fence_gate")
        || (short.ends_with("_door")
            && !short.ends_with("_trapdoor"))
        || short.starts_with("potted_")
        || matches!(short,
            "vine" | "cave_vines" | "cave_vines_plant"
            | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries"
            | "twisting_vines" | "twisting_vines_plant"
            | "weeping_vines" | "weeping_vines_plant"
            | "water" | "lava" | "flowing_water"
            | "flowing_lava" | "bubble_column"
            | "spore_blossom" | "hanging_roots"
            | "pale_hanging_moss" | "glow_lichen"
            | "sculk_vein" | "resin_clump"
            | "moss_carpet" | "pale_moss_carpet"
            | "leaf_litter" | "pink_petals" | "wildflowers"
            | "short_grass" | "tall_grass" | "fern"
            | "large_fern" | "deadbush" | "bush"
            | "short_dry_grass" | "tall_dry_grass"
            | "snow_layer" | "powder_snow"
            | "seagrass" | "tall_seagrass" | "kelp"
            | "waterlily" | "reeds" | "bamboo"
            | "bamboo_sapling" | "cocoa"
            | "torch" | "soul_torch" | "redstone_torch"
            | "unlit_redstone_torch" | "lantern"
            | "soul_lantern" | "lever" | "tripwire"
            | "trip_wire" | "tripwire_hook" | "cobweb"
            | "web" | "frame" | "glow_frame"
            | "sweet_berry_bush" | "brown_mushroom"
            | "red_mushroom" | "azalea"
            | "flowering_azalea" | "mangrove_propagule"
            | "small_dripleaf_block" | "big_dripleaf"
            | "pitcher_plant" | "cactus_flower"
            | "firefly_bush"
            | "sculk_sensor" | "calibrated_sculk_sensor"
            | "sculk_shrieker" | "campfire"
            | "soul_campfire" | "end_rod"
            | "lightning_rod" | "chain" | "redstone_wire"
            | "frogspawn" | "fire" | "soul_fire"
            | "nether_portal" | "portal" | "end_portal"
            | "end_gateway" | "light_block"
            | "structure_void"
            | "wheat" | "carrots" | "potatoes"
            | "beetroot" | "melon_stem" | "pumpkin_stem"
            | "torchflower_crop" | "pitcher_crop"
            | "powered_repeater" | "unpowered_repeater"
            | "powered_comparator"
            | "unpowered_comparator"
            | "daylight_detector"
            | "daylight_detector_inverted"
            | "standing_banner" | "wall_banner"
            | "bell" | "bed" | "ladder" | "cactus"
            | "chorus_plant" | "chorus_flower"
            | "crimson_fungus" | "warped_fungus"
            | "crimson_roots" | "warped_roots"
            | "nether_sprouts" | "nether_wart"
            | "pointed_dripstone" | "amethyst_cluster"
            | "sea_pickle" | "turtle_egg" | "sniffer_egg"
            | "dragon_egg" | "flower_pot" | "cake"
            | "brewing_stand" | "conduit" | "iron_bars"
            | "fence_gate" | "rail" | "golden_rail"
            | "detector_rail" | "activator_rail"
            // Small flowers (features.rs SMALL_FLOWERS
            // family): no sturdy face either.
            | "dandelion" | "poppy" | "blue_orchid"
            | "allium" | "azure_bluet" | "red_tulip"
            | "orange_tulip" | "white_tulip"
            | "pink_tulip" | "oxeye_daisy" | "cornflower"
            | "lily_of_the_valley" | "wither_rose"
            | "torchflower" | "closed_eyeblossom"
            | "open_eyeblossom" | "sunflower" | "lilac"
            | "rose_bush" | "peony"))
}

/// Convert one `block_column` outcome to typed
/// placements, refusing anything Horizon's column
/// cannot have written for this preset: at most 13
/// cells (body 0..=12 + head), one contiguous
/// segment from the snapped origin downward, body
/// `cave_vines_plant[berries]` above exactly one
/// lowest head `cave_vines[age 17..=26, berries]`
/// (age stamped clamped to at most 25),
/// no duplicate-position writes, no extra/missing
/// properties. A placed outcome with zero cells is
/// the column truncating to nothing (obstruction
/// immediately below the origin, `prioritize_tip`
/// removes body then head) and converts to no
/// placements; a not-placed outcome with writes
/// errors. Returned top-down (origin first, head
/// last) — `final_cells` alone sorts ascending y,
/// head first, so the order is restored here.
/// Anything else is an error, never a guess: a
/// head whose age did not parse must not silently
/// stamp as a plain body cell.
fn cave_vine_placements_from_outcome(
    origin: (i32, i32, i32),
    outcome: &HorizonFeatureOutcome,
) -> Result<Vec<CaveVinePlacement>, String> {
    if !outcome.placed && !outcome.cells.is_empty() {
        return Err(format!(
            "cave vine at {origin:?} not placed but              wrote {} cell(s): {outcome:?}",
            outcome.cells.len()));
    }
    let mut cells = outcome.final_cells();
    if cells.len() != outcome.cells.len() || cells.len() > 13 {
        return Err(format!(
            "cave vine at {origin:?} wrote {} cell(s)              ({} final), expected at most 13 with no              duplicate positions: {outcome:?}",
            outcome.cells.len(), cells.len()));
    }
    // final_cells sorts by (x, y, z); one column, so
    // reversing gives top-down write order.
    cells.reverse();
    let mut out = Vec::with_capacity(cells.len());
    for (i, cell) in cells.iter().enumerate() {
        let expected = (origin.0, origin.1 - i as i32, origin.2);
        let head = i + 1 == cells.len();
        let berries = match cell.properties.iter()
            .filter(|(k, _)| *k == "berries")
            .collect::<Vec<_>>().as_slice()
        {
            [(_, v)] if *v == "true" => true,
            [(_, v)] if *v == "false" => false,
            _ => return Err(format!(
                "cave vine at {origin:?} wrote a cell                  without exactly one berries property:                  {outcome:?}")),
        };
        let (bedrock_name, age) = if head {
            let age = match cell.properties.iter()
                .filter(|(k, _)| *k == "age")
                .collect::<Vec<_>>().as_slice()
            {
                [(_, v)] => v.parse::<i32>().ok()
                    .filter(|age| (17..=26).contains(age)),
                _ => None,
            };
            match (cell.name, cell.properties.len(), age) {
                ("cave_vines", 2, Some(age)) => (
                    if berries {
                        "minecraft:cave_vines_head_with_berries"
                    } else {
                        "minecraft:cave_vines"
                    },
                    Some(age.min(25)),
                ),
                _ => return Err(format!(
                    "cave vine at {origin:?} wrote a                      malformed head cell: {outcome:?}")),
            }
        } else {
            match (cell.name, cell.properties.len()) {
                ("cave_vines_plant", 1) => (
                    if berries {
                        "minecraft:cave_vines_body_with_berries"
                    } else {
                        "minecraft:cave_vines"
                    },
                    None,
                ),
                _ => return Err(format!(
                    "cave vine at {origin:?} wrote a                      malformed body cell: {outcome:?}")),
            }
        };
        if cell.pos != expected {
            return Err(format!(
                "cave vine at {origin:?} wrote at {:?},                  expected the contiguous column cell                  {expected:?}: {outcome:?}",
                cell.pos));
        }
        out.push(CaveVinePlacement {
            pos: cell.pos,
            bedrock_name,
            age,
        });
    }
    Ok(out)
}

/// Cave-vine output for one chunk: the row's 188
/// attempts (x/z in-square, y uniform over the
/// row's range — local draws on `rng`, the shared
/// cave-positions helper in features.rs is private;
/// no BDS-exact stream claimed), each gated by
/// `gate(x, y, z)` at the drawn origin (the
/// caller's `lush_caves` tag check), snapped to
/// the ceiling ([`snap_to_ceiling`]), then placed
/// by Horizon's `block_column` body
/// ([`CAVE_VINE_LAYERS`]) through the
/// block_column provider entry. Only placed cells
/// return, top-down per column (body first, head
/// last; see the converter), attempts in draw
/// order. Column-level first-wins dedup across
/// attempts: the first attempt that places cells
/// in an `(x, z)` column claims the whole column;
/// a later attempt snapping into the same column
/// is skipped entirely (before the provider call,
/// so it draws no column RNG), even if its ceiling
/// differs and its cells would not overlap the
/// first column's. An attempt placing zero cells
/// claims nothing, so a later attempt in that
/// column can still place.
/// `block` must answer terrain + overlay names
/// from the snapped origin down 13 cells and up
/// through the snap range; `None` (or a named air
/// variant) = air. Reads outside the overworld y
/// bounds are forced to `obsidian` here, so a
/// column truncates at the dimension floor instead
/// of writing below it (the adapter write is
/// unchecked). A chunk coordinate whose in-square
/// extent overflows errors before any draw.
///
/// PRODUCTION-CALLED from worldgen `place_cave_vegetation_attempts`
/// (`place_cave_vegetation_attempts`, 188 attempts;
/// module doc wiring 5) — not a six-rule-complete
/// claim; not phone-verified, no cargo in this lane.
pub fn cave_vine_output(
    cx: i32,
    cz: i32,
    rng: &mut LegacyRandom,
    gate: impl Fn(i32, i32, i32) -> bool,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<CaveVinePlacement>, String> {
    let origin = |c: i32, axis: &str| {
        c.checked_mul(16)
            .and_then(|o| o.checked_add(15).map(|_| o))
            .ok_or_else(|| {
                format!("cave vine chunk {axis} {c} overflows")
            })
    };
    let ox = origin(cx, "x")?;
    let oz = origin(cz, "z")?;
    let bounded = |x: i32, y: i32, z: i32| {
        if (MIN_Y..=MIN_Y + 383).contains(&y) {
            block(x, y, z)
        } else {
            Some("obsidian")
        }
    };
    let (y_lo, y_hi) = CAVE_VINE_ROW.y_range;
    let mut out = Vec::new();
    // `(x, z)` columns already claimed by an earlier
    // attempt that placed cells (first wins; at most
    // the chunk's 256 columns, so a linear scan).
    let mut claimed: Vec<(i32, i32)> = Vec::new();
    for _ in 0..CAVE_VINE_ROW.iterations {
        let x = ox + rng.next_int_bound_panic(16);
        let z = oz + rng.next_int_bound_panic(16);
        let y = y_lo + rng.next_int_bound_panic(y_hi - y_lo + 1);
        if !gate(x, y, z) {
            continue;
        }
        let Some(origin) =
            snap_to_ceiling((x, y, z), &bounded)
        else {
            continue;
        };
        if claimed.contains(&(origin.0, origin.2)) {
            continue;
        }
        let outcome =
            horizon_block_column_provider_cells_in(
                &CAVE_VINE_LAYERS, ColumnDirection::Down,
                AllowedPlacement::MatchingBlocks(&[
                    "air", "cave_air", "void_air",
                ]),
                true, origin, rng, &bounded, None, MIN_Y,
                MIN_Y + 383, SEA_LEVEL, 0)?;
        let placements = cave_vine_placements_from_outcome(
            origin, &outcome)?;
        if !placements.is_empty() {
            claimed.push((origin.0, origin.2));
            out.extend(placements);
        }
    }
    Ok(out)
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;

    const ORIGIN: (i32, i32, i32) = (8, 66, 8);

    /// Stone only at the given neighbour offsets of
    /// ORIGIN; air everywhere else.
    fn neighbours<'a>(
        offsets: &'a [(i32, i32, i32)],
    ) -> impl Fn(i32, i32, i32) -> Option<&'static str> + 'a {
        move |x, y, z| {
            let rel = (x - ORIGIN.0, y - ORIGIN.1, z - ORIGIN.2);
            if offsets.contains(&rel) {
                Some("stone")
            } else {
                None
            }
        }
    }

    fn place(
        block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    ) -> HorizonFeatureOutcome {
        horizon_vines_cells(
            ORIGIN, &mut LegacyRandom::new(5), block)
            .expect("vines feature decodes")
    }

    #[test]
    fn east_wall_attaches_east() {
        // The features.rs smoke shape: stone wall east
        // of the origin, grass far below.
        let out = place(|x, y, _z| {
            if x == 9 && y >= 60 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        });
        assert!(out.placed, "{out:?}");
        assert_eq!(out.count("vine"), 1, "{out:?}");
        let cell = &out.final_cells()[0];
        assert_eq!(cell.pos, ORIGIN);
        assert_eq!(vine_face(cell), Some(VineFace::East));
        assert_eq!(vine_direction_bits(cell), Some(2));
    }

    #[test]
    fn priority_up_then_north_south_west_east() {
        // Every neighbour solid: Up wins.
        let all = neighbours(&[
            (0, 1, 0), (0, 0, -1), (0, 0, 1),
            (-1, 0, 0), (1, 0, 0),
        ]);
        let out = place(all);
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::Up));
        assert_eq!(
            vine_direction_bits(&out.final_cells()[0]),
            Some(0));
        // No ceiling: North beats South/West/East.
        let out = place(neighbours(&[
            (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0),
        ]));
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::North));
        assert_eq!(
            vine_direction_bits(&out.final_cells()[0]),
            Some(1));
        // South beats West/East; West beats East.
        let out = place(neighbours(&[
            (0, 0, 1), (-1, 0, 0), (1, 0, 0),
        ]));
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::South));
        assert_eq!(
            vine_direction_bits(&out.final_cells()[0]),
            Some(4));
        let out = place(neighbours(&[(-1, 0, 0), (1, 0, 0)]));
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::West));
        assert_eq!(
            vine_direction_bits(&out.final_cells()[0]),
            Some(8));
    }

    #[test]
    fn ground_below_never_attaches() {
        // Down is not probed: solid ground under an
        // air origin places nothing.
        let out = place(neighbours(&[(0, -1, 0)]));
        assert!(!out.placed, "{out:?}");
        assert!(out.cells.is_empty(), "{out:?}");
        // Air everywhere likewise.
        let out = place(|_, _, _| None);
        assert!(!out.placed && out.cells.is_empty());
    }

    #[test]
    fn occupied_origin_not_replaced() {
        // Origin itself stone (wall east too): the
        // air check refuses before any attachment.
        let out = place(|x, y, z| {
            if (x, y, z) == ORIGIN || x == 9 {
                Some("stone")
            } else {
                None
            }
        });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
    }

    #[test]
    fn leaf_neighbour_does_not_attach_via_adapter() {
        // Pins the features.rs adapter limit in the
        // module doc: leaves are excluded from
        // attachment there, unlike Horizon's
        // shape-based can_attach_to.
        let out = place(|x, _, _| {
            if x == 9 { Some("jungle_leaves") } else { None }
        });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
    }

    #[test]
    fn feature_draws_no_rng() {
        // Vendored VinesFeature::place takes no RNG;
        // the configured entry must leave the caller's
        // stream untouched, placed or not.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_vines_cells(
            ORIGIN, &mut rng, neighbours(&[(1, 0, 0)]))
            .unwrap();
        assert!(out.placed);
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long());
        // Not-placed path draws nothing either.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_vines_cells(
            ORIGIN, &mut rng, |_, _, _| None).unwrap();
        assert!(!out.placed);
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long());
    }

    #[test]
    fn inverted_bounds_error_without_rng() {
        let mut rng = LegacyRandom::new(99);
        let block = neighbours(&[(1, 0, 0)]);
        assert!(horizon_vines_cells_in(
            ORIGIN, &mut rng, &block,
            MIN_Y + 383, MIN_Y, SEA_LEVEL, 0)
            .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long());
    }

    #[test]
    fn explicit_bounds_entry_places_same_vine() {
        let block = neighbours(&[(0, 0, -1)]);
        let out = horizon_vines_cells_in(
            ORIGIN, &mut LegacyRandom::new(5), &block,
            MIN_Y, MIN_Y + 383, SEA_LEVEL, 42)
            .unwrap();
        assert!(out.placed, "{out:?}");
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::North));
    }

    #[test]
    fn face_and_bits_reject_non_single_face_cells() {
        let cell = |name, properties| HorizonPlacedCell {
            pos: ORIGIN, name, properties,
        };
        assert_eq!(vine_face(&cell("stone", vec![])), None);
        // No true face.
        assert_eq!(
            vine_face(&cell("vine", vec![
                ("east", "false"), ("north", "false"),
                ("south", "false"), ("up", "false"),
                ("west", "false"),
            ])),
            None);
        // Two true faces: not Horizon's write, no guess.
        assert_eq!(
            vine_direction_bits(&cell("vine", vec![
                ("east", "true"), ("north", "true"),
            ])),
            None);
        // Prefixed name is not the outcome shape.
        assert_eq!(
            vine_face(&cell("minecraft:vine", vec![
                ("east", "true"),
            ])),
            None);
        // Unknown true property beside a real face,
        // and a duplicated true key: no guess either.
        assert_eq!(
            vine_face(&cell("vine", vec![
                ("east", "true"), ("down", "true"),
            ])),
            None);
        assert_eq!(
            vine_face(&cell("vine", vec![
                ("east", "true"), ("east", "true"),
            ])),
            None);
        // Single hanging face stamps bits 0.
        assert_eq!(
            vine_direction_bits(&cell("vine", vec![
                ("up", "true"), ("east", "false"),
            ])),
            Some(0));
    }

    #[test]
    fn json_and_bedrock_bits_table() {
        // The dispatcher arm keys on exactly this type
        // string; the feature takes no config fields.
        assert_eq!(
            VINES_FEATURE_JSON,
            "{\"type\":\"minecraft:vines\"}");
        // Bedrock bits are a permutation of 1/2/4/8 for
        // the side faces; Up (hanging) is the only 0.
        let mut bits: Vec<i64> = VINE_FACE_PRIORITY
            .iter()
            .map(|face| face.bedrock_bits())
            .collect();
        bits.sort_unstable();
        assert_eq!(bits, [0, 1, 2, 4, 8]);
    }

    #[test]
    fn each_single_neighbour_attaches_that_face() {
        // Table-driven: every probed direction alone
        // places exactly one cell, at the origin, with
        // that face and its Bedrock bits.
        for face in VINE_FACE_PRIORITY {
            let offset = face.neighbour_offset();
            let offsets = [offset];
            let out = place(neighbours(&offsets));
            assert!(out.placed, "{face:?}: {out:?}");
            assert_eq!(out.cells.len(), 1, "{face:?}");
            assert_eq!(out.count("vine"), 1, "{face:?}");
            let cell = &out.final_cells()[0];
            assert_eq!(cell.pos, ORIGIN, "{face:?}");
            assert_eq!(vine_face(cell), Some(face));
            assert_eq!(
                vine_direction_bits(cell),
                Some(face.bedrock_bits()));
        }
    }

    #[test]
    fn air_triple_and_prefixed_names_place() {
        // Origin cave_air / void_air / minecraft:air is
        // still air to the bindings' triple, and a
        // prefixed neighbour name still attaches.
        for origin_name in
            ["cave_air", "void_air", "minecraft:air"]
        {
            let out = place(move |x, y, z| {
                if (x, y, z) == ORIGIN {
                    Some(origin_name)
                } else if x == ORIGIN.0 + 1
                    && (y, z) == (ORIGIN.1, ORIGIN.2)
                {
                    Some("minecraft:stone")
                } else {
                    None
                }
            });
            assert!(out.placed, "{origin_name}: {out:?}");
            assert_eq!(
                vine_face(&out.final_cells()[0]),
                Some(VineFace::East));
        }
        // Water at the origin is not air: no replace.
        let out = place(|x, y, z| {
            if (x, y, z) == ORIGIN {
                Some("water")
            } else if x == ORIGIN.0 + 1 {
                Some("stone")
            } else {
                None
            }
        });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
    }

    #[test]
    fn priority_table_matches_vendored_order() {
        let names: Vec<&str> = VINE_FACE_PRIORITY
            .iter()
            .map(|face| face.property_name())
            .collect();
        assert_eq!(
            names,
            ["up", "north", "south", "west", "east"]);
        for face in VINE_FACE_PRIORITY {
            assert_eq!(
                face.neighbour_offset(),
                match face {
                    VineFace::Up => (0, 1, 0),
                    VineFace::North => (0, 0, -1),
                    VineFace::South => (0, 0, 1),
                    VineFace::West => (-1, 0, 0),
                    VineFace::East => (1, 0, 0),
                });
        }
    }

    #[test]
    fn extreme_and_outside_origin_error_unqueried() {
        // No block query and no RNG draw on any of
        // these: the closure panics if reached.
        let no_query = |_: i32, _: i32, _: i32| {
            panic!("block queried for invalid origin")
        };
        for origin in [
            (i32::MAX, 66, 8), (i32::MIN, 66, 8),
            (8, 66, i32::MAX), (8, 66, i32::MIN),
            (8, MIN_Y - 1, 8), (8, MIN_Y + 384, 8),
        ] {
            let mut rng = LegacyRandom::new(7);
            assert!(horizon_vines_cells(
                origin, &mut rng, no_query).is_err(),
                "{origin:?}");
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(7).next_long());
        }
        // Same through the explicit-bounds entry, with
        // bounds whose top touches the i32 extreme.
        let mut rng = LegacyRandom::new(7);
        assert!(horizon_vines_cells_in(
            (8, i32::MAX, 8), &mut rng, &no_query,
            MIN_Y, i32::MAX, SEA_LEVEL, 0).is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(7).next_long());
    }

    #[test]
    fn boundary_origin_y_places() {
        // Floor and ceiling of the dimension are
        // in-bounds origins (only outside errors).
        let floor = (8, MIN_Y, 8);
        let out = horizon_vines_cells(
            floor, &mut LegacyRandom::new(5),
            |x, y, z| {
                if (x, y, z) == (9, MIN_Y, 8) {
                    Some("stone")
                } else {
                    None
                }
            }).unwrap();
        assert!(out.placed, "{out:?}");
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::East));
        let top = MIN_Y + 383;
        let out = horizon_vines_cells(
            (8, top, 8), &mut LegacyRandom::new(5),
            |x, y, z| {
                if (x, y, z) == (8, top + 1, 8) {
                    Some("stone")
                } else {
                    None
                }
            }).unwrap();
        assert!(out.placed, "{out:?}");
        assert_eq!(
            vine_face(&out.final_cells()[0]),
            Some(VineFace::Up));
    }

    #[test]
    fn non_sturdy_and_unknown_neighbours_pinned() {
        // Adapter pins (module doc): vine / water /
        // fern / grass / prefixed leaves east of the
        // origin never attach through this entry.
        // (Only palette names belong here: a name the
        // palette lacks, e.g. "torch", reads as stone
        // and attaches — pinned as unknown below.)
        for name in [
            "vine", "water", "fern", "short_grass",
            "minecraft:jungle_leaves",
        ] {
            let out = place(move |x, y, z| {
                if (x, y, z) == (9, 66, 8) {
                    Some(name)
                } else {
                    None
                }
            });
            assert!(!out.placed && out.cells.is_empty(),
                    "{name}: {out:?}");
        }
        // Unknown names read as stone in the palette:
        // an unknown neighbour attaches, an unknown
        // origin is non-air and is not replaced.
        // "torch" is a real block but has no palette
        // row, so it takes the same unknown path —
        // despite `is_non_sturdy` listing it, that
        // name check never sees it (read_name already
        // resolved it to "stone").
        for name in ["not_a_real_block", "torch"] {
            let out = place(move |x, y, z| {
                if (x, y, z) == (9, 66, 8) {
                    Some(name)
                } else {
                    None
                }
            });
            assert!(out.placed, "{name}: {out:?}");
            assert_eq!(
                vine_face(&out.final_cells()[0]),
                Some(VineFace::East), "{name}");
        }
        let out = place(|x, y, z| {
            if (x, y, z) == ORIGIN {
                Some("not_a_real_block")
            } else if x == 9 {
                Some("stone")
            } else {
                None
            }
        });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
    }

    #[test]
    fn try_place_vine_typed_surface() {
        // East wall: stamp-ready placement, bits 2.
        let vine = try_place_vine(
            ORIGIN, &mut LegacyRandom::new(5),
            neighbours(&[(1, 0, 0)])).unwrap()
            .expect("east vine places");
        assert_eq!(vine.pos, ORIGIN);
        assert_eq!(vine.face, VineFace::East);
        assert_eq!(vine.bedrock_bits(), 2);
        assert_eq!(VINE_BEDROCK_NAME, "minecraft:vine");
        // Ceiling only: hanging, bits 0.
        let vine = try_place_vine(
            ORIGIN, &mut LegacyRandom::new(5),
            neighbours(&[(0, 1, 0)])).unwrap()
            .expect("hanging vine places");
        assert_eq!(vine.face, VineFace::Up);
        assert_eq!(vine.bedrock_bits(), 0);
        // Ground only / air: Ok(None), nothing to stamp.
        assert_eq!(try_place_vine(
            ORIGIN, &mut LegacyRandom::new(5),
            neighbours(&[(0, -1, 0)])).unwrap(), None);
        assert_eq!(try_place_vine(
            ORIGIN, &mut LegacyRandom::new(5),
            |_, _, _| None).unwrap(), None);
        // Explicit-bounds twin agrees.
        let block = neighbours(&[(0, 0, -1)]);
        let vine = try_place_vine_in(
            ORIGIN, &mut LegacyRandom::new(5), &block,
            MIN_Y, MIN_Y + 383, SEA_LEVEL, 42).unwrap()
            .expect("north vine places");
        assert_eq!(vine.face, VineFace::North);
        assert_eq!(vine.bedrock_bits(), 1);
        // Invalid origin errors, no RNG draw.
        let mut rng = LegacyRandom::new(7);
        assert!(try_place_vine(
            (i32::MAX, 66, 8), &mut rng,
            |_, _, _| None).is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(7).next_long());
    }

    #[test]
    fn placement_from_outcome_refuses_malformed() {
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        let outcome = |placed, cells| {
            HorizonFeatureOutcome { placed, cells }
        };
        // The one shape Horizon writes.
        assert_eq!(
            placement_from_outcome(ORIGIN, &outcome(
                true,
                vec![cell(ORIGIN, "vine",
                          vec![("west", "true")])]))
                .unwrap(),
            Some(VinePlacement {
                pos: ORIGIN, face: VineFace::West }));
        // Clean not-placed.
        assert_eq!(
            placement_from_outcome(
                ORIGIN, &outcome(false, vec![])).unwrap(),
            None);
        // Everything else errors, never guesses:
        // not-placed with writes, placed with zero /
        // two cells, wrong position, non-vine,
        // multi-face.
        for bad in [
            outcome(false, vec![cell(
                ORIGIN, "vine", vec![("east", "true")])]),
            outcome(true, vec![]),
            outcome(true, vec![
                cell(ORIGIN, "vine", vec![("east", "true")]),
                cell(ORIGIN, "vine", vec![("east", "true")]),
            ]),
            outcome(true, vec![cell(
                (9, 66, 8), "vine", vec![("east", "true")])]),
            outcome(true, vec![cell(
                ORIGIN, "stone", vec![])]),
            outcome(true, vec![cell(
                ORIGIN, "vine",
                vec![("east", "true"),
                     ("north", "true")])]),
        ] {
            assert!(
                placement_from_outcome(ORIGIN, &bad)
                    .is_err(),
                "{bad:?}");
        }
    }

    #[test]
    fn jungle_row_and_output() {
        // Row = the features.rs constants, pinned so
        // a silent rate change is visible; the fixup
        // scatter is applied below (module doc).
        assert_eq!(JUNGLE_VINES_ROW.biome_tag, "jungle");
        assert_eq!(JUNGLE_VINES_ROW.iterations, 50);
        assert_eq!(
            JUNGLE_VINES_ROW.iterations,
            VINES_JUNGLE_ITERATIONS);
        assert_eq!(JUNGLE_VINES_ROW.fixup_iterations, 1);
        assert_eq!(JUNGLE_VINES_ROW.fixup_offset, (8, 0, 8));
        // Stone ceiling at y=65, air elsewhere: every
        // attempt anchored at y=64 attaches Up, at the
        // FIXUP-SHIFTED columns (drawn cx=2, cz=-1
        // columns + (8, 0, 8)), seed-deterministic.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            (y == 65).then_some("stone")
        };
        let run = |seed: i64| {
            jungle_vines_output(
                2, -1, &mut LegacyRandom::new(seed),
                |_x, _z| Some(64), ceiling)
                .expect("jungle vines output")
        };
        let placed = run(42);
        assert_eq!(
            placed.len(),
            JUNGLE_VINES_ROW.iterations as usize,
            "{placed:?}");
        assert!(placed.iter().all(|p| p.pos.1 == 64
            && (40..56).contains(&p.pos.0)
            && (-8..8).contains(&p.pos.2)
            && p.face == VineFace::Up
            && p.bedrock_bits() == 0), "{placed:?}");
        // Gate/anchor evaluate at the DRAWN column:
        // an anchor accepting only drawn chunk columns
        // still places, shifted outside them.
        let gated = jungle_vines_output(
            2, -1, &mut LegacyRandom::new(42),
            |x, z| ((32..48).contains(&x)
                && (-16..0).contains(&z)).then_some(64),
            ceiling).expect("drawn-gate output");
        assert_eq!(gated, placed);
        assert_eq!(placed, run(42));
        // The anchor y is the origin, not the drawn y:
        // anchored one cell lower, nothing attaches
        // (ceiling is two cells up, no side support).
        assert!(jungle_vines_output(
            2, -1, &mut LegacyRandom::new(42),
            |_x, _z| Some(63), ceiling)
            .expect("low anchor output").is_empty());
        // Gate rejects every column: no output.
        assert!(jungle_vines_output(
            2, -1, &mut LegacyRandom::new(42),
            |_x, _z| None, ceiling)
            .expect("gated output").is_empty());
        // Anchor outside overworld bounds errors
        // (stamp nothing), as does a chunk coordinate
        // whose origin overflows.
        assert!(jungle_vines_output(
            2, -1, &mut LegacyRandom::new(42),
            |_x, _z| Some(MIN_Y - 1), ceiling).is_err());
        assert!(jungle_vines_output(
            i32::MAX, 0, &mut LegacyRandom::new(42),
            |_x, _z| Some(64), ceiling).is_err());
    }

    #[test]
    fn jungle_output_horizontal_faces() {
        // Horizontal faces through the production
        // jungle path (`jungle_vines_output` ->
        // `decoration_vines_attempts` ->
        // `try_place_vine`), which the ceiling test
        // above never reaches: stone stripes on every
        // x % 4 == 0 / z % 4 == 0 column (all heights,
        // so no Up support at an air origin), anchor
        // y = 64, chunk (0, 0) so origins land at the
        // fixup-shifted x/z in 8..24. Every placement
        // must attach horizontally to a stripe column
        // in priority order, with that face's Bedrock
        // bits, and all four faces must occur (seed
        // 42 draws each; a reader that does not cover
        // the shifted origins + neighbours — module
        // doc wiring 4, snapshot margin 9 — would
        // instead reject most origins and invent
        // East/South faces at its clipped edge).
        let stripe = |x: i32, z: i32| {
            x.rem_euclid(4) == 0 || z.rem_euclid(4) == 0
        };
        let placed = jungle_vines_output(
            0, 0, &mut LegacyRandom::new(42),
            |_x, _z| Some(64),
            |x, _y, z| stripe(x, z).then_some("stone"))
            .expect("jungle horizontal output");
        assert!(!placed.is_empty(), "no jungle vines");
        for face in [VineFace::North, VineFace::South,
                     VineFace::West, VineFace::East] {
            assert!(placed.iter().any(|p| p.face == face),
                    "no {face:?} jungle vine: {placed:?}");
        }
        for p in &placed {
            assert_eq!(p.pos.1, 64, "{p:?}");
            assert!((8..24).contains(&p.pos.0)
                && (8..24).contains(&p.pos.2), "{p:?}");
            assert!(!stripe(p.pos.0, p.pos.2), "{p:?}");
            // The claimed face's neighbour is stripe
            // stone; every higher-priority horizontal
            // neighbour is air (Up is air by the
            // stripe shape at an air origin).
            let mut claimed = false;
            for face in VINE_FACE_PRIORITY {
                if face == VineFace::Up {
                    continue;
                }
                let (dx, _dy, dz) =
                    face.neighbour_offset();
                let support =
                    stripe(p.pos.0 + dx, p.pos.2 + dz);
                if face == p.face {
                    assert!(support, "{p:?}");
                    claimed = true;
                } else if !claimed {
                    assert!(!support,
                            "{p:?} vs priority {face:?}");
                }
            }
            assert!(claimed, "{p:?}");
            assert_eq!(p.bedrock_bits(), match p.face {
                VineFace::North => 1,
                VineFace::East => 2,
                VineFace::South => 4,
                VineFace::West => 8,
                VineFace::Up => 0,
            }, "{p:?}");
            assert_ne!(p.face, VineFace::Up, "{p:?}");
        }
    }

    #[test]
    fn cave_vine_row_and_output() {
        // Row = transcribed BDS values, pinned.
        assert_eq!(CAVE_VINE_ROW.biome_tag, "lush_caves");
        assert_eq!(CAVE_VINE_ROW.iterations, 188);
        assert_eq!(CAVE_VINE_ROW.y_range, (-64, 256));
        assert_eq!(CAVE_VINE_ROW.snap_search_range, 12);
        // Stone ceiling at y=65 over a deep air shaft:
        // attempts drawn at y in 53..=64 snap to 64
        // and hang a column; every column is body
        // cells (plain/berry body names, no age) over
        // exactly one head (age 17..=25) at its
        // bottom, contiguous downward from y=64.
        let shaft = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        let run = |seed: i64| {
            cave_vine_output(
                0, 0, &mut LegacyRandom::new(seed),
                |_, _, _| true, shaft)
                .expect("cave vine output")
        };
        let placed = run(42);
        assert!(!placed.is_empty(), "no cave vines placed");
        assert_eq!(placed, run(42), "seed-deterministic");
        let heads: Vec<_> = placed.iter()
            .filter(|p| p.age.is_some()).collect();
        assert!(!heads.is_empty(), "{placed:?}");
        for p in &placed {
            assert!((0..16).contains(&p.pos.0)
                && (0..16).contains(&p.pos.2)
                && (52..=64).contains(&p.pos.1),
                "{p:?}");
            match p.age {
                Some(age) => {
                    assert!((17..=25).contains(&age), "{p:?}");
                    assert!(matches!(p.bedrock_name,
                        "minecraft:cave_vines"
                        | "minecraft:cave_vines_head_with_berries"),
                        "{p:?}");
                }
                None => assert!(matches!(p.bedrock_name,
                    "minecraft:cave_vines"
                    | "minecraft:cave_vines_body_with_berries"),
                    "{p:?}"),
            }
        }
        // Gate rejects everything: no output. Solid
        // everywhere: snap fails, no output. Chunk
        // overflow errors before any draw.
        assert!(cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |_, _, _| false, shaft).unwrap().is_empty());
        assert!(cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |_, _, _| true, |_, _, _| Some("stone"))
            .unwrap().is_empty());
        let mut rng = LegacyRandom::new(7);
        assert!(cave_vine_output(
            i32::MAX, 0, &mut rng, |_, _, _| true, shaft)
            .is_err());
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(7).next_long());
    }

    #[test]
    fn cave_vine_snap_and_truncation() {
        // Snap: drawn air 5 below the ceiling snaps
        // up; 13 below is out of range; a leaf
        // ceiling does not support; solid origin
        // fails immediately.
        let ceil = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        assert_eq!(snap_to_ceiling((8, 60, 8), &ceil),
                   Some((8, 64, 8)));
        assert_eq!(snap_to_ceiling((8, 52, 8), &ceil),
                   Some((8, 64, 8)));
        assert_eq!(snap_to_ceiling((8, 51, 8), &ceil), None);
        assert_eq!(snap_to_ceiling((8, 65, 8), &ceil), None);
        let leaves = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("jungle_leaves")
        };
        assert_eq!(snap_to_ceiling((8, 64, 8), &leaves),
                   None);
        // Floor 3 below the snapped origin truncates
        // the column to at most 3 cells, head (age)
        // still last/lowest: prioritize_tip.
        let shallow = |_x: i32, y: i32, _z: i32| {
            (y >= 65 || y <= 61).then_some("stone")
        };
        let placed = cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |_, y, _| (53..=64).contains(&y), shallow)
            .expect("shallow cave vine output");
        assert!(!placed.is_empty(), "no shallow columns");
        assert!(placed.iter().all(|p| p.pos.1 > 61
            && p.pos.1 <= 64), "{placed:?}");
        // Named air variants scan like `None`, and a
        // non-support ceiling stops the scan instead
        // of snapping through it to stone above.
        let named_air = |_x: i32, y: i32, _z: i32| {
            if y >= 65 { Some("minecraft:stone") }
            else { Some("cave_air") }
        };
        assert_eq!(snap_to_ceiling((8, 60, 8), &named_air),
                   Some((8, 64, 8)));
        let leaf_then_stone = |_x: i32, y: i32, _z: i32| {
            match y {
                65 => Some("jungle_leaves"),
                66.. => Some("stone"),
                _ => None,
            }
        };
        assert_eq!(
            snap_to_ceiling((8, 64, 8), &leaf_then_stone),
            None);
        // Non-sturdy ceilings never support the snap
        // (mirror of features.rs `is_non_sturdy`):
        // the old short denylist read every one of
        // these named cells as a solid ceiling.
        for ceiling in ["water", "spore_blossom",
                        "cave_vines_head_with_berries",
                        "minecraft:vine", "torch",
                        "twisting_vines", "weeping_vines",
                        "big_dripleaf", "azalea",
                        "snow_layer", "red_carpet",
                        "oak_sapling", "ladder", "cobweb",
                        "bamboo", "kelp", "reeds",
                        "dandelion", "oak_door",
                        "stone_button", "minecraft:torch",
                        "jungle_leaves[persistent=true]"] {
            let block = move |_x: i32, y: i32, _z: i32| {
                (y >= 65).then_some(ceiling)
            };
            assert_eq!(snap_to_ceiling((8, 64, 8), &block),
                       None, "{ceiling}");
        }
    }

    #[test]
    fn cave_vine_snap_sturdy_ceilings_still_support() {
        // Full-cube / sturdy-face ceilings keep
        // snapping, including state-suffixed and
        // prefixed spellings; unknown names stay
        // the conservative sturdy obstacle.
        for ceiling in ["stone", "moss_block", "clay",
                        "dirt", "minecraft:stone",
                        "stone[foo=bar]", "oak_log",
                        "oak_trapdoor", "not_a_real_block"] {
            let block = move |_x: i32, y: i32, _z: i32| {
                (y >= 65).then_some(ceiling)
            };
            assert_eq!(
                snap_to_ceiling((8, 64, 8), &block),
                Some((8, 64, 8)), "{ceiling}");
            assert!(ceiling_supports_cave_vine(
                ceiling.strip_prefix("minecraft:")
                    .unwrap_or(ceiling)
                    .split('[').next().unwrap()),
                "{ceiling}");
        }
    }

    #[test]
    fn cave_vine_converter_refuses_malformed() {
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        let outcome = |placed, cells| {
            HorizonFeatureOutcome { placed, cells }
        };
        let origin = (8, 64, 8);
        // Write order in, top-down out even though
        // final_cells sorts head-first: body over head.
        let placed = cave_vine_placements_from_outcome(
            origin, &outcome(true, vec![
                cell((8, 64, 8), "cave_vines_plant",
                     vec![("berries", "true")]),
                cell((8, 63, 8), "cave_vines",
                     vec![("age", "20"),
                          ("berries", "false")]),
            ])).unwrap();
        assert_eq!(placed, [
            CaveVinePlacement {
                pos: (8, 64, 8),
                bedrock_name:
                    "minecraft:cave_vines_body_with_berries",
                age: None },
            CaveVinePlacement {
                pos: (8, 63, 8),
                bedrock_name: "minecraft:cave_vines",
                age: Some(20) },
        ]);
        // Head-only column and truncation-to-zero.
        assert_eq!(cave_vine_placements_from_outcome(
            origin, &outcome(true, vec![
                cell(origin, "cave_vines",
                     vec![("age", "17"),
                          ("berries", "true")]),
            ])).unwrap()[0].bedrock_name,
            "minecraft:cave_vines_head_with_berries");
        assert!(cave_vine_placements_from_outcome(
            origin, &outcome(true, vec![])).unwrap()
            .is_empty());
        assert!(cave_vine_placements_from_outcome(
            origin, &outcome(false, vec![])).unwrap()
            .is_empty());
        // Everything else errors, never guesses:
        // not-placed writes, duplicate position, gap,
        // body as lowest cell, head above body,
        // missing/unparseable/out-of-range age, extra
        // or duplicated properties, >13 cells.
        let body = |y| cell((8, y, 8), "cave_vines_plant",
                            vec![("berries", "false")]);
        let head = |y, age| cell(
            (8, y, 8), "cave_vines",
            vec![("age", age), ("berries", "false")]);
        // Age 26 (BDS max) clamp-accepts, stamped 25.
        assert_eq!(cave_vine_placements_from_outcome(
            origin, &outcome(true, vec![head(64, "26")]))
            .unwrap()[0].age, Some(25));
        for bad in [
            outcome(false, vec![head(64, "20")]),
            outcome(true, vec![head(64, "20"),
                               head(64, "21")]),
            outcome(true, vec![body(64), head(62, "20")]),
            outcome(true, vec![body(64), body(63)]),
            outcome(true, vec![head(64, "20"), body(63)]),
            outcome(true, vec![cell(
                origin, "cave_vines",
                vec![("berries", "false")])]),
            outcome(true, vec![head(64, "old")]),
            outcome(true, vec![head(64, "27")]),
            outcome(true, vec![cell(
                origin, "cave_vines",
                vec![("age", "20"), ("berries", "false"),
                     ("waterlogged", "false")])]),
            outcome(true, vec![cell(
                origin, "cave_vines_plant",
                vec![("berries", "false"),
                     ("berries", "true")])]),
            outcome(true, (0..13).map(|i| body(64 - i))
                .chain([head(51, "20")]).collect()),
            outcome(true, vec![head(63, "20")]),
        ] {
            assert!(cave_vine_placements_from_outcome(
                origin, &bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn cave_vine_floor_truncation_and_chunk_extent() {
        // Ceiling at y=-54, air shaft to below the
        // dimension floor: columns truncate at MIN_Y,
        // never write below it, head still lowest.
        let deep = |_x: i32, y: i32, _z: i32| {
            (y >= -54).then_some("stone")
        };
        let placed = cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |_, y, _| (-67..=-55).contains(&y), deep)
            .expect("deep cave vine output");
        assert!(!placed.is_empty(), "no deep columns");
        assert!(placed.iter().all(|p| p.pos.1 >= MIN_Y),
                "{placed:?}");
        // Top-down per column: cells descend
        // contiguously from the snapped origin until
        // the age-carrying head ends the column.
        let mut expect_y = None;
        for cell in &placed {
            match expect_y {
                None => assert_eq!(cell.pos.1, -55, "{cell:?}"),
                Some(y) => assert_eq!(cell.pos.1, y, "{cell:?}"),
            }
            expect_y = cell.age.is_none()
                .then_some(cell.pos.1 - 1);
        }
        assert_eq!(expect_y, None, "unterminated column");
        // Chunk extent overflow errors before any
        // RNG draw. (134_217_727 / -134_217_728 are
        // NOT overflow: their extents end exactly at
        // i32::MAX / start at i32::MIN; those chunks
        // only fail later in the dispatcher edge
        // margin, after draws.)
        for (cx, cz) in [(134_217_728, 0), (0, 134_217_728),
                         (-134_217_729, 0), (0, -134_217_729)] {
            let mut rng = LegacyRandom::new(7);
            assert!(cave_vine_output(
                cx, cz, &mut rng, |_, _, _| true, deep)
                .is_err(), "{cx},{cz}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(7).next_long());
        }
    }

    #[test]
    fn cave_vine_column_first_wins_across_attempts() {
        use std::cell::{Cell, RefCell};
        use std::collections::HashSet;
        // Stone layer every 16 y (rem_euclid 15), air
        // elsewhere; the gate admits only drawn y
        // with rem_euclid 2..=14, so every gated
        // attempt snaps to rem_euclid 14 under a stone
        // layer and places a non-empty column (13
        // cells reach only rem_euclid 2, above the
        // next layer). ~13/16 of the 188 attempts
        // gate in over 256 columns, so same-column
        // repeats are plentiful.
        let layered = |_x: i32, y: i32, _z: i32| {
            (y.rem_euclid(16) == 15).then_some("stone")
        };
        let gated = |y: i32| {
            (2..=14).contains(&y.rem_euclid(16))
        };
        let placed = cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |_, y, _| gated(y), layered)
            .expect("layered cave vine output");
        assert!(!placed.is_empty(), "no columns placed");
        // One column per (x, z): heads (age carriers)
        // never repeat a column, and no position is
        // written twice.
        let mut head_columns = HashSet::new();
        let mut positions = HashSet::new();
        for cell in &placed {
            assert!(positions.insert(cell.pos),
                    "duplicate position {cell:?}");
            if cell.age.is_some() {
                assert!(head_columns
                            .insert((cell.pos.0, cell.pos.2)),
                        "second column in {cell:?}");
            }
        }
        // First wins, exactly: a mirror run whose
        // gate admits only the first gated attempt
        // per (x, z) column (rejecting repeats before
        // any provider draw, as the dedup does) must
        // reproduce the full output cell for cell —
        // a last-wins or cell-level merge would keep
        // later columns / cells and diverge. The
        // repeat count proves the mirror actually
        // rejected same-column attempts.
        let seen = RefCell::new(HashSet::new());
        let repeats = Cell::new(0);
        let mirror = cave_vine_output(
            0, 0, &mut LegacyRandom::new(42),
            |x, y, z| {
                if !gated(y) {
                    return false;
                }
                if seen.borrow_mut().insert((x, z)) {
                    true
                } else {
                    repeats.set(repeats.get() + 1);
                    false
                }
            },
            layered)
            .expect("mirror cave vine output");
        assert!(repeats.get() > 0,
                "no same-column repeat exercised");
        assert_eq!(placed, mirror, "first column wins");
    }

    #[test]
    fn cave_vine_berries_ratio_and_age_clamp() {
        // Deterministic (exhaustive, no RNG sampling):
        // the 4:1 berries weights live in
        // block_column's CAVE_VINE_LAYERS (false w4,
        // true w1, both layers; exact JSON pinned
        // there). What this file owns is that the
        // converter preserves that ratio untouched —
        // no re-roll, filter, or age coupling — and
        // that the age clamp (drawn 17..=26, stamped
        // min(age, 25)) never flips a berries name.
        let origin = (8, 64, 8);
        let convert = |cells| {
            cave_vine_placements_from_outcome(
                origin,
                &HorizonFeatureOutcome {
                    placed: true,
                    cells,
                })
            .expect("well-formed cave vine column")
        };
        let head = |age, berries| HorizonPlacedCell {
            pos: origin,
            name: "cave_vines",
            properties: vec![
                ("age", age), ("berries", berries)],
        };
        // Every drawn age x both berries values:
        // name depends on berries alone (26 included),
        // stamped age is min(drawn, 25), so the
        // stamped tally over the 10 equally likely
        // drawn ages is 17..=24 once each, 25 twice.
        const AGES: [&str; 10] = [
            "17", "18", "19", "20", "21",
            "22", "23", "24", "25", "26",
        ];
        for (berries, name) in [
            ("false", "minecraft:cave_vines"),
            ("true",
             "minecraft:cave_vines_head_with_berries"),
        ] {
            let mut tally = [0; 9];
            for (i, age) in AGES.iter().enumerate() {
                let placed =
                    convert(vec![head(*age, berries)]);
                assert_eq!(placed.len(), 1);
                assert_eq!(placed[0].bedrock_name, name,
                           "age {age} berries {berries}");
                let stamped = placed[0].age
                    .expect("head carries stamped age");
                assert_eq!(stamped,
                           (17 + i as i32).min(25),
                           "age {age} berries {berries}");
                tally[(stamped - 17) as usize] += 1;
            }
            assert_eq!(tally, [1, 1, 1, 1, 1, 1, 1, 1, 2],
                       "berries {berries}");
        }
        // Ratio preservation at the drawn 4:1 mix:
        // 4 berry-less + 1 berry column, each body
        // over a head drawn at the clamp edge (26).
        // Output must stay exactly 4:1 plain:with-
        // berries per layer, every head stamped 25.
        let column = |berries| {
            convert(vec![
                HorizonPlacedCell {
                    pos: origin,
                    name: "cave_vines_plant",
                    properties: vec![
                        ("berries", berries)],
                },
                HorizonPlacedCell {
                    pos: (8, 63, 8),
                    name: "cave_vines",
                    properties: vec![
                        ("age", "26"),
                        ("berries", berries)],
                },
            ])
        };
        let mut plain_body = 0;
        let mut berry_body = 0;
        let mut plain_head = 0;
        let mut berry_head = 0;
        for berries in
            ["false", "false", "false", "false", "true"]
        {
            for cell in column(berries) {
                match (cell.bedrock_name, cell.age) {
                    ("minecraft:cave_vines", None) =>
                        plain_body += 1,
                    ("minecraft:cave_vines_body_with_berries",
                     None) => berry_body += 1,
                    ("minecraft:cave_vines", Some(25)) =>
                        plain_head += 1,
                    ("minecraft:cave_vines_head_with_berries",
                     Some(25)) => berry_head += 1,
                    _ => panic!("unexpected cell {cell:?}"),
                }
            }
        }
        assert_eq!((plain_body, berry_body), (4, 1));
        assert_eq!((plain_head, berry_head), (4, 1));
    }
}
