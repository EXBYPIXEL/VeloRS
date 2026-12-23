//! live48 lane: nether replace-blobs
//! (`minecraft:netherrack_replace_blobs`, configured
//! `basalt_blobs` / `blackstone_blobs`).
//!
//! Real API, no reimplementation of placement: every
//! stamped cell is computed by Horizon's own
//! `horizon_world::worldgen::replace_blobs::
//! ReplaceBlobsFeature::place` (vendored
//! `crates/horizon-world/src/worldgen/replace_blobs.rs`),
//! reached through the existing Bedrock-boundary wrapper
//! `crate::features::horizon_replace_blob_cells_in`
//! (synthetic Java registry + virtual predicate world
//! there; origin clamp/descent, per-axis uniform radius
//! draws and the Manhattan-shell walk are Horizon's).
//! This file adds the nether presets (kind -> Bedrock
//! block name, radius 3..=7, nether bounds 0..=127),
//! stamp-ready `(pos, kind)` pairs, a
//! borrowing-predicate entry that is caller-ready TODAY
//! despite the `'static` bound in `features.rs` (below),
//! and -- pass5 -- a one-call stamp-bounds gate plus a
//! wrapping-arithmetic mirror so the borrowing entry
//! stays cell-for-cell identical to the `'static` entry
//! even at `i32` bound extremes, hardened in pass6
//! with Horizon's descent work limit mirrored into the
//! snapshot scan (points 8-9 below) so huge generic
//! bounds cannot make the borrowing entry probe
//! billions of cells the `'static` entry never would.
//! Pass9 adds `ReplaceBlobStamp::is_stampable`, the
//! whole stamp gate (bounds + fresh occupancy) in
//! one call, and syncs this header to the live
//! caller that landed after pass8. Pass10 mirrors
//! the `features.rs` direct-preset audit guards
//! (overspan / i32-extreme bounds, edge origin) in
//! the borrowing entry, which otherwise probed the
//! caller's predicate -- up to the descent limit --
//! for inputs the `'static` entry now rejects
//! before any probe, and re-pins the extreme tests
//! that audit invalidated. Pass11 re-verifies the
//! live caller (it now calls `is_stampable`, closing
//! the pass9 adoption), re-syncs drifted line refs,
//! and pins the remaining equivalence edges: radius
//! 12 / wide radius ranges across seeds and predicate
//! shapes, degenerate spans 0..=2, the origin-y edge
//! margin, the generic worst-case probe count as an
//! actual count (not just the constant), and the
//! stamp gate under inverted / i32-extreme bounds.
//! Nothing here
//! stamps a chunk, samples an origin, or rolls
//! placement tries; the caller owns all three.
//!
//! LIVE (G4 re-grep, 2026-12-16):
//! `src/lib.rs:227` declares `pub mod live48;`,
//! `src/live48/mod.rs:48` declares this module, and
//! `src/dimensions.rs` `nether_decor_pre_delta`
//! (line 4990, called by `nether_decorate` line
//! 4753 at line 4767; blob call at line 5163,
//! `is_stampable` gate 5182, `dim_put` output 5185)
//! is the production caller (re-grepped 2026-12-17):
//! after the ore and soul-sand loops, before the
//! glowstone/surface rolls, gated on the chunk
//! containing a basalt-deltas column, it runs
//! `nether_replace_blob_stamps_borrowing` per
//! kind/try exactly per the contract below
//! (origin-column biome gate, terrain-only cache,
//! fresh occupancy, collect -> stamp -> next try,
//! `stamp.is_stampable(bounds, ..)` before
//! `dim_put`). The local subsurface band
//! (`basalt_delta_subsurface_name`) was deleted in
//! that same dimensions change -- grep now finds
//! the name only in this header's history -- so
//! delta interiors are the netherrack target these
//! shells replace. G4 demotion: the plain
//! `'static` nether entries, `configured_id` and
//! the probe-bound constants had zero production
//! caller and are now test-only; the generic and
//! borrowing intermediates are private, so the
//! only production surface is
//! `nether_replace_blob_stamps_borrowing` plus
//! `ReplaceBlobKind`/`ReplaceBlobStamp` (all
//! `pub(crate)`). Live is not vanilla-proven: the BDS gate below
//! (Java try counts, decoration order, counts vs
//! BDS) is still open, no cargo was run in this
//! lane, and EXBY's phone test is still owed. Do
//! not count basalt-deltas generation as vanilla
//! or phone-verified on this file. The dimensions
//! pin `bh_replace_blobs_wired_band_deleted`
//! (line 9912) owns existence on the production
//! path; the tests below pin delegation / presets /
//! snapshot equivalence / the stamp gate only.
//!
//! Preset numbers are Java placed/configured-feature
//! data (Minecraft Wiki, "Blob": basalt and blackstone
//! blobs, radius 3-7, 75 / 25 tries per chunk, y
//! 0..127, basalt deltas only), NOT Bedrock-verified:
//! no BDS count in this tree pins replace-blobs on
//! Bedrock, and the deleted local band was
//! BDS-calibrated without them. The live caller
//! rolls the Java counts as a trial; that is not a
//! claim that Bedrock rolls them (BDS gate below).
//!
//! Lifetime / overlay contract (pass4; pass5 adds
//! points 6-7, pass6 points 8-9 hardening, pass7
//! point 10 caller-cache audit).
//! `features.rs` still requires
//! `F: Fn(i32, i32, i32) -> bool + 'static`
//! (`horizon_replace_blob_cells_in`,
//! features.rs line 1605), and
//! the dimensions caller borrows `&Gen` + `&Overlay`
//! in its predicate (`Gen` is not `Clone`, Rc caches
//! in `src/worldgen.rs`), so the plain entries below
//! still cannot be called from `nether_decorate`.
//! The `*_borrowing` entries removed that blocker
//! inside this file, with no shared-file edit, and
//! are what the live caller uses:
//!
//! 1. They take `F: FnMut(i32, i32, i32) -> bool`
//!    with NO `'static` bound, so the closure may
//!    borrow `&Gen`, `&Overlay`, and a caller cache.
//! 2. They scan Horizon's descent column with that
//!    predicate ONLY to bound a snapshot: clamp y to
//!    `min_y + 1..=max_y`, probe down to `min_y + 2`,
//!    first target is the centre. No target (or an
//!    origin at/below `min_y + 1`) returns empty with
//!    no RNG consumed, exactly Horizon's no-place
//!    cases. This scan decides nothing about
//!    placement; Horizon re-runs its own descent.
//! 3. They snapshot every target cell in the
//!    Manhattan ball of radius `radius_max` (7 for
//!    nether) around that centre into an owned
//!    `HashSet`, then delegate to the `'static`
//!    entry with a closure owning the set. Every
//!    cell Horizon can probe is answered identically:
//!    descent probes above the centre are non-target
//!    by the scan, the centre is in the ball, and
//!    shell probes satisfy Manhattan depth
//!    `<= max(rx, ry, rz) <= radius_max`, i.e. lie in
//!    the ball. For a pure predicate the result is
//!    cell-for-cell, order-for-order, draw-for-draw
//!    the borrowing-predicate Horizon call (pinned
//!    by test against the `'static` entry). If the
//!    predicate's answers change mid-call, the
//!    defined semantics are the frozen snapshot.
//! 4. Probe bound: descent `<= 126` + ball(7) `575`
//!    = `NETHER_REPLACE_BLOB_MAX_PREDICATE_PROBES`
//!    (701) predicate calls per nether try, centre
//!    probed twice. That is the price of not editing
//!    `features.rs`; dropping its `'static` bound
//!    (lifetime on `HorizonCellWorld`, see git
//!    history of this header) remains an optional
//!    optimisation, no longer a prerequisite. The
//!    `FnMut` bound lets the caller cache per-column
//!    facts across those probes.
//! 5. Overlay semantics: the predicate must be true
//!    exactly on cells the caller is willing to
//!    overwrite -- terrain name ==
//!    `kind.target_name()` AND not already occupied
//!    in the overlay. The snapshot freezes the
//!    overlay at try start, so tries MUST be
//!    interleaved collect -> stamp -> next try with
//!    a fresh predicate/snapshot; batching all tries
//!    before stamping would let a later blob target
//!    cells an earlier blob already wrote, which
//!    vanilla's sequential `setBlock` never does.
//!    Within one shell no such guard is needed: the
//!    written block is not the target block.
//! 6. Stamp clipping is the caller's: stamps may
//!    fall outside the caller's x/z bounds and
//!    outside nether y (shell around a centre near
//!    the roof or floor). `dim_put`
//!    (`dimensions.rs:2003`) clips x/z to bounds but
//!    accepts y 0..=255, so the caller must ALSO
//!    gate on nether y or a roof shell writes basalt
//!    above y=127 into the overlay.
//!    `stamp.in_stamp_bounds(bounds)` is that bounds
//!    gate in one call (x/z half-open exactly as
//!    `dim_put`, y 0..=127), and pass9's
//!    `stamp.is_stampable(bounds, |pos| occupied)`
//!    folds in the stamp-time occupancy re-check:
//!    the snapshot froze occupancy at collect time,
//!    so anything stamped between collect and stamp
//!    would otherwise be silently overwritten. The
//!    live caller calls `is_stampable` (pass11
//!    re-grep; it open-coded the two halves in
//!    pass9), behaviour-identical including
//!    short-circuit (occupancy is not probed for an
//!    out-of-bounds stamp). Inverted or empty x/z
//!    bounds stamp nothing and probe no occupancy;
//!    i32-extreme bounds are comparison-only, no
//!    arithmetic to overflow (pinned pass11).
//! 7. Spill semantics as wired (pass9 correction --
//!    pass8 assumed chunk-tight bounds): (a) the
//!    live `bounds` is the decor margin, chunk +-6
//!    (`dim_decor`, dimensions.rs:5890), merged 3x3
//!    by the caller, so shells spill up to 6 cells
//!    into neighbour chunks and only the extreme
//!    7th cell is clipped and lost; a border cell
//!    can be stamped by two neighbours' blobs and
//!    merge order decides (vanilla writes across
//!    the border via its feature region; neither
//!    neighbour compensates cell-for-cell for the
//!    clipped 7th cell). (b) Biome spill
//!    is NOT clipped: the gate is on the origin
//!    column only, and the predicate answers per
//!    cell, so a shell centred in basalt deltas
//!    replaces netherrack up to 7 cells into an
//!    adjacent biome -- that matches vanilla's
//!    origin-gated placed feature, do not add a
//!    per-cell biome gate. (c) Order as wired:
//!    after the ore and soul-sand loops, so the
//!    occupied guard protects ores/debris/soul sand;
//!    later decor in the same chunk (glowstone,
//!    delta feature -- whose overlay classifier
//!    treats basalt/blackstone as overwritable
//!    terrain -- basalt column, surface rolls) can
//!    still overwrite blob cells. Whether that
//!    matches vanilla decoration order is part of
//!    the BDS diff, not settled here.
//! 8. Input guards + descent work limit (pass10,
//!    superseding pass6): `features.rs` now rejects
//!    inverted, i32-extreme-touching or overspan
//!    (> 4096) bounds and origins within 4096 of an
//!    i32 extreme before any probe or RNG draw
//!    (`validate_dimension_bounds` line 5021,
//!    `validate_feature_origin` line 5063, applied
//!    in `horizon_replace_blob_cells_in`). The
//!    borrowing entry mirrors both guards exactly,
//!    before its scan, so equivalence includes
//!    probe count: without the mirror it probed the
//!    caller's predicate up to Horizon's descent
//!    work limit (`REPLACE_BLOB_DESCENT_PROBE_LIMIT`,
//!    1,048,576, vendored replace_blobs.rs:95) for
//!    inputs the `'static` entry rejects instantly
//!    -- wasted terrain sampling in the live shape,
//!    and a panic/side-effect surface the static
//!    entry does not have. With the span cap the
//!    descent probes at most 4,095 cells, so the
//!    mirrored work-limit budget in the scan is now
//!    unreachable defence, kept so a future loosening
//!    of the span cap cannot reintroduce an unbounded
//!    scan; if either features guard changes, this
//!    mirror must change with it -- boundary tests
//!    pin span 4096 accepted / 4097 rejected and
//!    the origin margin. Generic worst case is
//!    therefore `REPLACE_BLOB_MAX_PREDICATE_PROBES`
//!    (4,095 + radius-12 ball 2,625 = 6,720). The
//!    live nether call (bounds 0..=127, in-chunk
//!    origin) never trips either guard, so pass10
//!    changes no production output; it restores the
//!    borrowing == `'static` contract the audit
//!    broke and stops the extreme tests asserting
//!    placements the guarded delegate no longer
//!    returns.
//! 9. Impure predicates and panics (pass6): purity
//!    (point 3) is a caller obligation, and the
//!    defined fallback is exact -- the result equals
//!    the `'static` entry run on the frozen snapshot
//!    predicate, and the caller's predicate is never
//!    called again once the snapshot is taken. That
//!    means a predicate that flips mid-call can lose
//!    the centre (true in the scan, false when the
//!    snapshot re-probes it: delegate finds no centre,
//!    empty, no RNG) or shift it (false above the
//!    centre in the scan, true there in the snapshot:
//!    Horizon's re-descent centres on the higher
//!    snapshot cell). Both are pinned by test so the
//!    semantics cannot drift silently. A predicate
//!    panic during scan or snapshot propagates with
//!    the RNG untouched and no stamps returned --
//!    delegation (the only RNG consumer) has not
//!    started -- so the caller may retry the same try
//!    with the same stream state.
//! 10. Caching across tries (pass7 caller audit):
//!    the `FnMut` bound invites a memoising
//!    predicate, and the live caller's predicate is
//!    expensive -- `nether_terrain_name` samples the
//!    density graph twice per probe, up to 701
//!    probes per try and 100 Java tries per chunk.
//!    Cache the TERRAIN half only
//!    (`terrain == kind.target_name()`, pure in
//!    `gen` + pos, same target for both kinds, so
//!    one cache serves the whole chunk loop) and
//!    re-check overlay occupancy fresh on every
//!    probe. Caching the whole predicate answer
//!    across tries is a bug: occupancy changes when
//!    the previous try stamps (point 5), so a stale
//!    `true` would let a later blob re-target cells
//!    an earlier blob wrote. Within one try a
//!    whole-answer cache is harmless but nearly
//!    useless (each ball cell is probed once; only
//!    descent cells inside the ball repeat). The
//!    live caller carries the terrain cache; a
//!    test pins that stamped cells stay protected
//!    despite cached terrain `true`s.
//!
//! Live wiring (done in dimensions.rs, not this
//! lane; re-verified pass11). `nether_decorate`
//! (dimensions.rs:4223), blob call line 4400:
//! chunk-level basalt-deltas guard (non-delta
//! chunks draw nothing, so their later decor rolls
//! are unmoved), then per kind in
//! [Basalt, Blackstone], per
//! `kind.java_tries_per_chunk()`: in-chunk origin
//! x/z, y uniform 0..=127, origin column gated on
//! `nether_biome_at(gen, x, z) ==
//! BIOME_BASALT_DELTAS` (lines 2348 / 1546), legacy
//! stream seeded via `nether_legacy` (line 3269),
//! borrowing collect with terrain-only cache +
//! fresh occupancy (point 10), stamp gated on the
//! pass9 one-call `is_stampable` (adopted by the
//! caller since pass10), interleaved per try
//! (point 5), exactly:
//! ```ignore
//! for stamp in stamps {
//!     if stamp.is_stampable(bounds, |pos| {
//!         overlay.contains_key(&pos)
//!     }) {
//!         dim_put(overlay, bounds, stamp.pos.0,
//!                 stamp.pos.1, stamp.pos.2,
//!                 stamp.bedrock_name());
//!     }
//! }
//! ```
//! Origin sampling, try counts and stream seeding
//! are the trial shape, not vanilla placed-feature
//! RNG: they consume the decor stream, so every
//! later decor roll in a delta chunk shifts. That,
//! plus the Java-only try counts, is why the BDS
//! gate below stays open despite the wiring.
//!
//! Delete-local: DONE in the wiring change. The
//! local substitute `basalt_delta_subsurface_name`
//! (blackstone in 3-layer bands, else basalt) is
//! deleted; delta subsurface falls through to
//! plain netherrack (the blob target) plus the
//! kept rules: the outside-deltas blackstone hash
//! 607 (`dimensions.rs:3132`, `hash3(.., 607) >
//! 0.987` -- the separate Bedrock blackstone
//! ore-blob analogue, y 5..=36, no biome guard, so
//! it also fires inside deltas and its cells are
//! not blob targets), gravel hash 608, and the
//! delta surface magma/blackstone depth rule (a
//! material rule, not a blob).
//!
//! BDS gate, still open and not waived by wiring:
//! a BDS basalt-deltas origin diff (basalt /
//! blackstone per-chunk counts, ratio, depth
//! distribution; dimensions census asserts
//! re-pinned only from printed actuals, never
//! weakened to absorb blob counts). 75 + 25
//! radius-3..7 shells per chunk is a large count
//! change against the deleted BDS-calibrated band,
//! and Bedrock may not roll the Java feature at
//! all; if the diff says it does not, the honest
//! outcome is the reverse change: restore the
//! band, delete this file and the `features.rs`
//! replace-blob wrapper instead of leaving a dead
//! wrapper. Then EXBY phone test in basalt deltas.
//! No cargo was run for this file in this lane
//! (pass11: caller re-verified incl. `is_stampable`
//! adoption, drifted line refs re-synced --
//! dimensions.rs is being edited in parallel, so
//! its refs drift fastest -- plus the equivalence
//! edge tests above; vendored descent limit re-read
//! at replace_blobs.rs:95, unchanged 1,048,576;
//! shell depth still stops at `max(rx, ry, rz)`, so
//! the radius_max Manhattan snapshot still covers
//! every probe). Line refs above re-grepped
//! 2026-12-17 (lib.rs:227, mod.rs:48,
//! features.rs:1605, dimensions.rs:4753/4767/4990/
//! 5139/5163/5182/5185/9912); other historical refs
//! in this header may have drifted with parallel
//! edits and are not load-bearing.

