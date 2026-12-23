//! Horizon's 26.3 projection-style features
//! (`minecraft:projected_random_patchy_square` +
//! `minecraft:stepped_column_cluster`) via the vendored
//! bodies — basalt wired production with SOURCED
//! values 2026-12-18 (this pass, replacing the local
//! calibration (1,3)/(4,10)/(1,1)/(2,6)): BDS rule
//! (5/chunk, basalt_deltas, x/z [0,16], y [0,124],
//! caller-owned) + official Java 26.3 bundle on disk
//! (`worldgen-bundle/features.json`,
//! `minecraft:large_basalt_columns` +
//! `minecraft:small_basalt_columns`, gitignored, never
//! redistributed): each a weighted selector 9:1 over
//! stepped clusters (cluster_reach 5 / column_count
//! 50 vs 8 / 15; large column_reach uniform 2..3,
//! height uniform 5..10; small column_reach 1, height
//! uniform 1..4), can_replace = air tag OR lava at
//! y in [above_bottom 0, sea_level], continue_through
//! basalt, cannot_place_on =
//! `#minecraft:cannot_place_basalt_pillar_on`
//! (`worldgen-bundle/block_tags.json`: lava, bedrock,
//! magma_block, soul_sand, nether_bricks,
//! nether_brick_fence, nether_brick_stairs,
//! nether_wart, chest, spawner). Placed counts on
//! disk (`placed_features.json`): large
//! count_on_every_layer 2, small 4 — harmonized into
//! the BDS 5-attempt model as one weighted selector
//! per attempt with weights 18/2/36/4 (= placed 2/4
//! x selector 9/1; arithmetic in
//! `BASALT_COLUMNS_SOURCED_VARIANTS`), NOT a proven
//! Bedrock-engine identity: Bedrock-exact size/cap
//! remain unproven, the vanilla gate below stays
//! `Err`, and no BDS harvest diff or phone test has
//! confirmed the shape. Palette limit, stated
//! honestly: the veg palette has no nether_bricks /
//! nether_brick_fence / nether_brick_stairs, so those
//! three cannot enter the decode set (unknown names
//! error in Horizon's holder-set decode);
//! `projected_read_name` proxies them to `bedrock`
//! (predicate-equivalent for both presets here:
//! not replaceable, not continue/project-through,
//! in cannot_place_on) so the tag still refuses
//! founding on them. Ice patch wired production
//! 2026-12-18 (EXBY order) with SOURCED values,
//! not invented ones: BDS rule (2/chunk,
//! ice_plains+mutated = biome 140, x/z [0,16],
//! y = heightmap) + official Java 26.3 bundle
//! `minecraft:ice_patch` disk (radius uniform
//! 2..3, half_height 1, packed_ice, target
//! dirt/grass_block/podzol/coarse_dirt/mycelium/
//! snow_block/ice; worldgen-bundle/features.json,
//! gitignored, never redistributed) mapped to
//! patchy-square `size=(2,3)`,
//! `max_projection_height=1`. Parent-reported BDS
//! 1.21.50.10 measurement (raw harvest not in
//! tree; not re-verified this pass; seed 12345, ice_plains
//! at 864,65,-1184, 9 ticking areas radius 4,
//! LevelDB black-box): 972 packed_ice, 16
//! components; tall = ice spikes (yspan to 16),
//! flat wide ones consistent with ice_patch disks
//! (n=126 span 11x6 y59..63; n=84 span 7x10
//! y64..66) — disks cannot be cleanly isolated
//! from spikes/snow in that output, stated
//! honestly. HONEST LIMIT: Bedrock engine-internal
//! exact size/cap remain unproven and disk-vs-
//! patchy-square equivalence is the harmonization,
//! not a proven identity; the vanilla gate below
//! stays `Err`.
//!
//! VERSION CHECK FIRST (Java 26.3 vs Bedrock 1.21.50,
//! done before writing any wrapper):
//! - Vendored source is Java 26.3 by its own docs:
//!   `crates/horizon-world/src/worldgen/projected.rs:1`
//!   ("26.3 projection-style features"),
//!   `crates/horizon-core/src/version.rs` pins
//!   `VANILLA_VERSION = "26.3"`, `DATA_VERSION = 5023`,
//!   Java protocol 777. This server targets Bedrock
//!   1.21.50 / protocol 766 (Cargo.toml, src/lib.rs).
//!   Neither 26.3 type name nor its config schema
//!   exists in Bedrock 1.21.50 data: grep of the BDS
//!   1.21.50.10 definitions on disk
//!   (`tools/bds-compare/`, README pins that BDS build)
//!   for `stepped_column|projected_random|patchy` = 0.
//! - The feature FAMILIES do exist in Bedrock 1.21.50,
//!   as hardcoded engine features (rule present, no
//!   `features/*.json` body — `ls
//!   tools/bds-compare/bds/definitions/features/ |
//!   grep -cE 'basalt|ice_patch'` = 0):
//!   `feature_rules/basalt_columns_feature.json` places
//!   `minecraft:basalt_columns_feature`, surface_pass,
//!   biome tag `basalt_deltas`, 5 iterations/chunk,
//!   x/z uniform [0,16], y uniform [0,124]; and
//!   `feature_rules/ice_plains_spikes_first_ice_patch_
//!   feature.json` places `minecraft:ice_patch_feature`,
//!   first_pass, biome tags `ice_plains`+`mutated`
//!   (local `BIOME_ICE_SPIKES = 140`, worldgen.rs),
//!   2 iterations/chunk, x/z uniform [0,16],
//!   y = heightmap. So `stepped_column_cluster`
//!   LOOKS LIKE the 26.3 generalisation of basalt
//!   columns and `projected_random_patchy_square` of
//!   the ice patch — an inference from names/shapes,
//!   NOT proven equivalence with the Bedrock engine
//!   bodies. Wiring the algorithms is a hypothesis
//!   the BDS harvest diff must confirm, not a fact.
//! - What is NOT version-sound: the Bedrock engine
//!   numbers. Bedrock keeps size/reach/height/count
//!   inside the closed engine (no body JSON above).
//!   The Java 26.3 bundle IS on disk now
//!   (`worldgen-bundle/`, gitignored) and the header
//!   top quotes its basalt/ice values verbatim —
//!   re-verified against the JSON 2026-12-18 — but
//!   Java numbers harmonized into the BDS attempt
//!   model are not proven Bedrock numbers, and this
//!   file invents no "vanilla" preset values beyond
//!   that sourced table. Generic entries still take
//!   caller-supplied parameters, validated only
//!   against Horizon's own decode bounds
//!   (projected.rs: patchy `size` 1..=16,
//!   `max_projection_height` 0..=i32::MAX; cluster
//!   `cluster_reach` 0..=13, `column_count` 1..=150,
//!   `column_reach` 0..=3, `height` 1..=10). Test
//!   values in this file are never vanilla sources.
//!   Predicates, split honestly: basalt's
//!   can-replace / continue-through / cannot-place-on
//!   are the bundle's (header top); ice's
//!   project-through air/water in `ice_patch_config`
//!   remains this lane's unverified guess (the Java
//!   disk has no project-through; the caller guards
//!   stamps to the disk target set). Until a BDS
//!   harvest diff lands: algorithm wrapped, sourced
//!   Java values wired, Bedrock equivalence
//!   unverified, nothing vanilla-claimed. The only
//!   BDS-sourced numbers in this file are the rule
//!   distributions above (5 / 2 iterations, [0,16]
//!   x/z, [0,124] basalt y, heightmap ice y).
//!
//! Vendored bodies (304 lines, re-counted 2026-12-18, read whole):
//! `ProjectedPatchySquareFeature::place` samples `size`,
//! visits the `(2*size+1)^2` square (dx outer, dz
//! inner), keeps a cell when
//! `next_int_bound(size*size+1) < size*size+1-|dx|*|dz|`
//! (centre always kept), drops it while the cell below
//! matches `project_through` — the counter is checked
//! AFTER each step, so the drop is
//! `max_projection_height` steps for values >= 1 but
//! still ONE step for 0 (Horizon quirk, pinned by a
//! test below; 0 does not mean "no drop") — then
//! writes the
//! sampled state unconditionally (flags 2) — it does
//! NOT re-check that the landing cell is replaceable,
//! so `project_through`/origin choice is the caller's
//! safety. `SteppedColumnClusterFeature::place`
//! refuses unless the origin is `can_replace` over a
//! non-air, not-`cannot_place_on` support; samples
//! height, then reach = min(height, sampled
//! `cluster_reach`) (so a large `cluster_reach` with
//! small `height` does NOT spread wide), then count;
//! scatters `column_count` columns in the reach
//! square (y jitter `next_int_bound(1)` = always 0),
//! each column's `blocks_y` = height minus Manhattan
//! distance from the origin (corners can go negative
//! and are skipped), then `place_column` subtracts
//! half the in-column Manhattan step again
//! (surface/air
//! search bounded by the step, writes while
//! `can_replace`, climbs through `continue_through`,
//! flags 3). Pass-4 re-read of that walk found its
//! sharpest quirk, which the earlier tests had
//! backwards: both searches check `limit > 0` before
//! testing the cell, and the limit IS the in-column
//! Manhattan step, so the step-0 centre of every
//! column always returns `None` — a lone column at
//! the origin places NOTHING (`placed = false`), and
//! with `column_reach >= 1` each column is a ring
//! with a dead centre unless a neighbouring column
//! fills it. That is the vendored body as-is
//! (projected.rs `find_surface`/`find_air`); this
//! lane pins it in tests instead of papering over
//! it, and the integrator must decide with the BDS
//! harvest whether Bedrock basalt columns really
//! have hollow centres or the vendored search bound
//! is off by one. Corollary: `column_reach = 0`
//! makes every column centre-only, so the whole
//! feature places nothing however large
//! `column_count` is — a caller range including 0
//! silently wastes those attempts. None of that walk is
//! reimplemented here.
//!
//! HOLLOW-CENTRE CONTRACT (pass 6, re-read of the
//! vendored `place_column`/`find_surface`/`find_air`
//! as-is; this is the contract a caller signs, not a
//! bug this wrapper fixes):
//! 1. A column NEVER writes its own centre cell
//!    (dx = dz = 0, step 0, search budget 0), at any
//!    `column_reach`, `height`, terrain or seed. The
//!    centre xz of a placed cluster can only be
//!    filled by a DIFFERENT column whose centre is
//!    1..=`column_reach` away in both axes (square
//!    footprint, so corners count: step up to
//!    2*`column_reach`), and only if that column is
//!    actually scattered, survives the `blocks_y >= 0`
//!    gate, and its search/write walk reaches the
//!    cell. Neighbour fill is possible, never
//!    guaranteed; a lone column is always a ring
//!    around a hole, and `column_reach = 0` is always
//!    dead. `hollow_centre_contract` below classifies
//!    a config's `column_reach` range into exactly
//!    those three cases before any RNG draw, so the
//!    integrator cannot wire a silently-dead or
//!    sometimes-dead range by accident.
//! 2. The search budget is EXACTLY the step: a step-k
//!    cell checks at most k cells (its start cell,
//!    then k-1 steps down in `find_surface` or up in
//!    `find_air`). Step 1 checks ONLY its start cell:
//!    one air cell above the surface is already too
//!    high to land, and a solid start cell with air
//!    directly above is already too buried to climb
//!    out. Step 2 gets exactly one extra cell. An
//!    off-by-one "fix" in the vendored bound
//!    (`limit >= 0`, or budget step+1) would fill
//!    every centre and widen every search; the pass-6
//!    tests pin the current bound so that change
//!    fails loudly here instead of silently changing
//!    basalt shape at wiring time.
//! 3. This wrapper must NOT paper over the hole by
//!    synthesising a centre cell: its height would
//!    be invented (no vendored walk defines it), and
//!    the result would be neither Horizon nor proven
//!    Bedrock. If the BDS harvest shows solid
//!    Bedrock columns, the fix belongs in the
//!    vendored search bound (with its own provenance
//!    note), after which the pass-6 pins are updated
//!    deliberately — not in this file's cell list.
//!
//! Real API used (read, not guessed): both structs are
//! `pub` but their `decode`/`place` are `pub(crate)`
//! (projected.rs:74,103,151,196) and every field is
//! private, so `src/` cannot call or construct them
//! directly — grep proof is those four lines. The
//! public route is the same dispatcher the tree/blob
//! lanes use: `crate::features::
//! horizon_configured_feature_cells_in`, which decodes
//! through `horizon_world::worldgen::feature_graph::
//! FeatureDefinition::from_json_with_blocks` (its
//! `"minecraft:projected_random_patchy_square"` /
//! `"minecraft:stepped_column_cluster"` arms,
//! feature_graph.rs:771,780, call the `pub(crate)`
//! decoders inside the crate) and places over the
//! features.rs veg-palette world adapter. The palette
//! already carries `basalt` (axis), `packed_ice`,
//! `lava`, `blackstone`, `magma_block`, `water` and
//! the three airs, so both presets below decode
//! without touching shared files.
//!
//! Bedrock boundary: `block` answers short or
//! `minecraft:`-prefixed names, `None` = air, and must
//! answer real terrain (both features read below /
//! around every candidate), not just an overlay. A
//! name outside the features.rs veg palette reads as
//! `stone` in that adapter (its `veg_state_id`
//! fallback), so map Bedrock-only names before the
//! closure or predicates silently see stone. The
//! `*_in` entries validate config, bounds and origin
//! before any RNG draw (a palette-unknown config name
//! likewise fails in Horizon's decode, which the
//! dispatcher runs before placement, so it too draws
//! nothing): origin y must be in-bounds, origin x/z
//! must keep the feature's whole radius inside i32
//! (the vendored offsets wrap, so an origin at the
//! i32 edge would query/write the opposite side of
//! the world), and the dimension span is capped
//! (`MAX_DIMENSION_SPAN`, far above any Bedrock
//! dimension) with `min_y`/`max_y` kept off the i32
//! extremes, so the projection drop and the
//! below/above neighbour reads stay bounded and
//! unwrapped. A refused cluster origin
//! (`can_replace`/support gate) also draws no RNG —
//! the gate runs before height/reach/count are
//! sampled — while a patchy-square `Ok` always has
//! `placed = true` (centre kept, simple provider)
//! and a cluster `placed = false` always has zero
//! cells; neither is an error. The entries clamp
//! the projection drop to the
//! dimension floor (pass 4: an unclamped
//! `max_projection_height` near `i32::MAX` over a
//! closure that answers air below the world would
//! loop that many times per cell and land below
//! `min_y`; clamping to `origin_y - min_y` preserves
//! every in-bounds landing and every RNG draw, the
//! drop loop draws none), and clip returned cells to
//! `[min_y, max_y]` (cluster columns can climb past
//! the roof; Horizon's `placed` flag is reported
//! unchanged, so `placed` with zero cells after the
//! clip is possible and is not an error).
//! Returned cells carry the Java short name (`basalt`
//! + `axis=y`, `packed_ice`). Pass 8 made that output
//! directly consumable instead of leaving the mapping
//! to every caller: `bedrock_stamp_outcome` /
//! `bedrock_stamp_outcome_in_bounds` convert an
//! outcome to `ProjectedStampOutcome` — final cell
//! per position (last write wins, sorted), Bedrock id
//! + states already mapped (`minecraft:basalt` with
//! `pillar_axis`, `minecraft:packed_ice` stateless),
//! optionally clipped to the caller's chunk bounds in
//! `dim_put`'s `(min_x, min_z, max_x_exclusive,
//! max_z_exclusive)` convention. An unmapped
//! generic-config block errors by name instead of
//! being silently dropped. The integrator stamps
//! `cells` verbatim (`dim_put_states`, states as
//! `StateValue::Str`); it does no name/state/clip
//! work of its own. Origins: patchy = the
//! square's centre at the caller's surface y (the drop
//! does the rest); cluster = an air/replaceable cell
//! directly above support. Nothing here stamps a
//! chunk, picks a biome, or rolls attempts — attempt
//! frequency stays with the BDS rules quoted above.
//!
//! Exact wiring for the integrator (this lane edits
//! only this file; no shared files, no cargo):
//! 1. DONE (pass 4 re-grep): `src/live48/mod.rs`
//!    declares `pub mod projected;` and `src/lib.rs`
//!    declares `pub mod live48;` — mounted; both
//!    basalt (step 2) and ice (step 3) are wired.
//!    Do not declare it a second time.
//! 2. Basalt columns (pass 9 re-read: the integrator
//!    wiring LANDED concurrently in dimensions.rs --
//!    `stamp_nether_basalt_column_attempts` now runs
//!    the BDS attempt model (5/chunk, basalt_deltas
//!    guard, y 0..=124, cavern-air gate, floor+1
//!    snap, decor-stream legacy seeding) and stamps
//!    Horizon's stepped cluster via
//!    `horizon_basalt_columns_cells_in` +
//!    `bedrock_stamp_outcome_in_bounds` with local
//!    ranges (1,3)/(4,10)/(1,1)/(2,6), clipped to the
//!    ORIGIN CHUNK (spill would double-stamp under
//!    the 3x3 decor merge -- not the decor margin),
//!    never over occupied overlay. That deleted the
//!    `block_column` single-column substitute. The
//!    step-2 simplification has since LANDED too
//!    (re-grepped 2026-12-18): dimensions.rs:4605
//!    imports `nether_basalt_columns_attempt_stamps`
//!    + `BASALT_COLUMNS_LOCAL_CALIBRATION` and calls
//!    them at dimensions.rs:4650 with a borrowing
//!    overlay/terrain read -- no snapshot clone, no
//!    stone flattening, shape allowlist and
//!    `AlwaysDead` hard error active. Parameters
//!    were local calibration then; 2026-12-18 they
//!    became the sourced weighted selector (header
//!    top), still not vanilla-proven (blocker below).
//!    Integrator owed (shared, not this lane):
//!    dimensions.rs doc still says local calibration
//!    and the token const keeps its old name.
//! 3. Ice patch, `src/worldgen.rs` decoration: DONE
//!    2026-12-18. No local ice-patch placement
//!    existed to delete (`grep -n ice_patch
//!    src/worldgen.rs src/dimensions.rs` = 0 before;
//!    the `packed_ice` hits are surface rules), so
//!    this is the single output owner. Row
//!    `BIOME_ICE_SPIKES` (140 = ice_plains+mutated;
//!    plain ice_plains 12 does NOT carry it, per
//!    the BDS tags) gained `bedrock_horizon:ice_patch`
//!    before `ice_spike` (both BDS first_pass);
//!    dispatch calls `Gen::decorate_ice_patch`,
//!    which rolls `ICE_PATCH_ATTEMPTS_PER_CHUNK`
//!    (2) attempts, lx/lz uniform draw bound 16
//!    (BDS extent [0,16], spike-lane reading),
//!    landed-column biome gate, origin y = surface
//!    height (`col.height`), and stamps
//!    `ice_patch_attempt_stamps` cells only where
//!    the current block is a Java-disk target
//!    (`ICE_PATCH_TARGET_BLOCKS`), so spikes /
//!    plants / stone are never overwritten. The
//!    patchy-square items are promoted out of
//!    cfg(g4-tests); `ice_patch_wiring_gate` (the
//!    VANILLA gate) stays test-only `Err` because
//!    Bedrock-exact values remain unproven (header
//!    top), while production enforces the exact
//!    sourced values via `ice_patch_sourced_gate`,
//!    mirroring basalt's local-calibration gate.
//! 4. Delete-local / live proof after wiring:
//!    `grep -rn 'live48::projected' src/` shows the
//!    dimensions caller (plus worldgen if ice lands),
//!    and the basalt attempt loop no longer calls
//!    `stamp_nether_column` for basalt (the soul-valley
//!    pillar call of that helper stays -- different
//!    feature, blocker row 3). Then cargo + the tests
//!    below + a BDS harvest diff + EXBY's phone test
//!    before any live/vanilla claim. Pass 9 enforces
//!    part of the hollow-centre contract in code:
//!    the attempt entry errors on `AlwaysDead` before
//!    any RNG draw instead of trusting the wiring
//!    site to check; `RingOnly` /
//!    `SometimesDeadRingOnly` remain the caller's
//!    named acceptance until the harvest decides.
//!
//! BEDROCK PARAMS BLOCKER AUDIT (pass 7, re-verified
//! against disk, not the header's own claims):
//! - CONFIRMED: both BDS rule files exist exactly as
//!   quoted above (basalt 5/chunk, y [0,124]; ice 2/chunk,
//!   y=heightmap; both x/z [0,16]) and
//!   `definitions/features/` still has 0 basalt/ice_patch
//!   bodies, so Bedrock size/reach/count/height remain
//!   engine-internal. UPDATE 2026-12-18: the Java 26.3
//!   bundle (`worldgen-bundle/features.json` +
//!   `placed_features.json` + `block_tags.json`,
//!   gitignored, never redistributed) IS on disk and
//!   supplies the Java numbers/predicates quoted at
//!   the header top (re-verified against the JSON
//!   this pass); the earlier "no Java numbers on
//!   disk" claim is superseded. The blocker that
//!   remains is Bedrock equivalence: only a BDS
//!   harvest diff (tools/bds-compare) can prove the
//!   harmonized Java values match the Bedrock engine.
//! - NEW GAP the earlier passes missed: Bedrock has a
//!   THIRD sibling rule, `basalt_pillar_feature.json`
//!   (places `minecraft:_basalt_pillar_feature`,
//!   surface_pass, biome tag `soulsand_valley`,
//!   iterations Math.Random(10,20), x/z [0,16],
//!   y [0,124]), also with no feature body on disk and
//!   zero mentions in `src/`. It is NOT the basalt-columns
//!   feature and must not be wired through
//!   `basalt_columns_config` by analogy; whether
//!   `stepped_column_cluster` with some parameters even
//!   matches its shape is unknown. It needs its own
//!   harvest row before any soulsand-valley wiring.
//! - ICEBERG SIZE, checked 2026-12-18 in the local
//!   bundle (`.local-bundle/`, BDS 1.21.50.10): there
//!   is NO iceberg size to take. `grep -ri iceberg
//!   .local-bundle/bds/definitions/` = 0 and
//!   `definitions/features/` has 0 iceberg/ice_patch/
//!   basalt bodies, so Bedrock iceberg geometry is
//!   engine-internal exactly like the two rows above.
//!   The only frozen-ocean ice rule in the bundle is
//!   `frozen_ocean_after_surface_ice_feature.json`
//!   (places `minecraft:legacy:ice_feature`,
//!   after_surface_pass, biome tags frozen+ocean+
//!   monster, iterations 1, x/y/z = 0) — a surface-ice
//!   sheet rule, not an iceberg, and it carries no
//!   size either. The Java datapack in the same bundle
//!   (`datapack/.../feature/iceberg_packed.json` /
//!   `iceberg_blue.json`) is only
//!   `{"type":"minecraft:iceberg","state":...}` — no
//!   size field; its placed rarity (packed 1/16, blue
//!   1/200) is Java, already owned by the iceberg lane
//!   (`src/live48/iceberg.rs`), not this file. So no
//!   iceberg number is wired here, `ICE_PATCH_SIZE`
//!   must not be borrowed as an iceberg size (or vice
//!   versa), and the legacy-ice sibling gets its own
//!   blocker row below instead of an invented size.
//! - `BEDROCK_PARAMS_BLOCKERS` below encodes this
//!   inventory machine-readably (known rule numbers vs
//!   unknown engine parameters vs unverified predicates)
//!   so the integrator wires against a checklist, not
//!   prose, and cannot mistake a test value for vanilla.
//!
//! Current wiring state (re-grepped 2026-12-18):
//! basalt IS wired in dimensions --
//! `stamp_nether_basalt_column_attempts`
//! (dimensions.rs:4600, called from nether decor
//! at dimensions.rs:4901 under the basalt-deltas
//! guard) calls `nether_basalt_columns_attempt_
//! stamps(BASALT_COLUMNS_LOCAL_CALIBRATION, ...)`
//! (dimensions.rs:4650) and stamps the returned
//! cells into the chunk overlay: shape live in
//! production, parameters the sourced weighted
//! selector (header top; footprint radius 11,
//! clipped to the origin chunk by the caller
//! bounds), BDS harvest still owed, no
//! vanilla/PASS claim. That import pair
//! plus `ProjectedStampOutcome::cells` /
//! `ProjectedStampCell` fields are this module's
//! ONLY external surface (`placed` demoted private
//! 2026-12-18: no external caller reads it, the
//! dimensions caller stamps `cells` only);
//! everything else is
//! private or cfg(g4-tests) test-only, except the
//! ice surface promoted 2026-12-18:
//! `ice_patch_attempt_stamps` +
//! `ICE_PATCH_ATTEMPTS_PER_CHUNK` +
//! `ICE_PATCH_TARGET_BLOCKS` (worldgen caller
//! above). Its attempt entry enforces
//! `ice_patch_sourced_gate` itself (exact sourced
//! size=(2,3) / cap=1, no caller drift), and it
//! allowlists its unclipped cells before the
//! bounds clip (basalt-twin symmetry), so a far or
//! out-of-shape cell cannot hide outside the stamp
//! bounds. Remaining blocker for a vanilla/PASS
//! claim: Bedrock-exact engine values unproven
//! (disk-vs-patchy harmonization), fresh green
//! snapshot + supervisor verdict, EXBY phone test.
//! The soulsand-valley basalt PILLAR
//! (dimensions.rs:4510, `block_column` up-column)
//! is a different BDS feature, not a duplicate of
//! basalt columns; the old single-column basalt-
//! columns substitute is deleted. Two gates, deliberately
//! distinct: `basalt_wiring_gate` is the VANILLA
//! gate and stays `Err` while the blocker row lists
//! unknown params; `basalt_sourced_gate` is the
//! gate the current wired call site can honestly
//! pass -- exact sourced token/variants, `RingOnly`,
//! blocker explicitly NOT cleared. Conflating them
//! (wiring invented numbers behind the vanilla
//! gate, or blocking the recorded sourced values
//! behind it) is the mistake both exist to prevent.
//! Attempt entries also reject empty
//! or footprint-disjoint stamp bounds before any
//! RNG draw (`check_attempt_stamp_bounds`), so a
//! wrong-chunk bounds tuple cannot silently waste
//! a BDS attempt and shift the decor stream.
//! Snapshot test-g4 (snap-20261217-143512) failed
//! to compile this module's tests (22 E0599
//! `next_long`); `LegacyRandom` now carries an
//! inherent `next_long`, so no trait import is
//! needed -- a fresh green snapshot is still owed
//! before any pass claim, and phone behaviour is
//! unverified.

