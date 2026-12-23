//! live48 lane: underwater / mangrove disks
//! (`minecraft:disk`: vanilla `disk_sand`, `disk_clay`,
//! `disk_gravel`, `disk_grass`) via Horizon's own vendored
//! feature — LIVE-wired, NOT BDS/phone-verified and NOT
//! vanilla-count-proven.
//!
//! Production callers (re-grep 2026-12-16 G2): worldgen
//! underwater site calls
//! `features::horizon_underwater_disk_placement_on` and
//! the mangrove site
//! `features::horizon_mangrove_disk_placement_on`
//! (features wrappers delegate here); both placements go
//! through worldgen `stamp_disk_placement`, which stamps
//! cells via `stamp_feature_outcome` and queues the
//! recorded postprocessing marks via
//! `apply_feature_side_effects` (bounds-filtered). The
//! gated entries apply the dry-origin / mangrove-origin
//! biome filter before any radius draw. Snapshot readers
//! call this module's gate/overlay helpers
//! (`underwater_column_gated`, `mangrove_column_gated`,
//! `underwater_overlay_name`, `mangrove_overlay_name`);
//! the former inline worldgen duplicates are deleted.
//! Local disk bodies are deleted; no local radius/target
//! walk remains. On placement `Err` nothing stamps or
//! queues and the error is logged.
//!
//! Dead surface removed (W6): `DiskKind::bedrock_name`,
//! `DiskPlacement::take_postprocessing` and the
//! `DiskTerrain::{config,origin}` getters had zero
//! production callers (live stamp prefixes the short
//! cell name; marks drain only via `into_effects`).
//! Dead public surface demoted (2026-12-16 G2
//! supervisor): plain cells entries
//! (`horizon_disk_cells_in` / `horizon_disk_cells` /
//! `horizon_disk_cells_on`) are test-only
//! (`g2-tests` + features `core-tests`); internal-only
//! helpers are private, the rest `pub(crate)` — the
//! only production
//! entries are the two gated placements, reached via
//! the features wrappers. Reconstruction helpers
//! (`disk_postprocessing_cells` /
//! `DiskTerrain::postprocessing_cells`) stay as the
//! internal cross-check inside the with-effects
//! entries, not caller-ready surface.
//!
//! Vendored body: `crates/horizon-world/src/worldgen/
//! disk.rs` (168 lines) `DiskFeature::place`: samples the
//! radius from the configured `IntProvider` first (one
//! draw on the caller's stream), then visits the
//! `(2r+1) x (2r+1)` square, keeps the circle
//! `dx*dx + dz*dz <= r*r`, and in each column scans
//! `y = origin.y + half_height` down to
//! `origin.y - half_height` inclusive, writing the
//! provider state (flags 2) wherever the configured
//! `target` predicate matches; the first written cell of
//! each contiguous run also marks up to two non-air
//! cells above it for postprocessing. Returns whether
//! anything was written. None of that walk, radius draw
//! or target test is reimplemented here.
//!
//! Real API used (read, not guessed):
//! `crate::features::horizon_configured_feature_cells_in`
//! decodes the configured-feature JSON through Horizon's
//! public dispatcher `horizon_world::worldgen::
//! feature_graph::FeatureDefinition::
//! from_json_with_blocks`, whose `"minecraft:disk"` arm
//! calls `DiskFeature::decode`, then
//! `FeatureDefinition::place` runs `DiskFeature::place`
//! over the features.rs veg-palette world adapter
//! (palette carries `dirt`, `grass_block`, `clay`,
//! `sand`, `gravel`, `mud`, `water`). Direct
//! `DiskFeature::from_json` is not used because it needs
//! `FeatureBlockBindings` with `simple_blocks` bound,
//! which only the features.rs palette builder constructs;
//! going through its public entry is the supported
//! boundary, exactly like the sibling block_pile lane.
//! Decode bounds enforced by the vendored code and
//! pre-validated here before any RNG draw: radius
//! provider within `0..=8`, `half_height` within `0..=4`.
//!
//! Honest limits / caller deviations from vanilla:
//! - Postprocessing marks ARE consumed: recorded marks
//!   (actual adapter effects, cross-checked against the
//!   reconstruction) queue via `apply_feature_side_
//!   effects`. Plain cells entries discard marks by
//!   contract and error on any non-mark effect lane.
//! - Underwater attempts: count ([`DiskKind::attempts`])
//!   + in_square on `feature_rng`, gated on any column
//!   in the chunk having water and on the centre floor
//!   being below `SEA_LEVEL - 1`; kind selection is
//!   per origin column (2026-12-16): a swamp/mangrove
//!   origin column gets clay only, any other origin
//!   sand+clay+gravel — no chunk-centre biome vote. Radius draws from
//!   `feature_rng` (stream moved vs the deleted local
//!   PyRandom draw, by design).
//! - Snapshot readers (2026-12-16): dry/gated columns
//!   answer non-target stone, overlay cells answer
//!   only a whitelist (else stone), and every other
//!   cell answers the exact staged terrain via
//!   worldgen `terrain_block_name` (filler depth,
//!   clay bands, strata, deepslate) — the old
//!   top/filler/stone approximation is deleted.
//!   Cave-air / density solidity below the surface is
//!   still not consulted (terrain authority, not the
//!   carved chunk).
//! - Mangrove grass: ONE attempt per chunk, gated on
//!   the ORIGIN column being mangrove swamp (no
//!   chunk-centre gate; a non-mangrove origin draws no
//!   radius); pass 4 pins the
//!   caller's per-column gate and overlay whitelist as
//!   tested helpers ([`mangrove_column_gated`],
//!   [`mangrove_overlay_name`], and the underwater pair)
//!   plus [`mangrove_origin_ok`], applied by the gated
//!   entry: a gated origin column places nothing.
//!   The gated entry
//!   [`horizon_mangrove_disk_placement_on`] now makes
//!   that filter structural: it takes the ORIGIN
//!   column's biome/height (not the chunk centre's —
//!   the old parameter names invited passing the
//!   already-gated centre, making the gate a no-op)
//!   and returns an empty placement without drawing
//!   the radius when gated, matching
//!   biome-filter-before-configured-feature order.
//!   [`horizon_underwater_disk_placement_on`] does the
//!   same for the dry-origin gate and rejects the
//!   Grass kind. Both are the live worldgen entries;
//!   the mangrove gate changed payloads/goldens (gated
//!   attempts stop converting neighbours and stop
//!   consuming the radius draw), golden re-pin from
//!   printed actuals owed in TEST.
//!   Its x/z still draw
//!   from the PyRandom `rng.randint(0, 15)` stream (not
//!   `placed_positions`/`feature_rng` as originally
//!   prescribed here), there is no centre-height skip,
//!   and the per-column gate (non-mangrove or submerged
//!   column -> stone) lives in the snapshot reader, with
//!   the same top/filler/stone terrain approximation and
//!   a mud/dirt/grass_block overlay whitelist. The
//!   deleted local second conversion (filler mud/dirt ->
//!   dirt) has no counterpart in a single disk feature
//!   and stays dropped; the disk converts mud/dirt
//!   through `half_height = 1` to grass_block instead.
//! - Origin is the disk centre at floor level
//!   (`height_at` of the centre column). Returned cells
//!   carry the Java short name (`sand`, `clay`,
//!   `gravel`, `grass_block`). Nothing here picks
//!   positions or gates biomes — that stays the caller's.
//!
//! Presets mirror the deleted local table (sand x3
//! radius 2..=6 half 2, clay x1 radius 2..=3 half 1,
//! gravel x1 radius 2..=5 half 2; targets clay:
//! dirt/clay, sand and gravel: dirt/grass_block; grass
//! radius 2..=6 half 1, targets mud/dirt), so wiring
//! changed the body/radius stream to Horizon's, not the
//! table. These values are inherited, not re-derived
//! from BDS/datapack data in this lane.
//!
//! Golden / BDS honesty: wiring moved chunk payloads
//! (radius stream, mangrove filler conversion dropped,
//! top/filler-only reader, mangrove origin gate).
//! Golden hashes must be re-pinned from printed actuals
//! in TEST; this lane ran no cargo and re-pinned
//! nothing, so no golden pass is claimed. A BDS diff for all four disks
//! (counts, radius, converted depth on real floors) and
//! a phone check are still owed; do not claim vanilla
//! counts, depth or distribution from this file.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::features::{
    horizon_configured_feature_cells_in_with_effects,
    HorizonFeatureOutcome, HorizonFeatureSideEffects,
    LegacyRandom, SEA_LEVEL,
};
use crate::worldgen::{MAX_Y, MIN_Y};
use horizon_world::worldgen::disk::{
    contains_column, half_height_valid, radius_bounds_valid, read_bounds, MAX_HALF_HEIGHT,
    MAX_RADIUS, POSTPROCESSING_ABOVE,
};

/// One configured disk: provider block, target blocks
/// (short names), uniform radius range and half height,
/// exactly the fields `DiskFeature::decode` reads.
/// Validated by [`disk_feature_json`] before any RNG
/// draw (vendored bounds: radius within `0..=8`,
/// half_height within `0..=4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DiskConfig {
    pub(crate) provider: &'static str,
    pub(crate) targets: &'static [&'static str],
    pub(crate) radius: (i32, i32),
    pub(crate) half_height: i32,
}

/// The four vanilla disks the local worldgen table
/// places today (see module doc for provenance).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiskKind {
    Sand,
    Clay,
    Gravel,
    Grass,
}

impl DiskKind {
    /// Configured-feature values for this disk.
    pub(crate) fn config(self) -> DiskConfig {
        match self {
            DiskKind::Sand => DiskConfig {
                provider: "sand",
                targets: &["dirt", "grass_block"],
                radius: (2, 6),
                half_height: 2,
            },
            DiskKind::Clay => DiskConfig {
                provider: "clay",
                targets: &["dirt", "clay"],
                radius: (2, 3),
                half_height: 1,
            },
            DiskKind::Gravel => DiskConfig {
                provider: "gravel",
                targets: &["dirt", "grass_block"],
                radius: (2, 5),
                half_height: 2,
            },
            DiskKind::Grass => DiskConfig {
                provider: "grass_block",
                targets: &["mud", "dirt"],
                radius: (2, 6),
                half_height: 1,
            },
        }
    }