use crate::features::{horizon_replace_blob_cells_in, LegacyRandom};
use horizon_core::random::RandomSource as _;
use std::collections::HashSet;

/// Bedrock nether build bounds (dimensions facts:
/// nether is y 0..=127 here, not Java's 0..=255).
/// Passing overworld bounds instead would let shells
/// stamp above the nether roof and would skip the
/// vanilla floor rule (an origin at or below
/// `min_y + 1` places nothing, no radius draw).
const NETHER_MIN_Y: i32 = 0;
const NETHER_MAX_Y: i32 = 127;

/// The two vanilla `netherrack_replace_blobs`
/// configured features. Both replace netherrack in
/// basalt deltas with radius uniform 3..=7 per axis;
/// they differ only in the written block and the
/// Java placed-feature try count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplaceBlobKind {
    /// `minecraft:basalt_blobs`.
    Basalt,
    /// `minecraft:blackstone_blobs`.
    Blackstone,
}

impl ReplaceBlobKind {
    /// Configured-feature id (Java data; Bedrock
    /// presence unverified, see module header).
    #[cfg(all(test, feature = "g4-tests"))]
    const fn configured_id(self) -> &'static str {
        match self {
            Self::Basalt => "minecraft:basalt_blobs",
            Self::Blackstone => "minecraft:blackstone_blobs",
        }
    }

    /// Bedrock block name to stamp. Basalt is the
    /// plain block in both editions (axis state is
    /// the pillar's, not the blob's); blackstone is
    /// the same name in both.
    const fn bedrock_name(self) -> &'static str {
        match self {
            Self::Basalt => "minecraft:basalt",
            Self::Blackstone => "minecraft:blackstone",
        }
    }

    /// The only block either feature replaces. The
    /// caller's predicate must answer exactly this
    /// (plus its own overlay-occupied guard); a
    /// looser predicate (any solid) would let shells
    /// eat nylium, soul soil, bedrock and ores,
    /// which vanilla never does.
    pub(crate) const fn target_name(self) -> &'static str {
        "minecraft:netherrack"
    }

    /// Uniform radius range, sampled independently
    /// per axis by Horizon (three draws, x/y/z).
    const fn radius_range(self) -> (i32, i32) {
        (3, 7)
    }

    /// Java placed-feature tries per chunk. Trial
    /// input for the live caller only — not a Bedrock
    /// claim (module header, BDS gate).
    pub(crate) const fn java_tries_per_chunk(self) -> i32 {
        match self {
            Self::Basalt => 75,
            Self::Blackstone => 25,
        }
    }
}