use crate::features::{
    horizon_configured_feature_cells_in, HorizonFeatureOutcome,
    LegacyRandom,
};
use crate::features::SEA_LEVEL;
use crate::worldgen::{MAX_Y, MIN_Y};

/// Short block name safe to interpolate into configured-
/// feature JSON (features.rs `veg_valid_name` charset,
/// tightened pass 4: must start with a letter and may
/// not end with or repeat `/`, so `/x`, `x/` and `a//b`
/// error here instead of as an opaque Horizon decode
/// failure after the caller built the config).
/// Validated before any RNG draw.
fn valid_name(name: &str) -> bool {
    name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && !name.ends_with('/')
        && !name.contains("//")
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'/')
        })
}

/// Largest dimension span (`max_y - min_y`) the
/// `*_in` entries accept. Bedrock spans are 383
/// (overworld) and 127 (nether); this cap is an
/// order of magnitude above both and exists only so
/// a garbage bounds pair cannot make the projection
/// drop loop (bounded by the span after clamping)
/// or neighbour reads run/wrap without limit.
const MAX_DIMENSION_SPAN: i32 = 4096;

/// Bounds + origin validation shared by both `*_in`
/// entries, before any RNG draw. `radius` is the
/// feature's farthest x/z reach from the origin
/// (patchy `size`, cluster `cluster_reach +
/// column_reach`, both already range-validated):
/// the vendored offsets wrap, so the whole radius
/// must stay inside i32 or queries/writes land on
/// the opposite side of the world. Origin y outside
/// the dimension is a caller bug (the BDS origins in
/// the module doc are in-dimension by construction),
/// as are bounds touching the i32 extremes (the
/// features read one cell below/above the bounds).
fn check_bounds(
    origin: (i32, i32, i32),
    min_y: i32,
    max_y: i32,
    radius: i32,
) -> Result<(), String> {
    if min_y > max_y {
        return Err(format!(
            "inverted dimension bounds {min_y} > {max_y}"
        ));
    }
    if min_y == i32::MIN || max_y == i32::MAX {
        return Err(format!(
            "dimension bounds {min_y}..={max_y} touch \
             the i32 extremes"
        ));
    }
    if i64::from(max_y) - i64::from(min_y)
        > i64::from(MAX_DIMENSION_SPAN)
    {
        return Err(format!(
            "dimension span {min_y}..={max_y} exceeds \
             {MAX_DIMENSION_SPAN}"
        ));
    }
    if !(min_y..=max_y).contains(&origin.1) {
        return Err(format!(
            "origin y {} outside {min_y}..={max_y}",
            origin.1
        ));
    }
    for (axis, value) in [("x", origin.0), ("z", origin.2)] {
        if value.checked_sub(radius).is_none()
            || value.checked_add(radius).is_none()
        {
            return Err(format!(
                "origin {axis} {value} leaves no room \
                 for radius {radius}"
            ));
        }
    }
    Ok(())
}

/// Clip returned cells to the dimension's y range
/// (module doc, pass 4). `placed` is Horizon's flag,
/// reported unchanged.
fn clip_y(
    mut outcome: HorizonFeatureOutcome,
    min_y: i32,
    max_y: i32,
) -> HorizonFeatureOutcome {
    outcome
        .cells
        .retain(|c| (min_y..=max_y).contains(&c.pos.1));
    outcome
}

/// Inverted stamp-bounds check shared by the stamp
/// entries: bounds are `(min_x, min_z,
/// max_x_exclusive, max_z_exclusive)`, empty
/// (`min == max`) is allowed, inverted is a caller
/// bug. Run before any RNG draw at the attempt
/// entries.
fn check_stamp_bounds(
    bounds: (i32, i32, i32, i32),
) -> Result<(), String> {
    if bounds.0 > bounds.2 || bounds.1 > bounds.3 {
        return Err(format!(
            "inverted stamp bounds {bounds:?} \
             (min_x, min_z, max_x_exclusive, \
             max_z_exclusive)"
        ));
    }
    Ok(())
}

/// Attempt-entry stamp-bounds check: inverted
/// bounds (above), plus empty bounds or bounds
/// disjoint from the attempt footprint
/// (`origin` +/- `radius` on x/z) are caller bugs
/// and error before any RNG draw. Without this, a
/// wiring mistake (wrong chunk bounds, transposed
/// tuple) silently consumed the attempt's RNG
/// stream, placed into the virtual world, and
/// clipped every cell away -- a wasted BDS attempt
/// that also shifted the decor stream, the same
/// failure the AlwaysDead/drifted-range gates
/// exist to prevent. Partial overlap is fine:
/// clipping spill at the chunk edge is the bounds
/// step's job. Empty bounds stay legal for the
/// pure stamp conversion
/// (`bedrock_stamp_outcome_in_bounds`), which
/// draws no RNG; they are never legal for an
/// attempt, whose origin chunk always overlaps
/// its own footprint. i64 arithmetic: an origin
/// at the i32 edge must error here or in
/// `check_bounds`, never wrap into overlap.
fn check_attempt_stamp_bounds(
    bounds: (i32, i32, i32, i32),
    origin: (i32, i32, i32),
    radius: i32,
) -> Result<(), String> {
    check_stamp_bounds(bounds)?;
    let overlaps = |centre: i32, min: i32, max: i32| {
        i64::from(centre) - i64::from(radius)
            < i64::from(max)
            && i64::from(min)
                <= i64::from(centre) + i64::from(radius)
    };
    if bounds.0 == bounds.2
        || bounds.1 == bounds.3
        || !overlaps(origin.0, bounds.0, bounds.2)
        || !overlaps(origin.2, bounds.1, bounds.3)
    {
        return Err(format!(
            "stamp bounds {bounds:?} do not overlap \
             attempt footprint origin {origin:?} \
             radius {radius}; refusing to waste the \
             attempt and shift the RNG stream"
        ));
    }
    Ok(())
}

/// Clip stamp cells to chunk `bounds` (convention
/// above; caller validated them with
/// `check_stamp_bounds`). Y is not clipped here.
fn clip_stamp_bounds(
    stamped: &mut ProjectedStampOutcome,
    bounds: (i32, i32, i32, i32),
) {
    stamped.cells.retain(|c| {
        bounds.0 <= c.pos.0
            && c.pos.0 < bounds.2
            && bounds.1 <= c.pos.2
            && c.pos.2 < bounds.3
    });
}

/// Order-preserving dedupe of short block names as
/// `"minecraft:<name>"` JSON strings: same
/// predicate/set, and the features.rs JSON cache
/// keys on the string.
fn deduped_minecraft_names(names: &[&str]) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    for name in names {
        if !seen.contains(name) {
            seen.push(name);
        }
    }
    seen.iter()
        .map(|n| format!("\"minecraft:{n}\""))
        .collect()
}

/// Whether `pos` lies within `radius` of `origin`
/// on x and z. i64 arithmetic: the attempt shape
/// allowlists run this on vendored output, and a
/// far/wrapped cell must error the attempt, not
/// overflow-panic the subtraction (i32 extremes).
fn within_radius(
    pos: (i32, i32, i32),
    origin: (i32, i32, i32),
    radius: i32,
) -> bool {
    (i64::from(pos.0) - i64::from(origin.0)).abs()
        <= i64::from(radius)
        && (i64::from(pos.2) - i64::from(origin.2)).abs()
            <= i64::from(radius)
}

/// Inclusive int-provider range inside Horizon's decode
/// bounds for the field. Equal ends emit a constant.
fn check_range(
    field: &str,
    range: (i32, i32),
    low: i32,
    high: i32,
) -> Result<String, String> {
    if range.0 > range.1 || range.0 < low || range.1 > high {
        return Err(format!(
            "{field} range {range:?} outside {low}..={high}"
        ));
    }
    Ok(if range.0 == range.1 {
        range.0.to_string()
    } else {
        format!(
            "{{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":{},\"max_inclusive\":{}}}",
            range.0, range.1
        )
    })
}

/// `minecraft:matching_blocks` predicate over short
/// names. Empty list is an error: Horizon would decode
/// it as match-nothing and silently place nothing,
/// which is a caller bug, not a configuration.
fn matching_blocks(
    field: &str,
    names: &[&str],
) -> Result<String, String> {
    if names.is_empty() {
        return Err(format!("{field} must name a block"));
    }
    for name in names {
        if !valid_name(name) {
            return Err(format!(
                "invalid {field} block {name:?}"
            ));
        }
    }
    let list = deduped_minecraft_names(names);
    Ok(format!(
        "{{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":[{}]}}",
        list.join(",")
    ))
}

fn simple_provider(field: &str, name: &str) -> Result<String, String> {
    if !valid_name(name) {
        return Err(format!("invalid {field} block {name:?}"));
    }
    Ok(format!(
        "{{\"type\":\"minecraft:simple\",\"state\":\
         {{\"id\":\"minecraft:{name}\"}}}}"
    ))
}

/// Caller-supplied `projected_random_patchy_square`
/// configuration. Ranges are `(min, max)` inclusive;
/// see the module doc for why no vanilla numbers are
/// baked in. `project_through` is the set of blocks a
/// kept cell may sink through (the cell BELOW it is
/// tested); the landing cell is overwritten
/// unconditionally by Horizon, so keep ground blocks
/// out of this set. `max_projection_height = 0`
/// still drops one step (module doc).
#[derive(Clone, Copy, Debug)]
struct PatchySquareConfig<'a> {
    block: &'a str,
    project_through: &'a [&'a str],
    size: (i32, i32),
    max_projection_height: i32,
}

