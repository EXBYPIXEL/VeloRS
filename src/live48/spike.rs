//! Live-48 lane: `minecraft:spike` (the ice-spikes
//! biome's packed-ice spikes), wrapping Horizon's real
//! `horizon_world::worldgen::spike::SpikeFeature`
//! (`from_json` + `place`) directly — no local tapered-
//! cone geometry, no adapted layer/root walk. Bedrock
//! adaptation is only the boundary Horizon needs: a
//! synthetic Java registry so the configured feature
//! decodes, and a virtual `FeatureWorld`/
//! `PlacementContext` that classifies the caller's
//! cells (air / place-on ground / replaceable /
//! blocked) into synthetic states and records
//! Horizon's writes as Bedrock cells. The air descent
//! to support, the `+rand(4)` origin lift, height
//! 7..=10, base radius, the rare 1-in-60 tall spike
//! (`+10..=39`), tapered layers with 25% edge skips,
//! mirrored lower layers and the discontinuous roots
//! down to y=51 are Horizon's own `place` body,
//! draw-for-draw on the caller's stream.
//!
//! WIRED, NOT PHONE-VERIFIED (G6 pass, 2026-12-16,
//! no cargo in lane): production caller is
//! `Gen::decorate_ice_spike` in `src/worldgen.rs`,
//! scheduled for biome 140 only under the decoration
//! gate and dispatched in `decorate_chunk`, stamping
//! `ICE_SPIKE_BLOCK` into the decoration overlay that
//! `chunk_overlay` merges — a real production caller
//! with an output effect. The former truncation bug
//! (missing snapshot cells above each column's `top`
//! defaulting `Blocked`, so layers above `top` wrote
//! nothing) is fixed: the caller records each
//! column's `top` and classifies through
//! `ice_spike_snapshot_classifier` (open air above
//! top, fail-safe `Blocked` elsewhere absent).
//! Until cargo + tests + BDS diff + EXBY phone test
//! pass, do not claim fully-live/vanilla.
//! Re-verified 2026-12-17 (live tree, no cargo in
//! lane): dispatch `src/worldgen.rs:12406`,
//! `Gen::decorate_ice_spike` at `src/worldgen.rs:16377`
//! stamps `ICE_SPIKE_BLOCK` via `self.put(overlay,..)`
//! at :16458; no second local ice-spike geometry
//! owner found (other `packed_ice` hits are surface/
//! crafting/classification, not spike placement).
//! Test-only BDS constants + `ice_spike_cells` are
//! `pub(crate)` + cfg(test, g6-tests); remaining
//! `pub` items are exactly the caller-imported set.
//!
//! BDS contract (pass 4), verbatim from
//! `tools/bds-compare/bds/definitions/feature_rules/
//! ice_plains_spikes_first_ice_spike_feature.json`
//! (format 1.13.0), pinned as constants below:
//! identifier `minecraft:ice_plains_spikes_first_
//! ice_spike_feature`, places `minecraft:ice_spike_
//! feature`, `placement_pass: first_pass`, biome tags
//! `ice_plains` + `mutated` (= 140), `iterations: 3`,
//! x/z uniform extent [0, 16], y =
//! `query.heightmap(variable.worldx, variable.worldz)`.
//! Attempts semantics that follow, and that
//! `ice_spike_attempt_origin` encodes: every one of
//! the 3 iterations draws its x/z pair even when the
//! column's biome rejects it (no early break, no
//! redraw/retry, a failed support test does not refund
//! the attempt), origins are not deduplicated (the
//! same column may be drawn twice and both spikes
//! place), and draw/place interleave on ONE stream —
//! iteration N's placement draws happen before
//! iteration N+1's position draws, exactly as BDS
//! runs a feature rule. Pre-drawing all 3 origins and
//! placing afterwards is a different stream and a
//! different world; a test pins that the two differ.
//! NOT this feature: `ice_plains_spikes_first_ice_
//! patch_feature` (same tags/pass, `iterations: 2`,
//! places `ice_patch_feature`) is the projected lane's
//! ice patch — do not merge it into these attempts
//! (not 3 + 2 = 5 spikes, not a shared stream).
//!
//! Exact wiring for the integrator (worldgen lane),
//! against the decoration plan as it stands pass 5
//! (the plan is the SINGLE reseed owner; the old
//! chunk-seed PyRandom + `seed_mix` sub-streams are
//! deleted — do NOT revive a `seed_mix` stream here).
//! Points 1-5 are ALREADY WIRED as written
//! (verified by grep this pass):
//! 1. DONE. `decoration_feature_table` pushes
//!    `"bedrock_horizon:ice_spike"` into `step9`
//!    only when `options.decoration && biome ==
//!    BIOME_ICE_SPIKES` (vegetation/sugar_cane are the
//!    unconditional decoration entries; spike is not),
//!    AFTER sugar_cane in biome 140's list (the row
//!    also carries pile_snow before it — a snow layer
//!    on the origin cell reads `Blocked` and that
//!    attempt places nothing, point 7). Push
//!    position is ordering: feature_sort merges the
//!    per-biome lists, so spike then runs after
//!    vegetation/sugar_cane in step 9 and its snapshot
//!    (point 4) must classify their overlay cells by
//!    name (a snow layer reads `Blocked`, point 7).
//!    That is a local-order consequence, not BDS
//!    `first_pass` parity. `options.decoration ==
//!    false` therefore also disables spikes locally;
//!    the BDS rule has no such toggle. Plan selection
//!    is over the 3x3 neighbourhood, so the body can
//!    be dispatched for a chunk with no biome-140
//!    column of its own (a neighbour has one): all 3
//!    attempts then biome-reject, spend only this
//!    feature's own reseeded stream, and stamp
//!    nothing. Expected, not a bug to guard against
//!    by pre-checking the centre biome; the column
//!    filter in point 3 is the single gate.
//! 2. DONE. `decorate_chunk` dispatch has the matching
//!    `Some("bedrock_horizon:ice_spike")` arm calling a
//!    new `decorate_ice_spike(overlay, bounds, cx, cz,
//!    &cols, &mut rng)`. Table entry without the arm
//!    does NOT panic: dispatch falls into its `other`
//!    arm, `eprintln!`s "plan feature without body"
//!    and skips the feature for that chunk (silent
//!    no-spikes plus log spam); arm without the table
//!    entry never runs. Both halves or neither. The
//!    same change updated the worldgen tests that
//!    pin the step-9 set exactly, or they fail on the
//!    new name: `decoration_plan_schedules_generate_
//!    chunks` (default options: `ordered_names(9)`
//!    gains `"bedrock_horizon:ice_spike"` last) and
//!    `bh_wave5_decoration_table_and_plan_invariants`
//!    (`known` gains the name; `want` gains it exactly
//!    when `decoration` is true).
//! 3. DONE. Body, mirroring `decorate_fallen_tree`: derive
//!    `LegacyRandom::new(rng.next_u32() as i64)` from
//!    the plan-reseeded PyRandom, then loop exactly
//!    `ICE_SPIKE_ATTEMPTS_PER_CHUNK` (3) times calling
//!    `ice_spike_attempt_origin(cx, cz, &mut frng,
//!    &|lx, lz| { let col = cols[(lx * 16 + lz) as
//!    usize]; (col.biome == BIOME_ICE_SPIKES).
//!    then_some(col.height) })` and, on `Some(origin)`,
//!    placing that spike IMMEDIATELY on the same
//!    `frng` before the next attempt (interleaving is
//!    the contract above; never pre-draw origins).
//!    Origin y is `col.height + 1`, the air cell above
//!    the surface (Horizon descends to the support
//!    itself — do not pre-descend, do not centre on
//!    the ground cell). Whether BDS's
//!    `query.heightmap` returns the surface block or
//!    the air above it is placement-invariant here as
//!    long as the origin is air above the support:
//!    the descent draws no RNG and lands on the same
//!    support either way (test-pinned). Note extent
//!    [0, 16] is inclusive in the rule JSON while
//!    `ICE_SPIKE_DRAW_BOUND` (16) draws 0..=15 like
//!    every other body here — BDS-diff owed on whether
//!    Bedrock really draws the +16 column (which would
//!    double-weight chunk borders); do not silently
//!    switch to bound 17 without that diff. Likewise
//!    BDS `first_pass` has no bucket in the local
//!    decoration plan; step 9 above is the decoration
//!    bucket, so ordering against trees/snow is owed
//!    a BDS diff — do not claim pass parity.
//! 4. Snapshot classification per attempt, REBUILT
//!    after stamping each attempt (the next spike
//!    must see this one's `packed_ice` in the overlay;
//!    within one placement Horizon sees its own body
//!    through `SpikeWorld::written`). Predicate is
//!    `&dyn Fn`; `terrain_block_name` needs
//!    `&mut self`. Extents are
//!    `ice_spike_snapshot_y_range(col.height)` plus
//!    radius `ICE_SPIKE_SNAPSHOT_RADIUS` (3): base
//!    radius <= 3 (height 7..=10, base =
//!    height/4 + rand(2) <= 3) and roots reach only
//!    +-1, so +-3 covers every horizontal query.
//!    Vertically the old `51..=height + 1` box was
//!    WRONG at both ends (pass 5): mirrored layers
//!    write down to support - 9, below 51 on a low
//!    support (where air/replaceable), and layers
//!    write up to support + 51
//!    (lift 3 + tall 39 + layer 9) where earlier
//!    step-9 overlay (trunk, snow layer) or a taller
//!    neighbour column can sit; defaulting those to
//!    air would let layers eat them. So: per
//!    (dx, dz) column collect terrain
//!    `ice_spike_cell_for_name(self.
//!    terrain_block_name(x + dx, y, z + dz,
//!    self.column_at(x + dx, z + dz)))` for y in
//!    y_lo..=max(that column's height + 1, 62) (62 =
//!    top water/ice cell of a submerged column;
//!    taller neighbours included via their own
//!    height), then overlay cells by NAME over the
//!    FULL y_lo..=y_hi range, not blanket-blocked:
//!    `overlay_short(overlay, px, py, pz)` through
//!    `ice_spike_cell_for_name` (short names accepted)
//!    so an earlier spike's `packed_ice` reads
//!    `GroundReplaceable` (roots/layers may merge into
//!    it, vanilla) while a trunk reads `Blocked`.
//!    DONE (G6 pass): the caller records `tops`
//!    beside `snap` and passes
//!    `&ice_spike_snapshot_classifier(&snap, &tops,
//!    y_lo, y_hi)`.
//!    Missing cells above their column's snapshot top
//!    are open air (terrain above `top` is air by
//!    construction: `top >= height + 1` and `>= 62`);
//!    below `y_lo`, inside the terrain box, or outside
//!    the radius they fail safe as `Blocked` (no write
//!    into the unknown). Do NOT reuse
//!    `feature_snapshot` for this: it reports stone
//!    below every column top, which would stop every
//!    root at the surface and misclassify the support.
//! 5. DONE. Stamp each returned cell with `self.put(overlay,
//!    bounds, px, py, pz, ICE_SPIKE_BLOCK)`; cells are
//!    deduplicated, first-write order, stamp-ready —
//!    `put` already clips to bounds and MIN_Y..=MAX_Y;
//!    the decoration bounds carry a 12-block margin
//!    (`cached_decoration`), so a border spike's +-3
//!    reach is stamped whole, not truncated at the
//!    chunk edge. No post-filtering: Horizon's
//!    `place_part`/root tests already decided
//!    replaceability.
//! 6. Delete-local: NOTHING. There is no local
//!    duplicate (grep proof above): the ice_spikes
//!    surface rule (`minecraft:snow` top in worldgen)
//!    is terrain surface, not spikes, and frozen-ocean
//!    icebergs are stamped by the material_stage
//!    extension hook inside `generate` (the old local
//!    iceberg disc in `decorate_chunk` is already
//!    deleted) — a different feature/biome. Both stay;
//!    this is new placement, not a replacement.
//! 7. Owed before claiming vanilla: the exact
//!    `can_place_on` / `can_replace` name sets. They
//!    are not in this repo (no configured-feature JSON
//!    for `ice_spike` on disk; the BDS rule above
//!    carries count/biome/heightmap only), so
//!    `ice_spike_cell_for_name` encodes the Java-shaped
//!    sets (place-on: ice / packed_ice / snow;
//!    replace: air / water / ice / packed_ice) as a
//!    caller mapping, NOT as verified Bedrock truth —
//!    BDS-diff spike density/shape in an ice_spikes
//!    biome and adjust the mapping, not Horizon's
//!    geometry. `snow_layer` deliberately maps
//!    `Blocked` until that diff says otherwise.
//!    Bedrock name harmonisation: snow_block is
//!    `minecraft:snow` in worldgen surface names.

