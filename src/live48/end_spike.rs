//! Lane 48 `end_spike`: Bedrock wrapper over vendored Horizon
//! `horizon_world::worldgen::end_spike`
//! (`crates/horizon-world/src/worldgen/end_spike.rs`, 538 lines) —
//! the ten obsidian pillars (End spikes) around the main End
//! island, their iron-bar cages and their end crystals.
//!
//! Pass 15 (v5 EDIT, re-grep 2026-12-17): production
//! callers verified in live tree — `dimensions.rs:6342`
//! stamps `cells_for_seed(seed, 0)` via `spike_cell_allowed`
//! + `dim_put`; `server.rs:32749`/`32763` consume
//! `crystals_for_seed(self.world.seed)` (removal match +
//! spawn/tag) and `server.rs:32838` regenerates via
//! `cells_for_seed(self.world.seed, 0)`. Output effect is
//! real (End island overlay cells, pillar regeneration
//! broadcast, crystal spawn/removal). No local duplicate:
//! `END_PILLARS` survives only in comments; the sole
//! layout/stamp owner is vendored `horizon_world` — this
//! file is now a thin delegating wrapper over its
//! `bedrock_*` entry points (vendored lines 95-264), not
//! an in-file mirror as older passes below describe.
//! `crystal` / `cells` / `spikes_for_seed` have no
//! production caller (tests only), so they are now
//! `cfg(all(test, feature = "g3-tests"))` like the
//! configured branch, and the unused-externally
//! `EndSpike` re-export is demoted to `pub(crate)`;
//! `Cell` / `Crystal` stay `pub` as return types of the
//! two production entry points. Configured branch still
//! has no datapack sink (integrator-owned, unchanged).
//! No cargo in this lane (snapshot check runs in
//! parallel), no BDS diff, no phone test; wired is not
//! verified and no PASS is claimed here.
//!
//! Wired (pass 3 re-grep, 2026-12-16): `src/live48/mod.rs`
//! declares this module, `src/lib.rs` mounts `live48`, and
//! production callers consume it — `dimensions::
//! build_end_main_island_for_fight` stamps
//! `cells_for_seed(seed, 0)` through `dim_put`, and
//! `server::spawn_end_pillar_crystals` /
//! `server::regenerate_end_pillars` consume
//! `crystals_for_seed(self.world.seed)` /
//! `cells_for_seed(self.world.seed, 0)` (the latter via
//! `stamp_end_cells`). The fixed `END_PILLARS` table is deleted
//! (grep over `src/` hits only comments). Wired is not verified:
//! no BDS diff and no EXBY phone test of these pillars yet, so
//! nothing here claims vanilla/BDS-exact End generation.
//!
//! Pass 4 (caller hardening, re-grep 2026-12-16): the two
//! stamp callers filter differently — `dimensions` drops cells
//! outside `spike_cell_allowed` (y 0..=127, five-name allowlist)
//! and `dim_put` bounds, while `server::stamp_end_cells` stamps
//! every cell it is handed and `spawn_end_pillar_crystals`
//! matches existing crystals by `floor(position) == cell`. So
//! this wrapper now guarantees the contract both rely on: real
//! seed stamps stay inside the dimensions filter (nothing is
//! silently dropped on fresh generation yet stamped on
//! regeneration), positions are unique across all ten spikes
//! (no broadcast flash), crystal `floor(position) == cell`,
//! and a fabricated `EndSpike` (pub fields) outside the
//! plausible domain stamps nothing instead of hanging the
//! server tick thread or broadcasting insane coordinates
//! (see `cells`). Tests pin each clause; still no cargo run
//! in this lane, no BDS diff, no phone test.
//!
//! Pass 6 (caller hardening, re-grep 2026-12-16): callers
//! unchanged (`dimensions` filter + `dim_put` bounds
//! (-130,-130)..(140,130), `server::stamp_end_cells`
//! change-only broadcast, `spawn_end_pillar_crystals`
//! floor-match + `spawn_mob(crystal.position)`). Two gaps
//! closed: `crystal` now clamps a fabricated spike into
//! the same plausible domain as `cells` instead of
//! handing `spawn_mob` a position near i32::MAX (real
//! spikes unaffected; a clamped crystal is not spawn
//! authorisation — production spawns only
//! [`crystals_for_seed`]), and a sweep test proves the ten
//! stamp bounding boxes pairwise disjoint for every seed
//! in -64..64 (centres are seed-independent, only the size
//! shuffle varies), so cross-spike position uniqueness is
//! proven, not sampled. Still no cargo, BDS diff or phone
//! test in this lane.
//!
//! Pass 7 (domain/air-flash contract, re-grep 2026-12-16):
//! callers unchanged (same two stamp sites + crystal spawn
//! above; `cells`/`crystal`/`in_origin_chunk` still have no
//! production caller). The pass-4/6 plausible domain was
//! wider than the strict caller: a fabricated spike at
//! centre ±1024 or height 245 stamped cells that
//! `dimensions` silently dropped (`spike_cell_allowed`
//! y 0..=127 + `dim_put` bounds (-130,-130)..(140,130))
//! while `server::stamp_end_cells` broadcast them whole —
//! fresh generation and regeneration diverged for every
//! accepted-but-out-of-bounds spike, and `crystal` could
//! hand `spawn_mob` a cell outside those bounds. The
//! domain is now exactly the caller contract: height
//! 0..=117 (air-carve top `height + 10 <= 127`) and the
//! whole stamp box (half-width `max(radius, cage 2)`)
//! inside the `dim_put` bounds, so every non-empty
//! `cells` stamp passes the dimensions filter whole and
//! both stamp paths agree for any input, not only real
//! seeds; `crystal` clamps into the same box. Real
//! spikes (centres ±42, radius 2..=5, height 76..=103)
//! are unaffected. A sweep test pins filter-pass +
//! position uniqueness (no air flash) over fabricated
//! edge spikes. Still no cargo, BDS diff or phone test
//! in this lane; wired is not verified.
//!
//! Pass 8 (1-fail root cause): pass 7 tightened the
//! domain above but `fabricated_spike_outside_domain_
//! stamps_nothing` still pinned the old pass-4/6 domain
//! (stub centre (1024, -1024) stamping, height 245,
//! crystal clamped to (-1024, 246, 1024)) — the code was
//! right and the test stale. The test now pins the
//! caller-contract edges exactly (stamp box flush with
//! the `dim_put` bounds stamps, one past them or
//! height 118 stamps nothing, crystal clamps to
//! (-114, 118, 113)); no assertion was weakened.
//!
//! Pass 9 (production-caller audit, re-grep 2026-12-16):
//! wiring re-verified end to end — generation reaches
//! `cells_for_seed(seed, 0)` via `dim_chunk_overlay`
//! (End, |cx|,|cz| <= 7) -> `cached_structure_chunk`
//! -> `build_end_main_island` -> `..._for_fight`
//! (`spike_cell_allowed` + widened `dim_put` bounds
//! (-130,-130)..(140,130); island overlay inserted
//! after decor, so spikes win), and the live path via
//! `check_end_crystal_respawn` ->
//! `regenerate_end_pillars` + `spawn_end_pillar_
//! crystals(true)` and `ensure_end_entities` ->
//! `spawn_end_pillar_crystals(false)`, both keyed on
//! `self.world.seed`. No caller changed; the gaps
//! left are caller-owned, not fixable in this file:
//! regeneration stamps through generic
//! `stamp_end_cells` with no destroyed-loot capture
//! (unlike `stamp_end_podium`), first-fight
//! `ensure_end_entities` spawns crystals without
//! restamping pillars (generation is the only pillar
//! source before a re-summon), chunk `heights[]`
//! derives from terrain columns only (pillar tops
//! absent), and `Crystal::guarded` / yaw / beam /
//! invulnerable have no Bedrock sink (see below).
//! In-file strengthening: a test now proves `cells`
//! final state equals a literal transcription of
//! vendored `place_spike` (air overwrites included)
//! across fabricated radii 0..=5, guarded or not, and
//! several `min_y` — previously only sampled shape
//! pins. Still no cargo, BDS diff or phone test in
//! this lane; wired is not verified.
//!
//! Pass 10 (order + domain proof, re-grep 2026-12-16):
//! callers unchanged (same `cells_for_seed` /
//! `crystals_for_seed` sites; `spike_cell_allowed`
//! y 0..=127 + five names, `dim_put` bounds
//! (-130,-130)..(140,130), `stamp_end_cells`
//! change-only broadcast in vec order). Two claims
//! were only sampled, now pinned exactly: `cells`
//! sequence equals vendored `place_spike` write order
//! with overwritten air removed (last occurrence of
//! each position kept — the order the live caller
//! broadcasts), and a fabricated-spike grid sweep
//! proves every accepted stamp passes the dimensions
//! filter + bounds whole with unique positions while
//! `crystal` stays in bounds for every input,
//! accepted or not. Still no cargo, BDS diff or phone
//! test in this lane; wired is not verified.
//! Pass 11 (configured-spikes branch, re-grep
//! 2026-12-16): callers unchanged (same dimensions /
//! server sites above). One vendored branch was not
//! representable here at all: `EndSpikeFeature::place`
//! (lines 130-134) stamps the decode-time configured
//! spike list when it is non-empty and only falls back
//! to `spikes_for_seed` when it is empty — this wrapper
//! exposed only the seed fallback, so a datapack
//! `spikes` array could not be honoured even if a
//! caller obtained one. `spikes_for_configured` /
//! `cells_for_configured` / `crystals_for_configured`
//! now mirror that selection exactly, and the
//! production seed entry points delegate through them
//! with an empty list, so the selection logic itself is
//! on the live path; the non-empty branch awaits a
//! datapack-config sink in the callers (integrator
//! patch in the lane report, not edited here). A test
//! also proves the vendored origin-chunk gate
//! partitions the whole-island stamp: gating the ten
//! seed spikes by [`in_origin_chunk`] at each centre
//! yields each spike's cells exactly once, lengths
//! summing to [`cells_for_seed`]. Still no cargo, BDS
//! diff or phone test in this lane; wired is not
//! verified.
//!
//! Pass 12 (configured-list hardening, re-grep
//! 2026-12-16): callers unchanged — `dimensions`
//! stamps `cells_for_seed(seed, 0)` through
//! `spike_cell_allowed` + `dim_put`, `server`
//! regenerates via `stamp_end_cells(cells_for_seed(
//! seed, 0))` and spawns/removes by
//! `crystals_for_seed(seed)` cell; no caller passes a
//! configured list yet. The configured branch itself
//! was unbounded and overlap-unsafe: an arbitrarily
//! long list amplified into arbitrarily many stamp
//! cells on the tick thread, overlapping/duplicate
//! configured spikes repeated positions (air/cage
//! broadcast flash on regeneration), and duplicate
//! crystal cells would double-spawn (the server
//! caller snapshots existing crystals before its
//! spawn loop). Now the selection is capped
//! (`MAX_CONFIGURED_SPIKES`, one documented
//! deviation from vendored `place`, which stamps a
//! datapack list of any length), [`cells_for_
//! configured`] keeps only the last write per
//! position (final state and last-write order exactly
//! sequential vendored placement, positions unique),
//! and `crystals_for_configured` keeps one crystal
//! per cell, last spike winning. Seed path is
//! unchanged (ten disjoint boxes, distinct cells —
//! pinned by the existing exact-concatenation tests).
//! Still no cargo, BDS diff or phone test in this
//! lane; wired is not verified.
//!
//! Pass 13 (G3 EDIT, 2026-12-16): dead public surface
//! demoted — `crystal`, `cells`, `MAX_CONFIGURED_SPIKES`
//! and the `spikes_for_seed` re-export are `pub(crate)`
//! (internal/test use only; production consumes only
//! `cells_for_seed` + `crystals_for_seed`), and
//! `in_origin_chunk` is test-only
//! (`cfg(all(test, feature = "g3-tests"))`, partition
//! proof only; whole-island callers do not gate per
//! chunk). Remaining blockers, unchanged: configured
//! branch has no datapack sink, crystal yaw/beam/
//! invulnerable/guarded have no Bedrock sink, no BDS
//! diff, no phone test.
//!
//! Pass 14 (supervisor FAIL fix, 2026-12-16): the
//! configured branch is demoted test-only
//! (`cfg(all(test, feature = "g3-tests"))` on
//! `spikes_for_configured` / `cells_for_configured` /
//! `crystals_for_configured` / `MAX_CONFIGURED_SPIKES`):
//! this server has no datapack loader at all
//! (`commands.rs` cmd_datapack: unsupported, no loader),
//! so no honest production sink for a datapack `spikes`
//! list exists and none was invented; production seed
//! entry points now call `spikes_for_seed` directly
//! through the same dedupe helpers the test-only
//! configured forms use, and re-promoting is a
//! one-attribute change when a datapack sink lands.
//! `Crystal::guarded` gained a production sink:
//! `server::spawn_end_pillar_crystals` tags guarded
//! pillar crystals `velors:end_spike_guarded`
//! (persisted mob tag, selector-visible) and syncs
//! the tag onto pre-existing crystals on guarded
//! cells. Crystal yaw already had a sink: `Mob::new`
//! rolls yaw uniform 0..360 at spawn, matching
//! vendored `random.next_float() * 360.0` in range
//! (not the same stream); beam target / invulnerable
//! stay at vanilla placed-feature defaults
//! (None / false), overridable only by the absent
//! datapack decode. Still no cargo in this lane, no
//! BDS diff, no phone test.
//!
//! # What is a direct Horizon call, what is mirrored, what is blocked
//!
//! Direct (real vendored API, re-exported below): the pillar
//! layout itself. `EndSpike` (vendored line 22) and
//! `spikes_for_seed(seed)` (line 30) are `pub`, and
//! `horizon_world::worldgen` is `pub mod` (`worldgen.rs:36`
//! declares `pub mod end_spike;`). `spikes_for_seed` is Horizon's
//! `EndSpikeFeature.getSpikesForLevel`: `LegacyRandom(seed)`
//! masked to 16 bits reseeds a shuffle of sizes 0..10; spike `i`
//! sits on the radius-42 ring, `radius = 2 + size / 3`,
//! `height = 76 + size * 3`, guarded iff `size` is 1 or 2. No
//! table is copied into this file; every layout below comes from
//! that call.
//!
//! Blocked (grep proof, vendored `end_spike.rs`): the feature
//! object cannot be constructed or run from this crate —
//! `EndSpikeFeature::decode` is `pub(crate)` (line 64),
//! `EndSpikeFeature::place` is `pub(crate)` (line 124) and
//! `place_spike` is private (line 163). Even if they were `pub`,
//! `place` writes Java `BlockStateId`s through a
//! `FeatureWorld + PlacementContext` over a Java registry
//! (`FeatureBlockBindings`), which the Bedrock server does not
//! have; there is no cell-list API. So the block shape of
//! `place_spike` (lines 163-227) is mirrored here as a Bedrock
//! cell list with identical final state (see `cells` for the
//! one omitted-overwrite deviation), while the layout numbers
//! feeding it are the direct Horizon call above.
//! This is an adaptation of the placement, not a verbatim
//! transplant of the feature.
//!
//! Bedrock boundary adaptations in the mirror, each deliberate:
//! - Block names are Bedrock names (`minecraft:obsidian`, ...)
//!   for `dimensions::dim_put`, not Java `BlockStateId`s.
//! - Iron-bar directional states (`north/south/west/east`, built
//!   by vendored `bars()` lines 142-162) are dropped: Bedrock
//!   `iron_bars` carries no block states in this repo's registry
//!   (`data/block_registry.txt:624`, empty state field), so the
//!   stamp places plain `minecraft:iron_bars`. The cage cell
//!   positions are exact.
//! - Air cells that the cage / bedrock cap / fire would
//!   overwrite later in the same stamp are omitted (see
//!   `cells`): final state is identical, but the live
//!   `stamp_end_cells` caller broadcasts every changed cell, so
//!   emitting them would flash air over an intact cage/cap and
//!   back on every pillar regeneration.
//! - The crystal is returned as data ([`Crystal`]), not spawned:
//!   vendored `place_spike` calls `world.spawn_end_crystal(pos,
//!   yaw, beam_target, invulnerable)` (lines 208-219). `yaw`
//!   (`random.next_float() * 360.0`) is not carried — the Bedrock
//!   `server.rs::spawn_mob` signature has no yaw parameter — and
//!   `beam_target` / `crystal_invulnerable` are decode-time
//!   config on the blocked feature object, so they are not
//!   carried either (vanilla placed-feature defaults are
//!   `None` / `false`; a datapack overriding them would not be
//!   honoured by this wrapper).
//! - `min_y` is a parameter: vendored code reads it from the
//!   dimension (`world.min_y()`, line 170); the Bedrock End
//!   floor here is y=0 (`dimensions::dim_put` clamps y to
//!   0..=255), so wiring passes `0`.
//!
//! Behaviour now in effect at the callers above (the point of
//! deleting the local copy, but not phone/BDS-proven): the
//! seed-shuffled Horizon layout replaces the fixed wiki table
//! `dimensions::END_PILLARS` (heights 76..103 in ring order,
//! cages on the 91/103 pillars), so pillar heights, radii and
//! which two pillars are caged vary per world seed, exactly as
//! Horizon's Java layout does. The mirrored stamp also differs
//! from the local stamp it replaced: obsidian runs from
//! `min_y` up (local: foot trimmed to the island underside,
//! `end_column(..).1 - 2`, for a BDS obsidian-count match), the
//! square around each pillar is carved to air above y=65
//! outside the disc (local: no carve), the cage occupies
//! `height..=height + 3` (local: `top + 1..=top + 4`), and a
//! `minecraft:fire` cell is stamped at the crystal cell
//! `height + 1` over the bedrock cap at `height` (local:
//! bedrock cap only, no fire). Whether Bedrock/BDS pillars
//! match the Java seed shuffle and this stamp shape needs a
//! BDS diff and EXBY's phone test; nothing here claims
//! byte-exact BDS generation.
//!
//! # Remainders / verification owed
//!
//! - Crystal beam target / invulnerable are not carried
//!   (vanilla defaults None / false; override needs the
//!   absent datapack decode — see pass 14). Yaw is rolled
//!   by `Mob::new` (uniform 0..360), guarded is consumed
//!   as the persisted `velors:end_spike_guarded` tag.
//! - Only `cells_for_seed` and `crystals_for_seed` have
//!   production callers; `crystal` / `cells` /
//!   `spikes_for_seed` are `pub(crate)` internals and
//!   `in_origin_chunk` is test-only (pass 13).
//! - The configured branch (pass 11/12) is test-only
//!   (pass 14): no datapack loader exists to feed it.
//!   Wiring it needs a datapack `spikes` sink in
//!   `dimensions` / `server` plus re-promoting the
//!   three configured entry points.
//! - Tests owed by the integrator (this lane ran no cargo):
//!   `cargo test end_spike` (the tests below) and
//!   `cargo test dimensions` (its End main-island obsidian
//!   volume range must be re-measured against the Horizon
//!   stamp, not guessed), then a BDS diff of a fresh End main
//!   island and EXBY's phone test before claiming the pillars
//!   vanilla.

