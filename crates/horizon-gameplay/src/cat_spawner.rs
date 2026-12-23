//! `CatSpawner`: every 1200 ticks a cat may appear near a random player,
//! in a village with enough occupied beds or inside a swamp hut.
//!
//! Bedrock status (2026-12-18 EDIT, unrun — not PASS, not
//! phone-proven; this lane only rewrote
//! `occupied_beds`' axis-window test from a two-compare
//! `RangeInclusive::contains` per axis to one unsigned
//! difference against the window's low bound compared
//! with the window width derived once
//! (`b.wrapping_sub(lo) as u32 > hi - lo`): production
//! passes every claimed bed in the dimension, so the
//! far-bed majority paid up to two branches on x (and
//! again on z for an x-passing bed) to reject, and now
//! each axis rejects on one subtraction and one unsigned
//! compare. The width is 96 ordinarily and shrinks next
//! to the coordinate edge where a saturating bound
//! clamps; a bed below `lo` wraps to a huge unsigned
//! difference and a bed above `hi` exceeds the width,
//! so the counted set is unchanged, edge beds included
//! (still rejected by the gated edge scan after the
//! window), pinned by a regression test crossing
//! lo-1/lo/hi/hi+1 and both coordinate extremes on
//! every axis at ordinary and narrowed near-edge
//! windows against a reference count -- including the
//! tightest wrap alias, an opposite-edge bed one block
//! inside the edge, whose wrapped difference (50) sits
//! one past the narrowed width (49). The prior lane only
//! changed `occupied_beds`' spill (past 32 distinct beds) from
//! an `FxHashSet` probed with `contains` then `insert`
//! to an `FxHashMap<u32, ()>` probed once with `entry`:
//! every new distinct bed past the spill hashed its
//! packed key twice, now an occupied entry short-
//! circuits a repeat before the squared test exactly
//! as the `contains` hit did, a vacant entry is held
//! across that test and inserted only for an
//! in-sphere bed (dropping it for a window-corner bed
//! inserts nothing, as before), and repeats/corner
//! claims hash once either way (`HashSet::entry` is
//! unstable, hence the map to `()`; the counted set
//! is unchanged), pinned by a regression test
//! crossing post-spill repeats, corner repeats and a
//! new distinct bed after them. The prior lane only
//! reordered the axis
//! checks in `occupied_beds`' window and
//! `cats_near_count` from x,y,z to x,z,y: claimed beds
//! and live cats spread horizontally across the
//! dimension while their y sits in the surface band
//! around the candidate's y, so a bed/cat that passes
//! the x window usually fails on z, not y -- the old
//! order charged it the full y range test (two
//! compares) before the z test rejected it, the new
//! order rejects on z first and never reaches y. A
//! bed/cat inside all three axes pays the same three
//! tests either way, and one failing only y (a village
//! directly above/below the candidate) pays the z test
//! first; the counted sets are unchanged (a plain
//! conjunction reorder, NaN-unknown axis included),
//! pinned by a regression test crossing each axis'
//! in/out/touching/NaN values against reference
//! counts. The prior lane only packed `occupied_beds`'
//! dedup key: an in-window bed is within 48 of `pos` on
//! every axis, so its three deltas (+48, 0..=96) fit
//! 7 bits each in one `u32`, and the sorted stack / spill
//! set now key on that instead of the 12-byte `[i32; 3]`
//! — repeat claims (the unbounded input) binary-search
//! and hash one word instead of a three-coordinate
//! array, insertion shifts 4-byte keys, and the squared
//! test reuses the same bounded deltas in `i32` (each
//! square <= 48^2, sum far inside `i32`) instead of
//! widening to `i64`. The window/edge checks still run
//! first, so far and edge beds never reach the packing,
//! and the counted set is unchanged, pinned by a
//! regression test crossing field-boundary deltas,
//! repeats, the spill and one-inside-the-edge positions
//! against a reference count. The prior lane only
//! swapped `occupied_beds`'
//! spill set (past 32 distinct beds) from the std
//! SipHash `HashSet` to the crate's `FxHashSet` — the
//! same set semantics and counted set, but every
//! post-spill claim (repeat lookups are the unbounded
//! input, and new distinct beds hash twice, contains +
//! insert) now pays a few multiply/rotate steps over
//! the three coordinates instead of SipHash rounds over
//! them; bed positions are world data, the same key
//! shape `item_areas` already keys an `FxHashMap` by,
//! and the <=32-bed stack path is untouched. Pinned by
//! a regression test counting a several-thousand-bed
//! spill (distinct, repeats, corner/far claims) against
//! a reference count. The prior lane only kept
//! `occupied_beds`'
//! 32-bed dedup stack sorted, so its already-counted
//! check is a binary search (~5 compares) instead of a
//! linear scan of up to 32 beds on every in-window
//! claim — repeat claims are the unbounded input, while
//! the insertion shift that maintains the order runs
//! only for a new distinct bed, at most 32 times per
//! call, and the hash-set spill past 32 distinct beds
//! is unchanged; the counted set is unchanged, pinned
//! by a regression test crossing insertion orders,
//! duplicates, out-of-sphere repeats and the spill
//! transition against a reference count. The prior
//! lane only deferred
//! `hut_contains`'s edge scan behind its box test: an
//! out-of-box pair is false whether or not either side
//! sits on the coordinate edge, so the far origins
//! production resolves around a candidate now reject on
//! the first widened axis difference instead of paying
//! both six-compare `invalid_pos` scans first, while an
//! in-box pair still takes both scans and an edge
//! origin/candidate is still never inside; the verdict
//! is unchanged, pinned by a regression test crossing
//! edge/near-edge/far/inside origins and candidates
//! against the former formula. The prior
//! `cats_near_count` per-axis rewrite from
//! `(inside || is_nan)` to `!(<= lo || >= hi)`: a NaN
//! coordinate makes both outside-comparisons false, so
//! "not provably outside" is exactly "inside or
//! unknown", while touching/far/+-inf coordinates are
//! provably outside as before. The far-cat majority
//! (production runs this twice per attempt over every
//! live cat, most outside the box on x) no longer pays
//! an `is_nan` test per rejected axis; the counted set
//! is unchanged, pinned by a regression test crossing
//! NaN/+-inf/touching/inside values on all axes against
//! the former formula. The prior edge-scan-gate,
//! known-check-before-squared, spill-hash-set,
//! 128-claim-spill removal, stack-dedup, exact-sized
//! `candidate_chunks` / hoisted-bound and 2026-12-18
//! 03:44 UTC edits are likewise unrun/unverified —
//! re-read this lane, no cargo run):
//! the pure spawn-decision core
//! below (`due`,
//! `candidate_offset`/`candidate_pos`, `candidate_chunks`,
//! `occupied_beds`, `cats_near_count`,
//! `bedrock_village_takes_cat`, `hut_takes_cat_count`,
//! `spawn_decision`, kitten/black rolls) is the single owner and
//! is driven by the real production path: `src/server.rs`
//! `Game::tick_cat_spawner` holds ONE `CatSpawner`, ticks it every
//! server tick (mob-spawning gates permitting), measures the
//! facts at the candidate (living overworld players, cached =
//! loaded chunks at pos +- 10, POI claimed beds / village
//! centres, live cat positions, ground/headroom) and spawns the
//! cat through `Game::spawn_mob`. `src/mob_passive.rs`'s former
//! local decision duplicates now delegate here; its two-phase
//! `propose`/`resolve_cat_candidate` remains a test/adapter
//! surface over this same core, not a second decision.
//! Harmonization, stated plainly: the village quota driven in
//! production is the Bedrock 1.21.50 rule (1 cat per 4 owned
//! beds, max 5 — `bedrock_village_takes_cat`), NOT the Java rule
//! (>4 occupied beds, <5 cats in 48) in the demoted
//! `village_takes_cat` below; cat counting reconstructs the
//! adult cat bounds (0.6 wide, 0.7 high) from each supplied
//! position and strict-intersects them with the
//! inflate(radius, 8, radius) box, matching Horizon's
//! `cats_near` mob-bounds test instead of undercounting cats
//! whose bounds cross the box edge while their feet point is
//! outside it. The counting radius domain is exactly the
//! two vanilla radii (16 hut / 48 village): a stray radius
//! is an unknown count that blocks both quotas, since a
//! smaller-than-vanilla radius undercounts cats and would
//! pass a quota the real radius blocks. The caller supplies positions only, so a
//! kitten at the exact edge is counted with the adult box;
//! exact kitten-edge counting needs the integrator to pass
//! age/bounds. The swamp-hut fact is measured, not
//! fabricated: the server resolves the deterministic
//! placement origins around the candidate unconditionally
//! (not only on the non-village branch, so the hut
//! fallback also fires in a village column whose village
//! does not take the cat) (`structures::structure_origin("witch_hut", region, seed)`
//! — the same origin chunk generation stamps the hut at, so
//! a `Some` origin is a hut the world actually placed) and
//! tests the candidate against `hut_contains` (the
//! builder-derived box below; `/place structure` huts and
//! the Java template box are not claimed), passing the real
//! boolean to `spawn_decision` so the hut branch fires
//! live. Full-moon likewise has a source and is
//! wired live: the server reads `dimensions::moon_phase(0,
//! total_ticks)` (index 0 = full; `is_full_moon_phase` below
//! is the single owner of that mapping), draws the black roll
//! only under a full moon, and applies `spawn_variant`'s
//! verdict to the spawned cat (variant + passive mirror, then
//! a metadata rebroadcast, since `spawn_mob` has no variant
//! parameter and already sent AddActor). The normal-variant
//! range (0..=9, black 10 excluded) is owned here too, so the
//! spawner path no longer takes the generic cat roll in
//! `entities` that could produce black on any night.
//! Variant harmonization, stated plainly: Horizon's
//! `spawnCat` forces the persistent (swamp-hut branch) cat
//! black — that is Java-only (`cats_spawn_as_black`); in
//! Bedrock only the worldgen hut cat is forced black and
//! spawner cats (village or hut branch) roll the normal
//! table, black only on a full-moon hit. The former
//! `variant_for_spawn_decision` (persistent => black, zero
//! production callers) is therefore deleted, not wired:
//! wiring it would have imported the Java rule into
//! Bedrock. `spawn_variant` below is the single owner and
//! is what production (`tick_cat_spawner`) already calls,
//! so no integrator retarget is owed for variant. The
//! `src/mob_passive.rs` adapter likewise forces black only
//! for its worldgen-hut flag, consistent with this.
//!
//! Compile-enforced demotion (grep-verified 2026-12-18: zero
//! callers outside this file in `src/` + `crates/`): the
//! Java-shaped helpers still exercised by unit tests
//! (`candidate`, `village_takes_cat`, `hut_takes_cat`,
//! `cats_near`) are private `#[cfg(test)]` — not compiled into
//! production and not reachable even in test builds from
//! outside this module. `cats_near` itself no longer
//! re-derives the inflate/bounds box: it filters live,
//! non-removed cats and delegates counting to the production
//! `cats_near_count`, deleting the last in-file duplicate
//! decision (the former copy intersected the mob kind's
//! generic bounds — 1.95 high in the test fixture, not a
//! cat's 0.7 — and missed a NaN-position cat the
//! production unknown-bounds rule counts). The zero-caller Java shell
//! (`CatLevel`, `CatSpawner::tick`, `attempt`, `spawn_cat` —
//! the structure-tag/`spawnCat` surface Bedrock lacks, whose
//! black-at-origin quirk Bedrock explicitly does not apply)
//! is deleted, not parked. Constants only this module reads
//! (`CAT_HALF_WIDTH`, `CAT_HEIGHT`, `HUT_HALF_X/Z`,
//! `KITTEN_CHANCE`) are private. Remaining `pub` inventory
//! (grep of `src/` + `crates/`, 2026-12-18, this file
//! excluded): direct production callers in `src/server.rs`
//! `Game::tick_cat_spawner` (itself ticked every server
//! tick) for `CatSpawner`/`due`, `candidate_offset`,
//! `candidate_pos`, `candidate_chunks`, `occupied_beds`,
//! `cats_near_count`, `bedrock_village_takes_cat`,
//! `hut_takes_cat_count`, `hut_contains`, `spawn_decision`,
//! `is_kitten_roll`, `is_full_moon_phase`,
//! `NORMAL_VARIANT_COUNT`, `spawn_variant`. Five `pub`
//! surfaces have NO production caller of their own and are
//! NOT live as `pub` API (the `BLACK_VARIANT` /
//! `is_black_roll` logic itself is live internally through
//! the production-called `spawn_variant` below; their only
//! external references are the `src/mob_passive.rs`
//! wrappers `CAT_BLACK_VARIANT`/`cat_black_variant` and
//! `cat_spawn_is_black`, reached in production only via
//! `passive_spawn_traits` with
//! `PassiveSpawnInput::default()` from `src/entities.rs`
//! natural-spawn finalize -- `full_moon`/`worldgen_hut_cat`
//! false, so `cat_spawn_is_black` short-circuits before
//! `is_black_roll` and the black variant is never taken
//! on that path -- and via the test-only two-phase adapter
//! `resolve_cat_candidate`/`tick_cat_spawner` there, which
//! has no production caller of its own):
//! `TICK_DELAY` (only the otherwise-unused
//! `CAT_SPAWN_TICK_DELAY` re-export in `src/mob_passive.rs`),
//! `bedrock_village_quota` (only the
//! `bedrock_village_cat_quota` wrapper there, whose callers
//! are unit tests; production reads the quota through
//! `bedrock_village_takes_cat`), and the
//! `CatSpawner::next_tick` field (only the `src/mob_passive.rs`
//! adapter `CatSpawner::due` struct literal/read; the server
//! uses `CatSpawner::default` + `due`), and the
//! `BLACK_VARIANT` / `is_black_roll` `pub` surfaces above.
//! They cannot be demoted compile-enforced from this file
//! alone: each is still referenced from
//! `src/mob_passive.rs`, so making it private/`pub(crate)`
//! breaks that crate's compilation. Short of that, all
//! five are demoted with `#[doc(hidden)]` so they are not
//! presented as public API (visibility itself is unchanged;
//! `doc(hidden)` is not an access restriction). The
//! integrator must first delete/retarget those five
//! `mob_passive` references to allow a real visibility
//! demotion; until then they stay `pub`
//! solely for that adapter/re-export surface, not as a
//! production or vendored-live claim.
use horizon_client::fast_hash::FxHashMap;
#[cfg(test)]
use horizon_client::chunk_map::ChunkMap;
#[cfg(test)]
use horizon_client::mobs::{Mob, Species};
#[cfg(test)]
use horizon_core::{geometry::Vec3, random::RandomSource};