use std::cell::RefCell;
use crate::features::LegacyRandomExt as _;
use std::collections::{HashMap, HashSet};

use crate::features::{bedrock_carver_context, LegacyRandom};
use crate::worldgen::MIN_Y;

/// Block the vanilla `ice_spike` configured feature
/// stamps. The caller writes this Bedrock name;
/// Horizon only computes the cells.
pub const ICE_SPIKE_BLOCK: &str = "minecraft:packed_ice";

/// Attempts per chunk from the Bedrock feature rule
/// `ice_plains_spikes_first_ice_spike_feature`
/// (`iterations: 3`, ice_plains + mutated tags).
/// The biome filter and in-square draw are the
/// caller's (see module header wiring).
pub const ICE_SPIKE_ATTEMPTS_PER_CHUNK: i32 = 3;

/// BDS feature-rule identifier, verbatim (see the
/// module header's BDS contract).
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_FEATURE_RULE: &str =
    "minecraft:ice_plains_spikes_first_ice_spike_feature";

/// Feature the BDS rule places, verbatim.
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_PLACES_FEATURE: &str =
    "minecraft:ice_spike_feature";

/// BDS `placement_pass`, verbatim. The local
/// decoration plan has no first-pass bucket; wiring
/// into step 9 does not claim pass parity (header
/// wiring point 3).
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_PLACEMENT_PASS: &str = "first_pass";

/// BDS biome-filter tags, verbatim: both must hold,
/// which is local biome 140 (`BIOME_ICE_SPIKES`).
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_BIOME_TAGS: [&str; 2] =
    ["ice_plains", "mutated"];