pub(crate) use horizon_world::worldgen::end_spike::EndSpike;
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) use horizon_world::worldgen::end_spike::spikes_for_seed;

/// One stamped block: `((x, y, z), bedrock_block_name)`, the
/// same shape `dimensions::end_exit_podium_cells` /
/// `end_gateway_cells` return and `server.rs::stamp_end_cells`
/// consumes. Positions are unique within one spike's stamp
/// (see `cells`); apply in order regardless.
pub type Cell = horizon_world::worldgen::end_spike::BedrockEndSpikeCell;

/// The end crystal a spike carries, as data for the caller to
/// spawn (vendored `place_spike` lines 208-219). Yaw, beam
/// target and invulnerability are not carried — see the module
/// header for why each is blocked or has no Bedrock sink.
pub type Crystal = horizon_world::worldgen::end_spike::BedrockEndCrystal;

/// The crystal descriptor for one spike.
///
/// Caller hardening (pass 6, bounds tightened pass 7):
/// `EndSpike` fields are pub, so a fabricated spike is
/// clamped into the same caller-contract domain `cells`
/// stamps (stamp box inside the `dim_put` bounds
/// (-130,-130)..(140,130), height 0..=117) instead of
/// handing `server::spawn_mob` a position near i32::MAX
/// or outside the End island bounds, where downstream
/// chunk maths could panic or corrupt. Real spikes (ring
/// radius 42, heights 76..=103) are unaffected,
/// `floor(position) == cell` holds for every input, and
/// a clamped crystal does not correspond to a `cells`
/// stamp (out-of-domain spikes stamp nothing) —
/// production spawns only [`crystals_for_seed`].
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn crystal(spike: &EndSpike) -> Crystal {
    horizon_world::worldgen::end_spike::bedrock_crystal(spike)
}