/// No production caller (see header): `pub` only for the
/// unused `CAT_SPAWN_TICK_DELAY` re-export in
/// `src/mob_passive.rs`; `due` is the production reader.
#[doc(hidden)]
pub const TICK_DELAY: i32 = 1200;

/// `CatSpawner.nextTick`.
#[derive(Clone, Debug, Default)]
pub struct CatSpawner {
    /// No production reader/writer (see header): `pub` only
    /// for the `src/mob_passive.rs` adapter `CatSpawner::due`
    /// struct literal/read; the server holds the default
    /// and calls `due`.
    #[doc(hidden)]
    pub next_tick: i32,
}
impl CatSpawner {
    /// Counts down one tick; true when a spawn attempt is due.
    pub fn due(&mut self) -> bool {
        // Saturating: a corrupt/restored `i32::MIN` countdown is due
        // immediately, matching the Bedrock fallback in `mob_passive`.
        // A countdown past one full delay is likewise corrupt (the
        // only writer sets `TICK_DELAY`): clamp it so a restored
        // `i32::MAX` cannot silence the spawner for years.
        self.next_tick = self.next_tick.min(TICK_DELAY).saturating_sub(1);
        if self.next_tick > 0 {
            return false;
        }
        self.next_tick = TICK_DELAY;
        true
    }
}

// ---------------------------------------------------------------------------
// Pure spawn-decision core (production): every number/branch the
// Bedrock adapter measures facts for. Draws stay with the caller
// (its RNG stream); the mapping from draws + facts to the
// decision lives only here.
// ---------------------------------------------------------------------------

/// Candidate offset on one axis: magnitude 8..=31 (`8 +
/// nextInt(24)`) with a sign draw. `roll` is the caller's
/// `nextInt(24)` draw. A stray draw outside 0..=23 is an
/// out-of-contract RNG result: it must refuse the attempt,
/// not fabricate the nearest vanilla offset the RNG never
/// drew (the former clamp turned 24+ into the maximum 31
/// and a negative draw into the minimum 8, spawning at a
/// position no draw produced — the fabrication `candidate`
/// below already refuses for its other draws, and the
/// stray-offset refusal `candidate_pos` applies to its
/// inputs). It therefore returns 0, a magnitude
/// `candidate_pos` rejects onto the corrupt-position
/// sentinel; every caller (production `tick_cat_spawner`,
/// the `mob_passive` adapter, `candidate`) feeds the
/// offset straight to `candidate_pos`, so a stray draw
/// fails closed with no signature change.
pub fn candidate_offset(roll: i32, negative: bool) -> i32 {
    if !(0..=23).contains(&roll) {
        return 0;
    }
    let n = 8 + roll;
    if negative { -n } else { n }
}

/// Candidate block position: the picked living player's block
/// position plus the two axis offsets (y unchanged). The
/// offsets are `candidate_offset` outputs, so each magnitude
/// is 8..=31; a stray offset outside that range (0 would put
/// the candidate on the player's own block, 7 or 32+ is a
/// position vanilla never draws) takes the corrupt-position
/// sentinel below instead of a spawnable candidate, exactly
/// like the out-of-range scalars the other core functions
/// refuse.
///
/// A non-finite or out-of-`i32`-range player coordinate has no
/// block position. It must not collapse to the origin (Rust's
/// float-to-int cast maps NaN to 0), where a loaded village
/// could otherwise accept a cat for a corrupt player position.
/// The all-`i32::MAX` sentinel requires the unloadable
/// sentinel chunk from `candidate_chunks`, so the
/// loaded-chunk gate fails closed for it in production;
/// only a corrupt caller-asserted loaded list naming
/// that chunk could pass the gate. The fact/decision
/// core below therefore also rejects the sentinel
/// itself — and any single-axis edge position like it
/// (`invalid_pos`; `occupied_beds` counts no beds there,
/// `cats_near_count` reports an unknown count that blocks
/// both quotas, `hut_contains` is false, and the in-file
/// `candidate` refuses it), so no spawn decision can be
/// taken at it even when the chunk gate passes; callers
/// must still never spawn at the sentinel directly. An axis
/// offset that would overflow `i32` (player at the coordinate
/// edge, or a stray out-of-contract offset) takes the same
/// sentinel instead of saturating onto the edge column, where
/// the candidate would no longer be the offset position the
/// decision rules measured.
/// The corrupt-position sentinel `candidate_pos` returns;
/// every fact function below rejects it (see its doc).
/// `candidate_pos` collapses ANY edge-axis result (not
/// only overflow / non-finite input) onto this sentinel
/// at the source: a single-axis edge result such as
/// `[0, i32::MAX, 0]` otherwise passes the y-blind
/// loaded-chunk gate and the production caller measures
/// ground/feet/head blocks there before the fact core
/// rejects it, while the sentinel requires the
/// unloadable sentinel chunk and is rejected by every
/// fact function besides. One block inside the edge is still
/// returned as-is.
const INVALID_POS: [i32; 3] = [i32::MAX; 3];

/// Whether `pos` sits on the `i32` coordinate edge on any
/// axis. The sentinel above is only the all-`MAX` case:
/// a single axis can also sit exactly on the edge without
/// overflowing (a player 8 blocks from the edge plus an
/// 8 offset, or a player `y` of `i32::MAX`/`i32::MIN`
/// carried through unchanged -- `candidate_pos` now
/// collapses those onto the sentinel, but fact-function
/// inputs measured elsewhere can still carry them).
/// `candidate_chunks` refuses those at the gate too
/// (the plain +- 10 set ignores `y`, so `[0,
/// i32::MAX, 0]` would pass on the ordinarily loaded
/// chunks around the origin). No world reaches the coordinate
/// edge, so every fact function below rejects any
/// edge-axis position, not just the sentinel; otherwise
/// beds/cats/a hut origin that happen to sit near the
/// edge could take a spawn decision at a position that
/// does not exist.
fn invalid_pos(pos: [i32; 3]) -> bool {
    pos.iter().any(|&v| v == i32::MAX || v == i32::MIN)
}

pub fn candidate_pos(player: [f64; 3], x_offset: i32, z_offset: i32) -> [i32; 3] {
    // Range tests, not `abs`: `i32::MIN.abs()` overflows.
    let valid_offset = |o: i32| (8..=31).contains(&o) || (-31..=-8).contains(&o);
    if !valid_offset(x_offset) || !valid_offset(z_offset) {
        return INVALID_POS;
    }
    let block = |v: f64| -> Option<i32> {
        let floored = v.floor();
        (floored >= f64::from(i32::MIN) && floored < 2_147_483_648.0)
            .then_some(floored as i32)
    };
    let (Some(x), Some(y), Some(z)) = (block(player[0]), block(player[1]), block(player[2]))
    else {
        return INVALID_POS;
    };
    let (Some(cx), Some(cz)) = (x.checked_add(x_offset), z.checked_add(z_offset)) else {
        return INVALID_POS;
    };
    let pos = [cx, y, cz];
    if invalid_pos(pos) {
        INVALID_POS
    } else {
        pos
    }
}

/// Chunks that must all be loaded for a candidate:
/// `hasChunksAt(pos +- 10)` on both axes. An invalid
/// edge position (see `invalid_pos`) instead requires
/// the unloadable sentinel chunk below: the plain
/// +- 10 set ignores `y`, so `[0, i32::MAX, 0]` used
/// to require only the ordinarily loaded origin chunks
/// and the loaded-chunk gate passed for a position
/// that does not exist, letting the caller measure
/// ground/feet/head blocks there before the fact core
/// rejected it. No real loaded set contains the
/// sentinel chunk, so the gate now fails closed at
/// the same place every other fact function rejects
/// the position; the fact core remains the backstop
/// for a corrupt asserted list naming it.
pub fn candidate_chunks(pos: [i32; 3]) -> Vec<(i32, i32)> {
    if invalid_pos(pos) {
        return vec![(i32::MAX, i32::MAX)];
    }
    // Widen before +- 10: saturating in i32 dropped the
    // chunk beyond the coordinate edge, so a candidate
    // one block inside the edge required only the edge
    // chunk itself and the loaded-chunk gate could pass
    // there. In i64 the +- 10 span and its chunk coords
    // (at most +-134_217_729) still fit i32.
    let chunk_range = |v: i32| {
        let v = i64::from(v);
        (v - 10) >> 4..=(v + 10) >> 4
    };
    // The 21-block span crosses two or three chunks per
    // axis (three when it straddles both borders, e.g.
    // pos 6: blocks -4..=16). Both axis counts are known
    // before the loop, so reserve their exact product
    // (4, 6, or 9) instead of always the 3x3 maximum:
    // the common 2x2 attempt allocates four slots, and
    // the push loop still never reallocates.
    let xs = chunk_range(pos[0]);
    let zs = chunk_range(pos[2]);
    let nx = (xs.end() - xs.start() + 1) as usize;
    let nz = (zs.end() - zs.start() + 1) as usize;
    let mut out = Vec::with_capacity(nx * nz);
    for cx in xs {
        for cz in zs.clone() {
            out.push((cx as i32, cz as i32));
        }
    }
    out
}

// The village section distance `spawn_decision` branches on
// (<= 2 is the village column) has ONE owner:
// `custom_spawner::sections_to_village`, which production
// (`Game::tick_cat_spawner`) calls. The former duplicate
// definition here (same Chebyshev/cap-7 rule over block
// positions, zero
// production callers) is deleted; do not re-add a second
// computation of that scalar in this module.