/// BDS x/z distribution extent, verbatim: uniform
/// [0, 16]. Inclusive in the rule JSON — see
/// `ICE_SPIKE_DRAW_BOUND` for why the draw is not 17.
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_BDS_EXTENT: (i32, i32) = (0, 16);

/// Bound actually drawn per axis:
/// `next_int_bound(16)` = 0..=15, like every other
/// decoration body. Whether Bedrock's [0, 16] extent
/// really draws the +16 column (double-weighting
/// chunk borders) is owed a BDS diff; do not change
/// this to 17 without it.
const ICE_SPIKE_DRAW_BOUND: i32 = 16;

/// BDS y distribution, verbatim. The caller maps it
/// to `col.height + 1` (air above the surface); the
/// draw-free descent makes an off-by-one above the
/// support placement-invariant (header point 3).
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) const ICE_SPIKE_Y_QUERY: &str =
    "query.heightmap(variable.worldx, variable.worldz)";

/// Horizontal snapshot radius around the origin:
/// base radius <= 3 (spike height 7..=10, base =
/// height/4 + rand(2)), roots only +-1, descent on
/// the centre column. No Horizon query leaves this
/// box horizontally.
pub const ICE_SPIKE_SNAPSHOT_RADIUS: i32 = 3;

/// Lowest y Horizon's root walk writes
/// (`while p[1] > 50`).
const ICE_SPIKE_ROOT_MIN_Y: i32 = 51;

/// Mirrored lower layers write at most this far
/// below the support cell (layer index <= height-1
/// <= 9, origin lift >= 0).
const ICE_SPIKE_MAX_MIRROR_DROP: i32 = 9;

/// Highest write above the support cell: origin
/// lift <= 3, tall-spike lift <= 39, top layer
/// index <= 9.
const ICE_SPIKE_MAX_RISE: i32 = 3 + 39 + 9;

/// Snapshot y range for a support at `height` (the
/// column top, origin is `height + 1`): every cell
/// Horizon can query or write for this spike lies
/// in `y_lo..=y_hi`, except the centre-column air
/// descent, which stops at the support inside the
/// range. `y_lo` is the lower of the root floor and
/// the mirrored-layer floor; `y_hi` is the tallest
/// possible write. Caller classification outside
/// the range must default air only above `y_hi`
/// and `Blocked` below `y_lo` (module header
/// point 4).
pub fn ice_spike_snapshot_y_range(height: i32)
    -> (i32, i32)
{
    (ICE_SPIKE_ROOT_MIN_Y
        .min(height - ICE_SPIKE_MAX_MIRROR_DROP),
     height + ICE_SPIKE_MAX_RISE)
}

/// Class of a cell ABSENT from the caller's snapshot
/// map. The snapshot inserts terrain only up to each
/// column's `top = max(col.height + 1, 62).min(y_hi)`
/// (plus overlay cells over the full range), so an
/// absent cell above its column's `top` is open air —
/// terrain there is air by construction — and MUST
/// read `Air`, or every Horizon layer above `top`
/// (most of the spike) is silently dropped. Absent
/// at/below `top` but inside `y_lo..=y_hi` cannot
/// happen for a correctly built snapshot and fails
/// safe as `Blocked`, as do cells below `y_lo` and
/// columns outside the snapshot radius
/// (`column_top: None`): no write into the unknown,
/// and a descent landing there places nothing. Above
/// `y_hi` is `Air` (Horizon writes nothing there;
/// only the draw-free descent can query it).
fn ice_spike_snapshot_default(
    py: i32,
    y_lo: i32,
    y_hi: i32,
    column_top: Option<i32>,
) -> SpikeCell {
    if py > y_hi {
        return SpikeCell::Air;
    }
    match column_top {
        Some(top) if py > top && py >= y_lo => SpikeCell::Air,
        _ => SpikeCell::Blocked,
    }
}

/// Ready-made classify closure for the caller's
/// snapshot (module header point 4): a cell present
/// in `snap` reads its recorded class — terrain up
/// to each column's top, overlay by name over the
/// full `y_lo..=y_hi` range, so an earlier spike's
/// `packed_ice` stays `GroundReplaceable` and a
/// trunk/snow layer stays `Blocked` even above the
/// terrain top — and an absent cell falls back to
/// `ice_spike_snapshot_default` against that
/// column's recorded `top` in `tops` (open air above
/// it, fail-safe `Blocked` at/below it, below
/// `y_lo`, or outside the snapshot radius). This is
/// the whole integrator patch surface: build `snap`
/// and `tops` as the header describes and pass
/// `&ice_spike_snapshot_classifier(&snap, &tops,
/// y_lo, y_hi)` to `ice_spike_cells_on`.
pub fn ice_spike_snapshot_classifier<'a>(
    snap: &'a HashMap<(i32, i32, i32), SpikeCell>,
    tops: &'a HashMap<(i32, i32), i32>,
    y_lo: i32,
    y_hi: i32,
) -> impl Fn(i32, i32, i32) -> SpikeCell + 'a {
    move |px, py, pz| {
        snap.get(&(px, py, pz)).copied().unwrap_or_else(|| {
            ice_spike_snapshot_default(
                py, y_lo, y_hi, tops.get(&(px, pz)).copied())
        })
    }
}

/// One BDS iteration's origin draw. Call exactly
/// `ICE_SPIKE_ATTEMPTS_PER_CHUNK` times per chunk,
/// placing each returned spike on the SAME `rng`
/// before the next call (draw/place interleave is
/// the contract; pre-drawing all origins changes
/// the stream). Each call always consumes the lx
/// then lz draws, even when `column_height` rejects
/// the column (`None` = biome is not ice_spikes):
/// BDS spends the iteration either way, with no
/// redraw, retry or refund. `column_height(lx, lz)`
/// returns `Some(col.height)` only for biome-140
/// columns; the origin is then the world air cell
/// `(chunk_x * 16 + lx, height + 1, chunk_z * 16 +
/// lz)`, ready for `ice_spike_cells_on`. Duplicate
/// origins across attempts are kept, as BDS keeps
/// them.
pub fn ice_spike_attempt_origin(
    chunk_x: i32,
    chunk_z: i32,
    rng: &mut LegacyRandom,
    column_height: &dyn Fn(i32, i32) -> Option<i32>,
) -> Option<(i32, i32, i32)> {
    let lx = rng.next_int_bound_panic(ICE_SPIKE_DRAW_BOUND);
    let lz = rng.next_int_bound_panic(ICE_SPIKE_DRAW_BOUND);
    column_height(lx, lz).map(|height| {
        (chunk_x * 16 + lx, height + 1, chunk_z * 16 + lz)
    })
}

/// How one caller cell reads to Horizon's spike.
/// The two ground variants exist because vanilla's
/// sets overlap: ice/packed_ice are both place-on
/// support and replaceable (roots bore through
/// them), while snow is support the spike does not
/// replace. Collapsing them into one "ground" class
/// would either stop every root at the surface or
/// let layers eat the snow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpikeCell {
    /// Air (also cave/void air): Horizon descends
    /// through it and layers may write into it.
    Air,
    /// `can_place_on` support that is NOT
    /// replaceable (snow): descent stops here,
    /// layers/roots do not overwrite it.
    Ground,
    /// Support that is also replaceable (ice,
    /// packed ice): descent stops here, roots and
    /// mirrored layers may overwrite it.
    GroundReplaceable,
    /// Replaceable but not support (water):
    /// layers/roots may overwrite it; a descent
    /// landing here fails the support test.
    Replaceable,
    /// Anything else (stone, dirt, trunks, overlay
    /// decoration): never written, and a descent
    /// landing here fails the support test.
    Blocked,
}