/// Cap on a configured spike list (pass 12). Vanilla
/// lists ten spikes; 64 leaves datapacks ample room
/// while bounding tick-thread work (each accepted
/// spike stamps at most ~139k cells in the
/// caller-contract domain). Vendored `place` has no
/// cap — a longer datapack list is truncated to its
/// first 64 entries here, the one deliberate
/// deviation, applied in `spikes_for_configured` so
/// cells and crystals always agree on the selection.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) const MAX_CONFIGURED_SPIKES: usize =
    horizon_world::worldgen::end_spike::BEDROCK_MAX_CONFIGURED_SPIKES;

/// Vendored `EndSpikeFeature::place` spike selection
/// (lines 130-134): a non-empty decode-time configured
/// list (datapack `spikes` array) is stamped as-is; an
/// empty list falls back to the seed-shuffled layout.
/// The configured values arrive already decoded — the
/// decode itself (missing fields defaulting to 0 /
/// `false`, lines 74-93) stays on the blocked feature
/// object, and no Bedrock caller has a datapack sink
/// yet, so this entry point is test-only (pass 14;
/// production seed entry points call `spikes_for_seed`
/// directly). Pass 12: the list is truncated to
/// `MAX_CONFIGURED_SPIKES`.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn spikes_for_configured(
    configured: &[EndSpike],
    seed: i64,
) -> Vec<EndSpike> {
    horizon_world::worldgen::end_spike::
        bedrock_spikes_for_configured(configured, seed)
}