    /// Placed-feature attempts per chunk in the current
    /// local table (sand x3, the rest x1); placement
    /// modifiers and biome gates stay the caller's.
    pub(crate) fn attempts(self) -> i32 {
        match self {
            DiskKind::Sand => 3,
            DiskKind::Clay | DiskKind::Gravel
            | DiskKind::Grass => 1,
        }
    }
}

/// Short block name safe to interpolate into configured-
/// feature JSON (same rule as features.rs
/// `veg_valid_name`: no quotes/braces/namespace
/// injection). Validated before any RNG draw, so a bad
/// name consumes no stream.
fn valid_name(name: &str) -> bool {
    // Short Java block name: starts with a letter, no
    // empty `/` segment, no trailing slash — anything
    // else could only miss the veg palette at decode
    // time, after the caller already captured terrain.
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_lowercase())
        && !name.ends_with('/')
        && !name.contains("//")
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'/')
        })
}

/// Configured-feature JSON for one disk, the shape
/// vanilla `disk_*` features use and
/// `DiskFeature::decode` requires (`state_provider`,
/// `target`, `radius`, `half_height`). `Err` on an
/// unsafe name, empty targets, or radius/half-height
/// outside the vendored decode bounds — before any RNG
/// draw. A name outside the features.rs veg palette
/// decodes with Horizon's error at placement time
/// instead.
fn disk_feature_json(
    config: DiskConfig,
) -> Result<String, String> {
    if !valid_name(config.provider) {
        return Err(format!(
            "invalid disk provider {:?}",
            config.provider
        ));
    }
    if config.targets.is_empty()
        || !config.targets.iter().all(|t| valid_name(t))
    {
        return Err(format!(
            "invalid disk targets {:?}",
            config.targets
        ));
    }
    let (lo, hi) = config.radius;
    if !radius_bounds_valid([lo, hi]) {
        return Err(format!(
            "disk radius {lo}..={hi} outside 0..={MAX_RADIUS}"
        ));
    }
    if !half_height_valid(config.half_height) {
        return Err(format!(
            "disk half_height {} outside 0..={MAX_HALF_HEIGHT}",
            config.half_height
        ));
    }
    let targets = config
        .targets
        .iter()
        .map(|t| format!("\"minecraft:{t}\""))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        "{{\"type\":\"minecraft:disk\",\
         \"state_provider\":{{\"type\":\"minecraft:simple\",\
         \"state\":{{\"id\":\"minecraft:{}\"}}}} ,\
         \"target\":{{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":[{targets}]}},\
         \"radius\":{{\"type\":\"minecraft:uniform\",\
         \"min_inclusive\":{lo},\"max_inclusive\":{hi}}},\
         \"half_height\":{}}}",
        config.provider, config.half_height
    ))
}

/// Terrain snapshot over one disk's bounding box, for
/// callers whose block reader needs `&mut` state (the
/// worldgen `Gen`) while the feature reader is
/// `&dyn Fn`. Captures exactly the cells Horizon's
/// disk can read for `config` at `origin`: the
/// max-radius square, `origin.y - half_height` up to
/// `origin.y + half_height + 2` (the scan plus
/// `mark_above`'s two reads). Cells outside the
/// snapshot read as air; capture with the same config
/// and origin you place with. Capture runs BEFORE
/// [`disk_feature_json`] validation in the live caller,
/// so the box is clamped to the vendored decode bounds
/// (radius `0..=8`, half_height `0..=4`) and built with
/// saturating arithmetic: an invalid config or extreme
/// origin captures a bounded box instead of overflowing
/// or allocating without limit, and placement then
/// errors on the invalid config before any RNG draw.
/// The reader supplied here
/// is where caller gates live (dry-shore / biome
/// columns answering non-target stone, overlay cells
/// answering their stamped name — see module doc).
pub(crate) struct DiskTerrain {
    config: DiskConfig,
    origin: (i32, i32, i32),
    cells: HashMap<(i32, i32, i32), Option<&'static str>>,
}

impl DiskTerrain {
    pub(crate) fn capture<F>(
        config: DiskConfig,
        origin: (i32, i32, i32),
        mut read: F,
    ) -> Self
    where
        F: FnMut(i32, i32, i32) -> Option<&'static str>,
    {
        // The read box (clamped/saturating) is single-owned by the
        // vendored disk module; capture exactly that box.
        let (lo, hi) = read_bounds(
            [origin.0, origin.1, origin.2],
            config.radius.1,
            config.half_height,
        );
        let mut cells = HashMap::with_capacity(
            (hi[0] - lo[0] + 1) as usize
                * (hi[1] - lo[1] + 1) as usize
                * (hi[2] - lo[2] + 1) as usize,
        );
        for x in lo[0]..=hi[0] {
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    cells.insert((x, y, z), read(x, y, z));
                }
            }
        }
        Self { config, origin, cells }
    }

    /// Whether this snapshot was captured for exactly
    /// `kind` at `origin`. [`horizon_disk_cells_on`]
    /// refuses a mismatch instead of silently placing
    /// against a snapshot of somewhere else (every read
    /// outside the captured box answers air, so a stale
    /// or swapped snapshot would otherwise convert
    /// nothing — or the wrong columns — with no error).
    fn matches(
        &self,
        kind: DiskKind,
        origin: (i32, i32, i32),
    ) -> bool {
        self.config == kind.config()
            && self.origin == origin
    }

    /// Snapshot read for the feature adapter: short or
    /// `minecraft:`-prefixed name, `None` = air.
    fn block(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<&'static str> {
        self.cells.get(&(x, y, z)).copied().flatten()
    }
}

/// Reject effect lanes a cells-only / bundle entry
/// cannot represent. Marks are the plain entries'
/// documented discard (and the bundle's payload);
/// ticks/spawner/loot must never vanish silently —
/// a disk produces none today, so this is a guard
/// against a future vendored/adapter change, and it
/// names the `_with_effects` route that carries them.
fn reject_unrepresented_effects(
    effects: &HorizonFeatureSideEffects,
    entry: &str,
) -> Result<(), String> {
    if effects.block_ticks.is_empty()
        && effects.fluid_ticks.is_empty()
        && effects.spawners.is_empty()
        && effects.loot.is_empty()
    {
        return Ok(());
    }
    Err(format!(
        "{entry} would discard {} block tick(s), {} fluid tick(s), {} spawner and {} loot assignment(s); use the _with_effects entry and apply the effects",
        effects.block_ticks.len(),
        effects.fluid_ticks.len(),
        effects.spawners.len(),
        effects.loot.len()))
}

/// Disk cells plus the side effects Horizon actually
/// requested, for an explicit config with explicit
/// dimension bounds, sea level and world seed.
/// `effects.postprocessing` is the adapter-recorded
/// `mark_above` output in call order (not sorted, not
/// deduplicated, not bounds-filtered): the caller
/// stamps the outcome, then queues/applies the whole
/// effects set bounds-filtered (worldgen's
/// `apply_feature_side_effects`). Inverted bounds and
/// invalid configs error before any RNG draw.
#[allow(clippy::too_many_arguments)]
fn horizon_disk_cells_in_with_effects(
    config: DiskConfig,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects),
    String,
> {
    if min_y > max_y {
        return Err(format!(
            "inverted dimension bounds {min_y} > {max_y}"
        ));
    }
    let json = disk_feature_json(config)?;
    horizon_configured_feature_cells_in_with_effects(
        &json, origin, rng, block, None, min_y, max_y,
        sea_level, world_seed,
    )
}

/// Disk cells for an explicit config with explicit
/// dimension bounds, sea level and world seed.
/// Cells only: Horizon's postprocessing marks are
/// discarded by this entry's contract — use
/// [`horizon_disk_cells_in_with_effects`] to consume
/// them. Any non-mark effect errors instead of being
/// dropped. Inverted bounds and invalid configs
/// error before any RNG draw. (The live caller goes
/// through [`horizon_disk_cells_on`]; this explicit
/// form is the test/dimension seam.)
#[allow(clippy::too_many_arguments)]
#[cfg(any(all(test, feature = "g2-tests"), all(test, feature = "core-tests")))]
pub(crate) fn horizon_disk_cells_in(
    config: DiskConfig,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let (outcome, effects) =
        horizon_disk_cells_in_with_effects(
            config, origin, rng, block, min_y, max_y,
            sea_level, world_seed)?;
    reject_unrepresented_effects(
        &effects, "horizon_disk_cells_in")?;
    Ok(outcome)
}

/// [`horizon_disk_cells`] plus Horizon's recorded
/// side effects (postprocessing marks in call order)
/// in overworld bounds. Stamp the outcome, then
/// apply/queue `effects` bounds-filtered.
fn horizon_disk_cells_with_effects(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects),
    String,
> {
    horizon_disk_cells_in_with_effects(
        kind.config(),
        origin,
        rng,
        &block,
        MIN_Y,
        MAX_Y,
        SEA_LEVEL,
        0,
    )
}

/// Disk cells for a preset kind at `origin` (floor
/// level, see module doc) in overworld bounds.
/// Horizon's own radius draw, circle, column scan and
/// target predicate decide every cell. Cells only:
/// postprocessing marks are discarded here; use
/// [`horizon_disk_cells_with_effects`] to consume
/// them.
#[cfg(any(all(test, feature = "g2-tests"), all(test, feature = "core-tests")))]
pub(crate) fn horizon_disk_cells(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let (outcome, effects) =
        horizon_disk_cells_with_effects(
            kind, origin, rng, block)?;
    reject_unrepresented_effects(
        &effects, "horizon_disk_cells")?;
    Ok(outcome)
}

fn check_snapshot(
    kind: DiskKind,
    origin: (i32, i32, i32),
    terrain: &DiskTerrain,
) -> Result<(), String> {
    if terrain.matches(kind, origin) {
        Ok(())
    } else {
        Err(format!(
            "disk terrain snapshot mismatch: captured for {:?} at {:?}, placed as {kind:?} at {origin:?}",
            terrain.config, terrain.origin
        ))
    }
}