/// Map a Bedrock block name to its spike class;
/// accepts `minecraft:`-prefixed (`terrain_block_name`
/// / `surface_profile`) and short (`overlay_short`)
/// names alike. Java-shaped sets, not BDS-verified —
/// see module header point 7.
pub fn ice_spike_cell_for_name(name: &str) -> SpikeCell {
    // Both shapes occur at the call site:
    // `terrain_block_name` returns `minecraft:`-prefixed
    // names, `overlay_short` returns short names.
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "air" | "cave_air" | "void_air" => SpikeCell::Air,
        "ice" | "packed_ice" => SpikeCell::GroundReplaceable,
        // Bedrock-harmonised snow_block name in
        // worldgen surface output is `minecraft:snow`.
        "snow" | "snow_block" => SpikeCell::Ground,
        "water" | "flowing_water" => SpikeCell::Replaceable,
        _ => SpikeCell::Blocked,
    }
}

/// Synthetic-registry ids (states built in the order
/// in `synthetic_registry` below; a test pins them
/// to the registry's own default-state lookup).
/// Stone is the non-replaceable-ground marker, ice
/// the ground-and-replaceable marker, water the
/// replaceable marker, bedrock the blocked marker:
/// the configured JSON's `can_place_on` matches
/// [stone, ice] and `can_replace` matches
/// [water, ice, packed_ice], which is exactly the
/// `SpikeCell` overlap above.
const SYNTHETIC_AIR: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(0);
const SYNTHETIC_PACKED_ICE:
    horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(3);
const SYNTHETIC_STONE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(4);
const SYNTHETIC_WATER: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(5);
const SYNTHETIC_BEDROCK:
    horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(6);
const SYNTHETIC_ICE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(7);

/// The synthetic Java registry Horizon's feature
/// bindings require (air/cave_air/void_air for the
/// bindings themselves, then the spike markers).
/// No Bedrock name resolves through it for gameplay;
/// it only lets `SpikeFeature::from_json` decode
/// `state`/`can_place_on`/`can_replace`.
fn synthetic_registry() -> horizon_world::registry::BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        Tag::compound([("id", Tag::String(id.into()))])
    };
    // Water MUST carry `level`: FeatureBlockBindings::new
    // builds FluidStateTable over every registry state and
    // FluidState::from_block rejects a liquid without a
    // valid level (crates/horizon-world/src/fluid.rs) —
    // plain water here made bindings construction fail
    // with "invalid liquid block level", panicking every
    // placement test. Ids unchanged, level 0 = source
    // (same fix as snow_freeze pass 3).
    let liquid = |id: &str| {
        Tag::compound([
            ("id", Tag::String(id.into())),
            (
                "properties",
                Tag::compound([("level",
                                 Tag::String("0".into()))]),
            ),
        ])
    };
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            ("DataVersion",
             Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(vec![
                state("minecraft:air"),
                state("minecraft:cave_air"),
                state("minecraft:void_air"),
                state("minecraft:packed_ice"),
                state("minecraft:stone"),
                liquid("minecraft:water"),
                state("minecraft:bedrock"),
                state("minecraft:ice"),
            ])),
            ("defaults", Tag::compound([
                ("minecraft:air", Tag::Int(0)),
                ("minecraft:cave_air", Tag::Int(1)),
                ("minecraft:void_air", Tag::Int(2)),
                ("minecraft:packed_ice", Tag::Int(3)),
                ("minecraft:stone", Tag::Int(4)),
                ("minecraft:water", Tag::Int(5)),
                ("minecraft:bedrock", Tag::Int(6)),
                ("minecraft:ice", Tag::Int(7)),
            ])),
        ]))
        .expect("synthetic spike registry is valid")
}

thread_local! {
    /// Decoded Horizon feature, cached per generation
    /// thread; bindings/registry rebuilt only on a
    /// miss. The feature owns its ids/predicates, no
    /// registry reference escapes.
    static SPIKE_FEATURE: RefCell<
        Option<horizon_world::worldgen::spike::SpikeFeature>> =
        RefCell::new(None);
}

fn spike_feature()
    -> horizon_world::worldgen::spike::SpikeFeature
{
    SPIKE_FEATURE.with(|cache| {
        if let Some(feature) = cache.borrow().as_ref() {
            return feature.clone();
        }
        let registry = synthetic_registry();
        let bindings =
            horizon_world::worldgen::block_feature::
                FeatureBlockBindings::new(
                    &registry,
                    std::collections::BTreeSet::new())
                .expect("synthetic feature bindings are valid");
        let feature =
            horizon_world::worldgen::spike::SpikeFeature::
                from_json(
                    "{\"state\":{\"id\":\
                      \"minecraft:packed_ice\"},\
                      \"can_place_on\":{\"type\":\
                      \"minecraft:matching_blocks\",\
                      \"blocks\":[\"minecraft:stone\",\
                      \"minecraft:ice\"]},\
                      \"can_replace\":{\"type\":\
                      \"minecraft:matching_blocks\",\
                      \"blocks\":[\"minecraft:water\",\
                      \"minecraft:ice\",\
                      \"minecraft:packed_ice\"]}}",
                    &bindings)
                .expect("spike feature JSON is valid");
        *cache.borrow_mut() = Some(feature.clone());
        feature
    })
}

/// Virtual world recording Horizon's writes. A cell
/// reads as the synthetic state for the caller's
/// `SpikeCell` class, except cells Horizon already
/// wrote read back as packed ice — roots and
/// mirrored layers must see the spike's own body
/// (Horizon's root walk continues through its own
/// state and stops at anything else solid).
struct SpikeWorld<'a> {
    placed: Vec<(i32, i32, i32)>,
    written: HashSet<(i32, i32, i32)>,
    classify: &'a dyn Fn(i32, i32, i32) -> SpikeCell,
}

impl SpikeWorld<'_> {
    fn state_at(&self, position: [i32; 3])
        -> horizon_world::registry::BlockStateId
    {
        if self.written.contains(
            &(position[0], position[1], position[2]))
        {
            return SYNTHETIC_PACKED_ICE;
        }
        match (self.classify)(
            position[0], position[1], position[2])
        {
            SpikeCell::Air => SYNTHETIC_AIR,
            SpikeCell::Ground => SYNTHETIC_STONE,
            SpikeCell::GroundReplaceable => SYNTHETIC_ICE,
            SpikeCell::Replaceable => SYNTHETIC_WATER,
            SpikeCell::Blocked => SYNTHETIC_BEDROCK,
        }
    }
    fn record(&mut self, position: [i32; 3]) {
        let cell = (position[0], position[1], position[2]);
        if self.written.insert(cell) {
            self.placed.push(cell);
        }
    }
}