/// Pillar crystals for the `spikes_for_configured`
/// selection, in list order. Same caller contract as
/// [`crystals_for_seed`]: `floor(position) == cell`,
/// fabricated spikes clamped by `crystal`. Pass 12:
/// one crystal per cell, last spike winning — the
/// server caller snapshots existing crystals before
/// its spawn loop, so duplicate configured cells
/// would otherwise double-spawn.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn crystals_for_configured(
    configured: &[EndSpike],
    seed: i64,
) -> Vec<Crystal> {
    horizon_world::worldgen::end_spike::
        bedrock_crystals_for_configured(configured, seed)
}

/// All ten pillar crystals for a world seed, in Horizon's ring
/// order — consumed by `server::spawn_end_pillar_crystals`
/// (existing-crystal skip and on-pillar removal both key on
/// [`Crystal::cell`]). Vendored `place`'s empty-list
/// fallback, called directly (pass 14: the configured
/// form is test-only, no datapack sink exists).
pub fn crystals_for_seed(seed: i64) -> Vec<Crystal> {
    horizon_world::worldgen::end_spike::bedrock_crystals_for_seed(seed)
}

/// Vendored `EndSpikeFeature::place` chunk gate (lines 135-139):
/// a spike is placed by the chunk containing its centre. Kept
/// for callers that stamp per chunk instead of whole-island;
/// the whole-island builders use [`cells_for_seed`] directly.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn in_origin_chunk(spike: &EndSpike, origin_x: i32, origin_z: i32) -> bool {
    horizon_world::worldgen::end_spike::
        bedrock_in_origin_chunk(spike, origin_x, origin_z)
}

/// Block cells for one spike, mirroring vendored `place_spike`
/// (lines 163-227) in its write order: obsidian disc
/// (`dx*dx + dz*dz <= radius*radius + 1`, `min_y <= y < height`)
/// with the surrounding square carved to air above y=65, then
/// the guarded iron-bar cage (`height..=height + 3`, sides and
/// top), then the bedrock cap at `height` and fire at
/// `height + 1`. The crystal entity itself is `crystal`, not
/// a cell.
///
/// Two final-state-preserving deviations from a literal
/// transcription: the disc test is integer (`dx`/`dz` are
/// integers, so it is exact, where vendored code uses `f64`),
/// and air cells at positions the cage / cap / fire overwrite
/// later in the same stamp are omitted, so no position repeats
/// (nor across the ten spikes of [`cells_for_seed`]: ring
/// spacing ~26 blocks vs stamp half-width <= 5).
/// The live `stamp_end_cells` caller broadcasts each changed
/// cell; emitting those air cells would flash air over an
/// intact cage/cap and back on every pillar regeneration.
///
/// Caller hardening (pass 4, domain tightened pass 7):
/// `EndSpike` fields are pub, so a fabricated spike
/// outside the caller-contract domain (radius 0..=16,
/// height 0..=117, whole stamp box inside the `dim_put`
/// bounds (-130,-130)..(140,130)) stamps nothing — empty,
/// never a partial pillar, never a stamp the dimensions
/// filter would partly drop while regeneration broadcasts
/// it whole, and never a billion-cell loop on the tick
/// thread. `min_y` below 0 is
/// clamped to the Bedrock End floor: `dimensions::dim_put`
/// would drop sub-zero cells on fresh generation while
/// `server::stamp_end_cells` would stamp them on
/// regeneration, and the two paths must agree. Real spikes
/// and both wiring sites (`min_y = 0`) are unaffected.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn cells(spike: &EndSpike, min_y: i32) -> Vec<Cell> {
    horizon_world::worldgen::end_spike::bedrock_cells(spike, min_y)
}

/// Block cells for the `spikes_for_configured`
/// selection, in list order — the whole-island form of
/// vendored `place` (which additionally gates each
/// spike by `in_origin_chunk` (test-only here) when stamping per
/// chunk; the partition test below proves the two
/// forms agree). Fabricated configured spikes keep the
/// `cells` caller-contract domain: out-of-domain
/// entries stamp nothing, never a partial pillar.
/// Pass 12: only the last write per position is kept,
/// so overlapping/duplicate configured spikes cannot
/// repeat a position (regeneration broadcast flash);
/// final state and last-write order are exactly
/// sequential vendored placement. The seed selection's
/// boxes are disjoint, so its stamp is unchanged.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn cells_for_configured(
    configured: &[EndSpike],
    seed: i64,
    min_y: i32,
) -> Vec<Cell> {
    horizon_world::worldgen::end_spike::
        bedrock_cells_for_configured(configured, seed, min_y)
}