/// Configured-feature JSON for `config`, in the exact
/// field shape `ProjectedPatchySquareFeature::decode`
/// requires (`block`, `project_through`, `size`,
/// `max_projection_height`). Errors before any RNG
/// draw; a block outside the features.rs veg palette
/// fails later with Horizon's decode error instead.
fn patchy_square_feature_json(
    config: &PatchySquareConfig<'_>,
) -> Result<String, String> {
    if config.max_projection_height < 0 {
        return Err(format!(
            "max_projection_height {} is negative",
            config.max_projection_height
        ));
    }
    Ok(format!(
        "{{\"type\":\
         \"minecraft:projected_random_patchy_square\",\
         \"block\":{},\"project_through\":{},\
         \"size\":{},\"max_projection_height\":{}}}",
        simple_provider("block", config.block)?,
        matching_blocks(
            "project_through",
            config.project_through
        )?,
        check_range("size", config.size, 1, 16)?,
        config.max_projection_height,
    ))
}

/// Patchy-square cells with explicit dimension bounds,
/// sea level and world seed. Invalid configs,
/// inverted/overspan/extreme bounds and origins
/// outside the bounds or without radius headroom
/// error before any RNG draw. The drop cap is clamped to
/// `origin_y - min_y` and cells are clipped to
/// `[min_y, max_y]` (module doc, pass 4); the
/// standalone JSON builder keeps the caller's exact
/// cap for inspection. Production caller: the
/// ice-patch attempt entry below (header step 3).
#[allow(clippy::too_many_arguments)]
fn horizon_patchy_square_cells_in(
    config: &PatchySquareConfig<'_>,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    // Validate first so `size.1` is a known radius.
    patchy_square_feature_json(config)?;
    check_bounds(origin, min_y, max_y, config.size.1)?;
    let mut clamped = *config;
    clamped.max_projection_height = (i64::from(
        clamped.max_projection_height,
    )
    .min(i64::from(origin.1) - i64::from(min_y)))
        as i32;
    let json = patchy_square_feature_json(&clamped)?;
    let outcome = horizon_configured_feature_cells_in(
        &json, origin, rng, block, None, min_y, max_y,
        sea_level, world_seed,
    )?;
    Ok(clip_y(outcome, min_y, max_y))
}

/// Patchy square at `origin` (square centre, caller
/// surface y) in overworld bounds. Horizon's own
/// keep-probability and projection drop decide every
/// cell; see module doc.
fn horizon_patchy_square_cells(
    config: &PatchySquareConfig<'_>,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_patchy_square_cells_in(
        config, origin, rng, &block, MIN_Y, MAX_Y,
        SEA_LEVEL, 0,
    )
}

/// Sourced ice-patch values (2026-12-18, header
/// top): attempts/chunk from the BDS feature rule
/// (2, ice_plains+mutated, first_pass); `size` from
/// the official Java 26.3 disk radius uniform
/// 2..3; `max_projection_height` from its
/// half_height 1; target blocks verbatim from its
/// matching-blocks target. Derivation is a
/// harmonization (disk -> patchy square), not
/// proven Bedrock-engine identity.
pub(crate) const ICE_PATCH_ATTEMPTS_PER_CHUNK: i32 = 2;
const ICE_PATCH_SIZE: (i32, i32) = (2, 3);
const ICE_PATCH_MAX_PROJECTION_HEIGHT: i32 = 1;
pub(crate) const ICE_PATCH_TARGET_BLOCKS: &[&str] = &[
    "dirt",
    "grass_block",
    "podzol",
    "coarse_dirt",
    "mycelium",
    "snow_block",
    "ice",
];

/// Bedrock `minecraft:ice_patch_feature` shape (ice
/// spikes; BDS rule in the module doc): packed ice
/// sinking through air/water onto the surface below.
/// The project-through set is this lane's unverified
/// guess, not BDS-sourced (module doc); the caller
/// additionally guards stamps to the Java disk's
/// target set (`ICE_PATCH_TARGET_BLOCKS`).
fn ice_patch_config(
    size: (i32, i32),
    max_projection_height: i32,
) -> PatchySquareConfig<'static> {
    PatchySquareConfig {
        block: "packed_ice",
        project_through: &[
            "air", "cave_air", "void_air", "water",
        ],
        size,
        max_projection_height,
    }
}

/// Ice patch at `origin` in overworld bounds. Cells
/// are named `packed_ice`; stamp as
/// `minecraft:packed_ice`.
#[cfg(all(test, feature = "g4-tests"))]
fn horizon_ice_patch_cells(
    size: (i32, i32),
    max_projection_height: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_patchy_square_cells(
        &ice_patch_config(size, max_projection_height),
        origin,
        rng,
        block,
    )
}

/// Caller-supplied `stepped_column_cluster`
/// configuration. Ranges are `(min, max)` inclusive
/// inside Horizon's decode bounds; see the module doc
/// for why no vanilla numbers are baked in, and
/// `hollow_centre_contract` for what the
/// `column_reach` range means for dead/hollow
/// columns before wiring any values.
#[derive(Clone, Copy, Debug)]
struct SteppedColumnClusterConfig<'a> {
    block: &'a str,
    continue_through: &'a [&'a str],
    can_replace: &'a [&'a str],
    /// Verbatim `can_replace` predicate JSON overriding
    /// the `can_replace` name list (basalt preset: the
    /// bundle's air-or-low-lava predicate, which a name
    /// list cannot express). `None` = matching-blocks
    /// over `can_replace`.
    can_replace_json: Option<&'static str>,
    cannot_place_on: &'a [&'a str],
    cluster_reach: (i32, i32),
    column_count: (i32, i32),
    column_reach: (i32, i32),
    height: (i32, i32),
}

/// Configured-feature JSON for `config`, in the exact
/// field shape `SteppedColumnClusterFeature::decode`
/// requires. `cannot_place_on` is a holder-set list
/// (the decoder's `block_set`), not a predicate;
/// empty means "no restriction" and is allowed
/// (unlike the matching-blocks lists above, whose
/// empty form would silently match nothing, so this
/// wrapper rejects those — stricter than Horizon's
/// decoder, deliberately). Errors before any RNG
/// draw.
fn stepped_column_cluster_feature_json(
    config: &SteppedColumnClusterConfig<'_>,
) -> Result<String, String> {
    for name in config.cannot_place_on {
        if !valid_name(name) {
            return Err(format!(
                "invalid cannot_place_on block {name:?}"
            ));
        }
    }
    let cannot =
        deduped_minecraft_names(config.cannot_place_on);
    Ok(format!(
        "{{\"type\":\"minecraft:stepped_column_cluster\",\
         \"block\":{},\"continue_through\":{},\
         \"can_replace\":{},\"cannot_place_on\":[{}],\
         \"cluster_reach\":{},\"column_count\":{},\
         \"column_reach\":{},\"height\":{}}}",
        simple_provider("block", config.block)?,
        matching_blocks(
            "continue_through",
            config.continue_through
        )?,
        match config.can_replace_json {
            Some(json) => json.to_string(),
            None => matching_blocks(
                "can_replace",
                config.can_replace
            )?,
        },
        cannot.join(","),
        check_range(
            "cluster_reach",
            config.cluster_reach,
            0,
            13
        )?,
        check_range(
            "column_count",
            config.column_count,
            1,
            150
        )?,
        check_range(
            "column_reach",
            config.column_reach,
            0,
            3
        )?,
        check_range("height", config.height, 1, 10)?,
    ))
}

/// Hollow-centre contract for a stepped-column
/// config (module doc, pass 6): what the vendored
/// step-0 search bound means for the config's
/// `column_reach` range. `column_reach` is sampled
/// per scattered column, so a range is classified by
/// whether 0 is its only value, one of its values,
/// or excluded. In EVERY case a column's own centre
/// cell is never written by that column; the cases
/// differ only in whether anything can place at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HollowCentreContract {
    /// `column_reach` is exactly 0: every column is
    /// centre-only and dead. The feature places
    /// nothing however large `column_count` is;
    /// wiring this case wastes every attempt.
    AlwaysDead,
    /// The range includes 0 and a value >= 1: columns
    /// sampling 0 are dead, the rest are rings with
    /// hollow centres. Placement is possible but a
    /// share of the scattered columns silently does
    /// nothing, on top of the hollow centres.
    SometimesDeadRingOnly,
    /// `column_reach` is always >= 1: every column
    /// can place its ring; its centre stays hollow
    /// unless a neighbouring column fills it
    /// (possible, never guaranteed).
    RingOnly,
}

impl HollowCentreContract {
    /// Whether placement is possible at all under
    /// this contract. `true` is not a promise: the
    /// origin gate, terrain searches and the
    /// `blocks_y >= 0` scatter gate can still refuse
    /// every column of a given attempt.
    #[cfg(all(test, feature = "g4-tests"))]
    fn placement_possible(self) -> bool {
        !matches!(self, HollowCentreContract::AlwaysDead)
    }
}

/// Classify `config` under the hollow-centre
/// contract. Validates the whole config first (same
/// errors as `stepped_column_cluster_feature_json`),
/// draws no RNG, and changes no placement: it exists
/// so the wiring site must name the case it ships
/// instead of discovering hollow/dead columns on a
/// phone test.
fn hollow_centre_contract(
    config: &SteppedColumnClusterConfig<'_>,
) -> Result<HollowCentreContract, String> {
    stepped_column_cluster_feature_json(config)?;
    Ok(match config.column_reach {
        (_, 0) => HollowCentreContract::AlwaysDead,
        (0, _) => HollowCentreContract::SometimesDeadRingOnly,
        _ => HollowCentreContract::RingOnly,
    })
}

/// Stepped-column-cluster cells with explicit
/// dimension bounds, sea level and world seed (the
/// nether caller must not pass overworld bounds: the
/// surface/air searches read min/max y). Invalid
/// configs, inverted/overspan/extreme bounds and
/// origins outside the bounds or without radius
/// headroom error before any RNG draw; cells are
/// clipped to `[min_y, max_y]` (module doc, pass 4).
/// Test-only since 2026-12-18: production basalt
/// places the sourced weighted selector directly
/// (`nether_basalt_columns_attempt_stamps`); this
/// single-config entry remains for the g4 tests.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(
    not(all(test, feature = "g4-tests")),
    allow(dead_code)
)]
fn horizon_stepped_column_cluster_cells_in(
    config: &SteppedColumnClusterConfig<'_>,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let json = stepped_column_cluster_feature_json(config)?;
    // Validated ranges: reach <= 13, column_reach <= 3.
    check_bounds(
        origin,
        min_y,
        max_y,
        config.cluster_reach.1 + config.column_reach.1,
    )?;
    let outcome = horizon_configured_feature_cells_in(
        &json, origin, rng, block, None, min_y, max_y,
        sea_level, world_seed,
    )?;
    Ok(clip_y(outcome, min_y, max_y))
}

/// Bundle `can_replace` for both basalt-columns
/// features, verbatim in shape: air tag (expanded to
/// its three values from `block_tags.json`
/// `minecraft:air`) OR lava with height_range
/// [above_bottom 0, relative_to_sea_level 0] — in the
/// nether entry sea_level is 31, so lava is
/// replaceable only at y 0..=31. Decoded by Horizon's
/// predicate decoder (any_of/all_of/height_range,
/// block_predicate.rs), not reimplemented here.
const BASALT_CAN_REPLACE_JSON: &str = "{\"type\":\
    \"minecraft:any_of\",\"predicates\":[{\"type\":\
    \"minecraft:matching_blocks\",\"blocks\":[\
    \"minecraft:air\",\"minecraft:cave_air\",\
    \"minecraft:void_air\"]},{\"type\":\
    \"minecraft:all_of\",\"predicates\":[{\"type\":\
    \"minecraft:matching_blocks\",\"blocks\":\
    \"minecraft:lava\"},{\"type\":\
    \"minecraft:height_range\",\"min_inclusive\":\
    {\"above_bottom\":0},\"max_inclusive\":\
    {\"relative_to_sea_level\":0}}]}]}";

/// Bundle `#minecraft:cannot_place_basalt_pillar_on`
/// values that exist in the features.rs veg palette
/// (module doc: nether_bricks / nether_brick_fence /
/// nether_brick_stairs are palette-absent and proxied
/// to `bedrock` by `projected_read_name`).
const BASALT_CANNOT_PLACE_ON: &[&str] = &[
    "lava",
    "bedrock",
    "magma_block",
    "soul_sand",
    "nether_wart",
    "chest",
    "spawner",
];

/// Bedrock `minecraft:basalt_columns_feature` shape
/// (basalt deltas; BDS rule in the module doc) with
/// the bundle predicates above (sourced 2026-12-18,
/// no longer this lane's guess). The four ranges are
/// the caller's; production passes only the sourced
/// variants (`BASALT_COLUMNS_SOURCED_VARIANTS`)
/// through the weighted selector JSON below.
fn basalt_columns_config(
    cluster_reach: (i32, i32),
    column_count: (i32, i32),
    column_reach: (i32, i32),
    height: (i32, i32),
) -> SteppedColumnClusterConfig<'static> {
    SteppedColumnClusterConfig {
        block: "basalt",
        continue_through: &["basalt"],
        can_replace: &[
            "air", "cave_air", "void_air", "lava",
        ],
        can_replace_json: Some(BASALT_CAN_REPLACE_JSON),
        cannot_place_on: BASALT_CANNOT_PLACE_ON,
        cluster_reach,
        column_count,
        column_reach,
        height,
    }
}

/// Basalt columns at `origin` (replaceable cell above
/// support) with explicit bounds — the nether entry.
/// Cells are named `basalt` with `axis=y`; stamp as
/// `minecraft:basalt` with `pillar_axis=y`.
#[allow(clippy::too_many_arguments)]
#[cfg(all(test, feature = "g4-tests"))]
fn horizon_basalt_columns_cells_in(
    cluster_reach: (i32, i32),
    column_count: (i32, i32),
    column_reach: (i32, i32),
    height: (i32, i32),
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_stepped_column_cluster_cells_in(
        &basalt_columns_config(
            cluster_reach,
            column_count,
            column_reach,
            height,
        ),
        origin,
        rng,
        block,
        min_y,
        max_y,
        sea_level,
        world_seed,
    )
}

/// One Bedrock-ready stamp cell (pass 8): the caller
/// stamps `bedrock_id` + `states` at `pos` verbatim
/// (e.g. `dim_put_states` with each state wrapped as
/// `StateValue::Str` — every state here is a string
/// state; there are no int states to guess at). No
/// Java name or Java property name survives into this
/// type: `axis` has already become `pillar_axis`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectedStampCell {
    pub(crate) pos: (i32, i32, i32),
    pub(crate) bedrock_id: &'static str,
    pub(crate) states: Vec<(String, String)>,
}

/// Bedrock-ready form of a whole placement (pass 8):
/// Horizon's `placed` flag unchanged, plus the final
/// cell per position (last write wins, sorted by
/// position — `HorizonFeatureOutcome::final_cells`
/// semantics), already name/state-mapped and, for
/// `bedrock_stamp_outcome_in_bounds`, already clipped
/// to the caller's chunk bounds. `placed = true` with
/// zero cells is possible (y-clip in the `*_in`
/// entries, bounds clip here) and is not an error.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProjectedStampOutcome {
    // Private: no production caller reads it (the
    // dimensions caller stamps `cells` only); kept
    // for this module's g4 tests.
    #[cfg_attr(
        not(all(test, feature = "g4-tests")),
        allow(dead_code)
    )]
    placed: bool,
    pub(crate) cells: Vec<ProjectedStampCell>,
}

/// Complete name-aware Bedrock stamp for one projected
/// cell: `(bedrock_id, states)`, or `None` for any
/// name that is not one of the two presets in this
/// file. Basalt: `pillar_axis` from Java `axis`
/// (x/y/z; missing/invalid falls back to the palette
/// default `y`, never an invalid state — same
/// contract as live48 block_pile's hay). Packed ice:
/// no states. States belonging to the other block
/// are dropped, not stamped. A generic config that
/// places some other block gets `None` here on
/// purpose: its Bedrock mapping is the caller's to
/// define, not this file's to guess.
fn bedrock_projected_cell(
    name: &str,
    properties: &[(&str, &str)],
) -> Option<(&'static str, Vec<(String, String)>)> {
    Some(match name {
        "basalt" => {
            let axis = properties
                .iter()
                .rev()
                .find(|(k, _)| *k == "axis")
                .map(|(_, v)| *v);
            let axis = match axis {
                Some(a @ ("x" | "y" | "z")) => a,
                _ => "y",
            };
            (
                "minecraft:basalt",
                vec![("pillar_axis".into(), axis.into())],
            )
        }
        "packed_ice" => ("minecraft:packed_ice", Vec::new()),
        _ => return None,
    })
}

/// Convert a placement outcome to Bedrock stamp cells
/// (pass 8). An unmapped cell name is an `Err` naming
/// it, never a silently dropped cell: dropping would
/// ship a partial feature that looks placed. Preset
/// outcomes (`horizon_ice_patch_cells`,
/// `horizon_basalt_columns_cells_in`) only ever carry
/// `packed_ice`/`basalt`, so they cannot hit that
/// error; a generic config placing another block must
/// map its own cells instead of calling this.
fn bedrock_stamp_outcome(
    outcome: &HorizonFeatureOutcome,
) -> Result<ProjectedStampOutcome, String> {
    let mut cells = Vec::new();
    for cell in outcome.final_cells() {
        let props: Vec<(&str, &str)> = cell
            .properties
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        let (bedrock_id, states) =
            bedrock_projected_cell(cell.name, &props)
                .ok_or_else(|| {
                    format!(
                        "no Bedrock stamp mapping for \
                         projected cell {:?} at {:?}; \
                         map generic-config blocks at \
                         the call site",
                        cell.name, cell.pos
                    )
                })?;
        cells.push(ProjectedStampCell {
            pos: cell.pos,
            bedrock_id,
            states,
        });
    }
    Ok(ProjectedStampOutcome {
        placed: outcome.placed,
        cells,
    })
}

/// `bedrock_stamp_outcome` clipped to chunk bounds
/// `(min_x, min_z, max_x_exclusive, max_z_exclusive)`
/// — the same convention `dimensions::dim_put` /
/// `dim_put_states` check (`min <= v < max`), so the
/// integrator passes its existing `Bounds` tuple
/// unchanged and every returned cell is stampable
/// without a second clip. Y is not clipped here: the
/// `*_in` entries already clipped to the dimension,
/// and `dim_put_states` re-checks its own y range.
/// Inverted bounds (`min > max` on either axis) are
/// a caller bug and error; empty bounds
/// (`min == max`) legitimately stamp nothing.
/// Test-only: both attempt entries allowlist the
/// unclipped cells, then clip via
/// `clip_stamp_bounds` directly.
#[cfg(all(test, feature = "g4-tests"))]
fn bedrock_stamp_outcome_in_bounds(
    outcome: &HorizonFeatureOutcome,
    bounds: (i32, i32, i32, i32),
) -> Result<ProjectedStampOutcome, String> {
    check_stamp_bounds(bounds)?;
    let mut stamped = bedrock_stamp_outcome(outcome)?;
    clip_stamp_bounds(&mut stamped, bounds);
    Ok(stamped)
}