impl horizon_world::worldgen::feature::FeatureWorld
    for SpikeWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId, Self::Error>
    {
        Ok(self.state_at(position))
    }
    fn set_block(&mut self, position: [i32; 3],
                 _state: horizon_world::registry::BlockStateId,
                 _flags: i32)
        -> Result<bool, Self::Error>
    {
        self.record(position);
        Ok(true)
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for SpikeWorld<'_>
{
    fn generation(&self)
        -> horizon_world::worldgen::anchor::
            WorldGenerationContext
    {
        bedrock_carver_context()
    }
    fn min_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MIN_Y)
    }
    fn max_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MIN_Y + 383)
    }
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32, _z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MIN_Y + 383)
    }
    fn any_height_at_least(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _corner: [i32; 2], _size: i32, _y: i32,
    ) -> Result<Option<bool>,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(Some(true))
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.state_at(position))
    }
    fn set_section_block(
        &mut self, position: [i32; 3],
        _state: horizon_world::registry::BlockStateId,
    ) -> Result<(),
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        self.record(position);
        Ok(())
    }
}

/// Vanilla `minecraft:spike` cells, computed by
/// Horizon's own `SpikeFeature::place` against real
/// terrain classes: Horizon descends from `origin`
/// through air to the support cell, tests
/// `can_place_on` there, then builds the tapered
/// spike (mirrored lower layers, discontinuous
/// roots) writing only into air/replaceable cells.
/// Returned cells are stamp-ready (deduplicated,
/// first-write order); the caller only clips to its
/// chunk/overlay bounds and writes `ICE_SPIKE_BLOCK`.
/// No support (descent lands on `Replaceable`/
/// `Blocked`, or air all the way to `MIN_Y + 2`)
/// places nothing and consumes no RNG: Horizon
/// returns before its first draw. Precondition:
/// `origin` is a real world cell (y in
/// `MIN_Y..=MAX_Y`, as `ice_spike_attempt_origin`
/// produces); the ignored Horizon error is its
/// internal work limit, unreachable for bounded
/// origins (descent <= 384 steps, roots/layers
/// bounded by the snapshot constants), so returned
/// cells are never a partial spike in contract use.
pub fn ice_spike_cells_on(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    classify: &dyn Fn(i32, i32, i32) -> SpikeCell,
) -> Vec<(i32, i32, i32)> {
    let feature = spike_feature();
    let mut world = SpikeWorld {
        placed: Vec::new(),
        written: HashSet::new(),
        classify,
    };
    // The virtual world is infallible; a Horizon
    // error here could only be its internal work
    // limit, which the bounded spike sizes prevent.
    let _ = feature.place(
        &mut world, rng, [origin.0, origin.1, origin.2]);
    world.placed
}