/// [`horizon_disk_cells_on`] plus Horizon's recorded
/// side effects — THE entry the worldgen disk sites
/// must switch to for marks to run (module doc).
/// Snapshot mismatch errors before any RNG draw.
/// Before returning, the recorded marks are proven
/// against this exact snapshot: sorted/deduplicated
/// they must equal the checked reconstruction
/// [`DiskTerrain::postprocessing_cells`] of the same
/// outcome, so a stale/swapped snapshot, a merged
/// outcome, or an adapter recording bug errors and
/// returns nothing (stamp and queue nothing) instead
/// of queueing wrong marks. Returned marks keep
/// Horizon's call order and are NOT bounds-filtered;
/// `apply_feature_side_effects` filters them.
pub(crate) fn horizon_disk_cells_on_with_effects(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &DiskTerrain,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects),
    String,
> {
    check_snapshot(kind, origin, terrain)?;
    let (outcome, effects) =
        horizon_disk_cells_with_effects(
            kind, origin, rng, |x, y, z| {
                terrain.block(x, y, z)
            })?;
    let mut recorded = effects.postprocessing.clone();
    recorded.sort_unstable();
    recorded.dedup();
    let checked = terrain.postprocessing_cells(&outcome)?;
    if recorded != checked {
        return Err(format!(
            "disk postprocessing: recorded marks {recorded:?} != checked marks {checked:?} for {kind:?} at {origin:?}; stamp and queue nothing"
        ));
    }
    Ok((outcome, effects))
}

/// [`horizon_disk_cells`] over a captured
/// [`DiskTerrain`] snapshot — the current worldgen
/// wiring shape (reader needs `&mut Gen`, feature
/// reader is `Fn`). Cells only: this is the live
/// entry whose marks are still discarded in
/// generation; [`horizon_disk_cells_on_with_effects`]
/// is its consuming replacement.
#[cfg(any(all(test, feature = "g2-tests"), all(test, feature = "core-tests")))]
pub(crate) fn horizon_disk_cells_on(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &DiskTerrain,
) -> Result<HorizonFeatureOutcome, String> {
    check_snapshot(kind, origin, terrain)?;
    horizon_disk_cells(kind, origin, rng, |x, y, z| {
        terrain.block(x, y, z)
    })
}

/// One disk attempt's complete caller-ready output:
/// the cells to stamp plus the postprocessing marks
/// Horizon actually recorded, proven against the
/// same pre-placement snapshot before the caller
/// stamps anything (module doc). `postprocessing`
/// is sorted/deduplicated but NOT bounds-filtered —
/// filter to the dimension/chunk before queueing, or
/// drain it whole via [`DiskPlacement::into_effects`]
/// into `apply_feature_side_effects`, which filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiskPlacement {
    pub(crate) outcome: HorizonFeatureOutcome,
    pub(crate) postprocessing: Vec<(i32, i32, i32)>,
}

impl DiskPlacement {
    /// Consume the bundle into the exact shape
    /// worldgen already applies for sculk/cave:
    /// stamp `outcome`, then
    /// `apply_feature_side_effects(bounds, effects)`.
    /// The marks move (never clone-and-keep), so this
    /// bundle cannot queue them a second time.
    pub(crate) fn into_effects(
        self,
    ) -> (HorizonFeatureOutcome, HorizonFeatureSideEffects)
    {
        let effects = HorizonFeatureSideEffects {
            postprocessing: self.postprocessing,
            ..Default::default()
        };
        (self.outcome, effects)
    }
}

/// [`horizon_disk_cells_on_with_effects`] as one
/// sorted/deduplicated bundle: marks are Horizon's
/// recorded output, cross-checked against the exact
/// snapshot the placement read, so they cannot come
/// from a post-stamp overlay, a merged multi-attempt
/// outcome, or a swapped snapshot. Snapshot mismatch
/// errors before any RNG draw; a marks-proof failure
/// or a non-mark effect lane is also `Err` and
/// returns no placement at all — stamp and queue
/// nothing, log it as a wiring bug. Caller: stamp
/// `outcome` exactly as today, queue
/// `postprocessing` bounds-filtered (or
/// [`DiskPlacement::into_effects`]).
pub(crate) fn horizon_disk_placement_on(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &DiskTerrain,
) -> Result<DiskPlacement, String> {
    let (outcome, effects) =
        horizon_disk_cells_on_with_effects(
            kind, origin, rng, terrain)?;
    reject_unrepresented_effects(
        &effects, "horizon_disk_placement_on")?;
    let mut postprocessing = effects.postprocessing;
    postprocessing.sort_unstable();
    postprocessing.dedup();
    Ok(DiskPlacement { outcome, postprocessing })
}

/// Empty placement for a gated-out attempt: nothing to
/// stamp, no marks to queue, and — unlike a placement
/// that merely found no targets — no radius was drawn.
fn gated_out() -> DiskPlacement {
    DiskPlacement {
        outcome: HorizonFeatureOutcome {
            placed: false,
            cells: Vec::new(),
        },
        postprocessing: Vec::new(),
    }
}

/// Mangrove grass disk with the origin biome filter
/// applied structurally (module doc):
/// `origin_is_mangrove` / `origin_height` describe the
/// ORIGIN column (the column the attempt landed on),
/// NOT the chunk centre — passing the centre, which
/// the caller already gated on, would make this a
/// no-op and keep converting neighbours of a
/// non-mangrove/submerged origin. A gated origin
/// returns an empty placement WITHOUT drawing the
/// radius (vanilla's biome placement modifier runs
/// before the configured feature), so the caller's
/// `feature_rng` stream only advances for attempts
/// that actually place. Snapshot mismatch still
/// errors first (wiring bug, gated or not), also
/// before any RNG draw. Ungated, this is exactly
/// [`horizon_disk_placement_on`] for
/// [`DiskKind::Grass`], marks included.
pub(crate) fn horizon_mangrove_disk_placement_on(
    origin_is_mangrove: bool,
    origin_height: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &DiskTerrain,
) -> Result<DiskPlacement, String> {
    check_snapshot(DiskKind::Grass, origin, terrain)?;
    if !mangrove_origin_ok(
        origin_is_mangrove, origin_height)
    {
        return Ok(gated_out());
    }
    horizon_disk_placement_on(
        DiskKind::Grass, origin, rng, terrain)
}

/// Underwater disk (Sand/Clay/Gravel) with the
/// dry-origin gate applied structurally, mirroring
/// [`horizon_mangrove_disk_placement_on`]:
/// `origin_floor` is the origin column's floor height;
/// at or above `SEA_LEVEL - 1` the attempt is gated
/// out empty with no radius draw, instead of relying
/// on the caller to `continue` before capture (and
/// instead of converting submerged neighbours of a
/// dry origin if it forgets). [`DiskKind::Grass`] is
/// a wiring bug here and errors before any RNG draw,
/// as does a snapshot mismatch. Ungated, this is
/// exactly [`horizon_disk_placement_on`], marks
/// included.
pub(crate) fn horizon_underwater_disk_placement_on(
    kind: DiskKind,
    origin_floor: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &DiskTerrain,
) -> Result<DiskPlacement, String> {
    if kind == DiskKind::Grass {
        return Err(
            "underwater disk placement called with \
             DiskKind::Grass (mangrove entry is \
             horizon_mangrove_disk_placement_on)"
                .to_string());
    }
    check_snapshot(kind, origin, terrain)?;
    if underwater_column_gated(origin_floor) {
        return Ok(gated_out());
    }
    horizon_disk_placement_on(kind, origin, rng, terrain)
}

/// Air test exactly as the features.rs adapter resolves
/// a reader answer before Horizon's `mark_above` checks
/// it against `bindings.air` (air/cave_air/void_air):
/// `None` is air, the three names (short or
/// `minecraft:`-prefixed) are air, everything else —
/// including unknown names, which the adapter resolves
/// to stone — is non-air.
fn is_air_name(name: Option<&str>) -> bool {
    match name {
        None => true,
        Some(name) => matches!(
            name.strip_prefix("minecraft:")
                .unwrap_or(name),
            "air" | "cave_air" | "void_air"
        ),
    }
}

/// Reconstruct the postprocessing marks Horizon's
/// `DiskFeature::place` made during a placement whose
/// outcome is `outcome`, given the PRE-placement block
/// reader `block` (the same reader/snapshot the
/// placement read). Sorted, deduplicated.
///
/// Why this is exact for this feature, not a heuristic:
/// the vendored walk scans each column top-down and
/// calls `mark_above` only on the first written cell of
/// a contiguous run, marking up to two cells above it
/// and stopping at the first air cell. With the simple
/// state provider every target cell is written, so a
/// written cell is a run head iff the cell above it was
/// not written; and `mark_above` reads the world after
/// the writes above it, so a marked cell's state is the
/// provider block if that cell is in `outcome` (an
/// air provider still breaks the mark walk, exactly as
/// `mark_above` reading it back would), else its
/// pre-placement reader answer. Both facts are
/// recoverable from `outcome` + `block` alone. (A
/// foreign outcome not produced by a disk placement
/// gets the same derivation applied to its cells; an
/// empty outcome yields no marks.)
///
/// Contract (pass 6): `outcome` must be ONE placement,
/// unmerged — merging several attempts' cells and
/// deriving once is wrong in general (a later attempt's
/// pre-state includes earlier writes; vertically
/// adjacent writes from two attempts collapse into one
/// run head here and lose the lower attempt's marks),
/// and `block` must answer the PRE-placement state, not
/// a post-stamp overlay. This free function cannot
/// verify either; [`DiskTerrain::postprocessing_cells`]
/// proves the outcome against its snapshot and is the
/// entry the integrator should call. Marks are NOT
/// bounds-filtered (vendored `mark_above` marks above
/// the dimension/chunk unchecked): the integrator
/// filters before queueing. One deliberate divergence
/// from the vendored body: it `wrapping_add`s y, so a
/// head at `i32::MAX` would mark `i32::MIN`-ish cells;
/// here `checked_add` drops marks past `i32::MAX`
/// instead of queueing wrapped positions.
///
/// This reconstruction is the cross-check inside
/// [`horizon_disk_cells_on_with_effects`], whose
/// returned marks are the adapter-recorded ones; both
/// live worldgen sites queue those marks via
/// `stamp_disk_placement` (module doc).
fn disk_postprocessing_cells(
    outcome: &HorizonFeatureOutcome,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
) -> Vec<(i32, i32, i32)> {
    let written: BTreeMap<(i32, i32, i32), &'static str> =
        outcome.cells.iter()
            .map(|c| (c.pos, c.name)).collect();
    let mut marks = BTreeSet::new();
    for &(x, y, z) in written.keys() {
        // Run head: nothing written directly above.
        let Some(above) = y.checked_add(1) else {
            continue;
        };
        if written.contains_key(&(x, above, z)) {
            continue;
        }
        for dy in 1..=POSTPROCESSING_ABOVE {
            let Some(my) = y.checked_add(dy) else {
                break;
            };
            let pos = (x, my, z);
            // Written above = provider block as read
            // back (air provider breaks too); otherwise
            // the pre-placement reader decides.
            let above_name = match written.get(&pos) {
                Some(name) => Some(*name),
                None => block(x, my, z),
            };
            if is_air_name(above_name) {
                break;
            }
            marks.insert(pos);
        }
    }
    marks.into_iter().collect()
}