/// One stamp-ready cell: position plus which blob
/// kind wrote it, in Horizon's write order. Cells
/// are already target-filtered by Horizon against
/// the caller's predicate; the caller only clips to
/// its chunk/overlay bounds (e.g. `dim_put`) and
/// writes `bedrock_name()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReplaceBlobStamp {
    pub(crate) pos: (i32, i32, i32),
    // No production reader (caller uses `bedrock_name()`);
    // kept private, tests are in-module.
    kind: ReplaceBlobKind,
}

impl ReplaceBlobStamp {
    /// Bedrock block name to stamp at `pos`.
    pub(crate) const fn bedrock_name(self) -> &'static str {
        self.kind.bedrock_name()
    }

    /// Whether `pos` is inside nether build height.
    /// Shells around a centre near the floor/roof
    /// produce stamps outside it; the caller must
    /// skip those (module header, contract point 6:
    /// `dim_put` alone would accept y up to 255).
    /// Chunk x/z clipping stays the caller's too.
    const fn in_nether_y_bounds(self) -> bool {
        self.pos.1 >= NETHER_MIN_Y && self.pos.1 <= NETHER_MAX_Y
    }

    /// The whole stamp gate in one call: inside the
    /// caller's chunk x/z `bounds` -- `(min_x, min_z,
    /// max_x, max_z)`, half-open exactly as `dim_put`
    /// (`dimensions.rs:2003`: `bounds.0 <= x <
    /// bounds.2`, `bounds.1 <= z < bounds.3`) -- AND
    /// inside nether y 0..=127, which `dim_put` alone
    /// does not enforce (it accepts y 0..=255).
    /// Stamps failing this are dropped, not deferred
    /// past the decor margin (module header,
    /// contract point 7a). Overlay occupancy is
    /// deliberately not checked here -- use
    /// `is_stampable` for bounds + the stamp-time
    /// occupancy re-check in one call (point 6).
    const fn in_stamp_bounds(
        self,
        bounds: (i32, i32, i32, i32),
    ) -> bool {
        self.in_nether_y_bounds()
            && bounds.0 <= self.pos.0
            && self.pos.0 < bounds.2
            && bounds.1 <= self.pos.2
            && self.pos.2 < bounds.3
    }

    /// The whole stamp gate in one call (pass9):
    /// `in_stamp_bounds(bounds)` AND not already
    /// occupied in the caller's overlay at stamp
    /// time (module header, contract point 6). The
    /// occupancy probe is short-circuited -- never
    /// called for an out-of-bounds stamp. This is
    /// the exact gate the live `nether_decorate`
    /// caller calls (pass11 re-grep), replacing its
    /// former open-coded pair with no behaviour
    /// change. `occupied`
    /// receives the stamp position; pass
    /// `|pos| overlay.contains_key(&pos)`.
    pub(crate) fn is_stampable(
        self,
        bounds: (i32, i32, i32, i32),
        occupied: impl FnOnce((i32, i32, i32)) -> bool,
    ) -> bool {
        self.in_stamp_bounds(bounds) && !occupied(self.pos)
    }
}

/// Generic entry: Horizon's replace-blob shell for
/// an explicit radius range and dimension bounds,
/// against real terrain via `is_target`. Delegates
/// unchanged to
/// `features::horizon_replace_blob_cells_in`, so
/// its contract is inherited exactly: Horizon clamps
/// the origin to `min_y + 1..=max_y`, descends to
/// the first target cell (a heightmap/air origin
/// above the target is correct input), samples the
/// radius per axis, and returns only target cells
/// in the shell. Invalid radii (outside 0..=12, or
/// min > max), inverted / i32-extreme-touching /
/// overspan (> 4096) bounds, or an origin within
/// 4096 of an i32 extreme return no cells, probe
/// nothing and consume no RNG (features.rs guards,
/// module header point 8); an origin at or below
/// `min_y + 1`, or with no target below it, also
/// places nothing and consumes no radius draw.
///
/// The `'static` bound mirrors the current
/// `features.rs` API; a caller whose predicate must
/// borrow terrain/overlay state uses
/// `replace_blob_cells_borrowing` instead (module
/// header, lifetime contract).
fn replace_blob_cells_with_radius<F>(
    origin: (i32, i32, i32),
    radius_min: i32,
    radius_max: i32,
    min_y: i32,
    max_y: i32,
    rng: &mut LegacyRandom,
    is_target: F,
) -> Vec<(i32, i32, i32)>
where
    F: Fn(i32, i32, i32) -> bool + 'static,
{
    horizon_replace_blob_cells_in(
        origin, radius_min, radius_max, rng, min_y, max_y, is_target,
    )
}

/// One nether blob try: the kind's radius 3..=7
/// shell in nether bounds 0..=127. `is_target` must
/// be true exactly on replaceable netherrack the
/// caller is willing to overwrite (terrain name ==
/// `kind.target_name()` and not already occupied in
/// the caller's overlay). Biome gating, origin
/// sampling and try counts are the caller's (module
/// header, live wiring); this function places at most one
/// shell and consumes exactly Horizon's three radius
/// draws when it places, none when it does not.
#[cfg(all(test, feature = "g4-tests"))]
fn nether_replace_blob_cells<F>(
    kind: ReplaceBlobKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    is_target: F,
) -> Vec<(i32, i32, i32)>
where
    F: Fn(i32, i32, i32) -> bool + 'static,
{
    let (radius_min, radius_max) = kind.radius_range();
    replace_blob_cells_with_radius(
        origin,
        radius_min,
        radius_max,
        NETHER_MIN_Y,
        NETHER_MAX_Y,
        rng,
        is_target,
    )
}

/// `nether_replace_blob_cells` with the kind carried
/// on every cell. Collection and stamping are
/// separate phases, but per try, never batched
/// across tries (module header, contract point 5).
#[cfg(all(test, feature = "g4-tests"))]
fn nether_replace_blob_stamps<F>(
    kind: ReplaceBlobKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    is_target: F,
) -> Vec<ReplaceBlobStamp>
where
    F: Fn(i32, i32, i32) -> bool + 'static,
{
    nether_replace_blob_cells(kind, origin, rng, is_target)
        .into_iter()
        .map(|pos| ReplaceBlobStamp { pos, kind })
        .collect()
}

/// Cells in a Manhattan ball of radius `r`
/// (`r <= 12` here): 1, 7, 25, 63, ..., 575 at
/// r = 7, 2,625 at r = 12. Snapshot probe count and
/// capacity both come from this, so the probe-bound
/// constants below cannot drift from the walk.
const fn manhattan_ball_cells(r: i32) -> usize {
    let r = r as usize;
    (2 * r + 1) * (2 * r * r + 2 * r + 3) / 3
}

/// Horizon's descent work limit, mirrored (module
/// header, contract point 8): vendored
/// `ReplaceBlobsFeature::place`
/// (`crates/horizon-world/src/worldgen/
/// replace_blobs.rs:95`) probes at most this many
/// descent cells before erroring, and `features.rs`
/// discards that error. Since pass10 the guarded
/// entries reject overspan bounds before probing,
/// so this limit is unreachable through them; the
/// borrowing scan keeps the budget as defence. If
/// the vendored limit changes, change this with it.
const REPLACE_BLOB_DESCENT_PROBE_LIMIT: usize = 1_048_576;

/// `features.rs` input guards, mirrored in the
/// borrowing entry (module header, contract point
/// 8): `MAX_FEATURE_DIMENSION_SPAN` (features.rs:
/// 5013, applied by `validate_dimension_bounds`
/// line 5021) and `FEATURE_ORIGIN_EDGE_MARGIN`
/// (line 5057, `validate_feature_origin` line
/// 5063). Private there, so mirrored here; if
/// either changes, change these with it -- the
/// boundary tests pin the current values.
const MAX_DIMENSION_SPAN: i64 = 4096;
const ORIGIN_EDGE_MARGIN: i32 = 4096;

/// Worst-case predicate probes for one generic
/// borrowing try (pass10): descent over the widest
/// accepted span (4096, so at most 4,095 probed
/// cells: clamped origin down to `min_y + 2`) plus
/// the radius-12 Manhattan ball (2,625).
#[cfg(all(test, feature = "g4-tests"))]
const REPLACE_BLOB_MAX_PREDICATE_PROBES: usize =
    4_095 + manhattan_ball_cells(12);

/// Worst-case predicate probes for one nether
/// borrowing try: descent column (y 127 down to 2 =
/// 126) plus the radius-7 Manhattan ball (575). The
/// centre is probed twice (scan + ball). A try that
/// finds no target probes only the descent column;
/// an origin at/below the floor probes nothing.
#[cfg(all(test, feature = "g4-tests"))]
const NETHER_REPLACE_BLOB_MAX_PREDICATE_PROBES: usize =
    126 + manhattan_ball_cells(7);