/// Canonicalise a borrowing block name (overlay /
/// registry / terrain answer, short or
/// `minecraft:`-prefixed, `None` = air) to the
/// `'static` short name the features.rs dispatcher
/// palette reads (pass 9). This removes the
/// `'static`-closure prerequisite that forced
/// callers to flatten every occupied overlay cell to
/// `stone`: predicate-relevant names survive
/// (`basalt` continue-through, `lava`
/// cannot-place-on / can-replace, `water`
/// project-through, the three airs as `None`), and
/// Bedrock aliases map to their Java palette names
/// (`magma` -> `magma_block`, `flowing_lava` ->
/// `lava`, `flowing_water` -> `water`, `snow` ->
/// `snow_layer`, mirroring `veg_state_id`). A
/// well-formed bracket state (`basalt[pillar_axis=y]`,
/// `flowing_lava[liquid_depth=0]` — the reader form
/// the features.rs adapter and the block_pile lane
/// already accept) canonicalises by its base name,
/// with full snow (`layers=8` / `height=7`) reading
/// `snow_block`; before this, every stated name
/// missed the table below and read `stone`, so a
/// stated basalt lost continue-through and a stated
/// lava support bypassed `cannot_place_on` entirely.
/// A malformed bracket form never grants a permissive
/// predicate (stated air/water/basalt with a corrupt
/// state reads `stone`, not air/project-through/
/// continue-through), but a malformed lava keeps the
/// restrictive one (`lava`, so `cannot_place_on`
/// still refuses founding on it). Any other name
/// answers `stone`, the palette's own
/// conservative-obstacle fallback, now explicit.
/// Preset-scoped: the three airs collapse to `None`,
/// so a generic config whose predicates distinguish
/// `cave_air` from `air` must use the raw `*_in`
/// entries with exact names instead.
fn projected_read_name(
    name: Option<&str>,
) -> Option<&'static str> {
    const KNOWN: &[&str] = &[
        "basalt", "blackstone", "lava", "water",
        "packed_ice", "ice", "blue_ice", "snow_block",
        "snow_layer", "powder_snow", "stone", "bedrock",
        "obsidian", "netherrack", "soul_sand",
        "soul_soil", "gravel", "glowstone",
        "magma_block", "bone_block", "crimson_nylium",
        "warped_nylium", "nether_wart_block",
        "warped_wart_block", "shroomlight", "fire",
        "soul_fire", "crimson_fungus", "warped_fungus",
        "crimson_roots", "warped_roots",
        "nether_sprouts", "weeping_vines",
        "weeping_vines_plant", "twisting_vines",
        "twisting_vines_plant", "brown_mushroom",
        "red_mushroom", "dirt", "grass_block", "sand",
        "end_stone", "chest", "spawner", "nether_wart",
    ];
    let name = name?;
    // Shared bracket-form parser (block_pile lane):
    // splits a well-formed `name[state]` reader
    // answer, rejects malformed bracket forms,
    // duplicate/ill-shaped state pairs, overlong
    // answers and contradictory snow states.
    let Some((short, state)) = crate::live48::
        block_pile::parse_pile_reader_name_state(name)
    else {
        // Malformed form: `stone` obstacle, except a
        // lava base keeps `cannot_place_on` (doc
        // above) instead of becoming supportable.
        let base = name
            .strip_prefix("minecraft:")
            .unwrap_or(name)
            .split('[')
            .next()
            .unwrap_or("");
        return Some(match base {
            "lava" | "flowing_lava" => "lava",
            _ => "stone",
        });
    };
    // Full snow is the sturdy cube, not the layer
    // (the parser already validated the snow state
    // semantics, so these pairs cannot contradict).
    if matches!(short, "snow" | "snow_layer")
        && state.is_some_and(|state| {
            state.split(',').any(|pair| {
                matches!(pair, "layers=8" | "height=7")
            })
        })
    {
        return Some("snow_block");
    }
    Some(match short {
        "air" | "cave_air" | "void_air" => return None,
        "flowing_lava" => "lava",
        "flowing_water" => "water",
        "magma" => "magma_block",
        // Palette-absent cannot_place_on tag members
        // (module doc): proxied to `bedrock`, which is
        // predicate-equivalent for both presets here,
        // so founding on them is refused instead of
        // reading as generic supportable stone.
        "nether_bricks" | "nether_brick_fence"
        | "nether_brick_stairs" => "bedrock",
        "snow" => "snow_layer",
        _ => KNOWN
            .iter()
            .find(|known| **known == short)
            .copied()
            .unwrap_or("stone"),
    })
}

/// The four `stepped_column_cluster` ranges for one
/// basalt-columns attempt, grouped so the wiring
/// site passes one named value instead of four
/// anonymous tuples it can transpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BasaltColumnsRanges {
    cluster_reach: (i32, i32),
    column_count: (i32, i32),
    column_reach: (i32, i32),
    height: (i32, i32),
}

impl BasaltColumnsRanges {
    /// The preset config these ranges parameterise.
    fn config(
        self,
    ) -> SteppedColumnClusterConfig<'static> {
        basalt_columns_config(
            self.cluster_reach,
            self.column_count,
            self.column_reach,
            self.height,
        )
    }
}

/// Large-main sourced variant, also the gate token
/// (see `BASALT_COLUMNS_LOCAL_CALIBRATION` below).
const BASALT_COLUMNS_SOURCED_TOKEN: BasaltColumnsRanges =
    BasaltColumnsRanges {
        cluster_reach: (5, 5),
        column_count: (50, 50),
        column_reach: (2, 3),
        height: (5, 10),
    };

/// Sourced basalt-columns variants (2026-12-18,
/// module doc top): the bundle's large/small weighted
/// selectors (9:1 each) folded with their placed
/// counts (large count_on_every_layer 2, small 4)
/// into ONE selector for the BDS 5-attempt model:
/// weights 2*9 / 2*1 / 4*9 / 4*1 = 18/2/36/4, so
/// large:small = 20:40 = placed 2:4 and each
/// family's main:wide = 9:1 exactly as on disk.
/// Ranges verbatim: large (reach 5, count 50,
/// column_reach 2..3, height 5..10) / (8, 15, 2..3,
/// 5..10); small (5, 50, 1, 1..4) / (8, 15, 1, 1..4).
/// Every variant is `RingOnly` (column_reach >= 1).
/// Harmonization, not Bedrock-proven identity.
const BASALT_COLUMNS_SOURCED_VARIANTS:
    [(BasaltColumnsRanges, i32); 4] = [
    (BASALT_COLUMNS_SOURCED_TOKEN, 18),
    (
        BasaltColumnsRanges {
            cluster_reach: (8, 8),
            column_count: (15, 15),
            column_reach: (2, 3),
            height: (5, 10),
        },
        2,
    ),
    (
        BasaltColumnsRanges {
            cluster_reach: (5, 5),
            column_count: (50, 50),
            column_reach: (1, 1),
            height: (1, 4),
        },
        36,
    ),
    (
        BasaltColumnsRanges {
            cluster_reach: (8, 8),
            column_count: (15, 15),
            column_reach: (1, 1),
            height: (1, 4),
        },
        4,
    ),
];

/// Farthest x/z reach of any sourced variant
/// (cluster_reach 8 + column_reach 3): the attempt
/// footprint/allowlist radius, known before any draw.
const BASALT_COLUMNS_MAX_RADIUS: i32 = 11;

/// Token the dimensions caller passes today. The
/// attempt entry no longer places a single caller
/// range set — it places the sourced weighted
/// selector above — so this value (the large-main
/// variant) is only the gate token proving the call
/// site opted into the sourced table, kept under its
/// old name because renaming it / dropping the
/// parameter is shared-caller (dimensions.rs) work
/// this lane must not do. Integrator: rename to
/// `BASALT_COLUMNS_SOURCED` and drop the parameter.
/// NOT local calibration any more, and still not a
/// vanilla claim (module doc).
pub(crate) const BASALT_COLUMNS_LOCAL_CALIBRATION:
    BasaltColumnsRanges = BASALT_COLUMNS_SOURCED_TOKEN;

/// Configured-feature JSON for one basalt attempt:
/// `minecraft:weighted_random_selector` over the
/// sourced variants, each entry the bundle's placed
/// shape (`data: {feature, placement: []}`, weight).
/// Decoded/placed by Horizon's dispatcher
/// (feature_graph WeightedChoice), whose sample draw
/// is the vanilla weighted draw; errors before any
/// RNG draw (pure string building + range checks).
fn basalt_columns_sourced_json() -> Result<String, String> {
    let mut entries = Vec::new();
    for (ranges, weight) in BASALT_COLUMNS_SOURCED_VARIANTS {
        let feature = stepped_column_cluster_feature_json(
            &ranges.config(),
        )?;
        entries.push(format!(
            "{{\"data\":{{\"feature\":{feature},\
             \"placement\":[]}},\"weight\":{weight}}}"
        ));
    }
    Ok(format!(
        "{{\"type\":\"minecraft:weighted_random_selector\",\
         \"features\":[{}]}}",
        entries.join(",")
    ))
}

/// Origin gate pre-check for one basalt attempt,
/// mirroring the vendored `can_place_at(origin)`
/// under the sourced predicates exactly: origin
/// replaceable (air, or lava at y 0..=31 — bundle
/// height_range with nether sea_level 31) over a
/// non-air support outside cannot_place_on (canonical
/// names, so the proxied nether-brick family refuses
/// too). Exists because the weighted selector draws
/// BEFORE the vendored origin gate: without this, a
/// refused origin would consume RNG and shift the
/// decor stream, breaking the no-draw-on-refusal
/// contract the single-config entry had. A refused
/// origin returns `placed = false`, zero cells, RNG
/// untouched — the vendored outcome, earlier.
fn basalt_origin_placeable<'a>(
    origin: (i32, i32, i32),
    block: &dyn Fn(i32, i32, i32) -> Option<&'a str>,
) -> bool {
    let at = projected_read_name(block(
        origin.0, origin.1, origin.2,
    ));
    let replaceable = at.is_none()
        || (at == Some("lava")
            && (0..=31).contains(&origin.1));
    if !replaceable {
        return false;
    }
    let below = projected_read_name(block(
        origin.0,
        origin.1 - 1,
        origin.2,
    ));
    below.is_some_and(|name| {
        !BASALT_CANNOT_PLACE_ON.contains(&name)
    })
}

/// One nether basalt-columns attempt, stamp-ready
/// (pass 9): the exact replacement for the
/// `block_column` single-column stamp inside
/// dimensions' BDS attempt loop (module doc step
/// 2). Nether bounds 0..=127 and lava level 31 are
/// fixed here so the caller cannot pass overworld
/// values; attempt frequency, biome/origin gates
/// and legacy seeding stay the caller's. `block`
/// BORROWS (overlay + terrain names, air = `None`)
/// and is canonicalised per read by
/// `projected_read_name`, so previously stamped
/// basalt reads as continue-through and lava as
/// cannot-place-on instead of generic stone.
/// `AlwaysDead`, invalid, drifted-from-sourced-token
/// ranges and inverted/empty/footprint-disjoint
/// stamp bounds error before any RNG draw
/// (`basalt_sourced_gate`,
/// `check_attempt_stamp_bounds`); a refused origin
/// (sourced predicates, `basalt_origin_placeable`)
/// likewise draws nothing. Placement is the sourced
/// weighted selector (`BASALT_COLUMNS_SOURCED_
/// VARIANTS`), footprint radius
/// `BASALT_COLUMNS_MAX_RADIUS`.
/// Every emitted cell
/// is shape-allowlisted BEFORE the `bounds` clip
/// (basalt, `pillar_axis=y`
/// only, within cluster+column reach of the origin,
/// y 0..=127): a vendored change
/// emitting a far/unknown cell errors the whole
/// attempt instead of stamping garbage -- including
/// a far cell outside `bounds`, which clipping
/// first would have silently hidden. Returned
/// cells are then clipped inside `bounds`. The caller
/// stamps cells verbatim (`dim_put_states`) only
/// where its overlay is still unoccupied, then
/// drops the read closure before the next attempt
/// so sequential attempts see each other's cells.
pub(crate) fn nether_basalt_columns_attempt_stamps<'a>(
    ranges: BasaltColumnsRanges,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'a str>,
    bounds: (i32, i32, i32, i32),
    world_seed: i64,
) -> Result<ProjectedStampOutcome, String> {
    // Enforced in production, not just named in
    // tests: AlwaysDead first, invalid ranges, then
    // exact sourced token -- a drifted range errors
    // before any RNG draw instead of silently
    // stamping a non-sourced density.
    basalt_sourced_gate(ranges)?;
    let json = basalt_columns_sourced_json()?;
    check_bounds(origin, 0, 127, BASALT_COLUMNS_MAX_RADIUS)?;
    check_attempt_stamp_bounds(
        bounds,
        origin,
        BASALT_COLUMNS_MAX_RADIUS,
    )?;
    if !basalt_origin_placeable(origin, block) {
        return Ok(ProjectedStampOutcome::default());
    }
    let canonical = |x: i32, y: i32, z: i32| {
        projected_read_name(block(x, y, z))
    };
    let outcome = horizon_configured_feature_cells_in(
        &json, origin, rng, &canonical, None, 0, 127,
        31, world_seed,
    )
    .map(|outcome| clip_y(outcome, 0, 127))?;
    // Allowlist the UNCLIPPED cells first (doc
    // above), then clip to `bounds` (already
    // validated non-inverted before any RNG draw).
    let mut stamped = bedrock_stamp_outcome(&outcome)?;
    let radius = BASALT_COLUMNS_MAX_RADIUS;
    allowlist_basalt_stamp_cells(
        &stamped.cells,
        origin,
        radius,
    )?;
    clip_stamp_bounds(&mut stamped, bounds);
    Ok(stamped)
}

/// Shared shape-allowlist loop behind the basalt /
/// ice twins below: every cell must satisfy the
/// twin's `shape`, lie within `radius` of the
/// origin on x/z, and sit in `y_range`. `label` /
/// `context` reproduce each twin's original error
/// text verbatim.
fn allowlist_stamp_cells(
    cells: &[ProjectedStampCell],
    origin: (i32, i32, i32),
    radius: i32,
    y_range: std::ops::RangeInclusive<i32>,
    context: String,
    label: &str,
    shape: impl Fn(&ProjectedStampCell) -> bool,
) -> Result<(), String> {
    for cell in cells {
        if !shape(cell)
            || !within_radius(cell.pos, origin, radius)
            || !y_range.contains(&cell.pos.1)
        {
            return Err(format!(
                "{label} attempt emitted \
                 out-of-shape stamp cell {cell:?} \
                 for origin {origin:?} {context}; \
                 stamping nothing"
            ));
        }
    }
    Ok(())
}

/// Shape allowlist for one basalt-columns attempt:
/// every emitted cell must be `minecraft:basalt`
/// with `pillar_axis=y` only, within `radius` of
/// the origin on x/z, and y in the nether range.
/// Run on the unclipped cells by
/// `nether_basalt_columns_attempt_stamps`, so an
/// out-of-shape cell outside the stamp bounds
/// errors the attempt instead of being clipped
/// away unseen.
fn allowlist_basalt_stamp_cells(
    cells: &[ProjectedStampCell],
    origin: (i32, i32, i32),
    radius: i32,
) -> Result<(), String> {
    allowlist_stamp_cells(
        cells,
        origin,
        radius,
        0..=127,
        format!("radius {radius}"),
        "basalt columns",
        |cell| {
            cell.bedrock_id == "minecraft:basalt"
                && cell.states
                    == [(
                        "pillar_axis".to_string(),
                        "y".to_string(),
                    )]
        },
    )
}

/// Shape allowlist for one ice-patch attempt:
/// every emitted cell must be
/// `minecraft:packed_ice`, stateless, within
/// `radius` (the config's max `size`) of the
/// origin on x/z, and y in `lowest..=origin_y`
/// (the projection drop, cap 0 still dropping
/// one). Run on the unclipped cells by
/// `ice_patch_attempt_stamps`, so an out-of-shape
/// cell outside the stamp bounds errors the
/// attempt instead of being clipped away unseen
/// -- the basalt twin's contract
/// (`allowlist_basalt_stamp_cells`), which this
/// entry previously lacked: it allowlisted only
/// the post-clip cells, so the clip could hide
/// exactly the cells the allowlist exists to
/// catch.
fn allowlist_ice_stamp_cells(
    cells: &[ProjectedStampCell],
    origin: (i32, i32, i32),
    radius: i32,
    lowest: i32,
) -> Result<(), String> {
    allowlist_stamp_cells(
        cells,
        origin,
        radius,
        lowest..=origin.1,
        format!("radius {radius} lowest {lowest}"),
        "ice patch",
        |cell| {
            cell.bedrock_id == "minecraft:packed_ice"
                && cell.states.is_empty()
        },
    )
}