/// Canonical short name as the features.rs adapter
/// resolves a reader/config name (`veg_state_id`:
/// strip `minecraft:`, then its alias table). Unknown
/// names stay as-is here; the adapter would resolve
/// them to stone, which the checked contract below
/// does not model (see its reader assumption).
fn canonical_short(name: &str) -> &str {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "deadbush" => "dead_bush",
        "waterlily" => "lily_pad",
        "reeds" => "sugar_cane",
        "grass" => "short_grass",
        "flowing_water" => "water",
        "flowing_lava" => "lava",
        other => other,
    }
}

impl DiskTerrain {
    /// Checked [`disk_postprocessing_cells`] over this
    /// snapshot — the worldgen wiring shape: capture,
    /// place with [`horizon_disk_cells_on`], then ask
    /// the SAME snapshot for the marks to queue, per
    /// attempt, before stamping/merging the next
    /// attempt (module doc). The snapshot box already
    /// covers `origin.y + half_height + 2`, i.e. every
    /// cell `mark_above` can read.
    ///
    /// Pass 6 hardening: instead of trusting `outcome`,
    /// this proves it is exactly one placement of this
    /// snapshot's config at its origin — valid config,
    /// `placed` iff cells non-empty, no duplicate
    /// positions, every cell named the provider, and
    /// the written set equal to every pre-placement
    /// target cell inside the circle/scan for SOME
    /// radius in the configured range (the sampled
    /// radius is not recorded in the outcome, so
    /// existence is the strongest check available).
    /// A foreign, merged, truncated, extra-cell or
    /// wrong-origin outcome is `Err` and yields no
    /// marks, rather than the partial marks the
    /// unchecked derivation would silently produce
    /// (out-of-box reads answer air). It still cannot
    /// prove provenance beyond that equality: an
    /// outcome that happens to equal a genuine
    /// placement set on this snapshot is accepted, and
    /// its marks are then the genuine marks anyway.
    ///
    /// Reader assumption: snapshot answers are
    /// canonical palette names (short or prefixed, the
    /// live readers' whitelist/stone/surface answers).
    /// An exotic config whose target is `stone` fed by
    /// unknown reader names (which the adapter resolves
    /// to stone and the vendored body would write) is
    /// false-rejected here; no preset does that.
    /// Origins within the capture box of an `i32` edge
    /// are likewise `Err` (capture saturates there, so
    /// the snapshot cannot prove the placement).
    fn postprocessing_cells(
        &self,
        outcome: &HorizonFeatureOutcome,
    ) -> Result<Vec<(i32, i32, i32)>, String> {
        disk_feature_json(self.config).map_err(|e| {
            format!("disk postprocessing: {e}")
        })?;
        if outcome.placed != !outcome.cells.is_empty() {
            return Err(format!(
                "disk postprocessing: placed={} with {} cells",
                outcome.placed,
                outcome.cells.len()
            ));
        }
        let (ox, oy, oz) = self.origin;
        let r_max = self.config.radius.1;
        let half = self.config.half_height;
        // Capture saturates at i32 edges; a snapshot
        // there cannot prove the placement set.
        let in_range = ox.checked_sub(r_max).is_some()
            && ox.checked_add(r_max).is_some()
            && oz.checked_sub(r_max).is_some()
            && oz.checked_add(r_max).is_some()
            && oy.checked_sub(half).is_some()
            && oy.checked_add(half + 2).is_some();
        if !in_range {
            return Err(format!(
                "disk postprocessing: origin {:?} too close to i32 edge to verify",
                self.origin
            ));
        }
        let provider = canonical_short(self.config.provider);
        let mut written = BTreeSet::new();
        for cell in &outcome.cells {
            if canonical_short(cell.name) != provider {
                return Err(format!(
                    "disk postprocessing: cell {:?} named {:?}, provider is {:?}",
                    cell.pos, cell.name,
                    self.config.provider
                ));
            }
            if !written.insert(cell.pos) {
                return Err(format!(
                    "disk postprocessing: duplicate cell {:?} (merged outcome?)",
                    cell.pos
                ));
            }
        }
        let targets: BTreeSet<&str> = self
            .config
            .targets
            .iter()
            .map(|t| canonical_short(t))
            .collect();
        let expected = |r: i32| {
            let mut set = BTreeSet::new();
            for dx in -r..=r {
                for dz in -r..=r {
                    if !contains_column(dx, dz, r) {
                        continue;
                    }
                    for y in oy - half..=oy + half {
                        let pre = self
                            .block(ox + dx, y, oz + dz)
                            .map(canonical_short)
                            .unwrap_or("air");
                        if targets.contains(pre) {
                            set.insert((ox + dx, y, oz + dz));
                        }
                    }
                }
            }
            set
        };
        let (lo, hi) = self.config.radius;
        if !(lo..=hi).any(|r| expected(r) == written) {
            return Err(format!(
                "disk postprocessing: {} cells match no radius in {lo}..={hi} placement of {:?} at {:?} on this snapshot (foreign/merged/truncated outcome?)",
                written.len(),
                self.config,
                self.origin
            ));
        }
        Ok(disk_postprocessing_cells(outcome, &|x, y, z| {
            self.block(x, y, z)
        }))
    }
}

/// Underwater caller gate, pinned from worldgen's
/// snapshot reader: a column at or above
/// `SEA_LEVEL - 1` is a dry shore and must answer
/// non-target stone, so a disk can never repaint it.
/// (`height` is the column floor/top y the caller
/// tracks, `SEA_LEVEL` = 63, so dry means `>= 62`.)
pub(crate) fn underwater_column_gated(height: i32) -> bool {
    height >= SEA_LEVEL - 1
}

/// Mangrove caller gate, pinned from worldgen's
/// snapshot reader: a column that is not mangrove
/// swamp, or is submerged (`height < SEA_LEVEL - 1`),
/// must answer non-target stone.
pub(crate) fn mangrove_column_gated(
    is_mangrove: bool,
    height: i32,
) -> bool {
    !is_mangrove || height < SEA_LEVEL - 1
}

/// Origin gate (module doc): the disk ORIGIN column
/// itself must be ungated mangrove. The arguments are
/// the origin column's biome/height, NOT the chunk
/// centre's — the centre is already gated by the
/// caller, so passing it would make this a no-op.
/// The live gated entry
/// [`horizon_mangrove_disk_placement_on`] applies this
/// filter before drawing the radius.
pub(crate) fn mangrove_origin_ok(
    origin_is_mangrove: bool,
    origin_height: i32,
) -> bool {
    !mangrove_column_gated(
        origin_is_mangrove, origin_height)
}

/// Underwater overlay whitelist, pinned from worldgen's
/// snapshot reader: an already-stamped overlay cell
/// answers its own name only for these short names;
/// anything else answers stone (non-target), so a disk
/// never converts through a structure/decoration cell.
/// Input is the SHORT name (`overlay_short` output); a
/// `minecraft:`-prefixed input falls through to stone.
pub(crate) fn underwater_overlay_name(
    short: &str,
) -> &'static str {
    match short {
        "dirt" => "minecraft:dirt",
        "grass_block" => "minecraft:grass_block",
        "clay" => "minecraft:clay",
        "sand" => "minecraft:sand",
        "gravel" => "minecraft:gravel",
        "mud" => "minecraft:mud",
        "water" => "minecraft:water",
        _ => "minecraft:stone",
    }
}