/// Borrowing-predicate generic entry: same Horizon
/// shell as `replace_blob_cells_with_radius`, but
/// `is_target` may borrow caller state (`&Gen`,
/// `&Overlay`, a cache) -- no `'static` bound.
/// `FnMut`, so the closure may memoise per-column
/// facts across probes; it must still answer purely
/// (same cell, same answer) for the equivalence in
/// the module header to be the vanilla one.
///
/// Mechanism (contract points 2-3): scan the descent
/// column to find the centre Horizon will find,
/// snapshot target cells in the Manhattan ball of
/// radius `radius_max` around it, delegate to the
/// `'static` entry owning that snapshot. Invalid
/// radii (outside 0..=12, or min > max), inverted /
/// i32-extreme-touching / overspan (> 4096) bounds,
/// or an origin within 4096 of an i32 extreme
/// return no cells, probe nothing and consume no
/// RNG -- the features.rs guards mirrored exactly
/// (contract point 8); an origin at or below
/// `min_y + 1` likewise; no target in the descent
/// column probes the column only and consumes no
/// RNG. Coordinates and the `min_y + 1` floor wrap
/// exactly as Horizon's shell offsets and clamp do,
/// and the scan stops at Horizon's descent work
/// limit (contract point 8), so equivalence with
/// the `'static` entry -- cells, order, RNG, and
/// probe count -- holds even at `i32` bound and
/// origin extremes, where both entries now reject
/// before probing (pinned by test). Impure predicates
/// and panics follow contract point 9.
fn replace_blob_cells_borrowing<F>(
    origin: (i32, i32, i32),
    radius_min: i32,
    radius_max: i32,
    min_y: i32,
    max_y: i32,
    rng: &mut LegacyRandom,
    mut is_target: F,
) -> Vec<(i32, i32, i32)>
where
    F: FnMut(i32, i32, i32) -> bool,
{
    // Pass10: mirror the features.rs guards applied
    // inside the delegate (`validate_dimension_
    // bounds` + `validate_feature_origin`, contract
    // point 8) BEFORE probing, so rejected inputs
    // probe nothing here exactly as in the 'static
    // entry. Without this the scan below probed the
    // caller's predicate up to the descent limit
    // for bounds/origins the delegate then rejected
    // unseen.
    let origin_lo = i32::MIN + ORIGIN_EDGE_MARGIN;
    let origin_hi = i32::MAX - ORIGIN_EDGE_MARGIN;
    if radius_min < 0
        || radius_max > 12
        || radius_min > radius_max
        || min_y > max_y
        || min_y == i32::MIN
        || max_y == i32::MAX
        || i64::from(max_y) - i64::from(min_y)
            > MAX_DIMENSION_SPAN
        || [origin.0, origin.1, origin.2]
            .iter()
            .any(|c| !(origin_lo..=origin_hi).contains(c))
    {
        return Vec::new();
    }
    // Horizon's clamp + floor rule, mirrored only to
    // bound the snapshot (it re-runs both itself):
    // origin y clamps to min_y + 1..=max_y, and a
    // clamped origin at min_y + 1 places nothing
    // without probing; the lowest probed cell is
    // min_y + 2. Wrapping arithmetic mirrors
    // Horizon's exactly (pass5); since pass10 the
    // guards above reject the i32 extremes where
    // wrapping would matter, in both entries, so
    // this is now belt-and-braces. The scan also
    // mirrors Horizon's loop order -- floor check,
    // work-limit check, probe, wrapping_sub (pass6)
    // -- with the budget kept as defence: the span
    // cap bounds descent probes to 4,095, far under
    // REPLACE_BLOB_DESCENT_PROBE_LIMIT, but a future
    // loosening of that cap must not reintroduce an
    // unbounded scan. Budget exhaustion would be
    // empty with no RNG: delegation below is the
    // only RNG consumer and it has not run.
    let floor = min_y.wrapping_add(1);
    let mut y = origin.1.max(floor).min(max_y);
    let mut budget = REPLACE_BLOB_DESCENT_PROBE_LIMIT;
    let centre_y = loop {
        if y <= floor {
            break None;
        }
        if budget == 0 {
            break None;
        }
        budget -= 1;
        if is_target(origin.0, y, origin.2) {
            break Some(y);
        }
        y = y.wrapping_sub(1);
    };
    let Some(centre_y) = centre_y else {
        return Vec::new();
    };
    // Snapshot the only cells Horizon's shell can
    // probe: Manhattan depth <= max(rx, ry, rz), and
    // each radius is <= radius_max.
    let r = radius_max;
    let mut snapshot: HashSet<(i32, i32, i32)> =
        HashSet::with_capacity(manhattan_ball_cells(r));
    for dx in -r..=r {
        let rem_x = r - dx.abs();
        for dy in -rem_x..=rem_x {
            let rem_y = rem_x - dy.abs();
            for dz in -rem_y..=rem_y {
                let pos = (
                    origin.0.wrapping_add(dx),
                    centre_y.wrapping_add(dy),
                    origin.2.wrapping_add(dz),
                );
                if is_target(pos.0, pos.1, pos.2) {
                    snapshot.insert(pos);
                }
            }
        }
    }
    replace_blob_cells_with_radius(
        origin,
        radius_min,
        radius_max,
        min_y,
        max_y,
        rng,
        move |x, y, z| snapshot.contains(&(x, y, z)),
    )
}

/// One nether blob try with a borrowing predicate:
/// the caller-ready form for `nether_decorate`
/// (module header, live wiring). `is_target`
/// must be true exactly on replaceable netherrack not already
/// occupied in the caller's overlay, and the caller
/// must stamp the result before the next try with a
/// fresh predicate (contract point 5). Biome
/// gating, origin sampling and try counts are the
/// caller's; this places at most one shell and
/// consumes exactly Horizon's three radius draws
/// when it places, none when it does not.
fn nether_replace_blob_cells_borrowing<F>(
    kind: ReplaceBlobKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    is_target: F,
) -> Vec<(i32, i32, i32)>
where
    F: FnMut(i32, i32, i32) -> bool,
{
    let (radius_min, radius_max) = kind.radius_range();
    replace_blob_cells_borrowing(
        origin,
        radius_min,
        radius_max,
        NETHER_MIN_Y,
        NETHER_MAX_Y,
        rng,
        is_target,
    )
}

