//! Dimensions (Nether + End) and nether portals.
//!
//! BH26 lane: nether/end terrain shape and nether biome climate
//! are driven LIVE by the vendored copied Velors code, not by
//! the old homemade FBM/value-noise fields (deleted below):
//! the vanilla nether/end `final_density` trees are encoded as
//! density-graph JSON and compiled per seed through
//! `velors_world::worldgen::density::DensityRegistry` +
//! `velors_core::density::graph::DensityCompiler::new_seeded`
//! with `legacy = true` (both dimensions are
//! `legacy_random_source` in vanilla), then sampled as chunk
//! volumes. Direct-live Velors pieces: legacy-seeded
//! `old_blended_noise` (nether xz 1/y 0.5/factors 60/60, end
//! xz 0.25/y 0.125/factors 80/160), the nether/end density
//! slides, `squeeze(0.64 * interpolated(...))` with the vanilla
//! cell sizes (nether 4x8, end 8x4), end sloped cheese over
//! Velors's `EndIslandSampler` (`minecraft:end_outer_islands`,
//! seed-skipped simplex island field), and the nether
//! temperature/vegetation climate (legacy nether biome noises
//! recreated by Velors from `LegacyRandom(seed)` /
//! `LegacyRandom(seed + 1)`, shifted by the `minecraft:offset`
//! noise, nearest vanilla biome parameter point, no bias).
//! Bedrock adaptation only at the boundary: dimension heights
//! (nether 0..127, end terrain 0..127 inside the 0..255 build
//! range), lava sea top y31 (vanilla sea level 32), Bedrock
//! biome ids, bedrock floor/roof gradients, a shortened nether
//! floor slide (fade ends y24, not Java's y32, so the lava sea
//! has BDS-like depth instead of a shallow skin), a 1000-block
//! gate on the end sloped-cheese term (the island sampler's
//! void floor can be beaten by the base-noise tail, seeding
//! stray end stone in the ~1000-block void ring) plus the same
//! void ring enforced on the sampled density grid, so the ring
//! holds even if the sampler's volume select path misbehaves
//! (measured solid top y59 at (500, 300) with the graph gate
//! alone), surface-
//! material-rule boundary (which Bedrock block each Velors
//! `MaterialSurface` depth band paints; gravel/magma shore
//! patches stay BDS-calibrated placed-feature shapes), and
//! chunk
//! encoding. The End main island is the one adapted terrain
//! term: Velors's outer-island sampler excludes the centre
//! (the 26.3 graph supplies it separately), so a radial
//! `distance_to_point` term in the same Velors graph, maxed
//! with sloped cheese and cut off past 80 blocks, forms the
//! central island the podium/pillars/gateway ring sit on.
//! Not claimed: byte-exact BDS generation (Bedrock's own
//! generator is not Java's density stack; the encoded vanilla
//! constants still need a BDS black-box diff), and the full
//! Velors `OverworldGenerator::for_dimension` pipeline is NOT
//! what runs here -- it needs a prepared worldgen bundle +
//! Java block registry (`GeneratorData::load`) that is not in
//! this repo or the APK, so the density graph is compiled
//! directly, the same route `src/density.rs` uses for the
//! Velors aquifer.
//!
//! Nether: height 0..127, bedrock floor/ceiling, lava sea y31, five
//! biomes, procedural fortress, bastion templates. End: main island
//! with 10 obsidian pillars / exit portal / spawn platform / gateway,
//! ~1000-block void gap, outer islands with chorus + end city
//! templates. Chunk generation returns the same `ChunkData` layout as
//! the overworld (blocks indexed by y in [-64, 319]; dimension
//! terrain occupies y 0..127, End overlay stamps may reach higher)
//! and LevelChunk payloads/packets reuse worldgen's
//! paletted-storage encoding. (The old Python byte-for-byte payload
//! claim died with the FBM terrain in BH26; encoding shape is
//! unchanged, block content is Velors-density now.)
//!
//! Portal mechanics are pure functions: the caller supplies a
//! block-name lookup and applies the returned placements, instead of
//! Python's global WORLD_BLOCKS / CREATED_PORTALS mutation.
//!
//! BH-lane9 (velors): dimension facts, portal-shape
//! completeness, relative portal position and the end exit podium
//! are copied/adapted from Velors (LGPL-3.0-or-later, see
//! NOTICE.md) `crates/velors-world/src/dimension_type.rs`,
//! `level/portal.rs`, `level/portal_travel.rs` and
//! `worldgen/end_podium.rs`, harmonized to Bedrock 1.21.50 heights
//! and block names -- Velors is Java-shaped (nether height 256 /
//! logical 128, `nether_portal` axis state), Bedrock is not
//! (nether 0..127, `minecraft:portal` + `portal_axis`), so this is
//! an adaptation, not a verbatim transplant.
//!
//! BH-lane6 (2026-12-15): re-audited — the direct Velors
//! calls below (dimension facts, portal shape/travel,
//! teleportation scale) are the production path; end
//! podium/gateway/spike placement still has no Bedrock-shaped
//! Velors entry point (see blockers), so no behaviour change
//! this lane.
//!
//! BH-laneK (2026-12-15): direct Velors calls where the public
//! Bedrock-shaped API allows it — `dimension_facts` is built from
//! Velors's vanilla dimension-type table
//! (`velors_world::dimension_type::DimensionFacts::vanilla`)
//! with the Bedrock overrides documented at the site, portal
//! shape validity/completeness is Velors's
//! `level::portal::PortalShape`, relative/exit portal position is
//! Velors's `level::portal_travel::{relative_position,
//! exit_position}`, and the portal coordinate ratio is Velors's
//! `DimensionFacts::teleportation_scale`. Bedrock adaptation:
//! dimension ids/heights, `minecraft:portal` + `portal_axis`
//! names, the 128-block destination search in both dimensions,
//! and f64 entity sizes narrowed to Velors's f32 at the call.
//! Blockers: Velors's end-podium/end-gateway/end-spike features
//! place Java `BlockStateId`s through a `FeatureWorld` +
//! `FeatureBlockBindings` over a Java registry (no cell-list
//! API), and `spikes_for_seed` is the Java seed-shuffled pillar
//! table while Bedrock's shipped `END_PILLARS` const is the
//! fixed wiki table the builders/server already share — swapping
//! it changes generated End islands without a BDS diff, so it
//! stays. Nether/end terrain here is Bedrock-height (0..127 /
//! 0..255) density work with no Velors generator entry point
//! that emits Bedrock chunk overlays.
//!
//! BH per-file lane (2026-12-15): remaining partial rows that
//! have a pure Velors entry point now call it directly --
//! full dimension-type facts (skybox/cardinal light/sky light/
//! clouds/bed rule/moon/timelines), `portal_travel::
//! closest_portal` for destination search (called with the
//! 128 radius in BOTH dimensions: Bedrock, not Java's 16 into
//! the nether), `largest_rectangle_around` for the destination
//! portal rectangle and `collision_free_position` for the exit
//! point. (End gateway / exit-podium shapes were adapted
//! copies at that point; the live48 lane below replaced
//! them with direct Velors calls -- see its paragraph.)
//!
//! live48 wiring lane (2026-12-16, supersedes the podium /
//! gateway / spike blocker notes above): production callers
//! in this file now consume `crate::live48::{delta,
//! end_gateway, end_podium, end_spike}` on the real
//! dimension/chunk path and the handmade duplicates are
//! deleted in the same change -- the basalt-delta lava
//! sheet + single magma cell in `nether_decorate`, the
//! podium torch/cell bodies and the gateway cell body
//! (re-exported drop-ins below, so `server.rs` callers of
//! `dimensions::end_exit_podium_*` / `end_gateway_cells` /
//! `END_EXIT_PORTAL_Y` are untouched), and the fixed
//! `END_PILLARS` wiki table + its pillar stamp loop in
//! `build_end_main_island_for_fight` (now Velors's
//! seed-shuffled `end_spike::cells_for_seed(seed, 0)`,
//! applied in order through `dim_put`: obsidian from y0,
//! air carve above y65 outside the disc, cage
//! height..=height+3, bedrock cap, fire at the crystal
//! cell -- the old island-underside foot trim and its BDS
//! obsidian count are superseded, BDS diff still owed).
//! Exact remainders NOT wired here, nothing invented:
//! (a) gateway configured-exit persistence -- WIRED
//! group B (2026-12-16): server.rs owns the
//! live48::end_gateway store (snapshot-set load/save,
//! stamp persist/clear, materialise reconcile/send,
//! travel checked resolve). Remainder: no site stamps
//! an exit-carrying gateway yet (ring = None). (b) podium destroy-loot -- wired in THIS
//! file's End fight path (2026-12-16 lane):
//! `EndDragonFight::podium_stamp` /
//! `end_fight_podium_stamp` below call
//! `live48::end_podium::end_podium_placement` with the
//! caller's real existing-block lookup and surface
//! `destroyed_loot_cells()` (shape-allowlisted; loot
//! only where a surviving cell actually overwrites);
//! `build_end_main_island_for_fight` stamps through it
//! (generation discards the loot list -- nothing exists
//! to drop -- final overlay unchanged). REMAINDER, one
//! server site, honestly not done here (server.rs is
//! another lane's file): `stamp_end_podium` still stamps
//! unconditionally via the drop-in re-exports. Server
//! lane recipe, that fn only: make it `&mut self` (all
//! callers already are), capture `let stamp =
//! self.end_dragon_fight.podium_stamp(|x, y, z|
//! self.world.block_name(x, y, z, DIM_END))` BEFORE
//! stamping (active state is already correct at every
//! call site: death/cancel/between-fights active,
//! first-fight/re-summon inactive), capture container
//! contents at `stamp.destroyed_loot` cells before the
//! stamp overwrites them, apply `stamp.cells` in order
//! (torches by `torch_facing` -- do NOT keep the current
//! any-torch skip, a wrong-facing torch would survive),
//! then if `gamerule_bool("dotiledrops", true)` drop
//! each `destroyed_loot` entry through a destroy-loot
//! path (loot table WITHOUT the harvest/tool gate --
//! bare `block_drops(name, None)` under-drops stone/
//! ores; never drop the destroyed name directly) plus
//! the captured container contents, with partner/block-
//! entity cleanup as `break_block` does.
//! (c) end-spike server consumers -- `server.rs`
//! `spawn_end_pillar_crystals` / `regenerate_end_pillars`
//! now consume `live48::end_spike::{crystals_for_seed,
//! cells_for_seed}` (wave-5 re-grep; the deleted
//! `END_PILLARS` is gone from server.rs too); crystal
//! yaw / beam target / invulnerable are still not
//! carried (no Bedrock sink in `spawn_mob`). (d) delta
//! placed-feature attempts / heightmap / biome filtering
//! are not vanilla-modelled; the retained `roll < 0.14`
//! gate is caller calibration, Velors's shape / cavity
//! rule / rim-contents shift / RNG are what is live.
//! Pending compile + supervisor + EXBY phone test; no
//! live/vanilla claim from this lane.
//!
//! DIMENSION-CHANGE PACKET STAGGER (black-screen rule, do not
//! regress): a dimension change is a join in miniature. The phone
//! client black-screened when removals + ChangeDimension +
//! StopSound, chunk publisher + LevelChunks, spawn ack, own-skin
//! PlayerList (~19KB), other players, item actors and mob
//! visibility all landed in ONE tick (EXBY 0.7.1 End report).
//! The plan lives in `packets::dimension_change_plan` and is
//! executed by `server.rs::tick_dimension_packets`:
//!   t+0s  Initial: actor removals + ChangeDimension + StopSound
//!         only -- nothing heavy in this batch.
//!   t+1s  FirstChunks: publisher update + first 9 LevelChunks,
//!         then the small spawn-ack batch (PlayerAction 14 +
//!         PLAYER_SPAWN + teleport + zero motion + SetTime).
//!         Rest of the radius streams at the normal per-tick
//!         budget; never flush the whole radius at once.
//!   t+5s  OwnPlayerList: own skin (PlayerSkin refresh).
//!   t+10s WorldActors: other players' PlayerList/AddPlayer,
//!         item actors, mob visibility.
//! (Synced 2026-12-16 to `packets::dimension_change_plan`'s
//! actual delays -- OwnPlayerList 5000ms, WorldActors 10000ms,
//! HeavyGate HEAVY_STAGGER parity; this doc previously said
//! t+3s/t+6s, which the plan never shipped. FirstChunks alone
//! may fire before t+1s on the client's loading-screen Start
//! ack; the 1s timer is the fallback.)
//! Heavy steps keep >=5s spacing from ChangeDimension even if
//! the client acks the loading screen early; a second change
//! (or respawn into another dimension) replaces the pending
//! plan, disconnect drops it, and portal ticks must not
//! re-trigger while a plan is pending. Heavy JOIN packets
//! (AvailableCommands / CreativeContent / PlayerList /
//! CraftingData) are NOT resent on dimension change -- they
//! were already staggered in after PLAYER_SPAWN at join.
//!
//! BH wave-5 caller hardening (2026-12-16, this file
//! only, no cargo in lane): the live48 delta / gateway /
//! podium / spike callers below no longer trust shape
//! blindly. Delta classification now treats every
//! non-terrain overlay cell (ores/glowstone/decor the
//! earlier decor passes stamped, unknown runtime ids)
//! as Blocked, so a delta cannot eat quartz/gold/debris
//! or structure cells; the stamp loop re-checks that
//! (own rim/contents rewrites excepted), clips to nether
//! y 0..=127 and refuses a roof origin (floor 127).
//! Podium/gateway/spike stamps are shape-allowlisted
//! (podium box, torch ring+facing, gateway 3x5x3 box
//! with a real centre cell or the whole gateway is
//! skipped, spike name set + y range) so a vendored
//! change emitting a far/unknown cell cannot stamp
//! garbage-hash blocks across the island. Local basalt
//! band vs replace_blobs/projected: SUPERSEDED in part
//! by the replace-blobs lane below -- the borrowing
//! entry removed the features.rs `'static` prerequisite
//! this paragraph originally cited, and that lane wires
//! `live48::replace_blobs` and deletes the subsurface
//! band in the SAME change (wiring alone would starve
//! the netherrack target predicate the band painted
//! over; deleting alone would leave plain netherrack
//! interiors), with the BDS gate documented there --
//! Java 75+25 tries is not a Bedrock claim.
//! SUPERSEDED (projected integrator lane below): the
//! single-column basalt branch was deleted and
//! `live48::projected` HAS a production caller
//! (`stamp_nether_basalt_column_attempts`); the
//! paragraph that follows is the pre-wiring record:
//! Projected `stepped_column_cluster` is a Java-26.3
//! shape whose Bedrock analogue (basalt_columns,
//! 5/chunk rule) has unverified parameters/predicates;
//! wiring it inside the per-column roll gate would
//! also silently change attempt frequency. Plan:
//! BDS harvest counts first, parameters recorded at
//! the call, attempt-level (not per-column) wiring,
//! delete the local branch in that same change, then
//! cargo + histogram re-pin from printed actuals +
//! EXBY phone test. Until then: the column stays,
//! labelled local, no Velors/vanilla claim for it.
//! Obsidian census test is measured-only now: it
//! prints the actual and asserts no invented range;
//! the exact obsidian pin is replayed from
//! `live48::end_spike::cells_for_seed` itself in the
//! wave-5 test (final-map count + 25 platform cells).
//!
//! Nether generation audit (2026-12-16, this file only,
//! no cargo in lane): the remaining homemade FBM/noise
//! and decor-shape pieces that have a Velors module are
//! replaced, attempt gates/heights/filters unchanged so
//! nothing is weakened -- the dead `noise3` API-compat
//! helper (zero production callers) is deleted; ore
//! veins (quartz/gold/debris) are Velors's
//! `minecraft:ore` blob (`features::ore_blob_cells`)
//! instead of the random-box scatter, same vein
//! counts/sizes/y ranges/netherrack + debris air-touch
//! filters; twisting-vine, weeping-vine and both basalt
//! pillar/column loops are Velors's
//! `minecraft:block_column` via live48
//! (`stamp_nether_column`), same roll gates and height
//! ranges (air-only columns shift the layer +1 and cap
//! the stamp at the old maximum, compensating Velors's
//! past-the-tip scan so no column shortens). Already
//! Velors before this lane: density terrain, biome
//! climate, surface depth, huge fungus, delta. Honest
//! remainders with NO available Velors module wired
//! here, still local and labelled as such at their
//! sites: soul-valley fossil ribcage + bone/fire
//! patches (Velors
//! `fossil` needs template/structure config not in
//! repo), lava-fall column (Velors `spring_feature`
//! places one source cell, swapping it in would delete
//! the fall), projected stepped columns (the
//! basalt-delta band + replace-blobs remainder is
//! superseded by the replace-blobs lane below),
//! hash-speckle shore/blob patches and bedrock
//! gradients in `nether_terrain_name_solid` (per-block
//! material function; no blob-stamp entry point), and
//! fortress/bastion/ruined-portal builders below
//! (template stamps, no Bedrock-shaped Velors
//! structure entry). Pending compile + supervisor +
//! EXBY phone test; no live/vanilla claim from this
//! lane. TEST COUNT 20 -> 21 by `#[test]` grep (the
//! wave-5 header below said 19; the file already had
//! 20 before this lane -- one added pin,
//! `bh_nether_velors_ore_and_columns`; none removed).
//!
//! Nether lane 3 (2026-12-16, this file only, no
//! cargo in lane): the glowstone remainder above is
//! closed -- the local 3x3x(1..=3) p=0.45 ceiling
//! patch loop in `nether_decorate` is deleted and
//! each cluster attempt now runs Velors's
//! `random_neighbor_spread` through features.rs
//! `velors_glowstone_cluster_cells_in` (the
//! `glowstone_blob` dispatcher arm, nether bounds
//! 0..=127) via `stamp_nether_glowstone_cluster`,
//! reading real terrain + stamped overlay and
//! stamp-re-checking name/box/y/air/overlay. Nothing
//! weakened: the cluster-count gate (30% none /
//! 59.5% one / 10.5% two), in-chunk origin column
//! and air-only stamp are the old loop's, and
//! vanilla's empty-above-origin guard is fed the
//! real world, not a lied-about air cell -- so the
//! seed origin is ceiling-2 (ceiling-1 always
//! rejects, capped by the ceiling) and the cluster
//! top sits one cell below the ceiling underside
//! where the local patch touched it. Density moves
//! UP, honestly: one Velors cluster is ~30 cells
//! in open air (1500 attempts, +-7 x/z, -11..=0 y,
//! exactly-one-neighbour) vs ~8 expected for the
//! local patch the BDS 6.4/chunk calibration was
//! fit to, at the same 0.805 clusters/chunk gate.
//! The census assert `glowstone < 20/chunk` is left
//! exactly as it was -- not weakened to absorb
//! this; supervisor cargo must print the actual
//! and either re-pin from it or recalibrate the
//! gate from a BDS diff (vanilla placed counts are
//! the caller's, per the features.rs ledger), then
//! EXBY phone test. No live/vanilla claim from
//! this lane. TEST COUNT 21 -> 22 actual tests
//! (one added pin,
//! `bh_nether_velors_glowstone_ceiling_cluster`;
//! none removed; a raw test-attribute grep reads
//! 24 because this header and the audit header
//! above mention the attribute in prose).
//!
//! Biome caller-swap lane (2026-12-16, this file only, no
//! cargo in lane): the two swaps `biome_params` owed this
//! file are done. (1) `nether_biome_at`'s local f64
//! Euclidean nearest-point loop and its `NETHER_BIOME_POINTS`
//! table are deleted; the sampled Velors temperature/
//! vegetation pair now searches through
//! `live48::biome::BedrockBiomeSource::nether()`
//! (Velors `MultiNoiseBiomeSource` over the same five vanilla
//! points, quantized fitness, previous-result ties). A
//! FRESH searcher per cache miss, per biome_params'
//! guidance: this path is random-access cached by quart,
//! not a generation walk, so no tie state is carried
//! between unrelated columns. Winner set/ids unchanged
//! (8/178/179/180/181); exact-tie columns may now resolve
//! by quantized distance instead of first-in-list -- that
//! is the vanilla semantics, not a weakening. (2) End
//! chunk generation no longer writes the bare
//! `BIOME_THE_END` constant: once per End chunk (centre
//! column; erosion is read at chunk centre, and the
//! Bedrock id is column-invariant, so per-column calls
//! would only rebuild the sampler 256x for the same id)
//! it calls `end_biome_diagnostic`, which routes through
//! `live48::biome_source::end_biome_diagnostic_for_seed`
//! (Velors `EndBiomeSource` + candidate erosion sampler)
//! and
//! exposes the five-way Java variant for diagnostics;
//! the wire id written to every column is still 9, and
//! an entry error falls back to that same 9 rather than
//! failing chunk generation over a diagnostic (the
//! variant itself is never fabricated -- the pub fn
//! returns the `Result` untouched). Erosion identity
//! with the vanilla router slot stays UNPROVEN
//! (`VANILLA_END_EROSION_IDENTITY_PROVEN` is `false` in
//! biome_params); no vanilla End-biome claim. (3) The
//! dimension-change stagger doc above is synced to the
//! plan's real t+5s/t+10s heavy steps. Pending compile +
//! supervisor + EXBY phone test; no live/vanilla claim
//! from this lane. TEST COUNT 22 -> 23 actual tests (one
//! added pin, `bh_biome_caller_swaps_nether_searcher_
//! end_seed_entry`; none removed or weakened).
//!
//! Replace-blobs lane (2026-12-16, this file only, no
//! cargo in lane): `live48::replace_blobs` now has a
//! production caller and the local basalt-delta
//! subsurface band is deleted in the SAME change, as
//! the wave-5 plan required -- neither half alone is
//! landable (band paints delta interiors basalt /
//! blackstone, starving the `minecraft:netherrack`
//! target predicate; deleting alone leaves plain
//! netherrack interiors). `nether_decorate`, after the
//! ore loop and before glowstone/surface rolls, runs
//! Velors's `ReplaceBlobsFeature::place` (vendored,
//! via live48 borrowing stamps over the features.rs
//! wrapper) per kind/try: in-chunk origin, origin
//! column gated on basalt deltas, predicate exactly
//! terrain == `kind.target_name()` (netherrack) and
//! overlay-unoccupied (terrain half cached across
//! tries, occupancy re-checked fresh -- caching the
//! whole answer across tries would re-target cells an
//! earlier blob stamped), collect -> stamp -> next
//! try interleaved, stamp gated on
//! `in_stamp_bounds(bounds)` (x/z half-open + nether
//! y 0..=127; `dim_put` alone accepts y to 255) plus a
//! fresh occupancy re-check. The whole loop is gated
//! on the chunk containing a delta column, confining
//! the decor-stream shift (origin draws + legacy
//! seeds) to delta chunks; non-delta chunks draw
//! nothing and their later rolls are unmoved. Kept,
//! deliberately: the delta surface magma/blackstone/
//! basalt depth rule (material rule, not a blob), the
//! blackstone hash 607 (separate Bedrock ore-blob
//! analogue; no biome guard, so after band deletion it
//! also fires inside deltas and its cells are not blob
//! targets), the gravel hash 608 (biome-guarded away
//! from deltas), hidden lava, and the single basalt
//! column (projected row, own BDS gate). Delta
//! subsurface now falls through to those rules and
//! plain netherrack -- the blob target. Spill, stated
//! plainly: `bounds` is the decor margin
//! (chunk +-6), so shells reach up to 6 cells into
//! neighbour chunks through the 3x3 decor merge; only
//! the extreme 7th cell is clipped and lost, a border
//! cell can be stamped by two neighbours' blobs (merge
//! order decides), biome spill is NOT clipped per cell
//! (origin-gated, as vanilla), and later decor (delta
//! feature, basalt column) may overwrite blob cells.
//! BDS GATE, still open and not waived by wiring: try
//! counts (basalt 75 / blackstone 25 per chunk, radius
//! 3..=7 per axis, origin y 0..=127) are Java
//! placed-feature data, NOT Bedrock-verified -- no BDS
//! basalt-deltas origin diff in this tree pins them,
//! and Bedrock may not roll the Java feature at all.
//! Acceptance owed, in order: supervisor cargo (this
//! lane ran none) with census actuals printed -- the
//! blackstone <450 / <600 per-chunk census asserts are
//! left exactly as they were, not weakened to absorb
//! blob counts; re-pin only from printed actuals, and
//! if actuals blow past BDS-plausible counts that is
//! the gate failing, not a bound to relax -- then a
//! BDS basalt-deltas origin diff (basalt/blackstone
//! per chunk, ratio, depth distribution; if Bedrock
//! does not roll blobs, the honest outcome is the
//! reverse change: restore the band, delete the
//! live48 file + wrapper), then EXBY phone test in
//! basalt deltas. Until then no vanilla /
//! phone-verified claim for basalt-deltas interiors.
//! TEST COUNT 23 -> 24 actual tests (one added pin,
//! `bh_replace_blobs_wired_band_deleted`; the wave-5
//! test is renamed `bh_wave5_caller_hardening` and its
//! band pin deleted with the band -- a pin of deleted
//! local behaviour, not a weakened assert; no other
//! test removed or weakened).
//!
//! Simple-block + chorus-swap lane (2026-12-16, this
//! file only, no cargo in lane): (1) single-cell nether
//! ground cover -- crimson/warped fungus + roots,
//! nether sprouts, soul fire, brown/red mushroom and
//! the wastes fire-patch cells -- no longer stamps via
//! unconditional local `dim_put`; each attempt runs
//! Velors's `minecraft:simple_block` through
//! `stamp_nether_simple_block` (features dispatcher,
//! nether bounds/sea level/seed), so Velors's
//! survival + replaceable checks decide: floating
//! fire-patch cells over a lower neighbour floor and
//! stamps over earlier decor are now rejected, where
//! the local stamp placed/overwrote them. Roll gates,
//! block choices and attempt positions are the old
//! loop's, unchanged; the per-stamp legacy seeding
//! shifts later decor rolls in the chunk (attempt
//! counts do not move). Kept local, honestly: fossil
//! ribcage + bone line (no Velors fossil entry),
//! wastes magma shore cell (terrain replacement at
//! the floor cell, not an air stamp -- simple_block
//! would reject it), lava-fall column (spring places
//! one source cell and nether has no fluid-tick drain
//! at generation), hash-speckle shore/blob patches +
//! bedrock gradients (per-block material function),
//! projected basalt column (own BDS gate, wave-5
//! plan), fortress/bastion/ruined-portal/end-city
//! template builders. (2) Chorus swaps to
//! `features::velors_chorus_cells_in` (End bounds
//! 0..=255) and the local minimal synthetic registry
//! (~74 states) + FeatureWorld adapter are deleted --
//! `veg_tags` binds `supports_chorus_plant` /
//! `supports_chorus_flower`, removing the stated
//! reason they existed. Attempt count/gate, occupied-
//! reads-as-end-stone snapshot, decor-stream seeding
//! and Bedrock name collapse are unchanged; stamp is
//! now shape-allowlisted (plant/flower, branch reach
//! < 8, at/above root, terrain air, no overlay cell)
//! and decode errors log once instead of the old bare
//! return. Pending compile + supervisor + EXBY phone
//! test; no live/vanilla claim from this lane. TEST
//! COUNT 24 -> 25 actual tests (one added pin,
//! `bh_nether_simple_block_and_chorus_swap`; none
//! removed or weakened -- the existing chorus shape
//! asserts now run against the swapped path).
//!
//! Bedrock-gradient lane (2026-12-16, this file only, no
//! cargo in lane): the nether bedrock floor/roof hash
//! gradients (salts 601/602 in `nether_terrain_name_solid`)
//! are deleted; bedrock is now Velors's
//! `minecraft:vertical_gradient` material condition
//! evaluated live through `MaterialConditions` (the same
//! entry `worldgen.rs` uses for overworld bedrock/deepslate),
//! root positional factory from the world seed, named
//! streams `minecraft:bedrock_floor` /
//! `minecraft:bedrock_roof`. Anchors are Bedrock
//! calibration, not the Java datapack's (worldgen
//! precedent): the floor ORs the 0..5 gradient with a
//! -3..5 shoulder gradient on a `velors:` stream, which
//! reproduces the deleted hash ladder's per-layer
//! probabilities EXACTLY (y0 1, y1 .90, y2 .75, y3 .55,
//! y4 .30, y5 0; BDS-measured ~3.5/col -- a single linear
//! gradient cannot hit those four points, and 0..5 alone
//! would weaken the floor to 3.0/col); the roof is
//! `Not(gradient 122..127)`, preserving the ~3.0/col total
//! exactly with per-layer .20/.40/.60/.80 at y123..126
//! where the hash ladder had .15/.35/.65/.85 (stated, not
//! hidden; BDS diff owed for the layer split). The other
//! stand-ins were re-checked this lane and stay, blockers
//! unchanged and now sourced: soul-valley fossil (Velors
//! `nether_fossil` piece needs `StructureResources`
//! templates `minecraft:nether_fossils/fossil_1..14`, which
//! are NOT in the embedded template blobs -- only overworld
//! `fossil/skull_*`/`spine_*` are; the BDS rule on disk,
//! 1 iteration scatter 2/6 y0..124, cannot stamp without
//! them), lava fall (Velors `spring_feature` via live48
//! places one source cell and the nether path has no
//! fluid-tick drain, so swapping deletes the fall),
//! projected basalt column (BDS engine parameters still
//! unknown, wave-5 plan), gravel/blackstone/shore
//! hash-speckle (per-block material function, no blob
//! entry at this site). Pending compile + supervisor +
//! EXBY phone test; no live/vanilla claim from this lane.
//! TEST COUNT 25 -> 26 actual tests (one added pin,
//! `bh_nether_bedrock_vertical_gradient`; none removed
//! or weakened).
//!
//! Soul-sand underground lane (2026-12-16, this file
//! only, no cargo in lane): BDS 1.21.50.10's
//! `nether_soul_sand_underground` feature (rule +
//! ore_feature JSON on disk in tools/bds-compare:
//! underground_pass, soulsand_valley tag, 12
//! iterations/chunk, x/z extent [0,16], y uniform
//! [0,32], count 12, places soul_sand replacing
//! netherrack only) had NO implementation in this
//! file -- soul sand was surface-rule only. It now
//! runs in `nether_decorate` after the quartz/gold/
//! debris ore loop, vein shape from Velors's
//! `minecraft:ore` blob (`features::ore_blob_cells`,
//! size = BDS count 12), origin-column biome filter,
//! stamps gated on terrain exactly netherrack (the
//! may_replace set) + unoccupied overlay, chunk-level
//! soul-valley guard confining the decor-stream shift
//! to soul chunks (replace-blobs precedent; quartz
//! loop is upstream of the shift). Boundary readings
//! stated at the site: extent [0,16] = 16 in-chunk
//! columns, blob spill not clipped per cell. Nothing
//! deleted, no census bound touched (no soul_sand
//! assert exists; glowstone/surface rolls in soul
//! chunks shift with the stream, counts do not).
//! Re-checked and still blocked, unchanged: projected
//! basalt columns (engine parameters unknown, BDS
//! harvest owed), fossil templates absent, lava-fall
//! spring drain absent in nether, gravel/blackstone/
//! shore hash-speckle (per-block material function).
//! Pending compile + supervisor + EXBY phone test;
//! no live/vanilla claim from this lane. TEST COUNT
//! 26 -> 27 actual tests (one added pin,
//! `bh_nether_soul_sand_underground_ore`; none
//! removed or weakened).
//!
//! Cross-biome scatter lane (2026-12-16, this file
//! only, no cargo in lane): two BDS feature rules on
//! disk (tools/bds-compare/bds/definitions) had no
//! implementation here -- crimson roots in the soul
//! sand valley (1 iteration/chunk, origin y uniform
//! [0, 120], scatter 64) and warped fungus in the
//! crimson forest (2 iterations, origin y [33, 120],
//! scatter 24); the surface loop only ever stamped
//! each block in its home biome. Both now run in
//! `nether_decorate` after the surface loop via
//! `stamp_nether_scatter`: origin column biome-gated,
//! gaussian scatter offsets (x/z extent [-8, 8], y
//! [-4, 4], zyx eval order -- the BDS scatter shape;
//! sigma = extent/4 is the stated interpretation,
//! Bedrock does not document it, BDS diff owed),
//! each cell landing through Velors's
//! `minecraft:simple_block` (BDS may_replace air +
//! placement rules; survivability unenforced in BDS,
//! enforced by Velors here, stated at the site).
//! Chunk-level biome guards confine the decor-stream
//! shift to soul/crimson chunks (lava-fall roll
//! shifts there, gate unchanged). Nothing deleted,
//! no census bound touched. Re-checked and still
//! blocked, unchanged: projected basalt columns
//! (BDS rule on disk -- 5 iterations, y [0, 124] --
//! but the feature body is engine-internal and the
//! wave-5 BDS harvest gate stands), fossil templates
//! absent, lava-fall spring drain absent in nether,
//! gravel/blackstone/shore hash-speckle (per-block
//! material function). Pending compile + supervisor
//! + EXBY phone test; no live/vanilla claim from
//! this lane. TEST COUNT 27 -> 28 actual tests (one
//! added pin, `bh_nether_cross_biome_scatter`; none
//! removed or weakened).
//!
//! Home-biome scatter lane (2026-12-16, this file only, no
//! cargo in lane): forest ground cover no longer comes from
//! the local 28-roll surface loop's choice branches (crimson
//! fungus/roots, warped fungus/roots/sprouts -- deleted).
//! The five BDS 1.21.50.10 home-biome rules on disk now run
//! through the same `stamp_nether_scatter` as the cross-
//! biome pair: crimson roots (80 iterations, origin y
//! [0, 120], scatter 64), crimson fungus (24, y [33, 120],
//! scatter 24), warped roots (32, y [0, 120], scatter 64),
//! nether sprouts (128, y [0, 120], scatter 64) and warped
//! fungus (20, y [33, 120], scatter 24); x/z origin extent
//! [0, 16] = the 16 in-chunk columns, as everywhere here.
//! Huge-fungus and weeping/twisting-vine roll bands in the
//! surface loop are preserved exactly (the deleted ground-
//! cover bands are now explicit no-op ranges, so vine
//! probability does not silently absorb them); only the
//! removed `rng.choice` draws and the new scatter draws
//! shift the decor stream in forest chunks, confined by
//! chunk-level biome guards (replace-blobs precedent).
//! Density moves UP, honestly, and no census bound is
//! touched to absorb it: BDS attempts (e.g. sprouts
//! 128x64 scatter draws/chunk) dwarf the old ~8 ground-
//! cover cells/chunk, most draws rejecting on origin y /
//! support -- supervisor cargo must print actuals (the
//! new pin prints per-block stamps/chunk) and a BDS forest
//! origin diff owns the final counts; if actuals blow past
//! BDS-plausible density that is the gaussian-sigma
//! interpretation (extent/4, scatter lane) failing, not a
//! bound to relax. Survivability: BDS enforces it only for
//! sprouts (`enforce_survivability_rules: false` for roots/
//! fungus, placement rules + may_replace air on); Velors
//! simple_block enforces survival for all five here, stated
//! -- a roots/fungus cell Velors rejects for support does
//! not stamp, same divergence the cross-biome lane already
//! carries. Order is after the surface loop (huge fungi
//! first, so ground cover cannot block a tree) beside the
//! cross-biome pair; vanilla surface_pass order between
//! these rules is not on disk and is not claimed. Perf:
//! `stamp_nether_scatter` now maintains the simple-block
//! occupied set across its attempts (synced after every
//! stamp, semantics identical) instead of rebuilding it
//! from the whole overlay per passing cell -- at BDS
//! attempt counts the rebuild was the dominant cost.
//! Re-checked and still blocked, unchanged: projected
//! basalt columns (BDS harvest owed), fossil templates
//! absent, lava-fall spring drain absent in nether,
//! gravel/blackstone/shore hash-speckle (per-block
//! material function). Pending compile + supervisor +
//! EXBY phone test; no live/vanilla claim from this lane.
//! TEST COUNT 28 -> 29 actual tests (one added pin,
//! `bh_nether_home_biome_scatter`; none removed or
//! weakened).
//!
//! BDS attempt-model lane (2026-12-16, this file only, no
//! cargo in lane): delta + huge-fungus attempts are no
//! longer local roll gates in the 28-roll surface loop
//! (delta `roll < 0.14` at the heightmap floor, fungus
//! `roll < 0.16/0.13` + headroom + nylium pre-check --
//! all deleted, bands kept as explicit no-ops so the
//! vine/column probabilities do not absorb them). The
//! BDS 1.21.50.10 rules on disk now drive attempts after
//! the surface loop, before ground-cover scatter (huge
//! fungi still stamp before scatter can block them):
//! `delta_feature` 50 iterations, origin x/z in-chunk,
//! y uniform [0, 124], basalt-deltas origin biome;
//! `huge_crimson_fungus_feature` /
//! `huge_warped_fungus_feature` 8 iterations each, y
//! uniform [0, 120], home-forest origin biome. Bodies
//! unchanged Velors (`live48::delta::delta_cells` via
//! the extracted `stamp_nether_delta`,
//! `nether_fungus_tree` huge_fungus). Delta takes the
//! random-y origin as drawn: its cavity check is per
//! walked cell and shelf surfaces at the drawn y pass
//! it. Fungus does NOT: Velors's valid-base-below
//! check would reject ~120 of 121 random-y origins and
//! extinguish huge fungi, so the drawn y is consumed
//! and the origin snaps to the column's cavern floor
//! + 1 (the old caller's origin; the BDS body is
//! engine-internal `_huge_*_fungus_feature`, its
//! surface scan is the stated assumption, BDS diff
//! owed). The basalt-pillar / vine-cluster rules stay
//! blocked for the same engine-body reason (their
//! block_column bodies stamp floating columns), with
//! fossil templates / lava-fall spring drain /
//! projected columns / gravel-blackstone-shore
//! hash-speckle. Fungus attempts pre-check the exact
//! valid-base read Velors would make (terrain nylium
//! at the floor, no overlay cell there -- overlay
//! reads stone to the body) so a rejecting origin
//! draws no legacy seed, as the old caller only called
//! on a valid base; the old headroom gate is gone,
//! Velors's own depth check + replaceable scan
//! decide. Delta origins are NOT pre-checked: a
//! failing origin cell does not fail the walk
//! (neighbours at the same y can pass), so
//! pre-checking would weaken it. Chunk-level biome
//! guards confine the decor-stream shift to
//! delta/forest chunks (replace-blobs precedent);
//! scatter/lava-fall rolls shift there, gates do not.
//! Density moves honestly, no census bound touched:
//! delta attempts rise 28-roll-gated to 50 but most
//! random-y origins reject on cavity, fungus attempts
//! become 8 floor-snapped per forest chunk (old mean
//! ~4.5 roll-gated at eligible columns) --
//! supervisor cargo must print the new pin's actuals
//! and a BDS delta/forest origin diff owns final
//! counts; if actuals are far under BDS that is the
//! origin-y reading failing, not a bound to relax.
//! Pending compile + supervisor + EXBY phone test; no
//! live/vanilla claim from this lane. TEST COUNT
//! 29 -> 30 actual tests (one added pin,
//! `bh_nether_bds_delta_fungus_attempts`; none removed
//! or weakened).
//!
//! Fossil attempt-model lane (2026-12-16, this file only,
//! no cargo in lane): the soul-valley fossil's invented
//! surface-loop gates (28 rolls/chunk, ribcage roll <
//! 0.03, bone line 0.16..0.19, unconditional overwrite)
//! are deleted; the BDS 1.21.50.10 rule on disk
//! (`soulsand_valley_fossil_surface_feature`: 1
//! iteration, scatter_chance 2/6, origin x/z [0, 16],
//! y uniform [0, 124], soulsand_valley, surface_pass)
//! now drives the attempt via
//! `stamp_nether_fossil_attempt`, beside the delta/
//! fungus attempt rules. Bands kept as explicit no-ops
//! so soul-fire (0.03..0.10) and basalt-pillar
//! (0.10..0.16) probabilities do not absorb them.
//! Drawn y reads as Velors's `nether_fossil::
//! find_floor` scan start; at/below the column's one
//! cavern floor it rejects (stated divergence). Shape
//! is STILL the local ribcage, honestly: Velors's
//! piece needs `minecraft:nether_fossils/fossil_1..14`
//! templates absent from the embedded blobs (re-grep
//! this lane: dimension/vanilla blobs carry only
//! overworld `fossil/skull_*`/`spine_*`; the BDS .nbt
//! files sit in tools/bds-compare, not shipped), and
//! the bone line is gone with the invented bands --
//! density moves DOWN to the sourced rate (<= 1/3
//! attempt/chunk vs ~0.84 ribcage + ~0.84 bone-line
//! rolls in an all-soul chunk), no census bound exists
//! for bone_block to weaken. Stamp now re-checks
//! terrain air + unoccupied overlay per rib cell.
//! Re-checked, still blocked unchanged: lava-fall
//! (spring places one source, nether has no fluid-tick
//! drain at generation -- swapping deletes the fall),
//! chorus (already Velors `velors_chorus_cells_in`,
//! simple-block lane; attempt gate 16/highlands proxy
//! has no BDS rule on disk), soul fire (already Velors
//! simple_block; no BDS soul-fire rule on disk),
//! projected basalt columns, gravel/blackstone/shore
//! hash-speckle. Also this lane: check10's 93
//! dimensions scope errors were already gone on disk
//! (mid-edit snapshot; check11 shows none of them) and
//! check11's one dimensions error -- `delta_cells`
//! E0308, features wrapper vs velors_core
//! LegacyRandom -- is fixed in `stamp_nether_delta`
//! with the identical seed draw. Pending compile +
//! supervisor + EXBY phone test; no live/vanilla claim
//! from this lane. TEST COUNT 30 -> 31 actual tests
//! (one added pin, `bh_nether_bds_fossil_attempt`;
//! none removed or weakened).
//!
//! Vine/pillar attempt-model lane (2026-12-16, this
//! file only, no cargo in lane): the last invented
//! surface-loop bands with a BDS rule on disk --
//! weeping-vine strand (crimson roll 0.45..0.55),
//! twisting-vine column (warped 0.42..0.52) and
//! basalt pillar (soul 0.10..0.16) -- are deleted;
//! the BDS 1.21.50.10 rules now drive attempts via
//! `stamp_nether_vine_pillar_attempts`, beside the
//! delta/fungus/fossil attempt rules: weeping vines
//! cluster 10 iterations, origin y uniform [0, 124],
//! crimson_forest; twisting vines cluster 5, y
//! [0, 120], warped_forest; basalt pillar
//! `Math.Random(10, 20)` iterations (read as an
//! inclusive integer draw), y [0, 124],
//! soulsand_valley. Bands kept as explicit no-ops
//! so soul-fire (0.03..0.10) keeps its exact
//! probability; crimson/warped surface-loop branches
//! now stamp nothing (their ground cover is the
//! scatter rules, huge fungus and these clusters).
//! Shapes are the existing Velors `block_column`
//! stamps unchanged (weeping strand goal roll,
//! twisting layer 2..=9 cap 8, pillar layer 3..=9
//! cap 9): the BDS bodies are engine-internal
//! (`_weeping_vines_cluster_feature` etc.), so no
//! vanilla shape claim -- only the attempt model is
//! sourced. Origin reading, stated: the drawn y
//! must land in the column's cavern air
//! (floor < y < ceiling, floor above lava, not a
//! pillar column, weeping headroom >= 6 as before)
//! or the attempt rejects; the strand/column then
//! snaps to ceiling/floor as the old caller did.
//! A scan-from-any-y body would accept more origins
//! -- BDS diff owed, density printed by the new pin
//! is the record, no census bound touched (none
//! exists for vines/basalt). One hardening: the
//! pillar stamp now stops at the first occupied
//! overlay cell instead of overwriting earlier
//! decor (fossil/fungus/glowstone) unconditionally;
//! terrain overwrite into the ceiling is unchanged.
//! Chunk-level biome guards confine the decor-stream
//! shift to crimson/warped/soul chunks (replace-
//! blobs precedent); scatter/lava-fall rolls shift
//! there, gates do not. Re-checked, still blocked
//! unchanged: basalt columns in deltas (projected,
//! BDS harvest owed -- distinct from the soul-valley
//! pillar rule wired here), fossil templates absent,
//! lava-fall spring drain absent in nether,
//! gravel/blackstone/shore hash-speckle, chorus and
//! soul-fire attempt gates (no BDS rule on disk).
//! Pending compile + supervisor + EXBY phone test;
//! no live/vanilla claim from this lane. TEST COUNT
//! 31 -> 32 actual tests (one added pin,
//! `bh_nether_bds_vine_pillar_attempts`; none
//! removed or weakened).
//!
//! Fortress fence + End diagnostic lane (2026-12-16, this
//! file only, no cargo in lane): (1) both fortress
//! bridges stamped their nether-brick fence at base+1
//! and then ran the dy 1..4 air carve over the same
//! cells, so no bridge fence ever survived (only room
//! wall fences at dy=3 did). The carve now runs before
//! the fence stamp on both bridges; the crossing still
//! opens the first bridge's fence line where the second
//! bridge joins, and rooms/doorways stamped afterwards
//! still overwrite bridge cells at the ends, as before.
//! (2) The End biome caller switches to the diagnostic
//! variant live48 pass7 prepared:
//! `end_biome_diagnostic` now returns the full
//! `EndBiomeDiagnostic` (variant + exact erosion
//! value/position/samples) from
//! `live48::biome_source::end_biome_diagnostic_for_seed`
//! instead of the `(variant, id)` tuple that dropped the
//! erosion sample, and chunk generation reduces it with
//! the explicit `bedrock_id()` the type requires --
//! wire id still 9 for every variant, bytes unchanged,
//! erosion identity still unproven, centre chunks no
//! longer construct the erosion sampler Velors would
//! not sample there. Pending compile + supervisor +
//! EXBY phone test; no live/vanilla claim from this
//! lane. TEST COUNT 32 -> 33 actual tests (one added
//! pin, `bh_fortress_bridge_fences_survive_air_carve`;
//! the biome caller-swap pin is updated in place to the
//! diagnostic fields, strengthened, none removed).
//!
//! Basalt-columns attempt-model lane (2026-12-16, this
//! file only, no cargo in lane): check11's one
//! dimensions error re-verified on disk -- log
//! `docs/logs/overnight-check11-coord.log` E0308 at
//! then-2746 (`features::LegacyRandom` fed to
//! `live48::delta::delta_cells`); current
//! `stamp_nether_delta` builds
//! `velors_core::random::LegacyRandom::new` with the
//! identical two-`next_u32` seed draw `nether_legacy`
//! uses, matching `delta.rs:477`'s parameter type --
//! fixed on disk, compile still owed (no cargo here).
//! Next Nether/End audit: of the remaining invented
//! gates (glowstone cluster count, soul-fire band,
//! wastes mushroom/fire/magma bands, lava-fall roll,
//! chorus 16/highlands proxy) none has a BDS rule on
//! disk in tools/bds-compare definitions (re-grep:
//! no glowstone/soul_fire/chorus/wastes rule), so
//! they stay stated-blocked; the one unwired BDS rule
//! is `basalt_columns_feature` (surface_pass, biome
//! tag basalt_deltas, 5 iterations, origin x/z
//! [0, 16], y uniform [0, 124]). Its invented
//! surface-loop band (roll 0.14..0.24 of 28 rolls,
//! ~2.8 attempts/chunk in an all-delta chunk) is
//! deleted; `stamp_nether_basalt_column_attempts`
//! now drives attempts beside the delta/fungus/
//! fossil/vine rules. Shape stays the existing
//! Velors `block_column` single column (layer
//! 2..=7 cap 7, local calibration): the BDS body is
//! engine-internal and vanilla's projected stepped
//! columns are NOT claimed -- only the attempt model
//! is sourced. Origin reading as the vine/pillar
//! lane: drawn y must land in cavern air (floor < y
//! < ceiling, floor above lava, not a pillar) or the
//! attempt rejects; stamp snaps to floor + 1. Density
//! moves honestly: 5 attempts with a cavern-air
//! origin gate vs ~2.8 surface-gated rolls -- the
//! new pin prints cells/chunk, no census bound
//! exists for basalt to weaken. One hardening: the
//! stamp stops at the first occupied overlay cell
//! instead of the old band's unconditional overwrite
//! (pillar precedent). Chunk-level delta guard
//! confines the decor-stream shift to delta chunks;
//! scatter/lava-fall rolls shift there, gates do
//! not. Pending compile + supervisor + EXBY phone
//! test; no live/vanilla claim from this lane. TEST
//! COUNT 33 -> 34 actual tests (one added pin,
//! `bh_nether_bds_basalt_column_attempts`; none
//! removed or weakened).
//!
//! Projected integrator lane (2026-12-16, this file
//! only, no cargo in lane): `live48::projected` now
//! has a production caller --
//! `stamp_nether_basalt_column_attempts` runs
//! Velors's stepped-column cluster
//! (`velors_basalt_columns_cells_in` +
//! `bedrock_stamp_outcome_in_bounds`, RingOnly
//! column_reach 1) at the BDS 5-attempt model above,
//! and the local `block_column` single-column
//! substitute is deleted in the same change (the
//! wave-5 projected paragraphs above are superseded
//! on wiring, not on parameters: cluster_reach
//! 1..=3 / column_count 4..=10 / height 2..=6 are a
//! local calibration recorded at the call, Bedrock's
//! values stay engine-internal until the BDS harvest
//! diff, hollow lone-column centres are the shipped
//! shape until that diff proves otherwise). Preset
//! coords, exact: origin `(x, floor + 1, z)` in the
//! drawn in-chunk column (x/z extent [0, 16], y
//! uniform [0, 124] gated to cavern air), bounds
//! 0..=127 / lava sea level; stamps clip to the
//! origin chunk `(cx*16, cz*16)..(cx*16+16,
//! cz*16+16)`, y 0..=127, below each stamped
//! cell's own column ceiling underside (`py <
//! ceiling`, basalt-clip lane — spill into a
//! lower-ceiling neighbour column cannot stamp
//! into its ceiling mass), and never overwrite
//! occupied overlay. end_gateway/end_podium/
//! end_spike/biome_source already had production
//! callers in this file (gateway cells, podium
//! placement, spike cells, End biome diagnostic);
//! no duplicate caller added. The basalt pin's
//! 7-cell cap assert is replaced by the cluster
//! footprint bound (pin of deleted local behaviour);
//! no test added/removed. Pending compile +
//! supervisor + BDS harvest + EXBY phone test; no
//! fully-live/vanilla claim from this lane.
//!
//! Ancient-city sculk order audit (2026-12-16, this
//! file only, no cargo in lane): NOT fixed here and
//! not fixable here -- ancient city + deep-dark sculk
//! patch are overworld, and this file has no sculk,
//! deep-dark or ancient-city code (re-grep: only
//! ancient_debris). Mechanism, verified on disk:
//! `worldgen::Gen::chunk_overlay` merges the 3x3
//! underground overlay (which already contains
//! `place_sculk_patch_attempts` cells) and decoration
//! FIRST, then runs the structures hook
//! (`hook.apply` -> `structures::apply_structures` ->
//! `stamp_structure_cells`, unconditional insert);
//! `build_ancient_city_rec` stamps an air-carve disc
//! (r=34, y base+2..top, base=-52) before its
//! skip-air template pieces, so the carve overwrites
//! every patch cell inside the cavern volume -- the
//! stamp deletes the patch. Vanilla order is the
//! reverse (ancient city = underground_structures
//! step, sculk_patch = underground_decoration), so
//! the patch must grow AFTER the city, reading its
//! stamped cells. Recipe for the worldgen owner
//! (structures-only preservation is NOT the fix:
//! patch cells were computed against pre-city cave
//! surfaces, so sparing them from the carve leaves
//! floating/embedded cells): split
//! `place_sculk_patch_attempts` out of the cached
//! underground overlay, run it in `chunk_overlay`
//! after `hook.apply` with its snapshot reading
//! terrain + the merged overlay (structure cells
//! included), keep attempt count/seed stream
//! identical, and pin with a test that a deep-dark
//! chunk overlapping an ancient-city start keeps
//! patch cells inside the carve disc. No dead helper
//! was added here to fake the fix. TEST COUNT
//! unchanged by this audit note (34 actual tests).
//!
//! Capped-ceiling lane (2026-12-16, this file only, no
//! cargo in lane): next Nether/End audit against the
//! BDS definitions on disk. Every nether/end feature
//! rule there is already wired (delta, huge fungus,
//! fossil, vine clusters, basalt pillar/columns,
//! scatter pair + home five, soul-sand underground;
//! no glowstone/soul-fire/chorus/wastes rule exists),
//! but the two `minecraft:capped_surface` biomes --
//! soulsand_valley (floor + ceiling [soul_sand,
//! soul_soil], beach gravel) and basalt_deltas (floor
//! [basalt, blackstone], ceiling [basalt] only) --
//! only ever painted their FLOOR here: the terrain
//! rule keyed on the exposed top face, so every
//! ceiling underside in those biomes fell through to
//! subsurface netherrack / gravel / blackstone hash.
//! `nether_terrain_name_solid` now also takes the
//! below-solid fact (point API and chunk grid both
//! supply it, so they cannot disagree) and paints a
//! solid cell whose below neighbour is open with the
//! BDS ceiling material: basalt exactly in deltas
//! (the floor's blackstone/magma bands do NOT apply
//! to the ceiling -- that distinction is the BDS
//! definition), soul sand/soil in the valley by the
//! same Velors surface-depth band the floor uses
//! (stated interpretation; BDS lists both materials
//! for both faces, its selection noise is not on
//! disk). Order is after the top-face and shore
//! rules, so every previously painted cell keeps its
//! exact material; only former subsurface fallthrough
//! cells change, and no other biome is touched (hell/
//! crimson/warped are surface_parameters, not capped
//! -- their adjustment patches stay as they were).
//! Side effects, honest: ceiling cells are no longer
//! netherrack, so ore/replace-blob targets shrink by
//! the underside layer in capped biomes; no census
//! bound is touched. Re-checked, still blocked
//! unchanged: glowstone count, soul-fire band, wastes
//! mushroom/fire/magma bands, lava-fall roll, chorus
//! proxy (no BDS rule on disk for any), fossil
//! templates, gravel/blackstone/shore hash-speckle.
//! Pending compile + supervisor + EXBY phone test;
//! no live/vanilla claim from this lane. TEST COUNT
//! 34 -> 35 actual tests (one added pin,
//! `bh_nether_bds_capped_ceiling_materials`; none
//! removed or weakened).
//!
//! Crimson wart-floor lane (2026-12-16, this file
//! only, no cargo in lane): recon2 zero-delta
//! snapshot re-verified stable before editing (same
//! sha256 across checks, mtime 03:44 UTC while
//! sibling lanes kept moving; compile still owed,
//! not run here). Next audit against the BDS biome
//! definitions on disk: crimson_forest carries a
//! `minecraft:surface_material_adjustments` entry
//! painting top/sea-floor material
//! `minecraft:nether_wart_block` at noise_range
//! [-0.75, -0.5], but terrain here never painted
//! wart block at all (only huge-fungus caps in the
//! overlay), so crimson floors were nylium/
//! netherrack only. The exposed crimson top face
//! now paints wart block when Velors's
//! `surface_secondary` noise (already constructed
//! in `velors_material_surface`, previously read
//! only through the bedrock-gradient queries) lies
//! in that BDS range; the depth-band nylium/
//! netherrack choice is unchanged outside it, and
//! no other biome is touched (warped_forest's only
//! adjustment is netherrack, already the depth
//! band's low end). Stated interpretation, BDS
//! diff owed: BDS does not name its adjustment
//! noise or a frequency scale for this entry, so
//! the vanilla secondary surface noise at block
//! coordinates is the field and [-0.75, -0.5] is
//! taken verbatim -- patch density/size are the
//! printed test actuals, not a vanilla claim.
//! Remainder, not done here: the same adjustment's
//! sea_floor_material half (forest sea floors
//! still take the shore magma/netherrack rule),
//! hell's gravel/soul-sand shore adjustments
//! (height sea_level-3..+2; the BDS origin census
//! measured soul sand 0 there, so wiring it blind
//! could move away from measured), glowstone
//! count, soul-fire band, wastes bands, lava-fall
//! roll, chorus proxy, fossil templates,
//! gravel/blackstone/shore hash-speckle. Side
//! effect, honest: wart floor cells are not
//! nylium, so huge-fungus valid-base and scatter
//! support reject there, as vanilla support rules
//! would. Pending compile + supervisor + EXBY
//! phone test; no live/vanilla claim from this
//! lane. TEST COUNT 35 -> 36 actual tests (one
//! added pin, `bh_nether_bds_crimson_wart_floor_
//! patches`; none removed or weakened).
//!
//! Forest surface-adjustments lane (2026-12-16,
//! this file only, no cargo in lane): snapshot
//! re-verified stable before editing (9041 lines,
//! sha256 a67b8ad7...c91e48 across checks, mtime
//! 04:23 UTC; wart-floor lane's compile still
//! owed, not run here). Next audit of the BDS
//! biome definitions on disk
//! (tools/bds-compare/bds/definitions/biomes/:
//! crimson_forest, warped_forest, hell,
//! soulsand_valley, basalt_deltas, the_end --
//! the whole Nether/End set) found the wart lane
//! had read only half the forest table:
//! crimson_forest AND warped_forest each carry a
//! first adjustment, top+sea_floor netherrack at
//! noise_range [0.4, 1.0] with
//! noise_frequency_scale 0.1, and crimson's wart
//! adjustment also names sea_floor_material.
//! Neither was painted: top faces in [0.4, 1.0]
//! took depth-band nylium (the wart lane's
//! "already the depth band's low end" was wrong
//! for warped at depth >= 2), and forest sea
//! floors in the y24..31 shore band took the
//! magma/netherrack hash instead of BDS
//! sea_floor_depth 1 / sea_floor_material
//! crimson|warped nylium under the adjustments.
//! Both now paint from the same Velors
//! surface_secondary field and verbatim ranges
//! as the wart entry (stated interpretation,
//! BDS-diff owed: BDS names neither its
//! adjustment noise nor how 0.1 scales it, so
//! the scale is recorded, not applied; patch
//! density is the printed test actual, not a
//! vanilla claim). No other biome touched:
//! hell/soul/basalt/end definitions re-read and
//! left as their lanes left them (hell gravel/
//! soul-sand shore adjustments still not wired
//! -- BDS origin census measured soul sand 0;
//! capped soul/basalt and the_end_surface have
//! no further material table on disk).
//! Remainder, honest: forest sea floors below
//! the y24 shore band still fall through to
//! subsurface rules, hell adjustments,
//! glowstone count, soul-fire band, wastes
//! bands, lava-fall roll, chorus proxy, fossil
//! templates, gravel/blackstone/shore
//! hash-speckle. Side effect: [0.4, 1.0] top
//! cells are netherrack, not nylium, so
//! huge-fungus valid-base/scatter support
//! reject there, as vanilla support would.
//! Pending compile + supervisor + EXBY phone
//! test; no live/vanilla claim from this lane.
//! TEST COUNT 36 -> 37 actual tests (one added
//! pin, `bh_nether_bds_forest_surface_
//! adjustments`; none removed or weakened).
//!
//! Deep forest sea-floor lane (2026-12-16, this
//! file only, no cargo in lane): snapshot
//! re-verified stable before editing (9234 lines,
//! sha256 5ff31daa...a803 across checks, mtime
//! 04:30 UTC; forest-adjustments compile still
//! owed, not run here). Next audit of the BDS
//! biome definitions on disk: crimson/warped
//! `sea_floor_depth 1` has no height floor in
//! the definition, but the forest sea-floor
//! branch sat inside the local `y >= 24` shore
//! band, so an exposed forest cell under lava
//! below y24 fell through to the subsurface
//! gravel/blackstone hashes / netherrack. The
//! forest branch now runs at any sea-floor
//! depth (the y>=32 top-face branch already
//! returned, so this is y<=31 under lava);
//! non-forest shore hash keeps its exact
//! y24..31 band and every other fallthrough
//! is untouched. Same secondary-field reading
//! and verbatim ranges as the forest-
//! adjustments lane (BDS-diff owed, scale 0.1
//! recorded not applied). Remainder, honest:
//! hell gravel/soul-sand shore adjustments
//! (census soul sand 0, still not wired blind),
//! capped beach gravel height semantics,
//! glowstone count, soul-fire band, wastes
//! bands, lava-fall roll, chorus proxy, fossil
//! templates, gravel/blackstone/shore
//! hash-speckle. Pending compile + supervisor
//! + EXBY phone test; no live/vanilla claim
//! from this lane. TEST COUNT 37 -> 38 actual
//! tests (one added pin,
//! `bh_nether_bds_deep_forest_sea_floor`; none
//! removed or weakened).
//!
//! Hell shore-adjustments lane (2026-12-16, this
//! file only, no cargo in lane): snapshot
//! re-verified stable before editing (9342 lines,
//! sha256 a415f7ba...4619 across checks, mtime
//! 04:35 UTC; deep-forest compile still owed,
//! not run here). Next audit of the BDS biome
//! definitions on disk: hell (nether wastes)
//! carries two `minecraft:surface_material_
//! adjustments` entries neither painted here --
//! top+sea_floor gravel at noise_range
//! [-1.0, -0.4] and top+mid+sea_floor soul_sand
//! at [0.4, 1.0], both height_range
//! [sea_level - 3, sea_level + 2] with
//! noise_frequency_scale 0.03125; exposed hell
//! cells in that band took the local gravel/
//! magma shore hash instead (top y32..36, sea
//! floor y24..31), so soul sand never painted
//! in the wastes at all. Exposed hell cells at
//! y29..=34 (vanilla sea level 32, header top)
//! now paint the BDS adjustment on the same
//! Velors surface_secondary field and verbatim
//! ranges as the forest lanes (stated
//! interpretation, BDS-diff owed: BDS names
//! neither its adjustment noise nor how
//! 0.03125 scales it, so the scale is recorded,
//! not applied; patch density is the printed
//! test actual, not a vanilla claim), and
//! netherrack outside both ranges (hell's BDS
//! top/sea_floor material). The earlier
//! deferral cited the BDS origin census soul
//! sand 0 -- that census is 49% warped forest
//! at the origin (census test header), so it
//! does not measure hell shore cells and does
//! not override the definition on disk; the
//! census gravel bound is untouched (buried
//! gravel hash 608 still runs). Bounded,
//! honest remainder: cells outside y29..=34
//! keep the exact local shore hash (y35..36
//! top, y24..28 sea floor), hell's
//! sea_floor_depth 7 and the soul adjustment's
//! mid_material half need column depth this
//! per-cell entry does not carry, capped beach
//! gravel height semantics, glowstone count,
//! soul-fire band, wastes bands, lava-fall
//! roll, chorus proxy, fossil templates,
//! gravel/blackstone/shore hash-speckle.
//! Pending compile + supervisor + EXBY phone
//! test; no live/vanilla claim from this lane.
//! TEST COUNT 38 -> 39 actual tests (one added
//! pin, `bh_nether_bds_hell_shore_adjustments`;
//! none removed or weakened).
//!
//! Hell sea-floor-depth lane (2026-12-16, this
//! file only, no cargo in lane): snapshot
//! re-verified stable before editing (9490 lines,
//! sha256 c65a2bb2...d240 across checks, mtime
//! 04:43 UTC; hell shore compile still owed, not
//! run here). Next remainder from the hell lane:
//! BDS hell surface_parameters sea_floor_depth 7
//! (forest depth 1 painted exactly the exposed
//! cell, so 7 is the exposed sea-floor cell plus
//! six below), but only the exposed cell painted
//! the adjustment -- layers under a hell sea
//! floor fell through to subsurface hashes /
//! netherrack. The solid-facts entry now also
//! takes the consecutive solid run above the
//! cell (point API from the shared density grid,
//! chunk fill from its grid, so they cannot
//! disagree; capped at 7, only 1..=6 can be
//! inside the depth). A hell cell 1..=6 below
//! an exposed sea-floor surface at y29..=30
//! (the adjustments' height band under the
//! lava; a y31 surface is shoreline top face,
//! its below-layers are the mid remainder, not
//! sea floor) now paints the same adjustment
//! as its surface: gravel [-1.0, -0.4], soul
//! sand [0.4, 1.0], same stated secondary-field
//! reading, scale 0.03125 recorded not applied,
//! BDS-diff owed. Outside both ranges the base
//! sea_floor_material is netherrack, already
//! the fallthrough, so hashes there are
//! untouched; adjusted cells are not netherrack,
//! so blob hashes correctly stop there. No
//! other biome touched (forest depth 1 already
//! exact; capped biomes carry no sea_floor_
//! depth on disk). Remainder, honest: hell
//! soul mid_material below y31..=34 top faces,
//! capped beach gravel height semantics,
//! glowstone count, soul-fire band, wastes
//! bands, lava-fall roll, chorus proxy, fossil
//! templates, gravel/blackstone/shore
//! hash-speckle. Pending compile + supervisor
//! + EXBY phone test; no live/vanilla claim
//! from this lane. TEST COUNT 39 -> 40 actual
//! tests (one added pin,
//! `bh_nether_bds_hell_sea_floor_depth`; none
//! removed or weakened).
//!
//! Hell soul mid-material lane (2026-12-16, this
//! file only, no cargo in lane): snapshot
//! re-verified stable before editing (9650 lines,
//! sha256 e2cf2c7a...c102 across checks, mtime
//! 04:50 UTC; hell sea-floor compile still owed,
//! not run here). Census of every adjustment in
//! the BDS nether/end biome definitions on disk:
//! crimson/warped adjustments name top+sea_floor
//! only (both wired), capped soulsand/basalt
//! carry no adjustments, the_end carries no
//! material table, and hell's gravel adjustment
//! names top+sea_floor only -- the sole unwired
//! adjustment material left is hell's soul_sand
//! `mid_material` ([0.4, 1.0], height_range
//! sea_level-3..+2, noise_frequency_scale
//! 0.03125). The cell directly below an exposed
//! hell top face at y31..=34 (above_run 1, so the
//! cell above the run is open; y31 is the
//! shoreline top face, y29..=30 surfaces are sea
//! floor and already paint soul through the
//! sea_floor_depth branch) now paints soul_sand
//! in that range, same stated secondary-field
//! reading, scale recorded not applied,
//! BDS-diff owed. Declared limit, not invented:
//! the definition on disk gives no mid-layer
//! thickness, so only the single layer directly
//! below the surface is transcribed; if the BDS
//! engine paints mid deeper, runs >= 2 are the
//! remainder a BDS diff must measure, and they
//! keep their exact fallthrough here. No gravel
//! mid (that adjustment names none), no other
//! biome touched, capped beach gravel height
//! semantics still unwired (no height on disk).
//! Side effect: that layer is no longer
//! netherrack, so blob hashes stop there.
//! Pending compile + supervisor + EXBY phone
//! test; no live/vanilla claim from this lane.
//! TEST COUNT 40 -> 41 actual tests (one added
//! pin, `bh_nether_bds_hell_soul_mid_material`;
//! none removed or weakened).
//!
//! Capped beach-material census lane (2026-12-16,
//! this file only, no cargo in lane): snapshot
//! re-verified stable before editing (9786 lines,
//! sha256 868826db...64bb3e across checks, mtime
//! 05:02 UTC; hell soul mid compile still owed,
//! not run here). Next cluster was the sole
//! unwired capped material, soulsand_valley's
//! `beach_material: minecraft:gravel`; this lane
//! census-proves the blocker instead of wiring
//! it. Census of all 87 BDS biome definitions
//! on disk (tools/bds-compare/bds/definitions/
//! biomes/): `beach_material` occurs exactly
//! once (soulsand_valley, gravel),
//! `minecraft:capped_surface` exactly twice
//! (soulsand_valley and basalt_deltas, the
//! latter with no beach field), and the_end's
//! `minecraft:the_end_surface` is `{}` -- no
//! End material table exists to transcribe.
//! The BDS binary's own component schema
//! (strings in tools/bds-compare/bds/
//! bedrock_server) lists capped_surface as
//! "Generates surface on blocks with non-solid
//! blocks above or below" with exactly five
//! fields -- floor_materials, ceiling_materials,
//! sea_material, foundation_material,
//! beach_material -- and the_end_surface as
//! "Use default Minecraft End terrain
//! generation" with zero fields. That absence
//! is structural, not one file's omission: the
//! neighbouring schemas do carry their
//! parameters (surface_material_adjustments
//! lists noise_range / height_range /
//! noise_frequency_scale, surface_parameters
//! lists sea_floor_depth), so capped_surface
//! has no height band, noise range/scale or
//! thickness parameter anywhere on disk; which
//! exposed cells the engine's
//! CappedSurfaceBuilder calls beach (height
//! band vs sea adjacency vs noise) is not in
//! the definition or schema, and no soulsand
//! shoreline measurement exists in the harvest
//! output on disk. Wiring beach gravel here
//! would therefore invent the height semantics
//! outright, which this lane does not do.
//! Current state, honest and unchanged: exposed
//! soulsand top faces at y>=32 paint soul
//! sand/soil, the under-lava shore at y24..31
//! paints the local gravel/magma hash (not a
//! beach_material transcription), and buried
//! gravel hash 608 still runs -- beach gravel
//! is NOT claimed wired. Unblock recipe: a
//! targeted BDS harvest of soulsand_valley
//! shoreline chunks censusing gravel by y and
//! lava adjacency, then transcribe the
//! measured band; until then this stays a
//! declared blocker, same class as the hell
//! soul mid single-layer limit above.
//! Remainder, honest: capped beach gravel
//! (blocked as proven here), glowstone count,
//! soul-fire band, wastes bands, lava-fall
//! roll, chorus proxy, fossil templates,
//! gravel/blackstone/shore hash-speckle. No
//! behaviour change in this lane; pending
//! compile + supervisor + EXBY phone test for
//! the lanes above; no live/vanilla claim.
//! TEST COUNT unchanged, 41 actual tests
//! (extra test-attribute grep hits are this
//! header's own accounting text; none added,
//! removed or weakened -- a pin here would
//! only lock in the unwired state).
//!
//! Capped basalt floor-materials lane (2026-12-16,
//! this file only, no cargo in lane): snapshot
//! re-verified stable before editing (9857 lines,
//! sha256 c61caabd...a4f7f0e across checks, mtime
//! 05:12 UTC; capped beach census compile still
//! owed, not run here). Next audit against the BDS
//! biome definitions on disk: basalt_deltas'
//! `minecraft:capped_surface` floor_materials are
//! exactly [basalt, blackstone] (ceiling [basalt],
//! foundation netherrack, sea lava; no beach field),
//! but the exposed delta floor here painted magma
//! at Velors surface depth >= 5 -- a local band,
//! not a BDS material and not Velors's material
//! rule -- and an exposed delta cell at/under the
//! lava (y<=31) took the shore gravel/magma hash
//! (y24..31) or subsurface hashes (below y24).
//! Magma in deltas is the BDS `delta_feature` rule
//! (50 iterations, y uniform [0, 124],
//! basalt_deltas tag) stamping through Velors's
//! delta cells in the decor overlay, which is
//! unchanged; it is not a capped floor material.
//! The exposed delta floor now paints only the BDS
//! floor list at every height: blackstone at depth
//! <= 1, basalt otherwise (depth >= 5 included).
//! Stated adaptation, BDS-diff owed: BDS lists the
//! two floor materials but no selection noise on
//! disk, so the existing Velors surface-depth band
//! remains the selector, exactly as the capped
//! ceiling lane stated for soul sand/soil; no new
//! threshold is invented. Soulsand_valley's
//! under-lava gravel/magma shore is untouched (its
//! beach_material blocker above still stands), and
//! no other biome changes. Side effects, honest:
//! delta floor cells are no longer magma/gravel, so
//! delta overlay classification sees basalt/
//! blackstone terrain there; census bounds untouched
//! (supervisor cargo prints actuals; blackstone
//! <450/chunk and gravel >10/chunk re-pin only from
//! measured actuals, never relaxed blind).
//! Remainder, honest: capped beach gravel (blocked
//! as proven above), glowstone count, soul-fire
//! band, wastes bands, lava-fall roll, chorus
//! proxy, fossil templates, gravel/blackstone/
//! shore hash-speckle. Pending compile + supervisor
//! + EXBY phone test; no live/vanilla claim from
//! this lane. TEST COUNT 41 -> 42 actual tests (one
//! added pin, `bh_nether_bds_capped_basalt_floor_
//! materials`; none removed or weakened).
//!
//! Surface-parameters mid-material lane (2026-12-16,
//! this file only, no cargo in lane): snapshot
//! re-verified stable before editing (10007 lines,
//! sha256 a8254ac0...b8299 across checks; capped
//! basalt floor compile still owed, not run here).
//! Next audit of the BDS biome definitions on disk:
//! hell, crimson_forest and warped_forest each carry
//! `minecraft:surface_parameters` with
//! `mid_material: minecraft:netherrack` (and
//! foundation netherrack), but the single layer
//! directly below an exposed top face here fell
//! through to the subsurface gravel hash 608 /
//! blackstone hash 607 / hidden-lava roll, so a few
//! percent of mid cells painted gravel/blackstone/
//! lava instead of the BDS mid material. That layer
//! (above_run 1 under a top face at y32..=120, the
//! surface branch's own y<121 bound) now paints
//! netherrack in those three biomes. Precedence is
//! unchanged where a more specific rule already
//! painted it: hell's soul_sand mid adjustment
//! (y31..=34 top, [0.4, 1.0]) returns first, and
//! hell sea-floor depth layers (surface y29..=30)
//! are outside the y>=32 top-face gate. Declared
//! limit, same class as the hell soul mid lane: the
//! definitions give no mid thickness, so only the
//! single layer directly below the surface is
//! transcribed; deeper runs keep their exact
//! fallthrough (foundation is also netherrack, but
//! the buried gravel/blackstone ore-blob analogues
//! are separate features and are not deleted here).
//! Capped soulsand/basalt carry no mid_material and
//! are untouched; their foundation fallthrough and
//! the beach_material blocker stand as proven.
//! Remainder, honest: capped beach gravel (blocked),
//! glowstone count, soul-fire band, wastes bands,
//! lava-fall roll, chorus proxy, fossil templates,
//! gravel/blackstone/shore hash-speckle below the
//! mid layer. Pending compile + supervisor + EXBY
//! phone test; no live/vanilla claim from this lane.
//! TEST COUNT 42 -> 43 actual tests (one added pin,
//! `bh_nether_bds_surface_mid_material`; none
//! removed or weakened).
//!
//! Integrator stamp-gate lane (2026-12-16, this file
//! only, no cargo in lane): two caller-ready live48
//! gates replace their open-coded halves on the real
//! production paths. (1) `nether_decorate`'s replace-
//! blobs stamp loop now calls
//! `ReplaceBlobStamp::is_stampable(bounds, |pos|
//! overlay.contains_key(&pos))` -- bounds (x/z half-
//! open + nether y 0..=127) and the fresh occupancy
//! re-check in one call, short-circuit identical to
//! the deleted `in_stamp_bounds && !contains_key`
//! pair, so stamped output is unchanged. (2) The
//! End ring-gateway stamp in
//! `build_end_main_island_for_fight` now goes through
//! `live48::end_gateway::end_gateway_placement(pos,
//! None, false)` and stamps only when
//! `placement.is_stampable()` and
//! `placement.centre() == Some(pos)` (the per-cell
//! `gateway_cell_in_shape` allowlist stays): a failed,
//! partial or tampered placement now stamps nothing
//! whole, where the old centre-presence check could
//! stamp a partial cross; valid Velors placements
//! stamp cell-for-cell as before. End spike/podium
//! dimension-side gaps re-checked, nothing clear left
//! to wire here: podium already consumes
//! `end_podium_placement` + `destroyed_loot_cells` via
//! `end_fight_podium_stamp`, and spike's
//! `cells_for_configured` non-empty branch needs a
//! datapack-config sink this file does not have
//! (`cells_for_seed` already delegates through it
//! with the empty list; `in_origin_chunk` is for
//! per-chunk callers, this builder stamps the whole
//! island). Pending supervisor cargo + EXBY phone
//! test; no fully-live/vanilla claim from this lane.
//! TEST COUNT unchanged, 43 actual tests (no test
//! added, removed or weakened; existing pins cover
//! both production paths).
//!
//! Extreme-chunk lane (this file only, no cargo in
//! lane): `dimension_structure_at` and
//! `dim_chunk_overlay` now fail closed when the
//! chunk's 3x3 decor neighbourhood does not fit i32
//! block coordinates (`dim_chunk_neighbourhood_fits_i32`);
//! extreme caller-supplied chunk coords previously
//! overflowed the plain `cx * 16` centre/bounds,
//! `cx - reach` scan and `cx.abs()` gate (debug panic,
//! release wrap). Ordinary chunks unchanged. Pending
//! supervisor cargo (Codespace) + EXBY phone test; no
//! fully-live/vanilla claim from this lane. TEST COUNT
//! +1 (one added pin,
//! `bh_dim_chunk_extreme_coords_fail_closed`; none
//! removed or weakened).
//!
//! TEST COUNT 19 -> 18 (wave-3 supervisor accounting, not a
//! silent loss): the removed test was the sole-caller test of
//! the deleted `dimension_structure_records` hook (see the
//! DECISION comment on `dimension_structure_at` below). That
//! hook had no production caller -- only its own test -- and
//! was deleted intentionally so it cannot double-materialise
//! loot/spawners alongside the server block-entity scan;
//! its test went with it, since keeping it would only pin
//! dead code. No other test was removed or merged in that
//! step; the remaining 18 tests are the live-path pins.
//! Wave-5 adds one caller-hardening/basalt-band test:
//! 18 -> 19, no test removed or merged.

use crate::codec::Writer;
use crate::registry::{air_hash, registry, StateValue};
use crate::structures::{
    cached_structure_chunk, cached_structure_chunk_bounded,
    place_template,
    repair_floating_attachments, template_names, template_size,
    PlaceOpts,
};
use crate::worldgen::{
    biome_storage_into, paletted_storage_into, seed_mix, Bounds,
    ChunkData, Gen, Overlay, PyRandom,
    SeedPart, MIN_Y, PK_LEVEL_CHUNK, SUBCHUNKS,
};
use dashmap::DashMap;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Bedrock dimension ids, derived from the single owner
/// (`velors_core::dimension::Dimension`); no local numeric table.
pub const DIM_OVERWORLD: i32 =
    velors_core::dimension::Dimension::OVERWORLD_BEDROCK_ID;
pub const DIM_NETHER: i32 =
    velors_core::dimension::Dimension::NETHER_BEDROCK_ID;
pub const DIM_END: i32 = velors_core::dimension::Dimension::END_BEDROCK_ID;

pub const BIOME_HELL: i32 = 8; // nether wastes
pub const BIOME_THE_END: i32 = 9;
pub const BIOME_SOULSAND_VALLEY: i32 = 178;
pub const BIOME_CRIMSON_FOREST: i32 = 179;
pub const BIOME_WARPED_FOREST: i32 = 180;
pub const BIOME_BASALT_DELTAS: i32 = 181;
pub const NETHER_BIOMES: [i32; 5] = [
    BIOME_HELL, BIOME_SOULSAND_VALLEY, BIOME_CRIMSON_FOREST,
    BIOME_WARPED_FOREST, BIOME_BASALT_DELTAS,
];

pub const NETHER_LAVA_LEVEL: i32 = 31;
pub const END_SPAWN_PLATFORM: (i32, i32, i32) = (100, 49, 0);
/// Portal-disc Y of the exit podium: single definition in
/// the live48 Velors wrapper, re-exported so existing
/// `dimensions::END_EXIT_PORTAL_Y` callers are untouched.
pub use crate::live48::end_podium::END_EXIT_PORTAL_Y;

// The fixed wiki `END_PILLARS` table is deleted (live48
// lane): pillar layout is Velors's seed-shuffled
// `crate::live48::end_spike::spikes_for_seed(seed)`; see
// the module header for the server.rs remainder.

// ---------------------------------------------------------------------------
// Dimension facts (BH-lane9; Velors dimension_type.rs
// DimensionFacts / VANILLA table, LGPL, adapted to Bedrock
// 1.21.50: nether build height is 0..127 here, not Java's
// 0..255/logical-128; overworld -64..319, end 0..255).
//
// SERVER HOOKS (integrator, server.rs not touched by lane9):
// bed use -> `bed_explodes(dim)` (nether+end explode, power 5,
// fire), respawn anchor -> `respawn_anchor_works(dim)` (only
// nether; elsewhere explode -- block_tick::respawn_anchor_use
// already encodes this, keep both in sync), water bucket /
// ice melt -> `water_evaporates(dim)`, lava tick rate ->
// `fast_lava(dim)`, piglin/hoglin conversion gate ->
// `piglins_zombify(dim)`, nether-portal random tick ->
// `nether_portal_spawns_piglin(dim)` (overworld portals only),
// clock/weather -> `has_fixed_time(dim)`, spawn light ->
// monster_spawn_* fields. `portal_target` below already reads
// coordinate_scale + logical height from this table (wired).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimensionFacts {
    pub dim: i32,
    pub name: &'static str,
    pub min_y: i32,
    /// Highest buildable block Y (inclusive).
    pub max_y: i32,
    /// Logical height: portal creation / teleport clamp ceiling
    /// is min_y + logical_height - 1 (Velors PortalForcer).
    pub logical_height: i32,
    pub coordinate_scale: f64,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub has_fixed_time: bool,
    pub has_ender_dragon_fight: bool,
    pub ambient_light: f32,
    /// (min, max) monster spawn light level provider.
    pub monster_spawn_light: (i32, i32),
    pub monster_spawn_block_light_limit: i32,
    pub water_evaporates: bool,
    pub fast_lava: bool,
    pub respawn_anchor_works: bool,
    pub bed_explodes: bool,
    pub nether_portal_spawns_piglin: bool,
    pub piglins_zombify: bool,
    pub snow_golem_melts: bool,
    pub can_start_raid: bool,
    pub infiniburn: &'static str,
    /// Velors Skybox: "none" / "overworld" / "end".
    pub skybox: &'static str,
    /// Velors CardinalLight: "default" / "nether".
    pub cardinal_light: &'static str,
    pub sky_light_level: f32,
    pub cloud_height: f32,
    /// 0 = no clouds in this dimension, 0.8 overworld.
    pub cloud_color_alpha: f32,
    /// Velors BedRule tests: "always"/"when_dark"/"never";
    /// evaluate with `bed_can_sleep` / `bed_can_set_spawn`.
    pub bed_can_sleep_rule: &'static str,
    pub bed_can_set_spawn_rule: &'static str,
    pub bed_destroy_on_leave: bool,
}

/// Velors vanilla dimension-type facts for a Bedrock dimension
/// id (direct call; unknown ids fall back to the overworld, as
/// before). Bedrock adaptation lives in [`dimension_facts`].
fn velors_dimension_facts(dim: i32)
    -> &'static velors_world::dimension_type::DimensionFacts
{
    // Single owner: velors-gameplay `dim::Dim` resolves the
    // Bedrock id to its dimension; unknown ids report overworld.
    let name = velors_gameplay::dim::Dim::from_bedrock_id(dim)
        .unwrap_or(velors_gameplay::dim::Dim::Overworld)
        .id();
    velors_world::dimension_type::DimensionFacts::vanilla(name)
        .expect("vanilla dimension type")
}

pub fn dimension_facts(dim: i32) -> DimensionFacts {
    // BH-laneK: every shared fact comes from Velors's vanilla
    // dimension-type table; only the Bedrock deltas are local:
    // nether build height 0..127 (Java type height is 256,
    // logical 128 in both), raids never start in the End
    // (Velors's End type inherits the overworld raid flag),
    // bed explosion is Velors's bed-rule `destroy_on_use`, and
    // name/infiniburn are narrowed to the `&'static str` surface
    // this module already exposes. Unknown ids report the
    // overworld, exactly as the old table did.
    let h = velors_dimension_facts(dim);
    let dimension = velors_gameplay::dim::Dim::from_bedrock_id(dim)
        .unwrap_or(velors_gameplay::dim::Dim::Overworld);
    let dim = dimension.bedrock_id().expect("vanilla dimension");
    let name = dimension.id();
    let infiniburn = match dim {
        DIM_NETHER => "#minecraft:infiniburn_nether",
        DIM_END => "#minecraft:infiniburn_end",
        _ => "#minecraft:infiniburn_overworld",
    };
    debug_assert_eq!(h.id, name);
    debug_assert_eq!(h.infiniburn, infiniburn);
    let max_y = if dim == DIM_NETHER {
        127 // Bedrock nether ceiling; Java type height is 256.
    } else {
        h.height.min_y + h.height.height - 1
    };
    let monster_spawn_light = h.monster_spawn_light_level.bounds();
    DimensionFacts {
        dim,
        name,
        min_y: h.height.min_y,
        max_y,
        logical_height: h.height.logical_height,
        coordinate_scale: h.coordinate_scale,
        has_skylight: h.height.has_skylight,
        has_ceiling: h.height.has_ceiling,
        has_fixed_time: h.has_fixed_time,
        has_ender_dragon_fight: h.has_ender_dragon_fight,
        ambient_light: h.ambient_light,
        monster_spawn_light: (monster_spawn_light[0],
                              monster_spawn_light[1]),
        monster_spawn_block_light_limit:
            h.monster_spawn_block_light_limit,
        water_evaporates: h.water_evaporates,
        fast_lava: h.fast_lava,
        respawn_anchor_works: h.respawn_anchor_works,
        bed_explodes: h.bed_rule.destroy_on_use,
        nether_portal_spawns_piglin: h.nether_portal_spawns_piglin,
        piglins_zombify: h.piglins_zombify,
        snow_golem_melts: h.snow_golem_melts,
        can_start_raid: dim == DIM_OVERWORLD && h.can_start_raid,
        infiniburn,
        skybox: match h.skybox {
            velors_world::dimension_type::Skybox::None => "none",
            velors_world::dimension_type::Skybox::Overworld => {
                "overworld"
            }
            velors_world::dimension_type::Skybox::End => "end",
        },
        cardinal_light: match h.cardinal_light {
            velors_world::dimension_type::CardinalLight::Default => {
                "default"
            }
            velors_world::dimension_type::CardinalLight::Nether => {
                "nether"
            }
        },
        sky_light_level: h.sky_light_level,
        cloud_height: h.cloud_height,
        cloud_color_alpha: h.cloud_color_alpha,
        bed_can_sleep_rule: h.bed_rule.can_sleep.name(),
        bed_can_set_spawn_rule: h.bed_rule.can_set_spawn.name(),
        bed_destroy_on_leave: h.bed_rule.destroy_on_leave,
    }
}

/// Velors BedRule.can_sleep.test(dark_outside), direct call.
pub fn bed_can_sleep(dim: i32, dark_outside: bool) -> bool {
    velors_dimension_facts(dim).bed_rule.can_sleep.test(dark_outside)
}
/// Velors BedRule.can_set_spawn.test(dark_outside), direct call.
pub fn bed_can_set_spawn(dim: i32, dark_outside: bool) -> bool {
    velors_dimension_facts(dim)
        .bed_rule.can_set_spawn.test(dark_outside)
}
/// Velors DimensionFacts::moon_phase (0/full outside the
/// overworld timeline), direct call.
pub fn moon_phase(dim: i32, total_ticks: i64) -> usize {
    velors_dimension_facts(dim).moon_phase(total_ticks)
}
/// Velors DimensionFacts::moon_brightness, direct call.
pub fn moon_brightness(dim: i32, total_ticks: i64) -> f32 {
    velors_dimension_facts(dim).moon_brightness(total_ticks)
}
/// Velors DimensionFacts::has_timeline, direct call.
pub fn has_timeline(dim: i32, timeline: &str) -> bool {
    velors_dimension_facts(dim).has_timeline(timeline)
}

/// (min_y, max_y) build range of a dimension.
pub fn dimension_y_range(dim: i32) -> (i32, i32) {
    let f = dimension_facts(dim);
    (f.min_y, f.max_y)
}
pub fn bed_explodes(dim: i32) -> bool {
    dimension_facts(dim).bed_explodes
}
pub fn respawn_anchor_works(dim: i32) -> bool {
    dimension_facts(dim).respawn_anchor_works
}
pub fn water_evaporates(dim: i32) -> bool {
    dimension_facts(dim).water_evaporates
}
pub fn fast_lava(dim: i32) -> bool {
    dimension_facts(dim).fast_lava
}
pub fn piglins_zombify(dim: i32) -> bool {
    dimension_facts(dim).piglins_zombify
}
pub fn nether_portal_spawns_piglin(dim: i32) -> bool {
    dimension_facts(dim).nether_portal_spawns_piglin
}
pub fn has_fixed_time(dim: i32) -> bool {
    dimension_facts(dim).has_fixed_time
}

// ---------------------------------------------------------------------------
// End portal construction / activation (0.7.2, EXBY: portal never
// activated). Pure helpers; the server applies the placements.
//
// SERVER HOOK (exact, integrator): in `try_hand_block`'s
// "end_portal_frame" arm, insert the eye only when
// `end_portal_eye_insertable(has_eye)` (eyes cannot be removed
// again, and an already-filled frame consumes nothing), then
// scan `end_portal_candidate_centres(pos)` (the clicked frame is
// one of the 12 ring cells), read each ring cell's (name,
// minecraft:cardinal_direction, end_portal_eye_bit) from the
// world, and call `end_portal_activation_in_dimension(dim,
// centre, &ring)`. On Some(cells), set each cell to
// minecraft:end_portal (broadcast) and play the vanilla
// portal-open sound/particles. Activation is NOT overworld-only:
// a complete ring activates in the overworld, nether and End
// alike (the portal block then routes by dimension), so the
// server must not gate the scan on DIM_OVERWORLD. The 3x3
// interior and the four 5x5 corners are NOT checked (vanilla
// pattern `?` matches anything): whatever occupies the interior
// is overwritten by end_portal, corners are left untouched, and
// extra corner frames do not prevent activation. Bedrock
// requires every frame facing inward; Java's rotated/standing
// pattern quirk is deliberately not reproduced. Player-placed
// frames must get `minecraft:cardinal_direction` facing the
// placer (front face toward the player), or activation rightly
// fails: check the generic placement direction for
// end_portal_frame in interact/place code.
// ---------------------------------------------------------------------------

/// Bedrock `minecraft:cardinal_direction` state for a frame at
/// ring offset (dx, dz) from the portal centre, facing the
/// centre. (1.21.50 frames carry cardinal_direction, NOT the old
/// `direction` int: the stronghold builder set `direction`, the
/// registry silently dropped it, and every generated frame faced
/// the default south -- a portal that could never activate.)
/// Ring cells are |dx|==2 or |dz|==2, corners excluded.
pub fn end_portal_frame_direction(dx: i32, dz: i32) -> &'static str {
    // Legacy total form for existing callers (stronghold builder,
    // which only passes ring offsets). Non-ring offsets have no
    // inward facing; use the checked form to detect them instead
    // of silently treating them as a south-side frame.
    end_portal_frame_direction_checked(dx, dz).unwrap_or("north")
}

/// Checked inward facing: Some only for the 12 ring offsets
/// (|dx| == 2 with |dz| <= 1, or |dz| == 2 with |dx| <= 1).
/// Corners, the interior and anything outside the 5x5 are None.
pub fn end_portal_frame_direction_checked(
    dx: i32, dz: i32,
) -> Option<&'static str> {
    match (dx, dz) {
        (-2, -1..=1) => Some("east"), // west side faces east
        (2, -1..=1) => Some("west"),  // east side faces west
        (-1..=1, -2) => Some("south"), // north side faces south
        (-1..=1, 2) => Some("north"), // south side faces north
        _ => None,
    }
}

/// The 12 ring offsets of an end portal, corners excluded.
pub const END_PORTAL_RING: [(i32, i32); 12] = [
    (-2, -1), (-2, 0), (-2, 1),
    (2, -1), (2, 0), (2, 1),
    (-1, -2), (0, -2), (1, -2),
    (-1, 2), (0, 2), (1, 2),
];

/// The four 5x5 corners: never part of the ring and never
/// checked at activation (anything may sit there).
pub const END_PORTAL_CORNERS: [(i32, i32); 4] =
    [(-2, -2), (-2, 2), (2, -2), (2, 2)];

/// The 3x3 interior offsets filled with `minecraft:end_portal`
/// on activation, overwriting whatever was there.
pub const END_PORTAL_INTERIOR: [(i32, i32); 9] = [
    (-1, -1), (-1, 0), (-1, 1),
    (0, -1), (0, 0), (0, 1),
    (1, -1), (1, 0), (1, 1),
];

/// Candidate centres to scan after an eye is inserted into the
/// frame at `pos`: the clicked frame may occupy any of the 12
/// ring slots, all at the frame's own Y (the ring is flat).
pub fn end_portal_candidate_centres(
    pos: (i32, i32, i32),
) -> [(i32, i32, i32); 12] {
    END_PORTAL_RING.map(|(dx, dz)| {
        (pos.0.saturating_sub(dx), pos.1, pos.2.saturating_sub(dz))
    })
}

/// An eye can be inserted only into an empty frame; inserted
/// eyes cannot be removed, so a filled frame consumes nothing
/// and cannot re-trigger activation.
pub fn end_portal_eye_insertable(has_eye: bool) -> bool {
    !has_eye
}

/// Comparator output of a frame: 15 with an eye, else 0.
pub fn end_portal_frame_comparator_signal(has_eye: bool) -> i32 {
    if has_eye { 15 } else { 0 }
}

/// Vanilla end_portal blocks do not depend on the frames:
/// breaking/removing a frame (creative, commands) does NOT
/// clear the portal fill, which then stands alone.
pub fn end_portal_frame_break_clears_portal() -> bool {
    false
}

/// One ring cell as the server reads it from the world:
/// (is_end_portal_frame, minecraft:cardinal_direction, has_eye).
pub type EndPortalRingCell = (bool, &'static str, bool);

/// Vanilla activation check: all 12 frames present at the
/// centre's Y, every frame facing the centre, every eye
/// inserted. Interior and corners are unchecked (see header).
/// Returns the 3x3 portal cells to fill with
/// `minecraft:end_portal` at the centre's Y, or None for an
/// incomplete/misdirected ring (or a centre so close to the i32
/// edge that the fill would overflow).
pub fn end_portal_activation(
    centre: (i32, i32, i32),
    ring: &[EndPortalRingCell; 12],
) -> Option<[(i32, i32, i32); 9]> {
    for (i, &(dx, dz)) in END_PORTAL_RING.iter().enumerate() {
        let (is_frame, direction, has_eye) = ring[i];
        if !is_frame || !has_eye
            || Some(direction)
                != end_portal_frame_direction_checked(dx, dz)
        {
            return None;
        }
    }
    let mut cells = [(0, 0, 0); 9];
    for (n, &(dx, dz)) in END_PORTAL_INTERIOR.iter().enumerate() {
        cells[n] = (
            centre.0.checked_add(dx)?,
            centre.1,
            centre.2.checked_add(dz)?,
        );
    }
    Some(cells)
}

/// Activation gated only on the dimension existing: a complete
/// ring activates in the overworld, nether and End alike;
/// unknown dimension ids never activate.
pub fn end_portal_activation_in_dimension(
    dim: i32,
    centre: (i32, i32, i32),
    ring: &[EndPortalRingCell; 12],
) -> Option<[(i32, i32, i32); 9]> {
    match dim {
        DIM_OVERWORLD | DIM_NETHER | DIM_END => {
            end_portal_activation(centre, ring)
        }
        _ => None,
    }
}

/// Cells of the End spawn platform as (pos, block name): 5x5
/// obsidian at END_SPAWN_PLATFORM with 3 air layers above.
/// SERVER HOOK: vanilla regenerates this platform on every End
/// entry (clearing blocks players placed in the air layers);
/// apply these placements in `travel_end_portal` / the
/// `/dimension the_end` path before `change_dimension`, and spawn
/// the player at (100.5, 50.0, 0.5) facing west toward the island.
/// The 3x3 end_portal fill at the centre, for an EXPLICIT
/// clear (admin/command removal of the portal itself) only.
/// Vanilla has no frame-driven deactivation: eyes cannot be
/// removed and breaking a frame leaves the fill standing
/// (`end_portal_frame_break_clears_portal`), so the server must
/// NOT call this on frame break.
pub fn end_portal_deactivation_cells(centre: (i32, i32, i32))
    -> [(i32, i32, i32); 9]
{
    END_PORTAL_INTERIOR.map(|(dx, dz)| {
        (centre.0.saturating_add(dx), centre.1,
         centre.2.saturating_add(dz))
    })
}

pub fn end_spawn_platform_cells() -> Vec<((i32, i32, i32), &'static str)> {
    // Geometry owned by Velors `worldgen::feature`
    // (`BasicFeature::EndPlatform`); END_SPAWN_PLATFORM is the
    // obsidian floor cell, the feature origin is the feet cell
    // one above it. This adapter only maps blocks to names.
    let (sx, sy, sz) = END_SPAWN_PLATFORM;
    velors_world::worldgen::feature::bedrock_end_platform_cells(
        [sx, sy + 1, sz],
    )
    .into_iter()
    .map(|([x, y, z], block)| ((x, y, z), block.name()))
    .collect()
}

/// Facing: 0 down, 1 up, 2 north, 3 south, 4 west, 5 east.
pub const FACE_OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0),
];

fn dim_rt_cache() -> &'static DashMap<String, i32> {
    static CACHE: OnceLock<DashMap<String, i32>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `_dim_rt`: default runtime id (hash for unregistered names,
/// no stone fallback unlike overworld `_put`).
pub fn dim_rt(name: &str) -> i32 {
    if let Some(rt) = dim_rt_cache().get(name) {
        return *rt;
    }
    let rt = registry().runtime_id(name, &[]);
    dim_rt_cache().insert(name.to_string(), rt);
    rt
}

/// Python `_dim_put`: bounds + y 0..=255 checked overlay write.
pub fn dim_put(overlay: &mut Overlay, bounds: Bounds,
               x: i32, y: i32, z: i32, name: &str) {
    if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
         && (0..=255).contains(&y))
    {
        return;
    }
    overlay.insert((x, y, z), dim_rt(name));
}

/// Python `_dim_put` with plain states.
pub fn dim_put_states(overlay: &mut Overlay, bounds: Bounds,
                      x: i32, y: i32, z: i32, name: &str,
                      states: &[(String, StateValue)]) {
    if !(bounds.0 <= x && x < bounds.2 && bounds.1 <= z && z < bounds.3
         && (0..=255).contains(&y))
    {
        return;
    }
    overlay.insert((x, y, z), registry().runtime_id(name, states));
}

// ---------------------------------------------------------------------------
// Velors dimension density (BH26): vanilla nether/end
// final_density + nether climate, compiled live through the
// vendored Velors density graph (see module header for the
// direct-live vs adapted split).
// ---------------------------------------------------------------------------

/// Compiled Velors samplers for one world seed.
struct VelorsDimDensity {
    nether: Arc<dyn velors_core::density::DensitySampler>,
    end: Arc<dyn velors_core::density::DensitySampler>,
    temperature: Arc<dyn velors_core::density::DensitySampler>,
    vegetation: Arc<dyn velors_core::density::DensitySampler>,
}

fn velors_dim_density_cache()
    -> &'static DashMap<i64, Arc<VelorsDimDensity>>
{
    static CACHE: OnceLock<DashMap<i64, Arc<VelorsDimDensity>>> =
        OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Vanilla density trees in Velors's (26.3) graph schema:
/// `input`/`left`/`right`, `gradient` for y_clamped_gradient,
/// `interpolated` with explicit cell sizes, `end_outer_islands`
/// for the end island field. Noise parameters are the 1.21
/// registry values in the newer schema with
/// `normalize: "legacy"` (same encoding as the aquifer lane in
/// `src/density.rs`).
fn build_velors_dim_density(seed: i64) -> VelorsDimDensity {
    let noise = |base_octave: i32, modifiers: &str| {
        format!(
            "{{\"base_octave\":{base_octave},\"octave_count\":{},\
             \"amplitude_modifiers\":{modifiers},\
             \"normalize\":\"legacy\"}}",
            modifiers.matches(',').count() + 1
        )
    };
    let noises = BTreeMap::from([
        // minecraft:offset, firstOctave -3, amplitudes [1,1,1,0].
        ("minecraft:offset".to_string(), noise(-3, "[1.0,1.0,1.0,0.0]")),
        // Legacy nether biome noises, firstOctave -7, [1,1]. The
        // exact names matter: Velors recreates these two from
        // LegacyRandom(seed) / LegacyRandom(seed + 1), bypassing
        // the named-noise map, as vanilla does.
        ("minecraft:nether/temperature".to_string(),
         noise(-7, "[1.0,1.0]")),
        ("minecraft:nether/vegetation".to_string(),
         noise(-7, "[1.0,1.0]")),
    ]);
    // slideNether(d): solid 0.9375 at the floor (y0) fading to d,
    // d fading to solid 0.9375 at the roof (y128). Bedrock
    // adaptation: the floor fade ends at y24, not Java's y32.
    // With the Java fade the measured origin (62.3% lava-surface
    // columns) had >=92% of the y0-31 band solid, i.e. under ~4
    // lava layers per open column; the BDS census origin (99.3%
    // lava surface, band 70% solid) implies ~9.7 layers. Ending
    // the fade at y24 lets the base noise decide the sea floor
    // through the top of the band, deepening the lava sea toward
    // BDS without touching the cavern (y>=32) or roof slide.
    let slide_nether = |d: &str| format!(
        "{{\"type\":\"minecraft:lerp\",\
          \"alpha\":{{\"type\":\"minecraft:gradient\",\"axis\":\"y\",\
            \"from_coordinate\":0,\"to_coordinate\":24,\
            \"from_value\":0.0,\"to_value\":1.0}},\
          \"first\":0.9375,\
          \"second\":{{\"type\":\"minecraft:lerp\",\
            \"alpha\":{{\"type\":\"minecraft:gradient\",\"axis\":\"y\",\
              \"from_coordinate\":104,\"to_coordinate\":128,\
              \"from_value\":0.0,\"to_value\":1.0}},\
            \"first\":{d},\"second\":0.9375}}}}");
    // slideEnd(d): -0.234375 at/below y4 fading to d by y32,
    // d fading to -23.4375 from y56 to y312 (island band only).
    let slide_end = |d: &str| format!(
        "{{\"type\":\"minecraft:lerp\",\
          \"alpha\":{{\"type\":\"minecraft:gradient\",\"axis\":\"y\",\
            \"from_coordinate\":4,\"to_coordinate\":32,\
            \"from_value\":0.0,\"to_value\":1.0}},\
          \"first\":-0.234375,\
          \"second\":{{\"type\":\"minecraft:lerp\",\
            \"alpha\":{{\"type\":\"minecraft:gradient\",\"axis\":\"y\",\
              \"from_coordinate\":56,\"to_coordinate\":312,\
              \"from_value\":0.0,\"to_value\":1.0}},\
            \"first\":{d},\"second\":-23.4375}}}}");
    let squeeze64 = |cell_xz: i32, cell_y: i32, d: String| format!(
        "{{\"type\":\"minecraft:squeeze\",\"input\":\
          {{\"type\":\"minecraft:mul\",\"left\":0.64,\"right\":\
            {{\"type\":\"minecraft:interpolated\",\
              \"cell_size_xz\":{cell_xz},\"cell_size_y\":{cell_y},\
              \"input\":{d}}}}}}}");
    // End sloped cheese: 4 * quarter_negative(end_islands - 0.25)
    // + end base_3d_noise. Maxed with the adapted main-island
    // radial term (see header): base noise + 1.6 - 0.025 * dist
    // to (0, 44, 0), cut to -2 past 80 blocks so the void ring
    // and spawn platform stay void. Bedrock adaptation: the
    // sloped-cheese term is likewise cut to -2 inside 1000 blocks
    // of the centre. The island sampler only excludes island
    // centres within 1024 blocks (64 island units); its void
    // floor is 4 * quarter_negative(-0.84375 - 0.25) = -1.09375,
    // which the unbounded base-noise tail can exceed, seeding
    // stray end stone in the ~1000-block void ring (measured:
    // solid top y59 at (500, 300)). Vanilla outer terrain sits
    // within ~60 blocks of a centre past 1024, so a gate at
    // 1000 removes the noise-tail blobs and trims only the
    // inward sliver of an island edge (centres stay past
    // 1024, bulk terrain past 1000), giving the vanilla
    // ~1000-block void ring the test pins at (-999, 0) -- the
    // old 896 gate left that column unenforced and it came
    // back solid to y59 (left 59, right -1),
    // and cannot affect the main island (its radial term beats
    // sloped cheese by 2.69 - 0.025 * dist throughout r < 80).
    // The graph gate alone did not hold in the volume path
    // ((500, 300) still solid to y59), so dim_density_grid
    // re-enforces the same ring on the sampled grid; keep the
    // two bounds in sync (80 / 1000).
    let end_core = "{\"type\":\"minecraft:max\",\
        \"left\":{\"type\":\"minecraft:range_choice\",\
          \"input\":{\"type\":\"minecraft:distance_to_point\",\
            \"point\":[0,44,0],\"metric\":\"euclidean\"},\
          \"min_inclusive\":1000.0,\"max_exclusive\":1000000.0,\
          \"when_in_range\":{\"type\":\"minecraft:add\",\
            \"left\":{\"type\":\"minecraft:mul\",\"left\":4.0,\
              \"right\":{\"type\":\"minecraft:quarter_negative\",\
                \"input\":{\"type\":\"minecraft:add\",\
                  \"left\":{\"type\":\"minecraft:end_outer_islands\"},\
                  \"right\":-0.25}}},\
            \"right\":\"minecraft:end/base_3d_noise\"},\
          \"when_out_of_range\":-2.0},\
        \"right\":{\"type\":\"minecraft:range_choice\",\
          \"input\":{\"type\":\"minecraft:distance_to_point\",\
            \"point\":[0,44,0],\"metric\":\"euclidean\"},\
          \"min_inclusive\":0.0,\"max_exclusive\":80.0,\
          \"when_in_range\":{\"type\":\"minecraft:add\",\
            \"left\":\"minecraft:end/base_3d_noise\",\
            \"right\":{\"type\":\"minecraft:add\",\"left\":1.6,\
              \"right\":{\"type\":\"minecraft:mul\",\"left\":-0.025,\
                \"right\":{\"type\":\"minecraft:distance_to_point\",\
                  \"point\":[0,44,0],\"metric\":\"euclidean\"}}}},\
          \"when_out_of_range\":-2.0}}";
    let climate = |name: &str| format!(
        "{{\"type\":\"minecraft:noise\",\"noise\":\"{name}\",\
          \"xz_scale\":0.25,\"y_scale\":0.0,\
          \"shift_x\":{{\"type\":\"minecraft:shift_a\",\
            \"noise\":\"minecraft:offset\"}},\
          \"shift_z\":{{\"type\":\"minecraft:shift_b\",\
            \"noise\":\"minecraft:offset\"}}}}");
    let densities = BTreeMap::from([
        ("minecraft:nether/base_3d_noise".to_string(),
         "{\"type\":\"minecraft:old_blended_noise\",\
           \"xz_scale\":1.0,\"y_scale\":0.5,\"xz_factor\":60.0,\
           \"y_factor\":60.0,\"smear_scale_multiplier\":8.0}"
             .to_string()),
        ("minecraft:end/base_3d_noise".to_string(),
         "{\"type\":\"minecraft:old_blended_noise\",\
           \"xz_scale\":0.25,\"y_scale\":0.125,\"xz_factor\":80.0,\
           \"y_factor\":160.0,\"smear_scale_multiplier\":4.0}"
             .to_string()),
        ("velors:nether/final_density".to_string(),
         squeeze64(4, 8,
                   slide_nether("\"minecraft:nether/base_3d_noise\""))),
        ("velors:end/final_density".to_string(),
         squeeze64(8, 4, slide_end(end_core))),
        ("velors:nether/temperature".to_string(),
         climate("minecraft:nether/temperature")),
        ("velors:nether/vegetation".to_string(),
         climate("minecraft:nether/vegetation")),
    ]);
    let registry = velors_world::worldgen::density::DensityRegistry::
        from_json(&noises, &densities)
        .expect("dimension density registry decodes");
    let root = |name: &str| registry.value(name)
        .expect("dimension density root registered");
    let (nether, end, temperature, vegetation) = (
        root("velors:nether/final_density"),
        root("velors:end/final_density"),
        root("velors:nether/temperature"),
        root("velors:nether/vegetation"),
    );
    // legacy = true: nether/end are legacy_random_source, so the
    // blended noises seed from LegacyRandom(seed) directly and
    // named noises from the legacy positional factory.
    let mut compiler = velors_core::density::graph::DensityCompiler::
        new_seeded(registry.into_graph(), seed, true);
    let sampler = |compiler: &mut velors_core::density::graph::
                       DensityCompiler,
                   id: velors_core::density::graph::FunctionId| {
        compiler.get_sampler(id)
            .expect("dimension density sampler compiles")
    };
    VelorsDimDensity {
        nether: sampler(&mut compiler, nether),
        end: sampler(&mut compiler, end),
        temperature: sampler(&mut compiler, temperature),
        vegetation: sampler(&mut compiler, vegetation),
    }
}

fn velors_dim_density(seed: i64) -> Arc<VelorsDimDensity> {
    if let Some(hit) = velors_dim_density_cache().get(&seed) {
        return hit.clone();
    }
    let built = Arc::new(build_velors_dim_density(seed));
    if velors_dim_density_cache().len() > 8 {
        velors_dim_density_cache().clear();
    }
    velors_dim_density_cache().insert(seed, built.clone());
    built
}

/// Final-density grid of one dimension chunk, y 0..127,
/// index `y + (lx + lz * 16) * 128` (Velors DensityVolume
/// layout), sampled as one volume through the Velors graph.
/// Cached per (dim, chunk, seed); recompute is exact, so the
/// cache is simply cleared when it grows past 64 chunks.
fn dim_density_grid(dim: i32, cx: i32, cz: i32, seed: i64)
    -> Arc<Vec<f32>>
{
    fn cache() -> &'static DashMap<(i32, i32, i32, i64), Arc<Vec<f32>>> {
        static CACHE: OnceLock<DashMap<(i32, i32, i32, i64),
                                       Arc<Vec<f32>>>> =
            OnceLock::new();
        CACHE.get_or_init(DashMap::new)
    }
    let key = (dim, cx, cz, seed);
    if let Some(hit) = cache().get(&key) {
        return hit.clone();
    }
    let engine = velors_dim_density(seed);
    let sampler = if dim == DIM_NETHER {
        &engine.nether
    } else {
        &engine.end
    };
    let volume = velors_core::noise::DensityVolume::new(
        [16, 128, 16],
        [cx.wrapping_mul(16), 0, cz.wrapping_mul(16)],
        [1, 1, 1],
    ).expect("dimension chunk density volume is valid");
    let mut grid = vec![0.0f32; 16 * 128 * 16];
    sampler.sample_volume(
        &mut velors_core::density::SamplerContext::default(),
        &mut grid, volume)
        .expect("dimension density volume samples");
    if dim == DIM_END {
        // Void-ring enforcement at the Bedrock boundary. The
        // density graph already gates sloped cheese to r >= 1000
        // and the main-island radial term to r < 80 (see
        // end_core), but the measured column (500, 300) still
        // came back solid to y59 with that gate in place, so the
        // ring is not left to the sampler's volume select path:
        // every column with 80 <= r < 1000 is forced void here,
        // in the one grid both the point API (end_column /
        // end_density) and the chunk fill read, so they cannot
        // disagree. No vanilla terrain is lost: the main island
        // is cut at 3D distance 80 (velorstal r < 80), outer
        // island centres sit past r1024 with terrain well inside
        // ~128 blocks of a centre (bulk r > 1000; only the
        // inward edge sliver inside 1000 is trimmed, which is
        // the vanilla void ring), and the spawn
        // platform / gateway ring are overlay stamps, not
        // density. r is velorstal; the graph gate's 3D distance
        // to (0, 44, 0) differs by < 3 blocks at r1000.
        for lx in 0..16i64 {
            for lz in 0..16i64 {
                let x = cx as i64 * 16 + lx;
                let z = cz as i64 * 16 + lz;
                // Magnitude gate before squaring: a
                // caller-supplied far chunk (|cx| past
                // ~1.9e8) overflowed `x * x + z * z` in
                // i64 -- debug panic, and in release a
                // wrapped r2 could land inside the ring
                // (cx = 2^28, cz = 5 wraps to exactly
                // 6400) and void a column ~4.3e9 blocks
                // out. Either axis at/past 1000 is
                // already outside the ring, so the
                // squares below only ever see |x|, |z|
                // < 1000; in-ring columns are unchanged.
                if x.abs() < 1000 && z.abs() < 1000
                    && (80 * 80..1000 * 1000)
                        .contains(&(x * x + z * z))
                {
                    let base = ((lx + lz * 16) * 128) as usize;
                    grid[base..base + 128].fill(-1.0);
                }
            }
        }
    }
    let grid = Arc::new(grid);
    if cache().len() > 64 {
        cache().clear();
    }
    cache().insert(key, grid.clone());
    grid
}

/// Velors final density at one block (y outside 0..127 is the
/// slide limit: solid for the nether floor/roof, void for the
/// End). Solid iff > 0, as in vanilla.
fn dim_density_at(dim: i32, seed: i64, x: i32, y: i32, z: i32) -> f64 {
    if !(0..=127).contains(&y) {
        return if dim == DIM_NETHER { 1.0 } else { -1.0 };
    }
    let grid = dim_density_grid(
        dim, x.div_euclid(16), z.div_euclid(16), seed);
    let (lx, lz) = (x.rem_euclid(16), z.rem_euclid(16));
    grid[(y + (lx + lz * 16) * 128) as usize] as f64
}

/// Solid profile (density > 0) of the chunk-local column
/// (lx, lz) in an already-fetched density grid, y 0..127.
/// Chunk fills fetch the grid once and read all 256 columns
/// from it instead of re-entering the grid cache (DashMap
/// lookup + Arc clone) once per column.
fn dim_column_solid_from_grid(
    grid: &[f32], lx: i32, lz: i32,
) -> [bool; 128] {
    let base = ((lx + lz * 16) * 128) as usize;
    std::array::from_fn(|y| grid[base + y] > 0.0)
}

/// Solid profile (density > 0) of one dimension column, y 0..127.
fn dim_column_solid(dim: i32, seed: i64, x: i32, z: i32)
    -> [bool; 128]
{
    let grid = dim_density_grid(
        dim, x.div_euclid(16), z.div_euclid(16), seed);
    dim_column_solid_from_grid(
        &grid, x.rem_euclid(16), z.rem_euclid(16))
}

// ---------------------------------------------------------------------------
// Nether biomes + columns (Velors legacy climate, BH26)
// ---------------------------------------------------------------------------

// The five vanilla nether parameter points (wastes (0,0),
// soul sand valley (0,-0.5), crimson forest (0.4,0), warped
// forest (0,0.5) offset 0.375, basalt deltas (-0.5,0)
// offset 0.175 — biome_params `NETHER_POINTS`) and their
// search live in `biome_params` (`nether_points`) +
// `live48::biome::BedrockBiomeSource::nether()`
// (Velors's MultiNoiseBiomeSource);
// the local copy + Euclidean loop that duplicated them here
// are deleted (biome caller-swap lane, module header).

fn nether_biome_cache() -> &'static DashMap<(i32, i32, i64), i32> {
    static CACHE: OnceLock<DashMap<(i32, i32, i64), i32>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// The one nether climate search in this file: a fresh
/// `live48::biome::BedrockBiomeSource::nether()` searcher
/// (Velors `MultiNoiseBiomeSource` over
/// `biome_params::nether_points()`) queried with target
/// `[temp, humid, 0, 0, 0, 0]`. Sole-owner rule (G1): the
/// five parameter points and their offsets -- warped/basalt
/// carry the only nonzero preset offsets, the rest 0 -- live
/// only in `biome_params::NETHER_POINTS`; this file adds no
/// point, offset, bias, or nearest-point loop of its own, so
/// the squared-offset fitness penalty that shrinks warped/
/// basalt territory is Velors's search over that data, not
/// a local reimplementation. Fresh searcher per call: the
/// caller is random-access cached by quart, so no
/// previous-result tie state is carried between unrelated
/// columns. A non-finite/huge sample errors in live48
/// before the search and panics here via `expect` (never a
/// silently substituted biome).
fn nether_biome_at_climate(temp: f64, humid: f64) -> i32 {
    let best = crate::live48::biome::BedrockBiomeSource::nether()
        .searcher()
        .find_climate([temp, humid, 0.0, 0.0, 0.0, 0.0])
        .expect("nether climate sample within fitness bound");
    debug_assert!(NETHER_BIOMES.contains(&best),
                  "nether searcher returned non-nether id {best}");
    best
}

/// Nether biome at a column: Velors temperature/vegetation
/// climate sampled at the quart origin, searched by
/// [`nether_biome_at_climate`] -- the sole delegation to
/// live48's nether searcher (the
/// `biome_params::NetherBiomeSearcher` thin holder that
/// used to sit between is deleted — G1 integrator).
pub fn nether_biome_at(gen: &Gen, x: i32, z: i32) -> i32 {
    let key = (crate::biome_params::quart_from_block(x),
               crate::biome_params::quart_from_block(z), gen.seed);
    if let Some(b) = nether_biome_cache().get(&key) {
        return *b;
    }
    if nether_biome_cache().len() > 16384 {
        nether_biome_cache().clear();
    }
    let engine = velors_dim_density(gen.seed);
    let pos = [crate::biome_params::block_from_quart(key.0), 0,
               crate::biome_params::block_from_quart(key.1)];
    let mut ctx = velors_core::density::SamplerContext::default();
    let temp = engine.temperature.sample_value(&mut ctx, pos)
        .expect("nether temperature samples") as f64;
    let humid = engine.vegetation.sample_value(&mut ctx, pos)
        .expect("nether vegetation samples") as f64;
    let best = nether_biome_at_climate(temp, humid);
    nether_biome_cache().insert(key, best);
    best
}

/// (floor_y, ceiling_y, biome, pillar) for one nether column.
pub type NetherColumn = (i32, i32, i32, bool);

fn nether_column_cache()
    -> &'static DashMap<(i32, i32, i64), NetherColumn>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i64), NetherColumn>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Velors nether `final_density` at a block; > 0 is solid rock.
/// Non-solid at y <= 31 is the lava sea (full volume), non-solid
/// above it is cavern air.
pub fn nether_density(gen: &Gen, x: i32, y: i32, z: i32) -> f64 {
    dim_density_at(DIM_NETHER, gen.seed, x, y, z)
}

pub fn nether_solid(gen: &Gen, x: i32, y: i32, z: i32) -> bool {
    (0..=127).contains(&y) && nether_density(gen, x, y, z) > 0.0
}

/// Column facts from a solid profile (shared by the point API
/// and the chunk-grid fill so they cannot disagree).
fn nether_column_from_solid(solid: &[bool; 128], biome: i32)
    -> NetherColumn
{
    // Cavern floor: highest walkable surface (solid with 3 air
    // above) at or below y100; the lava surface y31 when the
    // column is open lava ocean.
    let mut floor = NETHER_LAVA_LEVEL;
    for y in (NETHER_LAVA_LEVEL + 1..=100).rev() {
        if solid[y as usize]
            && !solid[y as usize + 1]
            && !solid[y as usize + 2]
            && !solid[y as usize + 3]
        {
            floor = y;
            break;
        }
    }
    // Ceiling underside: bottom of the contiguous solid run that
    // touches y127 (121 when the run is broken near the roof).
    let mut ceiling = 121;
    if solid[127] {
        let mut y = 127;
        while y > 0 && solid[y as usize - 1] {
            y -= 1;
        }
        ceiling = y.clamp(40, 121);
    }
    // Pillar: no walkable surface and the ceiling mass reaches
    // down toward the lava (solid through the cavern band).
    let pillar = floor <= NETHER_LAVA_LEVEL && ceiling < 70;
    (floor, ceiling, biome, pillar)
}

pub fn nether_column(gen: &Gen, x: i32, z: i32) -> NetherColumn {
    let key = (x, z, gen.seed);
    if let Some(col) = nether_column_cache().get(&key) {
        return *col;
    }
    if nether_column_cache().len() > 16384 {
        nether_column_cache().clear();
    }
    let col = nether_column_from_solid(
        &dim_column_solid(DIM_NETHER, gen.seed, x, z),
        nether_biome_at(gen, x, z));
    nether_column_cache().insert(key, col);
    col
}

/// Columns of a nether chunk, index lx*16+lz. The chunk
/// density grid is fetched once, lazily on the first column
/// cache miss (a fully cached chunk fetches nothing), rather
/// than once per missed column via `nether_column` ->
/// `dim_column_solid` -> `dim_density_grid`. Column cache
/// keys, bound and values are exactly `nether_column`'s;
/// wrapping chunk origins match the grid volume's own
/// `wrapping_mul` origin (and the old release behaviour)
/// instead of panicking on extreme chunk coords in debug.
pub fn nether_columns(gen: &Gen, cx: i32, cz: i32) -> Vec<NetherColumn> {
    let mut cols = Vec::with_capacity(256);
    let mut grid: Option<Arc<Vec<f32>>> = None;
    for lx in 0..16 {
        for lz in 0..16 {
            let x = cx.wrapping_mul(16).wrapping_add(lx);
            let z = cz.wrapping_mul(16).wrapping_add(lz);
            let key = (x, z, gen.seed);
            if let Some(col) = nether_column_cache().get(&key) {
                cols.push(*col);
                continue;
            }
            if nether_column_cache().len() > 16384 {
                nether_column_cache().clear();
            }
            let grid = grid.get_or_insert_with(|| {
                dim_density_grid(DIM_NETHER, cx, cz, gen.seed)
            });
            let col = nether_column_from_solid(
                &dim_column_solid_from_grid(grid.as_slice(), lx, lz),
                nether_biome_at(gen, x, z));
            nether_column_cache().insert(key, col);
            cols.push(col);
        }
    }
    cols
}

/// Direct Velors surface system for the nether material
/// rules: `material_surface::MaterialSurface` over the same
/// root positional factory and named noises vanilla binds
/// (clay_bands_offset -8/[1], surface -6/[1,1,1],
/// surface_secondary -6/[1,1,1]), constructed exactly as
/// `worldgen::surface_noises_for_seed` does for the
/// overworld. Clay-band ids are sentinels 0..=6 (unused in
/// the nether; the constructor generates the bands).
/// `surface_depth` below is Velors's own query, live in
/// `nether_terrain_name_solid` -- it
/// replaced the old hash2 patch rolls for nylium / soul /
/// basalt-delta surface materials, so patches follow the
/// vanilla surface noise field instead of hash speckle.
/// Bedrock adaptation stays at the boundary: which Bedrock
/// block each depth band paints (nylium depth >= 2, soul
/// sand depth >= 3, delta basalt/blackstone by the depth
/// extremes) and the BDS-calibrated gravel/magma lava-shore
/// patches, which vanilla expresses as placed features,
/// not material rules.
type VelorsMaterialSurface =
    velors_world::worldgen::material_surface::MaterialSurface<
        velors_core::random::XoroshiroPositionalRandom>;

fn velors_material_surface(seed: i64)
    -> Arc<VelorsMaterialSurface>
{
    fn cache() -> &'static DashMap<i64, Arc<VelorsMaterialSurface>> {
        static CACHE: OnceLock<
            DashMap<i64, Arc<VelorsMaterialSurface>>> =
            OnceLock::new();
        CACHE.get_or_init(DashMap::new)
    }
    if let Some(hit) = cache().get(&seed) {
        return hit.clone();
    }
    let splitter = crate::vanilla_noise::Xoroshiro::from_seed(seed)
        .splitter();
    let make = |name: &str, first_octave: i32, amps: &[f64]| {
        crate::vanilla_noise::NormalNoise::new(
            &mut splitter.split_string(&format!("minecraft:{name}")),
            first_octave, amps)
    };
    let surface = make("surface", -6, &[1.0, 1.0, 1.0]);
    let material = Arc::new(
        velors_world::worldgen::material_surface::
            MaterialSurface::new(
                *splitter.velors(),
                velors_world::worldgen::material_surface::
                    ClayBandBlocks {
                        terracotta:
                            velors_world::registry::BlockStateId(0),
                        orange:
                            velors_world::registry::BlockStateId(1),
                        yellow:
                            velors_world::registry::BlockStateId(2),
                        brown:
                            velors_world::registry::BlockStateId(3),
                        red:
                            velors_world::registry::BlockStateId(4),
                        white:
                            velors_world::registry::BlockStateId(5),
                        light_gray:
                            velors_world::registry::BlockStateId(6),
                    },
                Arc::new(make("clay_bands_offset", -8, &[1.0])
                    .velors().clone()),
                Arc::new(surface.velors().clone()),
                Arc::new(make("surface_secondary", -6,
                              &[1.0, 1.0, 1.0])
                    .velors().clone()),
            ));
    if cache().len() > 8 {
        cache().clear();
    }
    cache().insert(seed, material.clone());
    material
}

/// Velors `MaterialSurface::surface_depth` at a column.
fn velors_surface_depth(gen: &Gen, x: i32, z: i32) -> i32 {
    velors_material_surface(gen.seed).surface_depth(x, z)
}

/// Velors `MaterialSurface::surface_secondary` at a
/// column: the vanilla secondary surface noise, read
/// by the crimson wart-floor adjustment below.
fn velors_surface_secondary(gen: &Gen, x: i32, z: i32) -> f64 {
    velors_material_surface(gen.seed)
        .surface_secondary(x, z)
}

/// Surface queries for the bedrock-gradient worker below:
/// depth/secondary delegate to the same Velors
/// `MaterialSurface` the surface rules read, so
/// `MaterialConditions::update_xz` sees real values even
/// though the gradient conditions themselves read only
/// position + their named positional stream.
struct NetherBedrockQueries {
    seed: i64,
}

impl velors_world::worldgen::material_condition::
    MaterialSurfaceQueries for NetherBedrockQueries
{
    fn surface_depth(&mut self, x: i32, z: i32) -> i32 {
        velors_material_surface(self.seed).surface_depth(x, z)
    }
    fn surface_secondary(&mut self, x: i32, z: i32) -> f64 {
        velors_material_surface(self.seed)
            .surface_secondary(x, z)
    }
}

/// Thread-local Velors material-condition worker for the
/// nether bedrock gradients, rebuilt when the seed changes
/// (chunk fill is multi-threaded; the worker is `&mut`
/// state, the gradient draws themselves are positional and
/// deterministic, so thread choice cannot change output).
struct NetherBedrockGradients {
    conditions: velors_world::worldgen::material_condition::
        MaterialConditions<
            velors_core::random::XoroshiroRandom,
            NetherBedrockQueries>,
    floor: usize,
    floor_shoulder: usize,
    roof: usize,
    last_xz: Option<(i32, i32)>,
}

fn nether_bedrock_gradients(seed: i64)
    -> NetherBedrockGradients
{
    use velors_world::worldgen::anchor::{
        VerticalAnchor, WorldGenerationContext,
    };
    use velors_world::worldgen::material_condition::{
        MaterialCondition, MaterialConditions,
    };
    let gradient = |name: &str, low: i32, high: i32| {
        MaterialCondition::VerticalGradient {
            random_name: name.to_string(),
            true_at_and_below: VerticalAnchor::Absolute(low),
            false_at_and_above: VerticalAnchor::Absolute(high),
        }
    };
    // Root positional factory exactly as worldgen builds
    // it for the overworld gradients: Xoroshiro(seed)
    // forked positional, named streams hashed by Velors.
    let splitter =
        crate::vanilla_noise::Xoroshiro::from_seed(seed)
            .splitter();
    let mut conditions: MaterialConditions<
        velors_core::random::XoroshiroRandom,
        NetherBedrockQueries> = MaterialConditions::new(
        WorldGenerationContext::new(0, 128, NETHER_LAVA_LEVEL),
        *splitter.velors(),
        NetherBedrockQueries { seed });
    // Floor: OR of the 0..5 gradient (P .80/.60/.40/.20 at
    // y1..4) with a -3..5 shoulder (P .50/.375/.25/.125)
    // gives 1-(1-p)(1-q) = .90/.75/.55/.30 -- the deleted
    // hash ladder's probabilities exactly, ~3.5/col. The
    // shoulder needs its own stream: sharing the floor
    // stream would correlate the draws and collapse the OR
    // to the larger probability alone.
    let floor = conditions
        .add(gradient("minecraft:bedrock_floor", 0, 5))
        .expect("bedrock floor gradient compiles");
    let floor_shoulder = conditions
        .add(gradient("velors:bedrock_floor_shoulder", -3, 5))
        .expect("bedrock floor shoulder gradient compiles");
    // Roof: Not(122..127) is 0 at y<=122, .20/.40/.60/.80
    // at y123..126, 1 at y127 -- ~3.0/col total, as the
    // deleted hash ladder measured (its layer split was
    // .15/.35/.65/.85; module header, bedrock-gradient
    // lane).
    let roof = conditions
        .add(MaterialCondition::Not(Box::new(gradient(
            "minecraft:bedrock_roof", 122, 127))))
        .expect("bedrock roof gradient compiles");
    NetherBedrockGradients {
        conditions, floor, floor_shoulder, roof,
        last_xz: None,
    }
}

/// Is the nether terrain cell bedrock by the floor/roof
/// gradients? Velors's `vertical_gradient` material
/// condition evaluated live (see
/// [`nether_bedrock_gradients`] for anchors/probabilities);
/// the hash3 salt-601/602 ladder this replaces is deleted.
/// y0/y127 are the gradients' certain ends, answered
/// without touching the worker; outside y0..=4 / 123..=127
/// the gradients are certainly false.
fn nether_bedrock_at(gen: &Gen, x: i32, y: i32, z: i32)
    -> bool
{
    match y {
        0 | 127 => return true,
        1..=4 | 123..=126 => {}
        _ => return false,
    }
    thread_local! {
        static WORKER: std::cell::RefCell<
            Option<(i64, NetherBedrockGradients)>> =
            const { std::cell::RefCell::new(None) };
    }
    WORKER.with(|worker| {
        let mut slot = worker.borrow_mut();
        if slot.as_ref().map(|(seed, _)| *seed)
            != Some(gen.seed)
        {
            *slot = Some((
                gen.seed, nether_bedrock_gradients(gen.seed)));
        }
        let (_, gradients) = slot.as_mut().unwrap();
        if gradients.last_xz != Some((x, z)) {
            gradients.conditions.update_xz(x, z, 0, 0);
            gradients.last_xz = Some((x, z));
        }
        // Stone/water context is unread by gradient
        // conditions; water_height i32::MIN means no water
        // (worldgen deepslate precedent).
        gradients.conditions.update_y(0, 0, i32::MIN, y);
        // Gradient/Not tests are infallible (no biome or
        // noise read); unwrap_or(false) is the worldgen
        // deepslate precedent, not a silent fallback path.
        if y <= 4 {
            gradients.conditions.test(gradients.floor)
                .unwrap_or(false)
                || gradients.conditions
                    .test(gradients.floor_shoulder)
                    .unwrap_or(false)
        } else {
            gradients.conditions.test(gradients.roof)
                .unwrap_or(false)
        }
    })
}

/// Consecutive solid cells directly above each y, capped
/// at 7 (the `above_run` fact `nether_terrain_name_solid`
/// reads), for a whole column in one reverse pass. The
/// chunk fill used to rescan up to 7 cells above every
/// one of its 32k nether cells -- up to 7x the column
/// work for a value each cell shares with its neighbour
/// below. Exact same counts as the per-cell scan:
/// `runs[y]` is 0 when y+1 is open (or y is the roof),
/// else one plus the capped run above y+1.
fn capped_above_runs(solid: &[bool; 128]) -> [i32; 128] {
    let mut runs = [0i32; 128];
    for y in (0..127).rev() {
        if solid[y + 1] {
            runs[y] = (runs[y + 1] + 1).min(7);
        }
    }
    runs
}

/// Terrain block at a nether position: bedrock gradients at floor
/// and roof (BDS-measured ~3.5 and ~3.0 bedrock per column), then
/// the Velors density field decides solid vs lava-sea/air, then
/// the adapted surface-material rules by biome on every exposed
/// cavern floor (not just one heightmap floor: shelf surfaces
/// inside the ceiling mass get nylium/soul/basalt too, as the
/// vanilla material rules paint every exposed face).
pub fn nether_terrain_name(gen: &Gen, x: i32, y: i32, z: i32,
                           col: Option<NetherColumn>) -> &'static str {
    if !(0..=127).contains(&y) {
        return "minecraft:air";
    }
    let biome = col.map(|c| c.2)
        .unwrap_or_else(|| nether_biome_at(gen, x, z));
    // One column profile for every solid fact below. The
    // old form called `nether_solid` up to 10 times for
    // this one cell (self, above, below, run scan), and
    // each call re-entered the density-grid cache
    // (DashMap lookup + Arc clone) to reread the same
    // grid. The profile is that same grid's column, so
    // every fact -- including the run stopping at the
    // roof, where `nether_solid` read false -- is
    // identical.
    let solid = dim_column_solid(DIM_NETHER, gen.seed, x, z);
    nether_terrain_name_solid(
        gen, x, y, z, biome,
        solid[y as usize],
        y < 127 && solid[y as usize + 1],
        y > 0 && solid[y as usize - 1],
        (1..=7).take_while(|d| {
            y + d <= 127 && solid[(y + d) as usize]
        }).count() as i32)
}

/// [`nether_terrain_name`] with the density solid/above facts
/// supplied by the caller (the chunk fill passes its Velors
/// density grid, so point and chunk paths cannot disagree).
fn nether_terrain_name_solid(gen: &Gen, x: i32, y: i32, z: i32,
                             biome: i32, solid: bool,
                             above_solid: bool,
                             below_solid: bool,
                             above_run: i32) -> &'static str {
    // Bedrock floor/roof gradients: Velors's
    // `vertical_gradient` material condition live via
    // `nether_bedrock_at` (hash ladder deleted; anchors
    // and preserved probabilities there).
    if nether_bedrock_at(gen, x, y, z) {
        return "minecraft:bedrock";
    }
    if !solid {
        // Open volume: lava sea at/below y31 (full depth wherever
        // the rock dips under it), cavern air above.
        return if y <= NETHER_LAVA_LEVEL {
            "minecraft:lava"
        } else {
            "minecraft:air"
        };
    }
    // Exposed surface: non-solid (air or lava) directly above.
    let surface = y < 121 && !above_solid;
    // Hell shore adjustments (hell shore-adjustments
    // lane, module header): BDS hell's two
    // surface-material adjustments -- top+sea_floor
    // gravel at noise_range [-1.0, -0.4], top+mid+
    // sea_floor soul_sand at [0.4, 1.0], both
    // height_range [sea_level - 3, sea_level + 2]
    // (y29..=34 at vanilla sea level 32) and
    // noise_frequency_scale 0.03125 (recorded, not
    // applied; same stated secondary-field reading
    // as the forest adjustments, BDS-diff owed).
    // This exposed cell is the top face above the
    // lava (y32..34) or the sea floor under it
    // (y29..31); outside both ranges hell's BDS
    // top/sea_floor material is netherrack. Cells
    // outside the height band keep the local shore
    // hash below exactly (header remainder).
    if surface && biome == BIOME_HELL
        && (29..=34).contains(&y)
    {
        let secondary =
            velors_surface_secondary(gen, x, z);
        if (-1.0..=-0.4).contains(&secondary) {
            return "minecraft:gravel";
        }
        if (0.4..=1.0).contains(&secondary) {
            return "minecraft:soul_sand";
        }
        return "minecraft:netherrack";
    }
    // Hell sea-floor depth (hell sea-floor-depth
    // lane, module header): BDS hell
    // sea_floor_depth 7 -- this solid cell sits
    // 1..=6 below an exposed sea-floor surface
    // (y + above_run) at y29..=30, inside the
    // adjustments' height band and under the
    // lava (open cell at/below y31), so it is
    // inside the 7-deep sea floor and paints
    // the surface's adjustment material. A y31
    // surface is shoreline top face: layers
    // below it are the mid_material remainder,
    // not sea floor, and do not paint here.
    // Outside both noise ranges the base
    // sea_floor_material netherrack is already
    // the fallthrough below, hashes untouched.
    if biome == BIOME_HELL
        && (1..=6).contains(&above_run)
        && (29..=30).contains(&(y + above_run))
    {
        let secondary =
            velors_surface_secondary(gen, x, z);
        if (-1.0..=-0.4).contains(&secondary) {
            return "minecraft:gravel";
        }
        if (0.4..=1.0).contains(&secondary) {
            return "minecraft:soul_sand";
        }
    }
    // Hell soul mid material (hell soul
    // mid-material lane, module header): BDS
    // hell's soul_sand adjustment is the only
    // nether adjustment naming mid_material
    // (noise_range [0.4, 1.0], height_range
    // sea_level-3..+2, scale 0.03125 recorded
    // not applied). This cell is the single
    // layer directly below an exposed hell top
    // face at y31..=34 (above_run 1; the cell
    // above the run is open, run < 7). Deeper
    // runs keep their fallthrough: the
    // definition gives no mid thickness, so
    // none is invented (header declared limit).
    // The gravel adjustment names no
    // mid_material, so gravel-range columns do
    // not paint here.
    if biome == BIOME_HELL
        && above_run == 1
        && (31..=34).contains(&(y + 1))
        && (0.4..=1.0).contains(
            &velors_surface_secondary(gen, x, z))
    {
        return "minecraft:soul_sand";
    }
    // Surface-parameters mid material (mid-material
    // lane, module header): BDS hell / crimson_forest /
    // warped_forest `mid_material` is netherrack. This
    // cell is the single layer directly below an
    // exposed top face at y32..=120 (above_run 1; the
    // surface branch's y<121 bound on the top cell).
    // Hell's soul mid adjustment above already
    // returned in its range/height band, and hell
    // sea-floor layers sit under a y29..=30 surface,
    // outside this gate. No mid thickness is on disk,
    // so deeper runs keep their fallthrough.
    if above_run == 1
        && (32..=120).contains(&(y + 1))
        && matches!(biome, BIOME_HELL
            | BIOME_CRIMSON_FOREST | BIOME_WARPED_FOREST)
    {
        return "minecraft:netherrack";
    }
    if surface && y >= NETHER_LAVA_LEVEL + 1 {
        // Velors MaterialSurface depth band for this column
        // (see velors_material_surface): the vanilla surface
        // noise decides the patch, not a hash roll. Depth is
        // sampled lazily inside the arms that read it: the
        // wastes shore arm below never does, and the forest
        // adjustment ranges return before the depth band, so
        // sampling it up front paid a DashMap lookup + noise
        // sample per exposed wastes/adjustment cell for a
        // discarded value. Output is unchanged (the query is
        // a pure function of seed + column).
        match biome {
            BIOME_CRIMSON_FOREST => {
                // BDS crimson_forest surface-material
                // adjustment (crimson wart-floor lane,
                // module header): top material
                // nether_wart_block at noise_range
                // [-0.75, -0.5], read on Velors's
                // surface_secondary field (stated
                // interpretation; BDS names neither
                // its noise nor a frequency scale for
                // this entry). Outside the range the
                // depth band below is unchanged.
                let secondary =
                    velors_surface_secondary(gen, x, z);
                if (-0.75..=-0.5).contains(&secondary) {
                    return "minecraft:nether_wart_block";
                }
                // BDS crimson_forest's other adjustment
                // (forest-adjustments lane, header):
                // top netherrack at noise_range
                // [0.4, 1.0], noise_frequency_scale
                // 0.1 -- same stated secondary-field
                // interpretation, scale not applied
                // (BDS-diff owed). It overrides the
                // depth band's nylium, which the
                // wart lane left painting there.
                if (0.4..=1.0).contains(&secondary) {
                    return "minecraft:netherrack";
                }
                return if velors_surface_depth(gen, x, z) >= 2 {
                    "minecraft:crimson_nylium"
                } else {
                    "minecraft:netherrack"
                };
            }
            BIOME_WARPED_FOREST => {
                // BDS warped_forest's sole adjustment:
                // top netherrack at noise_range
                // [0.4, 1.0], noise_frequency_scale
                // 0.1 (forest-adjustments lane,
                // header). Not "already the depth
                // band's low end" as the wart lane
                // said: the band paints nylium at
                // depth >= 2 regardless of this
                // range, so those cells change.
                if (0.4..=1.0).contains(
                    &velors_surface_secondary(gen, x, z))
                {
                    return "minecraft:netherrack";
                }
                return if velors_surface_depth(gen, x, z) >= 2 {
                    "minecraft:warped_nylium"
                } else {
                    "minecraft:netherrack"
                };
            }
            BIOME_SOULSAND_VALLEY => {
                return if velors_surface_depth(gen, x, z) >= 3 {
                    "minecraft:soul_sand"
                } else {
                    "minecraft:soul_soil"
                };
            }
            BIOME_BASALT_DELTAS => {
                // BDS basalt_deltas capped_surface
                // floor_materials are exactly
                // [basalt, blackstone] (capped
                // basalt floor-materials lane,
                // header): magma is delta_feature's
                // overlay stamp, not a floor
                // material, so the old depth >= 5
                // magma band is deleted. Selection
                // between the two listed materials
                // keeps the Velors depth band
                // (stated adaptation; BDS selection
                // noise is not on disk).
                return if velors_surface_depth(gen, x, z) <= 1 {
                    "minecraft:blackstone"
                } else {
                    "minecraft:basalt"
                };
            }
            _ => {
                // Nether wastes lava shore: gravel and magma
                // patches where the rock meets the sea (BDS origin:
                // gravel 116/chunk, magma 72/chunk, soul sand 0;
                // the old model made 5 and 0.3). Patches are
                // 3-block cells so shores read as patches, not
                // speckle.
                if y <= NETHER_LAVA_LEVEL + 5 {
                    let h = gen.hash2(x.div_euclid(3),
                                      z.div_euclid(3), 606);
                    if h > -0.1 {
                        return "minecraft:gravel";
                    }
                    return "minecraft:magma";
                }
                return "minecraft:netherrack";
            }
        }
    }
    if surface {
        // Shore rock under the lava surface: magma/gravel crust
        // where the sea floor rises toward y31. Vanilla gravel
        // layers line the lava-sea shores in every biome except
        // the crimson/warped forests (1 block deep in the wastes,
        // 3-5 in soul sand valley / basalt deltas); the old rule
        // gave gravel only in the wastes and magma only in
        // deltas, so a forest origin generated no gravel
        // at all. (Delta floors now paint their BDS
        // capped basalt/blackstone before this hash.)
        // Forest sea floors (forest-adjustments
        // lane, header): BDS crimson/warped
        // surface_parameters sea_floor_depth 1,
        // sea_floor_material crimson/warped
        // nylium, and both adjustments above name
        // sea_floor_material too (crimson wart
        // [-0.75, -0.5] and netherrack [0.4, 1.0];
        // warped netherrack [0.4, 1.0]). This
        // exposed cell under the lava is that
        // 1-deep sea floor, so forests take it
        // instead of the magma/netherrack shore
        // hash below (gravel already excluded
        // them). Same secondary-field reading.
        // Deep sea-floor lane (header): the BDS
        // definition sets no height floor, so
        // this branch is not gated to the local
        // y>=24 shore band -- below y24 forests
        // previously fell through to subsurface
        // gravel/blackstone hashes. Non-forest
        // shore hash below keeps y>=24 exactly.
        if biome == BIOME_CRIMSON_FOREST
            || biome == BIOME_WARPED_FOREST
        {
            let secondary =
                velors_surface_secondary(gen, x, z);
            if biome == BIOME_CRIMSON_FOREST
                && (-0.75..=-0.5).contains(&secondary)
            {
                return "minecraft:nether_wart_block";
            }
            if (0.4..=1.0).contains(&secondary) {
                return "minecraft:netherrack";
            }
            return if biome == BIOME_CRIMSON_FOREST {
                "minecraft:crimson_nylium"
            } else {
                "minecraft:warped_nylium"
            };
        }
        // Capped basalt floor under the lava (same
        // lane): the BDS capped floor list has no
        // height floor and no beach material, so an
        // exposed delta cell at/under y31 is that
        // floor -- basalt/blackstone by the same
        // depth band as the top face -- not the
        // shore gravel/magma hash (y24..31) or the
        // subsurface hashes (below y24) it took
        // before. Soulsand keeps its shore hash:
        // its beach_material semantics are the
        // declared blocker in the header.
        if biome == BIOME_BASALT_DELTAS {
            return if velors_surface_depth(gen, x, z)
                <= 1
            {
                "minecraft:blackstone"
            } else {
                "minecraft:basalt"
            };
        }
        if y >= 24 {
            let h = gen.hash2(
                x.div_euclid(3), z.div_euclid(3), 606);
            if h <= -0.1 {
                return "minecraft:magma";
            }
            if biome == BIOME_HELL
                || biome == BIOME_SOULSAND_VALLEY
            {
                return "minecraft:gravel";
            }
            return "minecraft:netherrack";
        }
    }
    // Capped-surface ceiling (capped-ceiling lane,
    // module header): BDS `minecraft:capped_surface`
    // paints the ceiling underside as well as the
    // floor in soulsand_valley (ceiling [soul_sand,
    // soul_soil]) and basalt_deltas (ceiling [basalt]
    // only -- the floor's blackstone depth band
    // above does not apply here). A solid cell with open
    // volume below it is that underside; top-face and
    // shore cells already returned above, so only
    // former subsurface fallthrough changes. Soul
    // selection reuses the floor's Velors depth band
    // (stated interpretation, header). No other biome
    // is capped in the BDS definitions.
    if !below_solid {
        match biome {
            BIOME_BASALT_DELTAS => return "minecraft:basalt",
            BIOME_SOULSAND_VALLEY => {
                return if velors_surface_depth(gen, x, z) >= 3 {
                    "minecraft:soul_sand"
                } else {
                    "minecraft:soul_soil"
                };
            }
            _ => {}
        }
    }
    // Subsurface. Basalt deltas fall through like every
    // other biome (replace-blobs lane, module header):
    // the local basalt/blackstone band that painted
    // delta interiors is deleted in the same change
    // that wires Velors's replace-blobs in
    // `nether_decorate`, so delta subsurface terrain is
    // plain netherrack -- the blob target -- except the
    // capped ceiling underside painted above, the
    // gravel hash (guarded away from deltas), the
    // blackstone hash 607 (no biome guard; its cells
    // are not blob targets) and hidden lava below.
    if biome == BIOME_SOULSAND_VALLEY && surface {
        return "minecraft:soul_soil";
    }
    // Gravel ore blobs buried in the sea floor: vanilla attempts
    // them in every nether biome except basalt deltas, replacing
    // netherrack at y5-36 on Bedrock (BDS counts 116 gravel/chunk
    // at a wastes/warped origin, shore patches alone reach about
    // half of that). The old wastes-only gate made gravel
    // exactly 0 at a forest origin.
    if biome != BIOME_BASALT_DELTAS && (5..=36).contains(&y)
        && gen.hash3(x.div_euclid(2), y.div_euclid(3),
                     z.div_euclid(2), 608) > 0.982
    {
        return "minecraft:gravel";
    }
    // Blackstone blobs outside deltas are rare in vanilla (BDS
    // origin 125/chunk with no delta biome present; the old
    // 4x8-cell rule at >0.78 made 1,626/chunk, 13x too much).
    // Separate Bedrock ore-blob analogue, kept through the
    // replace-blobs lane: no biome guard, so it also fires
    // inside deltas now the band no longer pre-empts it.
    if gen.hash3(x.div_euclid(2), y.div_euclid(4), z.div_euclid(2),
                 607) > 0.987
    {
        return "minecraft:blackstone";
    }
    // Hidden lava: rare single lava blocks buried in netherrack
    // (vanilla terrain feature), never touching the cavern.
    if y > 8 && y < 110 && !surface
        && gen.hash3(x, y, z, 617) > 0.9985
    {
        return "minecraft:lava";
    }
    "minecraft:netherrack"
}

// ---------------------------------------------------------------------------
// End terrain (Velors sloped cheese + outer islands, BH26)
// ---------------------------------------------------------------------------

/// (top_y, bottom_y) of end stone; top_y = -1 is void.
pub type EndColumn = (i32, i32);

fn end_column_cache() -> &'static DashMap<(i32, i32, i64), EndColumn> {
    static CACHE: OnceLock<DashMap<(i32, i32, i64), EndColumn>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Velors end `final_density` at a block; > 0 is end stone.
/// Outer islands come from Velors's `EndIslandSampler` through
/// sloped cheese, the main island from the adapted radial term
/// in the same graph (see module header), the ~1000-block void
/// ring from the island field's exclusion zone plus the
/// 1000-block gate that keeps the base-noise tail (and
/// island-edge slivers) out of it.
pub fn end_density(gen: &Gen, x: i32, y: i32, z: i32) -> f64 {
    dim_density_at(DIM_END, gen.seed, x, y, z)
}

/// Column facts from a solid profile (shared by the point API
/// and the chunk-grid fill).
fn end_column_from_solid(solid: &[bool; 128]) -> EndColumn {
    let top = (0..128).rev().find(|&y| solid[y]);
    match top {
        None => (-1, 0),
        Some(top) => {
            let bottom = (0..128).find(|&y| solid[y]).unwrap_or(top);
            (top as i32, bottom as i32)
        }
    }
}

pub fn end_column(gen: &Gen, x: i32, z: i32) -> EndColumn {
    let key = (x, z, gen.seed);
    if let Some(col) = end_column_cache().get(&key) {
        return *col;
    }
    if end_column_cache().len() > 16384 {
        end_column_cache().clear();
    }
    let col = end_column_from_solid(
        &dim_column_solid(DIM_END, gen.seed, x, z));
    end_column_cache().insert(key, col);
    col
}

/// Columns of an end chunk, index lx*16+lz. Same
/// single-grid-fetch shape as `nether_columns`: the density
/// grid is fetched once on the first column cache miss, not
/// once per missed column; column cache keys, bound and
/// values are exactly `end_column`'s.
pub fn end_columns(gen: &Gen, cx: i32, cz: i32) -> Vec<EndColumn> {
    let mut cols = Vec::with_capacity(256);
    let mut grid: Option<Arc<Vec<f32>>> = None;
    for lx in 0..16 {
        for lz in 0..16 {
            let x = cx.wrapping_mul(16).wrapping_add(lx);
            let z = cz.wrapping_mul(16).wrapping_add(lz);
            let key = (x, z, gen.seed);
            if let Some(col) = end_column_cache().get(&key) {
                cols.push(*col);
                continue;
            }
            if end_column_cache().len() > 16384 {
                end_column_cache().clear();
            }
            let grid = grid.get_or_insert_with(|| {
                dim_density_grid(DIM_END, cx, cz, gen.seed)
            });
            let col = end_column_from_solid(
                &dim_column_solid_from_grid(grid.as_slice(), lx, lz));
            end_column_cache().insert(key, col);
            cols.push(col);
        }
    }
    cols
}

pub fn end_surface_height(gen: &Gen, x: i32, z: i32) -> i32 {
    end_column(gen, x, z).0
}

/// End biome diagnostic at a column: the full
/// `live48::biome_source::EndBiomeDiagnostic` -- the
/// five-way Java variant Velors's `EndBiomeSource`
/// picks (centre / highlands / midlands / small islands
/// / barrens) plus the exact erosion value/position it
/// consumed, via
/// `live48::biome_source::end_biome_diagnostic_for_seed`
/// (candidate erosion sampler assembled there; its
/// identity with the vanilla router `erosion` slot is
/// unproven in-repo, so the variant is diagnostics, not
/// a vanilla claim). This replaces the old
/// `(variant, id)` tuple from
/// `biome_params::end_biome_at_quart_for_seed`, which
/// dropped the erosion sample at this boundary; the
/// diagnostic form also skips constructing the sampler
/// in the centre circle, where Velors never samples
/// it. Quart Y is 16 (block y64, the island band; the
/// End source reads erosion at chunk centre). The
/// Bedrock id (`diagnostic.bedrock_id()`) is
/// `BIOME_THE_END` (9) for every variant -- Bedrock
/// 1.21.50 has no outer-End biome ids and none are
/// invented. Errors propagate untouched; no variant is
/// ever fabricated.
pub fn end_biome_diagnostic(
    seed: i64, x: i32, z: i32,
) -> Result<crate::live48::biome_source::EndBiomeDiagnostic,
            crate::biome_params::BiomeSourceLaneError> {
    crate::live48::biome_source::end_biome_diagnostic_for_seed(
        seed,
        [crate::biome_params::quart_from_block(x), 16,
         crate::biome_params::quart_from_block(z)])
}

/// Terrain block at an End position: end stone where the
/// Velors density field is solid (y 0..127), air
/// elsewhere -- the same answer the chunk fill writes
/// from its density grid, so point and chunk paths
/// cannot disagree. Overlay stamps (pillars, podium,
/// chorus, city) live above this terrain layer and are
/// not read here. `col` is accepted for symmetry with
/// [`nether_terrain_name`]; the density point query
/// needs no column facts.
pub fn end_terrain_name(gen: &Gen, x: i32, y: i32, z: i32,
                        _col: Option<EndColumn>) -> &'static str {
    if (0..=127).contains(&y) && end_density(gen, x, y, z) > 0.0 {
        "minecraft:end_stone"
    } else {
        "minecraft:air"
    }
}

/// Legacy stream seeded from the decor stream: two
/// `next_u32` draws form the 64-bit seed, the same
/// seeding every Velors feature stamp in this file
/// uses, so a feature's draws depend on the decor
/// stream position exactly as the old local loops'
/// rolls did.
fn nether_legacy(rng: &mut PyRandom)
    -> crate::features::LegacyRandom
{
    crate::features::LegacyRandom::new(
        (((rng.next_u32() as u64) << 32)
            | rng.next_u32() as u64) as i64)
}

/// Terrain + stamped-overlay read for nether column
/// presets/stamps: overlay cells read as stone/occupied,
/// terrain air as `None`, other terrain by name. One
/// shared closure shape so the weeping/twisting presets
/// and the basalt-pillar column scan exactly the world
/// their per-cell clips re-check. Reads the overlay
/// directly: every caller's outcome is fully computed
/// before its first stamp mutates the overlay, so a
/// copied key set would answer identically while costing
/// an O(overlay) HashSet build per stamp attempt.
fn nether_column_read<'a>(
    gen: &'a Gen,
    overlay: &'a Overlay,
) -> impl Fn(i32, i32, i32) -> Option<&'static str> + 'a {
    move |px, py, pz| {
        if overlay.contains_key(&(px, py, pz)) {
            return Some("minecraft:stone");
        }
        match nether_terrain_name(gen, px, py, pz, None) {
            "minecraft:air" => None,
            name => Some(name),
        }
    }
}

/// Bedrock states for one Velors column cell: every
/// cell property is preserved (numeric values as
/// `StateValue::Int`, so the registry's exact state
/// match finds them; the name-only `dim_put` dropped
/// them to the default state), with the Java->Bedrock
/// key renames this file's columns need: vine `age`
/// lands on `weeping_vines_age` / `twisting_vines_age`
/// and a pillar `axis` on `pillar_axis` (worldgen
/// `stamp_feature_cells` precedent).
fn column_cell_states(
    cell_name: &str,
    properties: &[(&str, &str)],
) -> Vec<(String, StateValue)> {
    // Match on the short name: `column_bedrock_name`
    // accepts `minecraft:`-prefixed cell names, and a
    // prefixed vine must not leak the Java `age` key.
    let short = cell_name.strip_prefix("minecraft:")
        .unwrap_or(cell_name);
    properties.iter().map(|&(key, value)| {
        let key = match (short, key) {
            ("weeping_vines" | "weeping_vines_plant",
             "age") => "weeping_vines_age",
            ("twisting_vines" | "twisting_vines_plant",
             "age") => "twisting_vines_age",
            (_, "axis") => "pillar_axis",
            _ => key,
        };
        let value = match value.parse::<i64>() {
            Ok(n) => StateValue::Int(n),
            Err(_) => StateValue::Str(value.to_string()),
        };
        (key.to_string(), value)
    }).collect()
}

/// Bedrock id for one Velors column cell name: the
/// Java weeping/twisting-vine body forms collapse to
/// the single Bedrock `weeping_vines` /
/// `twisting_vines` ids (their age states, set by
/// the caller, carry body vs tip). Borrowed for the
/// plant collapses and for already-prefixed names
/// (the per-cell stamp callers only read it as
/// `&str`), so those cells allocate nothing; only a
/// short unprefixed name still builds its
/// `minecraft:` form. The returned text is exactly
/// the old `String`'s in every arm.
fn column_bedrock_name(cell_name: &str) -> Cow<'_, str> {
    match cell_name {
        "weeping_vines_plant"
        | "minecraft:weeping_vines_plant" =>
            Cow::Borrowed("minecraft:weeping_vines"),
        "twisting_vines_plant"
        | "minecraft:twisting_vines_plant" =>
            Cow::Borrowed("minecraft:twisting_vines"),
        name if name.starts_with("minecraft:") =>
            Cow::Borrowed(name),
        name => Cow::Owned(format!("minecraft:{name}")),
    }
}

/// Stamp one Velors `minecraft:block_column` column in
/// the nether (live48 wrapper over
/// `velors_world::worldgen::block_column`): height
/// sampling, obstruction scan and write order are
/// Velors's; the caller keeps only its attempt gate,
/// its old height range, and a per-cell clip that
/// re-checks the old loop's stop conditions in write
/// order (first failing cell ends the stamp, exactly
/// like the deleted local loops). `height` is the
/// Velors layer range; `max_cells` caps the stamp at
/// the old loop's maximum. Air-only columns pass a
/// height range shifted +1 (see callers): Velors's
/// scan also tests the cell past the tip, so an
/// unshifted range would lose one cell whenever the
/// tip touches the ceiling -- the shift + cap keeps
/// the old maximum and never shortens a column below
/// what the old loop stamped at the same roll. Cells stamp
/// via `dim_put_states` with `column_cell_states`, so
/// cell properties/age survive instead of collapsing
/// to the default state under name-only `dim_put`.
/// Decode/place errors log once and stamp nothing,
/// never silently (fungus precedent).
#[allow(clippy::too_many_arguments)]
fn stamp_nether_column(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    origin: (i32, i32, i32),
    direction: crate::live48::block_column::ColumnDirection,
    height: (i32, i32), max_cells: usize,
    block: &'static str, air_only: bool,
    rng: &mut PyRandom,
    mut clip: impl FnMut(&Overlay, i32, i32, i32) -> bool,
) {
    use crate::live48::block_column::{
        velors_block_column_cells_in, AllowedPlacement,
        ColumnLayer,
    };
    let read = nether_column_read(gen, overlay);
    let allowed = if air_only {
        AllowedPlacement::MatchingBlocks(&["air"])
    } else {
        AllowedPlacement::True
    };
    let mut legacy = nether_legacy(rng);
    let outcome = velors_block_column_cells_in(
        &[ColumnLayer::new(height, block)],
        direction, allowed, false, origin, &mut legacy,
        &read, None, 0, 127, NETHER_LAVA_LEVEL, gen.seed);
    drop(read);
    match outcome {
        Ok(outcome) => {
            let mut stamped = 0usize;
            for cell in outcome.cells {
                if stamped >= max_cells
                    || !clip(overlay, cell.pos.0, cell.pos.1,
                             cell.pos.2)
                {
                    break;
                }
                dim_put_states(
                    overlay, bounds, cell.pos.0, cell.pos.1,
                    cell.pos.2,
                    &column_bedrock_name(cell.name),
                    &column_cell_states(
                        cell.name, &cell.properties));
                stamped += 1;
            }
        }
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: nether block_column \
                     decode failed (block={block} \
                     origin={origin:?}): {err}; stamping \
                     nothing (further column decode errors \
                     suppressed this process)"));
            });
        }
    }
}

/// One ceiling glowstone cluster, live through
/// Velors's `minecraft:random_neighbor_spread` via
/// the features.rs `glowstone_blob` dispatcher arm
/// (`velors_glowstone_cluster_cells_in`, nether
/// bounds 0..=127): vanilla's empty-above-origin
/// guard, seed cell at `origin`, then 1500 spread
/// attempts over origin +-7 x/z and origin.y-11..=
/// origin.y, air-only, exactly one glowstone
/// neighbour. The homemade 3x3x(1..=3) p=0.45 ceiling
/// loop this replaces is deleted; the caller's
/// cluster-count gate is unchanged (see
/// `nether_decorate`), so no attempt is weakened --
/// but one Velors cluster is bigger than one local
/// patch (~30 cells in open air vs ~8 expected), so
/// glowstone density moves up and the BDS census
/// re-pin is owed (module header, lane 3).
/// `origin` is the highest seed cell that can pass
/// the guard under a ceiling: the caller passes
/// ceiling-2, because ceiling-1 has the ceiling
/// itself above it and vanilla rejects it (feeding
/// the guard a lied-about air cell would weaken
/// it). The cluster top therefore sits one cell
/// below the ceiling underside, where the local
/// loop touched it -- honest shape change, BDS diff
/// owed, not hidden. The block read is real
/// terrain + already-stamped overlay (ores read as
/// themselves, a previous cluster's glowstone
/// counts as a spread neighbour, unknown runtime
/// ids read as stone/occupied), over the whole
/// spread box plus neighbour/guard reads, so the
/// cluster cannot grow through walls or eat ores.
/// Origin/above are pre-checked against that same
/// read before the legacy stream is seeded, so a
/// clamped-ceiling/pillar origin (solid seed or
/// capped above) stamps nothing and draws nothing
/// from the decor stream, mirroring the guard's
/// no-RNG rejection. Stamp re-check (wave-5
/// defence in depth): only `glowstone` cells inside
/// the vanilla box, in nether y range, over terrain
/// air with no non-glowstone overlay cell, are
/// stamped (bounds clipping stays `dim_put`'s, the
/// decor contract); a vendored change emitting a
/// far/unknown cell cannot stamp garbage. Decode
/// errors log once and stamp nothing, never
/// silently (fungus precedent).
fn stamp_nether_glowstone_cluster(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    origin: (i32, i32, i32), rng: &mut PyRandom,
) {
    let read = |overlay: &Overlay, px, py, pz| {
        match overlay.get(&(px, py, pz)) {
            Some(rt) => match registry().by_hash.get(rt) {
                Some((name, _)) => Some(name.as_str()),
                None => Some("minecraft:stone"),
            },
            None => match nether_terrain_name(
                gen, px, py, pz, None)
            {
                "minecraft:air" => None,
                name => Some(name),
            },
        }
    };
    // Guard pre-check on the real read (see doc):
    // origin and the cell above must both be empty.
    if read(overlay, origin.0, origin.1, origin.2).is_some()
        || read(overlay, origin.0, origin.1 + 1, origin.2)
            .is_some()
    {
        return;
    }
    // Only the documented read envelope can be probed:
    // spread attempts land in origin +-7 x/z and
    // origin.y-11..=origin.y, and the exactly-one-
    // glowstone-neighbour check reads one cell past
    // that. Building `occupied` from the whole decor
    // overlay paid a registry lookup + HashMap insert
    // for every stamped cell in the chunk (ores,
    // surface decor, earlier clusters) on every
    // cluster, although cells outside the envelope
    // below can never be read; filter to it first.
    // Answers inside the envelope are unchanged.
    let occupied: HashMap<(i32, i32, i32), &'static str> =
        overlay.iter()
            .filter(|(&pos, _)| {
                (pos.0 as i64 - origin.0 as i64).abs() <= 8
                    && (pos.2 as i64 - origin.2 as i64).abs() <= 8
                    && (origin.1 as i64 - 12..=origin.1 as i64 + 1)
                        .contains(&(pos.1 as i64))
            })
            .map(|(&pos, &rt)| {
                let name = match registry().by_hash.get(&rt) {
                    Some((name, _)) => {
                        // Registry names are owned Strings;
                        // leak-free static answer: only
                        // glowstone identity matters to the
                        // spread, everything else occupied.
                        if name == "minecraft:glowstone" {
                            "minecraft:glowstone"
                        } else {
                            "minecraft:stone"
                        }
                    }
                    None => "minecraft:stone",
                };
                (pos, name)
            })
            .collect();
    let block = |px, py, pz| {
        match occupied.get(&(px, py, pz)) {
            Some(&name) => Some(name),
            None => match nether_terrain_name(
                gen, px, py, pz, None)
            {
                "minecraft:air" => None,
                name => Some(name),
            },
        }
    };
    let mut legacy = nether_legacy(rng);
    let outcome = crate::features::
        velors_glowstone_cluster_cells_in(
            origin, &mut legacy, &block, 0, 127);
    match outcome {
        Ok(outcome) => {
            for cell in outcome.final_cells() {
                let (px, py, pz) = cell.pos;
                if cell.name != "glowstone"
                    || !(0..=127).contains(&py)
                    || (px as i64 - origin.0 as i64).abs() > 7
                    || (pz as i64 - origin.2 as i64).abs() > 7
                    || py > origin.1
                    || py < origin.1 - 11
                    || nether_terrain_name(
                        gen, px, py, pz, None)
                        != "minecraft:air"
                {
                    continue;
                }
                if let Some(rt) = overlay.get(&(px, py, pz)) {
                    if *rt != dim_rt("minecraft:glowstone") {
                        continue;
                    }
                }
                dim_put_states(
                    overlay, bounds, px, py, pz,
                    "minecraft:glowstone",
                    &column_cell_states(
                        cell.name, &cell.properties));
            }
        }
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: glowstone decode \
                     failed (origin={origin:?}): {err}; \
                     stamping nothing (further glowstone \
                     decode errors suppressed this \
                     process)"));
            });
        }
    }
}

/// One single-cell nether ground-cover stamp through
/// Velors's `minecraft:simple_block` (features
/// dispatcher, nether bounds/sea level/seed): the
/// survival + replaceable checks are Velors's, so a
/// floating cell or a stamp over earlier decor is
/// rejected where the deleted unconditional `dim_put`
/// placed/overwrote it (simple-block lane, module
/// header). `block` is the full Bedrock name; the
/// dispatcher JSON carries its short name. The read
/// is real terrain + stamped overlay with the overlay
/// identity preserved ([`nether_overlay_read_name`]:
/// earlier decor reads as itself, so a non-sturdy
/// roots/fire/vine cell is not a sturdy support and a
/// nylium/soul support keeps its name; other/unknown
/// ids read as stone/occupied), the same snapshot
/// shape the column/fungus stamps use.
/// Stamp re-check: only the origin cell, only the
/// requested block, only over terrain air with no
/// overlay cell. Decode errors log once and stamp
/// nothing, never silently (fungus precedent).
/// Preserved overlay read for the simple-block /
/// scatter stamps: the dispatcher's reader answers
/// `&'static str`, so registry names map to their
/// static spelling for every nether overlay identity
/// whose survival answer differs from stone --
/// non-sturdy decor (roots/fungus/sprouts/fire/vines/
/// mushrooms/wart/lava: not a support) and named
/// supports (nylium/soul/netherrack/magma/basalt/
/// blackstone/glowstone/bone). Any other or unknown
/// id reads as stone/occupied (glowstone-cluster
/// precedent); the stamp re-check still refuses any
/// occupied origin, whatever this returns.
fn nether_overlay_read_name(rt: i32) -> &'static str {
    let Some((name, _)) = registry().by_hash.get(&rt)
    else {
        return "minecraft:stone";
    };
    match name.as_str() {
        "minecraft:crimson_roots" => "minecraft:crimson_roots",
        "minecraft:warped_roots" => "minecraft:warped_roots",
        "minecraft:nether_sprouts" => "minecraft:nether_sprouts",
        "minecraft:crimson_fungus" => "minecraft:crimson_fungus",
        "minecraft:warped_fungus" => "minecraft:warped_fungus",
        "minecraft:fire" => "minecraft:fire",
        "minecraft:soul_fire" => "minecraft:soul_fire",
        "minecraft:weeping_vines" => "minecraft:weeping_vines",
        "minecraft:twisting_vines" => "minecraft:twisting_vines",
        "minecraft:brown_mushroom" => "minecraft:brown_mushroom",
        "minecraft:red_mushroom" => "minecraft:red_mushroom",
        "minecraft:nether_wart" => "minecraft:nether_wart",
        "minecraft:lava" => "minecraft:lava",
        "minecraft:flowing_lava" => "minecraft:flowing_lava",
        "minecraft:crimson_nylium" => "minecraft:crimson_nylium",
        "minecraft:warped_nylium" => "minecraft:warped_nylium",
        "minecraft:soul_sand" => "minecraft:soul_sand",
        "minecraft:soul_soil" => "minecraft:soul_soil",
        "minecraft:netherrack" => "minecraft:netherrack",
        "minecraft:magma" => "minecraft:magma",
        "minecraft:basalt" => "minecraft:basalt",
        "minecraft:blackstone" => "minecraft:blackstone",
        "minecraft:glowstone" => "minecraft:glowstone",
        "minecraft:bone_block" => "minecraft:bone_block",
        _ => "minecraft:stone",
    }
}

fn stamp_nether_simple_block(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    origin: (i32, i32, i32), block: &'static str,
    rng: &mut PyRandom,
) {
    // Read the overlay directly: rebuilding an occupied
    // map from the whole decor overlay (a registry lookup
    // + HashMap insert per stamped cell) on every surface
    // attempt paid O(overlay) for the handful of cells
    // the survival check probes, the same cost the
    // scatter path's caller-owned map exists to avoid.
    // The overlay does not mutate while the outcome is
    // computed, so the direct read answers exactly what
    // the snapshot map did, identity included.
    stamp_nether_simple_block_read(
        overlay, bounds, gen, origin, block, rng,
        &|overlay, px, py, pz| {
            overlay.get(&(px, py, pz))
                .map(|&rt| nether_overlay_read_name(rt))
        });
}

/// [`stamp_nether_simple_block`] over a caller-owned
/// occupied map (pos -> preserved overlay read name),
/// for scatter attempts that stamp many cells against
/// one overlay: the caller keeps the map synced after
/// every stamp (home-biome lane perf -- rebuilding it
/// from the whole overlay per passing cell was the
/// dominant cost at BDS attempt counts; semantics
/// identical, overlay identity included).
fn stamp_nether_simple_block_occupied(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    origin: (i32, i32, i32), block: &'static str,
    rng: &mut PyRandom,
    occupied: &HashMap<(i32, i32, i32), &'static str>,
) {
    stamp_nether_simple_block_read(
        overlay, bounds, gen, origin, block, rng,
        &|_, px, py, pz| occupied.get(&(px, py, pz)).copied());
}

/// [`stamp_nether_simple_block`] core over an overlay
/// read (`overlay_read` answers the preserved read name
/// for a stamped cell, `None` for an unstamped one; it
/// receives the overlay so the direct caller needs no
/// snapshot map, and the scatter caller ignores it in
/// favour of its synced map). The read runs only while
/// the outcome is computed, before any stamp mutates
/// the overlay.
fn stamp_nether_simple_block_read(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    origin: (i32, i32, i32), block: &'static str,
    rng: &mut PyRandom,
    overlay_read: &dyn Fn(&Overlay, i32, i32, i32)
        -> Option<&'static str>,
) {
    let short = block.strip_prefix("minecraft:")
        .unwrap_or(block);
    let mut legacy = nether_legacy(rng);
    // live48 simple_block owns the JSON + name/origin
    // validation; same dispatcher and stamp re-check.
    let outcome = {
        let overlay_ref = &*overlay;
        let read = |px, py, pz| {
            if let Some(name) =
                overlay_read(overlay_ref, px, py, pz)
            {
                return Some(name);
            }
            match nether_terrain_name(gen, px, py, pz, None) {
                "minecraft:air" => None,
                name => Some(name),
            }
        };
        crate::live48::simple_block::velors_simple_block_cells_in(
            short, false, origin, &mut legacy, &read,
            0, 127, NETHER_LAVA_LEVEL, gen.seed)
    };
    match outcome {
        Ok(outcome) => {
            for cell in outcome.final_cells() {
                if cell.pos != origin || cell.name != short
                    || overlay.contains_key(&origin)
                    || nether_terrain_name(
                        gen, origin.0, origin.1, origin.2,
                        None)
                        != "minecraft:air"
                {
                    continue;
                }
                dim_put_states(
                    overlay, bounds, origin.0, origin.1,
                    origin.2, block,
                    &column_cell_states(
                        cell.name, &cell.properties));
            }
        }
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: simple_block decode \
                     failed (block={block} \
                     origin={origin:?}): {err}; stamping \
                     nothing (further simple_block decode \
                     errors suppressed this process)"));
            });
        }
    }
}

/// Huge fungus (crimson/warped): Velors's
/// `minecraft:huge_fungus` live through the features
/// dispatcher (nether bounds 0..=127, sea level =
/// lava level). The valid-base check, height draws,
/// stem/hat walks and replaceable scan are Velors's;
/// the caller keeps only the attempt model (BDS rule
/// in `nether_decorate`). Overlay cells read as
/// stone/occupied. Stamp is the dispatcher's cells in
/// order via `dim_put_states` + `column_cell_states`
/// (bounds clipping is the decor contract), so stem
/// `axis` lands on `pillar_axis` and hat-vine `age`
/// on `weeping_vines_age` instead of collapsing to
/// default states under name-only `dim_put`;
/// weeping-vines plant cells collapse to the single
/// Bedrock `weeping_vines` name. Decode
/// errors log once and stamp nothing, never silently.
fn nether_fungus_tree(overlay: &mut Overlay, bounds: Bounds,
                      gen: &Gen, x: i32, y: i32, z: i32,
                      kind: &str, rng: &mut PyRandom) {
    let (base, stem, hat) = if kind == "crimson" {
        ("crimson_nylium", "crimson_stem", "nether_wart_block")
    } else {
        ("warped_nylium", "warped_stem", "warped_wart_block")
    };
    let json = format!(
        "{{\"type\":\"minecraft:huge_fungus\",\
          \"valid_base_block\":{{\"id\":\"minecraft:{base}\"}},\
          \"stem_state\":{{\"id\":\"minecraft:{stem}\",\
            \"properties\":{{\"axis\":\"y\"}}}},\
          \"hat_state\":{{\"id\":\"minecraft:{hat}\"}},\
          \"decor_state\":{{\"id\":\"minecraft:shroomlight\"}},\
          \"replaceable_blocks\":{{\
            \"type\":\"minecraft:matching_block_tag\",\
            \"tag\":\"minecraft:replaceable_by_mushrooms\"}},\
          \"planted\":false}}");
    let mut legacy = crate::features::LegacyRandom::new(
        (((rng.next_u32() as u64) << 32)
            | rng.next_u32() as u64) as i64);
    let block = |px, py, pz| {
        if overlay.contains_key(&(px, py, pz)) {
            return Some("minecraft:stone");
        }
        match nether_terrain_name(gen, px, py, pz, None) {
            "minecraft:air" => None,
            name => Some(name),
        }
    };
    let outcome =
        crate::features::velors_configured_feature_cells_in(
            &json, (x, y, z), &mut legacy, &block, None,
            0, 127, NETHER_LAVA_LEVEL, gen.seed);
    match outcome {
        Ok(outcome) => {
            for cell in outcome.cells {
                dim_put_states(
                    overlay, bounds,
                    cell.pos.0, cell.pos.1, cell.pos.2,
                    &column_bedrock_name(cell.name),
                    &column_cell_states(
                        cell.name, &cell.properties));
            }
        }
        Err(err) => {
            // Never swallow silently (wave-3 supervisor FIX):
            // a broken huge_fungus JSON/palette would otherwise
            // stamp nothing with no trace outside the test.
            // Log once per process -- this runs per decor roll,
            // so per-call logging would flood stderr per chunk.
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: huge_fungus decode failed \
                     (kind={kind} origin=({x},{y},{z})): {err}; \
                     stamping nothing (further fungus decode \
                     errors suppressed this process)"));
            });
        }
    }
}

/// Weeping-vine strand hanging from the crimson-forest
/// cavern ceiling (fungus-hat vines are Velors's own, in
/// `nether_fungus_tree` above): goal 1..=5 (1/7 doubled),
/// hanging into air only, never below `floor_y`. The
/// column itself is the live48
/// `weeping_vines_cells_under_ceiling` preset
/// (Velors `block_column` down, body
/// `weeping_vines_plant` cells over one aged
/// `weeping_vines` tip, age 23..=25): the local
/// single-layer `goal + 2` / cap `goal + 1` shape that
/// stamped every cell as the tip form with no age is
/// deleted. The goal roll stays caller calibration
/// (vanilla's weeping-vines height provider is not in
/// this repo) and passes as `total_height = goal + 1`.
/// `ceiling_name` is the REAL terrain + overlay name
/// at `(x, hat_y, z)` resolved by the caller before
/// any roll (occupied overlay cell = its actual
/// block, unknown runtime id = `None`, otherwise the
/// terrain name; never the read closure's stone
/// placeholder): the direction-gated live48
/// `column_support_survives`
/// (`ColumnSupportKind::WeepingVines`,
/// `ColumnDirection::Down`, `ceiling_name`) runs
/// here BEFORE the goal roll, so a rejected ceiling
/// stamps nothing and draws no goal rolls, and the
/// same name then gates the preset itself, which
/// re-checks it as the stamp owner (the gated entry
/// needs `total_height = goal + 1`, so it cannot be
/// the pre-roll check without drawing the goal
/// first). Stamp: write order via `dim_put_states`,
/// body cells as `minecraft:weeping_vines` with
/// `weeping_vines_age` 0, the tip with its drawn age;
/// if the per-cell clip (floor / occupied overlay /
/// terrain air) cuts the strand short, the last kept
/// cell is stamped as the tip with that age instead of
/// leaving a headless body. A malformed preset outcome
/// (non-vine cell, missing/out-of-range tip age) logs
/// once and stamps nothing, never a silent age drop.
fn weeping_vine_strand(overlay: &mut Overlay, bounds: Bounds,
                       gen: &Gen, x: i32, hat_y: i32, z: i32,
                       floor_y: i32,
                       ceiling_name: Option<&'static str>,
                       rng: &mut PyRandom) {
    // Ceiling gate before the goal roll (doc above):
    // direction-gated (WeepingVines / Down) so the
    // material predicate cannot be reused for an
    // inverted or velorstal column; unknown /
    // non-ceiling names fail closed here, drawing
    // nothing; the gated preset below re-checks
    // the same name before stamping.
    use crate::live48::block_column::{
        column_support_survives, ColumnDirection,
        ColumnSupportKind,
    };
    if !column_support_survives(
        ColumnSupportKind::WeepingVines,
        ColumnDirection::Down, ceiling_name)
    {
        return;
    }
    let mut goal = rng.randint(1, 5);
    if rng.randint(0, 6) == 0 {
        goal *= 2;
    }
    let read = nether_column_read(gen, overlay);
    let mut legacy = nether_legacy(rng);
    let outcome = crate::live48::block_column::
        weeping_vines_cells_under_ceiling(
            ceiling_name, goal + 1, (x, hat_y - 1, z),
            &mut legacy, &read, NETHER_LAVA_LEVEL,
            gen.seed);
    drop(read);
    let cells = match outcome {
        Ok(outcome) => outcome.cells,
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: weeping-vines preset \
                     decode failed (origin=({x}, {}, {z})): \
                     {err}; stamping nothing (further \
                     weeping preset errors suppressed this \
                     process)", hat_y - 1));
            });
            return;
        }
    };
    if cells.is_empty() {
        return;
    }
    // Validate the preset shape before stamping any
    // cell (see doc): body cells then exactly one aged
    // tip, in write order down the origin column.
    let tip_age = cells.last().and_then(|tip| {
        if tip.name != "weeping_vines" {
            return None;
        }
        match tip.properties.as_slice() {
            [("age", age)] => age.parse::<i64>().ok()
                .filter(|age| (23..=25).contains(age)),
            _ => None,
        }
    });
    let shape_ok = tip_age.is_some()
        && cells[..cells.len() - 1].iter().all(|cell| {
            cell.name == "weeping_vines_plant"
                && cell.properties.is_empty()
        })
        && cells.iter().enumerate().all(|(i, cell)| {
            cell.pos == (x, hat_y - 1 - i as i32, z)
        });
    if !shape_ok {
        static LOGGED: std::sync::Once =
            std::sync::Once::new();
        LOGGED.call_once(|| {
            crate::console::log(crate::console::Level::Warn, format!(
                "velors: weeping-vines preset \
                 outcome malformed ({} cells, origin=({x}, \
                 {}, {z})); stamping nothing (further \
                 malformed outcomes suppressed this \
                 process)", cells.len(), hat_y - 1));
        });
        return;
    }
    let tip_age = tip_age.expect("shape checked above");
    // Kept prefix under the old loop's stop conditions,
    // in write order: first failing cell ends the strand.
    let kept = cells.iter().take_while(|cell| {
        let (px, py, pz) = cell.pos;
        py >= floor_y
            && !overlay.contains_key(&(px, py, pz))
            && nether_terrain_name(gen, px, py, pz, None)
                == "minecraft:air"
    }).count();
    for (i, cell) in cells.iter().take(kept).enumerate() {
        // Last kept cell is the tip (the preset's own
        // tip, or promoted when the clip cut it).
        let age = if i + 1 == kept { tip_age } else { 0 };
        dim_put_states(
            overlay, bounds, cell.pos.0, cell.pos.1,
            cell.pos.2, "minecraft:weeping_vines",
            &[("weeping_vines_age".to_string(),
               StateValue::Int(age))]);
    }
}

/// Twisting-vine column growing up from warped nylium:
/// the live48 `twisting_vines_cells` preset (Velors
/// `block_column` up, air-only, goal height uniform
/// 1..=8 rolled first inside the preset). The local
/// uniform layer (2, 9) capped at 8 stamped cells is
/// deleted: it never produced height 1 and doubled
/// height 8 (preset doc). Stamp: write order via
/// `dim_put_states` preserving each cell's properties
/// (age included, should the preset carry one), under
/// the old per-cell clip (`py < ceiling`, no occupied
/// overlay cell, terrain air; first failing cell ends
/// the column). Decode errors / non-twisting cells log
/// once and stamp nothing.
fn twisting_vine_column(overlay: &mut Overlay, bounds: Bounds,
                        gen: &Gen, x: i32, floor: i32, z: i32,
                        ceiling: i32, rng: &mut PyRandom) {
    let read = nether_column_read(gen, overlay);
    let mut legacy = nether_legacy(rng);
    let outcome = crate::live48::block_column::
        twisting_vines_cells(
            (x, floor + 1, z), &mut legacy, &read,
            NETHER_LAVA_LEVEL, gen.seed);
    drop(read);
    let cells = match outcome {
        Ok(outcome) => outcome.cells,
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: twisting-vines preset \
                     decode failed (origin=({x}, {}, {z})): \
                     {err}; stamping nothing (further \
                     twisting preset errors suppressed this \
                     process)", floor + 1));
            });
            return;
        }
    };
    if cells.iter().any(|cell| {
        cell.name != "twisting_vines"
            || cell.pos.0 != x || cell.pos.2 != z
    }) {
        static LOGGED: std::sync::Once =
            std::sync::Once::new();
        LOGGED.call_once(|| {
            crate::console::log(crate::console::Level::Warn, format!(
                "velors: twisting-vines preset \
                 outcome malformed ({} cells, origin=({x}, \
                 {}, {z})); stamping nothing (further \
                 malformed outcomes suppressed this \
                 process)", cells.len(), floor + 1));
        });
        return;
    }
    for cell in &cells {
        let (px, py, pz) = cell.pos;
        if py >= ceiling
            || overlay.contains_key(&(px, py, pz))
            || nether_terrain_name(gen, px, py, pz, None)
                != "minecraft:air"
        {
            break;
        }
        dim_put_states(
            overlay, bounds, px, py, pz,
            &column_bedrock_name(cell.name),
            &column_cell_states(cell.name, &cell.properties));
    }
}

/// Overlay cells a delta may replace: plain terrain
/// materials only. Everything else an earlier decor
/// pass stamped (quartz/gold ore, ancient debris,
/// glowstone, fungus, bone, fire, structure cells) --
/// and any runtime id with no registry name (`None`)
/// -- is protected: wave-5 hardening, the old caller
/// classified all of those Solid, so Velors's walk
/// could eat ores/loot the ore loop had just placed.
fn delta_may_overwrite_overlay(name: Option<&str>) -> bool {
    matches!(name, Some(
        "minecraft:air" | "minecraft:basalt"
        | "minecraft:blackstone" | "minecraft:netherrack"
        | "minecraft:magma" | "minecraft:gravel"))
}

/// Classification for Velors's delta cavity check.
/// Terrain keeps Velors's own blocked set; overlay
/// cells are stricter (see above) -- only terrain
/// materials read Solid, air reads Air, the rest
/// Blocked. A previous delta's contents lava in the
/// overlay is therefore Blocked, its magma rim Solid,
/// matching vanilla's blocked-contents rule.
fn delta_block_class(name: Option<&str>, from_overlay: bool)
    -> crate::live48::delta::DeltaBlock
{
    use crate::live48::delta::DeltaBlock;
    match name {
        Some("minecraft:air") => DeltaBlock::Air,
        _ if from_overlay => {
            if delta_may_overwrite_overlay(name) {
                DeltaBlock::Solid
            } else {
                DeltaBlock::Blocked
            }
        }
        Some(
            "minecraft:bedrock" | "minecraft:nether_bricks"
            | "minecraft:nether_brick_fence"
            | "minecraft:nether_brick_stairs"
            | "minecraft:nether_wart" | "minecraft:chest"
            | "minecraft:spawner" | "minecraft:lava"
            | "minecraft:flowing_lava",
        ) => DeltaBlock::Blocked,
        Some(_) => DeltaBlock::Solid,
        None => DeltaBlock::Blocked,
    }
}

/// Overlay runtime id visible to a delta pass at `pos`:
/// the origin chunk's live overlay first (own pre-delta
/// decor plus this pass's earlier delta writes), else --
/// for a cell in a neighbouring chunk -- that chunk's
/// pre-delta decor overlay (`nether_pre_delta_overlay`),
/// so neighbour decor classifies/protects exactly like
/// own-chunk decor. `None` means no decor cell there and
/// the caller falls back to density terrain.
fn delta_visible_overlay_rt(overlay: &Overlay, cx: i32, cz: i32,
                            seed: i64, pos: (i32, i32, i32))
    -> Option<i32>
{
    if let Some(rt) = overlay.get(&pos) {
        return Some(*rt);
    }
    let (ncx, ncz) = (pos.0.div_euclid(16), pos.2.div_euclid(16));
    if (ncx, ncz) == (cx, cz) {
        return None;
    }
    nether_pre_delta_overlay(ncx, ncz, seed).get(&pos).copied()
}

/// One Velors `minecraft:delta_feature` stamp at a
/// BDS-rule origin (attempt model in `nether_decorate`;
/// size (0,4) / rim_size (0,2) are the vanilla
/// basalt-deltas configured values, asserted by the
/// caller since the BDS feature body is engine-internal
/// and ships no JSON on disk). Classification reads the
/// visible overlay first (own earlier decor/delta writes
/// and neighbouring chunks' pre-delta decor via
/// `delta_visible_overlay_rt`), then density
/// terrain; overlay cells are stricter than terrain
/// (`delta_block_class`): ores/glowstone/decor/unknown
/// ids are Blocked, never eaten by the walk. Stamp
/// re-check (wave-5 defence in depth): nether y range
/// only, and never over a protected overlay cell --
/// except this delta's own earlier rim/contents writes,
/// which Velors overwrites in order (contents over
/// rim).
fn stamp_nether_delta(overlay: &mut Overlay, bounds: Bounds,
                      cx: i32, cz: i32, gen: &Gen,
                      origin: (i32, i32, i32),
                      rng: &mut PyRandom) {
    // `live48::delta::vanilla_delta_cells` takes Velors's own
    // `velors_core::random::LegacyRandom`, not the
    // features.rs wrapper `nether_legacy` returns (check11
    // E0308). Same seed draw as `nether_legacy` (two
    // next_u32), and the wrapper wraps this exact type
    // with this exact seed, so the draw stream is
    // unchanged.
    let mut legacy =
        velors_core::random::LegacyRandom::new(
            (((rng.next_u32() as u64) << 32)
                | rng.next_u32() as u64) as i64);
    let cells = crate::live48::delta::vanilla_delta_cells(
        [origin.0, origin.1, origin.2],
        &mut legacy,
        |px, py, pz| {
            match delta_visible_overlay_rt(
                overlay, cx, cz, gen.seed, (px, py, pz))
            {
                Some(rt) => delta_block_class(
                    registry().by_hash.get(&rt)
                        .map(|(n, _)| n.as_str()),
                    true),
                None => delta_block_class(
                    Some(nether_terrain_name(
                        gen, px, py, pz, None)),
                    false),
            }
        });
    let mut own: HashSet<(i32, i32, i32)> = HashSet::new();
    for cell in cells {
        let pos = (cell.pos[0], cell.pos[1], cell.pos[2]);
        if !(0..=127).contains(&pos.1) {
            continue;
        }
        if !own.contains(&pos) {
            if let Some(rt) = delta_visible_overlay_rt(
                overlay, cx, cz, gen.seed, pos)
            {
                let name = registry()
                    .by_hash.get(&rt)
                    .map(|(n, _)| n.as_str());
                if !delta_may_overwrite_overlay(name) {
                    continue;
                }
            }
        }
        own.insert(pos);
        dim_put(overlay, bounds, pos.0, pos.1, pos.2,
                cell.bedrock_name());
    }
}

/// One Bedrock `minecraft:scatter_feature` offset draw:
/// gaussian x/z extent [-8, 8], y extent [-4, 4],
/// `coordinate_eval_order: zyx` (the shape every nether
/// ground-cover scatter on disk uses -- crimson/warped
/// roots + fungus, nether sprouts). Bedrock does not
/// document its gaussian sigma; extent/4 (x/z sigma 2,
/// y sigma 1, clamped to the extent, rounded) is the
/// stated interpretation here, BDS diff owed -- the
/// iteration counts and extents themselves are the BDS
/// JSON values, not calibration. Box-Muller on the
/// decor stream.
fn nether_scatter_offset(rng: &mut PyRandom) -> (i32, i32, i32) {
    fn gauss(rng: &mut PyRandom, sigma: f64, extent: i32) -> i32 {
        // u1 in (0, 1] so log is finite.
        let u1 = 1.0 - rng.random();
        let u2 = rng.random();
        let g = (-2.0 * u1.ln()).sqrt()
            * (2.0 * std::f64::consts::PI * u2).cos();
        (g * sigma).round().clamp(
            -(extent as f64), extent as f64) as i32
    }
    // zyx eval order: z draw, then y, then x.
    let dz = gauss(rng, 2.0, 8);
    let dy = gauss(rng, 1.0, 4);
    let dx = gauss(rng, 2.0, 8);
    (dx, dy, dz)
}

/// One BDS ground-cover scatter rule in `nether_decorate`:
/// `iterations` origin draws (x/z in-chunk columns, y
/// uniform [y_lo, y_hi]), origin column biome-gated to
/// `biome`, each origin scattered `scatter` times by
/// [`nether_scatter_offset`] and every scattered cell
/// landed through Velors's `minecraft:simple_block`
/// (BDS may_replace air + placement rules;
/// survivability unenforced in BDS for roots/fungus,
/// enforced by Velors here, stated in the module
/// header). Attempts whose origin column is another
/// biome draw their origin and stamp nothing, as a
/// biome-filtered vanilla attempt does. The occupied
/// map (pos -> preserved overlay read name) is
/// maintained across attempts and synced after every
/// stamp with the stamped block's own name, so a
/// later scatter cell reads earlier scatter decor as
/// itself, never as stone (home-biome lane perf;
/// semantics identical to rebuilding it per cell).
#[allow(clippy::too_many_arguments)]
fn stamp_nether_scatter(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    cx: i32, cz: i32, biome: i32, block: &'static str,
    iterations: i32, y_lo: i32, y_hi: i32, scatter: i32,
    rng: &mut PyRandom,
) {
    let mut occupied: HashMap<(i32, i32, i32), &'static str> =
        overlay.iter()
            .map(|(&pos, &rt)| {
                (pos, nether_overlay_read_name(rt))
            })
            .collect();
    for _ in 0..iterations {
        let x = cx * 16 + rng.randint(0, 15);
        let y = rng.randint(y_lo, y_hi);
        let z = cz * 16 + rng.randint(0, 15);
        if nether_biome_at(gen, x, z) != biome {
            continue;
        }
        for _ in 0..scatter {
            let (dx, dy, dz) = nether_scatter_offset(rng);
            let pos = (x + dx, y + dy, z + dz);
            if !(0..=127).contains(&pos.1)
                || occupied.contains_key(&pos)
            {
                continue;
            }
            stamp_nether_simple_block_occupied(
                overlay, bounds, gen, pos, block, rng,
                &occupied);
            if overlay.contains_key(&pos) {
                occupied.insert(pos, block);
            }
        }
    }
}

/// One BDS `soulsand_valley_fossil_surface_feature`
/// attempt (fossil attempt-model lane, module header):
/// 1 iteration/chunk, scatter_chance 2/6, origin x/z
/// uniform [0, 16] (the 16 in-chunk columns, as
/// everywhere here), y uniform [0, 124], origin biome
/// soulsand_valley, surface_pass. Draw order is the
/// JSON's (scatter, then x, y, z); BDS's internal draw
/// order is not on disk and is not claimed. The drawn
/// y is Velors's `nether_fossil::find_floor` scan
/// start (first air above a sturdy block, above sea
/// level): this file's column model has one cavern
/// floor, so a scan start at/below that floor rejects
/// instead of finding a lower cavity -- stated
/// divergence, BDS diff owed. The stamped shape is
/// still the LOCAL ribcage: Velors's piece needs
/// `minecraft:nether_fossils/fossil_1..14` templates,
/// which are not in the embedded template blobs (only
/// overworld `fossil/skull_*`/`spine_*` are), so no
/// Velors/vanilla shape claim -- only the attempt
/// model is sourced now. Stamp re-check (wave-5
/// defence): a rib cell stamps only over terrain air
/// with no overlay cell, so the fossil cannot eat
/// ores/decor the earlier passes stamped, where the
/// deleted surface-loop band overwrote them.
/// Returns whether any bone cell stamped.
fn stamp_nether_fossil_attempt(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    cx: i32, cz: i32, cols: &[NetherColumn],
    rng: &mut PyRandom,
) -> bool {
    if rng.random() >= 2.0 / 6.0 {
        return false;
    }
    let lx = rng.randint(0, 15);
    let y = rng.randint(0, 124);
    let lz = rng.randint(0, 15);
    let (floor, _ceiling, biome, pillar) =
        cols[(lx * 16 + lz) as usize];
    if biome != BIOME_SOULSAND_VALLEY || pillar
        || floor <= NETHER_LAVA_LEVEL || y <= floor
    {
        return false;
    }
    let (x, z) = (cx * 16 + lx, cz * 16 + lz);
    let base = floor + 1;
    let mut stamped = false;
    for i in 0..rng.randint(3, 6) {
        for (px, py, pz) in [
            (x + i, base, z),
            (x + i, base + 2, z - 1),
            (x + i, base + 2, z + 1),
            (x + i, base + 3, z),
        ] {
            if !overlay.contains_key(&(px, py, pz))
                && nether_terrain_name(gen, px, py, pz, None)
                    == "minecraft:air"
            {
                dim_put(overlay, bounds, px, py, pz,
                        "minecraft:bone_block");
                stamped = true;
            }
        }
    }
    stamped
}

/// BDS vine-cluster / basalt-pillar attempts (vine/
/// pillar attempt-model lane, module header): the
/// three rules on disk in tools/bds-compare --
/// `weeping_vines_cluster_feature` (10 iterations,
/// origin x/z [0, 16], y uniform [0, 124],
/// crimson_forest), `twisting_vines_cluster_feature`
/// (5, y [0, 120], warped_forest) and
/// `basalt_pillar_feature` (`Math.Random(10, 20)`
/// iterations, read as an inclusive integer draw,
/// y [0, 124], soulsand_valley) -- replacing the
/// deleted surface-loop roll bands. Draw order is
/// the JSON's (x, y, z); BDS's internal draw order
/// is not on disk and is not claimed. The bodies are
/// engine-internal (`_weeping_vines_cluster_feature`
/// etc.), so shapes stay the existing Velors
/// `block_column` stamps (weeping/twisting live48
/// presets, pillar layer 3..=9 cap 9) and
/// only the attempt model is sourced. Origin
/// reading, stated: the drawn y must land in the
/// column's cavern air (floor < y < ceiling, floor
/// above the lava level, not a pillar column;
/// weeping also keeps the old headroom >= 6) or the
/// attempt rejects, and the stamp snaps to the
/// ceiling/floor as the old caller did -- a
/// scan-from-any-y engine body would accept more
/// origins, BDS diff owed. The pillar column is
/// air-only (Velors allowed-placement matching air,
/// plus a terrain-air clip): it stops below the
/// first overhang/ceiling cell and never stamps
/// through terrain, and stops at the first occupied
/// overlay cell (wave-5 defence: never eat earlier
/// decor). Returns how many attempts stamped at
/// least one cell.
fn stamp_nether_vine_pillar_attempts(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    cx: i32, cz: i32, cols: &[NetherColumn],
    biome: i32, rng: &mut PyRandom,
) -> usize {
    // Direction-gated column support
    // (live48::block_column dispatch) for the
    // twisting and basalt arms: each passes its
    // column's actual direction (Up from the
    // floor; basalt shares one binding with its
    // stamp call below) with the real support-
    // cell name, before any goal/height roll. On
    // false the arm stamps nothing. The weeping
    // arm instead resolves its real ceiling name
    // and hands it to `weeping_vine_strand`,
    // whose pre-roll ceiling gate plus the gated
    // live48 preset own that check (no duplicate
    // caller-side dispatch check).
    use crate::live48::block_column::{
        column_support_survives, ColumnDirection,
        ColumnSupportKind,
    };
    let (iterations, y_hi) = match biome {
        BIOME_CRIMSON_FOREST => (10, 124),
        BIOME_WARPED_FOREST => (5, 120),
        BIOME_SOULSAND_VALLEY => (rng.randint(10, 20), 124),
        _ => return 0,
    };
    let mut stamped = 0usize;
    for _ in 0..iterations {
        let lx = rng.randint(0, 15);
        let y = rng.randint(0, y_hi);
        let lz = rng.randint(0, 15);
        let (floor, ceiling, col_biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if col_biome != biome || pillar
            || floor <= NETHER_LAVA_LEVEL
            || y <= floor || y >= ceiling
            || (biome == BIOME_CRIMSON_FOREST
                && ceiling - floor < 6)
        {
            continue;
        }
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        let before = overlay.len();
        match biome {
            BIOME_CRIMSON_FOREST => {
                // Weeping vines hang from the crimson
                // ceiling: gated live48 preset (goal
                // 1..=5, 1/7 doubled, rolled inside
                // the strand). Resolve the REAL name
                // at the ceiling cell before any roll
                // -- an occupied overlay cell reads
                // as its actual block (unknown
                // runtime id is None, fail-closed),
                // otherwise the terrain name -- and
                // pass it to the strand, which gates
                // on it before the goal roll and
                // hands it to
                // `weeping_vines_cells_under_ceiling`;
                // on a rejected ceiling it stamps
                // nothing and draws no goal rolls
                // (labelled RNG/density shift vs the
                // ungated stamp). No duplicate
                // caller-side support check here.
                let ceiling_name =
                    match overlay.get(&(x, ceiling, z)) {
                        Some(rt) => registry()
                            .by_hash
                            .get(rt)
                            .map(|(name, _)| name.as_str()),
                        None => Some(nether_terrain_name(
                            gen, x, ceiling, z, None)),
                    };
                weeping_vine_strand(
                    overlay, bounds, gen, x, ceiling, z,
                    floor + 2, ceiling_name, rng);
            }
            BIOME_WARPED_FOREST => {
                // Twisting vines grow up from warped
                // nylium: live48 preset (goal 1..=8
                // rolled first); the local layer
                // (2, 9) cap 8 shape is deleted.
                // Support gate (block_column lane):
                // the real name at the floor cell --
                // an occupied overlay cell reads as
                // its actual block (unknown runtime
                // id fails closed), otherwise the
                // terrain name -- must survive per
                // live48 before stamping; on false
                // stamp nothing (and draw no goal
                // roll).
                let support_survives = {
                    let support =
                        match overlay.get(&(x, floor, z)) {
                            Some(rt) => registry()
                                .by_hash
                                .get(rt)
                                .map(|(name, _)| {
                                    name.as_str()
                                }),
                            None => Some(
                                nether_terrain_name(
                                    gen, x, floor, z,
                                    None)),
                        };
                    column_support_survives(
                        ColumnSupportKind::TwistingVines,
                        ColumnDirection::Up, support)
                };
                if support_survives {
                    twisting_vine_column(
                        overlay, bounds, gen, x, floor,
                        z, ceiling, rng);
                }
            }
            _ => {
                // Basalt pillar: Velors
                // `block_column` (up), old height
                // 3..=9 kept, air-only: Velors's
                // obstruction scan truncates below
                // the first non-air cell and the clip
                // re-checks terrain air per cell, so
                // the pillar never stamps through an
                // overhang or into/through the
                // ceiling mass, and stops at the
                // first occupied overlay cell.
                // Support gate (block_column lane):
                // the real name at the floor cell --
                // an occupied overlay cell reads as
                // its actual block (unknown runtime
                // id fails closed), otherwise the
                // terrain name -- must survive per
                // live48 before stamping; on false
                // stamp nothing (and draw no height
                // roll).
                let direction = ColumnDirection::Up;
                let support_survives = {
                    let support =
                        match overlay.get(&(x, floor, z)) {
                            Some(rt) => registry()
                                .by_hash
                                .get(rt)
                                .map(|(name, _)| {
                                    name.as_str()
                                }),
                            None => Some(
                                nether_terrain_name(
                                    gen, x, floor, z,
                                    None)),
                        };
                    column_support_survives(
                        ColumnSupportKind::BasaltPillar,
                        direction, support)
                };
                if support_survives {
                    stamp_nether_column(
                        overlay, bounds, gen,
                        (x, floor + 1, z),
                        direction,
                        (3, 9), 9, "basalt", true,
                        rng,
                        |overlay, px, py, pz| {
                            py < ceiling
                                && !overlay.contains_key(
                                    &(px, py, pz))
                                && nether_terrain_name(
                                    gen, px, py, pz, None)
                                    == "minecraft:air"
                        });
                }
            }
        }
        if overlay.len() > before {
            stamped += 1;
        }
    }
    stamped
}

/// BDS `basalt_columns_feature` attempts: 5
/// iterations, origin x/z extent [0, 16] read as the
/// 16 in-chunk columns, y uniform [0, 124],
/// basalt_deltas, surface_pass. Draw order is the
/// JSON's (x, y, z). Origin reading as the vine/
/// pillar lane: drawn y in cavern air or reject,
/// stamp snaps to floor + 1 (the projected origin
/// contract: replaceable cell above support).
///
/// Shape is Velors's `minecraft:stepped_column_
/// cluster` via `live48::projected` (integrator lane,
/// 2026-12-16): the local `block_column` single
/// column (layer 2..=7 cap 7) that stood in for it
/// is deleted in this same change. Parameters are
/// NOT BDS-verified -- Bedrock keeps cluster_reach/
/// column_count/column_reach/height engine-internal
/// (`live48::projected::BEDROCK_PARAMS_BLOCKERS`) --
/// so the ranges are the conservative local
/// calibration `BASALT_COLUMNS_LOCAL_CALIBRATION`
/// recorded in `live48::projected`, pending the
/// BDS harvest diff; no vanilla claim. column_reach
/// is exactly 1, i.e. `HollowCentreContract::
/// RingOnly`: a lone column is a ring whose centre
/// only a neighbouring column can fill (projected
/// module doc), never AlwaysDead. Stamps are the
/// projected Bedrock conversion verbatim
/// (`minecraft:basalt` + `pillar_axis`), clipped to
/// the origin chunk (not the decor margin: cluster
/// spill into a neighbour chunk would double-stamp
/// under the 3x3 decor merge), y in nether range,
/// and never over an occupied overlay cell (stamp
/// re-checks occupancy fresh). Support reads the
/// REAL floor cell (column-support lane, mirroring
/// the weeping-ceiling / twisting-floor / basalt-
/// pillar gates above): the attempt entry's read
/// borrows the overlay registry name -- earlier
/// basalt as basalt (continue-through), a lava
/// floor as lava so Velors's `cannot_place_on`
/// refuses before sampling, an unknown runtime id
/// as `None` (air support, fail-closed) -- else
/// the terrain name; no stone flattening and no
/// per-attempt snapshot clone. Air-only per cell,
/// like the
/// basalt pillar: the projected config's
/// `can_replace` also admits lava, so the stamp
/// re-checks terrain air and never fills a lava
/// cell the walk replaced. The stamp also re-checks
/// REAL support below every cell, fail-closed: a
/// cluster column spilling onto a neighbour floor
/// that is overlay lava / flowing lava / an unknown
/// runtime id (or terrain lava / air) founds in
/// Velors's virtual walk inside that floor cell,
/// which occupancy then skips -- without this
/// re-check the cells above it would stamp floating
/// over lava/unknown. A cell stamps only on a cell
/// accepted earlier in this attempt (y-ascending
/// chain) or on known non-lava, non-air overlay /
/// terrain support. Cells are also clipped below
/// their own column's ceiling underside
/// (`py < ceiling`): a cluster column spilling into
/// a lower-ceiling neighbour column must not stamp
/// into/through that column's ceiling mass, which
/// the origin column's gate cannot see. Decode/
/// place errors log once
/// and stamp nothing. Returns how many attempts
/// stamped at least one cell.
fn stamp_nether_basalt_column_attempts(
    overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
    cx: i32, cz: i32, cols: &[NetherColumn],
    rng: &mut PyRandom,
) -> usize {
    use crate::live48::projected::{
        nether_basalt_columns_attempt_stamps,
        BASALT_COLUMNS_LOCAL_CALIBRATION,
    };
    // Local calibration, NOT BDS numbers (doc above);
    // the attempt entry hard-errors an AlwaysDead
    // range before any RNG draw, so no debug_assert
    // hollow-centre pin is needed at this call.
    let chunk_bounds =
        (cx * 16, cz * 16, cx * 16 + 16, cz * 16 + 16);
    let mut stamped = 0usize;
    for _ in 0..5 {
        let lx = rng.randint(0, 15);
        let y = rng.randint(0, 124);
        let lz = rng.randint(0, 15);
        let (floor, ceiling, col_biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if col_biome != BIOME_BASALT_DELTAS || pillar
            || floor <= NETHER_LAVA_LEVEL
            || y <= floor || y >= ceiling
        {
            continue;
        }
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        let before = overlay.len();
        let mut legacy = nether_legacy(rng);
        // Real-cell read (doc above): overlay registry
        // name (unknown id = None, fail-closed at the
        // floor support), else terrain name. The
        // attempt entry canonicalises Bedrock aliases
        // (flowing_lava -> lava, magma -> magma_block,
        // air -> None) so predicates never see a
        // stone placeholder for a named cell. Scoped
        // so the overlay borrow ends before stamping.
        let outcome = {
            let read = |px, py, pz| {
                match overlay.get(&(px, py, pz)) {
                    Some(rt) => registry()
                        .by_hash
                        .get(rt)
                        .map(|(name, _)| name.as_str()),
                    None => Some(nether_terrain_name(
                        gen, px, py, pz, None)),
                }
            };
            nether_basalt_columns_attempt_stamps(
                BASALT_COLUMNS_LOCAL_CALIBRATION,
                (x, floor + 1, z), &mut legacy, &read,
                chunk_bounds, gen.seed)
        };
        match outcome {
            Ok(outcome) => {
                // Y-ascending so a column's base is
                // decided before the cells it supports
                // (fail-closed chain below).
                let mut cells = outcome.cells;
                cells.sort_by_key(|c| {
                    (c.pos.1, c.pos.0, c.pos.2)
                });
                let mut accepted: HashSet<(i32, i32, i32)> =
                    HashSet::new();
                for cell in cells {
                    let (px, py, pz) = cell.pos;
                    // Per-cell ceiling clip: the cell's
                    // own column underside, not the
                    // origin column's (cluster spill).
                    // Bounds already clip to this chunk,
                    // so locals index `cols` directly;
                    // out-of-chunk cells drop here too.
                    let (lx, lz) =
                        (px - cx * 16, pz - cz * 16);
                    if !(0..=127).contains(&py)
                        || !(0..16).contains(&lx)
                        || !(0..16).contains(&lz)
                        || py >= cols[(lx * 16 + lz) as usize].1
                        || overlay.contains_key(&(px, py, pz))
                        || nether_terrain_name(
                            gen, px, py, pz, None)
                            != "minecraft:air"
                    {
                        continue;
                    }
                    // Fail-closed support re-check
                    // (doc above): accepted cell below,
                    // else real support -- known
                    // non-lava non-air overlay name
                    // (unknown id = None = no support)
                    // or non-lava non-air terrain.
                    let below = (px, py - 1, pz);
                    let supported =
                        accepted.contains(&below)
                        || match overlay.get(&below) {
                            Some(rt) => matches!(
                                registry().by_hash.get(rt)
                                    .map(|(n, _)| n.as_str()),
                                Some(name)
                                    if name
                                        != "minecraft:air"
                                        && name
                                            != "minecraft:lava"
                                        && name
                                            != "minecraft:\
                                            flowing_lava"),
                            None => !matches!(
                                nether_terrain_name(
                                    gen, below.0, below.1,
                                    below.2, None),
                                "minecraft:air"
                                    | "minecraft:lava"
                                    | "minecraft:flowing_lava"),
                        };
                    if !supported {
                        continue;
                    }
                    let states: Vec<(String, StateValue)> =
                        cell.states.into_iter()
                            .map(|(k, v)| {
                                (k, StateValue::Str(v))
                            })
                            .collect();
                    dim_put_states(
                        overlay, bounds, px, py, pz,
                        cell.bedrock_id, &states);
                    if overlay.contains_key(&(px, py, pz)) {
                        accepted.insert((px, py, pz));
                    }
                }
            }
            Err(err) => {
                static LOGGED: std::sync::Once =
                    std::sync::Once::new();
                LOGGED.call_once(|| {
                    crate::console::log(crate::console::Level::Warn, format!(
                        "velors: projected basalt \
                         columns decode/place failed \
                         (origin=({x}, {}, {z})): {err}; \
                         stamping nothing (further \
                         projected errors suppressed this \
                         process)", floor + 1));
                });
            }
        }
        if overlay.len() > before {
            stamped += 1;
        }
    }
    stamped
}

fn nether_decorate(overlay: &mut Overlay, bounds: Bounds,
                   cx: i32, cz: i32, gen: &Gen) {
    let mut rng = PyRandom::new(seed_mix(
        gen.seed,
        &[SeedPart::Str("nether_decor"), SeedPart::Int(cx as i64),
          SeedPart::Int(cz as i64)],
    ));
    let cols = nether_columns(gen, cx, cz);
    // Pre-delta stage (ores / soul sand / replace-blobs /
    // glowstone / surface loop) extracted so a neighbouring
    // chunk's delta classification can read this chunk's
    // decor as of the delta pass (see
    // `nether_pre_delta_overlay`); the decor RNG stream and
    // stamp order are unchanged.
    nether_decor_pre_delta(overlay, bounds, cx, cz, gen,
                           &cols, &mut rng);
    // BDS attempt-model rules (attempt-model lane,
    // module header): delta + huge fungus attempts are
    // the BDS 1.21.50.10 feature rules on disk, not the
    // deleted surface-loop roll gates. Origin draws in
    // JSON axis order (x, y, z); x/z extent [0, 16]
    // reads as the 16 in-chunk columns, as everywhere
    // here. Origin-column biome filter; attempts in
    // another biome draw their origin and stamp
    // nothing. Delta attempts use their own per-feature
    // stream (below), so no decor-stream shift needs
    // confining for delta; the chunk guard only skips
    // work in chunks with no basalt-deltas column.
    // Order: after the
    // surface loop, before ground-cover scatter, so
    // huge fungi stamp before scatter can block them;
    // delta/forest biomes are disjoint, so their
    // relative order is stream-only. Vanilla
    // surface_pass order between these rules is not on
    // disk and is not claimed.
    if cols.iter().any(|c| c.2 == BIOME_BASALT_DELTAS) {
        // `delta_feature`: 50 iterations, y uniform
        // [0, 124], basalt_deltas. No origin pre-check:
        // Velors's cavity check is per walked cell, a
        // failing origin does not fail the walk. Attempts
        // draw from a dedicated per-feature stream seeded
        // by world seed + chunk (placed-feature shape), not
        // the shared decor stream: a delta's origins/shape
        // no longer depend on how many ore/glowstone/surface
        // draws preceded them, and delta draws no longer
        // shift the fungus/scatter stream. The exact BDS
        // seed derivation is not on disk and not claimed;
        // a BDS origin diff owns re-pinning it.
        let mut delta_rng = PyRandom::new(seed_mix(
            gen.seed,
            &[SeedPart::Str("delta_feature"),
              SeedPart::Int(cx as i64),
              SeedPart::Int(cz as i64)],
        ));
        for _ in 0..50 {
            let x = cx * 16 + delta_rng.randint(0, 15);
            let y = delta_rng.randint(0, 124);
            let z = cz * 16 + delta_rng.randint(0, 15);
            if nether_biome_at(gen, x, z)
                != BIOME_BASALT_DELTAS
            {
                continue;
            }
            stamp_nether_delta(
                overlay, bounds, cx, cz, gen, (x, y, z),
                &mut delta_rng);
        }
    }
    for (biome, kind, nylium) in [
        (BIOME_CRIMSON_FOREST, "crimson",
         "minecraft:crimson_nylium"),
        (BIOME_WARPED_FOREST, "warped",
         "minecraft:warped_nylium"),
    ] {
        if !cols.iter().any(|c| c.2 == biome) {
            continue;
        }
        // `huge_crimson_fungus_feature` /
        // `huge_warped_fungus_feature`: 8 iterations,
        // y uniform [0, 120], home forest. The drawn y
        // is consumed and the origin snaps to the
        // column cavern floor + 1 (module header:
        // random-y would extinguish fungi through
        // Velors's valid-base check; the BDS body's
        // surface scan is the stated assumption).
        // Pre-check is the exact valid-base read
        // Velors would make (terrain nylium at the
        // floor, no overlay cell there -- overlay
        // reads stone to the body), so a rejecting
        // origin draws no legacy seed; no headroom
        // gate, Velors's depth check and replaceable
        // scan decide the rest.
        for _ in 0..8 {
            let lx = rng.randint(0, 15);
            let _y = rng.randint(0, 120);
            let lz = rng.randint(0, 15);
            let (floor, _ceiling, col_biome, pillar) =
                cols[(lx * 16 + lz) as usize];
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            if col_biome != biome || pillar
                || floor <= NETHER_LAVA_LEVEL
                || overlay.contains_key(&(x, floor, z))
                || nether_terrain_name(gen, x, floor, z, None)
                    != nylium
            {
                continue;
            }
            nether_fungus_tree(overlay, bounds, gen, x,
                               floor + 1, z, kind, &mut rng);
        }
    }
    // BDS fossil attempt (fossil attempt-model lane,
    // module header): beside the delta/fungus attempt
    // rules above, before ground-cover scatter. The
    // chunk-level soul-valley guard confines the
    // decor-stream shift to soul chunks (replace-blobs
    // precedent); shape stays the local ribcage until
    // the nether_fossil templates land in the embedded
    // blobs.
    if cols.iter().any(|c| c.2 == BIOME_SOULSAND_VALLEY) {
        stamp_nether_fossil_attempt(
            overlay, bounds, gen, cx, cz, &cols, &mut rng);
    }
    // BDS vine-cluster / basalt-pillar attempts (vine/
    // pillar attempt-model lane, module header): beside
    // the delta/fungus/fossil attempt rules above,
    // before ground-cover scatter. Chunk-level biome
    // guards confine the decor-stream shift to
    // crimson/warped/soul chunks (replace-blobs
    // precedent); the pillar stamp stops at occupied
    // overlay cells, so it cannot eat the fossil or
    // huge fungi stamped just above.
    for biome in [BIOME_CRIMSON_FOREST, BIOME_WARPED_FOREST,
                  BIOME_SOULSAND_VALLEY] {
        if cols.iter().any(|c| c.2 == biome) {
            stamp_nether_vine_pillar_attempts(
                overlay, bounds, gen, cx, cz, &cols, biome,
                &mut rng);
        }
    }
    // BDS basalt-column attempts (basalt-columns
    // attempt-model lane, module header): beside the
    // delta/fungus/fossil/vine rules above, before
    // ground-cover scatter. The chunk-level delta
    // guard confines the decor-stream shift to delta
    // chunks (replace-blobs precedent).
    if cols.iter().any(|c| c.2 == BIOME_BASALT_DELTAS) {
        stamp_nether_basalt_column_attempts(
            overlay, bounds, gen, cx, cz, &cols, &mut rng);
    }
    // Ground-cover scatter (scatter + home-biome
    // lanes, module header): BDS rules on disk, x/z
    // origin extent [0, 16] reading as the 16 in-chunk
    // columns as everywhere in this file. Cross-biome
    // pair (no prior implementation): crimson roots
    // in the soul sand valley (`crimson_roots_soul_
    // sand_valley_feature`: 1 iteration, origin y
    // uniform [0, 120], scatter 64) and warped fungus
    // in the crimson forest (`warped_fungus_crimson_
    // feature`: 2 iterations, origin y [33, 120],
    // scatter 24). Home-biome forest rules (replacing
    // the surface loop's deleted choice branches):
    // crimson roots (`crimson_roots_feature`: 80,
    // y [0, 120], scatter 64), crimson fungus
    // (`crimson_feature`: 24, y [33, 120], scatter
    // 24), warped roots (`warped_roots_feature`: 32,
    // y [0, 120], scatter 64), nether sprouts
    // (`nether_sprouts_feature_rules`: 128, y [0, 120],
    // scatter 64), warped fungus (`warped_fungus_
    // feature`: 20, y [33, 120], scatter 24). Feature
    // bodies are single_block, may_replace air,
    // placement rules on; survivability enforced by
    // BDS only for sprouts, by Velors simple_block
    // for all here (stated divergence, header).
    // Chunk-level biome guards confine the decor-
    // stream shift to soul/forest chunks (replace-
    // blobs precedent); the lava-fall roll below
    // shifts in those chunks, its gate does not.
    // Order after the surface loop: huge fungi stamp
    // first, ground cover cannot block a tree.
    if cols.iter().any(|c| c.2 == BIOME_SOULSAND_VALLEY) {
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_SOULSAND_VALLEY, "minecraft:crimson_roots",
            1, 0, 120, 64, &mut rng);
    }
    if cols.iter().any(|c| c.2 == BIOME_CRIMSON_FOREST) {
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_CRIMSON_FOREST, "minecraft:warped_fungus",
            2, 33, 120, 24, &mut rng);
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_CRIMSON_FOREST, "minecraft:crimson_roots",
            80, 0, 120, 64, &mut rng);
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_CRIMSON_FOREST, "minecraft:crimson_fungus",
            24, 33, 120, 24, &mut rng);
    }
    if cols.iter().any(|c| c.2 == BIOME_WARPED_FOREST) {
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_WARPED_FOREST, "minecraft:warped_roots",
            32, 0, 120, 64, &mut rng);
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_WARPED_FOREST, "minecraft:nether_sprouts",
            128, 0, 120, 64, &mut rng);
        stamp_nether_scatter(
            overlay, bounds, gen, cx, cz,
            BIOME_WARPED_FOREST, "minecraft:warped_fungus",
            20, 33, 120, 24, &mut rng);
    }
    // rare lava fall from the ceiling
    if rng.random() < 0.10 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let (floor, ceiling, _biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if !pillar {
            for y in (floor + 1).max(NETHER_LAVA_LEVEL + 1)..ceiling {
                dim_put(overlay, bounds, cx * 16 + lx, y, cz * 16 + lz,
                        "minecraft:flowing_lava");
            }
        }
    }
}

/// Pre-delta nether decor stage: everything
/// `nether_decorate` stamps before the BDS attempt-model
/// delta pass (ores, soul-sand blobs, replace-blobs,
/// glowstone, surface loop), in the original order on the
/// caller's decor RNG stream. Extracted unchanged so
/// `nether_pre_delta_overlay` can reproduce a neighbour
/// chunk's overlay as of the delta pass for delta cavity
/// classification; this stage never reads neighbour decor,
/// so reproducing it cannot recurse.
fn nether_decor_pre_delta(overlay: &mut Overlay, bounds: Bounds,
                          cx: i32, cz: i32, gen: &Gen,
                          cols: &[NetherColumn],
                          mut rng: &mut PyRandom) {
    // Ores: quartz + gold veins (vanilla counts/sizes: quartz 16
    // veins of up to 14, gold 10 of up to 10; the old size 7/6 gave
    // quartz 22.8/chunk vs BDS 115.8), ancient debris (buried).
    // Vein geometry is Velors's `minecraft:ore`
    // (`OreFeature::place` sphere chain via
    // `features::ore_blob_cells`); the homemade
    // random-box scatter is deleted. Attempt counts,
    // sizes, y ranges and the netherrack / debris
    // air-touch filters are unchanged, so no vein can
    // land where the old scatter could not stamp ore --
    // Velors cells are distinct blob cells instead of
    // box rolls that could repeat a cell.
    for (ore, veins, size, y_lo, y_hi) in [
        ("minecraft:quartz_ore", 16, 14, 10, 117),
        ("minecraft:nether_gold_ore", 10, 10, 10, 117),
        // Ancient debris: one larger buried vein + one small vein.
        ("minecraft:ancient_debris", 1, 3, 8, 22),
        ("minecraft:ancient_debris", 1, 2, 8, 22),
    ] {
        for _v in 0..veins {
            let vx = cx * 16 + rng.randint(0, 15);
            let vz = cz * 16 + rng.randint(0, 15);
            let vy = rng.randint(y_lo, y_hi);
            let mut legacy = nether_legacy(&mut rng);
            for (x, y, z) in crate::features::ore_blob_cells(
                size, (vx, vy, vz), &mut legacy)
            {
                if !(5..=122).contains(&y)
                    || nether_terrain_name(gen, x, y, z, None)
                        != "minecraft:netherrack"
                {
                    continue;
                }
                if ore == "minecraft:ancient_debris"
                    && [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0),
                        (0, 0, 1), (0, 0, -1)]
                        .iter()
                        .any(|&(dx, dy, dz)| {
                            nether_terrain_name(gen, x + dx, y + dy,
                                                z + dz, None)
                                == "minecraft:air"
                        })
                {
                    continue; // debris never generates touching air
                }
                dim_put(overlay, bounds, x, y, z, ore);
            }
        }
    }
    // Soul-sand underground blobs (soul-sand lane,
    // module header): BDS 1.21.50.10 on disk --
    // `feature_rules/nether_soul_sand_underground_
    // feature_rules.json` (underground_pass, biome tag
    // soulsand_valley, 12 iterations/chunk, x/z extent
    // [0,16], y uniform [0,32]) placing
    // `features/nether_soul_sand_underground_feature
    // .json` (`minecraft:ore_feature`, count 12,
    // places soul_sand, may_replace netherrack only).
    // This feature had NO implementation here before
    // this lane (soul sand existed only as the surface
    // depth rule); the vein shape is Velors's
    // `minecraft:ore` blob (`features::ore_blob_cells`,
    // size = the BDS count), the same entry the quartz/
    // gold/debris loop above uses. Boundary choices,
    // stated: x/z extent [0,16] reads as the 16 in-chunk
    // columns (0..=15, every other rule in this file);
    // the biome filter tests the ORIGIN column and blob
    // spill is not clipped per cell (vanilla feature
    // semantics, replace-blobs precedent); stamps
    // require terrain exactly netherrack (the BDS
    // may_replace set -- surface soul soil/sand, shore
    // gravel/magma, bedrock and the gravel/blackstone
    // hash cells are all protected by that one check)
    // and an unoccupied overlay cell, so the quartz/
    // gold/debris stamped just above cannot be eaten.
    // Order is underground_pass: after the ore loop,
    // before replace-blobs/glowstone/surface rolls,
    // which may still overwrite these cells. The
    // chunk-level soul-valley guard confines the decor
    // stream shift to chunks containing a soul-valley
    // column (replace-blobs precedent); attempts whose
    // origin column is another biome draw their origin
    // and stamp nothing, as a biome-filtered vanilla
    // attempt does. No census bound is touched: there
    // is no soul_sand assert to weaken, and the quartz
    // loop above is upstream of the stream shift.
    if cols.iter().any(|c| c.2 == BIOME_SOULSAND_VALLEY) {
        for _ in 0..12 {
            let x = cx * 16 + rng.randint(0, 15);
            let z = cz * 16 + rng.randint(0, 15);
            let y = rng.randint(0, 32);
            if nether_biome_at(gen, x, z)
                != BIOME_SOULSAND_VALLEY
            {
                continue;
            }
            let mut legacy = nether_legacy(&mut rng);
            for (px, py, pz) in crate::features::ore_blob_cells(
                12, (x, y, z), &mut legacy)
            {
                if !(0..=127).contains(&py)
                    || overlay.contains_key(&(px, py, pz))
                    || nether_terrain_name(gen, px, py, pz, None)
                        != "minecraft:netherrack"
                {
                    continue;
                }
                dim_put(overlay, bounds, px, py, pz,
                        "minecraft:soul_sand");
            }
        }
    }
    // Velors replace-blobs (live48 borrowing stamps):
    // basalt/blackstone shells replacing netherrack in
    // basalt deltas, Velors's
    // `ReplaceBlobsFeature::place` via
    // `nether_replace_blob_stamps_borrowing`. The local
    // subsurface band that painted delta interiors is
    // deleted in this same change (module header,
    // replace-blobs lane) -- wiring alone would starve
    // the netherrack target predicate, deleting alone
    // would leave plain netherrack. Order: after the ore
    // loop, so the occupancy guard protects quartz/gold/
    // debris already stamped (their terrain reads
    // netherrack; occupancy is the only protection);
    // before glowstone/surface rolls, which may still
    // overwrite blob cells -- whether that matches
    // vanilla decoration order is part of the BDS gate,
    // not settled here. Try counts are Java
    // placed-feature data (basalt 75 / blackstone 25,
    // radius 3..=7, origin y 0..=127), NOT
    // Bedrock-verified: BDS basalt-deltas origin diff
    // still owed before any vanilla claim (header).
    // The chunk-level delta guard confines the decor
    // stream shift (origin draws + legacy seeds) to
    // chunks containing a delta column; non-delta chunks
    // draw nothing. Collect -> stamp -> next try, never
    // batched: the borrowing entry snapshots occupancy
    // at try start, so a batched later try would
    // re-target cells an earlier blob stamped. Biome
    // spill is not clipped per cell (origin-gated, as
    // vanilla); chunk spill reaches the decor margin
    // (bounds is chunk +-6, merged 3x3 by the caller),
    // only the extreme 7th cell is clipped and lost.
    if cols.iter().any(|c| c.2 == BIOME_BASALT_DELTAS) {
        use crate::live48::replace_blobs::{
            nether_replace_blob_stamps_borrowing, ReplaceBlobKind,
        };
        // Terrain-only cache shared across kinds/tries
        // (same netherrack target for both kinds);
        // occupancy is re-checked fresh on every probe,
        // never cached across tries.
        let mut terrain_cache: HashMap<(i32, i32, i32), bool> =
            HashMap::new();
        for kind in [ReplaceBlobKind::Basalt,
                     ReplaceBlobKind::Blackstone] {
            for _ in 0..kind.java_tries_per_chunk() {
                let x = cx * 16 + rng.randint(0, 15);
                let z = cz * 16 + rng.randint(0, 15);
                let y = rng.randint(0, 127);
                if nether_biome_at(gen, x, z)
                    != BIOME_BASALT_DELTAS
                {
                    continue;
                }
                let mut legacy = nether_legacy(&mut rng);
                let stamps = {
                    let occupied = &*overlay;
                    let cache = &mut terrain_cache;
                    nether_replace_blob_stamps_borrowing(
                        kind, (x, y, z), &mut legacy,
                        |px, py, pz| {
                            !occupied
                                .contains_key(&(px, py, pz))
                                && *cache
                                    .entry((px, py, pz))
                                    .or_insert_with(|| {
                                        nether_terrain_name(
                                            gen, px, py, pz, None)
                                            == kind.target_name()
                                    })
                        })
                };
                for stamp in stamps {
                    // live48 one-call stamp gate: bounds
                    // (x/z half-open + nether y) AND fresh
                    // occupancy, short-circuited exactly
                    // as the open-coded pair it replaces.
                    if stamp.is_stampable(bounds, |pos| {
                        overlay.contains_key(&pos)
                    }) {
                        dim_put(overlay, bounds, stamp.pos.0,
                                stamp.pos.1, stamp.pos.2,
                                stamp.bedrock_name());
                    }
                }
            }
        }
    }
    // Glowstone clusters hanging from the ceiling: usually none or
    // one cluster per chunk. The cluster-count gate and the
    // in-chunk origin column are the old local loop's, unchanged
    // (30% none / 59.5% one / 10.5% two; BDS 6.4 cells/chunk was
    // calibrated against the old ~8-cell patch, so density moves
    // up with the bigger Velors cluster -- census re-pin owed,
    // gate NOT weakened to hide it, module header lane 3). The
    // cluster shape is Velors's `random_neighbor_spread` via
    // `stamp_nether_glowstone_cluster`; the homemade 3x3 patch
    // loop is deleted. Seed origin is ceiling-2, the highest
    // cell passing vanilla's empty-above guard (ceiling-1 is
    // capped by the ceiling itself and always rejects).
    let clusters = if rng.random() < 0.30 {
        0
    } else if rng.random() < 0.85 {
        1
    } else {
        2
    };
    for _i in 0..clusters {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let ceiling = cols[(lx * 16 + lz) as usize].1;
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        stamp_nether_glowstone_cluster(
            overlay, bounds, gen, (x, ceiling - 2, z), &mut rng);
    }
    // surface features per biome
    for _i in 0..28 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let (floor, _ceiling, biome, pillar) =
            cols[(lx * 16 + lz) as usize];
        if pillar || floor <= NETHER_LAVA_LEVEL {
            continue;
        }
        let (x, z, y) = (cx * 16 + lx, cz * 16 + lz, floor + 1);
        let roll = rng.random();
        match biome {
            BIOME_CRIMSON_FOREST | BIOME_WARPED_FOREST => {
                // Huge fungus is the BDS
                // `huge_*_fungus_feature` rule below the
                // surface loop (attempt-model lane),
                // ground cover is the BDS scatter rules
                // there too (home-biome lane), and the
                // weeping/twisting vine clusters are
                // the BDS cluster rules there too (vine/
                // pillar attempt-model lane). The old
                // fungus/choice/vine roll bands are
                // no-ops here; the roll draw itself is
                // kept so the decor stream position of
                // the remaining bands does not move.
            }
            BIOME_SOULSAND_VALLEY => {
                // Fossil is the BDS
                // `soulsand_valley_fossil_surface_feature`
                // rule below the surface loop (fossil
                // attempt-model lane) and the basalt
                // pillar is the BDS `basalt_pillar_
                // feature` rule there too (vine/pillar
                // attempt-model lane); the old roll <
                // 0.03 ribcage, 0.10..0.16 pillar and
                // 0.16..0.19 bone-line bands are no-ops
                // here so the soul-fire band keeps its
                // exact probability.
                if (0.03..0.10).contains(&roll) {
                    stamp_nether_simple_block(
                        overlay, bounds, gen, (x, y, z),
                        "minecraft:soul_fire", &mut rng);
                }
            }
            BIOME_BASALT_DELTAS => {
                // Delta patches are the BDS
                // `delta_feature` rule below the surface
                // loop (attempt-model lane) and basalt
                // columns are the BDS
                // `basalt_columns_feature` rule there
                // too (basalt-columns attempt-model
                // lane); the old roll < 0.14 delta band
                // and 0.14..0.24 column band are no-ops
                // here, the roll draw kept so the decor
                // stream position does not move.
            }
            _ => {
                // nether wastes
                if roll < 0.08 {
                    let block = *rng.choice(&[
                        "minecraft:brown_mushroom",
                        "minecraft:red_mushroom",
                    ]);
                    stamp_nether_simple_block(
                        overlay, bounds, gen, (x, y, z),
                        block, &mut rng);
                } else if roll < 0.13 {
                    // Fire patch on the wastes floor.
                    for (dx, dz) in [(0, 0), (1, 0), (0, 1),
                                     (-1, 0), (0, -1)] {
                        if rng.random() < 0.6 {
                            // Velors simple_block: a
                            // patch cell whose neighbour
                            // column floor is lower no
                            // longer floats -- survival
                            // rejects it.
                            stamp_nether_simple_block(
                                overlay, bounds, gen,
                                (x + dx, y, z + dz),
                                "minecraft:fire", &mut rng);
                        }
                    }
                } else if roll < 0.17
                    && floor <= NETHER_LAVA_LEVEL + 6
                {
                    dim_put(overlay, bounds, x, floor, z,
                            "minecraft:magma");
                }
            }
        }
    }
}

/// Cache of pre-delta decor overlays, keyed like
/// `dim_decor_cache` without the dimension (nether only).
fn nether_pre_delta_cache()
    -> &'static DashMap<(i32, i32, i64), Arc<Overlay>>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i64), Arc<Overlay>>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// A nether chunk's decor overlay as of just before the
/// delta pass, reproduced deterministically from the same
/// seed stream `nether_decorate` runs (pre-delta stage
/// only; the RNG state after it is discarded, the chunk's
/// own decor run replays the stage on its live stream).
/// Delta classification/stamp protection consult this for
/// cells in neighbouring chunks, so neighbour ores /
/// glowstone / surface decor are Blocked to the cavity
/// check exactly as own-chunk decor is, instead of
/// invisible until the 3x3 merge stamps over them. The
/// neighbour's own delta cells are not in here (delta
/// passes do not classify each other); contents-vs-rim
/// conflicts between neighbouring deltas resolve at merge
/// in `dim_chunk_overlay` (source lava beats magma rim).
fn nether_pre_delta_overlay(cx: i32, cz: i32, seed: i64)
    -> Arc<Overlay>
{
    let key = (cx, cz, seed);
    if let Some(hit) = nether_pre_delta_cache().get(&key) {
        return hit.clone();
    }
    let mut blocks = Overlay::default();
    let bounds = (cx * 16 - 6, cz * 16 - 6,
                  cx * 16 + 22, cz * 16 + 22);
    let gen = Gen::new(seed);
    let mut rng = PyRandom::new(seed_mix(
        seed,
        &[SeedPart::Str("nether_decor"),
          SeedPart::Int(cx as i64), SeedPart::Int(cz as i64)],
    ));
    let cols = nether_columns(&gen, cx, cz);
    nether_decor_pre_delta(&mut blocks, bounds, cx, cz, &gen,
                           &cols, &mut rng);
    let blocks = Arc::new(blocks);
    if nether_pre_delta_cache().len() > 1024 {
        nether_pre_delta_cache().clear();
    }
    nether_pre_delta_cache().insert(key, blocks.clone());
    blocks
}

/// Chorus plant: Velors's `ChorusPlantFeature` live
/// through `features::velors_chorus_cells_in` (End
/// bounds 0..=255, the Bedrock build range; terrain
/// itself is y 0..127). The local minimal synthetic
/// registry (air/cave/void/end stone + 64 connection
/// states + flower ages) and its FeatureWorld adapter
/// are deleted: the features palette's `veg_tags`
/// binds `minecraft:supports_chorus_plant` (end stone)
/// and `supports_chorus_flower` (chorus_plant), which
/// was the stated reason this module carried its own.
/// Kept at this boundary, unchanged: the caller's
/// attempt count/gate (`end_decorate`), the overlay
/// snapshot semantics (occupied reads as end stone --
/// non-empty, support only from below, exactly the
/// deleted adapter's answer), the decor-stream legacy
/// seeding, and the Bedrock name collapse (connection
/// states -> single `chorus_plant`, flower age ->
/// `chorus_flower`; Bedrock updates connections on
/// placement). Stamp re-check (wave-5 defence in
/// depth): only plant/flower cells within branch reach
/// (|dx|,|dz| < 8, the existing test's radius), at or
/// above the root, y 0..=255, over terrain air with no
/// overlay cell, are stamped -- a vendored change
/// emitting a far/unknown cell cannot stamp garbage.
/// Chorus radius floor per stamp: every stamped cell
/// also clears radius >= 990 from the origin. The gate
/// root is at radius >= 1000 and branch reach displaces
/// a cell at most sqrt(7^2+7^2) < 9.9, so a legitimate
/// stamp is always > 990.1 and this floor never clips
/// one; it only stops a caller/gate regression from
/// stamping chorus inside the void ring.
/// Decode errors log once and stamp nothing, never
/// silently (fungus precedent; the old adapter path
/// swallowed place errors with a bare return).
fn chorus_tree(overlay: &mut Overlay, bounds: Bounds, gen: &Gen,
               x: i32, y: i32, z: i32, rng: &mut PyRandom) {
    let read = |px, py, pz| {
        if overlay.contains_key(&(px, py, pz))
            || end_terrain_name(gen, px, py, pz, None)
                == "minecraft:end_stone"
        {
            Some("minecraft:end_stone")
        } else {
            None
        }
    };
    let mut legacy = nether_legacy(rng);
    let outcome = crate::features::velors_chorus_cells_in(
        (x, y, z), &mut legacy, &read, 0, 255);
    match outcome {
        Ok(outcome) => {
            for cell in outcome.final_cells() {
                let (px, py, pz) = cell.pos;
                let name = match cell.name {
                    "chorus_plant" => "minecraft:chorus_plant",
                    "chorus_flower" => "minecraft:chorus_flower",
                    _ => continue,
                };
                if !(0..=255).contains(&py) || py < y
                    || (px as i64 - x as i64).abs() >= 8
                    || (pz as i64 - z as i64).abs() >= 8
                    || (px as i64) * (px as i64)
                        + (pz as i64) * (pz as i64)
                        < 990 * 990
                    || overlay.contains_key(&(px, py, pz))
                    || end_terrain_name(gen, px, py, pz, None)
                        != "minecraft:air"
                {
                    continue;
                }
                dim_put(overlay, bounds, px, py, pz, name);
            }
        }
        Err(err) => {
            static LOGGED: std::sync::Once =
                std::sync::Once::new();
            LOGGED.call_once(|| {
                crate::console::log(crate::console::Level::Warn, format!(
                    "velors: chorus decode failed \
                     (origin=({x}, {y}, {z})): {err}; \
                     stamping nothing (further chorus \
                     decode errors suppressed this \
                     process)"));
            });
        }
    }
}

fn end_decorate(overlay: &mut Overlay, bounds: Bounds,
                cx: i32, cz: i32, gen: &Gen) {
    // Production path: the real Velors End diagnostic,
    // quart x/z at quart Y 16, exactly as before. The
    // sampler seam below exists only so a test can
    // inject a diagnostic error -- the real diagnostic
    // does not error on demand, so without the seam the
    // fail-closed arm could only be source-pinned, never
    // behaviourally exercised.
    end_decorate_with_sampler(
        overlay, bounds, cx, cz, gen,
        &mut |x, z| {
            crate::live48::biome_source::
                end_biome_diagnostic_for_seed(
                    gen.seed,
                    [crate::biome_params::quart_from_block(x), 16,
                     crate::biome_params::quart_from_block(z)])
        });
}

/// `end_decorate` body with the biome sampler injected.
/// Sole production caller is `end_decorate` above with
/// the real diagnostic; tests inject `Ok(Highlands)`
/// (positive control) and `Err(..)` (fail-closed arm).
/// A sampler error skips that attempt: no variant is
/// fabricated, the gate is not consulted, and
/// `chorus_tree` cannot stamp for that attempt.
fn end_decorate_with_sampler<S>(
    overlay: &mut Overlay, bounds: Bounds,
    cx: i32, cz: i32, gen: &Gen, sampler: &mut S,
) where
    S: FnMut(i32, i32) -> Result<
        crate::live48::biome_source::EndBiomeDiagnostic,
        crate::live48::biome_source::BiomeSourceLaneError>,
{
    let mut rng = PyRandom::new(seed_mix(
        gen.seed,
        &[SeedPart::Str("end_decor"), SeedPart::Int(cx as i64),
          SeedPart::Int(cz as i64)],
    ));
    let cols = end_columns(gen, cx, cz);
    // Vanilla chorus placed feature: 16 attempts per chunk in
    // end highlands. The whole diagnostic is the real
    // per-attempt column classification from Velors's End
    // diagnostic (quart x/z, quart Y 16; never inferred from
    // Bedrock id 9), and live48's diagnostic gate owns the
    // highlands / finite-erosion / radius / column-top rule
    // -- no inline proxy remains here, and the erosion that
    // produced the variant is not discarded. A diagnostic
    // error fails closed for that attempt.
    // Support is end stone at the column top by
    // construction; `chorus_tree`'s Velors feature also
    // requires `supports_chorus_plant` below the root.
    for _i in 0..16 {
        let (lx, lz) = (rng.randint(0, 15), rng.randint(0, 15));
        let top = cols[(lx * 16 + lz) as usize].0;
        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
        let diagnostic = match sampler(x, z) {
            Ok(diagnostic) => diagnostic,
            Err(_) => continue,
        };
        if !crate::live48::biome_source::end_chorus_gate_diagnostic(
            &diagnostic, x, z, top)
        {
            continue; // chorus only in end highlands
        }
        chorus_tree(overlay, bounds, gen, x, top + 1, z, &mut rng);
    }
}

// ---------------------------------------------------------------------------
// Dimension structures (Python `_fortress`, `_bastion`,
// `_nether_ruined_portal`, `_end_city`, `_end_main_island`)
// ---------------------------------------------------------------------------

/// Procedural nether fortress: nether-brick bridges over the lava
/// with pillars, cross bridge, rooms, spawner + nether-wart farm.
pub fn build_fortress(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, _rng: &mut PyRandom, gen: &Gen) {
    let base = (nether_column(gen, ox, oz).0 + 14).clamp(42, 78);
    let brick = "minecraft:nether_brick";
    let fence = "minecraft:nether_brick_fence";
    for i in -32..=32 {
        for side in -2..=2 {
            dim_put(overlay, bounds, ox + i, base, oz + side, brick);
            // Air carve BEFORE the fence stamp: the dy=1 cell
            // is the fence cell, so carving after stamping
            // erased every bridge fence (fortress fence lane,
            // module header).
            for dy in 1..4 {
                dim_put(overlay, bounds, ox + i, base + dy, oz + side,
                        "minecraft:air");
            }
            if side.abs() == 2 {
                dim_put(overlay, bounds, ox + i, base + 1, oz + side,
                        fence);
            }
        }
        if i % 8 == 0 {
            for side in [-2, 2] {
                let mut y = base - 1;
                while y > NETHER_LAVA_LEVEL && y > base - 40 {
                    dim_put(overlay, bounds, ox + i, y, oz + side, brick);
                    y -= 1;
                }
            }
        }
    }
    for i in -24..=24 {
        for side in -2..=2 {
            dim_put(overlay, bounds, ox + side, base, oz + i, brick);
            // Air carve before the fence stamp, as above;
            // at the crossing this also opens the first
            // bridge's fence line where the bridges join.
            for dy in 1..4 {
                dim_put(overlay, bounds, ox + side, base + dy, oz + i,
                        "minecraft:air");
            }
            if side.abs() == 2 {
                dim_put(overlay, bounds, ox + side, base + 1, oz + i,
                        fence);
            }
        }
    }
    let rooms = [(ox - 32, oz, "spawner"), (ox + 32, oz, "wart"),
                 (ox, oz - 24, "chest"), (ox, oz + 24, "chest")];
    for (rx, rz, kind) in rooms {
        for dx in -4..=4 {
            for dz in -4..=4 {
                dim_put(overlay, bounds, rx + dx, base, rz + dz, brick);
                dim_put(overlay, bounds, rx + dx, base + 6, rz + dz,
                        brick);
                if dx.abs() == 4 || dz.abs() == 4 {
                    for dy in 1..6 {
                        let block = if dy == 3 && (dx + dz) % 2 == 0 {
                            fence
                        } else {
                            brick
                        };
                        dim_put(overlay, bounds, rx + dx, base + dy,
                                rz + dz, block);
                    }
                } else {
                    for dy in 1..6 {
                        dim_put(overlay, bounds, rx + dx, base + dy,
                                rz + dz, "minecraft:air");
                    }
                }
            }
        }
        let step_x = if rx < ox { 1 } else if rx > ox { -1 } else { 0 };
        let step_z = if rz < oz { 1 } else if rz > oz { -1 } else { 0 };
        for dy in [1, 2] {
            dim_put(overlay, bounds, rx + step_x * 4, base + dy,
                    rz + step_z * 4, "minecraft:air");
        }
        match kind {
            "spawner" => {
                dim_put(overlay, bounds, rx, base + 1, rz,
                        "minecraft:mob_spawner");
                dim_put(overlay, bounds, rx + 2, base + 1, rz + 2,
                        "minecraft:chest");
            }
            "wart" => {
                for dx in -2..=2 {
                    for dz in -2..=2 {
                        dim_put(overlay, bounds, rx + dx, base + 1,
                                rz + dz, "minecraft:soul_sand");
                        dim_put(overlay, bounds, rx + dx, base + 2,
                                rz + dz, "minecraft:nether_wart");
                    }
                }
            }
            _ => {
                dim_put(overlay, bounds, rx + 2, base + 1, rz,
                        "minecraft:chest");
                dim_put(overlay, bounds, rx - 2, base + 1, rz,
                        "minecraft:crafting_table");
            }
        }
    }
    // centre tower
    for dy in 1..13 {
        for (dx, dz) in [(3, 3), (3, -3), (-3, 3), (-3, -3)] {
            dim_put(overlay, bounds, ox + dx, base + dy, oz + dz, brick);
        }
    }
    for dx in -3..=3 {
        for dz in -3..=3 {
            dim_put(overlay, bounds, ox + dx, base + 12, oz + dz, brick);
        }
    }
    dim_put(overlay, bounds, ox, base + 13, oz, "minecraft:chest");
}

/// Bastion remnant assembled from real vanilla templates.
pub fn build_bastion(overlay: &mut Overlay, bounds: Bounds,
                     ox: i32, oz: i32, rng: &mut PyRandom, gen: &Gen) {
    let base = (nether_column(gen, ox, oz).0 + 6).clamp(34, 66);
    let rot = rng.randint(0, 3);
    place_template(overlay, bounds,
                   "bastion/treasure/bases/lava_basin", ox, base, oz,
                   PlaceOpts::rot(rot).skip_air(), None);
    for side in 0..4usize {
        let wx = ox + [0, 15, 0, -15][side];
        let wz = oz + [-15, 0, 15, 0][side];
        place_template(overlay, bounds,
                       &format!("bastion/treasure/walls/bottom/wall_{}",
                                side),
                       wx, base, wz,
                       PlaceOpts::rot((rot + side as i32) % 4).skip_air(),
                       None);
        let cxp = ox + [15, 15, -15, -15][side];
        let czp = oz + [-15, 15, 15, -15][side];
        place_template(
            overlay, bounds,
            &format!("bastion/treasure/corners/bottom/corner_{}",
                     side % 2),
            cxp, base, czp,
            PlaceOpts::rot((rot + side as i32) % 4).skip_air(), None);
    }
    place_template(overlay, bounds,
                   "bastion/treasure/entrances/entrance_0", ox, base,
                   oz - 24, PlaceOpts::rot(rot).skip_air(), None);
    // Extensions through the jigsaw engine (vanilla bastion pool):
    // lava basin expands sideways into fire room / houses / ramparts.
    {
        use crate::jigsaw::*;
        let ext_names = template_names("bastion/treasure/extensions/");
        let elements: Vec<PoolElement> = ext_names.into_iter()
            .map(|name| {
                let (w, _h, d) = template_size(&name, 0)
                    .unwrap_or((9, 1, 9));
                PoolElement::new(name, 5, Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "bastion", "bastion/extensions", w, d))
            }).collect();
        if !elements.is_empty() {
            let mut pools = std::collections::HashMap::new();
            pools.insert("bastion/extensions", TemplatePool {
                name: "bastion/extensions", elements, fallback: None,
            });
            let start = PoolElement::new(
                "bastion/treasure/bases/lava_basin".into(), 1,
                Projection::Rigid)
                .with_connectors(edge_connectors(
                    "bastion", "bastion/extensions", 31, 31));
            let pieces = assemble(
                &pools, &start, ox, base + 4, oz, rot,
                AssemblyConfig { size: 2, max_distance: 48,
                                 use_expansion_hack: false,
                                 min_base_y: None, max_pieces: 12 },
                rng, &|name, r| template_size(name, r),
                &mut |_, _| base + 4);
            for piece in pieces.iter().skip(1) {
                place_template(overlay, bounds, &piece.template,
                               piece.cx, piece.base_y, piece.cz,
                               PlaceOpts::rot(piece.rot).skip_air(),
                               None);
            }
        }
    }
    place_template(overlay, bounds, "bastion/treasure/roofs/center_roof",
                   ox, base + 20, oz, PlaceOpts::rot(rot).skip_air(),
                   None);
    dim_put(overlay, bounds, ox, base + 12, oz, "minecraft:gold_block");
    dim_put(overlay, bounds, ox + 2, base + 12, oz, "minecraft:chest");
    // Overlapping bastion pieces (walls/corners/extensions stamped
    // over each other) can orphan lanterns/banners: validate.
    repair_floating_attachments(overlay, &|x, y, z| {
        y <= nether_column(gen, x, z).0
    });
}

/// Python `_nether_ruined_portal`.
pub fn build_nether_ruined_portal(overlay: &mut Overlay, bounds: Bounds,
                                  ox: i32, oz: i32, rng: &mut PyRandom,
                                  gen: &Gen) {
    let y = (NETHER_LAVA_LEVEL + 1).max(nether_column(gen, ox, oz).0);
    let names: Vec<String> = template_names("ruined_portal/").into_iter()
        .filter(|n| !n.contains("giant")).collect();
    let name = rng.choice(&names).clone();
    let rot = rng.randint(0, 3);
    let mirror = rng.random() < 0.5;
    // Nether ruined portals use the blackstone-replace variant
    // with mossiness decay (Velors ruined_portal.rs setups).
    place_template(
        overlay, bounds, &name, ox, y, oz,
        PlaceOpts { rot, mirror, skip_air: true, ..Default::default() }
            .with_processors(&[
                crate::jigsaw::Processor::BlackstoneReplace,
                crate::jigsaw::Processor::Mossify(0.2),
            ]),
        None);
    repair_floating_attachments(overlay, &|x, yy, z| {
        yy <= nether_column(gen, x, z).0
    });
}

/// End city through the jigsaw engine: base floor expands upward
/// into tower floors/roof and sideways into bridge pieces (vanilla
/// end-city pools, rigid projection), plus a side tower and ship.
pub fn build_end_city(overlay: &mut Overlay, bounds: Bounds,
                      ox: i32, oz: i32, rng: &mut PyRandom, gen: &Gen) {
    use crate::jigsaw::*;
    let base = end_column(gen, ox, oz).0.max(40);
    let rot = rng.randint(0, 3);
    let up = |target: &'static str, h: i32| {
        vec![Connector::new("tower", target, Dir::Up, (0, h, 0))]
    };
    let floor = |name: &str, target: &'static str| {
        let h = template_size(name, 0).map(|s| s.1).unwrap_or(4);
        let mut conns = vec![Connector::new(
            "tower", "end_city/tower", Dir::Down, (0, 0, 0))];
        conns.extend(up(target, h));
        PoolElement::new(name.into(), 5, Projection::Rigid)
            .with_connectors(conns)
    };
    let mut pools = std::collections::HashMap::new();
    pools.insert("end_city/tower", TemplatePool {
        name: "end_city/tower", fallback: Some("end_city/roof"),
        elements: vec![
            floor("end_city/second_floor_1", "end_city/tower"),
            floor("end_city/third_floor_1", "end_city/tower"),
            floor("end_city/tower_floor", "end_city/tower"),
            floor("end_city/tower_piece", "end_city/tower"),
        ],
    });
    pools.insert("end_city/roof", TemplatePool {
        name: "end_city/roof", fallback: None,
        elements: vec![PoolElement::new(
            "end_city/third_roof".into(), 1, Projection::Rigid)
            .with_connectors(vec![Connector::new(
                "tower", "end_city/roof", Dir::Down, (0, 0, 0))])],
    });
    let base_h = template_size("end_city/base_floor", 0)
        .map(|s| s.1).unwrap_or(4);
    let start = PoolElement::new(
        "end_city/base_floor".into(), 1, Projection::Rigid)
        .with_connectors(up("end_city/tower", base_h));
    let pieces = assemble(&pools, &start, ox, base, oz, rot,
                          AssemblyConfig { size: 5, max_distance: 48,
                                           use_expansion_hack: false,
                                           min_base_y: None, max_pieces: 12 },
                          rng, &|name, r| template_size(name, r),
                          &mut |_, _| base);
    for piece in &pieces {
        place_template(overlay, bounds, &piece.template, piece.cx,
                       piece.base_y, piece.cz,
                       PlaceOpts::rot(piece.rot).skip_air(), None);
    }
    // Side tower, bridge and ship (vanilla end-city attachments).
    let (tx, tz) = (ox + 14, oz + 6);
    let mut ty = end_column(gen, tx, tz).0.max(40);
    for name in ["end_city/tower_base", "end_city/tower_floor",
                 "end_city/tower_piece", "end_city/tower_top"] {
        place_template(overlay, bounds, name, tx, ty, tz,
                       PlaceOpts::rot(rot).skip_air(), None);
        ty += template_size(name, 0).unwrap().1;
    }
    let by = base + 16;
    for i in 0..3 {
        place_template(overlay, bounds, "end_city/bridge_piece",
                       ox + 10 + i * 5, by, oz,
                       PlaceOpts::rot(1).skip_air(), None);
    }
    place_template(overlay, bounds, "end_city/bridge_end", ox + 27, by,
                   oz, PlaceOpts::rot(1).skip_air(), None);
    if rng.random() < 0.45 {
        place_template(overlay, bounds, "end_city/ship", ox + 40,
                       by - 4, oz, PlaceOpts::rot(1).skip_air(), None);
    }
    repair_floating_attachments(overlay, &|x, y, z| {
        y <= end_column(gen, x, z).0
    });
}

/// Exit portal + obsidian pillars (bedrock caps, iron-bar cages on
/// two; Python places no end-crystal blocks) + spawn platform +
/// gateways. Bounds are widened like Python so the platform/gateway
/// outside +-80 are included.
///
/// Dragon-fight state (vanilla): a fresh End has an INACTIVE exit
/// podium (bedrock fountain, no portal blocks), no dragon egg and
/// NO central gateways. Each dragon death activates the podium,
/// spawns exactly one new gateway (max 20, seed-shuffled order)
/// and -- Bedrock only -- an egg on the first AND second kill,
/// never after. Re-summoning (4 end crystals on the podium edges)
/// deactivates the podium, deletes a leftover egg and regenerates
/// pillars/crystals/torches. `EndDragonFight` below is that state
/// machine; `build_end_main_island` stamps the fresh form and
/// `build_end_main_island_for_fight` the form for a given state.
///
/// SERVER HOOKS (integrator, server.rs not touched by this lane):
/// persist one `EndDragonFight` per world; on first End entry call
/// `begin_first_fight` and spawn dragon+crystals; on dragon death
/// call `on_dragon_death(seed)` and apply the outcome (stamp
/// `fight.podium_stamp(existing)` -- placement +
/// destroy-loot, module header remainder (b) -- egg only
/// if `outcome.egg`, stamp
/// `end_gateway_cells(outcome.gateway)` if Some, XP
/// `outcome.experience`); on crystal placement call
/// `try_begin_respawn(&crystal_cells)` and apply its outcome
/// (stamp inactive podium, clear egg, regenerate pillars, then
/// `complete_respawn` + spawn dragon, or `cancel_respawn` if a
/// crystal breaks first). The old server.rs clear/restore used
/// `END_EXIT_PORTAL_Y + 5` for the egg and a 3x3 portal fill:
/// both are wrong now -- use `END_DRAGON_EGG_Y` (+4, atop the
/// 4-high pillar) and the full 20-cell podium disc.
/// Dragon-egg cell on the exit podium: vanilla/Velors
/// end_podium.rs pillar is portal_y..portal_y+3 (torches at +2,
/// second-to-top), egg directly atop it at portal_y+4.
pub const END_DRAGON_EGG_Y: i32 = END_EXIT_PORTAL_Y + 4;

/// Exit-podium cells + wall torches, computed live by
/// Velors's `EndPodiumFeature::place` through the live48
/// wrapper (drop-in signatures/final overlay identical to
/// the deleted local shape; write order is Velors's).
/// Destroy-with-drops on activation is NOT honoured by
/// these drop-ins -- the fight path below
/// (`end_fight_podium_stamp`) is the destroy-loot entry
/// point; module header, remainder (b).
pub use crate::live48::end_podium::PodiumCell;
#[cfg(test)]
pub use crate::live48::end_podium::{
    end_exit_podium_cells, end_exit_podium_torches,
};

/// One End-fight podium stamp: Velors's placement cells
/// (torches included, apply in order) plus the foreign
/// blocks activation destroys with drops. `destroyed_loot`
/// is `EndPodiumPlacement::destroyed_loot_cells()` owned:
/// pre-stamp names, air/bedrock/end_portal/glass and the
/// other vanilla no-drop names already filtered out by
/// the live48 lane, so a caller can never be handed an
/// end_portal/bedrock item to drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndFightPodiumStamp {
    /// Shape-allowlisted placement cells in Velors's
    /// write order (wave-5 guards, not weakened: a
    /// vendored change emitting a far/unknown cell drops
    /// that cell here instead of stamping it).
    pub cells: Vec<PodiumCell>,
    /// (pos, pre-stamp block name) destroyed with drops,
    /// in Velors's destroy order. Only cells a surviving
    /// stamp cell actually overwrites are listed: if the
    /// shape guard ever clips the overwriting cell, its
    /// loot is clipped too -- no drop for a block that
    /// was not destroyed. Empty when inactive (Velors
    /// destroys nothing then, exactly as vanilla).
    pub destroyed_loot: Vec<((i32, i32, i32), String)>,
}

/// End-fight podium placement with vanilla skip /
/// destroy-with-drops semantics, live from Velors via
/// `live48::end_podium::end_podium_placement` at the
/// origin disc. `existing(x, y, z)` names the block
/// currently at a cell (live world:
/// `world.block_name(x, y, z, DIM_END)`); it is read
/// only when `active`, before any cell is stamped, so
/// same-kind cells are skipped and foreign blocks on
/// replace-kind cells surface in `destroyed_loot`
/// instead of being silently overwritten. The caller
/// owns applying `cells` and dropping the loot (server
/// recipe: module header, remainder (b)).
pub fn end_fight_podium_stamp<F, S>(
    active: bool, existing: F,
) -> EndFightPodiumStamp
where
    F: Fn(i32, i32, i32) -> S,
    S: AsRef<str>,
{
    let placement = crate::live48::end_podium::
        end_podium_placement(
            active, (0, END_EXIT_PORTAL_Y, 0), existing);
    let cells: Vec<PodiumCell> = placement.cells.iter()
        .copied()
        .filter(|cell| match cell.torch_facing {
            Some(facing) =>
                podium_torch_allowed(cell.pos, facing),
            None => podium_cell_in_shape(cell.pos, cell.name),
        })
        .collect();
    let destroyed_loot = placement.destroyed_loot_cells()
        .into_iter()
        .filter(|(pos, _)| {
            cells.iter().any(|cell| cell.pos == *pos)
        })
        .map(|(pos, name)| (pos, name.to_string()))
        .collect();
    EndFightPodiumStamp { cells, destroyed_loot }
}

/// End-gateway cells around `pos`, computed live by
/// Velors's `EndGatewayFeature::place` through the live48
/// wrapper (drop-in signature/cell set identical to the
/// deleted local shape; no configured exit -- ring
/// gateways carry none, module header remainder (a)).
pub use crate::live48::end_gateway::end_gateway_cells;

/// Vanilla central-gateway ring height (was 74 here; wiki and
/// the dragon-fight gateway table say Y=75).
pub const END_GATEWAY_Y: i32 = 75;
/// One central gateway per dragon kill, never more than 20.
pub const END_GATEWAY_MAX: usize = 20;

/// The 20 fixed central end-gateway positions: ring at radius
/// 96, y75. Hard-coded wiki table -- the naive
/// floor(96*cos/sin(2*pi*k/20)) disagrees at the cardinal
/// points (vanilla has (-1,75,96), (-96,75,-1), (0,75,-96),
/// not (0,75,96), (-96,75,0), (-1,75,-96)) and the old
/// round()-based ring was off by a block at most slots.
pub const END_GATEWAY_POSITIONS: [(i32, i32, i32); 20] = [
    (96, 75, 0), (91, 75, 29), (77, 75, 56), (56, 75, 77),
    (29, 75, 91), (-1, 75, 96), (-30, 75, 91), (-57, 75, 77),
    (-78, 75, 56), (-92, 75, 29), (-96, 75, -1), (-92, 75, -30),
    (-78, 75, -57), (-57, 75, -78), (-30, 75, -92), (0, 75, -96),
    (29, 75, -92), (56, 75, -78), (77, 75, -57), (91, 75, -30),
];

pub fn end_gateway_positions() -> [(i32, i32, i32); 20] {
    END_GATEWAY_POSITIONS
}

/// Order the 20 ring slots spawn in: vanilla shuffles the slot
/// list from the world seed, so kill N opens slot
/// `order[N-1]`, not slot N-1 around the ring. (Deterministic
/// per seed here; not claimed byte-identical to Mojang's RNG.)
pub fn end_gateway_spawn_order(seed: i64) -> [usize; 20] {
    let mut order: [usize; 20] = std::array::from_fn(|i| i);
    let mut rng = PyRandom::new(seed_mix(
        seed, &[SeedPart::Str("end_gateway_order")]));
    rng.shuffle(&mut order);
    order
}

/// The 4 cells end crystals must occupy to re-summon the
/// dragon: atop the podium bedrock ring on each cardinal side
/// (ring cells (+-3, portal_y, 0) / (0, portal_y, +-3)).
pub fn end_respawn_crystal_cells() -> [(i32, i32, i32); 4] {
    let y = END_EXIT_PORTAL_Y + 1;
    [(3, y, 0), (-3, y, 0), (0, y, 3), (0, y, -3)]
}

/// What a dragon death grants; the server applies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragonDeathOutcome {
    /// 1-based kill number after this death.
    pub kills: u32,
    /// 12_000 on the first kill, 500 on every later kill.
    pub experience: u32,
    /// Bedrock: egg on kill 1 and 2 only, never after.
    pub egg: bool,
    /// Newly spawned central gateway, None after kill 20.
    pub gateway: Option<(i32, i32, i32)>,
}

/// What starting a re-summon does; the server applies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragonRespawnOutcome {
    /// Podium deactivates for the whole fight.
    pub deactivate_exit_portal: bool,
    /// A leftover dragon egg disappears.
    pub remove_egg: bool,
    /// Pillars, iron-bar cages, pillar crystals and podium
    /// torches regenerate.
    pub regenerate_pillars: bool,
}

/// Vanilla ender-dragon fight state. Persist `kills` (and
/// derive the rest); `dragon_alive`/`respawning` are runtime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EndDragonFight {
    pub kills: u32,
    pub dragon_alive: bool,
    pub respawning: bool,
}

impl EndDragonFight {
    pub fn new() -> Self {
        Self::default()
    }

    /// Restore from a persisted kill count (no dragon/respawn
    /// in progress after a restart, as in vanilla).
    pub fn from_kills(kills: u32) -> Self {
        Self { kills, dragon_alive: false, respawning: false }
    }

    /// Exit podium is active only between fights: never before
    /// the first kill, deactivated while a dragon lives or a
    /// re-summon is in progress.
    pub fn exit_portal_active(&self) -> bool {
        self.kills > 0 && !self.dragon_alive && !self.respawning
    }

    /// Podium stamp for the fight's current state:
    /// active (portal disc, skip same-kind, destroy
    /// foreign blocks with drops) only between fights,
    /// inactive (unconditional, destroys nothing) before
    /// the first kill and while a dragon/respawn runs.
    /// This is the one call every fight transition makes
    /// -- dragon death, re-summon start/cancel, first
    /// entry, between-fights heal -- with `existing`
    /// reading the live End world; see
    /// `end_fight_podium_stamp` and module header
    /// remainder (b) for the apply/drop recipe.
    pub fn podium_stamp<F, S>(
        &self, existing: F,
    ) -> EndFightPodiumStamp
    where
        F: Fn(i32, i32, i32) -> S,
        S: AsRef<str>,
    {
        end_fight_podium_stamp(
            self.exit_portal_active(), existing)
    }

    /// Central gateways spawned so far: one per kill, max 20.
    pub fn gateways_spawned(&self) -> usize {
        (self.kills as usize).min(END_GATEWAY_MAX)
    }

    /// Positions of the gateways spawned so far, in spawn order.
    pub fn spawned_gateway_positions(
        &self, seed: i64,
    ) -> Vec<(i32, i32, i32)> {
        end_gateway_spawn_order(seed)
            [..self.gateways_spawned()]
            .iter()
            .map(|&slot| END_GATEWAY_POSITIONS[slot])
            .collect()
    }

    /// First End entry: spawn the (only) natural dragon.
    /// False if a fight already happened or is running -- the
    /// dragon never respawns on its own after a kill.
    pub fn begin_first_fight(&mut self) -> bool {
        if self.kills > 0 || self.dragon_alive || self.respawning {
            return false;
        }
        self.dragon_alive = true;
        true
    }

    /// Dragon died. None if no dragon was alive (a second death
    /// event must not grant a second gateway/egg/XP burst).
    pub fn on_dragon_death(
        &mut self, seed: i64,
    ) -> Option<DragonDeathOutcome> {
        if !self.dragon_alive {
            return None;
        }
        self.dragon_alive = false;
        self.kills = self.kills.saturating_add(1);
        let gateway = if (self.kills as usize) <= END_GATEWAY_MAX {
            let slot = end_gateway_spawn_order(seed)
                [(self.kills - 1) as usize];
            Some(END_GATEWAY_POSITIONS[slot])
        } else {
            None
        };
        Some(DragonDeathOutcome {
            kills: self.kills,
            experience: if self.kills == 1 { 12_000 } else { 500 },
            egg: self.kills <= 2,
            gateway,
        })
    }

    /// All 4 crystals placed on the podium edges after at
    /// least one kill, with no dragon/respawn running, starts
    /// the re-summon. Extra crystals elsewhere do not count,
    /// and a missing side never starts it.
    pub fn try_begin_respawn(
        &mut self, crystal_cells: &[(i32, i32, i32)],
    ) -> Option<DragonRespawnOutcome> {
        if self.kills == 0 || self.dragon_alive || self.respawning {
            return None;
        }
        if !end_respawn_crystal_cells()
            .iter()
            .all(|cell| crystal_cells.contains(cell))
        {
            return None;
        }
        self.respawning = true;
        Some(DragonRespawnOutcome {
            deactivate_exit_portal: true,
            remove_egg: true,
            regenerate_pillars: true,
        })
    }

    /// Respawn sequence finished: the dragon appears (the 4
    /// podium crystals explode; the server removes them).
    pub fn complete_respawn(&mut self) -> bool {
        if !self.respawning {
            return false;
        }
        self.respawning = false;
        self.dragon_alive = true;
        true
    }

    /// A podium crystal broke before the dragon appeared: the
    /// re-summon is cancelled and the podium reactivates.
    pub fn cancel_respawn(&mut self) -> bool {
        if !self.respawning {
            return false;
        }
        self.respawning = false;
        true
    }
}

/// Where an end gateway sends you (pure; server hook: replace
/// travel_gateway's hard-coded +X probe with this so every
/// ring gateway exits along its own ray). Main-island gateway
/// (r < 500): first outer-island surface along the ray from
/// the origin through the gateway, scanning r 1000..1600 with
/// small perpendicular offsets; falls back to (1100, 80) on
/// the ray when no island is found. Outer gateway: back to
/// the spawn platform. Returns feet position.
pub fn end_gateway_exit(gen: &Gen, gx: i32, gz: i32)
    -> (f64, f64, f64)
{
    let r = (gx as f64).hypot(gz as f64);
    if r >= 500.0 || r < 1.0 {
        let (sx, sy, sz) = END_SPAWN_PLATFORM;
        return (sx as f64 + 0.5, sy as f64 + 1.0, sz as f64 + 0.5);
    }
    let (ux, uz) = (gx as f64 / r, gz as f64 / r);
    let (px, pz) = (-uz, ux); // perpendicular
    for probe in (1000..1600).step_by(4) {
        for off in [0.0, 8.0, -8.0, 16.0, -16.0, 24.0, -24.0] {
            let x = (ux * probe as f64 + px * off).round() as i32;
            let z = (uz * probe as f64 + pz * off).round() as i32;
            let top = end_column(gen, x, z).0;
            if top > 40 {
                return (x as f64 + 0.5, top as f64 + 1.0,
                        z as f64 + 0.5);
            }
        }
    }
    (ux * 1100.0 + 0.5, 80.0, uz * 1100.0 + 0.5)
}

/// Wave-5 stamp-shape allowlists for the live48 end
/// callers. `dim_put` hashes any name it is given, so
/// a vendored change emitting a far-away or unknown
/// cell would stamp a garbage-hash block; these guards
/// clip every stamp to the shape Velors documents
/// (podium 7x5x7 box around the origin disc, torches
/// on the column ring, gateway 3x5x3 box, spike name
/// set inside the End build range). They change
/// nothing for current live48 output -- the wave-5
/// test pins that every real cell passes.
fn podium_cell_in_shape(pos: (i32, i32, i32), name: &str)
    -> bool
{
    // Range checks, not `abs()`: `i32::MIN.abs()` panics
    // in debug and wraps negative in release, so a far
    // cell at x/z = i32::MIN passed `abs() <= 3` and
    // the fail-closed guard stamped it. The torch and
    // gateway guards below had the same overflow (abs
    // sum / centre subtraction) on far cells.
    (-3..=3).contains(&pos.0) && (-3..=3).contains(&pos.2)
        && (END_EXIT_PORTAL_Y - 1..=END_EXIT_PORTAL_Y + 3)
            .contains(&pos.1)
        && matches!(name,
            "minecraft:bedrock" | "minecraft:end_stone"
            | "minecraft:end_portal" | "minecraft:air")
}

fn podium_torch_allowed(pos: (i32, i32, i32), facing: &str)
    -> bool
{
    pos.1 == END_EXIT_PORTAL_Y + 2
        && (pos.0 as i64).abs() + (pos.2 as i64).abs() == 1
        && matches!(facing, "north" | "east" | "south" | "west")
}

fn gateway_cell_in_shape(centre: (i32, i32, i32),
                         pos: (i32, i32, i32), name: &str)
    -> bool
{
    (pos.0 as i64 - centre.0 as i64).abs() <= 1
        && (pos.2 as i64 - centre.2 as i64).abs() <= 1
        && (pos.1 as i64 - centre.1 as i64).abs() <= 2
        && matches!(name,
            "minecraft:end_gateway" | "minecraft:bedrock"
            | "minecraft:air")
}

fn spike_cell_allowed(pos: (i32, i32, i32), name: &str) -> bool {
    (0..=127).contains(&pos.1)
        && matches!(name,
            "minecraft:obsidian" | "minecraft:air"
            | "minecraft:iron_bars" | "minecraft:bedrock"
            | "minecraft:fire")
}

/// Fresh-End main island: inactive podium, no egg, no
/// gateways (vanilla before the first dragon kill).
pub fn build_end_main_island(overlay: &mut Overlay, bounds: Bounds,
                             ox: i32, oz: i32, rng: &mut PyRandom,
                             gen: &Gen) {
    build_end_main_island_for_fight(
        overlay, bounds, ox, oz, rng, gen,
        &EndDragonFight::new(), gen.seed);
}

/// Main island stamped for a dragon-fight state: podium disc
/// active only between fights, egg only while the Bedrock
/// kill-1/2 egg would still be sitting there (between fights
/// after kill 1 or 2; a re-summon removes it), and only the
/// `gateways_spawned` ring gateways, in seed spawn order.
/// The island is fixed at the origin: caller bounds are
/// ignored (widened below; per-chunk clipping is the
/// caller's `cached_structure_chunk`), `ox`/`oz` must be
/// 0, and `seed` -- not `gen.seed` -- is authoritative
/// for spike layout and gateway spawn order.
pub fn build_end_main_island_for_fight(
    overlay: &mut Overlay, _bounds: Bounds,
    ox: i32, oz: i32, _rng: &mut PyRandom,
    _gen: &Gen, fight: &EndDragonFight, seed: i64,
) {
    debug_assert_eq!((ox, oz), (0, 0),
                     "end main island is origin-fixed");
    let bounds: Bounds = (-130, -130, 140, 130);
    // Velors end_podium placement (bedrock ring +
    // end-stone skirt + portal disc + column torches),
    // active only between fights, through the fight
    // path's destroy-loot entry point: same-kind cells
    // already in the overlay are skipped (they stay,
    // final overlay identical), foreign overlay cells on
    // replace-kind cells are destroyed and overwritten.
    // Cells absent from the overlay read as "other
    // block", NOT air: generation terrain under the
    // podium is not in the overlay yet, and reading air
    // would skip the air-above carve and leave island
    // stone standing over the disc. Unknown overlay ids
    // likewise read as "other" (never same-kind).
    let stamp = fight.podium_stamp(|x, y, z| {
        match overlay.get(&(x, y, z)) {
            Some(&rt) if rt == dim_rt("minecraft:air") =>
                "minecraft:air",
            Some(&rt)
                if rt == dim_rt("minecraft:end_stone") =>
                "minecraft:end_stone",
            Some(&rt)
                if rt == dim_rt("minecraft:end_portal") =>
                "minecraft:end_portal",
            Some(&rt)
                if rt == dim_rt("minecraft:bedrock") =>
                "minecraft:bedrock",
            Some(&rt) if rt == dim_rt("minecraft:torch") =>
                "minecraft:torch",
            _ => "minecraft:stone",
        }
    });
    // Generation has no entity/loot sink and overlay
    // cells are generation stamps, not player blocks:
    // the destroyed-loot list is computed by the same
    // fight path the live restamp uses, then discarded
    // here. Dropping it in generation would invent
    // items; NOT computing it would leave the live
    // path's loot contract unexercised by generation.
    let _generation_destroyed_loot = stamp.destroyed_loot;
    for cell in stamp.cells {
        let (x, y, z) = cell.pos;
        match cell.torch_facing {
            Some(facing) => dim_put_states(
                overlay, bounds, x, y, z, "minecraft:torch",
                &[("torch_facing_direction".into(),
                   StateValue::Str(facing.into()))]),
            None => dim_put(overlay, bounds, x, y, z,
                            cell.name),
        }
    }
    // Pillar is portal_y..+3 (already in the podium cells);
    // the old builder added a 5th bedrock at +4 and floated
    // the egg at +5.
    if fight.exit_portal_active() && fight.kills <= 2 {
        dim_put(overlay, bounds, 0, END_DRAGON_EGG_Y, 0,
                "minecraft:dragon_egg");
    }
    // Obsidian pillars: Velors's seed-shuffled spike
    // layout + place_spike stamp via live48::end_spike
    // (layout is the direct `spikes_for_seed` call; the
    // stamp mirrors vendored place_spike because its
    // feature object is pub(crate) -- see that module).
    // Cells apply in order, later overwriting earlier
    // (cage/bedrock/fire after the obsidian/air pass).
    for ((x, y, z), name)
        in crate::live48::end_spike::cells_for_seed(seed, 0)
    {
        if spike_cell_allowed((x, y, z), name) {
            dim_put(overlay, bounds, x, y, z, name);
        }
    }
    // Spawn platform stamp: Velors end_platform geometry via
    // end_spawn_platform_cells (single owner, see there).
    for ((x, y, z), name) in end_spawn_platform_cells() {
        dim_put(overlay, bounds, x, y, z, name);
    }
    // Central gateways: only those already spawned by dragon
    // kills (one per kill, max 20, seed-shuffled order) -- the
    // old builder stamped all 20 before the first fight.
    for pos in fight.spawned_gateway_positions(seed) {
        // Velors end_gateway 3x5x3 shape via the
        // live48 placement entry. Wave-5/integrator: a
        // stamp that is not the full fail-closed
        // placement at this centre is skipped whole --
        // a partial bedrock cross with no (or a
        // misplaced) gateway block is worse than no
        // stamp -- and out-of-box cells still drop via
        // the per-cell allowlist below.
        let placement = crate::live48::end_gateway::
            end_gateway_placement(pos, None, false);
        if !placement.is_stampable()
            || placement.centre() != Some(pos)
        {
            continue;
        }
        for ((x, y, z), name) in placement.cells {
            if gateway_cell_in_shape(pos, (x, y, z), name) {
                dim_put(overlay, bounds, x, y, z, name);
            }
        }
    }
}

/// Dispatch a dimension structure builder by name.
pub fn build_dimension_structure(name: &str, overlay: &mut Overlay,
                                 bounds: Bounds, ox: i32, oz: i32,
                                 rng: &mut PyRandom, gen: &Gen) {
    match name {
        "nether_fortress" => build_fortress(overlay, bounds, ox, oz, rng, gen),
        "bastion_remnant" => build_bastion(overlay, bounds, ox, oz, rng, gen),
        "ruined_portal_nether" => {
            build_nether_ruined_portal(overlay, bounds, ox, oz, rng, gen)
        }
        "end_city" => build_end_city(overlay, bounds, ox, oz, rng, gen),
        "end_main_island" => {
            build_end_main_island(overlay, bounds, ox, oz, rng, gen)
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Dimension structure placement (Python `dimension_structure_origin`,
// `_DIM_STRUCTURES`, `_dim_decor`, `_dim_chunk_overlay`)
// ---------------------------------------------------------------------------

fn dim_origin_cache()
    -> &'static DashMap<(u8, i32, i32, i64), Option<(i32, i32)>>
{
    static CACHE: OnceLock<DashMap<(u8, i32, i32, i64),
                                   Option<(i32, i32)>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Cache id for the only names `dimension_structure_origin`
/// can place; every other name is always `None` (the uncached
/// body falls through), so it must not allocate a `String`
/// key, hash it, or pollute/evict the origin cache. Known
/// hits likewise key on this byte instead of allocating and
/// hashing the name on every chunk/region scan.
fn dim_structure_origin_id(name: &str) -> Option<u8> {
    match name {
        "nether_fortress" => Some(0),
        "bastion_remnant" => Some(1),
        "ruined_portal_nether" => Some(2),
        "end_city" => Some(3),
        _ => None,
    }
}

/// Deterministic (x, z) origin for dimension structures, or None.
/// Fortress/bastion share the vanilla nether-complex spacing.
pub fn dimension_structure_origin(name: &str, region_x: i32,
                                  region_z: i32,
                                  seed: i64) -> Option<(i32, i32)> {
    let key = (dim_structure_origin_id(name)?, region_x, region_z, seed);
    if let Some(hit) = dim_origin_cache().get(&key) {
        return *hit;
    }
    let result = dimension_structure_origin_uncached(
        name, region_x, region_z, seed);
    if dim_origin_cache().len() > 8192 {
        dim_origin_cache().clear();
    }
    dim_origin_cache().insert(key, result);
    result
}

/// One axis of a structure origin:
/// `(region * spacing + offset) * 16 + 8`, checked. The
/// region is caller-supplied, so a far region's plain
/// arithmetic panicked in debug and wrapped in release
/// to an origin on the opposite side of the world (then
/// biome/column-checked and cached there); an origin
/// that does not fit i32 is no origin. Representable
/// origins are bit-identical to the plain formula.
fn dim_structure_origin_coord(region: i32, spacing: i32,
                              offset: i32) -> Option<i32> {
    region.checked_mul(spacing)?
        .checked_add(offset)?
        .checked_mul(16)?
        .checked_add(8)
}


/// First four MT19937 outputs for `seed` (Bedrock's per-region
/// random). Only the head of the twist is needed for structure
/// placement picks, so this fills the state lazily like the
/// reference implementation and twists four words.
fn mt19937_first4(seed: u32) -> [u32; 4] {
    const N: usize = 624;
    const M: usize = 397;
    let mut state = [0u32; N];
    state[0] = seed;
    for i in 1..=M + 3 {
        let prev = state[i - 1];
        state[i] = 1812433253u32
            .wrapping_mul(prev ^ (prev >> 30))
            .wrapping_add(i as u32);
    }
    let mut out = [0u32; 4];
    for (i, slot) in out.iter_mut().enumerate() {
        let y = (state[i] & 0x8000_0000)
            | (state[i + 1] & 0x7fff_ffff);
        let mut v = state[i + M] ^ (y >> 1);
        if y & 1 != 0 {
            v ^= 0x9908_b0df;
        }
        let mut y = v;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        *slot = y;
    }
    out
}

/// Vanilla Bedrock end-city start chunk for placement region
/// (`rx`, `rz`): triangular spread over spacing 20 /
/// separation 11 chunks. Height/distance gates live in the
/// caller (they need terrain).
pub fn bedrock_end_city_chunk(seed: i64, rx: i32, rz: i32)
    -> (i32, i32)
{
    let region_seed = (seed as u32)
        .wrapping_add(10387313)
        .wrapping_sub(245998635u32.wrapping_mul(rz as u32))
        .wrapping_sub(1724254968u32.wrapping_mul(rx as u32));
    let r = mt19937_first4(region_seed);
    let n = 9u32; // spacing - separation
    let x = ((r[0] % n + r[1] % n) / 2) as i32 + rx * 20;
    let z = ((r[2] % n + r[3] % n) / 2) as i32 + rz * 20;
    (x, z)
}

fn dimension_structure_origin_uncached(name: &str, region_x: i32,
                                       region_z: i32,
                                       seed: i64) -> Option<(i32, i32)> {
    let gen = Gen::new(seed);
    if name == "nether_fortress" || name == "bastion_remnant" {
        let spacing = 27; // vanilla nether-complex spacing
        let mut rng = PyRandom::new(seed_mix(
            seed,
            &[SeedPart::Str("nether_complex"),
              SeedPart::Int(region_x as i64),
              SeedPart::Int(region_z as i64)],
        ));
        // Offsets drawn x-then-z, as before, so the
        // is_fortress draw below sees the same stream.
        let ox_offset = rng.randint(2, spacing - 5);
        let oz_offset = rng.randint(2, spacing - 5);
        let ox = dim_structure_origin_coord(
            region_x, spacing, ox_offset)?;
        let oz = dim_structure_origin_coord(
            region_z, spacing, oz_offset)?;
        // Vanilla: 2/5 fortress, 3/5 bastion in the shared set.
        let is_fortress = rng.random() < 0.4;
        if (name == "nether_fortress") != is_fortress {
            return None;
        }
        if name == "bastion_remnant"
            && nether_biome_at(&gen, ox, oz) == BIOME_BASALT_DELTAS
        {
            return None;
        }
        return Some((ox, oz));
    }
    if name == "ruined_portal_nether" {
        let spacing = 40;
        let mut rng = PyRandom::new(seed_mix(
            seed,
            &[SeedPart::Str("ruined_portal_nether"),
              SeedPart::Int(region_x as i64),
              SeedPart::Int(region_z as i64)],
        ));
        let ox_offset = rng.randint(2, spacing - 16);
        let oz_offset = rng.randint(2, spacing - 16);
        return Some((
            dim_structure_origin_coord(
                region_x, spacing, ox_offset)?,
            dim_structure_origin_coord(
                region_z, spacing, oz_offset)?,
        ));
    }
    if name == "end_city" {
        // Vanilla Bedrock placement (EndCityFeature): spacing
        // 20 chunks, separation 11, triangular spread
        // (IntN(9)+IntN(9))/2 per axis from the region MT
        // seeded seed+salt-245998635*rz-1724254968*rx, salt
        // 10387313; start chunk must be >64 chunks from the
        // origin and on ground >=60. The old local placement
        // (uniform offset 2..8, 1000-block gate, height >=62)
        // disagreed with the bedrock engine, so /locate sent
        // players where no city generated and cities were
        // far rarer than vanilla.
        let (cx, cz) = bedrock_end_city_chunk(seed, region_x, region_z);
        if i64::from(cx) * i64::from(cx)
            + i64::from(cz) * i64::from(cz) <= 64 * 64
        {
            return None;
        }
        let ox = cx.checked_mul(16)?.checked_add(8)?;
        let oz = cz.checked_mul(16)?.checked_add(8)?;
        if end_column(&gen, ox, oz).0 < 60 {
            return None; // cities only on high outer islands
        }
        return Some((ox, oz));
    }
    None
}

/// (name, radius) per dimension; spacing is derived in
/// `dim_chunk_overlay` like Python.
fn dim_structures(dim: i32) -> &'static [(&'static str, i32)] {
    match dim {
        DIM_NETHER => &[("nether_fortress", 56), ("bastion_remnant", 56),
                        ("ruined_portal_nether", 24)],
        DIM_END => &[("end_city", 72)],
        _ => &[],
    }
}

// True when the chunk's whole 3x3 decor neighbourhood
// fits i32 block coordinates: neighbour bounds run
// `(c - 1) * 16 - 6 .. (c + 1) * 16 + 22` per axis
// (`dim_decor`). The chunk coords are caller-supplied,
// so an extreme `cx`/`cz` made the plain `cx * 16 + 8`
// centre, `cx - reach` region scan and `cx.abs()`
// main-island gate below panic in debug and wrap in
// release (a wrapped centre could then match a real
// structure origin on the opposite side of the world).
// Outside this window no overlay cell is representable
// in the i32-keyed `Overlay`, so both entry points
// fail closed (no structure / empty overlay); every
// chunk inside it is bit-identical to before.
fn dim_chunk_neighbourhood_fits_i32(cx: i32, cz: i32) -> bool {
    let axis = |c: i32| {
        let c = i64::from(c);
        (c - 1) * 16 - 6 >= i64::from(i32::MIN)
            && (c + 1) * 16 + 22 <= i64::from(i32::MAX)
    };
    axis(cx) && axis(cz)
}

/// Which dimension structure (if any) reaches chunk (`cx`, `cz`),
/// with its origin. This IS the wired loot/spawner path: the
/// server chunk materialiser's block-entity scan names the
/// structure through here, then applies
/// `structures::loot_table_for_structure` /
/// `spawner_mob_for` for the exact vanilla table/mob
/// (bastion_other + magma_cube, nether_bridge + blaze,
/// end_city_treasure, ruined_portal), once per scan key.
///
/// DECISION (wire-or-delete, this lane): the former
/// `dimension_structure_records` one-call hook is DELETED,
/// not wired. It had no production caller (only its own
/// test, removed with it -- that removal is the whole
/// 19 -> 18 test-count drop accounted in the file header),
/// and wiring it
/// alongside the scan would double-materialise every
/// dimension chest/spawner (record keys vs the scan's
/// `scan-loot/`/`scan-spawner/` keys claim the same cells
/// independently, so loot would roll twice and spawners
/// duplicate). The scan already covers everything the
/// records carried for dimension structures (containers,
/// spawners; fortress/bastion/end-city builders stamp no
/// beds/bells/banners for POI/block-entity records), with
/// exact per-structure tables. If a future builder stamps
/// POI blocks, revive records and retire the scan for
/// those cells in the same change -- never run both.
///
/// Extreme chunk coords fail closed via
/// `dim_chunk_neighbourhood_fits_i32` above.
pub fn dimension_structure_at(dim: i32, cx: i32, cz: i32, seed: i64)
    -> Option<(&'static str, (i32, i32))>
{
    if !dim_chunk_neighbourhood_fits_i32(cx, cz) {
        return None;
    }
    for &(name, radius) in dim_structures(dim) {
        let spacing = match name {
            "nether_fortress" | "bastion_remnant" => 27,
            "ruined_portal_nether" => 40,
            _ => 20,
        };
        let reach = radius / 16 + 1;
        for rx in (cx - reach).div_euclid(spacing)
            ..=(cx + reach).div_euclid(spacing)
        {
            for rz in (cz - reach).div_euclid(spacing)
                ..=(cz + reach).div_euclid(spacing)
            {
                if let Some((ox, oz)) =
                    dimension_structure_origin(name, rx, rz, seed)
                {
                    if (ox - (cx * 16 + 8)).abs() <= radius + 16
                        && (oz - (cz * 16 + 8)).abs() <= radius + 16
                    {
                        return Some((name, (ox, oz)));
                    }
                }
            }
        }
    }
    None
}

fn dim_decor_cache()
    -> &'static DashMap<(i32, i32, i32, i64), Arc<Overlay>>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i32, i64), Arc<Overlay>>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn dim_decor(dim: i32, cx: i32, cz: i32, seed: i64) -> Arc<Overlay> {
    // Nether/end only: the overworld and unknown ids have
    // no dimension decoration. The old else-branch ran
    // `end_decorate` for them, leaking chorus stamps into
    // a non-End overlay (same unknown-dim fallthrough the
    // portal searches already refuse).
    if !matches!(dim, DIM_NETHER | DIM_END) {
        return Arc::new(Overlay::default());
    }
    let key = (dim, cx, cz, seed);
    if let Some(hit) = dim_decor_cache().get(&key) {
        return hit.clone();
    }
    let mut blocks = Overlay::default();
    let bounds = (cx * 16 - 6, cz * 16 - 6, cx * 16 + 22, cz * 16 + 22);
    let gen = Gen::new(seed);
    if dim == DIM_NETHER {
        nether_decorate(&mut blocks, bounds, cx, cz, &gen);
    } else {
        // DIM_END only; other ids returned empty above.
        end_decorate(&mut blocks, bounds, cx, cz, &gen);
    }
    let blocks = Arc::new(blocks);
    if dim_decor_cache().len() > 1024 {
        dim_decor_cache().clear();
    }
    dim_decor_cache().insert(key, blocks.clone());
    blocks
}

fn dim_overlay_cache()
    -> &'static DashMap<(i32, i32, i32, i64), Arc<Overlay>>
{
    static CACHE: OnceLock<DashMap<(i32, i32, i32, i64), Arc<Overlay>>>
        = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// Python `_dim_chunk_overlay`: decoration (3x3) + structures for one
/// nether/end chunk, DashMap-cached. The overworld and
/// unknown ids get an empty overlay, never End decoration.
pub fn dim_chunk_overlay(dim: i32, cx: i32, cz: i32,
                         seed: i64) -> Arc<Overlay> {
    if !matches!(dim, DIM_NETHER | DIM_END)
        || !dim_chunk_neighbourhood_fits_i32(cx, cz)
    {
        return Arc::new(Overlay::default());
    }
    let key = (dim, cx, cz, seed);
    if let Some(hit) = dim_overlay_cache().get(&key) {
        return hit.clone();
    }
    let mut overlay = Overlay::default();
    let bounds: Bounds = (cx * 16, cz * 16, cx * 16 + 16, cz * 16 + 16);
    // Delta contents-vs-rim merge priority: neighbouring
    // delta passes do not classify each other's cells, so
    // one chunk's magma rim can land on another's lava
    // contents cell. Velors's cavity rule treats contents
    // as blocked (never written over), so at merge source
    // lava beats a magma rim regardless of chunk order;
    // every other cell keeps later-chunk-wins.
    let lava_rt = dim_rt("minecraft:lava");
    let magma_rt = dim_rt("minecraft:magma");
    for dcx in [-1, 0, 1] {
        for dcz in [-1, 0, 1] {
            for (&pos, &block) in
                dim_decor(dim, cx + dcx, cz + dcz, seed).iter()
            {
                if bounds.0 <= pos.0 && pos.0 < bounds.2
                    && bounds.1 <= pos.2 && pos.2 < bounds.3
                {
                    if block == magma_rt
                        && overlay.get(&pos) == Some(&lava_rt)
                    {
                        continue;
                    }
                    overlay.insert(pos, block);
                }
            }
        }
    }
    // Velors chunk shaper (chunk_shape lane): a dimension
    // structure start the level's shaper refuses
    // (`keeps_piece` on its full stamped-cell bounds)
    // stamps in no chunk. Vanilla's hook returns None:
    // every start stamps, as before. The end main island
    // below is terrain, not a structure piece: ungated,
    // the shaper lays over it.
    // Nether/end-only entry: chunk_shaper, its single owner,
    // refuses overworld/unknown ids instead of folding them
    // onto the End's shaper.
    let shaper = velors_world::worldgen::chunk_shaper::
        bedrock_nether_end_chunk_shaper_for(dim, seed);
    for &(name, radius) in dim_structures(dim) {
        let spacing = match name {
            "nether_fortress" | "bastion_remnant" => 27,
            "ruined_portal_nether" => 40,
            _ => 20,
        };
        let reach = radius / 16 + 1;
        for rx in (cx - reach).div_euclid(spacing)
            ..=(cx + reach).div_euclid(spacing)
        {
            for rz in (cz - reach).div_euclid(spacing)
                ..=(cz + reach).div_euclid(spacing)
            {
                let (ox, oz) = match dimension_structure_origin(
                    name, rx, rz, seed)
                {
                    Some(o) => o,
                    None => continue,
                };
                if (ox - (cx * 16 + 8)).abs() > radius + 16
                    || (oz - (cz * 16 + 8)).abs() > radius + 16
                {
                    continue;
                }
                let (cells, bounds) =
                    cached_structure_chunk_bounded(
                        name, ox, oz, cx, cz, seed,
                        |ov, b, rng| {
                            let gen = Gen::new(seed);
                            build_dimension_structure(
                                name, ov, b, ox, oz, rng, &gen);
                        },
                    );
                if shaper.as_deref().is_none_or(|shaper| {
                    velors_core::chunk_shape::
                        keeps_piece_bounds(shaper, bounds)
                }) {
                    for (pos, block) in cells {
                        overlay.insert(pos, block);
                    }
                }
            }
        }
    }
    if dim == DIM_END && cx.abs() <= 7 && cz.abs() <= 7 {
        for (pos, block) in cached_structure_chunk(
            "end_main_island", 0, 0, cx, cz, seed,
            |ov, b, rng| {
                let gen = Gen::new(seed);
                build_end_main_island(ov, b, 0, 0, rng, &gen);
            },
        ) {
            overlay.insert(pos, block);
        }
    }
    let overlay = Arc::new(overlay);
    if dim_overlay_cache().len() > 512 {
        dim_overlay_cache().clear();
    }
    dim_overlay_cache().insert(key, overlay.clone());
    overlay
}

/// Python `dimension_generated_block`: (name, runtime) before edits.
/// Overlay names are recovered from the runtime hash.
/// Nether/end only: the overworld and unknown ids read as
/// air here (their terrain is worldgen's, not this
/// module's) instead of falling through to End terrain --
/// the old else-branch reported the End spawn platform's
/// obsidian for an overworld query at (100, 49, 0).
pub fn dimension_generated_block(x: i32, y: i32, z: i32, dim: i32,
                                 seed: i64) -> (String, i32) {
    if !matches!(dim, DIM_NETHER | DIM_END) {
        return ("minecraft:air".to_string(), air_hash());
    }
    let overlay = dim_chunk_overlay(dim, x.div_euclid(16),
                                    z.div_euclid(16), seed);
    if let Some(&rt) = overlay.get(&(x, y, z)) {
        let name = registry().by_hash.get(&rt)
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| "minecraft:stone".into());
        return (name, rt);
    }
    let gen = Gen::new(seed);
    let name = if dim == DIM_NETHER {
        nether_terrain_name(&gen, x, y, z, None)
    } else {
        end_terrain_name(&gen, x, y, z, None)
    };
    (name.to_string(), dim_rt(name))
}

// ---------------------------------------------------------------------------
// Dimension chunk generation + encoding (Python
// `dimension_chunk_payload`)
// ---------------------------------------------------------------------------

/// Generate one nether/end chunk as `ChunkData` (same block layout
/// as the overworld; content at y 0..127 nether / 0..255 end,
/// heights = floor/top per column, biomes per column, `top_y`:
/// 127 nether; end max(63, overlay top, terrain top) clamped to
/// the End ceiling -- terrain alone can rise above y63 (main
/// island centre top is 56..=70), and a top_y that ignored it
/// sliced those columns out of the LevelChunk payload, so the
/// client rendered a truncated island on End entry/respawn).
pub fn generate_dimension_chunk(cx: i32, cz: i32, dim: i32,
                                seed: i64) -> ChunkData {
    generate_dimension_chunk_options(cx, cz, dim, seed,
                                     crate::config::GenOptions::default(),
                                     true)
}

/// Flat/void fallback shared by the dimension entries
/// below: generation off / flat / void, or the dimension
/// itself disabled, yields the same flat/void chunk as
/// the overworld. `flat_biome_id` is `config.
/// flat_biome_id()` verbatim (or the installed value on
/// a `Gen`): consulted only for a true flat world
/// (`options.flat && !options.void` on an enabled
/// dimension), where its error -- and an unknown id --
/// propagates unchanged, never a silently substituted
/// plains chunk. Void, generation-disabled non-flat,
/// and a disabled dimension (forced void below) never
/// consult it and keep plains, so a bad `flat-biome`
/// cannot break them.
fn dimension_flat_or_void_fallback(
    cx: i32, cz: i32, dim: i32, seed: i64,
    options: crate::config::GenOptions,
    dimension_enabled: bool,
    flat_biome_id: Result<i32, String>,
) -> Result<ChunkData, String> {
    let mut opts = options;
    if !dimension_enabled {
        opts.void = true;
        opts.flat = false;
    }
    // The fallback chunk belongs to dimension `dim`, so
    // its mod chunk shaper is that dimension's own hook
    // (`bedrock_chunk_shaper_for`), never the
    // overworld's: the flat/void preset is shared, the
    // shaper selection is not. An unknown id selects
    // none, as everywhere else.
    let shaper = velors_world::worldgen::chunk_shaper::
        bedrock_chunk_shaper_for(dim, seed);
    crate::worldgen::Gen::with_options(seed, opts)
        .generate_flat_or_void_with_flat_biome(
            cx, cz, flat_biome_id, None, shaper.as_deref())
}

/// Dimension chunk with the configured flat biome
/// threaded into the flat/disabled fallback: pass
/// `config.flat_biome_id()` verbatim. A true flat
/// world's config error / unknown id propagates before
/// any chunk is generated (fail-closed, no substitute
/// plains); void / generation-disabled / disabled
/// dimension keep plains and never consult the value.
/// Non-fallback generation is exactly
/// [`generate_dimension_chunk_options`]. Honest status:
/// the server lane must route the live config here
/// before a configured `flat-biome` changes a
/// production dimension chunk; until then the legacy
/// entry below uses the installed default (plains).
/// Nether/end only: the overworld (worldgen's chunk) and
/// unknown ids are an error, never a silently substituted
/// End chunk -- the old else-branches generated End
/// terrain/biomes for them, flat fallback included.
pub fn generate_dimension_chunk_options_with_flat_biome(
    cx: i32, cz: i32, dim: i32, seed: i64,
    options: crate::config::GenOptions,
    dimension_enabled: bool,
    flat_biome_id: Result<i32, String>,
) -> Result<ChunkData, String> {
    if !matches!(dim, DIM_NETHER | DIM_END) {
        return Err(format!(
            "dimension {dim} is not a nether/end dimension; \
             refusing to generate a substitute End chunk \
             {cx},{cz}"));
    }
    if !dimension_enabled || options.is_flat_or_void() {
        return dimension_flat_or_void_fallback(
            cx, cz, dim, seed, options, dimension_enabled,
            flat_biome_id);
    }
    Ok(generate_dimension_chunk_options(
        cx, cz, dim, seed, options, dimension_enabled))
}

#[cfg(all(test, feature = "core-tests"))]
mod flat_fallback_tests {
    use super::*;
    use crate::config::GenOptions;
    use crate::worldgen::{BIOME_DESERT, BIOME_PLAINS};

    #[test]
    fn dimension_flat_fallback_threads_flat_biome() {
        // Regression: worldgen deleted the infallible
        // plains wrapper; the dimension fallback must
        // route through the flat-biome entry. True flat
        // fills the configured biome and fails closed
        // on a config error / unknown id -- never
        // silent plains. Void, generation-off and a
        // disabled dimension keep plains and never
        // consult the value.
        let flat = GenOptions {
            flat: true, ..GenOptions::default() };
        let chunk =
            generate_dimension_chunk_options_with_flat_biome(
                0, 0, DIM_NETHER, 42, flat, true,
                Ok(BIOME_DESERT)).unwrap();
        assert!(chunk.biomes.iter()
                    .all(|&b| b == BIOME_DESERT),
                "{:?}", chunk.biomes);
        assert!(chunk.heights.iter().all(|&h| h == 3));
        assert!(matches!(
            generate_dimension_chunk_options_with_flat_biome(
                0, 0, DIM_END, 42, flat, true,
                Err("boom".to_string())),
            Err(e) if e == "boom"));
        assert!(
            generate_dimension_chunk_options_with_flat_biome(
                0, 0, DIM_NETHER, 42, flat, true, Ok(9999))
                .is_err());
        for (opts, enabled) in [
            (GenOptions { void: true,
                          ..GenOptions::default() }, true),
            (GenOptions { generation: false,
                          ..GenOptions::default() }, true),
            // Disabled dimension forces void even on a
            // flat world: plains, value not consulted.
            (flat, false),
        ] {
            let chunk =
                generate_dimension_chunk_options_with_flat_biome(
                    3, 3, DIM_NETHER, 42, opts, enabled,
                    Err("boom".to_string())).unwrap();
            assert!(chunk.biomes.iter()
                        .all(|&b| b == BIOME_PLAINS),
                    "{:?}", chunk.biomes);
        }
        // Legacy infallible entry: installed default
        // (plains) on true flat, as flat worlds have
        // always carried.
        let chunk = generate_dimension_chunk_options(
            0, 0, DIM_NETHER, 42, flat, true);
        assert!(chunk.biomes.iter()
                    .all(|&b| b == BIOME_PLAINS));
    }
}

/// Dimension chunk honouring generation toggles: generation off /
/// flat / void, or the dimension itself disabled, yields the same
/// flat/void fallback as the overworld. This infallible
/// entry carries no config value, so the fallback uses
/// the `Gen`'s installed flat biome (default plains);
/// callers with a configured `flat-biome` must use
/// [`generate_dimension_chunk_options_with_flat_biome`]
/// so a true flat world is never silently plains. A
/// fallback error here fails closed (loud panic naming
/// it), never a substitute-biome chunk. Likewise a
/// non-nether/end `dim` (overworld/unknown) panics here
/// instead of generating a substitute End chunk; the
/// Result entry above reports it as an error instead.
pub fn generate_dimension_chunk_options(
    cx: i32, cz: i32, dim: i32, seed: i64,
    options: crate::config::GenOptions, dimension_enabled: bool,
) -> ChunkData {
    if !matches!(dim, DIM_NETHER | DIM_END) {
        panic!(
            "dimension {dim} is not a nether/end dimension; \
             refusing to generate a substitute End chunk \
             {cx},{cz}");
    }
    if !dimension_enabled || options.is_flat_or_void() {
        let installed = crate::worldgen::Gen::with_options(
            seed, options).installed_flat_biome().clone();
        return dimension_flat_or_void_fallback(
            cx, cz, dim, seed, options, dimension_enabled,
            installed)
            .unwrap_or_else(|e| panic!(
                "flat-biome config error, refusing to \
                 generate a substitute-biome flat \
                 dimension chunk {cx},{cz}: {e}"));
    }
    let gen = Gen::new(seed);
    let overlay = dim_chunk_overlay(dim, cx, cz, seed);
    let rt_air = air_hash();
    let mut blocks = vec![rt_air; SUBCHUNKS * 4096];
    let mut heights = [0i32; 256];
    let mut biomes = [0i32; 256];
    // Single geometry authority: live48::settings presets
    // (nether 0..=127, end 0..=255); no local literal pair.
    let column = if dim == DIM_NETHER {
        crate::live48::settings::NETHER
    } else {
        crate::live48::settings::END
    };
    let y_max = column.max_y();
    // BH26: one Velors final-density volume for the whole
    // chunk (y 0..127, index y + (lx + lz * 16) * 128); column
    // facts and terrain names derive from this grid, the same
    // grid the point APIs read, so they cannot disagree.
    let grid = dim_density_grid(dim, cx, cz, seed);
    // End biome via the diagnostic variant, once per
    // chunk at the centre column: the full diagnostic
    // (variant + erosion sample) is what Velors decided;
    // the wire write below can only carry the Bedrock id,
    // 9 for every variant, so reducing it is the explicit
    // `bedrock_id()` call the diagnostic type requires --
    // wire bytes are unchanged from the old constant
    // write. An entry error falls back to that same 9
    // instead of failing generation over a diagnostic.
    // Chunk origins wrap here and in the fill/stamp
    // below, matching `dim_density_grid`'s volume origin
    // and `nether_columns`/`end_columns`: a far chunk
    // coord panicked on the plain `cx * 16` in debug
    // while release wrapped to the grid's own origin,
    // so debug and release generated different chunks
    // (panic vs wrapped terrain). Wrapping keeps the
    // release output bit-identical and the diagnostic,
    // fill columns and overlay stamp on that one origin.
    let end_biome = if dim == DIM_NETHER {
        BIOME_THE_END
    } else {
        match end_biome_diagnostic(
            seed,
            cx.wrapping_mul(16).wrapping_add(8),
            cz.wrapping_mul(16).wrapping_add(8),
        ) {
            Ok(diagnostic) => diagnostic.bedrock_id(),
            Err(_) => BIOME_THE_END,
        }
    };
    debug_assert_eq!(end_biome, BIOME_THE_END);
    // Speed: the terrain names the fill below can produce
    // are a closed set (`nether_terrain_name_solid` plus
    // end_stone/air), so resolve their runtime ids once
    // per chunk instead of a DashMap<String> hash lookup
    // (`dim_rt`) for every one of the 32k (nether) / 65k
    // (End) cells. An unlisted future name falls back to
    // `dim_rt`, so the table can never substitute a wrong
    // block; it only skips the repeated lookup.
    let (rt_dim_air, rt_basalt, rt_bedrock, rt_blackstone,
         rt_crimson_nylium, rt_gravel, rt_lava, rt_magma,
         rt_nether_wart, rt_netherrack, rt_soul_sand,
         rt_soul_soil, rt_warped_nylium, rt_end_stone) = (
        dim_rt("minecraft:air"), dim_rt("minecraft:basalt"),
        dim_rt("minecraft:bedrock"),
        dim_rt("minecraft:blackstone"),
        dim_rt("minecraft:crimson_nylium"),
        dim_rt("minecraft:gravel"), dim_rt("minecraft:lava"),
        dim_rt("minecraft:magma"),
        dim_rt("minecraft:nether_wart_block"),
        dim_rt("minecraft:netherrack"),
        dim_rt("minecraft:soul_sand"),
        dim_rt("minecraft:soul_soil"),
        dim_rt("minecraft:warped_nylium"),
        dim_rt("minecraft:end_stone"),
    );
    let terrain_rt = |name: &str| match name {
        "minecraft:air" => rt_dim_air,
        "minecraft:basalt" => rt_basalt,
        "minecraft:bedrock" => rt_bedrock,
        "minecraft:blackstone" => rt_blackstone,
        "minecraft:crimson_nylium" => rt_crimson_nylium,
        "minecraft:gravel" => rt_gravel,
        "minecraft:lava" => rt_lava,
        "minecraft:magma" => rt_magma,
        "minecraft:nether_wart_block" => rt_nether_wart,
        "minecraft:netherrack" => rt_netherrack,
        "minecraft:soul_sand" => rt_soul_sand,
        "minecraft:soul_soil" => rt_soul_soil,
        "minecraft:warped_nylium" => rt_warped_nylium,
        "minecraft:end_stone" => rt_end_stone,
        _ => dim_rt(name),
    };
    // End terrain lives at y 0..=127; above that the fill
    // only rewrote the prefilled air over itself for all
    // 32k cells of y 128..=255 (name match + index + store
    // per cell). Cap the terrain loop at 127 when the
    // table's air id is the prefill id -- the equality
    // guard keeps the chunk byte-identical even if the
    // two air ids ever diverge, and the overlay stamp
    // below still covers the full 0..=y_max range.
    let terrain_y_max = if dim == DIM_END && rt_dim_air == rt_air {
        127
    } else {
        y_max
    };
    for lx in 0..16i32 {
        for lz in 0..16i32 {
            let (x, z) = (
                cx.wrapping_mul(16).wrapping_add(lx),
                cz.wrapping_mul(16).wrapping_add(lz),
            );
            let idx = (lx * 16 + lz) as usize;
            let base = ((lx + lz * 16) * 128) as usize;
            let solid: [bool; 128] =
                std::array::from_fn(|y| grid[base + y] > 0.0);
            let biome = if dim == DIM_NETHER {
                nether_biome_at(&gen, x, z)
            } else {
                end_biome
            };
            heights[idx] = if dim == DIM_NETHER {
                nether_column_from_solid(&solid, biome).0
                    .max(NETHER_LAVA_LEVEL)
            } else {
                end_column_from_solid(&solid).0
            };
            biomes[idx] = biome;
            // Above-run facts for the whole column in one
            // reverse pass (nether only; the End branch
            // never reads them), instead of rescanning up
            // to 7 cells above each of the 128 cells.
            let above_runs = if dim == DIM_NETHER {
                capped_above_runs(&solid)
            } else {
                [0i32; 128]
            };
            for y in 0..=terrain_y_max {
                // Terrain only here; the overlay is stamped
                // over the finished fill below (same winner,
                // no per-cell hash probe).
                let name = if dim == DIM_NETHER {
                    nether_terrain_name_solid(
                        &gen, x, y, z, biome,
                        solid[y as usize],
                        y < 127 && solid[y as usize + 1],
                        y > 0 && solid[y as usize - 1],
                        above_runs[y as usize])
                } else if y <= 127 && solid[y as usize] {
                    "minecraft:end_stone"
                } else {
                    "minecraft:air"
                };
                let runtime = terrain_rt(name);
                // Cell index authority is live48
                // feature_region's bridge contract
                // (lx/lz/y in-column by loop bounds).
                blocks[crate::live48::feature_region::
                    bridge_block_index(MIN_Y, lx, y, lz)]
                    = runtime;
            }
        }
    }
    // Overlay stamp: decor/structure cells win over terrain,
    // exactly as the old per-cell `overlay.get` in the fill
    // loop decided, but iterating the overlay (its actual
    // stamped cells) instead of hash-probing all 32k/65k
    // chunk cells. The accepted set is identical: this
    // chunk's x/z and y in 0..=y_max; anything outside was
    // never consulted by the fill and stays ignored.
    for (&(x, y, z), &rt) in overlay.iter() {
        let lx = x.wrapping_sub(cx.wrapping_mul(16));
        let lz = z.wrapping_sub(cz.wrapping_mul(16));
        if (0..16).contains(&lx) && (0..16).contains(&lz)
            && (0..=y_max).contains(&y)
        {
            blocks[crate::live48::feature_region::
                bridge_block_index(MIN_Y, lx, y, lz)] = rt;
        }
    }
    let top_y = if dim == DIM_NETHER {
        column.max_y()
    } else {
        // Terrain heights count too, not just the overlay:
        // see the `generate_dimension_chunk` doc. Clamp to
        // the End ceiling so no stamp can push the payload
        // past the dimension's 16 sections.
        overlay.keys().map(|k| k.1).max().unwrap_or(63).max(63)
            .max(heights.iter().copied().max().unwrap_or(63))
            .clamp(63, column.max_y())
    };
    let mut chunk = ChunkData {
        cx, cz, seed, blocks, heights, biomes,
        cave_quarts: Box::new([None; 1536]), top_y,
    };
    // Velors chunk shaper (chunk_shape lane): the
    // dimension's shaper lays over the finished chunk
    // through worldgen's one applier, clipped to this
    // dimension's column; vanilla's hook returns None.
    if let Some(shaper) = velors_world::worldgen::
        chunk_shaper::bedrock_nether_end_chunk_shaper_for(dim, seed)
    {
        crate::worldgen::apply_chunk_shaper(
            &mut chunk, &*shaper,
            column.min_y(), column.height(),
            // As in worldgen's shape_chunk: Velors/Java
            // run ids fold through the registry's one
            // Java->Bedrock map, verbatim Bedrock-only
            // ids fall back, unknown names are skipped.
            &mut |name| {
                registry().velors_block_to_bedrock(name)
                    .or_else(|| registry().blocks
                        .contains_key(name)
                        .then(|| name.to_string()))
                    .map(|b| dim_rt(&b))
            });
    }
    chunk.truncate();
    chunk
}

/// Biome overrides landing in chunk (`cx`, `cz`) within
/// `biome_subs` biome sections, as
/// (sub, lx, lz, ly, biome) -- exactly the cells the old
/// per-cell probe in `dimension_chunk_payload` could hit
/// (x/z inside the chunk, y in 0..biome_subs*16). Sparse
/// override maps (the usual /fillbiome residue) are
/// scanned once instead of paying a HashMap probe for
/// every one of the chunk's 32k (nether) / 65k (End)
/// cells; a map larger than the cell count keeps the
/// per-cell probe, so a huge global map is never scanned
/// whole per chunk. Chunk origins wrap, matching
/// `nether_columns` / `end_columns`.
fn local_biome_overrides(
    cx: i32, cz: i32, biome_subs: i32,
    overrides: &HashMap<(i32, i32, i32), i32>,
) -> Vec<(i32, i32, i32, i32, i32)> {
    if biome_subs <= 0 {
        return Vec::new();
    }
    let cells = (biome_subs as usize).saturating_mul(4096);
    let mut local = Vec::new();
    if overrides.len() <= cells {
        let (ox, oz) = (cx.wrapping_mul(16), cz.wrapping_mul(16));
        for (&(x, y, z), &biome) in overrides {
            let lx = x.wrapping_sub(ox);
            let lz = z.wrapping_sub(oz);
            if (0..16).contains(&lx) && (0..16).contains(&lz)
                && y >= 0 && y / 16 < biome_subs
            {
                local.push((y / 16, lx, lz, y % 16, biome));
            }
        }
    } else {
        for sub in 0..biome_subs {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    for ly in 0..16i32 {
                        if let Some(&biome) = overrides.get(&(
                            cx.wrapping_mul(16).wrapping_add(lx),
                            sub * 16 + ly,
                            cz.wrapping_mul(16).wrapping_add(lz),
                        )) {
                            local.push((sub, lx, lz, ly, biome));
                        }
                    }
                }
            }
        }
    }
    local
}

/// Python `dimension_chunk_payload`: (subchunk_count, payload) for
/// nether (8 subchunks y0..127, 8 biome subchunks) / end (subchunks
/// y0..top, 16 biome subchunks). Edits and biome overrides are
/// applied like Python's WORLD_BLOCKS_BY_DIM / BIOME_OVERRIDES_BY_DIM.
/// A non-nether/end `dim` panics in the generation entry
/// below rather than encoding a substitute End chunk.
pub fn dimension_chunk_payload(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
) -> (usize, Vec<u8>) {
    let mut chunk = generate_dimension_chunk(cx, cz, dim, seed);
    if let Some(edits) = edits {
        chunk.apply_edits(edits);
    }
    let column = if dim == DIM_NETHER {
        crate::live48::settings::NETHER
    } else {
        crate::live48::settings::END
    };
    // Clamp to the dimension's own section range: an edit
    // above the build ceiling (setblock/respawn tooling can
    // record one; `apply_edits` raises `top_y` unchecked)
    // must not inflate the subchunk count past what the
    // dimension has (8 nether / 16 end) -- a LevelChunk
    // claiming more sections than the biome storages that
    // follow is malformed and black-screens the client on
    // dimension entry. In-range edits still extend the
    // payload exactly as before.
    let (lo, hi) = column.section_range();
    let top_section = chunk.top_y.div_euclid(16).clamp(lo, hi);
    let sub_ys: Vec<i32> = (lo..=top_section).collect();
    let rt_air = air_hash();
    let mut payload = Vec::with_capacity(16 * 1024);
    for &sub_y in &sub_ys {
        let sub = (sub_y
            - crate::live48::settings::OVERWORLD.min_section())
            as usize;
        let values = chunk.blocks.get(sub * 4096..(sub + 1) * 4096);
        if values.map(|v| v.iter().all(|&b| b == rt_air))
            .unwrap_or(true) {
            payload.extend_from_slice(&[0x08, 0x00]);
        } else {
            payload.extend_from_slice(&[0x08, 0x01]);
            paletted_storage_into(&mut payload, values.unwrap());
        }
    }
    let biome_subs = column.section_count();
    // Constant over y: without overrides encode once, repeat.
    let overrides = biome_overrides.filter(|o| !o.is_empty());
    match overrides {
        None => {
            let mut storage = Vec::new();
            biome_storage_into(&mut storage, &chunk.biomes);
            for _ in 0..biome_subs {
                payload.extend_from_slice(&storage);
            }
        }
        Some(overrides) => {
            // Bucket this chunk's overrides by section
            // once (see `local_biome_overrides`); the
            // column fill + per-section paletted encode
            // below are byte-identical to the old
            // per-cell-probe form.
            let mut by_sub: Vec<Vec<(usize, i32)>> =
                vec![Vec::new(); biome_subs as usize];
            for (sub, lx, lz, ly, biome) in
                local_biome_overrides(cx, cz, biome_subs, overrides)
            {
                let idx = crate::live48::feature_region::
                    bridge_block_index(0, lx, 0, lz) + ly as usize;
                by_sub[sub as usize].push((idx, biome));
            }
            for sub in 0..biome_subs {
                let mut biome_values = [0i32; 4096];
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        let biome = chunk.biomes[(lx * 16 + lz) as usize];
                        let base_idx =
                            crate::live48::feature_region::
                                bridge_block_index(0, lx, 0, lz);
                        biome_values[base_idx..base_idx + 16].fill(biome);
                    }
                }
                for &(idx, biome) in &by_sub[sub as usize] {
                    biome_values[idx] = biome;
                }
                paletted_storage_into(&mut payload, &biome_values);
            }
        }
    }
    payload.push(0x00); // border blocks count
    (sub_ys.len(), payload)
}

/// LevelChunk packet for a dimension chunk (worldgen encoding,
/// dimension field set).
pub fn dimension_level_chunk_packet(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
) -> Vec<u8> {
    dimension_level_chunk_packet_with_tail(
        cx, cz, dim, seed, edits, biome_overrides, &[])
}

/// Dimension LevelChunk with block-entity NBT tail (0.7.0): the
/// tail is appended after the border-blocks byte, mirroring
/// `worldgen::level_chunk_packet_with_tail`.
pub fn dimension_level_chunk_packet_with_tail(
    cx: i32, cz: i32, dim: i32, seed: i64,
    edits: Option<&HashMap<(i32, i32, i32), i32>>,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
    block_entity_tail: &[u8],
) -> Vec<u8> {
    let (sub_count, mut payload) =
        dimension_chunk_payload(cx, cz, dim, seed, edits, biome_overrides);
    payload.extend_from_slice(block_entity_tail);
    let mut w = Writer::with_capacity(payload.len() + 16);
    w.packet(PK_LEVEL_CHUNK);
    w.varint(cx as i64);
    w.varint(cz as i64);
    w.varint(dim as i64);
    w.varuint(sub_count as u64);
    w.bool(false); // blob cache disabled
    w.varuint(payload.len() as u64);
    w.bytes(&payload);
    w.finish()
}

// ---------------------------------------------------------------------------
// Nether portals (Python `find_portal_frame`, `fill_portal_frame`,
// `build_portal`, `find_destination_portal`, `safe_portal_y`) as pure
// functions over a caller-supplied block-name lookup.
// ---------------------------------------------------------------------------

pub const PORTAL_INTERIOR: [&str; 4] = [
    "minecraft:air", "minecraft:fire", "minecraft:portal",
    "minecraft:cave_air",
];

/// A valid obsidian frame; interior bounds along `axis` ("x"/"z")
/// in plane `plane`, u in [u0, u1], y in [y0, y1].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalFrame {
    pub axis: char,
    pub plane: i32,
    pub u0: i32,
    pub u1: i32,
    pub y0: i32,
    pub y1: i32,
}

/// The one portal-axis normalization: only 'z' is a z-axis
/// portal, everything else is x. `build_portal`,
/// `portal_block_runtime`, `find_portal_frame_preferred`,
/// `find_empty_portal_frame` and `portal_largest_rectangle`
/// already read axes this way; the `PortalFrame` consumers
/// below used to read a non-'x' axis as z instead, so a frame
/// carrying an invalid axis (public fields, so any caller can
/// build one) filled / measured / exited in the z plane while
/// its `portal_axis` state said x -- geometry and state split,
/// the same defect R45 fixed at the rectangle producer.
fn normalized_portal_axis(axis: char) -> char {
    if axis == 'z' { 'z' } else { 'x' }
}

impl PortalFrame {
    /// True unless this is a z-axis frame; an invalid axis is
    /// x, matching `normalized_portal_axis` / the runtime state.
    fn is_x_axis(&self) -> bool {
        normalized_portal_axis(self.axis) == 'x'
    }
    // Saturating: the fields are public, so a crafted
    // frame can carry reversed extreme bounds
    // (u0 = i32::MAX, u1 = i32::MIN) whose plain
    // `u1 - u0 + 1` panics in debug and wraps to a
    // valid-looking width 2 in release (height
    // likewise), letting `is_valid` bless a frame
    // spanning the whole i32 range backwards.
    // Saturation keeps every out-of-range frame
    // out of Velors's 2..=21 / 3..=21 validity
    // window; real frames are unchanged.
    pub fn width(&self) -> i32 {
        self.u1.saturating_sub(self.u0).saturating_add(1)
    }
    pub fn height(&self) -> i32 {
        self.y1.saturating_sub(self.y0).saturating_add(1)
    }
    fn from_velors_shape(
        shape: velors_world::level::portal::PortalShape,
    ) -> Option<Self> {
        if !shape.is_valid() {
            return None;
        }
        let bottom = shape.bottom_left;
        // Checked edges, as in `portal_largest_rectangle`:
        // a valid width/height does not keep the far edge
        // representable when the shape search ran at an
        // i32 extreme (lookup reporting a frame there).
        // Plain `bottom.x - width + 1` / `bottom.y +
        // height - 1` panicked in debug and wrapped the
        // frame to the far side of the world in release;
        // an unrepresentable edge fails closed instead.
        let y1 = bottom.y.checked_add(shape.height - 1)?;
        Some(if shape.x_axis {
            Self {
                axis: 'x',
                plane: bottom.z,
                u0: bottom.x.checked_sub(shape.width - 1)?,
                u1: bottom.x,
                y0: bottom.y,
                y1,
            }
        } else {
            Self {
                axis: 'z',
                plane: bottom.x,
                u0: bottom.z,
                u1: bottom.z.checked_add(shape.width - 1)?,
                y0: bottom.y,
                y1,
            }
        })
    }
    /// The same rectangle as Velors's `PortalShape` (BH-laneK
    /// direct-call adapter). Bedrock adaptation: our axis char +
    /// plane + u/y bounds become Velors's x-axis flag, right
    /// direction and bottom-left corner; `portal_blocks` is the
    /// caller's count of filled interior cells. Velors's own
    /// invariant (vendored `level::portal::find_portal_shape`):
    /// x-axis portals have `right = West` and `bottom_left` at
    /// the MAX-x end (width extends west from there), z-axis
    /// `right = South` with `bottom_left` at the min-z end --
    /// BH fix lane GEN corrected this adapter from East/min-x,
    /// which `is_valid`/`is_complete` could not see but any
    /// future field reader would have read backwards.
    fn velors_shape(&self, portal_blocks: i32)
        -> velors_world::level::portal::PortalShape
    {
        use velors_core::geometry::Direction;
        let (right, bottom_left) = if self.is_x_axis() {
            (Direction::West,
             velors_core::position::BlockPos::new(
                 self.u1, self.y0, self.plane))
        } else {
            (Direction::South,
             velors_core::position::BlockPos::new(
                 self.plane, self.y0, self.u0))
        };
        velors_world::level::portal::PortalShape {
            x_axis: self.is_x_axis(),
            right,
            bottom_left,
            width: self.width(),
            height: self.height(),
            portal_blocks,
        }
    }
    /// Velors PortalShape.isValid: interior 2..21 x 3..21
    /// (direct Velors call, BH-laneK).
    pub fn is_valid(&self) -> bool {
        self.velors_shape(0).is_valid()
    }
    /// Velors `FoundRectangle` for this frame (BH-laneK adapter
    /// for `level::portal_travel` relative/exit position).
    fn velors_rectangle(&self)
        -> velors_world::level::portal_travel::FoundRectangle
    {
        // FoundRectangle's corner is the true minimum corner,
        // which for an x-axis PortalShape is NOT `bottom_left`
        // (that sits at the max-x end, see `velors_shape`), so
        // derive it from the frame bounds directly.
        let min_corner = if self.is_x_axis() {
            velors_core::position::BlockPos::new(
                self.u0, self.y0, self.plane)
        } else {
            velors_core::position::BlockPos::new(
                self.plane, self.y0, self.u0)
        };
        velors_world::level::portal_travel::FoundRectangle {
            min_corner,
            axis1_size: self.width(),
            axis2_size: self.height(),
        }
    }
}

/// Portal blocks already inside the frame (Velors
/// PortalShape.portal_blocks).
pub fn portal_frame_portal_count<F>(frame: &PortalFrame, name_at: &F)
    -> i32
where
    F: Fn(i32, i32, i32) -> String,
{
    // Count in place, in `fill_portal_frame`'s sorted
    // (u, y) order: materialising + sorting the whole
    // interior Vec just to count it allocated on every
    // completeness check. Invalid frames count 0 and
    // never probe the lookup, as the empty fill did.
    if !frame.is_valid() {
        return 0;
    }
    let mut count = 0;
    for u in frame.u0..=frame.u1 {
        for y in frame.y0..=frame.y1 {
            let (x, z) = if frame.is_x_axis() {
                (u, frame.plane)
            } else {
                (frame.plane, u)
            };
            if name_at(x, y, z) == "minecraft:portal" {
                count += 1;
            }
        }
    }
    count
}

/// Velors PortalShape.isComplete: valid + every interior cell
/// is a portal block (direct Velors call, BH-laneK; the filled
/// count is read through the Bedrock name lookup).
pub fn portal_frame_is_complete<F>(frame: &PortalFrame, name_at: &F)
    -> bool
where
    F: Fn(i32, i32, i32) -> String,
{
    frame.velors_shape(portal_frame_portal_count(frame, name_at))
        .is_complete()
}

/// Valid frame holding NO portal block yet (Velors
/// findEmptyPortalShape). SERVER HOOK: ignition
/// (try_ignite_portal_at) should use this, not
/// find_portal_frame, so fire appearing next to / inside an
/// already-lit portal does not refill it and replay the
/// trigger sound + plugin event; preferred axis from the
/// igniting face (north/south face -> 'x', east/west -> 'z',
/// up/down -> either, Velors fire_can_be_placed_at).
pub fn find_empty_portal_frame<F>(
    dim: i32, cell: (i32, i32, i32), preferred_axis: char,
    name_at: F,
) -> Option<PortalFrame>
where
    F: Fn(i32, i32, i32) -> String,
{
    // Nether portals exist only in the overworld and the
    // nether: the End and any unknown dimension id have no
    // ignitable frame. (Gating only on DIM_END let an
    // unknown id fall through to the overworld min-Y below
    // and report a frame there, unlike
    // `find_destination_portal`, which already gates on
    // exactly these two dimensions.)
    if !matches!(dim, DIM_OVERWORLD | DIM_NETHER) {
        return None;
    }
    let shape = velors_world::level::portal::
        bedrock_find_empty_portal_shape(
            velors_core::position::BlockPos::new(cell.0, cell.1, cell.2),
            preferred_axis != 'z',
            if dim == DIM_NETHER { 0 } else { -64 },
            |pos| name_at(pos.x, pos.y, pos.z),
        )?;
    PortalFrame::from_velors_shape(shape)
}

/// Connected minecraft:portal cells containing `pos`
/// (6-neighbour BFS, capped) -- extinguishing / frame-break
/// cleanup. SERVER HOOK: extinguish_portal_at's inline BFS
/// can delegate here; on obsidian frame break, remove these
/// cells (vanilla portal collapses when its frame breaks).
pub fn portal_connected_cells<F>(
    pos: (i32, i32, i32), cap: usize, name_at: F,
) -> Vec<(i32, i32, i32)>
where
    F: Fn(i32, i32, i32) -> String,
{
    let mut seen: HashSet<(i32, i32, i32)> = HashSet::new();
    let mut stack = vec![pos];
    let mut out = Vec::new();
    while let Some(cell) = stack.pop() {
        if !seen.insert(cell) || out.len() >= cap {
            continue;
        }
        if name_at(cell.0, cell.1, cell.2) != "minecraft:portal" {
            continue;
        }
        out.push(cell);
        for (dx, dy, dz) in FACE_OFFSETS {
            // A portal cell on the i32 edge has no
            // neighbour past it; checked stepping
            // skips that side instead of panicking
            // (debug) / wrapping to the far side of
            // the world (release).
            if let (Some(x), Some(y), Some(z)) = (
                cell.0.checked_add(dx),
                cell.1.checked_add(dy),
                cell.2.checked_add(dz),
            ) {
                stack.push((x, y, z));
            }
        }
    }
    out
}

/// Velors PortalShape.getRelativePosition: where in the
/// portal rectangle an entity of `width`x`height` at `pos`
/// stands -- (right, up) as 0..1 fractions, forward in blocks
/// from the portal plane centre.
pub fn portal_relative_position(
    frame: &PortalFrame, pos: (f64, f64, f64),
    width: f64, height: f64,
) -> (f64, f64, f64) {
    // BH-laneK: direct Velors
    // `level::portal_travel::relative_position`. Bedrock
    // adaptation: entity width/height narrow f64 -> f32 (vanilla
    // entity dimensions are floats) and the Vec3 result widens
    // back to this module's tuple surface.
    let rel = velors_world::level::portal_travel::relative_position(
        frame.velors_rectangle(),
        frame.is_x_axis(),
        velors_core::geometry::Vec3::new(pos.0, pos.1, pos.2),
        width as f32,
        height as f32,
    );
    (rel.x, rel.y, rel.z)
}

/// Velors NetherPortalBlock.createDimensionTransition exit
/// point: bottom-centre of the entity in the exit portal at
/// the same relative spot, plus yaw delta (0 same axis, 90
/// when the exit portal is rotated). SERVER HOOK:
/// travel_nether_portal currently arrives at the destination
/// portal's lowest cell centre with unchanged yaw; use
/// entry frame + relative position + this for vanilla feel
/// (needs the destination frame: find_portal_frame at the
/// found portal cell).
pub fn portal_exit_position(
    exit: &PortalFrame, entry_axis: char,
    offset: (f64, f64, f64), width: f64, height: f64,
) -> ((f64, f64, f64), f32) {
    // BH-laneK: direct Velors
    // `level::portal_travel::exit_position` (same f32 narrowing
    // adaptation as `portal_relative_position`).
    let (pos, rotation) =
        velors_world::level::portal_travel::exit_position(
            exit.velors_rectangle(),
            exit.is_x_axis(),
            normalized_portal_axis(entry_axis) == 'x',
            velors_core::geometry::Vec3::new(
                offset.0, offset.1, offset.2),
            width as f32,
            height as f32,
        );
    ((pos.x, pos.y, pos.z), rotation)
}

/// Largest rectangle of `minecraft:portal` cells around `cell`
/// in the portal plane (Velors `portal_travel::
/// largest_rectangle_around`, direct call; vanilla limits
/// 21x21). This is the destination rectangle vanilla derives
/// from the found portal block itself, so exit position works
/// even when the obsidian frame is damaged/partial and
/// `find_portal_frame` rightly returns None. None when `cell`
/// is not a portal block. SERVER HOOK: travel_nether_portal
/// arrival: rectangle -> `portal_exit_position` ->
/// `portal_collision_free_position`.
pub fn portal_largest_rectangle<F>(
    cell: (i32, i32, i32), axis: char, name_at: F,
) -> Option<PortalFrame>
where
    F: Fn(i32, i32, i32) -> String,
{
    if name_at(cell.0, cell.1, cell.2) != "minecraft:portal" {
        return None;
    }
    // Normalize like `build_portal` / `portal_block_runtime` /
    // `find_portal_frame_preferred`: only 'z' is a z-axis
    // portal, everything else is x. Treating a non-'x' axis
    // as z here (the old branch) returned a frame whose
    // geometry lay in the z plane while `axis` carried the
    // invalid char, so the rectangle disagreed with the
    // `portal_axis` state (`portal_block_runtime` maps the
    // same char to 'x') and with every axis comparison
    // downstream (`portal_exit_position` yaw, fill order).
    let axis = normalized_portal_axis(axis);
    use velors_core::geometry::Axis;
    let (axis1, plane) = if axis == 'x' {
        (Axis::X, cell.2)
    } else {
        (Axis::Z, cell.0)
    };
    let rect = velors_world::level::portal_travel::
        largest_rectangle_around(
            velors_core::position::BlockPos::new(
                cell.0, cell.1, cell.2),
            axis1, 21, Axis::Y, 21,
            |p| name_at(p.x, p.y, p.z) == "minecraft:portal",
        );
    if rect.axis1_size <= 0 || rect.axis2_size <= 0 {
        return None;
    }
    let u0 = if axis == 'x' { rect.min_corner.x }
             else { rect.min_corner.z };
    // A real rectangle's far edges are representable
    // (its cells exist); an unrepresentable edge can
    // only come from a lookup reporting portal past
    // the i32 edge, so fail closed instead of
    // panicking / wrapping the frame to the far side.
    let u1 = u0.checked_add(rect.axis1_size - 1)?;
    let y1 = rect.min_corner.y
        .checked_add(rect.axis2_size - 1)?;
    Some(PortalFrame {
        axis,
        plane,
        u0,
        u1,
        y0: rect.min_corner.y,
        y1,
    })
}

/// Velors `portal_travel::collision_free_position`
/// (PortalShape.findCollisionFreePosition), direct call: the
/// exit bottom-centre nudged to the nearest spot where an
/// entity of `width`x`height` fits. Bedrock adaptation: the
/// name lookup maps non-colliding names (air/fire/portal/
/// fluids/plants by the interior list + water/lava) to no
/// shape and everything else to a full cube -- exact for
/// obsidian/portal/air around a portal, approximate for
/// partial blocks (stairs/slabs) beside it. No world border
/// in Bedrock survival here, so bounds are effectively open.
pub fn portal_collision_free_position<F>(
    bottom_center: (f64, f64, f64), width: f64, height: f64,
    name_at: F,
) -> (f64, f64, f64)
where
    F: Fn(i32, i32, i32) -> String,
{
    use velors_core::geometry::{Aabb, Vec3, VoxelShape};
    let border = velors_world::level::portal_travel::BorderBounds {
        min_x: -30_000_000.0, min_z: -30_000_000.0,
        max_x: 30_000_000.0, max_z: 30_000_000.0,
    };
    let pos = velors_world::level::portal_travel::
        collision_free_position(
            Vec3::new(bottom_center.0, bottom_center.1,
                      bottom_center.2),
            width as f32, height as f32, &border,
            |p| {
                let name = name_at(p.x, p.y, p.z);
                if PORTAL_INTERIOR.contains(&name.as_str())
                    || matches!(name.as_str(),
                        "minecraft:water" | "minecraft:flowing_water"
                        | "minecraft:lava"
                        | "minecraft:flowing_lava")
                {
                    None
                } else {
                    VoxelShape::from_box(Aabb::block(p)).ok()
                }
            },
        );
    (pos.x, pos.y, pos.z)
}

/// Valid obsidian frame whose interior contains `cell`, or None.
/// Outer size 4x5..23x23, corners optional.
pub fn find_portal_frame<F>(dim: i32, cell: (i32, i32, i32),
                            name_at: F) -> Option<PortalFrame>
where
    F: Fn(i32, i32, i32) -> String,
{
    find_portal_frame_preferred(dim, cell, 'x', name_at)
}

/// As above, trying `preferred_axis` first (Velors
/// findAnyShape axis preference from the igniting face).
pub fn find_portal_frame_preferred<F>(
    dim: i32, cell: (i32, i32, i32), preferred_axis: char,
    name_at: F,
) -> Option<PortalFrame>
where
    F: Fn(i32, i32, i32) -> String,
{
    // Same dimension gate as `find_empty_portal_frame` /
    // `find_destination_portal`: overworld and nether only.
    // An unknown id must not silently scan as the overworld
    // (the old DIM_END-only gate did exactly that).
    if !matches!(dim, DIM_OVERWORLD | DIM_NETHER) {
        return None;
    }
    // Velors's copied PortalShape search is the sole frame
    // scanner; this Bedrock boundary only supplies canonical
    // block names and converts the resulting shape.
    let shape = velors_world::level::portal::
        bedrock_find_portal_shape_preferred(
            velors_core::position::BlockPos::new(cell.0, cell.1, cell.2),
            preferred_axis != 'z',
            if dim == DIM_NETHER { 0 } else { -64 },
            |pos| name_at(pos.x, pos.y, pos.z),
        )?;
    PortalFrame::from_velors_shape(shape)
}

/// Python `portal_block_runtime`: portal block with axis state.
/// Only 'x'/'z' are valid `portal_axis` values; anything else
/// normalizes to 'x' (the axis `build_portal` lays out for a
/// non-'z' axis) instead of writing an invalid state value
/// whose runtime id would not match the placed geometry.
pub fn portal_block_runtime(axis: char) -> i32 {
    let reg = registry();
    let mut states: Vec<(String, StateValue)> = reg
        .blocks.get("minecraft:portal")
        .map(|d| d.default_states())
        .unwrap_or_default();
    let axis_str = normalized_portal_axis(axis).to_string();
    if let Some(slot) = states.iter_mut().find(|(k, _)| k == "portal_axis") {
        slot.1 = StateValue::Str(axis_str);
    } else {
        states.push(("portal_axis".into(), StateValue::Str(axis_str)));
    }
    reg.runtime_id("minecraft:portal", &states)
}

/// Positions to fill with portal blocks for a frame (Python
/// `fill_portal_frame` minus the world mutation).
pub fn fill_portal_frame(frame: &PortalFrame) -> Vec<(i32, i32, i32)> {
    // Generate directly in the sorted (u, y) order the
    // old Velors-cells + sort produced, pre-sized:
    // no intermediate Vec and no O(n log n) sort for a
    // rectangle whose order is known. Invalid frames
    // fill nothing, exactly as Velors's `cells` did.
    if !frame.is_valid() {
        return Vec::new();
    }
    let mut positions: Vec<(i32, i32, i32)> =
        Vec::with_capacity(
            (frame.width() * frame.height()) as usize);
    for u in frame.u0..=frame.u1 {
        for y in frame.y0..=frame.y1 {
            positions.push(if frame.is_x_axis() {
                (u, y, frame.plane)
            } else {
                (frame.plane, y, u)
            });
        }
    }
    positions
}

/// One placement from [`build_portal`]: (pos, block name, runtime).
pub type PortalPlacement = ((i32, i32, i32), &'static str, i32);

/// Create a 4x5 obsidian portal with interior bottom-left at
/// (x, y, z) plus a safe obsidian platform; returns
/// (arrival feet pos, placements in Python's write order). The
/// platform air-clearing checks `name_at` for existing
/// obsidian/portal, like Python.
pub fn build_portal<F>(x: i32, y: i32, z: i32, axis: char,
                       name_at: F)
    -> ((f64, f64, f64), Vec<PortalPlacement>)
where
    F: Fn(i32, i32, i32) -> String,
{
    // Normalize like `portal_block_runtime`: only 'z' is a
    // z-axis portal, everything else lays out along x, so the
    // geometry and the portal_axis state always agree.
    let axis = normalized_portal_axis(axis);
    let runtime = portal_block_runtime(axis);
    let obsidian = dim_rt("minecraft:obsidian");
    // Geometry/write order owned by Velors
    // `level::portal_travel::bedrock_portal_placements`
    // (PortalForcer frame/interior + Bedrock platform);
    // this adapter only maps blocks to names/runtimes.
    use velors_world::level::portal_travel::BedrockPortalBlock;
    let (arrival, stamp) =
        velors_world::level::portal_travel::bedrock_portal_placements(
            velors_core::position::BlockPos::new(x, y, z),
            axis == 'x',
            |pos| {
                let existing = name_at(pos.x, pos.y, pos.z);
                existing == "minecraft:obsidian"
                    || existing == "minecraft:portal"
            },
        );
    let placements: Vec<PortalPlacement> = stamp
        .into_iter()
        .map(|placement| {
            let pos = (placement.pos.x, placement.pos.y, placement.pos.z);
            match placement.block {
                BedrockPortalBlock::Obsidian => {
                    (pos, "minecraft:obsidian", obsidian)
                }
                BedrockPortalBlock::Portal => {
                    (pos, "minecraft:portal", runtime)
                }
                BedrockPortalBlock::Air => {
                    (pos, "minecraft:air", air_hash())
                }
            }
        })
        .collect();
    ((arrival.x, arrival.y, arrival.z), placements)
}

/// Nearest existing portal block in `dim` within the vanilla search
/// radius of `target` (Bedrock: 128 in BOTH dimensions,
/// 072-wiki W104; Java 128/16 was leakage); returns arrival
/// feet pos or None. `candidates` is Python's CREATED_PORTALS[dim]
/// followed by edited-block positions in that dimension, in order.
/// Linking rules (Bedrock): the gate is the square
/// |dx| <= 128, |dz| <= 128 around the scaled target over the
/// destination's full build height, nearest by 3D distance
/// (Y counts), ties to the lowest Y. Nether portals never link
/// into the End (or an unknown dimension): None there even if
/// a live portal block sits at the target. Note the Bedrock
/// asymmetry this creates: 128 nether blocks of slack on the
/// way in is 1024 overworld blocks, but the return search is
/// only 128 overworld blocks, so a nether portal more than 16
/// blocks off the scaled spot links one-way and a fresh
/// overworld portal is created on the way back -- vanilla.
pub fn find_destination_portal<F>(
    dim: i32, target: (i32, i32, i32),
    candidates: &[(i32, i32, i32)], name_at: F,
) -> Option<(f64, f64, f64)>
where
    F: Fn(i32, i32, i32) -> String,
{
    // Direct Velors `portal_travel::closest_portal`
    // (PortalForcer.findClosestPortalPosition: square gate,
    // nearest by full 3D distance, ties to the lowest).
    // Bedrock adaptation: called with to_nether=false in BOTH
    // dimensions so the radius is 128 both ways -- Java's 16
    // into the nether is leakage (072-wiki W104). Sections
    // span the destination's Bedrock build range; no world
    // border, so bounds are effectively open. Candidates are
    // filtered to live portal blocks first (Velors's POI set
    // only ever holds portal blocks).
    // SERVER HOOK: travel_nether_portal passes the destination
    // dimension's edited portal-block positions as `candidates`
    // (player-built and server-created portals both land in
    // edits); generated ruined-portal blocks are not indexed
    // anywhere, so they still cannot link until the server
    // indexes them.
    if !matches!(dim, DIM_OVERWORLD | DIM_NETHER) {
        return None;
    }
    let (min_y, max_y) = dimension_y_range(dim);
    // Gate before probing: `candidates` is every edited
    // portal position in the dimension, so it grows with
    // the world, while `name_at` is a world lookup plus a
    // String allocation per call. Candidates outside the
    // square 128 gate or the destination build height can
    // never link (the linking-rules test pins both), so
    // reject them on integer compares alone and probe
    // only survivors. i64 diffs: a stale candidate at an
    // i32 extreme must not overflow the subtraction.
    let portals: Vec<velors_core::position::BlockPos> = candidates
        .iter()
        .filter(|&&(x, y, z)| {
            (i64::from(x) - i64::from(target.0)).abs() <= 128
                && (i64::from(z) - i64::from(target.2)).abs() <= 128
                && (min_y..=max_y).contains(&y)
                && name_at(x, y, z) == "minecraft:portal"
        })
        .map(|&(x, y, z)| {
            velors_core::position::BlockPos::new(x, y, z)
        })
        .collect();
    let border = velors_world::level::portal_travel::BorderBounds {
        min_x: -30_000_000.0, min_z: -30_000_000.0,
        max_x: 30_000_000.0, max_z: 30_000_000.0,
    };
    let best = velors_world::level::portal_travel::closest_portal(
        &portals,
        velors_core::position::BlockPos::new(
            target.0, target.1, target.2),
        false, &border, min_y >> 4, max_y >> 4,
    )?;
    let (x, mut y, z) = (best.x, best.y, best.z);
    // Arrive at the bottom of the portal column, but never
    // descend below the destination's build floor: a column
    // of portal blocks reaching min_y (or a lookup that
    // reports portal everywhere) must not walk y unbounded.
    while y > min_y && name_at(x, y - 1, z) == "minecraft:portal" {
        y -= 1;
    }
    Some((x as f64 + 0.5, y as f64, z as f64 + 0.5))
}

/// Y for a created portal interior bottom at (x, z).
/// Overworld/nether only: a nether portal is never created
/// in the End or an unknown dimension, so those ids fail
/// closed instead of silently reading the overworld surface
/// height (the old else-branch did exactly that, clamping an
/// overworld Y into the End range for DIM_END and reporting
/// the plain overworld Y for unknown ids, while
/// `find_destination_portal` / the frame searches already
/// refuse both). The one production caller
/// (`travel_nether_portal`) only ever passes the
/// overworld/nether destination `portal_target` returns.
pub fn safe_portal_y(dim: i32, x: i32, z: i32, seed: i64) -> i32 {
    if !matches!(dim, DIM_OVERWORLD | DIM_NETHER) {
        panic!("safe_portal_y: dim {dim} is not an \
                overworld/nether portal dimension");
    }
    let mut gen = Gen::new(seed);
    if dim == DIM_NETHER {
        let (floor, ceiling, _biome, _pillar) = nether_column(&gen, x, z);
        // Interior bottom just above the cavern floor (or the lava
        // surface), capped so the lintel (y+3) stays below the
        // cavern ceiling instead of poking into it when the
        // cavern is low; the cap never drops the portal into
        // the lava sea. (The old guard applied the cap only
        // when ceiling-4 >= y, where min() is a no-op, so the
        // cap never actually fired.)
        let y = (floor + 1).clamp(NETHER_LAVA_LEVEL + 2, 110);
        y.min((ceiling - 4).max(NETHER_LAVA_LEVEL + 2))
    } else {
        // Overworld (the gate above): interior bottom above
        // the surface, clamped so the whole 4x5 frame
        // `build_portal` stamps (sill at y-1,
        // lintel at y+3) stays inside the build range even on
        // a peak at the height limit.
        let (min_y, max_y) = dimension_y_range(dim);
        (gen.height_at(x, z) + 1).max(5).clamp(min_y + 1, max_y - 3)
    }
}

/// 8:1 coordinate scaling between overworld and nether (portal
/// destination target before search/creation), via the
/// DimensionFacts coordinate scales (Velors: ratio =
/// from.coordinate_scale / to.coordinate_scale). The End has
/// no nether-portal scaling: returns the input unchanged
/// (previously any non-nether dim, incl. the End, mapped into
/// the nether). Target Y is clamped into the destination's
/// logical height so creation/search never aim above the
/// nether roof or below the overworld floor.
pub fn portal_target(dim: i32, x: f64, y: f64, z: f64)
    -> (i32, (f64, f64, f64))
{
    let dest = match dim {
        DIM_NETHER => DIM_OVERWORLD,
        DIM_OVERWORLD => DIM_NETHER,
        _ => return (dim, (x, y, z)),
    };
    // BH-laneK: Velors's DimensionType.getTeleportationScale.
    let ratio = velors_world::dimension_type::DimensionFacts::teleportation_scale(
        velors_dimension_facts(dim),
        velors_dimension_facts(dest));
    let f = dimension_facts(dest);
    let y = y.clamp(f.min_y as f64,
                    (f.min_y + f.logical_height - 1) as f64);
    (dest, (x * ratio, y, z * ratio))
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use crate::config::WORLD_SEED;
    use std::collections::HashSet;

    fn fnv_bytes(data: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }

    #[test]
    fn dimension_origins_vanilla_spacing() {
        // Shared nether-complex set: exactly one of fortress/bastion
        // per region (bastion excluded from basalt deltas aside).
        for rx in -3..3 {
            for rz in -3..3 {
                let f = dimension_structure_origin("nether_fortress", rx, rz, WORLD_SEED);
                let b = dimension_structure_origin("bastion_remnant", rx, rz, WORLD_SEED);
                assert!(f.is_none() || b.is_none());
                if let Some((ox, oz)) = f.or(b) {
                    assert!((rx * 27 * 16..(rx + 1) * 27 * 16).contains(&ox));
                    assert!((rz * 27 * 16..(rz + 1) * 27 * 16).contains(&oz));
                }
            }
        }
        assert!(dimension_structure_origin("ruined_portal_nether", -3, -3, WORLD_SEED).is_some());
        assert_eq!(dimension_structure_origin("end_city", 0, 0, WORLD_SEED), None);
    }

    #[test]
    fn nether_columns_and_biome_variety() {
        let gen = Gen::new(WORLD_SEED);
        // Column sanity: cavern floor is the lava surface or a
        // walkable shelf at/below y100, ceiling underside above it.
        for (x, z) in [(0, 0), (100, 50), (-300, 200), (1000, -1000)] {
            let (floor, ceiling, biome, _) = nether_column(&gen, x, z);
            assert!((31..=100).contains(&floor), "{}", floor);
            assert!(ceiling > floor && ceiling <= 121,
                    "floor {} ceiling {}", floor, ceiling);
            assert!(NETHER_BIOMES.contains(&biome));
        }
        // All five biomes appear over a wide sample.
        let mut seen = HashSet::new();
        for x in (-2000..2000).step_by(37) {
            for z in (-2000..2000).step_by(41) {
                seen.insert(nether_biome_at(&gen, x, z));
            }
        }
        assert_eq!(seen.len(), 5);
        for b in NETHER_BIOMES {
            assert!(seen.contains(&b), "biome {} missing", b);
        }
        // Lava sea at y31 where the floor is below it.
        // Floor 27 at (-500, -445): lava sea fills up to y31.
        // Somewhere the floor dips under the lava sea.
        let mut lava_seen = false;
        for x in (-800..800).step_by(13) {
            for z in (-800..800).step_by(17) {
                if nether_terrain_name(&gen, x, 31, z, None) == "minecraft:lava" {
                    lava_seen = true;
                }
            }
        }
        assert!(lava_seen);
        assert_eq!(nether_terrain_name(&gen, 0, 0, 0, None),
                   "minecraft:bedrock");
        assert_eq!(nether_terrain_name(&gen, 0, 127, 0, None),
                   "minecraft:bedrock");
    }

    #[test]
    fn end_columns_thick_main_island() {
        let gen = Gen::new(WORLD_SEED);
        // BH26: main island from the Velors density graph
        // (radial term + end base noise + slideEnd), so the top
        // is a range around the podium Y, not the old lens's
        // exact 63. Thickness stays lens-like, not a thin shell.
        let (top, bottom) = end_column(&gen, 0, 0);
        assert!((56..=70).contains(&top), "centre top {}", top);
        assert!(top - bottom >= 32, "centre thickness {}", top - bottom);
        let (top, bottom) = end_column(&gen, 50, 0);
        assert!((44..=68).contains(&top), "top {}", top);
        assert!(top - bottom >= 16, "r50 thickness {}", top - bottom);
        assert_eq!(end_column(&gen, 100, 0), (-1, 0)); // void gap
        assert_eq!(end_column(&gen, 500, 0), (-1, 0));
        // Outer islands exist somewhere beyond the gap.
        let mut islands = 0;
        for x in (900..3000).step_by(53) {
            for z in (-1500..1500).step_by(61) {
                if end_column(&gen, x, z).0 >= 0 {
                    islands += 1;
                }
            }
        }
        assert!(islands > 20, "outer islands: {}", islands);
    }

    #[test]
    fn bh26_velors_density_live() {
        // The Velors graph is the production path: density is
        // seed-sensitive, solid at the nether floor/roof slide
        // limits, void in the End ring, and the chunk grid
        // agrees with the point API.
        let gen = Gen::new(WORLD_SEED);
        let other = Gen::new(WORLD_SEED + 1);
        let mut differs = false;
        for x in (-200..200).step_by(23) {
            for z in (-200..200).step_by(29) {
                if nether_density(&gen, x, 64, z)
                    != nether_density(&other, x, 64, z) {
                    differs = true;
                }
                assert!(nether_density(&gen, x, 0, z) > 0.0);
                assert!(nether_density(&gen, x, 127, z) > 0.0);
            }
        }
        assert!(differs, "nether density must depend on the seed");
        assert!(end_density(&gen, 0, 50, 0) > 0.0,
                "main island centre solid");
        assert!(end_density(&gen, 500, 50, 0) < 0.0,
                "void ring empty");
        assert!(end_density(&gen, 0, 120, 0) < 0.0,
                "above the main island is air");
        // Grid/point agreement on a generated chunk column.
        let chunk = generate_dimension_chunk(2, -3, DIM_NETHER,
                                             WORLD_SEED);
        for lx in 0..16 {
            for lz in 0..16 {
                let (x, z) = (32 + lx, -48 + lz);
                let col = nether_column(&gen, x, z);
                assert_eq!(chunk.biomes[(lx * 16 + lz) as usize],
                           col.2);
                assert_eq!(chunk.heights[(lx * 16 + lz) as usize],
                           col.0.max(NETHER_LAVA_LEVEL));
            }
        }
    }

    #[test]
    fn bh_biome_caller_swaps_nether_searcher_end_seed_entry() {
        let gen = Gen::new(WORLD_SEED);
        // Nether: searcher-backed answers stay inside the
        // five vanilla ids and are quart-stable (the cache
        // key), including negative columns.
        for (x, z) in [(0i32, 0i32), (100, 50), (-300, 200),
                       (1000, -1000), (-1, -1), (-5, 3)] {
            let b = nether_biome_at(&gen, x, z);
            assert!(NETHER_BIOMES.contains(&b), "id {b}");
            assert_eq!(b, nether_biome_at(
                &gen, x.div_euclid(4) * 4, z.div_euclid(4) * 4));
        }
        // End wire id: the literal Bedrock id is 9, distinct
        // from every nether id, and all five distinct Java
        // variants collapse to it (Bedrock 1.21.50 has no
        // outer-End ids; none may be invented on the wire).
        assert_eq!(BIOME_THE_END, 9);
        assert!(!NETHER_BIOMES.contains(&BIOME_THE_END));
        let java_names: HashSet<&str> =
            crate::biome_params::EndBiome::ALL
                .into_iter()
                .map(|biome| {
                    assert_eq!(biome.bedrock_id(), 9,
                               "{biome:?} wire id");
                    biome.java_name()
                })
                .collect();
        assert_eq!(java_names.len(), 5, "{java_names:?}");
        assert_eq!(java_names, HashSet::from([
            "minecraft:the_end", "minecraft:end_highlands",
            "minecraft:end_midlands",
            "minecraft:small_end_islands",
            "minecraft:end_barrens",
        ]));
        // The diagnostic object itself (not just the enum)
        // collapses every variant to the one wire id: five
        // distinct variants in, singleton {9} out, with the
        // centre/outer erosion bookkeeping each carries.
        let mut wire_ids = HashSet::new();
        for biome in crate::biome_params::EndBiome::ALL {
            let centre = biome
                == crate::biome_params::EndBiome::Center;
            let diagnostic =
                crate::live48::biome_source::EndBiomeDiagnostic {
                    biome,
                    quart: [0, 16, 0],
                    erosion: if centre { None } else { Some(0.0) },
                    erosion_position: if centre {
                        None
                    } else {
                        Some([0, 64, 0])
                    },
                    erosion_samples: if centre { 0 } else { 1 },
                };
            assert_eq!(diagnostic.bedrock_id(), BIOME_THE_END,
                       "{biome:?} diagnostic wire id");
            wire_ids.insert(biome.bedrock_id());
        }
        assert_eq!(wire_ids, HashSet::from([9]));
        // End diagnostic variant: centre circle is Center,
        // wire id 9, and erosion is never sampled there
        // (None / 0 samples, never a fabricated 0.0); far
        // outside, a real outer variant, still 9, with the
        // exact erosion sample Velors consumed preserved.
        let centre = end_biome_diagnostic(WORLD_SEED, 0, 0).unwrap();
        assert_eq!(centre.biome,
                   crate::biome_params::EndBiome::Center);
        assert_eq!(centre.bedrock_id(), BIOME_THE_END);
        assert_eq!(centre.quart, [0, 16, 0]);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_position, None);
        assert_eq!(centre.erosion_samples, 0);
        // Wrapper quart conversion floors negative columns
        // (arithmetic >> 2, not truncation toward zero) and
        // pins quart Y at 16; still centre, still id 9.
        let neg = end_biome_diagnostic(WORLD_SEED, -1, -5).unwrap();
        assert_eq!(neg.quart, [-1, 16, -2]);
        assert_eq!(neg.biome,
                   crate::biome_params::EndBiome::Center);
        assert_eq!(neg.bedrock_id(), 9);
        assert_eq!(neg.erosion_samples, 0);
        let far =
            end_biome_diagnostic(WORLD_SEED, 40_000, 0).unwrap();
        assert_ne!(far.biome, crate::biome_params::EndBiome::Center);
        assert_eq!(far.bedrock_id(), 9);
        assert!(far.erosion.is_some(), "far diagnostic {far:?}");
        assert!(far.erosion_position.is_some(),
                "far diagnostic {far:?}");
        assert_eq!(far.erosion_samples, 1);
        // No seed or quadrant escapes id 9, and the erosion
        // bookkeeping always matches the variant: centre
        // never samples, every outer variant samples once.
        for seed in [WORLD_SEED, WORLD_SEED + 1, 0, -1] {
            for (x, z) in [(0, 0), (-1, -1), (40_000, 0),
                           (-40_000, 12_345), (12_345, -40_000)] {
                let d = end_biome_diagnostic(seed, x, z).unwrap();
                assert_eq!(d.bedrock_id(), 9,
                           "seed {seed} at {x},{z}: {d:?}");
                assert_eq!(d.biome.bedrock_id(), 9,
                           "seed {seed} at {x},{z}: {d:?}");
                if d.biome
                    == crate::biome_params::EndBiome::Center
                {
                    assert_eq!(d.erosion, None, "{d:?}");
                    assert_eq!(d.erosion_position, None, "{d:?}");
                    assert_eq!(d.erosion_samples, 0, "{d:?}");
                } else {
                    assert!(d.erosion.is_some(), "{d:?}");
                    assert!(d.erosion.unwrap().is_finite(),
                            "non-finite erosion {d:?}");
                    assert!(d.erosion_position.is_some(), "{d:?}");
                    assert_eq!(d.erosion_samples, 1, "{d:?}");
                    // Quart Y is the wrapper's fixed island
                    // band for every sampled column.
                    assert_eq!(d.quart[1], 16, "{d:?}");
                }
            }
        }
        // Generated End chunks (centre + far outer) write
        // wire id 9 in every one of the 256 columns.
        for (cx, cz) in [(0, 0), (2500, 0), (-2500, 40)] {
            let chunk = generate_dimension_chunk(
                cx, cz, DIM_END, WORLD_SEED);
            assert_eq!((chunk.cx, chunk.cz), (cx, cz));
            assert_eq!(chunk.biomes.len(), 256);
            assert_eq!(chunk.biomes.iter()
                           .filter(|&&b| b == 9).count(), 256,
                       "chunk {cx},{cz} biome not all 9: {:?}",
                       chunk.biomes);
            // Uniform biome storage on the wire: header
            // 0x01 + zigzag varint of 9 (0x12), nothing else.
            let mut storage = Vec::new();
            biome_storage_into(&mut storage, &chunk.biomes);
            assert_eq!(storage, vec![0x01, 0x12],
                       "chunk {cx},{cz} biome storage");
        }
        // The encoded End payload ends with that uniform
        // storage repeated for all 16 biome subchunks, then
        // the border-blocks byte: no other biome id can be
        // hiding in the bytes the client actually receives.
        let mut want_tail = Vec::new();
        for _ in 0..16 {
            want_tail.extend_from_slice(&[0x01, 0x12]);
        }
        want_tail.push(0x00);
        for (cx, cz) in [(0, 0), (2500, 0)] {
            let (_, payload) = dimension_chunk_payload(
                cx, cz, DIM_END, WORLD_SEED, None, None);
            assert!(payload.len() > want_tail.len());
            assert_eq!(
                &payload[payload.len() - want_tail.len()..],
                want_tail.as_slice(),
                "chunk {cx},{cz} payload biome tail");
        }
    }

    #[test]
    fn bh_nether_biome_sole_owner_offset_mechanism() {
        // G1 sole-owner pin: `nether_biome_at` delegates to
        // live48's nether searcher and nothing else -- no
        // local point table, offset, or bias in this file.
        // Every expected value below is read back from the
        // data owner (`biome_params::nether_points()`); no
        // offset value is restated (let alone invented) here,
        // so a preset change in the owner moves this test's
        // premises with it instead of silently diverging.
        use crate::biome_params::{
            nether_points, AXIS_HUMIDITY, AXIS_TEMPERATURE,
        };
        let points = nether_points();
        assert_eq!(points.len(), NETHER_BIOMES.len());
        let point = |biome: i32| {
            points.iter().find(|p| p.biome == biome)
                .unwrap_or_else(|| panic!("no nether point {biome}"))
        };
        // Exactly warped/basalt carry a nonzero preset
        // offset; every other nether point's offset is 0.
        for p in points {
            assert!(NETHER_BIOMES.contains(&p.biome),
                    "non-nether point {}", p.biome);
            if matches!(p.biome, BIOME_WARPED_FOREST
                        | BIOME_BASALT_DELTAS) {
                assert!(p.offset > 0.0,
                        "biome {} offset {}", p.biome, p.offset);
            } else {
                assert_eq!(p.offset, 0.0,
                           "biome {} offset", p.biome);
            }
        }
        let wastes = point(BIOME_HELL);
        let warped = point(BIOME_WARPED_FOREST);
        let basalt = point(BIOME_BASALT_DELTAS);
        let centre = |p: &crate::biome_params::ParameterPoint| {
            // Premise of the crossover derivation: temp/
            // humidity spans are points, not intervals.
            assert_eq!(p.spans[AXIS_TEMPERATURE].min,
                       p.spans[AXIS_TEMPERATURE].max);
            assert_eq!(p.spans[AXIS_HUMIDITY].min,
                       p.spans[AXIS_HUMIDITY].max);
            (p.spans[AXIS_TEMPERATURE].min as f64,
             p.spans[AXIS_HUMIDITY].min as f64)
        };
        let (wt, wh) = centre(wastes);
        let (ft, fh) = centre(warped);
        let (bt, bh) = centre(basalt);
        // Axis alignment the one-axis crossovers rely on,
        // read from the owner rather than assumed: warped
        // shares wastes' temperature, basalt its humidity.
        assert_eq!(ft, wt);
        assert_eq!(bh, wh);
        // Each offset biome still wins at its own centre,
        // where its fitness is the squared offset alone.
        assert_eq!(nether_biome_at_climate(ft, fh),
                   BIOME_WARPED_FOREST);
        assert_eq!(nether_biome_at_climate(bt, bh),
                   BIOME_BASALT_DELTAS);
        assert_eq!(nether_biome_at_climate(wt, wh), BIOME_HELL);
        // Offset-decisive midpoints: pure temp/humidity
        // distance ties wastes with warped (resp. basalt),
        // so only the squared preset offset can decide --
        // and it decides for offset-free wastes. A search
        // that dropped the offsets (the deleted Euclidean
        // loop) ties here instead.
        assert_eq!(nether_biome_at_climate(wt, (wh + fh) / 2.0),
                   BIOME_HELL, "warped midpoint");
        assert_eq!(nether_biome_at_climate((wt + bt) / 2.0, wh),
                   BIOME_HELL, "basalt midpoint");
        // Crossovers derived from the owner's centres and
        // offsets: along humidity at wastes' temperature,
        // wastes/warped fitness tie where
        // (h-wh)^2 = (h-fh)^2 + offset^2; along temperature
        // at wastes' humidity, likewise for basalt. The
        // offset pushes each crossover past the midpoint
        // toward the offset biome (territory it loses), and
        // the production helper flips exactly there.
        let fo = warped.offset as f64;
        let cross_h = (fh * fh - wh * wh + fo * fo)
            / (2.0 * (fh - wh));
        assert!(cross_h > (wh + fh) / 2.0 && cross_h < fh,
                "warped crossover {cross_h}");
        assert_eq!(nether_biome_at_climate(wt, cross_h - 0.01),
                   BIOME_HELL, "below warped crossover");
        assert_eq!(nether_biome_at_climate(wt, cross_h + 0.01),
                   BIOME_WARPED_FOREST, "above warped crossover");
        let bo = basalt.offset as f64;
        let cross_t = (bt * bt - wt * wt + bo * bo)
            / (2.0 * (bt - wt));
        assert!(cross_t < (wt + bt) / 2.0 && cross_t > bt,
                "basalt crossover {cross_t}");
        assert_eq!(nether_biome_at_climate(cross_t + 0.01, wh),
                   BIOME_HELL, "above basalt crossover");
        assert_eq!(nether_biome_at_climate(cross_t - 0.01, wh),
                   BIOME_BASALT_DELTAS, "below basalt crossover");
        // No local bias: the helper is exactly a fresh
        // live48 nether searcher over the same target, on a
        // grid spanning all five territories.
        for ti in -10..=10 {
            for hi in -10..=10 {
                let (t, h) = (ti as f64 / 10.0, hi as f64 / 10.0);
                let direct =
                    crate::live48::biome::BedrockBiomeSource::nether()
                        .searcher()
                        .find_climate([t, h, 0.0, 0.0, 0.0, 0.0])
                        .expect("grid climate within fitness bound");
                assert_eq!(nether_biome_at_climate(t, h), direct,
                           "t={t} h={h}");
            }
        }
        // End to end: the column entry point is the helper
        // over the quart-origin temperature/vegetation
        // sample -- no second search hides in the caller.
        use velors_core::density::DensitySampler as _;
        let gen = Gen::new(WORLD_SEED);
        let engine = velors_dim_density(gen.seed);
        for (x, z) in [(0i32, 0i32), (100, 50), (-300, 200),
                       (1000, -1000), (-1, -1), (-5, 3)] {
            let pos = [x.div_euclid(4) * 4, 0,
                       z.div_euclid(4) * 4];
            let mut ctx =
                velors_core::density::SamplerContext::default();
            let temp = engine.temperature
                .sample_value(&mut ctx, pos)
                .expect("nether temperature samples") as f64;
            let humid = engine.vegetation
                .sample_value(&mut ctx, pos)
                .expect("nether vegetation samples") as f64;
            assert_eq!(nether_biome_at(&gen, x, z),
                       nether_biome_at_climate(temp, humid),
                       "column {x},{z}");
        }
    }

    #[test]
    fn dimension_chunks_deterministic() {
        let (n, payload) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!(n, 8);
        assert!(payload.len() > 1000);
        let (n2, payload2) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!((n, fnv_bytes(&payload)), (n2, fnv_bytes(&payload2)));
        let (n, payload) = dimension_chunk_payload(
            0, 0, DIM_END, WORLD_SEED, None, None);
        assert!(n >= 5 && payload.len() > 500);
        // Determinism + seed sensitivity.
        let a = generate_dimension_chunk(3, -2, DIM_NETHER, WORLD_SEED);
        let b = generate_dimension_chunk(3, -2, DIM_NETHER, WORLD_SEED);
        assert_eq!(a.blocks, b.blocks);
        assert_eq!(a.biomes, b.biomes);
        let c = generate_dimension_chunk(3, -2, DIM_NETHER,
                                         WORLD_SEED + 1);
        assert_ne!(a.blocks, c.blocks);
        let e1 = generate_dimension_chunk(0, 0, DIM_END, WORLD_SEED);
        let e2 = generate_dimension_chunk(0, 0, DIM_END, WORLD_SEED);
        assert_eq!(e1.blocks, e2.blocks);
        // Main island: exit podium in chunk (0,0) area; spawn
        // platform chunk has obsidian at y49. Fresh End podium
        // is INACTIVE: centre (0,64,0) is the bedrock column
        // and the disc is air until the dragon dies.
        let (name, _) = dimension_generated_block(0, 64, 0, DIM_END,
                                                  WORLD_SEED);
        assert_eq!(name, "minecraft:bedrock");
        let (name, _) = dimension_generated_block(2, 64, 0, DIM_END,
                                                  WORLD_SEED);
        assert_eq!(name, "minecraft:air");
        let (name, _) = dimension_generated_block(100, 49, 0, DIM_END,
                                                  WORLD_SEED);
        assert_eq!(name, "minecraft:obsidian");
        // Packet framing.
        let packet = dimension_level_chunk_packet(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_eq!(packet[0], PK_LEVEL_CHUNK as u8);
        assert!(packet.len() > 1000);
    }

    #[test]
    fn dimension_chunk_fill_matches_point_api_and_overlay() {
        // Regression for the chunk-fill speed change: the
        // fill now resolves terrain runtime ids from a
        // per-chunk table and stamps the overlay over the
        // finished terrain instead of hash-probing the
        // overlay + `dim_rt` DashMap for every cell. The
        // produced chunk must still be exactly the old
        // per-cell decision: an in-range overlay cell wins
        // verbatim, every other cell is
        // `dim_rt(terrain_name)` from the point API.
        for (dim, cx, cz) in [(DIM_NETHER, 3, -2),
                              (DIM_END, 0, 0)] {
            let chunk =
                generate_dimension_chunk(cx, cz, dim, WORLD_SEED);
            let overlay =
                dim_chunk_overlay(dim, cx, cz, WORLD_SEED);
            assert!(!overlay.is_empty(),
                    "premise: dim {dim} chunk {cx},{cz} \
                     has overlay stamps");
            let y_max = if dim == DIM_NETHER { 127 } else { 255 };
            let mut stamped = 0usize;
            for (&(x, y, z), &rt) in overlay.iter() {
                let (lx, lz) = (x - cx * 16, z - cz * 16);
                if (0..16).contains(&lx)
                    && (0..16).contains(&lz)
                    && (0..=y_max).contains(&y)
                {
                    assert_eq!(chunk.block_at(lx, y, lz), rt,
                               "overlay cell {x},{y},{z} \
                                dim {dim} must win over terrain");
                    stamped += 1;
                }
            }
            assert!(stamped > 0,
                    "premise: dim {dim} overlay stamps land \
                     inside the chunk");
            let gen = Gen::new(WORLD_SEED);
            let mut checked_names: HashSet<&'static str> =
                HashSet::new();
            for lx in 0..16 {
                for lz in 0..16 {
                    let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                    for y in 0..=127 {
                        if overlay.contains_key(&(x, y, z)) {
                            continue;
                        }
                        let name = if dim == DIM_NETHER {
                            nether_terrain_name(
                                &gen, x, y, z, None)
                        } else {
                            end_terrain_name(
                                &gen, x, y, z, None)
                        };
                        assert_eq!(
                            chunk.block_at(lx, y, lz),
                            dim_rt(name),
                            "terrain cell {x},{y},{z} dim {dim} \
                             must be dim_rt({name})");
                        checked_names.insert(name);
                    }
                }
            }
            assert!(checked_names.len() >= 3,
                    "premise: dim {dim} fill exercised \
                     several table entries, got {checked_names:?}");
        }
    }

    #[test]
    fn bh_end_top_y_covers_terrain_and_payload_clamps() {
        // Regression (End entry/respawn black screen): End
        // `top_y` used to be max(63, overlay top) only, so
        // terrain columns above y63 with no overlay stamp
        // were sliced out of the LevelChunk payload. Every
        // generated End chunk's top_y must cover its own
        // terrain heights and stay inside the End ceiling,
        // and the payload section count must match it.
        let mut saw_above_63 = false;
        for (cx, cz) in [(0, 0), (3, 0), (-3, 2), (6, 0),
                         (0, -6), (100, 0)] {
            let chunk = generate_dimension_chunk(
                cx, cz, DIM_END, WORLD_SEED);
            let terrain_top =
                chunk.heights.iter().copied().max().unwrap();
            saw_above_63 |= terrain_top > 63;
            assert!(chunk.top_y >= terrain_top,
                    "chunk {cx},{cz} top_y {} < terrain {}",
                    chunk.top_y, terrain_top);
            assert!((63..=255).contains(&chunk.top_y),
                    "chunk {cx},{cz} top_y {}", chunk.top_y);
            let (n, _) = dimension_chunk_payload(
                cx, cz, DIM_END, WORLD_SEED, None, None);
            assert_eq!(n, (chunk.top_y.div_euclid(16) + 1)
                           as usize,
                       "chunk {cx},{cz} sections");
            assert!(n <= 16, "chunk {cx},{cz} sections {n}");
        }
        assert!(saw_above_63,
                "premise: some sampled End terrain tops y63");
        // An edit above the build ceiling must not inflate
        // the section count past the dimension's sections
        // (malformed LevelChunk), while an in-range high
        // edit still extends the payload to cover it.
        let obsidian = dim_rt("minecraft:obsidian");
        let above: HashMap<(i32, i32, i32), i32> =
            HashMap::from([((1, 300, 1), obsidian)]);
        let (n, _) = dimension_chunk_payload(
            0, 0, DIM_END, WORLD_SEED, Some(&above), None);
        assert_eq!(n, 16, "End sections above ceiling");
        let (n, _) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, Some(&above), None);
        assert_eq!(n, 8, "Nether sections above ceiling");
        let high: HashMap<(i32, i32, i32), i32> =
            HashMap::from([((1, 200, 1), obsidian)]);
        let (n, _) = dimension_chunk_payload(
            0, 0, DIM_END, WORLD_SEED, Some(&high), None);
        assert_eq!(n, 13, "End sections to y200 edit");
    }

    #[test]
    fn dimension_structure_counts() {
        // CPython builders with rng = Random(_seed_mix(name, ox, oz))
        // using the names below (fortress/bastion/end_main as called
        // directly in the ground-truth script).
        let gen = Gen::new(WORLD_SEED);
        let cases: [(&str, i32, i32, usize); 4] = [
            ("fortress", 0, 0, 3000),
            ("bastion", 0, 0, 5000),
            // Pillars now foot at the island underside (BDS
            // obsidian/chunk), so the overlay is smaller than the
            // old run-to-y0 pillars.
            ("end_main", 0, 0, 35000),
            ("end_city", 1032, 1160, 1000),
        ];
        for (name, ox, oz, want) in cases {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed_mix(
                WORLD_SEED,
                &[SeedPart::Str(name), SeedPart::Int(ox as i64),
                  SeedPart::Int(oz as i64)],
            ));
            let bounds = (ox - 80, oz - 80, ox + 80, oz + 80);
            match name {
                "fortress" => build_fortress(&mut overlay, bounds, ox, oz,
                                             &mut rng, &gen),
                "bastion" => build_bastion(&mut overlay, bounds, ox, oz,
                                           &mut rng, &gen),
                "end_main" => build_end_main_island(
                    &mut overlay, bounds, ox, oz, &mut rng, &gen),
                _ => build_end_city(&mut overlay, bounds, ox, oz,
                                    &mut rng, &gen),
            }
            assert!(overlay.len() > want, "{} {}", name, overlay.len());
        }
    }

    #[test]
    fn bh_fortress_bridge_fences_survive_air_carve() {
        // Regression pin: both bridges stamped their fence
        // at base+1 and then ran the dy 1..4 air carve over
        // it, erasing every bridge fence. The carve now
        // runs first; fences on both bridges (away from the
        // crossing opening and the end rooms) survive, with
        // carved air above and beside them.
        let gen = Gen::new(WORLD_SEED);
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(seed_mix(
            WORLD_SEED,
            &[SeedPart::Str("fortress"), SeedPart::Int(0),
              SeedPart::Int(0)],
        ));
        build_fortress(&mut overlay, (-80, -80, 80, 80), 0, 0,
                       &mut rng, &gen);
        let base = (nether_column(&gen, 0, 0).0 + 14).clamp(42, 78);
        let fence = dim_rt("minecraft:nether_brick_fence");
        let air = dim_rt("minecraft:air");
        // X bridge fence lines (z = +-2) and Z bridge fence
        // lines (x = +-2), clear of crossing/rooms/tower.
        for pos in [(10, base + 1, 2), (10, base + 1, -2),
                    (-10, base + 1, 2), (-10, base + 1, -2),
                    (2, base + 1, 10), (-2, base + 1, 10),
                    (2, base + 1, -10), (-2, base + 1, -10)] {
            assert_eq!(overlay.get(&pos), Some(&fence),
                       "fence missing at {pos:?}");
        }
        // Carve still happens: air above a fence and over
        // the bridge centre line.
        for pos in [(10, base + 2, 2), (10, base + 3, 2),
                    (10, base + 1, 0), (0, base + 1, 10)] {
            assert_eq!(overlay.get(&pos), Some(&air),
                       "carve missing at {pos:?}");
        }
        let fences = overlay.values().filter(|&&v| v == fence).count();
        assert!(fences > 100, "only {fences} fortress fences");
    }

    #[test]
    fn portal_frame_detection_fill_and_destination() {
        // Build a 4x5 frame (interior x 10..11, y 64..66, z 20)
        // in a fake world and detect it from an interior cell.
        let mut world: HashMap<(i32, i32, i32), String> = HashMap::new();
        for x in 9..=12 {
            world.insert((x, 63, 20), "minecraft:obsidian".into());
            world.insert((x, 67, 20), "minecraft:obsidian".into());
        }
        for y in 64..=66 {
            world.insert((9, y, 20), "minecraft:obsidian".into());
            world.insert((12, y, 20), "minecraft:obsidian".into());
        }
        fn lookup<'a>(world: &'a HashMap<(i32, i32, i32), String>)
            -> impl Fn(i32, i32, i32) -> String + 'a
        {
            move |x, y, z| world.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        }
        let name_at = lookup(&world);
        let frame = find_portal_frame(DIM_OVERWORLD, (10, 64, 20),
                                      &name_at)
            .expect("frame should be detected");
        assert_eq!(frame, PortalFrame { axis: 'x', plane: 20, u0: 10,
                                        u1: 11, y0: 64, y1: 66 });
        assert_eq!(fill_portal_frame(&frame).len(), 6);
        // No frame in the end, and none from a random air cell.
        assert!(find_portal_frame(DIM_END, (10, 64, 20), &name_at)
                .is_none());
        assert!(find_portal_frame(DIM_OVERWORLD, (0, 64, 0), &name_at)
                .is_none());
        // Broken frame (missing sill block) is rejected.
        drop(name_at);
        world.remove(&(11, 63, 20));
        assert!(find_portal_frame(DIM_OVERWORLD, (10, 64, 20),
                                  lookup(&world)).is_none());
        // Corners optional: remove corner obsidian, still valid.
        world.insert((11, 63, 20), "minecraft:obsidian".into());
        for corner in [(9, 63, 20), (12, 63, 20), (9, 67, 20),
                       (12, 67, 20)] {
            world.remove(&corner);
        }
        assert!(find_portal_frame(DIM_OVERWORLD, (11, 66, 20),
                                  lookup(&world)).is_some());
        // build_portal placements + arrival.
        let (arrival, placements) = build_portal(
            10, 64, 20, 'x', |_, _, _| "minecraft:air".to_string());
        assert_eq!(arrival, (11.0, 64.0, 20.5));
        let portal_cells = placements.iter()
            .filter(|p| p.1 == "minecraft:portal").count();
        assert_eq!(portal_cells, 6);
        // Destination search finds the lowest portal block.
        let mut world2: HashMap<(i32, i32, i32), String> = HashMap::new();
        for y in 64..=66 {
            world2.insert((10, y, 20), "minecraft:portal".into());
        }
        let name2 = |x: i32, y: i32, z: i32| {
            world2.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        };
        assert_eq!(find_destination_portal(
                       DIM_NETHER, (12, 64, 22), &[(10, 66, 20)], &name2),
                   Some((10.5, 64.0, 20.5)));
        assert_eq!(find_destination_portal(
                       DIM_NETHER, (500, 64, 500), &[(10, 66, 20)],
                       &name2),
                   None);
        // Scaling + safe Y sanity.
        assert_eq!(portal_target(DIM_OVERWORLD, 80.0, 64.0, -16.0),
                   (DIM_NETHER, (10.0, 64.0, -2.0)));
        let y = safe_portal_y(DIM_NETHER, 0, 0, WORLD_SEED);
        assert!((33..=110).contains(&y));
    }
    #[test]
    fn velors_decoration_shapes() {
        let gen = Gen::new(WORLD_SEED);
        // Huge fungus (Velors algorithm): find a crimson
        // nylium floor with a clear stamp volume, stamp with
        // a fixed rng, and check stem + wart hat exist,
        // nothing is stamped inside solid terrain, and the
        // stamp is deterministic. The clear volume is
        // load-bearing: full4's first-found spot (headroom
        // >= 20 at the origin column only) stamped stem >= 4
        // but hat 0 -- Velors's hat only writes replaceable
        // cells, so a wall/overhang in the hat ring (or a
        // doubled height reaching the ceiling mass)
        // legitimately truncates the whole hat in vanilla
        // too. Proof-grade precondition (supervisor C2
        // verify): 9x9 footprint (dx, dz in -4..=4) clear
        // for dy 0..=26 above the floor, plus floor <= 99.
        // Height is 4..=13, doubled to at most 26, so stem
        // (dy < height) and hat (dy <= height) stay inside
        // dy 0..=26; hat radius is 2, rises to 3 on lower
        // layers when hat_height > 8, and huge adds 1, so
        // radius <= 4 and the 9x9 covers every hat cell.
        // floor <= 99 keeps origin (= floor + 1) + max
        // height 26 + 1 <= 127 < 384, so Velors's unplanted
        // generation-depth check cannot reject the stamp.
        // The live depth is 384, not the caller's 0..=127
        // bounds: VelorsVegWorld::generation() ignores
        // those and returns bedrock_carver_context()
        // (HEIGHT = 384; src/features.rs, src/live48/cave.rs),
        // so floor <= 99 is sufficient and conservative, not
        // tight (air above the y127 roof would otherwise
        // satisfy the clear check vacuously; the highest
        // stamp cell, origin + 26 <= 126, also stays inside
        // the caller's max_y 127). Together these
        // guarantee no stem/hat/decor cell is skipped for
        // non-replaceable terrain and none is stamped into
        // solid (vines write air-only, see below), and stem
        // >= 4 is exact (centre column, height >= 4; hat
        // and vines cannot overwrite stem). Hat >= 4 is NOT
        // a logical guarantee: hat_block/hat_drop are
        // probabilistic rolls, so it remains a seed-42-
        // pinned outcome that only the cargo run validates;
        // spot existence in the scan range is likewise
        // cargo-decided. Shape asserts below are unchanged.
        let mut spot = None;
        'scan: for cx in (-80..80).step_by(3) {
            for cz in (-80..80).step_by(3) {
                let cols = nether_columns(&gen, cx, cz);
                for lx in 0..16 {
                    for lz in 0..16 {
                        let (floor, ceiling, biome, pillar) =
                            cols[(lx * 16 + lz) as usize];
                        let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                        if biome == BIOME_CRIMSON_FOREST && !pillar
                            && floor > NETHER_LAVA_LEVEL
                            && floor <= 99
                            && ceiling - floor >= 20
                            && nether_terrain_name(
                                &gen, x, floor, z, None)
                                == "minecraft:crimson_nylium"
                            && (0..=26).all(|dy| {
                                (-4..=4).all(|dx| {
                                    (-4..=4).all(|dz| {
                                        nether_terrain_name(
                                            &gen, x + dx,
                                            floor + 1 + dy,
                                            z + dz, None)
                                            == "minecraft:air"
                                    })
                                })
                            })
                        {
                            spot = Some((x, floor + 1, z));
                            break 'scan;
                        }
                    }
                }
            }
        }
        let (x, y, z) = spot.expect(
            "crimson nylium floor <= 99 with clear 9x9x27 \
             volume exists");
        let bounds = (x - 16, z - 16, x + 16, z + 16);
        let stamp = |seed: u64| {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed);
            nether_fungus_tree(&mut overlay, bounds, &gen, x, y, z,
                               "crimson", &mut rng);
            let mut cells: Vec<_> = overlay.into_iter().collect();
            cells.sort();
            cells
        };
        let cells = stamp(42);
        assert_eq!(cells, stamp(42), "fungus stamp deterministic");
        let count = |name: &str| cells.iter()
            .filter(|&&(_, rt)| rt == dim_rt(name)).count();
        assert!(count("minecraft:crimson_stem") >= 4,
                "stem cells {}", count("minecraft:crimson_stem"));
        assert!(count("minecraft:nether_wart_block") >= 4,
                "hat cells {}",
                count("minecraft:nether_wart_block"));
        for &((px, py, pz), rt) in &cells {
            assert_eq!(nether_terrain_name(&gen, px, py, pz, None),
                       "minecraft:air",
                       "fungus stamped into solid at \
                        ({px}, {py}, {pz})");
            // Stem/hat/decor sit at dy 0..=height (<= 26);
            // Velors's weeping vines legitimately hang
            // below their hat cell (goal 1..=5, 1/7 doubled
            // to <= 10, first cell hat-1), so a vine may
            // cross below origin y -- down to y-11 at most.
            // That is the true invariant; every non-vine
            // cell still pins py >= y.
            // Name, not default rt: the hat-vine tip
            // carries its drawn `weeping_vines_age`.
            let cell_name = registry().by_hash.get(&rt)
                .map(|(name, _)| name.as_str());
            assert!(py < y + 27 && py >= y - 11
                    && (py >= y
                        || cell_name
                            == Some("minecraft:weeping_vines")),
                    "fungus height bound at y {py}");
            // Stem `axis=y` preserved as `pillar_axis=y`
            // (property-preserving fungus stamp).
            if cell_name == Some("minecraft:crimson_stem") {
                assert_eq!(rt, registry().runtime_id(
                    "minecraft:crimson_stem",
                    &[("pillar_axis".to_string(),
                       StateValue::Str("y".to_string()))]),
                    "stem pillar_axis at ({px}, {py}, {pz})");
                // Axis really encodes: y-id != x-id, so
                // the assert above pins axis=y, not an
                // unencoded/default collapse to any axis.
                assert_ne!(rt, registry().runtime_id(
                    "minecraft:crimson_stem",
                    &[("pillar_axis".to_string(),
                       StateValue::Str("x".to_string()))]),
                    "stem pillar_axis=x at ({px}, {py}, {pz})");
            }
            // Hat/decor exact state on every cell (not
            // just the >=4 wart count): wart and
            // shroomlight carry no Bedrock states, so
            // the property-preserving stamp must land
            // exactly on their default runtime ids.
            if matches!(cell_name,
                        Some("minecraft:nether_wart_block"
                             | "minecraft:shroomlight")) {
                assert_eq!(rt, dim_rt(cell_name.unwrap()),
                           "fungus hat/decor exact state \
                            at ({px}, {py}, {pz})");
            }
        }
        // Hat-vine age preserved on ALL stamped cells:
        // Velors writes body cells as the plant form
        // (no age property -> Bedrock age 0) and the
        // tip as `weeping_vines` age 23..=25. Every
        // vine cell in a seed sweep must carry exactly
        // one of those runtime ids -- an age drop in
        // `column_cell_states`/`dim_put_states` (or a
        // missing registry state, which lenient
        // `runtime_id` folds to the default) would
        // reclassify tips as age-0 bodies and zero the
        // tip count, and any other age fails outright.
        let vine_rt = |age: i64| registry().runtime_id(
            "minecraft:weeping_vines",
            &[("weeping_vines_age".to_string(),
               StateValue::Int(age))]);
        for age in [23, 24, 25] {
            assert_ne!(vine_rt(age), vine_rt(0),
                       "weeping_vines_age {age} must not \
                        collapse to the default state");
        }
        let (mut vine_bodies, mut vine_tips, mut shroomlights) =
            (0usize, 0usize, 0usize);
        for seed in (0..32u64).chain([42]) {
            for &((px, py, pz), rt) in &stamp(seed) {
                let name = registry().by_hash.get(&rt)
                    .map(|(name, _)| name.as_str());
                if name == Some("minecraft:shroomlight") {
                    // decor_state really stamps (not
                    // dropped/mangled by the name+states
                    // path), at its exact default id.
                    shroomlights += 1;
                    assert_eq!(rt,
                               dim_rt("minecraft:shroomlight"),
                               "shroomlight exact state at \
                                ({px}, {py}, {pz}) seed {seed}");
                    continue;
                }
                if name != Some("minecraft:weeping_vines") {
                    continue;
                }
                if rt == vine_rt(0) {
                    vine_bodies += 1;
                } else if [23, 24, 25].iter()
                    .any(|&age| rt == vine_rt(age))
                {
                    vine_tips += 1;
                } else {
                    panic!("fungus hat vine age dropped or \
                            invalid: rt {rt} at \
                            ({px}, {py}, {pz}) seed {seed}");
                }
            }
        }
        assert!(vine_tips > 0,
                "fungus sweep produced no hat-vine tip; \
                 vine-age pin would be vacuous");
        assert!(vine_bodies > 0,
                "fungus sweep produced no hat-vine body; \
                 plant-form age-0 pin would be vacuous");
        assert!(shroomlights > 0,
                "fungus sweep produced no shroomlight; \
                 decor_state pin would be vacuous");
        // Chorus (Velors recursive grow): stamp on a high
        // outer-island top; plant + at least one flower, all
        // cells in air, within 8 blocks of the root. The
        // root's 4 velorstal neighbours must not rise above
        // it (top' <= top): Velors's grow checks
        // neighbours_empty at EVERY root step 1..=height
        // and returns early with no flower if any is
        // non-empty (island-edge slope), a normal vanilla
        // outcome for one attempt -- vanilla makes 16
        // attempts per highlands chunk. Every root `above`
        // sits at y >= top + 2 over neighbour columns with
        // top' <= top, hence in air, so the root column
        // always completes: plants >= 1 and radius < 8 are
        // exact. Honest limit (supervisor C2 verify): this
        // does NOT guarantee flowers >= 1. A successful
        // branch sets branched = true and suppresses the
        // root flower, and the branch's recursive grow can
        // still early-return flowerless if neighbours at
        // its column -- up to 7 cells from the root, where
        // this precondition says nothing about tops or
        // overhangs -- are non-empty; the stamped-into-
        // solid assert on branch columns is likewise not
        // precondition-guaranteed (connect does not check
        // `above` itself is empty). A proof-grade version
        // would need every column within branch reach
        // (|dx|, |dz| < 8) at top' <= top, which may have
        // no spot in scan range, so flowers >= 1 and the
        // air assert stay seed-7-pinned outcomes that only
        // the cargo run validates; root existence is also
        // cargo-decided. (This segment never executed in
        // full4: the fungus hat assert panicked first.)
        // Shape asserts below are unchanged.
        let mut root = None;
        'outer: for cx in (64..220).step_by(2) {
            for cz in (-80..80).step_by(2) {
                let cols = end_columns(&gen, cx, cz);
                for lx in 0..16 {
                    for lz in 0..16 {
                        let top = cols[(lx * 16 + lz) as usize].0;
                        let (x, z) =
                            (cx * 16 + lx, cz * 16 + lz);
                        if top >= 62
                            && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .iter()
                                .all(|&(dx, dz)| {
                                    end_column(
                                        &gen, x + dx, z + dz)
                                        .0
                                        <= top
                                })
                        {
                            root = Some((x, top + 1, z));
                            break 'outer;
                        }
                    }
                }
            }
        }
        let (x, y, z) = root.expect("high outer island exists");
        let bounds = (x - 16, z - 16, x + 16, z + 16);
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(7);
        chorus_tree(&mut overlay, bounds, &gen, x, y, z, &mut rng);
        let flowers = overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:chorus_flower"))
            .count();
        let plants = overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:chorus_plant"))
            .count();
        assert!(plants >= 1 && flowers >= 1,
                "chorus plants {plants} flowers {flowers}");
        for &(px, py, pz) in overlay.keys() {
            assert!((px - x).abs() < 8 && (pz - z).abs() < 8,
                    "chorus branch radius at ({px}, {pz})");
            assert!(i64::from(px) * i64::from(px)
                        + i64::from(pz) * i64::from(pz)
                        >= 990 * 990,
                    "chorus stamp inside radius floor \
                     at ({px}, {pz})");
            assert_eq!(end_terrain_name(&gen, px, py, pz, None),
                       "minecraft:air",
                       "chorus stamped into solid at \
                        ({px}, {py}, {pz})");
        }
    }

    #[test]
    fn vanilla_dimension_features() {
        let gen = Gen::new(WORLD_SEED);
        // Fresh End: no gateways before the first dragon kill.
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        build_end_main_island(&mut overlay, (0,0,0,0), 0, 0, &mut rng, &gen);
        let gateways = overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:end_gateway")).count();
        assert_eq!(gateways, 0);
        // void ring: no terrain between main island and r=1000.
        // (500, 300) measured solid to y59 with only the graph
        // range_choice gate; the grid enforcement in
        // dim_density_grid must hold it (and the whole ring)
        // void regardless of the sampler volume path.
        assert_eq!(end_column(&gen, 500, 300).0, -1);
        assert_eq!(end_column(&gen, -999, 0).0, -1);
        for (x, z) in [(200, 0), (0, -700), (700, 500),
                       (-300, -300), (895, 0), (81, 0),
                       (999, 0), (0, -999), (-707, 707)] {
            assert_eq!(end_column(&gen, x, z), (-1, 0),
                       "void ring at ({x}, {z})");
            assert!(end_density(&gen, x, 59, z) < 0.0,
                    "void ring density at ({x}, 59, {z})");
        }
        // BH26: biome shares come from the Velors legacy
        // climate, not the old bias-tuned FBM. Wastes (the
        // central parameter point) stays a major biome and no
        // biome swallows the sample.
        let mut counts = std::collections::HashMap::new();
        for x in (-3000..3000).step_by(29) {
            for z in (-3000..3000).step_by(31) {
                *counts.entry(nether_biome_at(&gen, x, z)).or_insert(0) += 1;
            }
        }
        let total: i32 = counts.values().sum();
        let wastes = counts[&BIOME_HELL];
        assert!(wastes * 8 > total, "wastes share {:?}", counts);
        assert!(counts.values().all(|&c| c * 5 < total * 3),
                "{:?}", counts);
    }

    /// Nether audit lane: ore veins and decor columns run
    /// Velors's `ore` / `block_column` features (the
    /// homemade box scatter and column loops are deleted).
    /// Pins the stamp contract, not a vanilla count: a
    /// twisting preset column is contiguous from its
    /// origin, 1..=8 cells, air-only; an air-only basalt
    /// column is contiguous, 3..=9 cells in open air;
    /// quartz veins land in
    /// decor overlays near the origin.
    #[test]
    fn bh_nether_velors_ore_and_columns() {
        let gen = Gen::new(WORLD_SEED);
        // Find an open cavern column with headroom.
        let mut site = None;
        'search: for x in -256..256 {
            for z in -256..256 {
                let (floor, ceiling, _, pillar) =
                    nether_column(&gen, x, z);
                if !pillar && floor > NETHER_LAVA_LEVEL
                    && ceiling - floor >= 14
                {
                    site = Some((x, floor, ceiling, z));
                    break 'search;
                }
            }
        }
        let (x, floor, ceiling, z) =
            site.expect("open nether cavern column exists");
        let bounds = (x - 2, z - 2, x + 3, z + 3);
        let mut rng = PyRandom::new(7);
        let mut overlay = Overlay::default();
        stamp_nether_column(
            &mut overlay, bounds, &gen, (x, floor + 1, z),
            crate::live48::block_column::ColumnDirection::Up,
            (2, 9), 8, "twisting_vines", true, &mut rng,
            |overlay, px, py, pz| {
                py < ceiling
                    && !overlay.contains_key(&(px, py, pz))
                    && nether_terrain_name(&gen, px, py, pz, None)
                        == "minecraft:air"
            });
        assert!(!overlay.is_empty() && overlay.len() <= 8,
                "twisting column cells {}", overlay.len());
        for dy in 0..overlay.len() as i32 {
            assert_eq!(
                overlay.get(&(x, floor + 1 + dy, z)),
                Some(&dim_rt("minecraft:twisting_vines")),
                "twisting column contiguous at dy {dy}");
        }
        // Basalt air-only pin, production shape: the
        // pillar caller passes air_only=true plus the
        // per-cell clip (below ceiling, unoccupied,
        // terrain air), founded on the REAL floor
        // cell -- solid, non-lava terrain, not a
        // placeholder. (This pin previously stamped
        // with air_only=false and an always-true
        // clip, so it proved neither.)
        assert!(!matches!(
            nether_terrain_name(&gen, x, floor, z, None),
            "minecraft:air" | "minecraft:lava"
                | "minecraft:flowing_lava"),
            "basalt support floor ({x},{floor},{z}) \
             must be real solid terrain");
        let mut overlay = Overlay::default();
        stamp_nether_column(
            &mut overlay, bounds, &gen, (x, floor + 1, z),
            crate::live48::block_column::ColumnDirection::Up,
            (3, 9), 9, "basalt", true, &mut rng,
            |overlay, px, py, pz| {
                py < ceiling
                    && !overlay.contains_key(&(px, py, pz))
                    && nether_terrain_name(&gen, px, py, pz, None)
                        == "minecraft:air"
            });
        assert!((3..=9).contains(&overlay.len()),
                "basalt column cells {}", overlay.len());
        for dy in 0..overlay.len() as i32 {
            assert_eq!(
                overlay.get(&(x, floor + 1 + dy, z)),
                Some(&dim_rt("minecraft:basalt")),
                "basalt column contiguous at dy {dy}");
            assert!(floor + 1 + dy < ceiling,
                "basalt cell dy {dy} at/above ceiling");
            assert_eq!(
                nether_terrain_name(
                    &gen, x, floor + 1 + dy, z, None),
                "minecraft:air",
                "basalt cell dy {dy} not terrain air");
        }
        // Quartz veins (Velors ore blobs) reach decor
        // overlays; search a small chunk neighbourhood.
        let quartz = dim_rt("minecraft:quartz_ore");
        let mut found = 0usize;
        for cx in -2..=2 {
            for cz in -2..=2 {
                let decor = dim_decor(DIM_NETHER, cx, cz,
                                      WORLD_SEED);
                found += decor.values()
                    .filter(|&&rt| rt == quartz).count();
            }
        }
        assert!(found > 0, "quartz ore in nether decor");
    }

    /// Nether lane 3: ceiling glowstone runs Velors's
    /// `random_neighbor_spread` (the local 3x3 patch
    /// loop is deleted). Pins the stamp contract, not
    /// a vanilla count: a seed at ceiling-1 is capped
    /// by the ceiling and stamps nothing (vanilla
    /// empty-above guard, not weakened), a seed at
    /// ceiling-2 stamps its origin plus only
    /// glowstone inside the vanilla box over terrain
    /// air, and glowstone reaches production decor
    /// overlays near the origin.
    #[test]
    fn bh_nether_velors_glowstone_ceiling_cluster() {
        let gen = Gen::new(WORLD_SEED);
        // Find a column whose ceiling underside is
        // real: solid ceiling cell, air below it.
        let mut site = None;
        'search: for x in -256..256 {
            for z in -256..256 {
                let (_, ceiling, _, pillar) =
                    nether_column(&gen, x, z);
                if !pillar
                    && nether_terrain_name(
                        &gen, x, ceiling, z, None)
                        != "minecraft:air"
                    && nether_terrain_name(
                        &gen, x, ceiling - 1, z, None)
                        == "minecraft:air"
                    && nether_terrain_name(
                        &gen, x, ceiling - 2, z, None)
                        == "minecraft:air"
                {
                    site = Some((x, ceiling, z));
                    break 'search;
                }
            }
        }
        let (x, ceiling, z) =
            site.expect("nether ceiling column exists");
        let bounds = (x - 8, z - 8, x + 9, z + 9);
        let glowstone = dim_rt("minecraft:glowstone");
        // Property-preserving stamp pin: glowstone
        // carries no Bedrock states, so the states
        // the stamp passes through
        // `column_cell_states` are empty and resolve
        // strictly (not lenient-default) to exactly
        // the id every stamped cell below must equal.
        assert_eq!(column_cell_states("glowstone", &[]),
                   Vec::new());
        assert_eq!(registry().runtime_id_strict(
                       "minecraft:glowstone",
                       &column_cell_states("glowstone", &[])),
                   Some(glowstone));
        // Capped seed: ceiling directly above rejects.
        let mut rng = PyRandom::new(7);
        let mut overlay = Overlay::default();
        stamp_nether_glowstone_cluster(
            &mut overlay, bounds, &gen,
            (x, ceiling - 1, z), &mut rng);
        assert!(overlay.is_empty(),
                "capped glowstone seed stamped {overlay:?}");
        // Ceiling-2 seed: origin stamped, every cell
        // glowstone in the vanilla box over air.
        let mut overlay = Overlay::default();
        stamp_nether_glowstone_cluster(
            &mut overlay, bounds, &gen,
            (x, ceiling - 2, z), &mut rng);
        assert_eq!(overlay.get(&(x, ceiling - 2, z)),
                   Some(&glowstone),
                   "glowstone origin seeded");
        for (&(px, py, pz), &rt) in &overlay {
            assert_eq!(rt, glowstone);
            assert!((x - 7..=x + 7).contains(&px)
                    && (z - 7..=z + 7).contains(&pz)
                    && (ceiling - 13..=ceiling - 2)
                        .contains(&py),
                    "glowstone cell in box ({px},{py},{pz})");
            assert_eq!(
                nether_terrain_name(&gen, px, py, pz, None),
                "minecraft:air",
                "glowstone only into air ({px},{py},{pz})");
        }
        // Far overlay cells are outside the spread's
        // read envelope (attempts origin +-7, neighbour
        // reads one past): a far glowstone must not
        // seed or join the cluster, far stone/unknown
        // cells must not block it, and none may be
        // altered. Same stream as the run above (the
        // capped seed drew nothing), so the stamped
        // cells must be identical, not just in-box.
        let mut far_rng = PyRandom::new(7);
        let mut far_overlay = Overlay::default();
        far_overlay.insert((x + 100, ceiling - 2, z),
                           glowstone);
        far_overlay.insert((x, 0, z + 100),
                           dim_rt("minecraft:stone"));
        far_overlay.insert((x - 100, 127, z - 100),
                           i32::MAX);
        stamp_nether_glowstone_cluster(
            &mut far_overlay, bounds, &gen,
            (x, ceiling - 2, z), &mut far_rng);
        assert_eq!(far_overlay.len(), overlay.len() + 3,
                   "far cells changed cluster size");
        for (&pos, &rt) in &overlay {
            assert_eq!(far_overlay.get(&pos), Some(&rt),
                       "far cells changed stamp at {pos:?}");
        }
        assert_eq!(far_overlay.get(&(x + 100, ceiling - 2, z)),
                   Some(&glowstone));
        assert_eq!(far_overlay.get(&(x - 100, 127, z - 100)),
                   Some(&i32::MAX));
        // Production decor path: glowstone clusters
        // reach chunk overlays near the origin, all
        // over terrain air in the ceiling band
        // (origin ceiling-2 in 38..=119, spread -11).
        let mut found = 0usize;
        for cx in -2..=2 {
            for cz in -2..=2 {
                let decor = dim_decor(DIM_NETHER, cx, cz,
                                      WORLD_SEED);
                for (&(px, py, pz), &rt) in decor.iter() {
                    if rt == glowstone {
                        found += 1;
                        assert!((27..=119).contains(&py),
                                "decor glowstone y {py}");
                        assert_eq!(
                            nether_terrain_name(
                                &gen, px, py, pz, None),
                            "minecraft:air",
                            "decor glowstone into air \
                             ({px},{py},{pz})");
                    }
                }
            }
        }
        assert!(found >= 5,
                "glowstone cells in nether decor {found}");
    }

    /// Distributional regression vs the BDS black-box census in
    /// docs/gaps-070/generation-070.md (seed 20261214, nether origin
    /// 28 chunks / end main island 10 chunks, same-coord subsets).
    /// Bounds are directional with wide margins, not seed-fitted
    /// exact values: BDS nether blocks/chunk 22,538, lava 2,404,
    /// lava-surface cols 99.3%, blackstone 125, warped nylium 219,
    /// magma 72, gravel 116, quartz 116, glowstone 6.4, band solid
    /// 70/13/65/97%, air y5-122 33.9%, warped biome 49.1% there.
    /// Old velors: 17,006 / 10 / 1.1% / 1,626 / 16 / 0.3 / 5 / 22.8
    /// / 40.2 / 100-24-0.2-83 / 52.2% / 8.5%. End BDS end_stone
    /// 8,354 + obsidian 3,019 per chunk; old velors 2,889 / 5,402.
    #[test]
    fn dimension_distribution_vs_bds_census() {
        use std::collections::HashMap;
        fn census(dim: i32, seed: i64, range: std::ops::RangeInclusive<i32>)
            -> (HashMap<String, u64>, [u64; 4], u64, u64, HashMap<i32, u64>, usize)
        {
            let reg = registry();
            let mut hist: HashMap<String, u64> = HashMap::new();
            let mut band_solid = [0u64; 4];
            let mut lava_surface = 0u64;
            let mut air_mid = 0u64;
            let mut biomes: HashMap<i32, u64> = HashMap::new();
            let mut chunks = 0usize;
            for cx in range.clone() {
                for cz in range.clone() {
                    chunks += 1;
                    let chunk = generate_dimension_chunk(cx, cz, dim, seed);
                    for &b in &chunk.biomes {
                        *biomes.entry(b).or_default() += 1;
                    }
                    for lx in 0..16 {
                        for lz in 0..16 {
                            let name_at = |y: i32| {
                                reg.by_hash.get(&chunk.block_at(lx, y, lz))
                                    .map(|(n, _)| n.as_str())
                                    .unwrap_or("?")
                            };
                            if dim == DIM_NETHER
                                && name_at(31) == "minecraft:lava"
                                && name_at(32) == "minecraft:air"
                            {
                                lava_surface += 1;
                            }
                            for y in 0..=127 {
                                let name = name_at(y);
                                if name == "minecraft:air" {
                                    if (5..=122).contains(&y) {
                                        air_mid += 1;
                                    }
                                    continue;
                                }
                                *hist.entry(name.to_string())
                                    .or_default() += 1;
                                if dim == DIM_NETHER
                                    && name != "minecraft:lava"
                                    && name != "minecraft:flowing_lava"
                                {
                                    band_solid[(y / 32) as usize] += 1;
                                }
                            }
                            if dim == DIM_END {
                                for y in 128..=160 {
                                    let name = name_at(y);
                                    if name != "minecraft:air" {
                                        *hist.entry(name.to_string())
                                            .or_default() += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            (hist, band_solid, lava_surface, air_mid, biomes, chunks)
        }
        let per = |hist: &HashMap<String, u64>, chunks: usize, name: &str| {
            *hist.get(name).unwrap_or(&0) as f64 / chunks as f64
        };
        // Nether origin area, measured seed.
        let (hist, bands, lava_surf, air_mid, biomes, chunks) =
            census(DIM_NETHER, WORLD_SEED, -2..=2);
        let cols = (chunks * 256) as f64;
        let blocks: u64 = hist.values().sum();
        let band_pct: Vec<f64> = bands.iter()
            .map(|&b| 100.0 * b as f64 / (cols * 32.0)).collect();
        eprintln!("nether origin: blocks/chunk {:.0} lava {:.0} \
                   lava_surf {:.1}% blackstone {:.0} warped_nylium {:.0} \
                   magma {:.0} gravel {:.0} quartz {:.0} glowstone {:.1} \
                   bands {:?} air {:.1}% biomes {:?}",
                  blocks as f64 / chunks as f64,
                  per(&hist, chunks, "minecraft:lava"),
                  100.0 * lava_surf as f64 / cols,
                  per(&hist, chunks, "minecraft:blackstone"),
                  per(&hist, chunks, "minecraft:warped_nylium"),
                  per(&hist, chunks, "minecraft:magma"),
                  per(&hist, chunks, "minecraft:gravel"),
                  per(&hist, chunks, "minecraft:quartz_ore"),
                  per(&hist, chunks, "minecraft:glowstone"),
                  band_pct.iter().map(|v| format!("{v:.0}"))
                      .collect::<Vec<_>>(),
                  100.0 * air_mid as f64 / (cols * 118.0),
                  biomes.iter().map(|(b, n)| (*b, format!(
                      "{:.1}%", 100.0 * *n as f64 / cols)))
                      .collect::<Vec<_>>());
        // BH26 bounds are generic vanilla-shape checks for the
        // Velors density terrain, not the old BDS-origin fit:
        // Bedrock's generator is not Java's density stack, so
        // the origin lava-ocean census no longer pins these.
        assert!(blocks as f64 / chunks as f64 > 15_000.0);
        assert!(per(&hist, chunks, "minecraft:lava") > 250.0,
                "lava sea volume");
        assert!(100.0 * lava_surf as f64 / cols > 4.0,
                "lava surface columns");
        // Blackstone bounds left unweakened through the
        // replace-blobs lane: supervisor cargo prints the
        // actuals; re-pin only from them / the BDS gate
        // (module header), never relax blind.
        assert!(per(&hist, chunks, "minecraft:blackstone") < 450.0);
        assert!(band_pct[2] > 35.0, "ceiling mass band y64-95");
        assert!(band_pct[0] < 92.0, "under-lava volume not all rock");
        // Gravel ore blobs generate in every biome except basalt
        // deltas (BDS origin 116/chunk); a forest origin must not
        // be gravel-free as it was with the wastes-only gate.
        assert!(per(&hist, chunks, "minecraft:gravel") > 10.0,
                "gravel ore/shore volume");
        assert!(100.0 * air_mid as f64 / (cols * 118.0) < 46.0);
        assert!(per(&hist, chunks, "minecraft:glowstone") < 20.0);
        assert!(per(&hist, chunks, "minecraft:quartz_ore") > 45.0);
        // Same shape on an unrelated seed (not origin-fitted).
        let (hist, bands, lava_surf, _, _, chunks) =
            census(DIM_NETHER, 42, -1..=1);
        let cols = (chunks * 256) as f64;
        eprintln!("nether seed42: lava/chunk {:.0} lava_surf {:.1}% \
                   blackstone {:.0} band64-95 {:.0}%",
                  per(&hist, chunks, "minecraft:lava"),
                  100.0 * lava_surf as f64 / cols,
                  per(&hist, chunks, "minecraft:blackstone"),
                  100.0 * bands[2] as f64 / (cols * 32.0));
        assert!(per(&hist, chunks, "minecraft:lava") > 250.0);
        assert!(100.0 * bands[2] as f64 / (cols * 32.0) > 25.0);
        assert!(per(&hist, chunks, "minecraft:blackstone") < 600.0);
        // Warped share over a wide sample (not just the origin):
        // clearly above the old ~8-15%, wastes still most common.
        let gen = Gen::new(WORLD_SEED);
        let mut counts: HashMap<i32, u64> = HashMap::new();
        for x in (-3000..3000).step_by(29) {
            for z in (-3000..3000).step_by(31) {
                *counts.entry(nether_biome_at(&gen, x, z))
                    .or_default() += 1;
            }
        }
        let total: u64 = counts.values().sum();
        let warped = 100.0 * counts[&BIOME_WARPED_FOREST] as f64
            / total as f64;
        eprintln!("biome shares: {:?}", counts.iter().map(|(b, n)| {
            (*b, format!("{:.1}%", 100.0 * *n as f64 / total as f64))
        }).collect::<Vec<_>>());
        assert!(warped > 6.0, "warped share {warped:.1}%");
        assert!(counts[&BIOME_HELL] * 2 >= counts[&BIOME_WARPED_FOREST]);
        // End main island totals over the whole island footprint
        // (pillars sit at r42-45, outside the central chunks; BDS
        // per-chunk figures are over its 10 sampled island chunks).
        let (hist, _, _, _, _, chunks) =
            census(DIM_END, WORLD_SEED, -3..=3);
        let end_stone = *hist.get("minecraft:end_stone").unwrap_or(&0);
        let obsidian = *hist.get("minecraft:obsidian").unwrap_or(&0);
        eprintln!("end main totals ({chunks} chunks): end_stone \
                   {end_stone} obsidian {obsidian}");
        assert!(end_stone > 220_000, "main island thickness");
        // Obsidian is measured-only here (wave-5): the
        // printed actual is the record, no invented
        // range is asserted -- the census footprint
        // clips pillars/platform, so a range would pin
        // the sampling window, not vanilla. The exact
        // pin is replayed from live48 spike cells in
        // `bh_wave5_caller_hardening`;
        // BDS obsidian/chunk (3,019, header) still owes
        // a same-footprint diff before any bound returns.
        assert!(obsidian > 0, "pillars present in census");
    }

    #[test]
    fn end_portal_activation_072() {
        let centre = (44, -20, 0);
        let good: [EndPortalRingCell; 12] = END_PORTAL_RING.map(
            |(dx, dz)| (true, end_portal_frame_direction(dx, dz), true));
        let cells = end_portal_activation(centre, &good)
            .expect("complete ring activates");
        assert_eq!(cells.len(), 9);
        assert!(cells.contains(&centre));
        assert!(cells.iter().all(|c| c.1 == centre.1));
        // Missing eye, wrong facing, missing frame: no activation.
        for i in 0..12 {
            let mut ring = good;
            ring[i].2 = false;
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "eye {} missing", i);
            let mut ring = good;
            ring[i].1 = match ring[i].1 {
                "east" => "south", "south" => "west",
                "west" => "north", _ => "east",
            };
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "frame {} misdirected", i);
            let mut ring = good;
            ring[i].0 = false;
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "frame {} missing", i);
        }
        // Direction encoding faces the centre on every side.
        assert_eq!(end_portal_frame_direction(-2, 0), "east");
        assert_eq!(end_portal_frame_direction(2, 0), "west");
        assert_eq!(end_portal_frame_direction(0, -2), "south");
        assert_eq!(end_portal_frame_direction(0, 2), "north");
    }

    #[test]
    fn bh_end_portal_frame_activation_rules() {
        use std::collections::HashSet;
        // Ring geometry: 12 unique cells, 3 per side, corners and
        // interior disjoint from the ring.
        let ring_set: HashSet<_> = END_PORTAL_RING.iter().collect();
        assert_eq!(ring_set.len(), 12);
        for side in 0..4 {
            let n = END_PORTAL_RING.iter().filter(|&&(dx, dz)| {
                [dx == -2, dx == 2, dz == -2, dz == 2][side]
            }).count();
            assert_eq!(n, 3, "side {side}");
        }
        assert!(END_PORTAL_CORNERS.iter()
            .all(|c| !ring_set.contains(c)));
        assert!(END_PORTAL_INTERIOR.iter()
            .all(|c| !ring_set.contains(c)));
        // Checked facing exists exactly on the ring.
        for &(dx, dz) in &END_PORTAL_RING {
            assert_eq!(
                end_portal_frame_direction_checked(dx, dz),
                Some(end_portal_frame_direction(dx, dz)));
        }
        for bad in [(0, 0), (-1, -1), (2, 2), (-2, -2), (3, 0),
                    (0, -3), (-2, 2)] {
            assert_eq!(end_portal_frame_direction_checked(
                bad.0, bad.1), None, "{bad:?}");
        }
        let centre = (10, 64, -7);
        let good: [EndPortalRingCell; 12] = END_PORTAL_RING.map(
            |(dx, dz)| (true, end_portal_frame_direction(dx, dz),
                        true));
        // Exact 3x3 fill at the ring's Y.
        let cells = end_portal_activation(centre, &good).unwrap();
        let want: HashSet<_> = END_PORTAL_INTERIOR.iter()
            .map(|&(dx, dz)| (centre.0 + dx, centre.1,
                               centre.2 + dz)).collect();
        assert_eq!(cells.iter().copied().collect::<HashSet<_>>(),
                   want);
        // Outward-facing and tangential (Java rotated-pattern)
        // rings do not activate on Bedrock; neither do unknown,
        // empty or capitalised direction states.
        let flip = |d: &str| match d {
            "east" => "west", "west" => "east",
            "north" => "south", _ => "north",
        };
        let rotate = |d: &str| match d {
            "east" => "south", "south" => "west",
            "west" => "north", _ => "east",
        };
        for f in [flip, rotate] {
            let ring = good.map(|(is_f, d, eye)| (is_f, f(d), eye));
            assert!(end_portal_activation(centre, &ring).is_none());
        }
        for d in ["", "up", "East", "south "] {
            let mut ring = good;
            ring[0].1 = d;
            assert!(end_portal_activation(centre, &ring).is_none(),
                    "direction {d:?}");
        }
        // Any real dimension activates; unknown ids do not, and
        // an incomplete ring activates nowhere.
        for dim in [DIM_OVERWORLD, DIM_NETHER, DIM_END] {
            assert_eq!(end_portal_activation_in_dimension(
                dim, centre, &good), Some(cells), "dim {dim}");
        }
        for dim in [3, -1, 99] {
            assert!(end_portal_activation_in_dimension(
                dim, centre, &good).is_none(), "dim {dim}");
        }
        let mut incomplete = good;
        incomplete[5].2 = false;
        assert!(end_portal_activation_in_dimension(
            DIM_NETHER, centre, &incomplete).is_none());
        // Candidate centres: 12 unique, same Y, clicked frame is
        // a ring cell of every candidate, true centre included.
        let clicked = (centre.0 - 2, centre.1, centre.2 + 1);
        let cands = end_portal_candidate_centres(clicked);
        assert_eq!(cands.iter().collect::<HashSet<_>>().len(), 12);
        assert!(cands.contains(&centre));
        for c in cands {
            assert_eq!(c.1, clicked.1);
            assert!(END_PORTAL_RING.contains(
                &(clicked.0 - c.0, clicked.2 - c.2)));
        }
        // Eye/comparator/deactivation rules.
        assert!(end_portal_eye_insertable(false));
        assert!(!end_portal_eye_insertable(true));
        assert_eq!(end_portal_frame_comparator_signal(true), 15);
        assert_eq!(end_portal_frame_comparator_signal(false), 0);
        assert!(!end_portal_frame_break_clears_portal());
        // Explicit-clear set is exactly the activation fill.
        assert_eq!(end_portal_deactivation_cells(centre), cells);
        // Overflow centres refuse instead of wrapping/panicking.
        assert!(end_portal_activation(
            (i32::MAX, 64, 0), &good).is_none());
        assert!(end_portal_activation(
            (0, 64, i32::MIN), &good).is_none());
    }

    #[test]
    fn end_spawn_platform_072() {
        let cells = end_spawn_platform_cells();
        assert_eq!(cells.len(), 100);
        let obsidian = cells.iter()
            .filter(|(_, n)| *n == "minecraft:obsidian").count();
        assert_eq!(obsidian, 25);
        assert!(cells.iter().all(|((x, y, z), n)| {
            (98..=102).contains(x) && (-2..=2).contains(z)
                && if *n == "minecraft:obsidian" {
                    *y == END_SPAWN_PLATFORM.1
                } else {
                    (END_SPAWN_PLATFORM.1 + 1
                     ..=END_SPAWN_PLATFORM.1 + 3).contains(y)
                }
        }));
        // The generated main island actually contains the platform
        // and the exit portal.
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        let gen = Gen::new(WORLD_SEED);
        build_end_main_island(&mut overlay, (-130, -130, 140, 130),
                              0, 0, &mut rng, &gen);
        let name_at = |pos: (i32, i32, i32)| {
            overlay.get(&pos)
                .and_then(|rt| registry().by_hash.get(rt))
                .map(|(n, _)| n.as_str())
        };
        assert_eq!(name_at(END_SPAWN_PLATFORM),
                   Some("minecraft:obsidian"));
        // Vanilla fresh podium: bedrock column at the centre,
        // disc still air (inactive until the dragon dies).
        assert_eq!(name_at((0, END_EXIT_PORTAL_Y, 0)),
                   Some("minecraft:bedrock"));
        assert_eq!(name_at((2, END_EXIT_PORTAL_Y, 0)),
                   Some("minecraft:air"));
    }


    #[test]
    fn bh_lanek_dimension_facts_full_table() {
        // Full old table, now sourced from Velors's vanilla
        // dimension types + documented Bedrock overrides.
        let ow = dimension_facts(DIM_OVERWORLD);
        assert_eq!((ow.dim, ow.name, ow.min_y, ow.max_y,
                    ow.logical_height), (0, "minecraft:overworld",
                    -64, 319, 384));
        assert_eq!(ow.coordinate_scale, 1.0);
        assert!(ow.has_skylight && !ow.has_ceiling
            && !ow.has_fixed_time && !ow.has_ender_dragon_fight);
        assert_eq!(ow.ambient_light, 0.0);
        assert_eq!(ow.monster_spawn_light, (0, 7));
        assert_eq!(ow.monster_spawn_block_light_limit, 0);
        assert!(!ow.water_evaporates && !ow.fast_lava
            && !ow.respawn_anchor_works && !ow.bed_explodes
            && ow.nether_portal_spawns_piglin && ow.piglins_zombify
            && !ow.snow_golem_melts && ow.can_start_raid);
        assert_eq!(ow.infiniburn, "#minecraft:infiniburn_overworld");
        let n = dimension_facts(DIM_NETHER);
        assert_eq!((n.dim, n.name, n.min_y, n.max_y,
                    n.logical_height), (1, "minecraft:the_nether",
                    0, 127, 128));
        assert_eq!(n.coordinate_scale, 8.0);
        assert!(!n.has_skylight && n.has_ceiling && n.has_fixed_time
            && !n.has_ender_dragon_fight);
        assert_eq!(n.ambient_light, 0.1);
        assert_eq!(n.monster_spawn_light, (7, 7));
        assert_eq!(n.monster_spawn_block_light_limit, 15);
        assert!(n.water_evaporates && n.fast_lava
            && n.respawn_anchor_works && n.bed_explodes
            && !n.nether_portal_spawns_piglin && !n.piglins_zombify
            && n.snow_golem_melts && !n.can_start_raid);
        assert_eq!(n.infiniburn, "#minecraft:infiniburn_nether");
        let e = dimension_facts(DIM_END);
        assert_eq!((e.dim, e.name, e.min_y, e.max_y,
                    e.logical_height), (2, "minecraft:the_end",
                    0, 255, 256));
        assert_eq!(e.coordinate_scale, 1.0);
        assert!(e.has_skylight && !e.has_ceiling && e.has_fixed_time
            && e.has_ender_dragon_fight);
        assert_eq!(e.ambient_light, 0.25);
        assert_eq!(e.monster_spawn_light, (15, 15));
        assert_eq!(e.monster_spawn_block_light_limit, 0);
        assert!(!e.water_evaporates && !e.fast_lava
            && !e.respawn_anchor_works && e.bed_explodes
            && !e.nether_portal_spawns_piglin && e.piglins_zombify
            && !e.snow_golem_melts && !e.can_start_raid);
        assert_eq!(e.infiniburn, "#minecraft:infiniburn_end");
        // Unknown ids still report the overworld.
        assert_eq!(dimension_facts(99), ow);
        assert_eq!(dimension_facts(-1), ow);
    }

    #[test]
    fn bh_lane9_dimension_facts_and_portals() {
        // DimensionFacts (Velors dimension_type, Bedrock heights).
        assert_eq!(dimension_y_range(DIM_OVERWORLD), (-64, 319));
        assert_eq!(dimension_y_range(DIM_NETHER), (0, 127));
        assert_eq!(dimension_y_range(DIM_END), (0, 255));
        assert!(bed_explodes(DIM_NETHER) && bed_explodes(DIM_END));
        assert!(!bed_explodes(DIM_OVERWORLD));
        assert!(respawn_anchor_works(DIM_NETHER));
        assert!(!respawn_anchor_works(DIM_OVERWORLD));
        assert!(!respawn_anchor_works(DIM_END));
        assert!(water_evaporates(DIM_NETHER) && fast_lava(DIM_NETHER));
        assert!(!piglins_zombify(DIM_NETHER));
        assert!(piglins_zombify(DIM_OVERWORLD));
        assert!(nether_portal_spawns_piglin(DIM_OVERWORLD));
        assert!(!nether_portal_spawns_piglin(DIM_NETHER));
        assert!(has_fixed_time(DIM_NETHER) && has_fixed_time(DIM_END));
        assert!(!has_fixed_time(DIM_OVERWORLD));
        // Portal scaling via facts; End unscaled; Y clamped.
        assert_eq!(portal_target(DIM_NETHER, 10.0, 64.0, -2.0),
                   (DIM_OVERWORLD, (80.0, 64.0, -16.0)));
        assert_eq!(portal_target(DIM_END, 10.0, 64.0, -2.0),
                   (DIM_END, (10.0, 64.0, -2.0)));
        assert_eq!(portal_target(DIM_OVERWORLD, 0.0, 300.0, 0.0).1.1,
                   127.0);
        // Frame completeness / emptiness / preferred axis.
        let mut world: HashMap<(i32, i32, i32), String> =
            HashMap::new();
        for x in 9..=12 {
            world.insert((x, 63, 20), "minecraft:obsidian".into());
            world.insert((x, 67, 20), "minecraft:obsidian".into());
        }
        for y in 64..=66 {
            world.insert((9, y, 20), "minecraft:obsidian".into());
            world.insert((12, y, 20), "minecraft:obsidian".into());
        }
        let lookup = |w: &HashMap<(i32, i32, i32), String>| {
            let w = w.clone();
            move |x, y, z| w.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        };
        let frame = find_empty_portal_frame(
            DIM_OVERWORLD, (10, 64, 20), 'x', lookup(&world))
            .expect("empty frame ignites");
        assert!(frame.is_valid());
        assert_eq!((frame.width(), frame.height()), (2, 3));
        assert!(!portal_frame_is_complete(&frame, &lookup(&world)));
        for pos in fill_portal_frame(&frame) {
            world.insert(pos, "minecraft:portal".into());
        }
        assert!(portal_frame_is_complete(&frame, &lookup(&world)));
        assert_eq!(portal_frame_portal_count(&frame, &lookup(&world)),
                   6);
        // Lit portal is not an empty shape: no re-ignition.
        assert!(find_empty_portal_frame(
            DIM_OVERWORLD, (10, 64, 20), 'x', lookup(&world))
            .is_none());
        assert_eq!(portal_connected_cells(
            (10, 64, 20), 600, lookup(&world)).len(), 6);
        // Relative position centre -> exit centre, rotated axis.
        let rel = portal_relative_position(
            &frame, (11.0, 64.0, 20.5), 0.6, 1.8);
        assert!((rel.0 - 0.5).abs() < 1e-9 && rel.1 == 0.0);
        assert!(rel.2.abs() < 1e-9);
        let exit = PortalFrame { axis: 'z', plane: 5, u0: 10,
                                 u1: 11, y0: 40, y1: 42 };
        let (pos, yaw) = portal_exit_position(
            &exit, 'x', rel, 0.6, 1.8);
        assert_eq!(yaw, 90.0);
        assert!((pos.0 - 5.5).abs() < 1e-9 && pos.1 == 40.0);
        assert!((pos.2 - 11.0).abs() < 1e-9);
        // Destination search: 3D nearest, square 128 gate.
        let mut w2: HashMap<(i32, i32, i32), String> = HashMap::new();
        for p in [(10, 164, 20), (30, 64, 20), (200, 64, 20)] {
            w2.insert(p, "minecraft:portal".into());
        }
        // (10,164,20) is 2D-closest but 100 up; (30,64,20) wins.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (12, 64, 22),
            &[(10, 164, 20), (30, 64, 20), (200, 64, 20)],
            lookup(&w2)), Some((30.5, 64.0, 20.5)));
        // Podium torches + gateways + deactivation cells.
        assert_eq!(end_exit_podium_torches().len(), 4);
        assert_eq!(END_DRAGON_EGG_Y, END_EXIT_PORTAL_Y + 4);
        let gws = end_gateway_positions();
        assert_eq!(gws.len(), 20);
        assert_eq!(gws[0], (96, 75, 0));
        assert!(gws.iter().all(|&(x, y, z)| y == END_GATEWAY_Y
            && ((x as f64).hypot(z as f64) - 96.0).abs() < 1.0));
        assert_eq!(end_portal_deactivation_cells((0, 64, 0)).len(), 9);
        let gen = Gen::new(WORLD_SEED);
        // Outer gateway returns to the spawn platform.
        assert_eq!(end_gateway_exit(&gen, 1100, 0),
                   (100.5, 50.0, 0.5));
        // Main-island gateway exits beyond the void ring.
        let out = end_gateway_exit(&gen, 96, 0);
        assert!(out.0.hypot(out.2) > 900.0, "{:?}", out);
        // Builder stamps the torches.
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        build_end_main_island(&mut overlay, (0, 0, 0, 0), 0, 0,
                              &mut rng, &gen);
        let torches = overlay.values()
            .filter(|&&rt| registry().by_hash.get(&rt)
                .map(|(n, _)| n.as_str()) == Some("minecraft:torch"))
            .count();
        assert_eq!(torches, 4);
    }

    #[test]
    fn bh_perfile_velors_dimension_portal_rows() {
        // Full Velors dimension-type facts now exposed.
        let ow = dimension_facts(DIM_OVERWORLD);
        assert_eq!((ow.skybox, ow.cardinal_light),
                   ("overworld", "default"));
        assert_eq!((ow.sky_light_level, ow.cloud_color_alpha),
                   (15.0, 0.8));
        assert_eq!(ow.bed_can_sleep_rule, "when_dark");
        assert_eq!(ow.bed_can_set_spawn_rule, "always");
        assert!(!ow.bed_destroy_on_leave);
        let n = dimension_facts(DIM_NETHER);
        assert_eq!((n.skybox, n.cardinal_light), ("none", "nether"));
        assert_eq!((n.sky_light_level, n.cloud_color_alpha),
                   (4.0, 0.0));
        assert_eq!(n.bed_can_sleep_rule, "never");
        let e = dimension_facts(DIM_END);
        assert_eq!(e.skybox, "end");
        assert_eq!(e.cloud_color_alpha, 0.0);
        // Bed rule / moon / timeline direct Velors calls.
        assert!(bed_can_sleep(DIM_OVERWORLD, true));
        assert!(!bed_can_sleep(DIM_OVERWORLD, false));
        assert!(!bed_can_sleep(DIM_NETHER, true));
        assert!(bed_can_set_spawn(DIM_OVERWORLD, false));
        assert!(!bed_can_set_spawn(DIM_END, true));
        assert_eq!(moon_phase(DIM_OVERWORLD, 0), 0);
        assert_eq!(moon_phase(DIM_OVERWORLD, 24_000), 1);
        assert_eq!(moon_phase(DIM_NETHER, 24_000), 0);
        assert_eq!(moon_brightness(DIM_OVERWORLD, 0), 1.0);
        assert_eq!(moon_brightness(DIM_OVERWORLD, 96_000), 0.0);
        assert!(has_timeline(DIM_OVERWORLD, "minecraft:day"));
        assert!(!has_timeline(DIM_NETHER, "minecraft:day"));
        // Gateway shape: Velors 3x5x3 cell-for-cell.
        let gw = end_gateway_cells((96, END_GATEWAY_Y, 0));
        assert_eq!(gw.len(), 45);
        assert_eq!(gw.iter().filter(|(_, n)|
            *n == "minecraft:bedrock").count(), 12);
        let at = |cells: &[((i32, i32, i32), &'static str)],
                  pos: (i32, i32, i32)| {
            cells.iter().rev().find(|(p, _)| *p == pos)
                .map(|(_, name)| *name)
        };
        assert_eq!(at(&gw, (96, 75, 0)), Some("minecraft:end_gateway"));
        assert_eq!(at(&gw, (96, 77, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (97, 77, 0)), Some("minecraft:air"));
        assert_eq!(at(&gw, (97, 76, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (97, 76, 1)), Some("minecraft:air"));
        assert_eq!(at(&gw, (97, 75, 0)), Some("minecraft:air"));
        // Podium shape: ring + skirt + disc + column.
        let pod = end_exit_podium_cells(true);
        let oy = END_EXIT_PORTAL_Y;
        assert_eq!(at(&pod, (0, oy, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&pod, (1, oy, 1)), Some("minecraft:end_portal"));
        assert_eq!(at(&pod, (2, oy, 0)), Some("minecraft:end_portal"));
        assert_eq!(at(&pod, (3, oy, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&pod, (2, oy, 2)), Some("minecraft:bedrock"));
        assert_eq!(at(&pod, (0, oy - 1, 0)),
                   Some("minecraft:bedrock"));
        assert_eq!(at(&pod, (3, oy - 1, 0)),
                   Some("minecraft:end_stone"));
        assert_eq!(at(&pod, (0, oy + 3, 0)),
                   Some("minecraft:bedrock"));
        assert_eq!(at(&end_exit_podium_cells(false), (1, oy, 0)),
                   Some("minecraft:air"));
        // Builder stamps gateway bedrock caps, not the old
        // cross (20-kill fight: every ring gateway present).
        let gen = Gen::new(WORLD_SEED);
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        build_end_main_island_for_fight(
            &mut overlay, (0, 0, 0, 0), 0, 0, &mut rng, &gen,
            &EndDragonFight::from_kills(20), WORLD_SEED);
        let name_of = |pos: (i32, i32, i32)| {
            overlay.get(&pos).and_then(|rt| {
                registry().by_hash.get(rt)
                    .map(|(name, _)| name.clone())
            })
        };
        assert_eq!(name_of((96, 77, 0)).as_deref(),
                   Some("minecraft:bedrock"));
        assert_eq!(name_of((96, 75, 0)).as_deref(),
                   Some("minecraft:end_gateway"));
        assert_eq!(name_of((3, oy, 0)).as_deref(),
                   Some("minecraft:bedrock"));
        // Destination search via Velors closest_portal: 128
        // gate in the nether too (Bedrock), tie to lowest.
        let mut w: HashMap<(i32, i32, i32), String> = HashMap::new();
        for pos in [(100, 64, 0), (0, 84, 0), (0, 44, 0),
                    (129, 64, 0)] {
            w.insert(pos, "minecraft:portal".into());
        }
        let lookup = |w: &HashMap<(i32, i32, i32), String>| {
            let w = w.clone();
            move |x, y, z| w.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        };
        // 100 away in the nether still links (Java 16 would not);
        // equidistant up/down ties to the lowest (44).
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(100, 64, 0)], lookup(&w)),
            Some((100.5, 64.0, 0.5)));
        assert_eq!(find_destination_portal(
            DIM_OVERWORLD, (0, 64, 0),
            &[(0, 84, 0), (0, 44, 0)], lookup(&w)),
            Some((0.5, 44.0, 0.5)));
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(129, 64, 0)], lookup(&w)),
            None);
        // Largest rectangle of a damaged-frame portal + exit fit.
        let mut w2: HashMap<(i32, i32, i32), String> = HashMap::new();
        for x in 10..=13 {
            for y in 64..=67 {
                w2.insert((x, y, 20), "minecraft:portal".into());
            }
        }
        w2.remove(&(13, 67, 20)); // ragged corner
        let rect = portal_largest_rectangle(
            (11, 65, 20), 'x', lookup(&w2)).expect("rectangle");
        assert_eq!((rect.axis, rect.plane, rect.u0, rect.u1,
                    rect.y0, rect.y1), ('x', 20, 10, 12, 64, 67));
        assert!(portal_largest_rectangle(
            (0, 64, 20), 'x', lookup(&w2)).is_none());
        // Collision-free exit: open portal stays, obsidian
        // beside the exit pushes the centre off the block.
        let open = portal_collision_free_position(
            (11.5, 64.0, 20.5), 0.6, 1.8, lookup(&w2));
        assert!((open.0 - 11.5).abs() < 0.01
            && (open.2 - 20.5).abs() < 0.01, "{:?}", open);
        let mut w3 = w2.clone();
        for y in 64..=66 {
            w3.insert((11, y, 21), "minecraft:obsidian".into());
        }
        let pushed = portal_collision_free_position(
            (11.5, 64.0, 20.9), 0.6, 1.8, lookup(&w3));
        assert!(pushed.2 < 20.9, "{:?}", pushed);
    }

    #[test]
    fn bh_nether_portal_linking_rules() {
        // 8:1 on X/Z only, exact f64 (the caller floors, so
        // negative coordinates floor, never truncate to zero).
        assert_eq!(portal_target(DIM_OVERWORLD, -9.0, 64.0, -1.0),
                   (DIM_NETHER, (-1.125, 64.0, -0.125)));
        let (_, t) = portal_target(DIM_OVERWORLD, -9.0, 64.0, -1.0);
        assert_eq!((t.0.floor(), t.2.floor()), (-2.0, -1.0));
        assert_eq!(portal_target(DIM_NETHER, -2.0, 64.0, -1.0),
                   (DIM_OVERWORLD, (-16.0, 64.0, -8.0)));
        // Y unscaled but clamped to the destination logical
        // height (nether 0..127, overworld -64..319).
        assert_eq!(portal_target(DIM_OVERWORLD, 0.0, -60.0, 0.0).1.1,
                   0.0);
        assert_eq!(portal_target(DIM_OVERWORLD, 0.0, 300.0, 0.0).1.1,
                   127.0);
        assert_eq!(portal_target(DIM_NETHER, 0.0, 127.0, 0.0).1.1,
                   127.0);
        assert_eq!(portal_target(DIM_NETHER, 0.0, 0.0, 0.0).1.1, 0.0);

        let live = |cells: &[(i32, i32, i32)]| {
            let set: HashSet<(i32, i32, i32)> =
                cells.iter().copied().collect();
            move |x, y, z| {
                if set.contains(&(x, y, z)) {
                    "minecraft:portal".to_string()
                } else {
                    "minecraft:air".to_string()
                }
            }
        };
        // Square gate inclusive at exactly 128 (corner too),
        // in BOTH dimensions; 129 never links.
        for dim in [DIM_OVERWORLD, DIM_NETHER] {
            assert_eq!(find_destination_portal(
                dim, (0, 64, 0), &[(128, 64, 128)],
                live(&[(128, 64, 128)])),
                Some((128.5, 64.0, 128.5)), "dim {dim}");
            assert_eq!(find_destination_portal(
                dim, (0, 64, 0), &[(0, 64, -128)],
                live(&[(0, 64, -128)])),
                Some((0.5, 64.0, -127.5)), "dim {dim}");
            assert_eq!(find_destination_portal(
                dim, (0, 64, 0), &[(-129, 64, 0)],
                live(&[(-129, 64, 0)])),
                None, "dim {dim}");
        }
        // Full build height searched; blocks outside it (above
        // the nether roof / overworld limit, below the floor)
        // never link.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(0, 127, 0)],
            live(&[(0, 127, 0)])), Some((0.5, 127.0, 0.5)));
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(0, 128, 0)],
            live(&[(0, 128, 0)])), None);
        assert_eq!(find_destination_portal(
            DIM_OVERWORLD, (0, 64, 0), &[(0, 319, 0)],
            live(&[(0, 319, 0)])), Some((0.5, 319.0, 0.5)));
        assert_eq!(find_destination_portal(
            DIM_OVERWORLD, (0, 64, 0), &[(0, 320, 0)],
            live(&[(0, 320, 0)])), None);
        assert_eq!(find_destination_portal(
            DIM_OVERWORLD, (0, 64, 0), &[(0, -65, 0)],
            live(&[(0, -65, 0)])), None);
        // Stale candidates (no live portal block) are skipped
        // even when nearer than the real portal.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(1, 64, 0), (30, 64, 0)],
            live(&[(30, 64, 0)])), Some((30.5, 64.0, 0.5)));
        // No linking into the End or an unknown dimension,
        // even with a live portal block at the target.
        for dim in [DIM_END, 99] {
            assert_eq!(find_destination_portal(
                dim, (0, 64, 0), &[(0, 64, 0)],
                live(&[(0, 64, 0)])), None, "dim {dim}");
        }
        // Bedrock one-way trap: a nether portal 40 blocks off
        // the scaled spot links on the way in (40 <= 128)...
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(40, 64, 0)],
            live(&[(40, 64, 0)])), Some((40.5, 64.0, 0.5)));
        // ...but the return target is 40*8=320, so the original
        // overworld portal at 0 is outside the 128 return
        // search and a new portal gets created instead.
        let (dest, t) = portal_target(DIM_NETHER, 40.0, 64.0, 0.0);
        assert_eq!(find_destination_portal(
            dest, (t.0.floor() as i32, 64, 0), &[(0, 64, 0)],
            live(&[(0, 64, 0)])), None);
        // Arrival descends to the column bottom but stops at
        // the build floor.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0), &[(0, 2, 0)],
            |_, _, _| "minecraft:portal".to_string()),
            Some((0.5, 0.0, 0.5)));
        // Created-portal Y keeps the whole 4x5 frame (sill
        // y-1, lintel y+3) inside the build range.
        for dim in [DIM_OVERWORLD, DIM_NETHER] {
            let (min_y, max_y) = dimension_y_range(dim);
            for (x, z) in [(0, 0), (1000, -1000), (-5000, 3000)] {
                let y = safe_portal_y(dim, x, z, WORLD_SEED);
                assert!(y - 1 >= min_y && y + 3 <= max_y,
                        "dim {dim} y {y}");
            }
        }
        // Nether creation also keeps the lintel below the
        // cavern ceiling (unless the ceiling is so low the
        // lava-safe floor wins).
        let gen = Gen::new(WORLD_SEED);
        for (x, z) in [(0, 0), (100, 50), (-300, 200), (1000, -1000)] {
            let (_floor, ceiling, _b, _p) =
                nether_column(&gen, x, z);
            let y = safe_portal_y(DIM_NETHER, x, z, WORLD_SEED);
            assert!(y >= NETHER_LAVA_LEVEL + 2, "y {y}");
            assert!(ceiling < NETHER_LAVA_LEVEL + 6 || y + 3 < ceiling,
                    "y {y} ceiling {ceiling}");
        }
        // Invalid axis normalizes to x in geometry AND state.
        let (arrival, placements) = build_portal(
            10, 64, 20, 'q', |_, _, _| "minecraft:air".to_string());
        assert_eq!(arrival, (11.0, 64.0, 20.5));
        assert!(placements.iter()
            .filter(|p| p.1 == "minecraft:portal")
            .all(|p| p.2 == portal_block_runtime('x')));
        assert_eq!(portal_block_runtime('q'),
                   portal_block_runtime('x'));
        assert_ne!(portal_block_runtime('z'),
                   portal_block_runtime('x'));
    }

    #[test]
    fn bh_end_gateway_dragon_fight_state() {
        // Fixed vanilla ring table, Y=75, cardinal slots exact.
        let gws = end_gateway_positions();
        assert_eq!(gws[5], (-1, 75, 96));
        assert_eq!(gws[10], (-96, 75, -1));
        assert_eq!(gws[15], (0, 75, -96));
        let unique: HashSet<_> = gws.iter().collect();
        assert_eq!(unique.len(), 20);
        // Spawn order is a seed-deterministic permutation.
        let order = end_gateway_spawn_order(WORLD_SEED);
        assert_eq!(order, end_gateway_spawn_order(WORLD_SEED));
        let slots: HashSet<_> = order.iter().collect();
        assert_eq!(slots.len(), 20);
        // Fresh fight: inactive podium, no gateways, no death
        // outcome before the dragon exists, no re-summon.
        let mut fight = EndDragonFight::new();
        assert!(!fight.exit_portal_active());
        assert_eq!(fight.gateways_spawned(), 0);
        assert!(fight.spawned_gateway_positions(WORLD_SEED)
            .is_empty());
        assert!(fight.on_dragon_death(WORLD_SEED).is_none());
        assert!(fight.try_begin_respawn(
            &end_respawn_crystal_cells()).is_none());
        assert!(fight.begin_first_fight());
        assert!(!fight.begin_first_fight());
        assert!(!fight.exit_portal_active());
        // Kill 1: 12k XP, egg, exactly one gateway, portal on.
        let out = fight.on_dragon_death(WORLD_SEED).unwrap();
        assert_eq!((out.kills, out.experience, out.egg),
                   (1, 12_000, true));
        assert_eq!(out.gateway,
                   Some(gws[order[0]]));
        assert!(fight.exit_portal_active());
        assert_eq!(fight.spawned_gateway_positions(WORLD_SEED),
                   vec![gws[order[0]]]);
        // Duplicate death event grants nothing.
        assert!(fight.on_dragon_death(WORLD_SEED).is_none());
        assert_eq!(fight.kills, 1);
        // Re-summon needs all 4 edge crystals; 3 never starts.
        let cells = end_respawn_crystal_cells();
        assert!(fight.try_begin_respawn(&cells[..3]).is_none());
        assert!(fight.exit_portal_active());
        let start = fight.try_begin_respawn(&cells).unwrap();
        assert!(start.deactivate_exit_portal && start.remove_egg
            && start.regenerate_pillars);
        assert!(!fight.exit_portal_active());
        // Crystal broken first: cancelled, podium back on.
        assert!(fight.cancel_respawn());
        assert!(fight.exit_portal_active());
        assert!(fight.try_begin_respawn(&cells).is_some());
        assert!(fight.complete_respawn());
        assert!(!fight.complete_respawn());
        // Kill 2 (Bedrock): 500 XP, egg again, second gateway.
        let out = fight.on_dragon_death(WORLD_SEED).unwrap();
        assert_eq!((out.kills, out.experience, out.egg),
                   (2, 500, true));
        assert_eq!(out.gateway, Some(gws[order[1]]));
        // Kill 3: no egg ever again.
        assert!(fight.try_begin_respawn(&cells).is_some());
        assert!(fight.complete_respawn());
        let out = fight.on_dragon_death(WORLD_SEED).unwrap();
        assert_eq!((out.kills, out.experience, out.egg),
                   (3, 500, false));
        // Kills 4..=20 open the rest; kill 21 opens none.
        for kill in 4..=21u32 {
            assert!(fight.try_begin_respawn(&cells).is_some());
            assert!(fight.complete_respawn());
            let out = fight.on_dragon_death(WORLD_SEED).unwrap();
            assert_eq!(out.kills, kill);
            assert_eq!(out.gateway.is_some(), kill <= 20,
                       "kill {kill}");
            assert!(!out.egg);
        }
        assert_eq!(fight.gateways_spawned(), 20);
        assert_eq!(fight.spawned_gateway_positions(WORLD_SEED)
            .len(), 20);
        // Builder forms: fresh = inactive disc, no egg, no
        // gateway; after kill 1 = active disc + egg atop the
        // 4-high pillar + exactly one gateway; after kill 3
        // the egg is gone for good.
        let gen = Gen::new(WORLD_SEED);
        let count = |overlay: &Overlay, name: &str| {
            overlay.values()
                .filter(|&&rt| rt == dim_rt(name)).count()
        };
        let build = |fight: &EndDragonFight| {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(1);
            build_end_main_island_for_fight(
                &mut overlay, (0, 0, 0, 0), 0, 0, &mut rng,
                &gen, fight, WORLD_SEED);
            overlay
        };
        let fresh = build(&EndDragonFight::new());
        assert_eq!(count(&fresh, "minecraft:end_portal"), 0);
        assert_eq!(count(&fresh, "minecraft:dragon_egg"), 0);
        assert_eq!(count(&fresh, "minecraft:end_gateway"), 0);
        let one = build(&EndDragonFight::from_kills(1));
        assert_eq!(count(&one, "minecraft:end_portal"), 20);
        assert_eq!(count(&one, "minecraft:dragon_egg"), 1);
        assert_eq!(count(&one, "minecraft:end_gateway"), 1);
        assert_eq!(one.get(&(0, END_DRAGON_EGG_Y, 0)),
                   Some(&dim_rt("minecraft:dragon_egg")));
        assert_eq!(one.get(&(0, END_EXIT_PORTAL_Y + 3, 0)),
                   Some(&dim_rt("minecraft:bedrock")));
        let three = build(&EndDragonFight::from_kills(3));
        assert_eq!(count(&three, "minecraft:dragon_egg"), 0);
        assert_eq!(count(&three, "minecraft:end_gateway"), 3);
        // Mid-fight (dragon alive after a re-summon): podium
        // inactive and egg removed even at kill count 1.
        let mut mid = EndDragonFight::from_kills(1);
        assert!(mid.try_begin_respawn(&cells).is_some());
        assert!(mid.complete_respawn());
        let mid_overlay = build(&mid);
        assert_eq!(count(&mid_overlay, "minecraft:end_portal"), 0);
        assert_eq!(count(&mid_overlay, "minecraft:dragon_egg"), 0);
        assert_eq!(count(&mid_overlay, "minecraft:end_gateway"), 1);
    }

    #[test]
    fn bh_end_fight_podium_stamp_destroy_loot() {
        let oy = END_EXIT_PORTAL_Y;
        // Between fights (kill 1, no dragon): activation
        // destroys foreign blocks on replace-kind cells
        // with loot, skips same-kind, and never hands
        // back a no-drop name (bedrock on the disc,
        // end_portal on the skirt, glass on the column
        // are destroyed but lootless; air destroys drop
        // nothing).
        let fight = EndDragonFight::from_kills(1);
        let stamp = fight.podium_stamp(|x, y, z| {
            match (x, y, z) {
                (1, yy, 0) if yy == oy => "minecraft:chest",
                (-1, yy, 0) if yy == oy => "minecraft:stone",
                (2, yy, 0) if yy == oy => "minecraft:bedrock",
                (3, yy, 0) if yy == oy - 1 =>
                    "minecraft:end_portal",
                (0, yy, 0) if yy == oy + 1 =>
                    "minecraft:glass",
                // Chest on a torch cell: the air-above
                // replace destroys it before the plain
                // torch write lands.
                (1, yy, 0) if yy == oy + 2 =>
                    "minecraft:chest",
                _ => "minecraft:air",
            }
        });
        let mut loot = stamp.destroyed_loot.clone();
        loot.sort();
        assert_eq!(loot, vec![
            ((-1, oy, 0), "minecraft:stone".to_string()),
            ((1, oy, 0), "minecraft:chest".to_string()),
            ((1, oy + 2, 0), "minecraft:chest".to_string()),
        ]);
        // Every surviving cell is shape-allowlisted, the
        // final overlay is the full active podium (20
        // portal cells, column centre bedrock), and all
        // four torches carry their facing.
        assert!(stamp.cells.iter().all(|cell| {
            match cell.torch_facing {
                Some(f) => podium_torch_allowed(cell.pos, f),
                None => podium_cell_in_shape(
                    cell.pos, cell.name),
            }
        }));
        let final_map: HashMap<(i32, i32, i32), &str> =
            stamp.cells.iter()
                .map(|c| (c.pos, c.name)).collect();
        assert_eq!(final_map.values()
            .filter(|n| **n == "minecraft:end_portal")
            .count(), 20);
        assert_eq!(final_map.get(&(0, oy, 0)),
                   Some(&"minecraft:bedrock"));
        assert_eq!(final_map.get(&(1, oy + 2, 0)),
                   Some(&"minecraft:torch"));
        let mut facings: Vec<&str> = stamp.cells.iter()
            .filter_map(|c| c.torch_facing).collect();
        facings.sort_unstable();
        assert_eq!(facings,
                   ["east", "north", "south", "west"]);
        // Re-activating the podium it just stamped:
        // same-kind everywhere, no self-destroy loot,
        // only the unconditional bedrock/torch writes.
        let again = fight.podium_stamp(|x, y, z| {
            final_map.get(&(x, y, z)).copied()
                .unwrap_or("minecraft:air")
        });
        assert!(again.destroyed_loot.is_empty());
        assert!(again.cells.iter().all(|c| {
            c.name == "minecraft:bedrock"
                || c.name == "minecraft:torch"
        }));
        // Inactive (first fight running): unconditional
        // stamp, disc air, destroys/loots nothing even
        // over foreign blocks -- vanilla/Velors.
        let mut first = EndDragonFight::new();
        assert!(first.begin_first_fight());
        let inactive = first.podium_stamp(
            |_, _, _| "minecraft:chest");
        assert!(inactive.destroyed_loot.is_empty());
        assert!(inactive.cells.iter().all(
            |c| c.name != "minecraft:end_portal"));
        // Generation fight path stamps through the same
        // placement: a foreign overlay cell on the disc
        // is overwritten, final counts unchanged.
        let gen = Gen::new(WORLD_SEED);
        let mut overlay = Overlay::default();
        overlay.insert((1, oy, 0), dim_rt("minecraft:chest"));
        overlay.insert((0, oy + 2, 0),
                       dim_rt("minecraft:chest"));
        let mut rng = PyRandom::new(1);
        build_end_main_island_for_fight(
            &mut overlay, (0, 0, 0, 0), 0, 0, &mut rng,
            &gen, &fight, WORLD_SEED);
        assert_eq!(overlay.get(&(1, oy, 0)),
                   Some(&dim_rt("minecraft:end_portal")));
        assert_eq!(overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:chest"))
            .count(), 0);
        assert_eq!(overlay.values()
            .filter(|&&rt| {
                rt == dim_rt("minecraft:end_portal")
            }).count(), 20);
    }

    #[test]
    fn bh_replace_blobs_wired_band_deleted() {
        // Production path, not the live48 entry alone:
        // find a mostly-basalt-deltas chunk on the world
        // seed, prove delta subsurface terrain fell
        // through to the netherrack blob target (the
        // deleted band painted it basalt/blackstone
        // layers, so netherrack was ~absent there), then
        // run `nether_decorate` itself and prove Velors
        // replace-blob stamps landed on netherrack
        // terrain. Counts are printed, not pinned to an
        // invented range: the BDS gate (module header)
        // owns the numbers, this pin owns existence.
        let gen = Gen::new(WORLD_SEED);
        let mut found = None;
        'scan: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                if nether_biome_at(&gen, cx * 16 + 8, cz * 16 + 8)
                    != BIOME_BASALT_DELTAS
                {
                    continue;
                }
                let delta_cols = nether_columns(&gen, cx, cz)
                    .iter()
                    .filter(|c| c.2 == BIOME_BASALT_DELTAS)
                    .count();
                if delta_cols >= 128 {
                    found = Some((cx, cz, delta_cols));
                    break 'scan;
                }
            }
        }
        let (cx, cz, delta_cols) =
            found.expect("basalt-deltas chunk within scan range");
        let (mut netherrack, mut band_like) = (0usize, 0usize);
        for lx in 0..16 {
            for lz in 0..16 {
                let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                if nether_biome_at(&gen, x, z)
                    != BIOME_BASALT_DELTAS
                {
                    continue;
                }
                for y in 8..=110 {
                    match nether_terrain_name(&gen, x, y, z, None) {
                        "minecraft:netherrack" => netherrack += 1,
                        "minecraft:basalt"
                        | "minecraft:blackstone" => band_like += 1,
                        _ => {}
                    }
                }
            }
        }
        eprintln!("replace-blobs chunk ({cx},{cz}) delta_cols \
                   {delta_cols} terrain netherrack {netherrack} \
                   basalt+blackstone {band_like}");
        assert!(netherrack > band_like * 4,
                "delta subsurface is the netherrack blob \
                 target, not the deleted band: netherrack \
                 {netherrack} vs basalt+blackstone {band_like}");
        // Same bounds shape `dim_decor` passes (chunk
        // margin +-6), so spill stamps are in scope.
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        let mut overlay = Overlay::default();
        nether_decorate(&mut overlay, bounds, cx, cz, &gen);
        let over_netherrack = |name: &str| {
            overlay.iter().filter(|(&(x, y, z), &rt)| {
                rt == dim_rt(name)
                    && nether_terrain_name(&gen, x, y, z, None)
                        == "minecraft:netherrack"
            }).count()
        };
        let basalt = over_netherrack("minecraft:basalt");
        let blackstone = over_netherrack("minecraft:blackstone");
        eprintln!("replace-blobs stamps over netherrack: \
                   basalt {basalt} blackstone {blackstone}");
        // Basalt over netherrack terrain can only be a
        // blob stamp here: the projected cluster
        // stamps over air/lava, the surface depth rule is
        // terrain, not overlay. Blackstone may also
        // include delta-feature rim cells, so it is the
        // weaker half of the pin.
        assert!(basalt > 0,
                "basalt blob stamps on netherrack terrain");
        assert!(blackstone > 0,
                "blackstone stamps on netherrack terrain");
        assert!(overlay.iter().all(|(&(_, y, _), &rt)| {
                    y <= 127
                        || (rt != dim_rt("minecraft:basalt")
                            && rt != dim_rt("minecraft:blackstone"))
                }),
                "no basalt/blackstone stamp above the roof");
    }

    #[test]
    fn bh_wave5_caller_hardening() {
        use crate::live48::delta::DeltaBlock;
        // Delta overlay protection: earlier decor (ores,
        // debris, glowstone, loot/structure, unknown ids,
        // a previous delta's lava) is Blocked; only plain
        // terrain materials in the overlay read Solid.
        for protected in [
            "minecraft:quartz_ore", "minecraft:nether_gold_ore",
            "minecraft:ancient_debris", "minecraft:glowstone",
            "minecraft:chest", "minecraft:spawner",
            "minecraft:bone_block", "minecraft:fire",
            "minecraft:lava", "minecraft:flowing_lava",
            "minecraft:bedrock",
        ] {
            assert_eq!(
                delta_block_class(Some(protected), true),
                DeltaBlock::Blocked, "overlay {protected}");
            assert!(!delta_may_overwrite_overlay(
                Some(protected)), "overwrite {protected}");
        }
        assert_eq!(delta_block_class(None, true),
                   DeltaBlock::Blocked);
        assert!(!delta_may_overwrite_overlay(None));
        for terrain in [
            "minecraft:basalt", "minecraft:blackstone",
            "minecraft:netherrack", "minecraft:magma",
            "minecraft:gravel",
        ] {
            assert_eq!(delta_block_class(Some(terrain), true),
                       DeltaBlock::Solid, "overlay {terrain}");
            assert!(delta_may_overwrite_overlay(Some(terrain)));
        }
        assert_eq!(delta_block_class(
            Some("minecraft:air"), true), DeltaBlock::Air);
        // Terrain classification is unchanged: Velors's
        // blocked set blocked, other solid terrain solid.
        assert_eq!(delta_block_class(
            Some("minecraft:lava"), false), DeltaBlock::Blocked);
        assert_eq!(delta_block_class(
            Some("minecraft:quartz_ore"), false),
            DeltaBlock::Solid);
        assert_eq!(delta_block_class(
            Some("minecraft:air"), false), DeltaBlock::Air);

        // The local basalt band pin that lived here is
        // deleted with the band itself (replace-blobs
        // lane); `bh_replace_blobs_wired_band_deleted`
        // pins the fallthrough + production caller.

        // Shape guards pass every real live48 cell and
        // reject far/unknown fabrications.
        for active in [false, true] {
            assert!(end_exit_podium_cells(active).iter()
                .all(|&(pos, name)|
                    podium_cell_in_shape(pos, name)),
                "podium active={active}");
        }
        assert!(!podium_cell_in_shape(
            (40, END_EXIT_PORTAL_Y, 0), "minecraft:bedrock"));
        assert!(!podium_cell_in_shape(
            (0, END_EXIT_PORTAL_Y, 0), "minecraft:obsidian"));
        assert!(end_exit_podium_torches().iter()
            .all(|&(pos, facing)|
                podium_torch_allowed(pos, facing)));
        assert!(!podium_torch_allowed(
            (0, END_EXIT_PORTAL_Y + 2, -1), "up"));
        assert!(!podium_torch_allowed(
            (2, END_EXIT_PORTAL_Y + 2, 0), "east"));
        for centre in end_gateway_positions() {
            let cells = end_gateway_cells(centre);
            assert!(cells.iter().all(|&(pos, name)|
                gateway_cell_in_shape(centre, pos, name)),
                "gateway {centre:?}");
            assert!(cells.iter().any(|&(pos, name)|
                pos == centre
                    && name == "minecraft:end_gateway"));
        }
        assert!(!gateway_cell_in_shape(
            (96, 75, 0), (99, 75, 0), "minecraft:bedrock"));
        assert!(!gateway_cell_in_shape(
            (96, 75, 0), (96, 75, 0), "minecraft:obsidian"));
        let spike_cells =
            crate::live48::end_spike::cells_for_seed(
                WORLD_SEED, 0);
        assert!(spike_cells.iter().all(|&(pos, name)|
            spike_cell_allowed(pos, name)));
        assert!(!spike_cell_allowed(
            (42, 200, 0), "minecraft:obsidian"));
        assert!(!spike_cell_allowed(
            (42, 60, 0), "minecraft:chest"));

        // Gateway exit degenerate cases: origin and
        // outer gateways (either sign) return to the
        // spawn platform, never a NaN/ray fallback.
        let gen = Gen::new(WORLD_SEED);
        assert_eq!(end_gateway_exit(&gen, 0, 0),
                   (100.5, 50.0, 0.5));
        assert_eq!(end_gateway_exit(&gen, -1100, 0),
                   (100.5, 50.0, 0.5));

        // Obsidian exact pin, measured from the source
        // cells themselves (no invented range): replay
        // the spike stamp in order, final-map obsidian
        // plus the 25 spawn-platform cells (podium and
        // fresh gateways contribute none, platform and
        // spikes do not overlap) equals the builder's
        // fresh-island obsidian count.
        let mut final_map: HashMap<(i32, i32, i32), &str> =
            HashMap::new();
        for (pos, name) in &spike_cells {
            final_map.insert(*pos, name);
        }
        let spike_obsidian = final_map.values()
            .filter(|&&name| name == "minecraft:obsidian")
            .count();
        let mut overlay = Overlay::default();
        let mut rng = PyRandom::new(1);
        build_end_main_island(&mut overlay, (0, 0, 0, 0),
                              0, 0, &mut rng, &gen);
        let built_obsidian = overlay.values()
            .filter(|&&rt| rt == dim_rt("minecraft:obsidian"))
            .count();
        eprintln!("wave5 obsidian: spike final-map \
                   {spike_obsidian} + platform 25 = built \
                   {built_obsidian}");
        assert_eq!(built_obsidian, spike_obsidian + 25);
    }

    /// Simple-block + chorus-swap lane: nether ground
    /// cover stamps through Velors's `simple_block`
    /// (survival + replaceable decide -- a floating or
    /// in-solid stamp the old unconditional `dim_put`
    /// placed is rejected, a supported one lands
    /// exactly at the origin), and chorus through
    /// `features::velors_chorus_cells_in` places
    /// nothing without end-stone support (the deleted
    /// local registry/adapter's contract; plant/flower
    /// shape on real islands is the existing chorus
    /// asserts' pin, now on the swapped path).
    #[test]
    fn bh_nether_simple_block_and_chorus_swap() {
        let gen = Gen::new(WORLD_SEED);
        // Open cavern column: solid floor, 3 air above.
        let mut site = None;
        'search: for x in -256..256 {
            for z in -256..256 {
                let (floor, ceiling, _, pillar) =
                    nether_column(&gen, x, z);
                if !pillar && floor > NETHER_LAVA_LEVEL
                    && ceiling - floor >= 14
                {
                    site = Some((x, floor, z));
                    break 'search;
                }
            }
        }
        let (x, floor, z) =
            site.expect("open nether cavern column exists");
        let bounds = (x - 2, z - 2, x + 3, z + 3);
        let mut rng = PyRandom::new(7);
        // Supported stamp lands exactly at the origin.
        let mut overlay = Overlay::default();
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 1, z),
            "minecraft:crimson_fungus", &mut rng);
        assert_eq!(
            overlay.get(&(x, floor + 1, z)),
            Some(&dim_rt("minecraft:crimson_fungus")),
            "supported simple_block stamp");
        assert_eq!(overlay.len(), 1);
        // Floating stamp (air below) is rejected by
        // Velors's survival check.
        let mut overlay = Overlay::default();
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 4, z),
            "minecraft:fire", &mut rng);
        assert!(overlay.is_empty(),
                "floating fire rejected {overlay:?}");
        // In-solid stamp is rejected (not replaceable).
        let mut overlay = Overlay::default();
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor, z),
            "minecraft:soul_fire", &mut rng);
        assert!(overlay.is_empty(),
                "in-solid soul fire rejected {overlay:?}");
        // Preserved overlay read (scatter/simple-block
        // property): earlier decor reads as itself, not
        // stone -- a fungus over an overlay roots cell
        // has no sturdy support and stamps nothing, and
        // the roots cell is untouched. (The stone read
        // this replaces stamped the fungus here.)
        let mut overlay = Overlay::default();
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:crimson_roots"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 2, z),
            "minecraft:crimson_fungus", &mut rng);
        assert_eq!(overlay.len(), 1,
                   "fungus on overlay roots rejected                     {overlay:?}");
        assert_eq!(
            overlay.get(&(x, floor + 1, z)),
            Some(&dim_rt("minecraft:crimson_roots")),
            "overlay roots preserved");
        // A named overlay support keeps its identity
        // too: roots over an overlay nylium cell (air
        // terrain below it) still stamp.
        let mut overlay = Overlay::default();
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:crimson_nylium"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 2, z),
            "minecraft:crimson_roots", &mut rng);
        assert_eq!(
            overlay.get(&(x, floor + 2, z)),
            Some(&dim_rt("minecraft:crimson_roots")),
            "roots on overlay nylium stamp");
        assert_eq!(overlay.len(), 2);
        // Overlay read names pinned whole: every
        // non-sturdy decor identity and every named
        // support reads as itself, never stone (stone
        // would invent a sturdy support under decor
        // and lose the named-support survival answer);
        // any other registered overlay id reads as
        // stone/occupied.
        for name in [
            "minecraft:crimson_roots",
            "minecraft:warped_roots",
            "minecraft:nether_sprouts",
            "minecraft:crimson_fungus",
            "minecraft:warped_fungus",
            "minecraft:fire",
            "minecraft:soul_fire",
            "minecraft:weeping_vines",
            "minecraft:twisting_vines",
            "minecraft:brown_mushroom",
            "minecraft:red_mushroom",
            "minecraft:nether_wart",
            "minecraft:lava",
            "minecraft:flowing_lava",
        ] {
            assert_eq!(
                nether_overlay_read_name(dim_rt(name)),
                name, "non-sturdy overlay read {name}");
        }
        for name in [
            "minecraft:crimson_nylium",
            "minecraft:warped_nylium",
            "minecraft:soul_sand",
            "minecraft:soul_soil",
            "minecraft:netherrack",
            "minecraft:magma",
            "minecraft:basalt",
            "minecraft:blackstone",
            "minecraft:glowstone",
            "minecraft:bone_block",
        ] {
            assert_eq!(
                nether_overlay_read_name(dim_rt(name)),
                name, "named overlay support read {name}");
        }
        for name in [
            "minecraft:quartz_ore",
            "minecraft:nether_gold_ore",
            "minecraft:ancient_debris",
        ] {
            assert_eq!(
                nether_overlay_read_name(dim_rt(name)),
                "minecraft:stone",
                "other overlay read {name}");
        }
        // Occupied origin whose preserved read is
        // non-sturdy decor is likewise never
        // overwritten (the glowstone arm below pins
        // the named-support spelling of the same
        // refusal).
        let mut overlay = Overlay::default();
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:crimson_roots"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 1, z),
            "minecraft:crimson_fungus", &mut rng);
        assert_eq!(overlay.len(), 1,
                   "occupied decor origin preserved {overlay:?}");
        assert_eq!(
            overlay.get(&(x, floor + 1, z)),
            Some(&dim_rt("minecraft:crimson_roots")),
            "overlay roots at origin preserved");
        // Occupied origin is never overwritten, whatever
        // the preserved read calls it.
        let mut overlay = Overlay::default();
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:glowstone"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 1, z),
            "minecraft:crimson_fungus", &mut rng);
        assert_eq!(overlay.len(), 1,
                   "occupied origin preserved {overlay:?}");
        assert_eq!(
            overlay.get(&(x, floor + 1, z)),
            Some(&dim_rt("minecraft:glowstone")),
            "overlay glowstone preserved");
        // Bulk far overlay: the direct overlay read
        // (no whole-overlay snapshot map) must answer
        // exactly as the snapshot did however many
        // unrelated decor cells the overlay carries --
        // a supported stamp still lands, a roots
        // support still rejects, and no far cell is
        // touched either way.
        let bulk = |overlay: &mut Overlay| {
            for i in 0..4096 {
                overlay.insert(
                    (x + 1000 + i % 64, 10 + (i / 64) % 64,
                     z + 1000),
                    dim_rt("minecraft:glowstone"));
            }
        };
        let mut overlay = Overlay::default();
        bulk(&mut overlay);
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:crimson_nylium"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 2, z),
            "minecraft:crimson_roots", &mut rng);
        assert_eq!(
            overlay.get(&(x, floor + 2, z)),
            Some(&dim_rt("minecraft:crimson_roots")),
            "roots on overlay nylium stamp over bulk");
        assert_eq!(overlay.len(), 4098);
        let mut overlay = Overlay::default();
        bulk(&mut overlay);
        overlay.insert((x, floor + 1, z),
                       dim_rt("minecraft:crimson_roots"));
        stamp_nether_simple_block(
            &mut overlay, bounds, &gen, (x, floor + 2, z),
            "minecraft:crimson_fungus", &mut rng);
        assert_eq!(overlay.len(), 4097,
                   "fungus on overlay roots rejected over bulk");
        assert_eq!(
            overlay.get(&(x, floor + 1, z)),
            Some(&dim_rt("minecraft:crimson_roots")),
            "overlay roots preserved over bulk");
        // Chorus without end-stone support (void ring
        // column) stamps nothing.
        let mut overlay = Overlay::default();
        chorus_tree(&mut overlay, (490, 290, 510, 310),
                    &gen, 500, 60, 300, &mut rng);
        assert!(overlay.is_empty(),
                "chorus in void rejected {overlay:?}");
    }

    /// End chorus gate lane: `end_decorate`, the only
    /// production chorus caller, routes every attempt
    /// through live48's fail-closed diagnostic gate with
    /// the whole real diagnostic (never Bedrock id 9, never an
    /// inline radius/height proxy): a diagnostic error
    /// skips the attempt, a closed gate skips it, and
    /// only then may `chorus_tree` stamp. Behavioural
    /// arms: chunks inside the gate radius stamp nothing
    /// whatever the variant or column top, and a bounded
    /// far scan prefiltered to highlands-centre chunks
    /// must actually stamp chorus, and an injected
    /// always-error sampler stamps nothing on a chunk
    /// where an injected Highlands sampler does stamp
    /// (diagnostic-error fail-closed, behaviourally --
    /// not only source-pinned below), and a mixed
    /// error-then-Highlands sampler still stamps in
    /// the same bounded scan (the error fails closed
    /// for its attempt only; later positive attempts
    /// recover), and a positive-then-error-then-
    /// positive sampler stamps before the error,
    /// preserves every prefix stamp cell-for-cell,
    /// and adds recovery-only stamps beyond its
    /// positive-then-errors prefix on the same chunk
    /// (mid-sequence error recovery, not only stamps
    /// from before the error), and an injected
    /// Midlands sampler stamps nothing on that same
    /// chunk (the real variant is consumed, never
    /// replaced by a fabricated Highlands), and an
    /// injected Highlands sampler whose erosion is
    /// None / 0.0 / exactly 0.25 / NaN / infinite
    /// stamps nothing there either (finite erosion
    /// strictly > 0.25 is a real conjunct, not
    /// discarded with the variant). An
    /// always-closed gate -- variant never consumed,
    /// diagnostic error
    /// swallowed into a skip, radius/height proxy
    /// mis-set -- passes the empty arm alone and fails
    /// this one; every stamp a chorus plant/flower
    /// within branch reach of the gate radius. Call-site
    /// arm: the bounded `end_decorate` body keeps
    /// exactly one gate call, in diagnostic ->
    /// fail-closed -> gate -> stamp order, so deleting
    /// or bypassing the wiring fails this test even if
    /// generation output happens not to change; both
    /// positive arms (real diagnostic and injected
    /// Highlands) re-run deterministically to the
    /// identical overlay, every stamp clears the exact
    /// 990 radius floor (gate root radius >= 1000,
    /// branch reach |dx|,|dz| <= 7), and no inline
    /// radius/height/erosion/variant proxy or
    /// nondeterministic seed source may return to the
    /// body. Needles
    /// are `concat!`-built so this test's own source
    /// cannot satisfy them.
    #[test]
    fn bh_end_chorus_gate_call_site_pinned() {
        let gen = Gen::new(WORLD_SEED);
        for (cx, cz) in [(0, 0), (-1, -1)] {
            let mut overlay = Overlay::default();
            let bounds = (cx * 16 - 6, cz * 16 - 6,
                          cx * 16 + 22, cz * 16 + 22);
            end_decorate(&mut overlay, bounds, cx, cz,
                         &gen);
            assert!(overlay.is_empty(),
                    "chorus inside gate radius at chunk \
                     ({cx}, {cz}): {overlay:?}");
        }
        // Positive arm: the diagnostic -> gate -> stamp
        // path is live, not always-closed. Scan far
        // chunks (centre past the 1000 gate radius),
        // prefiltered by the same diagnostic to
        // highlands-centre chunks so the scan stays
        // bounded, and stop at the first chunk that
        // stamps. Attempt columns are RNG-chosen inside
        // the chunk, so no single chunk is pinned; the
        // scan range is the pin. Stamps branch at most
        // 7 blocks per axis from a root at radius
        // >= 1000 (`chorus_tree` rejects |dx|,|dz| >= 8,
        // source-pinned below), so displacement is at
        // most sqrt(98) < 9.9 and every stamp radius is
        // > 990.1: the 990 floor is exact, not slack.
        let mut stamped = 0usize;
        let mut stamped_chunk = None;
        'scan: for cx in (64..=160).step_by(2) {
            for cz in (-80..=80).step_by(2) {
                let centre = end_biome_diagnostic(
                    WORLD_SEED, cx * 16 + 8, cz * 16 + 8);
                if !matches!(&centre, Ok(d) if d.biome
                    == crate::biome_params::EndBiome::Highlands)
                {
                    continue;
                }
                let mut overlay = Overlay::default();
                let bounds = (cx * 16 - 6, cz * 16 - 6,
                              cx * 16 + 22, cz * 16 + 22);
                end_decorate(&mut overlay, bounds, cx, cz,
                             &gen);
                for (&(px, _py, pz), &block) in &overlay {
                    assert!(
                        block == dim_rt(
                            "minecraft:chorus_plant")
                        || block == dim_rt(
                            "minecraft:chorus_flower"),
                        "non-chorus end_decorate stamp \
                         at ({px}, {pz})");
                    let r2 = i64::from(px) * i64::from(px)
                        + i64::from(pz) * i64::from(pz);
                    assert!(r2 >= 990 * 990,
                            "chorus inside gate radius \
                             at ({px}, {pz})");
                }
                stamped += overlay.len();
                if stamped > 0 {
                    stamped_chunk =
                        Some((cx, cz, overlay.clone()));
                    break 'scan;
                }
            }
        }
        assert!(stamped > 0,
                "no chorus stamped in bounded highlands \
                 scan: diagnostic/gate path always-closed?");
        // Real-path determinism: re-running the
        // production `end_decorate` (real diagnostic,
        // gate, decor-stream seeding) on the first
        // stamped chunk reproduces the identical
        // overlay -- not only the injected-sampler
        // control below. A time/thread seed, hash-order
        // stamp, or stateful gate would diverge here.
        let (cx, cz, first_overlay) = stamped_chunk
            .expect("first stamped highlands chunk");
        assert!(!first_overlay.is_empty(),
                "first stamped chunk ({cx}, {cz}) empty");
        let mut overlay = Overlay::default();
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        end_decorate(&mut overlay, bounds, cx, cz, &gen);
        assert_eq!(overlay, first_overlay,
                   "real end_decorate not deterministic \
                    on chunk ({cx}, {cz})");
        // Diagnostic-error arm, behaviourally exercised
        // through the sampler seam. Positive control
        // first: an always-Highlands sampler must stamp
        // somewhere in the same bounded far scan, proving
        // the control chunk's attempts would stamp if a
        // variant were fabricated on error. Then an
        // always-error sampler on that same chunk must
        // stamp nothing, and must be consulted for all
        // 16 attempts (per-attempt fail-closed: neither
        // aborting the chunk nor falling through to the
        // gate/stamp).
        let mut control = None;
        'control: for cx in (64..=160).step_by(2) {
            for cz in (-80..=80).step_by(2) {
                let mut overlay = Overlay::default();
                let bounds = (cx * 16 - 6, cz * 16 - 6,
                              cx * 16 + 22, cz * 16 + 22);
                end_decorate_with_sampler(
                    &mut overlay, bounds, cx, cz, &gen,
                    &mut |x, z| {
                        Ok(crate::live48::biome_source::
                            EndBiomeDiagnostic {
                            biome: crate::live48::
                                biome_source::EndBiome::
                                Highlands,
                            quart: [x >> 2, 16, z >> 2],
                            erosion: Some(0.5625),
                            erosion_position:
                                Some([x >> 2, 16, z >> 2]),
                            erosion_samples: 1,
                        })
                    });
                if !overlay.is_empty() {
                    control = Some((cx, cz, overlay));
                    break 'control;
                }
            }
        }
        let (cx, cz, control_overlay) = control.expect(
            "injected-Highlands control stamps in \
             bounded scan");
        // Positive-arm pin on the control chunk itself:
        // re-running the injected-Highlands sampler is
        // deterministic, consults the sampler once per
        // attempt (16), and every stamp is chorus --
        // the exact counterpart of the error/midlands
        // empty arms below on this same chunk, so the
        // three arms differ only in the sampler result.
        let mut sampler_calls = 0usize;
        let mut overlay = Overlay::default();
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        end_decorate_with_sampler(
            &mut overlay, bounds, cx, cz, &gen,
            &mut |x, z| {
                sampler_calls += 1;
                Ok(crate::live48::biome_source::
                    EndBiomeDiagnostic {
                    biome: crate::live48::
                        biome_source::EndBiome::
                        Highlands,
                    quart: [x >> 2, 16, z >> 2],
                    erosion: Some(0.5625),
                    erosion_position:
                        Some([x >> 2, 16, z >> 2]),
                    erosion_samples: 1,
                })
            });
        assert_eq!(sampler_calls, 16,
                   "highlands sampler consulted per \
                    attempt");
        assert!(!overlay.is_empty(),
                "highlands control chunk ({cx}, {cz}) \
                 stamped nothing on re-run");
        for (&(px, _py, pz), &block) in &overlay {
            assert!(
                block == dim_rt("minecraft:chorus_plant")
                || block
                    == dim_rt("minecraft:chorus_flower"),
                "non-chorus highlands stamp at \
                 ({px}, {pz})");
            let r2 = i64::from(px) * i64::from(px)
                + i64::from(pz) * i64::from(pz);
            assert!(r2 >= 990 * 990,
                    "highlands stamp inside gate \
                     radius at ({px}, {pz})");
        }
        assert_eq!(overlay, control_overlay,
                   "highlands positive arm not \
                    deterministic on control chunk \
                    ({cx}, {cz})");
        let mut sampler_calls = 0usize;
        let mut overlay = Overlay::default();
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        end_decorate_with_sampler(
            &mut overlay, bounds, cx, cz, &gen,
            &mut |_x, _z| {
                sampler_calls += 1;
                Err(crate::live48::biome_source::
                    BiomeSourceLaneError::MissingErosion)
            });
        assert_eq!(sampler_calls, 16,
                   "error sampler consulted per attempt");
        assert!(overlay.is_empty(),
                "chorus stamped on diagnostic error at \
                 chunk ({cx}, {cz}): {overlay:?}");
        // Mixed error -> positive arm: a diagnostic
        // error fails closed for its attempt only -- it
        // neither aborts the chunk nor poisons later
        // attempts. Scan the same bounded far range
        // with a sampler that errors on the first
        // attempt, then returns Highlands; the first
        // chunk that stamps proves a later positive
        // attempt still stamps after an error, with
        // all 16 attempts consulted and every stamp
        // chorus past the 990 radius floor. (The
        // always-error arm above proves the error
        // itself stamps nothing; this proves recovery
        // in the same run.)
        let mut mixed = None;
        'mixed: for mx in (64..=160).step_by(2) {
            for mz in (-80..=80).step_by(2) {
                let mut sampler_calls = 0usize;
                let mut overlay = Overlay::default();
                let bounds = (mx * 16 - 6, mz * 16 - 6,
                              mx * 16 + 22, mz * 16 + 22);
                end_decorate_with_sampler(
                    &mut overlay, bounds, mx, mz, &gen,
                    &mut |x, z| {
                        sampler_calls += 1;
                        if sampler_calls == 1 {
                            Err(crate::live48::biome_source::
                                BiomeSourceLaneError::
                                MissingErosion)
                        } else {
                            Ok(crate::live48::biome_source::
                                EndBiomeDiagnostic {
                                biome: crate::live48::
                                    biome_source::EndBiome::
                                    Highlands,
                                quart: [x >> 2, 16, z >> 2],
                                erosion: Some(0.5625),
                                erosion_position:
                                    Some([x >> 2, 16, z >> 2]),
                                erosion_samples: 1,
                            })
                        }
                    });
                if !overlay.is_empty() {
                    mixed = Some((mx, mz, sampler_calls,
                                  overlay));
                    break 'mixed;
                }
            }
        }
        let (mx, mz, mixed_calls, mixed_overlay) =
            mixed.expect(
                "error-then-highlands sampler stamps in \
                 bounded scan: diagnostic error \
                 poisoned later attempts?");
        assert_eq!(mixed_calls, 16,
                   "mixed sampler consulted per attempt \
                    after diagnostic error");
        assert!(!mixed_overlay.is_empty(),
                "mixed error-then-highlands chunk \
                 ({mx}, {mz}) stamped nothing");
        for (&(px, _py, pz), &block) in &mixed_overlay {
            assert!(
                block == dim_rt("minecraft:chorus_plant")
                || block
                    == dim_rt("minecraft:chorus_flower"),
                "non-chorus mixed-arm stamp at \
                 ({px}, {pz})");
            let r2 = i64::from(px) * i64::from(px)
                + i64::from(pz) * i64::from(pz);
            assert!(r2 >= 990 * 990,
                    "mixed-arm stamp inside gate \
                     radius at ({px}, {pz})");
        }
        // Positive -> error -> positive recovery arm:
        // the converse ordering of the mixed arm above.
        // A recovery overlay that merely stamps could
        // have stamped only before the error, so compare
        // against the prefix arm on the same chunk --
        // positive on attempt 1, errors thereafter.
        // Attempts 1-2 are identical in both arms (same
        // decor-stream draws, same sampler results, same
        // chorus rng consumption), so both overlays are
        // in the identical state after the error, and
        // the overlay only ever inserts cells: require
        // the prefix itself to have stamped (a positive
        // stamp before the error, not only recovery
        // stamps), every prefix cell preserved
        // cell-for-cell in the recovery overlay, and
        // strictly more recovery cells -- the
        // recovery-only cells therefore necessarily
        // came from positive attempts after the error.
        // Scan the same bounded far range for the
        // first such
        // chunk; both sampler patterns are recorded and
        // pinned exactly (16 calls, error only where
        // stated), so the ordering itself is asserted,
        // not assumed from the closure shape.
        let mut recovery = None;
        'recovery: for rx in (64..=160).step_by(2) {
            for rz in (-80..=80).step_by(2) {
                let bounds = (rx * 16 - 6, rz * 16 - 6,
                              rx * 16 + 22, rz * 16 + 22);
                let mut prefix_pattern = Vec::new();
                let mut prefix_overlay = Overlay::default();
                end_decorate_with_sampler(
                    &mut prefix_overlay, bounds, rx, rz,
                    &gen,
                    &mut |x, z| {
                        let positive =
                            prefix_pattern.is_empty();
                        prefix_pattern.push(positive);
                        if positive {
                            Ok(crate::live48::biome_source::
                                EndBiomeDiagnostic {
                                biome: crate::live48::
                                    biome_source::EndBiome::
                                    Highlands,
                                quart: [x >> 2, 16, z >> 2],
                                erosion: Some(0.5625),
                                erosion_position:
                                    Some([x >> 2, 16, z >> 2]),
                                erosion_samples: 1,
                            })
                        } else {
                            Err(crate::live48::biome_source::
                                BiomeSourceLaneError::
                                MissingErosion)
                        }
                    });
                let mut recovery_pattern = Vec::new();
                let mut recovery_overlay =
                    Overlay::default();
                end_decorate_with_sampler(
                    &mut recovery_overlay, bounds, rx, rz,
                    &gen,
                    &mut |x, z| {
                        let positive =
                            recovery_pattern.len() != 1;
                        recovery_pattern.push(positive);
                        if positive {
                            Ok(crate::live48::biome_source::
                                EndBiomeDiagnostic {
                                biome: crate::live48::
                                    biome_source::EndBiome::
                                    Highlands,
                                quart: [x >> 2, 16, z >> 2],
                                erosion: Some(0.5625),
                                erosion_position:
                                    Some([x >> 2, 16, z >> 2]),
                                erosion_samples: 1,
                            })
                        } else {
                            Err(crate::live48::biome_source::
                                BiomeSourceLaneError::
                                MissingErosion)
                        }
                    });
                if !prefix_overlay.is_empty()
                    && recovery_overlay.len()
                        > prefix_overlay.len()
                    && prefix_overlay.iter().all(
                        |(pos, block)| {
                            recovery_overlay.get(pos)
                                == Some(block)
                        })
                {
                    recovery = Some((rx, rz, prefix_pattern,
                                     prefix_overlay,
                                     recovery_pattern,
                                     recovery_overlay));
                    break 'recovery;
                }
            }
        }
        let (rx, rz, prefix_pattern, prefix_overlay,
             recovery_pattern, recovery_overlay) =
            recovery.expect(
                "positive-error-positive sampler stamps \
                 before the error, preserves its prefix, \
                 and out-stamps it in bounded scan: \
                 mid-sequence diagnostic error poisoned \
                 later attempts?");
        assert_eq!(prefix_pattern.len(), 16,
                   "prefix sampler consulted per attempt");
        assert!(prefix_pattern[0]
                && prefix_pattern[1..].iter().all(|p| !p),
                "prefix pattern not positive-then-errors: \
                 {prefix_pattern:?}");
        assert_eq!(recovery_pattern.len(), 16,
                   "recovery sampler consulted per \
                    attempt");
        assert!(recovery_pattern[0]
                && !recovery_pattern[1]
                && recovery_pattern[2..].iter()
                    .all(|p| *p),
                "recovery pattern not \
                 positive-error-positive: \
                 {recovery_pattern:?}");
        assert!(recovery_overlay.len()
                    > prefix_overlay.len(),
                "no post-error chorus on chunk \
                 ({rx}, {rz}): recovery {} cells, \
                 prefix {} cells",
                recovery_overlay.len(),
                prefix_overlay.len());
        assert!(!prefix_overlay.is_empty(),
                "no positive chorus stamp before the \
                 error on chunk ({rx}, {rz})");
        for (&(px, py, pz), &block) in &prefix_overlay {
            assert_eq!(
                recovery_overlay.get(&(px, py, pz)),
                Some(&block),
                "prefix stamp at ({px}, {pz}) not \
                 preserved through recovery");
            assert!(
                block == dim_rt("minecraft:chorus_plant")
                || block
                    == dim_rt("minecraft:chorus_flower"),
                "non-chorus prefix-arm stamp at \
                 ({px}, {pz})");
            let r2 = i64::from(px) * i64::from(px)
                + i64::from(pz) * i64::from(pz);
            assert!(r2 >= 990 * 990,
                    "prefix-arm stamp inside gate \
                     radius at ({px}, {pz})");
        }
        // Recovery-only stamps, explicitly: cells the
        // recovery overlay gained over the preserved
        // prefix can only have been stamped by the
        // positive attempts after the error.
        let mut recovery_only = 0usize;
        for (&(px, py, pz), &block) in &recovery_overlay {
            if prefix_overlay
                .contains_key(&(px, py, pz))
            {
                continue;
            }
            recovery_only += 1;
            assert!(
                block == dim_rt("minecraft:chorus_plant")
                || block
                    == dim_rt("minecraft:chorus_flower"),
                "non-chorus recovery-only stamp at \
                 ({px}, {pz})");
            let r2 = i64::from(px) * i64::from(px)
                + i64::from(pz) * i64::from(pz);
            assert!(r2 >= 990 * 990,
                    "recovery-only stamp inside gate \
                     radius at ({px}, {pz})");
        }
        assert!(recovery_only > 0,
                "no recovery-only chorus stamp after \
                 the error on chunk ({rx}, {rz})");
        assert_eq!(recovery_only,
                   recovery_overlay.len()
                       - prefix_overlay.len(),
                   "recovery-only stamps are not exactly \
                    the gain over the preserved prefix \
                    on chunk ({rx}, {rz})");
        for (&(px, _py, pz), &block) in &recovery_overlay {
            assert!(
                block == dim_rt("minecraft:chorus_plant")
                || block
                    == dim_rt("minecraft:chorus_flower"),
                "non-chorus recovery-arm stamp at \
                 ({px}, {pz})");
            let r2 = i64::from(px) * i64::from(px)
                + i64::from(pz) * i64::from(pz);
            assert!(r2 >= 990 * 990,
                    "recovery-arm stamp inside gate \
                     radius at ({px}, {pz})");
        }
        // Non-highlands variant arm, same control chunk:
        // the consumer passes the sampler's whole real
        // diagnostic to the gate, so an Ok(Midlands)
        // diagnostic with passing erosion (0.5625, so only
        // the variant closes the gate) --
        // the same deterministic attempt columns and
        // tops that stamped under Highlands -- stamps
        // nothing and is consulted for all 16 attempts.
        // A consumer that ignored the variant or
        // fabricated Highlands would stamp here exactly
        // as the positive control did.
        let mut sampler_calls = 0usize;
        let mut overlay = Overlay::default();
        end_decorate_with_sampler(
            &mut overlay, bounds, cx, cz, &gen,
            &mut |x, z| {
                sampler_calls += 1;
                Ok(crate::live48::biome_source::
                    EndBiomeDiagnostic {
                    biome: crate::live48::
                        biome_source::EndBiome::
                        Midlands,
                    quart: [x >> 2, 16, z >> 2],
                    erosion: Some(0.5625),
                    erosion_position:
                        Some([x >> 2, 16, z >> 2]),
                    erosion_samples: 1,
                })
            });
        assert_eq!(sampler_calls, 16,
                   "midlands sampler consulted per \
                    attempt");
        assert!(overlay.is_empty(),
                "chorus stamped for midlands variant \
                 at chunk ({cx}, {cz}): {overlay:?}");
        // Bad-erosion highlands arm, same control chunk:
        // Highlands alone does not open the gate -- the
        // deciding erosion must be finite and strictly
        // > 0.25. None / 0.0 (the old fixture pairing) /
        // exactly 0.25 (midlands threshold) / NaN / both
        // infinities each stamp nothing over all 16
        // attempts, where Some(0.5625) above stamped.
        for bad_erosion in [None, Some(0.0), Some(0.25),
                            Some(f32::NAN),
                            Some(f32::INFINITY),
                            Some(f32::NEG_INFINITY)] {
            let mut sampler_calls = 0usize;
            let mut overlay = Overlay::default();
            end_decorate_with_sampler(
                &mut overlay, bounds, cx, cz, &gen,
                &mut |x, z| {
                    sampler_calls += 1;
                    Ok(crate::live48::biome_source::
                        EndBiomeDiagnostic {
                        biome: crate::live48::
                            biome_source::EndBiome::
                            Highlands,
                        quart: [x >> 2, 16, z >> 2],
                        erosion: bad_erosion,
                        erosion_position:
                            Some([x >> 2, 16, z >> 2]),
                        erosion_samples: 1,
                    })
                });
            assert_eq!(sampler_calls, 16,
                       "bad-erosion sampler consulted \
                        per attempt: {bad_erosion:?}");
            assert!(overlay.is_empty(),
                    "chorus stamped for highlands \
                     with erosion {bad_erosion:?} at \
                     chunk ({cx}, {cz}): {overlay:?}");
        }
        const SRC: &str = include_str!("dimensions.rs");
        let start = SRC.find(concat!("fn end_", "decorate("))
            .expect("end_decorate definition");
        let rest = &SRC[start..];
        let end = rest
            .find(concat!("// Dimension ", "structures"))
            .expect("section after end_decorate");
        let body = &rest[..end];
        let diagnostic = body.find(concat!(
            "end_biome_diagnostic_", "for_seed("))
            .expect("diagnostic call in end_decorate");
        let fail_closed = body
            .find(concat!("Err(_) => ", "continue"))
            .expect("diagnostic error fails closed");
        let gate_needle = concat!(
            "live48::biome_source::end_chorus_",
            "gate_diagnostic(");
        let gate = body.find(gate_needle)
            .expect("live48 chorus gate call");
        assert_eq!(body.matches(gate_needle).count(), 1,
                   "exactly one chorus gate call");
        assert!(body[gate..].starts_with(concat!(
            "live48::biome_source::end_chorus_",
            "gate_diagnostic(\n",
            "            &diagnostic, x, z, top)")),
            "gate takes whole diagnostic, x, z, top");
        let stamp_needle = concat!("chorus_", "tree(overlay");
        let stamp = body.find(stamp_needle)
            .expect("chorus stamp in end_decorate");
        assert_eq!(body.matches(stamp_needle).count(), 1,
                   "exactly one chorus stamp call");
        assert!(diagnostic < fail_closed
                && fail_closed < gate && gate < stamp,
                "diagnostic -> fail-closed -> gate \
                 -> stamp order");
        // Positive/error wiring pins: the wrapper
        // delegates once with the real diagnostic at
        // quart Y 16, the body runs 16 attempts, takes
        // the sampler's whole diagnostic, and stamps one
        // block above the column top -- each exactly
        // once, in diagnostic -> attempts -> sampler ->
        // fail-closed -> gate -> stamp order.
        let pos = |needle: &str| {
            body.find(needle).unwrap_or_else(|| {
                panic!("chorus pin anchor {needle}")
            })
        };
        for needle in [
            concat!("end_decorate_with_", "sampler(\n"),
            concat!("gen.seed,\n                    ",
                    "[crate::biome_params::quart_from_block(x), 16,"),
            concat!("for _i in ", "0..16"),
            concat!("match sampler", "(x, z)"),
            concat!("Ok(diagnostic) => ",
                    "diagnostic,"),
            concat!("chorus_tree(overlay, bounds, ",
                    "gen, x, top + 1, z, &mut rng)"),
            concat!("PyRandom::new(seed_", "mix("),
            concat!("SeedPart::Str(\"end_", "decor\")"),
        ] {
            assert_eq!(body.matches(needle).count(), 1,
                       "chorus wiring not single: \
                        {needle}");
        }
        for proxy in ["1000", "hypot", "x * x", "z * z",
                      "x*x", "z*z", "sqrt", "pow",
                      ".abs()", "top <", "top >=",
                      "top >", "top ==", "62", "0.25",
                      "is_finite", "EndBiome::",
                      "bedrock_id", "thread_rng",
                      "SystemTime", "Instant", "rand::"] {
            assert!(!body.contains(proxy),
                    "inline chorus proxy returned: \
                     {proxy}");
        }
        assert_eq!(body.matches("Highlands").count(), 1,
                   "fabricated highlands variant in \
                    end_decorate body");
        assert_eq!(body.matches(concat!(
                       "&", "diagnostic, x, z, top"))
                       .count(), 1,
                   "gate diagnostic not single");
        assert_eq!(body.matches(concat!(
                       "diagnostic", ".biome")).count(), 0,
                   "erosion discarded via variant-only \
                    extraction");
        assert_eq!(body.matches(concat!(
                       "diagnostic", ".erosion")).count(),
                   0,
                   "erosion re-checked inline instead \
                    of by the gate");
        assert!(diagnostic
                    < pos(concat!("for _i in ", "0..16"))
                && pos(concat!("for _i in ", "0..16"))
                    < pos(concat!("match sampler",
                                  "(x, z)"))
                && pos(concat!("match sampler", "(x, z)"))
                    < fail_closed,
                "diagnostic -> attempts -> sampler \
                 -> fail-closed order");
        // Stamp-arm pins: the tree helper calls the
        // Velors feature once over the full build
        // range, its positive arm maps only plant /
        // flower (unknown names skipped) through the
        // body's single stamp, and its error arm logs
        // once and stamps nothing.
        let tree_start = SRC
            .find(concat!("fn chorus_", "tree("))
            .expect("chorus_tree definition");
        assert!(tree_start < start,
                "chorus_tree precedes end_decorate");
        let tree = &SRC[tree_start..start];
        for needle in [
            concat!("velors_chorus_cells_", "in("),
            concat!("(x, y, z), &mut legacy, ",
                    "&read, 0, 255)"),
            concat!("Ok(outcome)", " => {"),
            concat!("\"chorus_plant\" => ",
                    "\"minecraft:chorus_plant\""),
            concat!("\"chorus_flower\" => ",
                    "\"minecraft:chorus_flower\""),
            concat!("_ => ", "continue,"),
            concat!("dim_", "put("),
            concat!("(px as i64 - x as i64)",
                    ".abs() >= 8"),
            concat!("(pz as i64 - z as i64)",
                    ".abs() >= 8"),
            concat!("(px as i64) * (px as i64)\n",
                    "                        + (pz as i64) * (pz as i64)\n",
                    "                        < 990 * 990"),
            concat!("Err(err)", " => {"),
        ] {
            assert_eq!(tree.matches(needle).count(), 1,
                       "chorus stamp wiring not \
                        single: {needle}");
        }
        let err_arm = &tree[tree
            .find(concat!("Err(err)", " => {"))
            .expect("chorus error arm")..];
        assert!(!err_arm.contains(concat!("dim_",
                                          "put(")),
                "chorus error arm stamps");
        assert!(err_arm.contains(concat!(
                    "LOGGED.call_", "once")),
                "chorus error arm logs once");
        assert!(tree.find(concat!("Ok(outcome)",
                                  " => {"))
                    < tree.find(concat!("Err(err)",
                                        " => {")),
                "chorus positive arm before error arm");
        // File-wide production pin: the bounded body
        // above cannot see a second production caller
        // added outside `end_decorate` that stamps
        // chorus without the gate (or a second gate
        // call site with different arguments). The
        // production region is everything before the
        // first test module -- `chorus_tree`,
        // `end_decorate` and its sole production caller
        // `dim_decor` all live there -- and must hold
        // exactly definition + one call for the tree
        // and the decorator, one sampler delegation,
        // and the single diagnostic-gate call. A
        // bypass caller, a duplicated decorator, or a
        // second gate site fails here even if the
        // bounded body is untouched.
        let prod = &SRC[..SRC
            .find(concat!("#[cfg(", "test)]"))
            .expect("first test module")];
        for (needle, want) in [
            (concat!("chorus_", "tree("), 2),
            (concat!("end_", "decorate("), 2),
            (concat!("end_decorate_with_", "sampler("), 1),
            (gate_needle, 1),
        ] {
            assert_eq!(prod.matches(needle).count(), want,
                       "production chorus wiring count: \
                        {needle}");
        }
        // Gate polarity: the single gate call is
        // negated and its closed arm skips the attempt
        // before the stamp, so flipping the condition
        // (stamp only when the gate is closed) fails
        // on source as well as behaviourally.
        assert_eq!(body.matches(concat!(
            "if !crate::live48::biome_source::",
            "end_chorus_gate_diagnostic(")).count(), 1,
            "chorus gate call not negated exactly once");
        assert_eq!(body.matches(concat!(
            "&diagnostic, x, z, top)\n",
            "        {\n",
            "            continue; // chorus only ",
            "in end highlands\n",
            "        }")).count(), 1,
            "closed chorus gate does not skip attempt");
    }

    /// Bedrock-gradient lane: floor/roof bedrock is
    /// Velors's `vertical_gradient` live, and the
    /// Bedrock-calibrated anchors preserve the deleted
    /// hash ladder's distribution -- floor per-layer
    /// .90/.75/.55/.30 at y1..4 (~3.5/col with y0), roof
    /// ~3.0/col total, certain ends y0/y127, certainly
    /// false at y5/y122, deterministic per position.
    /// Bounds are ~15 sigma over 65,536 columns, not
    /// seed-fitted.
    #[test]
    fn bh_nether_bedrock_vertical_gradient() {
        let gen = Gen::new(WORLD_SEED);
        let mut layer = [0u64; 10]; // y0..=4, y122..=126
        let mut roof_top = 0u64;
        let mut cols = 0u64;
        for x in -128..128 {
            for z in -128..128 {
                cols += 1;
                for (i, y) in
                    (0..=4).chain(122..=126).enumerate()
                {
                    if nether_bedrock_at(&gen, x, y, z) {
                        layer[i] += 1;
                    }
                }
                if nether_bedrock_at(&gen, x, 127, z) {
                    roof_top += 1;
                }
            }
        }
        let frac = |n: u64| n as f64 / cols as f64;
        assert_eq!(layer[0], cols, "y0 always bedrock");
        assert_eq!(roof_top, cols, "y127 always bedrock");
        assert_eq!(layer[5], 0, "y122 never bedrock");
        for (i, want) in
            [0.90, 0.75, 0.55, 0.30].iter().enumerate()
        {
            let got = frac(layer[i + 1]);
            assert!((got - want).abs() < 0.02,
                    "floor y{} fraction {got:.3} want {want}",
                    i + 1);
        }
        let floor_per_col: f64 =
            layer[..5].iter().map(|&n| frac(n)).sum();
        assert!((floor_per_col - 3.5).abs() < 0.05,
                "floor bedrock/col {floor_per_col:.3}");
        let roof_per_col: f64 =
            layer[6..].iter().map(|&n| frac(n)).sum::<f64>()
                + 1.0;
        assert!((roof_per_col - 3.0).abs() < 0.05,
                "roof bedrock/col {roof_per_col:.3}");
        assert!(!nether_bedrock_at(&gen, 0, 5, 0));
        assert!(!nether_bedrock_at(&gen, 0, 64, 0));
        // Positional draws: same cell, same answer,
        // regardless of evaluation order/history.
        for (x, y, z) in
            [(3, 1, -7), (-40, 3, 22), (17, 125, 9)]
        {
            assert_eq!(
                nether_bedrock_at(&gen, x, y, z),
                nether_bedrock_at(&gen, x, y, z));
        }
        // Terrain path agrees: y0/y127 read bedrock
        // through the production material function.
        assert_eq!(
            nether_terrain_name(&gen, 5, 0, 5, None),
            "minecraft:bedrock");
        assert_eq!(
            nether_terrain_name(&gen, 5, 127, 5, None),
            "minecraft:bedrock");
    }

    /// Soul-sand lane: BDS
    /// `nether_soul_sand_underground` (12 iterations,
    /// y 0..=32, soulsand_valley only, ore count 12,
    /// may_replace netherrack) runs live in
    /// `nether_decorate` through Velors's ore blob --
    /// it had no implementation before. Pin: a mostly
    /// soul-valley chunk gets soul_sand overlay stamps,
    /// every one over netherrack terrain (the BDS
    /// may_replace set; surface soul sand is terrain,
    /// never overlay, so an overlay stamp is this
    /// feature or nothing) and in the underground band
    /// (origin y <= 32 plus blob reach, asserted
    /// <= 48, not an invented exact reach); a chunk
    /// with no soul-valley column gets none (biome
    /// filter + stream-shift guard). Count printed,
    /// not range-pinned: BDS harvest owns the number.
    #[test]
    fn bh_nether_soul_sand_underground_ore() {
        let gen = Gen::new(WORLD_SEED);
        let mut soul_chunk = None;
        let mut plain_chunk = None;
        'scan: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                let soul_cols = nether_columns(&gen, cx, cz)
                    .iter()
                    .filter(|c| c.2 == BIOME_SOULSAND_VALLEY)
                    .count();
                if soul_chunk.is_none() && soul_cols >= 128 {
                    soul_chunk = Some((cx, cz, soul_cols));
                }
                if plain_chunk.is_none() && soul_cols == 0 {
                    plain_chunk = Some((cx, cz));
                }
                if soul_chunk.is_some() && plain_chunk.is_some() {
                    break 'scan;
                }
            }
        }
        let (cx, cz, soul_cols) =
            soul_chunk.expect("soul-valley chunk in scan range");
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        let mut overlay = Overlay::default();
        nether_decorate(&mut overlay, bounds, cx, cz, &gen);
        let stamps: Vec<(i32, i32, i32)> = overlay.iter()
            .filter(|(_, &rt)| {
                rt == dim_rt("minecraft:soul_sand")
            })
            .map(|(&pos, _)| pos)
            .collect();
        eprintln!("soul-sand chunk ({cx},{cz}) soul_cols \
                   {soul_cols} underground stamps {}",
                  stamps.len());
        assert!(!stamps.is_empty(),
                "soul_sand underground stamps in soul valley");
        for (x, y, z) in &stamps {
            assert!((0..=48).contains(y),
                    "soul stamp y {y} outside underground band");
            assert_eq!(
                nether_terrain_name(&gen, *x, *y, *z, None),
                "minecraft:netherrack",
                "soul stamp at ({x},{y},{z}) not on the \
                 BDS may_replace target");
        }
        let (px, pz) =
            plain_chunk.expect("non-soul chunk in scan range");
        let bounds = (px * 16 - 6, pz * 16 - 6,
                      px * 16 + 22, pz * 16 + 22);
        let mut overlay = Overlay::default();
        nether_decorate(&mut overlay, bounds, px, pz, &gen);
        assert!(overlay.values().all(|&rt| {
                    rt != dim_rt("minecraft:soul_sand")
                }),
                "no soul_sand stamps without a soul-valley \
                 column");
    }

    /// Scatter lane: the gaussian offset draw stays
    /// inside the BDS extents (x/z [-8, 8], y [-4, 4]),
    /// is centred (mean near 0 over 20,000 draws, ~9
    /// sigma), and is deterministic per stream; the
    /// cross-biome stamps land in production decor --
    /// crimson roots in a soul-valley chunk, warped
    /// fungus in a crimson chunk -- each over terrain
    /// air. Chunk search mirrors the soul-sand pin;
    /// several chunks per biome are decorated so one
    /// unlucky origin y cannot flake the pin.
    #[test]
    fn bh_nether_cross_biome_scatter() {
        let mut rng = PyRandom::new(11);
        let (mut sx, mut sy, mut sz) = (0i64, 0i64, 0i64);
        for _ in 0..20_000 {
            let (dx, dy, dz) = nether_scatter_offset(&mut rng);
            assert!((-8..=8).contains(&dx)
                    && (-4..=4).contains(&dy)
                    && (-8..=8).contains(&dz),
                    "scatter offset ({dx},{dy},{dz}) \
                     outside BDS extents");
            sx += dx as i64;
            sy += dy as i64;
            sz += dz as i64;
        }
        assert!(sx.abs() < 1_200 && sz.abs() < 1_200
                && sy.abs() < 600,
                "scatter means drifted: {sx} {sy} {sz}");
        let mut a = PyRandom::new(11);
        let mut b = PyRandom::new(11);
        for _ in 0..64 {
            assert_eq!(nether_scatter_offset(&mut a),
                       nether_scatter_offset(&mut b));
        }
        let gen = Gen::new(WORLD_SEED);
        for (biome, block) in [
            (BIOME_SOULSAND_VALLEY, "minecraft:crimson_roots"),
            (BIOME_CRIMSON_FOREST, "minecraft:warped_fungus"),
        ] {
            let mut found = 0usize;
            let mut decorated = 0usize;
            'scan: for cx in (-128..=128).step_by(4) {
                for cz in (-128..=128).step_by(4) {
                    let cols = nether_columns(&gen, cx, cz)
                        .iter()
                        .filter(|c| c.2 == biome)
                        .count();
                    if cols < 128 {
                        continue;
                    }
                    let bounds = (cx * 16 - 6, cz * 16 - 6,
                                  cx * 16 + 22, cz * 16 + 22);
                    let mut overlay = Overlay::default();
                    nether_decorate(&mut overlay, bounds,
                                    cx, cz, &gen);
                    decorated += 1;
                    for (&(x, y, z), &rt) in &overlay {
                        if rt == dim_rt(block)
                            && nether_biome_at(&gen, x, z)
                                == biome
                        {
                            assert_eq!(
                                nether_terrain_name(
                                    &gen, x, y, z, None),
                                "minecraft:air",
                                "{block} stamp at ({x},{y},{z}) \
                                 not over terrain air");
                            found += 1;
                        }
                    }
                    if decorated >= 12 {
                        break 'scan;
                    }
                }
            }
            eprintln!("scatter {block}: {found} stamps over \
                       {decorated} chunks");
            assert!(decorated > 0,
                    "no chunk with biome {biome} in scan");
            assert!(found > 0,
                    "{block} scatter stamps in biome {biome}");
        }
    }

    /// Home-biome scatter lane: the five BDS forest
    /// ground-cover rules stamp in production decor --
    /// crimson roots/fungus in crimson chunks, warped
    /// roots/sprouts/fungus in warped chunks -- each
    /// over terrain air (may_replace air + Velors
    /// survival), and a chunk with no forest column
    /// gets no sprouts/roots at all (biome filter +
    /// stream-shift guard; sprouts/roots have no other
    /// source, unlike warped fungus which also has the
    /// crimson cross-biome rule). Counts printed per
    /// chunk, not range-pinned: BDS harvest owns the
    /// numbers (module header). Chunk search mirrors
    /// the cross-biome pin.
    #[test]
    fn bh_nether_home_biome_scatter() {
        let gen = Gen::new(WORLD_SEED);
        for (biome, blocks) in [
            (BIOME_CRIMSON_FOREST,
             ["minecraft:crimson_roots",
              "minecraft:crimson_fungus"].as_slice()),
            (BIOME_WARPED_FOREST,
             ["minecraft:warped_roots",
              "minecraft:nether_sprouts",
              "minecraft:warped_fungus"].as_slice()),
        ] {
            let mut found = vec![0usize; blocks.len()];
            let mut decorated = 0usize;
            'scan: for cx in (-128..=128).step_by(4) {
                for cz in (-128..=128).step_by(4) {
                    let cols = nether_columns(&gen, cx, cz)
                        .iter()
                        .filter(|c| c.2 == biome)
                        .count();
                    if cols < 128 {
                        continue;
                    }
                    let bounds = (cx * 16 - 6, cz * 16 - 6,
                                  cx * 16 + 22, cz * 16 + 22);
                    let mut overlay = Overlay::default();
                    nether_decorate(&mut overlay, bounds,
                                    cx, cz, &gen);
                    decorated += 1;
                    for (i, block) in blocks.iter().enumerate() {
                        for (&(x, y, z), &rt) in &overlay {
                            if rt == dim_rt(block)
                                && nether_biome_at(&gen, x, z)
                                    == biome
                            {
                                assert_eq!(
                                    nether_terrain_name(
                                        &gen, x, y, z, None),
                                    "minecraft:air",
                                    "{block} stamp at \
                                     ({x},{y},{z}) not over \
                                     terrain air");
                                found[i] += 1;
                            }
                        }
                    }
                    if decorated >= 12 {
                        break 'scan;
                    }
                }
            }
            assert!(decorated > 0,
                    "no chunk with biome {biome} in scan");
            for (i, block) in blocks.iter().enumerate() {
                eprintln!("home scatter {block}: {} stamps \
                           over {decorated} chunks ({:.1}/chunk)",
                          found[i],
                          found[i] as f64 / decorated as f64);
                assert!(found[i] > 0,
                        "{block} home scatter stamps in \
                         biome {biome}");
            }
        }
        // No forest (or soul-valley, the crimson-roots
        // cross-biome source) column -> no roots/sprouts
        // stamps.
        let mut plain = None;
        'plain: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                let forest = nether_columns(&gen, cx, cz)
                    .iter()
                    .filter(|c| c.2 == BIOME_CRIMSON_FOREST
                                || c.2 == BIOME_WARPED_FOREST
                                || c.2 == BIOME_SOULSAND_VALLEY)
                    .count();
                if forest == 0 {
                    plain = Some((cx, cz));
                    break 'plain;
                }
            }
        }
        let (cx, cz) =
            plain.expect("non-forest chunk in scan range");
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        let mut overlay = Overlay::default();
        nether_decorate(&mut overlay, bounds, cx, cz, &gen);
        for block in ["minecraft:crimson_roots",
                      "minecraft:warped_roots",
                      "minecraft:nether_sprouts"] {
            assert!(overlay.values().all(|&rt| {
                        rt != dim_rt(block)
                    }),
                    "no {block} stamps without a forest \
                     column");
        }
    }

    /// Scatter occupied-origin lane: every
    /// production ground-cover scatter rule
    /// (cross-biome pair + home-biome five, at
    /// their production y ranges) refuses to
    /// overwrite an occupied scatter origin,
    /// whatever earlier decor occupies it -- every
    /// preserved-read identity in
    /// `nether_overlay_read_name` (non-sturdy decor
    /// + named supports), every other overlay
    /// identity earlier nether decor stamps (ores,
    /// fungus stems/hats/shroomlight, structure
    /// cells, bedrock/gravel, which read as
    /// stone), and an air-id overlay cell. Each
    /// rule first proves a live attempt: a bounded
    /// seed scan replicates the scatter draw order
    /// (origin x/y/z, biome gate, gaussian offset)
    /// to predict the single scatter cell, and a
    /// seed is accepted only when the identical
    /// attempt on an empty overlay actually stamps
    /// that cell, so no arm is vacuous
    /// (biome-filtered, support-rejected, or
    /// mispredicted attempts never count). The
    /// identical attempt with the predicted cell
    /// occupied must then leave the overlay exactly
    /// the single occupant cell: no overwrite, no
    /// extra stamp. The occupant == scatter-block
    /// arm is identity by construction; every
    /// other occupant distinguishes overwrite from
    /// preservation.
    #[test]
    fn bh_nether_scatter_occupied_origin_all_decor() {
        let gen = Gen::new(WORLD_SEED);
        // One chunk per scatter biome, at least half
        // its columns that biome (the scatter pins'
        // chunk search).
        let mut chunks = Vec::new();
        for biome in [BIOME_SOULSAND_VALLEY,
                      BIOME_CRIMSON_FOREST,
                      BIOME_WARPED_FOREST] {
            let mut found = None;
            'scan: for cx in (-128..=128).step_by(4) {
                for cz in (-128..=128).step_by(4) {
                    if nether_columns(&gen, cx, cz)
                        .iter()
                        .filter(|c| c.2 == biome)
                        .count() >= 128
                    {
                        found = Some((cx, cz));
                        break 'scan;
                    }
                }
            }
            chunks.push((biome, found.expect(
                "scatter biome chunk in scan range")));
        }
        let chunk_of = |biome: i32| {
            chunks.iter()
                .find(|(b, _)| *b == biome)
                .map(|(_, chunk)| *chunk)
                .expect("scatter biome chunk scanned")
        };
        // Production rules (biome, block, y_lo,
        // y_hi) exactly as `nether_decorate` calls
        // `stamp_nether_scatter`.
        let rules = [
            (BIOME_SOULSAND_VALLEY,
             "minecraft:crimson_roots", 0, 120),
            (BIOME_CRIMSON_FOREST,
             "minecraft:warped_fungus", 33, 120),
            (BIOME_CRIMSON_FOREST,
             "minecraft:crimson_roots", 0, 120),
            (BIOME_CRIMSON_FOREST,
             "minecraft:crimson_fungus", 33, 120),
            (BIOME_WARPED_FOREST,
             "minecraft:warped_roots", 0, 120),
            (BIOME_WARPED_FOREST,
             "minecraft:nether_sprouts", 0, 120),
            (BIOME_WARPED_FOREST,
             "minecraft:warped_fungus", 33, 120),
        ];
        // All decor occupants (doc above): the 14
        // non-sturdy + 10 named-support preserved
        // reads, then the stone-read identities.
        let occupants = [
            "minecraft:crimson_roots",
            "minecraft:warped_roots",
            "minecraft:nether_sprouts",
            "minecraft:crimson_fungus",
            "minecraft:warped_fungus",
            "minecraft:fire",
            "minecraft:soul_fire",
            "minecraft:weeping_vines",
            "minecraft:twisting_vines",
            "minecraft:brown_mushroom",
            "minecraft:red_mushroom",
            "minecraft:nether_wart",
            "minecraft:lava",
            "minecraft:flowing_lava",
            "minecraft:crimson_nylium",
            "minecraft:warped_nylium",
            "minecraft:soul_sand",
            "minecraft:soul_soil",
            "minecraft:netherrack",
            "minecraft:magma",
            "minecraft:basalt",
            "minecraft:blackstone",
            "minecraft:glowstone",
            "minecraft:bone_block",
            "minecraft:quartz_ore",
            "minecraft:nether_gold_ore",
            "minecraft:ancient_debris",
            "minecraft:crimson_stem",
            "minecraft:warped_stem",
            "minecraft:nether_wart_block",
            "minecraft:warped_wart_block",
            "minecraft:shroomlight",
            "minecraft:chest",
            "minecraft:spawner",
            "minecraft:nether_bricks",
            "minecraft:nether_brick_fence",
            "minecraft:nether_brick_stairs",
            "minecraft:bedrock",
            "minecraft:gravel",
            "minecraft:air",
        ];
        for (biome, block, y_lo, y_hi) in rules {
            let (cx, cz) = chunk_of(biome);
            let bounds = (cx * 16 - 6, cz * 16 - 6,
                          cx * 16 + 22, cz * 16 + 22);
            // Bounded seed scan for one proven-live
            // single-cell attempt (doc above).
            let mut live = None;
            for seed in 1..=100_000u64 {
                let mut predict = PyRandom::new(seed);
                let x = cx * 16 + predict.randint(0, 15);
                let y = predict.randint(y_lo, y_hi);
                let z = cz * 16 + predict.randint(0, 15);
                if nether_biome_at(&gen, x, z) != biome {
                    continue;
                }
                let (dx, dy, dz) =
                    nether_scatter_offset(&mut predict);
                let pos = (x + dx, y + dy, z + dz);
                if !(bounds.0 <= pos.0 && pos.0 < bounds.2
                     && bounds.1 <= pos.2
                     && pos.2 < bounds.3
                     && (0..=127).contains(&pos.1))
                {
                    continue;
                }
                // Prefilter to terrain air over a
                // plausible support so the dispatcher
                // trial below runs rarely; the trial
                // is the acceptance proof, not this
                // list.
                if nether_terrain_name(
                       &gen, pos.0, pos.1, pos.2, None)
                       != "minecraft:air"
                    || !matches!(
                        nether_terrain_name(
                            &gen, pos.0, pos.1 - 1,
                            pos.2, None),
                        "minecraft:crimson_nylium"
                        | "minecraft:warped_nylium"
                        | "minecraft:soul_soil"
                        | "minecraft:soul_sand"
                        | "minecraft:netherrack"
                        | "minecraft:magma"
                        | "minecraft:basalt"
                        | "minecraft:blackstone"
                        | "minecraft:gravel")
                {
                    continue;
                }
                let mut overlay = Overlay::default();
                let mut rng = PyRandom::new(seed);
                stamp_nether_scatter(
                    &mut overlay, bounds, &gen, cx, cz,
                    biome, block, 1, y_lo, y_hi, 1,
                    &mut rng);
                if overlay.len() == 1
                    && overlay.contains_key(&pos)
                {
                    live = Some((seed, pos));
                    break;
                }
            }
            let (seed, pos) = live.expect(
                "proven-live scatter attempt in seed                  scan");
            for occupant in occupants {
                let mut overlay = Overlay::default();
                overlay.insert(pos, dim_rt(occupant));
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                stamp_nether_scatter(
                    &mut overlay, bounds, &gen, cx, cz,
                    biome, block, 1, y_lo, y_hi, 1,
                    &mut rng);
                assert_eq!(
                    overlay, before,
                    "{block} scatter overwrote occupied                      origin {pos:?} holding {occupant}                      (biome {biome}, seed {seed})");
            }
        }
    }

    /// BDS attempt-model lane: delta + huge-fungus
    /// attempts are the BDS rules (50 / 8+8 iterations),
    /// not the deleted surface-loop roll gates. Pins
    /// production decor only: delta contents lava
    /// (no other decor pass stamps source lava --
    /// lava falls are flowing_lava, hidden lava is
    /// terrain) reaches basalt-deltas chunks, and
    /// huge-fungus stems reach both forest biomes.
    /// Counts printed per chunk, not range-pinned:
    /// BDS origin diff owns the numbers (module
    /// header). Chunk search mirrors the scatter pins.
    #[test]
    fn bh_nether_bds_delta_fungus_attempts() {
        let gen = Gen::new(WORLD_SEED);
        for (biome, blocks) in [
            (BIOME_BASALT_DELTAS,
             ["minecraft:lava", "minecraft:magma"].as_slice()),
            (BIOME_CRIMSON_FOREST,
             ["minecraft:crimson_stem"].as_slice()),
            (BIOME_WARPED_FOREST,
             ["minecraft:warped_stem"].as_slice()),
        ] {
            let mut found = vec![0usize; blocks.len()];
            let mut decorated = 0usize;
            'scan: for cx in (-128..=128).step_by(4) {
                for cz in (-128..=128).step_by(4) {
                    let cols = nether_columns(&gen, cx, cz)
                        .iter()
                        .filter(|c| c.2 == biome)
                        .count();
                    if cols < 128 {
                        continue;
                    }
                    let bounds = (cx * 16 - 6, cz * 16 - 6,
                                  cx * 16 + 22, cz * 16 + 22);
                    let mut overlay = Overlay::default();
                    nether_decorate(&mut overlay, bounds,
                                    cx, cz, &gen);
                    decorated += 1;
                    for (i, block) in blocks.iter().enumerate() {
                        found[i] += overlay.values()
                            .filter(|&&rt| rt == dim_rt(block))
                            .count();
                    }
                    if decorated >= 12 {
                        break 'scan;
                    }
                }
            }
            assert!(decorated > 0,
                    "no chunk with biome {biome} in scan");
            for (i, block) in blocks.iter().enumerate() {
                eprintln!("bds attempts {block}: {} stamps \
                           over {decorated} chunks ({:.1}/chunk)",
                          found[i],
                          found[i] as f64 / decorated as f64);
            }
            assert!(found[0] > 0,
                    "{} stamps in biome {biome} decor",
                    blocks[0]);
        }
    }

    /// Fossil attempt-model lane: the BDS
    /// `soulsand_valley_fossil_surface_feature` attempt
    /// (1 iteration, scatter 2/6, y [0, 124]) stamps the
    /// local ribcage in a real soul-valley chunk, never
    /// stamps from a non-soul origin, and never
    /// overwrites an occupied overlay cell. Rate assert
    /// is only the sourced scatter cap sanity (mean
    /// <= 200/600 before y/biome rejection), not a
    /// pinned density.
    #[test]
    fn bh_nether_bds_fossil_attempt() {
        let gen = Gen::new(WORLD_SEED);
        let mut chunk = None;
        'scan: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                let cols = nether_columns(&gen, cx, cz);
                if cols.iter()
                    .filter(|c| c.2 == BIOME_SOULSAND_VALLEY)
                    .count() >= 128
                {
                    chunk = Some((cx, cz, cols));
                    break 'scan;
                }
            }
        }
        let (cx, cz, cols) = chunk.expect("soul chunk in scan");
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        let bone = dim_rt("minecraft:bone_block");
        let mut stamped = 0usize;
        for seed in 0..600u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed + 1);
            if stamp_nether_fossil_attempt(
                &mut overlay, bounds, &gen, cx, cz, &cols,
                &mut rng)
            {
                stamped += 1;
                let cells = overlay.values()
                    .filter(|&&rt| rt == bone).count();
                assert!((1..=24).contains(&cells),
                        "ribcage cells {cells}");
            }
        }
        eprintln!("bds fossil: {stamped} stamps / 600 \
                   attempts in soul chunk ({cx}, {cz})");
        assert!(stamped > 0, "fossil never stamped");
        assert!(stamped < 400,
                "scatter 2/6 cap blown: {stamped}/600");
        // Non-soul origin columns never stamp.
        let hell: Vec<NetherColumn> = cols.iter()
            .map(|&(f, c, _, p)| (f, c, BIOME_HELL, p))
            .collect();
        for seed in 0..50u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed + 1);
            assert!(!stamp_nether_fossil_attempt(
                &mut overlay, bounds, &gen, cx, cz, &hell,
                &mut rng));
            assert!(overlay.is_empty());
        }
        // Biome-gate pin: the overworld fossil biomes
        // desert/desert_hills/swamp are exactly [2, 6, 17]
        // (mangrove_swamp 191 excluded), and none of them
        // -- mangrove included -- satisfies this NETHER
        // fossil gate, which is soulsand_valley (178)
        // only (positive case proven above). Widening the
        // gate to the overworld fossil set, or to
        // mangrove, fails here.
        let overworld_fossil_biomes = [2, 6, 17];
        assert!(!overworld_fossil_biomes.contains(&191),
                "mangrove_swamp excluded from fossil set");
        assert!(!overworld_fossil_biomes
                    .contains(&BIOME_SOULSAND_VALLEY));
        for (biome, name) in [
            (2, "desert"), (6, "swamp"),
            (17, "desert_hills"), (191, "mangrove_swamp"),
        ] {
            assert_ne!(biome, BIOME_SOULSAND_VALLEY,
                       "{name} is not the nether gate");
            let foreign: Vec<NetherColumn> = cols.iter()
                .map(|&(f, c, _, p)| (f, c, biome, p))
                .collect();
            for seed in 0..200u64 {
                let mut overlay = Overlay::default();
                let mut rng = PyRandom::new(seed + 1);
                assert!(!stamp_nether_fossil_attempt(
                    &mut overlay, bounds, &gen, cx, cz,
                    &foreign, &mut rng),
                    "{name} ({biome}) stamped nether fossil");
                assert!(overlay.is_empty(),
                        "{name} ({biome}) left overlay cells");
            }
        }
        // Occupied overlay is never overwritten.
        let quartz = dim_rt("minecraft:quartz_ore");
        let mut overlay = Overlay::default();
        for x in cx * 16 - 6..cx * 16 + 22 {
            for y in 0..128 {
                for z in cz * 16 - 6..cz * 16 + 22 {
                    overlay.insert((x, y, z), quartz);
                }
            }
        }
        for seed in 0..50u64 {
            let mut rng = PyRandom::new(seed + 1);
            assert!(!stamp_nether_fossil_attempt(
                &mut overlay, bounds, &gen, cx, cz, &cols,
                &mut rng));
        }
        assert!(overlay.values().all(|&rt| rt == quartz));
    }

    /// Column state renames (basalt/vine support
    /// section): vine `age` lands on the Bedrock
    /// `*_vines_age` int state for short AND
    /// `minecraft:`-prefixed cell names (a prefixed
    /// name must not leak Java `age`), pillar `axis`
    /// lands on `pillar_axis` as a string state, and
    /// unrelated keys/values pass through untouched.
    #[test]
    fn bh_nether_column_cell_state_renames() {
        let aged = |name: &str, key: &str| {
            column_cell_states(name, &[("age", "24")])
                == vec![(key.to_string(),
                          StateValue::Int(24))]
        };
        assert!(aged("weeping_vines",
                     "weeping_vines_age"));
        assert!(aged("weeping_vines_plant",
                     "weeping_vines_age"));
        assert!(aged("minecraft:weeping_vines",
                     "weeping_vines_age"));
        assert!(aged("minecraft:weeping_vines_plant",
                     "weeping_vines_age"));
        assert!(aged("twisting_vines",
                     "twisting_vines_age"));
        assert!(aged("twisting_vines_plant",
                     "twisting_vines_age"));
        assert!(aged("minecraft:twisting_vines",
                     "twisting_vines_age"));
        assert!(aged("minecraft:twisting_vines_plant",
                     "twisting_vines_age"));
        assert_eq!(
            column_cell_states("basalt",
                               &[("axis", "y")]),
            vec![("pillar_axis".to_string(),
                  StateValue::Str("y".to_string()))]);
        assert_eq!(
            column_cell_states("minecraft:basalt",
                               &[("axis", "x")]),
            vec![("pillar_axis".to_string(),
                  StateValue::Str("x".to_string()))]);
        assert_eq!(
            column_cell_states("basalt",
                               &[("other", "3")]),
            vec![("other".to_string(),
                  StateValue::Int(3))]);
        // Fungus stem axis + hat-vine age shapes, and
        // multi-property order preservation.
        assert_eq!(
            column_cell_states("crimson_stem",
                               &[("axis", "y")]),
            vec![("pillar_axis".to_string(),
                  StateValue::Str("y".to_string()))]);
        assert_eq!(
            column_cell_states(
                "weeping_vines",
                &[("age", "25"), ("other", "x")]),
            vec![("weeping_vines_age".to_string(),
                  StateValue::Int(25)),
                 ("other".to_string(),
                  StateValue::Str("x".to_string()))]);
        // Prefixed plant forms collapse like the short
        // forms; no Java plant id leaks to Bedrock.
        assert_eq!(column_bedrock_name(
                       "weeping_vines_plant"),
                   "minecraft:weeping_vines");
        assert_eq!(column_bedrock_name(
                       "minecraft:weeping_vines_plant"),
                   "minecraft:weeping_vines");
        assert_eq!(column_bedrock_name("twisting_vines"),
                   "minecraft:twisting_vines");
        assert_eq!(column_bedrock_name(
                       "twisting_vines_plant"),
                   "minecraft:twisting_vines");
        assert_eq!(column_bedrock_name(
                       "minecraft:twisting_vines_plant"),
                   "minecraft:twisting_vines");
        // Prefixed rename is property-preserving:
        // sibling properties keep order and value
        // type, only `age` is renamed (never dropped
        // or leaked as the Java key), wherever it
        // sits in the property list.
        assert_eq!(
            column_cell_states(
                "minecraft:weeping_vines",
                &[("other", "x"), ("age", "7"),
                  ("count", "3")]),
            vec![("other".to_string(),
                  StateValue::Str("x".to_string())),
                 ("weeping_vines_age".to_string(),
                  StateValue::Int(7)),
                 ("count".to_string(),
                  StateValue::Int(3))]);
        assert_eq!(
            column_cell_states(
                "minecraft:twisting_vines_plant",
                &[("age", "7"), ("other", "x")]),
            vec![("twisting_vines_age".to_string(),
                  StateValue::Int(7)),
                 ("other".to_string(),
                  StateValue::Str("x".to_string()))]);
        // Property-preserving stamp: every prefixed
        // vine/plant cell stamped through the same
        // name+states pair the column/fungus stamps
        // use lands on the aged Bedrock runtime id,
        // not the age-0 default.
        for (cell, bedrock, key) in [
            ("minecraft:weeping_vines",
             "minecraft:weeping_vines",
             "weeping_vines_age"),
            ("minecraft:weeping_vines_plant",
             "minecraft:weeping_vines",
             "weeping_vines_age"),
            ("minecraft:twisting_vines",
             "minecraft:twisting_vines",
             "twisting_vines_age"),
            ("minecraft:twisting_vines_plant",
             "minecraft:twisting_vines",
             "twisting_vines_age"),
        ] {
            let mut overlay = Overlay::default();
            dim_put_states(
                &mut overlay, (-1, -1, 2, 2), 0, 64, 0,
                &column_bedrock_name(cell),
                &column_cell_states(
                    cell, &[("age", "24")]));
            let aged_rt = registry().runtime_id(
                bedrock,
                &[(key.to_string(),
                   StateValue::Int(24))]);
            assert_eq!(overlay.get(&(0, 64, 0)),
                       Some(&aged_rt), "{cell} stamp");
            assert_ne!(aged_rt, dim_rt(bedrock),
                       "{key} 24 must not collapse \
                        to the default state");
        }
        // All four prefixed forms, not just the two
        // sibling cases above: siblings keep order
        // and types around the renamed age (age
        // first, middle and last), the prefixed tip
        // forms keep their Bedrock id, and a stamp
        // carrying those siblings still lands on
        // the aged runtime id, not the default.
        for (cell, bedrock, key) in [
            ("minecraft:weeping_vines",
             "minecraft:weeping_vines",
             "weeping_vines_age"),
            ("minecraft:weeping_vines_plant",
             "minecraft:weeping_vines",
             "weeping_vines_age"),
            ("minecraft:twisting_vines",
             "minecraft:twisting_vines",
             "twisting_vines_age"),
            ("minecraft:twisting_vines_plant",
             "minecraft:twisting_vines",
             "twisting_vines_age"),
        ] {
            assert_eq!(column_bedrock_name(cell),
                       bedrock, "{cell} bedrock name");
            let aged = || (key.to_string(),
                           StateValue::Int(24));
            let other = || ("other".to_string(),
                            StateValue::Str(
                                "x".to_string()));
            let count = || ("count".to_string(),
                            StateValue::Int(3));
            for (props, want) in [
                ([("age", "24"), ("other", "x"),
                  ("count", "3")],
                 vec![aged(), other(), count()]),
                ([("other", "x"), ("age", "24"),
                  ("count", "3")],
                 vec![other(), aged(), count()]),
                ([("other", "x"), ("count", "3"),
                  ("age", "24")],
                 vec![other(), count(), aged()]),
            ] {
                assert_eq!(
                    column_cell_states(cell, &props),
                    want,
                    "{cell} sibling order {props:?}");
            }
            let mut overlay = Overlay::default();
            dim_put_states(
                &mut overlay, (-1, -1, 2, 2), 0, 64, 0,
                &column_bedrock_name(cell),
                &column_cell_states(
                    cell, &[("other", "x"),
                            ("age", "24"),
                            ("count", "3")]));
            let aged_rt = registry().runtime_id(
                bedrock, &[aged()]);
            assert_eq!(overlay.get(&(0, 64, 0)),
                       Some(&aged_rt),
                       "{cell} sibling stamp");
            assert_ne!(aged_rt, dim_rt(bedrock),
                       "{key} 24 with siblings must \
                        not collapse to default");
        }
    }

    /// Vine stamp property preservation (integrator
    /// pin): the helper-level renames above are not
    /// enough -- the two production vine stamps
    /// themselves must carry cell properties to the
    /// overlay, never collapse through name-only
    /// `dim_put` to the default state. Twisting's
    /// preset currently emits no properties, so its
    /// preservation is source-pinned (the stamp must
    /// pass `cell.properties` through
    /// `column_cell_states`); weeping's drawn tip
    /// age is pinned behaviourally in a real air
    /// run (bodies age 0, last kept cell the aged
    /// tip 23..=25, never the default).
    #[test]
    fn bh_nether_vine_stamps_preserve_properties() {
        const SRC: &str = include_str!("dimensions.rs");
        let slice = |from: &str, to: &str| -> &'static str {
            let start = SRC.find(from)
                .unwrap_or_else(|| panic!("{from}"));
            let rest = &SRC[start..];
            let end = rest.find(to)
                .unwrap_or_else(|| panic!("{to}"));
            &rest[..end]
        };
        let compact = |s: &str| -> String {
            s.chars()
                .filter(|c| !c.is_whitespace())
                .collect()
        };
        let weeping = compact(slice(
            concat!("fn weeping_vine_", "strand("),
            "/// Twisting-vine column growing up"));
        let twisting = compact(slice(
            concat!("fn twisting_vine_", "column("),
            "/// Overlay cells a delta may replace"));
        for (name, body) in
            [("weeping", &weeping), ("twisting", &twisting)]
        {
            assert_eq!(
                body.matches(concat!(
                    "dim_put_", "states(")).count(),
                1, "{name} stamp owner");
            assert_eq!(
                body.matches(concat!("dim_", "put("))
                    .count(),
                0,
                "{name} stamp must not drop properties \
                 through name-only dim_put");
        }
        // Twisting: every preset property (age
        // included, should the preset grow one)
        // flows name + properties -> Bedrock states.
        assert!(twisting.contains(concat!(
            "&column_bedrock_name(cell.name),",
            "&column_cell_states(",
            "cell.name,&cell.properties)")),
            "twisting stamp drops cell properties");
        // Weeping: the validated drawn tip age is
        // the stamped state; body cells explicit
        // age 0, last kept cell promoted to tip.
        assert!(weeping.contains(
            "[(\"age\",age)]=>age.parse::<i64>().ok()"),
            "weeping tip age not validated");
        assert!(weeping.contains(
            "letage=ifi+1==kept{tip_age}else{0};"),
            "weeping last kept cell is aged tip");
        assert!(weeping.contains(concat!(
            "&[(\"weeping_vines_age\".to_string(),",
            "StateValue::Int(age))]")),
            "weeping stamp drops tip age");

        // Behavioural: both stamps in one real open
        // cavern column (air verified both ways, so
        // neither clip can shorten the stamp).
        let gen = Gen::new(WORLD_SEED);
        let mut site = None;
        'search: for x in -256..256 {
            for z in -256..256 {
                let (floor, ceiling, _, pillar) =
                    nether_column(&gen, x, z);
                if !pillar
                    && floor > NETHER_LAVA_LEVEL
                    && ceiling - floor >= 14
                    && (1..=11).all(|d| {
                        nether_terrain_name(
                            &gen, x, ceiling - d, z, None)
                            == "minecraft:air"
                    })
                    && (1..=9).all(|d| {
                        nether_terrain_name(
                            &gen, x, floor + d, z, None)
                            == "minecraft:air"
                    })
                {
                    site = Some((x, floor, ceiling, z));
                    break 'search;
                }
            }
        }
        let (x, floor, ceiling, z) =
            site.expect("open nether cavern column");
        let bounds = (x - 2, z - 2, x + 3, z + 3);
        let aged_rt = |block: &str, key: &str, age: i64| {
            registry().runtime_id(
                block,
                &[(key.to_string(),
                   StateValue::Int(age))])
        };
        let body_rt = aged_rt(
            "minecraft:weeping_vines",
            "weeping_vines_age", 0);
        let tip_rts: Vec<i32> = (23..=25)
            .map(|age| {
                aged_rt("minecraft:weeping_vines",
                        "weeping_vines_age", age)
            })
            .collect();
        assert!(tip_rts.iter().all(|rt| {
            *rt != body_rt
                && *rt != dim_rt("minecraft:weeping_vines")
        }), "aged tip must not collapse to default");
        let (mut bodies, mut tips) = (0usize, 0usize);
        for seed in 1..=32u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed);
            weeping_vine_strand(
                &mut overlay, bounds, &gen, x, ceiling,
                z, floor + 2,
                Some("minecraft:nether_wart_block"),
                &mut rng);
            let len = overlay.len() as i32;
            assert!((2..=11).contains(&len),
                    "seed {seed} strand len {len}");
            for dy in 0..len {
                let rt = overlay
                    .get(&(x, ceiling - 1 - dy, z))
                    .copied()
                    .unwrap_or_else(|| {
                        panic!("seed {seed} strand gap \
                                at dy {dy}")
                    });
                if dy + 1 == len {
                    assert!(tip_rts.contains(&rt),
                            "seed {seed} tip rt {rt} \
                             not age 23..=25");
                    tips += 1;
                } else {
                    assert_eq!(rt, body_rt,
                               "seed {seed} body dy \
                                {dy} not age 0");
                    bodies += 1;
                }
            }
        }
        assert_eq!(tips, 32, "every strand aged tip");
        assert!(bodies > 0,
                "no weeping body; pin vacuous");
        // Twisting stamps contiguous 1..=8 from the
        // floor; every cell is the twisting id at
        // the default or an aged state (the preset
        // carries no property today, so the source
        // pin above owns preservation).
        let mut twisting_rts: Vec<i32> =
            vec![dim_rt("minecraft:twisting_vines")];
        twisting_rts.extend((0..=25).map(|age| {
            aged_rt("minecraft:twisting_vines",
                    "twisting_vines_age", age)
        }));
        for seed in 1..=32u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed);
            twisting_vine_column(
                &mut overlay, bounds, &gen, x, floor,
                z, ceiling, &mut rng);
            let len = overlay.len() as i32;
            assert!((1..=8).contains(&len),
                    "seed {seed} twisting len {len}");
            for dy in 0..len {
                let rt = overlay
                    .get(&(x, floor + 1 + dy, z))
                    .copied()
                    .unwrap_or_else(|| {
                        panic!("seed {seed} twisting \
                                gap at dy {dy}")
                    });
                assert_eq!(
                    registry().by_hash.get(&rt)
                        .map(|(name, _)| name.as_str()),
                    Some("minecraft:twisting_vines"),
                    "seed {seed} twisting dy {dy}");
                assert!(twisting_rts.contains(&rt),
                        "seed {seed} twisting rt {rt}");
            }
        }
    }

    /// Vine/pillar attempt-model lane: the BDS
    /// weeping/twisting vine-cluster and basalt-pillar
    /// rules (10 / 5 / Math.Random(10, 20) iterations)
    /// stamp their Velors `block_column` shapes in a
    /// real chunk of each home biome, never stamp from
    /// a non-home origin column, and never overwrite
    /// an occupied overlay cell (the pillar's old
    /// unconditional stamp is gone). Counts printed
    /// per chunk, not range-pinned beyond the sourced
    /// iteration caps: the BDS origin diff owns the
    /// density (module header).
    #[test]
    fn bh_nether_bds_vine_pillar_attempts() {
        let gen = Gen::new(WORLD_SEED);
        for (biome, block, cap) in [
            (BIOME_CRIMSON_FOREST,
             "minecraft:weeping_vines", 10usize),
            (BIOME_WARPED_FOREST,
             "minecraft:twisting_vines", 5),
            (BIOME_SOULSAND_VALLEY, "minecraft:basalt", 20),
        ] {
            let mut chunk = None;
            'scan: for cx in (-128..=128).step_by(4) {
                for cz in (-128..=128).step_by(4) {
                    let cols = nether_columns(&gen, cx, cz);
                    if cols.iter()
                        .filter(|c| c.2 == biome)
                        .count() >= 128
                    {
                        chunk = Some((cx, cz, cols));
                        break 'scan;
                    }
                }
            }
            let (cx, cz, cols) =
                chunk.expect("biome chunk in scan");
            let bounds = (cx * 16 - 6, cz * 16 - 6,
                          cx * 16 + 22, cz * 16 + 22);
            let mut stamped = 0usize;
            let mut cells = 0usize;
            for seed in 0..200u64 {
                let mut overlay = Overlay::default();
                let mut rng = PyRandom::new(seed + 1);
                let n = stamp_nether_vine_pillar_attempts(
                    &mut overlay, bounds, &gen, cx, cz,
                    &cols, biome, &mut rng);
                assert!(n <= cap,
                        "{block} stamped attempts {n} > \
                         BDS iteration cap {cap}");
                stamped += n;
                for (&(x, y, z), &v) in &overlay {
                    // Name, not default runtime id: the
                    // weeping tip carries its drawn
                    // `weeping_vines_age` state.
                    assert_eq!(
                        registry().by_hash.get(&v)
                            .map(|(name, _)| name.as_str()),
                        Some(block),
                        "only {block} stamps here");
                    assert!((0..=127).contains(&y),
                            "{block} y {y} out of nether");
                    // Basalt pillar air-only per-cell
                    // clip: never into terrain
                    // solid/lava (columns pin below
                    // asserts the same for clusters).
                    if block == "minecraft:basalt" {
                        assert_eq!(
                            nether_terrain_name(
                                &gen, x, y, z, None),
                            "minecraft:air",
                            "basalt pillar stamp \
                             ({x},{y},{z}) not air");
                    }
                    assert!((cx * 16..cx * 16 + 16)
                                .contains(&x)
                            && (cz * 16..cz * 16 + 16)
                                .contains(&z),
                            "{block} stamp ({x},{y},{z}) \
                             outside origin chunk");
                    cells += 1;
                }
            }
            eprintln!("bds vine/pillar {block}: {stamped} \
                       stamped attempts, {cells} cells / \
                       200 chunks ({:.1} cells/chunk) in \
                       biome {biome} chunk ({cx}, {cz})",
                      cells as f64 / 200.0);
            assert!(stamped > 0, "{block} never stamped");
            assert!(cells > 0, "{block} stamped no cells");
            // Non-home origin columns never stamp.
            let hell: Vec<NetherColumn> = cols.iter()
                .map(|&(f, c, _, p)| (f, c, BIOME_HELL, p))
                .collect();
            for seed in 0..50u64 {
                let mut overlay = Overlay::default();
                let mut rng = PyRandom::new(seed + 1);
                assert_eq!(
                    stamp_nether_vine_pillar_attempts(
                        &mut overlay, bounds, &gen, cx, cz,
                        &hell, biome, &mut rng),
                    0);
                assert!(overlay.is_empty());
            }
            // Occupied overlay is never overwritten.
            let quartz = dim_rt("minecraft:quartz_ore");
            let mut overlay = Overlay::default();
            for x in cx * 16 - 6..cx * 16 + 22 {
                for y in 0..128 {
                    for z in cz * 16 - 6..cz * 16 + 22 {
                        overlay.insert((x, y, z), quartz);
                    }
                }
            }
            for seed in 0..50u64 {
                let mut rng = PyRandom::new(seed + 1);
                assert_eq!(
                    stamp_nether_vine_pillar_attempts(
                        &mut overlay, bounds, &gen, cx, cz,
                        &cols, biome, &mut rng),
                    0,
                    "{block} stamped over occupied overlay");
            }
            assert!(overlay.values().all(|&v| v == quartz));
        }
    }

    /// Weeping-vine ceiling support gate
    /// (block_column lane): crimson attempts whose
    /// ceiling cell cannot support a strand --
    /// occupied overlay fire / crimson roots, or an
    /// unknown runtime id (None, fail-closed) --
    /// stamp nothing, leave the overlay untouched,
    /// and draw no goal rolls (only the 10 BDS
    /// attempt draws consume RNG; the labelled
    /// shift). A nether-wart-block hat ceiling
    /// passes the gate and the goal roll is drawn.
    /// Crafted all-crimson columns (floor 32,
    /// ceiling 120) so most drawn y reach the gate;
    /// the overlay ceiling name is what the gate
    /// reads here (terrain fallback is the same
    /// shape as the twisting/basalt gates above).
    #[test]
    fn bh_nether_weeping_vines_ceiling_support_gate() {
        let gen = Gen::new(WORLD_SEED);
        let cols: Vec<NetherColumn> = vec![
            (32, 120, BIOME_CRIMSON_FOREST, false); 256];
        let bounds = (-6, -6, 22, 22);
        // Reference RNG state after only the attempt
        // draws (x, y, z per iteration), as the next
        // draw: a gate reject must match it exactly.
        let attempt_only_next = |seed: u64| {
            let mut rng = PyRandom::new(seed);
            for _ in 0..10 {
                rng.randint(0, 15);
                rng.randint(0, 124);
                rng.randint(0, 15);
            }
            rng.randint(0, 1_000_000)
        };
        let ceiling_overlay = |rt: i32| {
            let mut overlay = Overlay::default();
            for x in 0..16 {
                for z in 0..16 {
                    overlay.insert((x, 120, z), rt);
                }
            }
            overlay
        };
        // Known-name rejects pin their registry name
        // first, so a hash-fallback id cannot pass
        // this off as the unknown-id case.
        for name in ["minecraft:fire",
                     "minecraft:crimson_roots",
                     "minecraft:nether_wart_block"] {
            assert_eq!(
                registry().by_hash.get(&dim_rt(name))
                    .map(|(n, _)| n.as_str()),
                Some(name), "{name} registry name");
        }
        let unknown_rt = (i32::MIN..)
            .find(|rt| {
                registry().by_hash.get(rt).is_none()
            })
            .expect("an unregistered runtime id");
        for ceiling_rt in [dim_rt("minecraft:fire"),
                           dim_rt("minecraft:crimson_roots"),
                           unknown_rt] {
            for seed in 1..=50u64 {
                let mut overlay = ceiling_overlay(ceiling_rt);
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                assert_eq!(
                    stamp_nether_vine_pillar_attempts(
                        &mut overlay, bounds, &gen, 0, 0,
                        &cols, BIOME_CRIMSON_FOREST,
                        &mut rng),
                    0,
                    "ceiling rt {ceiling_rt} seed {seed} \
                     stamped despite support gate");
                assert_eq!(overlay, before,
                    "ceiling rt {ceiling_rt} seed {seed} \
                     overlay changed on gate reject");
                assert_eq!(
                    rng.randint(0, 1_000_000),
                    attempt_only_next(seed),
                    "ceiling rt {ceiling_rt} seed {seed} \
                     drew a goal roll on gate reject");
            }
        }
        // Positive control: wart-block hat ceiling
        // passes, so reached attempts draw the goal
        // roll (RNG diverges from attempt-only) and
        // any stamped cell is a weeping vine below
        // the ceiling.
        let mut drew_goal = false;
        for seed in 1..=50u64 {
            let mut overlay = ceiling_overlay(
                dim_rt("minecraft:nether_wart_block"));
            let mut rng = PyRandom::new(seed);
            stamp_nether_vine_pillar_attempts(
                &mut overlay, bounds, &gen, 0, 0, &cols,
                BIOME_CRIMSON_FOREST, &mut rng);
            if rng.randint(0, 1_000_000)
                != attempt_only_next(seed)
            {
                drew_goal = true;
            }
            for (&(x, y, z), &v) in &overlay {
                if y == 120 {
                    continue;
                }
                assert!(y < 120, "stamp above ceiling");
                assert_eq!(
                    registry().by_hash.get(&v)
                        .map(|(name, _)| name.as_str()),
                    Some("minecraft:weeping_vines"),
                    "only weeping vines stamp at \
                     ({x},{y},{z})");
            }
        }
        assert!(drew_goal,
            "wart-hat ceiling never passed the gate");
        // Direct strand pin: gate before goal roll
        // at the strand itself -- every rejected
        // ceiling (None fail-closed; air / fire /
        // roots / twisting vines / stone / lava
        // materials; empty, malformed and
        // foreign-namespace spellings of an
        // otherwise valid hat material) stamps
        // nothing, leaves a sentinel overlay
        // byte-identical, and consumes zero RNG
        // at ANY stream position: after a
        // seed-varying pre-advance, three repeated
        // rejects leave the next eight draws
        // identical to a reference RNG advanced
        // the same way and never handed to the
        // strand (no goal 1..=5 roll, no 1/7
        // doubling roll, no legacy seed, on any
        // of the three calls). A fresh-RNG /
        // single-draw pin could miss a draw that
        // only fires mid-stream or hide behind a
        // one-value coincidence; the sequence
        // cannot.
        for ceiling_name in [None,
                             Some("minecraft:air"),
                             Some("minecraft:fire"),
                             Some("minecraft:crimson_roots"),
                             Some("minecraft:twisting_vines"),
                             Some("minecraft:stone"),
                             Some("minecraft:lava"),
                             Some(""),
                             Some("minecraft:"),
                             Some("custom:nether_wart_block"),
                             Some(" minecraft:nether_wart_block")]
        {
            for seed in 1..=50u64 {
                let x = (seed % 16) as i32;
                let z = ((seed / 16) % 16) as i32;
                let mut overlay = Overlay::default();
                // Sentinels in the strand column and
                // beside it: a reject must not stamp,
                // clear or overwrite any of them.
                for y in [118, 119, 120] {
                    overlay.insert(
                        (x, y, z),
                        dim_rt("minecraft:quartz_ore"));
                }
                overlay.insert(
                    (x + 1, 119, z),
                    dim_rt("minecraft:fire"));
                let before = overlay.clone();
                let advance = |rng: &mut PyRandom| {
                    for i in 0..(seed % 7) {
                        rng.randint(0, 15 + i as i32);
                    }
                    rng.randint(0, 1_000_000)
                };
                let mut rng = PyRandom::new(seed);
                let mut reference = PyRandom::new(seed);
                assert_eq!(advance(&mut rng),
                           advance(&mut reference),
                           "seed {seed} pre-advance");
                for _ in 0..3 {
                    weeping_vine_strand(
                        &mut overlay, bounds, &gen, x,
                        120, z, 34, ceiling_name,
                        &mut rng);
                }
                assert_eq!(overlay, before,
                    "ceiling {ceiling_name:?} seed {seed} \
                     overlay changed on strand reject");
                for (lo, hi) in [(0, 1_000_000), (1, 5),
                                 (0, 6), (0, 15),
                                 (0, 124), (0, 1_000_000),
                                 (1, 5), (0, 6)] {
                    assert_eq!(
                        rng.randint(lo, hi),
                        reference.randint(lo, hi),
                        "ceiling {ceiling_name:?} seed \
                         {seed} drew RNG on strand \
                         gate reject ({lo}..={hi})");
                }
            }
        }
        // Caller-gate pin: the strand is the single
        // gate owner -- exactly one direction-gated
        // dispatch (WeepingVines / Down on the real
        // ceiling name) before the goal roll and the
        // gated preset; the attempts caller only
        // resolves and passes `ceiling_name` (no
        // duplicate caller-side check), and no code
        // in this file calls the material predicate
        // directly, bypassing the direction gate.
        const SRC: &str = include_str!("dimensions.rs");
        let strand_start = SRC
            .find(concat!("fn weeping_vine_", "strand("))
            .expect("weeping strand definition");
        let strand_rest = &SRC[strand_start..];
        let strand_end = strand_rest
            .find(concat!(
                "fn twisting_vine_", "column("))
            .expect("twisting column definition");
        let strand = &strand_rest[..strand_end];
        let gate = concat!(
            "ColumnSupportKind::WeepingVines,\n",
            "        ColumnDirection::Down, ",
            "ceiling_name)");
        assert_eq!(strand.matches(gate).count(), 1,
            "weeping gate is Down exactly once");
        assert_eq!(
            strand.matches(concat!(
                "ColumnDirection", "::")).count(),
            1, "no second direction in strand");
        let gate_at = strand.find(gate).expect("gate");
        let goal_at = strand
            .find("let mut goal = rng.randint(1, 5);")
            .expect("goal roll");
        let preset_at = strand
            .find(concat!(
                "weeping_vines_cells_under_",
                "ceiling("))
            .expect("gated preset call");
        assert!(gate_at < goal_at && goal_at < preset_at,
            "gate -> goal roll -> preset order");
        let caller_start = SRC
            .find(concat!(
                "fn stamp_nether_vine_pillar_",
                "attempts("))
            .expect("vine/pillar attempts definition");
        let caller_rest = &SRC[caller_start..];
        let caller_end = caller_rest
            .find(concat!(
                "fn stamp_nether_basalt_column_",
                "attempts("))
            .expect("basalt-columns definition");
        let caller = &caller_rest[..caller_end];
        let arm_start = caller
            .find(concat!("// Weeping vines ", "hang"))
            .expect("weeping caller arm");
        let arm_end = caller
            .find(concat!("// Twisting vines ", "grow"))
            .expect("twisting caller arm");
        let arm = &caller[arm_start..arm_end];
        assert_eq!(
            arm.matches(concat!(
                "weeping_vine_", "strand(")).count(),
            1, "caller calls strand exactly once");
        assert!(arm.contains(
            "floor + 2, ceiling_name, rng);"),
            "caller passes real ceiling name");
        assert_eq!(
            arm.matches(concat!(
                "column_support_", "survives")).count(),
            0, "no duplicate caller-side gate");
        assert_eq!(
            SRC.matches(concat!(
                "weeping_vines_support_",
                "survives")).count(),
            0, "zero direct material predicate calls");
        // Real-name resolution order pin: the caller
        // resolves the ceiling name BEFORE the strand
        // call, overlay-first -- an occupied ceiling
        // cell reads its actual registry name (unknown
        // id = None, fail-closed), only an unoccupied
        // cell falls back to the terrain name -- and
        // passes that one binding through (exactly two
        // mentions: the `let` and the strand argument;
        // no literal placeholder name). In the strand
        // the same binding is mentioned exactly three
        // times (parameter, gate, preset), the gate is
        // the negated early return (a rejected ceiling
        // cannot fall through to the goal roll), and
        // the preset re-checks that same name with
        // `goal + 1` at the cell below the ceiling.
        let resolve_at = arm
            .find(concat!("let ceiling_", "name ="))
            .expect("ceiling name resolution");
        let overlay_at = arm
            .find(concat!(
                "match overlay.get(&(",
                "x, ceiling, z)) {"))
            .expect("overlay ceiling lookup");
        let registry_at = arm
            .find(concat!(
                "Some(rt) => registry()\n",
                "                            .by_hash\n",
                "                            .get(rt)\n",
                "                            .map(|(name, _)| ",
                "name.as_str()),"))
            .expect("registry ceiling name");
        let terrain_at = arm
            .find(concat!(
                "None => Some(nether_terrain_",
                "name(\n",
                "                            gen, x, ",
                "ceiling, z, None)),"))
            .expect("terrain ceiling fallback");
        let strand_call_at = arm
            .find(concat!("weeping_vine_", "strand("))
            .expect("strand call");
        assert!(
            resolve_at < overlay_at
                && overlay_at < registry_at
                && registry_at < terrain_at
                && terrain_at < strand_call_at,
            "overlay name -> terrain fallback ->              strand order");
        assert_eq!(
            arm.matches(concat!("ceiling_", "name"))
                .count(),
            2, "one ceiling binding, let + argument");
        assert_eq!(
            arm.matches(concat!("Some(", "\"")).count(),
            0, "no literal placeholder ceiling name");
        assert_eq!(
            strand.matches(concat!("ceiling_", "name"))
                .count(),
            3, "ceiling name: param, gate, preset only");
        let negated_gate = concat!(
            "    if !column_support_", "survives(\n",
            "        ColumnSupportKind::WeepingVines,\n",
            "        ColumnDirection::Down, ",
            "ceiling_name)\n",
            "    {\n        return;\n    }");
        assert_eq!(strand.matches(negated_gate).count(), 1,
            "negated gate early-returns exactly once");
        let preset_arg = concat!(
            "            ceiling_name, goal + 1, ",
            "(x, hat_y - 1, z),");
        assert_eq!(strand.matches(preset_arg).count(), 1,
            "preset re-checks same ceiling name once");
        assert!(
            goal_at < strand.find(preset_arg)
                .expect("preset ceiling argument"),
            "goal roll before preset ceiling re-check");
        // File-wide production pin: the bounded
        // strand/caller bodies above cannot see a
        // second production caller added outside
        // them that stamps weeping vines without
        // the ceiling gate (or re-gates with a
        // different name/direction). Production is
        // everything before the first test module
        // and must hold exactly definition + one
        // caller for the strand and for the
        // attempts entry, the single gated-preset
        // call re-checking the same ceiling name,
        // the single Down gate, and the strand's
        // single weeping stamp site; the ungated
        // preset entry stays absent. A bypass
        // caller or second stamp site fails here
        // even if both bounded bodies are intact.
        let prod = &SRC[..SRC
            .find(concat!("#[cfg(", "test)]"))
            .expect("first test module")];
        for (needle, want) in [
            (concat!("weeping_vine_", "strand("), 2),
            (concat!("stamp_nether_vine_pillar_",
                     "attempts("), 2),
            (concat!("weeping_vines_cells_under_",
                     "ceiling(\n            ceiling_name, ",
                     "goal + 1,"), 1),
            (concat!("ColumnSupportKind::WeepingVines,\n",
                     "        ColumnDirection::Down, ",
                     "ceiling_name)"), 1),
            (concat!("cell.pos.2, \"minecraft:weeping_",
                     "vines\","), 1),
            (concat!("weeping_vines_", "cells("), 0),
        ] {
            assert_eq!(prod.matches(needle).count(),
                       want,
                       "production weeping ceiling \
                        wiring count: {needle}");
        }
    }

    /// Twisting-vine floor support gate
    /// (block_column lane): warped attempts whose
    /// floor cell cannot support a column --
    /// occupied overlay fire / crimson nylium
    /// (wrong forest), or an unknown runtime id
    /// (None, fail-closed) -- stamp nothing, leave
    /// the overlay untouched, and draw no goal
    /// roll (only the 5 BDS attempt draws consume
    /// RNG; the labelled shift). The gate reads
    /// the REAL floor name: a warped-nylium floor
    /// passes (a stone placeholder would fail the
    /// twisting survive set) and the goal roll is
    /// drawn. Crafted all-warped columns (floor
    /// 32, ceiling 120) so most drawn y reach the
    /// gate; mirror of the weeping ceiling pin
    /// above.
    #[test]
    fn bh_nether_twisting_vines_floor_support_gate() {
        let gen = Gen::new(WORLD_SEED);
        let cols: Vec<NetherColumn> = vec![
            (32, 120, BIOME_WARPED_FOREST, false); 256];
        let bounds = (-6, -6, 22, 22);
        let attempt_only_next = |seed: u64| {
            let mut rng = PyRandom::new(seed);
            for _ in 0..5 {
                rng.randint(0, 15);
                rng.randint(0, 120);
                rng.randint(0, 15);
            }
            rng.randint(0, 1_000_000)
        };
        let floor_overlay = |rt: i32| {
            let mut overlay = Overlay::default();
            for x in 0..16 {
                for z in 0..16 {
                    overlay.insert((x, 32, z), rt);
                }
            }
            overlay
        };
        for name in ["minecraft:fire",
                     "minecraft:crimson_nylium",
                     "minecraft:warped_nylium"] {
            assert_eq!(
                registry().by_hash.get(&dim_rt(name))
                    .map(|(n, _)| n.as_str()),
                Some(name), "{name} registry name");
        }
        let unknown_rt = (i32::MIN..)
            .find(|rt| {
                registry().by_hash.get(rt).is_none()
            })
            .expect("an unregistered runtime id");
        for floor_rt in [dim_rt("minecraft:fire"),
                         dim_rt("minecraft:crimson_nylium"),
                         unknown_rt] {
            for seed in 1..=50u64 {
                let mut overlay = floor_overlay(floor_rt);
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                assert_eq!(
                    stamp_nether_vine_pillar_attempts(
                        &mut overlay, bounds, &gen, 0, 0,
                        &cols, BIOME_WARPED_FOREST,
                        &mut rng),
                    0,
                    "floor rt {floor_rt} seed {seed} \
                     stamped despite support gate");
                assert_eq!(overlay, before,
                    "floor rt {floor_rt} seed {seed} \
                     overlay changed on gate reject");
                assert_eq!(
                    rng.randint(0, 1_000_000),
                    attempt_only_next(seed),
                    "floor rt {floor_rt} seed {seed} \
                     drew a goal roll on gate reject");
            }
        }
        // Positive control: real warped-nylium floor
        // name passes, so reached attempts draw the
        // goal roll (RNG diverges from attempt-only)
        // and any stamped cell is a twisting vine
        // above the floor, over terrain air.
        let mut drew_goal = false;
        for seed in 1..=50u64 {
            let mut overlay = floor_overlay(
                dim_rt("minecraft:warped_nylium"));
            let mut rng = PyRandom::new(seed);
            stamp_nether_vine_pillar_attempts(
                &mut overlay, bounds, &gen, 0, 0, &cols,
                BIOME_WARPED_FOREST, &mut rng);
            if rng.randint(0, 1_000_000)
                != attempt_only_next(seed)
            {
                drew_goal = true;
            }
            for (&(x, y, z), &v) in &overlay {
                if y == 32 {
                    continue;
                }
                assert!(y > 32 && y < 120,
                    "stamp outside cavern ({x},{y},{z})");
                assert_eq!(
                    registry().by_hash.get(&v)
                        .map(|(name, _)| name.as_str()),
                    Some("minecraft:twisting_vines"),
                    "only twisting vines stamp at \
                     ({x},{y},{z})");
                assert_eq!(
                    nether_terrain_name(&gen, x, y, z, None),
                    "minecraft:air",
                    "twisting stamp ({x},{y},{z}) \
                     not air");
            }
        }
        assert!(drew_goal,
            "warped-nylium floor never passed the gate");
    }

    /// Basalt-pillar floor support gate
    /// (block_column lane): soul-valley attempts
    /// whose floor cell cannot support a pillar --
    /// occupied overlay fire / twisting vines (a
    /// twisting strand holds twisting, not basalt:
    /// the cross-kind case direction alone cannot
    /// dispatch), or an unknown runtime id (None,
    /// fail-closed) -- stamp nothing, leave the
    /// overlay untouched, and draw no height/legacy
    /// rolls (only the BDS iteration-count draw plus
    /// the per-attempt x/y/z draws consume RNG; the
    /// labelled shift). A soul-sand floor passes the
    /// gate and the legacy seed is drawn. Crafted
    /// all-soul columns (floor 32, ceiling 120) so
    /// most drawn y reach the gate; mirror of the
    /// weeping/twisting support pins above, closing
    /// the third `column_support_survives` arm,
    /// which had wiring but no pin.
    #[test]
    fn bh_nether_basalt_pillar_floor_support_gate() {
        let gen = Gen::new(WORLD_SEED);
        let cols: Vec<NetherColumn> = vec![
            (32, 120, BIOME_SOULSAND_VALLEY, false); 256];
        let bounds = (-6, -6, 22, 22);
        // Reference RNG state after only the attempt
        // draws (iteration count first, then x, y, z
        // per iteration), as the next draw: a gate
        // reject must match it exactly.
        let attempt_only_next = |seed: u64| {
            let mut rng = PyRandom::new(seed);
            let iterations = rng.randint(10, 20);
            for _ in 0..iterations {
                rng.randint(0, 15);
                rng.randint(0, 124);
                rng.randint(0, 15);
            }
            rng.randint(0, 1_000_000)
        };
        let floor_overlay = |rt: i32| {
            let mut overlay = Overlay::default();
            for x in 0..16 {
                for z in 0..16 {
                    overlay.insert((x, 32, z), rt);
                }
            }
            overlay
        };
        for name in ["minecraft:fire",
                     "minecraft:twisting_vines",
                     "minecraft:soul_sand"] {
            assert_eq!(
                registry().by_hash.get(&dim_rt(name))
                    .map(|(n, _)| n.as_str()),
                Some(name), "{name} registry name");
        }
        let unknown_rt = (i32::MIN..)
            .find(|rt| {
                registry().by_hash.get(rt).is_none()
            })
            .expect("an unregistered runtime id");
        for floor_rt in [dim_rt("minecraft:fire"),
                         dim_rt("minecraft:twisting_vines"),
                         unknown_rt] {
            for seed in 1..=50u64 {
                let mut overlay = floor_overlay(floor_rt);
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                assert_eq!(
                    stamp_nether_vine_pillar_attempts(
                        &mut overlay, bounds, &gen, 0, 0,
                        &cols, BIOME_SOULSAND_VALLEY,
                        &mut rng),
                    0,
                    "floor rt {floor_rt} seed {seed} \
                     stamped despite support gate");
                assert_eq!(overlay, before,
                    "floor rt {floor_rt} seed {seed} \
                     overlay changed on gate reject");
                assert_eq!(
                    rng.randint(0, 1_000_000),
                    attempt_only_next(seed),
                    "floor rt {floor_rt} seed {seed} \
                     drew a legacy roll on gate reject");
            }
        }
        // Positive control: soul-sand floor passes,
        // so reached attempts draw the legacy seed
        // (RNG diverges from attempt-only) and any
        // stamped cell is basalt above the floor,
        // below the ceiling, over terrain air.
        let mut drew_legacy = false;
        for seed in 1..=50u64 {
            let mut overlay = floor_overlay(
                dim_rt("minecraft:soul_sand"));
            let mut rng = PyRandom::new(seed);
            stamp_nether_vine_pillar_attempts(
                &mut overlay, bounds, &gen, 0, 0,
                &cols, BIOME_SOULSAND_VALLEY, &mut rng);
            if rng.randint(0, 1_000_000)
                != attempt_only_next(seed)
            {
                drew_legacy = true;
            }
            for (&(x, y, z), &v) in &overlay {
                if y == 32 {
                    continue;
                }
                assert!(y > 32 && y < 120,
                    "stamp outside cavern ({x},{y},{z})");
                assert_eq!(
                    registry().by_hash.get(&v)
                        .map(|(name, _)| name.as_str()),
                    Some("minecraft:basalt"),
                    "only basalt stamps at \
                     ({x},{y},{z})");
                assert_eq!(
                    nether_terrain_name(&gen, x, y, z, None),
                    "minecraft:air",
                    "basalt stamp ({x},{y},{z}) \
                     not air");
            }
        }
        assert!(drew_legacy,
            "soul-sand floor never passed the gate");
        // Single-binding pin: the basalt arm binds
        // `direction` once (Up) and both the support
        // gate and the column stamp consume that
        // binding, so gate and stamp direction
        // cannot drift apart (a second literal in
        // either call fails here even if both still
        // read Up today).
        const SRC: &str = include_str!("dimensions.rs");
        let start = SRC
            .find(concat!(
                "fn stamp_nether_vine_pillar_",
                "attempts("))
            .expect("vine/pillar attempts definition");
        let rest = &SRC[start..];
        let end = rest
            .find(concat!(
                "fn stamp_nether_basalt_column_",
                "attempts("))
            .expect("basalt-columns definition");
        let body = &rest[..end];
        let arm_start = body
            .find(concat!("// Basalt pillar: ", "Velors"))
            .expect("basalt pillar arm");
        let arm = &body[arm_start..];
        let binding = concat!(
            "let direction = ",
            "ColumnDirection::Up;");
        assert_eq!(arm.matches(binding).count(), 1,
            "basalt direction bound exactly once");
        assert_eq!(
            arm.matches(concat!("ColumnDirection", "::"))
                .count(),
            1,
            "no second direction literal in basalt arm");
        let gate = arm
            .find(concat!(
                "ColumnSupportKind::BasaltPillar,\n",
                "                        direction, support)"))
            .expect("basalt gate takes bound direction");
        let stamp = arm
            .find(concat!(
                "direction,\n",
                "                        (3, 9), 9, \"basalt\""))
            .expect("basalt stamp takes bound direction");
        assert!(arm.find(binding).expect("binding")
                < gate
            && gate < stamp,
            "bind -> gate -> stamp order");
        // Basalt air-only production clip pin: the
        // behavioural asserts above only see cells
        // the sampled terrain let through, so pin
        // the production clip itself. Pillar: the
        // stamp passes air_only=true (Velors
        // MatchingBlocks air) AND a per-cell clip
        // requiring below-ceiling, unoccupied
        // overlay and terrain air -- dropping
        // either layer (e.g. air_only=false, or a
        // clip that admits lava/solid terrain)
        // fails here. Columns: the projected
        // config's can_replace admits lava, so the
        // stamp's reject condition must keep the
        // terrain-air term alongside the ceiling
        // and occupancy terms.
        let pillar_stamp = concat!(
            "(3, 9), 9, \"basalt\", ", "true,");
        assert_eq!(arm.matches(pillar_stamp).count(), 1,
            "pillar stamp air_only=true exactly once");
        let pillar_clip = concat!(
            "|overlay, px, py, pz| {\n",
            "                            py < ceiling\n",
            "                                && !overlay.",
            "contains_key(\n",
            "                                    ",
            "&(px, py, pz))\n",
            "                                && ",
            "nether_terrain_name(\n",
            "                                    ",
            "gen, px, py, pz, None)\n",
            "                                    ",
            "== \"minecraft:air\"\n",
            "                        });");
        assert_eq!(arm.matches(pillar_clip).count(), 1,
            "pillar clip: ceiling + unoccupied + \
             terrain air, exactly once");
        let columns_rest = &rest[end..];
        let columns_end = columns_rest
            .find(concat!("fn nether_", "decorate("))
            .expect("nether_decorate definition");
        let columns = &columns_rest[..columns_end];
        let columns_clip = concat!(
            "|| py >= cols[(lx * 16 + lz) as usize].1\n",
            "                        || overlay.",
            "contains_key(&(px, py, pz))\n",
            "                        || ",
            "nether_terrain_name(\n",
            "                            ",
            "gen, px, py, pz, None)\n",
            "                            ",
            "!= \"minecraft:air\"");
        assert_eq!(
            columns.matches(columns_clip).count(), 1,
            "columns clip: ceiling + occupied + \
             non-air terrain reject, exactly once");
    }

    /// Basalt-columns pin: the BDS
    /// `basalt_columns_feature` rule (5 iterations,
    /// y [0, 124], basalt_deltas) drives attempts and
    /// Velors's projected stepped-column cluster
    /// (live48::projected) stamps them -- stamped
    /// attempts never exceed 5, only basalt stamps,
    /// inside the origin chunk and nether y range, at
    /// most the cluster footprint bound per stamped
    /// attempt ((2*(cluster_reach 3 + column_reach
    /// 1)+1)^2 xz * height 6 = 486; the deleted local
    /// single column's 7-cell cap pin went with it);
    /// non-delta origin columns and occupied overlay
    /// never stamp. Cells/chunk printed is the
    /// density record (no invented range).
    #[test]
    fn bh_nether_bds_basalt_column_attempts() {
        let gen = Gen::new(WORLD_SEED);
        let mut chunk = None;
        'scan: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                let cols = nether_columns(&gen, cx, cz);
                if cols.iter()
                    .filter(|c| c.2 == BIOME_BASALT_DELTAS)
                    .count() >= 128
                {
                    chunk = Some((cx, cz, cols));
                    break 'scan;
                }
            }
        }
        let (cx, cz, cols) =
            chunk.expect("basalt-deltas chunk in scan");
        let bounds = (cx * 16 - 6, cz * 16 - 6,
                      cx * 16 + 22, cz * 16 + 22);
        let rt = dim_rt("minecraft:basalt");
        let mut stamped = 0usize;
        let mut cells = 0usize;
        for seed in 0..200u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed + 1);
            let n = stamp_nether_basalt_column_attempts(
                &mut overlay, bounds, &gen, cx, cz,
                &cols, &mut rng);
            assert!(n <= 5,
                    "stamped attempts {n} > BDS \
                     iteration cap 5");
            assert!(overlay.len() <= 486 * n,
                    "{} cells over cluster footprint \
                     bound for {n} attempts",
                    overlay.len());
            stamped += n;
            for (&(x, y, z), &v) in &overlay {
                assert_eq!(v, rt, "only basalt stamps");
                // Air-only per-cell clip: never into
                // terrain solid/lava (projected
                // `can_replace` admits lava).
                assert_eq!(
                    nether_terrain_name(&gen, x, y, z, None),
                    "minecraft:air",
                    "basalt stamp ({x},{y},{z}) not air");
                assert!((0..=127).contains(&y),
                        "basalt y {y} out of nether");
                assert!((cx * 16..cx * 16 + 16)
                            .contains(&x)
                        && (cz * 16..cz * 16 + 16)
                            .contains(&z),
                        "basalt stamp ({x},{y},{z}) \
                         outside origin chunk");
                cells += 1;
            }
        }
        eprintln!("bds basalt columns: {stamped} \
                   stamped attempts, {cells} cells / \
                   200 chunks ({:.1} cells/chunk) in \
                   delta chunk ({cx}, {cz})",
                  cells as f64 / 200.0);
        assert!(stamped > 0, "basalt never stamped");
        assert!(cells > 0, "basalt stamped no cells");
        // Non-delta origin columns never stamp.
        let hell: Vec<NetherColumn> = cols.iter()
            .map(|&(f, c, _, p)| (f, c, BIOME_HELL, p))
            .collect();
        for seed in 0..50u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed + 1);
            assert_eq!(
                stamp_nether_basalt_column_attempts(
                    &mut overlay, bounds, &gen, cx, cz,
                    &hell, &mut rng),
                0);
            assert!(overlay.is_empty());
        }
        // Occupied overlay is never overwritten.
        let quartz = dim_rt("minecraft:quartz_ore");
        let mut overlay = Overlay::default();
        for x in cx * 16 - 6..cx * 16 + 22 {
            for y in 0..128 {
                for z in cz * 16 - 6..cz * 16 + 22 {
                    overlay.insert((x, y, z), quartz);
                }
            }
        }
        for seed in 0..50u64 {
            let mut rng = PyRandom::new(seed + 1);
            assert_eq!(
                stamp_nether_basalt_column_attempts(
                    &mut overlay, bounds, &gen, cx, cz,
                    &cols, &mut rng),
                0,
                "basalt stamped over occupied overlay");
        }
        assert!(overlay.values().all(|&v| v == quartz));
    }

    /// Basalt-columns floor support gate
    /// (column-support lane): attempts whose REAL
    /// floor cell is overlay lava, plain source or
    /// flowing alias -- read as lava, Velors's
    /// `cannot_place_on` -- a lava-sea floor at
    /// `NETHER_LAVA_LEVEL` with no overlay, or an
    /// unknown runtime id / overlay air (None =
    /// air support, fail-closed) stamp nothing
    /// and leave the overlay untouched; the
    /// deleted stone-flattening read passed
    /// these as stone support.
    /// Crafted all-delta columns (floor 32, ceiling
    /// 120) so most drawn y reach the gate; mirror
    /// of the weeping/twisting support pins above,
    /// positive control is the real-terrain basalt
    /// pin above.
    #[test]
    fn bh_nether_basalt_columns_floor_support_gate() {
        let gen = Gen::new(WORLD_SEED);
        let cols: Vec<NetherColumn> = vec![
            (32, 120, BIOME_BASALT_DELTAS, false); 256];
        let bounds = (-6, -6, 22, 22);
        for lava_name in ["minecraft:lava",
                          "minecraft:flowing_lava"] {
            assert_eq!(
                registry().by_hash
                    .get(&dim_rt(lava_name))
                    .map(|(n, _)| n.as_str()),
                Some(lava_name),
                "{lava_name} registry name");
        }
        let unknown_rt = (i32::MIN..)
            .find(|rt| registry().by_hash.get(rt).is_none())
            .expect("an unregistered runtime id");
        for floor_rt in [dim_rt("minecraft:lava"),
                         dim_rt("minecraft:flowing_lava"),
                         dim_rt("minecraft:air"),
                         unknown_rt] {
            for seed in 1..=50u64 {
                let mut overlay = Overlay::default();
                for x in 0..16 {
                    for z in 0..16 {
                        overlay.insert((x, 32, z), floor_rt);
                    }
                }
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                assert_eq!(
                    stamp_nether_basalt_column_attempts(
                        &mut overlay, bounds, &gen, 0, 0,
                        &cols, &mut rng),
                    0,
                    "floor rt {floor_rt} seed {seed} \
                     stamped despite support gate");
                assert_eq!(overlay, before,
                    "floor rt {floor_rt} seed {seed} \
                     overlay changed on gate reject");
            }
        }
        // Real terrain lava-sea floor: crafted delta
        // columns whose floor sits at the lava level,
        // empty overlay, so the floor cell is the
        // terrain lava sea -- refuse, stamp
        // nothing (a stone-flattened support read or
        // a dropped lava-level gate would stamp here
        // wherever the sea floor under the lava is
        // solid).
        let sea: Vec<NetherColumn> = vec![
            (NETHER_LAVA_LEVEL, 120,
             BIOME_BASALT_DELTAS, false); 256];
        for seed in 1..=50u64 {
            let mut overlay = Overlay::default();
            let mut rng = PyRandom::new(seed);
            assert_eq!(
                stamp_nether_basalt_column_attempts(
                    &mut overlay, bounds, &gen, 0, 0,
                    &sea, &mut rng),
                0,
                "lava-sea floor seed {seed} stamped");
            assert!(overlay.is_empty(),
                "lava-sea floor seed {seed} overlay \
                 changed on gate reject");
        }
        // Mixed floor (spill fail-closed): solid
        // basalt patch (4..12)^2 at y32, lava /
        // flowing / air / unknown floor elsewhere.
        // Origins on the patch stamp (positive
        // control); no cell may stamp at y33 --
        // directly over the lava/unknown floor --
        // outside the patch. Velors's walk founds
        // spill columns inside that floor cell,
        // occupancy skips it, and only the stamp
        // support re-check stops the cell above
        // floating over lava/air/unknown; the
        // all-height support assert below also
        // pins y >= 34 (a y33-only re-check would
        // float spill cells over the rejected
        // floor once the y33 cell is skipped).
        for floor_rt in [dim_rt("minecraft:lava"),
                         dim_rt("minecraft:flowing_lava"),
                         dim_rt("minecraft:air"),
                         unknown_rt] {
            let mut patch_cells = 0usize;
            for seed in 1..=100u64 {
                let mut overlay = Overlay::default();
                for x in 0..16 {
                    for z in 0..16 {
                        let rt = if (4..12).contains(&x)
                            && (4..12).contains(&z)
                        {
                            dim_rt("minecraft:basalt")
                        } else {
                            floor_rt
                        };
                        overlay.insert((x, 32, z), rt);
                    }
                }
                let before = overlay.clone();
                let mut rng = PyRandom::new(seed);
                stamp_nether_basalt_column_attempts(
                    &mut overlay, bounds, &gen, 0, 0,
                    &cols, &mut rng);
                for (&(x, y, z), _) in &overlay {
                    if before.contains_key(&(x, y, z)) {
                        continue;
                    }
                    if (4..12).contains(&x)
                        && (4..12).contains(&z)
                    {
                        patch_cells += 1;
                    } else {
                        assert_ne!(y, 33,
                            "floor rt {floor_rt} seed \
                             {seed}: basalt stamped at \
                             ({x},{y},{z}) directly over \
                             lava/air/unknown floor");
                    }
                    // All-height fail-closed support:
                    // below is a fresh stamp, a known
                    // non-air non-lava pre-existing
                    // overlay cell, or (no overlay
                    // below at all) non-air non-lava
                    // terrain. Unknown/air/lava
                    // overlay below never supports.
                    let below = (x, y - 1, z);
                    let supported =
                        (overlay.contains_key(&below)
                            && !before
                                .contains_key(&below))
                        || match before.get(&below) {
                            Some(rt) => matches!(
                                registry().by_hash
                                    .get(rt)
                                    .map(|(n, _)| {
                                        n.as_str()
                                    }),
                                Some(name)
                                    if name
                                        != "minecraft:air"
                                        && name
                                            != "minecraft:\
                                            lava"
                                        && name
                                            != "minecraft:\
                                            flowing_lava"),
                            None => {
                                !overlay
                                    .contains_key(&below)
                                    && !matches!(
                                        nether_terrain_name(
                                            &gen, x, y - 1,
                                            z, None),
                                        "minecraft:air"
                                            | "minecraft:\
                                            lava"
                                            | "minecraft:\
                                            flowing_lava")
                            }
                        };
                    assert!(supported,
                        "floor rt {floor_rt} seed \
                         {seed}: basalt stamped at \
                         ({x},{y},{z}) without real \
                         support below");
                }
                // Floor itself never overwritten.
                for (&pos, &rt) in &before {
                    assert_eq!(overlay.get(&pos), Some(&rt),
                        "floor rt {floor_rt} seed {seed} \
                         floor cell {pos:?} overwritten");
                }
            }
            assert!(patch_cells > 0,
                "floor rt {floor_rt}: solid patch never \
                 stamped (pin would be vacuous)");
        }
        // Borrowing-closure pin: the attempt read
        // borrows the live overlay registry name
        // (unknown id -> None), terrain name
        // otherwise; no snapshot clone and no stone
        // flattening in the stamp section, and the
        // stamp support re-check is the accepted-
        // chain fail-closed gate above.
        const SRC: &str = include_str!("dimensions.rs");
        let start = SRC
            .find(concat!(
                "fn stamp_nether_basalt_column_",
                "attempts("))
            .expect("basalt-columns definition");
        let rest = &SRC[start..];
        let end = rest
            .find(concat!("fn nether_", "decorate("))
            .expect("nether_decorate definition");
        let body = &rest[..end];
        assert!(body.contains(concat!(
            "match overlay.get(&(px, py, pz))")),
            "read closure borrows live overlay");
        assert!(body.contains(concat!(
            ".map(|(name, _)| name.as_str())")),
            "read closure borrows registry name");
        assert!(body.contains(concat!(
            "accepted.contains(&below)")),
            "stamp support chain present");
        assert!(!body.contains(".clone()"),
            "no per-attempt snapshot clone");
        assert!(!body.contains(concat!(
            "\"minecraft:", "stone\"")),
            "no stone flattening");
    }

    /// Basalt-columns repeat-attempt real-floor
    /// pin: a second stamp pass over the same
    /// overlay re-reads the REAL floor -- the solid
    /// basalt floor row plus the earlier attempt's
    /// basalt (continue-through, never air/stone
    /// flattening) -- so repeat attempts add new
    /// basalt founded on that floor / earlier
    /// columns, never overwrite or remove an
    /// earlier cell, and every repeat cell keeps
    /// fail-closed real support below (accepted
    /// repeat chain, earlier overlay, or non-lava
    /// non-air terrain). Crafted all-delta columns
    /// (floor 32, ceiling 120) over a full basalt
    /// floor row at y32, as in the support-gate
    /// pin above.
    #[test]
    fn bh_nether_basalt_columns_repeat_attempt_real_floor() {
        let gen = Gen::new(WORLD_SEED);
        let cols: Vec<NetherColumn> = vec![
            (32, 120, BIOME_BASALT_DELTAS, false); 256];
        let bounds = (-6, -6, 22, 22);
        let basalt = dim_rt("minecraft:basalt");
        let mut overlay = Overlay::default();
        for x in 0..16 {
            for z in 0..16 {
                overlay.insert((x, 32, z), basalt);
            }
        }
        // First attempt pass: stamp until one pass
        // lands, so the repeat pass below really
        // runs over an earlier attempt's basalt.
        let floor_len = overlay.len();
        for seed in 1..=100u64 {
            let mut rng = PyRandom::new(seed);
            stamp_nether_basalt_column_attempts(
                &mut overlay, bounds, &gen, 0, 0,
                &cols, &mut rng);
            if overlay.len() > floor_len {
                break;
            }
        }
        assert!(overlay.len() > floor_len,
            "first basalt pass never stamped \
             (repeat pin would be vacuous)");
        let first = overlay.clone();
        // Repeat attempts on the same overlay.
        for seed in 1000..1050u64 {
            let before = overlay.clone();
            let mut rng = PyRandom::new(seed);
            stamp_nether_basalt_column_attempts(
                &mut overlay, bounds, &gen, 0, 0,
                &cols, &mut rng);
            for (&pos, &rt) in &before {
                assert_eq!(overlay.get(&pos), Some(&rt),
                    "repeat seed {seed} overwrote or \
                     removed earlier cell {pos:?}");
            }
        }
        let mut repeat_cells = 0usize;
        let mut on_real_floor = 0usize;
        for (&(x, y, z), &rt) in &overlay {
            assert_eq!(rt, basalt,
                "repeat pass stamped non-basalt at \
                 ({x},{y},{z})");
            if first.contains_key(&(x, y, z)) {
                continue;
            }
            repeat_cells += 1;
            assert!((0..16).contains(&x)
                    && (0..16).contains(&z)
                    && y < 120,
                "repeat basalt ({x},{y},{z}) outside \
                 origin chunk / below ceiling");
            assert_eq!(
                nether_terrain_name(&gen, x, y, z, None),
                "minecraft:air",
                "repeat basalt ({x},{y},{z}) not air");
            if y == 33 {
                // Founded directly on the real
                // basalt floor row.
                assert_eq!(first.get(&(x, 32, z)),
                    Some(&basalt),
                    "repeat basalt ({x},{y},{z}) not \
                     on the real basalt floor");
                on_real_floor += 1;
            }
            // Fail-closed real support below: an
            // overlay cell (real floor, earlier
            // basalt, or accepted repeat chain --
            // all basalt here) or non-lava non-air
            // terrain; never floating.
            let below = (x, y - 1, z);
            let supported = overlay.contains_key(&below)
                || !matches!(
                    nether_terrain_name(
                        &gen, below.0, below.1, below.2,
                        None),
                    "minecraft:air" | "minecraft:lava"
                        | "minecraft:flowing_lava");
            assert!(supported,
                "repeat basalt ({x},{y},{z}) without \
                 real support below");
        }
        assert!(repeat_cells > 0,
            "repeat attempts stamped nothing over \
             the real basalt floor");
        assert!(on_real_floor > 0,
            "no repeat cell founded directly on \
             the real basalt floor row");
    }

    /// Capped-ceiling lane pin: BDS
    /// `minecraft:capped_surface` ceiling materials
    /// paint real ceiling undersides (solid, open
    /// below, solid above so the top-face rule cannot
    /// be the painter) -- basalt exactly in basalt
    /// deltas (never the floor's blackstone/magma),
    /// soul sand/soil in the soul sand valley -- and
    /// no capped material leaks into a non-capped
    /// biome's underside. Counts printed, existence
    /// pinned; BDS diff owns exact density.
    #[test]
    fn bh_nether_bds_capped_ceiling_materials() {
        let gen = Gen::new(WORLD_SEED);
        let (mut delta, mut soul, mut other) = (0usize, 0, 0);
        'scan: for x in (-1600..1600).step_by(7) {
            for z in (-1600..1600).step_by(7) {
                let biome = nether_biome_at(&gen, x, z);
                for y in 40..=120 {
                    if !nether_solid(&gen, x, y, z)
                        || nether_solid(&gen, x, y - 1, z)
                        || !nether_solid(&gen, x, y + 1, z)
                    {
                        continue;
                    }
                    let name = nether_terrain_name(
                        &gen, x, y, z, None);
                    match biome {
                        BIOME_BASALT_DELTAS => {
                            assert_eq!(name, "minecraft:basalt",
                                "delta ceiling ({x},{y},{z})");
                            delta += 1;
                        }
                        BIOME_SOULSAND_VALLEY => {
                            assert!(name == "minecraft:soul_sand"
                                || name == "minecraft:soul_soil",
                                "soul ceiling ({x},{y},{z}) \
                                 {name}");
                            soul += 1;
                        }
                        _ => {
                            assert!(name != "minecraft:basalt"
                                && name != "minecraft:soul_sand"
                                && name != "minecraft:soul_soil",
                                "capped material in biome \
                                 {biome} ({x},{y},{z}) {name}");
                            other += 1;
                        }
                    }
                }
                if delta >= 40 && soul >= 40 && other >= 40 {
                    break 'scan;
                }
            }
        }
        eprintln!("capped ceiling undersides: delta \
                   {delta} soul {soul} other-biome \
                   {other}");
        assert!(delta > 0, "no delta ceiling underside");
        assert!(soul > 0, "no soul ceiling underside");
        assert!(other > 0, "no other-biome underside");
    }

    /// Crimson wart-floor lane pin: BDS
    /// crimson_forest's surface-material adjustment
    /// (top material nether_wart_block, noise_range
    /// [-0.75, -0.5] on Velors's surface_secondary)
    /// paints real walkable crimson floors, nylium
    /// floors survive outside the range, and wart
    /// block never paints a warped floor (warped's
    /// only adjustment is netherrack). Counts
    /// printed, existence pinned; BDS diff owns
    /// exact patch density.
    #[test]
    fn bh_nether_bds_crimson_wart_floor_patches() {
        let gen = Gen::new(WORLD_SEED);
        let (mut wart, mut nylium, mut warped) =
            (0usize, 0, 0);
        'scan: for x in (-1600..1600).step_by(7) {
            for z in (-1600..1600).step_by(7) {
                let (floor, _ceiling, biome, pillar) =
                    nether_column(&gen, x, z);
                if pillar
                    || floor <= NETHER_LAVA_LEVEL
                    || !matches!(biome,
                        BIOME_CRIMSON_FOREST
                        | BIOME_WARPED_FOREST)
                {
                    continue;
                }
                let name = nether_terrain_name(
                    &gen, x, floor, z, None);
                match biome {
                    BIOME_CRIMSON_FOREST => {
                        // The adjustment is the only
                        // wart painter: every wart
                        // floor sits in the BDS range.
                        if name
                            == "minecraft:nether_wart_block"
                        {
                            assert!((-0.75..=-0.5).contains(
                                &velors_surface_secondary(
                                    &gen, x, z)),
                                "wart floor outside BDS \
                                 range ({x},{floor},{z})");
                            wart += 1;
                        } else if name
                            == "minecraft:crimson_nylium"
                        {
                            nylium += 1;
                        }
                    }
                    _ => {
                        assert!(name
                            != "minecraft:nether_wart_block",
                            "wart floor in warped forest \
                             ({x},{floor},{z})");
                        warped += 1;
                    }
                }
                if wart >= 20 && nylium >= 20
                    && warped >= 20
                {
                    break 'scan;
                }
            }
        }
        eprintln!("crimson wart floors: wart {wart} \
                   nylium {nylium} warped floors \
                   {warped}");
        assert!(wart > 0, "no crimson wart floor");
        assert!(nylium > 0, "no crimson nylium floor");
        assert!(warped > 0, "no warped floor sampled");
    }

    /// Forest surface-adjustments lane pin: BDS
    /// crimson/warped netherrack adjustment
    /// (top+sea_floor, noise_range [0.4, 1.0])
    /// and crimson wart sea_floor half, read on
    /// Velors's surface_secondary, paint exact
    /// materials at a top face (y40) and a sea
    /// floor (y28, under lava) supplied directly
    /// to the solid-facts entry; outside the
    /// ranges the sea floor is BDS nylium, never
    /// the shore magma/gravel hash. Counts
    /// printed, existence pinned; BDS diff owns
    /// exact patch density/frequency scale.
    #[test]
    fn bh_nether_bds_forest_surface_adjustments() {
        let gen = Gen::new(WORLD_SEED);
        let (mut top_rack, mut sea_wart, mut sea_rack,
             mut sea_nylium) = (0usize, 0, 0, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let secondary =
                    velors_surface_secondary(&gen, x, z);
                for biome in [BIOME_CRIMSON_FOREST,
                              BIOME_WARPED_FOREST]
                {
                    let top = nether_terrain_name_solid(
                        &gen, x, 40, z, biome,
                        true, false, true, 0);
                    if (0.4..=1.0).contains(&secondary) {
                        assert_eq!(top,
                            "minecraft:netherrack",
                            "forest top in BDS \
                             netherrack range \
                             ({x},40,{z}) biome {biome}");
                        top_rack += 1;
                    }
                    let sea = nether_terrain_name_solid(
                        &gen, x, 28, z, biome,
                        true, false, true, 0);
                    let want = if biome
                        == BIOME_CRIMSON_FOREST
                        && (-0.75..=-0.5)
                            .contains(&secondary)
                    {
                        sea_wart += 1;
                        "minecraft:nether_wart_block"
                    } else if (0.4..=1.0)
                        .contains(&secondary)
                    {
                        sea_rack += 1;
                        "minecraft:netherrack"
                    } else {
                        sea_nylium += 1;
                        if biome == BIOME_CRIMSON_FOREST {
                            "minecraft:crimson_nylium"
                        } else {
                            "minecraft:warped_nylium"
                        }
                    };
                    assert_eq!(sea, want,
                        "forest sea floor \
                         ({x},28,{z}) biome {biome}");
                }
                if top_rack >= 10 && sea_wart >= 10
                    && sea_rack >= 10
                    && sea_nylium >= 10
                {
                    break 'scan;
                }
            }
        }
        eprintln!("forest adjustments: top_rack \
                   {top_rack} sea_wart {sea_wart} \
                   sea_rack {sea_rack} sea_nylium \
                   {sea_nylium}");
        assert!(top_rack > 0, "no forest top netherrack");
        assert!(sea_wart > 0, "no crimson sea wart");
        assert!(sea_rack > 0, "no forest sea netherrack");
        assert!(sea_nylium > 0, "no forest sea nylium");
    }

    /// Deep forest sea-floor lane pin: BDS
    /// crimson/warped sea_floor_depth 1 has no
    /// height floor, so an exposed forest cell
    /// under lava at y12 (below the local y24
    /// shore band) paints the exact BDS sea-floor
    /// material by secondary range -- wart /
    /// netherrack / nylium -- never the
    /// subsurface gravel/blackstone hashes it
    /// fell through to before. Counts printed,
    /// existence pinned; BDS diff owns density.
    #[test]
    fn bh_nether_bds_deep_forest_sea_floor() {
        let gen = Gen::new(WORLD_SEED);
        let (mut wart, mut rack, mut nylium) =
            (0usize, 0, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let secondary =
                    velors_surface_secondary(&gen, x, z);
                for biome in [BIOME_CRIMSON_FOREST,
                              BIOME_WARPED_FOREST]
                {
                    let sea = nether_terrain_name_solid(
                        &gen, x, 12, z, biome,
                        true, false, true, 0);
                    let want = if biome
                        == BIOME_CRIMSON_FOREST
                        && (-0.75..=-0.5)
                            .contains(&secondary)
                    {
                        wart += 1;
                        "minecraft:nether_wart_block"
                    } else if (0.4..=1.0)
                        .contains(&secondary)
                    {
                        rack += 1;
                        "minecraft:netherrack"
                    } else {
                        nylium += 1;
                        if biome == BIOME_CRIMSON_FOREST {
                            "minecraft:crimson_nylium"
                        } else {
                            "minecraft:warped_nylium"
                        }
                    };
                    assert_eq!(sea, want,
                        "deep forest sea floor \
                         ({x},12,{z}) biome {biome}");
                }
                if wart >= 10 && rack >= 10
                    && nylium >= 10
                {
                    break 'scan;
                }
            }
        }
        eprintln!("deep forest sea floor: wart {wart} \
                   rack {rack} nylium {nylium}");
        assert!(wart > 0, "no deep crimson sea wart");
        assert!(rack > 0, "no deep forest sea netherrack");
        assert!(nylium > 0, "no deep forest sea nylium");
    }

    /// Hell shore-adjustments lane pin: BDS hell's
    /// two surface-material adjustments (gravel
    /// top+sea_floor at noise_range [-1.0, -0.4],
    /// soul_sand top+mid+sea_floor at [0.4, 1.0],
    /// both height_range sea_level-3..=+2 =
    /// y29..=34) paint exact materials at exposed
    /// hell cells supplied directly to the
    /// solid-facts entry -- sea floor y29/y31 and
    /// top face y32/y34 -- netherrack outside both
    /// ranges, never the shore magma hash; and
    /// the adjustment does not leak outside the
    /// height band (no soul_sand at y28/y35,
    /// where the local shore hash still runs).
    /// Counts printed, existence pinned; BDS diff
    /// owns exact patch density/frequency scale.
    #[test]
    fn bh_nether_bds_hell_shore_adjustments() {
        let gen = Gen::new(WORLD_SEED);
        let (mut gravel, mut soul, mut rack) =
            (0usize, 0, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let secondary =
                    velors_surface_secondary(&gen, x, z);
                let want = if (-1.0..=-0.4)
                    .contains(&secondary)
                {
                    gravel += 1;
                    "minecraft:gravel"
                } else if (0.4..=1.0).contains(&secondary) {
                    soul += 1;
                    "minecraft:soul_sand"
                } else {
                    rack += 1;
                    "minecraft:netherrack"
                };
                for y in [29, 31, 32, 34] {
                    assert_eq!(
                        nether_terrain_name_solid(
                            &gen, x, y, z, BIOME_HELL,
                            true, false, true, 0),
                        want,
                        "hell shore ({x},{y},{z})");
                }
                for y in [28, 35] {
                    assert_ne!(
                        nether_terrain_name_solid(
                            &gen, x, y, z, BIOME_HELL,
                            true, false, true, 0),
                        "minecraft:soul_sand",
                        "hell adjustment leaked \
                         ({x},{y},{z})");
                }
                if gravel >= 10 && soul >= 10
                    && rack >= 10
                {
                    break 'scan;
                }
            }
        }
        eprintln!("hell shore adjustments: gravel \
                   {gravel} soul {soul} rack {rack}");
        assert!(gravel > 0, "no hell shore gravel");
        assert!(soul > 0, "no hell shore soul sand");
        assert!(rack > 0, "no hell shore netherrack");
    }

    /// Hell sea-floor-depth lane pin: BDS hell
    /// sea_floor_depth 7 paints the adjustment
    /// material (gravel [-1.0, -0.4], soul_sand
    /// [0.4, 1.0] on Velors's surface_secondary)
    /// in every layer 1..=6 below an exposed
    /// sea-floor surface at y29/y30 supplied
    /// directly to the solid-facts entry (run =
    /// solid cells above), and does not leak to
    /// the 8th layer (run 7), below a y31
    /// shoreline top face or a y32 top face
    /// (mid_material remainder), or into a
    /// forest column. Counts printed, existence
    /// pinned; BDS diff owns exact density.
    #[test]
    fn bh_nether_bds_hell_sea_floor_depth() {
        let gen = Gen::new(WORLD_SEED);
        let (mut gravel, mut soul) = (0usize, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let secondary =
                    velors_surface_secondary(&gen, x, z);
                let want = if (-1.0..=-0.4)
                    .contains(&secondary)
                {
                    gravel += 1;
                    Some("minecraft:gravel")
                } else if (0.4..=1.0).contains(&secondary) {
                    soul += 1;
                    Some("minecraft:soul_sand")
                } else {
                    None
                };
                if let Some(want) = want {
                    // Surfaces y29 (run 6 from y23,
                    // the 7th sea-floor layer) and
                    // y30 (run 1 from y29).
                    for (y, run) in [(23, 6), (29, 1),
                                     (24, 6)] {
                        assert_eq!(
                            nether_terrain_name_solid(
                                &gen, x, y, z, BIOME_HELL,
                                true, true, true, run),
                            want,
                            "hell sea floor depth \
                             ({x},{y},{z}) run {run}");
                    }
                }
                if (0.4..=1.0).contains(&secondary) {
                    // No leak: 8th layer under a
                    // y29 surface, below y31/y32
                    // top faces, forest column.
                    for (y, run, biome) in [
                        (22, 7, BIOME_HELL),
                        (25, 6, BIOME_HELL),
                        (26, 6, BIOME_HELL),
                        (23, 6, BIOME_CRIMSON_FOREST),
                    ] {
                        assert_ne!(
                            nether_terrain_name_solid(
                                &gen, x, y, z, biome,
                                true, true, true, run),
                            "minecraft:soul_sand",
                            "hell sea floor leaked \
                             ({x},{y},{z}) run {run} \
                             biome {biome}");
                    }
                }
                if gravel >= 10 && soul >= 10 {
                    break 'scan;
                }
            }
        }
        eprintln!("hell sea floor depth: gravel \
                   {gravel} soul {soul}");
        assert!(gravel > 0, "no hell sea-floor gravel");
        assert!(soul > 0, "no hell sea-floor soul sand");
    }

    /// Hell soul mid-material lane pin: BDS hell's
    /// soul_sand adjustment (top+mid+sea_floor at
    /// noise_range [0.4, 1.0], height_range
    /// sea_level-3..=+2) paints soul_sand in the
    /// single layer directly below an exposed
    /// hell top face at y31..=34 supplied to the
    /// solid-facts entry (run 1), and does not
    /// leak deeper (run 2: no mid thickness on
    /// disk, none invented), above the height
    /// band (y35 top face), into gravel-range
    /// columns (that adjustment names no
    /// mid_material), or into a forest column.
    /// Counts printed, existence pinned; BDS diff
    /// owns mid thickness/density.
    #[test]
    fn bh_nether_bds_hell_soul_mid_material() {
        let gen = Gen::new(WORLD_SEED);
        let (mut soul, mut gravel) = (0usize, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let secondary =
                    velors_surface_secondary(&gen, x, z);
                if (0.4..=1.0).contains(&secondary) {
                    soul += 1;
                    for surface_y in [31, 32, 34] {
                        assert_eq!(
                            nether_terrain_name_solid(
                                &gen, x, surface_y - 1, z,
                                BIOME_HELL, true, true,
                                true, 1),
                            "minecraft:soul_sand",
                            "hell soul mid ({x},{},{z})",
                            surface_y - 1);
                    }
                    for (y, run, biome) in [
                        (30, 2, BIOME_HELL),
                        (34, 1, BIOME_HELL),
                        (31, 1, BIOME_CRIMSON_FOREST),
                    ] {
                        assert_ne!(
                            nether_terrain_name_solid(
                                &gen, x, y, z, biome,
                                true, true, true, run),
                            "minecraft:soul_sand",
                            "hell soul mid leaked \
                             ({x},{y},{z}) run {run} \
                             biome {biome}");
                    }
                } else if (-1.0..=-0.4)
                    .contains(&secondary)
                {
                    gravel += 1;
                    assert_ne!(
                        nether_terrain_name_solid(
                            &gen, x, 31, z, BIOME_HELL,
                            true, true, true, 1),
                        "minecraft:soul_sand",
                        "gravel adjustment painted \
                         soul mid ({x},31,{z})");
                }
                if soul >= 10 && gravel >= 10 {
                    break 'scan;
                }
            }
        }
        eprintln!("hell soul mid: soul {soul} \
                   gravel-range {gravel}");
        assert!(soul > 0, "no hell soul mid columns");
        assert!(gravel > 0, "no gravel-range columns");
    }

    /// Capped basalt floor-materials lane pin: BDS
    /// basalt_deltas `minecraft:capped_surface`
    /// floor_materials are exactly [basalt,
    /// blackstone], so an exposed delta floor
    /// supplied to the solid-facts entry -- top
    /// face y40 (including the depth >= 5 columns
    /// that used to paint magma), sea floor y28
    /// and deep floor y12 (below the old y24 shore
    /// band) -- paints blackstone at Velors
    /// surface depth <= 1 and basalt otherwise,
    /// never magma or gravel; magma stays
    /// delta_feature's overlay stamp. A hell top
    /// face at y40 paints neither capped material.
    /// Counts printed, existence pinned; BDS diff
    /// owns the selection noise/density.
    #[test]
    fn bh_nether_bds_capped_basalt_floor_materials() {
        let gen = Gen::new(WORLD_SEED);
        let (mut basalt, mut blackstone, mut deep) =
            (0usize, 0, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                let depth =
                    velors_surface_depth(&gen, x, z);
                let want = if depth <= 1 {
                    "minecraft:blackstone"
                } else {
                    "minecraft:basalt"
                };
                for y in [40, 28, 12] {
                    assert_eq!(
                        nether_terrain_name_solid(
                            &gen, x, y, z,
                            BIOME_BASALT_DELTAS, true,
                            false, true, 0),
                        want,
                        "delta capped floor \
                         ({x},{y},{z}) depth {depth}");
                }
                if depth <= 1 {
                    blackstone += 1;
                } else {
                    basalt += 1;
                    if depth >= 5 {
                        deep += 1;
                    }
                }
                assert_eq!(
                    nether_terrain_name_solid(
                        &gen, x, 40, z, BIOME_HELL, true,
                        false, true, 0),
                    "minecraft:netherrack",
                    "capped floor leaked into hell \
                     ({x},40,{z})");
                if basalt >= 10 && blackstone >= 10
                    && deep >= 10
                {
                    break 'scan;
                }
            }
        }
        eprintln!("capped basalt floor: basalt {basalt} \
                   blackstone {blackstone} \
                   depth>=5 {deep}");
        assert!(basalt > 0, "no basalt delta floor");
        assert!(blackstone > 0,
                "no blackstone delta floor");
        assert!(deep > 0, "no depth>=5 delta floor");
    }

    /// Capped basalt floor, real routing pin: the
    /// materials pin above supplies fabricated
    /// solid facts to `nether_terrain_name_solid`;
    /// this one proves the production chunk path
    /// (`generate_dimension_chunk` ->
    /// `generate_dimension_chunk_options`: biome
    /// from `nether_biome_at` into `chunk.biomes`,
    /// solid/above/below/run facts from the chunk
    /// density grid) actually delivers exposed
    /// basalt-deltas floors as the BDS capped
    /// [basalt, blackstone] list, above the lava
    /// (top face) and under it (sea floor) alike.
    /// Cells the decor/structure overlay owns are
    /// excluded and counted, not silently passed:
    /// overlay precedence over terrain is the
    /// chunk fill's stated rule (delta_feature
    /// magma etc. stamp over the floor). Bedrock-
    /// gradient cells are likewise not floor
    /// material. Counts printed; existence of
    /// both materials and both height bands
    /// pinned, no invented density.
    #[test]
    fn bh_nether_bds_capped_basalt_floor_real_chunk_routing() {
        let gen = Gen::new(WORLD_SEED);
        let (mut basalt, mut blackstone) = (0usize, 0usize);
        let (mut above_lava, mut under_lava) = (0usize, 0usize);
        let (mut overlay_owned, mut chunks) = (0usize, 0usize);
        'scan: for cx in (-128..=128).step_by(4) {
            for cz in (-128..=128).step_by(4) {
                if nether_biome_at(&gen, cx * 16 + 8,
                                   cz * 16 + 8)
                    != BIOME_BASALT_DELTAS
                {
                    continue;
                }
                let delta_cols = nether_columns(&gen, cx, cz)
                    .iter()
                    .filter(|c| c.2 == BIOME_BASALT_DELTAS)
                    .count();
                if delta_cols < 128 {
                    continue;
                }
                chunks += 1;
                let chunk = generate_dimension_chunk(
                    cx, cz, DIM_NETHER, WORLD_SEED);
                let overlay = dim_chunk_overlay(
                    DIM_NETHER, cx, cz, WORLD_SEED);
                for lx in 0..16 {
                    for lz in 0..16 {
                        // Biome as routed into the
                        // chunk, not re-derived.
                        if chunk.biomes
                            [(lx * 16 + lz) as usize]
                            != BIOME_BASALT_DELTAS
                        {
                            continue;
                        }
                        let (x, z) =
                            (cx * 16 + lx, cz * 16 + lz);
                        let want = if velors_surface_depth(
                            &gen, x, z) <= 1
                        {
                            "minecraft:blackstone"
                        } else {
                            "minecraft:basalt"
                        };
                        for y in 0..=120 {
                            // Real exposed floor: solid
                            // with open volume above, on
                            // the same density grid the
                            // chunk fill read.
                            if !nether_solid(&gen, x, y, z)
                                || nether_solid(
                                    &gen, x, y + 1, z)
                                || nether_bedrock_at(
                                    &gen, x, y, z)
                            {
                                continue;
                            }
                            if overlay
                                .contains_key(&(x, y, z))
                            {
                                overlay_owned += 1;
                                continue;
                            }
                            assert_eq!(
                                chunk.block_at(lx, y, lz),
                                dim_rt(want),
                                "real delta floor \
                                 ({x},{y},{z}) chunk \
                                 ({cx},{cz}) want {want}");
                            if want == "minecraft:basalt" {
                                basalt += 1;
                            } else {
                                blackstone += 1;
                            }
                            if y > NETHER_LAVA_LEVEL {
                                above_lava += 1;
                            } else {
                                under_lava += 1;
                            }
                        }
                    }
                }
                if basalt > 0 && blackstone > 0
                    && above_lava > 0 && under_lava > 0
                {
                    break 'scan;
                }
                assert!(chunks < 12,
                        "no real delta floor bands in \
                         {chunks} delta chunks: basalt \
                         {basalt} blackstone {blackstone} \
                         above {above_lava} under \
                         {under_lava}");
            }
        }
        eprintln!("capped basalt real routing: chunks \
                   {chunks} basalt {basalt} blackstone \
                   {blackstone} above-lava {above_lava} \
                   under-lava {under_lava} overlay-owned \
                   {overlay_owned}");
        assert!(chunks > 0, "no basalt-deltas chunk scanned");
        assert!(basalt > 0, "no real basalt delta floor");
        assert!(blackstone > 0,
                "no real blackstone delta floor");
        assert!(above_lava > 0,
                "no real delta floor above lava");
        assert!(under_lava > 0,
                "no real delta floor under lava");
    }
    /// Surface-parameters mid-material lane pin: BDS
    /// hell/crimson/warped `mid_material` is
    /// netherrack, so the single layer directly below
    /// an exposed top face (y35 under y36, run 1)
    /// paints netherrack in all three biomes even
    /// where the subsurface gravel/blackstone hashes
    /// would have fired; hell's soul mid adjustment
    /// still wins below a y32 top in its noise range,
    /// and capped biomes (no mid_material) do not
    /// take this branch. Counts printed, existence
    /// pinned; BDS diff owns mid thickness.
    #[test]
    fn bh_nether_bds_surface_mid_material() {
        let gen = Gen::new(WORLD_SEED);
        let (mut checked, mut hash_would_fire, mut soul) =
            (0usize, 0, 0);
        'scan: for x in -1600..1600 {
            for z in (-1600..1600).step_by(3) {
                for biome in [BIOME_HELL,
                              BIOME_CRIMSON_FOREST,
                              BIOME_WARPED_FOREST] {
                    assert_eq!(
                        nether_terrain_name_solid(
                            &gen, x, 35, z, biome, true,
                            true, true, 1),
                        "minecraft:netherrack",
                        "mid material ({x},35,{z}) \
                         biome {biome}");
                }
                checked += 1;
                if gen.hash3(x.div_euclid(2), 35 / 3,
                             z.div_euclid(2), 608) > 0.982
                    || gen.hash3(x.div_euclid(2), 35 / 4,
                                 z.div_euclid(2), 607)
                        > 0.987
                {
                    hash_would_fire += 1;
                }
                if (0.4..=1.0).contains(
                    &velors_surface_secondary(&gen, x, z))
                {
                    soul += 1;
                    assert_eq!(
                        nether_terrain_name_solid(
                            &gen, x, 31, z, BIOME_HELL,
                            true, true, true, 1),
                        "minecraft:soul_sand",
                        "soul mid precedence \
                         ({x},31,{z})");
                    assert_eq!(
                        nether_terrain_name_solid(
                            &gen, x, 31, z,
                            BIOME_CRIMSON_FOREST, true,
                            true, true, 1),
                        "minecraft:netherrack",
                        "forest mid ({x},31,{z})");
                }
                if checked >= 200 && hash_would_fire >= 3
                    && soul >= 10
                {
                    break 'scan;
                }
            }
        }
        eprintln!("surface mid: checked {checked} \
                   hash-would-fire {hash_would_fire} \
                   soul-range {soul}");
        assert!(checked > 0, "no mid columns checked");
        assert!(hash_would_fire > 0,
                "no hash-speckle mid column sampled");
        assert!(soul > 0, "no soul-range columns");
    }

    /// R45: `portal_largest_rectangle` axis normalization.
    /// Every other portal entry point maps a non-'z' axis
    /// to 'x' (`build_portal`, `portal_block_runtime`,
    /// `find_portal_frame_preferred`); the rectangle used
    /// to treat non-'x' as the z plane yet return the
    /// invalid char in `frame.axis`, splitting geometry
    /// from the `portal_axis` state. An invalid axis must
    /// now give exactly the 'x' rectangle, and a real 'z'
    /// portal must still resolve in its own plane.
    #[test]
    fn bh_portal_largest_rectangle_invalid_axis_is_x() {
        let mut cells: HashSet<(i32, i32, i32)> = HashSet::new();
        // x-plane portal: x 10..=11, y 64..=66, z 20.
        for x in 10..=11 {
            for y in 64..=66 {
                cells.insert((x, y, 20));
            }
        }
        // z-plane portal: x 5, y 64..=66, z 30..=31.
        for z in 30..=31 {
            for y in 64..=66 {
                cells.insert((5, y, z));
            }
        }
        let lookup = |x: i32, y: i32, z: i32| {
            if cells.contains(&(x, y, z)) {
                "minecraft:portal".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        let rect_x = portal_largest_rectangle(
            (10, 64, 20), 'x', &lookup).expect("x rectangle");
        assert_eq!((rect_x.axis, rect_x.plane, rect_x.u0,
                    rect_x.u1, rect_x.y0, rect_x.y1),
                   ('x', 20, 10, 11, 64, 66));
        // Invalid axis: identical frame, not a z-plane
        // rectangle labelled 'q'.
        assert_eq!(portal_largest_rectangle(
                       (10, 64, 20), 'q', &lookup),
                   Some(rect_x));
        // On the z-plane portal an invalid axis still
        // means x: only the x=5 column is in that plane.
        let rect_q_on_z = portal_largest_rectangle(
            (5, 64, 30), 'q', &lookup).expect("q rectangle");
        assert_eq!((rect_q_on_z.axis, rect_q_on_z.plane,
                    rect_q_on_z.u0, rect_q_on_z.u1),
                   ('x', 30, 5, 5));
        // A real 'z' is untouched.
        let rect_z = portal_largest_rectangle(
            (5, 64, 30), 'z', &lookup).expect("z rectangle");
        assert_eq!((rect_z.axis, rect_z.plane, rect_z.u0,
                    rect_z.u1, rect_z.y0, rect_z.y1),
                   ('z', 5, 30, 31, 64, 66));
        // Geometry/state agreement for the invalid axis.
        assert_eq!(portal_block_runtime(rect_q_on_z.axis),
                   portal_block_runtime('x'));
    }

    /// F18: an invalid `PortalFrame.axis` is x everywhere,
    /// not just at the producers R45 normalized. The frame
    /// consumers (`fill_portal_frame`, completeness via
    /// `velors_shape`, relative/exit via
    /// `velors_rectangle`) used to treat non-'x' as the z
    /// plane, and `portal_exit_position` treated a non-'x'
    /// entry axis as z, while `portal_block_runtime` wrote
    /// `portal_axis=x` for the same char -- so a 'q' frame
    /// filled z-plane cells with x-axis state and exited
    /// with a spurious 90-degree yaw. A real 'z' frame and
    /// entry axis must stay z.
    #[test]
    fn bh_portal_frame_invalid_axis_is_x_everywhere() {
        let frame_x = PortalFrame { axis: 'x', plane: 20,
            u0: 10, u1: 11, y0: 64, y1: 66 };
        let frame_q = PortalFrame { axis: 'q', ..frame_x };
        let frame_z = PortalFrame { axis: 'z', plane: 5,
            u0: 10, u1: 11, y0: 40, y1: 42 };
        // Fill geometry: 'q' fills exactly the x plane.
        assert_eq!(fill_portal_frame(&frame_q),
                   fill_portal_frame(&frame_x));
        assert!(fill_portal_frame(&frame_q)
            .iter().all(|&(_, _, z)| z == 20));
        assert!(fill_portal_frame(&frame_z)
            .iter().all(|&(x, _, _)| x == 5));
        // Validity / completeness read the same plane.
        assert!(frame_q.is_valid());
        let filled: HashSet<(i32, i32, i32)> =
            fill_portal_frame(&frame_x).into_iter().collect();
        let lookup = |x: i32, y: i32, z: i32| {
            if filled.contains(&(x, y, z)) {
                "minecraft:portal".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        assert_eq!(portal_frame_portal_count(&frame_q, &lookup), 6);
        assert!(portal_frame_is_complete(&frame_q, &lookup));
        // Relative position: identical for 'q' and 'x'.
        let rel_x = portal_relative_position(
            &frame_x, (11.0, 64.0, 20.5), 0.6, 1.8);
        assert_eq!(portal_relative_position(
                       &frame_q, (11.0, 64.0, 20.5), 0.6, 1.8),
                   rel_x);
        // Exit: 'q' frame + 'q' entry == 'x' + 'x' (yaw 0);
        // a real 'z' entry into the same frame still rotates.
        let exit_x = portal_exit_position(
            &frame_x, 'x', rel_x, 0.6, 1.8);
        assert_eq!(exit_x.1, 0.0);
        assert_eq!(portal_exit_position(
                       &frame_q, 'q', rel_x, 0.6, 1.8),
                   exit_x);
        assert_eq!(portal_exit_position(
                       &frame_q, 'z', rel_x, 0.6, 1.8).1,
                   90.0);
        // Geometry/state agreement for the invalid axis.
        assert_eq!(portal_block_runtime(frame_q.axis),
                   portal_block_runtime('x'));
        assert_ne!(portal_block_runtime(frame_z.axis),
                   portal_block_runtime('x'));
    }

    /// Nether-portal frame search is overworld/nether
    /// only: an unknown dimension id must not fall
    /// through to the overworld scan. Both entry points
    /// gated only on DIM_END, so dim 99 (or -1) reported
    /// the very frame below as ignitable/found, while
    /// `find_destination_portal` already refused unknown
    /// dimensions. The End stays refused and both real
    /// portal dimensions still find the frame.
    #[test]
    fn bh_portal_frame_search_unknown_dim_is_not_overworld() {
        // 4x5 frame, interior x 10..=11, y 64..=66, z 20
        // (same fixture as
        // `portal_frame_detection_fill_and_destination`).
        let mut cells: HashSet<(i32, i32, i32)> = HashSet::new();
        for x in 9..=12 {
            cells.insert((x, 63, 20));
            cells.insert((x, 67, 20));
        }
        for y in 64..=66 {
            cells.insert((9, y, 20));
            cells.insert((12, y, 20));
        }
        let lookup = |x: i32, y: i32, z: i32| {
            if cells.contains(&(x, y, z)) {
                "minecraft:obsidian".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        let cell = (10, 64, 20);
        // Real portal dimensions still find the frame,
        // empty-frame (ignition) search included.
        for dim in [DIM_OVERWORLD, DIM_NETHER] {
            assert!(find_portal_frame(dim, cell, &lookup)
                    .is_some(), "dim {dim}");
            assert!(find_empty_portal_frame(dim, cell, 'x',
                                            &lookup)
                    .is_some(), "dim {dim}");
        }
        // End and unknown ids: no frame, either search.
        for dim in [DIM_END, 99, -1] {
            assert!(find_portal_frame(dim, cell, &lookup)
                    .is_none(), "dim {dim}");
            assert!(find_portal_frame_preferred(
                        dim, cell, 'x', &lookup)
                    .is_none(), "dim {dim}");
            assert!(find_empty_portal_frame(dim, cell, 'x',
                                            &lookup)
                    .is_none(), "dim {dim}");
        }
    }

    /// Dimension chunk/query entries are nether/end only:
    /// the overworld and unknown ids must not fall through
    /// to the End. The old else-branches ran
    /// `end_decorate` for them (chorus in a non-End
    /// overlay), reported End terrain from
    /// `dimension_generated_block` (spawn-platform
    /// obsidian for an overworld query at (100, 49, 0)),
    /// and generated a whole substitute End chunk
    /// (terrain + biome 9), flat fallback included.
    /// Query paths now read empty/air, the Result entry
    /// errors, and the infallible entry fails closed like
    /// its flat-biome panic. Real nether/end paths are
    /// untouched (positive controls below).
    #[test]
    fn bh_dimension_chunk_unknown_dim_is_not_end() {
        use crate::config::GenOptions;
        let flat = GenOptions {
            flat: true, ..GenOptions::default() };
        for dim in [DIM_OVERWORLD, 99, -1] {
            assert!(dim_decor(dim, 0, 0, WORLD_SEED).is_empty(),
                    "dim {dim} decor");
            assert!(dim_chunk_overlay(dim, 0, 0, WORLD_SEED)
                        .is_empty(),
                    "dim {dim} overlay");
            assert_eq!(
                dimension_generated_block(100, 49, 0, dim,
                                          WORLD_SEED),
                ("minecraft:air".to_string(), air_hash()),
                "dim {dim} generated block");
            // Normal and flat generation both refuse: no
            // substitute End chunk either way.
            for options in [GenOptions::default(), flat] {
                let err = generate_dimension_chunk_options_with_flat_biome(
                    0, 0, dim, WORLD_SEED, options, true,
                    Ok(crate::worldgen::BIOME_DESERT))
                    .err()
                    .unwrap_or_else(|| panic!(
                        "dim {dim} must error"));
                assert!(err.contains("not a nether/end"),
                        "dim {dim}: {err}");
            }
            let refused = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    generate_dimension_chunk_options(
                        0, 0, dim, WORLD_SEED, flat, true)
                }));
            assert!(refused.is_err(),
                    "dim {dim} infallible entry must refuse");
        }
        // Positive controls: End overlay/generated block
        // and flat nether generation still work.
        assert!(!dim_chunk_overlay(DIM_END, 0, 0, WORLD_SEED)
                    .is_empty());
        assert_eq!(
            dimension_generated_block(100, 49, 0, DIM_END,
                                      WORLD_SEED).0,
            "minecraft:obsidian");
        let chunk =
            generate_dimension_chunk_options_with_flat_biome(
                0, 0, DIM_NETHER, WORLD_SEED, flat, true,
                Ok(crate::worldgen::BIOME_DESERT)).unwrap();
        assert!(chunk.biomes.iter()
                    .all(|&b| b == crate::worldgen::BIOME_DESERT));
        let chunk = generate_dimension_chunk_options(
            0, 0, DIM_NETHER, WORLD_SEED, flat, true);
        assert!(chunk.heights.iter().all(|&h| h == 3));
    }

    /// Created-portal Y is overworld/nether only: the End
    /// and unknown ids must not fall through to the
    /// overworld surface height. The old else-branch read
    /// `gen.height_at` (overworld terrain) for every
    /// non-nether dim -- clamped into the End range for
    /// DIM_END, plain overworld Y for dim 99/-1 -- while
    /// `find_destination_portal` and both frame searches
    /// already refuse those dimensions, so a caller that
    /// skipped their gate would stamp a portal frame at a
    /// height derived from the wrong dimension's terrain.
    /// The infallible entry now fails closed, like
    /// `generate_dimension_chunk_options`; both real portal
    /// dimensions keep their in-range Y (positive controls).
    #[test]
    fn bh_safe_portal_y_unknown_dim_is_not_overworld() {
        for dim in [DIM_END, 99, -1] {
            let refused = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    safe_portal_y(dim, 0, 0, WORLD_SEED)
                }));
            assert!(refused.is_err(),
                    "dim {dim} must refuse");
        }
        for dim in [DIM_OVERWORLD, DIM_NETHER] {
            let (min_y, max_y) = dimension_y_range(dim);
            let y = safe_portal_y(dim, 0, 0, WORLD_SEED);
            assert!(y - 1 >= min_y && y + 3 <= max_y,
                    "dim {dim} y {y}");
        }
    }

    /// Extreme `PortalFrame` bounds must not wrap
    /// into validity. The fields are public, and
    /// reversed extremes (u0 = i32::MAX,
    /// u1 = i32::MIN, y0 = i32::MAX,
    /// y1 = i32::MIN + 2) made plain
    /// `u1 - u0 + 1` / `y1 - y0 + 1` panic in debug
    /// and wrap to width 2 / height 4 in release --
    /// inside Velors's valid window, so a frame
    /// spanning the i32 range backwards read as a
    /// real 2x4 portal. Full-range bounds panicked
    /// the same way. Saturating width/height keep
    /// both invalid and unfilled, a portal cell on
    /// the i32 edge has no wrapping neighbour in
    /// the connected-cells BFS, and a real frame
    /// is unchanged (positive control).
    #[test]
    fn bh_portal_frame_extreme_bounds_do_not_wrap_valid() {
        let reversed = PortalFrame {
            axis: 'x', plane: 20,
            u0: i32::MAX, u1: i32::MIN,
            y0: i32::MAX, y1: i32::MIN + 2,
        };
        assert!(!reversed.is_valid());
        assert!(fill_portal_frame(&reversed).is_empty());
        let air = |_: i32, _: i32, _: i32| {
            "minecraft:air".to_string()
        };
        assert_eq!(portal_frame_portal_count(&reversed, &air), 0);
        assert!(!portal_frame_is_complete(&reversed, &air));
        let full_range = PortalFrame {
            axis: 'x', plane: 20,
            u0: i32::MIN, u1: i32::MAX, y0: 64, y1: 66,
        };
        assert_eq!(full_range.width(), i32::MAX);
        assert!(!full_range.is_valid());
        assert!(fill_portal_frame(&full_range).is_empty());
        // Edge cell: only itself is connected, the
        // +x neighbour past i32::MAX does not wrap.
        let edge = (i32::MAX, 64, 0);
        let lookup = |x: i32, y: i32, z: i32| {
            if (x, y, z) == edge {
                "minecraft:portal".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        assert_eq!(portal_connected_cells(edge, 10, lookup),
                   vec![edge]);
        // Positive control: a real 2x3 frame.
        let real = PortalFrame { axis: 'x', plane: 20,
            u0: 10, u1: 11, y0: 64, y1: 66 };
        assert_eq!((real.width(), real.height()), (2, 3));
        assert!(real.is_valid());
        assert_eq!(fill_portal_frame(&real).len(), 6);
    }

    /// Regression: `from_velors_shape` derived the far
    /// edges with plain arithmetic, so a valid-width
    /// shape whose `bottom_left` sits at an i32 extreme
    /// (frame search at the world edge) panicked in
    /// debug and wrapped the frame to the far side in
    /// release. Unrepresentable edges are None, as in
    /// `portal_largest_rectangle`; real shapes on both
    /// axes convert exactly (positive controls).
    #[test]
    fn bh_portal_shape_extreme_edges_fail_closed() {
        use velors_core::geometry::Direction;
        let shape = |x_axis: bool, bottom: (i32, i32, i32)| {
            velors_world::level::portal::PortalShape {
                x_axis,
                right: if x_axis {
                    Direction::West
                } else {
                    Direction::South
                },
                bottom_left:
                    velors_core::position::BlockPos::new(
                        bottom.0, bottom.1, bottom.2),
                width: 2,
                height: 3,
                portal_blocks: 0,
            }
        };
        // x-axis: u0 = bottom.x - 1 underflows at MIN.
        assert_eq!(PortalFrame::from_velors_shape(
            shape(true, (i32::MIN, 64, 20))), None);
        // Either axis: y1 = bottom.y + 2 overflows at MAX.
        assert_eq!(PortalFrame::from_velors_shape(
            shape(true, (11, i32::MAX, 20))), None);
        assert_eq!(PortalFrame::from_velors_shape(
            shape(false, (5, i32::MAX, 10))), None);
        // z-axis: u1 = bottom.z + 1 overflows at MAX.
        assert_eq!(PortalFrame::from_velors_shape(
            shape(false, (5, 64, i32::MAX))), None);
        // Positive controls: exact conversion, both axes.
        assert_eq!(PortalFrame::from_velors_shape(
            shape(true, (11, 64, 20))),
            Some(PortalFrame { axis: 'x', plane: 20,
                u0: 10, u1: 11, y0: 64, y1: 66 }));
        assert_eq!(PortalFrame::from_velors_shape(
            shape(false, (5, 64, 10))),
            Some(PortalFrame { axis: 'z', plane: 5,
                u0: 10, u1: 11, y0: 64, y1: 66 }));
    }

    /// The wave-5 stamp-shape guards are fail-closed
    /// against a vendored change emitting a far cell,
    /// but plain `i32::abs` defeated them at the edge:
    /// `i32::MIN.abs()` panics in debug and wraps
    /// negative in release, so a podium cell at
    /// x/z = i32::MIN passed `abs() <= 3` and was
    /// stamped, and far torch/gateway cells panicked
    /// on the abs sum / centre subtraction. Extreme
    /// cells must simply be rejected; real cells at
    /// the shape boundary still pass (positive
    /// controls).
    #[test]
    fn bh_stamp_shape_guards_reject_i32_extremes() {
        for pos in [
            (i32::MIN, END_EXIT_PORTAL_Y, 0),
            (0, END_EXIT_PORTAL_Y, i32::MIN),
            (i32::MAX, END_EXIT_PORTAL_Y, i32::MIN),
        ] {
            assert!(!podium_cell_in_shape(
                pos, "minecraft:bedrock"), "{pos:?}");
        }
        assert!(podium_cell_in_shape(
            (3, END_EXIT_PORTAL_Y, -3), "minecraft:bedrock"));
        for pos in [
            (i32::MIN, END_EXIT_PORTAL_Y + 2, 0),
            (i32::MAX, END_EXIT_PORTAL_Y + 2, i32::MAX),
        ] {
            assert!(!podium_torch_allowed(pos, "north"),
                    "{pos:?}");
        }
        assert!(podium_torch_allowed(
            (1, END_EXIT_PORTAL_Y + 2, 0), "east"));
        // Real ring centre, far cell: the subtraction
        // itself overflowed before the abs.
        let centre = END_GATEWAY_POSITIONS[0];
        for pos in [
            (i32::MIN, centre.1, centre.2),
            (centre.0, i32::MIN, centre.2),
            (centre.0, centre.1, i32::MAX),
        ] {
            assert!(!gateway_cell_in_shape(
                centre, pos, "minecraft:bedrock"),
                "{pos:?}");
        }
        assert!(gateway_cell_in_shape(
            centre,
            (centre.0 + 1, centre.1 + 2, centre.2 - 1),
            "minecraft:bedrock"));
    }

    /// Chunk column fills read one density grid for all
    /// 256 columns instead of re-entering the grid cache
    /// per column; the values and lx*16+lz order must stay
    /// exactly the point API's. A fresh seed keeps this on
    /// the cache-miss (grid) path, a negative chunk pins
    /// the local-index mapping, and the second call pins
    /// the fully-cached path (which fetches no grid).
    #[test]
    fn bh_chunk_columns_single_grid_match_point_api() {
        let gen = Gen::new(
            WORLD_SEED.wrapping_add(987_654_321));
        let (cx, cz) = (-7, 11);
        let nether = nether_columns(&gen, cx, cz);
        assert_eq!(nether.len(), 256);
        for lx in 0..16 {
            for lz in 0..16 {
                assert_eq!(
                    nether[(lx * 16 + lz) as usize],
                    nether_column(
                        &gen, cx * 16 + lx, cz * 16 + lz),
                    "nether lx {lx} lz {lz}");
            }
        }
        assert_eq!(nether_columns(&gen, cx, cz), nether);
        let end = end_columns(&gen, cx, cz);
        assert_eq!(end.len(), 256);
        for lx in 0..16 {
            for lz in 0..16 {
                assert_eq!(
                    end[(lx * 16 + lz) as usize],
                    end_column(
                        &gen, cx * 16 + lx, cz * 16 + lz),
                    "end lx {lx} lz {lz}");
            }
        }
        assert_eq!(end_columns(&gen, cx, cz), end);
    }

    /// Regression: `fill_portal_frame` generates the
    /// interior directly in sorted (u, y) order and
    /// `portal_frame_portal_count` counts in place,
    /// instead of materialising + sorting a Vec (and,
    /// for the count, allocating one at all). The
    /// exact cell order for both axes, the partial
    /// count, and the invalid-frame no-probe
    /// behaviour must match the old fill-based code.
    #[test]
    fn bh_portal_fill_order_and_count_in_place() {
        let frame_x = PortalFrame { axis: 'x', plane: 20,
            u0: 10, u1: 11, y0: 64, y1: 66 };
        assert_eq!(fill_portal_frame(&frame_x), vec![
            (10, 64, 20), (10, 65, 20), (10, 66, 20),
            (11, 64, 20), (11, 65, 20), (11, 66, 20),
        ]);
        let frame_z = PortalFrame { axis: 'z', plane: 5,
            u0: 10, u1: 11, y0: 40, y1: 42 };
        assert_eq!(fill_portal_frame(&frame_z), vec![
            (5, 40, 10), (5, 41, 10), (5, 42, 10),
            (5, 40, 11), (5, 41, 11), (5, 42, 11),
        ]);
        // Partial fill: exactly the interior is probed,
        // once per cell, and only portal cells count.
        let probes = std::cell::Cell::new(0);
        let lookup = |x: i32, y: i32, z: i32| {
            probes.set(probes.get() + 1);
            if (x, y, z) == (10, 64, 20)
                || (x, y, z) == (11, 66, 20)
            {
                "minecraft:portal".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        assert_eq!(
            portal_frame_portal_count(&frame_x, &lookup), 2);
        assert_eq!(probes.get(), 6);
        assert!(!portal_frame_is_complete(&frame_x, &lookup));
        // Invalid frame: empty fill, zero count, and
        // the lookup is never probed.
        let invalid = PortalFrame { axis: 'x', plane: 20,
            u0: 10, u1: 10, y0: 64, y1: 66 };
        assert!(fill_portal_frame(&invalid).is_empty());
        let probes_before = probes.get();
        assert_eq!(
            portal_frame_portal_count(&invalid, &lookup), 0);
        assert_eq!(probes.get(), probes_before);
    }

    /// Regression: `find_destination_portal` gates
    /// candidates on the square 128 radius and the
    /// destination build height BEFORE probing
    /// `name_at`, so a long edited-portal list costs
    /// integer compares for far/stale entries instead
    /// of a world lookup + String allocation each.
    /// The gate is inclusive (128 links, per the
    /// linking-rules test), i32-extreme candidates do
    /// not overflow, and the result is unchanged.
    #[test]
    fn bh_destination_portal_gates_before_probing() {
        let probes = std::cell::Cell::new(0);
        let lookup = |x: i32, y: i32, z: i32| {
            probes.set(probes.get() + 1);
            if (x, y, z) == (128, 64, 128) {
                "minecraft:portal".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };
        // Far on x, far on z, just past the gate, above
        // the nether roof and below its floor: none of
        // these may be probed. Only the boundary
        // candidate is, plus the one descent check
        // below it.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0),
            &[(i32::MAX, 64, 0), (0, 64, i32::MIN),
              (129, 64, 0), (0, 64, -129),
              (0, 128, 0), (0, -1, 0),
              (128, 64, 128)],
            &lookup),
            Some((128.5, 64.0, 128.5)));
        assert_eq!(probes.get(), 2);
        // All candidates gated out: None, zero probes.
        assert_eq!(find_destination_portal(
            DIM_NETHER, (0, 64, 0),
            &[(i32::MIN, 64, i32::MAX), (0, 200, 0)],
            &lookup),
            None);
        assert_eq!(probes.get(), 2);
    }

    /// Regression (speed, output-identical): surface
    /// depth is sampled only by the biome arms that read
    /// it (wastes shore / forest adjustments no longer
    /// pay for a discarded sample), and the End terrain
    /// fill caps at y127 when the table air id is the
    /// prefill id instead of rewriting 32k air cells.
    /// Pins: every biome's exposed-surface name at y64
    /// stays in its arm's outcome set (wastes exactly
    /// netherrack above the shore band), deterministic
    /// on repeat, and every End cell above y127 is the
    /// overlay stamp or air, exactly as the uncapped
    /// fill left it.
    #[test]
    fn bh_lazy_surface_depth_and_end_fill_cap() {
        let gen = Gen::new(WORLD_SEED);
        // Exposed surface cell: solid, air above, solid
        // below, no run above.
        let surface_name = |biome: i32, x: i32, z: i32| {
            nether_terrain_name_solid(
                &gen, x, 64, z, biome, true, false, true, 0)
        };
        for (x, z) in [(0, 0), (37, -91), (-1234, 567)] {
            assert_eq!(surface_name(BIOME_HELL, x, z),
                       "minecraft:netherrack",
                       "wastes surface {x},{z}");
            for (biome, allowed) in [
                (BIOME_CRIMSON_FOREST,
                 &["minecraft:nether_wart_block",
                   "minecraft:netherrack",
                   "minecraft:crimson_nylium"][..]),
                (BIOME_WARPED_FOREST,
                 &["minecraft:netherrack",
                   "minecraft:warped_nylium"][..]),
                (BIOME_SOULSAND_VALLEY,
                 &["minecraft:soul_sand",
                   "minecraft:soul_soil"][..]),
                (BIOME_BASALT_DELTAS,
                 &["minecraft:blackstone",
                   "minecraft:basalt"][..]),
            ] {
                let name = surface_name(biome, x, z);
                assert!(allowed.contains(&name),
                        "biome {biome} surface {x},{z}: {name}");
                assert_eq!(surface_name(biome, x, z), name,
                           "biome {biome} surface {x},{z} \
                            must be deterministic");
            }
        }
        let chunk = generate_dimension_chunk(
            0, 0, DIM_END, WORLD_SEED);
        let overlay = dim_chunk_overlay(
            DIM_END, 0, 0, WORLD_SEED);
        let air = dim_rt("minecraft:air");
        for lx in 0..16 {
            for lz in 0..16 {
                for y in 128..=255 {
                    let want = overlay
                        .get(&(lx, y, lz))
                        .copied()
                        .unwrap_or(air);
                    assert_eq!(chunk.block_at(lx, y, lz), want,
                               "end cell {lx},{y},{lz} above \
                                the terrain cap");
                }
            }
        }
    }

    /// Speed regression: stamp reads must consult the
    /// overlay directly, never copy its whole key set
    /// into a fresh HashSet per attempt (the outcome is
    /// computed before any stamp mutates the overlay, so
    /// the copy answered identically at O(overlay) cost).
    /// Behaviour pin: an occupied cell reads as
    /// stone/occupied even over bedrock terrain, and an
    /// unoccupied cell falls through to the terrain name.
    #[test]
    fn bh_stamp_reads_overlay_without_key_copy() {
        const SRC: &str = include_str!("dimensions.rs");
        let needle = concat!(
            "overlay.keys().copied()", ".collect()");
        assert!(!SRC.contains(needle),
                "stamp read copied the overlay key set");
        let gen = Gen::new(WORLD_SEED);
        let mut overlay = Overlay::default();
        overlay.insert((0, 0, 0), 12345);
        let read = nether_column_read(&gen, &overlay);
        assert_eq!(read(0, 0, 0), Some("minecraft:stone"));
        drop(read);
        let empty = Overlay::default();
        let read = nether_column_read(&gen, &empty);
        assert_eq!(read(0, 0, 0), Some("minecraft:bedrock"));
    }

    /// Speed regression: the nether terrain facts come
    /// from one column profile / one reverse above-run
    /// pass, never from per-neighbour `nether_solid`
    /// calls (each re-entered the density-grid cache)
    /// or a per-cell rescan in the chunk fill. The
    /// counts must stay exactly the naive scan's,
    /// roof and cap included.
    #[test]
    fn bh_capped_above_runs_matches_naive_scan() {
        const SRC: &str = include_str!("dimensions.rs");
        let point_needle = concat!(
            "nether_solid(gen, x, y", " + d, z)");
        assert!(!SRC.contains(point_needle),
                "point terrain name rescans via nether_solid");
        let fill_needle = concat!(
            "solid[(y + d) as usize]\n",
            "                        })");
        assert!(!SRC.contains(fill_needle),
                "chunk fill rescans above-run per cell");
        let mut profiles: Vec<[bool; 128]> = vec![
            [false; 128],
            [true; 128],
            std::array::from_fn(|y| y % 2 == 0),
            std::array::from_fn(|y| y >= 120),
            std::array::from_fn(|y| (64..72).contains(&y)),
        ];
        // Deterministic pseudo-random profiles (LCG),
        // no seed or count invented from generation.
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..64 {
            profiles.push(std::array::from_fn(|_| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                state >> 63 == 1
            }));
        }
        for solid in &profiles {
            let runs = capped_above_runs(solid);
            for y in 0..128usize {
                let naive = (1..=7usize)
                    .take_while(|&d| {
                        y + d < 128 && solid[y + d]
                    })
                    .count() as i32;
                assert_eq!(runs[y], naive,
                           "above_run at y={y}");
            }
        }
        // Point API still agrees with the profile facts
        // it now reads (bedrock ends are gradient-certain
        // in every column).
        let gen = Gen::new(WORLD_SEED);
        assert_eq!(nether_terrain_name(&gen, 3, 0, -5, None),
                   "minecraft:bedrock");
        assert_eq!(nether_terrain_name(&gen, 3, 127, -5, None),
                   "minecraft:bedrock");
        assert_eq!(nether_terrain_name(&gen, 3, 128, -5, None),
                   "minecraft:air");
    }

    /// Speed/cache regression: origin lookups key on a
    /// byte id, never an allocated name `String`, and
    /// names the uncached body always rejects return
    /// `None` without entering (and eventually clearing)
    /// the cache. Known origins stay deterministic.
    #[test]
    fn bh_dim_origin_id_no_string_key_unknown_uncached() {
        const SRC: &str = include_str!("dimensions.rs");
        let alloc_needle = concat!(
            "let key = (name.to_", "string(), region_x");
        assert!(!SRC.contains(alloc_needle),
                "origin lookup allocates a String cache key");
        let ids = [
            dim_structure_origin_id("nether_fortress"),
            dim_structure_origin_id("bastion_remnant"),
            dim_structure_origin_id("ruined_portal_nether"),
            dim_structure_origin_id("end_city"),
        ];
        assert!(ids.iter().all(Option::is_some));
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 4,
                   "known origin ids must be distinct");
        for unknown in ["", "end_main_island", "End_City",
                        "end_city ", "minecraft:end_city"] {
            assert_eq!(dim_structure_origin_id(unknown), None,
                       "{unknown:?}");
            assert_eq!(dimension_structure_origin(
                unknown, 3, -4, WORLD_SEED), None, "{unknown:?}");
        }
        let first = dimension_structure_origin(
            "ruined_portal_nether", -3, -3, WORLD_SEED);
        assert!(first.is_some());
        assert_eq!(dimension_structure_origin(
            "ruined_portal_nether", -3, -3, WORLD_SEED), first);
        assert_eq!(dimension_structure_origin(
            "end_city", 0, 0, WORLD_SEED), None);
    }

    /// Speed regression: biome overrides are collected
    /// for this chunk once (`local_biome_overrides`)
    /// instead of a HashMap probe per chunk cell
    /// (32k nether / 65k End) whenever any override
    /// exists anywhere. The collected set must be
    /// exactly the old probe's hit set -- chunk x/z
    /// and y in 0..biome_subs*16, boundaries included,
    /// negative chunks included -- on both the sparse
    /// scan and the dense (map larger than the cell
    /// count) probe path, and the encoded payload
    /// must be byte-identical whether far-away
    /// overrides ride along or not, while a real
    /// in-chunk override still changes it.
    #[test]
    fn bh_local_biome_overrides_match_probe_hit_set() {
        // Sparse scan, nether-shaped 8 sections,
        // negative chunk origin (-16, -32).
        let mut overrides: HashMap<(i32, i32, i32), i32> =
            HashMap::new();
        overrides.insert((-16, 0, -32), 11); // lx0 lz0 y0
        overrides.insert((-1, 127, -17), 12); // lx15 lz15 top
        overrides.insert((-9, 64, -25), 13);
        overrides.insert((-17, 0, -32), 21); // x west outside
        overrides.insert((0, 0, -32), 22); // x east outside
        overrides.insert((-16, 0, -33), 23); // z north outside
        overrides.insert((-16, 0, -16), 24); // z south outside
        overrides.insert((-16, -1, -32), 25); // below sections
        overrides.insert((-16, 128, -32), 26); // above sections
        let mut local =
            local_biome_overrides(-1, -2, 8, &overrides);
        local.sort_unstable();
        assert_eq!(local, vec![
            (0, 0, 0, 0, 11),
            (4, 7, 7, 0, 13),
            (7, 15, 15, 15, 12),
        ]);
        assert!(local_biome_overrides(-1, -2, 0, &overrides)
                    .is_empty());
        // Dense path: 1 section = 4096 cells, map of
        // 4097 entries forces the per-cell probe; the
        // hit set is the same single local cell.
        let mut dense: HashMap<(i32, i32, i32), i32> =
            HashMap::new();
        dense.insert((3, 5, 4), 77);
        for i in 0..4096 {
            dense.insert((1000 + i, 0, 1000), 1);
        }
        assert_eq!(local_biome_overrides(0, 0, 1, &dense),
                   vec![(0, 3, 4, 5, 77)]);
        // Payload: far/above-roof overrides change no
        // byte; in-chunk overrides (a biome id no
        // nether column carries) do.
        let local_only: HashMap<(i32, i32, i32), i32> =
            [((0, 0, 0), BIOME_THE_END),
             ((15, 127, 15), BIOME_THE_END)]
            .into_iter().collect();
        let mut with_far = local_only.clone();
        with_far.insert((1000, 64, 1000), BIOME_THE_END);
        with_far.insert((0, 128, 0), BIOME_THE_END);
        with_far.insert((-1, 0, 0), BIOME_THE_END);
        let (_, payload_local) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None,
            Some(&local_only));
        let (_, payload_far) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None,
            Some(&with_far));
        assert_eq!(payload_far, payload_local);
        let (_, payload_none) = dimension_chunk_payload(
            0, 0, DIM_NETHER, WORLD_SEED, None, None);
        assert_ne!(payload_local, payload_none);
    }

    /// `column_bedrock_name` allocation pin: plant
    /// collapses and already-prefixed names are
    /// borrowed (no per-cell `String`), only a short
    /// unprefixed name owns its built `minecraft:`
    /// form; the text is the old `String`'s exactly,
    /// including the empty / bare-prefix edges.
    #[test]
    fn bh_column_bedrock_name_borrows_prefixed() {
        use std::borrow::Cow;
        for (cell, want) in [
            ("weeping_vines_plant",
             "minecraft:weeping_vines"),
            ("minecraft:weeping_vines_plant",
             "minecraft:weeping_vines"),
            ("twisting_vines_plant",
             "minecraft:twisting_vines"),
            ("minecraft:twisting_vines_plant",
             "minecraft:twisting_vines"),
            ("minecraft:stone", "minecraft:stone"),
            ("minecraft:", "minecraft:"),
        ] {
            assert!(matches!(
                column_bedrock_name(cell),
                Cow::Borrowed(got) if got == want),
                "{cell} must borrow {want}");
        }
        for (cell, want) in [
            ("twisting_vines", "minecraft:twisting_vines"),
            ("stone", "minecraft:stone"),
            ("", "minecraft:"),
        ] {
            assert!(matches!(
                column_bedrock_name(cell),
                Cow::Owned(ref got) if got == want),
                "{cell} must own {want}");
        }
    }

    /// Overflow pin: a far caller-supplied region must
    /// yield no origin, not a debug panic or a release
    /// wrap to the opposite side of the world (which
    /// then passed the biome/column gates and was
    /// cached). Both nether-complex names are checked
    /// at each extreme: exactly one of them passes the
    /// fortress/bastion draw, so the pair cannot both
    /// be None for the old wrapped arithmetic unless
    /// the bastion biome gate also fired. The helper's
    /// representable boundary is exact, and ordinary
    /// origins keep the plain formula's values.
    #[test]
    fn bh_structure_origin_far_region_no_wrap() {
        for name in ["nether_fortress", "bastion_remnant",
                     "ruined_portal_nether", "end_city"] {
            for (rx, rz) in [(i32::MAX, 0), (i32::MIN, 0),
                             (0, i32::MAX), (0, i32::MIN),
                             (100_000_000, -100_000_000)] {
                assert_eq!(
                    dimension_structure_origin(
                        name, rx, rz, WORLD_SEED),
                    None, "{name} at region ({rx}, {rz})");
            }
        }
        // Plain-formula values, unchanged.
        assert_eq!(dim_structure_origin_coord(0, 27, 2),
                   Some(40));
        assert_eq!(dim_structure_origin_coord(-1, 27, 2),
                   Some(-392));
        assert_eq!(dim_structure_origin_coord(3, 40, 24),
                   Some(2312));
        // Exact i32 boundary of `chunk * 16 + 8`.
        assert_eq!(
            dim_structure_origin_coord(134_217_727, 1, 0),
            Some(2_147_483_640));
        assert_eq!(
            dim_structure_origin_coord(134_217_728, 1, 0),
            None);
        assert_eq!(
            dim_structure_origin_coord(-134_217_728, 1, 0),
            Some(-2_147_483_640));
        assert_eq!(
            dim_structure_origin_coord(-134_217_729, 1, 0),
            None);
        // Ordinary origins still land in their region.
        let (ox, oz) = dimension_structure_origin(
            "ruined_portal_nether", -3, -3, WORLD_SEED)
            .expect("ruined portal origin");
        assert!((-3 * 40 * 16..-2 * 40 * 16).contains(&ox));
        assert!((-3 * 40 * 16..-2 * 40 * 16).contains(&oz));
    }

    /// Overflow pin: extreme caller-supplied chunk
    /// coords must fail closed, not panic in debug /
    /// wrap in release. The old plain arithmetic
    /// overflowed at `cx * 16 + 8` (structure centre),
    /// `cx - reach` (region scan), the `cx * 16`
    /// overlay bounds and `cx.abs()` at `i32::MIN`
    /// (main-island gate). The guard's representable
    /// boundary is exact, and ordinary chunks are
    /// unaffected.
    #[test]
    fn bh_dim_chunk_extreme_coords_fail_closed() {
        // Exact i32 boundary of the 3x3 neighbourhood.
        assert!(dim_chunk_neighbourhood_fits_i32(
            134_217_725, -134_217_726));
        assert!(!dim_chunk_neighbourhood_fits_i32(
            134_217_726, 0));
        assert!(!dim_chunk_neighbourhood_fits_i32(
            -134_217_727, 0));
        assert!(dim_chunk_neighbourhood_fits_i32(0, 0));
        for dim in [DIM_NETHER, DIM_END] {
            for (cx, cz) in [(i32::MAX, 0), (i32::MIN, 0),
                             (0, i32::MAX), (0, i32::MIN),
                             (i32::MAX, i32::MIN)] {
                assert_eq!(
                    dimension_structure_at(
                        dim, cx, cz, WORLD_SEED),
                    None, "dim {dim} chunk ({cx}, {cz})");
                assert!(dim_chunk_overlay(
                    dim, cx, cz, WORLD_SEED).is_empty(),
                    "dim {dim} chunk ({cx}, {cz})");
            }
        }
    }

    /// Overflow pin: the End void-ring check in
    /// `dim_density_grid` squared the unwrapped i64
    /// block coords, so a far caller-supplied chunk
    /// panicked in debug and, in release, a wrapped
    /// r2 landing in [6400, 1000000) voided columns
    /// billions of blocks out (cx = 2^28, cz = 5
    /// wraps to exactly 6400 at lx = lz = 0). The
    /// magnitude gate must keep every far grid
    /// finite and full-size; the exact ring values
    /// for representable columns are unchanged.
    #[test]
    fn bh_end_density_grid_far_chunk_no_overflow() {
        for (cx, cz) in [(268_435_456, 5), (i32::MAX, 0),
                         (i32::MIN, i32::MIN),
                         (-268_435_456, -5)] {
            let grid =
                dim_density_grid(DIM_END, cx, cz, WORLD_SEED);
            assert_eq!(grid.len(), 16 * 128 * 16,
                       "chunk ({cx}, {cz})");
            assert!(grid.iter().all(|v| v.is_finite()),
                    "chunk ({cx}, {cz})");
        }
    }
}