/// Mangrove overlay whitelist, pinned from worldgen's
/// snapshot reader: only mud/dirt/grass_block overlay
/// cells answer their own name — notably NOT water
/// (a stamped water cell above a mangrove column reads
/// stone, unlike the underwater reader) and not
/// mangrove roots/propagules. Same short-name input
/// contract as [`underwater_overlay_name`].
pub(crate) fn mangrove_overlay_name(short: &str) -> &'static str {
    match short {
        "mud" => "minecraft:mud",
        "dirt" => "minecraft:dirt",
        "grass_block" => "minecraft:grass_block",
        _ => "minecraft:stone",
    }
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;
    // `next_long` is a RandomSource trait method on
    // Horizon's LegacyRandom, not inherent.
    use horizon_core::random::RandomSource as _;

    /// Submerged dirt floor: dirt up to y=60, water
    /// above it (origin at floor level y=60).
    fn dirt_floor(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> Option<&'static str> {
        if y <= 60 {
            Some("dirt")
        } else if y <= 62 {
            Some("water")
        } else {
            None
        }
    }

    fn sand_cell(
        pos: (i32, i32, i32),
    ) -> crate::features::HorizonPlacedCell {
        crate::features::HorizonPlacedCell {
            pos,
            name: "sand",
            properties: Vec::new(),
        }
    }

    #[test]
    fn preset_json_shapes() {
        for kind in [
            DiskKind::Sand,
            DiskKind::Clay,
            DiskKind::Gravel,
            DiskKind::Grass,
        ] {
            let json =
                disk_feature_json(kind.config()).unwrap();
            assert!(json.contains("\"minecraft:disk\""));
            assert!(json.contains("matching_blocks"));
            assert!(json.contains(&format!(
                "\"minecraft:{}\"",
                kind.config().provider
            )));
        }
        assert_eq!(DiskKind::Sand.attempts(), 3);
        assert_eq!(DiskKind::Clay.attempts(), 1);
        // Live stamp prefixes the short provider name;
        // no separate bedrock-name mapping exists.
        assert_eq!(
            format!(
                "minecraft:{}",
                DiskKind::Grass.config().provider),
            "minecraft:grass_block"
        );
    }

    #[test]
    fn sand_disk_converts_dirt_within_radius_and_half() {
        let out = horizon_disk_cells(
            DiskKind::Sand,
            (0, 60, 0),
            &mut LegacyRandom::new(42),
            dirt_floor,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "sand");
            // Radius provider max 6, circle not square.
            assert!(
                cell.pos.0 * cell.pos.0
                    + cell.pos.2 * cell.pos.2
                    <= 36,
                "{cell:?}"
            );
            // half_height 2 scan, water above never
            // matches: only dirt layers 58..=60 convert.
            assert!(
                (58..=60).contains(&cell.pos.1),
                "{cell:?}"
            );
        }
        // Centre column converts through the full scan.
        for y in 58..=60 {
            assert!(
                out.cells
                    .iter()
                    .any(|c| c.pos == (0, y, 0)),
                "centre y={y} not converted"
            );
        }
    }

    #[test]
    fn deterministic_per_seed() {
        let a = horizon_disk_cells(
            DiskKind::Gravel,
            (10, 60, -5),
            &mut LegacyRandom::new(7),
            dirt_floor,
        )
        .unwrap();
        let b = horizon_disk_cells(
            DiskKind::Gravel,
            (10, 60, -5),
            &mut LegacyRandom::new(7),
            dirt_floor,
        )
        .unwrap();
        assert_eq!(a.cells, b.cells);
    }

    #[test]
    fn clay_only_converts_dirt_and_clay_columns() {
        // Column kind by x mod 4: dirt, clay, grass,
        // stone. Clay disk targets dirt/clay only.
        let mixed = |x: i32, y: i32, _z: i32| {
            if y > 60 {
                return Some("water");
            }
            Some(match x.rem_euclid(4) {
                0 => "dirt",
                1 => "clay",
                2 => "grass_block",
                _ => "stone",
            })
        };
        let out = horizon_disk_cells(
            DiskKind::Clay,
            (0, 60, 0),
            &mut LegacyRandom::new(42),
            mixed,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "clay");
            assert!(
                matches!(cell.pos.0.rem_euclid(4), 0 | 1),
                "converted non-target column {cell:?}"
            );
            // half_height 1: layers 59..=60 convert.
            assert!((59..=60).contains(&cell.pos.1));
            assert!(
                cell.pos.0 * cell.pos.0
                    + cell.pos.2 * cell.pos.2
                    <= 9,
                "{cell:?}"
            );
        }
    }

    #[test]
    fn no_target_no_cells_not_placed() {
        let out = horizon_disk_cells(
            DiskKind::Sand,
            (0, 60, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| {
                if y <= 60 {
                    Some("stone")
                } else {
                    Some("water")
                }
            },
        )
        .unwrap();
        assert!(!out.placed);
        assert!(out.cells.is_empty(), "{:?}", out.cells);
    }

    #[test]
    fn fixed_radius_circle_excludes_corners() {
        let config = DiskConfig {
            provider: "sand",
            targets: &["dirt"],
            radius: (2, 2),
            half_height: 0,
        };
        let out = horizon_disk_cells_in(
            config,
            (0, 60, 0),
            &mut LegacyRandom::new(1),
            &dirt_floor,
            MIN_Y,
            MIN_Y + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(out.placed);
        // Circle r=2 at one layer: 13 cells, no corners.
        assert_eq!(out.final_cells().len(), 13);
        for cell in &out.cells {
            assert_eq!(cell.pos.1, 60);
            assert!(
                cell.pos.0 * cell.pos.0
                    + cell.pos.2 * cell.pos.2
                    <= 4,
                "{cell:?}"
            );
        }
    }

    #[test]
    fn grass_disk_converts_mud_and_dirt_only() {
        let mud = |x: i32, y: i32, _z: i32| {
            if y > 63 {
                return None;
            }
            Some(if x.rem_euclid(2) == 0 {
                "mud"
            } else {
                "stone"
            })
        };
        let out = horizon_disk_cells(
            DiskKind::Grass,
            (0, 63, 0),
            &mut LegacyRandom::new(42),
            mud,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "grass_block");
            assert_eq!(cell.pos.0.rem_euclid(2), 0);
            assert!((62..=63).contains(&cell.pos.1));
        }
    }

    #[test]
    fn snapshot_bounds_and_placement() {
        let kind = DiskKind::Clay;
        let origin = (100, 60, -50);
        let mut max_dx = 0;
        let mut max_dy = 0;
        let terrain = DiskTerrain::capture(
            kind.config(),
            origin,
            |x, y, z| {
                max_dx = max_dx.max((x - origin.0).abs());
                max_dx = max_dx.max((z - origin.2).abs());
                max_dy = max_dy.max(y - origin.1);
                dirt_floor(x, y, z)
            },
        );
        // Max radius 3 square; scan + mark_above reads.
        assert_eq!(max_dx, 3);
        assert_eq!(max_dy, kind.config().half_height + 2);
        assert_eq!(terrain.block(100, 60, -50), Some("dirt"));
        assert_eq!(terrain.block(0, 60, 0), None);
        let out = horizon_disk_cells_on(
            kind,
            origin,
            &mut LegacyRandom::new(42),
            &terrain,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        assert!(out
            .cells
            .iter()
            .all(|c| c.name == "clay"
                && (59..=60).contains(&c.pos.1)));
    }

    #[test]
    fn invalid_config_errors_without_rng() {
        let mut rng = LegacyRandom::new(99);
        for config in [
            DiskConfig {
                provider: "sand\"}",
                targets: &["dirt"],
                radius: (2, 6),
                half_height: 2,
            },
            DiskConfig {
                provider: "sand",
                targets: &[],
                radius: (2, 6),
                half_height: 2,
            },
            DiskConfig {
                provider: "sand",
                targets: &["dirt"],
                radius: (2, 9),
                half_height: 2,
            },
            DiskConfig {
                provider: "sand",
                targets: &["dirt"],
                radius: (6, 2),
                half_height: 2,
            },
            DiskConfig {
                provider: "sand",
                targets: &["dirt"],
                radius: (2, 6),
                half_height: 5,
            },
        ] {
            assert!(disk_feature_json(config).is_err());
            assert!(horizon_disk_cells_in(
                config,
                (0, 60, 0),
                &mut rng,
                &dirt_floor,
                MIN_Y,
                MIN_Y + 383,
                SEA_LEVEL,
                0,
            )
            .is_err());
        }
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn preset_table_is_pinned_exactly() {
        // Inherited local table (module doc): pinning it
        // here means a preset edit is a deliberate,
        // reviewed change, not silent drift. This does
        // NOT prove the values match BDS.
        let rows = [
            (DiskKind::Sand, "sand",
             &["dirt", "grass_block"][..], (2, 6), 2, 3,
             "minecraft:sand"),
            (DiskKind::Clay, "clay",
             &["dirt", "clay"][..], (2, 3), 1, 1,
             "minecraft:clay"),
            (DiskKind::Gravel, "gravel",
             &["dirt", "grass_block"][..], (2, 5), 2, 1,
             "minecraft:gravel"),
            (DiskKind::Grass, "grass_block",
             &["mud", "dirt"][..], (2, 6), 1, 1,
             "minecraft:grass_block"),
        ];
        for (kind, provider, targets, radius, half,
             attempts, bedrock) in rows
        {
            let config = kind.config();
            assert_eq!(config.provider, provider);
            assert_eq!(config.targets, targets);
            assert_eq!(config.radius, radius);
            assert_eq!(config.half_height, half);
            assert_eq!(kind.attempts(), attempts);
            assert_eq!(
                format!("minecraft:{}", config.provider),
                bedrock);
        }
    }

    #[test]
    fn gravel_converts_dirt_and_grass_not_clay() {
        let mixed = |x: i32, y: i32, _z: i32| {
            if y > 60 {
                return Some("water");
            }
            Some(match x.rem_euclid(3) {
                0 => "dirt",
                1 => "grass_block",
                _ => "clay",
            })
        };
        let out = horizon_disk_cells(
            DiskKind::Gravel,
            (0, 60, 0),
            &mut LegacyRandom::new(42),
            mixed,
        )
        .unwrap();
        assert!(out.placed && !out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "gravel");
            assert_ne!(cell.pos.0.rem_euclid(3), 2,
                       "converted clay column {cell:?}");
            assert!((58..=60).contains(&cell.pos.1));
            assert!(cell.pos.0 * cell.pos.0
                + cell.pos.2 * cell.pos.2 <= 25);
        }
    }

    #[test]
    fn grass_disk_also_converts_dirt() {
        // The mud fixture above covers mud; dirt is the
        // other Grass target and must convert too.
        let out = horizon_disk_cells(
            DiskKind::Grass,
            (0, 63, 0),
            &mut LegacyRandom::new(42),
            |x, y, _z| {
                if y > 63 {
                    None
                } else if x.rem_euclid(2) == 0 {
                    Some("dirt")
                } else {
                    Some("stone")
                }
            },
        )
        .unwrap();
        assert!(out.placed && !out.cells.is_empty());
        assert!(out.cells.iter().all(|c| {
            c.name == "grass_block"
                && c.pos.0.rem_euclid(2) == 0
                && (62..=63).contains(&c.pos.1)
        }));
    }

    #[test]
    fn radius_zero_is_one_column() {
        let config = DiskConfig {
            provider: "clay",
            targets: &["dirt"],
            radius: (0, 0),
            half_height: 0,
        };
        let out = horizon_disk_cells_in(
            config,
            (5, 60, -5),
            &mut LegacyRandom::new(1),
            &dirt_floor,
            MIN_Y,
            MIN_Y + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert_eq!(out.final_cells().len(), 1);
        assert_eq!(out.final_cells()[0].pos, (5, 60, -5));
    }

    #[test]
    fn capture_clamps_invalid_config_and_extreme_origin() {
        // Capture precedes validation in the live caller:
        // absurd radius/half-height and an origin at the
        // i32 edge must stay bounded (clamped to the
        // vendored 0..=8 / 0..=4 box, saturating), never
        // overflow or allocate without limit.
        let config = DiskConfig {
            provider: "sand",
            targets: &["dirt"],
            radius: (0, 1000),
            half_height: 1000,
        };
        let mut calls = 0usize;
        let terrain = DiskTerrain::capture(
            config,
            (i32::MAX, 60, i32::MIN),
            |x, y, z| {
                calls += 1;
                dirt_floor(x, y, z)
            },
        );
        // x: MAX-8..=MAX (9), z: MIN..=MIN+8 (9),
        // y: 60-4..=60+4+2 (11).
        assert_eq!(calls, 9 * 9 * 11);
        assert_eq!(terrain.cells.len(), calls);
        // Negative values clamp to a 1x1 column, scan
        // layer plus the two mark_above reads.
        let terrain = DiskTerrain::capture(
            DiskConfig {
                radius: (0, -5),
                half_height: -3,
                ..config
            },
            (0, 60, 0),
            dirt_floor,
        );
        assert_eq!(terrain.cells.len(), 3);
        // Valid preset capture is exact: clay r=3 square,
        // half 1 scan + 2 above = 5 layers.
        let terrain = DiskTerrain::capture(
            DiskKind::Clay.config(),
            (100, 60, -50),
            dirt_floor,
        );
        assert_eq!(terrain.cells.len(), 7 * 7 * 5);
    }

    #[test]
    fn inverted_bounds_and_bad_names_error_without_rng() {
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_disk_cells_in(
            DiskKind::Sand.config(),
            (0, 60, 0),
            &mut rng,
            &dirt_floor,
            MIN_Y + 383,
            MIN_Y,
            SEA_LEVEL,
            0,
        )
        .is_err());
        for provider in [
            "/sand", "sand/", "sand//x", "9sand", "Sand",
            "minecraft:sand", "",
        ] {
            assert!(disk_feature_json(DiskConfig {
                provider,
                targets: &["dirt"],
                radius: (2, 6),
                half_height: 2,
            })
            .is_err(), "provider {provider:?} accepted");
        }
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn snapshot_mismatch_errors_without_rng() {
        // Caller hardening: a snapshot captured for one
        // kind/origin must not silently place another.
        let origin = (100, 60, -50);
        let terrain = DiskTerrain::capture(
            DiskKind::Clay.config(), origin, dirt_floor);
        assert!(terrain.matches(DiskKind::Clay, origin));
        assert!(!terrain.matches(DiskKind::Sand, origin));
        assert!(!terrain.matches(
            DiskKind::Clay, (100, 60, -49)));
        let mut rng = LegacyRandom::new(99);
        // Wrong kind, same origin.
        assert!(horizon_disk_cells_on(
            DiskKind::Sand, origin, &mut rng, &terrain)
            .is_err());
        // Right kind, shifted origin.
        assert!(horizon_disk_cells_on(
            DiskKind::Clay, (101, 60, -50), &mut rng,
            &terrain)
            .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long(),
            "mismatch consumed RNG");
        // Matching pair still places.
        let out = horizon_disk_cells_on(
            DiskKind::Clay, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        assert!(out.placed && !out.cells.is_empty());
    }

    #[test]
    fn postprocessing_marks_water_above_each_column() {
        // Fixed r=2, half 0 on the dirt floor: 13 heads
        // at y=60, water at 61/62 -> both marked, cap 2
        // (y=63 is air in the fixture anyway).
        let config = DiskConfig {
            provider: "sand",
            targets: &["dirt"],
            radius: (2, 2),
            half_height: 0,
        };
        let origin = (0, 60, 0);
        let terrain =
            DiskTerrain::capture(config, origin, dirt_floor);
        let out = horizon_disk_cells_in(
            config, origin, &mut LegacyRandom::new(1),
            &dirt_floor, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .unwrap();
        assert_eq!(out.final_cells().len(), 13);
        let marks =
            terrain.postprocessing_cells(&out).unwrap();
        assert_eq!(marks.len(), 26, "{marks:?}");
        for cell in out.final_cells() {
            for y in [61, 62] {
                assert!(marks.contains(
                    &(cell.pos.0, y, cell.pos.2)),
                    "missing mark y={y} for {cell:?}");
            }
        }
        // Sorted + deduplicated, nothing at/above 63.
        let mut sorted = marks.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(marks, sorted);
        assert!(marks.iter().all(|m| m.1 <= 62));
        // Same result via the free function + raw reader.
        assert_eq!(
            disk_postprocessing_cells(&out, &dirt_floor),
            marks);
    }

    #[test]
    fn postprocessing_air_breaks_and_two_cell_cap() {
        // One column, head at y=60. Stone stack above:
        // marks 61 and 62 only, never 63 (cap).
        let config = DiskConfig {
            provider: "clay",
            targets: &["dirt"],
            radius: (0, 0),
            half_height: 0,
        };
        let place = |above: fn(i32) -> Option<&'static str>| {
            let read = move |_x: i32, y: i32, _z: i32| {
                if y <= 60 { Some("dirt") } else { above(y) }
            };
            let out = horizon_disk_cells_in(
                config, (5, 60, -5),
                &mut LegacyRandom::new(1), &read,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .unwrap();
            assert!(out.placed);
            disk_postprocessing_cells(&out, &read)
        };
        assert_eq!(
            place(|_| Some("stone")),
            vec![(5, 61, -5), (5, 62, -5)]);
        // Air directly above: break, stone at 62 unmarked.
        assert!(place(|y| {
            if y == 61 { None } else { Some("stone") }
        }).is_empty());
        // cave_air / prefixed void_air also break.
        assert!(place(|y| {
            if y == 61 { Some("cave_air") }
            else { Some("stone") }
        }).is_empty());
        assert_eq!(
            place(|y| {
                if y == 61 { Some("water") }
                else { Some("minecraft:void_air") }
            }),
            vec![(5, 61, -5)]);
        // Unknown name resolves to stone in the adapter:
        // non-air, so it is marked, not a break.
        assert_eq!(
            place(|_| Some("not_a_block")),
            vec![(5, 61, -5), (5, 62, -5)]);
    }

    #[test]
    fn postprocessing_separate_runs_each_mark() {
        // Column scan 58..=62 (half 2): dirt 62, stone
        // 61, dirt 60+59, stone 58; water 63/64 above.
        // Two run heads (62 and 60): head 62 marks the
        // water 63/64; head 60 marks stone 61 and the
        // written sand 62 above the gap.
        let config = DiskConfig {
            provider: "sand",
            targets: &["dirt"],
            radius: (0, 0),
            half_height: 2,
        };
        let read = |_x: i32, y: i32, _z: i32| match y {
            62 | 60 | 59 => Some("dirt"),
            61 | 58 => Some("stone"),
            63 | 64 => Some("water"),
            _ => None,
        };
        let out = horizon_disk_cells_in(
            config, (0, 60, 0), &mut LegacyRandom::new(1),
            &read, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .unwrap();
        let mut ys: Vec<i32> =
            out.cells.iter().map(|c| c.pos.1).collect();
        ys.sort_unstable();
        assert_eq!(ys, vec![59, 60, 62]);
        assert_eq!(
            disk_postprocessing_cells(&out, &read),
            vec![(0, 61, 0), (0, 62, 0), (0, 63, 0),
                 (0, 64, 0)]);
        // Air provider written above a gap breaks the
        // mark walk like mark_above reading it back:
        // head 60 marks stone 61, not written air 62;
        // head 62 itself marks stone 63/64.
        let cell = |y: i32, name: &'static str| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0), name, properties: Vec::new(),
            }
        };
        let air_above = HorizonFeatureOutcome {
            placed: true,
            cells: vec![cell(60, "sand"), cell(62, "air")],
        };
        assert_eq!(
            disk_postprocessing_cells(
                &air_above, &|_, _, _| Some("stone")),
            vec![(0, 61, 0), (0, 63, 0), (0, 64, 0)]);
        // Empty outcome -> no marks.
        let empty = HorizonFeatureOutcome {
            placed: false, cells: Vec::new() };
        assert!(disk_postprocessing_cells(&empty, &read)
            .is_empty());
    }

    #[test]
    fn postprocessing_checked_rejects_foreign_outcomes() {
        // Pass 6: the snapshot method proves the outcome
        // is exactly one placement on this snapshot.
        let config = DiskConfig {
            provider: "sand",
            targets: &["dirt"],
            radius: (0, 0),
            half_height: 0,
        };
        let origin = (5, 60, -5);
        let terrain =
            DiskTerrain::capture(config, origin, dirt_floor);
        let out = horizon_disk_cells_in(
            config, origin, &mut LegacyRandom::new(1),
            &dirt_floor, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .unwrap();
        assert_eq!(
            terrain.postprocessing_cells(&out).unwrap(),
            vec![(5, 61, -5), (5, 62, -5)]);
        let reject = |o: &HorizonFeatureOutcome, why: &str| {
            assert!(
                terrain.postprocessing_cells(o).is_err(),
                "accepted {why}: {o:?}");
        };
        // placed flag must agree with cells.
        reject(&HorizonFeatureOutcome {
            placed: false, cells: out.cells.clone() },
            "placed=false with cells");
        reject(&HorizonFeatureOutcome {
            placed: true, cells: Vec::new() },
            "placed=true empty");
        // Empty here is truncated: dirt target exists.
        reject(&HorizonFeatureOutcome {
            placed: false, cells: Vec::new() },
            "truncated to empty");
        // Duplicate position (merged attempts).
        let mut dup = out.clone();
        dup.cells.push(sand_cell(origin));
        reject(&dup, "duplicate cell");
        // Vertically adjacent extra cell: exactly the
        // merged-two-attempts shape that would collapse
        // run heads in the unchecked derivation.
        let mut merged = out.clone();
        merged.cells.push(sand_cell((5, 61, -5)));
        reject(&merged, "merged adjacent cell");
        // Wrong provider name / shifted position.
        let mut wrong_name = out.clone();
        wrong_name.cells[0].name = "clay";
        reject(&wrong_name, "wrong provider");
        reject(&HorizonFeatureOutcome {
            placed: true,
            cells: vec![sand_cell((6, 60, -5))],
        }, "shifted cell");
        // Same outcome, snapshot of another origin.
        let other = DiskTerrain::capture(
            config, (6, 60, -5), dirt_floor);
        assert!(other.postprocessing_cells(&out).is_err());
        // Post-stamp snapshot: centre already reads sand
        // (non-target), so the outcome cannot be a
        // placement on it.
        let stamped = DiskTerrain::capture(
            config, origin, |x, y, z| {
                if (x, y, z) == origin {
                    Some("sand")
                } else {
                    dirt_floor(x, y, z)
                }
            });
        assert!(stamped.postprocessing_cells(&out).is_err());
        // Invalid config snapshot proves nothing.
        let invalid = DiskTerrain::capture(
            DiskConfig { radius: (0, 9), ..config },
            origin, dirt_floor);
        assert!(invalid.postprocessing_cells(&out).is_err());
        // Genuine empty placement on stone: Ok, no marks.
        let stone = |_: i32, y: i32, _: i32| {
            if y <= 60 { Some("stone") } else { Some("water") }
        };
        let terrain =
            DiskTerrain::capture(config, origin, stone);
        let out = horizon_disk_cells_in(
            config, origin, &mut LegacyRandom::new(1),
            &stone, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .unwrap();
        assert!(!out.placed);
        assert_eq!(
            terrain.postprocessing_cells(&out).unwrap(),
            Vec::<(i32, i32, i32)>::new());
    }

    #[test]
    fn postprocessing_checked_radius_existence() {
        // Preset sand radius 2..=6: a hand-built exact
        // r=3 placement set is accepted (sampled radius
        // is not recorded); removing or adding one cell
        // matches no radius and is rejected.
        let terrain = DiskTerrain::capture(
            DiskKind::Sand.config(), (0, 60, 0), dirt_floor);
        let circle = |r: i32| {
            let mut cells = Vec::new();
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx * dx + dz * dz <= r * r {
                        for y in 58..=60 {
                            cells.push(sand_cell((dx, y, dz)));
                        }
                    }
                }
            }
            HorizonFeatureOutcome { placed: true, cells }
        };
        let marks = terrain
            .postprocessing_cells(&circle(3)).unwrap();
        // 29 columns, water 61/62 above each head.
        assert_eq!(marks.len(), 58, "{marks:?}");
        assert!(marks.contains(&(3, 61, 0)));
        assert!(!marks.contains(&(4, 61, 0)));
        let mut truncated = circle(3);
        truncated.cells.pop();
        assert!(terrain
            .postprocessing_cells(&truncated).is_err());
        let mut extra = circle(3);
        extra.cells.push(sand_cell((4, 60, 0)));
        assert!(terrain.postprocessing_cells(&extra).is_err());
        // Below the configured minimum radius too.
        assert!(terrain
            .postprocessing_cells(&circle(1)).is_err());
    }

    #[test]
    fn postprocessing_free_fn_edge_contracts() {
        let outcome = |y: i32| HorizonFeatureOutcome {
            placed: true,
            cells: vec![sand_cell((0, y, 0))],
        };
        // i32 edge: checked_add drops wrapped marks
        // (vendored wrapping_add would mark i32::MIN).
        assert!(disk_postprocessing_cells(
            &outcome(i32::MAX), &|_, _, _| Some("stone"))
            .is_empty());
        assert_eq!(
            disk_postprocessing_cells(
                &outcome(i32::MAX - 1),
                &|_, _, _| Some("stone")),
            vec![(0, i32::MAX, 0)]);
        // No dimension/chunk bounds filtering here:
        // integrator filters before queueing.
        assert_eq!(
            disk_postprocessing_cells(
                &outcome(400), &|_, _, _| Some("stone")),
            vec![(0, 401, 0), (0, 402, 0)]);
        // Air-name contract: only the three canonical
        // names (short or minecraft:-prefixed) break;
        // anything else resolves to stone in the
        // adapter and is marked.
        for name in ["foo:air", "", "AIR", "air "] {
            assert_eq!(
                disk_postprocessing_cells(
                    &outcome(60),
                    &move |_, y, _| {
                        if y == 61 {
                            Some(name)
                        } else {
                            Some("stone")
                        }
                    }),
                vec![(0, 61, 0), (0, 62, 0)],
                "name {name:?} treated as air");
        }
        for name in ["minecraft:cave_air", "void_air"] {
            assert!(disk_postprocessing_cells(
                &outcome(60),
                &move |_, y, _| {
                    if y == 61 {
                        Some(name)
                    } else {
                        Some("stone")
                    }
                })
                .is_empty(), "name {name:?} not air");
        }
    }

    #[test]
    fn mangrove_and_underwater_gate_helpers() {
        // SEA_LEVEL = 63; dry threshold is >= 62 both
        // ways (underwater dry-shore gate, mangrove
        // submerged gate are complements at the edge).
        assert_eq!(SEA_LEVEL, 63);
        assert!(!underwater_column_gated(61));
        assert!(underwater_column_gated(62));
        assert!(underwater_column_gated(63));
        assert!(!mangrove_column_gated(true, 62));
        assert!(mangrove_column_gated(true, 61));
        assert!(mangrove_column_gated(false, 70));
        assert!(mangrove_origin_ok(true, 62));
        assert!(!mangrove_origin_ok(true, 61));
        assert!(!mangrove_origin_ok(false, 70));
        // Overlay whitelists exactly as the caller reads.
        for (short, full) in [
            ("dirt", "minecraft:dirt"),
            ("grass_block", "minecraft:grass_block"),
            ("clay", "minecraft:clay"),
            ("sand", "minecraft:sand"),
            ("gravel", "minecraft:gravel"),
            ("mud", "minecraft:mud"),
            ("water", "minecraft:water"),
            ("oak_log", "minecraft:stone"),
            ("minecraft:dirt", "minecraft:stone"),
        ] {
            assert_eq!(underwater_overlay_name(short), full,
                       "underwater {short}");
        }
        for (short, full) in [
            ("mud", "minecraft:mud"),
            ("dirt", "minecraft:dirt"),
            ("grass_block", "minecraft:grass_block"),
            // The mangrove reader drops water and roots
            // to stone — pinned difference, not a typo.
            ("water", "minecraft:stone"),
            ("mangrove_roots", "minecraft:stone"),
            ("clay", "minecraft:stone"),
        ] {
            assert_eq!(mangrove_overlay_name(short), full,
                       "mangrove {short}");
        }
    }

    #[test]
    fn with_effects_marks_are_recorded_and_consumed() {
        // The discarded-marks fix: the _with_effects
        // entry returns Horizon's adapter-recorded
        // marks for the SAME outcome/RNG stream as the
        // live cells-only entry, and a caller queue
        // (bounds-filtered, as apply_feature_side_effects
        // does) consumes exactly those marks.
        let origin = (0, 60, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, dirt_floor);
        let mut rng = LegacyRandom::new(42);
        let (outcome, effects) =
            horizon_disk_cells_on_with_effects(
                DiskKind::Sand, origin, &mut rng, &terrain)
                .unwrap();
        let mut rng_plain = LegacyRandom::new(42);
        let plain = horizon_disk_cells_on(
            DiskKind::Sand, origin, &mut rng_plain,
            &terrain).unwrap();
        assert_eq!(outcome, plain);
        assert_eq!(rng.next_long(), rng_plain.next_long());
        assert!(outcome.placed);
        // A disk requests marks only: no tick/spawner/
        // loot lane may be silently carried or dropped.
        assert!(effects.block_ticks.is_empty());
        assert!(effects.fluid_ticks.is_empty());
        assert!(effects.spawners.is_empty());
        assert!(effects.loot.is_empty());
        assert!(!effects.postprocessing.is_empty());
        // Recorded marks == checked reconstruction of
        // this outcome on this snapshot (sorted/deduped),
        // and every mark is a water cell above a head.
        let mut recorded = effects.postprocessing.clone();
        recorded.sort_unstable();
        recorded.dedup();
        assert_eq!(recorded,
            terrain.postprocessing_cells(&outcome).unwrap());
        assert!(recorded.iter()
            .all(|m| (61..=62).contains(&m.1)));
        assert!(recorded.contains(&(0, 61, 0)));
        assert!(recorded.contains(&(0, 62, 0)));
        // Caller consumption: bounds-filter into a queue
        // (chunk x/z in [0,16), overworld y), exactly
        // apply_feature_side_effects' filter. Marks
        // outside the chunk stay for that chunk's own
        // computation; in-bounds marks queue once.
        let mut queue: Vec<(i32, i32, i32)> = Vec::new();
        queue.extend(effects.postprocessing.iter().copied()
            .filter(|&(x, y, z)| {
                (0..16).contains(&x)
                    && (0..16).contains(&z)
                    && (MIN_Y..=MIN_Y + 383).contains(&y)
            }));
        assert!(!queue.is_empty());
        assert!(queue.contains(&(0, 61, 0)));
        assert!(queue.iter().all(|&(x, _, z)| {
            (0..16).contains(&x) && (0..16).contains(&z)
        }));
        let mut queued = queue.clone();
        queued.sort_unstable();
        queued.dedup();
        assert_eq!(queued, recorded.iter().copied()
            .filter(|&(x, _, z)| {
                (0..16).contains(&x)
                    && (0..16).contains(&z)
            }).collect::<Vec<_>>());
        // No-target attempt: placed=false, zero marks,
        // effects empty — consuming it queues nothing.
        let stone = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, |_, y, _| {
                if y <= 60 {
                    Some("stone")
                } else {
                    Some("water")
                }
            });
        let (outcome, effects) =
            horizon_disk_cells_on_with_effects(
                DiskKind::Sand, origin,
                &mut LegacyRandom::new(42), &stone)
                .unwrap();
        assert!(!outcome.placed && outcome.cells.is_empty());
        assert!(effects.is_empty());
        // Snapshot mismatch: Err before any RNG draw,
        // so no marks can be queued for a wrong snapshot.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_disk_cells_on_with_effects(
            DiskKind::Clay, origin, &mut rng, &terrain)
            .is_err());
        assert_eq!(rng.next_long(),
            LegacyRandom::new(99).next_long());
    }

    #[test]
    fn placement_bundle_drains_marks_exactly_once() {
        // into_effects is the sole drain: it moves the
        // recorded marks into the
        // HorizonFeatureSideEffects shape worldgen
        // applies (stamp_disk_placement), consuming the
        // bundle so marks cannot queue twice.
        let origin = (0, 60, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, dirt_floor);
        let placement = horizon_disk_placement_on(
            DiskKind::Sand, origin,
            &mut LegacyRandom::new(42), &terrain).unwrap();
        let expected = placement.postprocessing.clone();
        assert!(!expected.is_empty());
        assert!(placement.outcome.placed
            && placement.outcome.cells.iter().all(
                |c| c.name == "sand"));
        let (outcome, effects) = placement.into_effects();
        assert!(outcome.placed);
        assert_eq!(effects.postprocessing, expected);
        assert!(effects.block_ticks.is_empty()
            && effects.fluid_ticks.is_empty()
            && effects.spawners.is_empty()
            && effects.loot.is_empty());
        // The non-snapshot with_effects forms carry the
        // same recorded marks (call order) for the same
        // seed/reader as the snapshot entry.
        let (outcome2, effects2) =
            horizon_disk_cells_with_effects(
                DiskKind::Sand, origin,
                &mut LegacyRandom::new(42), dirt_floor)
                .unwrap();
        assert_eq!(outcome2, outcome);
        let mut marks2 = effects2.postprocessing;
        marks2.sort_unstable();
        marks2.dedup();
        assert_eq!(marks2, expected);
        let (outcome3, effects3) =
            horizon_disk_cells_in_with_effects(
                DiskKind::Sand.config(), origin,
                &mut LegacyRandom::new(42), &dirt_floor,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0).unwrap();
        assert_eq!(outcome3, outcome);
        let mut marks3 = effects3.postprocessing;
        marks3.sort_unstable();
        marks3.dedup();
        assert_eq!(marks3, expected);
    }

    #[test]
    fn placement_on_bundles_outcome_and_checked_marks() {
        // Pass 8 caller-ready bundle: one call returns
        // exactly the outcome horizon_disk_cells_on
        // returns for the same seed, plus the checked
        // marks for that outcome on the same snapshot —
        // no second call, no post-stamp derivation.
        let origin = (0, 60, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, dirt_floor);
        let placement = horizon_disk_placement_on(
            DiskKind::Sand, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        let direct = horizon_disk_cells_on(
            DiskKind::Sand, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        assert_eq!(placement.outcome, direct);
        assert!(placement.outcome.placed);
        assert_eq!(
            placement.postprocessing,
            terrain.postprocessing_cells(&direct).unwrap());
        // Dirt floor, water 61/62: every column head
        // marks both water cells, nothing else.
        assert!(!placement.postprocessing.is_empty());
        assert!(placement.postprocessing.iter()
            .all(|m| (61..=62).contains(&m.1)));
        assert!(placement.postprocessing
            .contains(&(0, 61, 0)));
        assert!(placement.postprocessing
            .contains(&(0, 62, 0)));
        // No-target placement: unplaced, no marks, Ok.
        let stone = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, |_, y, _| {
                if y <= 60 {
                    Some("stone")
                } else {
                    Some("water")
                }
            });
        let placement = horizon_disk_placement_on(
            DiskKind::Sand, origin,
            &mut LegacyRandom::new(42), &stone)
            .unwrap();
        assert!(!placement.outcome.placed);
        assert!(placement.outcome.cells.is_empty());
        assert!(placement.postprocessing.is_empty());
        // Snapshot mismatch: Err, no RNG consumed.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_disk_placement_on(
            DiskKind::Clay, origin, &mut rng, &terrain)
            .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long());
    }

    #[test]
    fn mangrove_gated_origin_places_nothing_no_rng() {
        // Mud everywhere: ungated, the grass disk
        // converts neighbours — exactly what a gated
        // origin must NOT do (module doc). Gated-out
        // attempts return empty and draw no radius.
        let origin = (0, 63, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Grass.config(), origin,
            |_, y, _| {
                if y <= 63 { Some("mud") } else { None }
            });
        let ungated = horizon_mangrove_disk_placement_on(
            true, 63, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        assert!(ungated.outcome.placed);
        assert!(!ungated.outcome.cells.is_empty());
        assert_eq!(ungated, horizon_disk_placement_on(
            DiskKind::Grass, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap());
        for (is_mangrove, height) in
            [(false, 63), (true, 61), (false, 61)]
        {
            let mut rng = LegacyRandom::new(99);
            let out = horizon_mangrove_disk_placement_on(
                is_mangrove, height, origin,
                &mut rng, &terrain).unwrap();
            assert!(!out.outcome.placed);
            assert!(out.outcome.cells.is_empty());
            assert!(out.postprocessing.is_empty());
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(99).next_long(),
                "gated mangrove attempt drew RNG");
        }
        // Edge height 62 is ungated (not submerged).
        assert!(horizon_mangrove_disk_placement_on(
            true, 62, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap().outcome.placed);
        // Snapshot mismatch errors even when gated,
        // still without RNG.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_mangrove_disk_placement_on(
            false, 63, (1, 63, 0), &mut rng, &terrain)
            .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long());
    }

    #[test]
    fn underwater_dry_origin_gated_and_grass_rejected() {
        let origin = (0, 60, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Sand.config(), origin, dirt_floor);
        // Submerged origin: exactly the plain bundle.
        let out = horizon_underwater_disk_placement_on(
            DiskKind::Sand, 60, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        assert!(out.outcome.placed);
        assert_eq!(out, horizon_disk_placement_on(
            DiskKind::Sand, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap());
        // Dry origin (floor >= 62): empty, no RNG,
        // even though the snapshot would convert.
        for floor in [62, 63, 100] {
            let mut rng = LegacyRandom::new(99);
            let out =
                horizon_underwater_disk_placement_on(
                    DiskKind::Sand, floor, origin,
                    &mut rng, &terrain).unwrap();
            assert!(!out.outcome.placed);
            assert!(out.outcome.cells.is_empty());
            assert!(out.postprocessing.is_empty());
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(99).next_long(),
                "gated underwater attempt drew RNG");
        }
        // Grass through the underwater entry is a
        // wiring bug: Err, no RNG.
        let grass = DiskTerrain::capture(
            DiskKind::Grass.config(), origin, dirt_floor);
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_underwater_disk_placement_on(
            DiskKind::Grass, 60, origin, &mut rng, &grass)
            .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long());
    }

    #[test]
    fn gated_entries_carry_marks_for_every_kind() {
        // The exact worldgen patch shape (module doc):
        // gated entry -> into_effects -> stamp outcome +
        // queue effects. Every kind must arrive with its
        // recorded marks in the effects, not just Sand:
        // underwater kinds on the dirt floor (water
        // 61/62 above each head), mangrove grass on mud
        // with non-air above the head (the overlay-cell
        // case; bare air above marks nothing).
        for kind in [DiskKind::Sand, DiskKind::Clay,
                     DiskKind::Gravel] {
            let origin = (0, 60, 0);
            let terrain = DiskTerrain::capture(
                kind.config(), origin, dirt_floor);
            let placement =
                horizon_underwater_disk_placement_on(
                    kind, 60, origin,
                    &mut LegacyRandom::new(42), &terrain)
                    .unwrap();
            assert!(placement.outcome.placed, "{kind:?}");
            assert!(!placement.postprocessing.is_empty(),
                    "{kind:?} lost its marks");
            assert!(placement.postprocessing.iter()
                .all(|m| (61..=62).contains(&m.1)),
                "{kind:?} {:?}", placement.postprocessing);
            assert!(placement.postprocessing
                .contains(&(0, 61, 0)), "{kind:?}");
            let expected = placement.postprocessing.clone();
            let (outcome, effects) =
                placement.into_effects();
            assert!(outcome.placed);
            assert_eq!(effects.postprocessing, expected);
            assert!(effects.block_ticks.is_empty()
                && effects.fluid_ticks.is_empty()
                && effects.spawners.is_empty()
                && effects.loot.is_empty());
            // Snapshot mismatch through the gated entry:
            // Err before any RNG draw, nothing to queue.
            let wrong = DiskTerrain::capture(
                DiskKind::Grass.config(), origin,
                dirt_floor);
            let mut rng = LegacyRandom::new(99);
            assert!(
                horizon_underwater_disk_placement_on(
                    kind, 60, origin, &mut rng, &wrong)
                    .is_err(), "{kind:?}");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(99).next_long());
        }
        // Mangrove: mud to y=63, water 64/65 above the
        // converted head layer.
        let origin = (0, 63, 0);
        let terrain = DiskTerrain::capture(
            DiskKind::Grass.config(), origin,
            |_, y, _| {
                if y <= 63 {
                    Some("mud")
                } else if y <= 65 {
                    Some("water")
                } else {
                    None
                }
            });
        let placement =
            horizon_mangrove_disk_placement_on(
                true, 63, origin,
                &mut LegacyRandom::new(42), &terrain)
                .unwrap();
        assert!(placement.outcome.placed);
        assert!(!placement.postprocessing.is_empty());
        assert!(placement.postprocessing.iter()
            .all(|m| (64..=65).contains(&m.1)),
            "{:?}", placement.postprocessing);
        assert!(placement.postprocessing
            .contains(&(0, 64, 0)));
        assert!(placement.postprocessing
            .contains(&(0, 65, 0)));
        let expected = placement.postprocessing.clone();
        let (outcome, effects) = placement.into_effects();
        assert!(outcome.placed);
        assert_eq!(effects.postprocessing, expected);
        // Gated-out mangrove: into_effects is empty, so
        // the patch queues nothing and stamps nothing.
        let gated = horizon_mangrove_disk_placement_on(
            false, 63, origin,
            &mut LegacyRandom::new(42), &terrain)
            .unwrap();
        let (outcome, effects) = gated.into_effects();
        assert!(!outcome.placed && outcome.cells.is_empty());
        assert!(effects.is_empty());
        // Overworld bounds are the worldgen constants,
        // not a re-derived MIN_Y + 383.
        assert_eq!(MAX_Y, MIN_Y + 383);
    }
}