/// Block cells for all ten spikes of a world seed, in Horizon's
/// ring order — consumed by `dimensions::
/// build_end_main_island_for_fight` and
/// `server::regenerate_end_pillars`. `min_y` is the Bedrock End
/// floor (0 at both wiring sites). Vendored `place`'s
/// empty-list fallback, called directly (pass 14: the
/// configured form is test-only, no datapack sink).
pub fn cells_for_seed(seed: i64, min_y: i32) -> Vec<Cell> {
    horizon_world::worldgen::end_spike::bedrock_cells_for_seed(seed, min_y)
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    // Same pins as the vendored test
    // (`crates/horizon-world/src/worldgen/end_spike.rs:233-242`),
    // proving the wrapper really reaches Horizon's layout.
    #[test]
    fn layout_is_horizons_seed_shuffle() {
        let spikes = spikes_for_seed(0);
        assert_eq!(spikes.len(), 10);
        let mut heights: Vec<i32> = spikes.iter().map(|s| s.height).collect();
        heights.sort_unstable();
        assert_eq!(heights, (0..10).map(|s| 76 + s * 3).collect::<Vec<_>>());
        assert_eq!(spikes.iter().filter(|s| s.guarded).count(), 2);
        assert_eq!((spikes[0].center_x, spikes[0].center_z), (42, 0));
        assert_eq!(spikes_for_seed(0), spikes_for_seed(0));
        // Radii follow the same shuffled sizes: 2 + size / 3.
        let mut radii: Vec<i32> = spikes.iter().map(|s| s.radius).collect();
        radii.sort_unstable();
        assert_eq!(radii, vec![2, 2, 2, 3, 3, 3, 4, 4, 4, 5]);
        // A different seed reshuffles (the old local table did not).
        assert_ne!(spikes_for_seed(0), spikes_for_seed(1));
    }

    #[test]
    fn crystal_sits_over_the_bedrock_cap() {
        for spike in spikes_for_seed(42) {
            let c = crystal(&spike);
            assert_eq!(
                c.cell,
                (spike.center_x, spike.height + 1, spike.center_z)
            );
            assert_eq!(
                c.position,
                [
                    f64::from(spike.center_x) + 0.5,
                    f64::from(spike.height + 1),
                    f64::from(spike.center_z) + 0.5,
                ]
            );
            assert_eq!(c.guarded, spike.guarded);
        }
        assert_eq!(crystals_for_seed(42).len(), 10);
        assert_eq!(
            crystals_for_seed(42).iter().filter(|c| c.guarded).count(),
            2
        );
    }

    #[test]
    fn cells_mirror_place_spike_shape() {
        let spikes = spikes_for_seed(0);
        let spike = &spikes[0]; // centre (42, 0)
        let spike_cells = cells(spike, 0);
        let at = |x: i32, y: i32, z: i32| {
            spike_cells
                .iter()
                .rev()
                .find(|(pos, _)| *pos == (x, y, z))
                .map(|(_, name)| *name)
        };
        // Obsidian disc runs min_y..height at the centre column,
        // bedrock cap at height, fire at the crystal cell.
        assert_eq!(at(42, 0, 0), Some("minecraft:obsidian"));
        assert_eq!(at(42, spike.height - 1, 0), Some("minecraft:obsidian"));
        assert_eq!(at(42, spike.height, 0), Some("minecraft:bedrock"));
        assert_eq!(at(42, spike.height + 1, 0), Some("minecraft:fire"));
        // No obsidian at or above height anywhere in the stamp.
        assert!(spike_cells
            .iter()
            .all(|((_, y, _), name)| *name != "minecraft:obsidian" || *y < spike.height));
        // Square corner outside the disc: untouched at y <= 65,
        // carved to air above 65 (vendored `else if y > 65`).
        let (corner_x, corner_z) = (42 + spike.radius, spike.radius);
        assert_eq!(at(corner_x, 65, corner_z), None);
        assert_eq!(at(corner_x, 66, corner_z), Some("minecraft:air"));
        // Cage only on guarded spikes: 16 perimeter cells on each
        // of dy 0..=2 plus the full 25-cell top at dy 3.
        for s in &spikes {
            let bars = cells(s, 0)
                .iter()
                .filter(|(_, name)| *name == "minecraft:iron_bars")
                .count();
            assert_eq!(bars, if s.guarded { 73 } else { 0 });
        }
    }

    #[test]
    fn seed_cells_are_the_ten_spikes_concatenated() {
        let whole = cells_for_seed(7, 0);
        let parts: usize = spikes_for_seed(7).iter().map(|s| cells(s, 0).len()).sum();
        assert_eq!(whole.len(), parts);
        // Every spike contributes exactly one bedrock cap and one
        // fire cell, at its crystal column.
        for spike in spikes_for_seed(7) {
            assert!(whole.contains(&(
                (spike.center_x, spike.height, spike.center_z),
                "minecraft:bedrock"
            )));
            assert!(whole.contains(&(
                (spike.center_x, spike.height + 1, spike.center_z),
                "minecraft:fire"
            )));
        }
    }

    #[test]
    fn stamp_positions_are_unique_no_air_under_cage_or_cap() {
        // Regression pin for the omitted overwritten air cells:
        // stamp_end_cells broadcasts every changed cell, so a
        // repeated position would flash air over the cage/cap.
        use std::collections::HashSet;
        for seed in [0, 42, -1] {
            for spike in spikes_for_seed(seed) {
                let stamp = cells(&spike, 0);
                let mut seen = HashSet::new();
                for (pos, _) in &stamp {
                    assert!(seen.insert(*pos), "duplicate {pos:?}");
                }
                // No air where cage / cap / fire land, but the
                // cage interior (crystal space) stays carved.
                for ((x, y, z), name) in &stamp {
                    if *name != "minecraft:air" {
                        continue;
                    }
                    let (dx, dz, dy) = (
                        x - spike.center_x,
                        z - spike.center_z,
                        y - spike.height,
                    );
                    assert!(!(dx == 0 && dz == 0 && (dy == 0 || dy == 1)));
                    if spike.guarded {
                        assert!(
                            !((0..=3).contains(&dy)
                                && dx.abs() <= 2
                                && dz.abs() <= 2
                                && (dx.abs() == 2
                                    || dz.abs() == 2
                                    || dy == 3)),
                            "air under cage at ({x}, {y}, {z})"
                        );
                    }
                }
                if spike.guarded {
                    assert!(stamp.contains(&(
                        (spike.center_x, spike.height + 1, spike.center_z + 1),
                        "minecraft:air"
                    )));
                }
            }
        }
    }

    #[test]
    fn disc_boundary_and_min_y_truncation() {
        // Fabricated spike (pub fields): radius 2 disc is
        // dx*dx + dz*dz <= 5, so (2, 1) is obsidian, (2, 2) is not.
        let spike = EndSpike {
            center_x: -1,
            center_z: -1,
            radius: 2,
            height: 76,
            guarded: true,
        };
        let stamp = cells(&spike, 0);
        let at = |x: i32, y: i32, z: i32| {
            stamp
                .iter()
                .find(|(pos, _)| *pos == (x, y, z))
                .map(|(_, name)| *name)
        };
        assert_eq!(at(1, 75, 0), Some("minecraft:obsidian"));
        assert_eq!(at(1, 66, 1), Some("minecraft:air"));
        assert_eq!(at(1, 65, 1), None);
        // min_y truncates the disc/carve pass only; cage, cap
        // and fire are still stamped above it.
        let raised = cells(&spike, 70);
        assert!(raised.iter().all(|((_, y, _), _)| *y >= 70));
        assert!(raised.contains(&((-1, 70, -1), "minecraft:obsidian")));
        let above = cells(&spike, spike.height + 11);
        assert_eq!(above.len(), 73 + 2);
        assert!(above
            .iter()
            .all(|(_, name)| *name != "minecraft:obsidian"
                && *name != "minecraft:air"));
        // Negative centre: chunk (-1, -1), not chunk (0, 0).
        assert!(in_origin_chunk(&spike, -16, -1));
        assert!(!in_origin_chunk(&spike, 0, -1));
    }

    #[test]
    fn seed_stamp_satisfies_both_callers_contract() {
        // Pass 4: dimensions drops cells outside
        // spike_cell_allowed (y 0..=127, five names) / dim_put
        // bounds, server::stamp_end_cells stamps everything
        // and spawn_end_pillar_crystals matches existing
        // crystals by floor(position) == cell. A real seed
        // stamp must pass the strict filter whole (fresh-gen
        // and regeneration agree), repeat no position across
        // all ten spikes (no broadcast flash), and keep
        // crystal floor == cell.
        use std::collections::HashSet;
        for seed in [0, 1, 42, -1, i64::MIN, i64::MAX] {
            let stamp = cells_for_seed(seed, 0);
            let mut seen = HashSet::new();
            let (mut bedrock, mut fire, mut bars) = (0, 0, 0);
            for ((x, y, z), name) in &stamp {
                assert!(seen.insert((*x, *y, *z)), "dup {x},{y},{z}");
                assert!((0..=127).contains(y), "y {y} seed {seed}");
                assert!((-47..=47).contains(x) && (-47..=47).contains(z));
                match *name {
                    "minecraft:obsidian" | "minecraft:air" => {}
                    "minecraft:iron_bars" => bars += 1,
                    "minecraft:bedrock" => bedrock += 1,
                    "minecraft:fire" => fire += 1,
                    other => panic!("name {other} outside allowlist"),
                }
            }
            assert_eq!((bedrock, fire, bars), (10, 10, 146));
            let crystals = crystals_for_seed(seed);
            assert_eq!(crystals.len(), 10);
            let mut cells_seen = HashSet::new();
            for c in &crystals {
                assert!(cells_seen.insert(c.cell));
                assert!((77..=104).contains(&c.cell.1));
                assert_eq!(
                    (
                        c.position[0].floor() as i32,
                        c.position[1].floor() as i32,
                        c.position[2].floor() as i32,
                    ),
                    c.cell
                );
                // Fire cell stamped exactly where crystal sits.
                assert!(stamp.contains(&(c.cell, "minecraft:fire")));
            }
        }
    }

    #[test]
    fn fabricated_spike_outside_domain_stamps_nothing() {
        // Pub fields: none of these may hang the tick thread,
        // panic, or stamp a partial/insane pillar.
        let base = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 88,
            guarded: true,
        };
        assert!(!cells(&base, 0).is_empty());
        for bad in [
            EndSpike { radius: -1, ..base },
            EndSpike { radius: 17, ..base },
            EndSpike { radius: i32::MAX, ..base },
            EndSpike { height: -1, ..base },
            // One past the caller-contract height cap:
            // air-carve top 128 would be dropped by
            // spike_cell_allowed (y 0..=127) on fresh
            // generation yet broadcast on regeneration.
            EndSpike { height: 118, ..base },
            EndSpike { height: 246, ..base },
            EndSpike { height: i32::MAX, ..base },
            // Stamp box (half-width 3) one past each
            // dim_put bound (-130,-130)..(140,130).
            EndSpike { center_x: 137, ..base },
            EndSpike { center_x: -128, ..base },
            EndSpike { center_z: 127, ..base },
            EndSpike { center_z: -128, ..base },
            EndSpike { center_x: 1025, ..base },
            EndSpike { center_x: i32::MIN, ..base },
            EndSpike { center_z: -1025, ..base },
            EndSpike { center_z: i32::MAX, ..base },
        ] {
            assert!(cells(&bad, 0).is_empty(), "{bad:?}");
            assert!(cells(&bad, i32::MIN).is_empty(), "{bad:?}");
        }
        // Domain edges still stamp: radius 0 / height 0
        // flush with the dim_put corner (x < 140,
        // z >= -130) is just bedrock cap + fire; height
        // 117 keeps the air-carve top at y 127, the last
        // y spike_cell_allowed accepts.
        let stub = EndSpike {
            center_x: 139,
            center_z: -130,
            radius: 0,
            height: 0,
            guarded: false,
        };
        assert_eq!(
            cells(&stub, 0),
            vec![
                ((139, 0, -130), "minecraft:bedrock"),
                ((139, 1, -130), "minecraft:fire"),
            ]
        );
        // Guarded cage (half-width 2) flush with the
        // bounds stamps whole; one step out stamps
        // nothing (covered above at half-width 3).
        let flush = EndSpike {
            center_x: -128,
            center_z: 127,
            radius: 0,
            height: 88,
            guarded: true,
        };
        assert!(cells(&flush, 0).contains(&((-130, 88, 125), "minecraft:iron_bars")));
        assert!(cells(&flush, 0).contains(&((-126, 91, 129), "minecraft:iron_bars")));
        let tall = EndSpike { height: 117, ..base };
        let tall_cells = cells(&tall, 117);
        assert!(!tall_cells.is_empty());
        assert!(tall_cells.iter().all(|((_, y, _), _)| *y <= 127));
        assert!(tall_cells.contains(&((45, 127, 3), "minecraft:air")));
        // min_y below the Bedrock floor clamps to 0 (fresh-gen
        // dim_put and regeneration stamp_end_cells agree);
        // min_y above the stamp leaves cage + cap + fire.
        assert_eq!(cells(&base, -64), cells(&base, 0));
        assert_eq!(cells(&base, i32::MIN), cells(&base, 0));
        assert_eq!(cells(&base, i32::MAX).len(), 73 + 2);
        // crystal / chunk gate never panic on extremes;
        // crystal clamps into the plausible domain (pass 6)
        // so spawn_mob never sees a near-i32::MAX position,
        // and floor(position) == cell still holds.
        let extreme = EndSpike {
            center_x: i32::MIN,
            center_z: i32::MAX,
            radius: i32::MAX,
            height: i32::MAX,
            guarded: false,
        };
        // Radius clamps to 16, so the stamp box keeps
        // the cell 16 inside the dim_put bounds:
        // x -130 + 16, z 130 - 1 - 16, y 117 + 1.
        let c = crystal(&extreme);
        assert_eq!(c.cell, (-114, 118, 113));
        assert_eq!(c.position, [-113.5, 118.0, 113.5]);
        assert!(in_origin_chunk(&extreme, i32::MIN, i32::MAX));
        assert!(!in_origin_chunk(&extreme, i32::MAX, i32::MIN));
        // Negative fabricated height clamps to the floor,
        // not below it; in-domain spikes pass through exact.
        let sunk = EndSpike { height: -50, ..base };
        assert_eq!(crystal(&sunk).cell, (42, 1, 0));
        assert_eq!(crystal(&base).cell, (42, 89, 0));
        assert_eq!(crystal(&base).position, [42.5, 89.0, 0.5]);
    }

    #[test]
    fn stamp_boxes_pairwise_disjoint_every_seed() {
        // Pass 6 proof pin (not a sample): centres are
        // seed-independent (only sizes shuffle), so with
        // half-width max(radius, cage 2) the ten stamp boxes
        // must be pairwise disjoint and inside the
        // dimensions dim_put bounds (-130,-130)..(140,130)
        // for every seed — cross-spike uniqueness and no
        // silently-clipped pillar, for any world seed.
        let ring = [
            (42, 0), (33, 24), (12, 39), (-13, 39), (-34, 24),
            (-42, -1), (-34, -25), (-13, -40), (12, -40),
            (33, -25),
        ];
        for seed in -64..64 {
            let spikes = spikes_for_seed(seed);
            assert_eq!(spikes.len(), 10);
            for (i, s) in spikes.iter().enumerate() {
                assert_eq!((s.center_x, s.center_z), ring[i]);
                let w = s.radius.max(if s.guarded { 2 } else { 0 });
                assert!((2..=5).contains(&s.radius));
                assert!(s.center_x - w >= -130 && s.center_x + w < 140);
                assert!(s.center_z - w >= -130 && s.center_z + w < 130);
                for t in &spikes[i + 1..] {
                    let v = t.radius.max(if t.guarded { 2 } else { 0 });
                    assert!(
                        (s.center_x - t.center_x).abs() > w + v
                            || (s.center_z - t.center_z).abs() > w + v,
                        "seed {seed}: {s:?} vs {t:?}"
                    );
                }
            }
            // Crystal cells distinct and on the ring centres.
            let crystals = crystals_for_seed(seed);
            for (c, s) in crystals.iter().zip(&spikes) {
                assert_eq!((c.cell.0, c.cell.2), (s.center_x, s.center_z));
                assert_eq!(c.cell.1, s.height + 1);
            }
        }
    }

    #[test]
    fn cells_final_state_equals_literal_place_spike() {
        // Pass 9: full final-state equivalence against a
        // literal transcription of vendored `place_spike`
        // (lines 163-227), including the air writes this
        // wrapper omits where cage/cap/fire overwrite
        // them. Fabricated radii 0..=5 cover the cage
        // (half-width 2) sticking out past a narrow
        // square (radius 0/1) and sitting inside it
        // (radius >= 2); heights/min_y cover the carve
        // threshold (y > 65) from both sides.
        use std::collections::BTreeMap;
        fn literal(
            spike: &EndSpike,
            min_y: i32,
        ) -> BTreeMap<(i32, i32, i32), &'static str> {
            let (r, cx, cz, h) = (
                spike.radius,
                spike.center_x,
                spike.center_z,
                spike.height,
            );
            let mut map = BTreeMap::new();
            for z in cz - r..=cz + r {
                for y in min_y..=h + 10 {
                    for x in cx - r..=cx + r {
                        let dx = f64::from(x) - f64::from(cx);
                        let dz = f64::from(z) - f64::from(cz);
                        if dx * dx + dz * dz <= f64::from(r * r + 1)
                            && y < h
                        {
                            map.insert((x, y, z), "minecraft:obsidian");
                        } else if y > 65 {
                            map.insert((x, y, z), "minecraft:air");
                        }
                    }
                }
            }
            if spike.guarded {
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        for dy in 0..=3 {
                            if dx.abs() == 2 || dz.abs() == 2 || dy == 3 {
                                map.insert(
                                    (cx + dx, h + dy, cz + dz),
                                    "minecraft:iron_bars",
                                );
                            }
                        }
                    }
                }
            }
            map.insert((cx, h, cz), "minecraft:bedrock");
            map.insert((cx, h + 1, cz), "minecraft:fire");
            map
        }
        for radius in 0..=5 {
            for guarded in [false, true] {
                for height in [60, 76, 103] {
                    let spike = EndSpike {
                        center_x: -13,
                        center_z: 39,
                        radius,
                        height,
                        guarded,
                    };
                    for min_y in [0, 65, 66, height] {
                        let stamp = cells(&spike, min_y);
                        // No position repeats (the omitted
                        // overwritten air), and the final
                        // map is exactly the literal one.
                        let mine: BTreeMap<_, _> =
                            stamp.iter().copied().collect();
                        assert_eq!(mine.len(), stamp.len(), "{spike:?}");
                        assert_eq!(
                            mine,
                            literal(&spike, min_y),
                            "{spike:?} min_y {min_y}"
                        );
                    }
                }
            }
        }
        // Every real spike of a few seeds, production min_y.
        for seed in [0, 1, 42, -1] {
            for spike in spikes_for_seed(seed) {
                let mine: BTreeMap<_, _> =
                    cells(&spike, 0).iter().copied().collect();
                assert_eq!(mine, literal(&spike, 0), "seed {seed}");
            }
        }
    }

    #[test]
    fn cells_write_order_equals_literal_place_spike() {
        // Pass 10: sequence, not just final map. The live
        // caller broadcasts in vec order, so `cells` must
        // be vendored `place_spike`'s write order (z, y, x
        // disc/carve, then cage, bedrock, fire) with only
        // the overwritten air writes removed — i.e. the
        // literal sequence keeping the last occurrence of
        // each position.
        use std::collections::HashSet;
        fn literal_seq(
            spike: &EndSpike,
            min_y: i32,
        ) -> Vec<Cell> {
            let (r, cx, cz, h) = (
                spike.radius,
                spike.center_x,
                spike.center_z,
                spike.height,
            );
            let mut seq = Vec::new();
            for z in cz - r..=cz + r {
                for y in min_y..=h + 10 {
                    for x in cx - r..=cx + r {
                        let dx = f64::from(x) - f64::from(cx);
                        let dz = f64::from(z) - f64::from(cz);
                        if dx * dx + dz * dz <= f64::from(r * r + 1)
                            && y < h
                        {
                            seq.push(((x, y, z), "minecraft:obsidian"));
                        } else if y > 65 {
                            seq.push(((x, y, z), "minecraft:air"));
                        }
                    }
                }
            }
            if spike.guarded {
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        for dy in 0..=3 {
                            if dx.abs() == 2 || dz.abs() == 2 || dy == 3 {
                                seq.push((
                                    (cx + dx, h + dy, cz + dz),
                                    "minecraft:iron_bars",
                                ));
                            }
                        }
                    }
                }
            }
            seq.push(((cx, h, cz), "minecraft:bedrock"));
            seq.push(((cx, h + 1, cz), "minecraft:fire"));
            seq
        }
        for radius in 0..=5 {
            for guarded in [false, true] {
                for height in [60, 76, 103] {
                    let spike = EndSpike {
                        center_x: -13,
                        center_z: 39,
                        radius,
                        height,
                        guarded,
                    };
                    for min_y in [0, 66] {
                        let seq = literal_seq(&spike, min_y);
                        let mut seen = HashSet::new();
                        let mut expected: Vec<Cell> = seq
                            .iter()
                            .rev()
                            .filter(|(pos, _)| seen.insert(*pos))
                            .copied()
                            .collect();
                        expected.reverse();
                        assert_eq!(
                            cells(&spike, min_y),
                            expected,
                            "{spike:?} min_y {min_y}"
                        );
                    }
                }
            }
        }
        // Seed stamp is the ten spikes concatenated in
        // ring order, exactly (not just same length).
        for seed in [0, 42, -1] {
            let expected: Vec<Cell> = spikes_for_seed(seed)
                .iter()
                .flat_map(|s| cells(s, 0))
                .collect();
            assert_eq!(cells_for_seed(seed, 0), expected);
        }
    }

    #[test]
    fn accepted_fabricated_spikes_pass_caller_filter_whole() {
        // Pass 10 sweep of the pass-7 contract over a
        // fabricated grid straddling every domain edge:
        // a stamp is either empty or passes
        // `spike_cell_allowed` (y 0..=127, five names) and
        // the `dim_put` bounds (-130,-130)..(140,130)
        // whole, with unique positions — fresh generation
        // and regeneration can never diverge. `crystal`
        // stays inside those bounds (y 1..=118) with
        // floor(position) == cell for every grid input.
        use std::collections::HashSet;
        for center_x in [-131, -130, -128, -42, 0, 42, 136, 139] {
            for center_z in [-131, -128, 0, 127] {
                for radius in [0, 2, 16, 17] {
                    for height in [0, 65, 117, 118] {
                        for guarded in [false, true] {
                            let spike = EndSpike {
                                center_x,
                                center_z,
                                radius,
                                height,
                                guarded,
                            };
                            let stamp = cells(&spike, 0);
                            let mut seen = HashSet::new();
                            for ((x, y, z), name) in &stamp {
                                assert!(seen.insert((*x, *y, *z)));
                                assert!((0..=127).contains(y), "{spike:?}");
                                assert!(
                                    (-130..140).contains(x)
                                        && (-130..130).contains(z),
                                    "{spike:?} cell {x},{y},{z}"
                                );
                                assert!(matches!(
                                    *name,
                                    "minecraft:obsidian"
                                        | "minecraft:air"
                                        | "minecraft:iron_bars"
                                        | "minecraft:bedrock"
                                        | "minecraft:fire"
                                ));
                            }
                            let c = crystal(&spike);
                            assert!((-130..140).contains(&c.cell.0));
                            assert!((-130..130).contains(&c.cell.2));
                            assert!((1..=118).contains(&c.cell.1));
                            assert_eq!(
                                (
                                    c.position[0].floor() as i32,
                                    c.position[1].floor() as i32,
                                    c.position[2].floor() as i32,
                                ),
                                c.cell
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn configured_spikes_override_seed_like_vendored_place() {
        // Pass 11: vendored `place` (lines 130-134)
        // stamps a non-empty configured list as-is and
        // falls back to the seed layout only when empty.
        // Empty must be exactly the production seed path.
        assert_eq!(spikes_for_configured(&[], 42), spikes_for_seed(42));
        assert_eq!(cells_for_configured(&[], 42, 0), cells_for_seed(42, 0));
        assert_eq!(crystals_for_configured(&[], 42), crystals_for_seed(42));
        // Non-empty: seed is ignored, list order kept,
        // and the stamp/crystals are the per-spike ones.
        let configured = [
            EndSpike {
                center_x: -13,
                center_z: 39,
                radius: 2,
                height: 76,
                guarded: true,
            },
            EndSpike {
                center_x: 42,
                center_z: 0,
                radius: 5,
                height: 103,
                guarded: false,
            },
        ];
        assert_eq!(spikes_for_configured(&configured, 42), configured);
        assert_eq!(spikes_for_configured(&configured, -1), configured);
        let mut want = cells(&configured[0], 0);
        want.extend(cells(&configured[1], 0));
        assert_eq!(cells_for_configured(&configured, 42, 0), want);
        assert_ne!(cells_for_configured(&configured, 42, 0), cells_for_seed(42, 0));
        assert_eq!(
            crystals_for_configured(&configured, 42),
            vec![crystal(&configured[0]), crystal(&configured[1])]
        );
        // A fabricated out-of-domain configured entry
        // stamps nothing (caller-contract domain) while
        // its crystal still clamps, never panics.
        let bad = [EndSpike {
            center_x: i32::MAX,
            ..configured[0]
        }];
        assert!(cells_for_configured(&bad, 42, 0).is_empty());
        assert_eq!(crystals_for_configured(&bad, 42).len(), 1);
    }

    #[test]
    fn configured_overlap_dedupes_and_list_is_capped() {
        // Pass 12: overlapping/duplicate configured
        // spikes keep unique positions with sequential
        // last-write final state; duplicate crystal
        // cells collapse to the last spike; an over-long
        // list truncates consistently across all three
        // entry points.
        use std::collections::{BTreeMap, HashSet};
        let a = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 88,
            guarded: true,
        };
        let b = EndSpike { height: 91, guarded: false, ..a };
        let stamp = cells_for_configured(&[a, b, a], 42, 0);
        let mut seen = HashSet::new();
        assert!(stamp.iter().all(|(pos, _)| seen.insert(*pos)));
        let sequential: BTreeMap<_, _> = [a, b, a]
            .iter()
            .flat_map(|s| cells(s, 0))
            .collect();
        assert_eq!(stamp.iter().copied().collect::<BTreeMap<_, _>>(), sequential);
        // Exact duplicate stamps exactly once.
        assert_eq!(cells_for_configured(&[a, a], 42, 0), cells(&a, 0));
        // Same crystal cell (same centre/height, guarded
        // differs): one crystal, last spike wins.
        let unguarded = EndSpike { guarded: false, ..a };
        assert_eq!(
            crystals_for_configured(&[a, unguarded], 42),
            vec![crystal(&unguarded)]
        );
        assert_eq!(crystals_for_configured(&[a, a], 42).len(), 1);
        // Cap: 100 distinct in-domain stubs truncate to
        // MAX_CONFIGURED_SPIKES everywhere, seed ignored.
        let many: Vec<EndSpike> = (0..100)
            .map(|i| EndSpike {
                center_x: -100 + i,
                center_z: 0,
                radius: 0,
                height: 76,
                guarded: false,
            })
            .collect();
        assert_eq!(spikes_for_configured(&many, 42).len(), MAX_CONFIGURED_SPIKES);
        assert_eq!(
            crystals_for_configured(&many, 42).len(),
            MAX_CONFIGURED_SPIKES
        );
        // Each stub stamps bedrock + fire only (radius 0,
        // min_y above the carve): 2 cells per kept spike.
        assert_eq!(
            cells_for_configured(&many, 42, 200).len(),
            2 * MAX_CONFIGURED_SPIKES
        );
        assert_eq!(
            spikes_for_configured(&many, 42),
            many[..MAX_CONFIGURED_SPIKES]
        );
    }

    #[test]
    fn origin_chunk_gate_partitions_whole_island_stamp() {
        // Pass 11: vendored `place` stamps per origin
        // chunk; the whole-island callers stamp all ten
        // at once. The gate must partition the stamp:
        // each seed spike is selected by exactly its
        // centre chunk, no spike by two chunks, and the
        // gated lengths sum to the whole-island stamp.
        for seed in [0, 42, -1] {
            let spikes = spikes_for_seed(seed);
            let mut gated_total = 0;
            for spike in &spikes {
                let selected: Vec<&EndSpike> = spikes
                    .iter()
                    .filter(|s| {
                        in_origin_chunk(s, spike.center_x, spike.center_z)
                    })
                    .collect();
                assert_eq!(selected, vec![spike], "seed {seed}");
                gated_total += cells(spike, 0).len();
            }
            assert_eq!(gated_total, cells_for_seed(seed, 0).len());
            // An origin chunk with no centre stamps none.
            assert!(spikes
                .iter()
                .all(|s| !in_origin_chunk(s, 0, 0)));
        }
    }

    #[test]
    fn origin_chunk_gate_matches_vendored_place() {
        let spike = spikes_for_seed(0)[0]; // centre (42, 0), chunk (2, 0)
        assert!(in_origin_chunk(&spike, 32, 0));
        assert!(in_origin_chunk(&spike, 47, 15));
        assert!(!in_origin_chunk(&spike, 48, 0));
        assert!(!in_origin_chunk(&spike, 42, 16));
    }
}