/// One overworld ice-patch attempt, stamp-ready
/// (pass 9; production since 2026-12-18), the
/// patchy-square twin of
/// `nether_basalt_columns_attempt_stamps`: borrowing
/// read closure canonicalised by
/// `projected_read_name`, inverted/empty/
/// footprint-disjoint bounds error before any RNG
/// draw (`check_attempt_stamp_bounds`, basalt-twin
/// symmetry), every emitted cell
/// shape-allowlisted BEFORE the `bounds` clip
/// (packed ice, stateless, within `size` of the
/// origin, never above the origin and never below
/// its projection drop): a far/out-of-shape cell
/// outside `bounds` errors the attempt instead of
/// being clipped away unseen, exactly like the
/// basalt twin. `size`/`max_projection_height` are
/// NOT caller-supplied: they are the sourced
/// constants above (Java disk radius 2..3 /
/// half_height 1), enforced by
/// `ice_patch_sourced_gate`, so no call site can
/// drift to invented numbers. Attempt frequency
/// (BDS rule: 2/chunk, biome 140, heightmap
/// origin), the Java-target stamp guard and legacy
/// seeding stay the caller's; collect -> stamp ->
/// next attempt so sequential attempts see each
/// other's cells.
pub(crate) fn ice_patch_attempt_stamps<'a>(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'a str>,
    bounds: (i32, i32, i32, i32),
) -> Result<ProjectedStampOutcome, String> {
    let (size, max_projection_height) = (
        ICE_PATCH_SIZE,
        ICE_PATCH_MAX_PROJECTION_HEIGHT,
    );
    // One config for gate + placement: building it
    // twice let the gated values and the placed
    // values drift apart in a future edit.
    let config =
        ice_patch_config(size, max_projection_height);
    ice_patch_sourced_gate(&config)?;
    // Gate validated `size` (1..=16) before the
    // blocker tripwire, so `size.1` is the known
    // footprint radius here.
    check_attempt_stamp_bounds(bounds, origin, size.1)?;
    let canonical = |x: i32, y: i32, z: i32| {
        projected_read_name(block(x, y, z))
    };
    let outcome = horizon_patchy_square_cells(
        &config, origin, rng, &canonical,
    )?;
    // Allowlist the UNCLIPPED cells first (doc
    // above), then clip to `bounds` (already
    // validated non-inverted before any RNG draw).
    let mut stamped = bedrock_stamp_outcome(&outcome)?;
    let lowest = (i64::from(origin.1)
        - i64::from(max_projection_height.max(1)))
    .max(i64::from(MIN_Y)) as i32;
    allowlist_ice_stamp_cells(
        &stamped.cells,
        origin,
        size.1,
        lowest,
    )?;
    // Bounds validated before any RNG draw above;
    // clip the already-converted cells instead of
    // reconverting `outcome`.
    clip_stamp_bounds(&mut stamped, bounds);
    Ok(stamped)
}

/// One Bedrock feature whose engine-internal parameters
/// block vanilla wiring (module doc, pass 7 audit).
/// `known_rule` is the only BDS-sourced part (the
/// feature_rules distribution); every name in
/// `unknown_params` must come from a BDS harvest diff,
/// and every set in `unverified_predicates` is this
/// lane's shape guess until that diff lands. Test values
/// in this file are none of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(all(test, feature = "g4-tests"))]
struct BedrockParamsBlocker {
    bedrock_feature: &'static str,
    horizon_type: &'static str,
    known_rule: &'static str,
    unknown_params: &'static [&'static str],
    unverified_predicates: &'static [&'static str],
}

/// The full params-blocker inventory for this module.
/// Non-empty `unknown_params` on every row is the
/// blocker: wiring any row with invented numbers is
/// not vanilla, however plausible the shape looks.
#[cfg(all(test, feature = "g4-tests"))]
const BEDROCK_PARAMS_BLOCKERS: &[BedrockParamsBlocker] = &[
    BedrockParamsBlocker {
        bedrock_feature: "minecraft:basalt_columns_feature",
        horizon_type: "minecraft:stepped_column_cluster",
        known_rule: "surface_pass, biome tag basalt_deltas, \
                     5 iterations/chunk, x/z uniform [0,16], \
                     y uniform [0,124]; production \
                     harmonization wired 2026-12-18 from \
                     Java large/small selectors (module \
                     doc top), Bedrock-exact values still \
                     unknown",
        unknown_params: &[
            "cluster_reach",
            "column_count",
            "column_reach",
            "height",
        ],
        unverified_predicates: &[
            "continue_through",
            "can_replace",
            "cannot_place_on",
        ],
    },
    BedrockParamsBlocker {
        bedrock_feature: "minecraft:ice_patch_feature",
        horizon_type: "minecraft:projected_random_patchy_square",
        known_rule: "first_pass, biome tags ice_plains+mutated, \
                     2 iterations/chunk, x/z uniform [0,16], \
                     y = heightmap; production harmonization \
                     wired 2026-12-18 from Java disk radius \
                     2..3 / half_height 1 (header top), \
                     Bedrock-exact values still unknown",
        unknown_params: &["size", "max_projection_height"],
        unverified_predicates: &["project_through"],
    },
    // Pass 7: sibling rule with no wrapper at all in
    // this file — listed so it is not silently wired
    // through basalt_columns_config by analogy.
    BedrockParamsBlocker {
        bedrock_feature: "minecraft:_basalt_pillar_feature",
        horizon_type: "none (unmapped; do not assume \
                       stepped_column_cluster)",
        known_rule: "surface_pass, biome tag soulsand_valley, \
                     iterations Math.Random(10,20), \
                     x/z uniform [0,16], y uniform [0,124]",
        unknown_params: &["entire feature body"],
        unverified_predicates: &["entire feature body"],
    },
    // 2026-12-18 bundle check (module doc): the only
    // frozen-ocean ice rule in BDS 1.21.50.10
    // `.local-bundle` is this legacy surface-ice sheet;
    // `iceberg` appears 0 times in its definitions and
    // the Java datapack iceberg JSON carries no size,
    // so no iceberg size exists to wire here and none
    // may be borrowed from `ICE_PATCH_SIZE`. Listed so
    // it is not wired through `ice_patch_config` (or
    // sized by analogy) without a BDS harvest.
    BedrockParamsBlocker {
        bedrock_feature: "minecraft:legacy:ice_feature",
        horizon_type: "none (unmapped; not iceberg, do \
                       not assume \
                       projected_random_patchy_square)",
        known_rule: "after_surface_pass, biome tags \
                     frozen+ocean+monster, iterations 1, \
                     x/y/z = 0; no iceberg rule/body/size \
                     in .local-bundle BDS definitions \
                     (grep iceberg = 0)",
        unknown_params: &["size", "entire feature body"],
        unverified_predicates: &["entire feature body"],
    },
];

/// The one inventory lookup behind
/// `bedrock_params_blocked` and
/// `require_projected_params_harvested`, so the two
/// gates cannot disagree on which row a feature
/// maps to.
#[cfg(all(test, feature = "g4-tests"))]
fn bedrock_params_blocker(
    bedrock_feature: &str,
) -> Option<&'static BedrockParamsBlocker> {
    BEDROCK_PARAMS_BLOCKERS
        .iter()
        .find(|b| b.bedrock_feature == bedrock_feature)
}

/// Whether `bedrock_feature` still has engine-internal
/// parameters blocking a vanilla claim. Unknown names
/// answer `true`: absence from the inventory is not
/// proof of known parameters.
#[cfg(all(test, feature = "g4-tests"))]
fn bedrock_params_blocked(bedrock_feature: &str) -> bool {
    bedrock_params_blocker(bedrock_feature)
        .is_none_or(|b| !b.unknown_params.is_empty())
}

/// Wiring tripwire (pass 9): `Ok` only when
/// `bedrock_feature` is inventoried above AND its
/// row lists no unknown engine parameters — i.e.
/// a BDS harvest diff has supplied the numbers and
/// someone deliberately cleared the row. Until
/// then this errors naming every unknown parameter
/// and unverified predicate, so an integrator
/// cannot wire invented values by forgetting the
/// header. Unknown feature names error too:
/// absence from the inventory is not clearance
/// (same contract as `bedrock_params_blocked`).
/// Places nothing, draws no RNG.
#[cfg(all(test, feature = "g4-tests"))]
fn require_projected_params_harvested(
    bedrock_feature: &str,
) -> Result<(), String> {
    let Some(blocker) =
        bedrock_params_blocker(bedrock_feature)
    else {
        return Err(format!(
            "{bedrock_feature} is not in \
             BEDROCK_PARAMS_BLOCKERS; uninventoried \
             features are not cleared for wiring"
        ));
    };
    if blocker.unknown_params.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{bedrock_feature} wiring blocked: BDS harvest \
         still owes unknown params [{}] and unverified \
         predicates [{}]; known rule only: {}",
        blocker.unknown_params.join(", "),
        blocker.unverified_predicates.join(", "),
        blocker.known_rule,
    ))
}

/// Basalt-columns wiring gate (pass 9): the one call
/// the dimensions integrator makes before its first
/// attempt. Validates `config`, rejects an
/// `AlwaysDead` hollow-centre range outright (it
/// would waste every BDS attempt), then requires
/// the harvested-parameters tripwire above. On
/// `Ok` it returns the hollow-centre case being
/// shipped (`RingOnly` / `SometimesDeadRingOnly`)
/// for the caller to record next to the call, per
/// header step 4. Currently always `Err`: the
/// basalt row still lists unknown parameters.
#[cfg(all(test, feature = "g4-tests"))]
fn basalt_wiring_gate(
    config: &SteppedColumnClusterConfig<'_>,
) -> Result<HollowCentreContract, String> {
    let contract = hollow_centre_contract(config)?;
    if contract == HollowCentreContract::AlwaysDead {
        return Err(
            "basalt wiring blocked: column_reach is \
             exactly 0 (AlwaysDead hollow-centre \
             contract); every column would place \
             nothing"
                .to_string(),
        );
    }
    require_projected_params_harvested(
        "minecraft:basalt_columns_feature",
    )?;
    Ok(contract)
}

/// Sourced-values gate for the basalt call site as
/// wired today (2026-12-18, ice twin): `Ok(RingOnly)`
/// only for the exact sourced token
/// (`BASALT_COLUMNS_LOCAL_CALIBRATION`, old name —
/// see its doc), and only while every sourced variant
/// is itself `RingOnly` inside decode bounds. This
/// does NOT clear `BEDROCK_PARAMS_BLOCKERS` and is
/// not a vanilla claim — Bedrock-exact values remain
/// unproven (`basalt_wiring_gate` stays `Err`). Any
/// other ranges error here: changing the numbers is
/// a deliberate re-source (edit the variant table +
/// this gate together), never a silent drift.
/// `AlwaysDead` is named first, before the
/// exact-match check. Places nothing, draws no RNG.
/// Called by `nether_basalt_columns_attempt_stamps`
/// itself, so the wired production path cannot drift
/// silently.
fn basalt_sourced_gate(
    ranges: BasaltColumnsRanges,
) -> Result<HollowCentreContract, String> {
    let contract = hollow_centre_contract(&ranges.config())?;
    if contract == HollowCentreContract::AlwaysDead {
        return Err(format!(
            "basalt sourced column_reach {:?} \
             is AlwaysDead (hollow-centre contract); \
             refusing to wire a silently-dead range",
            ranges.column_reach
        ));
    }
    if ranges != BASALT_COLUMNS_LOCAL_CALIBRATION {
        return Err(format!(
            "basalt ranges {ranges:?} are not the \
             sourced token \
             {:?}; production places the sourced \
             weighted selector with the BDS harvest \
             still owed, so re-source deliberately \
             or clear the blocker row with harvested \
             values",
            BASALT_COLUMNS_LOCAL_CALIBRATION
        ));
    }
    for (variant, weight) in BASALT_COLUMNS_SOURCED_VARIANTS {
        if weight <= 0
            || hollow_centre_contract(&variant.config())?
                != HollowCentreContract::RingOnly
        {
            return Err(format!(
                "basalt sourced variant {variant:?} \
                 weight {weight} is not RingOnly \
                 with a positive weight"
            ));
        }
    }
    Ok(contract)
}

/// Sourced-values gate for the ice call site as
/// wired today (2026-12-18): `Ok` only for the
/// exact sourced config (packed_ice, size (2,3)
/// from the Java disk radius, cap 1 from its
/// half_height). This does NOT clear
/// `BEDROCK_PARAMS_BLOCKERS` and is not a vanilla
/// claim -- Bedrock-exact engine values remain
/// unproven and disk-vs-patchy equivalence is the
/// harmonization (header top); the vanilla gate
/// below stays `Err`. Any other values error here:
/// changing them is either a deliberate re-source
/// (edit the constants + this gate together) or
/// harvested Bedrock values (clear the blocker
/// row), never silent drift. Places nothing,
/// draws no RNG. Called by
/// `ice_patch_attempt_stamps` itself.
fn ice_patch_sourced_gate(
    config: &PatchySquareConfig<'_>,
) -> Result<(), String> {
    patchy_square_feature_json(config)?;
    if config.block != "packed_ice"
        || config.size != ICE_PATCH_SIZE
        || config.max_projection_height
            != ICE_PATCH_MAX_PROJECTION_HEIGHT
    {
        return Err(format!(
            "ice patch config block {:?} size {:?} \
             max_projection_height {} is not the \
             sourced values (packed_ice, {:?}, {}); \
             Bedrock-exact values are unproven, so \
             re-source deliberately or clear the \
             blocker row with harvested values",
            config.block,
            config.size,
            config.max_projection_height,
            ICE_PATCH_SIZE,
            ICE_PATCH_MAX_PROJECTION_HEIGHT,
        ));
    }
    Ok(())
}