/// Ice-spike cells with support already resolved:
/// `origin` must be the air cell directly above
/// ground (the heightmap position), NOT the ground
/// cell itself. Everything below `origin` reads as
/// non-replaceable ground, so this preset grows the
/// above-surface cone only — no roots, no mirrored
/// burial. Prefer `ice_spike_cells_on` when the
/// caller has terrain access; it lets Horizon do
/// the descent and the root walk against real
/// ice/water/snow.
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) fn ice_spike_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
) -> Vec<(i32, i32, i32)> {
    ice_spike_cells_on(origin, rng, &|_, y, _| {
        if y < origin.1 {
            SpikeCell::Ground
        } else {
            SpikeCell::Air
        }
    })
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;

    #[test]
    fn synthetic_ids_match_registry_defaults() {
        let registry = synthetic_registry();
        for (name, id) in [
            ("minecraft:air", SYNTHETIC_AIR),
            ("minecraft:packed_ice", SYNTHETIC_PACKED_ICE),
            ("minecraft:stone", SYNTHETIC_STONE),
            ("minecraft:water", SYNTHETIC_WATER),
            ("minecraft:bedrock", SYNTHETIC_BEDROCK),
            ("minecraft:ice", SYNTHETIC_ICE),
        ] {
            assert_eq!(registry.default_state(name), Some(id),
                       "{name}");
        }
    }

    #[test]
    fn deterministic_deduped_bounded_spike() {
        for seed in 0..40i64 {
            let mut a = LegacyRandom::new(seed);
            let cells = ice_spike_cells((10, 70, 10), &mut a);
            let mut b = LegacyRandom::new(seed);
            assert_eq!(
                cells,
                ice_spike_cells((10, 70, 10), &mut b));
            assert_eq!(a.next_long(), b.next_long());
            assert!(!cells.is_empty(), "seed {seed}");
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            // Base radius <= 3; preset writes nothing
            // below the origin (ground is not
            // replaceable) and the tallest shape is
            // lift 3 + tall-spike 39 + height 10.
            assert!(cells.iter().all(|c|
                (c.0 - 10).abs() <= 3
                    && (70..=70 + 3 + 39 + 9).contains(&c.1)
                    && (c.2 - 10).abs() <= 3),
                "seed {seed}: {cells:?}");
            // The centre column is always written.
            assert!(cells.iter().any(|c| c.0 == 10 && c.2 == 10),
                    "seed {seed}: {cells:?}");
        }
    }

    #[test]
    fn horizon_descends_to_real_support() {
        // Origin floating above ground at y=69: the
        // spike roots at the support, not at the
        // origin, and descent draws no RNG, so the
        // result equals resolving support first.
        let mut rng = LegacyRandom::new(5);
        let cells = ice_spike_cells_on(
            (10, 80, 10), &mut rng,
            &|_, y, _| if y <= 69 {
                SpikeCell::Ground
            } else {
                SpikeCell::Air
            });
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells,
                   ice_spike_cells((10, 70, 10), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn no_support_places_nothing_and_draws_no_rng() {
        // Blocked support, replaceable support and
        // bottomless air all fail Horizon's
        // can_place_on test before any draw.
        for class in [SpikeCell::Blocked,
                      SpikeCell::Replaceable,
                      SpikeCell::Air] {
            let mut rng = LegacyRandom::new(5);
            assert!(ice_spike_cells_on(
                (10, 70, 10), &mut rng,
                &|_, y, _| if y < 70 { class }
                           else { SpikeCell::Air })
                .is_empty(), "{class:?}");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{class:?}");
        }
    }

    #[test]
    fn roots_bore_through_replaceable_ground() {
        // Ice surface over replaceable subsurface:
        // Horizon's centre root column runs from the
        // raised origin down to y=51 (its
        // `while p[1] > 50` bound), through its own
        // packed ice and the ice surface.
        let mut rng = LegacyRandom::new(5);
        let cells = ice_spike_cells_on(
            (0, 70, 0), &mut rng,
            &|_, y, _| match y {
                70.. => SpikeCell::Air,
                69 => SpikeCell::GroundReplaceable,
                _ => SpikeCell::Replaceable,
            });
        assert!(cells.contains(&(0, 51, 0)), "{cells:?}");
        assert!(cells.iter().all(|c| c.1 >= 51),
                "{cells:?}");
        // Non-replaceable ground stops the root at
        // the surface instead: no cell below origin.
        let mut rng = LegacyRandom::new(5);
        let cells = ice_spike_cells_on(
            (0, 70, 0), &mut rng,
            &|_, y, _| if y < 70 {
                SpikeCell::Ground
            } else {
                SpikeCell::Air
            });
        assert!(cells.iter().all(|c| c.1 >= 70),
                "{cells:?}");
    }

    #[test]
    fn blocked_and_snow_cells_are_never_overwritten() {
        // A blocked ring at layer height and snow
        // support: layers write only air/replaceable,
        // so no returned cell may sit on a Blocked or
        // Ground (snow) cell, yet the spike still rises
        // from the snow support.
        let classify = |x: i32, y: i32, z: i32| {
            if y < 70 {
                SpikeCell::Ground
            } else if (x - 10).abs() == 2
                && (z - 10).abs() <= 2
            {
                SpikeCell::Blocked
            } else {
                SpikeCell::Air
            }
        };
        for seed in 0..40i64 {
            let mut rng = LegacyRandom::new(seed);
            let cells =
                ice_spike_cells_on((10, 70, 10), &mut rng,
                                   &classify);
            assert!(!cells.is_empty(), "seed {seed}");
            assert!(cells.iter().all(|&c|
                classify(c.0, c.1, c.2) == SpikeCell::Air),
                "seed {seed}: {cells:?}");
        }
    }

    #[test]
    fn centre_column_run_and_rare_tall_spike() {
        // Centre column: every layer writes (x, layer,
        // z) = centre unconditionally into air, but the
        // visible run can be height - 1 = 6, not 7.
        // Vendored proof (`crates/horizon-world/src/
        // worldgen/spike.rs::place`): the descent stops
        // ON the support cell (y=69 here), the origin
        // lift is `next_int_bound(4)` (0 possible) and
        // height is `next_int_bound(4) + 7` (7
        // possible), while `place_part` writes only
        // air/`can_replace` cells — so lift 0 + height
        // 7 buries layer 0 in this preset's
        // non-replaceable `Ground` and only layers
        // 1..=6 (y=70..=75) are written. Raw small
        // seeds hid this: the first such seed is 4097,
        // which is why this loop runs to 5000.
        // Tall spike: base > 1 and the 1-in-60 draw
        // lift the origin +10..=39, so over 5000 seeds
        // some spike must exceed the non-tall ceiling
        // origin + lift 3 + layer 9.
        let mut saw_tall = false;
        for seed in 0..5000i64 {
            let mut rng = LegacyRandom::new(seed);
            let cells = ice_spike_cells((0, 70, 0), &mut rng);
            let mut centre: Vec<i32> = cells.iter()
                .filter(|c| c.0 == 0 && c.2 == 0)
                .map(|c| c.1).collect();
            centre.sort_unstable();
            let longest = centre.windows(2)
                .fold((1, 1), |(run, best), w| {
                    let run = if w[1] == w[0] + 1 {
                        run + 1
                    } else {
                        1
                    };
                    (run, best.max(run))
                }).1;
            assert!(longest >= 6, "seed {seed}: {centre:?}");
            saw_tall |= centre.iter().any(|&y| y > 70 + 3 + 9);
        }
        assert!(saw_tall, "no tall spike in 5000 seeds");
    }

    #[test]
    fn name_mapping_is_the_documented_sets() {
        for (name, class) in [
            ("minecraft:air", SpikeCell::Air),
            ("minecraft:ice", SpikeCell::GroundReplaceable),
            ("minecraft:packed_ice",
             SpikeCell::GroundReplaceable),
            ("minecraft:snow", SpikeCell::Ground),
            ("minecraft:snow_block", SpikeCell::Ground),
            ("minecraft:water", SpikeCell::Replaceable),
            ("minecraft:stone", SpikeCell::Blocked),
            ("minecraft:dirt", SpikeCell::Blocked),
            ("minecraft:grass_block", SpikeCell::Blocked),
            // Short overlay names classify identically.
            ("air", SpikeCell::Air),
            ("packed_ice", SpikeCell::GroundReplaceable),
            ("snow", SpikeCell::Ground),
            ("water", SpikeCell::Replaceable),
            ("oak_log", SpikeCell::Blocked),
            ("snow_layer", SpikeCell::Blocked),
        ] {
            assert_eq!(ice_spike_cell_for_name(name), class,
                       "{name}");
        }
        assert_eq!(ICE_SPIKE_BLOCK, "minecraft:packed_ice");
        assert_eq!(ICE_SPIKE_ATTEMPTS_PER_CHUNK, 3);
    }

    #[test]
    fn bds_contract_constants_are_verbatim() {
        // Pinned against
        // ice_plains_spikes_first_ice_spike_feature.json
        // (format 1.13.0): if the harvest changes, this
        // test is where the drift surfaces. The sibling
        // ice_patch rule (iterations 2) is a different
        // feature and must not leak into these values.
        assert_eq!(ICE_SPIKE_FEATURE_RULE,
            "minecraft:ice_plains_spikes_first_ice_spike_feature");
        assert_eq!(ICE_SPIKE_PLACES_FEATURE,
            "minecraft:ice_spike_feature");
        assert_eq!(ICE_SPIKE_PLACEMENT_PASS, "first_pass");
        assert_eq!(ICE_SPIKE_BIOME_TAGS,
                   ["ice_plains", "mutated"]);
        assert_eq!(ICE_SPIKE_ATTEMPTS_PER_CHUNK, 3);
        assert_eq!(ICE_SPIKE_BDS_EXTENT, (0, 16));
        // Draw bound stays 16 (0..=15) until a BDS diff
        // proves the inclusive +16 column is really
        // drawn; extent and bound are distinct on
        // purpose, not a typo to "fix" to 17.
        assert_eq!(ICE_SPIKE_DRAW_BOUND, 16);
        assert_eq!(ICE_SPIKE_Y_QUERY,
            "query.heightmap(variable.worldx, variable.worldz)");
    }

    #[test]
    fn attempt_origin_draws_lx_then_lz_and_lifts_height() {
        for seed in 0..40i64 {
            // Negative chunk: world origin must stay
            // inside it, y = height + 1.
            let mut rng = LegacyRandom::new(seed);
            let origin = ice_spike_attempt_origin(
                -2, 3, &mut rng, &|_, _| Some(69))
                .expect("biome accepts");
            let mut expect = LegacyRandom::new(seed);
            let lx = expect.next_int_bound_panic(16);
            let lz = expect.next_int_bound_panic(16);
            assert_eq!(origin, (-32 + lx, 70, 48 + lz),
                       "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
        }
    }

    #[test]
    fn rejected_attempts_still_spend_their_draws() {
        // All 3 iterations biome-rejected: exactly six
        // bound-16 draws are spent, no break/redraw,
        // so the stream matches drawing them by hand.
        let mut rng = LegacyRandom::new(5);
        for _ in 0..ICE_SPIKE_ATTEMPTS_PER_CHUNK {
            assert_eq!(ice_spike_attempt_origin(
                0, 0, &mut rng, &|_, _| None), None);
        }
        let mut expect = LegacyRandom::new(5);
        for _ in 0..2 * ICE_SPIKE_ATTEMPTS_PER_CHUNK {
            expect.next_int_bound_panic(16);
        }
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn draw_place_interleave_is_not_predrawing() {
        // The contract's reason to exist: placing on
        // the same stream between attempt draws gives
        // different later origins than pre-drawing all
        // 3 origins first. Some seed in range must
        // show it; if none does, placement stopped
        // consuming the stream and the wiring note is
        // stale.
        let ground = |_: i32, y: i32, _: i32| {
            if y < 70 { SpikeCell::Ground }
            else { SpikeCell::Air }
        };
        let mut differs = false;
        for seed in 0..200i64 {
            let mut rng = LegacyRandom::new(seed);
            let mut interleaved = Vec::new();
            for _ in 0..ICE_SPIKE_ATTEMPTS_PER_CHUNK {
                let origin = ice_spike_attempt_origin(
                    0, 0, &mut rng, &|_, _| Some(69))
                    .expect("biome accepts");
                interleaved.push(origin);
                ice_spike_cells_on(origin, &mut rng,
                                   &ground);
            }
            let mut rng = LegacyRandom::new(seed);
            let predrawn: Vec<_> =
                (0..ICE_SPIKE_ATTEMPTS_PER_CHUNK)
                    .map(|_| ice_spike_attempt_origin(
                        0, 0, &mut rng, &|_, _| Some(69))
                        .expect("biome accepts"))
                    .collect();
            differs |= interleaved != predrawn;
        }
        assert!(differs,
                "interleave never differed in 200 seeds");
    }

    #[test]
    fn duplicate_attempt_origins_are_kept() {
        // No origin dedup: over enough chunks some
        // chunk draws the same column twice in its 3
        // attempts, and both origins must be returned
        // (both spikes place, merging via overlay).
        let mut saw_duplicate = false;
        for seed in 0..2000i64 {
            let mut rng = LegacyRandom::new(seed);
            let origins: Vec<_> =
                (0..ICE_SPIKE_ATTEMPTS_PER_CHUNK)
                    .map(|_| ice_spike_attempt_origin(
                        0, 0, &mut rng, &|_, _| Some(69))
                        .expect("biome accepts"))
                    .collect();
            let uniq: HashSet<_> =
                origins.iter().collect();
            saw_duplicate |= uniq.len() < origins.len();
        }
        assert!(saw_duplicate,
                "no duplicate origin in 2000 chunks");
    }

    #[test]
    fn snapshot_range_covers_mirror_roots_and_tall_rise() {
        // Normal support: root floor binds below,
        // tall rise binds above.
        assert_eq!(ice_spike_snapshot_y_range(69),
                   (51, 69 + 51));
        // Low support: mirrored layers (support - 9)
        // reach below the root floor, so y_lo follows
        // them down instead of stopping at 51.
        assert_eq!(ice_spike_snapshot_y_range(55),
                   (46, 55 + 51));
        assert_eq!(ICE_SPIKE_SNAPSHOT_RADIUS, 3);
        assert_eq!(ICE_SPIKE_MAX_RISE, 51);
        // Every write over many seeds, on both a
        // normal and a low support, stays inside the
        // snapshot box; some low-support spike really
        // writes below 51 (the pass-5 box bug), and
        // no write exceeds support + MAX_RISE.
        let mut saw_below_51 = false;
        for support in [69, 55] {
            let (y_lo, y_hi) =
                ice_spike_snapshot_y_range(support);
            for seed in 0..2000i64 {
                // Decorrelate the seeds: Horizon's
                // `LegacyRandom::new` is
                // `(seed ^ MULTIPLIER) & MASK` (48-bit
                // Java LCG, `crates/horizon-core/src/
                // random.rs`), so raw seeds 0..2000
                // differ only in low state bits and
                // their first draws (lift/height/base,
                // read from the top bits) take just 16
                // combinations — lift <= 1 with base 3,
                // which a below-51 mirrored layer needs,
                // never occurs (first raw seed that
                // writes below 51 is 4096). Multiplying
                // by the golden-gamma constant spreads
                // the seeds over the full state; the
                // iteration count and assertions are
                // unchanged.
                let mut rng = LegacyRandom::new(
                    seed.wrapping_mul(
                        0x9E37_79B9_7F4A_7C15u64 as i64));
                let cells = ice_spike_cells_on(
                    (0, support + 1, 0), &mut rng,
                    // Centre column supports at
                    // `support`; neighbouring columns
                    // drop away (air below it), so
                    // mirrored layers can write below
                    // the support there. Uniform ground
                    // would block them and hide the
                    // below-51 case.
                    &|x, y, z| if (x == 0 && z == 0
                        && y <= support) || y <= 40 {
                        SpikeCell::Ground
                    } else {
                        SpikeCell::Air
                    });
                assert!(cells.iter().all(|c|
                    c.0.abs() <= ICE_SPIKE_SNAPSHOT_RADIUS
                        && c.2.abs()
                            <= ICE_SPIKE_SNAPSHOT_RADIUS
                        && (y_lo..=y_hi).contains(&c.1)),
                    "support {support} seed {seed}: {cells:?}");
                saw_below_51 |= support == 55
                    && cells.iter().any(|c| c.1 < 51);
            }
        }
        assert!(saw_below_51,
                "no mirrored layer below 51 in 2000 seeds");
    }

    #[test]
    fn origin_on_support_equals_origin_above_it() {
        // Header point 3's invariance, pinned: BDS
        // heightmap may hand back the support cell or
        // the air above it; Horizon's draw-free
        // descent lands on the same support either
        // way, so cells and stream are identical.
        let ground = |_: i32, y: i32, _: i32| {
            if y <= 69 { SpikeCell::Ground }
            else { SpikeCell::Air }
        };
        for seed in 0..40i64 {
            let mut a = LegacyRandom::new(seed);
            let above = ice_spike_cells_on(
                (10, 70, 10), &mut a, &ground);
            let mut b = LegacyRandom::new(seed);
            let on = ice_spike_cells_on(
                (10, 69, 10), &mut b, &ground);
            assert_eq!(above, on, "seed {seed}");
            assert_eq!(a.next_long(), b.next_long(),
                       "seed {seed}");
        }
    }

    #[test]
    fn blocked_overlay_above_terrain_is_not_eaten() {
        // Pass-5 snapshot top: a blocked cell well
        // above the terrain (earlier step-9 overlay,
        // e.g. a trunk at support + 5) inside the
        // tall-rise band must survive; layers write
        // only air/replaceable wherever they reach.
        let classify = |x: i32, y: i32, z: i32| {
            if y <= 69 {
                SpikeCell::Ground
            } else if y == 74 && x.abs() <= 1
                && z.abs() <= 1
            {
                SpikeCell::Blocked
            } else {
                SpikeCell::Air
            }
        };
        for seed in 0..200i64 {
            let mut rng = LegacyRandom::new(seed);
            let cells = ice_spike_cells_on(
                (0, 70, 0), &mut rng, &classify);
            assert!(!cells.is_empty(), "seed {seed}");
            assert!(cells.iter().all(|&c|
                classify(c.0, c.1, c.2) == SpikeCell::Air),
                "seed {seed}: {cells:?}");
        }
    }

    #[test]
    fn snapshot_default_air_above_top_blocked_elsewhere() {
        // Support 69: y_lo..=y_hi = 51..=120, centre
        // column snapshot top = height + 1 = 70.
        let (y_lo, y_hi) = ice_spike_snapshot_y_range(69);
        // The regression: open air above the terrain
        // snapshot must read Air, not Blocked.
        for py in 71..=y_hi {
            assert_eq!(
                ice_spike_snapshot_default(
                    py, y_lo, y_hi, Some(70)),
                SpikeCell::Air, "py {py}");
        }
        assert_eq!(
            ice_spike_snapshot_default(
                y_hi + 1, y_lo, y_hi, None),
            SpikeCell::Air);
        // Inside/below the terrain box and outside the
        // radius: fail safe, never blanket-air.
        for (py, top) in [(70, Some(70)), (51, Some(70)),
                          (50, Some(70)), (80, None),
                          (51, None)] {
            assert_eq!(
                ice_spike_snapshot_default(
                    py, y_lo, y_hi, top),
                SpikeCell::Blocked, "py {py} top {top:?}");
        }
        // Submerged column: top = 62 (ice/water cell),
        // air from 63 up.
        assert_eq!(
            ice_spike_snapshot_default(63, y_lo, y_hi,
                                       Some(62)),
            SpikeCell::Air);
        assert_eq!(
            ice_spike_snapshot_default(62, y_lo, y_hi,
                                       Some(62)),
            SpikeCell::Blocked);
    }

    #[test]
    fn caller_snapshot_shape_needs_the_air_default() {
        // Simulate decorate_ice_spike's snapshot exactly:
        // snow support at 69, terrain inserted only up
        // to top = 70 (air at 70), nothing above in the
        // map. With ice_spike_snapshot_default the spike
        // equals the resolved-support preset (full
        // Horizon shape, same stream); with the as-wired
        // Blocked-for-missing default it truncates at
        // the snapshot top — the bug the integrator
        // patch in the module header removes.
        let (y_lo, y_hi) = ice_spike_snapshot_y_range(69);
        let terrain = |py: i32| {
            if py < 70 { SpikeCell::Ground }
            else { SpikeCell::Air }
        };
        let mut saw_truncation = false;
        for seed in 0..200i64 {
            let fixed = |_: i32, py: i32, _: i32| {
                if py <= 70 { terrain(py) } else {
                    ice_spike_snapshot_default(
                        py, y_lo, y_hi, Some(70))
                }
            };
            let mut rng = LegacyRandom::new(seed);
            let cells = ice_spike_cells_on(
                (0, 70, 0), &mut rng, &fixed);
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(cells,
                       ice_spike_cells((0, 70, 0),
                                       &mut expect),
                       "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
            let broken = |_: i32, py: i32, _: i32| {
                if py <= 70 { terrain(py) }
                else if py > y_hi { SpikeCell::Air }
                else { SpikeCell::Blocked }
            };
            let mut rng = LegacyRandom::new(seed);
            let stub = ice_spike_cells_on(
                (0, 70, 0), &mut rng, &broken);
            assert!(stub.iter().all(|c| c.1 <= 70),
                    "seed {seed}: {stub:?}");
            saw_truncation |= stub.len() < cells.len();
        }
        assert!(saw_truncation,
                "old default never truncated in 200 seeds");
    }

    #[test]
    fn snapshot_classifier_is_the_caller_patch() {
        // The exact integrator surface: snap holds
        // terrain only up to each column's top plus
        // overlay cells over the full range; tops
        // records those tops. Support 69 (top 70),
        // a taller neighbour column (top 80), an
        // earlier spike's packed_ice and a blocked
        // trunk above the terrain.
        let (y_lo, y_hi) = ice_spike_snapshot_y_range(69);
        let mut snap: HashMap<(i32, i32, i32), SpikeCell> =
            HashMap::new();
        let mut tops: HashMap<(i32, i32), i32> =
            HashMap::new();
        for dx in -3..=3 {
            for dz in -3..=3 {
                let top = if (dx, dz) == (2, 0) { 80 } else { 70 };
                tops.insert((dx, dz), top);
                for py in y_lo..=top {
                    snap.insert((dx, py, dz),
                        if py < 70 || (dx, dz) == (2, 0) {
                            SpikeCell::Ground
                        } else {
                            SpikeCell::Air
                        });
                }
            }
        }
        // Overlay by name over the full range.
        snap.insert((1, 75, 0),
            ice_spike_cell_for_name("packed_ice"));
        snap.insert((-1, 75, 0),
            ice_spike_cell_for_name("oak_log"));
        let classify = ice_spike_snapshot_classifier(
            &snap, &tops, y_lo, y_hi);
        // Absent above own top: open air (the fix).
        assert_eq!(classify(0, 71, 0), SpikeCell::Air);
        assert_eq!(classify(0, y_hi, 0), SpikeCell::Air);
        // Recorded cells win over the default,
        // including overlay above the terrain top.
        assert_eq!(classify(1, 75, 0),
                   SpikeCell::GroundReplaceable);
        assert_eq!(classify(-1, 75, 0), SpikeCell::Blocked);
        // Taller neighbour: its recorded terrain is
        // not defaulted to air below its own top.
        assert_eq!(classify(2, 75, 0), SpikeCell::Ground);
        assert_eq!(classify(2, 81, 0), SpikeCell::Air);
        // Fail safe: below y_lo and outside radius.
        assert_eq!(classify(0, y_lo - 1, 0),
                   SpikeCell::Blocked);
        assert_eq!(classify(4, 75, 0), SpikeCell::Blocked);
        assert_eq!(classify(4, y_hi + 1, 0), SpikeCell::Air);
        // Full Horizon shape through the helper on a
        // plain snow-support snapshot equals the
        // resolved-support preset, stream included —
        // no truncation at the snapshot top.
        let mut snap: HashMap<(i32, i32, i32), SpikeCell> =
            HashMap::new();
        let mut tops: HashMap<(i32, i32), i32> =
            HashMap::new();
        for dx in -3..=3 {
            for dz in -3..=3 {
                tops.insert((dx, dz), 70);
                for py in y_lo..=70 {
                    snap.insert((dx, py, dz),
                        if py < 70 { SpikeCell::Ground }
                        else { SpikeCell::Air });
                }
            }
        }
        for seed in 0..200i64 {
            let mut rng = LegacyRandom::new(seed);
            let cells = ice_spike_cells_on(
                (0, 70, 0), &mut rng,
                &ice_spike_snapshot_classifier(
                    &snap, &tops, y_lo, y_hi));
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(cells,
                       ice_spike_cells((0, 70, 0),
                                       &mut expect),
                       "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
        }
    }

    #[test]
    fn snow_layer_on_origin_places_nothing() {
        // pile_snow runs before ice_spike in biome
        // 140's row and snow_layer maps Blocked
        // (header points 1/7): a layer on the origin
        // cell stops Horizon's descent there, the
        // can_place_on test fails, and the attempt
        // places nothing and draws no RNG. Pinned so
        // a mapping change is a deliberate diff, not
        // a silent density change.
        let mut rng = LegacyRandom::new(5);
        assert!(ice_spike_cells_on(
            (0, 70, 0), &mut rng,
            &|_, y, _| if y == 70 {
                ice_spike_cell_for_name("snow_layer")
            } else if y < 70 {
                SpikeCell::Ground
            } else {
                SpikeCell::Air
            }).is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }
}