/// `nether_replace_blob_cells_borrowing` with the
/// kind carried on every cell -- the exact entry
/// the live `nether_decorate` caller calls. Stamps are
/// owned, so the predicate's borrows of gen/overlay
/// end before the caller stamps into the overlay.
pub(crate) fn nether_replace_blob_stamps_borrowing<F>(
    kind: ReplaceBlobKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    is_target: F,
) -> Vec<ReplaceBlobStamp>
where
    F: FnMut(i32, i32, i32) -> bool,
{
    nether_replace_blob_cells_borrowing(kind, origin, rng, is_target)
        .into_iter()
        .map(|pos| ReplaceBlobStamp { pos, kind })
        .collect()
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;

    #[test]
    fn presets_are_the_two_vanilla_blobs() {
        assert_eq!(
            ReplaceBlobKind::Basalt.configured_id(),
            "minecraft:basalt_blobs"
        );
        assert_eq!(
            ReplaceBlobKind::Blackstone.configured_id(),
            "minecraft:blackstone_blobs"
        );
        assert_eq!(
            ReplaceBlobKind::Basalt.bedrock_name(),
            "minecraft:basalt"
        );
        assert_eq!(
            ReplaceBlobKind::Blackstone.bedrock_name(),
            "minecraft:blackstone"
        );
        for kind in [ReplaceBlobKind::Basalt, ReplaceBlobKind::Blackstone] {
            assert_eq!(kind.target_name(), "minecraft:netherrack");
            assert_eq!(kind.radius_range(), (3, 7));
        }
        // Java try counts, pinned as trial input only.
        assert_eq!(ReplaceBlobKind::Basalt.java_tries_per_chunk(), 75);
        assert_eq!(
            ReplaceBlobKind::Blackstone.java_tries_per_chunk(),
            25
        );
        assert_eq!((NETHER_MIN_Y, NETHER_MAX_Y), (0, 127));
    }

    #[test]
    fn generic_entry_delegates_to_features_api() {
        // Same seed, same inputs: the wrapper must
        // return Horizon's cells verbatim, in order —
        // it adds no walk of its own.
        let mut a = LegacyRandom::new(42);
        let wrapped = replace_blob_cells_with_radius(
            (4, 64, 4),
            2,
            2,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut a,
            |_, _, _| true,
        );
        let mut b = LegacyRandom::new(42);
        let direct = crate::features::horizon_replace_blob_cells_in(
            (4, 64, 4),
            2,
            2,
            &mut b,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            |_, _, _| true,
        );
        assert_eq!(wrapped, direct);
        // Radius 2 is the full Manhattan ball: 25 cells.
        assert_eq!(wrapped.len(), 25, "{wrapped:?}");
        assert!(wrapped.iter().all(|c| {
            (c.0 - 4).abs() + (c.1 - 64).abs() + (c.2 - 4).abs() <= 2
        }));
        let uniq: HashSet<_> = wrapped.iter().collect();
        assert_eq!(uniq.len(), wrapped.len());
        // Radius 0 is exactly the origin.
        let mut rng = LegacyRandom::new(1);
        assert_eq!(
            replace_blob_cells_with_radius(
                (4, 64, 4),
                0,
                0,
                NETHER_MIN_Y,
                NETHER_MAX_Y,
                &mut rng,
                |_, _, _| true,
            ),
            vec![(4, 64, 4)]
        );
    }

    #[test]
    fn descent_and_target_filter_are_horizons() {
        // Air origin above a target plane: Horizon
        // descends to the plane and the radius-1 shell
        // keeps only the five in-plane cells.
        let mut rng = LegacyRandom::new(1);
        assert_eq!(
            replace_blob_cells_with_radius(
                (4, 70, 4),
                0,
                0,
                NETHER_MIN_Y,
                NETHER_MAX_Y,
                &mut rng,
                |_, y, _| y == 63,
            ),
            vec![(4, 63, 4)]
        );
        let cells = replace_blob_cells_with_radius(
            (4, 70, 4),
            1,
            1,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut rng,
            |_, y, _| y == 63,
        );
        assert_eq!(cells.len(), 5, "{cells:?}");
        assert!(cells.iter().all(|c| c.1 == 63));
    }

    #[test]
    fn no_place_cases_consume_no_rng() {
        // Nether floor: origin at min_y + 1 places
        // nothing and draws no radius.
        let mut rng = LegacyRandom::new(1);
        assert!(nether_replace_blob_cells(
            ReplaceBlobKind::Basalt,
            (4, NETHER_MIN_Y + 1, 4),
            &mut rng,
            |_, _, _| true,
        )
        .is_empty());
        // No target anywhere below the origin.
        assert!(nether_replace_blob_cells(
            ReplaceBlobKind::Blackstone,
            (4, 64, 4),
            &mut rng,
            |_, _, _| false,
        )
        .is_empty());
        // Invalid radius / inverted bounds.
        assert!(replace_blob_cells_with_radius(
            (4, 64, 4),
            3,
            2,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut rng,
            |_, _, _| true,
        )
        .is_empty());
        assert!(replace_blob_cells_with_radius(
            (4, 64, 4),
            0,
            13,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut rng,
            |_, _, _| true,
        )
        .is_empty());
        assert!(replace_blob_cells_with_radius(
            (4, 64, 4),
            1,
            1,
            NETHER_MAX_Y,
            NETHER_MIN_Y,
            &mut rng,
            |_, _, _| true,
        )
        .is_empty());
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn nether_presets_are_deterministic_and_bounded() {
        for kind in [ReplaceBlobKind::Basalt, ReplaceBlobKind::Blackstone] {
            let mut a = LegacyRandom::new(7);
            let cells = nether_replace_blob_cells(
                kind,
                (0, 64, 0),
                &mut a,
                |_, _, _| true,
            );
            let mut b = LegacyRandom::new(7);
            assert_eq!(
                cells,
                nether_replace_blob_cells(
                    kind,
                    (0, 64, 0),
                    &mut b,
                    |_, _, _| true,
                )
            );
            assert!(!cells.is_empty());
            // Per-axis radius is at most 7 and Horizon
            // stops at shell depth max(rx, ry, rz), so
            // every cell is within Manhattan 7 of the
            // origin and inside nether bounds.
            assert!(cells.iter().all(|c| {
                c.0.abs() + (c.1 - 64).abs() + c.2.abs() <= 7
                    && (NETHER_MIN_Y..=NETHER_MAX_Y).contains(&c.1)
            }));
        }
        // Kind changes only the stamped name (and the
        // caller's try count), never the geometry:
        // same seed, same cells.
        let mut a = LegacyRandom::new(9);
        let basalt = nether_replace_blob_stamps(
            ReplaceBlobKind::Basalt,
            (0, 64, 0),
            &mut a,
            |_, _, _| true,
        );
        let mut b = LegacyRandom::new(9);
        let blackstone = nether_replace_blob_stamps(
            ReplaceBlobKind::Blackstone,
            (0, 64, 0),
            &mut b,
            |_, _, _| true,
        );
        assert_eq!(basalt.len(), blackstone.len());
        assert!(basalt
            .iter()
            .zip(&blackstone)
            .all(|(x, y)| x.pos == y.pos));
        assert!(basalt
            .iter()
            .all(|s| s.bedrock_name() == "minecraft:basalt"));
        assert!(blackstone
            .iter()
            .all(|s| s.bedrock_name() == "minecraft:blackstone"));
    }
    #[test]
    fn borrowing_matches_static_and_borrows_overlay() {
        // The lifetime contract, as a compile+behaviour
        // pin: the predicate borrows a local overlay set
        // and a local terrain bound (neither 'static),
        // and must return exactly the 'static entry's
        // cells for the same seed and answers.
        let occupied: HashSet<(i32, i32, i32)> =
            [(0, 63, 0), (1, 64, 0), (0, 64, 1)]
                .into_iter()
                .collect();
        let terrain_top = 64;
        let mut a = LegacyRandom::new(11);
        let borrowed = nether_replace_blob_stamps_borrowing(
            ReplaceBlobKind::Basalt,
            (0, 70, 0),
            &mut a,
            |x, y, z| {
                y <= terrain_top && !occupied.contains(&(x, y, z))
            },
        );
        let owned = occupied.clone();
        let mut b = LegacyRandom::new(11);
        let statik = nether_replace_blob_stamps(
            ReplaceBlobKind::Basalt,
            (0, 70, 0),
            &mut b,
            move |x, y, z| y <= 64 && !owned.contains(&(x, y, z)),
        );
        assert!(!borrowed.is_empty());
        assert_eq!(borrowed, statik);
        // Same RNG consumption: next draws agree.
        assert_eq!(a.next_long(), b.next_long());
        // Occupied cells are never stamped, and the
        // descent skipped the occupied centre column
        // cell (0, 63, 0) is below the y=64 centre.
        assert!(borrowed
            .iter()
            .all(|s| !occupied.contains(&s.pos)));
    }

    #[test]
    fn borrowing_sequential_tries_see_stamped_overlay() {
        // Contract point 5: stamp try 1 into the overlay,
        // then try 2 with a fresh borrowing predicate
        // must not re-target any cell try 1 wrote.
        let mut occupied: HashSet<(i32, i32, i32)> = HashSet::new();
        let mut rng = LegacyRandom::new(3);
        let first = {
            let occ = &occupied;
            nether_replace_blob_stamps_borrowing(
                ReplaceBlobKind::Basalt,
                (0, 70, 0),
                &mut rng,
                |x, y, z| !occ.contains(&(x, y, z)),
            )
        };
        assert!(!first.is_empty());
        for stamp in &first {
            occupied.insert(stamp.pos);
        }
        let second = {
            let occ = &occupied;
            nether_replace_blob_stamps_borrowing(
                ReplaceBlobKind::Blackstone,
                (0, 70, 0),
                &mut rng,
                |x, y, z| !occ.contains(&(x, y, z)),
            )
        };
        assert!(!second.is_empty());
        assert!(second
            .iter()
            .all(|s| !first.iter().any(|f| f.pos == s.pos)));
    }

    #[test]
    fn borrowing_probe_bounds_and_no_place_cases() {
        use std::cell::Cell;
        // Floor origin: no probes, no RNG.
        let probes = Cell::new(0usize);
        let mut rng = LegacyRandom::new(1);
        assert!(nether_replace_blob_cells_borrowing(
            ReplaceBlobKind::Basalt,
            (4, NETHER_MIN_Y + 1, 4),
            &mut rng,
            |_, _, _| {
                probes.set(probes.get() + 1);
                true
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 0);
        // Invalid radius: no probes, no RNG.
        assert!(replace_blob_cells_borrowing(
            (4, 64, 4),
            3,
            2,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut rng,
            |_, _, _| {
                probes.set(probes.get() + 1);
                true
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 0);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
        // No target: descent column only (y 64..=2).
        probes.set(0);
        let mut rng = LegacyRandom::new(1);
        assert!(nether_replace_blob_cells_borrowing(
            ReplaceBlobKind::Blackstone,
            (4, 64, 4),
            &mut rng,
            |_, _, _| {
                probes.set(probes.get() + 1);
                false
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 63);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
        // Worst case: target only at the lowest probed
        // cell from a roof origin -- full descent plus
        // the whole radius-7 ball, exactly the bound.
        probes.set(0);
        let mut rng = LegacyRandom::new(1);
        let cells = nether_replace_blob_cells_borrowing(
            ReplaceBlobKind::Basalt,
            (4, NETHER_MAX_Y, 4),
            &mut rng,
            |x, y, z| {
                probes.set(probes.get() + 1);
                (x, y, z) == (4, 2, 4)
            },
        );
        assert_eq!(cells, vec![(4, 2, 4)]);
        assert_eq!(
            probes.get(),
            NETHER_REPLACE_BLOB_MAX_PREDICATE_PROBES
        );
        assert_eq!(NETHER_REPLACE_BLOB_MAX_PREDICATE_PROBES, 701);
    }

    #[test]
    fn borrowing_generic_and_roof_clip_contract() {
        // Generic radii delegate identically too.
        for (rmin, rmax) in [(0, 0), (2, 2), (3, 7)] {
            let mut a = LegacyRandom::new(5);
            let borrowed = replace_blob_cells_borrowing(
                (4, 70, 4),
                rmin,
                rmax,
                NETHER_MIN_Y,
                NETHER_MAX_Y,
                &mut a,
                |_, y, _| y <= 63,
            );
            let mut b = LegacyRandom::new(5);
            let statik = replace_blob_cells_with_radius(
                (4, 70, 4),
                rmin,
                rmax,
                NETHER_MIN_Y,
                NETHER_MAX_Y,
                &mut b,
                |_, y, _| y <= 63,
            );
            assert_eq!(borrowed, statik, "radius {rmin}..={rmax}");
            assert_eq!(a.next_long(), b.next_long());
        }
        // Origin above the roof clamps to y=127; with an
        // all-target predicate the shell stamps above
        // the roof, and in_nether_y_bounds is the gate
        // the caller must apply before dim_put.
        let mut rng = LegacyRandom::new(5);
        let stamps = nether_replace_blob_stamps_borrowing(
            ReplaceBlobKind::Basalt,
            (0, 200, 0),
            &mut rng,
            |_, _, _| true,
        );
        assert!(stamps.iter().any(|s| s.pos.1 > NETHER_MAX_Y));
        assert!(stamps
            .iter()
            .filter(|s| s.in_nether_y_bounds())
            .all(|s| (NETHER_MIN_Y..=NETHER_MAX_Y)
                .contains(&s.pos.1)));
        assert!(stamps
            .iter()
            .any(|s| !s.in_nether_y_bounds()));
    }

    #[test]
    fn stamp_bounds_gate_is_dim_put_xz_plus_nether_y() {
        // Contract point 6: x/z half-open exactly as
        // dim_put (bounds.0 <= x < bounds.2,
        // bounds.1 <= z < bounds.3), y 0..=127
        // inclusive -- stricter than dim_put's
        // y 0..=255, which is the whole point.
        let bounds = (16, -32, 32, -16);
        let stamp = |pos| ReplaceBlobStamp {
            pos,
            kind: ReplaceBlobKind::Basalt,
        };
        assert!(stamp((16, 0, -32)).in_stamp_bounds(bounds));
        assert!(stamp((31, 127, -17)).in_stamp_bounds(bounds));
        // Exclusive x/z edges and just outside.
        assert!(!stamp((32, 64, -20)).in_stamp_bounds(bounds));
        assert!(!stamp((15, 64, -20)).in_stamp_bounds(bounds));
        assert!(!stamp((20, 64, -16)).in_stamp_bounds(bounds));
        assert!(!stamp((20, 64, -33)).in_stamp_bounds(bounds));
        // Roof/floor spill dim_put would have accepted.
        assert!(!stamp((20, 128, -20)).in_stamp_bounds(bounds));
        assert!(!stamp((20, 255, -20)).in_stamp_bounds(bounds));
        assert!(!stamp((20, -1, -20)).in_stamp_bounds(bounds));
        // A real shell at a chunk corner spills past
        // the border; the gate drops exactly the
        // outside cells and keeps the inside ones
        // (contract point 7a: clipped, not deferred).
        let mut rng = LegacyRandom::new(5);
        let stamps = nether_replace_blob_stamps_borrowing(
            ReplaceBlobKind::Basalt,
            (16, 64, -32),
            &mut rng,
            |_, _, _| true,
        );
        assert!(stamps.iter().any(|s| s.pos.0 < 16));
        assert!(stamps.iter().any(|s| s.pos.2 < -32));
        let kept: Vec<_> = stamps
            .iter()
            .filter(|s| s.in_stamp_bounds(bounds))
            .collect();
        assert!(!kept.is_empty());
        assert!(kept.len() < stamps.len());
        assert!(kept.iter().all(|s| {
            (16..32).contains(&s.pos.0)
                && (-32..-16).contains(&s.pos.2)
                && (0..=127).contains(&s.pos.1)
        }));
    }

    #[test]
    fn borrowing_matches_static_at_i32_bound_extremes() {
        // Pass10 input guards (contract point 8):
        // extreme-touching bounds and edge origins
        // are rejected by BOTH entries before any
        // probe or RNG draw -- the borrowing entry
        // must not scan/snapshot first (it once
        // placed here, where the guarded delegate
        // returns empty).
        use std::cell::Cell;
        let probes = Cell::new(0usize);
        for (origin, min_y, max_y) in [
            ((4, i32::MAX, 4), i32::MAX, i32::MAX),
            ((4, i32::MAX, 4), i32::MAX - 1, i32::MAX),
            ((4, 64, 4), i32::MIN, 127),
            ((i32::MAX, 64, 4), NETHER_MIN_Y, NETHER_MAX_Y),
            ((4, 64, i32::MIN), NETHER_MIN_Y, NETHER_MAX_Y),
            // One inside the origin margin still rejects.
            ((i32::MAX - 4095, 64, 4), 0, 127),
            ((i32::MIN + 4095, 64, 4), 0, 127),
        ] {
            let mut a = LegacyRandom::new(1);
            assert!(replace_blob_cells_borrowing(
                origin, 0, 0, min_y, max_y, &mut a,
                |_, _, _| {
                    probes.set(probes.get() + 1);
                    true
                },
            )
            .is_empty(), "{origin:?} {min_y}..={max_y}");
            let mut b = LegacyRandom::new(1);
            assert!(replace_blob_cells_with_radius(
                origin, 0, 0, min_y, max_y, &mut b,
                |_, _, _| true,
            )
            .is_empty(), "{origin:?} {min_y}..={max_y}");
            assert_eq!(a.next_long(), b.next_long());
        }
        assert_eq!(probes.get(), 0);
        // Exactly on the margin is accepted, and the
        // entries agree cell-for-cell there.
        for origin in [
            (i32::MAX - 4096, 64, i32::MIN + 4096),
            (i32::MIN + 4096, 64, i32::MAX - 4096),
        ] {
            let mut a = LegacyRandom::new(1);
            let borrowed = replace_blob_cells_borrowing(
                origin, 2, 2, NETHER_MIN_Y, NETHER_MAX_Y,
                &mut a, |_, _, _| true,
            );
            let mut b = LegacyRandom::new(1);
            let statik = replace_blob_cells_with_radius(
                origin, 2, 2, NETHER_MIN_Y, NETHER_MAX_Y,
                &mut b, |_, _, _| true,
            );
            assert_eq!(borrowed.len(), 25, "{origin:?}");
            assert_eq!(borrowed, statik);
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn borrowing_input_guards_and_max_descent() {
        // Contract point 8 (pass10): span 4096 is
        // the tallest accepted column; its descent
        // probes 4,095 cells, far under Horizon's
        // mirrored work limit. Span 4097 rejects
        // before any probe, in both entries.
        use std::cell::Cell;
        assert_eq!(REPLACE_BLOB_DESCENT_PROBE_LIMIT, 1_048_576);
        assert_eq!(MAX_DIMENSION_SPAN, 4096);
        assert_eq!(ORIGIN_EDGE_MARGIN, 4096);
        assert_eq!(REPLACE_BLOB_MAX_PREDICATE_PROBES, 6_720);
        assert_eq!(manhattan_ball_cells(0), 1);
        assert_eq!(manhattan_ball_cells(2), 25);
        assert_eq!(manhattan_ball_cells(7), 575);
        assert_eq!(manhattan_ball_cells(12), 2_625);
        // Tallest accepted: origin clamped to
        // max_y = 4096, target only at the lowest
        // probed cell y = min_y + 2.
        let probes = Cell::new(0usize);
        let mut rng = LegacyRandom::new(1);
        let cells = replace_blob_cells_borrowing(
            (4, 4096, 4), 0, 0, 0, 4096, &mut rng,
            |x, y, z| {
                probes.set(probes.get() + 1);
                (x, y, z) == (4, 2, 4)
            },
        );
        assert_eq!(cells, vec![(4, 2, 4)]);
        // 4,095 descent + radius-0 snapshot ball (1).
        assert_eq!(probes.get(), 4096);
        // One taller: rejected, no probes, no RNG,
        // and the 'static entry agrees.
        probes.set(0);
        let mut rng = LegacyRandom::new(1);
        assert!(replace_blob_cells_borrowing(
            (4, 4097, 4), 0, 0, 0, 4097, &mut rng,
            |_, _, _| {
                probes.set(probes.get() + 1);
                true
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 0);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
        let mut rng = LegacyRandom::new(1);
        assert!(replace_blob_cells_with_radius(
            (4, 4097, 4), 0, 0, 0, 4097, &mut rng,
            |_, _, _| true,
        )
        .is_empty());
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn borrowing_impure_predicate_freezes_at_snapshot() {
        // Contract point 9: the caller's predicate is
        // called for scan + snapshot only, never again
        // during delegation. True for exactly those
        // 576 calls (1 descent + ball(7)), false
        // after: result is still the all-true shell.
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let mut a = LegacyRandom::new(11);
        let borrowed = nether_replace_blob_cells_borrowing(
            ReplaceBlobKind::Basalt,
            (0, 64, 0),
            &mut a,
            |_, _, _| {
                calls.set(calls.get() + 1);
                calls.get() <= 576
            },
        );
        assert_eq!(calls.get(), 576);
        let mut b = LegacyRandom::new(11);
        let statik = nether_replace_blob_cells(
            ReplaceBlobKind::Basalt,
            (0, 64, 0),
            &mut b,
            |_, _, _| true,
        );
        assert!(!borrowed.is_empty());
        assert_eq!(borrowed, statik);
        assert_eq!(a.next_long(), b.next_long());
        // Flip the other way: true on the scan probe,
        // false when the snapshot re-probes the
        // centre. The snapshot has no centre, the
        // delegate descent finds nothing, and the
        // try is empty with no RNG consumed.
        calls.set(0);
        let mut rng = LegacyRandom::new(11);
        assert!(nether_replace_blob_cells_borrowing(
            ReplaceBlobKind::Basalt,
            (0, 64, 0),
            &mut rng,
            |_, _, _| {
                calls.set(calls.get() + 1);
                calls.get() == 1
            },
        )
        .is_empty());
        assert_eq!(calls.get(), 576);
        let mut expect = LegacyRandom::new(11);
        assert_eq!(rng.next_long(), expect.next_long());
        // Centre shift: scan answers pure (target
        // plane y <= 64, centre 64 after 7 probes),
        // snapshot additionally claims (0, 70, 0).
        // Horizon's re-descent centres on the higher
        // snapshot cell, so it is stamped -- the
        // defined snapshot semantics, pinned.
        calls.set(0);
        let mut rng = LegacyRandom::new(11);
        let cells = replace_blob_cells_borrowing(
            (0, 70, 0),
            7,
            7,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut rng,
            |x, y, z| {
                calls.set(calls.get() + 1);
                if calls.get() <= 7 {
                    y <= 64
                } else {
                    y <= 64 || (x, y, z) == (0, 70, 0)
                }
            },
        );
        assert_eq!(calls.get(), 7 + 575);
        assert!(cells.contains(&(0, 70, 0)), "{cells:?}");
    }

    #[test]
    fn borrowing_predicate_panic_leaves_rng_untouched() {
        // Contract point 9: panic in scan or snapshot
        // propagates before delegation, so no radius
        // draw is consumed and the try can be retried
        // on the same stream state.
        use std::cell::Cell;
        use std::panic::{catch_unwind, AssertUnwindSafe};
        // Panic during the descent scan (5th probe).
        let calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(3);
        let out = catch_unwind(AssertUnwindSafe(|| {
            nether_replace_blob_cells_borrowing(
                ReplaceBlobKind::Basalt,
                (0, 70, 0),
                &mut rng,
                |_, _, _| {
                    calls.set(calls.get() + 1);
                    assert!(calls.get() < 5, "scan panic");
                    false
                },
            )
        }));
        assert!(out.is_err());
        assert_eq!(calls.get(), 5);
        let mut expect = LegacyRandom::new(3);
        assert_eq!(rng.next_long(), expect.next_long());
        // Panic during the snapshot (descent probe 1
        // finds the centre, ball probes follow).
        calls.set(0);
        let mut rng = LegacyRandom::new(3);
        let out = catch_unwind(AssertUnwindSafe(|| {
            nether_replace_blob_cells_borrowing(
                ReplaceBlobKind::Basalt,
                (0, 64, 0),
                &mut rng,
                |_, _, _| {
                    calls.set(calls.get() + 1);
                    assert!(calls.get() < 10, "snapshot panic");
                    true
                },
            )
        }));
        assert!(out.is_err());
        assert_eq!(calls.get(), 10);
        let mut expect = LegacyRandom::new(3);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn borrowing_fnmut_cache_and_xz_extremes() {
        // FnMut is real, not Fn in disguise: the
        // predicate memoises into a borrowed cache
        // while also borrowing the overlay, and the
        // cache is inspectable after the call.
        use std::collections::HashMap;
        let occupied: HashSet<(i32, i32, i32)> =
            [(0, 64, 0)].into_iter().collect();
        let mut cache: HashMap<(i32, i32, i32), bool> =
            HashMap::new();
        let mut a = LegacyRandom::new(11);
        let borrowed = {
            let occ = &occupied;
            let cache = &mut cache;
            nether_replace_blob_cells_borrowing(
                ReplaceBlobKind::Basalt,
                (0, 70, 0),
                &mut a,
                |x, y, z| {
                    *cache.entry((x, y, z)).or_insert_with(|| {
                        y <= 64 && !occ.contains(&(x, y, z))
                    })
                },
            )
        };
        // Every probed cell was memoised exactly once.
        // Descent probes y = 70..=63 (8: (0, 64, 0) is
        // occupied, so the centre is y = 63), and all
        // 8 lie inside the radius-7 ball around the
        // centre, so the cache holds exactly the
        // ball's 575 cells.
        assert_eq!(cache.len(), 575);
        assert_eq!(cache.get(&(0, 64, 0)), Some(&false));
        let owned = occupied.clone();
        let mut b = LegacyRandom::new(11);
        let statik = nether_replace_blob_cells(
            ReplaceBlobKind::Basalt,
            (0, 70, 0),
            &mut b,
            move |x, y, z| y <= 64 && !owned.contains(&(x, y, z)),
        );
        assert!(!borrowed.is_empty());
        assert_eq!(borrowed, statik);
        assert_eq!(a.next_long(), b.next_long());
        // x/z extremes are input-guard rejections in
        // both entries now (pass10, point 8): empty,
        // no probes, no RNG -- no wrapping shell.
        use std::cell::Cell;
        let probes = Cell::new(0usize);
        let mut a = LegacyRandom::new(1);
        assert!(replace_blob_cells_borrowing(
            (i32::MAX, 64, i32::MIN),
            2,
            2,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut a,
            |_, _, _| {
                probes.set(probes.get() + 1);
                true
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 0);
        let mut b = LegacyRandom::new(1);
        assert!(replace_blob_cells_with_radius(
            (i32::MAX, 64, i32::MIN),
            2,
            2,
            NETHER_MIN_Y,
            NETHER_MAX_Y,
            &mut b,
            |_, _, _| true,
        )
        .is_empty());
        assert_eq!(a.next_long(), b.next_long());
    }

    #[test]
    fn borrowing_invalid_inputs_probe_nothing() {
        // Every invalid shape returns before the
        // first probe and consumes no RNG -- the
        // caller may pass a predicate with side
        // effects (cache warm-up) safely.
        use std::cell::Cell;
        let probes = Cell::new(0usize);
        for (rmin, rmax, min_y, max_y) in [
            (-1, 7, NETHER_MIN_Y, NETHER_MAX_Y),
            (0, 13, NETHER_MIN_Y, NETHER_MAX_Y),
            (13, 13, NETHER_MIN_Y, NETHER_MAX_Y),
            (3, 2, NETHER_MIN_Y, NETHER_MAX_Y),
            (-5, -1, NETHER_MIN_Y, NETHER_MAX_Y),
            (3, 7, NETHER_MAX_Y, NETHER_MIN_Y),
            (3, 7, i32::MAX, i32::MIN),
            // Pass10 input guards: overspan and
            // extreme-touching bounds.
            (3, 7, 0, 4097),
            (3, 7, i32::MIN, 127),
            (3, 7, 0, i32::MAX),
        ] {
            let mut rng = LegacyRandom::new(1);
            assert!(replace_blob_cells_borrowing(
                (4, 64, 4),
                rmin,
                rmax,
                min_y,
                max_y,
                &mut rng,
                |_, _, _| {
                    probes.set(probes.get() + 1);
                    true
                },
            )
            .is_empty());
            let mut expect = LegacyRandom::new(1);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        assert_eq!(probes.get(), 0);
    }

    #[test]
    fn borrowing_terrain_cache_keeps_occupancy_fresh() {
        // Contract point 10 (pass7): the wiring
        // live caller caches the terrain half of the
        // predicate across tries and re-checks
        // occupancy fresh. Pin both halves: cached
        // terrain `true`s must not let try 2
        // re-target cells try 1 stamped, and the
        // cache must actually serve repeat probes
        // (descent cells inside the ball, then the
        // whole overlapping ball on try 2).
        use std::cell::Cell;
        use std::collections::HashMap;
        fn try_blob(
            kind: ReplaceBlobKind,
            rng: &mut LegacyRandom,
            occupied: &HashSet<(i32, i32, i32)>,
            cache: &mut HashMap<(i32, i32, i32), bool>,
            evals: &Cell<usize>,
            probes: &Cell<usize>,
        ) -> Vec<ReplaceBlobStamp> {
            nether_replace_blob_stamps_borrowing(
                kind,
                (0, 70, 0),
                rng,
                |x, y, z| {
                    probes.set(probes.get() + 1);
                    !occupied.contains(&(x, y, z))
                        && *cache
                            .entry((x, y, z))
                            .or_insert_with(|| {
                                evals.set(evals.get() + 1);
                                y <= 64
                            })
                },
            )
        }
        let mut occupied: HashSet<(i32, i32, i32)> =
            HashSet::new();
        let mut cache: HashMap<(i32, i32, i32), bool> =
            HashMap::new();
        let evals = Cell::new(0usize);
        let probes = Cell::new(0usize);
        let mut rng = LegacyRandom::new(3);
        let first = try_blob(
            ReplaceBlobKind::Basalt,
            &mut rng,
            &occupied,
            &mut cache,
            &evals,
            &probes,
        );
        assert!(!first.is_empty());
        for stamp in &first {
            occupied.insert(stamp.pos);
        }
        // The centre's terrain answer is cached true
        // and the cell is now occupied: exactly the
        // stale-whole-answer trap point 10 forbids.
        assert_eq!(cache.get(&(0, 64, 0)), Some(&true));
        assert!(occupied.contains(&(0, 64, 0)));
        let second = try_blob(
            ReplaceBlobKind::Blackstone,
            &mut rng,
            &occupied,
            &mut cache,
            &evals,
            &probes,
        );
        assert!(!second.is_empty());
        assert!(second
            .iter()
            .all(|s| !first.iter().any(|f| f.pos == s.pos)));
        // Every terrain evaluation inserted exactly
        // one cache entry, and repeat probes were
        // served from the cache, not re-evaluated.
        assert_eq!(evals.get(), cache.len());
        assert!(probes.get() > evals.get());
    }

    #[test]
    fn stampable_gate_is_bounds_plus_fresh_occupancy() {
        // Pass9 caller-ready gate: is_stampable must
        // be exactly the live caller's open-coded
        // `in_stamp_bounds(bounds) &&
        // !overlay.contains_key(&stamp.pos)`,
        // including short-circuit -- occupancy is
        // never probed for an out-of-bounds stamp.
        use std::cell::Cell;
        let bounds = (16, -32, 32, -16);
        let stamp = |pos| ReplaceBlobStamp {
            pos,
            kind: ReplaceBlobKind::Basalt,
        };
        let probes = Cell::new(0usize);
        let occupied = |_: (i32, i32, i32)| {
            probes.set(probes.get() + 1);
            false
        };
        assert!(stamp((20, 64, -20)).is_stampable(bounds, occupied));
        assert_eq!(probes.get(), 1);
        // Occupied at stamp time: rejected even
        // though the collect-time snapshot allowed it.
        assert!(!stamp((20, 64, -20))
            .is_stampable(bounds, |pos| pos == (20, 64, -20)));
        // Out of bounds (x edge, roof): rejected
        // without probing occupancy at all.
        probes.set(0);
        for pos in [(32, 64, -20), (20, 128, -20), (20, -1, -20)] {
            assert!(!stamp(pos).is_stampable(bounds, occupied));
        }
        assert_eq!(probes.get(), 0);
        // Real shell, live decor-margin bounds
        // (chunk +-6, contract point 7a): spill up
        // to 6 cells past the chunk corner is kept,
        // anything past the margin is dropped, and
        // one freshly-occupied cell is excluded --
        // kept == in-bounds minus that one cell.
        let margin = (10, -38, 38, -10);
        let mut rng = LegacyRandom::new(5);
        let stamps = nether_replace_blob_stamps_borrowing(
            ReplaceBlobKind::Basalt,
            (16, 64, -32),
            &mut rng,
            |_, _, _| true,
        );
        let in_bounds: Vec<_> = stamps
            .iter()
            .filter(|s| s.in_stamp_bounds(margin))
            .collect();
        assert!(!in_bounds.is_empty());
        assert!(in_bounds.iter().any(|s| s.pos.0 < 16));
        assert!(in_bounds.iter().any(|s| s.pos.2 < -32));
        let blocked = in_bounds[0].pos;
        let kept: Vec<_> = stamps
            .iter()
            .filter(|s| {
                s.is_stampable(margin, |pos| pos == blocked)
            })
            .collect();
        assert_eq!(kept.len(), in_bounds.len() - 1);
        assert!(kept.iter().all(|s| s.pos != blocked));
        assert!(kept.iter().all(|s| {
            (10..38).contains(&s.pos.0)
                && (-38..-10).contains(&s.pos.2)
                && (0..=127).contains(&s.pos.1)
        }));
    }
    #[test]
    fn borrowing_equivalence_sweep_radius12_and_shapes() {
        // Pass11: snapshot coverage (contract point 3)
        // at the generic radius ceiling and across
        // wide radius ranges, seeds, origins (air
        // descent, in-target, roof) and predicate
        // shapes -- the earlier pins covered radius
        // 3..=7, one seed, one shape at a time. A
        // snapshot ball sized by radius_min, or one
        // missing shell cells at depth
        // max(rx, ry, rz) = 12, diverges here.
        type Pred = fn(i32, i32, i32) -> bool;
        let shapes: [Pred; 4] = [
            |_, _, _| true,
            |_, y, _| y <= 63,
            |x, y, z| (x + y + z).rem_euclid(2) == 0,
            |x, y, z| (x * 31 + y * 17 + z * 13).rem_euclid(5) == 0,
        ];
        for (shape_idx, shape) in shapes.iter().enumerate() {
            for seed in [0i64, 1, 42, -7] {
                for (rmin, rmax) in
                    [(0, 12), (12, 12), (0, 7), (3, 7)]
                {
                    for origin in
                        [(0, 70, 0), (4, 64, 4), (-9, 127, 9)]
                    {
                        let mut a = LegacyRandom::new(seed);
                        let borrowed = replace_blob_cells_borrowing(
                            origin, rmin, rmax, NETHER_MIN_Y,
                            NETHER_MAX_Y, &mut a, *shape,
                        );
                        let mut b = LegacyRandom::new(seed);
                        let statik =
                            replace_blob_cells_with_radius(
                                origin, rmin, rmax,
                                NETHER_MIN_Y, NETHER_MAX_Y,
                                &mut b, *shape,
                            );
                        assert_eq!(
                            borrowed, statik,
                            "shape {shape_idx} seed {seed} \
                             radius {rmin}..={rmax} {origin:?}"
                        );
                        assert_eq!(a.next_long(), b.next_long());
                        let uniq: HashSet<_> =
                            borrowed.iter().collect();
                        assert_eq!(uniq.len(), borrowed.len());
                        if shape_idx == 0 {
                            assert!(!borrowed.is_empty());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn borrowing_degenerate_spans_and_origin_y_margin() {
        // Pass11: spans too short to contain a probed
        // cell (lowest probed is min_y + 2) place
        // nothing in both entries; span 2 probes
        // exactly its top cell. The origin edge
        // margin (point 8) applies to y too, even
        // though y would clamp into nether bounds.
        use std::cell::Cell;
        let probes = Cell::new(0usize);
        for (min_y, max_y) in [(64, 64), (64, 65)] {
            let mut a = LegacyRandom::new(1);
            assert!(replace_blob_cells_borrowing(
                (4, 64, 4), 0, 0, min_y, max_y, &mut a,
                |_, _, _| {
                    probes.set(probes.get() + 1);
                    true
                },
            )
            .is_empty(), "span {min_y}..={max_y}");
            let mut b = LegacyRandom::new(1);
            assert!(replace_blob_cells_with_radius(
                (4, 64, 4), 0, 0, min_y, max_y, &mut b,
                |_, _, _| true,
            )
            .is_empty(), "span {min_y}..={max_y}");
            assert_eq!(a.next_long(), b.next_long());
        }
        assert_eq!(probes.get(), 0);
        // Span 2: target at the only probed cell
        // places; target one below it (min_y + 1,
        // never probed) does not.
        let mut rng = LegacyRandom::new(1);
        assert_eq!(
            replace_blob_cells_borrowing(
                (4, 2, 4), 0, 0, 0, 2, &mut rng,
                |_, y, _| y == 2,
            ),
            vec![(4, 2, 4)]
        );
        let mut a = LegacyRandom::new(1);
        assert!(replace_blob_cells_borrowing(
            (4, 2, 4), 0, 0, 0, 2, &mut a, |_, y, _| y == 1,
        )
        .is_empty());
        let mut b = LegacyRandom::new(1);
        assert!(replace_blob_cells_with_radius(
            (4, 2, 4), 0, 0, 0, 2, &mut b, |_, y, _| y == 1,
        )
        .is_empty());
        assert_eq!(a.next_long(), b.next_long());
        // Origin y one inside the margin: rejected
        // before any probe, both entries, even though
        // clamping would land inside nether bounds.
        probes.set(0);
        for oy in [i32::MAX - 4095, i32::MIN + 4095] {
            let mut a = LegacyRandom::new(1);
            assert!(replace_blob_cells_borrowing(
                (4, oy, 4), 3, 7, NETHER_MIN_Y,
                NETHER_MAX_Y, &mut a,
                |_, _, _| {
                    probes.set(probes.get() + 1);
                    true
                },
            )
            .is_empty(), "origin y {oy}");
            let mut b = LegacyRandom::new(1);
            assert!(replace_blob_cells_with_radius(
                (4, oy, 4), 3, 7, NETHER_MIN_Y,
                NETHER_MAX_Y, &mut b, |_, _, _| true,
            )
            .is_empty(), "origin y {oy}");
            assert_eq!(a.next_long(), b.next_long());
        }
        assert_eq!(probes.get(), 0);
        // Exactly on the y margin: accepted. High
        // origin clamps to the roof and places,
        // identically in both entries; low origin
        // clamps to the floor and places nothing,
        // probing nothing.
        let mut a = LegacyRandom::new(1);
        let borrowed = replace_blob_cells_borrowing(
            (4, i32::MAX - 4096, 4), 3, 7, NETHER_MIN_Y,
            NETHER_MAX_Y, &mut a, |_, _, _| true,
        );
        let mut b = LegacyRandom::new(1);
        let statik = replace_blob_cells_with_radius(
            (4, i32::MAX - 4096, 4), 3, 7, NETHER_MIN_Y,
            NETHER_MAX_Y, &mut b, |_, _, _| true,
        );
        assert!(!borrowed.is_empty());
        assert_eq!(borrowed, statik);
        assert_eq!(a.next_long(), b.next_long());
        probes.set(0);
        let mut a = LegacyRandom::new(1);
        assert!(replace_blob_cells_borrowing(
            (4, i32::MIN + 4096, 4), 3, 7, NETHER_MIN_Y,
            NETHER_MAX_Y, &mut a,
            |_, _, _| {
                probes.set(probes.get() + 1);
                true
            },
        )
        .is_empty());
        assert_eq!(probes.get(), 0);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(a.next_long(), expect.next_long());
    }

    #[test]
    fn borrowing_generic_worst_case_probe_count_is_actual() {
        // Pass11: REPLACE_BLOB_MAX_PREDICATE_PROBES
        // as a measured count, not just arithmetic --
        // widest accepted span (descent 4,095) plus
        // the radius-12 snapshot ball (2,625), with
        // the only target at the lowest probed cell.
        // A wide radius range snapshots radius_max,
        // not the sampled radius, so 0..=12 probes
        // the same count.
        use std::cell::Cell;
        for (rmin, rmax) in [(12, 12), (0, 12)] {
            let probes = Cell::new(0usize);
            let mut rng = LegacyRandom::new(1);
            let cells = replace_blob_cells_borrowing(
                (4, 4096, 4), rmin, rmax, 0, 4096,
                &mut rng,
                |x, y, z| {
                    probes.set(probes.get() + 1);
                    (x, y, z) == (4, 2, 4)
                },
            );
            assert_eq!(cells, vec![(4, 2, 4)]);
            assert_eq!(
                probes.get(),
                REPLACE_BLOB_MAX_PREDICATE_PROBES,
                "radius {rmin}..={rmax}"
            );
            assert_eq!(probes.get(), 6_720);
        }
    }

    #[test]
    fn stamp_gate_inverted_empty_and_extreme_bounds() {
        // Pass11, contract point 6: inverted or empty
        // x/z bounds stamp nothing (and probe no
        // occupancy); i32-extreme bounds are
        // comparison-only -- the half-open edge at
        // i32::MAX excludes exactly that column, no
        // overflow anywhere.
        use std::cell::Cell;
        let stamp = |pos| ReplaceBlobStamp {
            pos,
            kind: ReplaceBlobKind::Basalt,
        };
        for bounds in [
            (32, -16, 16, -32), // inverted both axes
            (16, -32, 16, -16), // empty x
            (16, -32, 32, -32), // empty z
            (i32::MIN, i32::MIN, i32::MIN, i32::MIN),
        ] {
            assert!(!stamp((20, 64, -20))
                .in_stamp_bounds(bounds), "{bounds:?}");
            let probes = Cell::new(0usize);
            assert!(!stamp((20, 64, -20)).is_stampable(
                bounds,
                |_| {
                    probes.set(probes.get() + 1);
                    false
                },
            ));
            assert_eq!(probes.get(), 0);
        }
        let extreme = (i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        assert!(stamp((i32::MAX - 1, 127, i32::MIN))
            .in_stamp_bounds(extreme));
        assert!(stamp((i32::MIN, 0, i32::MAX - 1))
            .in_stamp_bounds(extreme));
        assert!(!stamp((i32::MAX, 64, 0))
            .in_stamp_bounds(extreme));
        assert!(!stamp((0, 64, i32::MAX))
            .in_stamp_bounds(extreme));
        // Nether y still gates under extreme x/z.
        assert!(!stamp((0, 128, 0)).in_stamp_bounds(extreme));
        let probes = Cell::new(0usize);
        assert!(!stamp((i32::MAX, 64, 0)).is_stampable(
            extreme,
            |_| {
                probes.set(probes.get() + 1);
                false
            },
        ));
        assert_eq!(probes.get(), 0);
    }
}