/// Distinct claimed (occupied) beds within 48 blocks of `pos`
/// (squared distance <= 48^2) — the bed count both quotas read.
pub fn occupied_beds(beds: &[[i32; 3]], pos: [i32; 3]) -> usize {
    // An invalid edge position owns no beds: beds that
    // happen to sit near the coordinate edge must not fill
    // a village quota for a position that does not exist.
    if invalid_pos(pos) {
        return 0;
    }
    // Axis window around `pos`, derived once: production
    // passes every claimed bed in the dimension, so the
    // far-bed majority must reject on one unsigned
    // difference per axis (below), not on the edge scan
    // plus three widened delta/abs pairs per bed.
    // Saturating bounds keep the window a superset of
    // the 48-sphere one block inside
    // the coordinate edge (the edge itself is rejected
    // above for `pos` and below for each bed), the window
    // is the per-axis bound, and beds inside it still take
    // the exact widened squared test, so the counted set
    // is unchanged.
    let lo = [
        pos[0].saturating_sub(48),
        pos[1].saturating_sub(48),
        pos[2].saturating_sub(48),
    ];
    let hi = [
        pos[0].saturating_add(48),
        pos[1].saturating_add(48),
        pos[2].saturating_add(48),
    ];
    // Window width per axis (`hi - lo`: 96 ordinarily,
    // less where a saturating bound clamped at the
    // coordinate edge; `hi >= lo` and the difference is
    // at most 96, so the subtraction cannot overflow).
    // The loop's window test is then one unsigned
    // difference per axis instead of the two compares a
    // range `contains` charges: a bed inside the window
    // differs from `lo` by at most the width, a bed
    // above `hi` by more, and a bed below `lo` wraps to
    // a huge unsigned difference -- the same counted
    // set, one branch per axis for the far majority.
    let width = [
        (hi[0] - lo[0]) as u32,
        (hi[1] - lo[1]) as u32,
        (hi[2] - lo[2]) as u32,
    ];
    // An edge bed can sit inside that window only when
    // `pos` itself is within 48 of the edge on some axis:
    // at `MAX - 48` the saturating bound reaches `MAX`
    // (likewise `MIN + 48` reaches `MIN`), one block
    // further in it stops a block short and the window
    // check alone already excludes every edge bed.
    // Derive that once, so the common attempt's
    // in-window beds pay one bool test instead of the
    // six-compare edge scan in the loop; near the edge
    // the scan still runs exactly as before and the
    // counted set is unchanged.
    let edge_possible = pos
        .iter()
        .any(|&v| v >= i32::MAX - 48 || v <= i32::MIN + 48);
    // Distinct counting: the former shape heap-collected
    // every in-range claim (duplicates included) and
    // sorted it, even for the handful of beds a village
    // attempt actually sees. Dedup on the stack instead:
    // up to 32 distinct in-range beds (past the 20 that
    // already saturate the Bedrock quota) count with no
    // allocation, however many claims repeat them. The
    // dedup key is packed: the window check below bounds
    // every delta from `pos` to -48..=48, so `delta + 48`
    // (0..=96) fits 7 bits and the three axes pack into
    // one `u32` key, injective over exactly the beds
    // that reach it. The stack stays sorted by that key,
    // so the already-counted check below is a binary
    // search (~5 one-word compares at full stack) instead
    // of a linear scan of up to 32 beds charged to every
    // in-window claim -- repeat claims (counted beds and
    // out-of-sphere corner beds alike) are the unbounded
    // input, while the insertion shift that maintains
    // the order (4-byte keys, not 12-byte positions) runs
    // only when a new distinct bed is counted, at most
    // 32 times per call. Past 32
    // distinct beds counting spills to an
    // `FxHashMap<u32, ()>` of the same packed keys
    // (not the std SipHash set: post-spill repeat
    // lookups are the unbounded input, so the
    // per-claim hash is the spill's hot cost; one
    // `u32` write replaces the three coordinate
    // writes the `[i32; 3]` key paid. A map to `()`,
    // not a set, because `HashSet::entry` is unstable
    // and `entry` is what lets a new distinct bed
    // past the spill hash once instead of the former
    // `contains` + `insert` pair hashing it twice)
    // seeded with the stack beds, so a flood of any bed
    // cannot grow or re-sort the spill (the former
    // collect/sort/dedup spill only skipped stack-bed
    // duplicates; repeats of the 33rd+ bed still piled
    // up unbounded). The already-counted check (stack
    // binary search before the spill, map `entry`
    // after it -- the seed makes the map alone
    // authoritative then, so post-spill repeats do
    // not search the stack beds before hashing)
    // runs before the squared-distance test below: a
    // known bed is exactly a distinct in-sphere bed
    // already counted, so a repeat claim short-circuits
    // after the window/edge checks instead of paying
    // the squared-distance multiply test on every repeat
    // (the deltas themselves are already computed for
    // the packed key).
    // In-window out-of-sphere beds pay that known-check
    // they previously skipped; that is bounded by
    // distinct positions, while repeat claims are the
    // unbounded input. The counted set is unchanged.
    const STACK_BEDS: usize = 32;
    let mut stack = [0u32; STACK_BEDS];
    let mut stack_len = 0usize;
    let mut spilled: Option<FxHashMap<u32, ()>> = None;
    for b in beds.iter().copied() {
        // Axis order x,z,y (see header): beds spread
        // horizontally, their y sits near the
        // candidate's, so z rejects the x-passing far
        // majority before the y test is paid.
        if b[0].wrapping_sub(lo[0]) as u32 > width[0]
            || b[2].wrapping_sub(lo[2]) as u32 > width[2]
            || b[1].wrapping_sub(lo[1]) as u32 > width[1]
            // A bed on the coordinate edge does not exist
            // (see `invalid_pos`): corrupt edge claims next
            // to a one-inside-the-edge candidate must not
            // fill the village quota -- the unsafe direction
            // the pos-side rejection above cannot cover.
            // Checked after the window so far beds never
            // pay the edge scan, and gated on
            // `edge_possible` so in-window beds do not pay
            // it either unless an edge bed could actually
            // be inside the window; then it is still
            // rejected here.
            || (edge_possible && invalid_pos(b))
        {
            continue;
        }
        // In-window and non-edge, so each delta is in
        // -48..=48 (the saturating window bounds only
        // shrink that range next to the coordinate edge,
        // whose beds were just rejected): the plain `i32`
        // subtractions cannot overflow, `delta + 48` fits
        // 7 bits per axis, and the packed key below is
        // injective over these beds.
        let dx = b[0] - pos[0];
        let dy = b[1] - pos[1];
        let dz = b[2] - pos[2];
        debug_assert!((-48..=48).contains(&dx));
        debug_assert!((-48..=48).contains(&dy));
        debug_assert!((-48..=48).contains(&dz));
        let key =
            ((dx + 48) as u32) << 14 | ((dy + 48) as u32) << 7 | (dz + 48) as u32;
        // Already counted: a repeat claim short-circuits
        // here, before the squared test (see above).
        // Pre-spill the sorted stack answers by binary
        // search and, for a new bed, also yields the
        // insertion point that keeps it sorted if the
        // squared test below counts the bed. Post-spill
        // one `entry` probe hashes the key once: an
        // occupied entry is the repeat short-circuit,
        // and the vacant entry is held across the
        // squared test and inserted only if the bed
        // counts -- dropping it for a window-corner bed
        // inserts nothing. The former `contains` +
        // `insert` pair hashed every new distinct bed
        // past the spill twice for the same verdict.
        let mut vacant = None;
        let insert_at = match &mut spilled {
            Some(map) => match map.entry(key) {
                std::collections::hash_map::Entry::Occupied(_) => continue,
                std::collections::hash_map::Entry::Vacant(entry) => {
                    vacant = Some(entry);
                    None
                }
            },
            None => match stack[..stack_len].binary_search(&key) {
                Ok(_) => continue,
                Err(at) => Some(at),
            },
        };
        // Bounded deltas (above): each square is at most
        // 48^2, so the sum is exact in `i32` -- the former
        // widened `i64` test bought nothing once the
        // window check had already bounded the deltas.
        if dx * dx + dy * dy + dz * dz > 48 * 48 {
            continue;
        }
        if let Some(entry) = vacant {
            entry.insert(());
        } else if stack_len == STACK_BEDS {
            let mut map = FxHashMap::with_capacity_and_hasher(
                stack_len + 1,
                Default::default(),
            );
            map.extend(stack[..stack_len].iter().copied().map(|k| (k, ())));
            map.insert(key, ());
            spilled = Some(map);
        } else {
            // Insert at the binary-search point, shifting
            // the sorted tail one slot: at most 31 keys,
            // only for a new distinct bed (see above).
            let at = insert_at.expect("pre-spill insertion point");
            stack.copy_within(at..stack_len, at + 1);
            stack[at] = key;
            stack_len += 1;
        }
    }
    match spilled {
        None => stack_len,
        Some(set) => set.len(),
    }
}

/// Adult cat bounds Horizon's `cats_near` intersects with the
/// counting box: 0.6 wide (half-width 0.3) and 0.7 high,
/// feet at the supplied position.
const CAT_HALF_WIDTH: f64 = 0.3;
const CAT_HEIGHT: f64 = 0.7;

/// Cats whose bounds intersect the unit cube at `pos` inflated
/// by (radius, 8, radius) — Horizon's `cats_near` test
/// (`AABB(pos).inflate(radius, 8, radius)` against each mob's
/// bounds, strict on every axis: bounds merely touching the
/// box do not count). The Bedrock caller supplies positions
/// only, so the adult bounds above are reconstructed from
/// each position (see header for the kitten-edge limit);
/// counting the feet point instead undercounted cats just
/// outside the box whose bounds cross into it, letting both
/// quotas spawn past a cat Horizon would have counted. A
/// cat whose supplied position has a NaN axis (a corrupt
/// live row the caller still collected) has unknown bounds
/// on that axis: every box comparison against it is false,
/// so it used to count as absent and both quotas could
/// spawn past it. It now counts as one near cat — the
/// exact upper bound for one cat, so the hut rule (zero
/// allowed) blocks and the village quota charges it once,
/// no more — unless another axis of that same position
/// already proves the cat outside the box (e.g.
/// `[NaN, 64, 100_000]`): unknown on one axis cannot pull
/// a cat in from a known-far axis, and counting it would
/// let one corrupt row block the hut rule forever from
/// anywhere in the world. A ±inf axis is known-far, not
/// unknown — bounds at infinity never intersect the finite
/// box, as in Horizon's AABB test — so it proves the cat
/// out exactly like a finite far axis; only NaN counts as
/// unknown. Only the two vanilla radii are meaningful
/// here (16 for the hut rule, 48 for the village quota --
/// every caller passes exactly one of them); any other
/// radius is a stray scalar and reads as the blocking
/// unknown count below, never as a real count.
pub fn cats_near_count(cat_positions: &[[f64; 3]], pos: [i32; 3], radius: f64) -> usize {
    // An invalid radius makes the count unknown, and an
    // unknown count must block, not spawn: NaN/inf/negative
    // made every box comparison false ("zero cats", both
    // quotas pass), and a finite radius smaller than the
    // vanilla one the caller meant (a decimal slip such as
    // 1.6 for 16, or 24 for 48) undercounts the cats the
    // real radius would have caught the same way. An
    // invalid edge position is the same unknown: zero cats
    // near a position that does not exist would pass the
    // hut rule outright.
    if (radius != 16.0 && radius != 48.0) || invalid_pos(pos) {
        return usize::MAX;
    }
    let (x, y, z) = (f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]));
    // Box bounds on the cat position (see the filter
    // comment): loop-invariant, so derive them once here
    // instead of six f64 additions per cat -- production
    // runs this twice per attempt over every live cat.
    // The expressions are unchanged, so the strict
    // touching-edge comparisons round identically.
    let x_lo = x - radius - CAT_HALF_WIDTH;
    let x_hi = x + 1.0 + radius + CAT_HALF_WIDTH;
    let y_lo = y - 8.0 - CAT_HEIGHT;
    let y_hi = y + 9.0;
    let z_lo = z - radius - CAT_HALF_WIDTH;
    let z_hi = z + 1.0 + radius + CAT_HALF_WIDTH;
    cat_positions
        .iter()
        .filter(|p| {
            // Bounds [p.x - 0.3, p.y, p.z - 0.3] ..
            // [p.x + 0.3, p.y + 0.7, p.z + 0.3] strict-
            // intersected with [x - radius, y - 8, z - radius]
            // .. [x + 1 + radius, y + 9, z + 1 + radius],
            // written on the position to avoid subtraction
            // rounding at the touching edge. Per axis, a
            // NaN coordinate is unknown (counts, see above)
            // but any other coordinate outside its interval
            // — finite far or ±inf — proves the cat out,
            // whatever the other axes say. Written as
            // "not provably outside": NaN makes both
            // outside-comparisons false, so it counts as
            // unknown with no `is_nan` test — which the
            // former `(inside || is_nan)` shape charged to
            // every far cat (the production majority: this
            // runs twice per attempt over every live cat)
            // on its first rejected axis. Touching either
            // bound is provably outside, exactly the strict
            // intersection above.
            // Axis order x,z,y (see header): cats spread
            // horizontally, their y sits near the
            // candidate's, so z rejects the x-passing
            // far majority before the y test is paid.
            !(p[0] <= x_lo || p[0] >= x_hi)
                && !(p[2] <= z_lo || p[2] >= z_hi)
                && !(p[1] <= y_lo || p[1] >= y_hi)
        })
        .count()
}

/// Bedrock 1.21.50 village cat quota: 1 cat per 4 owned
/// (claimed) beds, at most 5. This harmonized rule, not the
/// Java `village_takes_cat` below, is what production drives
/// -- through `bedrock_village_takes_cat` below; this
/// function itself has no production caller (see header:
/// `pub` only for the test-called `bedrock_village_cat_quota`
/// wrapper in `src/mob_passive.rs`).
#[doc(hidden)]
pub fn bedrock_village_quota(owned_beds: usize) -> usize {
    (owned_beds / 4).min(5)
}
/// Whether a village with `owned_beds` claimed beds takes
/// another cat given `cats` already near it: strictly
/// below [`bedrock_village_quota`].
pub fn bedrock_village_takes_cat(owned_beds: usize, cats: usize) -> bool {
    cats < bedrock_village_quota(owned_beds)
}

/// Swamp-hut rule: no cat within 16 blocks.
pub fn hut_takes_cat_count(cats_within_16: usize) -> bool {
    cats_within_16 == 0
}

/// Swamp-hut containment box, harmonized to this repo's hut
/// builder (`structures::build_witch_hut_rec`, stamped at the
/// deterministic `structure_origin("witch_hut", ..)` centre):
/// roof footprint `ox +- 4`, `oz +- 5`, floor at
/// `SEA_LEVEL + 3`, walls/roof above it. `origin` is
/// `[ox, floor_y, oz]`; a candidate counts as in the hut from
/// one block above the floor (the interior spawn level)
/// through the roof band. This is a builder-derived box, not
/// a claim about the Java template bounding box; like
/// vanilla's structure box it does not re-check that the hut
/// blocks still stand, and a `/place structure` hut (not at a
/// placement origin) is not covered.
const HUT_HALF_X: i32 = 4;
const HUT_HALF_Z: i32 = 5;
/// Whether `pos` lies in the hut box described above
/// for a hut stamped at `origin`.
pub fn hut_contains(origin: [i32; 3], pos: [i32; 3]) -> bool {
    // Widened differences: extreme origin/pos pairs must not
    // overflow into the box. Box test first: production
    // resolves placement origins around the candidate, so
    // most pairs are far outside the box and now reject on
    // the first axis difference instead of paying both
    // `invalid_pos` edge scans (six compares) up front --
    // an out-of-box pair is outside whether or not either
    // side sits on the coordinate edge.
    let d = |i: usize| i64::from(pos[i]) - i64::from(origin[i]);
    if d(0).abs() > i64::from(HUT_HALF_X)
        || d(2).abs() > i64::from(HUT_HALF_Z)
        || !(1..=6).contains(&d(1))
    {
        return false;
    }
    // In the box, neither a corrupt candidate nor a corrupt
    // hut origin is inside a hut, however close their
    // coordinates sit (an edge origin/candidate pair can
    // still be in-box, e.g. origin `MAX - 2`, candidate
    // `MAX`): the edge scans are deferred, not dropped.
    !invalid_pos(pos) && !invalid_pos(origin)
}