/// Ice-patch VANILLA wiring gate (pass 9):
/// validates `config`, then requires the
/// harvested-parameters tripwire above. Still
/// always `Err`: the ice row lists Bedrock-exact
/// `size` / `max_projection_height` as unknown --
/// the sourced Java-disk values wired in
/// production (header top) are a harmonization,
/// not that harvest. Places nothing, draws no RNG.
#[cfg(all(test, feature = "g4-tests"))]
fn ice_patch_wiring_gate(
    config: &PatchySquareConfig<'_>,
) -> Result<(), String> {
    patchy_square_feature_json(config)?;
    require_projected_params_harvested(
        "minecraft:ice_patch_feature",
    )
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;
    // No `RandomSource` trait import: `LegacyRandom`
    // now carries an inherent `next_long` delegating
    // to the trait method (horizon-core random.rs),
    // so the no-RNG-draw assertions below resolve
    // without it; importing the trait was an unused-
    // import warning in the full-test log. (History:
    // snap-20261217-143512 test-g4 failed with 22
    // E0599 here before either existed.)
    use crate::features::HorizonPlacedCell;

    /// Flat support at y<=63 (named per test via the
    /// closure), air above.
    fn flat_grass(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> Option<&'static str> {
        if y <= 63 {
            Some("grass_block")
        } else {
            None
        }
    }

    fn flat_blackstone(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> Option<&'static str> {
        if y <= 63 {
            Some("blackstone")
        } else {
            None
        }
        // (test values below are test values only, not
        // claimed Bedrock-vanilla parameters)
    }

    #[test]
    fn ice_patch_centre_always_kept_within_square() {
        let mut rng = LegacyRandom::new(42);
        let out = horizon_ice_patch_cells(
            (2, 2),
            8,
            (0, 64, 0),
            &mut rng,
            flat_grass,
        )
        .expect("ice patch decodes");
        assert!(out.placed);
        // Centre keep-probability is 1 in Horizon's walk.
        assert!(
            out.cells
                .iter()
                .any(|c| c.pos == (0, 64, 0)),
            "centre cell missing: {:?}",
            out.cells
        );
        for cell in &out.cells {
            assert_eq!(cell.name, "packed_ice");
            assert!(cell.pos.0.abs() <= 2, "{cell:?}");
            assert!(cell.pos.2.abs() <= 2, "{cell:?}");
            // Support is grass, not project-through:
            // no drop below the origin layer.
            assert_eq!(cell.pos.1, 64, "{cell:?}");
        }
    }

    #[test]
    fn patchy_square_projection_drop_and_cap() {
        // Origin 6 above the surface: uncapped drop
        // lands on y=64, cap 2 stops at y=68. Horizon
        // writes the landing cell unconditionally.
        let dropped = horizon_ice_patch_cells(
            (1, 1),
            16,
            (0, 70, 0),
            &mut LegacyRandom::new(7),
            flat_grass,
        )
        .unwrap();
        assert!(
            dropped
                .cells
                .iter()
                .any(|c| c.pos == (0, 64, 0)),
            "{:?}",
            dropped.cells
        );
        let capped = horizon_ice_patch_cells(
            (1, 1),
            2,
            (0, 70, 0),
            &mut LegacyRandom::new(7),
            flat_grass,
        )
        .unwrap();
        assert!(
            capped
                .cells
                .iter()
                .any(|c| c.pos == (0, 68, 0)),
            "{:?}",
            capped.cells
        );
        assert!(
            capped.cells.iter().all(|c| c.pos.1 == 68),
            "{:?}",
            capped.cells
        );
    }

    #[test]
    fn patchy_square_cap_zero_still_drops_one() {
        // Horizon checks the drop counter after the
        // step (module doc): cap 0 from y=70 lands on
        // y=69, it does not stay at 70.
        let out = horizon_ice_patch_cells(
            (1, 1),
            0,
            (0, 70, 0),
            &mut LegacyRandom::new(7),
            flat_grass,
        )
        .unwrap();
        assert!(
            out.cells.iter().any(|c| c.pos == (0, 69, 0)),
            "{:?}",
            out.cells
        );
        assert!(
            out.cells.iter().all(|c| c.pos.1 == 69),
            "{:?}",
            out.cells
        );
    }

    #[test]
    fn basalt_reach_capped_by_height() {
        // cluster_reach 13 but height 1: effective
        // reach is min(height, reach) = 1, so column
        // centres stay within |dx|,|dz| <= 1 and their
        // column_reach-1 rings within 2, however many
        // are scattered; nothing rises above 64+1.
        // (column_reach 0 would place nothing at all:
        // dead step-0 centres, module doc.)
        let out = horizon_basalt_columns_cells_in(
            (13, 13),
            (150, 150),
            (1, 1),
            (1, 1),
            (0, 64, 0),
            &mut LegacyRandom::new(5),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert!(cell.pos.0.abs() <= 2, "{cell:?}");
            assert!(cell.pos.2.abs() <= 2, "{cell:?}");
            assert!((64..=65).contains(&cell.pos.1), "{cell:?}");
        }
    }

    #[test]
    fn basalt_centre_column_is_dead_step_zero() {
        // Pass-4 pin of the vendored quirk (module doc):
        // reach 0 / count 1 puts the only column on the
        // origin, its only in-column cell has step 0,
        // both searches require limit > 0, so nothing
        // places. The pre-pass-4 version of this test
        // asserted y=64..=67 here and would have failed.
        let out = horizon_basalt_columns_cells_in(
            (0, 0),
            (1, 1),
            (0, 0),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .expect("basalt columns decode");
        assert!(!out.placed);
        assert!(out.cells.is_empty(), "{:?}", out.cells);
        // column_reach 0 is dead at any scatter (every
        // column centre-only), while column_reach 1
        // rings place: reach 1 / count 150 / height 3,
        // x/z within the ring extent 2, every cell
        // basalt axis=y. The scatter does NOT reach
        // y=67, and pinning that is the point: the
        // first centre column is only scattered 17th
        // (seed 42), by which time earlier edge/corner
        // columns have already written basalt over its
        // step-1 ring cells. A written ring cell is
        // not `can_replace`, so the centre column
        // takes `find_air` with budget = step = 1,
        // checks only the basalt start cell, and gives
        // up (module doc contract point 2) — later
        // centre columns meet the same filled ring.
        // More columns therefore do not mean taller:
        // the exact top here is y=66 (an edge column,
        // blocks_y 2, ring step 1), never 67.
        let dead = horizon_basalt_columns_cells_in(
            (1, 1),
            (150, 150),
            (0, 0),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(!dead.placed);
        assert!(dead.cells.is_empty(), "{:?}", dead.cells);
        let out = horizon_basalt_columns_cells_in(
            (1, 1),
            (150, 150),
            (1, 1),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert_eq!(
            out.cells.iter().map(|c| c.pos.1).max(),
            Some(66),
            "{:?}",
            out.cells
        );
        for cell in &out.cells {
            assert_eq!(cell.name, "basalt");
            assert!(cell.pos.0.abs() <= 2, "{cell:?}");
            assert!(cell.pos.2.abs() <= 2, "{cell:?}");
            assert!((64..=66).contains(&cell.pos.1), "{cell:?}");
            assert!(
                cell.properties.contains(&("axis", "y")),
                "{cell:?}"
            );
        }
        // The y=67 ring top itself is real, but only
        // for a centre column whose ring is still
        // unwritten: a lone centre column (reach 0 /
        // count 1 / column_reach 1 / height 3) writes
        // its step-1 ring y=64..=67 (blocks_y 3).
        let lone = horizon_basalt_columns_cells_in(
            (0, 0),
            (1, 1),
            (1, 1),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(lone.placed);
        assert!(
            lone.cells.iter().any(|c| c.pos.1 == 67),
            "{:?}",
            lone.cells
        );
        assert!(
            lone.cells
                .iter()
                .all(|c| (c.pos.0, c.pos.2) != (0, 0)),
            "{:?}",
            lone.cells
        );
    }

    #[test]
    fn basalt_cluster_stays_in_reach_and_steps_down() {
        let out = horizon_basalt_columns_cells_in(
            (3, 3),
            (40, 40),
            (1, 1),
            (5, 5),
            (10, 64, -10),
            &mut LegacyRandom::new(99),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "basalt");
            // Column centres within reach 3, each column
            // spreads column_reach 1 further.
            assert!((cell.pos.0 - 10).abs() <= 4, "{cell:?}");
            assert!((cell.pos.2 + 10).abs() <= 4, "{cell:?}");
            // Height 5 at the centre, stepped down by
            // Manhattan distance: never above 64+5.
            assert!((64..=69).contains(&cell.pos.1), "{cell:?}");
        }
    }

    #[test]
    fn basalt_refused_over_lava_and_in_solid() {
        // Support is lava: cannot_place_on refuses
        // before any column is scattered.
        let over_lava = horizon_basalt_columns_cells_in(
            (2, 2),
            (10, 10),
            (1, 1),
            (4, 4),
            (0, 64, 0),
            &mut LegacyRandom::new(1),
            &|_: i32, y: i32, _: i32| {
                if y <= 63 {
                    Some("lava")
                } else {
                    None
                }
            },
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(!over_lava.placed);
        assert!(over_lava.cells.is_empty());
        // Origin inside solid ground: not can_replace.
        let in_solid = horizon_basalt_columns_cells_in(
            (2, 2),
            (10, 10),
            (1, 1),
            (4, 4),
            (0, 60, 0),
            &mut LegacyRandom::new(1),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(!in_solid.placed);
        assert!(in_solid.cells.is_empty());
    }

    #[test]
    fn deterministic_per_seed() {
        let run = |seed: i64| {
            horizon_basalt_columns_cells_in(
                (2, 4),
                (10, 30),
                (0, 2),
                (2, 6),
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                &flat_blackstone,
                0,
                127,
                31,
                0,
            )
            .unwrap()
            .cells
        };
        assert_eq!(run(1234), run(1234));
        assert_ne!(run(1234), run(4321));
    }

    #[test]
    fn invalid_configs_error_without_rng() {
        let mut rng = LegacyRandom::new(99);
        // Out-of-decode-bounds ranges (projected.rs).
        assert!(horizon_ice_patch_cells(
            (0, 2),
            8,
            (0, 64, 0),
            &mut rng,
            flat_grass,
        )
        .is_err());
        assert!(horizon_ice_patch_cells(
            (2, 17),
            8,
            (0, 64, 0),
            &mut rng,
            flat_grass,
        )
        .is_err());
        assert!(horizon_ice_patch_cells(
            (2, 2),
            -1,
            (0, 64, 0),
            &mut rng,
            flat_grass,
        )
        .is_err());
        assert!(horizon_basalt_columns_cells_in(
            (0, 14),
            (1, 1),
            (0, 0),
            (1, 1),
            (0, 64, 0),
            &mut rng,
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .is_err());
        assert!(horizon_basalt_columns_cells_in(
            (0, 0),
            (0, 1),
            (0, 0),
            (1, 1),
            (0, 64, 0),
            &mut rng,
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .is_err());
        // Inverted range and JSON-injection name.
        assert!(patchy_square_feature_json(
            &PatchySquareConfig {
                block: "packed_ice\"}",
                project_through: &["air"],
                size: (3, 1),
                max_projection_height: 0,
            }
        )
        .is_err());
        assert!(stepped_column_cluster_feature_json(
            &SteppedColumnClusterConfig {
                block: "basalt",
                continue_through: &[],
                can_replace: &["air"],
                can_replace_json: None,
                cannot_place_on: &["lava"],
                cluster_reach: (0, 0),
                column_count: (1, 1),
                column_reach: (0, 0),
                height: (1, 1),
            }
        )
        .is_err());
        // Inverted dimension bounds error before RNG.
        assert!(horizon_patchy_square_cells_in(
            &ice_patch_config((1, 1), 1),
            (0, 64, 0),
            &mut rng,
            &flat_grass,
            10,
            -10,
            SEA_LEVEL,
            0,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn json_shapes_name_the_26_3_types() {
        // The type strings are Horizon's 26.3 schema,
        // not Bedrock identifiers (module doc); pin
        // them so a rename cannot slip in silently.
        let patchy = patchy_square_feature_json(
            &ice_patch_config((2, 4), 8),
        )
        .unwrap();
        assert!(patchy.contains(
            "\"minecraft:projected_random_patchy_square\""
        ));
        assert!(patchy.contains("\"max_projection_height\":8"));
        let cluster = stepped_column_cluster_feature_json(
            &basalt_columns_config(
                (1, 4),
                (10, 20),
                (0, 1),
                (1, 5),
            ),
        )
        .unwrap();
        assert!(cluster
            .contains("\"minecraft:stepped_column_cluster\""));
        assert!(cluster.contains(
            "\"cannot_place_on\":[\"minecraft:lava\",\
             \"minecraft:bedrock\",\"minecraft:magma_block\",\
             \"minecraft:soul_sand\",\"minecraft:nether_wart\",\
             \"minecraft:chest\",\"minecraft:spawner\"]"
        ));
        assert!(cluster.contains("minecraft:any_of"));
        assert!(cluster.contains("relative_to_sea_level"));
        // Empty cannot_place_on = no restriction, valid.
        let unrestricted = stepped_column_cluster_feature_json(
            &SteppedColumnClusterConfig {
                cannot_place_on: &[],
                ..basalt_columns_config(
                    (0, 0),
                    (1, 1),
                    (0, 0),
                    (1, 1),
                )
            },
        )
        .unwrap();
        assert!(unrestricted.contains("\"cannot_place_on\":[]"));
    }

    #[test]
    fn huge_projection_cap_clamped_to_floor() {
        // Pass 4: cap i32::MAX over an all-air closure
        // must not loop billions of times or land below
        // min_y; clamped to origin_y - min_y = 128, so
        // kept cells land exactly on the floor.
        let out = horizon_patchy_square_cells_in(
            &ice_patch_config((1, 1), i32::MAX),
            (0, 64, 0),
            &mut LegacyRandom::new(7),
            &|_: i32, _: i32, _: i32| None,
            MIN_Y,
            MAX_Y,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        assert!(
            out.cells.iter().all(|c| c.pos.1 == MIN_Y),
            "{:?}",
            out.cells
        );
        // Origin on the floor: clamped cap 0 still drops
        // one step (Horizon quirk), below min_y, so the
        // clip empties the cells but `placed` stays true.
        let floored = horizon_patchy_square_cells_in(
            &ice_patch_config((1, 1), 8),
            (0, MIN_Y, 0),
            &mut LegacyRandom::new(7),
            &|_: i32, _: i32, _: i32| None,
            MIN_Y,
            MAX_Y,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(floored.placed);
        assert!(floored.cells.is_empty(), "{:?}", floored.cells);
    }

    #[test]
    fn cluster_cells_clipped_to_max_y() {
        // Height 10 from y=64 would reach 74; max_y 66
        // clips the returned cells, `placed` unchanged.
        // (Reach/count/column_reach 1/150/1: a lone
        // centre column places nothing, module doc.)
        let out = horizon_basalt_columns_cells_in(
            (1, 1),
            (150, 150),
            (1, 1),
            (10, 10),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            66,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty());
        assert!(
            out.cells.iter().all(|c| c.pos.1 <= 66),
            "{:?}",
            out.cells
        );
        assert!(
            out.cells.iter().any(|c| c.pos.1 == 66),
            "{:?}",
            out.cells
        );
    }

    #[test]
    fn origin_outside_bounds_errors_without_rng() {
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_patchy_square_cells_in(
            &ice_patch_config((1, 1), 1),
            (0, MAX_Y + 1, 0),
            &mut rng,
            &flat_grass,
            MIN_Y,
            MAX_Y,
            SEA_LEVEL,
            0,
        )
        .is_err());
        assert!(horizon_basalt_columns_cells_in(
            (0, 0),
            (1, 1),
            (0, 0),
            (1, 1),
            (0, 128, 0),
            &mut rng,
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn malformed_names_rejected_and_lists_deduped() {
        for bad in ["/packed_ice", "packed_ice/", "a//b", "1ice"] {
            assert!(
                patchy_square_feature_json(&PatchySquareConfig {
                    block: bad,
                    project_through: &["air"],
                    size: (1, 1),
                    max_projection_height: 0,
                })
                .is_err(),
                "{bad} accepted"
            );
        }
        let json = patchy_square_feature_json(&PatchySquareConfig {
            block: "packed_ice",
            project_through: &["air", "water", "air"],
            size: (1, 1),
            max_projection_height: 0,
        })
        .unwrap();
        assert_eq!(json.matches("\"minecraft:air\"").count(), 1);
        let cluster = stepped_column_cluster_feature_json(
            &SteppedColumnClusterConfig {
                cannot_place_on: &["water", "lava", "water"],
                ..basalt_columns_config(
                    (0, 0),
                    (1, 1),
                    (0, 0),
                    (1, 1),
                )
            },
        )
        .unwrap();
        // `water` appears only in cannot_place_on
        // (`lava` also sits in can_replace).
        assert_eq!(
            cluster.matches("\"minecraft:water\"").count(),
            1
        );
    }

    #[test]
    fn hollow_centre_contract_classifies_column_reach() {
        // Pass 6: the three contract cases, classified
        // from the sampled-per-column range alone.
        let contract = |column_reach| {
            hollow_centre_contract(&basalt_columns_config(
                (1, 1),
                (10, 10),
                column_reach,
                (3, 3),
            ))
        };
        assert_eq!(
            contract((0, 0)).unwrap(),
            HollowCentreContract::AlwaysDead
        );
        assert!(
            !HollowCentreContract::AlwaysDead
                .placement_possible()
        );
        assert_eq!(
            contract((0, 2)).unwrap(),
            HollowCentreContract::SometimesDeadRingOnly
        );
        assert_eq!(
            contract((1, 3)).unwrap(),
            HollowCentreContract::RingOnly
        );
        assert!(HollowCentreContract::RingOnly
            .placement_possible());
        // Invalid configs error instead of classifying:
        // out of decode bounds, inverted, and a bad
        // sibling field (whole-config validation).
        assert!(contract((0, 4)).is_err());
        assert!(contract((2, 1)).is_err());
        assert!(hollow_centre_contract(
            &basalt_columns_config(
                (1, 1),
                (10, 10),
                (1, 1),
                (0, 1),
            )
        )
        .is_err());
    }

    #[test]
    fn lone_column_is_exact_ring_around_hole() {
        // Pass 6 pin, isolated: cluster_reach 0 /
        // count 1 forces the only column onto the
        // origin, so no neighbour can fill the centre.
        // Height 3 on flat blackstone (top y=63):
        // a step-k cell writes y=64..=64+(3-k/2), the
        // centre writes nothing. Square footprint:
        // corners are step 2*reach, not excluded.
        // Exact final-cell counts: reach 1 = 28
        // (4 step-1 x 4 high + 4 step-2 x 3), reach 2
        // = 72, reach 3 = 120 (module doc contract).
        for (reach, expected) in [(1, 28), (2, 72), (3, 120)] {
            let out = horizon_basalt_columns_cells_in(
                (0, 0),
                (1, 1),
                (reach, reach),
                (3, 3),
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                &flat_blackstone,
                0,
                127,
                31,
                0,
            )
            .unwrap();
            assert!(out.placed, "reach {reach}");
            let cells = out.final_cells();
            assert_eq!(cells.len(), expected, "reach {reach}");
            assert!(
                cells
                    .iter()
                    .all(|c| (c.pos.0, c.pos.2) != (0, 0)),
                "reach {reach}: centre filled: {cells:?}"
            );
            for cell in &cells {
                let step = cell.pos.0.abs() + cell.pos.2.abs();
                assert!(step >= 1, "{cell:?}");
                assert!(
                    cell.pos.0.abs() <= reach
                        && cell.pos.2.abs() <= reach,
                    "{cell:?}"
                );
                assert!(
                    (64..=67 - step / 2).contains(&cell.pos.1),
                    "{cell:?} step {step}"
                );
            }
            // Ring top is the step-1 height, y=67.
            assert!(
                cells.iter().any(|c| c.pos.1 == 67),
                "reach {reach}: {cells:?}"
            );
        }
        // Repeating the SAME centre 150 times still
        // never fills it: neighbour fill needs a
        // different column centre, count alone is not
        // a fix. Final cells are the reach-1 ring.
        let repeated = horizon_basalt_columns_cells_in(
            (0, 0),
            (150, 150),
            (1, 1),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(repeated.placed);
        assert_eq!(repeated.final_cells().len(), 28);
        assert!(repeated
            .cells
            .iter()
            .all(|c| (c.pos.0, c.pos.2) != (0, 0)));
    }

    #[test]
    fn search_budget_is_exactly_the_step_surface() {
        // Pass 6: step 1 checks only its start cell.
        // Ground under the step-1 ring is one lower
        // (top y=62), so the start cell y=64 floats
        // over air at y=63 and find_surface (budget 1)
        // never reaches the landing cell y=63. Step-2
        // cells sit on the normal top y=63 and place.
        // A step+1 budget would fill the ring and
        // fail this test.
        let dipped = |x: i32, y: i32, z: i32| {
            let top = if x.abs() + z.abs() == 1 {
                62
            } else {
                63
            };
            if y <= top {
                Some("blackstone")
            } else {
                None
            }
        };
        let out = horizon_basalt_columns_cells_in(
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &dipped,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(
            out.cells
                .iter()
                .all(|c| c.pos.0.abs() + c.pos.2.abs() != 1),
            "step-1 ring placed: {:?}",
            out.cells
        );
        assert!(
            out.cells
                .iter()
                .any(|c| c.pos.0.abs() + c.pos.2.abs() == 2),
            "{:?}",
            out.cells
        );
    }

    #[test]
    fn search_budget_is_exactly_the_step_air() {
        // Pass 6, find_air twin: pre-existing basalt
        // at y=64 on the step-1 and step-2 rings, air
        // at y=65. Step 1 (budget 1) checks only the
        // basalt start cell and gives up despite the
        // air above; step 2 (budget 2) reaches y=65
        // and writes from there, never at y=64.
        let buried = |x: i32, y: i32, z: i32| {
            let step = x.abs() + z.abs();
            if y <= 63 {
                Some("blackstone")
            } else if y == 64 && (step == 1 || step == 2) {
                Some("basalt")
            } else {
                None
            }
        };
        let out = horizon_basalt_columns_cells_in(
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &buried,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(out.placed);
        assert!(
            out.cells
                .iter()
                .all(|c| c.pos.0.abs() + c.pos.2.abs() != 1),
            "step-1 ring placed: {:?}",
            out.cells
        );
        let step2: Vec<_> = out
            .cells
            .iter()
            .filter(|c| c.pos.0.abs() + c.pos.2.abs() == 2)
            .collect();
        assert!(!step2.is_empty(), "{:?}", out.cells);
        assert!(
            step2.iter().all(|c| c.pos.1 >= 65),
            "{step2:?}"
        );
        assert!(
            step2.iter().any(|c| c.pos.1 == 65),
            "{step2:?}"
        );
    }

    #[test]
    fn extreme_origins_and_bounds_error_without_rng() {
        // Caller-contract hardening (module doc): the
        // vendored offsets wrap, so an origin without
        // radius headroom at the i32 edge, bounds
        // touching the extremes, and an overspan
        // dimension all error before any RNG draw
        // instead of querying/writing wrapped cells
        // or looping the projection drop unbounded.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_ice_patch_cells(
            (1, 1),
            1,
            (i32::MAX, 64, 0),
            &mut rng,
            flat_grass,
        )
        .is_err());
        assert!(horizon_basalt_columns_cells_in(
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (0, 64, i32::MIN),
            &mut rng,
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .is_err());
        for (min_y, max_y) in [
            (i32::MIN, 127),
            (0, i32::MAX),
            (-64, 5000),
        ] {
            assert!(
                horizon_patchy_square_cells_in(
                    &ice_patch_config((1, 1), 1),
                    (0, 64, 0),
                    &mut rng,
                    &flat_grass,
                    min_y,
                    max_y,
                    SEA_LEVEL,
                    0,
                )
                .is_err(),
                "bounds {min_y}..={max_y} accepted"
            );
        }
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
        // Exactly enough headroom is allowed and no
        // cell wraps to the opposite side. The shared
        // dispatcher guard (features.rs
        // FEATURE_ORIGIN_EDGE_MARGIN) is stricter than
        // this module's radius check: origins within
        // 4096 of an i32 extreme error there, so the
        // nearest allowed edge origin is MAX - 4096.
        assert!(horizon_ice_patch_cells(
            (1, 1),
            1,
            (i32::MAX - 1, 64, 0),
            &mut LegacyRandom::new(7),
            flat_grass,
        )
        .is_err());
        let edge = horizon_ice_patch_cells(
            (1, 1),
            1,
            (i32::MAX - 4096, 64, 0),
            &mut LegacyRandom::new(7),
            flat_grass,
        )
        .unwrap();
        assert!(edge.placed);
        assert!(
            edge.cells
                .iter()
                .all(|c| c.pos.0 >= i32::MAX - 4097),
            "{:?}",
            edge.cells
        );
    }

    #[test]
    fn cluster_refusal_draws_no_rng() {
        // The origin gate runs before height/reach/
        // count are sampled (module doc), so a refused
        // attempt leaves the caller's stream untouched
        // — attempt frequency accounting stays exact.
        let mut rng = LegacyRandom::new(99);
        let out = horizon_basalt_columns_cells_in(
            (2, 2),
            (10, 10),
            (1, 1),
            (4, 4),
            (0, 64, 0),
            &mut rng,
            &|_: i32, y: i32, _: i32| {
                if y <= 63 {
                    Some("lava")
                } else {
                    None
                }
            },
            0,
            127,
            31,
            0,
        )
        .unwrap();
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn unknown_palette_block_errors_without_rng() {
        // A syntactically valid name outside the
        // features.rs veg palette is Horizon's decode
        // error; the dispatcher decodes before placing,
        // so the RNG stream is untouched (module doc).
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_patchy_square_cells(
            &PatchySquareConfig {
                block: "no_such_block",
                project_through: &["air"],
                size: (1, 1),
                max_projection_height: 1,
            },
            (0, 64, 0),
            &mut rng,
            flat_grass,
        )
        .is_err());
        assert!(horizon_stepped_column_cluster_cells_in(
            &SteppedColumnClusterConfig {
                block: "no_such_block",
                ..basalt_columns_config(
                    (1, 1),
                    (1, 1),
                    (1, 1),
                    (1, 1),
                )
            },
            (0, 64, 0),
            &mut rng,
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn bedrock_params_blocker_inventory_is_complete() {
        // Pass 7: every row still blocked, unknowns named,
        // and the basalt-pillar sibling is inventoried
        // separately from basalt columns. 2026-12-18: the
        // frozen-ocean legacy-ice sibling is inventoried
        // separately from ice_patch/iceberg (no iceberg
        // size exists in the local BDS bundle to wire).
        assert_eq!(BEDROCK_PARAMS_BLOCKERS.len(), 4);
        for blocker in BEDROCK_PARAMS_BLOCKERS {
            assert!(
                !blocker.unknown_params.is_empty(),
                "{blocker:?}"
            );
            assert!(
                !blocker.unverified_predicates.is_empty(),
                "{blocker:?}"
            );
            assert!(bedrock_params_blocked(
                blocker.bedrock_feature
            ));
        }
        let basalt = &BEDROCK_PARAMS_BLOCKERS[0];
        assert_eq!(
            basalt.unknown_params,
            [
                "cluster_reach",
                "column_count",
                "column_reach",
                "height"
            ]
        );
        assert!(basalt.known_rule.contains("5 iterations"));
        let ice = &BEDROCK_PARAMS_BLOCKERS[1];
        assert_eq!(
            ice.unknown_params,
            ["size", "max_projection_height"]
        );
        assert!(ice.known_rule.contains("2 iterations"));
        let pillar = &BEDROCK_PARAMS_BLOCKERS[2];
        assert_eq!(
            pillar.bedrock_feature,
            "minecraft:_basalt_pillar_feature"
        );
        assert!(pillar.known_rule.contains("soulsand_valley"));
        let legacy_ice = &BEDROCK_PARAMS_BLOCKERS[3];
        assert_eq!(
            legacy_ice.bedrock_feature,
            "minecraft:legacy:ice_feature"
        );
        assert_eq!(
            legacy_ice.unknown_params,
            ["size", "entire feature body"]
        );
        assert!(legacy_ice
            .known_rule
            .contains("frozen+ocean+monster"));
        assert!(legacy_ice
            .known_rule
            .contains("grep iceberg = 0"));
        // The tripwire names the missing size instead of
        // letting an invented iceberg/ice size through.
        let err = require_projected_params_harvested(
            "minecraft:legacy:ice_feature",
        )
        .unwrap_err();
        assert!(err.contains("size"), "{err}");
        // Unknown feature names are blocked, not cleared.
        assert!(bedrock_params_blocked("minecraft:nope"));
    }

    #[test]
    fn bedrock_stamp_outcome_maps_dedupes_and_sorts() {
        // Pass 8: final cell per position (last write
        // wins), sorted by position, Java axis already
        // pillar_axis, packed_ice stateless, cross-block
        // states dropped, missing/invalid axis -> y.
        let cell = |pos: (i32, i32, i32),
                    name: &'static str,
                    properties: Vec<(
                        &'static str,
                        &'static str,
                    )>| HorizonPlacedCell {
            pos,
            name,
            properties,
        };
        let outcome = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell((2, 64, 0), "packed_ice", vec![]),
                cell(
                    (0, 64, 0),
                    "basalt",
                    vec![("axis", "x")],
                ),
                // Later write at (2,64,0) wins; its
                // stray axis must not stamp on ice.
                cell(
                    (2, 64, 0),
                    "packed_ice",
                    vec![("axis", "z")],
                ),
                cell((1, 64, 0), "basalt", vec![]),
                cell(
                    (3, 64, 0),
                    "basalt",
                    vec![("axis", "diagonal")],
                ),
            ],
        };
        let stamped =
            bedrock_stamp_outcome(&outcome).unwrap();
        assert!(stamped.placed);
        assert_eq!(
            stamped.cells,
            vec![
                ProjectedStampCell {
                    pos: (0, 64, 0),
                    bedrock_id: "minecraft:basalt",
                    states: vec![(
                        "pillar_axis".into(),
                        "x".into()
                    )],
                },
                ProjectedStampCell {
                    pos: (1, 64, 0),
                    bedrock_id: "minecraft:basalt",
                    states: vec![(
                        "pillar_axis".into(),
                        "y".into()
                    )],
                },
                ProjectedStampCell {
                    pos: (2, 64, 0),
                    bedrock_id: "minecraft:packed_ice",
                    states: vec![],
                },
                ProjectedStampCell {
                    pos: (3, 64, 0),
                    bedrock_id: "minecraft:basalt",
                    states: vec![(
                        "pillar_axis".into(),
                        "y".into()
                    )],
                },
            ]
        );
        // Unmapped generic-config block: error naming
        // it, never a silently dropped cell.
        let generic = HorizonFeatureOutcome {
            placed: true,
            cells: vec![cell((0, 64, 0), "stone", vec![])],
        };
        let err = bedrock_stamp_outcome(&generic)
            .unwrap_err();
        assert!(err.contains("stone"), "{err}");
        assert_eq!(
            bedrock_projected_cell("stone", &[]),
            None
        );
    }

    #[test]
    fn bedrock_stamp_bounds_clip_exclusive_max() {
        // Pass 8: dim_put Bounds convention, min
        // inclusive / max exclusive on x and z; y
        // untouched; placed survives a full clip;
        // inverted bounds error, empty bounds stamp
        // nothing without erroring.
        let outcome = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                HorizonPlacedCell {
                    pos: (0, 64, 0),
                    name: "packed_ice",
                    properties: vec![],
                },
                HorizonPlacedCell {
                    pos: (16, 64, 0),
                    name: "packed_ice",
                    properties: vec![],
                },
                HorizonPlacedCell {
                    pos: (0, 200, 15),
                    name: "packed_ice",
                    properties: vec![],
                },
                HorizonPlacedCell {
                    pos: (-1, 64, 0),
                    name: "packed_ice",
                    properties: vec![],
                },
            ],
        };
        let stamped = bedrock_stamp_outcome_in_bounds(
            &outcome,
            (0, 0, 16, 16),
        )
        .unwrap();
        assert!(stamped.placed);
        let poses: Vec<_> =
            stamped.cells.iter().map(|c| c.pos).collect();
        assert_eq!(poses, vec![(0, 64, 0), (0, 200, 15)]);
        let empty = bedrock_stamp_outcome_in_bounds(
            &outcome,
            (0, 0, 0, 16),
        )
        .unwrap();
        assert!(empty.placed && empty.cells.is_empty());
        assert!(bedrock_stamp_outcome_in_bounds(
            &outcome,
            (16, 0, 0, 16),
        )
        .is_err());
        assert!(bedrock_stamp_outcome_in_bounds(
            &outcome,
            (0, 16, 16, 0),
        )
        .is_err());
    }

    #[test]
    fn preset_outcomes_stamp_without_mapping_error() {
        // Pass 8 end-to-end: both presets convert
        // cleanly; every stamp cell is already the
        // Bedrock id/state the integrator writes.
        // (Test parameter values only, not vanilla.)
        let ice = horizon_ice_patch_cells(
            (2, 2),
            8,
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            flat_grass,
        )
        .unwrap();
        let stamped = bedrock_stamp_outcome_in_bounds(
            &ice,
            (-16, -16, 16, 16),
        )
        .unwrap();
        assert!(stamped.placed);
        assert!(!stamped.cells.is_empty());
        assert!(stamped.cells.iter().all(|c| {
            c.bedrock_id == "minecraft:packed_ice"
                && c.states.is_empty()
        }));

        let basalt = horizon_basalt_columns_cells_in(
            (2, 2),
            (20, 20),
            (1, 1),
            (4, 4),
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &flat_blackstone,
            0,
            127,
            31,
            0,
        )
        .unwrap();
        let stamped = bedrock_stamp_outcome(&basalt)
            .expect("basalt preset always maps");
        assert_eq!(stamped.placed, basalt.placed);
        assert!(stamped.cells.iter().all(|c| {
            c.bedrock_id == "minecraft:basalt"
                && c.states
                    == vec![(
                        "pillar_axis".to_string(),
                        "y".to_string(),
                    )]
        }));
    }

    #[test]
    fn wiring_gates_trip_until_bds_harvest() {
        // Pass 9 tripwire: with the blocker rows as
        // they stand, both preset gates error naming
        // the unknown engine parameters; an
        // uninventoried feature is not cleared; the
        // basalt-pillar sibling stays blocked too.
        // (Config values are test values only.)
        let basalt = basalt_columns_config(
            (2, 2),
            (20, 20),
            (1, 1),
            (4, 4),
        );
        let err = basalt_wiring_gate(&basalt).unwrap_err();
        for name in [
            "cluster_reach",
            "column_count",
            "column_reach",
            "height",
            "cannot_place_on",
        ] {
            assert!(err.contains(name), "{name}: {err}");
        }
        let ice = ice_patch_config((2, 2), 8);
        let err = ice_patch_wiring_gate(&ice).unwrap_err();
        assert!(err.contains("size"), "{err}");
        assert!(
            err.contains("max_projection_height"),
            "{err}"
        );
        assert!(err.contains("project_through"), "{err}");
        assert!(require_projected_params_harvested(
            "minecraft:_basalt_pillar_feature"
        )
        .is_err());
        let err = require_projected_params_harvested(
            "minecraft:nope",
        )
        .unwrap_err();
        assert!(err.contains("not cleared"), "{err}");
    }

    #[test]
    fn basalt_gate_rejects_always_dead_first() {
        // Pass 9: column_reach exactly 0 is named as
        // AlwaysDead, not hidden behind the params
        // blocker; an invalid config still errors as
        // a config error before either gate check.
        let dead = basalt_columns_config(
            (2, 2),
            (20, 20),
            (0, 0),
            (4, 4),
        );
        let err = basalt_wiring_gate(&dead).unwrap_err();
        assert!(err.contains("AlwaysDead"), "{err}");
        let invalid = basalt_columns_config(
            (2, 2),
            (20, 20),
            (1, 1),
            (0, 0),
        );
        assert!(basalt_wiring_gate(&invalid).is_err());
        let invalid_ice = ice_patch_config((0, 0), 8);
        assert!(ice_patch_wiring_gate(&invalid_ice).is_err());
    }
    #[test]
    fn projected_read_name_canonicalises_borrowed_names() {
        // Pass 9: predicate-relevant names survive,
        // Bedrock aliases map to palette names, airs
        // collapse to None, unknown occupied cells are
        // the explicit stone obstacle.
        assert_eq!(projected_read_name(None), None);
        for air in ["air", "minecraft:cave_air", "void_air"] {
            assert_eq!(projected_read_name(Some(air)), None);
        }
        assert_eq!(
            projected_read_name(Some("minecraft:basalt")),
            Some("basalt")
        );
        assert_eq!(
            projected_read_name(Some("flowing_lava")),
            Some("lava")
        );
        assert_eq!(
            projected_read_name(Some("minecraft:magma")),
            Some("magma_block")
        );
        assert_eq!(
            projected_read_name(Some("blackstone")),
            Some("blackstone")
        );
        assert_eq!(
            projected_read_name(Some("minecraft:quartz_ore")),
            Some("stone")
        );
        assert_eq!(
            projected_read_name(Some("flowing_water")),
            Some("water")
        );
        assert_eq!(
            projected_read_name(Some("minecraft:snow")),
            Some("snow_layer")
        );
        assert_eq!(
            projected_read_name(Some("minecraft:packed_ice")),
            Some("packed_ice")
        );
        assert_eq!(
            projected_read_name(Some("minecraft:lava")),
            Some("lava")
        );
        // Well-formed bracket states canonicalise by
        // base name (the reader form the adapter and
        // block_pile lane accept): stated basalt keeps
        // continue-through, stated lava/water keep
        // their predicates, full snow is the cube.
        for (stated, want) in [
            ("minecraft:basalt[pillar_axis=y]", "basalt"),
            ("basalt[axis=x]", "basalt"),
            (
                "minecraft:flowing_lava[liquid_depth=0]",
                "lava",
            ),
            ("flowing_water[liquid_depth=3]", "water"),
            ("minecraft:magma[]", "stone"),
            ("snow[height=7]", "snow_block"),
            ("snow_layer[layers=8]", "snow_block"),
            ("snow[height=0]", "snow_layer"),
            ("snow_layer[layers=1]", "snow_layer"),
        ] {
            assert_eq!(
                projected_read_name(Some(stated)),
                Some(want),
                "{stated}"
            );
        }
        // Malformed bracket forms never grant a
        // permissive predicate: corrupt stated air /
        // water / basalt is the stone obstacle, while
        // corrupt stated lava keeps `cannot_place_on`.
        for (stated, want) in [
            ("air[foo=bar", "stone"),
            ("flowing_water[level=]", "stone"),
            ("basalt[pillar_axis=y][axis=y]", "stone"),
            ("basalt[pillar_axis=y,pillar_axis=x]", "stone"),
            ("snow[layers=9]", "stone"),
            ("flowing_lava[liquid_depth=]", "lava"),
            ("minecraft:lava[liquid_depth=0][x=y]", "lava"),
        ] {
            assert_eq!(
                projected_read_name(Some(stated)),
                Some(want),
                "{stated}"
            );
        }
    }

    #[test]
    fn nether_basalt_attempt_stamps_borrowing_read() {
        // Pass 9 end-to-end over a borrowing closure:
        // owned overlay names (a pre-stamped basalt
        // cell beside the origin reads continue-
        // through, not stone) plus prefixed terrain
        // names, exactly the dimensions wiring shape.
        // Sourced selector, not vanilla-proven.
        let mut overlay: std::collections::HashMap<
            (i32, i32, i32),
            String,
        > = std::collections::HashMap::new();
        overlay.insert(
            (1, 64, 0),
            "minecraft:basalt".to_string(),
        );
        let read = |x: i32, y: i32, z: i32| {
            overlay
                .get(&(x, y, z))
                .map(|name| name.as_str())
                .or(if y <= 63 {
                    Some("minecraft:blackstone")
                } else {
                    None
                })
        };
        let stamped = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &read,
            (-16, -16, 16, 16),
            0,
        )
        .expect("basalt attempt stamps");
        assert!(stamped.placed);
        assert!(!stamped.cells.is_empty());
        let mut poses: Vec<_> =
            stamped.cells.iter().map(|c| c.pos).collect();
        let sorted = {
            let mut v = poses.clone();
            v.sort();
            v.dedup();
            v
        };
        assert_eq!(poses, sorted, "final cells sorted/unique");
        poses.clear();
        for cell in &stamped.cells {
            assert_eq!(cell.bedrock_id, "minecraft:basalt");
            assert_eq!(
                cell.states,
                [(
                    "pillar_axis".to_string(),
                    "y".to_string()
                )]
            );
            // Sourced footprint radius 8 + 3.
            assert!(cell.pos.0.abs() <= 11, "{cell:?}");
            assert!(cell.pos.2.abs() <= 11, "{cell:?}");
            assert!((0..=127).contains(&cell.pos.1));
        }
        // Bounds clip is honoured by the attempt entry.
        let clipped = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            &read,
            (0, 0, 1, 1),
            0,
        )
        .unwrap();
        assert!(clipped
            .cells
            .iter()
            .all(|c| c.pos.0 == 0 && c.pos.2 == 0));
    }

    #[test]
    fn basalt_attempt_rejects_dead_ranges_without_rng() {
        // Pass 9: AlwaysDead and inverted bounds error
        // before the legacy stream moves, so a wiring
        // mistake cannot silently waste attempts or
        // shift the decor stream.
        let mut rng = LegacyRandom::new(99);
        let dead = BasaltColumnsRanges {
            column_reach: (0, 0),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        let err = nether_basalt_columns_attempt_stamps(
            dead,
            (0, 64, 0),
            &mut rng,
            &flat_blackstone,
            (-16, -16, 16, 16),
            0,
        )
        .unwrap_err();
        assert!(err.contains("AlwaysDead"), "{err}");
        assert!(nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut rng,
            &|_: i32, _: i32, _: i32| None,
            (16, 0, 0, 16),
            0,
        )
        .is_err());
        assert!(ice_patch_attempt_stamps(
            (0, 64, 0),
            &mut rng,
            &|_: i32, _: i32, _: i32| None,
            (0, 16, 16, 0),
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
        // The sourced token itself is RingOnly, inside
        // decode bounds, and still params-blocked:
        // wiring it is not a vanilla claim.
        assert_eq!(
            hollow_centre_contract(
                &BASALT_COLUMNS_LOCAL_CALIBRATION.config()
            )
            .unwrap(),
            HollowCentreContract::RingOnly
        );
        assert_eq!(
            BASALT_COLUMNS_LOCAL_CALIBRATION.height,
            (5, 10),
            "sourced large-main variant height"
        );
        assert!(bedrock_params_blocked(
            "minecraft:basalt_columns_feature"
        ));
    }

    #[test]
    fn ice_patch_attempt_stamps_sourced_values() {
        // Production entry (2026-12-18): sourced
        // constants only -- BDS 2/chunk, Java disk
        // radius 2..3 -> size (2,3), half_height 1
        // -> cap 1, target list verbatim. Origin at
        // surface height over grass: centre kept,
        // every cell packed_ice stateless within
        // radius 3 at the origin layer. The vanilla
        // gate/blocker stay shut: Bedrock-exact
        // values unproven, harmonization only.
        assert_eq!(ICE_PATCH_ATTEMPTS_PER_CHUNK, 2);
        assert_eq!(ICE_PATCH_SIZE, (2, 3));
        assert_eq!(ICE_PATCH_MAX_PROJECTION_HEIGHT, 1);
        assert_eq!(
            ICE_PATCH_TARGET_BLOCKS,
            &[
                "dirt",
                "grass_block",
                "podzol",
                "coarse_dirt",
                "mycelium",
                "snow_block",
                "ice",
            ]
        );
        assert!(bedrock_params_blocked(
            "minecraft:ice_patch_feature"
        ));
        assert!(ice_patch_wiring_gate(&ice_patch_config(
            ICE_PATCH_SIZE,
            ICE_PATCH_MAX_PROJECTION_HEIGHT,
        ))
        .is_err());
        let read = |_: i32, y: i32, _: i32| {
            if y <= 64 {
                Some("minecraft:grass_block")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(42);
        let stamped = ice_patch_attempt_stamps(
            (0, 64, 0),
            &mut rng,
            &read,
            (-16, -16, 16, 16),
        )
        .expect("sourced ice attempt stamps");
        assert!(
            stamped
                .cells
                .iter()
                .any(|c| c.pos == (0, 64, 0)),
            "centre cell missing: {:?}",
            stamped.cells
        );
        for cell in &stamped.cells {
            assert_eq!(cell.bedrock_id, "minecraft:packed_ice");
            assert!(cell.states.is_empty(), "{cell:?}");
            assert!(cell.pos.0.abs() <= 3, "{cell:?}");
            assert!(cell.pos.2.abs() <= 3, "{cell:?}");
            assert_eq!(cell.pos.1, 64, "{cell:?}");
        }
    }

    #[test]
    fn sourced_gate_is_not_vanilla_gate() {
        // Wired-today contract: exact sourced token
        // passes the sourced gate as RingOnly while the
        // vanilla gate and blocker stay shut (BDS
        // harvest owed); drifted ranges and AlwaysDead
        // error by name. No RNG exists to draw here.
        assert_eq!(
            basalt_sourced_gate(
                BASALT_COLUMNS_LOCAL_CALIBRATION
            )
            .unwrap(),
            HollowCentreContract::RingOnly
        );
        assert!(bedrock_params_blocked(
            "minecraft:basalt_columns_feature"
        ));
        assert!(basalt_wiring_gate(
            &BASALT_COLUMNS_LOCAL_CALIBRATION.config()
        )
        .is_err());
        let drifted = BasaltColumnsRanges {
            height: (2, 7),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        let err =
            basalt_sourced_gate(drifted).unwrap_err();
        assert!(err.contains("sourced"), "{err}");
        assert!(err.contains("BDS harvest"), "{err}");
        let dead = BasaltColumnsRanges {
            column_reach: (0, 0),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        let err =
            basalt_sourced_gate(dead).unwrap_err();
        assert!(err.contains("AlwaysDead"), "{err}");
        let invalid = BasaltColumnsRanges {
            height: (0, 0),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        assert!(basalt_sourced_gate(invalid).is_err());
    }

    #[test]
    fn basalt_sourced_variants_match_bundle_on_disk() {
        // Values read 2026-12-18 from
        // worldgen-bundle/features.json (large/small
        // basalt columns, selector 9:1) +
        // placed_features.json (count_on_every_layer
        // large 2, small 4) -> weights 18/2/36/4.
        // Pinning them here: any drift is a deliberate
        // re-source, never a silent edit. Still
        // params-blocked: harmonization, not a
        // Bedrock-exact claim.
        let table: Vec<_> = BASALT_COLUMNS_SOURCED_VARIANTS
            .iter()
            .map(|(r, w)| {
                (
                    r.cluster_reach,
                    r.column_count,
                    r.column_reach,
                    r.height,
                    *w,
                )
            })
            .collect();
        assert_eq!(
            table,
            vec![
                ((5, 5), (50, 50), (2, 3), (5, 10), 18),
                ((8, 8), (15, 15), (2, 3), (5, 10), 2),
                ((5, 5), (50, 50), (1, 1), (1, 4), 36),
                ((8, 8), (15, 15), (1, 1), (1, 4), 4),
            ]
        );
        assert_eq!(BASALT_COLUMNS_MAX_RADIUS, 11);
        assert!(bedrock_params_blocked(
            "minecraft:basalt_columns_feature"
        ));
        let json = basalt_columns_sourced_json().unwrap();
        assert!(json.contains(
            "\"minecraft:weighted_random_selector\""
        ));
        for weight in [18, 2, 36, 4] {
            assert!(
                json.contains(&format!(
                    "\"weight\":{weight}"
                )),
                "weight {weight}: {json}"
            );
        }
        // Bundle predicates ride every variant.
        assert_eq!(
            json.matches("relative_to_sea_level").count(),
            4
        );
        assert_eq!(
            json.matches("minecraft:magma_block").count(),
            4
        );
    }

    #[test]
    fn basalt_origin_gate_refuses_cannot_place_on_tag() {
        // Sourced cannot_place_on tag, end to end:
        // palette members and the proxied nether-brick
        // family refuse before any RNG draw (the
        // weighted selector must not consume the
        // stream on a refused origin); a blackstone
        // support places. Lava AT the origin is
        // replaceable only at y <= 31 (bundle
        // height_range, nether sea_level).
        for support in [
            "minecraft:lava",
            "minecraft:bedrock",
            "minecraft:magma_block",
            "minecraft:soul_sand",
            "minecraft:nether_bricks",
            "minecraft:nether_brick_fence",
            "minecraft:nether_brick_stairs",
            "minecraft:nether_wart",
            "minecraft:chest",
            "minecraft:spawner",
        ] {
            let mut rng = LegacyRandom::new(99);
            let read = |_: i32, y: i32, _: i32| {
                if y <= 63 {
                    Some(support)
                } else {
                    None
                }
            };
            let stamped =
                nether_basalt_columns_attempt_stamps(
                    BASALT_COLUMNS_LOCAL_CALIBRATION,
                    (0, 64, 0),
                    &mut rng,
                    &read,
                    (-16, -16, 16, 16),
                    0,
                )
                .unwrap();
            assert!(!stamped.placed, "{support}");
            assert!(stamped.cells.is_empty(), "{support}");
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(99).next_long(),
                "{support} consumed RNG"
            );
        }
        assert_eq!(
            projected_read_name(Some(
                "minecraft:nether_bricks"
            )),
            Some("bedrock")
        );
        // High lava origin: not replaceable, refused.
        let mut rng = LegacyRandom::new(99);
        let high_lava = |_: i32, y: i32, _: i32| {
            if y <= 64 {
                Some("minecraft:lava")
            } else {
                None
            }
        };
        // Origin cell itself lava at y=64, support
        // below also lava: refused either way, no RNG.
        let stamped = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut rng,
            &high_lava,
            (-16, -16, 16, 16),
            0,
        )
        .unwrap();
        assert!(!stamped.placed);
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn basalt_attempt_lava_support_refused_via_borrowing_read() {
        // The gain over the wired stone-flattening read:
        // an occupied lava support cell reads as lava,
        // so cannot_place_on refuses before sampling --
        // placed=false, zero cells, RNG untouched.
        let mut rng = LegacyRandom::new(99);
        let read = |_: i32, y: i32, _: i32| {
            if y <= 63 {
                Some("minecraft:flowing_lava")
            } else {
                None
            }
        };
        let stamped = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut rng,
            &read,
            (-16, -16, 16, 16),
            0,
        )
        .unwrap();
        assert!(!stamped.placed);
        assert!(stamped.cells.is_empty());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn basalt_attempt_stated_lava_support_refused() {
        // End-to-end twin of the bare-lava refusal
        // above, over the bracket-state reader form:
        // a stated flowing-lava support must read as
        // lava (cannot_place_on refuses before
        // sampling), not as the stone obstacle a
        // stated name used to fall through to --
        // which founded the cluster on lava.
        let mut rng = LegacyRandom::new(99);
        let read = |_: i32, y: i32, _: i32| {
            if y <= 63 {
                Some(
                    "minecraft:flowing_lava\
                     [liquid_depth=0]",
                )
            } else {
                None
            }
        };
        let stamped = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            (0, 64, 0),
            &mut rng,
            &read,
            (-16, -16, 16, 16),
            0,
        )
        .unwrap();
        assert!(!stamped.placed);
        assert!(stamped.cells.is_empty());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn attempt_entries_reject_invalid_params_without_rng() {
        // Invalid ranges/size/cap error before the
        // legacy stream moves, same contract as
        // AlwaysDead/inverted bounds above.
        let mut rng = LegacyRandom::new(99);
        let air = |_: i32, _: i32, _: i32| None;
        let bad_height = BasaltColumnsRanges {
            height: (0, 0),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        assert!(nether_basalt_columns_attempt_stamps(
            bad_height,
            (0, 64, 0),
            &mut rng,
            &air,
            (-16, -16, 16, 16),
            0,
        )
        .is_err());
        // Ice takes no caller size/cap any more:
        // drifted configs error at the sourced gate,
        // and disjoint stamp bounds error in the
        // production entry, both before any draw.
        for (size, cap) in [((0, 0), 8), ((2, 2), -1), ((2, 17), 8)] {
            assert!(
                ice_patch_sourced_gate(
                    &ice_patch_config(size, cap)
                )
                .is_err(),
                "size {size:?} cap {cap} accepted"
            );
        }
        assert!(ice_patch_attempt_stamps(
            (0, 64, 0),
            &mut rng,
            &air,
            (32, 32, 48, 48),
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn basalt_attempt_rejects_drifted_ranges_without_rng() {
        // Production enforcement, not just the gate
        // helper: a valid-but-drifted range must not
        // stamp a non-sourced density, and the
        // legacy stream must not move.
        let mut rng = LegacyRandom::new(99);
        let drifted = BasaltColumnsRanges {
            height: (2, 7),
            ..BASALT_COLUMNS_LOCAL_CALIBRATION
        };
        let err = nether_basalt_columns_attempt_stamps(
            drifted,
            (0, 64, 0),
            &mut rng,
            &flat_blackstone,
            (-16, -16, 16, 16),
            0,
        )
        .unwrap_err();
        assert!(err.contains("sourced"), "{err}");
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn basalt_allowlist_rejects_far_cell_before_bounds_clip() {
        // The allowlist runs on unclipped cells: a far
        // cell that stamp bounds (0,0,1,1) would have
        // clipped away must still error the attempt,
        // while an in-radius cell outside those bounds
        // passes the allowlist (clipping it is the
        // bounds step's job, covered end-to-end by
        // `nether_basalt_attempt_stamps_borrowing_read`).
        let cell = |pos, bedrock_id, axis: &str| {
            ProjectedStampCell {
                pos,
                bedrock_id,
                states: vec![(
                    "pillar_axis".to_string(),
                    axis.to_string(),
                )],
            }
        };
        let origin = (0, 64, 0);
        let radius = BASALT_COLUMNS_LOCAL_CALIBRATION
            .cluster_reach
            .1
            + BASALT_COLUMNS_LOCAL_CALIBRATION
                .column_reach
                .1;
        assert!(allowlist_basalt_stamp_cells(
            &[cell((radius, 64, -radius), "minecraft:basalt", "y")],
            origin,
            radius,
        )
        .is_ok());
        for bad in [
            cell((100, 64, 0), "minecraft:basalt", "y"),
            cell((0, 64, -100), "minecraft:basalt", "y"),
            cell((0, 128, 0), "minecraft:basalt", "y"),
            cell((0, -1, 0), "minecraft:basalt", "y"),
            cell((0, 64, 0), "minecraft:basalt", "x"),
            cell((0, 64, 0), "minecraft:blackstone", "y"),
        ] {
            let err = allowlist_basalt_stamp_cells(
                &[bad],
                origin,
                radius,
            )
            .unwrap_err();
            assert!(err.contains("out-of-shape"), "{err}");
        }
    }

    #[test]
    fn ice_allowlist_rejects_far_cell_before_bounds_clip() {
        // Basalt-twin symmetry: the allowlist runs on
        // unclipped cells, so a far cell that stamp
        // bounds (0,0,1,1) would have clipped away
        // must still error the attempt, while an
        // in-radius cell at either y end of the
        // projection drop passes (clipping it is the
        // bounds step's job). Test size/cap values
        // only; this pins the helper the production
        // entry calls before clipping.
        let cell = |pos, bedrock_id, states| {
            ProjectedStampCell {
                pos,
                bedrock_id,
                states,
            }
        };
        let origin = (0, 64, 0);
        // size max 2, cap 8: drop floor y=56.
        assert!(allowlist_ice_stamp_cells(
            &[
                cell((2, 64, -2), "minecraft:packed_ice", vec![]),
                cell((-2, 56, 2), "minecraft:packed_ice", vec![]),
            ],
            origin,
            2,
            56,
        )
        .is_ok());
        for bad in [
            cell((100, 64, 0), "minecraft:packed_ice", vec![]),
            cell((0, 64, -100), "minecraft:packed_ice", vec![]),
            cell((0, 65, 0), "minecraft:packed_ice", vec![]),
            cell((0, 55, 0), "minecraft:packed_ice", vec![]),
            cell((0, 64, 0), "minecraft:basalt", vec![]),
            cell(
                (0, 64, 0),
                "minecraft:packed_ice",
                vec![(
                    "pillar_axis".to_string(),
                    "y".to_string(),
                )],
            ),
        ] {
            let err = allowlist_ice_stamp_cells(
                &[bad],
                origin,
                2,
                56,
            )
            .unwrap_err();
            assert!(err.contains("out-of-shape"), "{err}");
        }
    }

    #[test]
    fn within_radius_never_overflows_on_wrapped_cells() {
        // Shape allowlist arithmetic at the i32 edges:
        // a wrapped far cell is outside, not a panic.
        assert!(within_radius(
            (i32::MAX, 0, i32::MIN),
            (i32::MAX - 1, 0, i32::MIN + 1),
            4
        ));
        assert!(!within_radius(
            (i32::MIN, 0, 0),
            (i32::MAX, 0, 0),
            16
        ));
        assert!(!within_radius((5, 0, 0), (0, 0, 0), 4));
        assert!(within_radius((4, 0, -4), (0, 0, 0), 4));
    }

    #[test]
    fn attempt_bounds_reject_empty_and_disjoint_without_rng() {
        // Wrong-chunk/empty stamp bounds are a wiring
        // bug, not a legitimately empty stamp: the
        // attempt must error before the legacy stream
        // moves instead of placing virtually and
        // clipping every cell away. Partial overlap
        // (spill clip at the chunk edge) stays legal.
        // Calibration footprint radius is 3 + 1 = 4.
        let origin = (0, 64, 0);
        for bounds in [
            (0, 0, 0, 16),     // empty x
            (0, 0, 16, 0),     // empty z
            (5, -16, 21, 16),  // disjoint +x
            (-21, -16, -5, 16), // disjoint -x
            (-16, 5, 16, 21),  // disjoint +z
            (-16, -21, 16, -5), // disjoint -z
        ] {
            let err = check_attempt_stamp_bounds(
                bounds, origin, 4,
            )
            .unwrap_err();
            assert!(
                err.contains("do not overlap"),
                "{bounds:?}: {err}"
            );
        }
        // Edge-touching footprints still overlap: a
        // cell at origin +/- radius is stampable.
        for bounds in [
            (4, -16, 20, 16),
            (-20, -16, -3, 16),
            (0, 0, 1, 1),
            (-16, -16, 16, 16),
        ] {
            assert!(
                check_attempt_stamp_bounds(
                    bounds, origin, 4
                )
                .is_ok(),
                "{bounds:?} rejected"
            );
        }
        // Inverted bounds keep their original error.
        let err = check_attempt_stamp_bounds(
            (16, 0, 0, 16),
            origin,
            4,
        )
        .unwrap_err();
        assert!(err.contains("inverted"), "{err}");
        // i32-edge origin: no wrap into fake overlap.
        assert!(check_attempt_stamp_bounds(
            (i32::MIN, -16, i32::MIN + 16, 16),
            (i32::MAX, 64, 0),
            4,
        )
        .is_err());
        // End-to-end: the production basalt entry
        // errors on disjoint bounds with the RNG
        // stream untouched (sourced selector, not
        // vanilla-proven parameters).
        let mut rng = LegacyRandom::new(99);
        let err = nether_basalt_columns_attempt_stamps(
            BASALT_COLUMNS_LOCAL_CALIBRATION,
            origin,
            &mut rng,
            &flat_blackstone,
            (32, 32, 48, 48),
            0,
        )
        .unwrap_err();
        assert!(err.contains("do not overlap"), "{err}");
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

}