/// Branch rule, in Horizon's attempt order
/// (`spawnInVillage` first, `spawnInHut` only when the
/// village branch did not take the candidate): a
/// village column (sections <= 2) whose village takes
/// a cat spawns a non-persistent cat; otherwise --
/// including a hut candidate that merely sits in a
/// village column whose quota is full or whose beds
/// fall short -- a `cats_spawn_in` structure spawns a
/// persistent cat when the hut takes one. The former
/// shape branched on the section distance alone, so
/// a swamp hut near a village could never take the
/// fallback cat Horizon spawns there. Returns
/// persistence.
pub fn spawn_decision(
    sections_to_village: i32,
    village_takes: bool,
    in_hut_structure: bool,
    hut_takes: bool,
) -> Option<bool> {
    // A section distance is never outside 0..=7
    // (`sections_to_village` caps at 7); an invalid scalar from
    // an adapter must not read as "inside the village" and
    // spawn, nor fall through to the hut branch on an unknown
    // village distance.
    if !(0..=7).contains(&sections_to_village) {
        None
    } else if sections_to_village <= 2 && village_takes {
        Some(false)
    } else if in_hut_structure && hut_takes {
        Some(true)
    } else {
        None
    }
}

/// Black cat variant id. Only the worldgen swamp-hut cat
/// is forced black in Bedrock (Horizon/Java also forces
/// its persistent hut-branch spawner cat — not applied
/// here, see header); spawner cats roll the normal
/// variant table, black only on a full-moon hit (see
/// `is_black_roll`). The `pub`
/// surface has no production caller of its own (see
/// header); production reaches it through `spawn_variant`.
#[doc(hidden)]
pub const BLACK_VARIANT: u8 = 10;
/// Bedrock village-spawned cats: 25% are kittens.
const KITTEN_CHANCE: f64 = 0.25;
/// Whether a `[0, 1)` draw makes the spawned cat a kitten
/// (25%); a stray draw outside that range never does.
pub fn is_kitten_roll(roll: f64) -> bool {
    // A stray draw outside [0, 1) must not force a kitten
    // (cf. `candidate_offset`'s clamp); NaN already fails.
    (0.0..KITTEN_CHANCE).contains(&roll)
}
/// Under a full moon, 50% of spawned cats are black. The
/// caller supplies the boolean draw only when it has a real
/// full-moon fact (the server draws it only under a full
/// moon; see header). The `pub` surface has no production
/// caller of its own (see header); production reaches it
/// through `spawn_variant`.
#[doc(hidden)]
pub fn is_black_roll(full_moon: bool, roll: bool) -> bool {
    full_moon && roll
}

/// Moon-phase index 0 is the full moon (`dimensions::
/// moon_phase(0, total_ticks)` over the Horizon
/// `minecraft:moon` timeline; every other index, and any
/// out-of-range value, is not full). Single owner of the
/// phase-index -> full-moon mapping.
pub fn is_full_moon_phase(phase: usize) -> bool {
    phase == 0
}

/// Normal (non-black) cat variants are 0..=9; black (10) is
/// reached only through the full-moon roll here or the
/// worldgen swamp-hut cat, never the normal table.
pub const NORMAL_VARIANT_COUNT: i32 = 10;

/// The variant a spawner cat spawns with (village or
/// swamp-hut branch alike, Bedrock rule — see header):
/// black only when the full-moon roll hits, else the
/// caller's normal-table draw clamped into 0..=9 so a
/// stray draw cannot produce black (or an invalid
/// variant) on an ordinary night. Single owner of the
/// variant rule; production `tick_cat_spawner` calls
/// this directly. Persistence does not enter it: the
/// Java persistent=>black rule was deleted with
/// `variant_for_spawn_decision`, not wired.
pub fn spawn_variant(full_moon: bool, black_roll: bool, normal_roll: i32) -> u8 {
    if is_black_roll(full_moon, black_roll) {
        BLACK_VARIANT
    } else {
        normal_roll.clamp(0, NORMAL_VARIANT_COUNT - 1) as u8
    }
}

/// `getRandomPlayer` plus two offsets of 8 to 31 blocks, if `hasChunksAt(pos +- 10)`.
/// Test-only: zero production callers (see header).
#[cfg(test)]
fn candidate(
    random: &mut impl RandomSource,
    alive: &[Vec3],
    chunks: &ChunkMap,
) -> Option<[i32; 3]> {
    if alive.is_empty() {
        return None;
    }
    // `usize::try_from` + `get`: a player count past `i32::MAX`
    // or an out-of-contract draw must refuse the attempt, not
    // wrap the bound, pick player 0, or panic indexing.
    let bound = i32::try_from(alive.len()).ok()?;
    let pick = usize::try_from(random.next_int_bound(bound).ok()?).ok()?;
    let p = *alive.get(pick)?;
    // Delegate to the production core (single owner of the
    // offset/pos/chunk-set rules); draw order is unchanged:
    // nextInt(24) then sign, per axis, x before z.
    // An out-of-contract offset draw refuses the attempt,
    // exactly like the player pick above; it must not
    // fabricate the minimum offset (`unwrap_or(0)`) and
    // spawn a candidate the RNG never drew.
    let mut offset = || -> Option<i32> {
        Some(candidate_offset(
            random.next_int_bound(24).ok()?,
            random.next_boolean(),
        ))
    };
    let x = offset()?;
    let z = offset()?;
    let pos = candidate_pos([p.x, p.y, p.z], x, z);
    // The sentinel (and any single-axis edge position) is
    // refused outright, not via the chunk gate: a
    // map/asserted list naming the sentinel chunk must
    // not resurrect a corrupt player position as a
    // candidate.
    if invalid_pos(pos) {
        return None;
    }
    let loaded = candidate_chunks(pos)
        .iter()
        .all(|c| chunks.contains_key(c));
    loaded.then_some(pos)
}

/// `spawnInVillage`: more than four occupied beds within 48 blocks and fewer than five cats around.
/// Test-only: Java quota, not the Bedrock decision (see header).
#[cfg(test)]
fn village_takes_cat(mobs: &[Mob], pos: [i32; 3]) -> bool {
    // PoiManager.getCountInRange(HOME, IS_OCCUPIED): beds villagers have claimed.
    // `getCountInRange` counts POI claims, and a removed
    // villager's claim is gone with it; `alive()` is health-only
    // and does not exclude removed mobs (cf. `pandas.rs`).
    // Distinct-bed counting itself is the production core's
    // `occupied_beds` (single owner; the former inline
    // filter/dedup duplicate here is deleted).
    let beds: Vec<[i32; 3]> = mobs
        .iter()
        .filter(|m| m.species() == Species::Villager && m.alive() && !m.removed)
        .filter_map(|m| m.extra.bed)
        .collect();
    occupied_beds(&beds, pos) > 4 && cats_near(mobs, pos, 48.0) < 5
}

/// `spawnInHut`: no cat within 16 blocks.
/// Test-only: zero production callers (see header).
#[cfg(test)]
fn hut_takes_cat(mobs: &[Mob], pos: [i32; 3]) -> bool {
    hut_takes_cat_count(cats_near(mobs, pos, 16.0))
}

/// Cats in `AABB(pos).inflate(radius, 8, radius)`.
/// Test-only: zero production callers (see header). Counting
/// itself is the production core's `cats_near_count` (single
/// owner of the inflate/bounds rule, adult cat bounds
/// reconstructed from position — see its doc for the
/// kitten-edge limit); this adapter only applies the
/// `getEntitiesOfClass` filter the position-only core cannot:
/// live, non-removed cats (`alive()` is health-only, cf.
/// `pandas.rs`). The former inline box/bounds duplicate here
/// diverged from production on both counts that matter: it
/// intersected the mob kind's generic bounds instead of a
/// cat's, and a NaN-position cat counted as absent
/// instead of one unknown-bounds cat.
#[cfg(test)]
fn cats_near(mobs: &[Mob], pos: [i32; 3], radius: f64) -> usize {
    let positions: Vec<[f64; 3]> = mobs
        .iter()
        .filter(|m| m.species() == Species::Cat && m.alive() && !m.removed)
        .map(|m| [m.position.x, m.position.y, m.position.z])
        .collect();
    cats_near_count(&positions, pos, radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::mobs::{Anim, Brain, MobType, Part};
    use horizon_core::random::{LegacyRandom, RandomSource};
    use std::sync::Arc;

    fn test_mob_type(id: &str, species: Species) -> Arc<MobType> {
        Arc::new(MobType {
            shadow: None,
            id: id.into(),
            species,
            width: 0.6,
            height: 1.95,
            eye_height: 1.62,
            category: "misc".into(),
            max_health: 20.0,
            speed: 0.5,
            flying_speed: 0.4,
            attack_damage: 0.0,
            attack_knockback: 0.0,
            follow_range: 48.0,
            step_height: 0.6,
            armor: 0.0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            jump_strength: 0.42,
            attributes: Arc::default(),
            item_stack_limits: Arc::default(),
            attribute_bounds: Default::default(),
            gravity: 0.08,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            water_efficiency: 0.0,
            water_slowdown: 0.8,
            air_speed: 0.02,
            baby_scale: 0.5,
            head_rot_speed: 10.0,
            max_head_x_rot: 40.0,
            max_head_y_rot: 75.0,
            ambient_interval: 80,
            flags: Default::default(),
            model: Arc::new(Part {
                name: "root".into(),
                pose: [0.0; 9],
                polygons: Vec::new(),
                children: Vec::new(),
            }),
            layers: Default::default(),
            texture: String::new(),
            brain: Brain::Passive,
            anim: Anim::Humanoid { zombie_arms: false },
            sounds: ["entity.villager.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    #[test]
    fn removed_villager_beds_and_removed_cats_do_not_count() {
        let pos = [0, 64, 0];
        // Five distinct occupied beds within 48: village takes a cat.
        let mut mobs: Vec<Mob> = (0..5)
            .map(|i| {
                let mut m = Mob::new(
                    i as u32,
                    test_mob_type("minecraft:villager", Species::Villager),
                    Vec3::new(0.5, 64.0, 0.5),
                    0.0,
                );
                m.extra.bed = Some([i, 64, 0]);
                m
            })
            .collect();
        assert!(village_takes_cat(&mobs, pos));
        // Removing one villager drops its bed claim: 4 beds, no cat.
        mobs[0].removed = true;
        assert!(!village_takes_cat(&mobs, pos));

        let mut cat = Mob::new(
            99,
            test_mob_type("minecraft:cat", Species::Cat),
            Vec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        assert_eq!(cats_near(std::slice::from_ref(&cat), pos, 48.0), 1);
        assert!(!hut_takes_cat(std::slice::from_ref(&cat), pos));
        cat.removed = true;
        assert_eq!(cats_near(std::slice::from_ref(&cat), pos, 48.0), 0);
        assert!(hut_takes_cat(std::slice::from_ref(&cat), pos));

        // Counting delegates to the production core: a cat
        // below the inflate(16, 8, 16) box (box floor y=56;
        // adult cat top 55.0+0.7) does not count, even though
        // the fixture kind's generic 1.95 height would have
        // intersected under the former duplicate box math.
        let mut below = cat_at(100, Vec3::new(0.5, 55.0, 0.5));
        assert_eq!(cats_near(std::slice::from_ref(&below), pos, 16.0), 0);
        assert!(hut_takes_cat(std::slice::from_ref(&below), pos));
        // A NaN-position cat has unknown bounds and
        // counts as one near cat, as in production; the
        // former bounds intersection counted it as absent.
        below.position = Vec3::new(f64::NAN, 64.0, 0.5);
        assert_eq!(cats_near(std::slice::from_ref(&below), pos, 16.0), 1);
        assert!(!hut_takes_cat(std::slice::from_ref(&below), pos));
    }

    #[test]
    fn due_fires_on_the_first_tick_then_every_1200() {
        let mut c = CatSpawner::default();
        assert!(c.due());
        assert!((0..1199).all(|_| !c.due()));
        assert!(c.due());
    }

    #[test]
    fn due_saturates_at_i32_min_and_resets() {
        let mut c = CatSpawner { next_tick: i32::MIN };
        assert!(c.due());
        assert_eq!(c.next_tick, TICK_DELAY);
        // One tick before due: not due, lands exactly on zero next.
        let mut c = CatSpawner { next_tick: 2 };
        assert!(!c.due());
        assert_eq!(c.next_tick, 1);
        assert!(c.due());
        assert_eq!(c.next_tick, TICK_DELAY);
        // A corrupt countdown past one full delay clamps to
        // the delay instead of silencing the spawner.
        let mut c = CatSpawner { next_tick: i32::MAX };
        assert!(!c.due());
        assert_eq!(c.next_tick, TICK_DELAY - 1);
    }

    fn villager_with_bed(id: u32, bed: [i32; 3]) -> Mob {
        let mut m = Mob::new(
            id,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        m.extra.bed = Some(bed);
        m
    }

    fn cat_at(id: u32, at: Vec3) -> Mob {
        Mob::new(id, test_mob_type("minecraft:cat", Species::Cat), at, 0.0)
    }

    #[test]
    fn village_beds_dedup_and_48_block_boundary() {
        let pos = [0, 64, 0];
        // Five claims on the SAME bed count once: no cat.
        let same: Vec<Mob> = (0..5).map(|i| villager_with_bed(i, [1, 64, 0])).collect();
        assert!(!village_takes_cat(&same, pos));
        // Five distinct beds, farthest exactly 48 away: counts.
        let edge: Vec<Mob> = (44..=48)
            .enumerate()
            .map(|(i, x)| villager_with_bed(i as u32, [x, 64, 0]))
            .collect();
        assert!(village_takes_cat(&edge, pos));
        // Moving the farthest bed to 49 drops to four in range.
        let mut beyond = edge;
        beyond[4].extra.bed = Some([49, 64, 0]);
        assert!(!village_takes_cat(&beyond, pos));
        // Extreme bed coordinates must not overflow the range test.
        let extreme = vec![villager_with_bed(9, [i32::MIN, i32::MAX, i32::MIN])];
        assert!(!village_takes_cat(&extreme, pos));
    }

    #[test]
    fn village_cat_quota_blocks_at_five_cats() {
        let pos = [0, 64, 0];
        let mut mobs: Vec<Mob> = (0..5)
            .map(|i| villager_with_bed(i, [i as i32, 64, 0]))
            .collect();
        for i in 0..4 {
            mobs.push(cat_at(10 + i, Vec3::new(0.5, 64.0, 0.5)));
        }
        assert!(village_takes_cat(&mobs, pos));
        mobs.push(cat_at(14, Vec3::new(0.5, 64.0, 0.5)));
        assert!(!village_takes_cat(&mobs, pos));
        // A cat far above the inflate(48, 8, 48) box does not count.
        mobs[9] = cat_at(14, Vec3::new(0.5, 200.0, 0.5));
        assert_eq!(cats_near(&mobs, pos, 48.0), 4);
        assert!(village_takes_cat(&mobs, pos));
    }

    #[test]
    fn pure_decision_core() {
        assert_eq!(candidate_offset(0, false), 8);
        assert_eq!(candidate_offset(23, true), -31);
        // A stray offset draw outside nextInt(24)'s 0..=23
        // refuses the attempt instead of fabricating the
        // nearest vanilla offset: it yields the invalid
        // magnitude 0, which candidate_pos rejects onto the
        // sentinel on either axis/sign (the former clamp
        // spawned at 31 for 24+ and at 8 for a negative draw).
        for stray in [24, 99, i32::MAX, -1, -5, i32::MIN] {
            assert_eq!(candidate_offset(stray, false), 0, "roll {stray}");
            assert_eq!(candidate_offset(stray, true), 0, "roll {stray}");
            assert_eq!(
                candidate_pos(
                    [0.0, 64.0, 0.0],
                    candidate_offset(stray, false),
                    8
                ),
                [i32::MAX; 3],
                "roll {stray}"
            );
            assert_eq!(
                candidate_pos(
                    [0.0, 64.0, 0.0],
                    8,
                    candidate_offset(stray, true)
                ),
                [i32::MAX; 3],
                "roll {stray}"
            );
        }
        // Boundary draws still map to the vanilla extremes.
        assert_eq!(candidate_offset(23, false), 31);
        assert_eq!(candidate_offset(0, true), -8);
        assert_eq!(
            candidate_pos([100.9, 64.2, -3.1], 8, -31),
            [108, 64, -35]
        );
        // Non-finite / out-of-range player coords must not
        // collapse to a spawnable origin candidate.
        for bad in [
            [f64::NAN, 64.0, 0.0],
            [0.0, f64::NAN, 0.0],
            [0.0, 64.0, f64::INFINITY],
            [3.0e9, 64.0, 0.0],
            [0.0, -3.0e9, 0.0],
        ] {
            assert_eq!(candidate_pos(bad, 8, 8), [i32::MAX; 3]);
        }
        // An offset overflowing the coordinate edge takes
        // the sentinel, never the saturated edge column.
        assert_eq!(
            candidate_pos([2_147_483_640.0, 64.0, 0.0], 31, 8),
            [i32::MAX; 3]
        );
        assert_eq!(
            candidate_pos([-2_147_483_640.0, 64.0, 0.0], -31, 8),
            [i32::MAX; 3]
        );
        assert_eq!(candidate_pos([0.0, 64.0, 0.0], i32::MIN, 8), [i32::MAX; 3]);
        // A stray offset outside the vanilla 8..=31 magnitude
        // on either axis takes the sentinel too: 0 would put
        // the candidate on the player's own block and 7/32+
        // is a position the offset draw never produces, yet
        // both used to return an ordinary spawnable position.
        for (xo, zo) in [(0, 8), (7, 8), (-7, 8), (32, 8), (-32, 8), (8, 0), (8, -32)] {
            assert_eq!(
                candidate_pos([0.0, 64.0, 0.0], xo, zo),
                [i32::MAX; 3],
                "offset ({xo}, {zo})"
            );
        }
        // The boundary magnitudes themselves stay valid.
        assert_eq!(candidate_pos([0.0, 64.0, 0.0], -8, 31), [-8, 64, 31]);
        assert_eq!(candidate_pos([0.0, 64.0, 0.0], 31, -8), [31, 64, -8]);
        // A result landing exactly on the coordinate edge
        // without overflowing collapses onto the sentinel
        // at the source, not only in the fact core: the
        // y-edge result would otherwise pass the y-blind
        // loaded-chunk gate and reach the caller's block
        // reads before any fact function rejects it.
        for (player, xo, zo) in [
            ([0.0, 2_147_483_647.0, 0.0], 8, 8),
            ([0.0, -2_147_483_648.0, 0.0], 8, 8),
            ([2_147_483_639.0, 64.0, 0.0], 8, 8),
            ([0.0, 64.0, -2_147_483_640.0], 8, -8),
        ] {
            assert_eq!(candidate_pos(player, xo, zo), [i32::MAX; 3]);
        }
        // One block inside the edge is still returned as-is.
        assert_eq!(
            candidate_pos([2_147_483_638.0, 2_147_483_646.0, 0.0], 8, 8),
            [i32::MAX - 1, i32::MAX - 1, 8]
        );
        assert_eq!(candidate_chunks([0, 64, 0]).len(), 4);
        // Negative coordinates floor into chunks (arithmetic
        // shift), they do not truncate toward zero.
        let neg = candidate_chunks([-1, 64, -17]);
        assert_eq!(neg.len(), 4);
        assert!(neg.contains(&(-1, -2)) && neg.contains(&(0, -1)));
        // One block inside the coordinate edge the
        // +- 10 span crosses into the chunk beyond the
        // edge; that chunk must still be required
        // (saturating i32 math dropped it, letting the
        // loaded-chunk gate pass on the edge chunk
        // alone).
        let edge = candidate_chunks([i32::MAX - 1, 64, i32::MIN + 1]);
        assert_eq!(edge.len(), 4);
        assert!(edge.contains(&(134_217_728, -134_217_729)));
        assert!(edge.contains(&(134_217_727, -134_217_728)));
        // An invalid edge position itself requires only
        // the unloadable sentinel chunk, on every axis:
        // the y-edge case used to return the origin
        // chunks (the +- 10 set ignores y), so the
        // loaded-chunk gate passed there on ordinarily
        // loaded chunks.
        for invalid in [
            [i32::MAX, 64, i32::MIN],
            [0, i32::MAX, 0],
            [0, i32::MIN, 0],
            [i32::MAX; 3],
        ] {
            assert_eq!(
                candidate_chunks(invalid),
                vec![(i32::MAX, i32::MAX)],
                "invalid {invalid:?}"
            );
        }
        // sections_to_village is owned/tested in custom_spawner.
        // Distinct beds only, 48 boundary inclusive.
        assert_eq!(
            occupied_beds(&[[48, 64, 0], [48, 64, 0], [49, 64, 0]], [0, 64, 0]),
            1
        );
        // Vertical boundary counts; extreme beds must not
        // overflow the squared-distance test.
        assert_eq!(occupied_beds(&[[0, 112, 0], [0, 113, 0]], [0, 64, 0]), 1);
        assert_eq!(
            occupied_beds(&[[i32::MIN, i32::MAX, i32::MIN]], [0, 64, 0]),
            0
        );
        assert_eq!(cats_near_count(&[[0.5, 64.0, 0.5], [0.5, 200.0, 0.5]], [0, 64, 0], 48.0), 1);
        // Bounds intersection, not feet-point containment: a
        // cat just outside the inflated cube whose bounds
        // cross into it counts on every axis (x/z by the 0.3
        // half-width, below by the 0.7 height), while bounds
        // merely touching the box (strict intersection) and a
        // cat whose feet sit exactly on the box top do not.
        assert_eq!(
            cats_near_count(
                &[
                    [17.2, 0.0, 0.0],
                    [-16.2, 0.0, 0.0],
                    [0.0, 0.0, 17.2],
                    [0.0, -8.6, 0.0],
                    [17.3, 0.0, 0.0],
                    [-16.3, 0.0, 0.0],
                    [0.0, -8.7, 0.0],
                    [0.0, 9.0, 0.0],
                    [0.0, 8.99, 0.0],
                ],
                [0, 0, 0],
                16.0
            ),
            5
        );
        // Bedrock quota: 1 per 4 beds, max 5.
        assert!(!bedrock_village_takes_cat(3, 0));
        assert!(bedrock_village_takes_cat(4, 0));
        assert!(!bedrock_village_takes_cat(4, 1));
        assert!(bedrock_village_takes_cat(100, 4));
        assert!(!bedrock_village_takes_cat(100, 5));
        assert!(hut_takes_cat_count(0));
        assert!(!hut_takes_cat_count(1));
        // Hut box: interior level above the floor, footprint
        // ox +- 4 / oz +- 5 inclusive, roof band capped.
        let hut = [100, 66, -50];
        assert!(hut_contains(hut, [100, 67, -50]));
        assert!(hut_contains(hut, [104, 72, -45]));
        assert!(hut_contains(hut, [96, 67, -55]));
        assert!(!hut_contains(hut, [105, 67, -50]));
        assert!(!hut_contains(hut, [100, 67, -44]));
        // On/below the floor (under the stilts) and above the
        // roof band are outside, however close in x/z.
        assert!(!hut_contains(hut, [100, 66, -50]));
        assert!(!hut_contains(hut, [100, 63, -50]));
        assert!(!hut_contains(hut, [100, 73, -50]));
        // Extreme pairs must not overflow into the box.
        assert!(!hut_contains([i32::MIN, 66, i32::MAX], [i32::MAX, 67, i32::MIN]));
        assert_eq!(spawn_decision(2, true, false, false), Some(false));
        // Village branch first: a village column whose
        // village takes the cat spawns non-persistent
        // even inside a hut structure.
        assert_eq!(spawn_decision(2, true, true, true), Some(false));
        // Hut fallback: a hut candidate in a village
        // column whose village does not take it (quota
        // full / beds short) still spawns the persistent
        // hut cat, as in Horizon's attempt order; the
        // former section-only branch returned None here.
        assert_eq!(spawn_decision(2, false, true, true), Some(true));
        assert_eq!(spawn_decision(0, false, true, true), Some(true));
        // ...but the fallback still needs the hut fact
        // and the hut rule.
        assert_eq!(spawn_decision(2, false, false, true), None);
        assert_eq!(spawn_decision(2, false, true, false), None);
        assert_eq!(spawn_decision(7, false, true, true), Some(true));
        assert_eq!(spawn_decision(7, false, false, true), None);
        // Invalid distance (negative or past the cap of 7)
        // spawns on neither branch.
        assert_eq!(spawn_decision(-1, true, true, true), None);
        assert_eq!(spawn_decision(8, true, true, true), None);
        // An invalid counting radius is an unknown count that
        // blocks both quotas, never zero cats. Only the
        // vanilla radii 16/48 are valid: a finite stray
        // radius smaller than the intended one (1.6 for 16,
        // 24 for 48) undercounted cats inside the real box
        // and passed the quota it should have blocked.
        for bad_radius in [f64::NAN, f64::INFINITY, -16.0, 0.0, 1.6, 24.0, 480.0] {
            let n = cats_near_count(&[[0.5, 64.0, 0.5]], [0, 64, 0], bad_radius);
            assert_eq!(n, usize::MAX);
            assert!(!bedrock_village_takes_cat(100, n));
            assert!(!hut_takes_cat_count(n));
        }
        // A cat with a NaN axis has unknown bounds and
        // counts as one near cat on either radius: the
        // hut rule blocks, the village quota is charged
        // exactly once (a 4-bed village, quota 1, is full;
        // a 100-bed village, quota 5, is not).
        for bad_pos in [
            [f64::NAN, 64.0, 0.5],
            [0.5, f64::NAN, 0.5],
            [0.5, 64.0, f64::NAN],
        ] {
            assert_eq!(cats_near_count(&[bad_pos], [0, 64, 0], 16.0), 1);
            assert_eq!(cats_near_count(&[bad_pos], [0, 64, 0], 48.0), 1);
            assert!(!hut_takes_cat_count(cats_near_count(
                &[bad_pos],
                [0, 64, 0],
                16.0
            )));
            assert!(!bedrock_village_takes_cat(
                4,
                cats_near_count(&[bad_pos], [0, 64, 0], 48.0)
            ));
            assert!(bedrock_village_takes_cat(
                100,
                cats_near_count(&[bad_pos], [0, 64, 0], 48.0)
            ));
        }
        // But a known-far axis that already proves that
        // same corrupt cat outside the box excludes it: unknown
        // on one axis cannot pull it in from a known-far
        // axis, so one corrupt row cannot block the hut
        // rule from anywhere in the world. The touching
        // edge is outside too (strict intersection), while
        // a finite axis just inside still counts as unknown.
        for far_pos in [
            [f64::NAN, 64.0, 100_000.0],
            [100_000.0, f64::NAN, 0.5],
            [0.5, 100_000.0, f64::NAN],
            [f64::NAN, 64.0, 17.3],
            // ±inf is known-far, not unknown: bounds at
            // infinity never intersect the finite box, so
            // an inf axis excludes the cat even when every
            // other axis sits inside the box.
            [f64::INFINITY, 64.0, 0.5],
            [0.5, f64::NEG_INFINITY, 0.5],
            [0.5, 64.0, f64::INFINITY],
            [f64::NAN, 64.0, f64::INFINITY],
        ] {
            assert_eq!(cats_near_count(&[far_pos], [0, 64, 0], 16.0), 0);
            assert!(hut_takes_cat_count(cats_near_count(
                &[far_pos],
                [0, 64, 0],
                16.0
            )));
        }
        assert_eq!(
            cats_near_count(&[[f64::NAN, 64.0, 17.2]], [0, 64, 0], 16.0),
            1
        );
        // The undercount itself: a cat 10 blocks away is
        // inside the hut radius (count 1, hut blocked) but
        // outside a stray 1.6 radius, which must read as
        // the blocking unknown, not as zero cats.
        assert_eq!(cats_near_count(&[[10.5, 64.0, 0.5]], [0, 64, 0], 16.0), 1);
        let stray = cats_near_count(&[[10.5, 64.0, 0.5]], [0, 64, 0], 1.6);
        assert_eq!(stray, usize::MAX);
        assert!(!hut_takes_cat_count(stray));
        assert!(is_kitten_roll(0.0));
        assert!(is_kitten_roll(0.24));
        assert!(!is_kitten_roll(0.25));
        assert!(!is_kitten_roll(-0.5));
        assert!(!is_kitten_roll(f64::NAN));
        assert!(is_black_roll(true, true));
        assert!(!is_black_roll(false, true));
        // Phase 0 is full; every other index is not.
        assert!(is_full_moon_phase(0));
        for phase in 1..=8 {
            assert!(!is_full_moon_phase(phase));
        }
        // Black only on a full-moon roll hit; the normal table
        // is 0..=9 and a stray draw clamps, never reaching 10.
        assert_eq!(spawn_variant(true, true, 3), BLACK_VARIANT);
        assert_eq!(spawn_variant(true, false, 3), 3);
        assert_eq!(spawn_variant(false, true, 9), 9);
        assert_eq!(spawn_variant(false, false, 10), 9);
        assert_eq!(spawn_variant(false, false, -1), 0);
        // Persistence is not an input: a hut-branch cat
        // routes through this same table (Bedrock), so
        // without a full-moon hit it is never forced black.
        assert_eq!(spawn_variant(false, false, 3), 3);
        // The corrupt-position sentinel is rejected by the
        // fact core itself, not only by the loaded-chunk
        // gate (a corrupt asserted loaded list naming the
        // sentinel chunk can pass that gate): no beds count
        // there, the cat count is the blocking unknown on
        // both radii, and no hut contains it -- so neither
        // branch of `spawn_decision` can fire at it.
        let sentinel = [i32::MAX; 3];
        assert_eq!(
            occupied_beds(
                &[[i32::MAX - 1, i32::MAX, i32::MAX]; 20],
                sentinel
            ),
            0
        );
        for radius in [16.0, 48.0] {
            let n = cats_near_count(&[], sentinel, radius);
            assert_eq!(n, usize::MAX);
            assert!(!hut_takes_cat_count(n));
            assert!(!bedrock_village_takes_cat(100, n));
        }
        assert!(!hut_contains(
            [i32::MAX, i32::MAX - 1, i32::MAX],
            sentinel
        ));
        assert!(!hut_contains(sentinel, [i32::MAX, i32::MAX - 1, i32::MAX]));
        // A single axis on the coordinate edge is the same
        // invalid position, not only the all-MAX sentinel:
        // `candidate_pos` can land there without overflowing
        // (edge-minus-8 player plus an 8 offset, or a player
        // y of MAX/MIN carried through); `candidate_chunks`
        // refuses it at the gate (sentinel chunk, above),
        // and the fact core refuses it here regardless.
        // Beds at the position itself count for nothing, the
        // cat count is the blocking unknown, and no hut
        // contains it -- previously all three fact functions
        // accepted these and a decision could fire there.
        for edge in [
            [i32::MAX, 64, 0],
            [0, i32::MAX, 0],
            [0, 64, i32::MIN],
            [i32::MIN, 64, 0],
            [0, i32::MIN, 0],
        ] {
            assert_eq!(occupied_beds(&[edge], edge), 0);
            let n = cats_near_count(&[], edge, 16.0);
            assert_eq!(n, usize::MAX);
            assert!(!hut_takes_cat_count(n));
            assert!(!bedrock_village_takes_cat(100, n));
            assert!(!hut_contains(
                [edge[0], edge[1].saturating_sub(1), edge[2]],
                edge
            ));
        }
        // One block inside the edge is still a real position
        // for the fact core (only the edge itself is invalid).
        assert_eq!(
            occupied_beds(&[[i32::MAX - 1, 64, 0]], [i32::MAX - 1, 64, 0]),
            1
        );
        assert_eq!(cats_near_count(&[], [i32::MAX - 1, 64, 0], 16.0), 0);
        // Beds ON the edge do not count either, however
        // close to a one-inside candidate: corrupt edge
        // claims must not fill the village quota. The
        // candidate's own one-inside bed still counts.
        assert_eq!(
            occupied_beds(
                &[[i32::MAX, i32::MAX - 1, 0], [i32::MAX - 1, i32::MAX, 0]],
                [i32::MAX - 1, i32::MAX - 1, 0]
            ),
            0
        );
        assert_eq!(
            occupied_beds(
                &[[i32::MAX - 1, i32::MAX - 1, 0]],
                [i32::MAX - 1, i32::MAX - 1, 0]
            ),
            1
        );
    }

    #[test]
    fn hoisted_count_bounds_and_chunk_capacity_are_exact() {
        // A large mixed slice through the hoisted-bound
        // counting: far, touching-edge (strict, excluded),
        // +/-inf (known-far) and NaN-with-far-axis cats
        // must not count; near, bounds-crossing and
        // NaN-unknown cats must, on both vanilla radii.
        let mut cats: Vec<[f64; 3]> = (0..1000)
            .map(|i| [1000.0 + i as f64, 64.0, 1000.0])
            .collect();
        cats.extend([
            [0.5, 64.0, 0.5],               // near: counts both
            [17.2, 64.0, 0.5],              // bounds cross hut box
            [17.3, 64.0, 0.5],              // touching hut edge: no
            [f64::NAN, 64.0, 0.5],          // unknown: counts both
            [f64::NAN, 64.0, 100_000.0],    // known-far axis: no
            [f64::INFINITY, 64.0, 0.5],     // known-far: no
            [0.5, 64.0 - 8.7, 0.5],         // touching below: no
            [0.5, 64.0 - 8.6, 0.5],         // bounds cross below
        ]);
        assert_eq!(cats_near_count(&cats, [0, 64, 0], 16.0), 4);
        // At radius 48 the 17.2/17.3 cats are inside too.
        assert_eq!(cats_near_count(&cats, [0, 64, 0], 48.0), 5);
        // Occupied-bed deltas: sphere boundary still exact.
        assert_eq!(
            occupied_beds(&[[48, 64, 0], [0, 64, -48], [34, 64, 34]], [0, 64, 0]),
            2
        );
        // One exact allocation per span shape: capacity is
        // the axis-count product (pos 6 straddles both chunk
        // borders per axis), never the 3x3 maximum for a
        // narrower span, and never regrown by the pushes.
        let wide = candidate_chunks([6, 64, 6]);
        assert_eq!(wide.len(), 9);
        assert_eq!(wide.capacity(), 9);
        let mixed = candidate_chunks([6, 64, 0]);
        assert_eq!(mixed.len(), 6);
        assert_eq!(mixed.capacity(), 6);
        let common = candidate_chunks([0, 64, 0]);
        assert_eq!(common.len(), 4);
        assert_eq!(common.capacity(), 4);
    }

    #[test]
    fn cats_near_not_provably_outside_matches_former_nan_formula() {
        // The per-axis test is `!(<= lo || >= hi)` (no
        // `is_nan` charged to far cats); it must agree
        // with the former `(inside || is_nan)` formula on
        // every axis-value combination, on both radii:
        // NaN (unknown, counts unless another axis proves
        // the cat out), +-inf (known-far), exactly
        // touching either bound (strict, out), just
        // inside, and far finite.
        for radius in [16.0, 48.0] {
            // Bounds derived with production's exact
            // expressions, so the touching values below
            // sit on the real bounds, not a 1-ulp-off
            // decimal literal of them.
            let x_lo = 0.0 - radius - CAT_HALF_WIDTH;
            let x_hi = 0.0 + 1.0 + radius + CAT_HALF_WIDTH;
            let y_lo = 64.0 - 8.0 - CAT_HEIGHT;
            let y_hi = 64.0 + 9.0;
            let vals = [
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                x_lo,
                x_lo + 0.01,
                0.5,
                x_hi - 0.01,
                x_hi,
                y_lo,
                y_lo + 0.01,
                64.0,
                y_hi - 0.01,
                y_hi,
                100_000.0,
                -100_000.0,
            ];
            let reference = |p: [f64; 3]| {
                usize::from(
                    ((p[0] > x_lo && p[0] < x_hi) || p[0].is_nan())
                        && ((p[1] > y_lo && p[1] < y_hi) || p[1].is_nan())
                        && ((p[2] > x_lo && p[2] < x_hi) || p[2].is_nan()),
                )
            };
            for x in vals {
                for y in vals {
                    for z in vals {
                        let p = [x, y, z];
                        assert_eq!(
                            cats_near_count(&[p], [0, 64, 0], radius),
                            reference(p),
                            "radius {radius} p {p:?}"
                        );
                    }
                }
            }
            // A far-cat flood still counts zero (the shape
            // the rewrite speeds up), and one unknown cat
            // among them counts exactly once.
            let mut cats: Vec<[f64; 3]> = (0..1000)
                .map(|i| [1000.0 + i as f64, 64.0, 1000.0])
                .collect();
            assert_eq!(cats_near_count(&cats, [0, 64, 0], radius), 0);
            cats.push([f64::NAN, 64.0, 0.5]);
            assert_eq!(cats_near_count(&cats, [0, 64, 0], radius), 1);
        }
    }

    #[test]
    fn occupied_beds_window_prefilter_is_exact() {
        // The i32 axis-window prefilter must count exactly
        // the beds the widened squared test counted: sphere
        // boundary in, just outside the window out, window
        // corner (in the window, outside the sphere) out,
        // duplicates once, far and edge beds never.
        let mut beds: Vec<[i32; 3]> = (0..1000)
            .map(|i| [1000 + i, 64, 1000])
            .collect();
        beds.extend([
            [48, 64, 0],        // sphere boundary: counts
            [48, 64, 0],        // duplicate claim: once
            [49, 64, 0],        // outside the window
            [48, 112, 0],       // window corner, dist > 48
            [0, 112, 0],        // vertical boundary: counts
            [0, 64, -48],       // counts
            [i32::MAX, 64, 0],  // far edge bed
            [0, i32::MIN, 0],   // far edge bed
        ]);
        assert_eq!(occupied_beds(&beds, [0, 64, 0]), 3);
        // One block inside the coordinate edge the
        // saturating window still admits the boundary bed
        // 48 away and the candidate's own bed, while the
        // edge bed inside the window stays rejected (the
        // edge scan runs after the window, not never).
        assert_eq!(
            occupied_beds(
                &[
                    [i32::MAX, 64, 0],
                    [i32::MAX - 1, 64, 0],
                    [i32::MAX - 49, 64, 0],
                    [i32::MAX - 50, 64, 0],
                ],
                [i32::MAX - 1, 64, 0]
            ),
            2
        );
        assert_eq!(
            occupied_beds(
                &[
                    [i32::MIN, 64, 0],
                    [i32::MIN + 1, 64, 0],
                    [i32::MIN + 49, 64, 0],
                    [i32::MIN + 50, 64, 0],
                ],
                [i32::MIN + 1, 64, 0]
            ),
            2
        );
    }

    #[test]
    fn occupied_beds_unsigned_window_difference_matches_reference_count() {
        // The axis-window test is one unsigned difference
        // against the low bound (`wrapping_sub(lo) as u32
        // > hi - lo`), not a two-compare range `contains`:
        // it must count exactly the distinct non-edge
        // beds inside the 48-sphere when each axis crosses
        // lo-1/lo/hi/hi+1 and both coordinate extremes,
        // at ordinary windows (width 96) and at near-edge
        // windows narrowed by the saturating bounds
        // (width 49..=95), where a below-`lo` bed wraps
        // to a huge unsigned difference -- or, at the
        // tightest alias, to one just past the width.
        let reference = |beds: &[[i32; 3]], pos: [i32; 3]| {
            if invalid_pos(pos) {
                return 0;
            }
            let mut seen = std::collections::HashSet::new();
            for b in beds.iter().copied() {
                if invalid_pos(b) {
                    continue;
                }
                let d = |i: usize| i64::from(b[i]) - i64::from(pos[i]);
                if d(0) * d(0) + d(1) * d(1) + d(2) * d(2) <= 48 * 48 {
                    seen.insert(b);
                }
            }
            seen.len()
        };
        for pos in [
            [0, 64, 0],
            [1000, -64, -1000],
            [i32::MAX - 1, 64, 0],
            [i32::MAX - 47, 64, 0],
            [i32::MAX - 48, 64, 0],
            [i32::MIN + 1, 64, 0],
            [i32::MIN + 47, 64, 0],
            [0, i32::MAX - 1, 0],
            [0, 64, i32::MIN + 1],
            [i32::MAX - 1, i32::MIN + 1, i32::MAX - 49],
        ] {
            let lo = [
                pos[0].saturating_sub(48),
                pos[1].saturating_sub(48),
                pos[2].saturating_sub(48),
            ];
            let hi = [
                pos[0].saturating_add(48),
                pos[1].saturating_add(48),
                pos[2].saturating_add(48),
            ];
            let mut beds: Vec<[i32; 3]> = Vec::new();
            for axis in 0..3 {
                for v in [
                    i32::MIN,
                    i32::MIN + 1,
                    lo[axis].saturating_sub(1),
                    lo[axis],
                    pos[axis],
                    hi[axis].saturating_sub(1),
                    hi[axis],
                    hi[axis].saturating_add(1),
                    i32::MAX - 1,
                    i32::MAX,
                ] {
                    let mut b = pos;
                    b[axis] = v;
                    beds.push(b);
                    beds.push(b); // repeat claim: still once
                }
            }
            assert_eq!(
                occupied_beds(&beds, pos),
                reference(&beds, pos),
                "pos {pos:?}"
            );
        }
        // Spelled out: just outside the window on every
        // axis never counts; the sphere-boundary bed on
        // every axis counts once each.
        assert_eq!(
            occupied_beds(
                &[
                    [-49, 64, 0],
                    [49, 64, 0],
                    [0, 15, 0],
                    [0, 113, 0],
                    [0, 64, -49],
                    [0, 64, 49],
                ],
                [0, 64, 0]
            ),
            0
        );
        assert_eq!(
            occupied_beds(
                &[
                    [-48, 64, 0],
                    [48, 64, 0],
                    [0, 16, 0],
                    [0, 112, 0],
                    [0, 64, -48],
                    [0, 64, 48],
                ],
                [0, 64, 0]
            ),
            6
        );
        // The tightest wrap alias: one block inside the
        // edge the window width narrows to 49 and an
        // opposite-edge bed's wrapped difference is 50,
        // one past the width -- it must not alias into
        // the window on any axis, next to a counted bed.
        for (pos, alias, own) in [
            (
                [i32::MAX - 1, 64, 0],
                [i32::MIN, 64, 0],
                [i32::MAX - 1, 64, 0],
            ),
            (
                [0, i32::MAX - 1, 0],
                [0, i32::MIN, 0],
                [0, i32::MAX - 1, 0],
            ),
            (
                [0, 64, i32::MAX - 1],
                [0, 64, i32::MIN],
                [0, 64, i32::MAX - 1],
            ),
            (
                [i32::MIN + 1, 64, 0],
                [i32::MAX, 64, 0],
                [i32::MIN + 1, 64, 0],
            ),
        ] {
            assert_eq!(occupied_beds(&[alias], pos), 0, "pos {pos:?}");
            assert_eq!(
                occupied_beds(&[alias, own, alias], pos),
                1,
                "pos {pos:?}"
            );
        }
    }

    #[test]
    fn occupied_beds_stack_dedup_spill_transitions_are_exact() {
        // Stack dedup (<= 32 distinct, any claim count)
        // and the spill past 32 distinct must count
        // exactly the distinct in-range beds the former
        // collect/sort/dedup counted.
        let pos = [0, 64, 0];
        // Exactly stack-full: 32 distinct, then every one
        // claimed again (64 claims, still on the stack).
        let mut beds: Vec<[i32; 3]> = (0..32).map(|x| [x, 64, 0]).collect();
        beds.extend((0..32).map(|x| [x, 64, 0]));
        assert_eq!(occupied_beds(&beds, pos), 32);
        // The 33rd distinct bed spills; duplicates of
        // stack beds and of the spilled bed after the
        // spill still count once.
        beds.push([32, 64, 0]);
        beds.extend([[0, 64, 0], [32, 64, 0], [32, 64, 0]]);
        assert_eq!(occupied_beds(&beds, pos), 33);
        // Duplicate flood with few distinct beds: 5 beds
        // claimed 1000 times each stay on the stack (the
        // former 128-claim spill heap-collected and
        // sorted all 5000 claims); distinct beds arriving
        // after the flood still count, duplicates and
        // out-of-range beds still do not.
        let mut flood: Vec<[i32; 3]> = Vec::new();
        for _ in 0..1000 {
            flood.extend((0..5).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&flood, pos), 5);
        flood.extend([[10, 64, 0], [10, 64, 0], [48, 64, 0], [49, 64, 0]]);
        assert_eq!(occupied_beds(&flood, pos), 7);
        // Flood at exactly stack capacity, then the 33rd
        // distinct bed: the spill seed is still the 32
        // stack beds, and a post-spill flood of stack
        // beds plus the spilled bed counts once each.
        let mut full: Vec<[i32; 3]> = Vec::new();
        for _ in 0..200 {
            full.extend((0..32).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&full, pos), 32);
        full.push([32, 64, 0]);
        for _ in 0..200 {
            full.extend((0..33).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&full, pos), 33);
        // Duplicate flood of SPILLED beds (33rd+ distinct):
        // repeats must be set hits, not re-collected claims
        // (the former collect/sort spill grew by every
        // repeat of a spilled bed, unbounded), and a new
        // distinct bed after the flood still counts once.
        let mut spill_flood: Vec<[i32; 3]> =
            (0..40).map(|x| [x, 64, 0]).collect();
        for _ in 0..1000 {
            spill_flood.extend((32..40).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&spill_flood, pos), 40);
        spill_flood.extend([[40, 64, 0], [40, 64, 0], [49, 64, 0]]);
        assert_eq!(occupied_beds(&spill_flood, pos), 41);
        // No in-range beds at all: zero, not a spill.
        assert_eq!(occupied_beds(&[[1000, 64, 1000]], pos), 0);
        assert_eq!(occupied_beds(&[], pos), 0);
    }

    #[test]
    fn occupied_beds_known_check_before_squared_is_exact() {
        // The already-counted check now runs before the
        // squared-distance test: repeat claims of counted
        // beds (stack or spilled) short-circuit, while
        // in-window out-of-sphere, edge and far beds --
        // repeated or not, in any order -- still never
        // count, and a distinct in-sphere bed arriving
        // after any of those repeats still counts once.
        let pos = [0, 64, 0];
        // Pre-spill: duplicates interleaved with repeated
        // corner/edge/far claims.
        let mut beds: Vec<[i32; 3]> = Vec::new();
        for _ in 0..100 {
            beds.extend([
                [48, 64, 0],       // sphere boundary: counts
                [48, 112, 0],      // window corner: never
                [i32::MAX, 64, 0], // far edge bed: never
                [0, 64, 0],        // counts
                [49, 64, 0],       // outside window: never
            ]);
        }
        assert_eq!(occupied_beds(&beds, pos), 2);
        // Distinct boundary bed after the repeats.
        beds.push([0, 112, 0]);
        assert_eq!(occupied_beds(&beds, pos), 3);
        // Post-spill: 40 distinct beds, then repeats of
        // stack beds, spilled beds and a corner bed
        // interleaved; the count is still the distinct
        // 40, and reversing the claim order (corner
        // repeats first, spill reached from the other
        // end) changes nothing.
        let mut spill: Vec<[i32; 3]> = (0..40).map(|x| [x, 64, 0]).collect();
        for _ in 0..100 {
            spill.extend([[0, 64, 0], [39, 64, 0], [48, 112, 0], [32, 64, 0]]);
        }
        assert_eq!(occupied_beds(&spill, pos), 40);
        spill.reverse();
        assert_eq!(occupied_beds(&spill, pos), 40);
        spill.push([40, 64, 0]);
        assert_eq!(occupied_beds(&spill, pos), 41);
        // One block inside the edge: repeated edge-bed
        // claims inside the window still never count,
        // however often they repeat next to a counted bed.
        let edge_pos = [i32::MAX - 1, 64, 0];
        let mut edge: Vec<[i32; 3]> = Vec::new();
        for _ in 0..100 {
            edge.extend([[i32::MAX, 64, 0], [i32::MAX - 1, 64, 0]]);
        }
        assert_eq!(occupied_beds(&edge, edge_pos), 1);
    }

    #[test]
    fn occupied_beds_edge_scan_gate_threshold_is_exact() {
        // The per-bed edge scan is gated on `pos` being
        // within 48 of the edge: at exactly `MAX - 48`
        // (resp. `MIN + 48`) the saturating window bound
        // reaches the edge, so an edge bed 48 away is
        // inside the window and must still be rejected
        // by the scan, on every axis; one block further
        // in, the window alone excludes it and the
        // boundary bed one inside the edge counts.
        for (pos, edge_bed, inside_bed) in [
            (
                [i32::MAX - 48, 64, 0],
                [i32::MAX, 64, 0],
                [i32::MAX - 1, 64, 0],
            ),
            (
                [0, i32::MAX - 48, 0],
                [0, i32::MAX, 0],
                [0, i32::MAX - 1, 0],
            ),
            (
                [0, 64, i32::MAX - 48],
                [0, 64, i32::MAX],
                [0, 64, i32::MAX - 1],
            ),
            (
                [i32::MIN + 48, 64, 0],
                [i32::MIN, 64, 0],
                [i32::MIN + 1, 64, 0],
            ),
            (
                [0, i32::MIN + 48, 0],
                [0, i32::MIN, 0],
                [0, i32::MIN + 1, 0],
            ),
            (
                [0, 64, i32::MIN + 48],
                [0, 64, i32::MIN],
                [0, 64, i32::MIN + 1],
            ),
        ] {
            assert_eq!(occupied_beds(&[edge_bed], pos), 0, "pos {pos:?}");
            assert_eq!(
                occupied_beds(&[edge_bed, inside_bed, inside_bed], pos),
                1,
                "pos {pos:?}"
            );
        }
        // One block further in (`MAX - 49` / `MIN + 49`)
        // the gate is closed: the edge bed is outside
        // the window and the one-inside bed, now exactly
        // 48 away, still counts.
        assert_eq!(
            occupied_beds(
                &[[i32::MAX, 64, 0], [i32::MAX - 1, 64, 0]],
                [i32::MAX - 49, 64, 0]
            ),
            1
        );
        assert_eq!(
            occupied_beds(
                &[[i32::MIN, 64, 0], [i32::MIN + 1, 64, 0]],
                [i32::MIN + 49, 64, 0]
            ),
            1
        );
        // Repeated edge claims at the threshold still
        // never count next to a counted bed (gate open),
        // and an ordinary far-from-edge attempt counts
        // exactly as before (gate closed).
        let mut beds: Vec<[i32; 3]> = Vec::new();
        for _ in 0..100 {
            beds.extend([[i32::MAX, 64, 0], [i32::MAX - 48, 64, 0]]);
        }
        assert_eq!(occupied_beds(&beds, [i32::MAX - 48, 64, 0]), 1);
        assert_eq!(
            occupied_beds(&[[48, 64, 0], [48, 112, 0], [0, 64, 0]], [0, 64, 0]),
            2
        );
    }

    #[test]
    fn occupied_beds_sorted_stack_dedup_matches_reference_count() {
        // The dedup stack stays sorted and answers the
        // already-counted check by binary search: the
        // count must match a plain reference count
        // (distinct non-edge beds inside the 48-sphere)
        // whatever order distinct beds first arrive in,
        // however often counted / corner / far beds
        // repeat between arrivals, and across the spill
        // past 32 distinct beds.
        let reference = |beds: &[[i32; 3]], pos: [i32; 3]| {
            if invalid_pos(pos) {
                return 0;
            }
            let mut seen = std::collections::HashSet::new();
            for b in beds.iter().copied() {
                if invalid_pos(b) {
                    continue;
                }
                let d = |i: usize| i64::from(b[i]) - i64::from(pos[i]);
                if d(0) * d(0) + d(1) * d(1) + d(2) * d(2) <= 48 * 48 {
                    seen.insert(b);
                }
            }
            seen.len()
        };
        let pos = [0, 64, 0];
        // 40 distinct in-sphere beds (past the spill),
        // arriving forward, reversed and rotated, with
        // repeats of counted, corner and far beds
        // interleaved after every arrival.
        let distinct: Vec<[i32; 3]> = (0..40).map(|x| [x - 20, 64, (x % 7) - 3]).collect();
        for shift in [0usize, 1, 17, 32, 39] {
            let mut beds: Vec<[i32; 3]> = Vec::new();
            for i in 0..40 {
                beds.push(distinct[(i + shift) % 40]);
                beds.extend([
                    distinct[(i + shift) % 40], // repeat of counted
                    [48, 112, 0],               // window corner: never
                    [1000, 64, 1000],           // far: never
                    distinct[0],                // repeat, maybe unarrived
                ]);
            }
            beds.reverse();
            assert_eq!(
                occupied_beds(&beds, pos),
                reference(&beds, pos),
                "shift {shift}"
            );
            assert_eq!(occupied_beds(&beds, pos), 40, "shift {shift}");
        }
        // Exactly stack-full in reverse arrival order
        // (every insertion shifts the whole stack), then
        // a repeat flood: still 32, no spill miscount.
        let mut beds: Vec<[i32; 3]> = (0..32).rev().map(|x| [x, 64, 0]).collect();
        for _ in 0..100 {
            beds.extend((0..32).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&beds, pos), 32);
        // Deterministic pseudo-random claims (duplicates,
        // corner/far/edge beds included) around ordinary
        // and one-inside-the-edge positions.
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for pos in [[0, 64, 0], [i32::MAX - 1, 64, 0], [0, 64, i32::MIN + 1]] {
            let mut beds: Vec<[i32; 3]> = Vec::new();
            for _ in 0..2000 {
                let pick = next() % 8;
                beds.push(match pick {
                    0 => [i32::MAX, 64, 0],
                    1 => [48, 112, 48],
                    2 => [1000, 64, 1000],
                    _ => [
                        pos[0].saturating_add((next() % 121) as i32 - 60),
                        64 + (next() % 121) as i32 - 60,
                        pos[2].saturating_add((next() % 121) as i32 - 60),
                    ],
                });
            }
            assert_eq!(
                occupied_beds(&beds, pos),
                reference(&beds, pos),
                "pos {pos:?}"
            );
        }
    }

    #[test]
    fn occupied_beds_fx_spill_counts_exactly_at_scale() {
        // The spill is an `FxHashMap` probed by `entry`,
        // not the std SipHash set: at several hundred
        // distinct beds
        // (well past the 32-bed stack, so every claim
        // after the spill hashes) the count must still
        // match a plain reference count, with repeats of
        // counted beds and corner/far claims interleaved
        // and in either claim order.
        let pos = [0, 64, 0];
        let mut beds: Vec<[i32; 3]> = Vec::new();
        for x in -30..=30 {
            for z in -30..=30 {
                beds.push([x, 64, z]);
                beds.push([x, 64, z]); // repeat claim
                beds.push([48, 112, 48]); // window corner: never
                beds.push([1000, 64, 1000]); // far: never
            }
        }
        let reference = {
            let mut seen = std::collections::HashSet::new();
            for b in beds.iter().copied() {
                let d = |i: usize| i64::from(b[i]) - i64::from(pos[i]);
                if d(0) * d(0) + d(1) * d(1) + d(2) * d(2) <= 48 * 48 {
                    seen.insert(b);
                }
            }
            seen.len()
        };
        // The grid alone is 61x61 distinct in-sphere
        // beds: the spill, not the stack, counted them.
        assert!(reference > 500, "reference {reference}");
        assert_eq!(occupied_beds(&beds, pos), reference);
        beds.reverse();
        assert_eq!(occupied_beds(&beds, pos), reference);
    }

    #[test]
    fn occupied_beds_spill_entry_vacant_drop_and_occupied_repeat_are_exact() {
        // Post-spill counting probes the spill map once
        // with `entry`: an occupied entry (repeat of a
        // stack-seeded or post-spill bed) counts once, a
        // vacant entry dropped by the squared test
        // (window-corner bed, repeated) inserts nothing
        // -- so the corner bed never counts and does not
        // block a later distinct bed -- and a vacant
        // entry for a new in-sphere bed arriving after
        // those repeats counts exactly once.
        let pos = [0, 64, 0];
        let mut beds: Vec<[i32; 3]> = (0..40).map(|x| [x, 64, 0]).collect();
        for _ in 0..100 {
            beds.extend([
                [0, 64, 0],    // stack-seeded repeat
                [39, 64, 0],   // post-spill repeat
                [48, 112, 0],  // corner: vacant, dropped
                [48, 64, 48],  // corner: vacant, dropped
            ]);
        }
        assert_eq!(occupied_beds(&beds, pos), 40);
        // New distinct bed after the dropped vacants.
        beds.push([40, 64, 0]);
        for _ in 0..100 {
            beds.extend([[40, 64, 0], [48, 112, 0]]);
        }
        assert_eq!(occupied_beds(&beds, pos), 41);
        // Same claims reversed (corner repeats first,
        // spill seeded from the other end): same count.
        beds.reverse();
        assert_eq!(occupied_beds(&beds, pos), 41);
    }

    #[test]
    fn occupied_beds_packed_key_matches_reference_count() {
        // The dedup key packs each in-window delta (+48)
        // into 7 bits of one `u32`: the count must match a
        // plain reference count (distinct non-edge beds
        // inside the 48-sphere) at the field boundaries
        // (-48/48 pack to 0/96, one step inside either
        // end, and either side of zero), under repeats,
        // across the spill, and one block inside the
        // coordinate edge, where the saturating window
        // shrinks the delta range the packing relies on.
        let reference = |beds: &[[i32; 3]], pos: [i32; 3]| {
            if invalid_pos(pos) {
                return 0;
            }
            let mut seen = std::collections::HashSet::new();
            for b in beds.iter().copied() {
                if invalid_pos(b) {
                    continue;
                }
                let d = |i: usize| i64::from(b[i]) - i64::from(pos[i]);
                if d(0) * d(0) + d(1) * d(1) + d(2) * d(2) <= 48 * 48 {
                    seen.insert(b);
                }
            }
            seen.len()
        };
        // Every field-boundary delta combination, each
        // claimed twice, then the whole list reversed and
        // claimed again: distinct in-sphere beds past the
        // 32-bed stack, so the packed spill set counted
        // them, and no two boundary beds share a key.
        for pos in [[0, 64, 0], [1000, -64, -1000]] {
            let mut beds: Vec<[i32; 3]> = Vec::new();
            for dx in [-48, -47, -1, 0, 1, 47, 48] {
                for dy in [-48, -47, -1, 0, 1, 47, 48] {
                    for dz in [-48, -47, -1, 0, 1, 47, 48] {
                        beds.push([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                        beds.push([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                    }
                }
            }
            assert!(reference(&beds, pos) > 32, "pos {pos:?}");
            assert_eq!(occupied_beds(&beds, pos), reference(&beds, pos));
            beds.reverse();
            assert_eq!(occupied_beds(&beds, pos), reference(&beds, pos));
        }
        // Exactly stack-full with packed keys, reverse
        // arrival (every insertion shifts the stack), then
        // a repeat flood: still 32, no spill miscount.
        let mut beds: Vec<[i32; 3]> = (-16..16).rev().map(|x| [x, 64, 0]).collect();
        for _ in 0..100 {
            beds.extend((-16..16).map(|x| [x, 64, 0]));
        }
        assert_eq!(occupied_beds(&beds, [0, 64, 0]), 32);
        // One block inside either coordinate edge: 40
        // distinct beds running away from the edge spill
        // past the stack, repeats and the edge bed itself
        // (inside the saturating window, rejected before
        // packing) never count, and the count is exact.
        for (pos, beds) in [
            (
                [i32::MAX - 1, 64, 0],
                (0..40)
                    .map(|i| [i32::MAX - 1 - i, 64, 0])
                    .chain([[i32::MAX, 64, 0], [i32::MAX - 1, 112, 48]])
                    .collect::<Vec<_>>(),
            ),
            (
                [i32::MIN + 1, 64, 0],
                (0..40)
                    .map(|i| [i32::MIN + 1 + i, 64, 0])
                    .chain([[i32::MIN, 64, 0], [i32::MIN + 1, 112, 48]])
                    .collect::<Vec<_>>(),
            ),
        ] {
            let mut beds = beds;
            beds.extend(beds.clone());
            assert_eq!(occupied_beds(&beds, pos), 40, "pos {pos:?}");
            assert_eq!(occupied_beds(&beds, pos), reference(&beds, pos));
        }
    }

    #[test]
    fn hut_contains_deferred_edge_check_matches_former_formula() {
        // The edge scans now run only for in-box pairs;
        // the verdict must match the former
        // edge-scans-first formula on every origin/
        // candidate combination: inside, on/below the
        // floor, above the roof, far, and on or one
        // inside the coordinate edge on each axis --
        // including in-box edge pairs (origin `MAX - 2`
        // with candidate `MAX`, origin `MAX` with
        // candidate `MAX - 1`), which must still read
        // outside, not inside.
        let reference = |origin: [i32; 3], pos: [i32; 3]| {
            !invalid_pos(pos)
                && !invalid_pos(origin)
                && (i64::from(pos[0]) - i64::from(origin[0])).abs()
                    <= i64::from(HUT_HALF_X)
                && (i64::from(pos[2]) - i64::from(origin[2])).abs()
                    <= i64::from(HUT_HALF_Z)
                && (1..=6).contains(&(i64::from(pos[1]) - i64::from(origin[1])))
        };
        let origins = [
            [100, 66, -50],
            [i32::MAX, 66, 0],
            [i32::MAX - 2, 66, 0],
            [i32::MIN, 66, 0],
            [i32::MIN + 2, 66, 0],
            [0, i32::MAX, 0],
            [0, i32::MIN, 0],
            [0, 66, i32::MAX],
            [0, 66, i32::MIN],
        ];
        let positions = [
            [100, 67, -50],
            [104, 72, -45],
            [105, 67, -50],
            [100, 66, -50],
            [100, 73, -50],
            [i32::MAX, 67, 0],
            [i32::MAX - 1, 67, 0],
            [i32::MIN, 67, 0],
            [i32::MIN + 1, 67, 0],
            [0, i32::MAX, 0],
            [0, i32::MAX - 1, 0],
            [0, i32::MIN, 0],
            [0, i32::MIN + 1, 0],
            [0, 67, i32::MAX],
            [0, 67, i32::MAX - 1],
            [0, 67, i32::MIN],
            [0, 67, i32::MIN + 1],
        ];
        for origin in origins {
            for pos in positions {
                assert_eq!(
                    hut_contains(origin, pos),
                    reference(origin, pos),
                    "origin {origin:?} pos {pos:?}"
                );
            }
        }
        // The in-box edge pairs themselves, spelled out:
        // deferred is not dropped.
        assert!(!hut_contains([i32::MAX - 2, 66, 0], [i32::MAX, 67, 0]));
        assert!(!hut_contains([i32::MAX, 66, 0], [i32::MAX - 1, 67, 0]));
        assert!(!hut_contains([i32::MIN + 2, 66, 0], [i32::MIN, 67, 0]));
        assert!(hut_contains([i32::MAX - 3, 66, 0], [i32::MAX - 1, 67, 0]));
        // A far-origin flood (the shape the reorder
        // speeds up) still contains nothing.
        assert!((0..1000).all(|i| !hut_contains([1000 + i, 66, 1000], [0, 67, 0])));
    }

    #[test]
    fn axis_check_order_xzy_counts_match_reference() {
        // The window/box axis checks run x,z,y (z rejects
        // the horizontally-spread far majority before the
        // near-always-passing y test): the counts must
        // match plain reference counts for every
        // combination of in/out axis values, including
        // the y-only-out shape the reorder charges the z
        // test first and NaN-unknown cat axes.
        let pos = [0, 64, 0];
        let bed_vals = [-49, -48, 0, 48, 49];
        let mut beds: Vec<[i32; 3]> = Vec::new();
        for x in bed_vals {
            for y in bed_vals {
                for z in bed_vals {
                    beds.push([x, 64 + y, z]);
                }
            }
        }
        let bed_reference = {
            let mut seen = std::collections::HashSet::new();
            for b in beds.iter().copied() {
                let d = |i: usize| i64::from(b[i]) - i64::from(pos[i]);
                if d(0) * d(0) + d(1) * d(1) + d(2) * d(2) <= 48 * 48 {
                    seen.insert(b);
                }
            }
            seen.len()
        };
        assert_eq!(occupied_beds(&beds, pos), bed_reference);
        // Spelled out: x/z in, y out never counts; the
        // same bed at candidate y counts once.
        assert_eq!(occupied_beds(&[[0, 113, 0], [0, 64, 1000]], pos), 0);
        assert_eq!(occupied_beds(&[[0, 113, 0], [0, 64, 0]], pos), 1);

        for radius in [16.0, 48.0] {
            let x_lo = 0.0 - radius - CAT_HALF_WIDTH;
            let x_hi = 0.0 + 1.0 + radius + CAT_HALF_WIDTH;
            let y_lo = 64.0 - 8.0 - CAT_HEIGHT;
            let y_hi = 64.0 + 9.0;
            let vals = [
                f64::NAN,
                x_lo,
                0.5,
                x_hi,
                y_lo,
                64.0,
                y_hi,
                100_000.0,
            ];
            let mut cats: Vec<[f64; 3]> = Vec::new();
            for x in vals {
                for y in vals {
                    for z in vals {
                        cats.push([x, y, z]);
                    }
                }
            }
            let reference = cats
                .iter()
                .filter(|p| {
                    ((p[0] > x_lo && p[0] < x_hi) || p[0].is_nan())
                        && ((p[1] > y_lo && p[1] < y_hi) || p[1].is_nan())
                        && ((p[2] > x_lo && p[2] < x_hi) || p[2].is_nan())
                })
                .count();
            assert_eq!(
                cats_near_count(&cats, pos, radius),
                reference,
                "radius {radius}"
            );
        }
    }

    #[test]
    fn candidate_with_unloaded_chunks_is_none() {
        let mut random = LegacyRandom::new(11);
        let alive = [Vec3::new(0.5, 64.0, 0.5)];
        assert_eq!(candidate(&mut random, &alive, &ChunkMap::default()), None);
        // A corrupt (NaN) player position yields the
        // sentinel, refused even when the chunk map names
        // the sentinel chunk itself -- `candidate` refuses
        // the invalid position outright, not via the gate.
        let mut edge = ChunkMap::default();
        for key in candidate_chunks([i32::MAX; 3]) {
            edge.insert(key, Arc::new(horizon_client::chunk::Chunk::empty(key.0, key.1)));
        }
        let corrupt = [Vec3::new(f64::NAN, 64.0, 0.5)];
        assert_eq!(candidate(&mut random, &corrupt, &edge), None);
    }

    #[test]
    fn no_player_draws_nothing() {
        let mut random = LegacyRandom::new(7);
        let mut fresh = LegacyRandom::new(7);
        assert_eq!(candidate(&mut random, &[], &ChunkMap::default()), None);
        // The whole stream is untouched, not just `next_int`:
        // bounded and float draws (the `RandomSource` methods
        // `candidate` itself uses) still match a fresh source.
        assert_eq!(random.next_int_bound(24), fresh.next_int_bound(24));
        assert_eq!(random.next_float(), fresh.next_float());
        assert_eq!(random.next_int(), fresh.next_int());
    }
}
